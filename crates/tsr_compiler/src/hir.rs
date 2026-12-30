//! HIR：名前解決済み・脱糖済みの関数本体（詳細設計書 4.2〜4.3）

use crate::ctx::Res;
use crate::ty::{DefId, Mutbl, Ty};
use tsr_diag::Span;
use tsr_syntax::ast::{BinOp, Ident, Lit, UnOp};

pub type ExprId = u32;
pub type PatId = u32;
pub type LocalId = u32;

#[derive(Clone, Debug)]
pub struct LocalDecl {
    pub name: String,
    pub mutable: bool,
    /// `ref x`（Some(Not)）・`ref mut x`（Some(Mut)）：値を移さず、照合した場所を借用して束縛する（§6.5）
    pub by_ref: Option<Mutbl>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub owner: DefId,
    pub exprs: Vec<Expr>,
    pub pats: Vec<Pat>,
    pub locals: Vec<LocalDecl>,
    pub params: Vec<PatId>,
    pub value: ExprId,
    /// クロージャ本体の式（定義元関数の中にある）
    pub closures: Vec<ExprId>,
    /// if let・while let・let … else の脱糖で補った `_` の腕：(補ったパターン, 利用者のパターンの位置)。
    /// この腕に到達しえない（利用者のパターンが反駁不能）ときは W0004 を出す
    pub desugared_wild: Vec<(PatId, Span)>,
    /// `matches(e, P)` を下ろした match の後ろの `_` の腕（P が反駁不能なら W0004）
    pub matches_wild: Vec<PatId>,
    /// let … else の else ブロック（発散しなければならない、E2058）
    pub let_else: Vec<ExprId>,
    /// else のない if let から作った match（then の値は () でなければならない）
    pub if_let_no_else: Vec<ExprId>,
    /// 単位構造体の型に続く呼出し `A.m(…)` の呼出し先（TypeRelative）→ 値 `A` の式（呼出し先の木には含まれない）。
    /// `m` が self を取り、引数が self の分だけ少なければ、型検査はこれを受け手とするメソッド呼出しとして扱う（§5.7）
    pub unit_recvs: std::collections::HashMap<ExprId, ExprId>,
}

impl Body {
    pub fn expr(&self, e: ExprId) -> &Expr {
        &self.exprs[e as usize]
    }
    pub fn pat(&self, p: PatId) -> &Pat {
        &self.pats[p as usize]
    }
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum GenericArgHir {
    Ty(Ty),
    /// 値と、書かれたリテラルの種類（"{integer}"・"bool"・"char"。定数の名前などは None）
    Const(u64, Option<&'static str>),
    /// 値の決まっていない値引数：囲む定義の値引数 `N`、それを使う長さの式 `N * 2`（§8.1）
    ConstExpr(crate::ty::Const),
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Let { pat: PatId, ty: Option<Ty>, init: Option<ExprId>, span: Span },
    Expr { expr: ExprId, semi: bool },
}

#[derive(Clone, Debug)]
pub struct Arm {
    pub pat: PatId,
    pub guard: Option<ExprId>,
    pub body: ExprId,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopSource {
    Loop,
    While,
    For,
    /// ラベル付きブロック `'a: { … }`（§5.6.1）
    Block,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Lit(Lit),
    /// 関数・impl の値引数（`comptime N: usize`）の参照：引数の番号と宣言された型
    ConstParam(u32, Ty),
    Local(LocalId),
    /// 定義への参照（関数・定数・コンストラクタ）。generic_args は明示された引数
    Path { res: Res, generic_args: Option<Vec<GenericArgHir>> },
    /// 型に対する関連関数：Vec[i32].new、T.default
    TypeRelative { ty: Ty, name: Ident, generic_args: Option<Vec<GenericArgHir>> },
    Call(ExprId, Vec<ExprId>),
    MethodCall { recv: ExprId, name: Ident, generic_args: Option<Vec<GenericArgHir>>, args: Vec<ExprId> },
    Field(ExprId, Ident),
    TupleField(ExprId, u32),
    Index(ExprId, ExprId),
    Unary(UnOp, ExprId),
    AddrOf(bool, ExprId),
    Binary(BinOp, ExprId, ExprId),
    Cast(ExprId, Ty),
    Assign(ExprId, ExprId),
    AssignOp(BinOp, ExprId, ExprId),
    If(ExprId, ExprId, Option<ExprId>),
    /// let チェーンの項 `let p = e`（if の条件の `&&` の項としてだけ現れる。型は bool）
    Let(PatId, ExprId),
    Match(ExprId, Vec<Arm>),
    Loop(ExprId, LoopSource),
    /// for p in iter { body }：反復子の取得は型検査で決める
    For { pat: PatId, iter: ExprId, body: ExprId },
    /// 第2要素は対象のループ：内側から数えて何個外側か（0 が最も内側）
    Break(Option<ExprId>, u32),
    Continue(u32),
    Return(Option<ExprId>),
    Block { stmts: Vec<Stmt>, tail: Option<ExprId>, unsafe_: bool },
    StructLit { res: Res, ty: Option<Ty>, fields: Vec<(Ident, ExprId)>, base: Option<ExprId> },
    Tuple(Vec<ExprId>),
    Array(Vec<ExprId>),
    Repeat(ExprId, crate::ty::Const),
    Try(ExprId),
    Closure { params: Vec<(PatId, Option<Ty>)>, ret: Option<Ty>, body: ExprId, first_local: LocalId, is_move: bool },
    /// comptime ブロック。第2要素はブロック内で最初に宣言される局所変数の番号
    Comptime(ExprId, LocalId),
    /// 書式化の組込み（print/println/format/eprintln/panic/assert）
    Builtin { kind: Builtin, args: Vec<ExprId> },
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Print,
    Println,
    Eprint,
    Eprintln,
    Format,
    /// write(dst, "…", 引数…)：dst（&mut W）に書式化して書き込む。W: std.fmt.Write なら std.fmt.Result、
    /// そうでなく W: std.io.Write なら Result[(), std.io.Error] を返す（§13.3.1）
    Write,
    /// writeln(dst, "…", 引数…)：write の後に改行を書く。書式文字列は省ける（§13.3.1）
    Writeln,
    Panic,
    Assert,
    AssertEq,
    AssertNe,
    Unreachable,
    Todo,
    SizeOf,
    TypeName,
    /// インラインアセンブリ asm("命令", "制約", 引数…) -> u64
    Asm,
}

impl Builtin {
    pub fn from_name(s: &str) -> Option<Builtin> {
        Some(match s {
            "print" => Builtin::Print,
            "println" => Builtin::Println,
            "eprint" => Builtin::Eprint,
            "eprintln" => Builtin::Eprintln,
            "format" => Builtin::Format,
            "write" => Builtin::Write,
            "writeln" => Builtin::Writeln,
            "panic" => Builtin::Panic,
            "assert" => Builtin::Assert,
            "assert_eq" => Builtin::AssertEq,
            "assert_ne" => Builtin::AssertNe,
            "unreachable" => Builtin::Unreachable,
            "todo" => Builtin::Todo,
            "asm" => Builtin::Asm,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Pat {
    pub kind: PatKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum PatKind {
    Wild,
    Binding { local: LocalId, sub: Option<PatId> },
    Lit(Lit, bool /* negative */),
    /// 範囲のパターン。None は省いた端（型の最小値・最大値まで）
    Range { lo: Option<(Lit, bool)>, hi: Option<(Lit, bool)>, inclusive: bool },
    Tuple(Vec<PatId>, Option<usize> /* .. の位置 */),
    /// 構造体・バリアント：(フィールド番号ではなく名前, パターン)
    Struct { res: Res, fields: Vec<(Ident, PatId)>, rest: bool },
    TupleStruct { res: Res, elems: Vec<PatId>, rest: Option<usize> },
    /// 単位バリアント・単位構造体・定数
    Path(Res),
    Ref(bool, PatId),
    Or(Vec<PatId>),
    /// 配列・スライスのパターン。rest は `..` がなければ None、`..` なら Some(None)、
    /// `name @ ..` なら Some(Some(残りを束縛する Binding パターン))
    Slice { prefix: Vec<PatId>, rest: Option<Option<PatId>>, suffix: Vec<PatId> },
    Error,
}

pub fn def_of(res: &Res) -> Option<DefId> {
    match res {
        Res::Def(d) => Some(*d),
        _ => None,
    }
}
