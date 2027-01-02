//! 型検査（詳細設計書 5章）。関数単位で独立に行い、シグネチャを境界とする。

pub mod exhaust;
pub mod infer;
pub mod traits;

use crate::ctx::*;
use crate::hir::{self, Builtin, ExprId, ExprKind, LocalId, PatId, PatKind, Stmt};
use crate::ty::*;
use infer::{InferTables, VarKind};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use traits::{ParamEnv, SelectResult};
use tsr_diag::{Diagnostic, Span};
use tsr_syntax::ast::{BinOp, Lit, UnOp};

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub enum Adjust {
    NeverToAny,
    /// 参照外し：None は組込み、Some は Deref トレイト（メソッド・代入・参照外し後の型）
    Deref(Option<(DefId, Substs, Ty)>),
    Borrow(Mutbl),
    /// &[N]T → &[]T
    Unsize,
    /// トレイトオブジェクトへの変換（&T → &dyn Tr、Box[T] → Box[dyn Tr]）。変換先の型
    DynUnsize(Ty),
    /// 関数定義から関数ポインタへ（変換先の型）
    ReifyFnPtr(Ty),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingMode {
    ByValue,
    ByRef(Mutbl),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct ForInfo {
    pub into_iter: Option<(DefId, Substs)>,
    pub next: (DefId, Substs),
    pub iter_ty: Ty,
    pub item_ty: Ty,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct TryInfo {
    pub is_option: bool,
    /// `std.ops.ControlFlow` の `?`（Continue の値を取り出し、Break をそのまま返す。§13.7 項目 8b）
    #[serde(default)]
    pub is_cf: bool,
    /// エラー型の変換（From.from）
    pub from: Option<(DefId, Substs)>,
    pub ok_ty: Ty,
    pub err_ty: Ty,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub enum FmtPiece {
    Lit(String),
    Arg(FmtHole),
}

/// 幅・精度：なし、定数、usize の引数（位置）
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub enum FmtCount {
    None,
    Lit(usize),
    Arg(usize),
}

/// 書式文字列の穴（§13.3）
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct FmtHole {
    /// 書式化する引数の位置
    pub index: usize,
    /// arg_fns の中の書式化関数の位置
    pub func: usize,
    /// 幅・精度・フラグを持たない（`{}`・`{:?}`）
    pub plain: bool,
    pub fill: char,
    /// std.fmt の FLAG_*（揃え・符号・# ・0・pretty）。幅・精度の有無と数値かどうかは MIR 構築で加える
    pub flags: u32,
    pub width: FmtCount,
    pub precision: FmtCount,
}

/// Formatter のフラグ（library/std/fmt.tsr と一致させる）
pub const FMT_PLUS: u32 = 1;
pub const FMT_ALT: u32 = 2;
pub const FMT_ZERO: u32 = 4;
pub const FMT_HAS_WIDTH: u32 = 8;
pub const FMT_HAS_PREC: u32 = 16;
/// 揃え（2 ビット、fmtspec::ALIGN_*）
pub const FMT_ALIGN_SHIFT: u32 = 5;
pub const FMT_NUMERIC: u32 = 128;
pub const FMT_PRETTY: u32 = 256;
pub const FMT_MINUS: u32 = 512;
pub const FMT_DEBUG_LOWER_HEX: u32 = 1024;
pub const FMT_DEBUG_UPPER_HEX: u32 = 2048;

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct FmtInfo {
    pub pieces: Vec<FmtPiece>,
    /// 書式化関数（assert_eq の Eq.eq・Debug.fmt と、各穴の Display.fmt・Debug.fmt など）
    pub arg_fns: Vec<(DefId, Substs)>,
    /// 第1引数（書式文字列）の位置
    pub first_arg: usize,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub enum OpKind {
    Builtin,
    /// 演算子トレイトのメソッド呼出し（Add.add など）。by_ref は引数を参照で渡すか
    Overloaded { method: DefId, substs: Substs, by_ref: bool, negate: bool },
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct IndexOverload {
    pub index: (DefId, Substs),
    pub index_mut: Option<(DefId, Substs)>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct ClosureInfo {
    pub inputs: Vec<Ty>,
    pub output: Ty,
    /// 捕捉した外側の変数（環境のフィールドの順）
    pub captures: Vec<Capture>,
    pub kind: ClosureKind,
    /// 関数ポインタが期待される位置の、捕捉のないクロージャ（関数ポインタとして作る）
    pub as_fn_ptr: bool,
}

/// 外側の変数の捕捉の仕方
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureMode {
    /// 共有参照 `&x` を環境に入れる
    ByRef,
    /// 可変参照 `&mut x` を環境に入れる
    ByMut,
    /// 値をムーブ（またはコピー）して環境に入れる
    ByValue,
    /// `x: &mut T` の先を再借用した `&mut *x` を環境に入れる（x 自体は可変でなくてよい）
    Reborrow,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Capture {
    pub local: LocalId,
    pub mode: CaptureMode,
    /// 環境のフィールドの型
    pub ty: Ty,
}

/// クロージャ・Fn 境界を持つ値の呼出しで、呼び出す値をどう渡すか
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallMode {
    /// `&f` を渡す（Fn）
    Ref,
    /// `&mut f` を渡す（FnMut）
    Mut,
    /// `f` をムーブして渡す（FnOnce）
    Value,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug)]
pub struct ClosureCall {
    /// 呼び出す値に至るまでに外す参照の数（`f: &F` なら 1）
    pub derefs: u32,
    pub mode: CallMode,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
pub struct TypeckResults {
    pub owner: Option<DefId>,
    pub expr_tys: Vec<Ty>,
    pub pat_tys: Vec<Ty>,
    pub local_tys: Vec<Ty>,
    pub adjustments: HashMap<ExprId, Vec<Adjust>>,
    /// Path・TypeRelative・MethodCall の呼出し先
    pub callees: HashMap<ExprId, (DefId, Substs)>,
    pub field_idx: HashMap<ExprId, usize>,
    /// 構造体リテラル：(ADT, バリアント番号, 各フィールドの番号)
    pub struct_lits: HashMap<ExprId, (DefId, usize, Vec<usize>)>,
    /// 構造体・バリアントのパターン：(ADT, バリアント番号, 各フィールドの番号)
    pub pat_adts: HashMap<PatId, (DefId, usize, Vec<usize>)>,
    /// マッチの省略記法で暗黙に外した参照
    pub pat_derefs: HashMap<PatId, Vec<Mutbl>>,
    pub binding_modes: HashMap<PatId, BindingMode>,
    pub for_info: HashMap<ExprId, ForInfo>,
    pub try_info: HashMap<ExprId, TryInfo>,
    pub fmt_info: HashMap<ExprId, FmtInfo>,
    pub op_kinds: HashMap<ExprId, OpKind>,
    pub index_overloads: HashMap<ExprId, IndexOverload>,
    pub deref_overloads: HashMap<ExprId, (DefId, Substs)>,
    /// 末尾の値を捨てるブロック（unit が期待される位置）
    pub discarded_tails: HashSet<ExprId>,
    pub closures: HashMap<ExprId, ClosureInfo>,
    /// クロージャ・Fn 境界を持つ値の呼出し
    pub closure_calls: HashMap<ExprId, ClosureCall>,
    /// std.thread.scope に直接渡したクロージャ（一度だけ呼ばれる。借用検査で特別に扱う、§7.12.9）
    pub scope_closures: HashSet<ExprId>,
    /// Scope.spawn に直接渡したクロージャ → 受け手（`s.spawn(…)` の s）の局所変数（§7.12.9）
    pub spawn_closures: HashMap<ExprId, LocalId>,
    /// 戻り値の位置の `impl Trait` の中身の型（番号順。関数の型引数で書いたもの。§8.13）
    pub opaque_hidden: Vec<Ty>,
    /// 単位構造体の値 `A` を受け手とするメソッド呼出しとして検査した `A.m(…)`（Call 式。受け手は Body.unit_recvs）
    pub unit_method_calls: HashSet<ExprId>,
    /// 型強制を明示する `e as T`（§5.9）。調整は e に付けてあり、MIR では e の値そのものになる
    pub coercion_casts: HashSet<ExprId>,
    pub tainted: bool,
}

impl TypeckResults {
    pub fn expr_ty(&self, e: ExprId) -> &Ty {
        &self.expr_tys[e as usize]
    }
    /// 調整（自動参照外し・借用など）を適用した後の型
    pub fn expr_ty_adjusted(&self, e: ExprId) -> Ty {
        let mut t = self.expr_tys[e as usize].clone();
        if let Some(adj) = self.adjustments.get(&e) {
            for a in adj {
                t = apply_adjust_ty(&t, a);
            }
        }
        t
    }
}

pub fn apply_adjust_ty(t: &Ty, a: &Adjust) -> Ty {
    match a {
        Adjust::NeverToAny => t.clone(),
        Adjust::Deref(None) => t.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error),
        Adjust::Deref(Some((_, _, target))) => target.clone(),
        Adjust::Borrow(m) => Ty::mk_ref(Region::Erased, *m, t.clone()),
        Adjust::Unsize => match t.kind() {
            TyKind::Ref(r, m, inner) => match inner.kind() {
                TyKind::Array(e, _) => Ty::mk_ref(*r, *m, Ty::new(TyKind::Slice(e.clone()))),
                _ => t.clone(),
            },
            _ => t.clone(),
        },
        Adjust::ReifyFnPtr(t2) | Adjust::DynUnsize(t2) => t2.clone(),
    }
}

#[derive(Clone)]
enum Expect {
    None,
    Has(Ty),
}

impl Expect {
    fn only_has_type(&self) -> Option<Ty> {
        match self {
            Expect::Has(t) => Some(t.clone()),
            Expect::None => None,
        }
    }
}

struct LoopCtx {
    break_ty: Option<Ty>,
    is_loop: bool,
    has_break: bool,
}

struct Obligation {
    tr: TraitRef,
    span: Span,
}

pub struct FnCtxt<'a> {
    pub tcx: &'a Tcx,
    body: &'a hir::Body,
    pub inf: InferTables,
    env: ParamEnv,
    owner: DefId,
    res: TypeckResults,
    ret_ty: Ty,
    loops: Vec<LoopCtx>,
    pending: Vec<Obligation>,
    pending_proj: Vec<(Ty, Ty, Span)>,
    /// メソッドの探索で、同じ段・同じ self の形で当たった別のトレイトのメソッド（選んだもの, 他方）。§5.7.2
    method_ambig: Option<(DefId, DefId)>,
    /// 探しているメソッド呼出しの引数の数（self を除く）。引数の数が合わない候補は後の段の候補に譲る（条項 5.7 の 6）
    method_arity: Option<usize>,
    /// 検査中の式の位置（後で解く関連型の食い違いを報告する位置）
    cur_span: Span,
    /// 関連型の束縛の義務：(トレイト, トレイト参照の引数, 関連型, 束縛した型, 位置)
    pending_eq: Vec<(DefId, Substs, DefId, Ty, Span)>,
    casts: Vec<(ExprId, Ty, Ty)>,
    int_lits: Vec<(ExprId, u128, bool)>,
    matches: Vec<(ExprId, bool)>,
    repeats: Vec<(ExprId, Ty, u64)>,
    in_unsafe: u32,
    /// 代入の左辺に直接書いた共用体のフィールド（`u.f = v`）。書込みだけなので unsafe でなくてよい（§3.4a）
    union_writes: HashSet<ExprId>,
    comptime_floor: Option<LocalId>,
    diverges: bool,
    reported_unknown: HashSet<Span>,
    /// 長さの式を含む期待型と、それを宣言した型注釈の位置（呼び出す関数の引数・この関数の戻り値）。
    /// 不一致の診断で、利用者が書いた形の宣言を指すのに使う
    len_origins: Vec<(Ty, Span)>,
    /// 後回しにした長さの等式（報告位置）→ 期待型を宣言した位置
    deferred_origins: HashMap<Span, Span>,
    closure_rets: Vec<Ty>,
    closure_floor: Option<LocalId>,
}

pub fn typeck_all(tcx: &mut Tcx, mut cache: Option<&mut crate::frontcache::FrontCache>) {
    // 型注釈のない const を先に検査して型を確定する
    let mut consts: Vec<DefId> = tcx.hir.keys().copied().filter(|d| matches!(tcx.def(*d).kind, DefKind::Const | DefKind::Static)).collect();
    consts.sort();
    for d in consts {
        let r = typeck_body(tcx, d);
        if !tcx.const_tys.contains_key(&d) {
            let b = &tcx.hir[&d];
            let t = r.expr_ty(b.value).clone();
            let t = match t.kind() {
                TyKind::Ref(_, m, i) => Ty::mk_ref(Region::Static, *m, i.clone()),
                _ => t,
            };
            tcx.const_tys.insert(d, t);
        }
        tcx.typeck.insert(d, Rc::new(r));
        // 可変でない static は複数のスレッドから同時に参照されうるので Share が必要（§7.12）
        if let DefAst::Const(c) = &tcx.def(d).ast {
            if c.static_mut == Some(false) {
                let t = tcx.const_tys.get(&d).cloned().unwrap_or_else(Ty::error);
                if tcx.lang("Share").is_some() && !t.is_error() && !tcx.implements(&t, "Share") {
                    let span = c.ty.as_ref().map(|t| t.span).unwrap_or(c.name.span);
                    tcx.emit(
                        Diagnostic::error("E2068", "typeck-static-not-share")
                            .arg("ty", tcx.ty_str(&t))
                            .span(span)
                            .note("typeck-static-not-share.help"),
                    );
                }
            }
        }
    }
    let mut ds: Vec<DefId> = tcx.hir.keys().copied().filter(|d| !matches!(tcx.def(*d).kind, DefKind::Const | DefKind::Static)).collect();
    ds.sort();
    for d in ds {
        // 増分コンパイル（§15.4.1）：本体が前回と同じなら、前回の結果を使う（frontcache.rs）
        if let Some(c) = cache.as_deref_mut() {
            if let Some(r) = c.load(tcx, d) {
                tcx.typeck.insert(d, Rc::new(r));
                continue;
            }
        }
        let before = tcx.diags.len();
        let r = typeck_body(tcx, d);
        if let Some(c) = cache.as_deref_mut() {
            if r.tainted || tcx.diags.len() != before {
                c.forget(d);
            }
        }
        tcx.typeck.insert(d, Rc::new(r));
    }
}

pub fn typeck_body(tcx: &Tcx, d: DefId) -> TypeckResults {
    let body = tcx.hir[&d].clone();
    let env = tcx.param_env(d);
    let (ret_ty, param_tys): (Ty, Vec<Ty>) = match tcx.def(d).kind {
        DefKind::Const | DefKind::Static => (tcx.const_tys.get(&d).cloned().unwrap_or_else(Ty::error), vec![]),
        _ => {
            let sig = tcx.fn_sig(d);
            (sig.output.clone(), sig.inputs.clone())
        }
    };
    let mut fcx = FnCtxt {
        tcx,
        body: &body,
        inf: InferTables::default(),
        env,
        owner: d,
        res: TypeckResults {
            owner: Some(d),
            expr_tys: vec![Ty::error(); body.exprs.len()],
            pat_tys: vec![Ty::error(); body.pats.len()],
            local_tys: vec![Ty::error(); body.locals.len()],
            ..Default::default()
        },
        ret_ty: erase_regions(&ret_ty),
        loops: vec![],
        pending: vec![],
        pending_proj: vec![],
        method_ambig: None,
        method_arity: None,
        cur_span: Span::DUMMY,
        pending_eq: vec![],
        casts: vec![],
        int_lits: vec![],
        matches: vec![],
        repeats: vec![],
        in_unsafe: if tcx.fn_sigs.get(&d).map(|s| s.is_unsafe).unwrap_or(false) { 1 } else { 0 },
        union_writes: HashSet::new(),
        comptime_floor: None,
        diverges: false,
        reported_unknown: HashSet::new(),
        len_origins: vec![],
        deferred_origins: HashMap::new(),
        closure_rets: vec![],
        closure_floor: None,
    };
    let const_unknown = tcx.def(d).kind == DefKind::Const && !tcx.const_tys.contains_key(&d);
    if const_unknown {
        fcx.ret_ty = fcx.inf.new_var();
    }
    // 戻り値の位置の `impl Trait`（§8.13）：中身の型を推論変数にして本体から推論し、境界を課す
    let opaque_vars = fcx.open_opaques();
    // 引数
    for (p, t) in body.params.iter().zip(param_tys.iter()) {
        let t = erase_regions(t);
        fcx.check_pat(*p, &t, BindingMode::ByValue);
        fcx.check_irrefutable(*p);
    }
    let ret = fcx.ret_ty.clone();
    let value = body.value;
    if let Some(sp) = fcx.tcx.fn_sigs.get(&fcx.owner).and_then(|s| s.output_span) {
        if has_len_expr(&ret) {
            fcx.len_origins.push((ret.clone(), sp));
        }
    }
    // main の戻り値の型は std.process.Termination を実装しなければならない（§9.6）
    if !ret.is_unit() && crate::find_main(tcx) == Some(d) {
        if let Some(term) = tcx.lang("Termination") {
            let sp = tcx.fn_sigs.get(&d).and_then(|s| s.output_span).unwrap_or_else(|| fcx.span(value));
            fcx.register(TraitRef { def: term, substs: vec![GenericArg::Ty(ret.clone())].into() }, sp);
        }
    }
    let t = fcx.check_expr_with(value, Expect::Has(ret.clone()));
    if !(ret.is_unit() && fcx.is_block(value)) || !t.is_unit() {
        fcx.coerce(value, &t, &ret);
    }
    fcx.finish();
    fcx.close_opaques(&opaque_vars);
    fcx.res
}

impl<'a> FnCtxt<'a> {
    /// 本体の戻り値の型に現れる、この関数の不透明な型を推論変数に置き換え、その境界を課す（§8.13）
    fn open_opaques(&mut self) -> Vec<Ty> {
        let d = self.owner;
        let mut n = 0u32;
        while self.tcx.opaques.contains_key(&(d, n)) {
            n += 1;
        }
        if n == 0 {
            return vec![];
        }
        let vars: Vec<Ty> = (0..n).map(|_| self.inf.new_var()).collect();
        struct Open<'v>(DefId, &'v [Ty]);
        impl TyFolder for Open<'_> {
            fn fold_ty(&mut self, t: &Ty) -> Ty {
                let t = self.super_fold_ty(t);
                if let TyKind::Opaque(d, k, _) = t.kind() {
                    if *d == self.0 {
                        return self.1[*k as usize].clone();
                    }
                }
                t
            }
        }
        let mut open = Open(d, &vars);
        self.ret_ty = open.fold_ty(&self.ret_ty);
        for k in 0..n {
            let od = self.tcx.opaques[&(d, k)].clone();
            for p in &od.preds {
                match crate::collect::fold_predicate(&mut open, p) {
                    Predicate::Trait(tr) => {
                        let tr = TraitRef { def: tr.def, substs: erase_regions_substs(&tr.substs) };
                        self.register(tr, od.span);
                    }
                    Predicate::Projection(tr, a, t) => {
                        self.pending_eq.push((tr.def, erase_regions_substs(&tr.substs), a, erase_regions(&t), od.span));
                    }
                    _ => {}
                }
            }
        }
        vars
    }

    /// 推論した中身の型を確かめて記録する（§8.13）
    fn close_opaques(&mut self, vars: &[Ty]) {
        for (k, v) in vars.iter().enumerate() {
            let h = self.inf.resolve(v);
            let span = self.tcx.opaques[&(self.owner, k as u32)].span;
            let mut recursive = false;
            h.walk(&mut |x| recursive |= matches!(x.kind(), TyKind::Opaque(d, i, _) if *d == self.owner && *i == k as u32));
            if recursive {
                self.err(Diagnostic::error("E2083", "typeck-opaque-recursive").span(span).note("typeck-opaque-recursive.note"));
                self.res.opaque_hidden.push(Ty::error());
            } else if h.has_infer() {
                if !self.res.tainted {
                    self.err(Diagnostic::error("E2005", "typeck-opaque-unknown").span(span));
                }
                self.res.opaque_hidden.push(Ty::error());
            } else {
                self.res.opaque_hidden.push(erase_regions(&h));
            }
        }
    }

    fn err(&mut self, d: Diagnostic) {
        self.res.tainted = true;
        self.tcx.emit(d);
    }
    fn ty_str(&self, t: &Ty) -> String {
        self.tcx.ty_str(&self.inf.resolve(t))
    }
    fn span(&self, e: ExprId) -> Span {
        self.body.expr(e).span
    }
    fn is_block(&self, e: ExprId) -> bool {
        matches!(self.body.expr(e).kind, ExprKind::Block { .. })
    }
    fn resolve(&self, t: &Ty) -> Ty {
        self.inf.resolve(t)
    }
    fn shallow(&mut self, t: &Ty) -> Ty {
        let t = self.inf.shallow(t);
        if let TyKind::Projection(..) = t.kind() {
            let n = self.tcx.normalize(&mut self.inf, &self.env, &t);
            return self.inf.shallow(&n);
        }
        t
    }
    fn normalize(&mut self, t: &Ty) -> Ty {
        let t = self.inf.resolve(t);
        let n = self.tcx.normalize(&mut self.inf, &self.env, &t);
        // 推論変数を含むため確定できない関連型は、新しい推論変数に置き換えて後で解く
        struct D<'b> {
            inf: &'b mut InferTables,
            pending: &'b mut Vec<(Ty, Ty, Span)>,
            span: Span,
        }
        impl TyFolder for D<'_> {
            fn fold_ty(&mut self, t: &Ty) -> Ty {
                let t = self.super_fold_ty(t);
                if let TyKind::Projection(_, s, _) = t.kind() {
                    let has_infer = s.iter().any(|a| matches!(a, GenericArg::Ty(x) if x.has_infer()));
                    if has_infer {
                        let v = self.inf.new_var();
                        self.pending.push((t.clone(), v.clone(), self.span));
                        return v;
                    }
                }
                t
            }
        }
        let mut has_proj = false;
        n.walk(&mut |x| {
            if matches!(x.kind(), TyKind::Projection(..)) {
                has_proj = true
            }
        });
        if !has_proj {
            return n;
        }
        D { inf: &mut self.inf, pending: &mut self.pending_proj, span: self.cur_span }.fold_ty(&n)
    }

    /// 型が決まっている必要がある箇所：保留中の義務を進めてから解決する
    fn structurally_resolve(&mut self, t: &Ty, span: Span) -> Ty {
        let mut s = self.shallow(t);
        if let TyKind::Infer(InferTy::Var(_)) = s.kind() {
            self.select_where_possible();
            s = self.shallow(t);
        }
        if let TyKind::Infer(InferTy::Var(_)) = s.kind() {
            if self.reported_unknown.insert(span) {
                self.err(Diagnostic::error("E2005", "typeck-type-annotations-needed").span(span));
            }
            return Ty::error();
        }
        s
    }

    /// lowering の穴（_）を新しい推論変数に置き換える
    fn instantiate_holes(&mut self, t: &Ty) -> Ty {
        struct H<'b>(&'b mut InferTables);
        impl TyFolder for H<'_> {
            fn fold_ty(&mut self, t: &Ty) -> Ty {
                if let TyKind::Infer(InferTy::Var(u32::MAX)) = t.kind() {
                    return self.0.new_var();
                }
                self.super_fold_ty(t)
            }
            fn fold_const(&mut self, c: &Const) -> Const {
                if let Const::Infer(u32::MAX) = c {
                    return self.0.new_const_var();
                }
                self.super_fold_const(c)
            }
        }
        let t = H(&mut self.inf).fold_ty(t);
        // 書いた型の中の関連定数 `[A.N]u8`（§8.4.1）を値にする
        self.tcx.normalize(&mut self.inf, &self.env, &t)
    }

    fn demand_eq(&mut self, span: Span, expected: &Ty, found: &Ty) -> bool {
        let n0 = self.inf.pending_consts.len();
        self.inf.last_const_fail = None;
        let r = self.inf.unify(expected, found);
        // 後回しにした長さの等式に、報告する位置を付ける
        let n1 = self.inf.pending_consts.len();
        for e in self.inf.pending_consts[n0.min(n1)..].iter_mut() {
            if e.2.is_none() {
                e.2 = Some(span);
            }
        }
        let origin = self.len_origin(expected);
        if n1 > n0 {
            if let Some(o) = origin {
                self.deferred_origins.insert(span, o);
            }
        }
        if r.is_err() {
            let (e, f) = (self.resolve(expected), self.resolve(found));
            if e.has_error() || f.has_error() {
                return false;
            }
            // 解けていない長さは由来の comptime 引数の名前で示す（`[_ * _]i32` ではなく `[N * N]i32`）
            let (e, f) = (self.inf.name_consts_in(&e), self.inf.name_consts_in(&f));
            let d = Diagnostic::error("E2001", "typeck-mismatch")
                .arg("expected", self.tcx.ty_str(&e))
                .arg("found", self.tcx.ty_str(&f))
                .span(span)
                .primary_label("typeck-mismatch.label");
            let d = match self.inf.last_const_fail.take() {
                Some((a, b)) => self.no_solution_note(d, &a, &b),
                None => d,
            };
            let d = match origin {
                Some(o) => d.label(o, "typeck-len-declared-here"),
                None => d,
            };
            // 別々の関数の `impl Trait` は、境界が同じでも別の型（§8.13）
            let mut ops: Vec<(DefId, u32)> = vec![];
            for t in [&e, &f] {
                t.walk(&mut |x| {
                    if let TyKind::Opaque(od, k, _) = x.kind() {
                        if !ops.contains(&(*od, *k)) {
                            ops.push((*od, *k));
                        }
                    }
                });
            }
            let d = if ops.len() >= 2 { d.note("typeck-opaque-distinct") } else { d };
            self.err(d);
            return false;
        }
        true
    }

    fn add_adjust(&mut self, e: ExprId, a: Adjust) {
        self.res.adjustments.entry(e).or_default().push(a);
    }

    fn register(&mut self, tr: TraitRef, span: Span) {
        self.pending.push(Obligation { tr, span });
    }

    fn register_predicates(&mut self, d: DefId, substs: &Substs, span: Span) {
        for p in self.tcx.all_predicates(d) {
            match p {
                Predicate::Trait(tr) => {
                    let tr = TraitRef { def: tr.def, substs: erase_regions_substs(&subst_substs(&tr.substs, substs)) };
                    // dyn に対する `where Self: Sized` のメソッドの呼出しは E2100 で報告する（ここで E2020 を重ねない）
                    if self.tcx.is_lang(tr.def, "Sized") && self.tcx.requires_self_sized(d) && matches!(self.inf.shallow(&tr.self_ty()).kind(), TyKind::Dyn(..)) {
                        continue;
                    }
                    self.register(tr, span);
                }
                Predicate::Projection(tr, a, t) => {
                    let s = erase_regions_substs(&subst_substs(&tr.substs, substs));
                    let want = erase_regions(&subst(&t, substs));
                    self.pending_eq.push((tr.def, s, a, want, span));
                }
                Predicate::Outlives(..) | Predicate::TypeOutlives(..) => {}
            }
        }
    }

    /// 後回しにした長さの等式を解き直し、矛盾を報告する
    /// 解けない長さの推論変数の由来を「`N`, `M` of `f`」の形にする。名前のないものが混じれば None
    fn describe_const_names(names: &[Option<(std::rc::Rc<str>, String)>]) -> Option<String> {
        if names.is_empty() || names.iter().any(|n| n.is_none()) {
            return None;
        }
        let mut groups: Vec<(String, Vec<String>)> = vec![];
        for (n, owner) in names.iter().flatten() {
            let n = format!("`{}`", n);
            match groups.iter_mut().find(|(o, _)| o == owner) {
                Some((_, v)) => {
                    if !v.contains(&n) {
                        v.push(n)
                    }
                }
                None => groups.push((owner.clone(), vec![n])),
            }
        }
        Some(groups.into_iter().map(|(o, v)| format!("{} (`{}`)", v.join(", "), o)).collect::<Vec<_>>().join(", "))
    }

    /// 型が決まらないときの E2005。長さだけが決まらないなら、どの comptime 引数かを示す
    fn unknown_ty_diag(&self, r: &Ty) -> Diagnostic {
        let mut names = vec![];
        if !r.has_infer() {
            r.walk(&mut |x| {
                if let TyKind::Array(_, c) = x.kind() {
                    self.inf.unknown_const_names(c, &mut names);
                }
                if let TyKind::Adt(_, s) = x.kind() {
                    for g in s.iter() {
                        if let GenericArg::Const(c) = g {
                            self.inf.unknown_const_names(c, &mut names);
                        }
                    }
                }
            });
        }
        match Self::describe_const_names(&names) {
            Some(n) => Diagnostic::error("E2005", "typeck-len-param-unknown")
                .arg("names", n)
                .arg("owner", Self::first_const_owner(&names))
                .note("typeck-len-param-unknown.help"),
            None => Diagnostic::error("E2005", "typeck-type-annotations-needed"),
        }
    }

    fn first_const_owner(names: &[Option<(std::rc::Rc<str>, String)>]) -> String {
        // メソッド（`[N]T.split_array`）は呼出しの形 `.split_array[…]` で示す
        let o = names.iter().flatten().next().map(|(_, o)| o.clone()).unwrap_or_default();
        match o.rfind('.') {
            Some(i) => o[i..].to_string(),
            None => o,
        }
    }

    /// 期待型 expected が、長さの式を含む宣言（len_origins）から来たものなら、その型注釈の位置
    fn len_origin(&self, expected: &Ty) -> Option<Span> {
        if self.len_origins.is_empty() {
            return None;
        }
        let e = self.inf.resolve(expected);
        self.len_origins.iter().rev().find(|(t, _)| self.inf.resolve(t) == e).map(|(_, s)| *s)
    }

    /// 推論変数を含む長さの等式が成り立たないとき、「`N * N = 8` を満たす `N` の値はない」と注記する
    fn no_solution_note(&self, d: Diagnostic, a: &Const, b: &Const) -> Diagnostic {
        let mut names = vec![];
        self.inf.unknown_const_names(a, &mut names);
        self.inf.unknown_const_names(b, &mut names);
        match Self::describe_const_names(&names) {
            Some(n) => d
                .arg("names", n)
                .arg("eq", format!("{} = {}", ConstDisplay(&self.inf.name_const(a)), ConstDisplay(&self.inf.name_const(b))))
                .note("typeck-len-no-solution"),
            None => d,
        }
    }

    fn recheck_consts(&mut self, final_pass: bool) {
        // 後回しにした等式の中の関連定数 `T.N`（§8.4.1）：T が決まっていれば値にする
        if self.inf.pending_consts.iter().any(|(a, b, _)| a.any_leaf(&|x| matches!(x, Const::Assoc(..))) || b.any_leaf(&|x| matches!(x, Const::Assoc(..)))) {
            let list = std::mem::take(&mut self.inf.pending_consts);
            for (a, b, sp) in list {
                let a = self.norm_const(&a);
                let b = self.norm_const(&b);
                self.inf.pending_consts.push((a, b, sp));
            }
        }
        for (a, b, sp, contradiction) in self.inf.recheck_consts(final_pass) {
            let has_infer = |c: &Const| c.any_leaf(&|x| matches!(x, Const::Infer(_)));
            let span = sp.unwrap_or(self.body.expr(self.body.value).span);
            if !contradiction && (has_infer(&a) || has_infer(&b)) {
                if self.reported_unknown.insert(span) {
                    let mut names = vec![];
                    self.inf.unknown_const_names(&a, &mut names);
                    self.inf.unknown_const_names(&b, &mut names);
                    let d = match Self::describe_const_names(&names) {
                        Some(n) => Diagnostic::error("E2005", "typeck-len-param-unknown")
                            .arg("names", n)
                            .arg("owner", Self::first_const_owner(&names))
                            .arg("eq", format!("{} = {}", ConstDisplay(&self.inf.name_const(&a)), ConstDisplay(&self.inf.name_const(&b))))
                            .note("typeck-len-param-unknown.note")
                            .note("typeck-len-param-unknown.help"),
                        None => Diagnostic::error("E2005", "typeck-type-annotations-needed"),
                    };
                    self.err(d.span(span));
                }
            } else {
                let d = Diagnostic::error("E2073", "typeck-array-len-mismatch")
                    .arg("expected", format!("{}", ConstDisplay(&self.inf.name_const(&a))))
                    .arg("found", format!("{}", ConstDisplay(&self.inf.name_const(&b))))
                    .span(span);
                let d = self.no_solution_note(d, &a, &b);
                let d = match self.deferred_origins.get(&span) {
                    Some(o) => d.label(*o, "typeck-len-declared-here"),
                    None => d,
                };
                self.err(d);
            }
        }
    }

    /// 長さの式の推論変数を解決し、関連定数を値にする
    fn norm_const(&mut self, c: &Const) -> Const {
        let t = Ty::new(TyKind::Array(Ty::unit(), c.clone()));
        let t = self.inf.resolve(&t);
        let t = self.tcx.normalize(&mut self.inf, &self.env, &t);
        match t.kind() {
            TyKind::Array(_, c) => c.clone(),
            _ => c.clone(),
        }
    }

    pub fn select_where_possible(&mut self) {
        self.recheck_consts(false);
        loop {
            let mut progress = false;
            let pend = std::mem::take(&mut self.pending);
            for mut o in pend {
                // 述語の中の関連型（`I.Item: Debug`）を具体化する。推論変数のために決まらなければ後で
                let mut has_proj = false;
                for g in o.tr.substs.iter() {
                    if let GenericArg::Ty(t) = g {
                        t.walk(&mut |x| has_proj |= matches!(x.kind(), TyKind::Projection(..)));
                    }
                }
                if has_proj {
                    let substs: Vec<GenericArg> = o
                        .tr
                        .substs
                        .iter()
                        .map(|g| match g {
                            GenericArg::Ty(t) => {
                                let t = self.inf.resolve(t);
                                GenericArg::Ty(self.tcx.normalize(&mut self.inf, &self.env, &t))
                            }
                            x => x.clone(),
                        })
                        .collect();
                    o.tr = TraitRef { def: o.tr.def, substs: substs.into() };
                    let mut stuck = false;
                    for g in o.tr.substs.iter() {
                        if let GenericArg::Ty(t) = g {
                            t.walk(&mut |x| {
                                if let TyKind::Projection(_, ps, _) = x.kind() {
                                    for pa in ps.iter() {
                                        if let GenericArg::Ty(pt) = pa {
                                            // 整数・浮動小数点の推論変数も、既定型が決まるまで関連型を決められない
                                            pt.walk(&mut |y| stuck |= matches!(y.kind(), TyKind::Infer(_)));
                                        }
                                    }
                                }
                            });
                        }
                    }
                    if stuck {
                        // 型の形だけで impl がただ1つに決まるなら、その impl のトレイト引数から関連型の値を求め、
                        // 関連型の側の推論変数を導く。例：`let v: Vec[i64] = (0..5).collect()` の
                        // `Vec[i64]: FromIterator[Range[{integer}].Item]` は `Item == i64` から `Range[i64]` に決まる
                        if self.guide_stuck_projections(&o.tr) {
                            progress = true;
                        }
                        self.pending.push(o);
                        continue;
                    }
                }
                match self.tcx.select(&mut self.inf, &self.env, &o.tr) {
                    SelectResult::Ok(_) => progress = true,
                    SelectResult::Ambiguous => {
                        if self.guide_numeric(&o.tr) {
                            progress = true;
                        }
                        self.pending.push(o)
                    }
                    SelectResult::NoImpl => {
                        progress = true;
                        self.report_unsatisfied(&o.tr, o.span);
                    }
                }
            }
            let pp = std::mem::take(&mut self.pending_proj);
            for (proj, var, span) in pp {
                let TyKind::Projection(tr, s, a) = proj.kind() else { continue };
                match self.tcx.normalize_projection(&mut self.inf, &self.env, *tr, s, *a) {
                    Ok(Some(t)) => {
                        // 関連型の値が、その間に推論変数へ入った型と食い違えば誤り（`let r: Result[i32, String] = s.parse()`）
                        if self.inf.unify(&var, &t).is_err() {
                            let (want, got) = (self.resolve(&var), self.resolve(&t));
                            if !want.has_error() && !got.has_error() {
                                self.err(
                                    Diagnostic::error("E2001", "typeck-mismatch")
                                        .arg("expected", self.tcx.ty_str(&want))
                                        .arg("found", self.tcx.ty_str(&got))
                                        .span(span)
                                        .primary_label("typeck-mismatch.label"),
                                );
                            }
                        }
                        progress = true;
                    }
                    Ok(None) => self.pending_proj.push((proj.clone(), var, span)),
                    Err(()) => progress = true,
                }
            }
            let pe = std::mem::take(&mut self.pending_eq);
            for (tr, s, a, want, span) in pe {
                match self.tcx.normalize_projection(&mut self.inf, &self.env, tr, &s, a) {
                    Ok(Some(t)) => {
                        progress = true;
                        let want = self.tcx.normalize(&mut self.inf, &self.env, &want);
                        if self.inf.unify(&erase_regions(&t), &want).is_err() {
                            let st = match s.first() {
                                Some(GenericArg::Ty(x)) => self.resolve(x),
                                _ => Ty::error(),
                            };
                            let (t, want) = (self.resolve(&t), self.resolve(&want));
                            if !st.has_error() && !t.has_error() && !want.has_error() {
                                self.err(
                                    Diagnostic::error("E2065", "typeck-assoc-binding-mismatch")
                                        .arg("ty", self.tcx.ty_str(&st))
                                        .arg("assoc", format!("{}.{}", self.tcx.def_name(tr), self.tcx.def(a).name))
                                        .arg("expected", self.tcx.ty_str(&want))
                                        .arg("found", self.tcx.ty_str(&t))
                                        .span(span),
                                );
                            }
                        }
                    }
                    Ok(None) => {
                        // impl が1つに決まらない：束縛した型と合う impl がただ1つなら、それに決める
                        let w = self.tcx.normalize(&mut self.inf, &self.env, &want);
                        let w = self.inf.resolve(&w);
                        if !matches!(w.kind(), TyKind::Infer(_)) {
                            // 推論変数が実際に埋まったときだけ進んだとみなす（埋まらなければ繰り返さない）
                            let before: Vec<Ty> = s.iter().filter_map(|g| if let GenericArg::Ty(t) = g { Some(self.inf.resolve(t)) } else { None }).collect();
                            if self.tcx.guide_projection(&mut self.inf, &self.env, tr, &s, a, &w, 0) {
                                let after: Vec<Ty> = s.iter().filter_map(|g| if let GenericArg::Ty(t) = g { Some(self.inf.resolve(t)) } else { None }).collect();
                                if before != after {
                                    progress = true;
                                }
                            }
                        }
                        self.pending_eq.push((tr, s, a, want, span))
                    }
                    // トレイトを実装しない：トレイトの義務の側で報告する
                    Err(()) => progress = true,
                }
            }
            if !progress {
                break;
            }
        }
    }

    /// 整数・浮動小数点の推論変数を引数に含む義務（`i128: Sum[{integer}]`）で、型の形だけで当てはまる impl がただ1つ
    /// （`Sum[i128]` と `Sum[&i128]` のうち、整数になりうるのは前者だけ）なら、その impl に合わせて推論変数を埋める。
    /// 推論変数が実際に埋まったら true
    fn guide_numeric(&mut self, tr: &TraitRef) -> bool {
        let tr = TraitRef { def: tr.def, substs: tr.substs.iter().map(|g| match g { GenericArg::Ty(t) => GenericArg::Ty(self.inf.resolve(t)), x => x.clone() }).collect::<Vec<_>>().into() };
        let mut numeric = false;
        for g in tr.substs.iter() {
            if let GenericArg::Ty(t) = g {
                t.walk(&mut |x| numeric |= matches!(x.kind(), TyKind::Infer(InferTy::Int(_) | InferTy::Float(_))));
            }
        }
        if !numeric {
            return false;
        }
        let mut probe = self.inf.clone();
        if self.tcx.unique_impl_by_header(&mut probe, &tr).is_none() {
            return false;
        }
        let before: Vec<Ty> = tr.substs.iter().filter_map(|g| if let GenericArg::Ty(t) = g { Some(self.inf.resolve(t)) } else { None }).collect();
        let after: Vec<Ty> = tr.substs.iter().filter_map(|g| if let GenericArg::Ty(t) = g { Some(probe.resolve(t)) } else { None }).collect();
        if before == after {
            return false;
        }
        self.inf = probe;
        true
    }

    /// 推論変数のために決まらない関連型を含む義務 `S: Tr[…, P.A, …]` について、関連型を新しい推論変数に置き換えて
    /// 型の形だけで impl がただ1つに決まれば、その変数の値 w を使って `P.A == w` から P の推論変数を導く。
    /// 推論変数が実際に埋まったら true
    fn guide_stuck_projections(&mut self, tr: &TraitRef) -> bool {
        let base = self.inf.clone();
        let mut projs: Vec<(Ty, Ty)> = vec![];
        let mut probe0 = base.clone();
        let substs: Vec<GenericArg> = tr
            .substs
            .iter()
            .map(|g| match g {
                GenericArg::Ty(t) if matches!(t.kind(), TyKind::Projection(..)) => {
                    let v = probe0.new_var();
                    projs.push((t.clone(), v.clone()));
                    GenericArg::Ty(v)
                }
                x => x.clone(),
            })
            .collect();
        if projs.is_empty() {
            return false;
        }
        let Some(impls) = self.tcx.trait_impls.get(&tr.def).cloned() else { return false };
        // 型の形で当てはまる impl ごとに、関連型の値 w を求めて `P.A == w` が成り立ちうるか調べ、ただ1つならそれに決める
        let mut found: Option<InferTables> = None;
        for imp in impls {
            let Some(itr) = self.tcx.impls[&imp].trait_ref.clone() else { continue };
            let mut probe = probe0.clone();
            let fresh = self.tcx.fresh_substs_for(&mut probe, imp);
            if probe.unify_substs(&subst_substs(&itr.substs, &fresh), &substs.clone().into()).is_err() {
                continue;
            }
            let mut ok = true;
            for (proj, v) in &projs {
                let w = probe.resolve(v);
                let TyKind::Projection(ptr, ps, pa) = proj.kind() else { ok = false; break };
                if w.has_infer() && matches!(w.kind(), TyKind::Infer(InferTy::Var(_))) {
                    ok = false;
                    break;
                }
                if !self.tcx.guide_projection(&mut probe, &self.env, *ptr, ps, *pa, &w, 0) {
                    // 関連型がすでに決まっていて w と一致する場合も候補に残す
                    let n = self.tcx.normalize(&mut probe, &self.env, proj);
                    if matches!(n.kind(), TyKind::Projection(..)) || probe.unify(&n, &w).is_err() {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
            if found.is_some() {
                return false;
            }
            found = Some(probe);
        }
        let Some(probe) = found else { return false };
        let mut changed = false;
        for (proj, _) in &projs {
            if let TyKind::Projection(_, ps, _) = proj.kind() {
                for g in ps.iter() {
                    if let GenericArg::Ty(t) = g {
                        if base.resolve(t) != probe.resolve(t) {
                            changed = true;
                        }
                    }
                }
            }
        }
        if changed {
            self.inf = probe;
        }
        changed
    }

    fn report_unsatisfied(&mut self, tr: &TraitRef, span: Span) {
        let st = self.resolve(&tr.self_ty());
        if st.has_error() {
            return;
        }
        let tname = self.tcx.def_name(tr.def);
        let mut d = Diagnostic::error("E2020", "typeck-trait-not-impl").arg("ty", self.tcx.ty_str(&st)).arg("trait", &tname).span(span);
        // 浮動小数点数は Ord を実装しない（NaN があるため）：全順序の比較 total_cmp を案内する（§4.3）
        if self.tcx.is_lang(tr.def, "Ord") {
            let mut base = st.clone();
            while let TyKind::Ref(_, _, u) = base.kind() {
                base = u.clone();
            }
            if matches!(base.kind(), TyKind::Float(_)) {
                d = d.note("typeck-float-not-ord");
            }
        }
        // クロージャの呼出し方が足りない：どの捕捉が原因かを示す
        if let (TyKind::Closure(_, idx, _), Some(_)) = (st.kind(), self.tcx.fn_trait_kind(tr.def)) {
            if let Some(ci) = self.res.closures.get(idx) {
                let cause = match ci.kind {
                    ClosureKind::FnOnce => ci.captures.iter().find(|c| c.mode == CaptureMode::ByValue && !self.cap_is_copy(&c.ty)).map(|c| (c.local, "typeck-closure-kind-fnonce")),
                    ClosureKind::FnMut => ci.captures.iter().find(|c| c.mode != CaptureMode::ByRef).map(|c| (c.local, "typeck-closure-kind-fnmut")),
                    ClosureKind::Fn => None,
                };
                if let Some((l, msg)) = cause {
                    d = d.arg("name", &self.body.locals[l as usize].name).note(msg);
                }
            }
        }
        // Send・Share を満たさないクロージャ：どの捕捉が原因かを示す
        if let TyKind::Closure(_, idx, _) = st.kind() {
            if self.tcx.is_lang(tr.def, "Send") || self.tcx.is_lang(tr.def, "Share") {
                let ups = self.resolve(&st).closure_upvars().unwrap_or_default();
                let caps: Vec<LocalId> = self
                    .res
                    .closures
                    .get(idx)
                    .map(|ci| ci.captures.iter().map(|c| c.local).collect())
                    .unwrap_or_default();
                for (u, l) in ups.iter().zip(caps) {
                    let mut probe = self.inf.clone();
                    let trf = TraitRef {
                        def: tr.def,
                        substs: vec![GenericArg::Ty(u.clone())].into(),
                    };
                    if matches!(
                        self.tcx.select(&mut probe, &self.env, &trf),
                        SelectResult::NoImpl
                    ) {
                        let ut = self.resolve(u);
                        d = d
                            .arg("name", &self.body.locals[l as usize].name)
                            .arg("capty", self.tcx.ty_str(&ut))
                            .note("typeck-closure-capture-not-auto");
                        break;
                    }
                }
            }
        }
        if matches!(tname.as_str(), "Debug" | "Clone" | "Eq" | "Ord" | "Copy" | "Default") {
            if let TyKind::Adt(a, _) = st.kind() {
                if self.tcx.is_user_def(*a) {
                    let def_span = self.tcx.def(*a).span;
                    d = d.arg("trait", &tname).fix(def_span.shrink_to_lo(), format!("@derive({})\n", tname), "typeck-trait-not-impl.derive");
                }
            }
        }
        self.err(d);
    }

    // ================= coercion =================

    fn coerce(&mut self, e: ExprId, src: &Ty, target: &Ty) {
        let s = self.shallow(src);
        let t = self.shallow(target);
        if s.is_never() {
            if !t.is_never() {
                self.add_adjust(e, Adjust::NeverToAny);
            }
            return;
        }
        match (s.kind(), t.kind()) {
            (TyKind::Ref(_, ms, a), TyKind::Ref(_, mt, b)) => {
                if *ms == Mutbl::Not && *mt == Mutbl::Mut {
                    self.demand_eq(self.span(e), &t, &s);
                    return;
                }
                let mut probe = self.inf.clone();
                if probe.unify(a, b).is_ok() {
                    self.inf = probe;
                    // &mut は暗黙に再借用する（&mut *x）。共有への変換も同様
                    if ms != mt || *ms == Mutbl::Mut {
                        self.add_adjust(e, Adjust::Deref(None));
                        self.add_adjust(e, Adjust::Borrow(*mt));
                    }
                    return;
                }
                // &[N]T → &[]T
                let a_s = self.shallow(a);
                let b_s = self.shallow(b);
                if let (TyKind::Array(ea, _), TyKind::Slice(eb)) = (a_s.kind(), b_s.kind()) {
                    if self.demand_eq(self.span(e), eb, ea) {
                        if ms != mt {
                            self.add_adjust(e, Adjust::Deref(None));
                            self.add_adjust(e, Adjust::Borrow(*mt));
                        }
                        self.add_adjust(e, Adjust::Unsize);
                    }
                    return;
                }
                // &T → &dyn Tr（T: Tr）
                if let TyKind::Dyn(tr, ds, autos, ..) = b_s.kind() {
                    if self.dyn_drop_autos(&a_s, &b_s) || self.dyn_upcast(&a_s, &b_s) {
                        if ms != mt {
                            self.add_adjust(e, Adjust::Deref(None));
                            self.add_adjust(e, Adjust::Borrow(*mt));
                        }
                        self.add_adjust(e, Adjust::DynUnsize(t.clone()));
                        return;
                    }
                    if !matches!(a_s.kind(), TyKind::Dyn(..) | TyKind::Infer(InferTy::Var(_)) | TyKind::Error) {
                        let span = self.span(e);
                        self.register(self.tcx.dyn_trait_ref(&a_s, *tr, ds), span);
                        self.register_dyn_assoc(&a_s, &b_s, span);
                        self.register_dyn_autos(&a_s, *autos, span);
                        if ms != mt {
                            self.add_adjust(e, Adjust::Deref(None));
                            self.add_adjust(e, Adjust::Borrow(*mt));
                        }
                        self.add_adjust(e, Adjust::DynUnsize(t.clone()));
                        return;
                    }
                }
                // 参照外しによる変換：&String → &str、&Vec[T] → &[]T。参照の参照も外す（&&T → &T、
                // &&String → &str、&mut &mut T → &mut T。§5.8）。&mut へは &mut だけを通って行ける
                let mut cur = a_s.clone();
                let mut adjs = vec![Adjust::Deref(None)];
                for _ in 0..8 {
                    let cur_s = self.shallow(&cur);
                    if let TyKind::Ref(_, m, inner) = cur_s.kind() {
                        if *mt == Mutbl::Mut && *m == Mutbl::Not {
                            break;
                        }
                        adjs.push(Adjust::Deref(None));
                        let mut probe = self.inf.clone();
                        if probe.unify(inner, b).is_ok() {
                            self.inf = probe;
                            adjs.push(Adjust::Borrow(*mt));
                            for a in adjs {
                                self.add_adjust(e, a);
                            }
                            return;
                        }
                        cur = inner.clone();
                        continue;
                    }
                    match self.overloaded_deref_target(&cur) {
                        Some((target_ty, m)) => {
                            adjs.push(Adjust::Deref(Some((m.0, m.1, target_ty.clone()))));
                            let mut probe = self.inf.clone();
                            if probe.unify(&target_ty, b).is_ok() {
                                self.inf = probe;
                                adjs.push(Adjust::Borrow(*mt));
                                for a in adjs {
                                    self.add_adjust(e, a);
                                }
                                return;
                            }
                            cur = target_ty;
                        }
                        None => break,
                    }
                }
                self.demand_eq(self.span(e), &t, &s);
            }
            // Box[T] → Box[dyn Tr]（T: Tr）、Box[[N]T] → Box[[]T]（Rc・Arc も同じ）
            (TyKind::Adt(da, sa), TyKind::Adt(db, sb)) if da == db && self.tcx.is_dyn_ptr_adt(*da) => {
                let (Some(GenericArg::Ty(a)), Some(GenericArg::Ty(b))) = (sa.first(), sb.first()) else { return };
                let (a_s, b_s) = (self.shallow(a), self.shallow(b));
                if let (TyKind::Array(ea, _), TyKind::Slice(eb)) = (a_s.kind(), b_s.kind()) {
                    if self.demand_eq(self.span(e), eb, ea) {
                        self.add_adjust(e, Adjust::DynUnsize(t.clone()));
                    }
                    return;
                }
                if let TyKind::Dyn(tr, ds, autos, ..) = b_s.kind() {
                    if self.dyn_drop_autos(&a_s, &b_s) || self.dyn_upcast(&a_s, &b_s) {
                        self.add_adjust(e, Adjust::DynUnsize(t.clone()));
                        return;
                    }
                    if !matches!(a_s.kind(), TyKind::Dyn(..) | TyKind::Infer(InferTy::Var(_)) | TyKind::Error) {
                        let span = self.span(e);
                        self.register(self.tcx.dyn_trait_ref(&a_s, *tr, ds), span);
                        self.register_dyn_assoc(&a_s, &b_s, span);
                        self.register_dyn_autos(&a_s, *autos, span);
                        self.add_adjust(e, Adjust::DynUnsize(t.clone()));
                        return;
                    }
                }
                self.demand_eq(self.span(e), &t, &s);
            }
            (TyKind::Closure(_, idx, _), TyKind::FnPtr(sig)) => {
                let Some(ci) = self.res.closures.get(idx).cloned() else { return };
                if let Some(c) = ci.captures.first() {
                    let name = self.body.locals[c.local as usize].name.clone();
                    self.err(
                        Diagnostic::error("E2054", "typeck-closure-to-fn-ptr")
                            .arg("name", &name)
                            .span(self.span(e))
                            .note("typeck-closure-to-fn-ptr.note"),
                    );
                    return;
                }
                let fp = Ty::new(TyKind::FnPtr(Rc::new(FnPtrSig { inputs: ci.inputs.clone(), output: ci.output.clone(), abi_c: sig.abi_c })));
                if self.demand_eq(self.span(e), &t, &fp) {
                    self.add_adjust(e, Adjust::ReifyFnPtr(fp.clone()));
                }
            }
            (TyKind::FnDef(d, substs), TyKind::FnPtr(sig)) => {
                if let Some((inputs, output)) = self.fn_def_sig(*d, substs) {
                    let fp = Ty::new(TyKind::FnPtr(Rc::new(FnPtrSig { inputs, output, abi_c: sig.abi_c })));
                    if self.demand_eq(self.span(e), &t, &fp) {
                        self.add_adjust(e, Adjust::ReifyFnPtr(fp.clone()));
                    }
                }
            }
            _ => {
                self.demand_eq(self.span(e), &t, &s);
            }
        }
    }

    /// Deref トレイトによる参照外しの先の型
    fn overloaded_deref_target(&mut self, t: &Ty) -> Option<(Ty, (DefId, Substs))> {
        let deref = self.tcx.lang("Deref")?;
        let t = self.shallow(t);
        // 型引数・関連型は境界（P: Deref、P: DerefMut など）から
        if !matches!(t.kind(), TyKind::Adt(..) | TyKind::Param(..) | TyKind::Projection(..)) {
            return None;
        }
        let tr = TraitRef { def: deref, substs: vec![GenericArg::Ty(t.clone())].into() };
        let mut probe = self.inf.clone();
        match self.tcx.select(&mut probe, &self.env, &tr) {
            SelectResult::Ok(_) => {
                self.inf = probe;
                let target_def = self.tcx.traits[&deref].assoc_tys.iter().find(|(n, _)| n == "Target")?.1;
                let proj = Ty::new(TyKind::Projection(deref, tr.substs.clone(), target_def));
                let n = self.normalize(&proj);
                let m = self.tcx.traits[&deref].methods.iter().find(|(n, _)| n == "deref")?.1;
                Some((n, (m, tr.substs)))
            }
            // 実装の境界が整数リテラルなどの未確定な型で決まらない（`PeekMut[{integer}]` の `T: Ord`）：
            // Target が求まるなら、義務を保留して進める
            SelectResult::Ambiguous if matches!(t.kind(), TyKind::Adt(..)) => {
                let mut probe = self.inf.clone();
                let (imp, fresh) = self.tcx.unique_impl_by_header(&mut probe, &tr)?;
                let at = self.tcx.impls[&imp].assoc_tys.get("Target")?.clone();
                self.inf = probe;
                let n = self.normalize(&erase_regions(&subst(&at, &fresh)));
                self.register(tr.clone(), Span::DUMMY);
                let m = self.tcx.traits[&deref].methods.iter().find(|(n, _)| n == "deref")?.1;
                Some((n, (m, tr.substs)))
            }
            _ => None,
        }
    }

    fn fn_def_sig(&mut self, d: DefId, substs: &Substs) -> Option<(Vec<Ty>, Ty)> {
        let def = self.tcx.def(d);
        match def.kind {
            DefKind::Fn | DefKind::AssocFn => {
                let sig = self.tcx.fn_sig(d);
                let inputs: Vec<Ty> = sig.inputs.iter().map(|t| erase_regions(&subst(t, substs))).collect();
                let output = erase_regions(&subst(&sig.output, substs));
                let inputs = inputs.iter().map(|t| self.normalize(t)).collect();
                let output = self.normalize(&output);
                Some((inputs, output))
            }
            DefKind::Struct | DefKind::Variant => {
                let adt_def = if def.kind == DefKind::Struct { d } else { def.parent.unwrap() };
                let adt = self.tcx.adt(adt_def);
                let vi = adt.variant_index(d).unwrap_or(0);
                let v = &adt.variants[vi];
                let inputs = v.fields.iter().map(|f| erase_regions(&subst(&f.ty, substs))).collect();
                let output = Ty::new(TyKind::Adt(adt_def, substs.clone()));
                Some((inputs, output))
            }
            _ => None,
        }
    }

    // ================= expressions =================

    fn check_expr_with(&mut self, e: ExprId, expect: Expect) -> Ty {
        let old_div = self.diverges;
        self.diverges = false;
        let old_span = std::mem::replace(&mut self.cur_span, self.body.expr(e).span);
        let t = self.check_expr_kind(e, expect);
        self.cur_span = old_span;
        let t = if self.diverges && !t.is_never() && self.is_diverging_expr(e) { Ty::never() } else { t };
        if t.is_never() {
            self.diverges = true;
        }
        self.diverges |= old_div;
        self.res.expr_tys[e as usize] = t.clone();
        t
    }

    fn is_diverging_expr(&self, e: ExprId) -> bool {
        matches!(self.body.expr(e).kind, ExprKind::Return(_) | ExprKind::Break(..) | ExprKind::Continue(_))
    }

    fn check_expr(&mut self, e: ExprId) -> Ty {
        self.check_expr_with(e, Expect::None)
    }

    fn check_coerce(&mut self, e: ExprId, target: &Ty) {
        let t = self.check_expr_with(e, Expect::Has(target.clone()));
        self.coerce(e, &t, target);
    }

    fn check_has_type(&mut self, e: ExprId, target: &Ty) -> Ty {
        let t = self.check_expr_with(e, Expect::Has(target.clone()));
        if !t.is_never() {
            self.demand_eq(self.span(e), target, &t);
        } else {
            self.add_adjust(e, Adjust::NeverToAny);
        }
        t
    }

    fn check_expr_kind(&mut self, e: ExprId, expect: Expect) -> Ty {
        let body = self.body;
        let expr = body.expr(e);
        let span = expr.span;
        match &expr.kind {
            ExprKind::Lit(l) => self.check_lit(e, l, false, &expect),
            ExprKind::ConstParam(_, t) => t.clone(),
            ExprKind::Local(l) => {
                if let Some(floor) = self.comptime_floor {
                    if *l < floor {
                        self.err(
                            Diagnostic::error("E4001", "comptime-runtime-local")
                                .arg("name", &body.locals[*l as usize].name)
                                .span(span),
                        );
                    }
                }
                self.res.local_tys[*l as usize].clone()
            }
            ExprKind::Path { res, generic_args } => self.check_path(e, *res, generic_args.as_ref(), span),
            ExprKind::TypeRelative { ty, name, generic_args } => {
                let ty = self.instantiate_holes(ty);
                self.check_type_relative(e, &ty, name, generic_args.as_ref(), span)
            }
            ExprKind::Call(callee, args) => self.check_call(e, *callee, args, &expect),
            ExprKind::MethodCall { recv, name, generic_args, args } => {
                self.check_method_call(e, *recv, name, generic_args.as_ref(), args)
            }
            ExprKind::Field(base, name) => self.check_field(e, *base, name),
            ExprKind::TupleField(base, idx) => self.check_tuple_field(e, *base, *idx),
            ExprKind::Index(base, idx) => self.check_index(e, *base, *idx),
            ExprKind::Unary(op, x) => self.check_unary(e, *op, *x, &expect),
            ExprKind::AddrOf(m, x) => {
                let inner_expect = match expect.only_has_type().map(|t| self.shallow(&t)) {
                    Some(t) => match t.kind() {
                        TyKind::Ref(_, _, i) => Expect::Has(i.clone()),
                        _ => Expect::None,
                    },
                    None => Expect::None,
                };
                let t = self.check_expr_with(*x, inner_expect);
                if *m {
                    self.check_place_mutability(*x);
                }
                Ty::mk_ref(Region::Erased, if *m { Mutbl::Mut } else { Mutbl::Not }, t)
            }
            ExprKind::Binary(op, a, b) => self.check_binary(e, *op, *a, *b, &expect),
            ExprKind::Cast(x, t) => {
                let t = self.instantiate_holes(t);
                if self.is_coercion_cast_target(&t) {
                    // 参照・構造体などへの `as` は型強制（§5.8）を明示するもの：`Box.new(1) as Box[dyn Display]`
                    let xt = self.check_expr_with(*x, Expect::Has(t.clone()));
                    let before = self.tcx.diags.len();
                    let tainted = self.res.tainted;
                    self.coerce(*x, &xt, &t);
                    if self.tcx.diags.len() != before {
                        self.tcx.diags.truncate(before);
                        self.res.tainted = tainted;
                        let (f, to) = (self.ty_str(&xt), self.ty_str(&t));
                        self.err(Diagnostic::error("E2049", "typeck-bad-cast").arg("from", f).arg("to", to).span(span));
                    }
                    self.res.coercion_casts.insert(e);
                    return t;
                }
                let xe = match self.shallow(&t).kind() {
                    TyKind::Int(_) | TyKind::Float(_) => Expect::None,
                    _ => Expect::None,
                };
                let xt = self.check_expr_with(*x, xe);
                self.casts.push((e, xt, t.clone()));
                t
            }
            ExprKind::Assign(l, r) => {
                if !self.is_place_expr(*l) {
                    self.err(Diagnostic::error("E2023", "typeck-invalid-assign-lhs").span(self.span(*l)));
                }
                self.union_writes.insert(*l);
                let lt = self.check_expr(*l);
                self.check_coerce(*r, &lt);
                Ty::unit()
            }
            ExprKind::AssignOp(op, l, r) => {
                if !self.is_place_expr(*l) {
                    self.err(Diagnostic::error("E2023", "typeck-invalid-assign-lhs").span(self.span(*l)));
                }
                let lt = self.check_expr(*l);
                let lts = self.shallow(&lt);
                if lts.is_numeric() || matches!(lts.kind(), TyKind::Bool) {
                    // 右辺が数値・bool への参照なら参照を外す（`a += &2`、`*s += x` で x: &i32。§5.7）
                    let shift = matches!(op, BinOp::Shl | BinOp::Shr);
                    let rt0 = if shift { self.check_expr(*r) } else { self.check_expr_with(*r, Expect::Has(lt.clone())) };
                    let rt = self.auto_deref_prim(*r, &rt0);
                    if rt.is_never() {
                        self.add_adjust(*r, Adjust::NeverToAny);
                    } else if !shift {
                        self.demand_eq(self.span(*r), &lt, &rt);
                    }
                    self.check_builtin_arith(e, *op, &lts, span);
                } else {
                    // 複合代入の演算子のトレイト（§8.7）：OpAssign があればそれを &mut で呼ぶ。
                    // なければ Op で a = a op b と同じ意味（a は Copy かムーブ後再代入。Output は a の型）
                    let rt0 = self.check_expr_with(*r, Expect::Has(lt.clone()));
                    let rt = self.auto_deref_prim(*r, &rt0);
                    match self.lookup_op_trait_coerced(*op, &lts, *r, &rt, span, true) {
                        Some((k, _)) => {
                            self.res.op_kinds.insert(e, k);
                        }
                        None => match self.lookup_op_trait_coerced(*op, &lts, *r, &rt, span, false) {
                            Some((k, out)) => {
                                self.demand_eq(span, &lts, &out);
                                self.res.op_kinds.insert(e, k);
                            }
                            None => self.binop_unsupported(*op, true, &lts, &rt, span),
                        },
                    }
                }
                Ty::unit()
            }
            ExprKind::If(c, t, els) => {
                self.check_has_type(*c, &Ty::bool());
                let cond_div = self.diverges;
                match els {
                    None => {
                        self.diverges = false;
                        let tt = self.check_expr_with(*t, Expect::Has(Ty::unit()));
                        self.unit_block_result(*t, &tt);
                        self.diverges = cond_div;
                        Ty::unit()
                    }
                    Some(el) => {
                        self.diverges = false;
                        let tt = self.check_expr_with(*t, expect.clone());
                        let td = self.diverges;
                        self.diverges = false;
                        let et = self.check_expr_with(*el, expect.clone());
                        let ed = self.diverges;
                        self.diverges = cond_div || (td && ed);
                        self.unify_branches(&[(*t, tt), (*el, et)], &expect)
                    }
                }
            }
            ExprKind::Let(p, s) => {
                // let チェーンの項：パターンを照合した結果の bool
                let st = self.check_expr(*s);
                self.check_pat(*p, &st, BindingMode::ByValue);
                Ty::bool()
            }
            ExprKind::Match(s, arms) => {
                let st = self.check_expr(*s);
                let sdiv = self.diverges;
                // else のない if let は else のない if と同じく ()
                let no_else = self.body.if_let_no_else.contains(&e);
                let expect = if no_else { Expect::Has(Ty::unit()) } else { expect };
                let mut results = vec![];
                let mut all_div = !arms.is_empty();
                for arm in arms {
                    self.check_pat(arm.pat, &st, BindingMode::ByValue);
                    if let Some(g) = arm.guard {
                        self.check_has_type(g, &Ty::bool());
                    }
                    self.diverges = false;
                    let mut t = self.check_expr_with(arm.body, expect.clone());
                    if self.body.let_else.contains(&arm.body) && !self.diverges && !t.has_error() {
                        // let … else の else ブロックは発散しなければならない
                        let sp = self.span(arm.body);
                        self.err(Diagnostic::error("E2058", "typeck-let-else-not-diverging").span(sp).note("typeck-let-else-not-diverging.note"));
                        t = Ty::error();
                    }
                    if no_else {
                        self.unit_block_result(arm.body, &t);
                        t = Ty::unit();
                    }
                    all_div &= self.diverges;
                    results.push((arm.body, t));
                }
                self.diverges = sdiv || all_div;
                self.matches.push((e, false));
                if arms.is_empty() {
                    return Ty::never();
                }
                self.unify_branches(&results, &expect)
            }
            ExprKind::Loop(b, src) => {
                self.loops.push(LoopCtx {
                    break_ty: if matches!(src, hir::LoopSource::Loop | hir::LoopSource::Block) { expect.only_has_type() } else { None },
                    is_loop: matches!(src, hir::LoopSource::Loop | hir::LoopSource::Block),
                    has_break: false,
                });
                let bt = self.check_expr_with(*b, Expect::Has(Ty::unit()));
                self.unit_block_result(*b, &bt);
                let ctx = self.loops.pop().unwrap();
                self.diverges = false;
                if ctx.is_loop {
                    if !ctx.has_break {
                        self.diverges = true;
                        Ty::never()
                    } else {
                        ctx.break_ty.unwrap_or_else(Ty::unit)
                    }
                } else {
                    Ty::unit()
                }
            }
            ExprKind::For { pat, iter, body: b } => {
                self.check_for(e, *pat, *iter, *b);
                Ty::unit()
            }
            ExprKind::Break(v, target) => {
                // 対象のループ（ラベルで外側のループを指せる）
                let li = self.loops.len().checked_sub(1 + *target as usize);
                match v {
                    Some(x) => {
                        let bt = li.and_then(|i| self.loops[i].break_ty.clone());
                        let is_loop = li.map(|i| self.loops[i].is_loop).unwrap_or(false);
                        if !is_loop && li.is_some() {
                            self.err(Diagnostic::error("E2026", "typeck-break-value-in-while").span(span));
                        }
                        match bt {
                            Some(t) => self.check_coerce(*x, &t),
                            None => {
                                let t = self.check_expr(*x);
                                if let Some(i) = li {
                                    // 値の式の中の break（ラベル付きブロックの本体など）で型が決まっていれば、それとそろえる
                                    match self.loops[i].break_ty.clone() {
                                        Some(prev) => {
                                            if !self.shallow(&t).is_never() {
                                                self.demand_eq(self.span(*x), &prev, &t);
                                            }
                                        }
                                        None => self.loops[i].break_ty = Some(t),
                                    }
                                }
                            }
                        }
                    }
                    None => {
                        if let Some(i) = li {
                            if self.loops[i].is_loop {
                                match &self.loops[i].break_ty {
                                    Some(t) => {
                                        let t = t.clone();
                                        self.demand_eq(span, &t, &Ty::unit());
                                    }
                                    None => self.loops[i].break_ty = Some(Ty::unit()),
                                }
                            }
                        }
                    }
                }
                if let Some(i) = li {
                    self.loops[i].has_break = true;
                }
                Ty::never()
            }
            ExprKind::Continue(_) => Ty::never(),
            ExprKind::Return(v) => {
                let ret = self.closure_rets.last().cloned().unwrap_or_else(|| self.ret_ty.clone());
                if self.comptime_floor.is_some() {
                    self.err(Diagnostic::error("E4006", "comptime-return").span(span));
                }
                match v {
                    Some(x) => self.check_coerce(*x, &ret),
                    None => {
                        self.demand_eq(span, &ret, &Ty::unit());
                    }
                }
                Ty::never()
            }
            ExprKind::Block { stmts, tail, unsafe_ } => self.check_block(e, stmts, *tail, *unsafe_, &expect),
            ExprKind::StructLit { res, ty, fields, base } => self.check_struct_lit(e, *res, ty.as_ref(), fields, *base, span),
            ExprKind::Tuple(elems) => {
                let exp: Option<Vec<Ty>> = match expect.only_has_type().map(|t| self.shallow(&t)) {
                    Some(t) => match t.kind() {
                        TyKind::Tuple(v) if v.len() == elems.len() => Some(v.clone()),
                        _ => None,
                    },
                    None => None,
                };
                let mut tys = vec![];
                for (i, x) in elems.iter().enumerate() {
                    match &exp {
                        Some(v) => {
                            self.check_coerce(*x, &v[i]);
                            tys.push(v[i].clone());
                        }
                        None => tys.push(self.check_expr(*x)),
                    }
                }
                Ty::new(TyKind::Tuple(tys))
            }
            ExprKind::Array(elems) => {
                let elem_ty = match expect.only_has_type().map(|t| self.shallow(&t)) {
                    Some(t) => match t.kind() {
                        TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                        _ => self.inf.new_var(),
                    },
                    None => self.inf.new_var(),
                };
                for x in elems {
                    self.check_coerce(*x, &elem_ty);
                }
                Ty::new(TyKind::Array(elem_ty, Const::Val(elems.len() as u64)))
            }
            ExprKind::Repeat(x, n) => {
                let elem_exp = match expect.only_has_type().map(|t| self.shallow(&t)) {
                    Some(t) => match t.kind() {
                        TyKind::Array(e, _) => Expect::Has(e.clone()),
                        _ => Expect::None,
                    },
                    None => Expect::None,
                };
                let t = self.check_expr_with(*x, elem_exp);
                if let Const::Val(v) = n {
                    self.repeats.push((e, t.clone(), *v));
                }
                Ty::new(TyKind::Array(t, n.clone()))
            }
            ExprKind::Try(x) => self.check_try(e, *x, span),
            ExprKind::Closure { params, ret, body: cb, first_local, is_move } => self.check_closure(e, params, ret.as_ref(), *cb, *first_local, *is_move, &expect),
            ExprKind::Comptime(x, first) => {
                let saved = self.comptime_floor;
                self.comptime_floor = Some(*first);
                let t = self.check_expr_with(*x, expect.clone());
                self.comptime_floor = saved;
                t
            }
            ExprKind::Builtin { kind, args } => self.check_builtin(e, *kind, args, span),
            ExprKind::Error => {
                self.res.tainted = true;
                Ty::error()
            }
        }
    }

    fn unit_block_result(&mut self, e: ExprId, t: &Ty) {
        let s = self.shallow(t);
        if !s.is_unit() && !s.is_never() && !s.is_error() {
            self.demand_eq(self.span(e), &Ty::unit(), &s);
        }
    }

    fn unify_branches(&mut self, results: &[(ExprId, Ty)], expect: &Expect) -> Ty {
        if let Some(t) = expect.only_has_type() {
            let ts = self.shallow(&t);
            if !matches!(ts.kind(), TyKind::Infer(InferTy::Var(_))) {
                for (e, rt) in results {
                    self.coerce(*e, rt, &t);
                }
                return t;
            }
        }
        // 最初の never でない型に合わせる
        let mut target: Option<Ty> = None;
        for (_, rt) in results {
            let s = self.shallow(rt);
            if !s.is_never() {
                target = Some(rt.clone());
                break;
            }
        }
        let Some(target) = target else { return Ty::never() };
        for (e, rt) in results {
            self.coerce(*e, rt, &target);
        }
        target
    }

    fn check_lit(&mut self, e: ExprId, l: &Lit, neg: bool, expect: &Expect) -> Ty {
        match l {
            Lit::Int(v, suf) => {
                self.int_lits.push((e, *v, neg));
                if let Some(s) = suf {
                    return Ty::int(IntTy::from_name(s).unwrap());
                }
                if let Some(t) = expect.only_has_type() {
                    let s = self.shallow(&t);
                    if matches!(s.kind(), TyKind::Int(_) | TyKind::Infer(InferTy::Int(_))) {
                        return s;
                    }
                }
                self.inf.new_int_var()
            }
            Lit::Float(_, suf) => {
                if let Some(s) = suf {
                    return Ty::new(TyKind::Float(if s == "f32" { FloatTy::F32 } else { FloatTy::F64 }));
                }
                if let Some(t) = expect.only_has_type() {
                    let s = self.shallow(&t);
                    if matches!(s.kind(), TyKind::Float(_) | TyKind::Infer(InferTy::Float(_))) {
                        return s;
                    }
                }
                self.inf.new_float_var()
            }
            Lit::Bool(_) => Ty::bool(),
            Lit::Char(_) => Ty::new(TyKind::Char),
            Lit::Byte(_) => Ty::int(IntTy::U8),
            Lit::Str(_) => Ty::mk_ref(Region::Erased, Mutbl::Not, Ty::new(TyKind::Str)),
            Lit::ByteStr(b) => Ty::mk_ref(
                Region::Erased,
                Mutbl::Not,
                Ty::new(TyKind::Array(Ty::int(IntTy::U8), Const::Val(b.len() as u64))),
            ),
        }
    }

    fn own_substs_with(&mut self, d: DefId, parent: &[GenericArg], explicit: Option<&Vec<hir::GenericArgHir>>, span: Span) -> Substs {
        let g = self.tcx.generics_of(d).clone();
        let mut out: Vec<GenericArg> = parent.to_vec();
        // 引数の位置の `impl Trait` の匿名の型引数（synthetic）は明示できない（§8.13）
        let own_nonlt: Vec<&GenericParamDef> = g.params.iter().filter(|p| p.kind != GenericParamKind::Lifetime && !p.synthetic).collect();
        if let Some(ex) = explicit {
            if ex.len() != own_nonlt.len() {
                self.err(
                    Diagnostic::error("E2010", "typeck-wrong-generic-count")
                        .arg("name", self.tcx.def_name(d))
                        .arg("expected", own_nonlt.len())
                        .arg("found", ex.len())
                        .span(span),
                );
            }
        }
        let mut it = explicit.map(|v| v.iter()).into_iter().flatten();
        for p in &g.params {
            out.push(match &p.kind {
                GenericParamKind::Lifetime => GenericArg::Region(Region::Erased),
                GenericParamKind::Type if p.synthetic => GenericArg::Ty(self.inf.new_var()),
                GenericParamKind::Type => match it.next() {
                    Some(hir::GenericArgHir::Ty(t)) => {
                        let t = self.instantiate_holes(t);
                        GenericArg::Ty(t)
                    }
                    _ => GenericArg::Ty(self.inf.new_var()),
                },
                GenericParamKind::Const(pty) => match it.next() {
                    Some(hir::GenericArgHir::Const(v, lit)) => {
                        // リテラルの種類と値引数の型（整数・bool・char）を照らし合わせる（§8.1）
                        let ok = match lit {
                            Some("bool") => matches!(pty.kind(), TyKind::Bool),
                            Some("char") => matches!(pty.kind(), TyKind::Char),
                            Some(_) => matches!(pty.kind(), TyKind::Int(_)),
                            None => true,
                        };
                        if !ok {
                            self.err(Diagnostic::error("E2001", "typeck-mismatch").arg("expected", self.tcx.ty_str(pty)).arg("found", lit.unwrap_or("_")).span(span));
                        }
                        GenericArg::Const(Const::Val(*v))
                    }
                    Some(hir::GenericArgHir::ConstExpr(c)) => {
                        // 囲む定義の値引数なら、その型と受け取る値引数の型を照らし合わせる（§8.1）
                        if let Const::Param(i, name) = c {
                            if let Some(t) = self.tcx.const_param_ty(self.owner, *i as usize) {
                                if t != *pty {
                                    self.err(Diagnostic::error("E2001", "typeck-mismatch").arg("expected", self.tcx.ty_str(pty)).arg("found", format!("{} ({})", self.tcx.ty_str(&t), name)).span(span));
                                }
                            }
                        }
                        GenericArg::Const(c.clone())
                    }
                    _ => GenericArg::Const(self.inf.new_named_const_var(&p.name, self.tcx.def_name(d))),
                },
            });
        }
        out.into()
    }

    fn check_path(&mut self, e: ExprId, res: Res, generic_args: Option<&Vec<hir::GenericArgHir>>, span: Span) -> Ty {
        let Res::Def(d) = res else {
            self.res.tainted = true;
            return Ty::error();
        };
        let def = self.tcx.def(d);
        match def.kind {
            DefKind::Fn | DefKind::AssocFn => {
                let parent_substs: Vec<GenericArg> = match def.parent {
                    Some(p) => {
                        let s = self.tcx.fresh_substs_for(&mut self.inf, p);
                        s.to_vec()
                    }
                    None => vec![],
                };
                let substs = self.own_substs_with(d, &parent_substs, generic_args, span);
                self.register_predicates(d, &substs, span);
                self.res.callees.insert(e, (d, substs.clone()));
                Ty::new(TyKind::FnDef(d, substs))
            }
            DefKind::Const => {
                if let Some(t) = self.tcx.const_tys.get(&d) {
                    self.res.callees.insert(e, (d, empty_substs()));
                    erase_regions(t)
                } else {
                    self.err(Diagnostic::error("E2027", "typeck-const-needs-type").arg("name", &def.name).span(span));
                    Ty::error()
                }
            }
            DefKind::Static => {
                let DefAst::Const(c) = &def.ast else { return Ty::error() };
                if c.static_mut == Some(true) && self.in_unsafe == 0 {
                    self.err(
                        Diagnostic::error("E5003", "unsafe-static-mut")
                            .arg("name", &def.name)
                            .span(span)
                            .fix(span, format!("unsafe {{ {} }}", self.tcx.sm.snippet(span)), "unsafe-call-requires-unsafe.fix"),
                    );
                }
                // 定数・static の初期値の中でも、クロージャの本体は実行時に呼ばれる（LazyLock.new(|| ...)）ので static を使える
                let in_fn = matches!(self.tcx.def(self.owner).kind, DefKind::Fn | DefKind::AssocFn);
                if self.comptime_floor.is_some() || !in_fn && self.closure_floor.is_none() {
                    self.err(Diagnostic::error("E5004", "typeck-static-in-const").arg("name", &def.name).span(span));
                }
                self.res.callees.insert(e, (d, empty_substs()));
                erase_regions(&self.tcx.const_tys.get(&d).cloned().unwrap_or_else(Ty::error))
            }
            DefKind::Struct | DefKind::Variant => {
                let adt_def = if def.kind == DefKind::Struct { d } else { def.parent.unwrap() };
                let substs = self.own_substs_with(adt_def, &[], generic_args, span);
                let adt = self.tcx.adt(adt_def);
                let vi = adt.variant_index(d).unwrap_or(0);
                self.res.callees.insert(e, (d, substs.clone()));
                // 型の境界（§8.1.1）：構造体のリテラルと同じく、満たすことを求め、引数のクロージャの推論に使う
                if adt.variants[vi].ctor != CtorKind::Named {
                    self.register_predicates(adt_def, &substs, span);
                }
                match adt.variants[vi].ctor {
                    CtorKind::Unit => Ty::new(TyKind::Adt(adt_def, substs)),
                    CtorKind::Tuple => Ty::new(TyKind::FnDef(d, substs)),
                    CtorKind::Named => {
                        self.err(
                            Diagnostic::error("E2028", "typeck-struct-variant-as-value")
                                .arg("name", self.tcx.def_name(d))
                                .span(span),
                        );
                        Ty::error()
                    }
                }
            }
            _ => {
                self.err(Diagnostic::error("E1016", "resolve-type-as-value").arg("name", self.tcx.def_name(d)).span(span));
                Ty::error()
            }
        }
    }

    /// 型に対する関連関数（T.new()、String.from(...)）
    /// `ty.name` が self を取るメソッドで、self を除く引数の数が nargs か。固有のものを先に探し、
    /// 同じ名前の固有の関連項目があればそれだけで決める（check_type_relative と同じ順序）
    fn unit_method_applies(&self, ty: &Ty, name: &str, nargs: usize) -> bool {
        let fits = |m: DefId| match self.tcx.fn_sigs.get(&m) {
            Some(s) => s.self_kind.is_some() && s.inputs.len() == nargs + 1,
            None => false,
        };
        if let Some(st) = simplify_ty(ty) {
            for imp in self.tcx.inherent_impls.get(&st).cloned().unwrap_or_default() {
                if let Some(m) = self.tcx.impls[&imp].items.get(name).copied() {
                    return self.tcx.def(m).kind == DefKind::AssocFn && fits(m);
                }
            }
        }
        let mut found = false;
        for (tr, td) in &self.tcx.traits {
            let Some((_, m)) = td.methods.iter().find(|(n, _)| n == name) else { continue };
            let mut probe = self.inf.clone();
            let tsub = self.tcx.fresh_substs_for(&mut probe, *tr);
            let mut v = tsub.to_vec();
            v[0] = GenericArg::Ty(ty.clone());
            let trf = TraitRef { def: *tr, substs: v.into() };
            if matches!(self.tcx.select(&mut probe, &self.env, &trf), SelectResult::Ok(_)) {
                if !fits(*m) {
                    return false;
                }
                found = true;
            }
        }
        found
    }

    fn check_type_relative(&mut self, e: ExprId, ty: &Ty, name: &tsr_syntax::ast::Ident, ga: Option<&Vec<hir::GenericArgHir>>, span: Span) -> Ty {
        let ty = self.shallow(ty);
        // 固有 impl
        if let Some(st) = simplify_ty(&ty) {
            let imps = self.tcx.inherent_impls.get(&st).cloned().unwrap_or_default();
            for imp in imps {
                let Some(m) = self.tcx.impls[&imp].items.get(&name.name).copied() else { continue };
                if self.tcx.def(m).kind == DefKind::Const {
                    let mut probe = self.inf.clone();
                    let fresh = self.tcx.fresh_substs_for(&mut probe, imp);
                    let ist = subst(&self.tcx.impls[&imp].self_ty, &fresh);
                    if probe.unify(&ist, &ty).is_err() {
                        continue;
                    }
                    self.inf = probe;
                    self.check_visibility(m, span);
                    self.res.callees.insert(e, (m, fresh.clone()));
                    return match self.tcx.const_tys.get(&m) {
                        Some(t) => erase_regions(&subst(t, &fresh)),
                        None => {
                            self.err(Diagnostic::error("E2027", "typeck-const-needs-type").arg("name", &name.name).span(span));
                            Ty::error()
                        }
                    };
                }
                if self.tcx.def(m).kind != DefKind::AssocFn {
                    continue;
                }
                let mut probe = self.inf.clone();
                let fresh = self.tcx.fresh_substs_for(&mut probe, imp);
                let ist = subst(&self.tcx.impls[&imp].self_ty, &fresh);
                if probe.unify(&ist, &ty).is_err() {
                    continue;
                }
                self.inf = probe;
                self.check_visibility(m, span);
                let substs = self.own_substs_with(m, &fresh, ga, span);
                self.register_predicates(m, &substs, span);
                self.res.callees.insert(e, (m, substs.clone()));
                return Ty::new(TyKind::FnDef(m, substs));
            }
        }
        // トレイトの関連定数（§8.4.1）：境界または impl から探す。値は単相化の後に実装から決める
        let mut const_traits: Vec<(DefId, DefId)> = vec![];
        for (tr, td) in &self.tcx.traits {
            if let Some((_, c)) = td.consts.iter().find(|(n, _)| *n == name.name) {
                const_traits.push((*tr, *c));
            }
        }
        const_traits.sort();
        let mut ambiguous_c = vec![];
        for (tr, c) in const_traits {
            let mut probe = self.inf.clone();
            let tsub = self.tcx.fresh_substs_for(&mut probe, tr);
            let mut tsub_v = tsub.to_vec();
            tsub_v[0] = GenericArg::Ty(ty.clone());
            let trf = TraitRef { def: tr, substs: tsub_v.clone().into() };
            match self.tcx.select(&mut probe, &self.env, &trf) {
                SelectResult::Ok(_) => {
                    self.inf = probe;
                    return self.trait_const_ty(e, c, tsub_v.into(), span);
                }
                SelectResult::Ambiguous => ambiguous_c.push((c, probe, tsub_v)),
                _ => continue,
            }
        }
        if ambiguous_c.len() == 1 {
            let (c, probe, tsub_v) = ambiguous_c.pop().unwrap();
            self.inf = probe;
            return self.trait_const_ty(e, c, tsub_v.into(), span);
        }
        // トレイトの関連関数：境界または impl から探す
        let mut traits_with: Vec<(DefId, DefId)> = vec![];
        for (tr, td) in &self.tcx.traits {
            if let Some((_, m)) = td.methods.iter().find(|(n, _)| *n == name.name) {
                traits_with.push((*tr, *m));
            }
        }
        traits_with.sort();
        let mut ambiguous = vec![];
        for (tr, m) in traits_with {
            let mut probe = self.inf.clone();
            let tsub = self.tcx.fresh_substs_for(&mut probe, tr);
            let mut tsub_v = tsub.to_vec();
            tsub_v[0] = GenericArg::Ty(ty.clone());
            let trf = TraitRef { def: tr, substs: tsub_v.clone().into() };
            match self.tcx.select(&mut probe, &self.env, &trf) {
                SelectResult::Ok(_) => {
                    self.inf = probe;
                    let substs = self.own_substs_with(m, &tsub_v, ga, span);
                    self.register_predicates(m, &substs, span);
                    self.res.callees.insert(e, (m, substs.clone()));
                    return Ty::new(TyKind::FnDef(m, substs));
                }
                SelectResult::Ambiguous => ambiguous.push((m, probe, tsub_v)),
                _ => continue,
            }
        }
        // 型引数が未確定で実装を決められない（`HashSet.from(v)` の HashSet[_]）が、候補のトレイトが1つなら
        // それを使い、実装の選択は引数の型が決まった後に行う
        if ambiguous.len() == 1 {
            let (m, probe, tsub_v) = ambiguous.pop().unwrap();
            self.inf = probe;
            let substs = self.own_substs_with(m, &tsub_v, ga, span);
            self.register_predicates(m, &substs, span);
            self.res.callees.insert(e, (m, substs.clone()));
            return Ty::new(TyKind::FnDef(m, substs));
        }
        if !ty.has_error() {
            self.err(
                Diagnostic::error("E2029", "typeck-no-assoc-fn")
                    .arg("name", &name.name)
                    .arg("ty", self.ty_str(&ty))
                    .span(name.span)
                    .primary_label("typeck-no-assoc-fn.label"),
            );
        }
        Ty::error()
    }

    /// トレイトの関連定数 c（トレイトの代入 substs）の参照を記録し、型を返す
    fn trait_const_ty(&mut self, e: ExprId, c: DefId, substs: Substs, span: Span) -> Ty {
        self.res.callees.insert(e, (c, substs.clone()));
        match self.tcx.const_tys.get(&c) {
            Some(t) => {
                let t = erase_regions(&subst(t, &substs));
                self.normalize(&t)
            }
            None => {
                self.err(Diagnostic::error("E2027", "typeck-const-needs-type").arg("name", &self.tcx.def(c).name).span(span));
                Ty::error()
            }
        }
    }

    fn check_visibility(&mut self, d: DefId, span: Span) {
        let def = self.tcx.def(d);
        let from = self.tcx.def(self.owner).module;
        if !self.tcx.vis_allows(def.is_pub, def.pkg_only, def.module, from) {
            let pkg = def.is_pub && def.pkg_only;
            let mut diag = Diagnostic::error("E1019", "resolve-private").arg("name", self.tcx.def_name(d)).span(span);
            if pkg {
                diag = diag.note("resolve-private.package");
            }
            self.err(diag);
        }
    }

    fn check_call(&mut self, e: ExprId, callee: ExprId, args: &[ExprId], expect: &Expect) -> Ty {
        // `A.m(…)`（A は単位構造体）：m が self を取り、引数が self の分だけ少なければ値 A のメソッド呼出し（§5.7）
        if let Some(&recv) = self.body.unit_recvs.get(&callee) {
            if let ExprKind::TypeRelative { ty, name, generic_args } = self.body.expr(callee).kind.clone() {
                if self.unit_method_applies(&ty, &name.name, args.len()) {
                    self.res.unit_method_calls.insert(e);
                    return self.check_method_call(e, recv, &name, generic_args.as_ref(), args);
                }
            }
        }
        let ct = self.check_expr(callee);
        let ct = self.shallow(&ct);
        let span = self.span(e);
        match ct.kind() {
            TyKind::FnDef(d, substs) => {
                let d = *d;
                let substs = substs.clone();
                let Some((inputs, output)) = self.fn_def_sig(d, &substs) else { return Ty::error() };
                // 戻り値の期待型を先に単一化すると、引数のクロージャ・リテラルの推論が進む
                // ただし期待型がトレイトオブジェクトを含むなら行わない（Box.new(x) から Box[dyn Tr] への型強制のため）
                // Box[[]T]・Rc[str] なども同じ（Box.new([a, b]) から Box[[]T] への型強制のため）
                let tcx = self.tcx;
                let has_dyn = |t: &Ty| {
                    let mut d = false;
                    t.walk(&mut |x| {
                        d |= match x.kind() {
                            TyKind::Dyn(..) => true,
                            TyKind::Adt(a, s) if tcx.is_dyn_ptr_adt(*a) => {
                                matches!(s.first(), Some(GenericArg::Ty(p)) if matches!(p.kind(), TyKind::Slice(_) | TyKind::Str))
                            }
                            _ => false,
                        }
                    });
                    d
                };
                let mut exp_inputs = None;
                if let Some(t) = expect.only_has_type() {
                    let mut probe = self.inf.clone();
                    if probe.unify(&t, &output).is_ok() && !output.has_params() {
                        let o = self.shallow(&output);
                        if !has_dyn(&self.resolve(&t)) {
                            if matches!(o.kind(), TyKind::Adt(..)) {
                                self.inf = probe;
                            }
                        } else {
                            // トレイトオブジェクトを含む期待型は、引数の期待型としてだけ使う（単一化はしない）。
                            // `Some(Box.new(|x| …))` を Option[Box[dyn Fn(i64)]] として検査する
                            exp_inputs = Some(inputs.iter().map(|x| probe.resolve(x)).collect::<Vec<_>>());
                        }
                    }
                }
                let (is_unsafe, variadic) = match self.tcx.def(d).kind {
                    DefKind::Fn | DefKind::AssocFn => {
                        let s = self.tcx.fn_sig(d);
                        (s.is_unsafe, s.variadic)
                    }
                    _ => (false, false),
                };
                if is_unsafe && self.in_unsafe == 0 {
                    self.err(
                        Diagnostic::error("E5001", "unsafe-call-requires-unsafe")
                            .arg("name", self.tcx.def_name(d))
                            .span(span)
                            .fix(span, format!("unsafe {{ {} }}", self.tcx.sm.snippet(span)), "unsafe-call-requires-unsafe.fix"),
                    );
                }
                if self.comptime_floor.is_some() && self.tcx.fn_sigs.get(&d).map(|s| s.abi_c).unwrap_or(false) {
                    self.err(Diagnostic::error("E4002", "comptime-io").arg("name", self.tcx.def_name(d)).span(span));
                }
                self.check_args_exp(span, &inputs, args, variadic, d, exp_inputs);
                // 引数の型が決まったので、呼出し先の述語を選べるところまで選ぶ。`Vec.from([s1, s2])` の
                // `Vec[?T]: From[?A]` は、引数を見るまで（自分自身からの From と配列からの From で）決まらない
                if !self.pending.is_empty() {
                    self.select_where_possible();
                }
                output
            }
            TyKind::FnPtr(sig) => {
                let sig = sig.clone();
                self.check_args(span, &sig.inputs, args, false, self.owner);
                sig.output.clone()
            }
            TyKind::Closure(..) | TyKind::Ref(..) | TyKind::Param(..) | TyKind::Projection(..) | TyKind::Opaque(..) | TyKind::Adt(..) if self.callable_info(&ct).is_some() => {
                self.check_fn_like_call(e, callee, &ct, args, span)
            }
            TyKind::Error => {
                for a in args {
                    self.check_expr(*a);
                }
                Ty::error()
            }
            _ => {
                for a in args {
                    self.check_expr(*a);
                }
                self.err(Diagnostic::error("E2021", "typeck-not-callable").arg("ty", self.ty_str(&ct)).span(self.span(callee)));
                Ty::error()
            }
        }
    }

    fn check_args(&mut self, span: Span, inputs: &[Ty], args: &[ExprId], variadic: bool, d: DefId) {
        self.check_args_exp(span, inputs, args, variadic, d, None)
    }

    /// exp_inputs：戻り値の期待型から求めた引数の期待型。トレイトオブジェクトを含むものは、
    /// その型への型強制を行ってから仮引数の型と一致させる（Rust の expected inputs と同じ）
    fn check_args_exp(&mut self, span: Span, inputs: &[Ty], args: &[ExprId], variadic: bool, d: DefId, exp_inputs: Option<Vec<Ty>>) {
        if args.len() != inputs.len() && !(variadic && args.len() >= inputs.len()) {
            self.err(
                Diagnostic::error("E2030", "typeck-arg-count")
                    .arg("name", self.tcx.def_name(d))
                    .arg("expected", inputs.len())
                    .arg("found", args.len())
                    .span(span),
            );
        }
        if self.tcx.is_lang(d, "thread_scope") {
            self.res.scope_closures.extend(args.iter().copied());
        }
        // 長さの式を含む引数の型は、宣言（同じパッケージの関数の型注釈）を診断で指せるようにする
        let decl_spans: Vec<Option<Span>> = match self.tcx.fn_sigs.get(&d) {
            Some(sig) if self.tcx.def(d).package == self.tcx.def(self.owner).package && sig.input_spans.len() >= inputs.len() => {
                let off = sig.input_spans.len() - inputs.len();
                (0..inputs.len()).map(|i| Some(sig.input_spans[off + i])).collect()
            }
            _ => vec![None; inputs.len()],
        };
        for (i, a) in args.iter().enumerate() {
            let pushed = match (inputs.get(i), decl_spans.get(i).copied().flatten()) {
                (Some(t), Some(sp)) if has_len_expr(t) => {
                    self.len_origins.push((t.clone(), sp));
                    true
                }
                _ => false,
            };
            self.check_arg(i, *a, inputs, &exp_inputs);
            if pushed {
                self.len_origins.pop();
            }
        }
    }

    fn check_arg(&mut self, i: usize, a: ExprId, inputs: &[Ty], exp_inputs: &Option<Vec<Ty>>) {
        let a = &a;
        {
            let exp = exp_inputs.as_ref().and_then(|v| v.get(i)).filter(|t| {
                let mut d = false;
                t.walk(&mut |x| d |= matches!(x.kind(), TyKind::Dyn(..)));
                d && !t.has_infer()
            });
            match inputs.get(i) {
                Some(t) if exp.is_some() => {
                    let et = exp.unwrap().clone();
                    if matches!(et.kind(), TyKind::Dyn(..)) {
                        // 大きさの決まらない期待型（Box.new の引数が dyn Fn）は推論の手掛かりとしてだけ使う
                        let at = self.check_expr_with(*a, Expect::Has(et));
                        self.coerce(*a, &at, t);
                    } else {
                        self.check_coerce(*a, &et);
                        self.demand_eq(self.span(*a), t, &et);
                    }
                }
                Some(t) if self.borrow_key_var(t).is_some() => {
                    // 借用した形のキーで引く引数（`k: &Q` で `K: Borrow[Q]`。§13.6.1）：`&&String` のように
                    // 参照を重ねた引数は、いちばん内側の型を Q にして参照外しで渡す（`m.get(&k)` で k: &String）
                    let q = self.borrow_key_var(t).unwrap();
                    let at = self.check_expr(*a);
                    let mut inner = self.shallow(&at);
                    let mut layers = 0;
                    while let TyKind::Ref(_, _, x) = inner.kind() {
                        let x = self.shallow(x);
                        inner = x;
                        layers += 1;
                    }
                    let tm = match self.shallow(t).kind() { TyKind::Ref(_, m, _) => *m, _ => Mutbl::Not };
                    if layers >= 2 && tm == Mutbl::Not && self.demand_eq(self.span(*a), &q, &inner) {
                        // &&…X → &X：参照を外してから借用し直す（&**a）
                        for _ in 0..layers {
                            self.add_adjust(*a, Adjust::Deref(None));
                        }
                        self.add_adjust(*a, Adjust::Borrow(Mutbl::Not));
                    } else {
                        self.coerce(*a, &at, t);
                    }
                }
                Some(t) => self.check_coerce(*a, t),
                None => {
                    // 可変長引数の関数項目は関数ポインタにする（C の関数から関数ポインタへの変換と同じ）
                    let t = self.check_expr(*a);
                    let t = self.shallow(&t);
                    if let TyKind::FnDef(d2, substs) = t.kind() {
                        let (d2, substs) = (*d2, substs.clone());
                        if matches!(self.tcx.def(d2).kind, DefKind::Fn | DefKind::AssocFn) {
                            let abi_c = self.tcx.fn_sig(d2).abi_c;
                            if let Some((inputs, output)) = self.fn_def_sig(d2, &substs) {
                                let fp = Ty::new(TyKind::FnPtr(Rc::new(FnPtrSig { inputs, output, abi_c })));
                                self.add_adjust(*a, Adjust::ReifyFnPtr(fp));
                            }
                        }
                    }
                }
            }
        }
    }

    /// 引数の型 `&?Q`（`&mut ?Q`）の ?Q が、未解決の `_: Borrow[?Q]` の義務の Q なら ?Q を返す
    fn borrow_key_var(&mut self, t: &Ty) -> Option<Ty> {
        let t = self.shallow(t);
        let TyKind::Ref(_, _, q) = t.kind() else { return None };
        let q = self.shallow(q);
        let TyKind::Infer(InferTy::Var(v)) = q.kind() else { return None };
        let v = *v;
        let tr = self.tcx.lang("Borrow")?;
        let qs: Vec<Ty> = self
            .pending
            .iter()
            .filter(|o| o.tr.def == tr)
            .filter_map(|o| match o.tr.substs.get(1) { Some(GenericArg::Ty(x)) => Some(x.clone()), _ => None })
            .collect();
        let hit = qs.iter().any(|x| matches!(self.shallow(x).kind(), TyKind::Infer(InferTy::Var(w)) if *w == v));
        if hit { Some(q) } else { None }
    }

    // ---------------- methods ----------------

    /// 自動参照外しの列：(型, そこまでの調整)
    fn autoderef_steps(&mut self, t: &Ty, span: Span) -> Vec<(Ty, Vec<Adjust>)> {
        let mut out = vec![];
        let mut cur = self.structurally_resolve(t, span);
        let mut adj = vec![];
        for _ in 0..8 {
            out.push((cur.clone(), adj.clone()));
            match cur.kind() {
                TyKind::Ref(_, _, inner) => {
                    let inner = inner.clone();
                    adj.push(Adjust::Deref(None));
                    cur = self.shallow(&inner);
                    // 参照の先がまだ推論変数（関連型の値を待つ。`v.get(0)?.1` の `I.Output`）：保留中の義務を解いてみる
                    if matches!(cur.kind(), TyKind::Infer(InferTy::Var(_))) {
                        self.select_where_possible();
                        cur = self.shallow(&inner);
                    }
                }
                TyKind::Adt(..) => match self.overloaded_deref_target(&cur) {
                    Some((target, m)) => {
                        adj.push(Adjust::Deref(Some((m.0, m.1, target.clone()))));
                        cur = self.shallow(&target);
                    }
                    None => break,
                },
                _ => break,
            }
            if matches!(cur.kind(), TyKind::Infer(InferTy::Var(_))) {
                break;
            }
        }
        // 配列はスライスとしても扱う（[N]T → []T）
        if let Some((last, adj)) = out.last().cloned() {
            if let TyKind::Array(e, _) = last.kind() {
                let mut a = adj.clone();
                a.push(Adjust::Borrow(Mutbl::Not));
                a.push(Adjust::Unsize);
                a.push(Adjust::Deref(None));
                out.push((Ty::new(TyKind::Slice(e.clone())), a));
            }
        }
        out
    }

    /// 数値・bool・char への参照は算術演算で自動的に参照を外す
    fn auto_deref_prim(&mut self, e: ExprId, t: &Ty) -> Ty {
        let mut cur = self.shallow(t);
        for _ in 0..4 {
            let TyKind::Ref(_, _, inner) = cur.kind() else { break };
            let inner = self.shallow(inner);
            if inner.is_numeric() || matches!(inner.kind(), TyKind::Bool | TyKind::Char) {
                self.add_adjust(e, Adjust::Deref(None));
                cur = inner;
            } else {
                break;
            }
        }
        cur
    }

    /// メソッドを探す：(メソッド, 代入, 受け手の調整)
    fn lookup_method(&mut self, recv_ty: &Ty, name: &str, span: Span) -> Option<(DefId, Substs, Vec<Adjust>)> {
        self.method_ambig = None;
        let r = self.lookup_method_inner(recv_ty, name, span);
        // 囲む impl のトレイトのメソッドに当たったなら曖昧としない（`impl Display for W { … self.0.fmt(f) }`。
        // Rust でそのトレイトだけを `use` した場合に相当する）
        let own_tr = self.tcx.def(self.owner).parent.and_then(|i| self.tcx.impls.get(&i)).and_then(|d| d.trait_ref.as_ref()).map(|t| t.def);
        if let (Some((a, _)), Some(ot)) = (self.method_ambig, own_tr) {
            if self.tcx.def(a).parent == Some(ot) {
                self.method_ambig = None;
            }
        }
        if let Some((a, b)) = self.method_ambig.take() {
            let ta = self.tcx.def(a).parent.map(|t| self.tcx.def_name(t)).unwrap_or_default();
            let tb = self.tcx.def(b).parent.map(|t| self.tcx.def_name(t)).unwrap_or_default();
            let (t1, t2) = if ta <= tb { (ta, tb) } else { (tb, ta) };
            let ty = self.tcx.ty_str(&self.resolve(recv_ty));
            self.err(
                Diagnostic::error("E2101", "typeck-method-ambiguous")
                    .arg("name", name)
                    .arg("ty", ty)
                    .arg("a", t1)
                    .arg("b", t2)
                    .span(span)
                    .primary_label("typeck-method-ambiguous.label")
                    .note("typeck-method-ambiguous.note"),
            );
        }
        r
    }

    fn lookup_method_inner(&mut self, recv_ty: &Ty, name: &str, span: Span) -> Option<(DefId, Substs, Vec<Adjust>)> {
        let steps = self.autoderef_steps(recv_ty, span);
        let boxd = self.tcx.lang("Box");
        // 引数の数が合わない候補は、後の段に合う候補がなければ使う（引数の数の誤りとして報告される）。
        // `[[1, 2], [3, 4]].concat()` は配列の `concat(other)` ではなくスライスの `concat()` に当たる
        let arity = self.method_arity;
        let fits = |tcx: &Tcx, m: DefId| arity.is_none_or(|n| tcx.fn_sig(m).inputs.len() == n + 1);
        let mut fallback: Option<(DefId, Substs, Vec<Adjust>)> = None;
        macro_rules! found {
            ($r:expr) => {{
                let r: (DefId, Substs, Vec<Adjust>) = $r;
                if fits(self.tcx, r.0) {
                    return Some(r);
                }
                if fallback.is_none() {
                    fallback = Some(r);
                }
            }};
        }
        for (s, adj) in &steps {
            // `self: Box[Self]` のメソッド（§3.2.1）：Box[U] に対しては U のそのメソッドが Box を値で受け取って当たる
            if let TyKind::Adt(d, bs) = s.kind() {
                if Some(*d) == boxd {
                    if let Some(GenericArg::Ty(u)) = bs.first() {
                        let u = self.shallow(u);
                        if let Some((meth, ps)) = self.probe_step(&u, name, &|k| k == SelfKind::Box) {
                            found!((meth, ps, adj.clone()));
                            continue;
                        }
                    }
                }
            }
            // 値渡しの探索：&U に対しては U の &self メソッドがそのまま当たる
            if let TyKind::Ref(_, m, u) = s.kind() {
                let u = self.shallow(u);
                let allow = |k: SelfKind| k == SelfKind::Ref || (*m == Mutbl::Mut && k == SelfKind::RefMut);
                if let Some((meth, ps)) = self.probe_step(&u, name, &allow) {
                    let sk = self.tcx.fn_sig(meth).self_kind.unwrap();
                    let mut adj = adj.clone();
                    if *m == Mutbl::Mut && sk == SelfKind::Ref {
                        adj.push(Adjust::Deref(None));
                        adj.push(Adjust::Borrow(Mutbl::Not));
                    } else if *m == Mutbl::Mut {
                        // 可変参照の再借用
                        adj.push(Adjust::Deref(None));
                        adj.push(Adjust::Borrow(Mutbl::Mut));
                    }
                    found!((meth, ps, adj));
                    continue;
                }
            }
            if let Some((m, parent_substs)) = self.probe_step(s, name, &|k| k != SelfKind::Box) {
                let sk = self.tcx.fn_sig(m).self_kind;
                let mut adj = adj.clone();
                // 配列をスライスとして可変借用するメソッド
                if sk == Some(SelfKind::RefMut) && adj.iter().any(|a| matches!(a, Adjust::Unsize)) {
                    for a in adj.iter_mut() {
                        if let Adjust::Borrow(m) = a {
                            *m = Mutbl::Mut;
                        }
                    }
                }
                match sk {
                    Some(SelfKind::Value) => {}
                    Some(SelfKind::Ref) => adj.push(Adjust::Borrow(Mutbl::Not)),
                    Some(SelfKind::RefMut) => adj.push(Adjust::Borrow(Mutbl::Mut)),
                    Some(SelfKind::Box) | None => return fallback,
                }
                found!((m, parent_substs, adj));
            }
        }
        fallback
    }

    fn probe_step(&mut self, s: &Ty, name: &str, allow: &dyn Fn(SelfKind) -> bool) -> Option<(DefId, Substs)> {
        let ok_kind = |tcx: &Tcx, m: DefId| tcx.fn_sigs.get(&m).and_then(|x| x.self_kind).map(|k| allow(k)).unwrap_or(false);
        // 1. 固有メソッド。型の決まっていない数値リテラルの型は既定の型（i32・f64）として探す（§4.13）
        let s_default = match s.kind() {
            TyKind::Infer(InferTy::Int(_)) => Some(Ty::new(TyKind::Int(IntTy::I32))),
            TyKind::Infer(InferTy::Float(_)) => Some(Ty::new(TyKind::Float(FloatTy::F64))),
            _ => None,
        };
        if let Some(st) = simplify_ty(s_default.as_ref().unwrap_or(s)) {
            let imps = self.tcx.inherent_impls.get(&st).cloned().unwrap_or_default();
            // 同じ名前のメソッドを持つ impl が複数ある（`impl[T: Ord] Range[T]` と `impl Range[f64]` の contains）ときは、
            // 境界が確かに満たされない impl を飛ばす。どれも満たさなければ最初のもの（境界のエラーはそこで報告する。§5.7）
            let mut fallback: Option<(DefId, Substs, InferTables)> = None;
            for imp in imps {
                let Some(m) = self.tcx.impls[&imp].items.get(name).copied() else { continue };
                if !ok_kind(self.tcx, m) {
                    continue;
                }
                let mut probe = self.inf.clone();
                let fresh = self.tcx.fresh_substs_for(&mut probe, imp);
                let ist = subst(&self.tcx.impls[&imp].self_ty, &fresh);
                if probe.unify(&ist, s).is_ok() {
                    let mut bounds_fail = false;
                    for p in self.tcx.all_predicates(imp) {
                        if let Predicate::Trait(ptr) = p {
                            let tr = TraitRef { def: ptr.def, substs: subst_substs(&ptr.substs, &fresh) };
                            let mut chk = probe.clone();
                            if matches!(self.tcx.select(&mut chk, &self.env, &tr), SelectResult::NoImpl) {
                                bounds_fail = true;
                                break;
                            }
                        }
                    }
                    if bounds_fail {
                        if fallback.is_none() {
                            fallback = Some((m, fresh, probe));
                        }
                        continue;
                    }
                    self.inf = probe;
                    return Some((m, fresh));
                }
            }
            if let Some((m, fresh, probe)) = fallback {
                self.inf = probe;
                return Some((m, fresh));
            }
        }
        // 2. トレイトオブジェクト：トレイトと上位トレイトのメソッド
        if let TyKind::Dyn(tr, ds, _, ..) = s.kind() {
            for (m, ts) in self.tcx.dyn_methods(s, *tr, ds) {
                if self.tcx.def(m).name == name && ok_kind(self.tcx, m) {
                    return Some((m, ts));
                }
            }
        }
        // 2. 境界のトレイト（型引数）
        // 同じ段では、値渡しの self を取るメソッドを &self・&mut self より先に選ぶ（Rust と同じ。
        // 例：Range は Eq と Iterator を実装し、`r.eq(x)` は Iterator.eq になる）
        let kind_rank = |tcx: &Tcx, m: DefId| match tcx.fn_sigs.get(&m).and_then(|x| x.self_kind) {
            Some(SelfKind::Value) => 0u8,
            Some(SelfKind::Ref) => 1,
            _ => 2,
        };
        let mut env_preds = self.env.preds.clone();
        // 不透明な型（§8.13）：自身の境界
        if let Some(oe) = self.tcx.opaque_env(s) {
            env_preds.extend(oe.preds);
        }
        let own_tr = self.tcx.def(self.owner).parent.and_then(|i| self.tcx.impls.get(&i)).and_then(|d| d.trait_ref.as_ref()).map(|t| t.def);
        // (self の形の順位, 囲む impl のトレイトでない, メソッド, 引数)。同じ順位で別のトレイトのメソッドにも当たれば曖昧（§5.7.2）
        let mut env_hits: Vec<(u8, bool, DefId, Substs)> = vec![];
        for p in &env_preds {
            if p.self_ty() != *s {
                continue;
            }
            if let Some((_, m)) = self.tcx.traits[&p.def].methods.iter().find(|(n, _)| n == name) {
                if ok_kind(self.tcx, *m) {
                    env_hits.push((kind_rank(self.tcx, *m), Some(p.def) != own_tr, *m, p.substs.clone()));
                }
            }
        }
        env_hits.sort_by_key(|h| (h.0, h.1));
        if let Some((r, _, m, ps)) = env_hits.first().cloned() {
            if let Some(o) = env_hits.iter().find(|h| h.0 == r && h.2 != m) {
                self.method_ambig = Some((m, o.2));
            }
            return Some((m, ps));
        }
        // 3. impl のあるトレイト
        let mut cands: Vec<(DefId, DefId)> = vec![];
        for (tr, td) in &self.tcx.traits {
            if let Some((_, m)) = td.methods.iter().find(|(n, _)| n == name) {
                if ok_kind(self.tcx, *m) {
                    cands.push((*tr, *m));
                }
            }
        }
        let own_tr = self.tcx.def(self.owner).parent.and_then(|i| self.tcx.impls.get(&i)).and_then(|d| d.trait_ref.as_ref()).map(|t| t.def);
        cands.sort_by_key(|(tr, m)| (kind_rank(self.tcx, *m), Some(*tr) != own_tr, *tr, *m));
        let mut ambiguous_hit: Option<(DefId, Substs, InferTables)> = None;
        // 受け手の形が同じなら、具体的な型への実装を、型引数への包括実装（`impl[T: Display] ToString for T`）
        // より先に選ぶ（§5.7）。包括実装しか当たらなければ、その最初のもの
        let mut blanket_hit: Option<(u8, DefId, Substs, InferTables)> = None;
        let mut concrete_hit: Option<(u8, DefId, Substs, InferTables)> = None;
        let mut concrete_other: Option<DefId> = None;
        let mut ambiguous_rank = 0u8;
        let mut ambiguous_other: Option<DefId> = None;
        for (tr, m) in cands {
            let rank = kind_rank(self.tcx, m);
            if let Some(b) = &blanket_hit {
                if rank > b.0 {
                    break;
                }
            }
            if let Some(c) = &concrete_hit {
                if rank > c.0 {
                    break;
                }
            }
            let mut probe = self.inf.clone();
            let fresh = self.tcx.fresh_substs_for(&mut probe, tr);
            let mut v = fresh.to_vec();
            v[0] = GenericArg::Ty(s.clone());
            let trf = TraitRef { def: tr, substs: v.into() };
            match self.tcx.select(&mut probe, &self.env, &trf) {
                SelectResult::Ok(sel) => {
                    let blanket = matches!(&sel, crate::typeck::traits::Selection::Impl(i, _) if self.tcx.impls.get(i).map_or(false, |d| matches!(d.self_ty.kind(), TyKind::Param(..))));
                    if blanket {
                        if blanket_hit.is_none() {
                            blanket_hit = Some((rank, m, trf.substs, probe));
                        }
                        continue;
                    }
                    // 同じ self の形の候補のうち、具体的な型への実装を持つ別のトレイトにも当たれば曖昧（§5.7.2）
                    if concrete_hit.is_none() {
                        concrete_hit = Some((rank, m, trf.substs, probe));
                    } else if concrete_hit.as_ref().map_or(false, |h| h.0 == rank && h.1 != m) && concrete_other.is_none() {
                        concrete_other = Some(m);
                    }
                    continue;
                }
                SelectResult::Ambiguous => {
                    if ambiguous_hit.is_none() {
                        ambiguous_hit = Some((m, trf.substs.clone(), probe));
                        ambiguous_rank = rank;
                    } else if ambiguous_rank == rank && ambiguous_other.is_none() && ambiguous_hit.as_ref().map_or(false, |h| h.0 != m) {
                        ambiguous_other = Some(m);
                    }
                }
                SelectResult::NoImpl => {}
            }
        }
        if let Some((_, m, substs, probe)) = concrete_hit {
            if let Some(mo) = concrete_other {
                self.method_ambig = Some((m, mo));
            }
            self.inf = probe;
            return Some((m, substs));
        }
        if let Some((_, m, substs, probe)) = blanket_hit {
            self.inf = probe;
            return Some((m, substs));
        }
        if let Some((m, substs, probe)) = ambiguous_hit {
            if let Some(mo) = ambiguous_other {
                self.method_ambig = Some((m, mo));
            }
            // 整数リテラルなどで未確定：保留して進める
            self.inf = probe;
            let tr = self.tcx.def(m).parent.unwrap();
            self.register(TraitRef { def: tr, substs: substs.clone() }, Span::DUMMY);
            return Some((m, substs));
        }
        None
    }

    fn check_method_call(&mut self, e: ExprId, recv: ExprId, name: &tsr_syntax::ast::Ident, ga: Option<&Vec<hir::GenericArgHir>>, args: &[ExprId]) -> Ty {
        let rt = self.check_expr(recv);
        let span = self.span(e);
        // 受け手の型がまだ決まっていなければ（`copied()` の要素型など）、保留中の義務を解いてから探す
        let mut peel = self.shallow(&rt);
        while let TyKind::Ref(_, _, u) = peel.kind() {
            peel = self.shallow(u);
        }
        // 中に推論変数が残っていても（`collect[Vec[_]]()` の `Vec[?T]`）、先に解く。要素型によって選ぶ実装が変わる
        // メソッド（`[]String.join` と `[]Vec[T].join`）を、決まる前に誤って選ばないように
        if matches!(peel.kind(), TyKind::Infer(InferTy::Var(_))) || self.resolve(&rt).has_infer() {
            self.select_where_possible();
        }
        let rts = self.shallow(&rt);
        if rts.is_error() {
            for a in args {
                self.check_expr(*a);
            }
            return Ty::error();
        }
        self.method_arity = Some(args.len());
        let found = self.lookup_method(&rt, &name.name, name.span);
        self.method_arity = None;
        let Some((m, parent_substs, adj)) = found else {
            for a in args {
                self.check_expr(*a);
            }
            let rts = self.resolve(&rt);
            if rts.has_error() {
                return Ty::error();
            }
            let mut d = Diagnostic::error("E2036", "typeck-no-method")
                .arg("name", &name.name)
                .arg("ty", self.tcx.ty_str(&rts))
                .span(name.span)
                .primary_label("typeck-no-method.label");
            // フィールドなら () を外す案内
            if let TyKind::Adt(a, _) = rts.kind() {
                if self.tcx.adt(*a).variants[0].fields.iter().any(|f| f.name == name.name) && !self.tcx.adt(*a).is_enum {
                    d = d.note("typeck-no-method.is-field");
                }
            }
            self.err(d);
            return Ty::error();
        };
        self.check_visibility(m, name.span);
        let substs = self.own_substs_with(m, &parent_substs, ga, span);
        self.register_predicates(m, &substs, span);
        let Some((inputs, output)) = self.fn_def_sig(m, &substs) else { return Ty::error() };
        if self.tcx.fn_sig(m).is_unsafe && self.in_unsafe == 0 {
            self.err(Diagnostic::error("E5001", "unsafe-call-requires-unsafe").arg("name", self.tcx.def_name(m)).span(span));
        }
        // 受け手
        let mut adjusted = rt.clone();
        for a in &adj {
            adjusted = apply_adjust_ty(&self.shallow(&adjusted), a);
        }
        if let Some(Adjust::Borrow(Mutbl::Mut)) = adj.last() {
            self.check_place_mutability_soft(recv);
        }
        for a in adj {
            self.add_adjust(recv, a);
        }
        if let Some(first) = inputs.first() {
            self.demand_eq(self.span(recv), first, &adjusted);
        }
        self.res.callees.insert(e, (m, substs));
        // Scope.spawn に直接渡したクロージャ：受け手の局所変数（`s.spawn(…)` の s）を記録する（§7.12.9）
        if self.tcx.is_lang(m, "thread_scope_spawn") {
            if let hir::ExprKind::Local(l) = self.body.expr(recv).kind {
                for a in args {
                    self.res.spawn_closures.insert(*a, l);
                }
            }
        }
        self.check_args(span, &inputs[1.min(inputs.len())..], args, false, m);
        output
    }

    // ---------------- fields ----------------

    fn check_field(&mut self, e: ExprId, base: ExprId, name: &tsr_syntax::ast::Ident) -> Ty {
        let bt = self.check_expr(base);
        if self.shallow(&bt).is_error() {
            return Ty::error();
        }
        let steps = self.autoderef_steps(&bt, self.span(base));
        for (s, adj) in steps {
            if let TyKind::Adt(d, substs) = s.kind() {
                let adt = self.tcx.adt(*d);
                if adt.is_enum {
                    continue;
                }
                if let Some(i) = adt.variants[0].fields.iter().position(|f| f.name == name.name) {
                    let f = &adt.variants[0].fields[i];
                    let from = self.tcx.def(self.owner).module;
                    if !self.tcx.vis_allows(f.is_pub, f.pkg_only, self.tcx.def(*d).module, from) {
                        self.err(
                            Diagnostic::error("E1020", "resolve-private-field")
                                .arg("name", &name.name)
                                .arg("ty", self.tcx.def_name(*d))
                                .span(name.span)
                                .notes_if(f.is_pub && f.pkg_only, "resolve-private-field.package"),
                        );
                    }
                    // 共用体のフィールドを読む（参照を取る・複合代入を含む）には unsafe が要る。どのフィールドが
                    // 有効かはコンパイラには分からない（§3.4a）。代入の左辺に直接書いた書込みは安全
                    if adt.is_union && self.in_unsafe == 0 && !self.union_writes.contains(&e) {
                        self.err(
                            Diagnostic::error("E5007", "unsafe-union-read")
                                .arg("name", &name.name)
                                .span(self.span(e))
                                .fix(self.span(e), format!("unsafe {{ {} }}", self.tcx.sm.snippet(self.span(e))), "unsafe-call-requires-unsafe.fix"),
                        );
                    }
                    for a in adj {
                        self.add_adjust(base, a);
                    }
                    self.res.field_idx.insert(e, i);
                    let ft = erase_regions(&subst(&f.ty, substs));
                    return self.normalize(&ft);
                }
            }
        }
        let bts = self.resolve(&bt);
        let mut d = Diagnostic::error("E2022", "typeck-no-field")
            .arg("name", &name.name)
            .arg("ty", self.tcx.ty_str(&bts))
            .span(name.span)
            .primary_label("typeck-no-field.label");
        if let TyKind::Adt(a, _) = bts.kind() {
            let names: Vec<String> = self.tcx.adt(*a).variants[0].fields.iter().map(|f| f.name.clone()).collect();
            if let Some(h) = crate::resolve::best_match(&name.name, names.iter().map(|s| s.as_str())) {
                d = d.arg("suggestion", &h).fix(name.span, &h, "resolve-did-you-mean");
            }
        }
        self.err(d);
        Ty::error()
    }

    fn check_tuple_field(&mut self, e: ExprId, base: ExprId, idx: u32) -> Ty {
        let bt = self.check_expr(base);
        if self.shallow(&bt).is_error() {
            return Ty::error();
        }
        let steps = self.autoderef_steps(&bt, self.span(base));
        for (s, adj) in steps {
            let ft = match s.kind() {
                TyKind::Tuple(v) => v.get(idx as usize).cloned(),
                TyKind::Adt(d, substs) => {
                    let adt = self.tcx.adt(*d);
                    if !adt.is_enum && adt.variants[0].ctor == CtorKind::Tuple {
                        adt.variants[0].fields.get(idx as usize).map(|f| erase_regions(&subst(&f.ty, substs)))
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(ft) = ft {
                for a in adj {
                    self.add_adjust(base, a);
                }
                self.res.field_idx.insert(e, idx as usize);
                return self.normalize(&ft);
            }
        }
        let bts = self.resolve(&bt);
        self.err(
            Diagnostic::error("E2022", "typeck-no-field")
                .arg("name", idx)
                .arg("ty", self.tcx.ty_str(&bts))
                .span(self.span(e)),
        );
        Ty::error()
    }

    fn check_index(&mut self, e: ExprId, base: ExprId, idx: ExprId) -> Ty {
        let bt = self.check_expr(base);
        let it = self.check_expr(idx);
        if self.shallow(&bt).is_error() {
            return Ty::error();
        }
        let steps = self.autoderef_steps(&bt, self.span(base));
        let its = self.shallow(&it);
        let idx_is_int = its.is_integral();
        for (s, adj) in steps.iter() {
            match s.kind() {
                TyKind::Array(el, _) | TyKind::Slice(el) if idx_is_int => {
                    self.demand_eq(self.span(idx), &Ty::usize(), &it);
                    for a in adj.clone() {
                        self.add_adjust(base, a);
                    }
                    return el.clone();
                }
                _ => {}
            }
            // Index トレイト
            if let Some(index_tr) = self.tcx.lang("Index") {
                let trf = TraitRef { def: index_tr, substs: vec![GenericArg::Ty(s.clone()), GenericArg::Ty(it.clone())].into() };
                let mut probe = self.inf.clone();
                let sel = self.tcx.select(&mut probe, &self.env, &trf);
                // 添字の型がまだ決まらず（`m[&1]` の整数・`grid[&(x, y)]` の組）に候補を1つに絞れないときは、
                // 義務として残して後の推論で決める（メソッド呼出しの `m.get(&1)` と同じ。§5.4.6）
                let deferred = matches!(sel, SelectResult::Ambiguous) && self.resolve(&it).has_infer() && !matches!(self.shallow(s).kind(), TyKind::Infer(_));
                if matches!(sel, SelectResult::Ok(_)) || deferred {
                    if deferred {
                        self.register(trf.clone(), self.span(e));
                    } else {
                        self.inf = probe;
                    }
                    for a in adj.clone() {
                        self.add_adjust(base, a);
                    }
                    let td = &self.tcx.traits[&index_tr];
                    let m = td.methods.iter().find(|(n, _)| n == "index").map(|x| x.1).unwrap();
                    let out_def = td.assoc_tys.iter().find(|(n, _)| n == "Output").map(|x| x.1).unwrap();
                    let out = self.normalize(&Ty::new(TyKind::Projection(index_tr, trf.substs.clone(), out_def)));
                    let index_mut = self.tcx.lang("IndexMut").and_then(|im| {
                        let trm = TraitRef { def: im, substs: trf.substs.clone() };
                        let mut p2 = self.inf.clone();
                        match self.tcx.select(&mut p2, &self.env, &trm) {
                            r if matches!(r, SelectResult::Ok(_)) || (deferred && matches!(r, SelectResult::Ambiguous)) => {
                                let mm = self.tcx.traits[&im].methods.iter().find(|(n, _)| n == "index_mut").map(|x| x.1)?;
                                Some((mm, trm.substs))
                            }
                            _ => None,
                        }
                    });
                    self.res.index_overloads.insert(e, IndexOverload { index: (m, trf.substs), index_mut });
                    return out;
                }
            }
        }
        let bts = self.resolve(&bt);
        let mut d = Diagnostic::error("E2017", "typeck-cannot-index")
            .arg("ty", self.tcx.ty_str(&bts))
            .arg("idx", self.ty_str(&it))
            .span(self.span(e));
        // 文字列を整数で添字アクセスした：バイト位置の範囲か、文字・バイトのメソッドを案内する（§13.5）
        let mut base = bts.clone();
        while let TyKind::Ref(_, _, x) = base.kind() {
            base = x.clone();
        }
        let is_string = matches!(base.kind(), TyKind::Str) || matches!(base.kind(), TyKind::Adt(d, _) if Some(*d) == self.tcx.lang("String"));
        let it_r = self.resolve(&it);
        if is_string && (matches!(it_r.kind(), TyKind::Int(_)) || self.inf.var_kind(&it_r) == Some(VarKind::Int)) {
            d = d.note("typeck-cannot-index.str");
        }
        // 値引数を持つ関数に、コンパイル時に決まらない式を値引数として書いた（§8.1）
        if let TyKind::FnDef(fd, _) = base.kind() {
            if self.tcx.generics_of(*fd).params.iter().any(|p| matches!(p.kind, GenericParamKind::Const(_))) {
                d = d.note("typeck-cannot-index.comptime");
            }
        }
        self.err(d);
        Ty::error()
    }

    fn is_place_expr(&self, e: ExprId) -> bool {
        match &self.body.expr(e).kind {
            ExprKind::Local(_) | ExprKind::Field(..) | ExprKind::TupleField(..) | ExprKind::Index(..) => true,
            ExprKind::Unary(UnOp::Deref, _) => true,
            ExprKind::Path { res: Res::Def(d), .. } => self.tcx.def(*d).kind == DefKind::Static,
            ExprKind::Error => true,
            _ => false,
        }
    }

    fn check_place_mutability(&mut self, _e: ExprId) {
        // 可変性の検査は借用検査で行う（MIR上の位置で判定するため）
    }
    fn check_place_mutability_soft(&mut self, _e: ExprId) {}

    // ---------------- operators ----------------

    fn check_unary(&mut self, e: ExprId, op: UnOp, x: ExprId, expect: &Expect) -> Ty {
        match op {
            UnOp::Neg => {
                if let ExprKind::Lit(l @ (Lit::Int(..) | Lit::Float(..))) = &self.body.expr(x).kind {
                    let l = l.clone();
                    let t = self.check_lit(x, &l, true, expect);
                    // 負のリテラルとして範囲検査するため、元の正の登録を除く
                    if let Some(pos) = self.int_lits.iter().rposition(|(id, _, _)| *id == x) {
                        self.int_lits[pos].2 = true;
                    }
                    self.res.expr_tys[x as usize] = t.clone();
                    self.check_neg_type(e, &t);
                    return t;
                }
                let t0 = self.check_expr_with(x, expect.clone());
                let t = self.auto_deref_prim(x, &t0);
                self.check_neg_type(e, &t).unwrap_or(t)
            }
            UnOp::Not => {
                let t0 = self.check_expr_with(x, expect.clone());
                let t = self.auto_deref_prim(x, &t0);
                let s = self.shallow(&t);
                match s.kind() {
                    TyKind::Bool | TyKind::Int(_) | TyKind::Infer(InferTy::Int(_)) | TyKind::Error => t,
                    // 演算子のトレイト Not（§8.7）
                    _ if self.is_overloadable(&s) => match self.lookup_unary_trait("Not", "not", &s, self.span(e)) {
                        Some((k, out)) => {
                            self.res.op_kinds.insert(e, k);
                            out
                        }
                        None => Ty::error(),
                    },
                    _ => {
                        self.err(Diagnostic::error("E2025", "typeck-unop-unsupported").arg("op", "!").arg("ty", self.ty_str(&s)).span(self.span(e)));
                        t
                    }
                }
            }
            UnOp::Deref => {
                let t = self.check_expr(x);
                let s = self.structurally_resolve(&t, self.span(x));
                match s.kind() {
                    TyKind::Ref(_, _, i) => i.clone(),
                    TyKind::Ptr(_, i) => {
                        if self.in_unsafe == 0 {
                            self.err(
                                Diagnostic::error("E5002", "unsafe-deref-raw")
                                    .span(self.span(e))
                                    .fix(self.span(e), format!("unsafe {{ {} }}", self.tcx.sm.snippet(self.span(e))), "unsafe-call-requires-unsafe.fix"),
                            );
                        }
                        i.clone()
                    }
                    TyKind::Error => Ty::error(),
                    _ => match self.overloaded_deref_target(&s) {
                        Some((target, m)) => {
                            self.res.deref_overloads.insert(e, m);
                            target
                        }
                        None => {
                            self.err(Diagnostic::error("E2025", "typeck-unop-unsupported").arg("op", "*").arg("ty", self.ty_str(&s)).span(self.span(e)));
                            Ty::error()
                        }
                    },
                }
            }
        }
    }

    /// 単項の `-` の型検査。演算子のトレイト Neg を使ったときはその Output を返す
    fn check_neg_type(&mut self, e: ExprId, t: &Ty) -> Option<Ty> {
        let s = self.shallow(t);
        match s.kind() {
            TyKind::Int(i) if !i.signed() => {
                self.err(Diagnostic::error("E2004", "typeck-neg-unsigned").arg("ty", i.name()).span(self.span(e)));
            }
            TyKind::Int(_) | TyKind::Float(_) | TyKind::Infer(InferTy::Int(_) | InferTy::Float(_)) | TyKind::Error => {}
            _ if self.is_overloadable(&s) => {
                let (k, out) = self.lookup_unary_trait("Neg", "neg", &s, self.span(e))?;
                self.res.op_kinds.insert(e, k);
                return Some(out);
            }
            _ => self.err(Diagnostic::error("E2025", "typeck-unop-unsupported").arg("op", "-").arg("ty", self.ty_str(&s)).span(self.span(e))),
        }
        None
    }

    /// トレイトの関連型 Output の射影を正規化する
    fn op_output(&mut self, tr: DefId, substs: &Substs) -> Ty {
        match self.tcx.traits[&tr].assoc_tys.iter().find(|(n, _)| n == "Output").map(|x| x.1) {
            Some(od) => self.normalize(&Ty::new(TyKind::Projection(tr, substs.clone(), od))),
            None => Ty::unit(),
        }
    }

    fn lookup_unary_trait(&mut self, tr_name: &str, m_name: &str, t: &Ty, span: Span) -> Option<(OpKind, Ty)> {
        let tr = self.tcx.lang(tr_name)?;
        let trf = TraitRef { def: tr, substs: vec![GenericArg::Ty(t.clone())].into() };
        match self.tcx.select(&mut self.inf, &self.env, &trf) {
            SelectResult::Ok(_) => {
                let m = self.tcx.traits[&tr].methods.iter().find(|(n, _)| n == m_name)?.1;
                let out = self.op_output(tr, &trf.substs);
                Some((OpKind::Overloaded { method: m, substs: trf.substs, by_ref: false, negate: false }, out))
            }
            _ => {
                let sym = if tr_name == "Not" { "!" } else { "-" };
                self.err(Diagnostic::error("E2025", "typeck-unop-unsupported").arg("op", sym).arg("ty", self.ty_str(t)).span(span));
                None
            }
        }
    }

    fn check_builtin_arith(&mut self, _e: ExprId, op: BinOp, t: &Ty, span: Span) {
        let s = self.shallow(t);
        let ok = match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => s.is_numeric(),
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => s.is_integral() || matches!(s.kind(), TyKind::Bool),
            BinOp::Shl | BinOp::Shr => s.is_integral(),
            _ => true,
        };
        if !ok && !s.is_error() {
            self.err(Diagnostic::error("E2025", "typeck-binop-unsupported").arg("op", op.symbol()).arg("ty", self.ty_str(&s)).span(span));
        }
    }

    fn op_trait_name(op: BinOp) -> Option<(&'static str, &'static str)> {
        Some(match op {
            BinOp::Add => ("Add", "add"),
            BinOp::Sub => ("Sub", "sub"),
            BinOp::Mul => ("Mul", "mul"),
            BinOp::Div => ("Div", "div"),
            BinOp::Rem => ("Rem", "rem"),
            BinOp::BitAnd => ("BitAnd", "bitand"),
            BinOp::BitOr => ("BitOr", "bitor"),
            BinOp::BitXor => ("BitXor", "bitxor"),
            BinOp::Shl => ("Shl", "shl"),
            BinOp::Shr => ("Shr", "shr"),
            _ => return None,
        })
    }

    /// 演算子のトレイト `Op[Rhs]`（§8.7）を左辺の型 lt・右辺の型 rt で選ぶ。(呼出し, Output) を返す。
    /// assign なら複合代入のトレイト `OpAssign[Rhs]` を選ぶ（Output は ()）
    fn lookup_op_trait(&mut self, op: BinOp, lt: &Ty, rt: &Ty, span: Span, assign: bool) -> Option<(OpKind, Ty)> {
        let (tn, mn) = Self::op_trait_name(op)?;
        let (tn, mn) = if assign { (format!("{tn}Assign"), format!("{mn}_assign")) } else { (tn.to_string(), mn.to_string()) };
        let tr = self.tcx.lang(&tn)?;
        let trf = TraitRef { def: tr, substs: vec![GenericArg::Ty(lt.clone()), GenericArg::Ty(rt.clone())].into() };
        let mut probe = self.inf.clone();
        match self.tcx.select(&mut probe, &self.env, &trf) {
            SelectResult::Ok(_) => self.inf = probe,
            // 右辺が型の決まっていないリテラルなど：義務として残し、後で決める
            SelectResult::Ambiguous => self.register(trf.clone(), span),
            _ => return None,
        }
        let m = self.tcx.traits[&tr].methods.iter().find(|(n, _)| *n == mn)?.1;
        let out = if assign { Ty::unit() } else { self.op_output(tr, &trf.substs) };
        Some((OpKind::Overloaded { method: m, substs: trf.substs, by_ref: assign, negate: false }, out))
    }

    /// 演算子のトレイトを探し、右辺の型 rt では見つからず rt が参照なら、右辺を参照外し（組込みの `*`・Deref・配列 → スライス）
    /// した先 U の `&U` で探し直す（`String + &String` → `Add[&str]`。§8.7）。見つかれば右辺 b に調整を付ける
    fn lookup_op_trait_coerced(&mut self, op: BinOp, lt: &Ty, b: ExprId, rt: &Ty, span: Span, assign: bool) -> Option<(OpKind, Ty)> {
        if let Some(r) = self.lookup_op_trait(op, lt, rt, span, assign) {
            return Some(r);
        }
        let rs = self.shallow(rt);
        if !matches!(rs.kind(), TyKind::Ref(..)) || lt.has_error() || rs.has_error() {
            return None;
        }
        let (tn, _) = Self::op_trait_name(op)?;
        let tn = if assign { format!("{tn}Assign") } else { tn.to_string() };
        let tr = self.tcx.lang(&tn)?;
        for (u, adj) in self.autoderef_steps(&rs, span).into_iter().skip(1) {
            let u = self.shallow(&u);
            if matches!(u.kind(), TyKind::Ref(..) | TyKind::Infer(InferTy::Var(_))) {
                continue;
            }
            let cand = Ty::mk_ref(Region::Erased, Mutbl::Not, u);
            let trf = TraitRef { def: tr, substs: vec![GenericArg::Ty(lt.clone()), GenericArg::Ty(cand.clone())].into() };
            let mut probe = self.inf.clone();
            if !matches!(self.tcx.select(&mut probe, &self.env, &trf), SelectResult::Ok(_)) {
                continue;
            }
            let r = self.lookup_op_trait(op, lt, &cand, span, assign)?;
            for x in adj {
                self.add_adjust(b, x);
            }
            self.add_adjust(b, Adjust::Borrow(Mutbl::Not));
            return Some(r);
        }
        None
    }

    /// 演算子のトレイトが見つからない二項演算の誤り
    fn binop_unsupported(&mut self, op: BinOp, assign: bool, lt: &Ty, rt: &Ty, span: Span) {
        let rs = self.resolve(rt);
        let ls = self.resolve(lt);
        if ls.has_error() || rs.has_error() {
            return;
        }
        let sym = if assign { format!("{}=", op.symbol()) } else { op.symbol().to_string() };
        let mut d = Diagnostic::error("E2025", "typeck-binop-unsupported").arg("op", sym).arg("ty", self.ty_str(&ls)).span(span);
        if ls != rs && !matches!(rs.kind(), TyKind::Infer(_)) {
            let tn = Self::op_trait_name(op).map(|x| x.0).unwrap_or("Add");
            let tn = if assign { format!("{tn}Assign") } else { tn.to_string() };
            d = d.arg("rhs", self.ty_str(&rs)).arg("trait", tn).note("typeck-binop-unsupported.rhs");
        }
        self.err(d);
    }

    /// 演算子のトレイトで扱う型（ユーザー定義の型・型引数など）か
    fn is_overloadable(&self, t: &Ty) -> bool {
        match t.kind() {
            TyKind::Adt(..) | TyKind::Param(..) | TyKind::Opaque(..) | TyKind::Projection(..) | TyKind::Dyn(..) => true,
            // 参照型への実装（`impl Add for &V`。§8.7）：参照の先がユーザー定義の型など
            TyKind::Ref(_, _, inner) => self.is_overloadable(&self.inf.shallow(inner)),
            _ => false,
        }
    }

    /// 比較の両辺の型が（参照を同じ深さだけ外しても）一致しないとき、両辺をそれぞれ参照外し
    /// （組込みの `*` と Deref、配列 → スライス）して同じ型にそろえる。そろえた型と両辺の調整を返す。
    /// 片側の型が推論中なら何もしない（従来どおり両辺を同じ型として推論する）。
    fn unify_cmp_operands(&mut self, lt: &Ty, rt: &Ty, l: &Ty, r: &Ty, span: Span) -> Option<(Ty, Vec<Adjust>, Vec<Adjust>)> {
        let unresolved = |t: &Ty| matches!(t.kind(), TyKind::Infer(InferTy::Var(_)) | TyKind::Error);
        if unresolved(l) || unresolved(r) || l.has_error() || r.has_error() {
            return None;
        }
        let mut probe = self.inf.clone();
        if probe.unify(l, r).is_ok() {
            return None;
        }
        let sa = self.autoderef_steps(lt, span);
        let sb = self.autoderef_steps(rt, span);
        // 調整の少ない組を優先する
        let mut pairs: Vec<(usize, usize)> = (0..sa.len()).flat_map(|i| (0..sb.len()).map(move |j| (i, j))).collect();
        pairs.sort_by_key(|&(i, j)| (sa[i].1.len() + sb[j].1.len(), i.max(j)));
        for (i, j) in pairs {
            let (ta, tb) = (self.shallow(&sa[i].0), self.shallow(&sb[j].0));
            if matches!(ta.kind(), TyKind::Ref(..)) || matches!(tb.kind(), TyKind::Ref(..)) || unresolved(&ta) || unresolved(&tb) {
                continue;
            }
            let mut probe = self.inf.clone();
            if probe.unify(&ta, &tb).is_ok() {
                self.inf = probe;
                return Some((ta, sa[i].1.clone(), sb[j].1.clone()));
            }
        }
        None
    }

    /// 両辺を `t` の場所にそろえたあとの比較：Eq / Ord のメソッドを参照で呼ぶ
    fn cmp_via_trait(&mut self, e: ExprId, op: BinOp, t: &Ty, span: Span) -> Ty {
        let (tn, mn, negate) = match op {
            BinOp::Eq => ("Eq", "eq", false),
            BinOp::Ne => ("Eq", "eq", true),
            BinOp::Lt => ("Ord", "lt", false),
            BinOp::Le => ("Ord", "le", false),
            BinOp::Gt => ("Ord", "gt", false),
            _ => ("Ord", "ge", false),
        };
        let Some(tr) = self.tcx.lang(tn) else { return Ty::bool() };
        let t = self.resolve(t);
        let trf = TraitRef { def: tr, substs: vec![GenericArg::Ty(t)].into() };
        let m = self.tcx.traits[&tr].methods.iter().find(|(n, _)| *n == mn).map(|x| x.1).unwrap();
        self.register(trf.clone(), span);
        self.res.op_kinds.insert(e, OpKind::Overloaded { method: m, substs: trf.substs, by_ref: true, negate });
        Ty::bool()
    }

    fn check_binary(&mut self, e: ExprId, op: BinOp, a: ExprId, b: ExprId, expect: &Expect) -> Ty {
        let span = self.span(e);
        match op {
            BinOp::And | BinOp::Or => {
                self.check_has_type(a, &Ty::bool());
                let d = self.diverges;
                self.check_has_type(b, &Ty::bool());
                self.diverges = d;
                Ty::bool()
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let lt = self.check_expr(a);
                let rt = self.check_expr_with(b, Expect::Has(lt.clone()));
                // 参照同士はその先を比較する
                let mut l = self.shallow(&lt);
                let mut r = self.shallow(&rt);
                let mut depth = 0;
                while let (TyKind::Ref(_, _, li), TyKind::Ref(_, _, ri)) = (l.kind(), r.kind()) {
                    let (li, ri) = (li.clone(), ri.clone());
                    l = self.shallow(&li);
                    r = self.shallow(&ri);
                    depth += 1;
                }
                // 型が違う（String と &str、Vec[T] と []T など）：両辺を参照外しして同じ型にそろえる（§6.6）
                if let Some((t, adj_a, adj_b)) = self.unify_cmp_operands(&lt, &rt, &l, &r, span) {
                    for x in adj_a {
                        self.add_adjust(a, x);
                    }
                    for x in adj_b {
                        self.add_adjust(b, x);
                    }
                    return self.cmp_via_trait(e, op, &t, span);
                }
                let builtin = matches!(
                    l.kind(),
                    TyKind::Bool | TyKind::Char | TyKind::Int(_) | TyKind::Float(_) | TyKind::Ptr(..) | TyKind::Infer(InferTy::Int(_) | InferTy::Float(_)) | TyKind::Error
                ) || l.is_unit();
                if builtin && depth == 0 {
                    self.demand_eq(span, &l, &r);
                    return Ty::bool();
                }
                self.demand_eq(span, &l, &r);
                // Eq / Ord トレイト（引数は参照で渡す）
                let (tn, mn, negate) = match op {
                    BinOp::Eq => ("Eq", "eq", false),
                    BinOp::Ne => ("Eq", "eq", true),
                    BinOp::Lt => ("Ord", "lt", false),
                    BinOp::Le => ("Ord", "le", false),
                    BinOp::Gt => ("Ord", "gt", false),
                    _ => ("Ord", "ge", false),
                };
                let Some(tr) = self.tcx.lang(tn) else { return Ty::bool() };
                let l = self.resolve(&l);
                let trf = TraitRef { def: tr, substs: vec![GenericArg::Ty(l.clone())].into() };
                let m = self.tcx.traits[&tr].methods.iter().find(|(n, _)| *n == mn).map(|x| x.1).unwrap();
                self.register(trf.clone(), span);
                self.res.op_kinds.insert(e, OpKind::Overloaded { method: m, substs: trf.substs, by_ref: true, negate });
                // 参照の深さ分だけ参照外しの調整を付ける
                for _ in 0..depth {
                    self.add_adjust(a, Adjust::Deref(None));
                    self.add_adjust(b, Adjust::Deref(None));
                }
                Ty::bool()
            }
            _ => {
                let mut lt0 = self.check_expr_with(a, expect.clone());
                if matches!(self.shallow(&lt0).kind(), TyKind::Infer(InferTy::Var(_))) {
                    // 左辺の型がまだ決まっていない（関連型の具体化を待つ。`a.await + b` など）：保留中の義務を解いてみる
                    self.select_where_possible();
                    lt0 = self.resolve(&lt0);
                }
                let lt = self.auto_deref_prim(a, &lt0);
                let ls = self.shallow(&lt);
                let shift = matches!(op, BinOp::Shl | BinOp::Shr);
                // 演算子のトレイト（§8.7）：左辺がユーザー定義の型・型引数など
                if self.is_overloadable(&ls) {
                    let rt0 = self.check_expr_with(b, Expect::Has(lt.clone()));
                    let rt = self.auto_deref_prim(b, &rt0);
                    return match self.lookup_op_trait_coerced(op, &ls, b, &rt, span, false) {
                        Some((k, out)) => {
                            self.res.op_kinds.insert(e, k);
                            out
                        }
                        None => {
                            self.binop_unsupported(op, false, &ls, &rt, span);
                            Ty::error()
                        }
                    };
                }
                let rt0 = if shift { self.check_expr(b) } else { self.check_expr_with(b, Expect::Has(lt.clone())) };
                if matches!(self.shallow(&rt0).kind(), TyKind::Infer(InferTy::Var(_))) {
                    self.select_where_possible();
                }
                let rt = self.auto_deref_prim(b, &rt0);
                let rs = self.shallow(&rt);
                // 左辺がプリミティブ型で右辺がユーザー定義の型（`2.0 * v`）：左辺の型の実装を探す
                if self.is_overloadable(&rs) && !ls.is_error() {
                    return match self.lookup_op_trait(op, &ls, &rs, span, false) {
                        Some((k, out)) => {
                            self.res.op_kinds.insert(e, k);
                            out
                        }
                        None => {
                            self.binop_unsupported(op, false, &ls, &rs, span);
                            Ty::error()
                        }
                    };
                }
                if shift {
                    if !ls.is_integral() && !ls.is_error() || !rs.is_integral() && !rs.is_error() {
                        self.err(Diagnostic::error("E2025", "typeck-binop-unsupported").arg("op", op.symbol()).arg("ty", self.ty_str(&ls)).span(span));
                    }
                    return lt;
                }
                self.demand_eq(self.span(b), &lt, &rt);
                self.check_builtin_arith(e, op, &lt, span);
                lt
            }
        }
    }

    // ---------------- blocks ----------------

    fn check_block(&mut self, e: ExprId, stmts: &[Stmt], tail: Option<ExprId>, unsafe_: bool, expect: &Expect) -> Ty {
        if unsafe_ {
            self.in_unsafe += 1;
            if self.comptime_floor.is_some() {
                self.err(Diagnostic::error("E4003", "comptime-unsafe").span(self.span(e)));
            }
        }
        let saved_div = self.diverges;
        self.diverges = false;
        for s in stmts {
            match s {
                Stmt::Let { pat, ty, init, span } => {
                    let t = match ty {
                        Some(t) => self.instantiate_holes(t),
                        None => self.inf.new_var(),
                    };
                    if let Some(i) = init {
                        if ty.is_some() {
                            self.check_coerce(*i, &t);
                        } else {
                            let it = self.check_expr(*i);
                            let its = self.shallow(&it);
                            if its.is_never() {
                                self.add_adjust(*i, Adjust::NeverToAny);
                            } else {
                                self.demand_eq(*span, &t, &it);
                            }
                        }
                    }
                    self.check_pat(*pat, &t, BindingMode::ByValue);
                    self.check_irrefutable(*pat);
                }
                Stmt::Expr { expr, .. } => {
                    let t = self.check_expr(*expr);
                    self.check_must_use(*expr, &t);
                }
            }
        }
        let stmt_div = self.diverges;
        let t = match tail {
            Some(x) => {
                let unit_expected = matches!(expect.only_has_type().map(|t| self.shallow(&t)), Some(t) if t.is_unit());
                if unit_expected {
                    let t = self.check_expr(x);
                    let s = self.shallow(&t);
                    if !s.is_unit() && !s.is_never() && !s.is_error() {
                        if matches!(s.kind(), TyKind::Infer(_)) {
                            self.demand_eq(self.span(x), &Ty::unit(), &s);
                        } else {
                            self.check_must_use(x, &t);
                            self.res.discarded_tails.insert(e);
                        }
                        Ty::unit()
                    } else {
                        t
                    }
                } else {
                    self.check_expr_with(x, expect.clone())
                }
            }
            None => {
                if stmt_div {
                    Ty::never()
                } else {
                    Ty::unit()
                }
            }
        };
        if unsafe_ {
            self.in_unsafe -= 1;
        }
        self.diverges = saved_div || stmt_div || self.diverges;
        t
    }

    fn check_must_use(&mut self, e: ExprId, t: &Ty) {
        let s = self.resolve(t);
        if matches!(self.body.expr(e).kind, ExprKind::Assign(..) | ExprKind::AssignOp(..)) {
            return;
        }
        if self.tcx.is_result(&s) {
            let sp = self.span(e);
            self.err(
                Diagnostic::error("E2006", "typeck-unused-result")
                    .span(sp)
                    .primary_label("typeck-unused-result.label")
                    .fix(sp.shrink_to_lo(), "let _ = ", "typeck-unused-result.fix"),
            );
            return;
        }
        if s.is_unit() || s.is_never() || s.has_error() {
            return;
        }
        // @must_use（§3.1・§9.3）：関数の戻り値か、@must_use の型の値を捨てたら警告する
        let callee = match &self.body.expr(e).kind {
            ExprKind::Call(f, _) => self.res.callees.get(f).map(|c| c.0),
            ExprKind::MethodCall { .. } => self.res.callees.get(&e).map(|c| c.0),
            _ => None,
        };
        let sp = self.span(e);
        let d = if let Some(c) = callee.filter(|c| self.tcx.fn_sigs.get(c).map(|s| s.must_use).unwrap_or(false)) {
            let reason = self.must_use_reason(c);
            let d = Diagnostic::warning("W0005", "typeck-unused-must-use-fn").arg("name", self.tcx.def_name(c));
            (d, reason)
        } else if let TyKind::Adt(a, _) = s.kind() {
            if !self.tcx.def(*a).has_attr("must_use") {
                return;
            }
            let reason = self.tcx.def(*a).attr_str("must_use");
            (Diagnostic::warning("W0005", "typeck-unused-must-use-ty").arg("ty", self.ty_str(&s)), reason)
        } else {
            return;
        };
        let (mut d, reason) = d;
        d = d.span(sp).fix(sp.shrink_to_lo(), "let _ = ", "typeck-unused-must-use-fix");
        if let Some(r) = reason {
            d = d.arg("reason", r).note("typeck-unused-must-use-reason");
        }
        self.tcx.emit(d);
    }

    /// `@must_use("理由")` の理由（実装のメソッドなら、トレイトの宣言のものも見る）
    fn must_use_reason(&self, f: DefId) -> Option<String> {
        let def = self.tcx.def(f);
        if let Some(r) = def.attr_str("must_use") {
            return Some(r);
        }
        let p = def.parent?;
        let tr = self.tcx.impls.get(&p)?.trait_ref.as_ref()?;
        let (_, tm) = self.tcx.traits.get(&tr.def)?.methods.iter().find(|(n, _)| *n == def.name)?;
        self.tcx.def(*tm).attr_str("must_use")
    }

    // ---------------- struct literals ----------------

    fn check_struct_lit(&mut self, e: ExprId, res: Res, ty: Option<&Ty>, fields: &[(tsr_syntax::ast::Ident, ExprId)], base: Option<ExprId>, span: Span) -> Ty {
        let Res::Def(d) = res else {
            for (_, x) in fields {
                self.check_expr(*x);
            }
            return Ty::error();
        };
        let def = self.tcx.def(d);
        let (adt_def, vi) = match def.kind {
            DefKind::Struct => (d, 0usize),
            DefKind::Variant => {
                let p = def.parent.unwrap();
                (p, self.tcx.adt(p).variant_index(d).unwrap())
            }
            _ => {
                self.err(Diagnostic::error("E1015", "resolve-not-a-struct").span(span));
                return Ty::error();
            }
        };
        let substs = match ty {
            Some(t) => {
                let t = self.instantiate_holes(t);
                match t.kind() {
                    TyKind::Adt(_, s) => s.clone(),
                    _ => self.tcx.fresh_substs_for(&mut self.inf, adt_def),
                }
            }
            None => self.tcx.fresh_substs_for(&mut self.inf, adt_def),
        };
        // 型の境界（`struct C[F: Fn(u64) -> u64]`）：満たすことを求め、フィールドのクロージャの引数の型の推論にも使う（§8.1.1）
        self.register_predicates(adt_def, &substs, span);
        let adt = self.tcx.adt(adt_def);
        let v = &adt.variants[vi];
        let mut seen = vec![false; v.fields.len()];
        let mut idxs = vec![];
        let from = self.tcx.def(self.owner).module;
        for (name, x) in fields {
            match v.fields.iter().position(|f| f.name == name.name) {
                Some(i) => {
                    if seen[i] {
                        self.err(Diagnostic::error("E2037", "typeck-field-twice").arg("name", &name.name).span(name.span));
                    }
                    seen[i] = true;
                    let f = &v.fields[i];
                    if !self.tcx.vis_allows(f.is_pub, f.pkg_only, self.tcx.def(adt_def).module, from) {
                        self.err(
                            Diagnostic::error("E1020", "resolve-private-field")
                                .arg("name", &name.name)
                                .arg("ty", self.tcx.def_name(adt_def))
                                .span(name.span)
                                .notes_if(f.is_pub && f.pkg_only, "resolve-private-field.package"),
                        );
                    }
                    let ft = erase_regions(&subst(&f.ty, &substs));
                    let ft = self.normalize(&ft);
                    self.check_coerce(*x, &ft);
                    idxs.push(i);
                }
                None => {
                    self.check_expr(*x);
                    let names: Vec<String> = v.fields.iter().map(|f| f.name.clone()).collect();
                    let mut dg = Diagnostic::error("E2022", "typeck-no-field")
                        .arg("name", &name.name)
                        .arg("ty", self.tcx.def_name(d))
                        .span(name.span);
                    if let Some(h) = crate::resolve::best_match(&name.name, names.iter().map(|s| s.as_str())) {
                        dg = dg.arg("suggestion", &h).fix(name.span, &h, "resolve-did-you-mean");
                    }
                    self.err(dg);
                    idxs.push(usize::MAX);
                }
            }
        }
        let ty = Ty::new(TyKind::Adt(adt_def, substs));
        // 共用体のリテラルはちょうど1つのフィールドを与える（§3.4a）
        if self.tcx.adt(adt_def).is_union {
            if base.is_some() || fields.len() != 1 {
                if let Some(b) = base {
                    self.check_expr(b);
                }
                self.err(Diagnostic::error("E2091", "typeck-union-lit-fields").arg("found", fields.len()).span(span));
            }
            self.res.struct_lits.insert(e, (adt_def, vi, idxs));
            return ty;
        }
        match base {
            Some(b) => {
                self.check_coerce(b, &ty);
            }
            None => {
                let missing: Vec<String> = v.fields.iter().zip(&seen).filter(|(_, s)| !**s).map(|(f, _)| f.name.clone()).collect();
                if !missing.is_empty() {
                    self.err(
                        Diagnostic::error("E2038", "typeck-missing-fields")
                            .arg("fields", missing.join(", "))
                            .arg("ty", self.tcx.def_name(d))
                            .span(span),
                    );
                }
            }
        }
        self.res.struct_lits.insert(e, (adt_def, vi, idxs));
        ty
    }

    // ---------------- for / try ----------------

    fn check_for(&mut self, e: ExprId, pat: PatId, iter: ExprId, body: ExprId) {
        let it = self.check_expr(iter);
        let span = self.span(iter);
        let mut its = self.structurally_resolve(&it, span);
        // 反復する値の型に残る推論変数（`v.iter().copied()` の要素型など）を、たまっている制約から先に決めておく
        self.select_where_possible();
        its = self.resolve(&its);
        // `for x in &arr` / `&mut arr`：配列への参照はスライスへの参照として反復する（§5.6）
        if let TyKind::Ref(r, m, inner) = its.kind() {
            let inner = self.shallow(inner);
            if let TyKind::Array(elem, _) = inner.kind() {
                let target = Ty::mk_ref(r.clone(), *m, Ty::new(TyKind::Slice(elem.clone())));
                self.coerce(iter, &its, &target);
                its = target;
            }
        }
        let (Some(iter_tr), Some(into_tr)) = (self.tcx.lang("Iterator"), self.tcx.lang("IntoIterator")) else { return };
        let mut into_iter = None;
        let iter_ty;
        let trf = TraitRef { def: iter_tr, substs: vec![GenericArg::Ty(its.clone())].into() };
        let mut probe = self.inf.clone();
        // 整数リテラルの範囲（`0..4`）は型が未確定でも反復できる。
        // 整数型の Range / RangeInclusive の実装はすべて Item = T なので、要素型は T とし、
        // 実装の選択は整数の既定型が決まった後（単相化時）に行う。
        // `for x in &mut r`（反復子の可変参照、`&mut I: Iterator`）も同じ
        let range_ty = match its.kind() {
            TyKind::Ref(_, Mutbl::Mut, inner) => self.shallow(inner),
            _ => its.clone(),
        };
        let int_range_elem = match range_ty.kind() {
            TyKind::Adt(d, s) if Some(*d) == self.tcx.lang("Range") || Some(*d) == self.tcx.lang("RangeInclusive") => {
                let a = self.shallow(&s[0].ty());
                if matches!(a.kind(), TyKind::Infer(InferTy::Int(_))) {
                    Some(a)
                } else {
                    None
                }
            }
            _ => None,
        };
        if its.is_error() {
            iter_ty = Ty::error();
        } else if int_range_elem.is_some() {
            iter_ty = its.clone();
        } else if let SelectResult::Ok(_) = self.tcx.select(&mut probe, &self.env, &trf) {
            self.inf = probe;
            iter_ty = its.clone();
        } else if matches!(self.tcx.select(&mut self.inf.clone(), &self.env, &trf), SelectResult::Ambiguous) && !matches!(self.shallow(&its).kind(), TyKind::Infer(_)) {
            // 型の頭は分かっていて、中に型の決まらない整数リテラルがある反復子（`(1..).zip(v)`、`0..` など）：
            // 義務として保留し、要素型は関連型の正規化で求める（整数の既定型が決まった後に実装を選ぶ）
            self.register(trf.clone(), span);
            iter_ty = its.clone();
        } else {
            let trf2 = TraitRef { def: into_tr, substs: vec![GenericArg::Ty(its.clone())].into() };
            let mut probe = self.inf.clone();
            match self.tcx.select(&mut probe, &self.env, &trf2) {
                SelectResult::Ok(_) => {
                    self.inf = probe;
                    let td = &self.tcx.traits[&into_tr];
                    let m = td.methods.iter().find(|(n, _)| n == "into_iter").unwrap().1;
                    let ad = td.assoc_tys.iter().find(|(n, _)| n == "IntoIter").unwrap().1;
                    iter_ty = self.normalize(&Ty::new(TyKind::Projection(into_tr, trf2.substs.clone(), ad)));
                    into_iter = Some((m, trf2.substs));
                }
                _ => {
                    self.err(Diagnostic::error("E2039", "typeck-not-iterable").arg("ty", self.ty_str(&its)).span(span));
                    iter_ty = Ty::error();
                }
            }
        }
        let item_ty = if iter_ty.is_error() {
            Ty::error()
        } else if let Some(t) = int_range_elem {
            t
        } else if let Some((_, s)) = &into_iter {
            // IntoIterator の Item（`I: IntoIterator[Item = T]` の境界からも求まる。具体的な型では IntoIter.Item と同じ）
            let td = &self.tcx.traits[&into_tr];
            let ad = td.assoc_tys.iter().find(|(n, _)| n == "Item").unwrap().1;
            self.normalize(&Ty::new(TyKind::Projection(into_tr, s.clone(), ad)))
        } else {
            let td = &self.tcx.traits[&iter_tr];
            let ad = td.assoc_tys.iter().find(|(n, _)| n == "Item").unwrap().1;
            self.normalize(&Ty::new(TyKind::Projection(iter_tr, vec![GenericArg::Ty(iter_ty.clone())].into(), ad)))
        };
        self.check_pat(pat, &item_ty, BindingMode::ByValue);
        self.check_irrefutable(pat);
        let next = self.tcx.traits[&iter_tr].methods.iter().find(|(n, _)| n == "next").unwrap().1;
        self.loops.push(LoopCtx { break_ty: None, is_loop: false, has_break: false });
        let bt = self.check_expr_with(body, Expect::Has(Ty::unit()));
        self.unit_block_result(body, &bt);
        self.loops.pop();
        self.diverges = false;
        self.res.for_info.insert(e, ForInfo { into_iter, next: (next, vec![GenericArg::Ty(iter_ty.clone())].into()), iter_ty, item_ty });
    }

    /// `?` の変換の規則（§9.2）：戻り値の誤りの型が `std.error.Error` で、`From` の実装がなく、元の誤りの型が
    /// `Display` を実装するなら、`Error.from_display` で表示をメッセージとして変換する。Display の義務も登録する
    fn display_to_error(&mut self, ret_err: &Ty, err: &Ty, span: Span) -> bool {
        let (Some(errd), Some(disp), Some(_)) = (self.tcx.lang("Error"), self.tcx.lang("Display"), self.tcx.lang("error_from_display")) else { return false };
        if !matches!(self.shallow(ret_err).kind(), TyKind::Adt(d, _) if *d == errd) {
            return false;
        }
        let trf = TraitRef { def: disp, substs: vec![GenericArg::Ty(err.clone())].into() };
        let mut probe = self.inf.clone();
        if !matches!(self.tcx.select(&mut probe, &self.env, &trf), SelectResult::Ok(_)) {
            return false;
        }
        self.register(trf, span);
        true
    }

    fn check_try(&mut self, e: ExprId, x: ExprId, span: Span) -> Ty {
        let t = self.check_expr(x);
        let s = self.structurally_resolve(&t, self.span(x));
        let ret = self.closure_rets.last().cloned().unwrap_or_else(|| self.ret_ty.clone());
        let rs = self.shallow(&ret);
        let (Some(opt), Some(resl)) = (self.tcx.lang("Option"), self.tcx.lang("Result")) else { return Ty::error() };
        match s.kind() {
            TyKind::Adt(d, sub) if *d == resl => {
                let ok = sub[0].ty();
                let err = sub[1].ty();
                match rs.kind() {
                    TyKind::Adt(rd, rsub) if *rd == resl => {
                        let ret_err = rsub[1].ty();
                        // 誤りの型がまだ決まっていなければ（`s.parse()?` の `F.Err` など）、戻り値の誤りの型と同じとは決めず、
                        // From で変換する（決まった後に義務を解く。同じ型なら自分自身からの From、§13.10b）
                        let err_unknown = matches!(self.shallow(&err).kind(), TyKind::Infer(InferTy::Var(_)))
                            && !matches!(self.shallow(&ret_err).kind(), TyKind::Infer(_));
                        let mut probe = self.inf.clone();
                        let from = if !err_unknown && probe.unify(&ret_err, &err).is_ok() {
                            self.inf = probe;
                            None
                        } else {
                            // From による変換
                            let Some(from_tr) = self.tcx.lang("From") else { return ok };
                            let trf = TraitRef { def: from_tr, substs: vec![GenericArg::Ty(ret_err.clone()), GenericArg::Ty(err.clone())].into() };
                            match self.tcx.select(&mut self.inf, &self.env, &trf) {
                                SelectResult::Ok(_) | SelectResult::Ambiguous => {
                                    let m = self.tcx.traits[&from_tr].methods.iter().find(|(n, _)| n == "from").unwrap().1;
                                    // 決まらなければ後で解く（解けなければ E2020）
                                    self.register(trf.clone(), span);
                                    Some((m, trf.substs))
                                }
                                SelectResult::NoImpl if self.display_to_error(&ret_err, &err, span) => {
                                    let fd = self.tcx.lang_item("error_from_display");
                                    Some((fd, vec![GenericArg::Ty(err.clone())].into()))
                                }
                                SelectResult::NoImpl => {
                                    self.err(
                                        Diagnostic::error("E2041", "typeck-try-convert")
                                            .arg("from", self.ty_str(&err))
                                            .arg("to", self.ty_str(&ret_err))
                                            .span(span)
                                            .note("typeck-try-convert.note"),
                                    );
                                    None
                                }
                            }
                        };
                        self.res.try_info.insert(e, TryInfo { is_option: false, is_cf: false, from, ok_ty: ok.clone(), err_ty: err });
                        ok
                    }
                    TyKind::Error => ok,
                    _ => {
                        self.err(Diagnostic::error("E2024", "typeck-try-wrong-return").arg("ty", self.ty_str(&rs)).span(span));
                        ok
                    }
                }
            }
            TyKind::Adt(d, sub) if *d == opt => {
                let some = sub[0].ty();
                match rs.kind() {
                    TyKind::Adt(rd, _) if *rd == opt => {}
                    TyKind::Error => {}
                    _ => {
                        self.err(Diagnostic::error("E2024", "typeck-try-wrong-return").arg("ty", self.ty_str(&rs)).span(span));
                    }
                }
                self.res.try_info.insert(e, TryInfo { is_option: true, is_cf: false, from: None, ok_ty: some.clone(), err_ty: Ty::unit() });
                some
            }
            // ControlFlow[B, C]：戻り値は同じ B の ControlFlow（B は変換しない）
            TyKind::Adt(d, sub) if Some(*d) == self.tcx.lang("ControlFlow") => {
                let (brk, cont) = (sub[0].ty(), sub[1].ty());
                match rs.kind() {
                    TyKind::Adt(rd, rsub) if rd == d => {
                        let rb = rsub[0].ty();
                        if self.inf.unify(&rb, &brk).is_err() {
                            self.err(Diagnostic::error("E2041", "typeck-try-break-mismatch").arg("from", self.ty_str(&brk)).arg("to", self.ty_str(&rb)).span(span));
                        }
                    }
                    TyKind::Error => {}
                    _ => {
                        self.err(Diagnostic::error("E2024", "typeck-try-wrong-return").arg("ty", self.ty_str(&rs)).span(span));
                    }
                }
                self.res.try_info.insert(e, TryInfo { is_option: false, is_cf: true, from: None, ok_ty: cont.clone(), err_ty: brk });
                cont
            }
            TyKind::Error => Ty::error(),
            _ => {
                self.err(Diagnostic::error("E2024", "typeck-try-on-non-result").arg("ty", self.ty_str(&s)).span(span));
                Ty::error()
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn check_closure(&mut self, e: ExprId, params: &[(PatId, Option<Ty>)], ret: Option<&Ty>, body: ExprId, first_local: LocalId, is_move: bool, expect: &Expect) -> Ty {
        // 期待型（関数ポインタ、または Fn 境界を持つ推論変数）から引数・戻り値の型を伝播する
        let mut expect_fn_ptr = false;
        let exp_sig: Option<(Vec<Ty>, Ty)> = match expect.only_has_type().map(|t| self.shallow(&t)) {
            Some(t) => match t.kind() {
                TyKind::FnPtr(s) if s.inputs.len() == params.len() => {
                    expect_fn_ptr = true;
                    Some((s.inputs.clone(), s.output.clone()))
                }
                TyKind::Infer(InferTy::Var(_)) => self.deduce_closure_sig(&t, params.len()),
                // dyn Fn(A) -> R（&dyn Fn・Box[dyn Fn] の中身として期待される）
                TyKind::Dyn(d, ds, _, ..) if self.tcx.fn_trait_kind(*d).is_some() => {
                    let (ins, o) = self.tcx.dyn_fn_sig(ds);
                    (ins.len() == params.len()).then_some((ins, o))
                }
                _ => None,
            },
            None => None,
        };
        let mut inputs = vec![];
        for (i, (p, t)) in params.iter().enumerate() {
            let t = match t {
                Some(t) => {
                    let t = self.instantiate_holes(t);
                    if let Some((ins, _)) = &exp_sig {
                        let _ = self.inf.unify(&ins[i], &t);
                    }
                    t
                }
                None => match &exp_sig {
                    Some((ins, _)) => ins[i].clone(),
                    None => self.inf.new_var(),
                },
            };
            self.check_pat(*p, &t, BindingMode::ByValue);
            inputs.push(t);
        }
        let output = match ret {
            Some(t) => self.instantiate_holes(t),
            None => match &exp_sig {
                Some((_, o)) => o.clone(),
                None => self.inf.new_var(),
            },
        };
        self.res.closures.insert(
            e,
            ClosureInfo { inputs: inputs.clone(), output: output.clone(), captures: vec![], kind: ClosureKind::Fn, as_fn_ptr: false },
        );
        self.closure_rets.push(output.clone());
        let saved_loops = std::mem::take(&mut self.loops);
        let saved_div = self.diverges;
        let saved_floor = self.closure_floor.replace(first_local);
        self.check_coerce(body, &output);
        self.closure_floor = saved_floor;
        self.diverges = saved_div;
        self.loops = saved_loops;
        self.closure_rets.pop();
        // 捕捉の解析：本体での外側の変数の使い方から、捕捉の仕方と呼出し方を決める
        let (captures, kind) = self.analyze_captures(body, first_local, is_move);
        let as_fn_ptr = expect_fn_ptr && captures.is_empty();
        if expect_fn_ptr && !captures.is_empty() {
            let name = self.body.locals[captures[0].local as usize].name.clone();
            self.err(
                Diagnostic::error("E2054", "typeck-closure-to-fn-ptr")
                    .arg("name", &name)
                    .span(self.span(e))
                    .note("typeck-closure-to-fn-ptr.note"),
            );
        }
        let has_env = !captures.is_empty();
        let upvars: Vec<Ty> = captures.iter().map(|c| c.ty.clone()).collect();
        self.res.closures.insert(e, ClosureInfo { inputs: inputs.clone(), output: output.clone(), captures, kind, as_fn_ptr });
        self.tcx.closure_sigs.borrow_mut().insert((self.owner, e), ClosureSig { inputs: inputs.clone(), output: output.clone(), kind, has_env });
        if expect_fn_ptr {
            return Ty::new(TyKind::FnPtr(Rc::new(FnPtrSig { inputs, output, abi_c: false })));
        }
        Ty::new(TyKind::Closure(self.owner, e, self.closure_substs(upvars)))
    }

    /// `dyn Tr + Send` への変換：具体型が自動トレイトも満たすことを求める（§8.10.1）
    fn register_dyn_autos(&mut self, concrete: &Ty, autos: u8, span: Span) {
        for (bit, name) in [(AUTO_SEND, "Send"), (AUTO_SHARE, "Share")] {
            if autos & bit != 0 {
                let def = self.tcx.lang_item(name);
                self.register(TraitRef { def, substs: vec![GenericArg::Ty(concrete.clone())].into() }, span);
            }
        }
    }

    /// vtable に載らないメソッド（§8.10.3）を Self = dyn で呼んでいないか。型引数を持つメソッド・`impl Trait` を返す
    /// メソッドは、既定の本体を Self = dyn で単相化して呼べる。`self` を値で受け取る・`self` を取らない・
    /// `Self` を使うメソッドは呼べない（E2100）
    fn check_dyn_callee(&mut self, d: DefId, s: &Substs, span: Span) {
        if self.tcx.trait_of_method(d).is_none() {
            return;
        }
        let Some(GenericArg::Ty(st)) = s.first() else { return };
        let TyKind::Dyn(tr, ..) = st.kind() else { return };
        if self.tcx.fn_trait_kind(*tr).is_some() {
            return;
        }
        if let Some(why) = self.tcx.dyn_method_violation(d) {
            if matches!(why, "typeck-not-object-safe.generic" | "typeck-not-object-safe.impl-trait") {
                return;
            }
            let name = self.tcx.def(d).name.clone();
            let ty = self.tcx.ty_str(st);
            self.err(Diagnostic::error("E2100", "typeck-dyn-method-unavailable").arg("name", &name).arg("ty", &ty).span(span).note(why).note("typeck-dyn-method-unavailable.note"));
        }
    }

    /// 具体型 → `dyn Tr[A = X]`：具体型の関連型が dyn に書いた値と等しいこと（§8.10.3）
    fn register_dyn_assoc(&mut self, concrete: &Ty, dyn_ty: &Ty, span: Span) {
        for (otr, a, v) in self.tcx.dyn_assoc_values(dyn_ty) {
            let mut s: Vec<GenericArg> = otr.substs.iter().cloned().collect();
            s[0] = GenericArg::Ty(concrete.clone());
            self.pending_eq.push((otr.def, erase_regions_substs(&s.into()), a, erase_regions(&v), span));
        }
    }

    /// `dyn Tr + Send` → `dyn Tr`：自動トレイトを減らす変換（表現は変わらない）。成り立てば型を単一化して true
    fn dyn_drop_autos(&mut self, a: &Ty, b: &Ty) -> bool {
        let (TyKind::Dyn(da, sa, aa, ..), TyKind::Dyn(db, sb, ab, ..)) = (a.kind(), b.kind()) else { return false };
        if da != db || aa == ab || aa & ab != *ab {
            return false;
        }
        let mut probe = self.inf.clone();
        if probe.unify_substs(sa, sb).is_err() {
            return false;
        }
        self.inf = probe;
        true
    }

    /// `dyn Sub` → `dyn Super`（上位トレイトへの変換。§8.10.2）。自動トレイトは減らすだけ。
    /// 成り立てば上位トレイトの引数を単一化して true
    fn dyn_upcast(&mut self, a: &Ty, b: &Ty) -> bool {
        let (TyKind::Dyn(da, sa, aa, ..), TyKind::Dyn(db, sb, ab, ..)) = (a.kind(), b.kind()) else { return false };
        if da == db || aa & ab != *ab || self.tcx.fn_trait_kind(*da).is_some() {
            return false;
        }
        let mut all = vec![];
        self.tcx.elaborate(&self.tcx.dyn_trait_ref(a, *da, sa), &mut all, 0);
        for t in all.into_iter().skip(1) {
            if t.def != *db {
                continue;
            }
            let ts: Substs = t.substs.iter().skip(1).cloned().collect::<Vec<_>>().into();
            let own = self.tcx.dyn_own_count(*db).min(sb.len());
            let sb_own: Substs = sb[..own].to_vec().into();
            let mut probe = self.inf.clone();
            if probe.unify_substs(&ts, &sb_own).is_ok() {
                // 上位トレイトの関連型の値は、元の dyn に書いた値と同じ
                let va = self.tcx.dyn_assoc_values(a);
                let mut ok = true;
                for (_, ad, vb) in self.tcx.dyn_assoc_values(b) {
                    if let Some((_, _, x)) = va.iter().find(|(_, x, _)| *x == ad) {
                        ok &= probe.unify(x, &vb).is_ok();
                    }
                }
                if ok {
                    self.inf = probe;
                    return true;
                }
            }
        }
        false
    }

    /// クロージャ型の代入：定義元のジェネリクス（領域は消去）の後に環境のタプルを加える
    fn closure_substs(&self, upvars: Vec<Ty>) -> Substs {
        let mut v: Vec<GenericArg> = erase_regions_substs(&self.tcx.identity_substs(self.owner)).iter().cloned().collect();
        v.push(GenericArg::Ty(Ty::new(TyKind::Tuple(upvars))));
        v.into()
    }

    /// 推論変数 `t` に課された Fn 系の境界から、クロージャの引数・戻り値の型を求める
    fn deduce_closure_sig(&mut self, t: &Ty, n: usize) -> Option<(Vec<Ty>, Ty)> {
        let t = self.inf.shallow(t);
        let cands: Vec<TraitRef> = self.pending.iter().map(|o| o.tr.clone()).collect();
        for tr in cands {
            if self.tcx.fn_trait_kind(tr.def).is_none() {
                continue;
            }
            if self.inf.shallow(&tr.self_ty()) != t {
                continue;
            }
            let (Some(GenericArg::Ty(a)), Some(GenericArg::Ty(r))) = (tr.substs.get(1), tr.substs.get(2)) else { continue };
            let a = self.normalize(a);
            let a = self.shallow(&a);
            if let TyKind::Tuple(ins) = a.kind() {
                if ins.len() == n {
                    let r = self.normalize(r);
                    return Some((ins.clone(), r));
                }
            }
        }
        None
    }

    /// 呼び出せる値の（引数, 戻り値, 呼出し方, 外す参照の数, 最も内側の参照の可変性）
    fn callable_info(&mut self, t: &Ty) -> Option<(Vec<Ty>, Ty, ClosureKind, u32, Option<Mutbl>)> {
        let mut cur = self.shallow(t);
        let mut derefs = 0;
        let mut last_ref = None;
        loop {
            match cur.kind() {
                TyKind::Ref(_, m, inner) => {
                    last_ref = Some(*m);
                    derefs += 1;
                    cur = self.shallow(inner);
                }
                TyKind::Closure(_, idx, s) => {
                    let ci = self.res.closures.get(idx)?.clone();
                    let _ = s;
                    return Some((ci.inputs, ci.output, ci.kind, derefs, last_ref));
                }
                TyKind::FnPtr(_) | TyKind::FnDef(..) if derefs > 0 => {
                    let (i, o, _) = self.tcx.callable_sig(&mut self.inf, &self.env, &cur, 0)?;
                    return Some((i, o, ClosureKind::Fn, derefs, last_ref));
                }
                TyKind::Param(..) | TyKind::Projection(..) | TyKind::Opaque(..) | TyKind::Dyn(..) => {
                    let (i, o, k) = self.tcx.callable_sig(&mut self.inf, &self.env, &cur, 0)?;
                    return Some((i, o, k, derefs, last_ref));
                }
                // Box[dyn Fn…]：Fn・FnMut なら Box への参照を、FnOnce なら Box を渡す（単相化で展開する）
                TyKind::Adt(..) => {
                    let (i, o, k) = self.tcx.callable_sig(&mut self.inf, &self.env, &cur, 0)?;
                    return Some((i, o, k, derefs, last_ref));
                }
                _ => return None,
            }
        }
    }

    /// クロージャ・Fn 境界を持つ値の呼出し
    fn check_fn_like_call(&mut self, e: ExprId, callee: ExprId, ct: &Ty, args: &[ExprId], span: Span) -> Ty {
        let Some((inputs, output, kind, derefs, last_ref)) = self.callable_info(ct) else { return Ty::error() };
        let mode = match (kind, last_ref) {
            (ClosureKind::Fn, _) => CallMode::Ref,
            (ClosureKind::FnMut, None | Some(Mutbl::Mut)) => CallMode::Mut,
            (ClosureKind::FnMut, Some(Mutbl::Not)) => {
                self.err(Diagnostic::error("E2055", "typeck-call-fnmut-through-shared").span(self.span(callee)).note("typeck-call-fnmut-through-shared.note"));
                CallMode::Mut
            }
            (ClosureKind::FnOnce, None) => CallMode::Value,
            (ClosureKind::FnOnce, Some(_)) => {
                self.err(Diagnostic::error("E2056", "typeck-call-fnonce-through-ref").span(self.span(callee)).note("typeck-call-fnonce-through-ref.note"));
                CallMode::Value
            }
        };
        self.res.closure_calls.insert(e, ClosureCall { derefs, mode });
        self.check_args(span, &inputs, args, false, self.owner);
        output
    }

    /// 捕捉の解析。本体の中で外側の変数（番号が floor 未満の局所変数）がどう使われるかを調べる
    fn analyze_captures(&mut self, body: ExprId, floor: LocalId, is_move: bool) -> (Vec<Capture>, ClosureKind) {
        let mut acc = CapAcc::default();
        self.cap_expr(body, CapUse::Move, floor, &mut acc);
        let mut caps = vec![];
        let mut kind = ClosureKind::Fn;
        for l in acc.order.clone() {
            let f = acc.flags[&l];
            let lt = self.resolve(&self.res.local_tys[l as usize]);
            let is_mut_ref = matches!(lt.kind(), TyKind::Ref(_, Mutbl::Mut, _));
            let mode = if is_move || f.moved {
                CaptureMode::ByValue
            } else if f.mutated {
                CaptureMode::ByMut
            } else if f.mut_deref && is_mut_ref {
                CaptureMode::Reborrow
            } else if matches!(lt.kind(), TyKind::Ref(_, Mutbl::Not, _)) {
                // 読むだけの共有参照は、参照そのものを複製して捕捉する（`&&T` にしない）。
                // 共有参照は Copy で書き換えられないので、参照で捕捉するのと同じ値を見る（Rust の `*r` の捕捉に当たる）
                CaptureMode::ByValue
            } else {
                CaptureMode::ByRef
            };
            if f.moved {
                kind = ClosureKind::FnOnce;
            } else if (f.mutated || (f.mut_deref && is_mut_ref)) && kind == ClosureKind::Fn {
                kind = ClosureKind::FnMut;
            }
            let ty = match mode {
                CaptureMode::ByRef => Ty::mk_ref(Region::Erased, Mutbl::Not, lt.clone()),
                CaptureMode::ByMut => Ty::mk_ref(Region::Erased, Mutbl::Mut, lt.clone()),
                CaptureMode::ByValue | CaptureMode::Reborrow => lt.clone(),
            };
            caps.push(Capture { local: l, mode, ty });
        }
        (caps, kind)
    }

    /// Deref のトレイト引数の Self が Box か
    fn cap_box_substs(&self, s: &Substs) -> bool {
        matches!(s.first(), Some(GenericArg::Ty(t)) if matches!(self.resolve(t).kind(), TyKind::Adt(d, _) if Some(*d) == self.tcx.lang("Box")))
    }

    fn cap_is_copy(&self, t: &Ty) -> bool {
        let t = self.resolve(t);
        self.tcx.builtin_copy(&self.inf, &self.env, &t, 0).unwrap_or(true)
    }

    /// パターンが照合する値をどう使うか（値で束縛するならムーブ、ref mut なら書換え）
    fn cap_pat_use(&self, p: PatId) -> CapUse {
        let mut u = CapUse::Read;
        let mut stack = vec![p];
        while let Some(p) = stack.pop() {
            match &self.body.pat(p).kind {
                PatKind::Binding { sub, .. } => {
                    match self.res.binding_modes.get(&p).copied().unwrap_or(BindingMode::ByValue) {
                        BindingMode::ByValue => {
                            if !self.cap_is_copy(&self.res.pat_tys[p as usize]) {
                                u = CapUse::Move;
                            }
                        }
                        BindingMode::ByRef(Mutbl::Mut) => {
                            if u != CapUse::Move {
                                u = CapUse::Mut;
                            }
                        }
                        BindingMode::ByRef(Mutbl::Not) => {}
                    }
                    if let Some(s) = sub {
                        stack.push(*s);
                    }
                }
                PatKind::Tuple(ps, _) | PatKind::TupleStruct { elems: ps, .. } | PatKind::Or(ps) => stack.extend(ps.iter().copied()),
                PatKind::Struct { fields, .. } => stack.extend(fields.iter().map(|f| f.1)),
                PatKind::Ref(_, x) => stack.push(*x),
                PatKind::Slice { prefix, rest, suffix } => {
                    stack.extend(prefix.iter().chain(suffix.iter()).copied());
                    if let Some(Some(r)) = rest {
                        stack.push(*r);
                    }
                }
                _ => {}
            }
        }
        u
    }

    fn cap_expr(&self, e: ExprId, u: CapUse, floor: LocalId, acc: &mut CapAcc) {
        // 調整（自動借用・参照外し）を外側から内側へたどり、調整前の式の使い方を求める
        let mut u = u;
        if let Some(adjs) = self.res.adjustments.get(&e) {
            for (k, a) in adjs.iter().enumerate().rev() {
                u = match a {
                    // 配列をスライスとして可変に使う（`arr[1..3].reverse()`）：この借用は可変借用になる（mut_place）
                    Adjust::Borrow(Mutbl::Not)
                        if matches!(adjs.get(k + 1), Some(Adjust::Unsize)) && matches!(u, CapUse::Mut | CapUse::MutDeref) =>
                    {
                        CapUse::Mut
                    }
                    Adjust::Borrow(Mutbl::Not) => CapUse::Read,
                    // Box の中身をムーブする（Copy でない）なら、Box そのものをムーブする（§7.2a）
                    Adjust::Deref(Some((_, s, target))) if u == CapUse::Move && self.cap_box_substs(s) && !self.cap_is_copy(target) => CapUse::Move,
                    // DerefMut による参照外しは元の値を可変借用する
                    Adjust::Deref(Some(_)) => match u {
                        CapUse::Mut | CapUse::MutDeref => CapUse::Mut,
                        _ => CapUse::Read,
                    },
                    Adjust::Borrow(Mutbl::Mut) => CapUse::Mut,
                    Adjust::Deref(None) => match u {
                        CapUse::Mut | CapUse::MutDeref => CapUse::MutDeref,
                        _ => CapUse::Read,
                    },
                    Adjust::NeverToAny | Adjust::Unsize | Adjust::ReifyFnPtr(_) | Adjust::DynUnsize(_) => u,
                };
            }
        }
        if u == CapUse::Move && self.cap_is_copy(&self.res.expr_tys[e as usize]) {
            u = CapUse::Read;
        }
        let mv = CapUse::Move;
        match &self.body.expr(e).kind {
            ExprKind::Local(l) => {
                if *l < floor {
                    acc.record(*l, u);
                }
            }
            ExprKind::Field(b, _) | ExprKind::TupleField(b, _) => self.cap_expr(*b, u, floor, acc),
            ExprKind::Index(b, i) => {
                let bu = if self.res.index_overloads.contains_key(&e) {
                    match u {
                        CapUse::Mut | CapUse::MutDeref => CapUse::Mut,
                        _ => CapUse::Read,
                    }
                } else {
                    match u {
                        CapUse::Move => CapUse::Read,
                        x => x,
                    }
                };
                self.cap_expr(*b, bu, floor, acc);
                self.cap_expr(*i, mv, floor, acc);
            }
            ExprKind::Unary(UnOp::Deref, x) => {
                let box_move = u == CapUse::Move && self.res.deref_overloads.get(&e).is_some_and(|(_, s)| self.cap_box_substs(s));
                let xu = if box_move {
                    CapUse::Move
                } else if self.res.deref_overloads.contains_key(&e) {
                    match u {
                        CapUse::Mut | CapUse::MutDeref => CapUse::Mut,
                        _ => CapUse::Read,
                    }
                } else {
                    match u {
                        CapUse::Mut | CapUse::MutDeref => CapUse::MutDeref,
                        _ => CapUse::Read,
                    }
                };
                self.cap_expr(*x, xu, floor, acc);
            }
            ExprKind::Unary(_, x) => self.cap_expr(*x, mv, floor, acc),
            ExprKind::AddrOf(m, x) => self.cap_expr(*x, if *m { CapUse::Mut } else { CapUse::Read }, floor, acc),
            ExprKind::Assign(l, r) | ExprKind::AssignOp(_, l, r) => {
                self.cap_expr(*l, CapUse::Mut, floor, acc);
                self.cap_expr(*r, mv, floor, acc);
            }
            ExprKind::Binary(op, a, b) => {
                let by_ref = match self.res.op_kinds.get(&e) {
                    Some(OpKind::Overloaded { by_ref, .. }) => *by_ref,
                    _ => matches!(op, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge),
                };
                let cu = if by_ref { CapUse::Read } else { mv };
                self.cap_expr(*a, cu, floor, acc);
                self.cap_expr(*b, cu, floor, acc);
            }
            ExprKind::Cast(x, _) | ExprKind::Try(x) | ExprKind::Repeat(x, _) => self.cap_expr(*x, mv, floor, acc),
            ExprKind::Call(callee, args) => {
                let cu = match self.res.closure_calls.get(&e) {
                    Some(c) => match (c.mode, c.derefs) {
                        (CallMode::Ref, _) => CapUse::Read,
                        (CallMode::Mut, 0) => CapUse::Mut,
                        (CallMode::Mut, _) => CapUse::MutDeref,
                        (CallMode::Value, _) => mv,
                    },
                    None => mv,
                };
                self.cap_expr(*callee, cu, floor, acc);
                for a in args {
                    self.cap_expr(*a, mv, floor, acc);
                }
            }
            ExprKind::MethodCall { recv, args, .. } => {
                self.cap_expr(*recv, mv, floor, acc);
                for a in args {
                    self.cap_expr(*a, mv, floor, acc);
                }
            }
            ExprKind::If(c, t, f) => {
                self.cap_expr(*c, mv, floor, acc);
                self.cap_expr(*t, u, floor, acc);
                if let Some(f) = f {
                    self.cap_expr(*f, u, floor, acc);
                }
            }
            ExprKind::Let(p, scrut) => {
                let pu = self.cap_pat_use(*p);
                self.cap_expr(*scrut, pu, floor, acc);
            }
            ExprKind::Match(scrut, arms) => {
                let mut su = CapUse::Read;
                for a in arms {
                    match self.cap_pat_use(a.pat) {
                        CapUse::Move => su = CapUse::Move,
                        CapUse::Mut if su != CapUse::Move => su = CapUse::Mut,
                        _ => {}
                    }
                }
                self.cap_expr(*scrut, su, floor, acc);
                for a in arms {
                    if let Some(g) = a.guard {
                        self.cap_expr(g, mv, floor, acc);
                    }
                    self.cap_expr(a.body, u, floor, acc);
                }
            }
            ExprKind::Loop(b, _) => self.cap_expr(*b, mv, floor, acc),
            ExprKind::For { iter, body, .. } => {
                self.cap_expr(*iter, mv, floor, acc);
                self.cap_expr(*body, mv, floor, acc);
            }
            ExprKind::Break(v, _) | ExprKind::Return(v) => {
                if let Some(v) = v {
                    self.cap_expr(*v, mv, floor, acc);
                }
            }
            ExprKind::Block { stmts, tail, .. } => {
                for st in stmts {
                    match st {
                        hir::Stmt::Let { pat, init, .. } => {
                            if let Some(i) = init {
                                let pu = self.cap_pat_use(*pat);
                                self.cap_expr(*i, pu, floor, acc);
                            }
                        }
                        hir::Stmt::Expr { expr, .. } => self.cap_expr(*expr, mv, floor, acc),
                    }
                }
                if let Some(t) = tail {
                    self.cap_expr(*t, u, floor, acc);
                }
            }
            ExprKind::StructLit { fields, base, .. } => {
                for (_, f) in fields {
                    self.cap_expr(*f, mv, floor, acc);
                }
                if let Some(b) = base {
                    self.cap_expr(*b, mv, floor, acc);
                }
            }
            ExprKind::Tuple(xs) | ExprKind::Array(xs) => {
                for x in xs {
                    self.cap_expr(*x, mv, floor, acc);
                }
            }
            ExprKind::Builtin { args, .. } => {
                // 書式化の引数は参照で渡す
                for a in args {
                    self.cap_expr(*a, CapUse::Read, floor, acc);
                }
            }
            ExprKind::Closure { .. } => {
                // 内側のクロージャが捕捉する変数は、外側のクロージャも捕捉する
                if let Some(ci) = self.res.closures.get(&e) {
                    for c in &ci.captures {
                        if c.local < floor {
                            let cu = match c.mode {
                                CaptureMode::ByRef => CapUse::Read,
                                CaptureMode::ByMut => CapUse::Mut,
                                CaptureMode::Reborrow => CapUse::MutDeref,
                                CaptureMode::ByValue => {
                                    if self.cap_is_copy(&self.res.local_tys[c.local as usize]) {
                                        CapUse::Read
                                    } else {
                                        CapUse::Move
                                    }
                                }
                            };
                            acc.record(c.local, cu);
                        }
                    }
                }
            }
            ExprKind::Lit(_)
            | ExprKind::ConstParam(..)
            | ExprKind::Path { .. }
            | ExprKind::TypeRelative { .. }
            | ExprKind::Continue(_)
            | ExprKind::Comptime(..)
            | ExprKind::Error => {}
        }
    }

    // ---------------- builtins (書式化) ----------------

    /// std.fmt.Result（= Result[(), std.fmt.Error]）
    fn fmt_result_ty(&self) -> Ty {
        match (self.tcx.lang("Result"), self.tcx.lang("FmtError")) {
            (Some(r), Some(e)) => Ty::new(TyKind::Adt(r, vec![GenericArg::Ty(Ty::unit()), GenericArg::Ty(Ty::new(TyKind::Adt(e, empty_substs())))].into())),
            _ => Ty::error(),
        }
    }

    fn check_builtin(&mut self, e: ExprId, kind: Builtin, args: &[ExprId], span: Span) -> Ty {
        if kind == Builtin::Asm {
            return self.check_asm(args, span);
        }
        let (fmt_start, mut ret) = match kind {
            Builtin::Print | Builtin::Println | Builtin::Eprint | Builtin::Eprintln => (0, Ty::unit()),
            Builtin::Format => (0, self.tcx.string_ty()),
            Builtin::Write | Builtin::Writeln => (1, self.fmt_result_ty()),
            Builtin::Panic | Builtin::Unreachable | Builtin::Todo => (0, Ty::never()),
            Builtin::Assert => (1, Ty::unit()),
            Builtin::AssertEq | Builtin::AssertNe => (2, Ty::unit()),
            Builtin::SizeOf | Builtin::TypeName => (0, Ty::usize()),
            Builtin::Asm => (0, Ty::int(IntTy::U64)),
        };
        if self.comptime_floor.is_some() && matches!(kind, Builtin::Print | Builtin::Println | Builtin::Eprint | Builtin::Eprintln) {
            self.err(Diagnostic::error("E4002", "comptime-io").arg("name", format!("{:?}", kind).to_lowercase()).span(span));
        }
        if matches!(kind, Builtin::Write | Builtin::Writeln) {
            // 書込み先は &mut W。値は移さず再借用する。W が std.fmt.Write を実装せず std.io.Write を実装する
            // （その見込みがある）なら io の書込みにし、Result[(), std.io.Error] を返す（§13.3.1）
            let name = if kind == Builtin::Write { "write" } else { "writeln" };
            match args.first() {
                Some(d) => {
                    let dt = self.check_expr(*d);
                    let w = self.inf.new_var();
                    let want = Ty::mk_ref(Region::Erased, Mutbl::Mut, w.clone());
                    if self.demand_eq(self.span(*d), &want, &dt) {
                        let wr = self.resolve(&w);
                        let io = match (self.tcx.lang("FmtWrite"), self.tcx.lang("IoWrite"), self.tcx.lang("Result"), self.tcx.lang("IoError")) {
                            (Some(fw), Some(iw), Some(_), Some(_)) if !matches!(wr.kind(), TyKind::Infer(InferTy::Var(_))) => {
                                let mut probe = self.inf.clone();
                                let no_fmt = matches!(
                                    self.tcx.select(&mut probe, &self.env, &TraitRef { def: fw, substs: vec![GenericArg::Ty(wr.clone())].into() }),
                                    SelectResult::NoImpl
                                );
                                let mut probe = self.inf.clone();
                                no_fmt
                                    && !matches!(
                                        self.tcx.select(&mut probe, &self.env, &TraitRef { def: iw, substs: vec![GenericArg::Ty(wr.clone())].into() }),
                                        SelectResult::NoImpl
                                    )
                            }
                            _ => false,
                        };
                        let tn = if io { "IoWrite" } else { "FmtWrite" };
                        if let Some(tr) = self.tcx.lang(tn) {
                            self.register(TraitRef { def: tr, substs: vec![GenericArg::Ty(w)].into() }, self.span(*d));
                        }
                        if io {
                            let (r, ie) = (self.tcx.lang("Result").unwrap(), self.tcx.lang("IoError").unwrap());
                            ret = Ty::new(TyKind::Adt(r, vec![GenericArg::Ty(Ty::unit()), GenericArg::Ty(Ty::new(TyKind::Adt(ie, empty_substs())))].into()));
                        }
                    }
                }
                None => self.err(Diagnostic::error("E2030", "typeck-arg-count").arg("name", name).arg("expected", if kind == Builtin::Write { 2 } else { 1 }).arg("found", 0).span(span)),
            }
        }
        if kind == Builtin::Assert {
            match args.first() {
                Some(c) => {
                    self.check_has_type(*c, &Ty::bool());
                }
                None => self.err(Diagnostic::error("E2030", "typeck-arg-count").arg("name", "assert").arg("expected", 1).arg("found", 0).span(span)),
            }
        }
        let mut arg_fns = vec![];
        if matches!(kind, Builtin::AssertEq | Builtin::AssertNe) {
            if args.len() < 2 {
                let name = if kind == Builtin::AssertEq { "assert_eq" } else { "assert_ne" };
                self.err(Diagnostic::error("E2030", "typeck-arg-count").arg("name", name).arg("expected", 2).arg("found", args.len()).span(span));
                return ret;
            }
            let a = self.check_expr(args[0]);
            let b = self.check_expr_with(args[1], Expect::Has(a.clone()));
            self.demand_eq(self.span(args[1]), &a, &b);
            // 比較は Eq、失敗時の表示は Debug
            for tn in ["Eq", "Debug"] {
                if let Some(tr) = self.tcx.lang(tn) {
                    let trf = TraitRef { def: tr, substs: vec![GenericArg::Ty(a.clone())].into() };
                    self.register(trf.clone(), span);
                    let mname = if tn == "Eq" { "eq" } else { "fmt" };
                    let m = self.tcx.traits[&tr].methods.iter().find(|(n, _)| n == mname).unwrap().1;
                    arg_fns.push((m, trf.substs));
                }
            }
        }
        // 書式文字列
        let mut pieces = vec![];
        if args.len() > fmt_start {
            let fs = args[fmt_start];
            let lit = match &self.body.expr(fs).kind {
                ExprKind::Lit(Lit::Str(s)) => Some(s.clone()),
                _ => None,
            };
            self.check_expr(fs);
            let Some(lit) = lit else {
                self.err(Diagnostic::error("E2060", "typeck-fmt-not-literal").span(self.span(fs)));
                for a in &args[fmt_start + 1..] {
                    self.check_expr(*a);
                }
                return ret;
            };
            let rest = &args[fmt_start + 1..];
            let parsed = match crate::fmtspec::parse(&lit) {
                Ok(p) => p,
                Err(msg) => {
                    self.err(Diagnostic::error("E2061", "typeck-fmt-invalid").arg("detail", msg).span(self.span(fs)));
                    for a in rest {
                        self.check_expr(*a);
                    }
                    self.res.fmt_info.insert(e, FmtInfo { pieces: vec![], arg_fns, first_arg: fmt_start });
                    return ret;
                }
            };
            // 引数の位置を決める：`{}` は次の位置引数、`.*` は精度・値の順に2つ取る
            use crate::fmtspec::{ArgRef, Count, Piece};
            let mut next = 0usize;
            let mut holes: Vec<(usize, crate::fmtspec::Spec, FmtCount, FmtCount)> = vec![];
            let mut bad = false;
            let mut resolve = |a: &ArgRef, next: &mut usize, bad: &mut bool| -> usize {
                match a {
                    ArgRef::Next => {
                        *next += 1;
                        *next - 1
                    }
                    ArgRef::Index(i) => *i,
                    ArgRef::Name(_) => {
                        *bad = true;
                        0
                    }
                }
            };
            for p in &parsed {
                match p {
                    Piece::Lit(l) => pieces.push(FmtPiece::Lit(l.clone())),
                    Piece::Hole { arg, spec } => {
                        let width = match &spec.width {
                            Count::None => FmtCount::None,
                            Count::Lit(n) => FmtCount::Lit(*n),
                            Count::Arg(a) => FmtCount::Arg(resolve(a, &mut next, &mut bad)),
                        };
                        let precision = if spec.precision_star {
                            FmtCount::Arg(resolve(&ArgRef::Next, &mut next, &mut bad))
                        } else {
                            match &spec.precision {
                                Count::None => FmtCount::None,
                                Count::Lit(n) => FmtCount::Lit(*n),
                                Count::Arg(a) => FmtCount::Arg(resolve(a, &mut next, &mut bad)),
                            }
                        };
                        let index = resolve(arg, &mut next, &mut bad);
                        holes.push((index, spec.clone(), width, precision));
                        pieces.push(FmtPiece::Lit(String::new()));
                    }
                }
            }
            if bad {
                self.err(Diagnostic::error("E2061", "typeck-fmt-invalid").arg("detail", "named arguments are only allowed in a format string literal").span(self.span(fs)));
            }
            // 引数の数・位置の検査：範囲外の参照、使われない引数
            let mut used = vec![false; rest.len()];
            let mut as_count = vec![false; rest.len()];
            let mut out_of_range = None;
            for (index, _, w, p) in &holes {
                for (i, c) in [(*index, false), (if let FmtCount::Arg(x) = w { *x } else { usize::MAX }, true), (if let FmtCount::Arg(x) = p { *x } else { usize::MAX }, true)] {
                    if i == usize::MAX {
                        continue;
                    }
                    if i >= rest.len() {
                        out_of_range.get_or_insert(i);
                    } else {
                        used[i] = true;
                        as_count[i] |= c;
                    }
                }
            }
            let implicit_only = parsed.iter().all(|p| match p {
                Piece::Hole { arg, spec } => *arg == ArgRef::Next && !matches!(spec.width, Count::Arg(_)) && !matches!(spec.precision, Count::Arg(_)) && !spec.precision_star,
                _ => true,
            });
            if implicit_only && holes.len() != rest.len() {
                self.err(
                    Diagnostic::error("E2062", "typeck-fmt-arg-count")
                        .arg("holes", holes.len())
                        .arg("args", rest.len())
                        .span(self.span(fs)),
                );
            } else if let Some(i) = out_of_range {
                self.err(Diagnostic::error("E2062", "typeck-fmt-arg-index").arg("index", i).arg("args", rest.len()).span(self.span(fs)));
            } else if let Some(u) = used.iter().position(|x| !x) {
                self.err(Diagnostic::error("E2062", "typeck-fmt-arg-unused").arg("index", u).span(self.span(rest[u])));
            }
            // 引数の型：幅・精度に使う引数は usize
            let mut arg_tys = vec![];
            for (i, a) in rest.iter().enumerate() {
                let t = if as_count[i] { self.check_has_type(*a, &Ty::usize()) } else { self.check_expr(*a) };
                arg_tys.push(t);
            }
            // 穴ごとの書式化関数
            let mut hi = 0;
            for p in pieces.iter_mut() {
                if !matches!(p, FmtPiece::Lit(l) if l.is_empty()) {
                    continue;
                }
                let (index, spec, width, precision) = holes[hi].clone();
                hi += 1;
                let mut func = usize::MAX;
                if let (Some(t), Some(tr)) = (arg_tys.get(index), self.tcx.lang(spec.tr.lang())) {
                    let trf = TraitRef { def: tr, substs: vec![GenericArg::Ty(t.clone())].into() };
                    self.register(trf.clone(), self.span(rest[index]));
                    let m = self.tcx.traits[&tr].methods.iter().find(|(n, _)| n == "fmt").unwrap().1;
                    func = arg_fns.len();
                    arg_fns.push((m, trf.substs));
                }
                if func == usize::MAX {
                    *p = FmtPiece::Lit(String::new());
                    continue;
                }
                let mut flags = (spec.align as u32) << FMT_ALIGN_SHIFT;
                if spec.plus {
                    flags |= FMT_PLUS;
                }
                if spec.alternate {
                    flags |= FMT_ALT;
                    if spec.tr == crate::fmtspec::FmtTrait::Debug {
                        flags |= FMT_PRETTY;
                    }
                }
                if spec.zero {
                    flags |= FMT_ZERO;
                }
                if spec.minus {
                    flags |= FMT_MINUS;
                }
                match spec.debug_hex {
                    1 => flags |= FMT_DEBUG_LOWER_HEX,
                    2 => flags |= FMT_DEBUG_UPPER_HEX,
                    _ => {}
                }
                *p = FmtPiece::Arg(FmtHole { index, func, plain: spec.is_plain(), fill: spec.fill, flags, width, precision });
            }
            pieces.retain(|p| !matches!(p, FmtPiece::Lit(l) if l.is_empty()));
        } else if kind != Builtin::Assert && kind != Builtin::AssertEq && kind != Builtin::AssertNe && kind != Builtin::Unreachable && kind != Builtin::Todo && kind != Builtin::Println && kind != Builtin::Eprintln && kind != Builtin::Writeln {
            self.err(Diagnostic::error("E2060", "typeck-fmt-not-literal").span(span));
        }
        if kind == Builtin::Writeln && !args.is_empty() {
            match pieces.last_mut() {
                Some(FmtPiece::Lit(l)) => l.push('\n'),
                _ => pieces.push(FmtPiece::Lit("\n".into())),
            }
        }
        self.res.fmt_info.insert(e, FmtInfo { pieces, arg_fns, first_arg: fmt_start });
        ret
    }

    /// asm("命令", "制約", 入力…)：unsafe の中でのみ使え、u64 を返す（LR-03）
    fn check_asm(&mut self, args: &[ExprId], span: Span) -> Ty {
        if self.in_unsafe == 0 {
            self.err(Diagnostic::error("E5005", "unsafe-asm").span(span));
        }
        if self.comptime_floor.is_some() {
            self.err(Diagnostic::error("E4002", "comptime-io").arg("name", "asm").span(span));
        }
        if args.len() < 2 {
            self.err(Diagnostic::error("E2030", "typeck-arg-count").arg("name", "asm").arg("expected", 2).arg("found", args.len()).span(span));
        }
        for (i, a) in args.iter().enumerate() {
            let t = self.check_expr(*a);
            if i < 2 {
                if !matches!(&self.body.expr(*a).kind, ExprKind::Lit(Lit::Str(_))) {
                    self.err(Diagnostic::error("E2060", "typeck-fmt-not-literal").span(self.span(*a)));
                }
                continue;
            }
            let t = self.structurally_resolve(&t, self.span(*a));
            if !matches!(t.kind(), TyKind::Int(_) | TyKind::Bool | TyKind::Ptr(..) | TyKind::Error | TyKind::Infer(InferTy::Int(_))) {
                self.err(Diagnostic::error("E5006", "typeck-asm-operand-type").arg("ty", self.ty_str(&t)).span(self.span(*a)));
            }
        }
        Ty::int(IntTy::U64)
    }

    // ================= patterns =================

    fn check_pat(&mut self, p: PatId, expected: &Ty, def_bm: BindingMode) {
        let pat = self.body.pat(p).clone();
        let mut expected = expected.clone();
        let mut bm = def_bm;
        // マッチの省略記法：参照でない型のパターンが参照に当たったら暗黙に参照を外す
        let peels = matches!(
            pat.kind,
            PatKind::Struct { .. } | PatKind::TupleStruct { .. } | PatKind::Tuple(..) | PatKind::Path(_) | PatKind::Range { .. } | PatKind::Slice { .. }
        ) || matches!(&pat.kind, PatKind::Lit(l, _) if !matches!(l, Lit::Str(_)));
        if peels {
            let mut derefs = vec![];
            loop {
                let s = self.shallow(&expected);
                match s.kind() {
                    TyKind::Ref(_, m, inner) => {
                        derefs.push(*m);
                        bm = match (bm, m) {
                            (BindingMode::ByRef(Mutbl::Not), _) => BindingMode::ByRef(Mutbl::Not),
                            (_, m) => BindingMode::ByRef(*m),
                        };
                        expected = inner.clone();
                    }
                    _ => break,
                }
            }
            if !derefs.is_empty() {
                self.res.pat_derefs.insert(p, derefs);
            }
        }
        let t = match &pat.kind {
            PatKind::Wild | PatKind::Error => expected.clone(),
            PatKind::Binding { local, sub } => {
                let mutable = self.body.locals[*local as usize].mutable;
                // `ref`・`ref mut` は既定の束縛モードによらず借用する（§6.5）
                let mode = match self.body.locals[*local as usize].by_ref {
                    Some(m) => BindingMode::ByRef(m),
                    None if mutable => BindingMode::ByValue,
                    None => bm,
                };
                self.res.binding_modes.insert(p, mode);
                let lt = match mode {
                    BindingMode::ByValue => expected.clone(),
                    BindingMode::ByRef(m) => Ty::mk_ref(Region::Erased, m, expected.clone()),
                };
                // or パターンで共有される局所変数は型を単一化する
                let prev = self.res.local_tys[*local as usize].clone();
                if prev.is_error() {
                    self.res.local_tys[*local as usize] = lt;
                } else {
                    self.demand_eq(pat.span, &prev, &lt);
                }
                if let Some(s) = sub {
                    self.check_pat(*s, &expected, bm);
                }
                expected.clone()
            }
            PatKind::Lit(l, neg) => {
                let lt = match l {
                    Lit::Str(_) => Ty::mk_ref(Region::Erased, Mutbl::Not, Ty::new(TyKind::Str)),
                    _ => {
                        let fake = 0;
                        let _ = fake;
                        self.lit_ty_for_pat(l, &expected)
                    }
                };
                if *neg {
                    if let TyKind::Int(i) = self.shallow(&lt).kind() {
                        if !i.signed() {
                            self.err(Diagnostic::error("E2004", "typeck-neg-unsigned").arg("ty", i.name()).span(pat.span));
                        }
                    }
                }
                self.demand_eq(pat.span, &expected, &lt);
                expected.clone()
            }
            PatKind::Range { lo, hi, .. } => {
                for l in [lo, hi].into_iter().flatten() {
                    let a = self.lit_ty_for_pat(&l.0, &expected);
                    self.demand_eq(pat.span, &expected, &a);
                }
                let s = self.shallow(&expected);
                if !s.is_integral() && !matches!(s.kind(), TyKind::Char | TyKind::Error) {
                    self.err(Diagnostic::error("E2043", "typeck-range-pattern-type").arg("ty", self.ty_str(&s)).span(pat.span));
                }
                expected.clone()
            }
            PatKind::Tuple(elems, rest) => {
                let s = self.shallow(&expected);
                let tys: Vec<Ty> = match s.kind() {
                    TyKind::Tuple(v) => v.clone(),
                    _ => {
                        let n = if rest.is_some() { elems.len() } else { elems.len() };
                        let v: Vec<Ty> = (0..n).map(|_| self.inf.new_var()).collect();
                        self.demand_eq(pat.span, &expected, &Ty::new(TyKind::Tuple(v.clone())));
                        v
                    }
                };
                let positions = expand_rest(elems.len(), *rest, tys.len());
                match positions {
                    Some(pos) => {
                        for (pi, ti) in elems.iter().zip(pos) {
                            self.check_pat(*pi, &tys[ti], bm);
                        }
                    }
                    None => {
                        self.err(
                            Diagnostic::error("E2044", "typeck-pattern-arity")
                                .arg("expected", tys.len())
                                .arg("found", elems.len())
                                .span(pat.span),
                        );
                    }
                }
                expected.clone()
            }
            PatKind::Path(res) => {
                if let Res::Def(d) = res {
                    if self.tcx.def(*d).kind == DefKind::Const {
                        let ct = self.tcx.const_tys.get(d).cloned().unwrap_or_else(Ty::error);
                        self.demand_eq(pat.span, &expected, &erase_regions(&ct));
                        return self.write_pat(p, expected);
                    }
                }
                match self.pat_adt(p, *res, &expected, pat.span) {
                    Some((adt, vi, _substs)) => {
                        let a = self.tcx.adt(adt);
                        if a.variants[vi].ctor != CtorKind::Unit {
                            self.err(
                                Diagnostic::error("E2045", "typeck-pattern-needs-fields")
                                    .arg("name", self.tcx.def_name(a.variants[vi].def))
                                    .span(pat.span),
                            );
                        }
                        self.res.pat_adts.insert(p, (adt, vi, vec![]));
                    }
                    None => {}
                }
                expected.clone()
            }
            PatKind::TupleStruct { res, elems, rest } => {
                if let Some((adt, vi, substs)) = self.pat_adt(p, *res, &expected, pat.span) {
                    let a = self.tcx.adt(adt);
                    let v = &a.variants[vi];
                    if v.ctor != CtorKind::Tuple {
                        self.err(Diagnostic::error("E2045", "typeck-pattern-needs-fields").arg("name", self.tcx.def_name(v.def)).span(pat.span));
                    }
                    match expand_rest(elems.len(), *rest, v.fields.len()) {
                        Some(pos) => {
                            let mut idxs = vec![];
                            for (pi, fi) in elems.iter().zip(pos) {
                                let ft = erase_regions(&subst(&v.fields[fi].ty, &substs));
                                let ft = self.normalize(&ft);
                                self.check_pat(*pi, &ft, bm);
                                idxs.push(fi);
                            }
                            self.res.pat_adts.insert(p, (adt, vi, idxs));
                        }
                        None => {
                            self.err(
                                Diagnostic::error("E2044", "typeck-pattern-arity")
                                    .arg("expected", v.fields.len())
                                    .arg("found", elems.len())
                                    .span(pat.span),
                            );
                        }
                    }
                } else {
                    for pi in elems {
                        self.check_pat(*pi, &Ty::error(), bm);
                    }
                }
                expected.clone()
            }
            PatKind::Struct { res, fields, rest } => {
                if let Some((adt, vi, substs)) = self.pat_adt(p, *res, &expected, pat.span) {
                    let a = self.tcx.adt(adt);
                    // 共用体はパターンで分解できない（どのフィールドが有効か分からない。§3.4a）
                    if a.is_union {
                        self.err(Diagnostic::error("E2092", "typeck-union-pattern").span(pat.span));
                        for (_, fp) in fields {
                            self.check_pat(*fp, &Ty::error(), bm);
                        }
                        let _ = (vi, substs, rest);
                        self.res.pat_tys[p as usize] = expected.clone();
                        return;
                    }
                    let v = &a.variants[vi];
                    let mut idxs = vec![];
                    let mut seen = vec![false; v.fields.len()];
                    for (name, fp) in fields {
                        match v.fields.iter().position(|f| f.name == name.name) {
                            Some(fi) => {
                                seen[fi] = true;
                                let ft = erase_regions(&subst(&v.fields[fi].ty, &substs));
                                let ft = self.normalize(&ft);
                                self.check_pat(*fp, &ft, bm);
                                idxs.push(fi);
                            }
                            None => {
                                self.err(Diagnostic::error("E2022", "typeck-no-field").arg("name", &name.name).arg("ty", self.tcx.def_name(v.def)).span(name.span));
                                self.check_pat(*fp, &Ty::error(), bm);
                                idxs.push(usize::MAX);
                            }
                        }
                    }
                    if !rest && seen.iter().any(|s| !s) {
                        let missing: Vec<String> = v.fields.iter().zip(&seen).filter(|(_, s)| !**s).map(|(f, _)| f.name.clone()).collect();
                        self.err(
                            Diagnostic::error("E2038", "typeck-pattern-missing-fields")
                                .arg("fields", missing.join(", "))
                                .arg("ty", self.tcx.def_name(v.def))
                                .span(pat.span)
                                .fix(pat.span.shrink_to_hi(), "", "typeck-pattern-missing-fields.fix"),
                        );
                    }
                    self.res.pat_adts.insert(p, (adt, vi, idxs));
                } else {
                    for (_, fp) in fields {
                        self.check_pat(*fp, &Ty::error(), bm);
                    }
                }
                expected.clone()
            }
            PatKind::Ref(m, inner) => {
                let mt = if *m { Mutbl::Mut } else { Mutbl::Not };
                let s = self.shallow(&expected);
                let inner_ty = match s.kind() {
                    TyKind::Ref(_, em, i) => {
                        if *em != mt {
                            self.demand_eq(pat.span, &expected, &Ty::mk_ref(Region::Erased, mt, i.clone()));
                        }
                        i.clone()
                    }
                    _ => {
                        let v = self.inf.new_var();
                        self.demand_eq(pat.span, &expected, &Ty::mk_ref(Region::Erased, mt, v.clone()));
                        v
                    }
                };
                self.check_pat(*inner, &inner_ty, BindingMode::ByValue);
                expected.clone()
            }
            PatKind::Or(alts) => {
                for a in alts {
                    self.check_pat(*a, &expected, bm);
                }
                expected.clone()
            }
            PatKind::Slice { prefix, rest, suffix } => {
                let s = self.structurally_resolve(&expected, pat.span);
                let n = prefix.len() + suffix.len();
                let (elem, rest_ty) = match s.kind() {
                    TyKind::Array(e, c) => {
                        // 前のパターンで決まった長さ（推論変数の値）を先に読む
                        let c = &self.inf.deep_const(c);
                        let rest_ty = match c {
                            Const::Val(len) => {
                                let ok = if rest.is_some() { n as u64 <= *len } else { n as u64 == *len };
                                if !ok {
                                    self.err(
                                        Diagnostic::error("E2070", if rest.is_some() { "typeck-slice-pattern-len-min" } else { "typeck-slice-pattern-len" })
                                            .arg("found", n)
                                            .arg("expected", *len)
                                            .span(pat.span),
                                    );
                                    Ty::error()
                                } else {
                                    Ty::new(TyKind::Array(e.clone(), Const::Val(len.saturating_sub(n as u64))))
                                }
                            }
                            Const::Error => Ty::error(),
                            // 長さが型引数の配列：長さは実行時に調べ、残りは `[N - k]T`
                            Const::Param(..) | Const::Op(..) | Const::Assoc(..) => Ty::new(TyKind::Array(e.clone(), Const::sub(c.clone(), n as u64))),
                            // 長さがまだ決まっていない：`..` のないパターンなら、要素の数が長さになる（`for [a, b] in s.array_windows()`）
                            Const::Infer(_) if rest.is_none() => {
                                self.demand_eq(pat.span, &s, &Ty::new(TyKind::Array(e.clone(), Const::Val(n as u64))));
                                Ty::error()
                            }
                            Const::Infer(_) => {
                                self.err(Diagnostic::error("E2072", "typeck-slice-pattern-generic-len").arg("ty", self.ty_str(&s)).span(pat.span));
                                Ty::error()
                            }
                        };
                        (e.clone(), rest_ty)
                    }
                    TyKind::Slice(e) => (e.clone(), s.clone()),
                    TyKind::Error => (Ty::error(), Ty::error()),
                    _ => {
                        self.err(Diagnostic::error("E2069", "typeck-slice-pattern-type").arg("ty", self.ty_str(&s)).span(pat.span));
                        (Ty::error(), Ty::error())
                    }
                };
                for x in prefix.iter().chain(suffix.iter()) {
                    self.check_pat(*x, &elem, bm);
                }
                if let Some(Some(r)) = rest {
                    // スライスの残り `[]T` は大きさが決まらないので、値では束縛できない（参照で照合する）
                    let r_mut = matches!(&self.body.pat(*r).kind, PatKind::Binding { local, .. } if self.body.locals[*local as usize].mutable);
                    if matches!(s.kind(), TyKind::Slice(_)) && (bm == BindingMode::ByValue || r_mut) {
                        self.err(Diagnostic::error("E2071", "typeck-slice-rest-unsized").span(self.body.pat(*r).span));
                        self.check_pat(*r, &Ty::error(), bm);
                    } else {
                        self.check_pat(*r, &rest_ty, bm);
                    }
                }
                expected.clone()
            }
        };
        self.write_pat(p, t);
    }

    fn write_pat(&mut self, p: PatId, t: Ty) {
        self.res.pat_tys[p as usize] = t;
    }

    fn lit_ty_for_pat(&mut self, l: &Lit, expected: &Ty) -> Ty {
        match l {
            Lit::Int(_, Some(s)) => Ty::int(IntTy::from_name(s).unwrap()),
            Lit::Int(..) => {
                let s = self.shallow(expected);
                if s.is_integral() {
                    s
                } else {
                    self.inf.new_int_var()
                }
            }
            Lit::Float(..) => {
                self.err(Diagnostic::error("E2046", "typeck-float-pattern").span(Span::DUMMY));
                Ty::error()
            }
            Lit::Bool(_) => Ty::bool(),
            Lit::Char(_) => Ty::new(TyKind::Char),
            Lit::Byte(_) => Ty::int(IntTy::U8),
            Lit::Str(_) => Ty::mk_ref(Region::Erased, Mutbl::Not, Ty::new(TyKind::Str)),
            Lit::ByteStr(_) => Ty::error(),
        }
    }

    fn pat_adt(&mut self, _p: PatId, res: Res, expected: &Ty, span: Span) -> Option<(DefId, usize, Substs)> {
        let Res::Def(d) = res else { return None };
        let def = self.tcx.def(d);
        let (adt, vi) = match def.kind {
            DefKind::Struct => (d, 0),
            DefKind::Variant => {
                let p = def.parent.unwrap();
                (p, self.tcx.adt(p).variant_index(d).unwrap())
            }
            _ => {
                self.err(Diagnostic::error("E2047", "typeck-not-a-pattern").arg("name", self.tcx.def_name(d)).span(span));
                return None;
            }
        };
        let substs = self.tcx.fresh_substs_for(&mut self.inf, adt);
        let t = Ty::new(TyKind::Adt(adt, substs.clone()));
        if !self.demand_eq(span, expected, &t) {
            return None;
        }
        Some((adt, vi, substs))
    }

    fn check_irrefutable(&mut self, p: PatId) {
        self.matches.push((p, true));
    }

    // ================= finish =================

    fn finish(&mut self) {
        self.select_where_possible();
        self.recheck_consts(true);
        // 整数・浮動小数点の既定型
        for i in 0..self.inf.vars.len() {
            if self.inf.vars[i].0.is_none() {
                match self.inf.vars[i].1 {
                    VarKind::Int => self.inf.vars[i].0 = Some(Ty::int(IntTy::I32)),
                    VarKind::Float => self.inf.vars[i].0 = Some(Ty::new(TyKind::Float(FloatTy::F64))),
                    _ => {}
                }
            }
        }
        self.select_where_possible();
        for o in std::mem::take(&mut self.pending) {
            match self.tcx.select(&mut self.inf, &self.env, &o.tr) {
                SelectResult::Ok(_) => {}
                SelectResult::NoImpl => self.report_unsatisfied(&o.tr, o.span),
                SelectResult::Ambiguous => {
                    let st = self.resolve(&o.tr.self_ty());
                    if !st.has_error() && o.span != Span::DUMMY && self.reported_unknown.insert(o.span) {
                        let d = self.unknown_ty_diag(&st);
                        self.err(d.span(o.span));
                    }
                }
            }
        }
        // 書き戻し：すべての型を確定させる
        let n = self.res.expr_tys.len();
        for i in 0..n {
            let t = self.res.expr_tys[i].clone();
            let r = self.final_ty(&t, self.body.exprs[i].span);
            self.res.expr_tys[i] = r;
        }
        for i in 0..self.res.pat_tys.len() {
            let t = self.res.pat_tys[i].clone();
            let r = self.final_ty(&t, self.body.pats[i].span);
            self.res.pat_tys[i] = r;
        }
        for i in 0..self.res.local_tys.len() {
            let t = self.res.local_tys[i].clone();
            let r = self.final_ty(&t, self.body.locals[i].span);
            self.res.local_tys[i] = r;
        }
        let fix_substs = |fcx: &mut Self, s: &Substs| -> Substs {
            s.iter()
                .map(|a| match a {
                    GenericArg::Ty(t) => GenericArg::Ty(fcx.final_ty(t, Span::DUMMY)),
                    GenericArg::Const(c) => GenericArg::Const(match fcx.inf.shallow_const(c) {
                        Const::Infer(_) => Const::Error,
                        x => x,
                    }),
                    x => x.clone(),
                })
                .collect::<Vec<_>>()
                .into()
        };
        let callees: Vec<(ExprId, (DefId, Substs))> = self.res.callees.iter().map(|(k, v)| (*k, v.clone())).collect();
        for (k, (d, s)) in callees {
            let s2 = fix_substs(self, &s);
            self.check_dyn_callee(d, &s2, self.body.exprs[k as usize].span);
            self.res.callees.insert(k, (d, s2));
        }
        let ops: Vec<(ExprId, OpKind)> = self.res.op_kinds.iter().map(|(k, v)| (*k, v.clone())).collect();
        for (k, o) in ops {
            if let OpKind::Overloaded { method, substs, by_ref, negate } = o {
                let s2 = fix_substs(self, &substs);
                // 組込み型どうしの比較は組込み演算にする
                let st = s2[0].ty();
                let is_prim = matches!(st.kind(), TyKind::Bool | TyKind::Char | TyKind::Int(_) | TyKind::Float(_)) || st.is_unit();
                if is_prim && by_ref {
                    self.res.op_kinds.insert(k, OpKind::Builtin);
                    continue;
                }
                self.res.op_kinds.insert(k, OpKind::Overloaded { method, substs: s2, by_ref, negate });
            }
        }
        let adjs: Vec<(ExprId, Vec<Adjust>)> = self.res.adjustments.iter().map(|(k, v)| (*k, v.clone())).collect();
        for (k, v) in adjs {
            let v2 = v
                .into_iter()
                .map(|a| match a {
                    Adjust::Deref(Some((d, s, t))) => Adjust::Deref(Some((d, fix_substs(self, &s), self.final_ty(&t, Span::DUMMY)))),
                    Adjust::ReifyFnPtr(t) => Adjust::ReifyFnPtr(self.final_ty(&t, Span::DUMMY)),
                    Adjust::DynUnsize(t) => Adjust::DynUnsize(self.final_ty(&t, Span::DUMMY)),
                    x => x,
                })
                .collect();
            self.res.adjustments.insert(k, v2);
        }
        let fors: Vec<(ExprId, ForInfo)> = self.res.for_info.iter().map(|(k, v)| (*k, v.clone())).collect();
        for (k, f) in fors {
            let fi = ForInfo {
                into_iter: f.into_iter.map(|(d, s)| (d, fix_substs(self, &s))),
                next: (f.next.0, fix_substs(self, &f.next.1)),
                iter_ty: self.final_ty(&f.iter_ty, Span::DUMMY),
                item_ty: self.final_ty(&f.item_ty, Span::DUMMY),
            };
            self.res.for_info.insert(k, fi);
        }
        let tries: Vec<(ExprId, TryInfo)> = self.res.try_info.iter().map(|(k, v)| (*k, v.clone())).collect();
        for (k, t) in tries {
            let ti = TryInfo {
                is_option: t.is_option,
                is_cf: t.is_cf,
                from: t.from.map(|(d, s)| (d, fix_substs(self, &s))),
                ok_ty: self.final_ty(&t.ok_ty, Span::DUMMY),
                err_ty: self.final_ty(&t.err_ty, Span::DUMMY),
            };
            self.res.try_info.insert(k, ti);
        }
        let fmts: Vec<(ExprId, FmtInfo)> = self.res.fmt_info.iter().map(|(k, v)| (*k, v.clone())).collect();
        for (k, f) in fmts {
            let arg_fns = f.arg_fns.iter().map(|(d, s)| (*d, fix_substs(self, s))).collect();
            self.res.fmt_info.insert(k, FmtInfo { pieces: f.pieces, arg_fns, first_arg: f.first_arg });
        }
        let idx: Vec<(ExprId, IndexOverload)> = self.res.index_overloads.iter().map(|(k, v)| (*k, v.clone())).collect();
        for (k, o) in idx {
            let io = IndexOverload {
                index: (o.index.0, fix_substs(self, &o.index.1)),
                index_mut: o.index_mut.map(|(d, s)| (d, fix_substs(self, &s))),
            };
            self.res.index_overloads.insert(k, io);
        }
        let ders: Vec<(ExprId, (DefId, Substs))> = self.res.deref_overloads.iter().map(|(k, v)| (*k, v.clone())).collect();
        for (k, (d, s)) in ders {
            let s2 = fix_substs(self, &s);
            self.res.deref_overloads.insert(k, (d, s2));
        }
        let cls: Vec<(ExprId, ClosureInfo)> = self.res.closures.iter().map(|(k, v)| (*k, v.clone())).collect();
        for (k, c) in cls {
            let ci = ClosureInfo {
                inputs: c.inputs.iter().map(|t| self.final_ty(t, Span::DUMMY)).collect(),
                output: self.final_ty(&c.output, Span::DUMMY),
                captures: c.captures.iter().map(|x| Capture { local: x.local, mode: x.mode, ty: self.final_ty(&x.ty, Span::DUMMY) }).collect(),
                kind: c.kind,
                as_fn_ptr: c.as_fn_ptr,
            };
            self.tcx.closure_sigs.borrow_mut().insert(
                (self.owner, k),
                ClosureSig { inputs: ci.inputs.clone(), output: ci.output.clone(), kind: ci.kind, has_env: !ci.captures.is_empty() },
            );
            self.res.closures.insert(k, ci);
        }
        self.check_casts();
        self.check_int_lits();
        for (e, t, n) in std::mem::take(&mut self.repeats) {
            let t = self.resolve(&t);
            if n > 1 && !self.tcx.builtin_copy(&self.inf, &self.env, &t, 0).unwrap_or(true) {
                self.err(Diagnostic::error("E2048", "typeck-repeat-not-copy").arg("ty", self.tcx.ty_str(&t)).span(self.span(e)));
            }
        }
        if !self.res.tainted {
            for (id, is_let) in std::mem::take(&mut self.matches) {
                exhaust::check(self.tcx, self.body, &self.res, id, is_let);
            }
            self.check_deref_mut_uses();
        }
    }

    // ---------------- DerefMut ----------------

    /// 可変な場所として使われる式をたどり、途中の Deref トレイトによる参照外しが DerefMut も
    /// 実装していることを確かめる（§5.4.5）。実装していなければ E2059
    fn check_deref_mut_uses(&mut self) {
        if self.tcx.lang("DerefMut").is_none() {
            return;
        }
        let mut reported = HashSet::new();
        for i in 0..self.body.exprs.len() as ExprId {
            match &self.body.expr(i).kind {
                ExprKind::Assign(l, _) | ExprKind::AssignOp(_, l, _) => self.mut_place(*l, &mut reported),
                ExprKind::AddrOf(true, x) => self.mut_place(*x, &mut reported),
                ExprKind::Call(callee, _) => {
                    // FnMut の呼出しは呼び出す値を可変借用する
                    if self.res.closure_calls.get(&i).map(|c| c.mode == CallMode::Mut && c.derefs == 0).unwrap_or(false) {
                        self.mut_place(*callee, &mut reported);
                    }
                }
                _ => {}
            }
            // 自動的な可変借用（&mut self のメソッドの受け手、&mut への型強制）
            let adj = self.res.adjustments.get(&i).cloned().unwrap_or_default();
            if let Some(k) = adj.iter().rposition(|a| matches!(a, Adjust::Borrow(Mutbl::Mut))) {
                let before_borrow = adj[..k].iter().rposition(|a| matches!(a, Adjust::Borrow(_)));
                let start = before_borrow.map(|b| b + 1).unwrap_or(0);
                for a in &adj[start..k] {
                    if let Adjust::Deref(Some((_, s, _))) = a {
                        self.require_deref_mut(s, i, &mut reported);
                    }
                }
                if before_borrow.is_none() {
                    self.mut_place_unadjusted(i, &mut reported);
                }
            }
        }
    }

    /// e（調整後の値）が可変な場所として使われる
    fn mut_place(&mut self, e: ExprId, reported: &mut HashSet<ExprId>) {
        let adj = self.res.adjustments.get(&e).cloned().unwrap_or_default();
        let last_borrow = adj.iter().rposition(|a| matches!(a, Adjust::Borrow(_)));
        // 配列をスライスとして添字を付ける自動借用（`arr[1..3]` の `&arr → &[]T`）は、
        // 可変な場所として使われるなら可変借用にする（`arr[1..3].reverse()`、`arr[..2] = …` など）
        if let Some(k) = last_borrow {
            if matches!(adj[k], Adjust::Borrow(Mutbl::Not)) && matches!(adj.get(k + 1), Some(Adjust::Unsize)) {
                let mut adj2 = adj.clone();
                adj2[k] = Adjust::Borrow(Mutbl::Mut);
                self.res.adjustments.insert(e, adj2);
                let before_borrow = adj[..k].iter().rposition(|a| matches!(a, Adjust::Borrow(_)));
                for a in &adj[before_borrow.map(|b| b + 1).unwrap_or(0)..k] {
                    if let Adjust::Deref(Some((_, s, _))) = a {
                        self.require_deref_mut(s, e, reported);
                    }
                }
                if before_borrow.is_none() {
                    self.mut_place_unadjusted(e, reported);
                }
                return;
            }
        }
        for a in &adj[last_borrow.map(|k| k + 1).unwrap_or(0)..] {
            if let Adjust::Deref(Some((_, s, _))) = a {
                self.require_deref_mut(s, e, reported);
            }
        }
        if last_borrow.is_none() {
            self.mut_place_unadjusted(e, reported);
        }
    }

    fn mut_place_unadjusted(&mut self, e: ExprId, reported: &mut HashSet<ExprId>) {
        match self.body.expr(e).kind.clone() {
            ExprKind::Field(b, _) | ExprKind::TupleField(b, _) | ExprKind::Index(b, _) => self.mut_place(b, reported),
            ExprKind::Unary(UnOp::Deref, x) => {
                if let Some((_, s)) = self.res.deref_overloads.get(&e).cloned() {
                    self.require_deref_mut(&s, x, reported);
                    self.mut_place(x, reported);
                }
                // 参照・生ポインタの参照外しの先の可変性は借用検査で調べる
            }
            _ => {}
        }
    }

    fn require_deref_mut(&mut self, s: &Substs, e: ExprId, reported: &mut HashSet<ExprId>) {
        let Some(dm) = self.tcx.lang("DerefMut") else { return };
        let Some(GenericArg::Ty(t)) = s.first() else { return };
        if t.has_error() || reported.contains(&e) {
            return;
        }
        let tr = TraitRef { def: dm, substs: s.clone() };
        let mut probe = self.inf.clone();
        if matches!(self.tcx.select(&mut probe, &self.env, &tr), SelectResult::Ok(_)) {
            return;
        }
        reported.insert(e);
        let ts = self.tcx.ty_str(t);
        self.err(Diagnostic::error("E2059", "typeck-deref-mut-missing").arg("ty", &ts).span(self.span(e)).note("typeck-deref-mut-missing.note"));
    }

    fn final_ty(&mut self, t: &Ty, span: Span) -> Ty {
        let r = self.resolve(t);
        let r = self.tcx.normalize(&mut self.inf, &self.env, &r);
        let r = self.resolve(&r);
        if r.has_infer() || infer::has_const_infer(&r) {
            if !self.res.tainted && span != Span::DUMMY && self.reported_unknown.insert(span) {
                let d = self.unknown_ty_diag(&r);
                self.err(d.span(span));
            }
            self.res.tainted = true;
            struct E;
            impl TyFolder for E {
                fn fold_ty(&mut self, t: &Ty) -> Ty {
                    if let TyKind::Infer(_) = t.kind() {
                        return Ty::error();
                    }
                    self.super_fold_ty(t)
                }
                fn fold_const(&mut self, c: &Const) -> Const {
                    if let Const::Infer(_) = c {
                        return Const::Error;
                    }
                    self.super_fold_const(c)
                }
            }
            return E.fold_ty(&r);
        }
        r
    }

    /// `as` の先が数・文字・論理値・生ポインタ以外（参照・構造体・列挙型・関数ポインタ・タプル・配列）か
    fn is_coercion_cast_target(&mut self, t: &Ty) -> bool {
        matches!(
            self.shallow(t).kind(),
            TyKind::Ref(..) | TyKind::Adt(..) | TyKind::FnPtr(..) | TyKind::Tuple(..) | TyKind::Array(..)
        )
    }

    fn check_casts(&mut self) {
        for (e, from, to) in std::mem::take(&mut self.casts) {
            let f = self.resolve(&from);
            let t = self.resolve(&to);
            use TyKind::*;
            let ok = match (f.kind(), t.kind()) {
                (Error, _) | (_, Error) => true,
                (Int(_), Int(_)) | (Int(_), Float(_)) | (Float(_), Int(_)) | (Float(_), Float(_)) => true,
                (Bool, Int(_)) | (Char, Int(_)) => true,
                (Int(IntTy::U8), Char) => true,
                (Ptr(..), Ptr(..)) | (Ptr(..), Int(_)) | (Int(_), Ptr(..)) => true,
                (Ref(_, m1, a), Ptr(m2, b)) => (m1 == m2 || *m2 == Mutbl::Not) && (a == b || matches!((a.kind(), b.kind()), (Array(x, _), _) if x == b)),
                (FnPtr(_), Ptr(..)) | (FnPtr(_), Int(_)) | (FnDef(..), Ptr(..)) => true,
                (Adt(d, _), Int(_)) => {
                    let a = self.tcx.adt(*d);
                    a.is_enum && a.variants.iter().all(|v| v.fields.is_empty())
                }
                _ => f == t,
            };
            if !ok {
                self.err(
                    Diagnostic::error("E2049", "typeck-bad-cast")
                        .arg("from", self.tcx.ty_str(&f))
                        .arg("to", self.tcx.ty_str(&t))
                        .span(self.span(e)),
                );
            }
        }
    }

    fn check_int_lits(&mut self) {
        for (e, v, neg) in std::mem::take(&mut self.int_lits) {
            let t = self.resolve(&self.res.expr_tys[e as usize].clone());
            if let TyKind::Int(i) = t.kind() {
                let fits = if neg { v <= i.min().unsigned_abs() } else { v <= i.max() };
                if !fits {
                    self.err(
                        Diagnostic::error("E2003", "typeck-int-lit-range")
                            .arg("value", if neg { format!("-{}", v) } else { v.to_string() })
                            .arg("ty", i.name())
                            .arg("min", i.min())
                            .arg("max", i.max())
                            .span(self.span(e)),
                    );
                }
            }
        }
    }
}

/// `..` を含むパターン要素の位置を、実際のフィールド番号に対応付ける
fn expand_rest(n_pats: usize, rest: Option<usize>, n_fields: usize) -> Option<Vec<usize>> {
    match rest {
        None => {
            if n_pats != n_fields {
                return None;
            }
            Some((0..n_pats).collect())
        }
        Some(r) => {
            if n_pats > n_fields {
                return None;
            }
            let mut v: Vec<usize> = (0..r).collect();
            let tail = n_pats - r;
            v.extend(n_fields - tail..n_fields);
            Some(v)
        }
    }
}

/// 捕捉の解析での、外側の変数の使われ方
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CapUse {
    /// 読む（コピー・共有借用）
    Read,
    /// 値をムーブする
    Move,
    /// 書き換える・可変借用する
    Mut,
    /// 参照の先を書き換える（`*r = v`）
    MutDeref,
}

#[derive(Clone, Copy, Default, Debug)]
struct CapFlags {
    moved: bool,
    mutated: bool,
    mut_deref: bool,
}

#[derive(Default)]
struct CapAcc {
    order: Vec<LocalId>,
    flags: HashMap<LocalId, CapFlags>,
}

impl CapAcc {
    fn record(&mut self, l: LocalId, u: CapUse) {
        if !self.flags.contains_key(&l) {
            self.order.push(l);
        }
        let f = self.flags.entry(l).or_default();
        match u {
            CapUse::Read => {}
            CapUse::Move => f.moved = true,
            CapUse::Mut => f.mutated = true,
            CapUse::MutDeref => f.mut_deref = true,
        }
    }
}

/// 型が長さの式（`[N + 1]T` など）を含むか
fn has_len_expr(t: &Ty) -> bool {
    let mut f = false;
    t.walk(&mut |x| {
        if let TyKind::Array(_, Const::Op(..)) = x.kind() {
            f = true;
        }
    });
    f
}
