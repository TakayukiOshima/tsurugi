#include <stdint.h>
typedef struct { int32_t a, b; } I2;
typedef struct { int64_t a, b; } P;
typedef struct { int64_t i; double d; } M;
typedef struct { double d; int32_t i; } M2;
typedef struct { float x, y; } F2;
typedef struct { float x, y, z; } F3;
typedef struct { double x, y; } D2;
typedef struct { int64_t a, b, c; double d; } Big;
typedef struct { uint8_t a; uint16_t b; } Small;
typedef struct { float f; int32_t i; } FI;

I2 i2_swap(I2 v) { I2 r = { v.b * 10, v.a * 10 }; return r; }
P p_add(P x, P y) { P r = { x.a + y.a, x.b + y.b }; return r; }
M m_mix(M m, double k) { M r = { m.i * 2, m.d * k }; return r; }
M2 m2_mix(M2 m) { M2 r = { m.d + m.i, m.i + 1 }; return r; }
F2 f2_scale(F2 v, float k) { F2 r = { v.x * k, v.y * k }; return r; }
F3 f3_cross(F3 a, F3 b) { F3 r = { a.y*b.z - a.z*b.y, a.z*b.x - a.x*b.z, a.x*b.y - a.y*b.x }; return r; }
D2 d2_rot(D2 v) { D2 r = { -v.y, v.x }; return r; }
Big big_make(int64_t s) { Big r = { s, s + 1, s + 2, s * 0.5 }; return r; }
int64_t big_sum(Big b) { return b.a + b.b + b.c + (int64_t)b.d; }
Big big_twice(Big b, int32_t k) { Big r = { b.a * k, b.b * k, b.c * k, b.d * k }; return r; }
Small small_inc(Small s) { Small r = { s.a + 1, s.b + 1000 }; return r; }
FI fi_mix(FI v) { FI r = { v.f * 2.0f, v.i - 1 }; return r; }
/* 汎用レジスタが残り 1 本のとき、P はスタックに回る */
int64_t gpr_spill(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, P p, int64_t f) { return a + b + c + d + e + p.a * 100 + p.b * 1000 + f * 10000; }
/* XMM が残り 1 本のとき、D2 はスタックに回る */
double sse_spill(double a, double b, double c, double d, double e, double f, double g, D2 v, double h) { return a + b + c + d + e + f + g + v.x * 100 + v.y * 1000 + h * 10000; }
/* Tsurugi の関数を値渡しで呼び返す */
M call_m(M (*cb)(M, int64_t), M m) { return cb(m, 3); }
Big call_big(Big (*cb)(Big, D2), Big b) { D2 v = { 1.5, 2.5 }; return cb(b, v); }
F2 call_f2(F2 (*cb)(F2), F2 v) { return cb(v); }
/* Tsurugi が公開する関数を呼ぶ */
D2 tsr_scale(D2 v, double k);
double use_export(void) { D2 v = { 2.0, 3.0 }; D2 r = tsr_scale(v, 4.0); return r.x + r.y; }
/* AArch64（AAPCS64）で扱いの分かれる形：4 要素の HFA（32 バイトでもレジスタ）、12 バイトの構造体、
 * 汎用レジスタが 1 本だけ残るときの 16 バイトの構造体（全体がスタックへ） */
typedef struct { double a, b, c, d; } D4;
typedef struct { float a, b, c, d; } F4;
typedef struct { int32_t a, b, c; } I3;
D4 d4_rev(D4 v) { D4 r = { v.d, v.c, v.b, v.a }; return r; }
F4 f4_add(F4 x, F4 y) { F4 r = { x.a + y.a, x.b + y.b, x.c + y.c, x.d + y.d }; return r; }
I3 i3_rot(I3 v) { I3 r = { v.b, v.c, v.a }; return r; }
int64_t gpr_spill7(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, int64_t f, int64_t g, P p, int64_t h) { return a + b + c + d + e + f + g + p.a * 100 + p.b * 1000 + h * 10000; }
D4 call_d4(D4 (*cb)(D4, F4), D4 v) { F4 f = { 1, 2, 3, 4 }; return cb(v, f); }
/* RISC-V（LP64D）：32 ビットの整数は符号の有無によらず符号拡張して渡す。浮動小数点レジスタが残り 1 本のとき、
 * FI（float と int）はそれと汎用レジスタで渡し、続く D2 は汎用レジスタ 2 本で渡す */
int32_t u32_is_max(uint32_t x) { return x == 0xFFFFFFFFu; }
double fpr_last(double a, double b, double c, double d, double e, double f, double g, FI v, D2 w) { return a + b + c + d + e + f + g + v.f * 100 + v.i * 1000 + w.x * 10000 + w.y * 100000; }
M2 call_m2(M2 (*cb)(M2, FI), M2 m) { FI f = { 0.5f, 7 }; return cb(m, f); }
/* 判別値を明示した @repr(C) の列挙型（§3.4.1）：C の enum と同じ値で受け渡す */
typedef enum { RED = 1, GREEN = 2, BLUE = 4, BLACK = -1 } Color;
int32_t color_val(Color c) { return (int32_t)c; }
Color color_next(Color c) { switch (c) { case RED: return GREEN; case GREEN: return BLUE; case BLUE: return BLACK; default: return RED; } }
