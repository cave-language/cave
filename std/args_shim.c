/* Command-line argument shim for the built-in `args` module (ADR 0031).
 *
 * The generated `main` publishes argc/argv into the file-scope globals
 * `cave_argc`/`cave_argv` (emitted by the C backend when the `args` module is
 * used); this shim, appended to the same translation unit, reads them. Arguments
 * are exposed as raw bytes — argv need not be valid UTF-8 — and Cave copies an
 * argument into an owned buffer byte by byte (`args::get`). A `str` path is
 * obtained only after an explicit UTF-8 check on the Cave side. */
#ifndef CAVE_ARGS_SHIM
#define CAVE_ARGS_SHIM __attribute__((weak))
#endif

#include <stdint.h>

extern int cave_argc;
extern char **cave_argv;

/* argc. */
CAVE_ARGS_SHIM int32_t cave_args_count(void) {
    return (int32_t)cave_argc;
}

/* Length in bytes of argv[i], or -1 if i is out of range. */
CAVE_ARGS_SHIM int64_t cave_args_len(int32_t i) {
    if (i < 0 || i >= cave_argc) return -1;
    const char *s = cave_argv[i];
    int64_t n = 0;
    while (s[n] != 0) n++;
    return n;
}

/* The j-th byte of argv[i] as an unsigned value (0..255), or -1 if i or j is
 * out of range. */
CAVE_ARGS_SHIM int32_t cave_args_byte(int32_t i, int64_t j) {
    if (i < 0 || i >= cave_argc) return -1;
    const char *s = cave_argv[i];
    int64_t n = 0;
    while (s[n] != 0) n++;
    if (j < 0 || j >= n) return -1;
    return (int32_t)(unsigned char)s[j];
}
