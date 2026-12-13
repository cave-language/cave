/* C shim for the built-in `digest` module (ADR 0099): SHA-256 and
 * HMAC-SHA-256 from OpenSSL libcrypto, the audited library Cave already uses
 * for `tls`. Nothing here implements a hash: each function is a thin,
 * header-checked call into OpenSSL (ADR 0026). Using `digest` links
 * `-lcrypto`.
 *
 * `__attribute__((weak))` mirrors the other shims so a `--link` override could
 * replace a definition (e.g. a test double).
 */
#include <openssl/evp.h>
#include <openssl/hmac.h>
#include <stdint.h>
#include <stddef.h>
#include <limits.h>

#define CAVE_DIGEST_SHIM __attribute__((weak))

/* SHA-256 of `data[0..len)` into `out[0..out_len)`. `out_len` must be exactly
 * 32. Returns 0, or -1 if OpenSSL reports a failure or `out_len` is wrong; on
 * failure `out` must not be used. */
CAVE_DIGEST_SHIM int32_t cave_digest_sha256(const uint8_t *data, size_t len, uint8_t *out,
                                            size_t out_len) {
    unsigned int written = 0;
    if (out_len != 32) {
        return -1;
    }
    if (EVP_Digest(data, len, out, &written, EVP_sha256(), NULL) != 1 || written != 32) {
        return -1;
    }
    return 0;
}

/* HMAC-SHA-256 (RFC 2104) of `data` under `key` into `out[0..out_len)`.
 * `out_len` must be exactly 32. A key longer than INT_MAX bytes is refused
 * (OpenSSL takes an `int` key length). Returns 0 or -1, as above. */
CAVE_DIGEST_SHIM int32_t cave_digest_hmac_sha256(const uint8_t *key, size_t key_len,
                                                 const uint8_t *data, size_t len, uint8_t *out,
                                                 size_t out_len) {
    unsigned int written = 0;
    static const uint8_t empty_key[1] = {0};
    if (out_len != 32 || key_len > (size_t)INT_MAX) {
        return -1;
    }
    /* OpenSSL treats a NULL key with length 0 as "reuse the previous key";
     * pass a real pointer so an empty key is an empty key. */
    const void *k = key_len == 0 ? (const void *)empty_key : (const void *)key;
    if (HMAC(EVP_sha256(), k, (int)key_len, data, len, out, &written) == NULL ||
        written != 32) {
        return -1;
    }
    return 0;
}
