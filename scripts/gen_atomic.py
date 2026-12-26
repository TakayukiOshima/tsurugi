#!/usr/bin/env python3
"""library/std/atomic.tsr を生成する（§13.8a）。

整数のアトミック型（AtomicU8 … AtomicIsize）・AtomicBool・AtomicPtr[T] を、同じ形の API で作る。
使い方: python3 scripts/gen_atomic.py > library/std/atomic.tsr
"""

INTS = [
    ("AtomicU8", "u8", False), ("AtomicU16", "u16", False), ("AtomicU32", "u32", False),
    ("AtomicU64", "u64", False), ("AtomicUsize", "usize", False),
    ("AtomicI8", "i8", True), ("AtomicI16", "i16", True), ("AtomicI32", "i32", True),
    ("AtomicI64", "i64", True), ("AtomicIsize", "isize", True),
]

HEADER = '''//! アトミック型（LR-04、§13.8a）。SMP のカーネルやユーザ空間ランタイムでの同期に使う。
//! アトミック型は「共有参照（&self）を通じた変更」が許される唯一の型である。参照実装は &T に readonly や noalias を付けないため、
//! 内部の値は常にアトミック命令でのみ読み書きする（通常の読み書きと混ぜない）。
//!
//! このファイルは scripts/gen_atomic.py が生成する（直接編集しない）。

use std.intrinsics

/// メモリオーダリング（C++ / LLVM と同じ意味）
@derive(Clone, Copy, Eq, Debug)
pub enum Ordering {
    Relaxed
    Release
    Acquire
    AcqRel
    SeqCst
}

/// 読み出しのオーダー（Release・AcqRel は読み出しに使えない。使うとパニックし、呼出し元の位置を報告する）
@track_caller
fn load_ord(o: Ordering) -> u8 {
    match o {
        Ordering.Relaxed => 0
        Ordering.Acquire => 2
        Ordering.SeqCst => 4
        Ordering.Release => panic("there is no such thing as a release load")
        Ordering.AcqRel => panic("there is no such thing as an acquire-release load")
    }
}

/// 書込みのオーダー（Acquire・AcqRel は書込みに使えない）
@track_caller
fn store_ord(o: Ordering) -> u8 {
    match o {
        Ordering.Relaxed => 0
        Ordering.Release => 1
        Ordering.SeqCst => 4
        Ordering.Acquire => panic("there is no such thing as an acquire store")
        Ordering.AcqRel => panic("there is no such thing as an acquire-release store")
    }
}

/// compare_exchange のオーダー：成功時のオーダーを、失敗時（読み出し）のオーダーで強める
@track_caller
fn cas_ord(success: Ordering, failure: Ordering) -> u8 {
    let f = match failure {
        Ordering.Release => panic("there is no such thing as a release failure ordering")
        Ordering.AcqRel => panic("there is no such thing as an acquire-release failure ordering")
        _ => load_ord(failure)
    }
    let s = match success {
        Ordering.Relaxed => 0u8
        Ordering.Release => 1
        Ordering.Acquire => 2
        Ordering.AcqRel => 3
        Ordering.SeqCst => 4
    }
    if f == 4 { return 4 }
    if f == 2 {
        if s == 0 { return 2 }
        if s == 1 { return 3 }
    }
    s
}
'''

# 読み書きの組の命令（オーダーは 0〜4 のどれでもよい）
def rmw(intr, ty, p, v):
    arms = "\n".join(
        f"                Ordering.{n} => intrinsics.{intr}[{ty}, {i}]({p}, {v})"
        for i, n in enumerate(["Relaxed", "Release", "Acquire", "AcqRel", "SeqCst"])
    )
    return f"""        // SAFETY: p は self が生きている間有効で、整列している
        unsafe {{
            match o {{
{arms}
            }}
        }}"""


def load_body(ty):
    return f"""        let p = self.ptr() as *const {ty}
        // SAFETY: p は self が生きている間有効で、整列している
        unsafe {{
            match load_ord(o) {{
                0 => intrinsics.atomic_load[{ty}, 0](p)
                2 => intrinsics.atomic_load[{ty}, 2](p)
                _ => intrinsics.atomic_load[{ty}, 4](p)
            }}
        }}"""


def store_stmt(ty, v):
    return f"""        // SAFETY: p は self が生きている間有効で、整列している
        unsafe {{
            match store_ord(o) {{
                0 => intrinsics.atomic_store[{ty}, 0](p, {v})
                1 => intrinsics.atomic_store[{ty}, 1](p, {v})
                _ => intrinsics.atomic_store[{ty}, 4](p, {v})
            }}
        }}"""


def cas_expr(ty, cur, new):
    arms = "\n".join(f"                {i} => intrinsics.atomic_cas[{ty}, {i}](p, {cur}, {new})" for i in range(4))
    return f"""        // SAFETY: p は self が生きている間有効で、整列している
        let prev = unsafe {{
            match cas_ord(success, failure) {{
{arms}
                _ => intrinsics.atomic_cas[{ty}, 4](p, {cur}, {new})
            }}
        }}"""


def common(name, ty, gen=""):
    """load・store・swap・compare_exchange・fetch_update・get_mut・into_inner・as_ptr"""
    return f"""    /// 値を読む（オーダーは Relaxed・Acquire・SeqCst）
    @track_caller
    pub fn load(&self, o: Ordering) -> {ty} {{
{load_body(ty)}
    }}
    /// 値を書く（オーダーは Relaxed・Release・SeqCst）
    @track_caller
    pub fn store(&self, v: {ty}, o: Ordering) {{
        let p = self.ptr()
{store_stmt(ty, "v")}
    }}
    /// v に置き換え、直前の値を返す
    pub fn swap(&self, v: {ty}, o: Ordering) -> {ty} {{
        let p = self.ptr()
{rmw("atomic_swap", ty, "p", "v")}
    }}
    /// 値が current なら new に置き換えて Ok(直前の値)、違えば置き換えずに Err(今の値)。
    /// success は置き換えたときの、failure は置き換えなかったとき（読み出し）のオーダー
    @track_caller
    pub fn compare_exchange(&self, current: {ty}, new: {ty}, success: Ordering, failure: Ordering) -> Result[{ty}, {ty}] {{
        let p = self.ptr()
{cas_expr(ty, "current", "new")}
        if prev == current {{ Ok(prev) }} else {{ Err(prev) }}
    }}
    /// compare_exchange と同じ（この処理系では見かけの失敗をしない）
    @track_caller
    pub fn compare_exchange_weak(&self, current: {ty}, new: {ty}, success: Ordering, failure: Ordering) -> Result[{ty}, {ty}] {{
        self.compare_exchange(current, new, success, failure)
    }}
    /// f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
    @track_caller
    pub fn fetch_update[F: FnMut({ty}) -> Option[{ty}]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[{ty}, {ty}] {{
        let mut prev = self.load(fetch_order)
        loop {{
            match f(prev) {{
                Some(next) => match self.compare_exchange_weak(prev, next, set_order, fetch_order) {{
                    Ok(x) => return Ok(x)
                    Err(x) => prev = x
                }}
                None => return Err(prev)
            }}
        }}
    }}
    /// 排他的に借りているので、アトミック命令なしで中身を変えられる
    pub fn get_mut(&mut self) -> &mut {ty} {{
        // SAFETY: &mut self なので、ほかに同時にアクセスするスレッドはない
        unsafe {{ &mut *self.ptr() }}
    }}
    pub fn into_inner(self) -> {ty} {{ self.load(Ordering.Relaxed) }}
    /// 中身へのポインタ（futex などの OS の呼出しに渡す）
    pub fn as_ptr(&self) -> *mut {ty} {{ self.ptr() }}
"""


def gen_int(name, ty, signed):
    bits = ty[1:]
    width = {"size": "ポインタと同じ幅の", "8": "8 ビットの", "16": "16 ビットの", "32": "32 ビットの", "64": "64 ビットの"}[bits]
    kind = "符号付き" if signed else "符号なし"
    fetch = "\n".join(
        f"""    /// {doc}し、直前の値を返す{note}
    pub fn {m}(&self, v: {ty}, o: Ordering) -> {ty} {{
        let p = self.ptr()
{rmw(intr, ty, "p", "v")}
    }}"""
        for m, intr, doc, note in [
            ("fetch_add", "atomic_fetch_add", "v を足", "（桁あふれは折り返す）"),
            ("fetch_sub", "atomic_fetch_sub", "v を引", "（桁あふれは折り返す）"),
            ("fetch_and", "atomic_fetch_and", "v とのビット積に", ""),
            ("fetch_or", "atomic_fetch_or", "v とのビット和に", ""),
            ("fetch_xor", "atomic_fetch_xor", "v との排他的論理和に", ""),
        ]
    )
    return f"""/// {width}{kind}アトミック整数
@repr(C)
pub struct {name} {{
    v: {ty}
}}

impl {name} {{
    pub fn new(v: {ty}) -> {name} {{ {name} {{ v: v }} }}
    fn ptr(&self) -> *mut {ty} {{ &self.v as *const {ty} as *mut {ty} }}
{common(name, ty)}{fetch}
    /// !(値 & v) にし、直前の値を返す
    pub fn fetch_nand(&self, v: {ty}, o: Ordering) -> {ty} {{
        match self.fetch_update(o, Ordering.Relaxed, |x| Some(!(x & v))) {{ Ok(x) => x, Err(x) => x }}
    }}
    /// 大きいほうにし、直前の値を返す
    pub fn fetch_max(&self, v: {ty}, o: Ordering) -> {ty} {{
        match self.fetch_update(o, Ordering.Relaxed, |x| Some(if v > x {{ v }} else {{ x }})) {{ Ok(x) => x, Err(x) => x }}
    }}
    /// 小さいほうにし、直前の値を返す
    pub fn fetch_min(&self, v: {ty}, o: Ordering) -> {ty} {{
        match self.fetch_update(o, Ordering.Relaxed, |x| Some(if v < x {{ v }} else {{ x }})) {{ Ok(x) => x, Err(x) => x }}
    }}
}}

impl std.default.Default for {name} {{
    fn default() -> {name} {{ {name}.new(0) }}
}}
impl std.convert.From[{ty}] for {name} {{
    fn from(v: {ty}) -> {name} {{ {name}.new(v) }}
}}
impl std.fmt.Debug for {name} {{
    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {{ std.fmt.Debug.fmt(&self.load(Ordering.Relaxed), f) }}
}}
"""


BOOL = '''/// アトミックな真偽値（内部は u8 の 0 か 1）
@repr(C)
pub struct AtomicBool {
    v: u8
}

impl AtomicBool {
    pub fn new(v: bool) -> AtomicBool { AtomicBool { v: if v { 1 } else { 0 } } }
    fn ptr(&self) -> *mut u8 { &self.v as *const u8 as *mut u8 }
    /// 値を読む（オーダーは Relaxed・Acquire・SeqCst）
    @track_caller
    pub fn load(&self, o: Ordering) -> bool {
''' + load_body("u8") + ''' != 0
    }
    /// 値を書く（オーダーは Relaxed・Release・SeqCst）
    @track_caller
    pub fn store(&self, v: bool, o: Ordering) {
        let p = self.ptr()
        let x: u8 = if v { 1 } else { 0 }
''' + store_stmt("u8", "x") + '''
    }
    /// v に置き換え、直前の値を返す（スピンロックの取得に使う）
    pub fn swap(&self, v: bool, o: Ordering) -> bool {
        let p = self.ptr()
        let x: u8 = if v { 1 } else { 0 }
        let r = {
''' + rmw("atomic_swap", "u8", "p", "x") + '''
        }
        r != 0
    }
    /// 値が current なら new に置き換えて Ok(直前の値)、違えば Err(今の値)
    @track_caller
    pub fn compare_exchange(&self, current: bool, new: bool, success: Ordering, failure: Ordering) -> Result[bool, bool] {
        let p = self.ptr()
        let c: u8 = if current { 1 } else { 0 }
        let n: u8 = if new { 1 } else { 0 }
''' + cas_expr("u8", "c", "n") + '''
        if prev == c { Ok(prev != 0) } else { Err(prev != 0) }
    }
    /// compare_exchange と同じ（この処理系では見かけの失敗をしない）
    @track_caller
    pub fn compare_exchange_weak(&self, current: bool, new: bool, success: Ordering, failure: Ordering) -> Result[bool, bool] {
        self.compare_exchange(current, new, success, failure)
    }
    /// v との論理積にし、直前の値を返す
    pub fn fetch_and(&self, v: bool, o: Ordering) -> bool {
        let p = self.ptr()
        let x: u8 = if v { 1 } else { 0 }
        let r = {
''' + rmw("atomic_fetch_and", "u8", "p", "x") + '''
        }
        r != 0
    }
    /// v との論理和にし、直前の値を返す
    pub fn fetch_or(&self, v: bool, o: Ordering) -> bool {
        let p = self.ptr()
        let x: u8 = if v { 1 } else { 0 }
        let r = {
''' + rmw("atomic_fetch_or", "u8", "p", "x") + '''
        }
        r != 0
    }
    /// v との排他的論理和にし、直前の値を返す
    pub fn fetch_xor(&self, v: bool, o: Ordering) -> bool {
        let p = self.ptr()
        let x: u8 = if v { 1 } else { 0 }
        let r = {
''' + rmw("atomic_fetch_xor", "u8", "p", "x") + '''
        }
        r != 0
    }
    /// !(値 && v) にし、直前の値を返す
    pub fn fetch_nand(&self, v: bool, o: Ordering) -> bool {
        match self.fetch_update(o, Ordering.Relaxed, |x| Some(!(x && v))) { Ok(x) => x, Err(x) => x }
    }
    /// 反転し、直前の値を返す
    pub fn fetch_not(&self, o: Ordering) -> bool { self.fetch_xor(true, o) }
    /// f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
    @track_caller
    pub fn fetch_update[F: FnMut(bool) -> Option[bool]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[bool, bool] {
        let mut prev = self.load(fetch_order)
        loop {
            match f(prev) {
                Some(next) => match self.compare_exchange_weak(prev, next, set_order, fetch_order) {
                    Ok(x) => return Ok(x)
                    Err(x) => prev = x
                }
                None => return Err(prev)
            }
        }
    }
    /// 排他的に借りているので、アトミック命令なしで中身を変えられる
    pub fn get_mut(&mut self) -> &mut bool {
        // SAFETY: &mut self なのでほかにアクセスするスレッドはなく、中身はいつも 0 か 1（bool として正しい）
        unsafe { &mut *(self.ptr() as *mut bool) }
    }
    pub fn into_inner(self) -> bool { self.load(Ordering.Relaxed) }
    pub fn as_ptr(&self) -> *mut bool { self.ptr() as *mut bool }
}

impl std.default.Default for AtomicBool {
    fn default() -> AtomicBool { AtomicBool.new(false) }
}
impl std.convert.From[bool] for AtomicBool {
    fn from(v: bool) -> AtomicBool { AtomicBool.new(v) }
}
impl std.fmt.Debug for AtomicBool {
    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.load(Ordering.Relaxed), f) }
}
'''

PTR = '''/// アトミックな生ポインタ。指す先の所有や寿命は扱わない（読み書きは利用者が unsafe で行う）
@repr(C)
pub struct AtomicPtr[T] {
    p: *mut T
}

// SAFETY: 中身のポインタはアトミック命令でのみ読み書きする。ポインタの値を共有・移動するだけで、指す先にはアクセスしない
unsafe impl[T] Send for AtomicPtr[T] {}
// SAFETY: 同上
unsafe impl[T] Share for AtomicPtr[T] {}

impl[T] AtomicPtr[T] {
    pub fn new(p: *mut T) -> AtomicPtr[T] { AtomicPtr { p: p } }
    fn ptr(&self) -> *mut *mut T { &self.p as *const *mut T as *mut *mut T }
''' + common("AtomicPtr", "*mut T") + '''}

impl[T] std.default.Default for AtomicPtr[T] {
    fn default() -> AtomicPtr[T] { AtomicPtr.new(std.ptr.null_mut[T]()) }
}
impl[T] std.convert.From[*mut T] for AtomicPtr[T] {
    fn from(p: *mut T) -> AtomicPtr[T] { AtomicPtr.new(p) }
}
impl[T] std.fmt.Debug for AtomicPtr[T] {
    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.load(Ordering.Relaxed), f) }
}
'''

FOOTER = '''/// メモリフェンス
pub fn fence(o: Ordering) {
    match o {
        Ordering.Relaxed => {}
        Ordering.Release => intrinsics.fence[1]()
        Ordering.Acquire => intrinsics.fence[2]()
        Ordering.AcqRel => intrinsics.fence[3]()
        Ordering.SeqCst => intrinsics.fence[4]()
    }
}

/// コンパイラだけに対するフェンス（この処理系では fence と同じ）
pub fn compiler_fence(o: Ordering) { fence(o) }

/// volatile 読み出し（MMIO 用）
///
/// # Safety
/// p は有効で整列した T を指すこと
pub unsafe fn read_volatile[T](p: *const T) -> T { intrinsics.volatile_load(p) }

/// volatile 書込み（MMIO 用）
///
/// # Safety
/// p は有効で整列した T を指すこと
pub unsafe fn write_volatile[T](p: *mut T, v: T) { intrinsics.volatile_store(p, v) }
'''

if __name__ == "__main__":
    out = [HEADER]
    for name, ty, signed in INTS:
        out.append(gen_int(name, ty, signed))
    out.append(BOOL)
    out.append(PTR)
    out.append(FOOTER)
    print("\n".join(out), end="")
