/* C shim for the built-in `term` module (ADR 0055): narrow terminal primitives for
 * a TUI — raw mode, terminal size, key input with a timeout, and raw stdout writes.
 *
 * Every call is routed through a `cave_term_*` function here, type-checked against
 * the real <termios.h>/<sys/ioctl.h>/<poll.h> declarations (ADR 0026). No external
 * library is linked (all libc), so unlike `http`/`sqlite` using `term` adds no `-l`
 * flag. The binding is single-threaded by contract; the saved termios lives in a
 * single static (one controlling terminal per process).
 *
 * `__attribute__((weak))` mirrors fs/net so a `--link` override could replace a
 * definition (e.g. a test double).
 */
#include <termios.h>
#include <unistd.h>
#include <sys/ioctl.h>
#include <poll.h>
#include <errno.h>
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>

#define CAVE_TERM_SHIM __attribute__((weak))

static struct termios cave_term_saved;
static int cave_term_saved_valid = 0;

/* Enter raw mode on stdin (fd 0), saving the prior settings. Returns 0 or -errno. */
CAVE_TERM_SHIM int32_t cave_term_raw_enable(void) {
    struct termios t;
    if (tcgetattr(STDIN_FILENO, &t) < 0) {
        return (int32_t)-errno;
    }
    cave_term_saved = t;
    cave_term_saved_valid = 1;
    struct termios raw = t;
    cfmakeraw(&raw);
    if (tcsetattr(STDIN_FILENO, TCSAFLUSH, &raw) < 0) {
        return (int32_t)-errno;
    }
    return 0;
}

/* Restore the saved terminal settings. Returns 0 (also if never enabled) or -errno. */
CAVE_TERM_SHIM int32_t cave_term_raw_restore(void) {
    if (!cave_term_saved_valid) {
        return 0;
    }
    if (tcsetattr(STDIN_FILENO, TCSAFLUSH, &cave_term_saved) < 0) {
        return (int32_t)-errno;
    }
    return 0;
}

/* The terminal size packed as rows*65536 + cols (ioctl TIOCGWINSZ on fd 1), or -1
 * if unavailable (e.g. not a tty). */
CAVE_TERM_SHIM int64_t cave_term_size(void) {
    struct winsize ws;
    if (ioctl(STDOUT_FILENO, TIOCGWINSZ, &ws) < 0) {
        return (int64_t)-1;
    }
    return (int64_t)ws.ws_row * 65536 + (int64_t)ws.ws_col;
}

/* Wait up to timeout_ms for a key on stdin. Returns the byte (0..255), -1 timeout,
 * -2 end-of-input, or -3 error. timeout_ms < 0 blocks indefinitely. */
CAVE_TERM_SHIM int32_t cave_term_read_key(int32_t timeout_ms) {
    struct pollfd p;
    p.fd = STDIN_FILENO;
    p.events = POLLIN;
    int r;
    do {
        r = poll(&p, 1, timeout_ms);
    } while (r < 0 && errno == EINTR);
    if (r < 0) {
        return (int32_t)-3;
    }
    if (r == 0) {
        return (int32_t)-1;
    }
    unsigned char c;
    ssize_t n;
    do {
        n = read(STDIN_FILENO, &c, 1);
    } while (n < 0 && errno == EINTR);
    if (n == 0) {
        return (int32_t)-2;
    }
    if (n < 0) {
        return (int32_t)-3;
    }
    return (int32_t)c;
}

/* Write every byte of buf to stdout (fd 1), looping over partial writes. Returns 0
 * or -1 on error. */
CAVE_TERM_SHIM int32_t cave_term_write(const uint8_t *buf, size_t len) {
    fflush(stdout); /* keep earlier `print` output first (see fs_shim.c) */
    size_t off = 0;
    while (off < len) {
        ssize_t w = write(STDOUT_FILENO, buf + off, len - off);
        if (w < 0) {
            if (errno == EINTR) {
                continue;
            }
            return (int32_t)-1;
        }
        if (w == 0) {
            return (int32_t)-1;
        }
        off += (size_t)w;
    }
    return 0;
}
