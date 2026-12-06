//! 型の表現（基本設計書 4章）。型は不変で Rc により共有する。

use std::fmt;
use std::rc::Rc;

/// `dyn Tr + Send` の自動トレイト（TyKind::Dyn の第3要素のビット）
pub const AUTO_SEND: u8 = 1;
pub const AUTO_SHARE: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DefId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatTy {
    F32,
    F64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Mutbl {
    Not,
    Mut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Region {
    Erased,
    Static,
    /// ジェネリクス引数リスト中の位置
    Early(u32),
    /// 借用検査の領域変数
    Var(u32),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Const {
    Val(u64),
    Param(u32, Rc<str>),
    Infer(u32),
    Error,
    /// `c - k`（長さが型引数の配列のパターンの残り `[N - k]T`）。単相化で c が値になると引き算する
    Sub(Rc<Const>, u64),
}

impl Const {
    /// `c - k` を作る（値なら計算し、引き算の入れ子はまとめる）
    pub fn sub(c: Const, k: u64) -> Const {
        if k == 0 {
            return c;
        }
        match c {
            Const::Val(v) => Const::Val(v.saturating_sub(k)),
            Const::Error => Const::Error,
            Const::Sub(b, j) => Const::Sub(b, j + k),
            c => Const::Sub(Rc::new(c), k),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InferTy {
    Var(u32),
    Int(u32),
    Float(u32),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FnPtrSig {
    pub inputs: Vec<Ty>,
    pub output: Ty,
    pub abi_c: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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
    /// トレイトオブジェクト：主トレイト、その引数（Self を除く）、追加の自動トレイト（AUTO_SEND・AUTO_SHARE のビット集合）
    Dyn(DefId, Substs, u8),
    Infer(InferTy),
    Error,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Ty(pub Rc<TyKind>);

/// クロージャの呼出し方（捕捉した変数の使い方から決まる）
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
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
#[derive(Clone, Debug)]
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
            if matches!(t.kind(), TyKind::Param(..) | TyKind::Projection(..)) {
                found = true
            }
            if let TyKind::Array(_, Const::Param(..) | Const::Sub(..)) = t.kind() {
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
            TyKind::Array(t, _) | TyKind::Slice(t) | TyKind::Ref(_, _, t) | TyKind::Ptr(_, t) => t.walk(f),
            TyKind::Adt(_, s) | TyKind::FnDef(_, s) | TyKind::Closure(_, _, s) | TyKind::Projection(_, s, _) | TyKind::Dyn(_, s, _) => {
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
        c.clone()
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
            TyKind::Dyn(d, s, a) => TyKind::Dyn(*d, self.fold_substs(s), *a),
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
        if let Const::Sub(b, k) = c {
            return Const::sub(self.fold_const(b), *k);
        }
        c.clone()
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
}

impl fmt::Display for TyDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_ty(f, self.ty, self.names)
    }
}

fn write_substs(f: &mut fmt::Formatter<'_>, s: &[GenericArg], names: &dyn Fn(DefId) -> String) -> fmt::Result {
    let shown: Vec<&GenericArg> = s.iter().filter(|a| !matches!(a, GenericArg::Region(Region::Erased))).collect();
    if shown.is_empty() {
        return Ok(());
    }
    write!(f, "[")?;
    for (i, a) in shown.iter().enumerate() {
        if i > 0 {
            write!(f, ", ")?;
        }
        match a {
            GenericArg::Ty(t) => write_ty(f, t, names)?,
            GenericArg::Region(r) => write!(f, "{}", region_name(*r))?,
            GenericArg::Const(c) => write_const(f, c)?,
        }
    }
    write!(f, "]")
}

fn region_name(r: Region) -> String {
    match r {
        Region::Static => "'static".into(),
        Region::Early(i) => format!("'{}", i),
        Region::Var(v) => format!("'?{}", v),
        Region::Erased => "'_".into(),
    }
}

fn write_const(f: &mut fmt::Formatter<'_>, c: &Const) -> fmt::Result {
    match c {
        Const::Val(v) => write!(f, "{}", v),
        Const::Param(_, n) => write!(f, "{}", n),
        Const::Infer(_) => write!(f, "_"),
        Const::Error => write!(f, "{{error}}"),
        Const::Sub(b, k) => {
            write_const(f, b)?;
            write!(f, " - {}", k)
        }
    }
}

pub fn write_ty(f: &mut fmt::Formatter<'_>, t: &Ty, names: &dyn Fn(DefId) -> String) -> fmt::Result {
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
            write_const(f, c)?;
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
            write!(f, "{}", names(*d))?;
            write_substs(f, s, names)
        }
        TyKind::FnDef(d, s) => {
            let n = names(*d);
            write!(f, "fn {}", n)?;
            // 内部表現（Debug、記号名の生成に使う）では代入も区別する
            if n.starts_with('#') {
                write_substs(f, s, names)?;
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
            let n = names(*d);
            if n.starts_with('#') {
                // 内部表現：定義元・式番号・代入（捕捉した変数の型を含む）で区別する
                write!(f, "{{closure{}:{}", n, e)?;
                write_substs(f, s, names)?;
                write!(f, "}}")
            } else {
                write!(f, "{{closure}}")
            }
        }
        TyKind::Param(_, n) => write!(f, "{}", n),
        TyKind::Projection(_tr, s, a) => {
            if let Some(GenericArg::Ty(st)) = s.first() {
                write_ty(f, st, names)?;
            }
            write!(f, ".{}", names(*a))
        }
        TyKind::Dyn(d, s, a) => {
            let name = names(*d);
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
                _ => write_substs(f, s, names)?,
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
        write_ty(f, self, &|d| format!("#{}", d.0))
    }
}
