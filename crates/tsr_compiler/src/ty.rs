//! 型の表現（基本設計書 4章）。型は不変で Rc により共有する。

use std::fmt;
use std::rc::Rc;

/// `dyn Tr + Send` の自動トレイト（TyKind::Dyn の第3要素のビット）
pub const AUTO_SEND: u8 = 1;
pub const AUTO_SHARE: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DefId(pub u32);

/// DefId を書き出すときの表（増分コンパイルのキャッシュ。§15.4.1）。表を使う間は、DefId をその本体で
/// 現れた順の番号で書き、本体ごとに番号 → 定義の安定な番号の表を添える。読むときは、今回のビルドの
/// DefId に付け直す。関数を足して DefId がずれても、キャッシュを使い回せる
pub mod def_table {
    use super::DefId;
    use std::cell::RefCell;
    use std::collections::HashMap;

    enum Mode {
        Off,
        Write(HashMap<DefId, u32>, Vec<DefId>),
        Read(Vec<DefId>),
    }

    thread_local! {
        static M: RefCell<Mode> = const { RefCell::new(Mode::Off) };
    }

    /// f の中で書いた DefId を、現れた順に返す
    pub fn write_scope<R>(f: impl FnOnce() -> R) -> (R, Vec<DefId>) {
        let old = M.with(|m| std::mem::replace(&mut *m.borrow_mut(), Mode::Write(HashMap::new(), vec![])));
        let r = f();
        let t = M.with(|m| match std::mem::replace(&mut *m.borrow_mut(), old) {
            Mode::Write(_, v) => v,
            _ => vec![],
        });
        (r, t)
    }

    /// 書いたときの表（番号 → 今回の DefId）で読む
    pub fn read_scope<R>(table: Vec<DefId>, f: impl FnOnce() -> R) -> R {
        let old = M.with(|m| std::mem::replace(&mut *m.borrow_mut(), Mode::Read(table)));
        let r = f();
        M.with(|m| *m.borrow_mut() = old);
        r
    }

    impl serde::Serialize for DefId {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            let v = M.with(|m| match &mut *m.borrow_mut() {
                Mode::Write(map, v) => {
                    let n = map.len() as u32;
                    *map.entry(*self).or_insert_with(|| {
                        v.push(*self);
                        n
                    })
                }
                _ => self.0,
            });
            s.serialize_u32(v)
        }
    }

    impl<'de> serde::Deserialize<'de> for DefId {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<DefId, D::Error> {
            let v = <u32 as serde::Deserialize>::deserialize(d)?;
            M.with(|m| match &*m.borrow() {
                Mode::Read(t) => t.get(v as usize).copied().ok_or_else(|| serde::de::Error::custom("bad def index")),
                _ => Ok(DefId(v)),
            })
        }
    }

    thread_local! {
        static NAMES: RefCell<Option<std::rc::Rc<Vec<[u8; 16]>>>> = const { RefCell::new(None) };
    }

    /// f の中では、型の Debug 表示が定義を安定な番号で表す（記号名のハッシュに使う）
    pub fn with_stable_names<R>(ids: std::rc::Rc<Vec<[u8; 16]>>, f: impl FnOnce() -> R) -> R {
        let old = NAMES.with(|n| n.borrow_mut().replace(ids));
        let r = f();
        NAMES.with(|n| *n.borrow_mut() = old);
        r
    }

    /// 型の Debug 表示での定義の名前
    pub fn debug_name(d: DefId) -> String {
        NAMES.with(|n| match n.borrow().as_ref().and_then(|v| v.get(d.0 as usize)) {
            Some(h) => format!("#{:016x}", u64::from_le_bytes(h[..8].try_into().unwrap())),
            None => format!("#{}", d.0),
        })
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IntTy {
    I8,
    I16,
    I32,
    I64,
    I128,
    Isize,
    U8,
    U16,
    U32,
    U64,
    U128,
    Usize,
}

impl IntTy {
    pub fn signed(self) -> bool {
        use IntTy::*;
        matches!(self, I8 | I16 | I32 | I64 | I128 | Isize)
    }
    pub fn bits(self) -> u32 {
        use IntTy::*;
        match self {
            I8 | U8 => 8,
            I16 | U16 => 16,
            I32 | U32 => 32,
            I64 | U64 | Isize | Usize => 64,
            I128 | U128 => 128,
        }
    }
    pub fn name(self) -> &'static str {
        use IntTy::*;
        match self {
            I8 => "i8",
            I16 => "i16",
            I32 => "i32",
            I64 => "i64",
            I128 => "i128",
            Isize => "isize",
            U8 => "u8",
            U16 => "u16",
            U32 => "u32",
            U64 => "u64",
            U128 => "u128",
            Usize => "usize",
        }
    }
    pub fn from_name(s: &str) -> Option<IntTy> {
        use IntTy::*;
        Some(match s {
            "i8" => I8,
            "i16" => I16,
            "i32" => I32,
            "i64" => I64,
            "i128" => I128,
            "isize" => Isize,
            "u8" => U8,
            "u16" => U16,
            "u32" => U32,
            "u64" => U64,
            "u128" => U128,
            "usize" => Usize,
            _ => return None,
        })
    }
    pub fn min(self) -> i128 {
        if self.signed() {
            if self.bits() == 128 {
                i128::MIN
            } else {
                -(1i128 << (self.bits() - 1))
            }
        } else {
            0
        }
    }
    pub fn max(self) -> u128 {
        if self.signed() {
            (1u128 << (self.bits() - 1)) - 1
        } else if self.bits() == 128 {
            u128::MAX
        } else {
            (1u128 << self.bits()) - 1
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatTy {
    F32,
    F64,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Mutbl {
    Not,
    Mut,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Region {
    Erased,
    Static,
    /// ジェネリクス引数リスト中の位置
    Early(u32),
    /// 借用検査の領域変数
    Var(u32),
    /// `for['a]` で束縛した高階のライフタイム（束縛の中の位置）。呼出しごとに選ばれる（§8.12.1）。
    /// 型検査では消去したライフタイムと同じに扱い、借用検査では呼出しの引数と戻り値の関係だけに使う
    Late(u32),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Const {
    Val(u64),
    Param(u32, Rc<str>),
    Infer(u32),
    Error,
    /// 長さの式 `a op b`（§4）。`[N + M]T`・`[N - 1]T`（パターンの残り）・`[N * 2]T` など。
    /// 単相化で型引数が値になると計算する
    Op(ConstOp, Rc<Const>, Rc<Const>),
    /// トレイトの関連定数を長さに使う `[T.N]u8`（§8.4.1）：トレイトの定数の定義、トレイトへの代入（先頭が Self）、
    /// 定数の名前（表示用）。Self が決まると実装の定数の値（長さの式）に置き換える
    Assoc(DefId, Substs, Rc<str>),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConstOp {
    Add,
    /// 引き算は 0 で止まる（`N - k` は N < k なら 0）
    Sub,
    Mul,
    Div,
    Rem,
}

impl ConstOp {
    pub fn symbol(self) -> &'static str {
        match self {
            ConstOp::Add => "+",
            ConstOp::Sub => "-",
            ConstOp::Mul => "*",
            ConstOp::Div => "/",
            ConstOp::Rem => "%",
        }
    }
    fn eval(self, a: u64, b: u64) -> Option<u64> {
        match self {
            ConstOp::Add => a.checked_add(b),
            ConstOp::Sub => Some(a.saturating_sub(b)),
            ConstOp::Mul => a.checked_mul(b),
            ConstOp::Div => a.checked_div(b),
            ConstOp::Rem => a.checked_rem(b),
        }
    }
}

impl Const {
    /// `c - k`
    pub fn sub(c: Const, k: u64) -> Const {
        Const::op(ConstOp::Sub, c, Const::Val(k))
    }

    /// `a op b` を作り、簡約する：値どうしは計算し、定数を右へ寄せ、定数の足し算・掛け算をまとめる。
    /// 同じ値を表す式は（よくある形では）同じ形になる
    pub fn op(op: ConstOp, a: Const, b: Const) -> Const {
        use Const::*;
        use ConstOp::*;
        if matches!(a, Error) || matches!(b, Error) {
            return Error;
        }
        if let (Val(x), Val(y)) = (&a, &b) {
            return op.eval(*x, *y).map(Val).unwrap_or(Error);
        }
        // 足し算と掛け算は多項式の形（係数 × 単項式 の和 + 定数）にそろえる：N * 2 と N + N、N + M と M + N、
        // (N + 1) * M と N * M + M、N * M と M * N が同じ形になる
        if op == Add || op == Mul {
            let mut la = Linear::of(&a);
            let lb = Linear::of(&b);
            if op == Add {
                la.add(&lb);
            } else {
                la = la.mul(&lb);
            }
            return la.build();
        }
        match (op, &a, &b) {
            (Sub, _, Val(0)) | (Div, _, Val(1)) => return a,
            (Sub, x, y) if x == y => return Val(0),
            // (x - j) - k → x - (j + k)
            (Sub, Op(Sub, x, j), Val(k)) if matches!(**j, Val(_)) => {
                let Val(j) = **j else { unreachable!() };
                return Const::op(Sub, (**x).clone(), Val(j.saturating_add(*k)));
            }
            // 線形な式どうしの引き算：b の各項が a に（同じ係数以上で）含まれていれば引く（0 で止まる引き算でも同じ値）
            (Sub, _, _) => {
                let mut la = Linear::of(&a);
                let lb = Linear::of(&b);
                if let Some(rest_const) = la.try_sub_terms(&lb) {
                    // 項は引けた。定数部分：la.c - rest_const
                    if la.c >= rest_const {
                        la.c -= rest_const;
                        return la.build();
                    }
                    let k = rest_const - la.c;
                    la.c = 0;
                    return Op(Sub, Rc::new(la.build()), Rc::new(Val(k)));
                }
            }
            // 定数で割る・余りを取る：すべての係数と定数が割り切れるなら計算する（(2 * N + 4) / 2 → N + 2、(2 * N) % 2 → 0）。
            // 型引数を含む式で割る簡約はしない（N * M / M は M = 0 のとき 0 で割ることになる）
            (Div | Rem, _, Val(k)) if *k > 0 => {
                let la = Linear::of(&a);
                if la.c % k == 0 && la.terms.iter().all(|(_, c)| c % k == 0) {
                    if op == Rem {
                        return Val(0);
                    }
                    let mut la = la;
                    la.c /= k;
                    for e in la.terms.iter_mut() {
                        e.1 /= k;
                    }
                    return la.build();
                }
            }
            _ => {}
        }
        Op(op, Rc::new(a), Rc::new(b))
    }

    /// 「この式 = n」を、ただ1つの推論変数 ?v について解く（線形な式 c × ?v + k = n）。
    /// Some(Ok((v, 値)))：解けた、Some(Err(()))：解がない、None：この形では解けない
    pub fn solve_for_infer(&self, n: u64) -> Option<Result<(u32, u64), ()>> {
        let l = Linear::of(self);
        if l.terms.len() == 1 {
            if let (Const::Infer(v), c) = &l.terms[0] {
                if n < l.c || (n - l.c) % c != 0 {
                    return Some(Err(()));
                }
                return Some(Ok((*v, (n - l.c) / c)));
            }
        }
        // ただ1つの推論変数の多項式（`?n * ?n`、`?n * ?n + ?n`）：係数は 0 以上なので 0 以上で狭義単調増加。
        // 二分探索で解く
        let mut var = None;
        for (t, _) in &l.terms {
            for f in factors(t) {
                match (f, var) {
                    (Const::Infer(v), None) => var = Some(v),
                    (Const::Infer(v), Some(w)) if v == w => {}
                    _ => return None,
                }
            }
        }
        let v = var?;
        let eval = |x: u64| -> Option<u64> {
            let mut sum = l.c;
            for (t, k) in &l.terms {
                let mut m = *k;
                for _ in factors(t) {
                    m = m.checked_mul(x)?;
                }
                sum = sum.checked_add(m)?;
            }
            Some(sum)
        };
        let (mut lo, mut hi) = (0u64, n);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match eval(mid) {
                Some(y) if y >= n => hi = mid,
                _ => lo = mid + 1,
            }
        }
        if eval(lo) == Some(n) { Some(Ok((v, lo))) } else { Some(Err(())) }
    }

    /// 長さの式が、det（もう決まる型引数）以外にただ1つの型引数を含み、それについて解ける
    /// （線形な式の係数つきの1項として現れる）なら、その型引数の位置を返す。
    /// impl の対象の型から comptime 引数が決まるかの判定に使う
    pub fn determines_param(&self, det: &std::collections::HashSet<u32>) -> Option<u32> {
        let mut ps = vec![];
        fn leaves(c: &Const, out: &mut Vec<u32>) {
            match c {
                Const::Op(_, a, b) => {
                    leaves(a, out);
                    leaves(b, out);
                }
                Const::Param(i, _) => out.push(*i),
                _ => {}
            }
        }
        leaves(self, &mut ps);
        ps.retain(|i| !det.contains(i));
        ps.dedup();
        let i = *ps.first()?;
        if ps.iter().any(|j| *j != i) {
            return None;
        }
        // i を含む項は、i だけの単項式（係数は定数）でなければならない：線形な式（`N + 1`・`2 * N`）は
        // 記号的に、i だけの多項式（`N * N`・`N * N + N`）は長さが値になってから解ける
        let l = Linear::of(self);
        let mut found = false;
        for (t, _) in &l.terms {
            let fs = factors(t);
            if fs.iter().all(|f| matches!(f, Const::Param(j, _) if *j == i)) {
                found = true;
            } else if t.any_leaf(&|x| matches!(x, Const::Param(j, _) if *j == i)) {
                return None;
            }
        }
        found.then_some(i)
    }

    /// 線形な式どうしの等式 a = b を、ただ1つの推論変数 ?v について記号的に解く
    /// （`?n + 1 = K + 2` → `?n = K + 1`）。推論変数がちょうど1つ、片側に係数 c で現れるときだけ扱う。
    /// Some(Ok((v, 式)))：解けた、Some(Err(()))：解がないと分かる、None：この形では決まらない
    pub fn solve_linear(a: &Const, b: &Const) -> Option<Result<(u32, Const), ()>> {
        let is_inf = |t: &Const| matches!(t, Const::Infer(_));
        let has_inf = |t: &Const| t.any_leaf(&|x| matches!(x, Const::Infer(_)));
        let (la, lb) = (Linear::of(a), Linear::of(b));
        let (mut lv, lo) = match (la.terms.iter().any(|(t, _)| has_inf(t)), lb.terms.iter().any(|(t, _)| has_inf(t))) {
            (true, false) => (la, lb),
            (false, true) => (lb, la),
            _ => return None,
        };
        if lv.terms.iter().filter(|(t, _)| has_inf(t)).count() != 1 {
            return None;
        }
        let i = lv.terms.iter().position(|(t, _)| has_inf(t)).unwrap();
        if !is_inf(&lv.terms[i].0) {
            // ?v × 単項式 m：?v が因子にちょうど1回現れる（`?n * M = N * M + M` → `?n = N + 1`）
            let (t, c) = lv.terms.remove(i);
            let mut fs = factors(&t);
            let j = fs.iter().position(|f| is_inf(f))?;
            let Const::Infer(v) = fs.remove(j) else { unreachable!() };
            if fs.iter().any(|f| has_inf(f)) {
                return None;
            }
            let mut rest = lo;
            let k = rest.try_sub_terms(&lv)?;
            // m は 0 かもしれないので、定数が残る・何も残らないときは決めない
            if rest.c != k || rest.terms.is_empty() {
                return None;
            }
            rest.c = 0;
            let mut q = Linear { terms: vec![], c: 0 };
            for (t, kt) in &rest.terms {
                if kt % c != 0 {
                    return None;
                }
                let mut tf = factors(t);
                for f in &fs {
                    let p = tf.iter().position(|x| x == f)?;
                    tf.remove(p);
                }
                if tf.is_empty() {
                    q.c += kt / c;
                } else {
                    q.terms.push((monomial(tf), kt / c));
                }
            }
            return Some(Ok((v, q.build())));
        }
        let (Const::Infer(v), c) = lv.terms.remove(i) else { unreachable!() };
        // c × ?v = lo - lv
        let mut rest = lo;
        let k = rest.try_sub_terms(&lv)?;
        if rest.c < k {
            // 項の値は 0 以上：残りが定数だけなら解はない
            return if rest.terms.is_empty() { Some(Err(())) } else { None };
        }
        rest.c -= k;
        if rest.c % c != 0 || rest.terms.iter().any(|(_, k)| k % c != 0) {
            return if rest.terms.is_empty() { Some(Err(())) } else { None };
        }
        rest.c /= c;
        for e in rest.terms.iter_mut() {
            e.1 /= c;
        }
        Some(Ok((v, rest.build())))
    }

    /// 等式 a = b が（推論変数・型引数がどんな値でも）成り立たないと分かるか。
    /// 項の値は 0 以上なので「定数だけの側 < もう片側の定数」なら成り立たず、
    /// すべての項の係数が g の倍数なら両側の定数は g で割った余りが等しくなければならない
    pub fn never_equal(a: &Const, b: &Const) -> bool {
        let (la, lb) = (Linear::of(a), Linear::of(b));
        if (la.terms.is_empty() && la.c < lb.c) || (lb.terms.is_empty() && lb.c < la.c) {
            return true;
        }
        fn gcd(a: u64, b: u64) -> u64 {
            if b == 0 { a } else { gcd(b, a % b) }
        }
        let g = la.terms.iter().chain(lb.terms.iter()).fold(0, |g, (_, k)| gcd(g, *k));
        g > 1 && la.c % g != lb.c % g
    }

    /// 式の葉（値・型引数・推論変数）を f で置き換えて作り直す（簡約もする）
    pub fn map_leaves(&self, f: &mut dyn FnMut(&Const) -> Const) -> Const {
        match self {
            Const::Op(op, a, b) => {
                let a = a.map_leaves(f);
                let b = b.map_leaves(f);
                Const::op(*op, a, b)
            }
            c => f(c),
        }
    }

    /// 推論変数を含むか（関連定数 `T.N` の代入の中の型の推論変数も数える）
    pub fn has_infer_deep(&self) -> bool {
        self.any_leaf(&|x| match x {
            Const::Infer(_) => true,
            Const::Assoc(_, s, _) => s.iter().any(|a| match a {
                GenericArg::Ty(t) => {
                    let mut f = t.has_infer();
                    t.walk(&mut |y| {
                        if let TyKind::Array(_, c) = y.kind() {
                            f |= c.has_infer_deep();
                        }
                    });
                    f
                }
                GenericArg::Const(c) => c.has_infer_deep(),
                _ => false,
            }),
            _ => false,
        })
    }

    /// 葉の関連定数 `T.N` をすべて訪れる
    pub fn for_each_assoc(&self, f: &mut dyn FnMut(DefId, &Substs)) {
        match self {
            Const::Op(_, a, b) => {
                a.for_each_assoc(f);
                b.for_each_assoc(f);
            }
            Const::Assoc(d, s, _) => f(*d, s),
            _ => {}
        }
    }

    /// 葉のどれかが pred を満たすか
    pub fn any_leaf(&self, pred: &dyn Fn(&Const) -> bool) -> bool {
        match self {
            Const::Op(_, a, b) => a.any_leaf(pred) || b.any_leaf(pred),
            c => pred(c),
        }
    }
}

/// 線形な長さの式：Σ 係数 × 項 + 定数（項は型引数・推論変数・線形でない式）
struct Linear {
    terms: Vec<(Const, u64)>,
    c: u64,
}

impl Linear {
    fn of(x: &Const) -> Linear {
        match x {
            Const::Val(n) => Linear { terms: vec![], c: *n },
            Const::Op(ConstOp::Add, a, b) => {
                let mut l = Linear::of(a);
                l.add(&Linear::of(b));
                l
            }
            Const::Op(ConstOp::Mul, a, b) => Linear::of(a).mul(&Linear::of(b)),
            t => Linear { terms: vec![(t.clone(), 1)], c: 0 },
        }
    }
    /// 多項式どうしの積（単項式は因子を並べ直して作る）
    fn mul(&self, o: &Linear) -> Linear {
        let mut out = Linear { terms: vec![], c: self.c.saturating_mul(o.c) };
        let push = |out: &mut Linear, t: Const, k: u64| {
            if k == 0 {
                return;
            }
            match out.terms.iter_mut().find(|(u, _)| *u == t) {
                Some(e) => e.1 = e.1.saturating_add(k),
                None => out.terms.push((t, k)),
            }
        };
        for (ta, ka) in &self.terms {
            for (tb, kb) in &o.terms {
                let mut fs = factors(ta);
                fs.extend(factors(tb));
                push(&mut out, monomial(fs), ka.saturating_mul(*kb));
            }
            push(&mut out, ta.clone(), ka.saturating_mul(o.c));
        }
        for (tb, kb) in &o.terms {
            push(&mut out, tb.clone(), kb.saturating_mul(self.c));
        }
        out
    }
    fn add(&mut self, o: &Linear) {
        for (t, k) in &o.terms {
            match self.terms.iter_mut().find(|(u, _)| u == t) {
                Some(e) => e.1 = e.1.saturating_add(*k),
                None => self.terms.push((t.clone(), *k)),
            }
        }
        self.c = self.c.saturating_add(o.c);
    }
    /// o の項をすべて self から引けるなら引いて、o の定数を返す
    fn try_sub_terms(&mut self, o: &Linear) -> Option<u64> {
        for (t, k) in &o.terms {
            let e = self.terms.iter().find(|(u, _)| u == t)?;
            if e.1 < *k {
                return None;
            }
        }
        for (t, k) in &o.terms {
            let e = self.terms.iter_mut().find(|(u, _)| u == t).unwrap();
            e.1 -= k;
        }
        self.terms.retain(|e| e.1 > 0);
        Some(o.c)
    }
    fn build(mut self) -> Const {
        self.terms.retain(|e| e.1 > 0);
        self.terms.sort_by_cached_key(|(t, _)| factors(t).iter().map(atom_key).collect::<Vec<_>>());
        let mut out: Option<Const> = None;
        for (t, k) in self.terms {
            let term = if k == 1 { t } else { Const::Op(ConstOp::Mul, Rc::new(t), Rc::new(Const::Val(k))) };
            out = Some(match out {
                None => term,
                Some(acc) => Const::Op(ConstOp::Add, Rc::new(acc), Rc::new(term)),
            });
        }
        match out {
            None => Const::Val(self.c),
            Some(x) if self.c == 0 => x,
            Some(x) => Const::Op(ConstOp::Add, Rc::new(x), Rc::new(Const::Val(self.c))),
        }
    }
}

/// 単項式の因子（`N * M` → [N, M]）。定数倍は含まない
fn factors(t: &Const) -> Vec<Const> {
    match t {
        Const::Op(ConstOp::Mul, a, b) if !matches!(**a, Const::Val(_)) && !matches!(**b, Const::Val(_)) => {
            let mut v = factors(a);
            v.extend(factors(b));
            v
        }
        t => vec![t.clone()],
    }
}

/// 因子の並べ順：型引数は宣言の順、推論変数、そのほかの式（表示の順）
fn atom_key(t: &Const) -> (u8, u64, String) {
    match t {
        Const::Param(i, _) => (0, *i as u64, String::new()),
        Const::Infer(v) => (1, *v as u64, String::new()),
        t => (2, 0, format!("{}", ConstDisplay(t))),
    }
}

/// 因子を並べて単項式を作る（左結合の掛け算）
fn monomial(mut fs: Vec<Const>) -> Const {
    fs.sort_by_cached_key(atom_key);
    let mut it = fs.into_iter();
    let first = it.next().unwrap();
    it.fold(first, |acc, f| Const::Op(ConstOp::Mul, Rc::new(acc), Rc::new(f)))
}

pub struct ConstDisplay<'a>(pub &'a Const);
impl fmt::Display for ConstDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_const(f, self.0, None)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GenericArg {
    Ty(Ty),
    Region(Region),
    Const(Const),
}

impl GenericArg {
    pub fn ty(&self) -> Ty {
        match self {
            GenericArg::Ty(t) => t.clone(),
            _ => Ty::error(),
        }
    }
}

pub type Substs = Rc<[GenericArg]>;

pub fn empty_substs() -> Substs {
    Rc::from(Vec::new())
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InferTy {
    Var(u32),
    Int(u32),
    Float(u32),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct FnPtrSig {
    pub inputs: Vec<Ty>,
    pub output: Ty,
    pub abi_c: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TyKind {
    Bool,
    Char,
    Int(IntTy),
    Float(FloatTy),
    Str,
    Never,
    Tuple(Vec<Ty>),
    Array(Ty, Const),
    Slice(Ty),
    Ref(Region, Mutbl, Ty),
    Ptr(Mutbl, Ty),
    Adt(DefId, Substs),
    FnDef(DefId, Substs),
    FnPtr(Rc<FnPtrSig>),
    /// クロージャ：定義元のDefId（関数）と本体内の式番号。代入は外側のジェネリクス引数の後に、
    /// 捕捉した変数の型を並べたタプル（環境のフィールド）を1つ加えたもの
    Closure(DefId, u32, Substs),
    Param(u32, Rc<str>),
    /// <Self as Trait>.Name ：トレイト DefId、トレイト引数（[0]は Self）、関連型 DefId
    Projection(DefId, Substs, DefId),
    /// トレイトオブジェクト：主トレイト、その引数（Self を除く）、追加の自動トレイト（AUTO_SEND・AUTO_SHARE のビット集合）、
    /// 具体型に含まれる参照の生存期間の下限（`dyn Tr + 'a`。省略時は `&'a dyn Tr` なら 'a、それ以外は 'static。§8.10.5）
    Dyn(DefId, Substs, u8, Region),
    /// 戻り値の位置の `impl Trait`（§8.13）：定義した関数、その中の番号、関数の（親を含む）ジェネリクス引数への代入。
    /// 呼び出す側からは境界だけが分かる。単相化で中身の型（関数本体から推論した型）に置き換える
    Opaque(DefId, u32, Substs),
    Infer(InferTy),
    Error,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Ty(pub Rc<TyKind>);

/// 増分コンパイルのキャッシュでの型の保存（frontcache.rs）。[`ty_table::scope`] の中では、同じ型を
/// 2 回目からは番号で書き、読むときも同じ Rc を共有する（型検査の結果には同じ型が何度も現れるため）
pub mod ty_table {
    use super::{Ty, TyKind};
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Table {
        on: bool,
        written: HashMap<Ty, u32>,
        /// 書いた型の数
        keep: Vec<Ty>,
        read: Vec<Ty>,
    }

    thread_local! {
        static T: RefCell<Table> = RefCell::new(Table::default());
    }

    pub fn scope<R>(f: impl FnOnce() -> R) -> R {
        let old = T.with(|t| std::mem::replace(&mut *t.borrow_mut(), Table { on: true, ..Default::default() }));
        let r = f();
        T.with(|t| *t.borrow_mut() = old);
        r
    }

    #[derive(serde::Serialize)]
    enum ReprRef<'a> {
        New(&'a TyKind),
        Ref(u32),
    }

    #[derive(serde::Deserialize)]
    enum Repr {
        New(TyKind),
        Ref(u32),
    }

    impl serde::Serialize for Ty {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            let (on, seen) = T.with(|t| {
                let t = t.borrow();
                (t.on, if t.on { t.written.get(self).copied() } else { None })
            });
            if let Some(i) = seen {
                return ReprRef::Ref(i).serialize(s);
            }
            // 子の型を先に書く（読む側も子を先に作る）ので、番号は書き終えてから振る
            let r = ReprRef::New(&self.0).serialize(s)?;
            if on {
                T.with(|t| {
                    let mut t = t.borrow_mut();
                    let i = t.keep.len() as u32;
                    t.written.insert(self.clone(), i);
                    t.keep.push(self.clone());
                });
            }
            Ok(r)
        }
    }

    impl<'de> serde::Deserialize<'de> for Ty {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Ty, D::Error> {
            match Repr::deserialize(d)? {
                Repr::New(k) => {
                    let t = Ty(std::rc::Rc::new(k));
                    T.with(|tb| {
                        let mut tb = tb.borrow_mut();
                        if tb.on {
                            tb.read.push(t.clone());
                        }
                    });
                    Ok(t)
                }
                Repr::Ref(i) => T.with(|tb| tb.borrow().read.get(i as usize).cloned()).ok_or_else(|| serde::de::Error::custom("bad type index")),
            }
        }
    }
}

/// クロージャの呼出し方（捕捉した変数の使い方から決まる）
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ClosureKind {
    /// 共有参照を通して呼べる
    Fn,
    /// 可変参照を通して呼べる（捕捉した変数を書き換える）
    FnMut,
    /// 値として1回だけ呼べる（捕捉した変数を消費する）
    FnOnce,
}

impl ClosureKind {
    pub fn trait_name(self) -> &'static str {
        match self {
            ClosureKind::Fn => "Fn",
            ClosureKind::FnMut => "FnMut",
            ClosureKind::FnOnce => "FnOnce",
        }
    }
    /// このクロージャがトレイト `want` を満たすか（Fn ⊂ FnMut ⊂ FnOnce）
    pub fn satisfies(self, want: ClosureKind) -> bool {
        self <= want
    }
}

/// 型検査が決めたクロージャのシグネチャ（定義元のジェネリクスで書かれる）
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct ClosureSig {
    pub inputs: Vec<Ty>,
    pub output: Ty,
    pub kind: ClosureKind,
    /// 捕捉した変数がある（本体は環境を第1引数に取る）
    pub has_env: bool,
}

impl Ty {
    /// クロージャ型の環境（捕捉した変数の型）
    pub fn closure_upvars(&self) -> Option<Vec<Ty>> {
        match self.kind() {
            TyKind::Closure(_, _, s) => match s.last() {
                Some(GenericArg::Ty(t)) => match t.kind() {
                    TyKind::Tuple(v) => Some(v.clone()),
                    _ => Some(vec![]),
                },
                _ => Some(vec![]),
            },
            _ => None,
        }
    }
    /// クロージャ型と同じ配置を持つタプル型
    pub fn closure_env_tuple(&self) -> Option<Ty> {
        self.closure_upvars().map(|v| Ty::new(TyKind::Tuple(v)))
    }
    pub fn new(k: TyKind) -> Ty {
        Ty(Rc::new(k))
    }
    pub fn kind(&self) -> &TyKind {
        &self.0
    }
    pub fn unit() -> Ty {
        Ty::new(TyKind::Tuple(vec![]))
    }
    pub fn bool() -> Ty {
        Ty::new(TyKind::Bool)
    }
    pub fn never() -> Ty {
        Ty::new(TyKind::Never)
    }
    pub fn error() -> Ty {
        Ty::new(TyKind::Error)
    }
    pub fn int(i: IntTy) -> Ty {
        Ty::new(TyKind::Int(i))
    }
    pub fn usize() -> Ty {
        Ty::int(IntTy::Usize)
    }
    pub fn str_ref() -> Ty {
        Ty::new(TyKind::Ref(Region::Static, Mutbl::Not, Ty::new(TyKind::Str)))
    }
    pub fn mk_ref(r: Region, m: Mutbl, t: Ty) -> Ty {
        Ty::new(TyKind::Ref(r, m, t))
    }
    pub fn is_unit(&self) -> bool {
        matches!(self.kind(), TyKind::Tuple(v) if v.is_empty())
    }
    pub fn is_never(&self) -> bool {
        matches!(self.kind(), TyKind::Never)
    }
    pub fn is_error(&self) -> bool {
        matches!(self.kind(), TyKind::Error)
    }
    pub fn is_integral(&self) -> bool {
        matches!(self.kind(), TyKind::Int(_) | TyKind::Infer(InferTy::Int(_)))
    }
    pub fn is_float(&self) -> bool {
        matches!(self.kind(), TyKind::Float(_) | TyKind::Infer(InferTy::Float(_)))
    }
    pub fn is_numeric(&self) -> bool {
        self.is_integral() || self.is_float()
    }
    pub fn is_scalar(&self) -> bool {
        matches!(
            self.kind(),
            TyKind::Bool | TyKind::Char | TyKind::Int(_) | TyKind::Float(_) | TyKind::Ptr(..) | TyKind::FnPtr(_)
        )
    }
    pub fn is_unsized(&self) -> bool {
        matches!(self.kind(), TyKind::Str | TyKind::Slice(_) | TyKind::Dyn(..))
    }
    pub fn builtin_deref(&self) -> Option<(Mutbl, Ty)> {
        match self.kind() {
            TyKind::Ref(_, m, t) => Some((*m, t.clone())),
            TyKind::Ptr(m, t) => Some((*m, t.clone())),
            _ => None,
        }
    }
    pub fn has_infer(&self) -> bool {
        let mut found = false;
        self.walk(&mut |t| {
            if let TyKind::Infer(_) = t.kind() {
                found = true
            }
        });
        found
    }
    pub fn has_params(&self) -> bool {
        let mut found = false;
        self.walk(&mut |t| {
            if matches!(t.kind(), TyKind::Param(..) | TyKind::Projection(..) | TyKind::Opaque(..)) {
                found = true
            }
            if let TyKind::Array(_, c) = t.kind() {
                if c.any_leaf(&|x| matches!(x, Const::Param(..) | Const::Assoc(..))) {
                    found = true
                }
            }
            if let TyKind::Array(_, Const::Param(..)) = t.kind() {
                found = true
            }
        });
        found
    }
    pub fn has_error(&self) -> bool {
        let mut found = false;
        self.walk(&mut |t| {
            if let TyKind::Error = t.kind() {
                found = true
            }
        });
        found
    }
    /// 全ての部分型を前順で訪問する
    pub fn walk(&self, f: &mut dyn FnMut(&Ty)) {
        f(self);
        match self.kind() {
            TyKind::Tuple(v) => v.iter().for_each(|t| t.walk(f)),
            TyKind::Array(t, c) => {
                t.walk(f);
                // 長さの関連定数 `[T.N]u8` の代入の中の型
                c.for_each_assoc(&mut |_, s| {
                    for a in s.iter() {
                        if let GenericArg::Ty(t) = a {
                            t.walk(f)
                        }
                    }
                });
            }
            TyKind::Slice(t) | TyKind::Ref(_, _, t) | TyKind::Ptr(_, t) => t.walk(f),
            TyKind::Adt(_, s) | TyKind::FnDef(_, s) | TyKind::Closure(_, _, s) | TyKind::Projection(_, s, _) | TyKind::Dyn(_, s, _, ..) | TyKind::Opaque(_, _, s) => {
                for a in s.iter() {
                    if let GenericArg::Ty(t) = a {
                        t.walk(f)
                    }
                }
            }
            TyKind::FnPtr(sig) => {
                sig.inputs.iter().for_each(|t| t.walk(f));
                sig.output.walk(f);
            }
            _ => {}
        }
    }
}

/// 型の構造を保ったまま変換するための汎用関数
pub trait TyFolder {
    fn fold_ty(&mut self, t: &Ty) -> Ty {
        self.super_fold_ty(t)
    }
    fn fold_region(&mut self, r: Region) -> Region {
        r
    }
    fn fold_const(&mut self, c: &Const) -> Const {
        self.super_fold_const(c)
    }
    /// 長さの式の葉（`Op` の中）と、関連定数 `T.N` の代入の中の型をたどる
    fn super_fold_const(&mut self, c: &Const) -> Const {
        match c {
            Const::Op(..) => c.map_leaves(&mut |x| match x {
                Const::Op(..) => unreachable!(),
                x => self.fold_const(x),
            }),
            Const::Assoc(d, s, n) => Const::Assoc(*d, self.fold_substs(s), n.clone()),
            _ => c.clone(),
        }
    }
    fn fold_substs(&mut self, s: &Substs) -> Substs {
        s.iter()
            .map(|a| match a {
                GenericArg::Ty(t) => GenericArg::Ty(self.fold_ty(t)),
                GenericArg::Region(r) => GenericArg::Region(self.fold_region(*r)),
                GenericArg::Const(c) => GenericArg::Const(self.fold_const(c)),
            })
            .collect::<Vec<_>>()
            .into()
    }
    fn super_fold_ty(&mut self, t: &Ty) -> Ty {
        let k = match t.kind() {
            TyKind::Tuple(v) => TyKind::Tuple(v.iter().map(|x| self.fold_ty(x)).collect()),
            TyKind::Array(e, c) => TyKind::Array(self.fold_ty(e), self.fold_const(c)),
            TyKind::Slice(e) => TyKind::Slice(self.fold_ty(e)),
            TyKind::Ref(r, m, e) => TyKind::Ref(self.fold_region(*r), *m, self.fold_ty(e)),
            TyKind::Ptr(m, e) => TyKind::Ptr(*m, self.fold_ty(e)),
            TyKind::Adt(d, s) => TyKind::Adt(*d, self.fold_substs(s)),
            TyKind::FnDef(d, s) => TyKind::FnDef(*d, self.fold_substs(s)),
            TyKind::Closure(d, i, s) => TyKind::Closure(*d, *i, self.fold_substs(s)),
            TyKind::Projection(tr, s, a) => TyKind::Projection(*tr, self.fold_substs(s), *a),
            TyKind::Opaque(d, i, s) => TyKind::Opaque(*d, *i, self.fold_substs(s)),
            TyKind::Dyn(d, s, a, r) => TyKind::Dyn(*d, self.fold_substs(s), *a, self.fold_region(*r)),
            TyKind::FnPtr(sig) => TyKind::FnPtr(Rc::new(FnPtrSig {
                inputs: sig.inputs.iter().map(|x| self.fold_ty(x)).collect(),
                output: self.fold_ty(&sig.output),
                abi_c: sig.abi_c,
            })),
            _ => return t.clone(),
        };
        Ty::new(k)
    }
}

/// ジェネリクス引数の代入
pub struct Subst<'a> {
    pub substs: &'a [GenericArg],
}

impl TyFolder for Subst<'_> {
    fn fold_ty(&mut self, t: &Ty) -> Ty {
        if let TyKind::Param(i, _) = t.kind() {
            if let Some(GenericArg::Ty(x)) = self.substs.get(*i as usize) {
                return x.clone();
            }
        }
        self.super_fold_ty(t)
    }
    fn fold_region(&mut self, r: Region) -> Region {
        if let Region::Early(i) = r {
            if let Some(GenericArg::Region(x)) = self.substs.get(i as usize) {
                return *x;
            }
        }
        r
    }
    fn fold_const(&mut self, c: &Const) -> Const {
        if let Const::Param(i, _) = c {
            if let Some(GenericArg::Const(x)) = self.substs.get(*i as usize) {
                return x.clone();
            }
        }
        self.super_fold_const(c)
    }
}

pub fn subst(t: &Ty, substs: &[GenericArg]) -> Ty {
    if substs.is_empty() {
        return t.clone();
    }
    Subst { substs }.fold_ty(t)
}

pub fn subst_substs(s: &Substs, substs: &[GenericArg]) -> Substs {
    if substs.is_empty() {
        return s.clone();
    }
    Subst { substs }.fold_substs(s)
}

pub struct EraseRegions;
impl TyFolder for EraseRegions {
    fn fold_region(&mut self, _r: Region) -> Region {
        Region::Erased
    }
}
pub fn erase_regions(t: &Ty) -> Ty {
    EraseRegions.fold_ty(t)
}
pub fn erase_regions_substs(s: &Substs) -> Substs {
    EraseRegions.fold_substs(s)
}

// ---------------- 表示 ----------------

/// 型名表示には定義名の表が必要なため、名前解決関数を受け取る
pub struct TyDisplay<'a> {
    pub ty: &'a Ty,
    pub names: &'a dyn Fn(DefId) -> String,
    /// 定義 d の i 番目の値引数が `bool`・`char` なら、値 v をその型のリテラルとして書いたもの（`true`・`'a'`）。
    /// None なら数として書く
    pub lits: &'a dyn Fn(DefId, usize, u64) -> Option<String>,
    /// 不透明な型（`impl Trait`）の表示
    pub opaque: &'a dyn Fn(DefId, u32, &Substs) -> String,
    /// ジェネリックな関連型の自身の引数の数（§8.4.2。`L.Item['a]` と書く）
    pub assoc_own: &'a dyn Fn(DefId) -> usize,
    pub dyn_assoc: &'a dyn Fn(DefId, &Substs) -> (usize, Vec<String>),
}

/// 表示に使う名前の表
pub struct Show<'a> {
    pub name: &'a dyn Fn(DefId) -> String,
    pub lits: &'a dyn Fn(DefId, usize, u64) -> Option<String>,
    pub opaque: &'a dyn Fn(DefId, u32, &Substs) -> String,
    pub assoc_own: &'a dyn Fn(DefId) -> usize,
    /// dyn のトレイトの（自身の引数の数, 後ろに並ぶ関連型の名前）（§8.10.3。`dyn Iterator[Item = i32]` と書く）
    pub dyn_assoc: &'a dyn Fn(DefId, &Substs) -> (usize, Vec<String>),
}

impl fmt::Display for TyDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_ty(f, self.ty, &Show { name: self.names, lits: self.lits, opaque: self.opaque, assoc_own: self.assoc_own, dyn_assoc: self.dyn_assoc })
    }
}

/// `bool`・`char` の値引数の値を、その型のリテラルとして書く
pub fn const_lit(ty: &Ty, v: u64) -> Option<String> {
    match ty.kind() {
        TyKind::Bool => Some(if v == 0 { "false".into() } else { "true".into() }),
        TyKind::Char => {
            let c = char::from_u32(v as u32)?;
            // 表示できる文字はそのまま、制御文字と `'`・`\` はエスケープする（`"` はそのまま）
            Some(if c == '"' { "'\"'".into() } else { format!("'{}'", c.escape_debug()) })
        }
        _ => None,
    }
}

fn write_substs(f: &mut fmt::Formatter<'_>, owner: DefId, s: &[GenericArg], names: &Show<'_>) -> fmt::Result {
    let shown: Vec<(usize, &GenericArg)> =
        s.iter().enumerate().filter(|(_, a)| !matches!(a, GenericArg::Region(Region::Erased | Region::Late(_)))).collect();
    if shown.is_empty() {
        return Ok(());
    }
    write!(f, "[")?;
    for (k, (i, a)) in shown.iter().enumerate() {
        if k > 0 {
            write!(f, ", ")?;
        }
        match a {
            GenericArg::Ty(t) => write_ty(f, t, names)?,
            GenericArg::Region(r) => write!(f, "{}", region_name(*r))?,
            GenericArg::Const(Const::Val(v)) => match (names.lits)(owner, *i, *v) {
                Some(l) => write!(f, "{}", l)?,
                None => write!(f, "{}", v)?,
            },
            GenericArg::Const(c) => write_const(f, c, Some(names))?,
        }
    }
    write!(f, "]")
}

fn region_name(r: Region) -> String {
    match r {
        Region::Static => "'static".into(),
        Region::Early(i) => format!("'{}", i),
        Region::Var(v) => format!("'?{}", v),
        Region::Erased | Region::Late(_) => "'_".into(),
    }
}

fn write_const(f: &mut fmt::Formatter<'_>, c: &Const, names: Option<&Show<'_>>) -> fmt::Result {
    match c {
        Const::Val(v) => write!(f, "{}", v),
        Const::Param(_, n) => write!(f, "{}", n),
        Const::Infer(_) => write!(f, "_"),
        Const::Error => write!(f, "{{error}}"),
        Const::Assoc(_, s, n) => {
            match (s.first(), names) {
                (Some(GenericArg::Ty(t)), Some(names)) => write_ty(f, t, names)?,
                (Some(GenericArg::Ty(t)), None) => match t.kind() {
                    TyKind::Param(_, pn) => write!(f, "{}", pn)?,
                    _ => write!(f, "_")?,
                },
                _ => write!(f, "Self")?,
            }
            write!(f, ".{}", n)
        }
        // 定数の係数は前に書く（正規形の `N * 2` は `2 * N`、`N * M * 3` は `3 * N * M`）
        Const::Op(ConstOp::Mul, a, b) if matches!(**b, Const::Val(_)) && !matches!(**a, Const::Val(_)) => {
            write_const(f, b, names)?;
            write!(f, " * ")?;
            let need = matches!(&**a, Const::Op(o, ..) if !matches!(o, ConstOp::Mul));
            if need {
                write!(f, "(")?;
            }
            write_const(f, a, names)?;
            if need {
                write!(f, ")")?;
            }
            Ok(())
        }
        Const::Op(op, a, b) => {
            // 優先順位の低い式を中に持つときは括弧を付ける
            let paren = |c: &Const, f: &mut fmt::Formatter<'_>, tight: bool| -> fmt::Result {
                let need = matches!(c, Const::Op(o, ..) if matches!(o, ConstOp::Add | ConstOp::Sub) && tight);
                if need {
                    write!(f, "(")?;
                }
                write_const(f, c, names)?;
                if need {
                    write!(f, ")")?;
                }
                Ok(())
            };
            let tight = matches!(op, ConstOp::Mul | ConstOp::Div | ConstOp::Rem);
            paren(a, f, tight)?;
            write!(f, " {} ", op.symbol())?;
            // 右側は同じ優先順位でも括弧が要る（N - (M - 1)）
            let need_r = matches!(&**b, Const::Op(o, ..) if tight || !matches!(o, ConstOp::Mul | ConstOp::Div | ConstOp::Rem));
            if need_r {
                write!(f, "(")?;
            }
            write_const(f, b, names)?;
            if need_r {
                write!(f, ")")?;
            }
            Ok(())
        }
    }
}

pub fn write_ty(f: &mut fmt::Formatter<'_>, t: &Ty, names: &Show<'_>) -> fmt::Result {
    match t.kind() {
        TyKind::Bool => write!(f, "bool"),
        TyKind::Char => write!(f, "char"),
        TyKind::Int(i) => write!(f, "{}", i.name()),
        TyKind::Float(FloatTy::F32) => write!(f, "f32"),
        TyKind::Float(FloatTy::F64) => write!(f, "f64"),
        TyKind::Str => write!(f, "str"),
        TyKind::Never => write!(f, "!"),
        TyKind::Tuple(v) => {
            write!(f, "(")?;
            for (i, t) in v.iter().enumerate() {
                if i > 0 {
                    write!(f, ", ")?;
                }
                write_ty(f, t, names)?;
            }
            if v.len() == 1 {
                write!(f, ",")?;
            }
            write!(f, ")")
        }
        TyKind::Array(t, c) => {
            write!(f, "[")?;
            write_const(f, c, Some(names))?;
            write!(f, "]")?;
            write_ty(f, t, names)
        }
        TyKind::Slice(t) => {
            write!(f, "[]")?;
            write_ty(f, t, names)
        }
        TyKind::Ref(r, m, t) => {
            write!(f, "&")?;
            if let Region::Static | Region::Early(_) = r {
                if *r == Region::Static {
                    write!(f, "'static ")?;
                }
            }
            if *m == Mutbl::Mut {
                write!(f, "mut ")?;
            }
            write_ty(f, t, names)
        }
        TyKind::Ptr(m, t) => {
            write!(f, "{}", if *m == Mutbl::Mut { "*mut " } else { "*const " })?;
            write_ty(f, t, names)
        }
        TyKind::Adt(d, s) => {
            write!(f, "{}", (names.name)(*d))?;
            write_substs(f, *d, s, names)
        }
        TyKind::FnDef(d, s) => {
            let n = (names.name)(*d);
            write!(f, "fn {}", n)?;
            // 内部表現（Debug、記号名の生成に使う）では代入も区別する
            if n.starts_with('#') {
                write_substs(f, *d, s, names)?;
            }
            Ok(())
        }
        TyKind::FnPtr(sig) => {
            write!(f, "fn(")?;
            for (i, t) in sig.inputs.iter().enumerate() {
                if i > 0 {
                    write!(f, ", ")?;
                }
                write_ty(f, t, names)?;
            }
            write!(f, ")")?;
            if !sig.output.is_unit() {
                write!(f, " -> ")?;
                write_ty(f, &sig.output, names)?;
            }
            Ok(())
        }
        TyKind::Closure(d, e, s) => {
            let n = (names.name)(*d);
            if n.starts_with('#') {
                // 内部表現：定義元・式番号・代入（捕捉した変数の型を含む）で区別する
                write!(f, "{{closure{}:{}", n, e)?;
                write_substs(f, *d, s, names)?;
                write!(f, "}}")
            } else {
                write!(f, "{{closure}}")
            }
        }
        TyKind::Param(_, n) => write!(f, "{}", n),
        TyKind::Opaque(d, i, s) => write!(f, "{}", (names.opaque)(*d, *i, s)),
        TyKind::Projection(_tr, s, a) => {
            if let Some(GenericArg::Ty(st)) = s.first() {
                write_ty(f, st, names)?;
            }
            write!(f, ".{}", (names.name)(*a))?;
            let own = (names.assoc_own)(*a).min(s.len());
            if own > 0 {
                write!(f, "[")?;
                for (i, g) in s[s.len() - own..].iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    match g {
                        GenericArg::Ty(t) => write_ty(f, t, names)?,
                        GenericArg::Region(r) => write!(f, "{}", region_name(*r))?,
                        GenericArg::Const(c) => write_const(f, c, Some(names))?,
                    }
                }
                write!(f, "]")?;
            }
            Ok(())
        }
        TyKind::Dyn(d, s, a, ..) => {
            let name = (names.name)(*d);
            write!(f, "dyn {}", name)?;
            // Fn・FnMut・FnOnce は糖衣構文 `Fn(A, B) -> R` で書く
            match (name.as_str(), s.first(), s.get(1)) {
                ("Fn" | "FnMut" | "FnOnce", Some(GenericArg::Ty(args)), Some(GenericArg::Ty(ret))) if matches!(args.kind(), TyKind::Tuple(_)) => {
                    let TyKind::Tuple(v) = args.kind() else { unreachable!() };
                    write!(f, "(")?;
                    for (i, x) in v.iter().enumerate() {
                        if i > 0 {
                            write!(f, ", ")?;
                        }
                        write_ty(f, x, names)?;
                    }
                    write!(f, ")")?;
                    if !matches!(ret.kind(), TyKind::Tuple(r) if r.is_empty()) {
                        write!(f, " -> ")?;
                        write_ty(f, ret, names)?;
                    }
                }
                _ => {
                    let (own, assoc) = (names.dyn_assoc)(*d, s);
                    let own = own.min(s.len());
                    if assoc.is_empty() || own + assoc.len() != s.len() {
                        write_substs(f, *d, s, names)?
                    } else {
                        // `dyn Iterator[Item = i32]`、`dyn Tr[A, Out = u8]`
                        let shown: Vec<&GenericArg> = s[..own].iter().filter(|a| !matches!(a, GenericArg::Region(Region::Erased | Region::Late(_)))).collect();
                        write!(f, "[")?;
                        let mut first = true;
                        for a in shown {
                            if !first {
                                write!(f, ", ")?;
                            }
                            first = false;
                            match a {
                                GenericArg::Ty(t) => write_ty(f, t, names)?,
                                GenericArg::Region(r) => write!(f, "{}", region_name(*r))?,
                                GenericArg::Const(c) => write_const(f, c, Some(names))?,
                            }
                        }
                        for (n, v) in assoc.iter().zip(s[own..].iter()) {
                            if !first {
                                write!(f, ", ")?;
                            }
                            first = false;
                            write!(f, "{} = ", n)?;
                            if let GenericArg::Ty(t) = v {
                                write_ty(f, t, names)?;
                            }
                        }
                        write!(f, "]")?;
                    }
                }
            }
            if a & AUTO_SEND != 0 {
                write!(f, " + Send")?;
            }
            if a & AUTO_SHARE != 0 {
                write!(f, " + Share")?;
            }
            Ok(())
        }
        TyKind::Infer(InferTy::Int(_)) => write!(f, "{{integer}}"),
        TyKind::Infer(InferTy::Float(_)) => write!(f, "{{float}}"),
        TyKind::Infer(_) => write!(f, "_"),
        TyKind::Error => write!(f, "{{error}}"),
    }
}

impl fmt::Debug for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_ty(f, self, &Show { name: &def_table::debug_name, lits: &|_, _, _| None, opaque: &|d, i, _| format!("impl#{}.{}", d.0, i), assoc_own: &|_| 0, dyn_assoc: &|_, s| (s.len(), vec![]) })
    }
}
