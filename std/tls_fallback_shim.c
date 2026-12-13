/* TLS transport fallback stubs (ADR 0060). Granite's connection I/O references
 * `cave_tls_recv`/`cave_tls_send` so it can dispatch read/write to TLS without
 * importing the `tls` module (which would force libssl onto every Granite program).
 * The real implementations live in the `tls` module's shim (std/tls_shim.c), linked
 * only when a program uses TLS. When a program uses the `net` transport but NOT
 * `tls`, the driver appends THESE stubs instead, so the references resolve and a
 * plaintext Granite program needs no TLS library. They return -1 and are never
 * called, since a plaintext connection's TLS handle is 0. (Appended only in the
 * no-TLS case, so there is no clash with the strong definitions in tls_shim.c —
 * everything is one translation unit.) */
#include <stdint.h>
#include <stddef.h>

int64_t cave_tls_recv(int64_t ssl, uint8_t *buf, size_t len, int32_t timeout_ms) {
    (void)ssl;
    (void)buf;
    (void)len;
    (void)timeout_ms;
    return -1;
}

int64_t cave_tls_send(int64_t ssl, const uint8_t *buf, size_t len, int32_t off, int32_t n, int32_t timeout_ms) {
    (void)ssl;
    (void)buf;
    (void)len;
    (void)off;
    (void)n;
    (void)timeout_ms;
    return -1;
}
