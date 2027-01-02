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

# 整数の追加のメソッド（§13.2.2）：ビット操作・バイト列・ユークリッド除算・べき乗・対数・平方根・基数を指定した解析
def int_extra(t, signed, ut):
    bits = 64 if t in ("isize", "usize") else int(t[1:])
    nb = bits // 8
    r = f"""    /// radix 進（2〜36）の文字列を解析する。符号 `+`（符号付きなら `-` も）を付けてよい
    pub fn from_str_radix(s: &str, radix: u32) -> Result[{t}, std.str.ParseIntError] {{
        match std.str.parse_radix(s, radix, {"true" if signed else "false"}, {t}.MAX as u128, {f"({t}.MAX as u128) + 1" if signed else "0"}) {{
            Ok((neg, m)) => Ok(if neg {{ (0 as {t}).wrapping_sub(m as {t}) }} else {{ m as {t} }})
            Err(e) => Err(e)
        }}
    }}
    /// 2進表現の 1 の数
    pub fn count_ones(self) -> u32 {{
        let mut x = self as {ut}
        let mut n = 0u32
        while x != 0 {{
            x = x & (x - 1)
            n += 1
        }}
        n
    }}
    pub fn count_zeros(self) -> u32 {{ {bits}u32 - self.count_ones() }}
    /// 上位から続く 0 の数
    pub fn leading_zeros(self) -> u32 {{
        let mut x = self as {ut}
        if x == 0 {{ return {bits}u32 }}
        let mut n = 0u32
        while x >> ({bits - 1}u32) == 0 {{
            x = x << 1u32
            n += 1
        }}
        n
    }}
    /// 下位から続く 0 の数
    pub fn trailing_zeros(self) -> u32 {{
        let mut x = self as {ut}
        if x == 0 {{ return {bits}u32 }}
        let mut n = 0u32
        while x & 1 == 0 {{
            x = x >> 1u32
            n += 1
        }}
        n
    }}
    pub fn leading_ones(self) -> u32 {{ (!self).leading_zeros() }}
    pub fn trailing_ones(self) -> u32 {{ (!self).trailing_zeros() }}
    /// 左に n ビット回転する
    pub fn rotate_left(self, n: u32) -> {t} {{
        let n = n % {bits}u32
        if n == 0u32 {{ return self }}
        let x = self as {ut}
        ((x << n) | (x >> ({bits}u32 - n))) as {t}
    }}
    pub fn rotate_right(self, n: u32) -> {t} {{ self.rotate_left(({bits}u32 - n % {bits}u32) % {bits}u32) }}
    /// バイトの順序を逆にする
    pub fn swap_bytes(self) -> {t} {{ {t}.from_le_bytes(self.to_be_bytes()) }}
    /// ビットの順序を逆にする（最下位のビットが最上位になる。§4.2）
    pub fn reverse_bits(self) -> {t} {{
        let mut x = self as {ut}
        let mut r: {ut} = 0
        let mut i = 0u32
        while i < {bits}u32 {{
            r = (r << 1u32) | (x & 1)
            x = x >> 1u32
            i += 1u32
        }}
        r as {t}
    }}
    /// リトルエンディアンのバイト列
    pub fn to_le_bytes(self) -> [{nb}]u8 {{
        let mut b = [0u8; {nb}]
        let x = self as {ut}
        let mut i = 0usize
        while i < {nb}usize {{
            b[i] = (x >> ((i * 8) as u32)) as u8
            i += 1
        }}
        b
    }}
    /// ビッグエンディアンのバイト列
    pub fn to_be_bytes(self) -> [{nb}]u8 {{
        let mut b = self.to_le_bytes()
        b.as_mut_slice().reverse()
        b
    }}
    /// 実行環境のバイト順（対象はリトルエンディアン。§15.3）
    pub fn to_ne_bytes(self) -> [{nb}]u8 {{ self.to_le_bytes() }}
    pub fn from_le_bytes(b: [{nb}]u8) -> {t} {{
        let mut x: {ut} = 0
        let mut i = 0usize
        while i < {nb}usize {{
            x = x | ((b[i] as {ut}) << ((i * 8) as u32))
            i += 1
        }}
        x as {t}
    }}
    pub fn from_be_bytes(b: [{nb}]u8) -> {t} {{
        let mut b = b
        b.as_mut_slice().reverse()
        {t}.from_le_bytes(b)
    }}
    pub fn from_ne_bytes(b: [{nb}]u8) -> {t} {{ {t}.from_le_bytes(b) }}
    /// 差の絶対値（符号なしの型で返すのであふれない）
    pub fn abs_diff(self, other: {t}) -> {ut} {{
        if self > other {{ (self as {ut}).wrapping_sub(other as {ut}) }} else {{ (other as {ut}).wrapping_sub(self as {ut}) }}
    }}
    /// ユークリッド除算の商（余りが 0 以上になる。rhs が 0 ならパニック）
    pub fn div_euclid(self, rhs: {t}) -> {t} {{
        let q = self / rhs
        {"if self % rhs < 0 { if rhs > 0 { q - 1 } else { q + 1 } } else { q }" if signed else "q"}
    }}
    /// ユークリッド除算の余り（0 以上 |rhs| 未満）
    pub fn rem_euclid(self, rhs: {t}) -> {t} {{
        let r = self % rhs
        {"if r < 0 { if rhs < 0 { r - rhs } else { r + rhs } } else { r }" if signed else "r"}
    }}
    /// あふれたら None
    pub fn checked_pow(self, exp: u32) -> Option[{t}] {{
        let mut r: {t} = 1
        let mut i = 0u32
        while i < exp {{
            r = match r.checked_mul(self) {{ Some(v) => v, None => return None }}
            i += 1
        }}
        Some(r)
    }}
    pub fn wrapping_pow(self, exp: u32) -> {t} {{
        let mut r: {t} = 1
        let mut i = 0u32
        while i < exp {{
            r = r.wrapping_mul(self)
            i += 1
        }}
        r
    }}
    pub fn saturating_pow(self, exp: u32) -> {t} {{
        match self.checked_pow(exp) {{
            Some(v) => v
            None => {"if self < 0 && exp % 2u32 == 1u32 { " + t + ".MIN } else { " + t + ".MAX }" if signed else t + ".MAX"}
        }}
    }}
    pub fn checked_div(self, rhs: {t}) -> Option[{t}] {{
        if rhs == 0 {{ return None }}
        {"if self == " + t + ".MIN && rhs == -1 { return None }" if signed else ""}
        Some(self / rhs)
    }}
    pub fn checked_rem(self, rhs: {t}) -> Option[{t}] {{
        if rhs == 0 {{ return None }}
        {"if self == " + t + ".MIN && rhs == -1 { return None }" if signed else ""}
        Some(self % rhs)
    }}
    pub fn checked_neg(self) -> Option[{t}] {{ {"if self == " + t + ".MIN { None } else { Some(-self) }" if signed else "if self == 0 { Some(0) } else { None }"} }}
    pub fn wrapping_neg(self) -> {t} {{ (0 as {t}).wrapping_sub(self) }}
    /// 積。あふれれば最大値・最小値に張り付く
    pub fn saturating_mul(self, other: {t}) -> {t} {{
        match self.checked_mul(other) {{
            Some(v) => v
            None => {"if (self < 0) != (other < 0) { " + t + ".MIN } else { " + t + ".MAX }" if signed else t + ".MAX"}
        }}
    }}
    /// 符号を反転する。あふれれば張り付く（符号なしでは 0）
    pub fn saturating_neg(self) -> {t} {{ {"if self == " + t + ".MIN { " + t + ".MAX } else { -self }" if signed else "0"} }}
{"" if not signed else """    /// 絶対値。MIN ではあふれるので None
    pub fn checked_abs(self) -> Option[""" + t + """] { if self == """ + t + """.MIN { None } else if self < 0 { Some(-self) } else { Some(self) } }
    /// 絶対値。MIN は MIN のまま（折り返す）
    pub fn wrapping_abs(self) -> """ + t + """ { if self < 0 { self.wrapping_neg() } else { self } }
    /// 絶対値。MIN は MAX に張り付く
    pub fn saturating_abs(self) -> """ + t + """ { if self == """ + t + """.MIN { """ + t + """.MAX } else if self < 0 { -self } else { self } }
"""}    /// 2 を底とする対数の整数部分（0 以下ならパニック）
    pub fn ilog2(self) -> u32 {{
        if self <= 0 {{ panic("ilog2: argument must be positive") }}
        {bits - 1}u32 - self.leading_zeros()
    }}
    /// 10 を底とする対数の整数部分（0 以下ならパニック）
    pub fn ilog10(self) -> u32 {{
        if self <= 0 {{ panic("ilog10: argument must be positive") }}
        let mut x = self
        let mut n = 0u32
        while x >= 10 {{
            x = x / 10
            n += 1
        }}
        n
    }}
    /// 平方根の整数部分（負ならパニック）
    pub fn isqrt(self) -> {t} {{
        if self < 0 {{ panic("isqrt: argument must be non-negative") }}
        if self < 2 {{ return self }}
        // 二分探索：lo*lo <= self < hi*hi
        let n = self as u128
        let mut lo: u128 = 1
        let mut hi: u128 = if n < 18446744073709551616u128 {{ 4294967296u128 }} else {{ 18446744073709551616u128 }}
        while hi - lo > 1 {{
            let m = lo + (hi - lo) / 2
            if m.checked_mul(m).map_or(false, |q| q <= n) {{ lo = m }} else {{ hi = m }}
        }}
        lo as {t}
    }}
"""
    mn = t + ".MIN"
    r += f"""    /// 和と、あふれたか（あふれた値は折り返す）
    pub fn overflowing_add(self, other: {t}) -> ({t}, bool) {{ std.intrinsics.add_with_overflow(self, other) }}
    /// 差と、あふれたか
    pub fn overflowing_sub(self, other: {t}) -> ({t}, bool) {{ std.intrinsics.sub_with_overflow(self, other) }}
    /// 積と、あふれたか
    pub fn overflowing_mul(self, other: {t}) -> ({t}, bool) {{ std.intrinsics.mul_with_overflow(self, other) }}
    /// 符号の反転と、あふれたか（{"MIN だけがあふれる" if signed else "0 以外はあふれる"}）
    pub fn overflowing_neg(self) -> ({t}, bool) {{ (self.wrapping_neg(), {"self == " + mn if signed else "self != 0"}) }}
    /// べき乗と、途中で1度でもあふれたか
    pub fn overflowing_pow(self, exp: u32) -> ({t}, bool) {{
        let mut r: {t} = 1
        let mut over = false
        let mut i = 0u32
        while i < exp {{
            let (v, o) = r.overflowing_mul(self)
            r = v
            over = over || o
            i += 1
        }}
        (r, over)
    }}
    /// 商と、あふれたか（{"MIN / -1 だけがあふれて MIN を返す" if signed else "符号なしではあふれない"}。rhs が 0 ならパニック）
    pub fn overflowing_div(self, rhs: {t}) -> ({t}, bool) {{
        {"if self == " + mn + " && rhs == -1 { return (self, true) }" if signed else ""}
        (self / rhs, false)
    }}
    /// 余りと、あふれたか（{"MIN % -1 はあふれて 0 を返す" if signed else "符号なしではあふれない"}。rhs が 0 ならパニック）
    pub fn overflowing_rem(self, rhs: {t}) -> ({t}, bool) {{
        {"if self == " + mn + " && rhs == -1 { return (0, true) }" if signed else ""}
        (self % rhs, false)
    }}
    /// 左シフトと、シフト量がビット数以上か（そのときシフト量はビット数で割った余りにする）
    pub fn overflowing_shl(self, rhs: u32) -> ({t}, bool) {{ (self << (rhs & {bits - 1}u32), rhs >= {bits}u32) }}
    /// 右シフトと、シフト量がビット数以上か
    pub fn overflowing_shr(self, rhs: u32) -> ({t}, bool) {{ (self >> (rhs & {bits - 1}u32), rhs >= {bits}u32) }}
    /// 商（{"MIN / -1 は MIN に折り返す" if signed else "/ と同じ"}。rhs が 0 ならパニック）
    pub fn wrapping_div(self, rhs: {t}) -> {t} {{ self.overflowing_div(rhs).0 }}
    /// 余り（{"MIN % -1 は 0" if signed else "% と同じ"}。rhs が 0 ならパニック）
    pub fn wrapping_rem(self, rhs: {t}) -> {t} {{ self.overflowing_rem(rhs).0 }}
    /// シフト量をビット数で割った余りにして左シフトする
    pub fn wrapping_shl(self, rhs: u32) -> {t} {{ self.overflowing_shl(rhs).0 }}
    /// シフト量をビット数で割った余りにして右シフトする
    pub fn wrapping_shr(self, rhs: u32) -> {t} {{ self.overflowing_shr(rhs).0 }}
    /// シフト量がビット数以上なら None
    pub fn checked_shl(self, rhs: u32) -> Option[{t}] {{ if rhs >= {bits}u32 {{ None }} else {{ Some(self << rhs) }} }}
    /// シフト量がビット数以上なら None
    pub fn checked_shr(self, rhs: u32) -> Option[{t}] {{ if rhs >= {bits}u32 {{ None }} else {{ Some(self >> rhs) }} }}
    /// 商。{"MIN / -1 は MAX に張り付く" if signed else "/ と同じ"}（rhs が 0 ならパニック）
    pub fn saturating_div(self, rhs: {t}) -> {t} {{ {"if self == " + mn + " && rhs == -1 { " + t + ".MAX } else { self / rhs }" if signed else "self / rhs"} }}
    /// 平均（あふれない。{"0 に向けて丸める" if signed else "切り捨てる"}）
    pub fn midpoint(self, rhs: {t}) -> {t} {{
        let f = (self & rhs) + ((self ^ rhs) >> 1u32)
        {"if f < 0 && (self ^ rhs) & 1 != 0 { f + 1 } else { f }" if signed else "f"}
    }}
"""
    if not signed:
        st = "i" + t[1:]
        r += f"""    /// 符号付きの値を足す。あふれたら None
    pub fn checked_add_signed(self, rhs: {st}) -> Option[{t}] {{
        let (v, o) = self.overflowing_add_signed(rhs)
        if o {{ None }} else {{ Some(v) }}
    }}
    /// 符号付きの値を足す。あふれたら折り返す
    pub fn wrapping_add_signed(self, rhs: {st}) -> {t} {{ self.wrapping_add(rhs as {t}) }}
    /// 符号付きの値を足す。あふれたら 0 か MAX に張り付く
    pub fn saturating_add_signed(self, rhs: {st}) -> {t} {{
        let (v, o) = self.overflowing_add_signed(rhs)
        if !o {{ v }} else if rhs < 0 {{ 0 }} else {{ {t}.MAX }}
    }}
    /// 符号付きの値を足した値と、あふれたか
    pub fn overflowing_add_signed(self, rhs: {st}) -> ({t}, bool) {{
        let (v, o) = self.overflowing_add(rhs as {t})
        (v, o != (rhs < 0))
    }}
"""
    if signed:
        r += f"""    /// 絶対値（符号なしの型で返すので MIN でもあふれない）
    pub fn unsigned_abs(self) -> {ut} {{ if self < 0 {{ (0 as {ut}).wrapping_sub(self as {ut}) }} else {{ self as {ut} }} }}
    pub fn is_positive(self) -> bool {{ self > 0 }}
    /// 符号：負なら -1、0 なら 0、正なら 1（§4.2）
    pub fn signum(self) -> {t} {{ if self < 0 {{ -1 }} else if self > 0 {{ 1 }} else {{ 0 }} }}
    pub fn is_negative(self) -> bool {{ self < 0 }}
"""
    else:
        r += f"""    /// 2 のべき乗か（0 は違う）
    pub fn is_power_of_two(self) -> bool {{ self != 0 && self & (self - 1) == 0 }}
    /// self 以上の最小の 2 のべき乗（あふれたらパニック）
    pub fn next_power_of_two(self) -> {t} {{
        match self.checked_next_power_of_two() {{
            Some(v) => v
            None => panic("next_power_of_two: overflow")
        }}
    }}
    pub fn checked_next_power_of_two(self) -> Option[{t}] {{
        let mut p: {t} = 1
        while p < self {{
            p = match p.checked_mul(2) {{ Some(v) => v, None => return None }}
        }}
        Some(p)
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
    # 残りの数（ExactSizeIterator）：Range は 128 ビット以外、RangeInclusive は全体の長さが usize に収まる 32 ビット以下
    # size_hint：差を u128 で求め、usize に収まらなければ (usize.MAX, None)
    if t == "u128":
        diff = "self.end - self.start"
    elif t == "i128":
        diff = "(self.end as u128).wrapping_sub(self.start as u128)"
    else:
        diff = "((self.end as i128) - (self.start as i128)) as u128"
    range_hint = f"let d: u128 = {diff}\n        if d > usize.MAX as u128 {{ (usize.MAX, None) }} else {{ (d as usize, Some(d as usize)) }}"
    incl_hint = f"let d: u128 = {diff}\n        if d >= usize.MAX as u128 {{ (usize.MAX, None) }} else {{ (d as usize + 1, Some(d as usize + 1)) }}"
    exact = ""
    if t not in ("i128", "u128"):
        exact += f"""impl std.iter.ExactSizeIterator for std.ops.Range[{t}] {{
    fn len(&self) -> usize {{ if self.start < self.end {{ ((self.end as i128) - (self.start as i128)) as usize }} else {{ 0 }} }}
}}
"""
    if t in ("i8", "u8", "i16", "u16", "i32", "u32"):
        exact += f"""impl std.iter.ExactSizeIterator for std.ops.RangeInclusive[{t}] {{
    fn len(&self) -> usize {{ if self.start <= self.end {{ ((self.end as i64) - (self.start as i64)) as usize + 1 }} else {{ 0 }} }}
}}
"""
    for tr, radix, upper in (("LowerHex", 16, "false"), ("UpperHex", 16, "true"), ("Binary", 2, "false"), ("Octal", 8, "false")):
        out.append(f"""impl std.fmt.{tr} for {t} {{
    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {{ std.fmt.fmt_radix(*self as {ut} as u128, {radix}, {upper}, f) }}
}}""")
    neg = "*self >= 0" if t.startswith("i") else "true"
    mag = f"(*self as i128).unsigned_abs()" if t.startswith("i") else f"*self as u128"
    for tr, upper in (("LowerExp", "false"), ("UpperExp", "true")):
        out.append(f"""impl std.fmt.{tr} for {t} {{
    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {{ std.fmt.fmt_int_exp({neg}, {mag}, {upper}, f) }}
}}""")
    out.append(f"""impl std.fmt.Display for {t} {{
    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {{ {fmt} }}
}}
impl std.fmt.Debug for {t} {{
    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {{
        if f.debug_lower_hex() {{ std.fmt.fmt_radix(*self as {ut} as u128, 16, false, f) }} else if f.debug_upper_hex() {{ std.fmt.fmt_radix(*self as {ut} as u128, 16, true, f) }} else {{ {fmt} }}
    }}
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
    fn size_hint(&self) -> (usize, Option[usize]) {{
        if self.start >= self.end {{ return (0, Some(0)) }}
        {range_hint}
    }}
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
    fn size_hint(&self) -> (usize, Option[usize]) {{
        if self.start > self.end {{ return (0, Some(0)) }}
        {incl_hint}
    }}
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
impl std.iter.Iterator for std.ops.RangeFrom[{t}] {{
    type Item = {t}
    fn size_hint(&self) -> (usize, Option[usize]) {{ (usize.MAX, None) }}
    /// 終わりのない範囲 `a..`：型の最大値を越えて進めるとオーバーフローとして扱う（§4.2）
    fn next(&mut self) -> Option[{t}] {{
        let v = self.start
        self.start = v + 1
        Some(v)
    }}
}}
{exact}impl std.iter.DoubleEndedIterator for std.ops.Range[{t}] {{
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
    fn from_str(s: &str) -> Result[{t}, std.str.ParseIntError] {{ {t}.from_str_radix(s, 10) }}
}}
impl {t} {{
    pub const MIN: {t} = {lo if lo >= 0 else f"-{-lo - 1} - 1"}
    pub const MAX: {t} = {hi}
    /// 型の幅（ビット数。§4.2）
    pub const BITS: u32 = {64 if t in ("isize", "usize") else int(t[1:])}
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
""" + int_extra(t, signed, ut) + (f"""    pub fn abs(self) -> {t} {{ if self < 0 {{ -self }} else {{ self }} }}
""" if signed else "") + "}\n")

for t, u, s, bm1, mx, eps, nanbits in [("f64", "u64", "i64", 63, "1.7976931348623157e308", "2.220446049250313e-16", "0x7ff8000000000000u64"), ("f32", "u32", "i32", 31, "3.4028235e38", "1.1920929e-7", "0x7fc00000u32")]:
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
    /// 符号ビットの立っていない静かな NaN
    pub const NAN: {t} = {t}.from_bits({nanbits})
    pub const INFINITY: {t} = 1.0 / 0.0
    pub const NEG_INFINITY: {t} = -1.0 / 0.0
    pub const MAX: {t} = {mx}
    pub const MIN: {t} = -{mx}
    /// 1.0 と次に大きい値の差
    pub const EPSILON: {t} = {eps}
    /// 円周率 π
    pub const PI: {t} = 3.141592653589793
    /// 2π
    pub const TAU: {t} = 6.283185307179586
    /// ネイピア数 e
    pub const E: {t} = 2.718281828459045
    pub const SQRT_2: {t} = 1.4142135623730951
    pub const LN_2: {t} = 0.6931471805599453
    pub const LN_10: {t} = 2.302585092994046
    pub fn abs(self) -> {t} {{ if self < 0.0 {{ -self }} else {{ self }} }}
    /// 小さいほう（片方が NaN ならもう片方）
    pub fn min(self, other: {t}) -> {t} {{ if self.is_nan() || other < self {{ other }} else {{ self }} }}
    /// 大きいほう（片方が NaN ならもう片方）
    pub fn max(self, other: {t}) -> {t} {{ if self.is_nan() || other > self {{ other }} else {{ self }} }}
    /// lo..=hi に収める（NaN は NaN のまま）
    pub fn clamp(self, lo: {t}, hi: {t}) -> {t} {{
        assert(lo <= hi, "clamp: lo must not exceed hi")
        if self < lo {{ lo }} else if self > hi {{ hi }} else {{ self }}
    }}
    /// IEEE 754 の全順序（-NaN < -∞ < … < -0.0 < +0.0 < … < +∞ < +NaN）での比較
    pub fn total_cmp(&self, other: &{t}) -> std.cmp.Ordering {{
        let mut a = self.to_bits() as {s}
        let mut b = other.to_bits() as {s}
        a = a ^ ((((a >> {bm1}) as {u}) >> 1) as {s})
        b = b ^ ((((b >> {bm1}) as {u}) >> 1) as {s})
        if a < b {{ std.cmp.Ordering.Less }} else if a > b {{ std.cmp.Ordering.Greater }} else {{ std.cmp.Ordering.Equal }}
    }}
    /// 数としての比較。どちらかが NaN なら None
    pub fn partial_cmp(&self, other: &{t}) -> Option[std.cmp.Ordering] {{
        if *self < *other {{ Some(std.cmp.Ordering.Less) }}
        else if *self > *other {{ Some(std.cmp.Ordering.Greater) }}
        else if *self == *other {{ Some(std.cmp.Ordering.Equal) }}
        else {{ None }}
    }}
    pub fn is_finite(self) -> bool {{ !self.is_nan() && !self.is_infinite() }}
    pub fn is_infinite(self) -> bool {{ self == {t}.INFINITY || self == {t}.NEG_INFINITY }}
    /// 符号ビットが立っているか（-0.0 と負の NaN を含む）
    pub fn is_sign_negative(self) -> bool {{ (self.to_bits() >> {bm1}) == 1 }}
    pub fn is_sign_positive(self) -> bool {{ !self.is_sign_negative() }}
    /// 1.0・-1.0（符号ビットによる）か NaN
    pub fn signum(self) -> {t} {{ if self.is_nan() {{ self }} else if self.is_sign_negative() {{ -1.0 }} else {{ 1.0 }} }}
    pub fn ceil(self) -> {t} {{ -((-self).floor()) }}
    /// 0 の方向に切り捨てる
    pub fn trunc(self) -> {t} {{ if self < 0.0 {{ self.ceil() }} else {{ self.floor() }} }}
    /// 最も近い整数（ちょうど中間なら 0 から遠いほう）
    pub fn round(self) -> {t} {{ if self < 0.0 {{ -((-self + 0.5).floor()) }} else {{ (self + 0.5).floor() }} }}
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
    /// 正接
    pub fn tan(self) -> {t} {{ std.math.tan(self as f64) as {t} }}
    /// 逆正弦（|self| > 1 なら NaN）
    pub fn asin(self) -> {t} {{ std.math.asin(self as f64) as {t} }}
    /// 逆余弦（|self| > 1 なら NaN）
    pub fn acos(self) -> {t} {{ std.math.acos(self as f64) as {t} }}
    /// 逆正接
    pub fn atan(self) -> {t} {{ std.math.atan(self as f64) as {t} }}
    /// 双曲線正弦
    pub fn sinh(self) -> {t} {{ std.math.sinh(self as f64) as {t} }}
    /// 双曲線余弦
    pub fn cosh(self) -> {t} {{ std.math.cosh(self as f64) as {t} }}
    /// 逆双曲線正弦
    pub fn asinh(self) -> {t} {{ std.math.asinh(self as f64) as {t} }}
    /// 逆双曲線余弦
    pub fn acosh(self) -> {t} {{ std.math.acosh(self as f64) as {t} }}
    /// 逆双曲線正接
    pub fn atanh(self) -> {t} {{ std.math.atanh(self as f64) as {t} }}
    /// 2 を底とする対数
    pub fn log2(self) -> {t} {{ std.math.log2(self as f64) as {t} }}
    /// 10 を底とする対数
    pub fn log10(self) -> {t} {{ std.math.log10(self as f64) as {t} }}
    /// 立方根
    pub fn cbrt(self) -> {t} {{ std.math.cbrt(self as f64) as {t} }}
    /// 2 の self 乗
    pub fn exp2(self) -> {t} {{ std.math.exp2(self as f64) as {t} }}
    /// e の self 乗 - 1（self が 0 に近くても精度を失わない）
    pub fn exp_m1(self) -> {t} {{ std.math.expm1(self as f64) as {t} }}
    /// ln(1 + self)（self が 0 に近くても精度を失わない）
    pub fn ln_1p(self) -> {t} {{ std.math.log1p(self as f64) as {t} }}
    /// (sin, cos) の組
    pub fn sin_cos(self) -> ({t}, {t}) {{ (self.sin(), self.cos()) }}
    /// 点 (other, self) の偏角（self が y、other が x。(-π, π]）
    pub fn atan2(self, other: {t}) -> {t} {{ std.math.atan2(self as f64, other as f64) as {t} }}
    /// sqrt(self² + other²)（途中で桁あふれしない）
    pub fn hypot(self, other: {t}) -> {t} {{ std.math.hypot(self as f64, other as f64) as {t} }}
    /// base を底とする対数
    pub fn log(self, base: {t}) -> {t} {{ (std.math.ln(self as f64) / std.math.ln(base as f64)) as {t} }}
    /// self * a + b を1回の丸めで計算する
    pub fn mul_add(self, a: {t}, b: {t}) -> {t} {{ std.math.fma(self as f64, a as f64, b as f64) as {t} }}
    /// 小数部分（self - self.trunc()。符号は self と同じ）
    pub fn fract(self) -> {t} {{ self - self.trunc() }}
    /// 逆数 1 / self
    pub fn recip(self) -> {t} {{ 1.0 / self }}
    /// ラジアンを度に変換する
    pub fn to_degrees(self) -> {t} {{ (self as f64 * (180.0 / std.math.PI)) as {t} }}
    /// 度をラジアンに変換する
    pub fn to_radians(self) -> {t} {{ (self as f64 * (std.math.PI / 180.0)) as {t} }}
    /// 絶対値が self、符号が sign と同じ値
    pub fn copysign(self, sign: {t}) -> {t} {{ if self.is_sign_negative() == sign.is_sign_negative() {{ self }} else {{ -self }} }}
    /// ユークリッド除算の商（剰余が 0 以上になるように切り捨てる）
    pub fn div_euclid(self, rhs: {t}) -> {t} {{
        let q = (self / rhs).trunc()
        if self % rhs < 0.0 {{ if rhs > 0.0 {{ q - 1.0 }} else {{ q + 1.0 }} }} else {{ q }}
    }}
    /// ユークリッド除算の剰余（0 以上 |rhs| 未満）
    pub fn rem_euclid(self, rhs: {t}) -> {t} {{
        let r = self % rhs
        if r < 0.0 {{ r + rhs.abs() }} else {{ r }}
    }}
    /// 整数乗（繰り返し二乗法。n が負なら逆数）
    pub fn powi(self, n: i32) -> {t} {{
        let mut base = self
        let mut e: i64 = if n < 0 {{ -(n as i64) }} else {{ n as i64 }}
        let mut acc: {t} = 1.0
        while e > 0 {{
            if e & 1 == 1 {{ acc = acc * base }}
            base = base * base
            e = e >> 1
        }}
        if n < 0 {{ 1.0 / acc }} else {{ acc }}
    }}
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
    /// 最大の Unicode スカラー値（U+10FFFF）
    pub const MAX: char = '\\u{10FFFF}'
    /// 置き換え文字（U+FFFD）。正しくない UTF-8・UTF-16 の代わりに使う
    pub const REPLACEMENT_CHARACTER: char = '\\u{FFFD}'
    /// 文字の分類（is_alphabetic など）が従う Unicode の版（(15, 0, 0)）
    pub const UNICODE_VERSION: (u8, u8, u8) = (15, 0, 0)
    pub fn is_digit(self) -> bool { self >= '0' && self <= '9' }
    /// 英字（Unicode の Alphabetic。`é`・`漢`・`ア` を含む）か
    pub fn is_alphabetic(self) -> bool {
        if (self as u32) < 128u32 { (self >= 'a' && self <= 'z') || (self >= 'A' && self <= 'Z') } else { std.unicode.is_alphabetic(self) }
    }
    /// 空白（Unicode の White_Space。全角空白 U+3000 などを含む）か
    pub fn is_whitespace(self) -> bool {
        if (self as u32) < 128u32 { self == ' ' || self == '\\n' || self == '\\t' || self == '\\r' || self == '\\u{B}' || self == '\\u{C}' } else { std.unicode.is_whitespace(self) }
    }
    pub fn to_digit(self) -> Option[u32] { if self.is_digit() { Some((self as u32) - 48u32) } else { None } }
    /// 英字か数字か（is_alphabetic または is_numeric）
    pub fn is_alphanumeric(self) -> bool { self.is_alphabetic() || self.is_numeric() }
    /// 数字（Unicode の一般カテゴリ Nd・Nl・No。`٣`・`Ⅻ`・`½` を含む）か
    pub fn is_numeric(self) -> bool { if (self as u32) < 128u32 { self.is_digit() } else { std.unicode.is_numeric(self) } }
    /// 大文字（Unicode の Uppercase）か
    pub fn is_uppercase(self) -> bool { if (self as u32) < 128u32 { self >= 'A' && self <= 'Z' } else { std.unicode.is_uppercase(self) } }
    /// 小文字（Unicode の Lowercase）か
    pub fn is_lowercase(self) -> bool { if (self as u32) < 128u32 { self >= 'a' && self <= 'z' } else { std.unicode.is_lowercase(self) } }
    /// 大文字にした文字の並び（`ß` → `SS` のように2〜3文字になることがある）
    pub fn to_uppercase(self) -> std.unicode.ToUppercase { std.unicode.ToUppercase { m: std.unicode.CaseMapping.new(std.unicode.to_upper(self)) } }
    /// 小文字にした文字の並び（`İ` → `i̇` のように2文字になることがある）
    pub fn to_lowercase(self) -> std.unicode.ToLowercase { std.unicode.ToLowercase { m: std.unicode.CaseMapping.new(std.unicode.to_lower(self)) } }
    /// 制御文字（U+0000〜U+001F、U+007F〜U+009F）か
    pub fn is_control(self) -> bool { let v = self as u32; v < 32u32 || (v >= 127u32 && v < 160u32) }
    /// ASCII（U+0000〜U+007F）か
    pub fn is_ascii(self) -> bool { (self as u32) < 128u32 }
    pub fn is_ascii_digit(self) -> bool { self >= '0' && self <= '9' }
    pub fn is_ascii_alphabetic(self) -> bool { self.is_ascii_uppercase() || self.is_ascii_lowercase() }
    pub fn is_ascii_alphanumeric(self) -> bool { self.is_ascii_alphabetic() || self.is_ascii_digit() }
    pub fn is_ascii_uppercase(self) -> bool { self >= 'A' && self <= 'Z' }
    pub fn is_ascii_lowercase(self) -> bool { self >= 'a' && self <= 'z' }
    pub fn is_ascii_hexdigit(self) -> bool { self.is_ascii_digit() || (self >= 'a' && self <= 'f') || (self >= 'A' && self <= 'F') }
    /// ASCII の空白（空白・タブ・改行・改ページ・復帰）か
    pub fn is_ascii_whitespace(self) -> bool { self == ' ' || self == '\\t' || self == '\\n' || self == '\\u{C}' || self == '\\r' }
    /// ASCII の記号（`!`〜`/`、`:`〜`@`、`[`〜`` ` ``、`{`〜`~`）か
    pub fn is_ascii_punctuation(self) -> bool { self.is_ascii_graphic() && !self.is_ascii_alphanumeric() }
    /// ASCII の図形文字（`!`〜`~`）か
    pub fn is_ascii_graphic(self) -> bool { self >= '!' && self <= '~' }
    pub fn is_ascii_control(self) -> bool { let v = self as u32; v < 32u32 || v == 127u32 }
    /// ASCII の小文字なら大文字に、それ以外はそのまま
    pub fn to_ascii_uppercase(self) -> char { if self.is_ascii_lowercase() { ((self as u32) - 32u32) as u8 as char } else { self } }
    /// ASCII の大文字なら小文字に、それ以外はそのまま
    pub fn to_ascii_lowercase(self) -> char { if self.is_ascii_uppercase() { ((self as u32) + 32u32) as u8 as char } else { self } }
    /// ASCII の大文字・小文字を区別せずに等しいか
    pub fn eq_ignore_ascii_case(self, other: char) -> bool { self.to_ascii_lowercase() == other.to_ascii_lowercase() }
    /// 基数 radix（2〜36）の数字としての値
    pub fn to_digit_radix(self, radix: u32) -> Option[u32] {
        let v = self as u32
        let d = if self >= '0' && self <= '9' { v - 48u32 } else if self >= 'a' && self <= 'z' { v - 87u32 } else if self >= 'A' && self <= 'Z' { v - 55u32 } else { return None }
        if d < radix { Some(d) } else { None }
    }
    /// 値 d の基数 radix（2〜36）の数字。d が radix 以上なら None
    pub fn from_digit(d: u32, radix: u32) -> Option[char] {
        if d >= radix || radix > 36u32 { return None }
        if d < 10u32 { Some((d + 48u32) as u8 as char) } else { Some((d + 87u32) as u8 as char) }
    }
    /// Unicode スカラー値なら char にする（サロゲートと U+10FFFF を超える値は None）
    pub fn from_u32(v: u32) -> Option[char] {
        if v > 1114111u32 || (v >= 55296u32 && v <= 57343u32) { return None }
        // SAFETY: サロゲートと範囲外の値を除いたので、有効な Unicode スカラー値である
        Some(unsafe { std.intrinsics.transmute[u32, char](v) })
    }
    /// 確かめずに文字にする
    ///
    /// # Safety
    /// v は有効な Unicode スカラー値（0x10FFFF 以下で、サロゲート 0xD800〜0xDFFF でない）であること
    pub unsafe fn from_u32_unchecked(v: u32) -> char {
        // SAFETY: 呼び出し側の約束による
        unsafe { std.intrinsics.transmute[u32, char](v) }
    }
    /// UTF-8 で表したときのバイト数
    pub fn len_utf8(self) -> usize { let v = self as u32; if v < 128u32 { 1 } else if v < 2048u32 { 2 } else if v < 65536u32 { 3 } else { 4 } }
    /// UTF-16 で表したときの符号単位の数（1 か 2）
    pub fn len_utf16(self) -> usize { if (self as u32) < 65536u32 { 1 } else { 2 } }
    /// dst の先頭に UTF-8 で書き込み、書き込んだ部分を文字列として返す。dst が len_utf8() より短ければパニック
    pub fn encode_utf8(self, dst: &mut []u8) -> &mut str {
        let n = self.len_utf8()
        if dst.len() < n { panic("encode_utf8: buffer too small") }
        let v = self as u32
        if n == 1 {
            dst[0] = v as u8
        } else if n == 2 {
            dst[0] = (192u32 | (v >> 6u32)) as u8
            dst[1] = (128u32 | (v & 63u32)) as u8
        } else if n == 3 {
            dst[0] = (224u32 | (v >> 12u32)) as u8
            dst[1] = (128u32 | ((v >> 6u32) & 63u32)) as u8
            dst[2] = (128u32 | (v & 63u32)) as u8
        } else {
            dst[0] = (240u32 | (v >> 18u32)) as u8
            dst[1] = (128u32 | ((v >> 12u32) & 63u32)) as u8
            dst[2] = (128u32 | ((v >> 6u32) & 63u32)) as u8
            dst[3] = (128u32 | (v & 63u32)) as u8
        }
        // SAFETY: 先頭 n バイトに1文字の正しい UTF-8 を書き込んだ
        unsafe { std.intrinsics.str_from_utf8_unchecked_mut(&mut dst[0..n]) }
    }
    /// dst の先頭に UTF-16 で書き込み、書き込んだ部分を返す。dst が len_utf16() より短ければパニック
    pub fn encode_utf16(self, dst: &mut []u16) -> &mut []u16 {
        let n = self.len_utf16()
        if dst.len() < n { panic("encode_utf16: buffer too small") }
        let v = self as u32
        if n == 1 {
            dst[0] = v as u16
        } else {
            let w = v - 65536u32
            dst[0] = (55296u32 | (w >> 10u32)) as u16
            dst[1] = (56320u32 | (w & 1023u32)) as u16
        }
        &mut dst[0..n]
    }
    /// 1文字の文字列
    pub fn to_string(self) -> String { let mut s = String.new(); s.push(self); s }
    /// Unicode のエスケープの形（u と 16 進の番号。§13.5a）
    pub fn escape_unicode(self) -> std.char.EscapeUnicode { std.char.escape_unicode(self) }
    /// 文字列リテラルとして読める形：タブ・復帰・改行・引用符・逆スラッシュはエスケープし、表示できる ASCII（U+0020〜U+007E）はそのまま、ほかは Unicode のエスケープ（§13.5a）
    pub fn escape_default(self) -> std.char.EscapeDefault { std.char.escape_default(self) }
    /// `{:?}` が使う形：NUL・タブ・復帰・改行・引用符・逆スラッシュはエスケープし、表示できない文字と結合文字は Unicode のエスケープ、ほかはそのまま（§13.5a）
    pub fn escape_debug(self) -> std.char.EscapeDebug { std.char.escape_debug(self) }
    /// 表示できる文字か（制御文字・書式文字・私用文字・未割当て・空白以外の区切り文字でない）
    pub fn is_printable(self) -> bool { std.unicode.is_printable(self) }
    /// 直前の文字に結合する文字（Unicode の Grapheme_Extend）か
    pub fn is_grapheme_extend(self) -> bool { std.unicode.is_grapheme_extend(self) }
}
/// 文字の範囲の反復（§13.5）：Unicode スカラー値の順に進み、サロゲート（U+D800〜U+DFFF）を飛ばす
fn char_succ(c: char) -> char {
    let v = c as u32
    let n = if v == 55295u32 { 57344u32 } else { v + 1u32 }
    match char.from_u32(n) { Some(x) => x, None => panic("overflow in char range") }
}
fn char_pred(c: char) -> char {
    let v = c as u32
    let n = if v == 57344u32 { 55295u32 } else { v - 1u32 }
    match char.from_u32(n) { Some(x) => x, None => panic("overflow in char range") }
}
/// start 以上 end 未満の文字の数（start <= end のとき）
fn char_dist(start: char, end: char) -> usize {
    let a = start as u32
    let b = end as u32
    let mut d = (b - a) as usize
    if a <= 55295u32 && b >= 57344u32 { d = d - 2048 }
    d
}
impl std.iter.Iterator for std.ops.Range[char] {
    type Item = char
    fn size_hint(&self) -> (usize, Option[usize]) {
        if self.start >= self.end { return (0, Some(0)) }
        let d = char_dist(self.start, self.end)
        (d, Some(d))
    }
    fn next(&mut self) -> Option[char] {
        if self.start < self.end {
            let v = self.start
            self.start = char_succ(v)
            Some(v)
        } else {
            None
        }
    }
}
impl std.iter.DoubleEndedIterator for std.ops.Range[char] {
    fn next_back(&mut self) -> Option[char] {
        if self.start < self.end {
            self.end = char_pred(self.end)
            Some(self.end)
        } else {
            None
        }
    }
}
impl std.iter.Iterator for std.ops.RangeInclusive[char] {
    type Item = char
    fn size_hint(&self) -> (usize, Option[usize]) {
        if self.start > self.end { return (0, Some(0)) }
        let d = char_dist(self.start, self.end) + 1
        (d, Some(d))
    }
    fn next(&mut self) -> Option[char] {
        if self.start > self.end { return None }
        let v = self.start
        if v == self.end {
            if v > '\\u{0}' { self.end = char_pred(v) } else { self.start = char_succ(v) }
        } else {
            self.start = char_succ(v)
        }
        Some(v)
    }
}
impl std.iter.DoubleEndedIterator for std.ops.RangeInclusive[char] {
    fn next_back(&mut self) -> Option[char] {
        if self.start > self.end { return None }
        let v = self.end
        if v == self.start {
            if v < '\\u{10FFFF}' { self.start = char_succ(v) } else { self.end = char_pred(v) }
        } else {
            self.end = char_pred(v)
        }
        Some(v)
    }
}
impl std.iter.Iterator for std.ops.RangeFrom[char] {
    type Item = char
    fn size_hint(&self) -> (usize, Option[usize]) {
        let d = char_dist(self.start, '\\u{10FFFF}') + 1
        (d, Some(d))
    }
    /// 終わりのない範囲 `c..`：U+10FFFF を越えて進めるとパニックする
    fn next(&mut self) -> Option[char] {
        let v = self.start
        self.start = char_succ(v)
        Some(v)
    }
}
""")
# 演算子のトレイトの実装（§8.7）：ジェネリックなコード（T: Add[Output = T]）からプリミティブ型の演算子を使えるようにする
ARITH = [("Add", "add", "+"), ("Sub", "sub", "-"), ("Mul", "mul", "*"), ("Div", "div", "/"), ("Rem", "rem", "%")]
BITS = [("BitAnd", "bitand", "&"), ("BitOr", "bitor", "|"), ("BitXor", "bitxor", "^")]
SHIFTS = [("Shl", "shl", "<<"), ("Shr", "shr", ">>")]
def op_impls(t, ops, neg, notop):
    r = []
    for tr, m, sym in ops:
        r.append(f"impl std.ops.{tr} for {t} {{ type Output = {t}; fn {m}(self, rhs: {t}) -> {t} {{ self {sym} rhs }} }}")
        r.append(f"impl std.ops.{tr}Assign for {t} {{ fn {m}_assign(&mut self, rhs: {t}) {{ *self {sym}= rhs }} }}")
    if neg:
        r.append(f"impl std.ops.Neg for {t} {{ type Output = {t}; fn neg(self) -> {t} {{ -self }} }}")
    if notop:
        r.append(f"impl std.ops.Not for {t} {{ type Output = {t}; fn not(self) -> {t} {{ !self }} }}")
    return "\n".join(r) + "\n"
for t in ["i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize"]:
    out.append(op_impls(t, ARITH + BITS + SHIFTS, t.startswith("i"), True))
for t in ["f32", "f64"]:
    out.append(op_impls(t, ARITH, True, False))
out.append(op_impls("bool", BITS, False, True))
# 情報を失わない変換の From（§13.10b）：整数の拡大、整数・f32 から浮動小数点数、bool から整数、char と u8・u32 など
def from_impls():
    bits = {"8": 8, "16": 16, "32": 32, "64": 64, "128": 128}
    r = []
    def imp(src, dst, body):
        r.append(f"impl std.convert.From[{src}] for {dst} {{ fn from(value: {src}) -> {dst} {{ {body} }} }}")
    for a, an in bits.items():
        for b, bn in bits.items():
            if bn > an:
                imp(f"u{a}", f"u{b}", f"value as u{b}")
                imp(f"i{a}", f"i{b}", f"value as i{b}")
                imp(f"u{a}", f"i{b}", f"value as i{b}")
    # usize・isize は 16 ビット以上と決めている
    for src, dst in [("u8", "usize"), ("u16", "usize"), ("u8", "isize"), ("i8", "isize"), ("i16", "isize")]:
        imp(src, dst, f"value as {dst}")
    for src in ["i8", "i16", "u8", "u16"]:
        imp(src, "f32", "value as f32")
    for src in ["i8", "i16", "i32", "u8", "u16", "u32", "f32"]:
        imp(src, "f64", "value as f64")
    for dst in ["i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize"]:
        imp("bool", dst, f"if value {{ 1 }} else {{ 0 }}")
    for dst in ["u32", "u64", "u128"]:
        imp("char", dst, f"value as {dst}")
    imp("u8", "char", "value as char")
    return "\n".join(r) + "\n"
out.append(from_impls())

def try_from_impls():
    """整数どうしの TryFrom（§13.10b）。From がある組は From からの包括実装（誤りは Infallible）に任せ、
    それ以外の組は、値が変換先の範囲に入らなければ TryFromIntError を返す。usize・isize は 64 ビット"""
    ints = ["u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize"]
    bits = {"8": 8, "16": 16, "32": 32, "64": 64, "128": 128}
    has_from = set()
    for a, an in bits.items():
        for b, bn in bits.items():
            if bn > an:
                has_from |= {(f"u{a}", f"u{b}"), (f"i{a}", f"i{b}"), (f"u{a}", f"i{b}")}
    has_from |= {("u8", "usize"), ("u16", "usize"), ("u8", "isize"), ("i8", "isize"), ("i16", "isize")}
    r = []
    for src in ints:
        for dst in ints:
            if src == dst or (src, dst) in has_from:
                continue
            ss, ds = src[0] == "i", dst[0] == "i"
            if ss and ds:
                ok = f"(value as i128) >= ({dst}.MIN as i128) && (value as i128) <= ({dst}.MAX as i128)"
            elif ss and not ds:
                ok = f"value >= 0 && (value as u128) <= ({dst}.MAX as u128)"
            else:
                ok = f"(value as u128) <= ({dst}.MAX as u128)"
            r.append(f"impl std.convert.TryFrom[{src}] for {dst} {{ type Error = std.convert.TryFromIntError; "
                     f"fn try_from(value: {src}) -> Result[{dst}, std.convert.TryFromIntError] {{ "
                     f"if {ok} {{ Ok(value as {dst}) }} else {{ Err(std.convert.TryFromIntError {{}}) }} }} }}")
    return "\n".join(r) + "\n"
out.append(try_from_impls())
print("\n".join(out))

# u8 の ASCII の判定と変換（§13.5e）
U8_ASCII = r'''
/// バイトの ASCII の判定と変換（§13.5e）。ASCII 以外のバイト（128 以上）はどの分類にも入らず、変換しても変わらない
impl u8 {
    /// ASCII（0〜127）か
    pub fn is_ascii(&self) -> bool { *self < 128u8 }
    pub fn is_ascii_digit(&self) -> bool { *self >= b'0' && *self <= b'9' }
    pub fn is_ascii_uppercase(&self) -> bool { *self >= b'A' && *self <= b'Z' }
    pub fn is_ascii_lowercase(&self) -> bool { *self >= b'a' && *self <= b'z' }
    pub fn is_ascii_alphabetic(&self) -> bool { self.is_ascii_uppercase() || self.is_ascii_lowercase() }
    pub fn is_ascii_alphanumeric(&self) -> bool { self.is_ascii_alphabetic() || self.is_ascii_digit() }
    pub fn is_ascii_hexdigit(&self) -> bool { self.is_ascii_digit() || (*self >= b'a' && *self <= b'f') || (*self >= b'A' && *self <= b'F') }
    pub fn is_ascii_octdigit(&self) -> bool { *self >= b'0' && *self <= b'7' }
    /// 空白（空白・タブ・改行・改ページ・復帰。垂直タブは含まない）か
    pub fn is_ascii_whitespace(&self) -> bool { *self == b' ' || *self == b'\t' || *self == b'\n' || *self == 12u8 || *self == b'\r' }
    /// 図形文字（`!`〜`~`）か
    pub fn is_ascii_graphic(&self) -> bool { *self >= b'!' && *self <= b'~' }
    pub fn is_ascii_punctuation(&self) -> bool { self.is_ascii_graphic() && !self.is_ascii_alphanumeric() }
    pub fn is_ascii_control(&self) -> bool { *self < 32u8 || *self == 127u8 }
    pub fn to_ascii_uppercase(&self) -> u8 { if self.is_ascii_lowercase() { *self - 32u8 } else { *self } }
    pub fn to_ascii_lowercase(&self) -> u8 { if self.is_ascii_uppercase() { *self + 32u8 } else { *self } }
    pub fn make_ascii_uppercase(&mut self) { *self = self.to_ascii_uppercase() }
    pub fn make_ascii_lowercase(&mut self) { *self = self.to_ascii_lowercase() }
    /// ASCII の大文字・小文字を区別せずに等しいか
    pub fn eq_ignore_ascii_case(&self, other: &u8) -> bool { self.to_ascii_lowercase() == other.to_ascii_lowercase() }
}
'''
print(U8_ASCII, end="")
