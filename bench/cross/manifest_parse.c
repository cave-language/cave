/* W4: small manifest parser. Same single-pass "dep:"-prefix state machine. */
#include <stdio.h>
#include <stdint.h>
#include <string.h>
static int32_t parse_once(const char *m, size_t n) {
    uint32_t acc = 0;
    int col = 0, matchpre = 1; int32_t linelen = 0;
    for (size_t i = 0; i < n; i++) {
        unsigned char b = (unsigned char)m[i];
        if (b == 10) {
            if (matchpre && col >= 4) acc += (uint32_t)linelen;
            col = 0; matchpre = 1; linelen = 0;
        } else {
            if (col == 0 && b != 100) matchpre = 0;
            if (col == 1 && b != 101) matchpre = 0;
            if (col == 2 && b != 112) matchpre = 0;
            if (col == 3 && b != 58) matchpre = 0;
            col++; linelen++;
        }
    }
    if (matchpre && col >= 4) acc += (uint32_t)linelen;
    return (int32_t)acc;
}
int main(void) {
    const char *manifest = "entry:src/main.cave\ndep:greet=../greet/src\ndep:format=../fmt/src\ndep:leaf=../leaf/src\ndep:net=../net/src\ndep:json=../json/src\nother:ignored\ndep:time=../time/src";
    size_t n = strlen(manifest);
    uint32_t acc = 0;
    for (int r = 0; r < 1000000; r++) acc += (uint32_t)parse_once(manifest, n);
    printf("%d\n", (int32_t)acc);
    return 0;
}
