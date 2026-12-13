/* C shim for the built-in `fs` module (ADR 0026).
 *
 * Every libc call the `fs` module makes is routed through a `cave_fs_*`
 * function here. Because this file includes the real system headers, each call
 * below is type-checked by the C compiler against libc's *actual* declaration
 * — so a mismatch (wrong width, signedness, pointer type, or `open`'s variadic
 * shape) is a compile error, not a silent ABI bug. Cave emits prototypes only
 * for these fixed-width `cave_fs_*` symbols; it never emits a prototype for a
 * libc symbol directly. The fixed-width types (`int32_t`/`int64_t`/`size_t`)
 * are unambiguous across the two translation sites, and the FFI target
 * assertions in the generated program pin `size_t`/`ssize_t`/`off_t` to 8 bytes.
 *
 * `_POSIX_C_SOURCE` is defined at the very top of the generated translation
 * unit (before any system header) by the C backend whenever a program crosses
 * the FFI boundary, so the POSIX declarations below are in scope.
 *
 * Open functions (ADR 0026/0027) call libc `open` through its real variadic
 * declaration in `<fcntl.h>`. On failure they capture `errno` *immediately*
 * (before any other call can clobber it) and encode it into the single return
 * value: a non-negative result is the descriptor; a negative result is
 * `-errno`. Descriptors and `errno` are both small, so this fits in `int32_t`
 * and the sign cleanly separates the two (POSIX sets `errno` to a positive
 * value on error), letting one call carry both without an out-parameter.
 */
#include <fcntl.h>
#include <unistd.h>
#include <sys/types.h>
#include <sys/stat.h>
#include <errno.h>
#include <signal.h>
#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <limits.h>
#include <stdio.h>

/* The shim functions are *weak* default definitions: a program may override any
 * one by linking a strong symbol of the same name (e.g. a test fixture that
 * replaces `cave_fs_close` to count close calls, ADR 0028). With no override,
 * these definitions are used. */
#define CAVE_FS_SHIM __attribute__((weak))

/* Open `path` read-only. Returns the descriptor (>= 0), or `-errno` (< 0). */
CAVE_FS_SHIM int32_t cave_fs_open_rdonly(const uint8_t *path, size_t path_len) {
    (void)path_len; /* the Cave wrapper NUL-terminates `path` */
    int fd = open((const char *)path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) {
        return (int32_t)-errno;
    }
    return (int32_t)fd;
}

/* Open `path` read-only, accepting a regular file only. The open is
 * nonblocking (`O_NONBLOCK`) so a FIFO without a writer cannot hang, and the
 * opened handle is `fstat`ed (no path race): anything but a regular file is
 * closed and rejected before any read. Returns the descriptor (>= 0), `-errno`
 * on open failure, `-EISDIR` for a directory, or `-ENODEV` for any other
 * non-regular object. */
CAVE_FS_SHIM int32_t cave_fs_open_regular(const uint8_t *path, size_t path_len) {
    (void)path_len;
    int fd = open((const char *)path, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    if (fd < 0) {
        return (int32_t)-errno;
    }
    struct stat st;
    if (fstat(fd, &st) != 0) {
        int e = errno;
        close(fd);
        return (int32_t)-e;
    }
    if (!S_ISREG(st.st_mode)) {
        int rc = S_ISDIR(st.st_mode) ? EISDIR : ENODEV;
        close(fd);
        return (int32_t)-rc;
    }
    return (int32_t)fd;
}

/* Precheck the observed target, then validate the opened descriptor too.
 * The precheck is not a confinement guarantee: a replacement may be opened. */
CAVE_FS_SHIM int32_t cave_fs_open_regular_bytes(const uint8_t *path, size_t path_len) {
    (void)path_len;
    struct stat st;
    if (stat((const char *)path, &st) != 0) {
        int e = errno;
        return (int32_t)-e;
    }
    if (!S_ISREG(st.st_mode)) {
        return (int32_t)-(S_ISDIR(st.st_mode) ? EISDIR : ENODEV);
    }
    int fd = open((const char *)path, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    if (fd < 0) {
        int e = errno;
        return (int32_t)-e;
    }
    if (fstat(fd, &st) != 0) {
        int e = errno;
        (void)close(fd);
        return (int32_t)-e;
    }
    if (!S_ISREG(st.st_mode)) {
        int e = S_ISDIR(st.st_mode) ? EISDIR : ENODEV;
        (void)close(fd);
        return (int32_t)-e;
    }
    return (int32_t)fd;
}

/* Exclusively create `path` for writing (`O_CREAT | O_EXCL`): fails with
 * `-EEXIST` if it already exists, leaving the existing file untouched. Returns
 * a writable descriptor (>= 0) or `-errno` (< 0). Mode 0644 (flags/modes are a
 * later slice). */
CAVE_FS_SHIM int32_t cave_fs_create_excl(const uint8_t *path, size_t path_len) {
    (void)path_len;
    int fd = open((const char *)path, O_WRONLY | O_CREAT | O_EXCL | O_NOCTTY | O_CLOEXEC, 0644);
    if (fd < 0) {
        return (int32_t)-errno;
    }
    return (int32_t)fd;
}

/* Open `path` for appending, creating it if missing (ADR 0163). Exactly
 * `cave_fs_create_trunc` without the truncation and with `O_APPEND`: only a
 * regular file is accepted (a FIFO, device or terminal is `-ENODEV`, a
 * directory `-EISDIR`), and nothing is written before that check. */
CAVE_FS_SHIM int32_t cave_fs_open_append(const uint8_t *path, size_t path_len) {
    (void)path_len;
    int fd = open((const char *)path, O_WRONLY | O_APPEND | O_CREAT | O_NONBLOCK | O_NOCTTY | O_CLOEXEC, 0644);
    if (fd < 0) {
        return (int32_t)-errno;
    }
    struct stat st;
    if (fstat(fd, &st) != 0) {
        int e = errno;
        (void)close(fd);
        return (int32_t)-e;
    }
    if (!S_ISREG(st.st_mode)) {
        int e = S_ISDIR(st.st_mode) ? EISDIR : ENODEV;
        (void)close(fd);
        return (int32_t)-e;
    }
    int fl = fcntl(fd, F_GETFL);
    if (fl < 0 || fcntl(fd, F_SETFL, fl & ~O_NONBLOCK) != 0) {
        int e = errno;
        (void)close(fd);
        return (int32_t)-e;
    }
    return (int32_t)fd;
}

/* Create `path`, or truncate it if it exists, for writing (ADR 0141). Only a
 * regular file is truncated: the open has no `O_TRUNC`, so a FIFO, device or
 * terminal is refused by the `fstat` check (`-ENODEV`; a directory fails the
 * open with `-EISDIR`) before anything is changed, and `ftruncate` runs only
 * on a regular file. `O_NONBLOCK` keeps the open from waiting on a FIFO with no
 * reader (`-ENXIO`); it is cleared afterwards. Symbolic links are followed, as
 * with the shell's `>`; the check is not a confinement guarantee (a path may be
 * replaced between calls). Mode 0644 for a new file; close-on-exec. Returns a
 * writable descriptor (>= 0) or `-errno` (< 0). */
CAVE_FS_SHIM int32_t cave_fs_create_trunc(const uint8_t *path, size_t path_len) {
    (void)path_len;
    int fd = open((const char *)path, O_WRONLY | O_CREAT | O_NONBLOCK | O_NOCTTY | O_CLOEXEC, 0644);
    if (fd < 0) {
        return (int32_t)-errno;
    }
    struct stat st;
    if (fstat(fd, &st) != 0) {
        int e = errno;
        (void)close(fd);
        return (int32_t)-e;
    }
    if (!S_ISREG(st.st_mode)) {
        int e = S_ISDIR(st.st_mode) ? EISDIR : ENODEV;
        (void)close(fd);
        return (int32_t)-e;
    }
    if (ftruncate(fd, 0) != 0) {
        int e = errno;
        (void)close(fd);
        return (int32_t)-e;
    }
    int fl = fcntl(fd, F_GETFL);
    if (fl < 0 || fcntl(fd, F_SETFL, fl & ~O_NONBLOCK) != 0) {
        int e = errno;
        (void)close(fd);
        return (int32_t)-e;
    }
    return (int32_t)fd;
}

CAVE_FS_SHIM int64_t cave_fs_read(int32_t fd, uint8_t *buf, size_t len) {
    return (int64_t)read(fd, buf, len);
}

/* `print` writes through C stdio, which buffers stdout; a raw `write`, a
 * spawned child or a forked copy would otherwise overtake (or, for fork,
 * duplicate) output the program printed earlier. Flushing first keeps output
 * in program order. With nothing buffered it costs no syscall. */
CAVE_FS_SHIM int64_t cave_fs_write(int32_t fd, const uint8_t *buf, size_t len) {
    fflush(stdout);
    return (int64_t)write(fd, buf, len);
}

/* Opt-in write-failure reporting (A2). Like `cave_fs_write` but returns the
 * byte count (>= 0) or `-errno` (< 0), capturing `errno` immediately, so a CLI
 * can tell a closed pipe (-EPIPE) from the file-size limit (-EFBIG). */
CAVE_FS_SHIM int64_t cave_fs_write_status(int32_t fd, const uint8_t *buf, size_t len) {
    fflush(stdout); /* program order, as in `cave_fs_write` */
    ssize_t n = write(fd, buf, len);
    if (n < 0) {
        return (int64_t)-errno;
    }
    return (int64_t)n;
}

/* Ignore SIGPIPE and SIGXFSZ process-wide so a write to a closed pipe or past
 * the RLIMIT_FSIZE limit fails with EPIPE/EFBIG instead of killing the process.
 * Idempotent. Returns 0 only if BOTH dispositions were installed, otherwise
 * `-errno` of the first failure (a disposition already changed is not rolled
 * back). Never called implicitly: callers keep the default signal behavior
 * unless they opt in. */
CAVE_FS_SHIM int32_t cave_fs_ignore_write_signals(void) {
    const int sigs[2] = {SIGPIPE, SIGXFSZ};
    for (int i = 0; i < 2; i++) {
        struct sigaction sa;
        memset(&sa, 0, sizeof sa);
        sa.sa_handler = SIG_IGN;
        sigemptyset(&sa.sa_mask);
        if (sigaction(sigs[i], &sa, NULL) != 0) {
            return (int32_t)-errno;
        }
    }
    return 0;
}

/* Owning-handle I/O (ADR 0028): the `File` crosses as a pointer to its
 * descriptor (`&File` -> `const int32_t *`), so Cave never exposes the raw
 * number for these paths. The handle is only borrowed; the pointer is not
 * retained. */
CAVE_FS_SHIM int64_t cave_fs_read_file(int32_t *fd, uint8_t *buf, size_t len) {
    return (int64_t)read(*fd, buf, len);
}

CAVE_FS_SHIM int64_t cave_fs_read_file_status(int32_t *fd, uint8_t *buf, size_t len) {
    if (len == 0) return 0;
    if (len > (size_t)SSIZE_MAX) return -(int64_t)EINVAL;
    ssize_t n = read(*fd, buf, len);
    if (n < 0) {
        int e = errno;
        return -(int64_t)e;
    }
    return (int64_t)n;
}

/* Standard input with the cause of a failure (ADR 0162): the count, 0 at end
 * of input, or -errno. Descriptor 0 is the process's, never closed here. */
CAVE_FS_SHIM int64_t cave_fs_read_stdin_status(uint8_t *buf, size_t len) {
    if (len == 0) return 0;
    if (len > (size_t)SSIZE_MAX) return -(int64_t)EINVAL;
    ssize_t n = read(0, buf, len);
    if (n < 0) {
        int e = errno;
        return -(int64_t)e;
    }
    return (int64_t)n;
}

CAVE_FS_SHIM int32_t cave_fs_is_interrupted(int32_t code) {
    return code == EINTR;
}

CAVE_FS_SHIM int64_t cave_fs_write_file(int32_t *fd, const uint8_t *buf, size_t len) {
    fflush(stdout); /* program order, as in `cave_fs_write` (a File may wrap fd 1) */
    return (int64_t)write(*fd, buf, len);
}

CAVE_FS_SHIM int64_t cave_fs_lseek(int32_t fd, int64_t offset, int32_t whence) {
    return (int64_t)lseek(fd, (off_t)offset, whence);
}

CAVE_FS_SHIM int32_t cave_fs_ftruncate(int32_t fd, int64_t length) {
    return (int32_t)ftruncate(fd, (off_t)length);
}

CAVE_FS_SHIM int32_t cave_fs_close(int32_t fd) { return (int32_t)close(fd); }
/* Like dup(2), but the copy is close-on-exec, as every descriptor `fs` creates
 * is: a child started with `proc::spawn_wait` inherits only the standard
 * streams. */
CAVE_FS_SHIM int32_t cave_fs_dup(int32_t fd) { return (int32_t)fcntl(fd, F_DUPFD_CLOEXEC, 0); }
CAVE_FS_SHIM int32_t cave_fs_fsync(int32_t fd) { return (int32_t)fsync(fd); }

/* A path from the Cave wrappers: `len` bytes ending in the terminating 0 that
 * `to_cstr` appends (an interior 0 was already refused). Anything else is
 * refused rather than read past. */
static int cave_fs_cpath_ok(const uint8_t *p, size_t len) {
    return len > 0 && p[len - 1] == 0;
}

/* rename(2) (ADR 0154): atomically replace `to` with `from` on one file system.
 * Returns 0 or -errno. */
CAVE_FS_SHIM int32_t cave_fs_rename(const uint8_t *from, size_t from_len, const uint8_t *to,
                                    size_t to_len) {
    if (!cave_fs_cpath_ok(from, from_len) || !cave_fs_cpath_ok(to, to_len)) {
        return (int32_t)-EINVAL;
    }
    if (rename((const char *)from, (const char *)to) != 0) {
        return (int32_t)-errno;
    }
    return 0;
}

/* unlink(2) (ADR 0155): remove a name that is not a directory. Returns 0 or
 * -errno (-EISDIR or -EPERM for a directory, depending on the system). */
CAVE_FS_SHIM int32_t cave_fs_remove(const uint8_t *path, size_t path_len) {
    if (!cave_fs_cpath_ok(path, path_len)) {
        return (int32_t)-EINVAL;
    }
    if (unlink((const char *)path) != 0) {
        return (int32_t)-errno;
    }
    return 0;
}

/* fsync a directory (ADR 0154), so a rename or create inside it survives a
 * crash. Returns 0 or -errno; a path that is not a directory is -ENOTDIR. */
CAVE_FS_SHIM int32_t cave_fs_sync_dir(const uint8_t *path, size_t path_len) {
    if (!cave_fs_cpath_ok(path, path_len)) {
        return (int32_t)-EINVAL;
    }
    int fd = open((const char *)path, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (fd < 0) {
        return (int32_t)-errno;
    }
    int r = fsync(fd);
    int e = errno;
    (void)close(fd);
    return r == 0 ? 0 : (int32_t)-e;
}
CAVE_FS_SHIM int32_t cave_fs_isatty(int32_t fd) { return (int32_t)isatty(fd); }

/* Resolve `path` to its canonical, symlink-free absolute form via `realpath(3)`
 * (ADR 0033). Writes up to `out_cap` bytes of the result into `out` and returns
 * the full canonical length (>= 0), or `-errno` (< 0) on failure (e.g. a
 * component does not exist). Used by Quarry for package identity, so two paths
 * that reach the same directory — including through a symlink — compare equal.
 * The result is not NUL-terminated in `out`; the caller uses the returned
 * length. */
CAVE_FS_SHIM int64_t cave_fs_realpath(const uint8_t *path, size_t path_len,
                                      uint8_t *out, size_t out_cap) {
    /* `path` is exactly `path_len` bytes from safe Cave: it need not end in a
     * 0 byte, and C must never read past it. One trailing 0 is allowed (callers
     * used to append one); a 0 anywhere else is -EINVAL, never a silent
     * truncation. The copy is terminated here. */
    size_t plen = path_len;
    if (plen > 0 && path[plen - 1] == 0) {
        plen--;
    }
    if (plen > 0 && memchr(path, 0, plen) != NULL) {
        return -(int64_t)EINVAL;
    }
    if (plen >= PATH_MAX) {
        return -(int64_t)ENAMETOOLONG;
    }
    char cpath[PATH_MAX];
    if (plen > 0) {
        memcpy(cpath, path, plen);
    }
    cpath[plen] = '\0';
    char resolved[PATH_MAX];
    if (realpath(cpath, resolved) == NULL) {
        return -(int64_t)errno;
    }
    size_t n = strlen(resolved);
    size_t m = n < out_cap ? n : out_cap;
    for (size_t i = 0; i < m; i++) {
        out[i] = (uint8_t)resolved[i];
    }
    return (int64_t)n;
}
