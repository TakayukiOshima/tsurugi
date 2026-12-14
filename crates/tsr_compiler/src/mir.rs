//! MIR：関数ごとの制御フローグラフ（詳細設計書 6章）。
//! すべての一時値・ムーブ・借用・解放が明示される。パニックは巻き戻さないため
//! Call と Drop は巻き戻し先を持たない。

use crate::ty::*;
use std::fmt;
use std::rc::Rc;
use tsr_diag::Span;
use tsr_syntax::ast::BinOp;

pub type Local = u32;
pub type BB = u32;
pub const RETURN_PLACE: Local = 0;

#[derive(Clone, Debug)]
pub struct LocalDecl {
    pub ty: Ty,
    pub mutable: bool,
    pub name: Option<String>,
    pub span: Span,
    /// 利用者が書いた変数（デバッグ情報・診断で名前を出す）
    pub is_user: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Proj {
    Field(u32, Ty),
    Deref,
    Index(Local),
    ConstIndex(u64),
    /// 末尾から k 番目（k ≥ 1）の要素。2つ目は照合で確かめた長さの下限（借用の重なりの判定に使う）。
    /// 長さが型引数の配列とスライスの、配列・スライスのパターンの後ろの要素
    ConstIndexEnd(u64, u64),
    /// 部分スライス（配列・スライスのパターンの `rest @ ..`）。(先頭, 終わり, 終わりが末尾からの個数か)。
    /// 配列では終わりは絶対位置で、型は `[終わり − 先頭]T`。スライスでは末尾から数えた個数で、型は `[]T`
    Subslice(u64, u64, bool),
    Downcast(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub local: Local,
    pub proj: Rc<[Proj]>,
}

impl Place {
    pub fn local(l: Local) -> Place {
        Place { local: l, proj: Rc::from(Vec::new()) }
    }
    pub fn project(&self, p: Proj) -> Place {
        let mut v = self.proj.to_vec();
        v.push(p);
        Place { local: self.local, proj: v.into() }
    }
    pub fn field(&self, i: u32, ty: Ty) -> Place {
        self.project(Proj::Field(i, ty))
    }
    pub fn deref(&self) -> Place {
        self.project(Proj::Deref)
    }
    pub fn is_local(&self) -> bool {
        self.proj.is_empty()
    }
    pub fn has_deref(&self) -> bool {
        self.proj.iter().any(|p| *p == Proj::Deref)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConstKind {
    /// 整数（ビット列。符号付きも2の補数で格納）
    Int(u128),
    Float(f64),
    Bool(bool),
    Char(char),
    Unit,
    Str(Rc<str>),
    ByteStr(Rc<[u8]>),
    FnDef(DefId, Substs),
    /// const 定義の値（単相化時に評価する）
    Item(DefId, Substs),
    /// comptime ブロック（owner 関数・式番号）：単相化時にインタプリタで評価する
    Comptime(DefId, u32, Substs),
    /// クロージャ本体（定義元関数・式番号）への関数ポインタ
    Closure(DefId, u32, Substs),
    /// 評価済みの値
    Value(Rc<crate::interp::ConstValue>),
    /// サイズ0の型の値
    Zst,
    /// 値引数（`comptime N: usize`）の値。単相化時に代入から決まる
    Param(u32),
    /// static 項目のアドレス（型は *mut T）
    StaticAddr(DefId),
}

/// 値引数の定数を、具体的な代入のもとでの値（整数・bool・char）に置き換える
pub fn resolve_param_const(substs: &Substs, i: u32, ty: &Ty) -> ConstKind {
    let v = match substs.get(i as usize) {
        Some(GenericArg::Const(Const::Val(v))) => *v,
        _ => 0,
    };
    match ty.kind() {
        TyKind::Bool => ConstKind::Bool(v != 0),
        TyKind::Char => ConstKind::Char(char::from_u32(v as u32).unwrap_or('\0')),
        _ => ConstKind::Int(v as u128),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Constant {
    pub kind: ConstKind,
    pub ty: Ty,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    Copy(Place),
    Move(Place),
    Const(Constant),
}

impl Operand {
    pub fn place(&self) -> Option<&Place> {
        match self {
            Operand::Copy(p) | Operand::Move(p) => Some(p),
            _ => None,
        }
    }
    pub fn int(v: u128, ty: Ty) -> Operand {
        Operand::Const(Constant { kind: ConstKind::Int(v), ty })
    }
    pub fn bool(b: bool) -> Operand {
        Operand::Const(Constant { kind: ConstKind::Bool(b), ty: Ty::bool() })
    }
    pub fn unit() -> Operand {
        Operand::Const(Constant { kind: ConstKind::Unit, ty: Ty::unit() })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BorrowKind {
    Shared,
    Mut,
    /// メソッド呼出しの &mut self：引数の評価が終わるまでは共有借用として扱う（7.1）
    TwoPhase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastKind {
    /// 数値・ポインタ間の変換
    Misc,
    /// &[N]T → &[]T
    Unsize,
    ReifyFnPtr,
    /// 参照から生ポインタ
    RefToPtr,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AggKind {
    Tuple,
    Array(Ty),
    Adt(DefId, u32, Substs),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rvalue {
    Use(Operand),
    Ref(BorrowKind, Place),
    AddrOf(Mutbl, Place),
    BinOp(BinOp, Operand, Operand),
    /// (結果, 溢れたか) の組を返す
    CheckedBinOp(BinOp, Operand, Operand),
    UnOp(UnOp, Operand),
    Cast(CastKind, Operand, Ty),
    Aggregate(AggKind, Vec<Operand>),
    Len(Place),
    Discriminant(Place),
    Repeat(Operand, u64),
    /// インラインアセンブリ（命令テンプレート、LLVM の制約文字列、入力）。結果は u64
    InlineAsm(Rc<str>, Rc<str>, Vec<Operand>),
    /// トレイトオブジェクトへのポインタ（データ, vtable）の vtable の項目を読む（dynobj.rs）。
    /// 単相化の後でだけ現れる
    VtableLoad(Operand, u32),
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    Assign(Place, Rvalue),
    StorageLive(Local),
    StorageDead(Local),
    Nop,
}

#[derive(Clone, Debug)]
pub struct Statement {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum AssertMsg {
    Bounds { len: Operand, index: Operand },
    Overflow(BinOp),
    NegOverflow,
    DivZero,
    RemZero,
}

#[derive(Clone, Debug)]
pub enum TermKind {
    Goto(BB),
    SwitchInt { discr: Operand, targets: Vec<(u128, BB)>, otherwise: BB },
    Call { func: Operand, args: Vec<Operand>, dest: Place, target: Option<BB> },
    Drop { place: Place, target: BB },
    Assert { cond: Operand, expected: bool, msg: AssertMsg, target: BB },
    Return,
    Unreachable,
}

#[derive(Clone, Debug)]
pub struct Terminator {
    pub kind: TermKind,
    pub span: Span,
}

impl Terminator {
    pub fn successors(&self) -> Vec<BB> {
        match &self.kind {
            TermKind::Goto(b) => vec![*b],
            TermKind::SwitchInt { targets, otherwise, .. } => {
                let mut v: Vec<BB> = targets.iter().map(|x| x.1).collect();
                v.push(*otherwise);
                v
            }
            TermKind::Call { target, .. } => target.iter().copied().collect(),
            TermKind::Drop { target, .. } => vec![*target],
            TermKind::Assert { target, .. } => vec![*target],
            TermKind::Return | TermKind::Unreachable => vec![],
        }
    }
    pub fn successors_mut(&mut self) -> Vec<&mut BB> {
        match &mut self.kind {
            TermKind::Goto(b) => vec![b],
            TermKind::SwitchInt { targets, otherwise, .. } => {
                let mut v: Vec<&mut BB> = targets.iter_mut().map(|x| &mut x.1).collect();
                v.push(otherwise);
                v
            }
            TermKind::Call { target, .. } => target.iter_mut().collect(),
            TermKind::Drop { target, .. } => vec![target],
            TermKind::Assert { target, .. } => vec![target],
            TermKind::Return | TermKind::Unreachable => vec![],
        }
    }
}

#[derive(Clone, Debug)]
pub struct BlockData {
    pub stmts: Vec<Statement>,
    pub term: Option<Terminator>,
    pub is_unsafe: bool,
}

impl BlockData {
    pub fn term(&self) -> &Terminator {
        self.term.as_ref().expect("block without terminator")
    }
}

/// 2段階借用の情報：借用を作った位置と、それが使われる位置（呼出し）
#[derive(Clone, Debug)]
pub struct TwoPhaseInfo {
    pub temp: Local,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub owner: DefId,
    pub locals: Vec<LocalDecl>,
    pub blocks: Vec<BlockData>,
    pub arg_count: usize,
    pub span: Span,
    /// クロージャ・comptime ブロックなど、定義の一部を切り出した本体
    pub kind: BodyKind,
    /// 借用検査済みか（drop の展開後）
    pub elaborated: bool,
    /// @track_caller：呼出し元の位置を受け取る隠れ引数
    pub caller_loc: Option<Local>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BodyKind {
    Fn,
    Const,
    Closure(u32),
    Comptime(u32),
}

impl Body {
    pub fn local_ty(&self, l: Local) -> &Ty {
        &self.locals[l as usize].ty
    }
    pub fn return_ty(&self) -> &Ty {
        &self.locals[0].ty
    }
    pub fn args(&self) -> std::ops::Range<Local> {
        1..(self.arg_count as Local + 1)
    }
    pub fn predecessors(&self) -> Vec<Vec<BB>> {
        let mut p = vec![vec![]; self.blocks.len()];
        for (i, b) in self.blocks.iter().enumerate() {
            if let Some(t) = &b.term {
                for s in t.successors() {
                    p[s as usize].push(i as BB);
                }
            }
        }
        p
    }
    /// 入口から到達できるブロック（逆後順）
    pub fn reverse_postorder(&self) -> Vec<BB> {
        let n = self.blocks.len();
        let mut visited = vec![false; n];
        let mut post = vec![];
        let mut stack: Vec<(BB, usize)> = vec![(0, 0)];
        visited[0] = true;
        while let Some((b, i)) = stack.pop() {
            let succ = self.blocks[b as usize].term.as_ref().map(|t| t.successors()).unwrap_or_default();
            if i < succ.len() {
                stack.push((b, i + 1));
                let s = succ[i];
                if !visited[s as usize] {
                    visited[s as usize] = true;
                    stack.push((s, 0));
                }
            } else {
                post.push(b);
            }
        }
        post.reverse();
        post
    }
}

/// 型を求める補助
pub fn place_ty(body: &Body, tcx: &crate::ctx::Tcx, p: &Place) -> Ty {
    let mut t = body.local_ty(p.local).clone();
    for pr in p.proj.iter() {
        t = proj_ty(tcx, &t, pr);
    }
    t
}

pub fn proj_ty(_tcx: &crate::ctx::Tcx, t: &Ty, pr: &Proj) -> Ty {
    match pr {
        Proj::Field(_, ft) => ft.clone(),
        Proj::Deref => t.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error),
        Proj::Index(_) | Proj::ConstIndex(_) | Proj::ConstIndexEnd(..) => match t.kind() {
            TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
            _ => Ty::error(),
        },
        Proj::Subslice(from, end, from_end) => subslice_ty(t, *from, *end, *from_end),
        Proj::Downcast(_) => t.clone(),
    }
}

/// 部分スライスの型：配列なら `[終わり − 先頭]T`、スライスなら `[]T`
pub fn subslice_ty(t: &Ty, from: u64, end: u64, from_end: bool) -> Ty {
    match t.kind() {
        TyKind::Array(e, _) if !from_end => Ty::new(TyKind::Array(e.clone(), Const::Val(end.saturating_sub(from)))),
        // 長さが型引数の配列の残り：`[N - (from + end)]T`（単相化の後は値になる）
        TyKind::Array(e, c) => Ty::new(TyKind::Array(e.clone(), Const::sub(c.clone(), from + end))),
        TyKind::Slice(e) => Ty::new(TyKind::Slice(e.clone())),
        _ => Ty::error(),
    }
}

// ---------------- 表示（デバッグ用：tsr build --emit=mir） ----------------

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = format!("_{}", self.local);
        for p in self.proj.iter() {
            s = match p {
                Proj::Field(i, _) => format!("{}.{}", s, i),
                Proj::Deref => format!("(*{})", s),
                Proj::Index(l) => format!("{}[_{}]", s, l),
                Proj::ConstIndex(i) => format!("{}[{}]", s, i),
                Proj::ConstIndexEnd(k, m) => format!("{}[-{} of {}]", s, k, m),
                Proj::Subslice(a, b, e) => format!("{}[{}..{}{}]", s, a, if *e { "-" } else { "" }, b),
                Proj::Downcast(v) => format!("({} as #{})", s, v),
            };
        }
        write!(f, "{}", s)
    }
}

impl fmt::Display for Operand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Operand::Copy(p) => write!(f, "copy {}", p),
            Operand::Move(p) => write!(f, "move {}", p),
            Operand::Const(c) => match &c.kind {
                ConstKind::Int(v) => write!(f, "const {}_{:?}", v, c.ty),
                ConstKind::Float(v) => write!(f, "const {}", v),
                ConstKind::Bool(b) => write!(f, "const {}", b),
                ConstKind::Char(ch) => write!(f, "const {:?}", ch),
                ConstKind::Unit => write!(f, "const ()"),
                ConstKind::StaticAddr(d) => write!(f, "const &static#{}", d.0),
                ConstKind::Str(s) => write!(f, "const {:?}", s),
                ConstKind::ByteStr(_) => write!(f, "const b\"..\""),
                ConstKind::FnDef(d, _) => write!(f, "fn#{}", d.0),
                ConstKind::Item(d, _) => write!(f, "const#{}", d.0),
                ConstKind::Param(i) => write!(f, "param#{}", i),
                ConstKind::Comptime(d, e, _) => write!(f, "comptime#{}/{}", d.0, e),
                ConstKind::Closure(d, e, _) => write!(f, "closure#{}/{}", d.0, e),
                ConstKind::Value(_) => write!(f, "const <value>"),
                ConstKind::Zst => write!(f, "const <zst>"),
            },
        }
    }
}

impl Body {
    pub fn dump(&self) -> String {
        let mut s = String::new();
        for (i, l) in self.locals.iter().enumerate() {
            s.push_str(&format!("  let _{}: {:?}{}\n", i, l.ty, l.name.as_ref().map(|n| format!(" // {}", n)).unwrap_or_default()));
        }
        for (i, b) in self.blocks.iter().enumerate() {
            s.push_str(&format!("  bb{}{}:\n", i, if b.is_unsafe { " (unsafe)" } else { "" }));
            for st in &b.stmts {
                match &st.kind {
                    StmtKind::Assign(p, rv) => s.push_str(&format!("    {} = {:?}\n", p, rv)),
                    StmtKind::StorageLive(l) => s.push_str(&format!("    StorageLive(_{})\n", l)),
                    StmtKind::StorageDead(l) => s.push_str(&format!("    StorageDead(_{})\n", l)),
                    StmtKind::Nop => {}
                }
            }
            if let Some(t) = &b.term {
                s.push_str(&format!("    {:?}\n", t.kind));
            }
        }
        s
    }
}

/// 溢れ得ない加算の検査（N-P-02）：値を返す CheckedBinOp の一時変数のうち、検査を省けるもの。
///
/// 対象は「数えるだけの変数」：64 ビットの整数の局所変数で、引数でなく、`&mut` や生ポインタを取られず（参照・ポインタで
/// 書き換えられない）、代入が「2^32 以下の定数」か「自分に 1 を足した値」だけのもの。そのような変数 x の
/// `x + 1` は溢れない：x は 2^32 から 1 ずつしか増えず、2^63 に届くには 2^63 − 2^32 回（約 9.2×10^18 回）の
/// 加算が要る。1 回に 1 ナノ秒でも約 290 年かかるので、実際に動くプログラムでは起こらない。
/// 検査を消すことで、LLVM がループのベクトル化などの最適化をできるようになる（数える変数は条件付きで増えるため、
/// LLVM 自身には上限が分からない）
pub fn counter_checks(body: &Body) -> std::collections::HashSet<Local> {
    use std::collections::{HashMap, HashSet};
    let n = body.locals.len();
    let is64 = |l: Local| matches!(body.locals[l as usize].ty.kind(), TyKind::Int(i) if i.bits() == 64);
    let small = |o: &Operand| matches!(o, Operand::Const(Constant { kind: ConstKind::Int(v), .. }) if *v <= (1u128 << 32));
    let one = |o: &Operand| matches!(o, Operand::Const(Constant { kind: ConstKind::Int(1), .. }));
    let plain = |o: &Operand| match o {
        Operand::Copy(p) | Operand::Move(p) if p.proj.is_empty() => Some(p.local),
        _ => None,
    };
    let mut bad = vec![false; n];
    for a in body.args() {
        bad[a as usize] = true;
    }
    // 一時変数 → 1 を足す元の変数（定義が 1 つだけのもの）
    let mut inc: HashMap<Local, Local> = HashMap::new();
    let mut defs = vec![0u32; n];
    // 変数 ← 一時変数の結果（x = t.0）
    let mut from_temp: Vec<(Local, Local)> = vec![];
    let mut note_place = |p: &Place, bad: &mut Vec<bool>| {
        bad[p.local as usize] = true;
    };
    for b in &body.blocks {
        for st in &b.stmts {
            let StmtKind::Assign(p, rv) = &st.kind else { continue };
            // 共有参照（&x）からは書き換えられない（整数に内部可変性はない）。&mut x と生ポインタは除く
            match rv {
                Rvalue::Ref(BorrowKind::Shared, _) => {}
                Rvalue::Ref(_, q) | Rvalue::AddrOf(_, q) => note_place(q, &mut bad),
                _ => {}
            }
            if !p.proj.is_empty() {
                // 構造体などの一部への書込み。数える変数は整数なので、ここに来るのは別の変数
                if p.proj.iter().any(|x| matches!(x, Proj::Deref)) {
                    continue;
                }
                bad[p.local as usize] = true;
                continue;
            }
            let l = p.local;
            defs[l as usize] += 1;
            match rv {
                Rvalue::Use(o) if small(o) => {}
                Rvalue::Use(Operand::Copy(q) | Operand::Move(q)) if q.proj.len() == 1 && matches!(q.proj[0], Proj::Field(0, _)) => {
                    from_temp.push((l, q.local));
                }
                Rvalue::CheckedBinOp(BinOp::Add, a, c) => {
                    let src = if one(c) { plain(a) } else if one(a) { plain(c) } else { None };
                    match src {
                        Some(x) => {
                            inc.insert(l, x);
                        }
                        None => bad[l as usize] = true,
                    }
                }
                _ => bad[l as usize] = true,
            }
        }
        if let Some(t) = &b.term {
            if let TermKind::Call { dest, .. } = &t.kind {
                bad[dest.local as usize] = true;
            }
        }
    }
    // x = t.0 は、t が x に 1 を足した一時変数のときだけ許す
    for (x, t) in from_temp {
        match inc.get(&t) {
            Some(src) if *src == x && defs[t as usize] == 1 => {}
            _ => bad[x as usize] = true,
        }
    }
    let mut out = HashSet::new();
    for (t, x) in inc {
        if defs[t as usize] == 1 && !bad[x as usize] && is64(x) && !bad[t as usize] {
            out.insert(t);
        }
    }
    out
}
