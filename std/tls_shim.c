/* C shim for the built-in `tls` module (ADR 0060): narrow server-side TLS over
 * OpenSSL. Every OpenSSL call the `tls` module makes is routed through a
 * `cave_tls_*` function here, type-checked against the real <openssl/ssl.h>
 * declarations (ADR 0026). libssl/libcrypto are linked only when a program uses
 * `tls` (the driver adds `-lssl -lcrypto` and appends this shim).
 *
 * This file also defines the STRONG `cave_tls_recv`/`cave_tls_send` record-layer
 * read/write that Granite's connection I/O dispatches to for a TLS connection. They
 * override the WEAK fallback stubs in std/net_shim.c, so a Granite program that uses
 * TLS gets the real SSL_read/SSL_write while a plaintext Granite program links only
 * the weak stubs and needs no TLS library.
 *
 * Handles cross the FFI as checked int64_t tokens (ADR 0153): a slot index and a
 * generation in a shim-owned registry, never a pointer. The `tls` API hands them to
 * Cave as plain `i64`s, so a token can be used after `close_tls`/`free_ctx` or
 * invented outright; every entry point looks it up first, and a closed, forged or
 * reused token is a deterministic runtime error (exit 134), never a pointer passed
 * to OpenSSL. Timeouts are the underlying socket's (set via net), so SSL_accept and
 * SSL_read on a stalled peer return an error rather than blocking. The ctx, accept,
 * close, and free_ctx functions are __attribute__((weak)) like other shims (for a
 * --link test double); recv and send are strong so they are the record-layer I/O.
 */
#include <openssl/ssl.h>
#include <openssl/err.h>
#include <openssl/x509.h>
#include <openssl/x509v3.h>
#include <poll.h>
#include <fcntl.h>
#include <time.h>
#include <errno.h>
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <signal.h>
#include <sys/socket.h>
#include <string.h>

/* A socket BIO whose writes use send(..., MSG_NOSIGNAL). OpenSSL's own
 * socket BIO writes with write(), which raises SIGPIPE when the peer has
 * gone; that killed the process (exit 141) on a close-notify, a write or a
 * handshake flight to a reset peer unless the program had called
 * `net::ignore_sigpipe` (review AQ, beta journey 19). With MSG_NOSIGNAL the
 * write fails with EPIPE instead, and no signal is raised or masked, so it
 * costs nothing per call (review AR measured the earlier signal-mask guard
 * at four syscalls per call). Reads use recv. The descriptor is not closed
 * by the BIO, as with SSL_set_fd: the caller closes it. */
static BIO_METHOD *cave_tls_bio_method = NULL;

static int cave_tls_bio_write(BIO *b, const char *buf, int len) {
    int fd = (int)(intptr_t)BIO_get_data(b);
    BIO_clear_retry_flags(b);
    ssize_t n = send(fd, buf, (size_t)len, MSG_NOSIGNAL);
    if (n < 0) {
        if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) {
            BIO_set_retry_write(b);
        }
        return -1;
    }
    return (int)n;
}

static int cave_tls_bio_read(BIO *b, char *buf, int len) {
    int fd = (int)(intptr_t)BIO_get_data(b);
    BIO_clear_retry_flags(b);
    ssize_t n = recv(fd, buf, (size_t)len, 0);
    if (n < 0) {
        if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) {
            BIO_set_retry_read(b);
        }
        return -1;
    }
    if (n == 0 && len > 0) {
        /* End of stream. OpenSSL asks BIO_eof (BIO_CTRL_EOF below) whether a
         * short read is an unexpected EOF; without this flag a truncated
         * stream was not fatal and a later write succeeded (review AS). */
        BIO_set_flags(b, BIO_FLAGS_IN_EOF);
    }
    return (int)n;
}

static int cave_tls_bio_puts(BIO *b, const char *str) {
    return cave_tls_bio_write(b, str, (int)strlen(str));
}

static long cave_tls_bio_ctrl(BIO *b, int cmd, long num, void *ptr) {
    (void)num;
    switch (cmd) {
    case BIO_C_GET_FD:
        if (ptr) {
            *(int *)ptr = (int)(intptr_t)BIO_get_data(b);
        }
        return (long)(intptr_t)BIO_get_data(b);
    case BIO_CTRL_EOF:
        return BIO_test_flags(b, BIO_FLAGS_IN_EOF) != 0;
    case BIO_CTRL_FLUSH:
        return 1;
    default:
        return 0;
    }
}

static int cave_tls_bio_create(BIO *b) {
    BIO_set_init(b, 1);
    return 1;
}

static int cave_tls_bio_destroy(BIO *b) {
    (void)b;
    return 1;
}

/* Attach `fd` to `ssl` through the MSG_NOSIGNAL BIO. Returns 1, or 0 when the
 * BIO cannot be made (the SSL is then left without one). */
static int cave_tls_attach(SSL *ssl, int fd) {
    if (!cave_tls_bio_method) {
        int index = BIO_get_new_index();
        if (index == -1) {
            return 0;
        }
        BIO_METHOD *m = BIO_meth_new(index | BIO_TYPE_SOURCE_SINK | BIO_TYPE_DESCRIPTOR, "cave socket");
        if (!m || !BIO_meth_set_write(m, cave_tls_bio_write) ||
            !BIO_meth_set_read(m, cave_tls_bio_read) ||
            !BIO_meth_set_puts(m, cave_tls_bio_puts) ||
            !BIO_meth_set_ctrl(m, cave_tls_bio_ctrl) ||
            !BIO_meth_set_create(m, cave_tls_bio_create) ||
            !BIO_meth_set_destroy(m, cave_tls_bio_destroy)) {
            if (m) {
                BIO_meth_free(m);
            }
            return 0;
        }
        cave_tls_bio_method = m;
    }
    BIO *bio = BIO_new(cave_tls_bio_method);
    if (!bio) {
        return 0;
    }
    BIO_set_data(bio, (void *)(intptr_t)fd);
    SSL_set_bio(ssl, bio, bio);
    return 1;
}

#define CAVE_TLS_SHIM __attribute__((weak))

/* ---- checked handle registry (ADR 0153; the design of ADR 0152) -------------
 *
 * A token is `(generation << 32) | (slot index + 1)`, always > 0. A slot is live
 * while `p` is non-NULL; releasing it keeps its generation and the next
 * registration increments it, so a stale token never matches a reused slot. A slot
 * whose generation reaches CAVE_TLS_GEN_MAX is retired, so generations never wrap.
 * Single-threaded by contract, like the rest of the binding. */
#define CAVE_TLS_GEN_MAX 0x7fffffffu

typedef struct cave_tls_slot {
    void *p;
    uint32_t gen;
} cave_tls_slot;

typedef struct cave_tls_table {
    cave_tls_slot *slots;
    uint32_t len;
    uint32_t cap;
    uint32_t scan; /* no free slot below this index */
} cave_tls_table;

static cave_tls_table cave_tls_ctxs;
static cave_tls_table cave_tls_conns;

/* Record `p` in a free slot; return its token, or 0 if the table cannot grow. */
static int64_t cave_tls_register(cave_tls_table *t, void *p) {
    uint32_t i = t->scan;
    while (i < t->len && (t->slots[i].p != NULL || t->slots[i].gen >= CAVE_TLS_GEN_MAX)) {
        i++;
    }
    if (i == t->len) {
        if (t->len == 0x7fffffffu) {
            return 0;
        }
        if (t->len == t->cap) {
            uint32_t cap = t->cap == 0 ? 8 : (t->cap > 0x3fffffffu ? 0x7fffffffu : t->cap * 2);
            if ((size_t)cap > SIZE_MAX / sizeof(cave_tls_slot)) {
                return 0;
            }
            cave_tls_slot *grown = (cave_tls_slot *)realloc(t->slots, (size_t)cap * sizeof *grown);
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
static cave_tls_slot *cave_tls_slot_of(cave_tls_table *t, int64_t h) {
    if (h <= 0) {
        return NULL;
    }
    uint64_t idx = (uint64_t)h & 0xffffffffu;
    uint64_t gen = (uint64_t)h >> 32;
    if (idx == 0 || idx > t->len) {
        return NULL;
    }
    cave_tls_slot *s = &t->slots[idx - 1];
    if (s->p == NULL || s->gen != gen) {
        return NULL;
    }
    return s;
}

static void cave_tls_release(cave_tls_table *t, cave_tls_slot *s) {
    s->p = NULL;
    uint32_t i = (uint32_t)(s - t->slots);
    if (i < t->scan) {
        t->scan = i;
    }
}

static _Noreturn void cave_tls_bad_handle(const char *what) {
    signal(SIGPIPE, SIG_IGN); /* as cave_trap: earlier prints first, status 134 */
    fflush(stdout);
    fprintf(stderr,
            "cave: runtime error: tls %s handle is closed or invalid "
            "(used after close_tls/free_ctx, or not from a tls function)\n",
            what);
    exit(134);
}

static cave_tls_slot *cave_tls_ctx_slot(int64_t ctx) {
    cave_tls_slot *s = cave_tls_slot_of(&cave_tls_ctxs, ctx);
    if (s == NULL) {
        cave_tls_bad_handle("context");
    }
    return s;
}

static cave_tls_slot *cave_tls_conn_slot(int64_t ssl) {
    cave_tls_slot *s = cave_tls_slot_of(&cave_tls_conns, ssl);
    if (s == NULL) {
        cave_tls_bad_handle("connection");
    }
    return s;
}

/* Register a new context/connection, freeing it if the registry cannot grow. */
static int64_t cave_tls_ctx_token(SSL_CTX *ctx) {
    int64_t h = cave_tls_register(&cave_tls_ctxs, ctx);
    if (h == 0) {
        SSL_CTX_free(ctx);
        return -1;
    }
    return h;
}

static int64_t cave_tls_conn_token(SSL *ssl) {
    int64_t h = cave_tls_register(&cave_tls_conns, ssl);
    if (h == 0) {
        SSL_free(ssl);
        return -1;
    }
    return h;
}

/* A monotonic clock in milliseconds, for absolute deadlines. Non-static so a Cave
 * caller can anchor a whole-command-response deadline to the same clock the TLS
 * record layer uses for its per-op deadlines. */
CAVE_TLS_SHIM int64_t cave_tls_now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + (int64_t)(ts.tv_nsec / 1000000);
}

/* Put a descriptor into non-blocking mode (TLS connections are driven non-blocking
 * so every handshake/read/write is bounded by an absolute deadline, not a per-read
 * socket timeout that a trickle could reset). */
static void cave_tls_set_nonblock(int fd) {
    int fl = fcntl(fd, F_GETFL, 0);
    if (fl >= 0) {
        fcntl(fd, F_SETFL, fl | O_NONBLOCK);
    }
}

/* Wait until `fd` is ready for `events`, bounded by the absolute `deadline` (ms).
 * Returns 1 ready, 0 past the deadline / timed out, -1 error. */
static int cave_tls_wait(int fd, short events, int64_t deadline) {
    int64_t rem = deadline - cave_tls_now_ms();
    if (rem <= 0) {
        return 0;
    }
    struct pollfd p;
    p.fd = fd;
    p.events = events;
    p.revents = 0;
    int r;
    do {
        rem = deadline - cave_tls_now_ms();
        if (rem <= 0) {
            return 0;
        }
        r = poll(&p, 1, (int)rem);
    } while (r < 0 && errno == EINTR);
    if (r < 0) {
        return -1;
    }
    if (r == 0) {
        return 0;
    }
    return 1;
}

/* Drive an SSL operation whose return `r` was <= 0 one step: on WANT_READ/WANT_WRITE
 * wait for readiness within `deadline` and return 1 to retry, else return 0 to stop
 * (the caller maps that to an error/EOF). `*want_close` is set when it was a clean
 * close-notify (SSL_ERROR_ZERO_RETURN). */
static int cave_tls_step(SSL *s, int r, int64_t deadline, int *want_close) {
    *want_close = 0;
    int e = SSL_get_error(s, r);
    if (e == SSL_ERROR_ZERO_RETURN) {
        *want_close = 1;
        return 0;
    }
    short events;
    if (e == SSL_ERROR_WANT_READ) {
        events = POLLIN;
    } else if (e == SSL_ERROR_WANT_WRITE) {
        events = POLLOUT;
    } else {
        return 0;
    }
    return cave_tls_wait(SSL_get_fd(s), events, deadline) == 1;
}

/* Whether a NUL-terminated buffer of `len` bytes from Cave (its text plus
 * the terminator `to_cstr` adds) holds a NUL before the terminator. Such a
 * string would be cut short by every C API below: `"localhost\0evil"`
 * would be checked as `localhost` (review BV). */
static int cave_tls_has_inner_nul(const uint8_t *p, size_t len) {
    if (p == NULL || len == 0 || p[len - 1] != 0) {
        return 1; /* not terminated: refuse rather than read past it */
    }
    return memchr(p, 0, len - 1) != NULL;
}

/* Build a server SSL_CTX and load the PEM cert+key (NUL-terminated paths). Returns
 * the context token (> 0), or -1 (alloc) / -2 (cert) / -3 (key) / -4 (mismatch). */
CAVE_TLS_SHIM int64_t cave_tls_server_ctx(const uint8_t *cert, size_t cert_len,
                                          const uint8_t *key, size_t key_len) {
    if (cave_tls_has_inner_nul(cert, cert_len)) {
        return -2;
    }
    if (cave_tls_has_inner_nul(key, key_len)) {
        return -3;
    }
    const SSL_METHOD *method = TLS_server_method();
    SSL_CTX *ctx = SSL_CTX_new(method);
    if (!ctx) {
        return -1;
    }
    SSL_CTX_set_min_proto_version(ctx, TLS1_2_VERSION);
    if (SSL_CTX_use_certificate_file(ctx, (const char *)cert, SSL_FILETYPE_PEM) <= 0) {
        SSL_CTX_free(ctx);
        return -2;
    }
    if (SSL_CTX_use_PrivateKey_file(ctx, (const char *)key, SSL_FILETYPE_PEM) <= 0) {
        SSL_CTX_free(ctx);
        return -3;
    }
    if (!SSL_CTX_check_private_key(ctx)) {
        SSL_CTX_free(ctx);
        return -4;
    }
    return cave_tls_ctx_token(ctx);
}

/* SSL_new + the socket BIO + the handshake, driven non-blocking under ONE absolute
 * deadline of `timeout_ms`: the whole handshake must finish within the budget, so a
 * client that trickles handshake bytes cannot keep the worker occupied past it (a
 * per-read socket timeout would reset on every byte; this does not). Returns the
 * connection token (> 0), or -1 (alloc) / -2 (handshake failure, including the
 * deadline). The socket is left non-blocking; `cave_tls_recv`/`cave_tls_send` drive
 * their own deadlines the same way. */
CAVE_TLS_SHIM int64_t cave_tls_accept(int64_t ctx, int32_t fd, int32_t timeout_ms) {
    SSL *ssl = SSL_new((SSL_CTX *)cave_tls_ctx_slot(ctx)->p);
    if (!ssl) {
        return -1;
    }
    if (!cave_tls_attach(ssl, (int)fd)) {
        SSL_free(ssl);
        return -1;
    }
    cave_tls_set_nonblock((int)fd);
    int64_t deadline = cave_tls_now_ms() + (int64_t)timeout_ms;
    int running = 1;
    int ok = 0;
    while (running) {
        ERR_clear_error();
        int r = SSL_accept(ssl);
        if (r == 1) {
            ok = 1;
            running = 0;
        } else {
            int want_close;
            if (!cave_tls_step(ssl, r, deadline, &want_close)) {
                running = 0;
            }
        }
    }
    if (!ok) {
        SSL_free(ssl);
        return -2;
    }
    return cave_tls_conn_token(ssl);
}

/* Record-layer read (STRONG: overrides net's weak stub), bounded by ONE absolute
 * deadline of `timeout_ms` — the per-call budget Granite passes as the remaining time
 * in the current HTTP read phase. Returns the byte count (> 0), 0 on a clean TLS
 * close-notify, or -1 on error or the deadline. Driven non-blocking, so a trickled
 * record cannot extend a read past the budget. */
int64_t cave_tls_recv(int64_t ssl, uint8_t *buf, size_t len, int32_t timeout_ms) {
    SSL *s = (SSL *)cave_tls_conn_slot(ssl)->p;
    if (len == 0) {
        /* As documented: an empty buffer is -1. SSL_read would return 0,
         * which means close-notify (review BU). */
        return -1;
    }
    int64_t deadline = cave_tls_now_ms() + (int64_t)timeout_ms;
    for (;;) {
        /* OpenSSL's error queue is per thread: an error another connection
         * left there would make SSL_get_error report SSL_ERROR_SSL for this
         * one (audit CA). Clear it before every call that is checked. */
        ERR_clear_error();
        int r = SSL_read(s, buf, len > INT32_MAX ? INT32_MAX : (int)len);
        if (r > 0) {
            return (int64_t)r;
        }
        int want_close;
        if (!cave_tls_step(s, r, deadline, &want_close)) {
            if (want_close) {
                return 0;
            }
            return -1;
        }
    }
}

/* Record-layer write (STRONG: overrides net's weak stub), bounded by ONE absolute
 * deadline of `timeout_ms` (Granite's remaining response-write budget). Writes `n`
 * bytes from `buf+off`; SSL_write is all-or-nothing, so a success returns `n`.
 * Returns the count written or -1 on error or the deadline. */
int64_t cave_tls_send(int64_t ssl, const uint8_t *buf, size_t len, int32_t off, int32_t n, int32_t timeout_ms) {
    if (off < 0 || n < 0 || (size_t)off + (size_t)n > len) {
        return -1;
    }
    SSL *s = (SSL *)cave_tls_conn_slot(ssl)->p;
    int64_t deadline = cave_tls_now_ms() + (int64_t)timeout_ms;
    for (;;) {
        ERR_clear_error();
        int w = SSL_write(s, buf + (size_t)off, n);
        if (w > 0) {
            return (int64_t)w;
        }
        int want_close;
        if (!cave_tls_step(s, w, deadline, &want_close)) {
            return -1;
        }
    }
}

/* The record-layer read with its failures told apart (ADR 0168): the byte count
 * (> 0); 0 for a clean TLS close-notify; -2 when nothing arrived before the
 * deadline; -3 when the peer closed the TCP connection without a close-notify; -1
 * for any other error (an empty buffer, a reset, a protocol error). OpenSSL 3
 * reports the unclean close as SSL_R_UNEXPECTED_EOF_WHILE_READING; 1.1 reports it
 * as SSL_ERROR_SYSCALL with no queued error and errno 0. */
CAVE_TLS_SHIM int64_t cave_tls_recv_status(int64_t ssl, uint8_t *buf, size_t len, int32_t timeout_ms) {
    SSL *s = (SSL *)cave_tls_conn_slot(ssl)->p;
    if (len == 0) {
        return -1;
    }
    int64_t deadline = cave_tls_now_ms() + (int64_t)timeout_ms;
    for (;;) {
        ERR_clear_error();
        errno = 0;
        int r = SSL_read(s, buf, len > INT32_MAX ? INT32_MAX : (int)len);
        int read_errno = errno; /* before any other call can change it */
        if (r > 0) {
            return (int64_t)r;
        }
        int e = SSL_get_error(s, r);
        if (e == SSL_ERROR_ZERO_RETURN) {
            return 0;
        }
        if (e == SSL_ERROR_WANT_READ || e == SSL_ERROR_WANT_WRITE) {
            int w = cave_tls_wait(SSL_get_fd(s), e == SSL_ERROR_WANT_READ ? POLLIN : POLLOUT,
                                  deadline);
            if (w == 1) {
                continue;
            }
            return w == 0 ? -2 : -1;
        }
        unsigned long q = ERR_peek_error();
#ifdef SSL_R_UNEXPECTED_EOF_WHILE_READING
        if (e == SSL_ERROR_SSL && ERR_GET_REASON(q) == SSL_R_UNEXPECTED_EOF_WHILE_READING) {
            return -3;
        }
#endif
        if (e == SSL_ERROR_SYSCALL && q == 0 && read_errno == 0) {
            return -3;
        }
        return -1;
    }
}

/* Shut down and free a TLS connection. Returns 0. The close-notify goes
 * through the MSG_NOSIGNAL BIO, so a peer that has gone cannot raise
 * SIGPIPE. */
CAVE_TLS_SHIM int32_t cave_tls_close(int64_t ssl) {
    cave_tls_slot *slot = cave_tls_conn_slot(ssl);
    SSL *s = (SSL *)slot->p;
    ERR_clear_error();
    SSL_shutdown(s);
    ERR_clear_error();
    SSL_free(s);
    cave_tls_release(&cave_tls_conns, slot);
    return 0;
}

/* Free a TLS context. Returns 0. */
CAVE_TLS_SHIM int32_t cave_tls_free_ctx(int64_t ctx) {
    /* OpenSSL reference-counts the context: connections made from it stay valid. */
    cave_tls_slot *slot = cave_tls_ctx_slot(ctx);
    SSL_CTX_free((SSL_CTX *)slot->p);
    cave_tls_release(&cave_tls_ctxs, slot);
    return 0;
}

/* Build a CLIENT TLS context with peer verification on. `ca` (a NUL-terminated path)
 * is a CA bundle to trust; an empty path uses the system default trust store.
 * Returns the context token (> 0), or -1 (alloc) / -2 (bad CA file). */
CAVE_TLS_SHIM int64_t cave_tls_client_ctx(const uint8_t *ca, size_t ca_len) {
    if (cave_tls_has_inner_nul(ca, ca_len)) {
        return -2; /* not silently the system store instead (review BV) */
    }
    const SSL_METHOD *method = TLS_client_method();
    SSL_CTX *ctx = SSL_CTX_new(method);
    if (!ctx) {
        return -1;
    }
    SSL_CTX_set_min_proto_version(ctx, TLS1_2_VERSION);
    SSL_CTX_set_verify(ctx, SSL_VERIFY_PEER, 0);
    if (ca && ca[0] != 0) {
        if (SSL_CTX_load_verify_locations(ctx, (const char *)ca, 0) <= 0) {
            SSL_CTX_free(ctx);
            return -2;
        }
    } else {
        SSL_CTX_set_default_verify_paths(ctx);
    }
    return cave_tls_ctx_token(ctx);
}

/* Connect: wrap `fd` in a client SSL using `ctx`, require the peer certificate to
 * match `host` (a NUL-terminated name; also sent as SNI), and perform the handshake
 * under ONE absolute deadline of `timeout_ms`. Verification happens during the
 * handshake (SSL_VERIFY_PEER + the host check), so a trust-chain or hostname failure
 * makes SSL_connect fail. Returns the connection token (> 0), or: -1 alloc, -3
 * hostname/IP mismatch, -2 other certificate failure, -4 handshake failure
 * (including the deadline). On failure nothing is left to free; on success
 * `close_tls` it. */
CAVE_TLS_SHIM int64_t cave_tls_connect(int64_t ctx, int32_t fd, const uint8_t *host, size_t host_len, int32_t timeout_ms) {
    SSL *ssl = SSL_new((SSL_CTX *)cave_tls_ctx_slot(ctx)->p);
    if (!ssl) {
        return -1;
    }
    if (!cave_tls_attach(ssl, (int)fd)) {
        SSL_free(ssl);
        return -1;
    }
    SSL_set_hostflags(ssl, X509_CHECK_FLAG_NO_PARTIAL_WILDCARDS);
    if (!host || host[0] == 0 || cave_tls_has_inner_nul(host, host_len)) {
        /* No name to check would mean no hostname check at all, so any
         * trusted certificate would pass. An empty name matches no
         * certificate: -3, after the same non-blocking change as every
         * other failure (review BU). */
        cave_tls_set_nonblock((int)fd);
        SSL_free(ssl);
        return -3;
    }
    if (SSL_set1_host(ssl, (const char *)host) != 1) {
        /* Without the name set, nothing would be checked. */
        cave_tls_set_nonblock((int)fd);
        SSL_free(ssl);
        return -1;
    }
    /* SNI is a hint to the server, not part of the check; OpenSSL may
     * refuse it for some names, which is not an error. */
    (void)SSL_set_tlsext_host_name(ssl, (const char *)host);
    cave_tls_set_nonblock((int)fd);
    int64_t deadline = cave_tls_now_ms() + (int64_t)timeout_ms;
    int running = 1;
    int ok = 0;
    while (running) {
        ERR_clear_error();
        int r = SSL_connect(ssl);
        if (r == 1) {
            ok = 1;
            running = 0;
        } else {
            int want_close;
            if (!cave_tls_step(ssl, r, deadline, &want_close)) {
                running = 0;
            }
        }
    }
    if (!ok) {
        long vr = SSL_get_verify_result(ssl);
        int timed = cave_tls_now_ms() >= deadline;
        SSL_free(ssl);
        if (vr == X509_V_ERR_HOSTNAME_MISMATCH || vr == X509_V_ERR_IP_ADDRESS_MISMATCH) {
            /* The peer's certificate is trusted but its identity does not match
             * the expected name (a DNS name) or address (an IP literal, e.g. a
             * loopback connection whose cert names a different host). Both are the
             * same class of failure for the caller. */
            return -3;
        }
        if (vr != X509_V_OK) {
            return -2;
        }
        if (timed) {
            return -5; /* the handshake hit its absolute deadline */
        }
        return -4;
    }
    return cave_tls_conn_token(ssl);
}
