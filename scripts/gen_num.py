#!/usr/bin/env python3
"""std.num（Wrapping・Saturating・NonZero）の生成

使い方: python3 scripts/gen_num.py > library/std/num.tsr"""

UNSIGNED = ["u8", "u16", "u32", "u64", "u128", "usize"]
SIGNED = ["i8", "i16", "i32", "i64", "i128", "isize"]
BITS = {"u8": 8, "u16": 16, "u32": 32, "u64": 64, "u128": 128, "usize": 64,
        "i8": 8, "i16": 16, "i32": 32, "i64": 64, "i128": 128, "isize": 64}
ALIAS = {t: "NonZero" + t[0].upper() + t[1:] for t in UNSIGNED + SIGNED}

out = []
w = out.append

w("""//! 数値の補助型（§13.8b）。このファイルは scripts/gen_num.py が生成する
//!
//! - `Wrapping[T]`：演算があふれると折り返す整数（`Wrapping(250u8) + Wrapping(10u8) == Wrapping(4u8)`）
//! - `Saturating[T]`：演算があふれると最大値・最小値に張り付く整数
//! - `NonZero[T]`（`NonZeroU32` など）：0 でないことが型で保証された整数。
//!   `Option[NonZeroU32]` は 0 を `None` に使うので、`u32` と同じ大きさになる（§15.1.4）
//! - 数値の変換の誤りの型 `ParseIntError`・`ParseFloatError`（定義は `std.str`）・`TryFromIntError`（定義は `std.convert`）もここから使える

pub use std.str.{ParseIntError, ParseFloatError}
pub use std.convert.TryFromIntError

/// 演算があふれると折り返す整数。中身は `.0` で読み書きできる
pub struct Wrapping[T](pub T)

/// 演算があふれると最大値・最小値に張り付く整数。中身は `.0` で読み書きできる
pub struct Saturating[T](pub T)

/// 0 でない整数。`NonZero[u32].new(v)`（または `NonZeroU32.new(v)`）で作り、`get()` で値を得る
@nonnull
pub struct NonZero[T] {
    value: T
}
""")

for t in UNSIGNED + SIGNED:
    w(f"pub type {ALIAS[t]} = NonZero[{t}]")
w("")

OPS = [("Add", "add", "+"), ("Sub", "sub", "-"), ("Mul", "mul", "*")]
BITOPS = [("BitAnd", "bitand", "&"), ("BitOr", "bitor", "|"), ("BitXor", "bitxor", "^")]

for t in UNSIGNED + SIGNED:
    signed = t in SIGNED
    bits = BITS[t]
    for wrap, how in (("Wrapping", "wrapping"), ("Saturating", "saturating")):
        W = f"{wrap}[{t}]"
        w(f"// ---- {W} ----")
        for tr, m, op in OPS:
            w(f"impl std.ops.{tr} for {W} {{ type Output = {W}; fn {m}(self, rhs: {W}) -> {W} {{ {wrap}(self.0.{how}_{m}(rhs.0)) }} }}")
            w(f"impl std.ops.{tr}Assign for {W} {{ fn {m}_assign(&mut self, rhs: {W}) {{ self.0 = self.0.{how}_{m}(rhs.0) }} }}")
        # 割り算・剰余：0 で割るとパニック。符号つきの MIN / -1 は折り返す（Saturating では MAX）
        if signed:
            div = (f"if rhs.0 == -1 {{ {wrap}(self.0.{how}_neg()) }} else {{ {wrap}(self.0 / rhs.0) }}")
            rem = f"if rhs.0 == -1 {{ {wrap}(0) }} else {{ {wrap}(self.0 % rhs.0) }}"
        else:
            div = f"{wrap}(self.0 / rhs.0)"
            rem = f"{wrap}(self.0 % rhs.0)"
        w(f"impl std.ops.Div for {W} {{ type Output = {W}; fn div(self, rhs: {W}) -> {W} {{ {div} }} }}")
        w(f"impl std.ops.DivAssign for {W} {{ fn div_assign(&mut self, rhs: {W}) {{ *self = *self / rhs }} }}")
        if wrap == "Wrapping":
            w(f"impl std.ops.Rem for {W} {{ type Output = {W}; fn rem(self, rhs: {W}) -> {W} {{ {rem} }} }}")
            w(f"impl std.ops.RemAssign for {W} {{ fn rem_assign(&mut self, rhs: {W}) {{ *self = *self % rhs }} }}")
        for tr, m, op in BITOPS:
            w(f"impl std.ops.{tr} for {W} {{ type Output = {W}; fn {m}(self, rhs: {W}) -> {W} {{ {wrap}(self.0 {op} rhs.0) }} }}")
            w(f"impl std.ops.{tr}Assign for {W} {{ fn {m}_assign(&mut self, rhs: {W}) {{ self.0 = self.0 {op} rhs.0 }} }}")
        w(f"impl std.ops.Not for {W} {{ type Output = {W}; fn not(self) -> {W} {{ {wrap}(!self.0) }} }}")
        if signed or wrap == "Wrapping":
            w(f"impl std.ops.Neg for {W} {{ type Output = {W}; fn neg(self) -> {W} {{ {wrap}(self.0.{how}_neg()) }} }}")
        if wrap == "Wrapping":
            # シフト量はビット数で割った余り
            w(f"impl std.ops.Shl[usize] for {W} {{ type Output = {W}; fn shl(self, rhs: usize) -> {W} {{ {wrap}(self.0 << ((rhs as u32) & {bits - 1}u32)) }} }}")
            w(f"impl std.ops.ShlAssign[usize] for {W} {{ fn shl_assign(&mut self, rhs: usize) {{ *self = *self << rhs }} }}")
            w(f"impl std.ops.Shr[usize] for {W} {{ type Output = {W}; fn shr(self, rhs: usize) -> {W} {{ {wrap}(self.0 >> ((rhs as u32) & {bits - 1}u32)) }} }}")
            w(f"impl std.ops.ShrAssign[usize] for {W} {{ fn shr_assign(&mut self, rhs: usize) {{ *self = *self >> rhs }} }}")
        w(f"impl std.clone.Clone for {W} {{ fn clone(&self) -> {W} {{ {wrap}(self.0) }} }}")
        w(f"impl std.marker.Copy for {W} {{}}")
        w(f"impl std.cmp.Eq for {W} {{ fn eq(&self, other: &{W}) -> bool {{ self.0 == other.0 }} }}")
        w(f"impl std.cmp.Ord for {W} {{ fn cmp(&self, other: &{W}) -> std.cmp.Ordering {{ self.0.cmp(&other.0) }} }}")
        w(f"impl std.hash.Hash for {W} {{ fn hash(&self, h: &mut std.hash.Hasher) {{ self.0.hash(h) }} }}")
        w(f"impl std.default.Default for {W} {{ fn default() -> {W} {{ {wrap}(0) }} }}")
        w(f"impl std.fmt.Display for {W} {{ fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {{ self.0.fmt(f) }} }}")
        w(f"impl std.fmt.Debug for {W} {{ fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {{ std.fmt.Debug.fmt(&self.0, f) }} }}")
        w(f"impl std.fmt.LowerHex for {W} {{ fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {{ std.fmt.LowerHex.fmt(&self.0, f) }} }}")
        w(f"impl std.iter.Sum[{W}] for {W} {{ fn sum[I: Iterator[Item = {W}]](it: I) -> {W} {{ let mut s = {wrap}(0 as {t}); for x in it {{ s = s + x }}; s }} }}")
        w(f"impl {W} {{")
        w(f"    pub const MIN: {W} = {wrap}({t}.MIN)")
        w(f"    pub const MAX: {W} = {wrap}({t}.MAX)")
        w(f"    pub const BITS: u32 = {bits}")
        w(f"    pub fn pow(self, exp: u32) -> {W} {{ {wrap}(self.0.{how}_pow(exp)) }}")
        w(f"    pub fn count_ones(self) -> u32 {{ self.0.count_ones() }}")
        w(f"    pub fn leading_zeros(self) -> u32 {{ self.0.leading_zeros() }}")
        w(f"    pub fn trailing_zeros(self) -> u32 {{ self.0.trailing_zeros() }}")
        if signed:
            w(f"    pub fn abs(self) -> {W} {{ {wrap}(self.0.{how}_abs()) }}")
            w(f"    pub fn is_negative(self) -> bool {{ self.0 < 0 }}")
        w("}")
        w("")

    # ---- NonZero ----
    N = f"NonZero[{t}]"
    w(f"// ---- {N}（{ALIAS[t]}） ----")
    w(f"impl {N} {{")
    w(f"    pub const BITS: u32 = {bits}")
    if signed:
        w(f"    pub const MIN: {N} = NonZero {{ value: {t}.MIN }}")
        w(f"    pub const MAX: {N} = NonZero {{ value: {t}.MAX }}")
    else:
        w(f"    pub const MIN: {N} = NonZero {{ value: 1 }}")
        w(f"    pub const MAX: {N} = NonZero {{ value: {t}.MAX }}")
    w(f"    /// v が 0 なら None")
    w(f"    pub fn new(v: {t}) -> Option[{N}] {{ if v == 0 {{ None }} else {{ Some(NonZero {{ value: v }}) }} }}")
    w(f"    /// 0 でないことを確かめずに作る。v は 0 であってはならない（0 なら未定義動作）")
    w(f"    pub unsafe fn new_unchecked(v: {t}) -> {N} {{ NonZero {{ value: v }} }}")
    w(f"    pub fn get(self) -> {t} {{ self.value }}")
    w(f"    pub fn leading_zeros(self) -> u32 {{ self.value.leading_zeros() }}")
    w(f"    pub fn trailing_zeros(self) -> u32 {{ self.value.trailing_zeros() }}")
    w(f"    pub fn count_ones(self) -> u32 {{ self.value.count_ones() }}")
    w(f"    /// 積があふれれば None")
    w(f"    pub fn checked_mul(self, other: {N}) -> Option[{N}] {{ match self.value.checked_mul(other.value) {{ Some(v) => Some(NonZero {{ value: v }}), None => None }} }}")
    w(f"    pub fn saturating_mul(self, other: {N}) -> {N} {{ NonZero {{ value: self.value.saturating_mul(other.value) }} }}")
    w(f"    pub fn checked_pow(self, exp: u32) -> Option[{N}] {{ match self.value.checked_pow(exp) {{ Some(v) => Some(NonZero {{ value: v }}), None => None }} }}")
    if signed:
        w(f"    pub fn is_negative(self) -> bool {{ self.value < 0 }}")
        w(f"    pub fn is_positive(self) -> bool {{ self.value > 0 }}")
        w(f"    /// 絶対値。MIN ではあふれるので None")
        w(f"    pub fn checked_abs(self) -> Option[{N}] {{ match self.value.checked_abs() {{ Some(v) => Some(NonZero {{ value: v }}), None => None }} }}")
        w(f"    pub fn checked_neg(self) -> Option[{N}] {{ match self.value.checked_neg() {{ Some(v) => Some(NonZero {{ value: v }}), None => None }} }}")
        u = "u" + t[1:]
        w(f"    pub fn unsigned_abs(self) -> NonZero[{u}] {{ NonZero {{ value: self.value.unsigned_abs() }} }}")
    else:
        w(f"    /// 和があふれれば None（0 にはならない）")
        w(f"    pub fn checked_add(self, other: {t}) -> Option[{N}] {{ match self.value.checked_add(other) {{ Some(v) => Some(NonZero {{ value: v }}), None => None }} }}")
        w(f"    pub fn saturating_add(self, other: {t}) -> {N} {{ NonZero {{ value: self.value.saturating_add(other) }} }}")
        w(f"    pub fn is_power_of_two(self) -> bool {{ self.value.count_ones() == 1 }}")
        w(f"    /// 2 を底とする対数（切り捨て）。0 でないので常に定義される")
        w(f"    pub fn ilog2(self) -> u32 {{ self.value.ilog2() }}")
        w(f"    pub fn ilog10(self) -> u32 {{ self.value.ilog10() }}")
    w("}")
    w(f"impl std.clone.Clone for {N} {{ fn clone(&self) -> {N} {{ NonZero {{ value: self.value }} }} }}")
    w(f"impl std.marker.Copy for {N} {{}}")
    w(f"impl std.cmp.Eq for {N} {{ fn eq(&self, other: &{N}) -> bool {{ self.value == other.value }} }}")
    w(f"impl std.cmp.Ord for {N} {{ fn cmp(&self, other: &{N}) -> std.cmp.Ordering {{ self.value.cmp(&other.value) }} }}")
    w(f"impl std.hash.Hash for {N} {{ fn hash(&self, h: &mut std.hash.Hasher) {{ self.value.hash(h) }} }}")
    w(f"impl std.fmt.Display for {N} {{ fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {{ self.value.fmt(f) }} }}")
    w(f"impl std.fmt.Debug for {N} {{ fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {{ std.fmt.Debug.fmt(&self.value, f) }} }}")
    w(f"impl std.convert.From[{N}] for {t} {{ fn from(n: {N}) -> {t} {{ n.value }} }}")
    w(f"/// 0 でない値どうしのビット和は 0 でない")
    w(f"impl std.ops.BitOr for {N} {{ type Output = {N}; fn bitor(self, rhs: {N}) -> {N} {{ NonZero {{ value: self.value | rhs.value }} }} }}")
    w(f"impl std.ops.BitOr[{t}] for {N} {{ type Output = {N}; fn bitor(self, rhs: {t}) -> {N} {{ NonZero {{ value: self.value | rhs }} }} }}")
    w(f"/// 整数として解析し、0 なら ParseIntError.Zero")
    w(f"impl std.str.FromStr for {N} {{")
    w(f"    type Err = std.str.ParseIntError")
    w(f"    fn from_str(s: &str) -> Result[{N}, std.str.ParseIntError] {{")
    w(f"        let v: {t} = s.parse()?")
    w(f"        match NonZero[{t}].new(v) {{ Some(n) => Ok(n), None => Err(std.str.ParseIntError.Zero) }}")
    w(f"    }}")
    w(f"}}")
    w("")

print("\n".join(out))
