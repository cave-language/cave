/* W1: serial multiplicative recurrence. uint32_t gives defined wraparound;
   reinterpret as int32_t for output, matching Cave's two's-complement i32. */
#include <stdio.h>
#include <stdint.h>
int main(void) {
    uint32_t acc = 1;
    for (uint32_t i = 0; i < 120000000u; i++) {
        acc = acc * 1000003u + i + 7u;
    }
    printf("%d\n", (int32_t)acc);
    return 0;
}
