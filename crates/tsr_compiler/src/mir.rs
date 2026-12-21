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

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct LocalDecl {
    pub ty: Ty,
    pub mutable: bool,
    pub name: Option<String>,
    pub span: Span,
    /// 利用者が書いた変数（デバッグ情報・診断で名前を出す）
    pub is_user: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Hash)]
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

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Hash)]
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

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub enum ConstKind {
    /// 整数（ビット列。符号付きも2の補数で格納）
    Int(u128),
    Float(f64),
    Bool(bool),
    Char(char),
    Unit,
    Str(Rc<str>),
    /// 位置の文字列（`ファイル:行:列`。#[track_caller] の呼出し元の位置）。位置のまま持ち、使うときに文字列に
    /// する（増分コンパイルで本体の位置を付け直したときも正しい位置になる。§15.4.1）
    Loc(Span),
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
impl std::hash::Hash for ConstKind {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        std::mem::discriminant(self).hash(h);
        match self {
            ConstKind::Int(v) => v.hash(h),
            ConstKind::Float(v) => v.to_bits().hash(h),
            ConstKind::Bool(b) => b.hash(h),
            ConstKind::Char(c) => c.hash(h),
            ConstKind::Str(s) => s.hash(h),
            // 位置は指紋に入れない（借用検査の鍵。§15.4.1）
            ConstKind::Loc(_) => {}
            ConstKind::ByteStr(b) => b.hash(h),
            ConstKind::FnDef(d, s) | ConstKind::Item(d, s) => {
                d.hash(h);
                s.hash(h)
            }
            ConstKind::Comptime(d, i, s) | ConstKind::Closure(d, i, s) => {
                d.hash(h);
                i.hash(h);
                s.hash(h)
            }
            // コンパイル時に評価した値（まれ）：表示した文字列で代える
            ConstKind::Value(v) => format!("{:?}", v).hash(h),
            ConstKind::Param(i) => i.hash(h),
            ConstKind::StaticAddr(d) => d.hash(h),
            ConstKind::Unit | ConstKind::Zst => {}
        }
    }
}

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

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Hash)]
pub struct Constant {
    pub kind: ConstKind,
    pub ty: Ty,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Hash)]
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

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BorrowKind {
    Shared,
    Mut,
    /// メソッド呼出しの &mut self：引数の評価が終わるまでは共有借用として扱う（7.1）
    TwoPhase,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CastKind {
    /// 数値・ポインタ間の変換
    Misc,
    /// &[N]T → &[]T
    Unsize,
    ReifyFnPtr,
    /// 参照から生ポインタ
    RefToPtr,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Hash)]
pub enum AggKind {
    Tuple,
    Array(Ty),
    Adt(DefId, u32, Substs),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Hash)]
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

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Hash)]
pub enum StmtKind {
    Assign(Place, Rvalue),
    StorageLive(Local),
    StorageDead(Local),
    Nop,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Statement {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Hash)]
pub enum AssertMsg {
    Bounds { len: Operand, index: Operand },
    Overflow(BinOp),
    NegOverflow,
    DivZero,
    RemZero,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Hash)]
pub enum TermKind {
    Goto(BB),
    SwitchInt { discr: Operand, targets: Vec<(u128, BB)>, otherwise: BB },
    Call { func: Operand, args: Vec<Operand>, dest: Place, target: Option<BB> },
    Drop { place: Place, target: BB },
    Assert { cond: Operand, expected: bool, msg: AssertMsg, target: BB },
    Return,
    Unreachable,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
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

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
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
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct TwoPhaseInfo {
    pub temp: Local,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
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

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Hash)]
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
                ConstKind::Loc(s) => write!(f, "const loc({:?})", s),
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

/// 再帰の和の速い版（N-P-01）：`fn f(n) -> u64 { if n < 2 { n } else { f(n - 1) + f(n - 2) } }` のように、
/// 自分を呼んだ結果を足して返すだけの関数では、足し算の溢れの検査（溢れたら止める分岐）があると、LLVM が C で行う
/// 「再帰呼出しの片方を累積のループに変える」変形ができない。そこで、検査をしない「速い版」を作る。
///
/// 速い版は、足し算が溢れても止めず、*flag = true にして続ける（呼出し元に戻らない分岐なので、末尾呼出しの形を壊さない）。
/// さらに累積の引数 acc を足し、`return x + f(…)` の形の呼出しを `return f(…, acc + x, flag)`（末尾呼出し）に変え、
/// ほかの戻り口では acc を足して返す。LLVM はこの末尾呼出しをループにする。
/// ほかの検査（引き算の溢れ・0 での割り算など）に当たったときは、止まらずに *flag = true にして戻る（「やり直しの印」）。
/// 呼び出す側（元の名前の関数）は、flag が立たなければ速い版の結果を返し、立てば元の関数（検査あり）を最初から実行し直す。
///
/// 正しさ：
/// - flag が立たなければ、速い版のどの足し算も溢れていないので、結果は本当の和で、型に収まる。戻り値は符号なしの整数なので
///   足す値はどれも 0 以上で、元の関数の途中の和（足す順番が違っても）はどれも本当の和以下だから、元の関数も溢れない。
/// - flag が立てば、元の関数を実行し直す（溢れたか、ほかの検査に当たったかは、元の関数が決める）。
/// - 対象は、局所変数がすべて整数・bool・char・それらの組で、参照もポインタも持たず、自分以外を呼ばず、
///   書込みが局所変数だけの関数（外への作用がない）。広い値は、足し算・代入・戻り値にしか使えない
///   （比べたり、引数に渡したりしない）ので、速い版の制御の流れは元の関数と同じ（やり直しの印で早く戻ることを除く）。
///   そのため、やり直しは元の関数をそのまま実行したのと同じ結果（値・パニックの内容と位置）になる。
/// - 違いが出るのは、元の関数が溢れで止まった後の、元では実行されない残りの計算が終わらない場合だけ
///   （速い版がその計算を続けてしまう）。
///
/// 対象でなければ None。tys は単相化した局所変数の型、is_self は呼出し先が自分自身か
pub fn fast_sum_body(body: &Body, tys: &[Ty], is_self: &dyn Fn(&Operand) -> bool, flag_arg: bool) -> Option<FastSum> {
    use std::collections::HashSet;
    if body.kind != BodyKind::Fn || body.caller_loc.is_some() || tys.len() != body.locals.len() {
        return None;
    }
    let ret_t = &tys[0];
    match ret_t.kind() {
        TyKind::Int(i) if !i.signed() && i.bits() <= 64 => {}
        _ => return None,
    }
    let scalar = |t: &Ty| matches!(t.kind(), TyKind::Int(_) | TyKind::Bool | TyKind::Char);
    for (i, t) in tys.iter().enumerate() {
        let ok = match t.kind() {
            TyKind::Tuple(v) => v.iter().all(|x| scalar(x)) || v.is_empty(),
            _ => scalar(t),
        };
        if !ok {
            return None;
        }
        if i >= 1 && i <= body.arg_count && !scalar(t) {
            return None;
        }
    }
    fn plain(o: &Operand) -> Option<&Place> {
        match o {
            Operand::Copy(p) | Operand::Move(p) => Some(p),
            _ => None,
        }
    }
    // 外への作用がないこと
    let ok_operand = |o: &Operand| match o {
        Operand::Copy(p) | Operand::Move(p) => p.proj.iter().all(|x| matches!(x, Proj::Field(..))),
        Operand::Const(c) => matches!(c.kind, ConstKind::Int(_) | ConstKind::Bool(_) | ConstKind::Char(_) | ConstKind::Unit),
    };
    let mut self_calls = 0;
    for b in &body.blocks {
        for st in &b.stmts {
            let StmtKind::Assign(p, rv) = &st.kind else { continue };
            if !p.proj.is_empty() {
                return None;
            }
            let ops: Vec<&Operand> = match rv {
                Rvalue::Use(a) | Rvalue::UnOp(_, a) | Rvalue::Cast(CastKind::Misc, a, _) => vec![a],
                Rvalue::BinOp(_, a, c) | Rvalue::CheckedBinOp(_, a, c) => vec![a, c],
                _ => return None,
            };
            if !ops.iter().all(|o| ok_operand(o)) {
                return None;
            }
        }
        match &b.term().kind {
            TermKind::Goto(_) | TermKind::Return | TermKind::Unreachable => {}
            TermKind::SwitchInt { discr, .. } => {
                if !ok_operand(discr) {
                    return None;
                }
            }
            TermKind::Assert { cond, .. } => {
                if !ok_operand(cond) {
                    return None;
                }
            }
            TermKind::Call { func, args, dest, target } => {
                if !is_self(func) || !dest.proj.is_empty() || target.is_none() || !args.iter().all(|o| ok_operand(o)) {
                    return None;
                }
                self_calls += 1;
            }
            TermKind::Drop { .. } => return None,
        }
    }
    if self_calls == 0 {
        return None;
    }
    // 広い値：戻り値・自分の呼出しの結果（w）と、それを足す検査付きの足し算の一時変数（wt。値は .0）
    let n = body.locals.len();
    let mut w = vec![false; n];
    let mut wt = vec![false; n];
    w[RETURN_PLACE as usize] = true;
    for b in &body.blocks {
        if let TermKind::Call { dest, .. } = &b.term().kind {
            w[dest.local as usize] = true;
        }
    }
    let wide = |o: &Operand, w: &[bool], wt: &[bool]| match plain(o) {
        Some(p) => (w[p.local as usize] && p.proj.is_empty()) || (wt[p.local as usize] && p.proj.len() == 1 && matches!(p.proj[0], Proj::Field(0, _))),
        None => false,
    };
    loop {
        let mut changed = false;
        for b in &body.blocks {
            for st in &b.stmts {
                let StmtKind::Assign(p, rv) = &st.kind else { continue };
                let l = p.local as usize;
                match rv {
                    Rvalue::Use(o) if wide(o, &w, &wt) && !w[l] => {
                        w[l] = true;
                        changed = true;
                    }
                    Rvalue::CheckedBinOp(BinOp::Add, a, c) if (wide(a, &w, &wt) || wide(c, &w, &wt)) && !wt[l] => {
                        wt[l] = true;
                        changed = true;
                    }
                    _ => {}
                }
            }
        }
        if !changed {
            break;
        }
    }
    let mentions = |o: &Operand, w: &[bool], wt: &[bool]| match plain(o) {
        Some(p) => w[p.local as usize] || wt[p.local as usize],
        None => false,
    };
    // 広い値の使い方を確かめる
    let mut adds = 0;
    for b in &body.blocks {
        for st in &b.stmts {
            let StmtKind::Assign(p, rv) = &st.kind else { continue };
            let l = p.local as usize;
            if w[l] && wt[l] {
                return None;
            }
            if w[l] {
                // 広い値の変数には、広い値か、戻り値の型の値だけを入れる
                let Rvalue::Use(o) = rv else { return None };
                if !wide(o, &w, &wt) && (mentions(o, &w, &wt) || !same_ty(o, ret_t, tys)) {
                    return None;
                }
            } else if wt[l] {
                let Rvalue::CheckedBinOp(BinOp::Add, a, c) = rv else { return None };
                for o in [a, c] {
                    if !wide(o, &w, &wt) && (mentions(o, &w, &wt) || !same_ty(o, ret_t, tys)) {
                        return None;
                    }
                }
                adds += 1;
            } else {
                let ops: Vec<&Operand> = match rv {
                    Rvalue::Use(a) | Rvalue::UnOp(_, a) | Rvalue::Cast(_, a, _) => vec![a],
                    Rvalue::BinOp(_, a, c) | Rvalue::CheckedBinOp(_, a, c) => vec![a, c],
                    _ => vec![],
                };
                if ops.iter().any(|o| mentions(o, &w, &wt)) {
                    return None;
                }
            }
        }
        match &b.term().kind {
            TermKind::SwitchInt { discr, .. } => {
                if mentions(discr, &w, &wt) {
                    return None;
                }
            }
            TermKind::Call { args, .. } => {
                if args.iter().any(|o| mentions(o, &w, &wt)) {
                    return None;
                }
            }
            TermKind::Assert { cond, msg, .. } => {
                if mentions(cond, &w, &wt) {
                    // 広い足し算の溢れの印だけを見る検査（速い版では消す）
                    let p = plain(cond).unwrap();
                    let is_flag = wt[p.local as usize] && p.proj.len() == 1 && matches!(p.proj[0], Proj::Field(1, _));
                    if !is_flag || !matches!(msg, AssertMsg::Overflow(BinOp::Add)) {
                        return None;
                    }
                }
            }
            _ => {}
        }
    }
    if adds == 0 {
        return None;
    }
    // 速い版を作る。引数を足す：acc（累積の和）と、flag_arg なら flag（溢れたことを書く場所）。
    // flag_arg でなければ flag はただの局所変数で、コード生成がスレッドごとの印の場所を入れる（FastSum::flag）。
    // 足し算は溢れても止めず、溢れたら *flag = true にして続ける
    let mut fb = body.clone();
    let acc = (body.arg_count + 1) as Local;
    let added: Local = if flag_arg { 2 } else { 1 };
    let flag = if flag_arg { acc + 1 } else { (body.locals.len() + 1) as Local };
    let sh = |l: Local| if l >= acc { l + added } else { l };
    renumber(&mut fb, &sh);
    let boolt = Ty::bool();
    let flagt = Ty::new(TyKind::Ptr(Mutbl::Mut, boolt.clone()));
    let span = body.span;
    let decl = |t: &Ty| LocalDecl { ty: t.clone(), mutable: true, name: None, span, is_user: false };
    fb.locals.insert(acc as usize, decl(ret_t));
    if flag_arg {
        fb.locals.insert(flag as usize, decl(&flagt));
        fb.arg_count += 2;
    } else {
        fb.locals.push(decl(&flagt));
        fb.arg_count += 1;
    }
    let wt_sh: HashSet<Local> = (0..n).filter(|l| wt[*l]).map(|l| sh(l as Local)).collect();
    let copy = |l: Local| Operand::Copy(Place::local(l));
    let is_flag = |o: &Operand| plain(o).filter(|p| wt_sh.contains(&p.local)).map(|p| p.local);
    // 局所変数の使われ方（末尾の呼出しの結果と、それを足した一時変数は、その 1 か所でしか使わないこと）
    let nl = fb.locals.len();
    let mut uses = vec![0u32; nl];
    let mut defs = vec![0u32; nl];
    for b in &fb.blocks {
        for st in &b.stmts {
            if let StmtKind::Assign(p, rv) = &st.kind {
                defs[p.local as usize] += 1;
                let ops: Vec<&Operand> = match rv {
                    Rvalue::Use(a) | Rvalue::UnOp(_, a) | Rvalue::Cast(_, a, _) => vec![a],
                    Rvalue::BinOp(_, a, c) | Rvalue::CheckedBinOp(_, a, c) => vec![a, c],
                    _ => vec![],
                };
                for o in ops {
                    if let Some(p) = plain(o) {
                        uses[p.local as usize] += 1;
                    }
                }
            }
        }
        match &b.term().kind {
            TermKind::SwitchInt { discr: o, .. } => {
                if let Some(p) = plain(o) {
                    uses[p.local as usize] += 1;
                }
            }
            TermKind::Call { args, dest, .. } => {
                defs[dest.local as usize] += 1;
                for o in args {
                    if let Some(p) = plain(o) {
                        uses[p.local as usize] += 1;
                    }
                }
            }
            _ => {}
        }
    }
    // 末尾の呼出し：呼んだ後が「t = d + x（または x + d）; 溢れの検査; _0 = t.0; 戻る」だけのもの
    // （StorageLive/Dead・Goto・広い足し算の検査は飛ばす）
    let is_plain = |o: &Operand, l: Local| matches!(plain(o), Some(p) if p.local == l && p.proj.is_empty());
    let mut tails: Vec<(usize, Operand)> = vec![];
    for (bi, b) in fb.blocks.iter().enumerate() {
        let TermKind::Call { dest, target: Some(mut cur), .. } = &b.term().kind else { continue };
        let d = dest.local;
        if d == RETURN_PLACE || uses[d as usize] != 1 || defs[d as usize] != 1 {
            continue;
        }
        let mut seq: Vec<(Local, &Rvalue)> = vec![];
        let mut steps = 0;
        let ok = loop {
            steps += 1;
            if steps > 16 || cur as usize >= fb.blocks.len() {
                break false;
            }
            let blk = &fb.blocks[cur as usize];
            for st in &blk.stmts {
                if let StmtKind::Assign(p, rv) = &st.kind {
                    seq.push((p.local, rv));
                }
            }
            match &blk.term().kind {
                TermKind::Return => break true,
                TermKind::Goto(nx) => cur = *nx,
                TermKind::Assert { cond, target, .. } if is_flag(cond).is_some() => cur = *target,
                _ => break false,
            }
        };
        if !ok || seq.len() != 2 || seq[1].0 != RETURN_PLACE {
            continue;
        }
        let t = seq[0].0;
        if !wt_sh.contains(&t) || defs[t as usize] != 1 {
            continue;
        }
        let Rvalue::CheckedBinOp(BinOp::Add, a, c) = seq[0].1 else { continue };
        let Rvalue::Use(Operand::Copy(r) | Operand::Move(r)) = seq[1].1 else { continue };
        if r.local != t || r.proj.len() != 1 || !matches!(r.proj[0], Proj::Field(0, _)) {
            continue;
        }
        let x = if is_plain(a, d) { c.clone() } else if is_plain(c, d) { a.clone() } else { continue };
        if plain(&x).map(|p| p.local == d || p.local == t).unwrap_or(false) {
            continue;
        }
        tails.push((bi, x));
    }
    if tails.is_empty() {
        return None;
    }
    let term = |k: TermKind| Some(Terminator { kind: k, span });
    let blk = |stmts: Vec<Statement>, k: TermKind| BlockData { stmts, term: term(k), is_unsafe: false };
    let set_true = Statement { kind: StmtKind::Assign(Place::local(flag).deref(), Rvalue::Use(Operand::bool(true))), span };
    let tup = Ty::new(TyKind::Tuple(vec![ret_t.clone(), boolt.clone()]));
    let zero = Operand::int(0, ret_t.clone());
    let ret_acc = fb.blocks.len() as BB;
    let ret_raw = ret_acc + 1;
    let bail = ret_acc + 2;
    let mut extra: Vec<BlockData> = vec![];
    let mut new_block = |extra: &mut Vec<BlockData>, b: BlockData| -> BB {
        extra.push(b);
        ret_acc + 3 + extra.len() as BB - 1
    };
    let tail_blocks: HashSet<usize> = tails.iter().map(|x| x.0).collect();
    for bi in 0..fb.blocks.len() {
        let b = &mut fb.blocks[bi];
        let Some(t) = b.term.as_mut() else { continue };
        match &mut t.kind {
            // 広い足し算の検査：溢れたら *flag = true にして続ける。ほかの検査はやり直しの印へ
            TermKind::Assert { cond, expected, target, .. } => {
                let target = *target;
                t.kind = match is_flag(cond) {
                    Some(_) => {
                        let set = new_block(&mut extra, blk(vec![set_true.clone()], TermKind::Goto(target)));
                        TermKind::SwitchInt { discr: cond.clone(), targets: vec![(0, target)], otherwise: set }
                    }
                    None => TermKind::SwitchInt { discr: cond.clone(), targets: vec![(*expected as u128, target)], otherwise: bail },
                };
            }
            TermKind::Return => t.kind = TermKind::Goto(ret_acc),
            TermKind::Call { args, dest, target, .. } => {
                if tail_blocks.contains(&bi) {
                    // acc2 = acc + x（溢れたら *flag = true）。続きで、acc2 を渡して呼んだ結果をそのまま返す
                    let x = tails.iter().find(|y| y.0 == bi).unwrap().1.clone();
                    let a2 = fb.locals.len() as Local;
                    fb.locals.push(decl(&tup));
                    let mut args2 = args.clone();
                    args2.push(Operand::Copy(Place::local(a2).field(0, ret_t.clone())));
                    if flag_arg {
                        args2.push(copy(flag));
                    }
                    let call = Terminator { kind: TermKind::Call { func: match &t.kind { TermKind::Call { func, .. } => func.clone(), _ => unreachable!() }, args: args2, dest: Place::local(RETURN_PLACE), target: Some(ret_raw) }, span: t.span };
                    let cont = new_block(&mut extra, BlockData { stmts: vec![], term: Some(call), is_unsafe: false });
                    let set = new_block(&mut extra, blk(vec![set_true.clone()], TermKind::Goto(cont)));
                    b.stmts.push(Statement { kind: StmtKind::Assign(Place::local(a2), Rvalue::CheckedBinOp(BinOp::Add, copy(acc), x)), span });
                    b.term = term(TermKind::SwitchInt { discr: Operand::Copy(Place::local(a2).field(1, boolt.clone())), targets: vec![(0, cont)], otherwise: set });
                } else {
                    args.push(zero.clone());
                    if flag_arg {
                        args.push(copy(flag));
                    }
                    let _ = (dest, target);
                }
            }
            _ => {}
        }
    }
    let r = fb.locals.len() as Local;
    fb.locals.push(decl(&tup));
    // ret_acc：_0 = acc + _0（溢れたら *flag = true）
    fb.blocks.push(blk(
        vec![
            Statement { kind: StmtKind::Assign(Place::local(r), Rvalue::CheckedBinOp(BinOp::Add, copy(acc), copy(RETURN_PLACE))), span },
            Statement { kind: StmtKind::Assign(Place::local(RETURN_PLACE), Rvalue::Use(Operand::Copy(Place::local(r).field(0, ret_t.clone())))), span },
        ],
        TermKind::SwitchInt { discr: Operand::Copy(Place::local(r).field(1, boolt.clone())), targets: vec![(0, ret_raw)], otherwise: bail },
    ));
    fb.blocks.push(blk(vec![], TermKind::Return));
    // やり直しの印
    fb.blocks.push(blk(vec![set_true], TermKind::Return));
    let mut cold: HashSet<BB> = (0..extra.len() as BB).map(|i| ret_acc + 3 + i).filter(|b| !extra[(*b - ret_acc - 3) as usize].stmts.is_empty()).collect();
    cold.insert(bail);
    fb.blocks.extend(extra);
    Some(FastSum { body: fb, cold, flag: if flag_arg { None } else { Some(flag) } })
}

/// 再帰の和の速い版の本体（引数は元の引数・acc・（flag_arg なら）flag）と、めったに通らないブロック（*flag = true にする所）。
/// flag は、flag が引数でないときの局所変数（コード生成が入口でスレッドごとの印の場所を入れる）
pub struct FastSum {
    pub body: Body,
    pub cold: std::collections::HashSet<BB>,
    pub flag: Option<Local>,
}

fn renumber_place(p: &Place, f: &dyn Fn(Local) -> Local) -> Place {
    Place { local: f(p.local), proj: p.proj.clone() }
}

fn renumber_operand(o: &Operand, f: &dyn Fn(Local) -> Local) -> Operand {
    match o {
        Operand::Copy(p) => Operand::Copy(renumber_place(p, f)),
        Operand::Move(p) => Operand::Move(renumber_place(p, f)),
        c => c.clone(),
    }
}

/// 局所変数の番号を付け替える（fast_sum_body が扱う形の本体だけ：射影は Field だけ）
fn renumber(b: &mut Body, f: &dyn Fn(Local) -> Local) {
    for blk in b.blocks.iter_mut() {
        for st in blk.stmts.iter_mut() {
            match &mut st.kind {
                StmtKind::Assign(p, rv) => {
                    *p = renumber_place(p, f);
                    match rv {
                        Rvalue::Use(a) | Rvalue::UnOp(_, a) | Rvalue::Cast(_, a, _) => *a = renumber_operand(a, f),
                        Rvalue::BinOp(_, a, c) | Rvalue::CheckedBinOp(_, a, c) => {
                            *a = renumber_operand(a, f);
                            *c = renumber_operand(c, f);
                        }
                        _ => {}
                    }
                }
                StmtKind::StorageLive(l) | StmtKind::StorageDead(l) => *l = f(*l),
                StmtKind::Nop => {}
            }
        }
        if let Some(t) = blk.term.as_mut() {
            match &mut t.kind {
                TermKind::SwitchInt { discr, .. } => *discr = renumber_operand(discr, f),
                TermKind::Assert { cond, .. } => *cond = renumber_operand(cond, f),
                TermKind::Call { func, args, dest, .. } => {
                    *func = renumber_operand(func, f);
                    for a in args.iter_mut() {
                        *a = renumber_operand(a, f);
                    }
                    *dest = renumber_place(dest, f);
                }
                _ => {}
            }
        }
    }
}

/// o の型が t か（局所変数は tys、定数は自分の型）
fn same_ty(o: &Operand, t: &Ty, tys: &[Ty]) -> bool {
    match o {
        Operand::Copy(p) | Operand::Move(p) => p.proj.is_empty() && &tys[p.local as usize] == t,
        Operand::Const(c) => &c.ty == t,
    }
}
