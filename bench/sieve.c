#include <stdio.h>
#include <stdlib.h>
#include <stdbool.h>
int main(void) {
    size_t n = 20000000;
    bool *is = malloc(n + 1);
    for (size_t i = 0; i <= n; i++) is[i] = true;
    is[0] = is[1] = false;
    for (size_t i = 2; i * i <= n; i++)
        if (is[i]) for (size_t j = i * i; j <= n; j += i) is[j] = false;
    unsigned long long count = 0;
    for (size_t k = 0; k <= n; k++) if (is[k]) count++;
    printf("%llu\n", count);
    free(is);
    return 0;
}
