#!/usr/bin/env python3
"""基本型のトレイト実装を生成する（構文を書き換えるマクロを持たないため、生成済みのソースを標準ライブラリに含める）。
使い方: python3 scripts/gen_prim_impls.py > library/std/prim.tsr"""

INTS = {
    "i8": (-(2**7), 2**7 - 1), "i16": (-(2**15), 2**15 - 1), "i32": (-(2**31), 2**31 - 1),
    "i64": (-(2**63), 2**63 - 1), "i128": (-(2**127), 2**127 - 1), "isize": (-(2**63), 2**63 - 1),
    "u8": (0, 2**8 - 1), "u16": (0, 2**16 - 1), "u32": (0, 2**32 - 1), "u64": (0, 2**64 - 1),
    "u128": (0, 2**128 - 1), "usize": (0, 2**64 - 1),
}

# 合計・積（値と参照の両方）。オーバーフローは `+`・`*` と同じく検査する
def sums(t, zero, one):
    r = ""
    for tr, m, acc0, op in (("Sum", "sum", zero, "+"), ("Product", "product", one, "*")):
        for item, deref in ((t, ""), ("&'a " + t, "*")):
            lt = "['a]" if deref else ""
            r += f"""impl{lt} std.iter.{tr}[{item}] for {t} {{
    fn {m}[I: std.iter.Iterator[Item = {item}]](mut it: I) -> {t} {{
        let mut acc: {t} = {acc0}
        loop {{
            match it.next() {{
                Some(x) => acc = acc {op} {deref}x
                None => return acc
            }}
        }}
    }}
}}
"""
    return r

out = ["// 自動生成ファイル: scripts/gen_prim_impls.py で生成する。直接編集しないこと。", ""]
for t, (lo, hi) in INTS.items():
    signed = t.startswith("i")
    if t in ("i128",):
        fmt = "std.fmt.fmt_i128(*self, f)"
    elif t == "u128":
        fmt = "std.fmt.fmt_u128(*self, f)"
    elif signed:
        fmt = "std.fmt.fmt_i64(*self as i64, f)"
    else:
        fmt = "std.fmt.fmt_u64(*self as u64, f)"
    plo = max(lo, -(2**127))
    phi = min(hi, 2**127 - 1)
    ut = "u" + t[1:] if signed else t
    for tr, radix, upper in (("LowerHex", 16, "false"), ("UpperHex", 16, "true"), ("Binary", 2, "false"), ("Octal", 8, "false")):
        out.append(f"""impl std.fmt.{tr} for {t} {{
    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {{ std.fmt.fmt_radix(*self as {ut} as u128, {radix}, {upper}, f) }}
}}""")
    out.append(f"""impl std.fmt.Display for {t} {{
    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {{ {fmt} }}
}}
impl std.fmt.Debug for {t} {{
    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {{ {fmt} }}
}}
impl std.clone.Clone for {t} {{
    fn clone(&self) -> {t} {{ *self }}
}}
impl std.cmp.Eq for {t} {{
    fn eq(&self, other: &{t}) -> bool {{ *self == *other }}
}}
impl std.cmp.Ord for {t} {{
    fn cmp(&self, other: &{t}) -> std.cmp.Ordering {{
        if *self < *other {{ std.cmp.Ordering.Less }} else if *self > *other {{ std.cmp.Ordering.Greater }} else {{ std.cmp.Ordering.Equal }}
    }}
    fn lt(&self, other: &{t}) -> bool {{ *self < *other }}
    fn le(&self, other: &{t}) -> bool {{ *self <= *other }}
    fn gt(&self, other: &{t}) -> bool {{ *self > *other }}
    fn ge(&self, other: &{t}) -> bool {{ *self >= *other }}
}}
impl std.default.Default for {t} {{
    fn default() -> {t} {{ 0 }}
}}
impl std.hash.Hash for {t} {{
    fn hash(&self, h: &mut std.hash.Hasher) {{ h.write_u64(*self as u64){"; h.write_u64((*self >> 64) as u64)" if t in ("i128","u128") else ""} }}
}}
impl std.iter.Iterator for std.ops.Range[{t}] {{
    type Item = {t}
    fn next(&mut self) -> Option[{t}] {{
        if self.start < self.end {{
            let v = self.start
            self.start = v + 1
            Some(v)
        }} else {{
            None
        }}
    }}
}}
impl std.iter.Iterator for std.ops.RangeInclusive[{t}] {{
    type Item = {t}
    fn next(&mut self) -> Option[{t}] {{
        if self.start > self.end {{ return None }}
        let v = self.start
        if v == self.end {{
            if v > {t}.MIN {{ self.end = v - 1 }} else {{ self.start = v + 1 }}
        }} else {{
            self.start = v + 1
        }}
        Some(v)
    }}
}}
impl std.iter.DoubleEndedIterator for std.ops.Range[{t}] {{
    fn next_back(&mut self) -> Option[{t}] {{
        if self.start < self.end {{
            self.end = self.end - 1
            Some(self.end)
        }} else {{
            None
        }}
    }}
}}
impl std.iter.DoubleEndedIterator for std.ops.RangeInclusive[{t}] {{
    fn next_back(&mut self) -> Option[{t}] {{
        if self.start > self.end {{ return None }}
        let v = self.end
        if v == self.start {{
            if v < {t}.MAX {{ self.start = v + 1 }} else {{ self.end = v - 1 }}
        }} else {{
            self.end = v - 1
        }}
        Some(v)
    }}
}}
""" + sums(t, "0", "1") + f"""impl std.str.FromStr for {t} {{
    type Err = std.str.ParseIntError
    fn from_str(s: &str) -> Result[{t}, std.str.ParseIntError] {{
        match std.str.parse_i128(s, {plo}, {phi}) {{
            Ok(v) => Ok(v as {t})
            Err(e) => Err(e)
        }}
    }}
}}
impl {t} {{
    pub const MIN: {t} = {lo if lo >= 0 else f"-{-lo - 1} - 1"}
    pub const MAX: {t} = {hi}
    pub fn min(self, other: {t}) -> {t} {{ if self < other {{ self }} else {{ other }} }}
    pub fn max(self, other: {t}) -> {t} {{ if self > other {{ self }} else {{ other }} }}
    pub fn pow(self, exp: u32) -> {t} {{
        let mut r: {t} = 1
        let mut i = 0u32
        while i < exp {{
            r = r * self
            i += 1
        }}
        r
    }}
    pub fn wrapping_add(self, other: {t}) -> {t} {{ std.intrinsics.wrapping_add(self, other) }}
    pub fn wrapping_sub(self, other: {t}) -> {t} {{ std.intrinsics.wrapping_sub(self, other) }}
    pub fn wrapping_mul(self, other: {t}) -> {t} {{ std.intrinsics.wrapping_mul(self, other) }}
    pub fn checked_add(self, other: {t}) -> Option[{t}] {{
        let (v, o) = std.intrinsics.add_with_overflow(self, other)
        if o {{ None }} else {{ Some(v) }}
    }}
    pub fn checked_sub(self, other: {t}) -> Option[{t}] {{
        let (v, o) = std.intrinsics.sub_with_overflow(self, other)
        if o {{ None }} else {{ Some(v) }}
    }}
    pub fn checked_mul(self, other: {t}) -> Option[{t}] {{
        let (v, o) = std.intrinsics.mul_with_overflow(self, other)
        if o {{ None }} else {{ Some(v) }}
    }}
    pub fn saturating_add(self, other: {t}) -> {t} {{
        match self.checked_add(other) {{
            Some(v) => v
            None => if {"other < 0" if signed else "false"} {{ {t}.MIN }} else {{ {t}.MAX }}
        }}
    }}
    pub fn saturating_sub(self, other: {t}) -> {t} {{
        match self.checked_sub(other) {{
            Some(v) => v
            None => if {"other < 0" if signed else "false"} {{ {t}.MAX }} else {{ {t}.MIN }}
        }}
    }}
    pub fn to_string(self) -> String {{ format("{{}}", self) }}
""" + (f"""    pub fn abs(self) -> {t} {{ if self < 0 {{ -self }} else {{ self }} }}
""" if signed else "") + "}\n")

for t, u in [("f64", "u64"), ("f32", "u32")]:
    out.append(sums(t, "0.0", "1.0"))
    out.append(f"""impl std.clone.Clone for {t} {{
    fn clone(&self) -> {t} {{ *self }}
}}
impl std.cmp.Eq for {t} {{
    fn eq(&self, other: &{t}) -> bool {{ *self == *other }}
}}
impl std.default.Default for {t} {{
    fn default() -> {t} {{ 0.0 }}
}}
impl {t} {{
    pub fn abs(self) -> {t} {{ if self < 0.0 {{ -self }} else {{ self }} }}
    pub fn min(self, other: {t}) -> {t} {{ if self < other {{ self }} else {{ other }} }}
    pub fn max(self, other: {t}) -> {t} {{ if self > other {{ self }} else {{ other }} }}
    pub fn sqrt(self) -> {t} {{ std.intrinsics.sqrt_f64(self as f64) as {t} }}
    pub fn floor(self) -> {t} {{ std.intrinsics.floor_f64(self as f64) as {t} }}
    /// e の self 乗
    pub fn exp(self) -> {t} {{ std.math.exp(self as f64) as {t} }}
    /// 自然対数
    pub fn ln(self) -> {t} {{ std.math.ln(self as f64) as {t} }}
    pub fn sin(self) -> {t} {{ std.math.sin(self as f64) as {t} }}
    pub fn cos(self) -> {t} {{ std.math.cos(self as f64) as {t} }}
    pub fn tanh(self) -> {t} {{ std.math.tanh(self as f64) as {t} }}
    /// self の e 乗
    pub fn powf(self, e: {t}) -> {t} {{ std.math.pow(self as f64, e as f64) as {t} }}
    pub fn is_nan(self) -> bool {{ self != self }}
    /// IEEE 754 のビット列
    pub fn to_bits(self) -> {u} {{ std.math.{t}_to_bits(self) }}
    pub fn from_bits(b: {u}) -> {t} {{ std.math.{t}_from_bits(b) }}
    pub fn to_string(self) -> String {{ format("{{}}", self) }}
}}
""")

for t, d in [("bool", "false"), ("char", "'\\0'")]:
    out.append(f"""impl std.clone.Clone for {t} {{
    fn clone(&self) -> {t} {{ *self }}
}}
impl std.cmp.Eq for {t} {{
    fn eq(&self, other: &{t}) -> bool {{ *self == *other }}
}}
impl std.cmp.Ord for {t} {{
    fn cmp(&self, other: &{t}) -> std.cmp.Ordering {{
        if *self < *other {{ std.cmp.Ordering.Less }} else if *self > *other {{ std.cmp.Ordering.Greater }} else {{ std.cmp.Ordering.Equal }}
    }}
}}
impl std.default.Default for {t} {{
    fn default() -> {t} {{ {d} }}
}}
""")
out.append("""impl std.clone.Clone for () {
    fn clone(&self) -> () { () }
}
impl std.default.Default for () {
    fn default() -> () { () }
}
impl char {
    pub fn is_digit(self) -> bool { self >= '0' && self <= '9' }
    pub fn is_alphabetic(self) -> bool { (self >= 'a' && self <= 'z') || (self >= 'A' && self <= 'Z') }
    pub fn is_whitespace(self) -> bool { self == ' ' || self == '\\n' || self == '\\t' || self == '\\r' }
    pub fn to_digit(self) -> Option[u32] { if self.is_digit() { Some((self as u32) - 48u32) } else { None } }
}
""")
print("\n".join(out))
