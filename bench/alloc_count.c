/* Allocator-call counter for the Cave heap-vs-data-stack comparison harness
 * (ADR 0014 §11). Link with `-Wl,--wrap=malloc,--wrap=realloc,--wrap=free`
 * alongside a `cave build --emit-c` output to count real allocator calls.
 * Reports to stderr at exit. Not part of the compiler; a measurement tool. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

extern void *__real_malloc(size_t);
extern void *__real_realloc(void *, size_t);
extern void __real_free(void *);

static uint64_t n_malloc = 0, n_realloc = 0, n_free = 0, bytes_req = 0;
static int reporting = 0;

void *__wrap_malloc(size_t n) {
    if (!reporting) { n_malloc++; bytes_req += n; }
    return __real_malloc(n);
}
void *__wrap_realloc(void *p, size_t n) {
    if (!reporting) { n_realloc++; bytes_req += n; }
    return __real_realloc(p, n);
}
void __wrap_free(void *p) {
    if (!reporting && p) n_free++;
    __real_free(p);
}

__attribute__((destructor)) static void cave_alloc_report(void) {
    reporting = 1;
    fprintf(stderr,
            "[alloc] malloc=%llu realloc=%llu free=%llu allocator_calls=%llu bytes_requested=%llu\n",
            (unsigned long long)n_malloc, (unsigned long long)n_realloc,
            (unsigned long long)n_free,
            (unsigned long long)(n_malloc + n_realloc + n_free),
            (unsigned long long)bytes_req);
}
