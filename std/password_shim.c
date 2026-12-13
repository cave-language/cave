/* C shim for the built-in `password` module (ADR 0102): Argon2id (RFC 9106)
 * from OpenSSL libcrypto's EVP_KDF "ARGON2ID", the audited library Cave
 * already uses for `tls` and `digest`. Nothing here implements Argon2: this is
 * a thin, header-checked call into OpenSSL (ADR 0026, CLAUDE.md §8). The PHC
 * string format, parameter bounds and constant-time comparison live in
 * std/password.cave. Using `password` links `-lcrypto`.
 *
 * OpenSSL gained Argon2 in 3.2; building against an older OpenSSL fails here,
 * with this message, rather than silently using a weaker KDF (ADR 0098).
 *
 * `__attribute__((weak))` mirrors the other shims so a `--link` override can
 * replace a definition (e.g. a test double).
 */
#include <openssl/opensslv.h>
#if OPENSSL_VERSION_NUMBER < 0x30200000L
#error "the Cave `password` module needs OpenSSL 3.2 or later (Argon2id via EVP_KDF)"
#endif
#include <openssl/core_names.h>
#include <openssl/kdf.h>
#include <openssl/params.h>
#include <stddef.h>
#include <stdint.h>

#define CAVE_PASSWORD_SHIM __attribute__((weak))

/* Argon2id of `pw[0..pw_len)` with `salt[0..salt_len)`, `iterations` passes,
 * `memory_kib` KiB and `lanes` lanes, computed single-threaded, into
 * `out[0..out_len)`. The caller (std/password.cave) has already bounded every
 * parameter. Returns 0; -1 on an OpenSSL failure or a parameter it refuses;
 * -2 if this OpenSSL has no ARGON2ID KDF available at run time (e.g. a
 * provider configuration without it). On failure `out` must not be used. */
CAVE_PASSWORD_SHIM int32_t cave_password_argon2id(const uint8_t *pw, size_t pw_len,
                                                  const uint8_t *salt, size_t salt_len,
                                                  int32_t iterations, int32_t memory_kib,
                                                  int32_t lanes, uint8_t *out,
                                                  size_t out_len) {
    static const uint8_t empty[1] = {0};
    if (iterations < 1 || memory_kib < 1 || lanes < 1 || out_len == 0) {
        return -1;
    }
    EVP_KDF *kdf = EVP_KDF_fetch(NULL, "ARGON2ID", NULL);
    if (kdf == NULL) {
        return -2;
    }
    EVP_KDF_CTX *ctx = EVP_KDF_CTX_new(kdf);
    EVP_KDF_free(kdf);
    if (ctx == NULL) {
        return -1;
    }
    uint32_t t = (uint32_t)iterations;
    uint32_t m = (uint32_t)memory_kib;
    uint32_t l = (uint32_t)lanes;
    uint32_t threads = 1;
    OSSL_PARAM params[] = {
        OSSL_PARAM_octet_string(OSSL_KDF_PARAM_PASSWORD,
                                (void *)(pw_len == 0 ? empty : pw), pw_len),
        OSSL_PARAM_octet_string(OSSL_KDF_PARAM_SALT,
                                (void *)(salt_len == 0 ? empty : salt), salt_len),
        OSSL_PARAM_uint32(OSSL_KDF_PARAM_ITER, &t),
        OSSL_PARAM_uint32(OSSL_KDF_PARAM_ARGON2_MEMCOST, &m),
        OSSL_PARAM_uint32(OSSL_KDF_PARAM_ARGON2_LANES, &l),
        OSSL_PARAM_uint32(OSSL_KDF_PARAM_THREADS, &threads),
        OSSL_PARAM_END,
    };
    int ok = EVP_KDF_derive(ctx, out, out_len, params);
    EVP_KDF_CTX_free(ctx);
    return ok > 0 ? 0 : -1;
}
