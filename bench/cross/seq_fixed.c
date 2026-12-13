/* Separate result (backend comparison): a fixed-size short-lived allocation.
   Handwritten C equivalent of bench/cases/dead_temporary_used.cave — a 3-element
   growable vector rebuilt and freed every inner iteration, its contents summed.
   Because the size is fixed and the values are compile-time derivable, a strong
   optimizer can scalar-replace the allocation away entirely (and even close-form
   the sum). The point of the comparison is that Cave's emitted sequence runtime
   is or isn't eligible for the same elimination under each host compiler. */
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
typedef struct { int32_t *data; int32_t len, cap; } vec;
static void push(vec *v, int32_t x) {
    if (v->len == v->cap) {
        v->cap = v->cap ? v->cap * 2 : 4;
        v->data = (int32_t *)realloc(v->data, (size_t)v->cap * sizeof(int32_t));
    }
    v->data[v->len++] = x;
}
int main(void) {
    uint32_t acc = 0;
    for (int i = 0; i < 2000; i++) {
        for (int j = 0; j < 1000; j++) {
            vec t = {0, 0, 0};
            push(&t, j); push(&t, j + 1); push(&t, j + 2);
            acc += (uint32_t)t.data[0] + (uint32_t)t.data[1] + (uint32_t)t.data[2];
            free(t.data);
        }
    }
    printf("%d\n", (int32_t)acc);
    return 0;
}
