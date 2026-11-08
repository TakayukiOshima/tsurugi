/* Tsurugi 版と同じアルゴリズム：SipHash-1-3 ＋ 開番地法・線形探索 */
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#define ROTL(x,b) (uint64_t)(((x) << (b)) | ((x) >> (64 - (b))))
static uint64_t sip13(uint64_t m) {
    uint64_t k0 = 0x0706050403020100ULL, k1 = 0x0f0e0d0c0b0a0908ULL;
    uint64_t v0 = k0 ^ 0x736f6d6570736575ULL, v1 = k1 ^ 0x646f72616e646f6dULL, v2 = k0 ^ 0x6c7967656e657261ULL, v3 = k1 ^ 0x7465646279746573ULL;
#define ROUND v0+=v1; v1=ROTL(v1,13); v1^=v0; v0=ROTL(v0,32); v2+=v3; v3=ROTL(v3,16); v3^=v2; v0+=v3; v3=ROTL(v3,21); v3^=v0; v2+=v1; v1=ROTL(v1,17); v1^=v2; v2=ROTL(v2,32);
    v3 ^= m; ROUND; v0 ^= m;
    uint64_t b = ((uint64_t)8) << 56; v3 ^= b; ROUND; v0 ^= b;
    v2 ^= 0xff; ROUND; ROUND; ROUND;
    return v0 ^ v1 ^ v2 ^ v3;
}
typedef struct { uint8_t full; uint64_t k, v; } Slot;
static Slot *slots; static size_t cap, len;
static void insert(uint64_t k, uint64_t v);
static void grow(void) {
    Slot *old = slots; size_t oc = cap;
    cap = cap ? cap * 2 : 8; slots = calloc(cap, sizeof(Slot)); len = 0;
    for (size_t i = 0; i < oc; i++) if (old[i].full) insert(old[i].k, old[i].v);
    free(old);
}
static void insert(uint64_t k, uint64_t v) {
    if ((len + 1) * 4 > cap * 3) grow();
    size_t i = sip13(k) % cap;
    while (slots[i].full) { if (slots[i].k == k) { slots[i].v = v; return; } i = (i + 1) % cap; }
    slots[i].full = 1; slots[i].k = k; slots[i].v = v; len++;
}
static int contains(uint64_t k) {
    size_t i = sip13(k) % cap;
    while (slots[i].full) { if (slots[i].k == k) return 1; i = (i + 1) % cap; }
    return 0;
}
int main(void) {
    for (uint64_t i = 0; i < 1000000; i++) insert(i * 2654435761ULL % 1000003, i);
    uint64_t hits = 0;
    for (uint64_t k = 0; k < 2000000; k++) hits += contains(k);
    size_t sl = 0, sc = 0; char *s = NULL;
    for (int j = 0; j < 200000; j++) { if (sl + 2 > sc) { sc = sc ? sc * 2 : 4; s = realloc(s, sc); } memcpy(s + sl, "ab", 2); sl += 2; }
    printf("%zu %llu %zu\n", len, (unsigned long long)hits, sl);
    return 0;
}
