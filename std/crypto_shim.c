/* C shim for the built-in `crypto` module (ADR 0097): operating-system random
 * bytes and a constant-time byte comparison, the first prerequisites for
 * sessions, CSRF tokens and authentication (docs/ai/SECURITY.md).
 *
 * Every call is routed through a `cave_crypto_*` function, type-checked against
 * the real <sys/random.h> declaration (ADR 0026). No external library is
 * linked: `getrandom(2)` is a Linux system call exposed by glibc (>= 2.25) and
 * musl, so using `crypto` adds no `-l` flag. Nothing here implements a cipher,
 * hash or key-derivation function; those will come from an established, audited
 * library behind this same boundary (CLAUDE.md §8).
 *
 * `__attribute__((weak))` mirrors the other shims so a `--link` override could
 * replace a definition (e.g. a test double).
 */
#include <sys/random.h>
#include <errno.h>
#include <stdint.h>
#include <stddef.h>

#define CAVE_CRYPTO_SHIM __attribute__((weak))

/* Fill `buf[0..len)` with bytes from the kernel's cryptographically secure
 * random source. `getrandom` with flags 0 blocks until that source has been
 * initialized and never returns predictable output. A call may return fewer
 * bytes than requested, or be interrupted by a signal (EINTR); both are
 * retried, so on success every byte has been written. Returns 0, or `-errno`
 * of the failure (e.g. -ENOSYS on a kernel without the system call); on
 * failure the buffer's contents are unspecified and must not be used. */
CAVE_CRYPTO_SHIM int32_t cave_crypto_fill_random(uint8_t *buf, size_t len) {
    size_t done = 0;
    while (done < len) {
        ssize_t n = getrandom(buf + done, len - done, 0);
        if (n < 0) {
            if (errno == EINTR) {
                continue;
            }
            return (int32_t)-errno;
        }
        done += (size_t)n;
    }
    return 0;
}

/* Compare two byte buffers without an early exit on the first difference, so
 * the running time depends only on the length, not on where (or whether) the
 * contents differ. Lengths are not treated as secret: different lengths return
 * 0 immediately. The accumulator is `volatile` so the compiler cannot turn the
 * loop back into an early-exit comparison. Returns 1 when equal, else 0. */
CAVE_CRYPTO_SHIM int32_t cave_crypto_equal(const uint8_t *a, size_t alen, const uint8_t *b,
                                           size_t blen) {
    if (alen != blen) {
        return 0;
    }
    volatile uint8_t diff = 0;
    for (size_t i = 0; i < alen; i++) {
        diff |= (uint8_t)(a[i] ^ b[i]);
    }
    return diff == 0 ? 1 : 0;
}
