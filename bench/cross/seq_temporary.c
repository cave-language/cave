/* W2: short-lived growable vector, runtime-variable length (1..7), contents
   depend on the running accumulator — cannot be scalar-replaced. */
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
            int32_t m = (j % 7) + 1;
            for (int32_t k = 0; k < m; k++) push(&t, (int32_t)acc + k);
            uint32_t s = 0;
            for (int32_t p = 0; p < t.len; p++) s += (uint32_t)t.data[p];
            acc += s;
            free(t.data);
        }
    }
    printf("%d\n", (int32_t)acc);
    return 0;
}
