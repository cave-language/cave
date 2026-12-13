/* C shim for the built-in `sqlite` module (ADR 0048).
 *
 * This is the only C behind Cave's SQLite binding. Every libsqlite3 call the
 * `sqlite` module makes is routed through a `cave_sqlite_*` function here.
 * Because this file includes the real <sqlite3.h>, each call below is
 * type-checked by the C compiler against SQLite's actual declaration — a width,
 * signedness, or pointer mismatch is a compile error, not a silent ABI bug.
 * Cave emits prototypes only for these fixed-width `cave_sqlite_*` symbols; it
 * never emits a prototype for a libsqlite3 symbol directly.
 *
 * libsqlite3 is linked only when a program uses this module: the driver adds
 * `-lsqlite3` to the link line exactly when `sqlite` is referenced (and appends
 * this shim, ADR 0026). An ordinary Cave program that never uses `sqlite` builds
 * with no SQLite present.
 *
 * Handles cross the FFI as checked `int64_t` tokens (ADR 0152): a slot index
 * and a generation in a shim-owned registry, never a pointer. A `Db` slot holds
 * the `sqlite3 *`; a `Stmt` slot holds a small shim-owned `cave_sqlite_stmt`
 * record with the `sqlite3_stmt *` plus the shim's per-statement "row lost"
 * flag (see the column readers below). The record is allocated by
 * `cave_sqlite_prepare` and freed by `cave_sqlite_finalize`, so recording a
 * failed read never needs an allocation. `Db`/`Stmt` are copyable Cave
 * values, so a token can outlive its `close`/`finalize` or be forged; every
 * call looks the token up first, and a closed, forged or reused token is a
 * deterministic runtime error (exit 134), never a dangling pointer. The `sqlite` module wraps
 * each token in an opaque `Db`/`Stmt` value and never exposes the raw integer
 * to package code. The binding is synchronous and single-threaded by contract;
 * the shim retains no borrowed Cave buffer past a call (bound text uses
 * SQLITE_TRANSIENT, which copies; column reads copy OUT into a Cave-owned
 * buffer). SQLite pointers never leave this file. A negative return is `-rc`
 * (an SQLite result code); a non-negative return is a handle (for
 * open/prepare) or a value/result code elsewhere.
 *
 * The `__attribute__((weak))` mirrors fs/proc/http so a `--link` override could
 * supply a strong definition (e.g. a test double).
 */
#include <sqlite3.h>
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>

#define CAVE_SQLITE_SHIM __attribute__((weak))

/* A prepared statement as the shim tracks it. `row_lost` is set when a column
 * read could not materialize its value (an allocation failure): SQLite may have
 * replaced the value with NULL, and the connection's error code can be
 * overwritten by any later call on another statement, so the shim — not
 * `sqlite3_errcode` — remembers that the current row is no longer trustworthy.
 * Only `cave_sqlite_reset` (explicit recovery) or `cave_sqlite_finalize` clears
 * it. */
typedef struct cave_sqlite_stmt {
    sqlite3_stmt *st;
    int row_lost;
} cave_sqlite_stmt;

/* ---- checked handle registry (ADR 0152) ------------------------------------
 *
 * A token is `(generation << 32) | (slot index + 1)`, always > 0. A slot is
 * live while `p` is non-NULL; releasing it keeps its generation, and the next
 * registration in that slot increments it, so a stale token never matches a
 * reused slot. A slot whose generation reaches CAVE_SQLITE_GEN_MAX is retired,
 * never reused, so generations never wrap. Single-threaded by contract, like
 * the rest of the binding. */
#define CAVE_SQLITE_GEN_MAX 0x7fffffffu

typedef struct cave_sqlite_slot {
    void *p;
    uint32_t gen;
} cave_sqlite_slot;

typedef struct cave_sqlite_table {
    cave_sqlite_slot *slots;
    uint32_t len;
    uint32_t cap;
    uint32_t scan; /* no free slot below this index */
} cave_sqlite_table;

static cave_sqlite_table cave_sqlite_dbs;
static cave_sqlite_table cave_sqlite_stmts;

/* Record `p` in a free slot; return its token, or 0 if the table cannot grow. */
static int64_t cave_sqlite_register(cave_sqlite_table *t, void *p) {
    uint32_t i = t->scan;
    while (i < t->len && (t->slots[i].p != NULL || t->slots[i].gen >= CAVE_SQLITE_GEN_MAX)) {
        i++;
    }
    if (i == t->len) {
        if (t->len == 0x7fffffffu) {
            return 0;
        }
        if (t->len == t->cap) {
            uint32_t cap = t->cap == 0 ? 8 : (t->cap > 0x3fffffffu ? 0x7fffffffu : t->cap * 2);
            if ((size_t)cap > SIZE_MAX / sizeof(cave_sqlite_slot)) {
                return 0; /* a 32-bit size_t cannot hold the table */
            }
            cave_sqlite_slot *grown = (cave_sqlite_slot *)realloc(t->slots, (size_t)cap * sizeof *grown);
            if (grown == NULL) {
                return 0;
            }
            t->slots = grown;
            t->cap = cap;
        }
        t->slots[i].p = NULL;
        t->slots[i].gen = 0;
        t->len++;
    }
    t->slots[i].p = p;
    t->slots[i].gen++;
    t->scan = i + 1;
    return ((int64_t)t->slots[i].gen << 32) | (int64_t)(i + 1);
}

/* The live slot a token names, or NULL for a closed, forged or reused token. */
static cave_sqlite_slot *cave_sqlite_slot_of(cave_sqlite_table *t, int64_t h) {
    if (h <= 0) {
        return NULL;
    }
    uint64_t idx = (uint64_t)h & 0xffffffffu;
    uint64_t gen = (uint64_t)h >> 32;
    if (idx == 0 || idx > t->len) {
        return NULL;
    }
    cave_sqlite_slot *s = &t->slots[idx - 1];
    if (s->p == NULL || s->gen != gen) {
        return NULL;
    }
    return s;
}

/* Free the token's slot for reuse (its generation is kept). */
static void cave_sqlite_release(cave_sqlite_table *t, cave_sqlite_slot *s) {
    s->p = NULL;
    uint32_t i = (uint32_t)(s - t->slots);
    if (i < t->scan) {
        t->scan = i;
    }
}

static _Noreturn void cave_sqlite_bad_handle(const char *what) {
    signal(SIGPIPE, SIG_IGN); /* as cave_trap: earlier prints first, status 134 */
    fflush(stdout);
    fprintf(stderr,
            "cave: runtime error: sqlite %s handle is closed or invalid "
            "(used after close/finalize, or not from open/prepare)\n",
            what);
    exit(134);
}

static sqlite3 *cave_sqlite_db(int64_t db) {
    cave_sqlite_slot *s = cave_sqlite_slot_of(&cave_sqlite_dbs, db);
    if (s == NULL) {
        cave_sqlite_bad_handle("database");
    }
    return (sqlite3 *)s->p;
}

static cave_sqlite_stmt *cave_sqlite_rec(int64_t stmt) {
    cave_sqlite_slot *s = cave_sqlite_slot_of(&cave_sqlite_stmts, stmt);
    if (s == NULL) {
        cave_sqlite_bad_handle("statement");
    }
    return (cave_sqlite_stmt *)s->p;
}

/* Open (creating if absent) the database at `path`. Returns the db handle
 * (> 0), or `-rc` (< 0) on failure, having closed any partially-opened handle.
 * `path` is NUL-terminated by the Cave wrapper. */
CAVE_SQLITE_SHIM int64_t cave_sqlite_open(const uint8_t *path, size_t path_len) {
    (void)path_len;
    sqlite3 *db = NULL;
    int rc = sqlite3_open((const char *)path, &db);
    if (rc != SQLITE_OK) {
        if (db) {
            sqlite3_close(db);
        }
        return -(int64_t)rc;
    }
    int64_t h = cave_sqlite_register(&cave_sqlite_dbs, db);
    if (h == 0) {
        sqlite3_close(db);
        return -(int64_t)SQLITE_NOMEM;
    }
    return h;
}

/* Open the database at `path` without creating it (ADR 0193): `mode` 1 is
 * read-write, 2 is read-only. A missing file is SQLITE_CANTOPEN. Returns the
 * handle (> 0) or `-rc`, as `cave_sqlite_open`. */
CAVE_SQLITE_SHIM int64_t cave_sqlite_open_existing(const uint8_t *path, size_t path_len, int32_t mode) {
    (void)path_len;
    int flags = mode == 2 ? SQLITE_OPEN_READONLY : SQLITE_OPEN_READWRITE;
    sqlite3 *db = NULL;
    int rc = sqlite3_open_v2((const char *)path, &db, flags, NULL);
    if (rc != SQLITE_OK) {
        if (db) {
            sqlite3_close(db);
        }
        return -(int64_t)rc;
    }
    int64_t h = cave_sqlite_register(&cave_sqlite_dbs, db);
    if (h == 0) {
        sqlite3_close(db);
        return -(int64_t)SQLITE_NOMEM;
    }
    return h;
}

/* Close a database handle. Returns an SQLite result code (0 = SQLITE_OK). */
CAVE_SQLITE_SHIM int32_t cave_sqlite_close(int64_t db) {
    cave_sqlite_slot *s = cave_sqlite_slot_of(&cave_sqlite_dbs, db);
    if (s == NULL) {
        cave_sqlite_bad_handle("database");
    }
    int rc = sqlite3_close((sqlite3 *)s->p);
    /* SQLITE_BUSY (unfinalized statements) leaves the connection open. */
    if (rc == SQLITE_OK) {
        cave_sqlite_release(&cave_sqlite_dbs, s);
    }
    return (int32_t)rc;
}

/* Run SQL that yields no rows (DDL, BEGIN/COMMIT/ROLLBACK, simple writes).
 * `sql` is NUL-terminated by the Cave wrapper. Returns an SQLite result code. */
CAVE_SQLITE_SHIM int32_t cave_sqlite_exec(int64_t db, const uint8_t *sql, size_t sql_len) {
    (void)sql_len;
    return (int32_t)sqlite3_exec(cave_sqlite_db(db), (const char *)sql, 0, 0, 0);
}

/* Compile one statement. Returns the statement handle (> 0), or `-rc` (< 0) on
 * failure. `sql` is passed with its exact length (no NUL terminator needed). */
CAVE_SQLITE_SHIM int64_t cave_sqlite_prepare(int64_t db, const uint8_t *sql, size_t sql_len) {
    sqlite3_stmt *st = NULL;
    int rc = sqlite3_prepare_v2(cave_sqlite_db(db), (const char *)sql, (int)sql_len, &st, 0);
    if (rc != SQLITE_OK) {
        if (st) {
            sqlite3_finalize(st);
        }
        return -(int64_t)rc;
    }
    /* `st` may be NULL for SQL with no statement (whitespace/comments); it is
     * still wrapped so every Stmt token is a live record until finalize. SQLite
     * treats a NULL statement as a harmless no-op / SQLITE_MISUSE, as before. */
    cave_sqlite_stmt *rec = (cave_sqlite_stmt *)malloc(sizeof *rec);
    if (rec == NULL) {
        sqlite3_finalize(st);
        return -(int64_t)SQLITE_NOMEM;
    }
    rec->st = st;
    rec->row_lost = 0;
    int64_t h = cave_sqlite_register(&cave_sqlite_stmts, rec);
    if (h == 0) {
        sqlite3_finalize(st);
        free(rec);
        return -(int64_t)SQLITE_NOMEM;
    }
    return h;
}

/* SQLite's largest parameter index; an empty prepared input has no statement. */
CAVE_SQLITE_SHIM int32_t cave_sqlite_bind_parameter_count(int64_t stmt) {
    sqlite3_stmt *st = cave_sqlite_rec(stmt)->st;
    return st == NULL ? 0 : (int32_t)sqlite3_bind_parameter_count(st);
}

/* The Cave wrapper supplies a NUL-terminated name with no interior NUL.
 * A missing statement is an error, distinct from SQLite's not-found zero. */
CAVE_SQLITE_SHIM int32_t cave_sqlite_bind_parameter_index(int64_t stmt, const uint8_t *name, size_t name_len) {
    (void)name_len;
    sqlite3_stmt *st = cave_sqlite_rec(stmt)->st;
    return st == NULL ? -SQLITE_MISUSE : (int32_t)sqlite3_bind_parameter_index(st, (const char *)name);
}

/* Bind a 64-bit integer to parameter `idx` (1-based). Returns a result code. */
CAVE_SQLITE_SHIM int32_t cave_sqlite_bind_int(int64_t stmt, int32_t idx, int64_t val) {
    return (int32_t)sqlite3_bind_int64(cave_sqlite_rec(stmt)->st, (int)idx, (sqlite3_int64)val);
}

/* Bind a double to parameter `idx` (1-based), returning SQLite's result
 * code (ADR 0201). SQLite stores a NaN as SQL NULL. */
CAVE_SQLITE_SHIM int32_t cave_sqlite_bind_double(int64_t stmt, int32_t idx, double val) {
    return (int32_t)sqlite3_bind_double(cave_sqlite_rec(stmt)->st, (int)idx, val);
}

/* Bind SQL NULL to a 1-based parameter, returning SQLite's result code. */
CAVE_SQLITE_SHIM int32_t cave_sqlite_bind_null(int64_t stmt, int32_t idx) {
    return (int32_t)sqlite3_bind_null(cave_sqlite_rec(stmt)->st, (int)idx);
}

/* Bind text to parameter `idx` (1-based), copying with SQLITE_TRANSIENT.
 * An empty Cave buffer may have a NULL pointer; use a non-NULL empty string
 * so SQLite binds empty TEXT. Reject oversized lengths without narrowing. */
CAVE_SQLITE_SHIM int32_t cave_sqlite_bind_text(int64_t stmt, int32_t idx, const uint8_t *val, size_t val_len) {
    sqlite3_stmt *st = cave_sqlite_rec(stmt)->st;
    if (st == NULL) return (int32_t)SQLITE_MISUSE;
    if (val_len == 0) val = (const uint8_t *)"";
    if (val != NULL) {
        int limit = sqlite3_limit(sqlite3_db_handle(st), SQLITE_LIMIT_LENGTH, -1);
        if (limit < 0 || val_len > (size_t)limit) return (int32_t)SQLITE_TOOBIG;
    }
    return (int32_t)sqlite3_bind_text64(st, (int)idx, (const char *)val,
                                        (sqlite3_uint64)val_len, SQLITE_TRANSIENT, SQLITE_UTF8);
}

/* Bind a BLOB to parameter `idx` (1-based), preserving every byte (NULs and
 * invalid UTF-8 included) and copying it (SQLITE_TRANSIENT), so the Cave buffer
 * need not outlive the call. An empty buffer may arrive as a NULL pointer, which
 * `sqlite3_bind_blob*` would bind as SQL NULL, so it is bound with
 * `sqlite3_bind_zeroblob(.., 0)` to yield a genuine empty BLOB. A value longer
 * than the connection's SQLITE_LIMIT_LENGTH is rejected up front with
 * SQLITE_TOOBIG (what SQLite itself reports), never truncated; the length is
 * compared as `size_t`, so no narrowing to `int` can wrap. Returns a result
 * code. */
CAVE_SQLITE_SHIM int32_t cave_sqlite_bind_blob(int64_t stmt, int32_t idx, const uint8_t *val, size_t val_len) {
    cave_sqlite_stmt *rec = cave_sqlite_rec(stmt);
    if (rec->st == NULL) {
        /* Comment-only/whitespace SQL prepares to a NULL statement; there is no
         * connection to query, so report misuse exactly as the other binders do. */
        return (int32_t)SQLITE_MISUSE;
    }
    if (val_len == 0 || val == NULL) {
        return (int32_t)sqlite3_bind_zeroblob(rec->st, (int)idx, 0);
    }
    int limit = sqlite3_limit(sqlite3_db_handle(rec->st), SQLITE_LIMIT_LENGTH, -1);
    if (limit < 0 || val_len > (size_t)limit) {
        return (int32_t)SQLITE_TOOBIG;
    }
    return (int32_t)sqlite3_bind_blob64(rec->st, (int)idx, val, (sqlite3_uint64)val_len,
                                        SQLITE_TRANSIENT);
}

/* Advance a statement one step. Returns SQLITE_ROW (100), SQLITE_DONE (101), or
 * an error result code. A statement whose current row was lost to a failed
 * column read (`row_lost`) is not stepped: it returns SQLITE_NOMEM until
 * `cave_sqlite_reset`, matching SQLite's own behavior for that state. */
CAVE_SQLITE_SHIM int32_t cave_sqlite_step(int64_t stmt) {
    cave_sqlite_stmt *rec = cave_sqlite_rec(stmt);
    if (rec->row_lost) {
        return SQLITE_NOMEM;
    }
    return (int32_t)sqlite3_step(rec->st);
}

/* Read column `col` (0-based) of the current row as a 64-bit integer.
 *
 * This reader predates the owned readers and has no error channel (its `i64`
 * signature is preserved). It must still never return a value from a LOST row:
 * after a failed materialization SQLite may have replaced the column with NULL,
 * and `sqlite3_column_int64` would silently report it (and its neighbors) as
 * ordinary integers. So, exactly like Cave's own runtime checks (an
 * out-of-bounds index, division by zero), a read of a lost row is a
 * deterministic runtime error: it prints `cave: runtime error: ...` to stderr
 * and exits with status 134, before SQLite is asked for the column. Recover
 * with `reset` first; use `column_type` to test for a lost row (`Sql(7)`). */
CAVE_SQLITE_SHIM int64_t cave_sqlite_column_int(int64_t stmt, int32_t col) {
    cave_sqlite_stmt *rec = cave_sqlite_rec(stmt);
    if (rec->row_lost) {
        signal(SIGPIPE, SIG_IGN); /* as cave_trap: earlier prints first, status 134 */
        fflush(stdout);
        fputs("cave: runtime error: sqlite column_int on a row lost to a failed column read "
              "(reset the statement first)\n",
              stderr);
        exit(134);
    }
    return (int64_t)sqlite3_column_int64(rec->st, (int)col);
}

/* Read column `col` as a double (ADR 0201), with SQLite's conversions: an
 * INTEGER widens, numeric TEXT parses, NULL is 0.0. A lost row stops the
 * program, as `cave_sqlite_column_int` does. */
CAVE_SQLITE_SHIM double cave_sqlite_column_double(int64_t stmt, int32_t col) {
    cave_sqlite_stmt *rec = cave_sqlite_rec(stmt);
    if (rec->row_lost) {
        signal(SIGPIPE, SIG_IGN); /* as cave_trap: earlier prints first, status 134 */
        fflush(stdout);
        fputs("cave: runtime error: sqlite column_f64 on a row lost to a failed column read "
              "(reset the statement first)\n",
              stderr);
        exit(134);
    }
    return sqlite3_column_double(rec->st, (int)col);
}

/* Reset a statement for re-execution (bindings are retained). Returns a code.
 * This is also the explicit recovery after a lost row: it clears `row_lost`.
 * (After a failed column read SQLite's own reset reports that SQLITE_NOMEM;
 * the statement is nonetheless reset and can be stepped again.) */
CAVE_SQLITE_SHIM int32_t cave_sqlite_reset(int64_t stmt) {
    cave_sqlite_stmt *rec = cave_sqlite_rec(stmt);
    rec->row_lost = 0;
    return (int32_t)sqlite3_reset(rec->st);
}

/* Clear parameters only; leave execution and row-loss state unchanged. */
CAVE_SQLITE_SHIM int32_t cave_sqlite_clear_bindings(int64_t stmt) {
    sqlite3_stmt *st = cave_sqlite_rec(stmt)->st;
    /* SQL with no statement (only a comment or whitespace) prepares to NULL.
     * sqlite3_clear_bindings checks for NULL only when SQLite is built with
     * SQLITE_ENABLE_API_ARMOR (it then returns SQLITE_MISUSE); without it,
     * on any version, it dereferences NULL (Debian 13's build crashed). Keep
     * this guard: it returns the armored result on every build. */
    if (st == NULL) {
        return SQLITE_MISUSE;
    }
    return (int32_t)sqlite3_clear_bindings(st);
}

/* Finalize (free) a statement and its shim record. Returns a result code. */
CAVE_SQLITE_SHIM int32_t cave_sqlite_finalize(int64_t stmt) {
    cave_sqlite_slot *s = cave_sqlite_slot_of(&cave_sqlite_stmts, stmt);
    if (s == NULL) {
        cave_sqlite_bad_handle("statement");
    }
    cave_sqlite_stmt *rec = (cave_sqlite_stmt *)s->p;
    int rc = sqlite3_finalize(rec->st);
    free(rec);
    cave_sqlite_release(&cave_sqlite_stmts, s);
    return (int32_t)rc;
}

/* The number of rows changed by the most recent write on `db`. */
CAVE_SQLITE_SHIM int64_t cave_sqlite_changes(int64_t db) {
    return (int64_t)sqlite3_changes(cave_sqlite_db(db));
}

/* ADR 0209: the rowid of the most recent successful INSERT on `db`, or 0. */
CAVE_SQLITE_SHIM int64_t cave_sqlite_last_insert_rowid(int64_t db) {
    return (int64_t)sqlite3_last_insert_rowid(cave_sqlite_db(db));
}

/* ---- owned column reads ----------------------------------------------------
 *
 * Column indexes are 0-based. Every per-column accessor below first checks, in
 * this order, that (1) the row has not been lost to a failed read (else
 * SQLITE_NOMEM), (2) `0 <= col < sqlite3_column_count` (else SQLITE_RANGE), and
 * (3) a current row exists — `sqlite3_data_count` is 0 before the first step,
 * after SQLITE_DONE, after an error, and after reset (else SQLITE_MISUSE) —
 * BEFORE calling any `sqlite3_column_*` accessor for that column.
 */

/* `cave_sqlite_column_text`/`_bytes` return this for SQL NULL. It is below
 * every `-rc` (result codes are positive `int`s), so it cannot collide. */
#define CAVE_SQLITE_COL_NULL (-((int64_t)1 << 32))

static int cave_sqlite_col_check(cave_sqlite_stmt *rec, int32_t col) {
    if (rec->row_lost) {
        return SQLITE_NOMEM;
    }
    if (col < 0 || col >= sqlite3_column_count(rec->st)) {
        return SQLITE_RANGE;
    }
    if (col >= sqlite3_data_count(rec->st)) {
        return SQLITE_MISUSE; /* no current row (data_count is 0) */
    }
    return SQLITE_OK;
}

/* Record a failed materialization: mark the row lost and pick the error code.
 * `ec` is the connection error captured immediately after the failing
 * accessor; if it is not an error code, report SQLITE_NOMEM — the only
 * documented cause of a failed column fetch. */
static int64_t cave_sqlite_col_fail(cave_sqlite_stmt *rec, int ec) {
    rec->row_lost = 1;
    if (ec == SQLITE_OK || ec == SQLITE_ROW || ec == SQLITE_DONE) {
        ec = SQLITE_NOMEM;
    }
    return -(int64_t)ec;
}

/* Copy-out protocol shared by the TEXT and BLOB readers. `n` is the exact byte
 * count paired with the representation `p` that SQLite just produced. With an
 * empty `out` (a probe) nothing is copied and `n` is returned so Cave can size
 * an owned buffer. Otherwise `out_len` must be at least `n` (else
 * SQLITE_MISUSE, nothing copied) and exactly the first `n` bytes of `out` are
 * written; bytes beyond `n` are never touched. A zero-byte
 * value is never copied (`p` may be NULL and `out` is (NULL, 0)). */
static int64_t cave_sqlite_col_copy(const void *p, int n, uint8_t *out, size_t out_len) {
    if (n < 0) {
        return -(int64_t)SQLITE_MISUSE;
    }
    if (n == 0 || out_len == 0) {
        return (int64_t)n;
    }
    if (out_len < (size_t)n || p == NULL) {
        return -(int64_t)SQLITE_MISUSE;
    }
    memcpy(out, p, (size_t)n);
    return (int64_t)n;
}

/* The English message for the most recent failed call on `db`
 * (`sqlite3_errmsg`), by the copy-out protocol above: a probe with an empty
 * `out` returns its byte length, then a buffer of that length receives it.
 * No other SQLite call runs between the two, so the message is the same. A
 * closed or invalid `db` is a runtime error, as for every call (ADR 0152).
 * (ADR 0151) */
CAVE_SQLITE_SHIM int64_t cave_sqlite_errmsg(int64_t db, uint8_t *out, size_t out_len) {
    const char *m = sqlite3_errmsg(cave_sqlite_db(db));
    if (m == NULL) {
        return -(int64_t)SQLITE_NOMEM;
    }
    size_t n = strlen(m);
    if (n > 65536) {
        n = 65536; /* SQLite's messages are short; never copy without bound */
    }
    return cave_sqlite_col_copy(m, (int)n, out, out_len);
}

/* The prepared statement's result width (0 for a statement with no result
 * columns). Independent of row state; valid before the first step. */
CAVE_SQLITE_SHIM int32_t cave_sqlite_column_count(int64_t stmt) {
    return (int32_t)sqlite3_column_count(cave_sqlite_rec(stmt)->st);
}

/* The storage class of column `col` in the current row: SQLITE_INTEGER (1),
 * SQLITE_FLOAT (2), SQLITE_TEXT (3), SQLITE_BLOB (4), or SQLITE_NULL (5); or
 * `-rc` for a lost row / bad index / no current row (see the checks above). */
CAVE_SQLITE_SHIM int32_t cave_sqlite_column_type(int64_t stmt, int32_t col) {
    cave_sqlite_stmt *rec = cave_sqlite_rec(stmt);
    int rc = cave_sqlite_col_check(rec, col);
    if (rc != SQLITE_OK) {
        return -(int32_t)rc;
    }
    return (int32_t)sqlite3_column_type(rec->st, (int)col);
}

/* Read a TEXT column as UTF-8. Returns the byte length (>= 0, copying into
 * `out` per the copy-out protocol), CAVE_SQLITE_COL_NULL for SQL NULL,
 * `-SQLITE_MISMATCH` for any other storage class, or `-rc` on failure. The
 * UTF-8 representation is requested first (`sqlite3_column_text`), then its
 * matching byte count (`sqlite3_column_bytes`), as SQLite documents. Even empty
 * TEXT yields a non-NULL pointer, so a NULL pointer here is a failed
 * materialization (e.g. an out-of-memory UTF-16 -> UTF-8 conversion). */
CAVE_SQLITE_SHIM int64_t cave_sqlite_column_text(int64_t stmt, int32_t col, uint8_t *out, size_t out_len) {
    cave_sqlite_stmt *rec = cave_sqlite_rec(stmt);
    int rc = cave_sqlite_col_check(rec, col);
    if (rc != SQLITE_OK) {
        return -(int64_t)rc;
    }
    int t = sqlite3_column_type(rec->st, (int)col);
    if (t == SQLITE_NULL) {
        return CAVE_SQLITE_COL_NULL;
    }
    if (t != SQLITE_TEXT) {
        return -(int64_t)SQLITE_MISMATCH;
    }
    const unsigned char *p = sqlite3_column_text(rec->st, (int)col);
    int ec = sqlite3_errcode(sqlite3_db_handle(rec->st));
    if (p == NULL) {
        return cave_sqlite_col_fail(rec, ec);
    }
    int n = sqlite3_column_bytes(rec->st, (int)col);
    return cave_sqlite_col_copy(p, n, out, out_len);
}

/* Read a BLOB column. Returns the byte length (>= 0, copying into `out` per the
 * copy-out protocol), CAVE_SQLITE_COL_NULL for SQL NULL, `-SQLITE_MISMATCH`
 * for any other storage class, or `-rc` on failure.
 *
 * `sqlite3_column_blob` returns NULL both for a zero-length BLOB and on an
 * allocation failure (e.g. expanding a `zeroblob(N)`), and on that failure
 * SQLite resets the value itself to NULL. The connection error code cannot
 * tell them apart — it may be a stale SQLITE_NOMEM from an earlier failure, or
 * be overwritten — so the decision uses the VALUE's state: a genuine empty
 * BLOB is still a BLOB of 0 bytes; anything else is a failed materialization
 * that marks the row lost. */
CAVE_SQLITE_SHIM int64_t cave_sqlite_column_bytes(int64_t stmt, int32_t col, uint8_t *out, size_t out_len) {
    cave_sqlite_stmt *rec = cave_sqlite_rec(stmt);
    int rc = cave_sqlite_col_check(rec, col);
    if (rc != SQLITE_OK) {
        return -(int64_t)rc;
    }
    int t = sqlite3_column_type(rec->st, (int)col);
    if (t == SQLITE_NULL) {
        return CAVE_SQLITE_COL_NULL;
    }
    if (t != SQLITE_BLOB) {
        return -(int64_t)SQLITE_MISMATCH;
    }
    const void *p = sqlite3_column_blob(rec->st, (int)col);
    int ec = sqlite3_errcode(sqlite3_db_handle(rec->st));
    if (p == NULL) {
        if (sqlite3_column_type(rec->st, (int)col) == SQLITE_BLOB &&
            sqlite3_column_bytes(rec->st, (int)col) == 0) {
            return 0; /* a valid empty BLOB, whatever the connection error says */
        }
        return cave_sqlite_col_fail(rec, ec);
    }
    int n = sqlite3_column_bytes(rec->st, (int)col);
    return cave_sqlite_col_copy(p, n, out, out_len);
}

/* ---- caller-destination column reads ---------------------------------------
 *
 * `cave_sqlite_column_text_into`/`_bytes_into` back the Cave `*_into` readers.
 * Unlike the owned readers above there is NO probe mode: an empty `out` is just
 * a zero-byte destination. The destination size check is done here, on the full
 * `size_t` logical length Cave passes, so destinations of any length (including
 * ones longer than `i32::MAX` bytes) are compared exactly. Same row/index checks
 * as above. Returns the byte count `n` (exactly the first `n` bytes of `out`
 * written, nothing beyond), CAVE_SQLITE_COL_NULL, `-SQLITE_MISMATCH`,
 * `-SQLITE_TOOBIG` when `out_len < n`, or `-rc` on failure. Nothing is written
 * on any non-success return. SQLite's pointer is consumed before returning. */
static int64_t cave_sqlite_col_copy_into(const void *p, int n, uint8_t *out, size_t out_len) {
    if (n < 0) {
        return -(int64_t)SQLITE_MISUSE;
    }
    if (n == 0) {
        return 0; /* nothing copied; `p` and `out` may both be NULL */
    }
    if (out_len < (size_t)n) {
        return -(int64_t)SQLITE_TOOBIG;
    }
    if (p == NULL || out == NULL) {
        return -(int64_t)SQLITE_MISUSE;
    }
    memcpy(out, p, (size_t)n);
    return (int64_t)n;
}

CAVE_SQLITE_SHIM int64_t cave_sqlite_column_text_into(int64_t stmt, int32_t col, uint8_t *out, size_t out_len) {
    cave_sqlite_stmt *rec = cave_sqlite_rec(stmt);
    int rc = cave_sqlite_col_check(rec, col);
    if (rc != SQLITE_OK) {
        return -(int64_t)rc;
    }
    int t = sqlite3_column_type(rec->st, (int)col);
    if (t == SQLITE_NULL) {
        return CAVE_SQLITE_COL_NULL;
    }
    if (t != SQLITE_TEXT) {
        return -(int64_t)SQLITE_MISMATCH;
    }
    const unsigned char *p = sqlite3_column_text(rec->st, (int)col);
    int ec = sqlite3_errcode(sqlite3_db_handle(rec->st));
    if (p == NULL) {
        return cave_sqlite_col_fail(rec, ec);
    }
    int n = sqlite3_column_bytes(rec->st, (int)col);
    return cave_sqlite_col_copy_into(p, n, out, out_len);
}

CAVE_SQLITE_SHIM int64_t cave_sqlite_column_bytes_into(int64_t stmt, int32_t col, uint8_t *out, size_t out_len) {
    cave_sqlite_stmt *rec = cave_sqlite_rec(stmt);
    int rc = cave_sqlite_col_check(rec, col);
    if (rc != SQLITE_OK) {
        return -(int64_t)rc;
    }
    int t = sqlite3_column_type(rec->st, (int)col);
    if (t == SQLITE_NULL) {
        return CAVE_SQLITE_COL_NULL;
    }
    if (t != SQLITE_BLOB) {
        return -(int64_t)SQLITE_MISMATCH;
    }
    const void *p = sqlite3_column_blob(rec->st, (int)col);
    int ec = sqlite3_errcode(sqlite3_db_handle(rec->st));
    if (p == NULL) {
        if (sqlite3_column_type(rec->st, (int)col) == SQLITE_BLOB &&
            sqlite3_column_bytes(rec->st, (int)col) == 0) {
            return 0; /* a valid empty BLOB */
        }
        return cave_sqlite_col_fail(rec, ec);
    }
    int n = sqlite3_column_bytes(rec->st, (int)col);
    return cave_sqlite_col_copy_into(p, n, out, out_len);
}
