//! 検証用 IR の出力（LR-12、詳細設計書 10.2）：MIR → SMT-LIB2。
//!
//! 副作用のない関数（整数・bool・char、それらからなる構造体・タプル・列挙型、それらへの共有参照を受け取り返す）を、
//! 記号実行で SMT-LIB2 の `define-fun` に写す。分岐は経路ごとに条件を持ち、結果は経路条件の `ite` で合わせる。
//! 呼び出す関数は本体を展開する。ループは経路ごとの基本ブロック数の上限まで展開し、それを超えると写せない。
//!
//! 関数 `f`（定義のパス）ごとに次を出力する：
//! - 戻り値：スカラーなら `f`、構造体・タプルなら `f.<フィールド>`、列挙型なら `f.tag`（変種の番号、32 ビット）と
//!   `f.<変種>.<フィールド>`
//! - `f.panics`：Assert（溢れ・0 除算・範囲外）・unreachable・戻らない呼出しのいずれかに至る入力の条件
//! - `f.wf`：引数の整合条件（列挙型の引数の tag が変種の数未満）
//!
//! 引数は構造体・参照を展開した葉の並び（`self.w0` など）で、全ての定義が同じ並びを取る。
//! 整数演算は生成コードと同じ意味（2 の補数で折り返し、シフト量はビット幅で剰余、比較は型の符号に従う）。
use crate::ctx::Tcx;
use crate::interp::ConstValue;
use crate::mir::*;
use crate::ty::*;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::rc::Rc;
use tsr_syntax::ast::BinOp;

/// 経路ごとに実行できる基本ブロックの上限（ループの展開の上限）
const MAX_STEPS: usize = 20_000;
/// 1 関数あたりの経路数の上限
const MAX_PATHS: usize = 4096;
/// 呼出しの展開の深さの上限
const MAX_DEPTH: usize = 48;
/// これより長い式は補助定義に切り出して共有する
const SHARE_LEN: usize = 72;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sort {
    Bool,
    Bv(u32),
}

impl Sort {
    fn smt(self) -> String {
        match self {
            Sort::Bool => "Bool".into(),
            Sort::Bv(w) => format!("(_ BitVec {})", w),
        }
    }
}

/// 項：定数か SMT-LIB2 の式（文字列）
#[derive(Clone, Debug, PartialEq)]
enum T {
    C(u128),
    B(bool),
    S(Rc<str>),
}

#[derive(Clone, Debug, PartialEq)]
enum PathEl {
    F(u32),
    VF(u32, u32),
}

#[derive(Clone, Debug)]
enum V {
    Int { t: T, w: u32, s: bool },
    Bool(T),
    Agg(Vec<V>),
    /// tag は 32 ビットの変種番号
    Enum { tag: T, vars: Vec<Vec<V>> },
    Ptr { slot: usize, path: Rc<[PathEl]> },
    Fn(DefId, Substs),
    Unit,
    Undef,
}

struct Frame {
    body: Rc<Body>,
    substs: Substs,
    base: usize,
    bb: BB,
    /// 呼出し元での結果の置き場所と続き
    ret: Option<(Place, BB)>,
}

struct Path {
    mem: Vec<V>,
    stack: Vec<Frame>,
    pc: T,
    steps: usize,
}

impl Clone for Path {
    fn clone(&self) -> Path {
        Path {
            mem: self.mem.clone(),
            stack: self
                .stack
                .iter()
                .map(|f| Frame { body: f.body.clone(), substs: f.substs.clone(), base: f.base, bb: f.bb, ret: f.ret.clone() })
                .collect(),
            pc: self.pc.clone(),
            steps: self.steps,
        }
    }
}

enum Outcome {
    Return(T, V),
    Panic(T),
}

fn mask(w: u32) -> u128 {
    if w >= 128 {
        u128::MAX
    } else {
        (1u128 << w) - 1
    }
}

fn sext(v: u128, w: u32) -> i128 {
    if w >= 128 {
        v as i128
    } else {
        let sh = 128 - w;
        ((v << sh) as i128) >> sh
    }
}

fn bv_lit(v: u128, w: u32) -> String {
    let v = v & mask(w);
    if w % 4 == 0 {
        format!("#x{:0width$x}", v, width = (w / 4) as usize)
    } else {
        format!("#b{:0width$b}", v, width = w as usize)
    }
}

fn simple_symbol(s: &str) -> bool {
    !s.is_empty()
        && !s.chars().next().unwrap().is_ascii_digit()
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "~!@$%^&*_-+=<>.?/".contains(c))
}

/// SMT-LIB2 の記号（必要なら |…| で囲む）
pub fn symbol(s: &str) -> String {
    if simple_symbol(s) {
        s.to_string()
    } else {
        format!("|{}|", s.replace('|', "_").replace('\\', "_"))
    }
}

fn ttext(t: &T, sort: Sort) -> String {
    match t {
        T::C(v) => match sort {
            Sort::Bv(w) => bv_lit(*v, w),
            Sort::Bool => (if *v != 0 { "true" } else { "false" }).into(),
        },
        T::B(b) => (if *b { "true" } else { "false" }).into(),
        T::S(s) => s.to_string(),
    }
}

/// 1 関数ぶんの変換器
struct Tr<'a> {
    tcx: &'a Tcx,
    fname: String,
    /// 展開した引数（名前, ソート）
    params: Vec<(String, Sort)>,
    /// 補助定義（出力順）
    aux: Vec<String>,
    memo: HashMap<String, String>,
    wf: Vec<String>,
    /// 引数・戻り値に現れる列挙型（表示名 → 変種の名前を番号順に）
    enums: std::collections::BTreeMap<String, Vec<String>>,
}

type R<X> = Result<X, String>;

impl<'a> Tr<'a> {
    fn app(&self, name: &str) -> String {
        if self.params.is_empty() {
            symbol(name)
        } else {
            let ps: Vec<String> = self.params.iter().map(|(n, _)| symbol(n)).collect();
            format!("({} {})", symbol(name), ps.join(" "))
        }
    }

    fn param_list(&self) -> String {
        let ps: Vec<String> = self.params.iter().map(|(n, s)| format!("({} {})", symbol(n), s.smt())).collect();
        format!("({})", ps.join(" "))
    }

    /// 長い式を補助定義に切り出す
    fn share(&mut self, t: T, sort: Sort) -> T {
        let T::S(s) = &t else { return t };
        if s.len() <= SHARE_LEN {
            return t;
        }
        if let Some(n) = self.memo.get(&**s) {
            return T::S(self.app(n).into());
        }
        let name = format!("{}!{}", self.fname, self.aux.len());
        self.aux.push(format!("(define-fun {} {} {}\n  {})", symbol(&name), self.param_list(), sort.smt(), s));
        self.memo.insert(s.to_string(), name.clone());
        T::S(self.app(&name).into())
    }

    fn mk(&mut self, s: String, sort: Sort) -> T {
        self.share(T::S(s.into()), sort)
    }

    // ---------------- bool ----------------

    fn not(&mut self, a: &T) -> T {
        match a {
            T::B(b) => T::B(!b),
            T::C(v) => T::B(*v == 0),
            T::S(s) => {
                // (not (not x)) → x（項は 1 つの S 式なので、先頭の "(not " と末尾の ")" を外せば x）
                if let Some(inner) = s.strip_prefix("(not ").and_then(|r| r.strip_suffix(')')) {
                    return T::S(inner.into());
                }
                self.mk(format!("(not {})", s), Sort::Bool)
            }
        }
    }

    fn and(&mut self, a: &T, b: &T) -> T {
        match (a, b) {
            (T::B(false), _) | (_, T::B(false)) => T::B(false),
            (T::B(true), x) | (x, T::B(true)) => x.clone(),
            _ => self.mk(format!("(and {} {})", ttext(a, Sort::Bool), ttext(b, Sort::Bool)), Sort::Bool),
        }
    }

    fn or(&mut self, a: &T, b: &T) -> T {
        match (a, b) {
            (T::B(true), _) | (_, T::B(true)) => T::B(true),
            (T::B(false), x) | (x, T::B(false)) => x.clone(),
            _ => self.mk(format!("(or {} {})", ttext(a, Sort::Bool), ttext(b, Sort::Bool)), Sort::Bool),
        }
    }

    fn ite(&mut self, c: &T, a: &T, b: &T, sort: Sort) -> T {
        match c {
            T::B(true) => return a.clone(),
            T::B(false) => return b.clone(),
            _ => {}
        }
        if a == b {
            return a.clone();
        }
        let s = format!("(ite {} {} {})", ttext(c, Sort::Bool), ttext(a, sort), ttext(b, sort));
        self.mk(s, sort)
    }

    // ---------------- ビット列 ----------------

    fn bv1(&mut self, op: &str, a: &T, w: u32) -> T {
        self.mk(format!("({} {})", op, ttext(a, Sort::Bv(w))), Sort::Bv(w))
    }

    fn bv2(&mut self, op: &str, a: &T, b: &T, w: u32, res: Sort) -> T {
        self.mk(format!("({} {} {})", op, ttext(a, Sort::Bv(w)), ttext(b, Sort::Bv(w))), res)
    }

    /// 幅 from のビット列を幅 to に（符号拡張・ゼロ拡張・切り詰め）
    fn resize(&mut self, a: &T, from: u32, to: u32, signed: bool) -> T {
        if from == to {
            return a.clone();
        }
        if let T::C(v) = a {
            let v = if signed && to > from { (sext(*v, from) as u128) & mask(to) } else { v & mask(from) & mask(to) };
            return T::C(v);
        }
        let s = if to < from {
            format!("((_ extract {} 0) {})", to - 1, ttext(a, Sort::Bv(from)))
        } else {
            format!("((_ {} {}) {})", if signed { "sign_extend" } else { "zero_extend" }, to - from, ttext(a, Sort::Bv(from)))
        };
        self.mk(s, Sort::Bv(to))
    }

    fn eq(&mut self, a: &T, b: &T, sort: Sort) -> T {
        match (a, b) {
            (T::C(x), T::C(y)) => T::B(x == y),
            (T::B(x), T::B(y)) => T::B(x == y),
            _ => self.mk(format!("(= {} {})", ttext(a, sort), ttext(b, sort)), Sort::Bool),
        }
    }

    /// 整数の二項演算（比較は Bool を返す）
    fn int_bin(&mut self, op: BinOp, a: &T, b: &T, w: u32, s: bool) -> R<V> {
        use BinOp::*;
        let bv = Sort::Bv(w);
        let m = mask(w);
        if let (T::C(x), T::C(y)) = (a, b) {
            let (x, y) = (x & m, y & m);
            let (sx, sy) = (sext(x, w), sext(y, w));
            let int = |v: u128| V::Int { t: T::C(v & m), w, s };
            let r = match op {
                Add => Some(int(x.wrapping_add(y))),
                Sub => Some(int(x.wrapping_sub(y))),
                Mul => Some(int(x.wrapping_mul(y))),
                Div if y != 0 => Some(int(if s { sx.wrapping_div(sy) as u128 } else { x / y })),
                Rem if y != 0 => Some(int(if s { sx.wrapping_rem(sy) as u128 } else { x % y })),
                BitAnd => Some(int(x & y)),
                BitOr => Some(int(x | y)),
                BitXor => Some(int(x ^ y)),
                Shl => Some(int(x << (y as u32 % w))),
                Shr => Some(int(if s { (sx >> (y as u32 % w)) as u128 } else { x >> (y as u32 % w) })),
                Eq => Some(V::Bool(T::B(x == y))),
                Ne => Some(V::Bool(T::B(x != y))),
                Lt => Some(V::Bool(T::B(if s { sx < sy } else { x < y }))),
                Le => Some(V::Bool(T::B(if s { sx <= sy } else { x <= y }))),
                Gt => Some(V::Bool(T::B(if s { sx > sy } else { x > y }))),
                Ge => Some(V::Bool(T::B(if s { sx >= sy } else { x >= y }))),
                _ => None,
            };
            if let Some(r) = r {
                return Ok(r);
            }
        }
        let int = |t: T| V::Int { t, w, s };
        Ok(match op {
            Add => int(self.bv2("bvadd", a, b, w, bv)),
            Sub => int(self.bv2("bvsub", a, b, w, bv)),
            Mul => int(self.bv2("bvmul", a, b, w, bv)),
            Div => int(self.bv2(if s { "bvsdiv" } else { "bvudiv" }, a, b, w, bv)),
            Rem => int(self.bv2(if s { "bvsrem" } else { "bvurem" }, a, b, w, bv)),
            BitAnd => int(self.bv2("bvand", a, b, w, bv)),
            BitOr => int(self.bv2("bvor", a, b, w, bv)),
            BitXor => int(self.bv2("bvxor", a, b, w, bv)),
            Shl | Shr => {
                // シフト量はビット幅で剰余（生成コードと同じ）
                let amt = if let T::C(y) = b {
                    T::C((y & m) % w as u128)
                } else {
                    self.bv2("bvand", b, &T::C((w - 1) as u128), w, bv)
                };
                let o = match (op, s) {
                    (Shl, _) => "bvshl",
                    (_, true) => "bvashr",
                    _ => "bvlshr",
                };
                int(self.bv2(o, a, &amt, w, bv))
            }
            Eq => V::Bool(self.eq(a, b, bv)),
            Ne => {
                let e = self.eq(a, b, bv);
                V::Bool(self.not(&e))
            }
            Lt => V::Bool(self.bv2(if s { "bvslt" } else { "bvult" }, a, b, w, Sort::Bool)),
            Le => V::Bool(self.bv2(if s { "bvsle" } else { "bvule" }, a, b, w, Sort::Bool)),
            Gt => V::Bool(self.bv2(if s { "bvsgt" } else { "bvugt" }, a, b, w, Sort::Bool)),
            Ge => V::Bool(self.bv2(if s { "bvsge" } else { "bvuge" }, a, b, w, Sort::Bool)),
            And | Or => return Err("logical operator on integers".into()),
        })
    }

    /// 溢れの判定（CheckedBinOp の 2 つ目）
    fn overflow(&mut self, op: BinOp, a: &T, b: &T, w: u32, s: bool) -> R<T> {
        if w >= 128 {
            // 生成コードも 128 ビットの溢れは検出しない
            return Ok(T::B(false));
        }
        if let (T::C(x), T::C(y)) = (a, b) {
            let (x, y) = (x & mask(w), y & mask(w));
            let (sx, sy) = (sext(x, w), sext(y, w));
            let (lo, hi) = (-(1i128 << (w - 1)), (1i128 << (w - 1)) - 1);
            let of = match (op, s) {
                (BinOp::Add, false) => x + y > mask(w),
                (BinOp::Sub, false) => x < y,
                (BinOp::Mul, false) => x.checked_mul(y).is_none_or(|p| p > mask(w)),
                (BinOp::Add, true) => !(lo..=hi).contains(&(sx + sy)),
                (BinOp::Sub, true) => !(lo..=hi).contains(&(sx - sy)),
                (BinOp::Mul, true) => sx.checked_mul(sy).is_none_or(|p| !(lo..=hi).contains(&p)),
                _ => return Err(format!("checked {:?}", op)),
            };
            return Ok(T::B(of));
        }
        let (ta, tb) = (ttext(a, Sort::Bv(w)), ttext(b, Sort::Bv(w)));
        let s = match (op, s) {
            (BinOp::Add, false) => format!("(= ((_ extract {w} {w}) (bvadd ((_ zero_extend 1) {ta}) ((_ zero_extend 1) {tb}))) #b1)"),
            (BinOp::Sub, false) => format!("(bvult {ta} {tb})"),
            (BinOp::Mul, false) => format!(
                "(not (= ((_ extract {hi} {w}) (bvmul ((_ zero_extend {w}) {ta}) ((_ zero_extend {w}) {tb}))) {z}))",
                hi = 2 * w - 1,
                z = bv_lit(0, w)
            ),
            (BinOp::Add | BinOp::Sub, true) => {
                let o = if op == BinOp::Add { "bvadd" } else { "bvsub" };
                format!(
                    "(let ((r ({o} ((_ sign_extend 1) {ta}) ((_ sign_extend 1) {tb})))) (not (= ((_ extract {w} {w}) r) ((_ extract {w1} {w1}) r))))",
                    w1 = w - 1
                )
            }
            (BinOp::Mul, true) => format!(
                "(let ((p (bvmul ((_ sign_extend {w}) {ta}) ((_ sign_extend {w}) {tb})))) (not (= p ((_ sign_extend {w}) ((_ extract {w1} 0) p)))))",
                w1 = w - 1
            ),
            _ => return Err(format!("checked {:?}", op)),
        };
        Ok(self.mk(s, Sort::Bool))
    }

    // ---------------- 型と値 ----------------

    fn scalar_sort(t: &Ty) -> Option<(Sort, bool)> {
        match t.kind() {
            TyKind::Bool => Some((Sort::Bool, false)),
            TyKind::Char => Some((Sort::Bv(32), false)),
            TyKind::Int(i) => Some((Sort::Bv(i.bits()), i.signed())),
            _ => None,
        }
    }

    fn note_enum(&self, ty: &Ty, vars: &[(String, Vec<(String, Ty)>)], enums: &mut std::collections::BTreeMap<String, Vec<String>>) {
        enums.entry(self.tcx.ty_str(ty)).or_insert_with(|| vars.iter().map(|(n, _)| n.clone()).collect());
    }

    fn field_tys(&self, d: DefId, substs: &Substs) -> Vec<(String, Vec<(String, Ty)>)> {
        let adt = self.tcx.adt(d);
        adt.variants
            .iter()
            .map(|v| {
                let fs = v
                    .fields
                    .iter()
                    .enumerate()
                    .map(|(i, f)| (if f.name.is_empty() { i.to_string() } else { f.name.clone() }, subst(&f.ty, substs)))
                    .collect();
                (v.name.clone(), fs)
            })
            .collect()
    }

    /// 型 ty の引数を名前 name の葉に展開した記号値
    fn sym_value(&mut self, ty: &Ty, name: &str, mem: &mut Vec<V>) -> R<V> {
        if let Some((sort, s)) = Self::scalar_sort(ty) {
            self.params.push((name.to_string(), sort));
            let t = T::S(symbol(name).into());
            return Ok(match sort {
                Sort::Bool => V::Bool(t),
                Sort::Bv(w) => V::Int { t, w, s },
            });
        }
        match ty.kind() {
            TyKind::Tuple(ts) => {
                let mut vs = vec![];
                for (i, t) in ts.iter().enumerate() {
                    vs.push(self.sym_value(t, &format!("{}.{}", name, i), mem)?);
                }
                Ok(if ts.is_empty() { V::Unit } else { V::Agg(vs) })
            }
            TyKind::Adt(d, substs) => {
                let adt = self.tcx.adt(*d);
                let vars = self.field_tys(*d, substs);
                if !adt.is_enum {
                    let mut vs = vec![];
                    for (fname, t) in &vars[0].1 {
                        vs.push(self.sym_value(t, &format!("{}.{}", name, fname), mem)?);
                    }
                    return Ok(V::Agg(vs));
                }
                let mut enums = std::mem::take(&mut self.enums);
                self.note_enum(ty, &vars, &mut enums);
                self.enums = enums;
                let tagn = format!("{}.tag", name);
                self.params.push((tagn.clone(), Sort::Bv(32)));
                self.wf.push(format!("(bvult {} {})", symbol(&tagn), bv_lit(vars.len() as u128, 32)));
                let mut vv = vec![];
                for (vname, fs) in &vars {
                    let mut vs = vec![];
                    for (fname, t) in fs {
                        vs.push(self.sym_value(t, &format!("{}.{}.{}", name, vname, fname), mem)?);
                    }
                    vv.push(vs);
                }
                Ok(V::Enum { tag: T::S(symbol(&tagn).into()), vars: vv })
            }
            TyKind::Ref(_, Mutbl::Not, inner) => {
                let v = self.sym_value(inner, name, mem)?;
                mem.push(v);
                Ok(V::Ptr { slot: mem.len() - 1, path: Rc::from(vec![]) })
            }
            _ if ty.is_unit() => Ok(V::Unit),
            _ => Err(format!("parameter type {} is not supported", self.tcx.ty_str(ty))),
        }
    }

    /// 戻り値の葉（名前の接尾辞, ソート, 項）
    fn leaves(&self, ty: &Ty, v: &V, name: &str, out: &mut Vec<(String, Sort, T)>) -> R<()> {
        self.leaves_e(ty, v, name, out, None)
    }

    fn leaves_e(&self, ty: &Ty, v: &V, name: &str, out: &mut Vec<(String, Sort, T)>, mut enums: Option<&mut std::collections::BTreeMap<String, Vec<String>>>) -> R<()> {
        let join = |a: &str, b: &str| if a.is_empty() { b.to_string() } else { format!("{}.{}", a, b) };
        if let Some((sort, _)) = Self::scalar_sort(ty) {
            let t = match v {
                V::Int { t, .. } | V::Bool(t) => t.clone(),
                _ => match sort {
                    Sort::Bool => T::B(false),
                    _ => T::C(0),
                },
            };
            out.push((name.to_string(), sort, t));
            return Ok(());
        }
        match ty.kind() {
            TyKind::Tuple(ts) => {
                for (i, t) in ts.iter().enumerate() {
                    let fv = match v {
                        V::Agg(vs) => vs.get(i).cloned().unwrap_or(V::Undef),
                        _ => V::Undef,
                    };
                    self.leaves_e(t, &fv, &join(name, &i.to_string()), out, enums.as_deref_mut())?;
                }
                Ok(())
            }
            TyKind::Adt(d, substs) => {
                let adt = self.tcx.adt(*d);
                let vars = self.field_tys(*d, substs);
                if !adt.is_enum {
                    for (i, (fname, t)) in vars[0].1.iter().enumerate() {
                        let fv = match v {
                            V::Agg(vs) => vs.get(i).cloned().unwrap_or(V::Undef),
                            _ => V::Undef,
                        };
                        self.leaves_e(t, &fv, &join(name, fname), out, enums.as_deref_mut())?;
                    }
                    return Ok(());
                }
                if let Some(e) = enums.as_deref_mut() {
                    self.note_enum(ty, &vars, e);
                }
                let tag = match v {
                    V::Enum { tag, .. } => tag.clone(),
                    _ => T::C(0),
                };
                out.push((join(name, "tag"), Sort::Bv(32), tag));
                for (vi, (vname, fs)) in vars.iter().enumerate() {
                    for (fi, (fname, t)) in fs.iter().enumerate() {
                        let fv = match v {
                            V::Enum { vars, .. } => vars.get(vi).and_then(|f| f.get(fi)).cloned().unwrap_or(V::Undef),
                            _ => V::Undef,
                        };
                        self.leaves_e(t, &fv, &join(&join(name, vname), fname), out, enums.as_deref_mut())?;
                    }
                }
                Ok(())
            }
            _ if ty.is_unit() || matches!(ty.kind(), TyKind::Never) => Ok(()),
            _ => Err(format!("return type {} is not supported", self.tcx.ty_str(ty))),
        }
    }

    /// 定数の値（スカラーのみ）
    fn const_bytes(cv: &ConstValue, ty: &Ty) -> R<V> {
        let Some((sort, s)) = Self::scalar_sort(ty) else {
            if ty.is_unit() {
                return Ok(V::Unit);
            }
            return Err("constant of a non-scalar type".into());
        };
        let mut v: u128 = 0;
        for (i, b) in cv.alloc.bytes.iter().take(16).enumerate() {
            v |= (*b as u128) << (8 * i);
        }
        Ok(match sort {
            Sort::Bool => V::Bool(T::B(v & 1 != 0)),
            Sort::Bv(w) => V::Int { t: T::C(v & mask(w)), w, s },
        })
    }

    fn constant(&mut self, c: &Constant, substs: &Substs) -> R<V> {
        let ty = subst(&c.ty, substs);
        let scalar = |v: u128| -> R<V> {
            match Self::scalar_sort(&ty) {
                Some((Sort::Bv(w), s)) => Ok(V::Int { t: T::C(v & mask(w)), w, s }),
                Some((Sort::Bool, _)) => Ok(V::Bool(T::B(v != 0))),
                None => Err("integer constant of a non-scalar type".into()),
            }
        };
        match &c.kind {
            ConstKind::Int(v) => scalar(*v),
            ConstKind::Bool(b) => Ok(V::Bool(T::B(*b))),
            ConstKind::Char(ch) => Ok(V::Int { t: T::C(*ch as u128), w: 32, s: false }),
            ConstKind::Unit | ConstKind::Zst => Ok(V::Unit),
            ConstKind::FnDef(d, s) => Ok(V::Fn(*d, subst_substs(s, substs))),
            ConstKind::Item(d, s) => {
                let s = subst_substs(s, substs);
                let cv = crate::interp::eval_const_item(self.tcx, *d, &s).map_err(|_| format!("constant {} could not be evaluated", self.tcx.def_path(*d)))?;
                Self::const_bytes(&cv, &ty)
            }
            ConstKind::Value(cv) => Self::const_bytes(cv, &ty),
            ConstKind::StaticAddr(d) => Err(format!("reads static {}", self.tcx.def_path(*d))),
            ConstKind::Str(_) | ConstKind::ByteStr(_) | ConstKind::Loc(_) => Err("string constants are not supported".into()),
            ConstKind::Float(_) => Err("floating point is not supported".into()),
            ConstKind::Closure(..) => Err("closures are not supported".into()),
            ConstKind::Comptime(..) | ConstKind::Param(_) => Err("comptime values are not supported".into()),
        }
    }

    // ---------------- 場所 ----------------

    fn locate(&self, p: &Path, place: &Place) -> R<(usize, Vec<PathEl>)> {
        let fr = p.stack.last().unwrap();
        let mut slot = fr.base + place.local as usize;
        let mut path: Vec<PathEl> = vec![];
        let mut down: Option<u32> = None;
        for pr in place.proj.iter() {
            match pr {
                Proj::Field(i, _) => {
                    path.push(match down.take() {
                        Some(v) => PathEl::VF(v, *i),
                        None => PathEl::F(*i),
                    });
                }
                Proj::Downcast(v) => down = Some(*v),
                Proj::Deref => match Self::read_at(&p.mem, slot, &path) {
                    V::Ptr { slot: s2, path: p2 } => {
                        slot = s2;
                        path = p2.to_vec();
                    }
                    _ => return Err("dereference of a value that is not a reference".into()),
                },
                _ => return Err("indexing is not supported".into()),
            }
        }
        Ok((slot, path))
    }

    fn read_at(mem: &[V], slot: usize, path: &[PathEl]) -> V {
        let mut v = &mem[slot];
        for el in path {
            v = match (el, v) {
                (PathEl::F(i), V::Agg(vs)) => match vs.get(*i as usize) {
                    Some(x) => x,
                    None => return V::Undef,
                },
                (PathEl::VF(vi, i), V::Enum { vars, .. }) => match vars.get(*vi as usize).and_then(|f| f.get(*i as usize)) {
                    Some(x) => x,
                    None => return V::Undef,
                },
                _ => return V::Undef,
            };
        }
        v.clone()
    }

    fn write_at(mem: &mut [V], slot: usize, path: &[PathEl], val: V) {
        let mut v = &mut mem[slot];
        for el in path {
            match el {
                PathEl::F(i) => {
                    if !matches!(v, V::Agg(_)) {
                        *v = V::Agg(vec![]);
                    }
                    let V::Agg(vs) = v else { unreachable!() };
                    while vs.len() <= *i as usize {
                        vs.push(V::Undef);
                    }
                    v = &mut vs[*i as usize];
                }
                PathEl::VF(vi, i) => {
                    if !matches!(v, V::Enum { .. }) {
                        *v = V::Enum { tag: T::C(*vi as u128), vars: vec![] };
                    }
                    let V::Enum { vars, .. } = v else { unreachable!() };
                    while vars.len() <= *vi as usize {
                        vars.push(vec![]);
                    }
                    let fs = &mut vars[*vi as usize];
                    while fs.len() <= *i as usize {
                        fs.push(V::Undef);
                    }
                    v = &mut fs[*i as usize];
                }
            }
        }
        *v = val;
    }

    fn operand(&mut self, p: &Path, o: &Operand) -> R<V> {
        match o {
            Operand::Copy(pl) | Operand::Move(pl) => {
                let (s, path) = self.locate(p, pl)?;
                Ok(Self::read_at(&p.mem, s, &path))
            }
            Operand::Const(c) => {
                let substs = p.stack.last().unwrap().substs.clone();
                self.constant(c, &substs)
            }
        }
    }

    fn rvalue(&mut self, p: &Path, rv: &Rvalue) -> R<V> {
        match rv {
            Rvalue::Use(o) => self.operand(p, o),
            Rvalue::Ref(_, pl) => {
                let (slot, path) = self.locate(p, pl)?;
                Ok(V::Ptr { slot, path: Rc::from(path) })
            }
            Rvalue::BinOp(op, a, b) => {
                let (va, vb) = (self.operand(p, a)?, self.operand(p, b)?);
                self.binop(*op, &va, &vb)
            }
            Rvalue::CheckedBinOp(op, a, b) => {
                let (va, vb) = (self.operand(p, a)?, self.operand(p, b)?);
                let r = self.binop(*op, &va, &vb)?;
                let (V::Int { t: ta, w, s }, V::Int { t: tb, .. }) = (&va, &vb) else {
                    return Err("checked operation on non-integers".into());
                };
                let of = self.overflow(*op, ta, tb, *w, *s)?;
                Ok(V::Agg(vec![r, V::Bool(of)]))
            }
            Rvalue::UnOp(op, a) => match (op, self.operand(p, a)?) {
                (UnOp::Not, V::Bool(t)) => Ok(V::Bool(self.not(&t))),
                (UnOp::Not, V::Int { t: T::C(v), w, s }) => Ok(V::Int { t: T::C(!v & mask(w)), w, s }),
                (UnOp::Not, V::Int { t, w, s }) => Ok(V::Int { t: self.bv1("bvnot", &t, w), w, s }),
                (UnOp::Neg, V::Int { t: T::C(v), w, s }) => Ok(V::Int { t: T::C(v.wrapping_neg() & mask(w)), w, s }),
                (UnOp::Neg, V::Int { t, w, s }) => Ok(V::Int { t: self.bv1("bvneg", &t, w), w, s }),
                _ => Err("unary operation on an unsupported value".into()),
            },
            Rvalue::Cast(CastKind::Misc, o, ty) => {
                let substs = p.stack.last().unwrap().substs.clone();
                let ty = subst(ty, &substs);
                let v = self.operand(p, o)?;
                let Some((Sort::Bv(to), ts)) = Self::scalar_sort(&ty) else {
                    if matches!(ty.kind(), TyKind::Bool) {
                        if let V::Bool(_) = v {
                            return Ok(v);
                        }
                    }
                    return Err(format!("cast to {}", self.tcx.ty_str(&ty)));
                };
                match v {
                    V::Int { t, w, s } => Ok(V::Int { t: self.resize(&t, w, to, s), w: to, s: ts }),
                    V::Bool(t) => {
                        let r = self.ite(&t, &T::C(1), &T::C(0), Sort::Bv(to));
                        Ok(V::Int { t: r, w: to, s: ts })
                    }
                    _ => Err("cast of an unsupported value".into()),
                }
            }
            Rvalue::Cast(k, ..) => Err(format!("{:?} cast is not supported", k)),
            Rvalue::Aggregate(AggKind::Tuple, ops) => {
                let mut vs = vec![];
                for o in ops {
                    vs.push(self.operand(p, o)?);
                }
                Ok(if vs.is_empty() { V::Unit } else { V::Agg(vs) })
            }
            Rvalue::Aggregate(AggKind::Adt(d, vi, _), ops) => {
                let mut vs = vec![];
                for o in ops {
                    vs.push(self.operand(p, o)?);
                }
                let adt = self.tcx.adt(*d);
                if adt.is_union {
                    return Err("union value".into());
                }
                if !adt.is_enum {
                    return Ok(V::Agg(vs));
                }
                let mut vars = vec![vec![]; adt.variants.len()];
                vars[*vi as usize] = vs;
                Ok(V::Enum { tag: T::C(*vi as u128), vars })
            }
            Rvalue::Discriminant(pl) => {
                let (s, path) = self.locate(p, pl)?;
                match Self::read_at(&p.mem, s, &path) {
                    V::Enum { tag, .. } => Ok(V::Int { t: tag, w: 32, s: false }),
                    _ => Ok(V::Int { t: T::C(0), w: 32, s: false }),
                }
            }
            Rvalue::AddrOf(..) => Err("raw pointers are not supported".into()),
            Rvalue::InlineAsm(..) => Err("inline assembly is not supported".into()),
            Rvalue::Len(..) | Rvalue::Repeat(..) | Rvalue::Aggregate(AggKind::Array(_), _) => Err("arrays and slices are not supported".into()),
            Rvalue::VtableLoad(..) => Err("trait objects are not supported".into()),
        }
    }

    fn binop(&mut self, op: BinOp, a: &V, b: &V) -> R<V> {
        match (a, b) {
            (V::Int { t: ta, w, s }, V::Int { t: tb, w: wb, .. }) => {
                let tb = if *wb != *w {
                    if !matches!(op, BinOp::Shl | BinOp::Shr) {
                        return Err("operands of different widths".into());
                    }
                    // シフト量は左辺の幅にゼロ拡張・切り詰め（生成コードと同じ）
                    self.resize(tb, *wb, *w, false)
                } else {
                    tb.clone()
                };
                self.int_bin(op, ta, &tb, *w, *s)
            }
            (V::Bool(x), V::Bool(y)) => Ok(V::Bool(match op {
                BinOp::BitAnd | BinOp::And => self.and(x, y),
                BinOp::BitOr | BinOp::Or => self.or(x, y),
                BinOp::Eq => self.eq(x, y, Sort::Bool),
                BinOp::Ne | BinOp::BitXor => {
                    let e = self.eq(x, y, Sort::Bool);
                    self.not(&e)
                }
                // false < true
                BinOp::Lt => {
                    let nx = self.not(x);
                    self.and(&nx, y)
                }
                BinOp::Gt => {
                    let ny = self.not(y);
                    self.and(x, &ny)
                }
                BinOp::Le => {
                    let nx = self.not(x);
                    self.or(&nx, y)
                }
                BinOp::Ge => {
                    let ny = self.not(y);
                    self.or(x, &ny)
                }
                _ => return Err(format!("{:?} on bool", op)),
            })),
            _ => Err(format!("{:?} on unsupported operands", op)),
        }
    }

    /// 本体を持たない組込み関数（std.intrinsics）のうち、整数の演算
    fn intrinsic(&mut self, path: &str, av: &[V]) -> R<V> {
        let name = path.strip_prefix("std.intrinsics.").ok_or_else(|| format!("call to {} (no body)", path))?;
        let ints = || match av {
            [V::Int { t: a, w, s }, V::Int { t: b, .. }] => Some((a.clone(), b.clone(), *w, *s)),
            _ => None,
        };
        let op = match name {
            "wrapping_add" | "add_with_overflow" => BinOp::Add,
            "wrapping_sub" | "sub_with_overflow" => BinOp::Sub,
            "wrapping_mul" | "mul_with_overflow" => BinOp::Mul,
            "black_box" if av.len() == 1 => return Ok(av[0].clone()),
            "spin_loop" => return Ok(V::Agg(vec![])),
            _ => return Err(format!("call to {} (no body)", path)),
        };
        let (a, b, w, s) = ints().ok_or_else(|| format!("{} on non-integers", path))?;
        let r = self.int_bin(op, &a, &b, w, s)?;
        if name.ends_with("_with_overflow") {
            let of = self.overflow(op, &a, &b, w, s)?;
            return Ok(V::Agg(vec![r, V::Bool(of)]));
        }
        Ok(r)
    }

    /// 経路を進める。分かれた経路は work へ、終わった経路は out へ
    /// 経路を 1 ブロック進める。続く経路は next へ、終わった経路は out へ
    fn step(&mut self, mut p: Path, next: &mut Vec<Path>, out: &mut Vec<Outcome>) -> R<()> {
            p.steps += 1;
            if p.steps > MAX_STEPS {
                return Err(format!("a path runs more than {} blocks (unbounded loop?)", MAX_STEPS));
            }
            let (body, bb) = {
                let f = p.stack.last().unwrap();
                (f.body.clone(), f.bb)
            };
            let blk = &body.blocks[bb as usize];
            for st in &blk.stmts {
                if let StmtKind::Assign(pl, rv) = &st.kind {
                    let v = self.rvalue(&p, rv)?;
                    let (s, path) = self.locate(&p, pl)?;
                    Self::write_at(&mut p.mem, s, &path, v);
                }
            }
            let Some(term) = &blk.term else { return Err("block without terminator".into()) };
            match &term.kind {
                TermKind::Goto(t) | TermKind::Drop { target: t, .. } => p.stack.last_mut().unwrap().bb = *t,
                TermKind::SwitchInt { discr, targets, otherwise } => {
                    let d = self.operand(&p, discr)?;
                    let (dt, sort) = match &d {
                        V::Int { t, w, .. } => (t.clone(), Sort::Bv(*w)),
                        V::Bool(t) => (t.clone(), Sort::Bool),
                        _ => return Err("switch on an unsupported value".into()),
                    };
                    let cond_of = |me: &mut Self, v: u128| -> T {
                        match sort {
                            Sort::Bool => {
                                if v == 0 {
                                    me.not(&dt)
                                } else {
                                    dt.clone()
                                }
                            }
                            // 符号付きの判別値も幅で切って比べる
                            Sort::Bv(w) => me.eq(&dt, &T::C(v & mask(w)), sort),
                        }
                    };
                    let mut rest = p.pc.clone();
                    for (v, t) in targets {
                        let c = cond_of(self, *v);
                        let pc = self.and(&rest, &c);
                        if pc != T::B(false) {
                            let mut q = p.clone();
                            q.pc = pc;
                            q.stack.last_mut().unwrap().bb = *t;
                            next.push(q);
                        }
                        let nc = self.not(&c);
                        rest = self.and(&rest, &nc);
                        if rest == T::B(false) {
                            break;
                        }
                    }
                    if rest != T::B(false) {
                        p.pc = rest;
                        p.stack.last_mut().unwrap().bb = *otherwise;
                        next.push(p);
                    }
                    return Ok(());
                }
                TermKind::Assert { cond, expected, target, .. } => {
                    let c = match self.operand(&p, cond)? {
                        V::Bool(t) => t,
                        _ => return Err("assert on a non-bool".into()),
                    };
                    let ok = if *expected { c } else { self.not(&c) };
                    let nok = self.not(&ok);
                    let bad = self.and(&p.pc, &nok);
                    if bad != T::B(false) {
                        out.push(Outcome::Panic(bad));
                    }
                    p.pc = self.and(&p.pc, &ok);
                    if p.pc == T::B(false) {
                        return Ok(());
                    }
                    p.stack.last_mut().unwrap().bb = *target;
                }
                TermKind::Unreachable => {
                    out.push(Outcome::Panic(p.pc.clone()));
                    return Ok(());
                }
                TermKind::Return => {
                    let f = p.stack.pop().unwrap();
                    let v = p.mem[f.base].clone();
                    match f.ret {
                        None => {
                            out.push(Outcome::Return(p.pc.clone(), v));
                            return Ok(());
                        }
                        Some((dest, next)) => {
                            p.mem.truncate(f.base);
                            let (s, path) = self.locate(&p, &dest)?;
                            Self::write_at(&mut p.mem, s, &path, v);
                            p.stack.last_mut().unwrap().bb = next;
                        }
                    }
                }
                TermKind::Call { func, args, dest, target } => {
                    let V::Fn(d, s) = self.operand(&p, func)? else {
                        return Err("indirect calls are not supported".into());
                    };
                    let Some(target) = target else {
                        // 戻らない呼出し（panic など）
                        out.push(Outcome::Panic(p.pc.clone()));
                        return Ok(());
                    };
                    if p.stack.len() >= MAX_DEPTH {
                        return Err("calls nest too deeply (recursion?)".into());
                    }
                    let Some(cb) = self.tcx.mir.get(&d).cloned() else {
                        // 算術の組込み関数は直接写す
                        let path = self.tcx.def_path(d);
                        let mut av = vec![];
                        for a in args {
                            av.push(self.operand(&p, a)?);
                        }
                        let v = self.intrinsic(&path, &av)?;
                        let (sl, pth) = self.locate(&p, dest)?;
                        Self::write_at(&mut p.mem, sl, &pth, v);
                        p.stack.last_mut().unwrap().bb = *target;
                        next.push(p);
                        return Ok(());
                    };
                    if cb.kind != BodyKind::Fn {
                        return Err(format!("call to {}", self.tcx.def_path(d)));
                    }
                    let mut av = vec![];
                    for a in args {
                        av.push(self.operand(&p, a)?);
                    }
                    let base = p.mem.len();
                    p.mem.extend(std::iter::repeat_n(V::Undef, cb.locals.len()));
                    for (i, v) in av.into_iter().enumerate() {
                        if 1 + i < cb.locals.len() {
                            p.mem[base + 1 + i] = v;
                        }
                    }
                    p.stack.push(Frame { body: cb, substs: s, base, bb: 0, ret: Some((dest.clone(), *target)) });
                }
            }
        next.push(p);
        Ok(())
    }
}

/// 経路の位置：呼出しの段ごとのブロック番号。比較は外側の段から（同じなら作業列の順。出力は実行ごとに同じ）
fn position(p: &Path) -> Vec<BB> {
    p.stack.iter().map(|f| f.bb).collect()
}

fn same_point(a: &Path, b: &Path) -> bool {
    a.mem.len() == b.mem.len()
        && a.stack.len() == b.stack.len()
        && a.stack.iter().zip(&b.stack).all(|(x, y)| Rc::ptr_eq(&x.body, &y.body) && x.bb == y.bb && x.base == y.base && x.ret == y.ret)
}

impl<'a> Tr<'a> {
    /// 同じ位置の 2 つの経路を、値を経路条件の ite で合わせた 1 つにする。合わせられなければそのまま返す
    fn merge(&mut self, a: Path, b: Path) -> Result<Path, (Path, Path)> {
        let mut mem = Vec::with_capacity(a.mem.len());
        for (x, y) in a.mem.iter().zip(&b.mem) {
            match self.merge_v(&a.pc, x, y) {
                Some(v) => mem.push(v),
                None => return Err((a, b)),
            }
        }
        let pc = self.or(&a.pc, &b.pc);
        Ok(Path { mem, stack: a.stack, pc, steps: a.steps.max(b.steps) })
    }

    /// c ? x : y
    fn merge_v(&mut self, c: &T, x: &V, y: &V) -> Option<V> {
        Some(match (x, y) {
            (V::Undef, v) | (v, V::Undef) => v.clone(),
            (V::Int { t: a, w, s }, V::Int { t: b, w: w2, .. }) if w == w2 => V::Int { t: self.ite(c, a, b, Sort::Bv(*w)), w: *w, s: *s },
            (V::Bool(a), V::Bool(b)) => V::Bool(self.ite(c, a, b, Sort::Bool)),
            (V::Agg(xs), V::Agg(ys)) if xs.len() == ys.len() => {
                let mut vs = vec![];
                for (a, b) in xs.iter().zip(ys) {
                    vs.push(self.merge_v(c, a, b)?);
                }
                V::Agg(vs)
            }
            (V::Enum { tag: ta, vars: va }, V::Enum { tag: tb, vars: vb }) => {
                let tag = self.ite(c, ta, tb, Sort::Bv(32));
                let n = va.len().max(vb.len());
                let mut vars = vec![];
                for i in 0..n {
                    let fa = va.get(i).cloned().unwrap_or_default();
                    let fb = vb.get(i).cloned().unwrap_or_default();
                    let mut fs = vec![];
                    for j in 0..fa.len().max(fb.len()) {
                        let a = fa.get(j).cloned().unwrap_or(V::Undef);
                        let b = fb.get(j).cloned().unwrap_or(V::Undef);
                        fs.push(self.merge_v(c, &a, &b)?);
                    }
                    vars.push(fs);
                }
                V::Enum { tag, vars }
            }
            (V::Ptr { slot: a, path: pa }, V::Ptr { slot: b, path: pb }) if a == b && pa == pb => x.clone(),
            (V::Fn(a, sa), V::Fn(b, sb)) if a == b && sa == sb => x.clone(),
            (V::Unit, V::Unit) => V::Unit,
            _ => return None,
        })
    }
}

fn subst_substs(s: &Substs, by: &Substs) -> Substs {
    if by.is_empty() {
        return s.clone();
    }
    s.iter()
        .map(|g| match g {
            GenericArg::Ty(t) => GenericArg::Ty(subst(t, by)),
            x => x.clone(),
        })
        .collect::<Vec<_>>()
        .into()
}

/// 1 関数を SMT-LIB2 に写す。写せなければ理由を返す
pub fn translate_fn(tcx: &Tcx, d: DefId) -> Result<String, String> {
    let body = tcx.mir.get(&d).cloned().ok_or("no MIR body")?;
    if body.kind != BodyKind::Fn {
        return Err("not a function body".into());
    }
    let fname = tcx.def_path(d);
    let mut tr = Tr { tcx, fname: fname.clone(), params: vec![], aux: vec![], memo: HashMap::new(), wf: vec![], enums: Default::default() };
    let mut mem: Vec<V> = vec![];
    let mut args = vec![];
    for i in 1..=body.arg_count {
        let decl = &body.locals[i];
        if decl.ty.has_params() {
            return Err("generic functions are not supported".into());
        }
        let name = decl.name.clone().filter(|n| !n.is_empty() && n != "_").unwrap_or_else(|| format!("arg{}", i));
        args.push(tr.sym_value(&decl.ty, &name, &mut mem)?);
    }
    let ret_ty = body.locals[0].ty.clone();
    if ret_ty.has_params() {
        return Err("generic functions are not supported".into());
    }
    let base = mem.len();
    mem.extend(std::iter::repeat_n(V::Undef, body.locals.len()));
    for (i, v) in args.into_iter().enumerate() {
        mem[base + 1 + i] = v;
    }
    let start = Path { mem, stack: vec![Frame { body: body.clone(), substs: Rc::from(vec![]), base, bb: 0, ret: None }], pc: T::B(true), steps: 0 };
    let mut work = vec![start];
    let mut out = vec![];
    // 位置（呼出しの段ごとのブロック番号）の最も前の経路から 1 ブロックずつ進め、同じ位置に着いた経路は合流させる。
    // 分岐の後の合流点は分岐より後の番号のブロックなので、分岐した経路は合流点で揃って 1 つになる
    while !work.is_empty() {
        let i = (0..work.len()).min_by_key(|&i| position(&work[i])).unwrap();
        let p = work.swap_remove(i);
        let mut next = vec![];
        tr.step(p, &mut next, &mut out)?;
        for q in next {
            match work.iter().position(|w| same_point(w, &q)) {
                Some(j) => {
                    let w = work.swap_remove(j);
                    match tr.merge(w, q) {
                        Ok(m) => work.push(m),
                        Err((w, q)) => {
                            work.push(w);
                            work.push(q);
                        }
                    }
                }
                None => work.push(q),
            }
        }
        if work.len() + out.len() > MAX_PATHS {
            return Err(format!("more than {} paths", MAX_PATHS));
        }
    }
    // 戻り値：経路条件の ite で合わせる
    let mut rets: Vec<(T, Vec<(String, Sort, T)>)> = vec![];
    let mut panics: Vec<T> = vec![];
    for o in &out {
        match o {
            Outcome::Return(pc, v) => {
                let mut ls = vec![];
                tr.leaves(&ret_ty, v, "", &mut ls)?;
                rets.push((pc.clone(), ls));
            }
            Outcome::Panic(pc) => panics.push(pc.clone()),
        }
    }
    let mut shape = vec![];
    let mut enums = std::mem::take(&mut tr.enums);
    tr.leaves_e(&ret_ty, &V::Undef, "", &mut shape, Some(&mut enums))?;
    let mut defs = vec![];
    for (li, (suffix, sort, default)) in shape.iter().enumerate() {
        let mut acc = match rets.last() {
            Some((_, ls)) => ls[li].2.clone(),
            None => default.clone(),
        };
        for (pc, ls) in rets.iter().rev().skip(1) {
            acc = tr.ite(pc, &ls[li].2, &acc, *sort);
        }
        let name = if suffix.is_empty() { fname.clone() } else { format!("{}.{}", fname, suffix) };
        defs.push(format!("(define-fun {} {} {}\n  {})", symbol(&name), tr.param_list(), sort.smt(), ttext(&acc, *sort)));
    }
    let mut pan = T::B(false);
    for pc in &panics {
        pan = tr.or(&pan, pc);
    }
    defs.push(format!("(define-fun {} {} Bool\n  {})", symbol(&format!("{}.panics", fname)), tr.param_list(), ttext(&pan, Sort::Bool)));
    let wf = match tr.wf.len() {
        0 => "true".to_string(),
        1 => tr.wf[0].clone(),
        _ => format!("(and {})", tr.wf.join(" ")),
    };
    defs.push(format!("(define-fun {} {} Bool\n  {})", symbol(&format!("{}.wf", fname)), tr.param_list(), wf));
    let mut s = String::new();
    let _ = writeln!(s, "; fn {}", fname);
    let ps: Vec<String> = tr.params.iter().map(|(n, so)| format!("{}: {}", n, so.smt())).collect();
    let _ = writeln!(s, ";   params: {}", if ps.is_empty() { "(none)".into() } else { ps.join(", ") });
    let leaves: Vec<String> = shape.iter().map(|(n, so, _)| format!("{}{} : {}", fname, if n.is_empty() { String::new() } else { format!(".{}", n) }, so.smt())).collect();
    if !leaves.is_empty() {
        let _ = writeln!(s, ";   results: {}", leaves.join(", "));
    }
    for (e, vs) in &enums {
        let l: Vec<String> = vs.iter().enumerate().map(|(i, v)| format!("{} = {}", v, i)).collect();
        let _ = writeln!(s, ";   enum {}: {}", e, l.join(", "));
    }
    let _ = writeln!(s, ";   paths: {} returning, {} panicking", rets.len(), panics.len());
    for a in &tr.aux {
        let _ = writeln!(s, "{}", a);
    }
    for d in &defs {
        let _ = writeln!(s, "{}", d);
    }
    Ok(s)
}

/// 利用者の関数のうち、patterns（定義のパスの完全一致か「.」区切りの末尾一致）に合うものを写す。
/// patterns が空なら全て。戻り値は（SMT-LIB2 の本文, 写せなかった関数と理由）
pub fn emit(tcx: &Tcx, patterns: &[String]) -> (String, Vec<(String, String)>, usize) {
    let mut fns: Vec<(String, DefId)> = tcx
        .mir
        .iter()
        .filter(|(d, b)| tcx.is_user_def(**d) && b.kind == BodyKind::Fn && matches!(tcx.def(**d).kind, crate::ctx::DefKind::Fn | crate::ctx::DefKind::AssocFn))
        .map(|(d, _)| (tcx.def_path(*d), *d))
        .filter(|(p, _)| patterns.is_empty() || patterns.iter().any(|pat| p == pat || p.ends_with(&format!(".{}", pat))))
        .collect();
    fns.sort();
    let mut s = String::from("; Tsurugi verification IR (SMT-LIB2), generated by `tsr verify-ir`\n");
    let mut skipped = vec![];
    let mut n = 0;
    for (p, d) in fns {
        match translate_fn(tcx, d) {
            Ok(t) => {
                s.push('\n');
                s.push_str(&t);
                n += 1;
            }
            Err(e) => skipped.push((p, e)),
        }
    }
    if !skipped.is_empty() {
        s.push('\n');
        for (p, e) in &skipped {
            let _ = writeln!(s, "; not translated: {} ({})", p, e);
        }
    }
    (s, skipped, n)
}
