//! 抽象構文木。脱糖前の、利用者が書いたとおりの構造を表す。

use std::rc::Rc;
use tsr_diag::Span;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Attr {
    pub name: Ident,
    pub args: Vec<AttrArg>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum AttrArg {
    Ident(Ident),
    Str(String, Span),
    Int(u128, Span),
    /// `key = 値`（マニフェスト属性 `@app(name = "…")` など）
    KeyValue(Ident, Box<AttrArg>),
    /// `名前(引数, …)`（`@permission(user_files(read_write))` など）
    Nested(Ident, Vec<AttrArg>),
}

impl AttrArg {
    pub fn span(&self) -> Span {
        match self {
            AttrArg::Ident(i) => i.span,
            AttrArg::Str(_, s) | AttrArg::Int(_, s) => *s,
            AttrArg::KeyValue(k, v) => k.span.to(v.span()),
            AttrArg::Nested(n, a) => a.last().map(|x| n.span.to(x.span())).unwrap_or(n.span),
        }
    }
}

#[derive(Clone, Debug)]
pub struct File {
    pub file: u32,
    pub attrs: Vec<Attr>,
    pub items: Vec<Item>,
    /// ライフタイム以外の境界を2つ以上持つ `dyn A + B` の境界（名前解決の後、合成トレイトを作るのに使う。§8.10）
    pub dyns: Vec<Vec<Path>>,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub attrs: Vec<Attr>,
    pub is_pub: bool,
    /// `pub(package)`：同じパッケージの中だけに公開する（is_pub も true。§3.8）
    pub pkg_only: bool,
    pub kind: ItemKind,
    pub span: Span,
    /// 直前のドキュメントコメント（/// 行）
    pub doc: String,
}

impl Item {
    pub fn has_attr(&self, n: &str) -> bool {
        self.attrs.iter().any(|a| a.name.name == n)
    }
    pub fn attr(&self, n: &str) -> Option<&Attr> {
        self.attrs.iter().find(|a| a.name.name == n)
    }
}

#[derive(Clone, Debug)]
pub enum ItemKind {
    Fn(Rc<FnDecl>),
    Struct(Rc<StructDef>),
    Enum(Rc<EnumDef>),
    Trait(Rc<TraitDef>),
    Impl(Rc<ImplDef>),
    TypeAlias(Rc<TypeAlias>),
    Const(Rc<ConstDef>),
    Static(Rc<ConstDef>),
    Use(Rc<UseDecl>),
    Extern(Rc<ExternBlock>),
}

#[derive(Clone, Debug)]
pub struct Generics {
    pub params: Vec<GenericParam>,
    /// where 節の述語
    pub where_preds: Vec<WherePred>,
    /// ライフタイムどうしの境界 `'b: 'a + 'c`（引数の並びと where 節の両方から集める）
    pub lifetime_preds: Vec<LifetimePred>,
    pub span: Span,
}

/// ライフタイムどうしの境界 `'b: 'a + 'c`：'b は 'a・'c より長く生存する。名前は `'` を除いたもの
#[derive(Clone, Debug)]
pub struct LifetimePred {
    pub lifetime: Ident,
    pub bounds: Vec<Ident>,
    pub span: Span,
}

/// where 節の述語 `型: 境界 + 境界`（型は型引数に限らない：`I.Item: Debug`、`Vec[T]: Clone`）
#[derive(Clone, Debug)]
pub struct WherePred {
    pub ty: Type,
    pub bounds: Vec<Path>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum GenericParamKind {
    Lifetime,
    /// default は既定の型（`Rhs = Self`。§8.1）
    Type { bounds: Vec<Path>, default: Option<Type> },
    Const { ty: Type },
}

#[derive(Clone, Debug)]
pub struct GenericParam {
    pub name: Ident,
    pub kind: GenericParamKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelfKind {
    Value { mutable: bool },
    Ref,
    RefMut,
    /// `self: Box[Self]`（§3.2.1）
    Box { mutable: bool },
}

#[derive(Clone, Debug)]
pub struct SelfParam {
    pub kind: SelfKind,
    pub lifetime: Option<Ident>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub pat: Pat,
    pub ty: Type,
}

#[derive(Clone, Debug)]
pub struct FnDecl {
    pub name: Ident,
    pub generics: Generics,
    pub self_param: Option<SelfParam>,
    pub params: Vec<Param>,
    pub ret: Option<Type>,
    pub body: Option<Block>,
    pub is_unsafe: bool,
    pub is_async: bool,
    /// extern "C" fn 定義（Cから呼べる関数）
    pub abi: Option<String>,
    pub variadic: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct FieldDef {
    pub is_pub: bool,
    /// `pub(package)`（§3.8）
    pub pkg_only: bool,
    pub name: Ident,
    pub ty: Type,
}

#[derive(Clone, Debug)]
pub enum VariantData {
    Unit,
    Tuple(Vec<FieldDef>),
    Named(Vec<FieldDef>),
}

#[derive(Clone, Debug)]
pub struct StructDef {
    pub name: Ident,
    pub generics: Generics,
    pub data: VariantData,
    /// `union`（共用体。§3.4a）：すべてのフィールドが同じ場所を共有する
    pub is_union: bool,
}

#[derive(Clone, Debug)]
pub struct Variant {
    pub name: Ident,
    pub data: VariantData,
    pub span: Span,
    /// 判別値の明示 `A = 式`（§3.4.1）
    pub discr: Option<Expr>,
    /// バリアントの属性（`@default`。§8.8）
    pub attrs: Vec<Attr>,
}

/// 判別値の式（整数リテラル・単項 `-`・`!`・算術とビット演算・括弧）を評価する（§3.4.1）。
/// 評価できない部分式があればその位置を返す。値は i64 の範囲で計算し、はみ出せばその位置を返す
pub fn eval_discr_expr(e: &Expr) -> Result<i64, Span> {
    match &e.kind {
        ExprKind::Lit(Lit::Int(v, _)) => i64::try_from(*v).map_err(|_| e.span),
        ExprKind::Unary(UnOp::Neg, x) => eval_discr_expr(x)?.checked_neg().ok_or(e.span),
        ExprKind::Unary(UnOp::Not, x) => Ok(!eval_discr_expr(x)?),
        ExprKind::Binary(op, a, b) => {
            let (x, y) = (eval_discr_expr(a)?, eval_discr_expr(b)?);
            let r = match op {
                BinOp::Add => x.checked_add(y),
                BinOp::Sub => x.checked_sub(y),
                BinOp::Mul => x.checked_mul(y),
                BinOp::Div => x.checked_div(y),
                BinOp::Rem => x.checked_rem(y),
                BinOp::BitAnd => Some(x & y),
                BinOp::BitOr => Some(x | y),
                BinOp::BitXor => Some(x ^ y),
                BinOp::Shl => u32::try_from(y).ok().and_then(|s| x.checked_shl(s)),
                BinOp::Shr => u32::try_from(y).ok().and_then(|s| x.checked_shr(s)),
                _ => None,
            };
            r.ok_or(e.span)
        }
        _ => Err(e.span),
    }
}

/// 列挙型のバリアントの判別値。明示がなければ前のバリアントの値 + 1（最初は 0）。
/// 誤り（評価できない式、i64 のあふれ）があれば、そのバリアントの位置と式の位置
pub fn enum_discriminants(vs: &[Variant]) -> Result<Vec<i64>, (usize, Span)> {
    let mut out = Vec::with_capacity(vs.len());
    let mut next: Option<i64> = Some(0);
    for (i, v) in vs.iter().enumerate() {
        let d = match &v.discr {
            Some(e) => eval_discr_expr(e).map_err(|sp| (i, sp))?,
            None => next.ok_or((i, v.name.span))?,
        };
        out.push(d);
        next = d.checked_add(1);
    }
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct EnumDef {
    pub name: Ident,
    pub generics: Generics,
    pub variants: Vec<Variant>,
}

#[derive(Clone, Debug)]
pub struct TraitDef {
    pub name: Ident,
    pub generics: Generics,
    pub supertraits: Vec<Path>,
    pub items: Vec<Item>,
    /// `unsafe trait`
    pub is_unsafe: bool,
}

#[derive(Clone, Debug)]
pub struct ImplDef {
    pub generics: Generics,
    pub trait_: Option<Path>,
    pub self_ty: Type,
    pub items: Vec<Item>,
    /// `unsafe impl`
    pub is_unsafe: bool,
}

#[derive(Clone, Debug)]
pub struct TypeAlias {
    pub name: Ident,
    pub generics: Generics,
    pub bounds: Vec<Path>,
    pub ty: Option<Type>,
}

#[derive(Clone, Debug)]
pub struct ConstDef {
    pub name: Ident,
    pub ty: Option<Type>,
    pub value: Expr,
    /// `static`（`static mut` なら Some(true)）。`const` なら None
    pub static_mut: Option<bool>,
    /// 値を書いたか（トレイトの関連定数の宣言 `const N: usize` は値を省ける。省いたとき value は `()`。§8.4.1）
    pub has_value: bool,
}

#[derive(Clone, Debug)]
pub enum UseTree {
    /// use a.b.c [as d]
    Simple { path: Vec<Ident>, rename: Option<Ident> },
    /// use a.b.{c, d}
    Group { prefix: Vec<Ident>, names: Vec<(Ident, Option<Ident>)> },
    /// use a.b.*
    Glob { prefix: Vec<Ident> },
}

#[derive(Clone, Debug)]
pub struct UseDecl {
    pub tree: UseTree,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ExternBlock {
    pub abi: String,
    pub items: Vec<Item>,
}

// ---------------- types ----------------

#[derive(Clone, Debug)]
pub enum GenericArg {
    Type(Type),
    Lifetime(Ident),
    Const(Expr),
    /// 関連型の束縛 `Item = T`（境界の中でのみ使える：`I: Iterator[Item = T]`）
    Binding(Ident, Type),
}

#[derive(Clone, Debug)]
pub struct PathSegment {
    pub ident: Ident,
    pub args: Option<Vec<GenericArg>>,
}

#[derive(Clone, Debug)]
pub struct Path {
    pub segments: Vec<PathSegment>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Type {
    pub kind: TypeKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum TypeKind {
    Path(Path),
    Ref { lifetime: Option<Ident>, mutable: bool, inner: Box<Type> },
    Ptr { mutable: bool, inner: Box<Type> },
    Array { len: Box<Expr>, elem: Box<Type> },
    Slice(Box<Type>),
    Tuple(Vec<Type>),
    Fn { params: Vec<Type>, ret: Option<Box<Type>>, abi_c: bool },
    Never,
    Dyn(Vec<Path>),
    /// `impl Trait + …`：引数の位置では匿名の型引数、戻り値の位置では不透明な型（§8.13）
    Impl(Vec<Path>),
    Infer,
}

// ---------------- patterns ----------------

#[derive(Clone, Debug)]
pub struct Pat {
    pub kind: PatKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum PatKind {
    Wild,
    /// 識別子1語。束縛か、単位バリアント・定数の参照かは名前解決で決める
    /// by_ref：`ref x` は Some(false)、`ref mut x` は Some(true)（§6.5）
    Ident { name: Ident, mutable: bool, by_ref: Option<bool> },
    Lit(Box<Expr>),
    /// 範囲のパターン。片側を省ける（`1..`・`..=9`・`..9`）
    Range { lo: Option<Box<Expr>>, hi: Option<Box<Expr>>, inclusive: bool },
    Tuple(Vec<Pat>),
    Path(Path),
    TupleStruct { path: Path, elems: Vec<Pat>, rest: bool },
    Struct { path: Path, fields: Vec<(Ident, Pat)>, rest: bool },
    Ref { mutable: bool, inner: Box<Pat> },
    Or(Vec<Pat>),
    Rest,
    /// 配列・スライスのパターン `[a, b, rest @ ..]`（要素に `..` を1つまで含む）
    Slice(Vec<Pat>),
    /// 束縛して、さらにパターンで照合する `name @ pat`
    Bind { name: Ident, mutable: bool, by_ref: Option<bool>, sub: Box<Pat> },
}

// ---------------- expressions ----------------

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    /// 末尾の値（; で終わらない最後の式）
    pub tail: Option<Box<Expr>>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum Stmt {
    /// `let p = e else { … }` の else ブロックは els（発散しなければならない）
    Let { pat: Pat, ty: Option<Type>, init: Option<Expr>, els: Option<Block>, span: Span },
    Expr { expr: Expr, semi: bool },
    Assign { lhs: Expr, op: Option<BinOp>, rhs: Expr, span: Span },
    Item(Item),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

impl BinOp {
    pub fn is_comparison(self) -> bool {
        matches!(self, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
    }
    pub fn symbol(self) -> &'static str {
        use BinOp::*;
        match self {
            Add => "+",
            Sub => "-",
            Mul => "*",
            Div => "/",
            Rem => "%",
            BitAnd => "&",
            BitOr => "|",
            BitXor => "^",
            Shl => "<<",
            Shr => ">>",
            Eq => "==",
            Ne => "!=",
            Lt => "<",
            Le => "<=",
            Gt => ">",
            Ge => ">=",
            And => "&&",
            Or => "||",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    Deref,
}

#[derive(Clone, Debug)]
pub enum Lit {
    Int(u128, Option<String>),
    Float(f64, Option<String>),
    Bool(bool),
    Char(char),
    Byte(u8),
    Str(String),
    ByteStr(Vec<u8>),
}

/// a[b] の [ ] 内。型としても式としても読める場合は両方を保持する（3.3）
#[derive(Clone, Debug)]
pub struct IndexArg {
    pub as_type: Option<GenericArg>,
    pub as_expr: Option<Expr>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct MatchArm {
    pub pat: Pat,
    pub guard: Option<Expr>,
    pub body: Expr,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ClosureParam {
    pub pat: Pat,
    pub ty: Option<Type>,
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Lit(Lit),
    Name(Ident),
    SelfValue,
    SelfType,
    Field(Box<Expr>, Ident),
    TupleField(Box<Expr>, u32, Span),
    IndexOrGeneric(Box<Expr>, Vec<IndexArg>),
    Call(Box<Expr>, Vec<Expr>),
    MethodCall { recv: Box<Expr>, name: Ident, generics: Option<Vec<GenericArg>>, args: Vec<Expr> },
    Unary(UnOp, Box<Expr>),
    Ref { mutable: bool, inner: Box<Expr> },
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Cast(Box<Expr>, Type),
    If { cond: Box<Expr>, then: Block, els: Option<Box<Expr>> },
    /// `if let p = e { … } else …`
    IfLet { pat: Pat, scrut: Box<Expr>, then: Block, els: Option<Box<Expr>> },
    /// `while let p = e { … }`
    WhileLet { pat: Pat, scrut: Box<Expr>, body: Block },
    /// `let p = e`：if・while の条件の `&&` の項としてだけ書ける（let チェーン。§5）
    Let { pat: Pat, scrut: Box<Expr> },
    /// ラベル付きのループ `'a: loop { … }`（中身は Loop・While・WhileLet・For）
    Labeled(Ident, Box<Expr>),
    Match { scrut: Box<Expr>, arms: Vec<MatchArm> },
    /// 組込みの `matches(式, パターン if ガード)`（§5.x）。パターンに一致すれば true。
    /// `call` は同じ括弧を普通の引数として読んだもの（`matches` という名前の関数・変数があればそちらを呼ぶ）
    Matches { scrut: Box<Expr>, pat: Pat, guard: Option<Box<Expr>>, call: Option<Vec<Expr>> },
    Loop(Block),
    While { cond: Box<Expr>, body: Block },
    For { pat: Pat, iter: Box<Expr>, body: Block },
    Block(Block),
    Unsafe(Block),
    Comptime(Block),
    Break(Option<Ident>, Option<Box<Expr>>),
    Continue(Option<Ident>),
    Return(Option<Box<Expr>>),
    StructLit { path: Box<Expr>, fields: Vec<(Ident, Expr)>, base: Option<Box<Expr>> },
    Tuple(Vec<Expr>),
    Array(Vec<Expr>),
    ArrayRepeat(Box<Expr>, Box<Expr>),
    Try(Box<Expr>),
    Range { lo: Option<Box<Expr>>, hi: Option<Box<Expr>>, inclusive: bool },
    /// `move` を付けたクロージャは捕捉する変数をすべて値で取り込む
    Closure { params: Vec<ClosureParam>, ret: Option<Type>, body: Box<Expr>, is_move: bool },
    Await(Box<Expr>),
    /// match の腕などに書かれた代入（値は ()）
    Assign { lhs: Box<Expr>, op: Option<BinOp>, rhs: Box<Expr> },
    /// 型が書かれた位置（ジェネリクス引数の解釈で使う：Vec[i32].new()）
    TypeExpr(Type),
    Error,
}
