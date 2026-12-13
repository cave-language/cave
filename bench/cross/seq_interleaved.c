/* W3: two long-lived growable vectors grown interleaved (3,000,000 pushes each). */
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
typedef struct { int32_t *data; size_t len, cap; } vec;
static void push(vec *v, int32_t x) {
    if (v->len == v->cap) {
        v->cap = v->cap ? v->cap * 2 : 4;
        v->data = (int32_t *)realloc(v->data, v->cap * sizeof(int32_t));
    }
    v->data[v->len++] = x;
}
int main(void) {
    vec a = {0}, b = {0};
    for (int32_t i = 0; i < 3000000; i++) { push(&a, i); push(&b, -i); }
    printf("%d\n", a.data[2999999] + b.data[2999999]);
    printf("%d\n", a.data[0] + b.data[0]);
    free(a.data); free(b.data);
    return 0;
}
