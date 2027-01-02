//! HIR から MIR を作る（詳細設計書 6.2）

use crate::ctx::*;
use crate::hir::{self, Builtin, ExprId, ExprKind, LocalId, PatId, PatKind, Stmt};
use crate::mir::*;
use crate::typeck::traits::ParamEnv;
use crate::typeck::{Adjust, BindingMode, CallMode, CaptureMode, FmtCount, FmtPiece, OpKind, TypeckResults};
use crate::ty::*;
use std::collections::HashMap;
use std::rc::Rc;
use tsr_diag::Span;
use tsr_syntax::ast::{BinOp, Lit, UnOp as AUnOp};

enum Val {
    Place(Place),
    Rv(Rvalue),
    Op(Operand),
}

struct LoopCtx {
    brk: BB,
    cont: BB,
    dest: Option<Place>,
    depth: usize,
}

pub struct Builder<'a> {
    tcx: &'a Tcx,
    hir: &'a hir::Body,
    tr: &'a TypeckResults,
    env: ParamEnv,
    locals: Vec<LocalDecl>,
    blocks: Vec<BlockData>,
    cur: BB,
    var_map: HashMap<LocalId, Local>,
    /// クロージャ本体の中で、捕捉した外側の変数を指す場所（環境のフィールド）
    upvar_map: HashMap<LocalId, Place>,
    /// match のガードを評価するための束縛中（束縛を参照として作る。§6.3）
    guard_mode: bool,
    scopes: Vec<Vec<Local>>,
    /// 生存期間を延長した一時値（`let x = &一時値` の一時値は x と同じ所まで生きる）
    extended: HashMap<ExprId, Place>,
    /// スコープ終了時に StorageDead を出す変数
    storage: Vec<Vec<Local>>,
    loops: Vec<LoopCtx>,
    unsafe_depth: u32,
    owner: DefId,
    ret_ty: Ty,
    arg_count: usize,
    caller_loc: Option<Local>,
    /// 中身を取り出して持つ Box の変数（変数 → 中身の型）。Box として丸ごと使われず、中身のフィールドを
    /// 個別にムーブしうる変数は、束縛するときに中身を取り出して普通の局所変数にする（§7.2a 条項 4）
    unboxed: HashMap<LocalId, Ty>,
}

impl Tcx {
    /// 型が解放処理を必要とする可能性があるか（型引数は「可能性あり」）
    pub fn may_need_drop(&self, t: &Ty) -> bool {
        self.needs_drop_inner(t, 0)
    }
    fn needs_drop_inner(&self, t: &Ty, depth: u32) -> bool {
        if depth > 16 {
            return true;
        }
        match t.kind() {
            TyKind::Bool | TyKind::Char | TyKind::Int(_) | TyKind::Float(_) | TyKind::Str | TyKind::Never => false,
            TyKind::Ref(..) | TyKind::Ptr(..) | TyKind::FnDef(..) | TyKind::FnPtr(_) | TyKind::Error => false,
            TyKind::Tuple(v) => v.iter().any(|x| self.needs_drop_inner(x, depth + 1)),
            TyKind::Array(e, _) | TyKind::Slice(e) => self.needs_drop_inner(e, depth + 1),
            TyKind::Adt(d, s) => {
                // ManuallyDrop[T] は中身を自動では解放しない（§13）
                if self.is_lang(*d, "ManuallyDrop") {
                    return false;
                }
                if self.drop_impl_of(*d).is_some() {
                    return true;
                }
                let a = self.adt(*d);
                // 共用体は中身を解放しない（どのフィールドが有効か分からない。§3.4a）
                if a.is_union {
                    return false;
                }
                a.variants.iter().any(|v| v.fields.iter().any(|f| self.needs_drop_inner(&subst(&f.ty, s), depth + 1)))
            }
            TyKind::Closure(..) => t.closure_upvars().unwrap_or_default().iter().any(|x| self.needs_drop_inner(x, depth + 1)),
            TyKind::Param(..) | TyKind::Projection(..) | TyKind::Opaque(..) | TyKind::Dyn(..) | TyKind::Infer(_) => true,
        }
    }
    /// 値の解放処理が、その型に含まれる参照の先を読む可能性があるか（借用の生存期間の計算に使う）。
    /// 標準ライブラリの入れ物（Vec・Box・Rc・HashMap など）の解放は中身を解放するだけなので、
    /// 中身の型が参照の先を読まなければ読まない（Rust の may_dangle に相当）
    pub fn drop_observes_refs(&self, t: &Ty) -> bool {
        self.drop_observes_inner(t, 0)
    }
    fn drop_observes_inner(&self, t: &Ty, depth: u32) -> bool {
        if depth > 16 {
            return true;
        }
        match t.kind() {
            TyKind::Bool | TyKind::Char | TyKind::Int(_) | TyKind::Float(_) | TyKind::Str | TyKind::Never => false,
            TyKind::Ref(..) | TyKind::Ptr(..) | TyKind::FnDef(..) | TyKind::FnPtr(_) | TyKind::Error => false,
            TyKind::Tuple(v) => v.iter().any(|x| self.drop_observes_inner(x, depth + 1)),
            TyKind::Array(e, _) | TyKind::Slice(e) => self.drop_observes_inner(e, depth + 1),
            TyKind::Adt(d, s) => {
                if self.is_lang(*d, "ManuallyDrop") {
                    return false;
                }
                if self.drop_impl_of(*d).is_some() {
                    let container = ["Vec", "Box", "Rc", "HashMap", "VecIntoIter", "ArrayIntoIter", "String"].iter().any(|n| self.is_lang(*d, n));
                    if !container {
                        return self.may_need_drop(t);
                    }
                    return s.iter().any(|g| match g {
                        GenericArg::Ty(x) => self.drop_observes_inner(x, depth + 1),
                        _ => false,
                    });
                }
                let a = self.adt(*d);
                a.variants.iter().any(|v| v.fields.iter().any(|f| self.drop_observes_inner(&subst(&f.ty, s), depth + 1)))
            }
            TyKind::Param(..) | TyKind::Projection(..) | TyKind::Opaque(..) | TyKind::Dyn(..) | TyKind::Closure(..) | TyKind::Infer(_) => true,
        }
    }
    pub fn drop_impl_of(&self, adt: DefId) -> Option<DefId> {
        let dr = self.lang("Drop")?;
        self.trait_impls.get(&dr)?.iter().copied().find(|i| matches!(self.impls[i].self_ty.kind(), TyKind::Adt(a, _) if *a == adt))
    }
    pub fn variant_index_by_name(&self, adt: DefId, name: &str) -> u32 {
        self.adt(adt).variants.iter().position(|v| v.name == name).unwrap_or(0) as u32
    }
}

pub fn build_all(tcx: &mut Tcx, mut cache: Option<&mut crate::frontcache::FrontCache>) {
    let mut ds: Vec<DefId> = tcx.typeck.keys().copied().collect();
    ds.sort();
    let mut out = vec![];
    let mut subs = vec![];
    for d in ds {
        // 増分コンパイル：型検査を省いた本体は、前回の MIR を使う
        if let Some(c) = cache.as_deref_mut() {
            if let Some(l) = c.loaded.remove(&d) {
                for (k, h, r) in l.bck {
                    c.bck.insert((d, k), (h, r));
                }
                match l.pre {
                    // 借用検査の前の MIR を置き、drop を展開した MIR は借用検査の後で使う
                    Some((m, ss)) => {
                        out.push((d, m));
                        for (k, b) in ss {
                            subs.push(((d, k), b));
                        }
                        c.elab.insert((d, None), l.elab);
                        for (k, b) in l.elab_subs {
                            c.elab.insert((d, Some(k)), b);
                        }
                    }
                    // drop を展開した MIR を置く（借用検査をやり直すときは rebuild で作り直す）
                    None => {
                        out.push((d, l.elab));
                        c.elaborated.insert((d, None));
                        for (k, b) in l.elab_subs {
                            subs.push(((d, k), b));
                            c.elaborated.insert((d, Some(k)));
                        }
                    }
                }
                continue;
            }
        }
        let tr = tcx.typeck[&d].clone();
        if tr.tainted {
            continue;
        }
        let hir = tcx.hir[&d].clone();
        let b = build_body(tcx, d, &hir, &tr, BodyKind::Fn);
        let mut mine = vec![];
        for &c in &hir.closures {
            let cb = build_body(tcx, d, &hir, &tr, BodyKind::Closure(c));
            mine.push((c, cb));
        }
        // comptime ブロック
        for (i, e) in hir.exprs.iter().enumerate() {
            if let ExprKind::Comptime(x, _) = e.kind {
                let _ = x;
                let cb = build_body(tcx, d, &hir, &tr, BodyKind::Comptime(i as u32));
                mine.push((i as u32, cb));
            }
        }
        if let Some(c) = cache.as_deref_mut() {
            c.stage(d, tr.clone(), &b, &mine);
        }
        out.push((d, b));
        for (k, cb) in mine {
            subs.push(((d, k), cb));
        }
    }
    for (d, b) in out {
        tcx.mir.insert(d, Rc::new(b));
    }
    for (k, b) in subs {
        tcx.mir_sub.insert(k, Rc::new(b));
    }
}

/// 型検査の結果から、借用検査の前の MIR を作り直す（増分コンパイルで、drop を展開した MIR だけを読み込んだ本体の
/// 借用検査をやり直すとき）。sub は None なら本体、Some(番号) ならクロージャ・comptime ブロック
pub fn rebuild(tcx: &Tcx, d: DefId, sub: Option<u32>) -> Body {
    let hir = tcx.hir[&d].clone();
    let tr = tcx.typeck[&d].clone();
    let kind = match sub {
        None => BodyKind::Fn,
        Some(k) if hir.closures.contains(&k) => BodyKind::Closure(k),
        Some(k) => BodyKind::Comptime(k),
    };
    build_body(tcx, d, &hir, &tr, kind)
}

pub fn build_body(tcx: &Tcx, d: DefId, hir: &hir::Body, tr: &TypeckResults, kind: BodyKind) -> Body {
    let env = tcx.param_env(d);
    let (ret_ty, inputs, params, root): (Ty, Vec<Ty>, Vec<PatId>, ExprId) = match &kind {
        BodyKind::Fn => match tcx.def(d).kind {
            DefKind::Const | DefKind::Static => (erase_regions(&tcx.const_tys.get(&d).cloned().unwrap_or_else(Ty::error)), vec![], vec![], hir.value),
            _ => {
                let sig = tcx.fn_sig(d);
                (erase_regions(&sig.output), sig.inputs.iter().map(erase_regions).collect(), hir.params.clone(), hir.value)
            }
        },
        BodyKind::Closure(e) => {
            let ExprKind::Closure { params, body, .. } = &hir.expr(*e).kind else { unreachable!() };
            let ci = &tr.closures[e];
            // 捕捉した変数があれば、環境を第1引数に取る（Fn は &環境、FnMut は &mut 環境、FnOnce は環境の値）
            let mut inputs = vec![];
            if !ci.captures.is_empty() {
                inputs.push(closure_env_param_ty(tcx, d, *e, ci));
            }
            inputs.extend(ci.inputs.iter().cloned());
            (ci.output.clone(), inputs, params.iter().map(|p| p.0).collect(), *body)
        }
        BodyKind::Comptime(e) => {
            let ExprKind::Comptime(x, _) = &hir.expr(*e).kind else { unreachable!() };
            (tr.expr_ty(*e).clone(), vec![], vec![], *x)
        }
        BodyKind::Const => unreachable!(),
    };
    let mut b = Builder {
        tcx,
        hir,
        tr,
        env,
        locals: vec![],
        blocks: vec![],
        cur: 0,
        var_map: HashMap::new(),
        upvar_map: HashMap::new(),
        guard_mode: false,
        scopes: vec![vec![]],
        extended: HashMap::new(),
        storage: vec![vec![]],
        loops: vec![],
        unsafe_depth: if tcx.fn_sigs.get(&d).map(|s| s.is_unsafe).unwrap_or(false) && kind == BodyKind::Fn { 1 } else { 0 },
        owner: d,
        ret_ty: ret_ty.clone(),
        arg_count: inputs.len(),
        caller_loc: None,
        unboxed: HashMap::new(),
    };
    b.unboxed = b.find_unboxed();
    let span = hir.expr(root).span;
    b.new_local(ret_ty.clone(), true, None, span, false);
    for t in &inputs {
        b.new_local(t.clone(), false, None, span, false);
    }
    let sig = if kind == BodyKind::Fn { tcx.fn_sigs.get(&d) } else { None };
    if sig.map(|s| s.loc_param).unwrap_or(false) {
        // 呼出し元の位置の隠れ引数。@track_caller でなければ受け取るだけで、パニックには自分の位置を使う
        let l = b.new_local(Ty::str_ref(), false, None, span, false);
        if sig.map(|s| s.track_caller).unwrap_or(false) {
            b.caller_loc = Some(l);
        }
        b.arg_count += 1;
    }
    b.cur = b.new_block();
    // クロージャの環境：捕捉した変数を環境のフィールドとして参照する
    let mut first_arg = 1;
    if let BodyKind::Closure(e) = &kind {
        let ci = &tr.closures[e];
        if !ci.captures.is_empty() {
            first_arg = 2;
            b.locals[1].name = Some("<closure env>".into());
            let env = if ci.kind == ClosureKind::FnOnce { Place::local(1) } else { Place::local(1).deref() };
            for (i, c) in ci.captures.iter().enumerate() {
                let f = env.field(i as u32, c.ty.clone());
                let p = match c.mode {
                    CaptureMode::ByRef | CaptureMode::ByMut => f.deref(),
                    CaptureMode::ByValue | CaptureMode::Reborrow => f,
                };
                b.upvar_map.insert(c.local, p);
            }
            if ci.kind == ClosureKind::FnOnce {
                b.schedule_drop(1);
            }
        }
    }
    // 引数パターン
    for (i, p) in params.iter().enumerate() {
        let arg = (i + first_arg) as Local;
        match &hir.pat(*p).kind {
            PatKind::Binding { local, sub: None } if b.unboxed.contains_key(local) => {
                // 中身を取り出して持つ Box の引数
                b.schedule_drop(arg);
                b.bind_pat(*p, Place::local(arg));
            }
            PatKind::Binding { local, sub: None } if tr.binding_modes.get(p) != Some(&BindingMode::ByRef(Mutbl::Not)) && tr.binding_modes.get(p) != Some(&BindingMode::ByRef(Mutbl::Mut)) => {
                let ld = &hir.locals[*local as usize];
                b.locals[arg as usize].mutable = ld.mutable;
                b.locals[arg as usize].name = Some(ld.name.clone());
                b.locals[arg as usize].is_user = true;
                b.locals[arg as usize].span = ld.span;
                b.var_map.insert(*local, arg);
                b.schedule_drop(arg);
            }
            _ => {
                b.schedule_drop(arg);
                b.bind_pat(*p, Place::local(arg));
            }
        }
    }
    let ret = Place::local(RETURN_PLACE);
    b.expr_into(ret.clone(), root);
    b.exit_scopes(0, span);
    b.terminate(TermKind::Return, span);
    // 終端のないブロック（到達不能）を閉じる
    for blk in b.blocks.iter_mut() {
        if blk.term.is_none() {
            blk.term = Some(Terminator { kind: TermKind::Unreachable, span });
        }
    }
    Body {
        owner: d,
        locals: b.locals,
        blocks: b.blocks,
        arg_count: b.arg_count,
        span: tcx.def(d).span,
        kind,
        elaborated: false,
        caller_loc: b.caller_loc,
    }
}

impl<'a> Builder<'a> {
    // ---------------- basic helpers ----------------
    fn new_local(&mut self, ty: Ty, mutable: bool, name: Option<String>, span: Span, is_user: bool) -> Local {
        self.locals.push(LocalDecl { ty, mutable, name, span, is_user });
        (self.locals.len() - 1) as Local
    }
    fn temp(&mut self, ty: Ty, span: Span) -> Local {
        let l = self.new_local(ty, true, None, span, false);
        self.push(StmtKind::StorageLive(l), span);
        self.storage.last_mut().unwrap().push(l);
        l
    }
    fn mark_storage(&mut self, l: Local) {
        if l as usize > self.arg_count_hint() {
            self.storage.last_mut().unwrap().push(l);
        }
    }
    fn arg_count_hint(&self) -> usize {
        self.arg_count
    }
    fn new_block(&mut self) -> BB {
        self.blocks.push(BlockData { stmts: vec![], term: None, is_unsafe: self.unsafe_depth > 0 });
        (self.blocks.len() - 1) as BB
    }
    fn push(&mut self, k: StmtKind, span: Span) {
        self.blocks[self.cur as usize].stmts.push(Statement { kind: k, span });
    }
    fn assign(&mut self, p: Place, rv: Rvalue, span: Span) {
        self.push(StmtKind::Assign(p, rv), span);
    }
    fn terminate(&mut self, k: TermKind, span: Span) {
        let blk = &mut self.blocks[self.cur as usize];
        if blk.term.is_none() {
            blk.term = Some(Terminator { kind: k, span });
        }
    }
    fn goto(&mut self, target: BB, span: Span) {
        self.terminate(TermKind::Goto(target), span);
    }
    /// 分岐後の継続ブロックへ移る
    fn switch_to(&mut self, b: BB) {
        self.cur = b;
    }
    fn dead_block(&mut self) {
        let b = self.new_block();
        self.cur = b;
    }
    fn span(&self, e: ExprId) -> Span {
        self.hir.expr(e).span
    }
    fn ety(&self, e: ExprId) -> Ty {
        if let Some(t) = self.unboxed_local(e) {
            return t;
        }
        self.tr.expr_ty(e).clone()
    }
    /// 中身を取り出して持つ Box の変数の式なら、中身の型
    fn unboxed_local(&self, e: ExprId) -> Option<Ty> {
        match &self.hir.expr(e).kind {
            ExprKind::Local(l) if !self.unboxed.is_empty() => self.unboxed.get(l).cloned(),
            _ => None,
        }
    }
    /// 式の調整。中身を取り出して持つ Box の変数では、最初の Box の参照外しを除く
    fn adjustments_of(&self, e: ExprId) -> Vec<Adjust> {
        let a = self.tr.adjustments.get(&e).cloned().unwrap_or_default();
        if self.unboxed_local(e).is_some() && !a.is_empty() {
            return a[1..].to_vec();
        }
        a
    }
    /// `*b`（b は中身を取り出して持つ Box の変数）か
    fn is_unboxed_deref(&self, e: ExprId) -> bool {
        matches!(&self.hir.expr(e).kind, ExprKind::Unary(AUnOp::Deref, x) if self.unboxed_local(*x).is_some())
    }

    /// 中身を取り出して持つ Box の変数を探す（§7.2a 条項 4）。対象は値で束縛した `Box[T]`（T は大きさが決まる）の
    /// 変数のうち、使う場所がすべて中身へのアクセス（`b.f`・`b.m()`・`*b`）で、クロージャに捕捉されず、
    /// ガードのある腕で束縛されず、中身の Copy でないフィールドを使うもの
    fn find_unboxed(&self) -> HashMap<LocalId, Ty> {
        let mut out = HashMap::new();
        let Some(boxd) = self.tcx.lang("Box") else { return out };
        let hir = self.hir;
        let n = hir.locals.len();
        let mut cand: Vec<Option<Ty>> = (0..n)
            .map(|l| match self.tr.local_tys.get(l).map(|t| t.kind()) {
                Some(TyKind::Adt(d, s)) if *d == boxd => match s.first() {
                    Some(GenericArg::Ty(t)) if !matches!(t.kind(), TyKind::Dyn(..) | TyKind::Str | TyKind::Slice(_)) && !t.has_params() => Some(t.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        if cand.iter().all(|c| c.is_none()) {
            return out;
        }
        let mut used_field = vec![false; n];
        let box_adj = |e: ExprId| -> bool {
            matches!(self.tr.adjustments.get(&e).and_then(|a| a.first()), Some(Adjust::Deref(Some((_, s, _)))) if self.is_box_deref(s))
        };
        // `*b` の b
        let mut deref_ok: std::collections::HashSet<ExprId> = Default::default();
        for (i, x) in hir.exprs.iter().enumerate() {
            if let ExprKind::Unary(AUnOp::Deref, y) = &x.kind {
                if self.tr.deref_overloads.get(&(i as ExprId)).is_some_and(|(_, s)| self.is_box_deref(s)) && self.tr.adjustments.get(y).map_or(true, |a| a.is_empty()) {
                    deref_ok.insert(*y);
                }
            }
        }
        let root_local = |mut e: ExprId| -> Option<LocalId> {
            loop {
                match &hir.expr(e).kind {
                    ExprKind::Field(b, _) | ExprKind::TupleField(b, _) => e = *b,
                    ExprKind::Unary(AUnOp::Deref, b) if deref_ok.contains(b) => e = *b,
                    ExprKind::Local(l) => return Some(*l),
                    _ => return None,
                }
            }
        };
        for (i, x) in hir.exprs.iter().enumerate() {
            let e = i as ExprId;
            match &x.kind {
                ExprKind::Local(l) => {
                    let l = *l as usize;
                    if l < n && cand[l].is_some() && !box_adj(e) && !deref_ok.contains(&e) {
                        cand[l] = None;
                    }
                }
                ExprKind::Field(..) | ExprKind::TupleField(..) => {
                    if let Some(l) = root_local(e) {
                        if (l as usize) < n && !self.is_copy(&self.tr.expr_ty(e).clone()) {
                            used_field[l as usize] = true;
                        }
                    }
                }
                ExprKind::Closure { .. } => {
                    if let Some(ci) = self.tr.closures.get(&e) {
                        for c in &ci.captures {
                            if (c.local as usize) < n {
                                cand[c.local as usize] = None;
                            }
                        }
                    }
                }
                ExprKind::Match(_, arms) => {
                    for a in arms {
                        if a.guard.is_some() {
                            let mut v = vec![];
                            pat_locals(hir, a.pat, &mut v);
                            for l in v {
                                cand[l as usize] = None;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        // 参照で束縛するパターンの変数は Box の型ではないので候補にならない。値で束縛する変数だけ残す
        for (pi, pt) in hir.pats.iter().enumerate() {
            if let PatKind::Binding { local, .. } = &pt.kind {
                if matches!(self.tr.binding_modes.get(&(pi as PatId)), Some(BindingMode::ByRef(_))) {
                    cand[*local as usize] = None;
                }
            }
        }
        for (l, c) in cand.into_iter().enumerate() {
            if let Some(t) = c {
                if used_field[l] {
                    out.insert(l as LocalId, t);
                }
            }
        }
        out
    }
    fn is_copy(&self, t: &Ty) -> bool {
        self.tcx.is_copy(&self.env, t)
    }
    fn schedule_drop(&mut self, l: Local) {
        let t = self.locals[l as usize].ty.clone();
        if self.tcx.may_need_drop(&t) {
            self.scopes.last_mut().unwrap().push(l);
        }
        self.mark_storage(l);
    }
    fn push_scope(&mut self) {
        self.scopes.push(vec![]);
        self.storage.push(vec![]);
    }
    fn pop_scope(&mut self, span: Span) {
        let s = self.scopes.pop().unwrap();
        for l in s.into_iter().rev() {
            self.emit_drop(Place::local(l), span);
        }
        let st = self.storage.pop().unwrap();
        let mut seen = std::collections::HashSet::new();
        for l in st.into_iter().rev() {
            if seen.insert(l) {
                self.push(StmtKind::StorageDead(l), span);
            }
        }
    }
    fn emit_drop(&mut self, p: Place, span: Span) {
        let next = self.new_block();
        self.terminate(TermKind::Drop { place: p, target: next }, span);
        self.switch_to(next);
    }
    /// 深さ depth より内側のスコープの解放処理を出力する（スコープ自体は残す）
    fn exit_scopes(&mut self, depth: usize, span: Span) {
        let drops: Vec<Local> = self.scopes[depth..].iter().rev().flat_map(|s| s.iter().rev().copied()).collect();
        for l in drops {
            self.emit_drop(Place::local(l), span);
        }
        let st: Vec<Local> = self.storage[depth..].iter().rev().flat_map(|s| s.iter().rev().copied()).collect();
        let mut seen = std::collections::HashSet::new();
        for l in st {
            if seen.insert(l) {
                self.push(StmtKind::StorageDead(l), span);
            }
        }
    }
    fn str_const(&self, s: &str) -> Operand {
        Operand::Const(Constant { kind: ConstKind::Str(s.into()), ty: Ty::str_ref() })
    }
    fn fn_const(&self, d: DefId, substs: Substs) -> Operand {
        Operand::Const(Constant { kind: ConstKind::FnDef(d, substs.clone()), ty: Ty::new(TyKind::FnDef(d, substs)) })
    }
    fn lang_fn(&self, name: &str) -> DefId {
        self.tcx.lang_item(name)
    }
    fn loc_operand(&self, span: Span) -> Operand {
        match self.caller_loc {
            Some(l) => Operand::Copy(Place::local(l)),
            None if span.is_dummy() => self.str_const("<unknown>"),
            None => Operand::Const(Constant { kind: ConstKind::Loc(span), ty: Ty::str_ref() }),
        }
    }
    fn call(&mut self, func: Operand, mut args: Vec<Operand>, dest: Place, diverges: bool, span: Span) {
        if let Operand::Const(Constant { kind: ConstKind::FnDef(d, _), .. }) = &func {
            if self.tcx.fn_sigs.get(d).map(|s| s.loc_param).unwrap_or(false) {
                args.push(self.loc_operand(span));
            }
        }
        if diverges {
            self.terminate(TermKind::Call { func, args, dest, target: None }, span);
            self.dead_block();
        } else {
            let next = self.new_block();
            self.terminate(TermKind::Call { func, args, dest, target: Some(next) }, span);
            self.switch_to(next);
        }
    }
    fn local_of(&mut self, l: LocalId) -> Local {
        if let Some(x) = self.var_map.get(&l) {
            return *x;
        }
        let ld = &self.hir.locals[l as usize];
        let ty = self.unboxed.get(&l).cloned().unwrap_or_else(|| self.tr.local_tys[l as usize].clone());
        let m = self.new_local(ty, ld.mutable, Some(ld.name.clone()), ld.span, true);
        self.var_map.insert(l, m);
        m
    }

    // ---------------- values ----------------

    fn val_to_place(&mut self, v: Val, ty: &Ty, span: Span) -> Place {
        match v {
            Val::Place(p) => p,
            Val::Rv(rv) => {
                let t = self.temp(ty.clone(), span);
                self.assign(Place::local(t), rv, span);
                self.scopes.last_mut().unwrap().push(t);
                Place::local(t)
            }
            Val::Op(op) => {
                let t = self.temp(ty.clone(), span);
                self.assign(Place::local(t), Rvalue::Use(op), span);
                self.scopes.last_mut().unwrap().push(t);
                Place::local(t)
            }
        }
    }
    fn val_to_operand(&mut self, v: Val, ty: &Ty, span: Span) -> Operand {
        match v {
            Val::Place(p) => {
                if self.is_copy(ty) {
                    Operand::Copy(p)
                } else {
                    Operand::Move(p)
                }
            }
            Val::Op(o) => o,
            Val::Rv(rv) => {
                let t = self.temp(ty.clone(), span);
                self.assign(Place::local(t), rv, span);
                if !self.is_copy(ty) {
                    self.scopes.last_mut().unwrap().push(t);
                }
                if self.is_copy(ty) {
                    Operand::Copy(Place::local(t))
                } else {
                    Operand::Move(Place::local(t))
                }
            }
        }
    }

    fn expr_place(&mut self, e: ExprId, mutable: bool) -> Place {
        if let Some(p) = self.extended.remove(&e) {
            return p;
        }
        let v = self.lower_adjusted(e, mutable);
        let t = self.tr.expr_ty_adjusted(e);
        self.val_to_place(v, &t, self.span(e))
    }
    fn expr_operand(&mut self, e: ExprId) -> Operand {
        let t = self.tr.expr_ty_adjusted(e);
        if self.box_move_needed(e, &t) {
            return Operand::Move(self.box_move_place(e));
        }
        let v = self.lower_adjusted(e, false);
        self.val_to_operand(v, &t, self.span(e))
    }
    fn expr_into(&mut self, dest: Place, e: ExprId) {
        let span = self.span(e);
        // 制御フローを持つ式は直接書き込む
        if self.adjustments_of(e).iter().all(|x| matches!(x, Adjust::NeverToAny)) {
            if self.lower_control(dest.clone(), e) {
                return;
            }
        }
        let t = self.tr.expr_ty_adjusted(e);
        if self.box_move_needed(e, &t) {
            let p = self.box_move_place(e);
            self.assign(dest, Rvalue::Use(Operand::Move(p)), span);
            return;
        }
        let v = self.lower_adjusted(e, false);
        let rv = match v {
            Val::Place(p) => Rvalue::Use(if self.is_copy(&t) { Operand::Copy(p) } else { Operand::Move(p) }),
            Val::Rv(rv) => rv,
            Val::Op(o) => Rvalue::Use(o),
        };
        if t.is_never() {
            return;
        }
        self.assign(dest, rv, span);
    }

    /// Deref の実装が Box のものか（Deref のトレイト引数の Self が Box）
    fn is_box_deref(&self, substs: &Substs) -> bool {
        matches!(substs.first(), Some(GenericArg::Ty(t)) if matches!(t.kind(), TyKind::Adt(d, _) if Some(*d) == self.tcx.lang("Box")))
    }

    /// 式が Box の中身（またはその中のフィールド）を指す場所の式か（§7.2a）。
    /// `*b`（b: Box[T]）、Box を自動で参照外しするフィールド・メソッドの受け手（`b.f`・`b.m()` で self を値で取る）、
    /// およびそれらのフィールド
    fn box_move_path(&self, e: ExprId) -> bool {
        if self.is_unboxed_deref(e) {
            return false;
        }
        let adj = self.adjustments_of(e);
        if !adj.is_empty() {
            return adj.iter().all(|a| matches!(a, Adjust::Deref(Some((_, s, _))) if self.is_box_deref(s)));
        }
        match &self.hir.expr(e).kind {
            ExprKind::Unary(AUnOp::Deref, _) => self.tr.deref_overloads.get(&e).is_some_and(|(_, s)| self.is_box_deref(s)),
            ExprKind::Field(b, _) | ExprKind::TupleField(b, _) => self.box_move_path(*b),
            _ => false,
        }
    }

    /// 式の値をムーブするのに、Box の中身を取り出す必要があるか（Copy でない、大きさの決まった値）
    fn box_move_needed(&self, e: ExprId, t: &Ty) -> bool {
        !self.is_copy(t) && !matches!(t.kind(), TyKind::Dyn(..) | TyKind::Str | TyKind::Slice(_)) && self.box_move_path(e)
    }

    /// Box.into_inner(op) の結果を入れた一時変数（スコープの終わりに drop する）
    fn box_into_inner(&mut self, op: Operand, target: &Ty, span: Span) -> Place {
        let t = self.temp(target.clone(), span);
        let f = self.fn_const(self.lang_fn("box_into_inner"), vec![GenericArg::Ty(target.clone())].into());
        self.call(f, vec![op], Place::local(t), false, span);
        self.scopes.last_mut().unwrap().push(t);
        Place::local(t)
    }

    /// box_move_path の式を、Box ごとムーブして中身を取り出した場所として作る（§7.2a）
    fn box_move_place(&mut self, e: ExprId) -> Place {
        let span = self.span(e);
        let adj = self.adjustments_of(e);
        if !adj.is_empty() {
            let ty0 = self.ety(e);
            let mut place = if self.box_move_path_unadjusted(e) {
                self.box_move_place_unadjusted(e)
            } else {
                let v = self.lower_unadjusted(e, false);
                self.val_to_place(v, &ty0, span)
            };
            for a in adj {
                if let Adjust::Deref(Some((_, _, target))) = a {
                    place = self.box_into_inner(Operand::Move(place), &target, span);
                }
            }
            return place;
        }
        self.box_move_place_unadjusted(e)
    }
    fn box_move_path_unadjusted(&self, e: ExprId) -> bool {
        if self.is_unboxed_deref(e) {
            return false;
        }
        match &self.hir.expr(e).kind {
            ExprKind::Unary(AUnOp::Deref, _) => self.tr.deref_overloads.get(&e).is_some_and(|(_, s)| self.is_box_deref(s)),
            ExprKind::Field(b, _) | ExprKind::TupleField(b, _) => self.box_move_path(*b),
            _ => false,
        }
    }
    fn box_move_place_unadjusted(&mut self, e: ExprId) -> Place {
        let span = self.span(e);
        let ty = self.ety(e);
        match self.hir.expr(e).kind.clone() {
            ExprKind::Unary(AUnOp::Deref, x) => {
                let op = self.expr_operand(x);
                self.box_into_inner(op, &ty, span)
            }
            ExprKind::Field(b, _) | ExprKind::TupleField(b, _) => {
                let idx = self.tr.field_idx.get(&e).copied().unwrap_or(0);
                let bp = self.box_move_place(b);
                bp.field(idx as u32, ty)
            }
            _ => unreachable!(),
        }
    }

    /// match・if let・let の対象の場所。パターンが値をムーブし、対象が Box の中身なら Box ごと取り出す（§7.2a）
    fn scrut_place(&mut self, s: ExprId, pats: &[PatId]) -> Place {
        let t = self.tr.expr_ty_adjusted(s);
        if pats.iter().any(|p| self.pat_moves(*p)) && self.box_move_needed(s, &t) {
            return self.box_move_place(s);
        }
        self.expr_place(s, false)
    }

    fn lower_adjusted(&mut self, e: ExprId, mutable: bool) -> Val {
        let adj = self.adjustments_of(e);
        let span = self.span(e);
        let base_mut = mutable || adj.iter().any(|a| matches!(a, Adjust::Borrow(Mutbl::Mut)));
        let mut v = self.lower_unadjusted(e, base_mut);
        let mut ty = self.ety(e);
        let n = adj.len();
        // 各調整の後の値が可変な場所として使われるか（後ろに &mut の自動借用がある、または場所自体が可変）
        let need_mut: Vec<bool> = (0..n)
            .map(|i| {
                let later_borrow = adj[i + 1..].iter().position(|a| matches!(a, Adjust::Borrow(_)));
                match later_borrow {
                    Some(k) => matches!(adj[i + 1 + k], Adjust::Borrow(Mutbl::Mut)),
                    None => mutable,
                }
            })
            .collect();
        for (i, a) in adj.into_iter().enumerate() {
            match a {
                Adjust::Deref(Some((_, substs, target))) if need_mut[i] && self.deref_mut_method(&substs).is_some() => {
                    // 可変な場所としての参照外し：DerefMut.deref_mut(&mut v)
                    let (m, s) = self.deref_mut_method(&substs).unwrap();
                    let p = self.val_to_place(v, &ty, span);
                    let r = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Mut, ty.clone()), span);
                    self.assign(Place::local(r), Rvalue::Ref(BorrowKind::Mut, p), span);
                    let res = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Mut, target.clone()), span);
                    let f = self.fn_const(m, s);
                    self.call(f, vec![Operand::Move(Place::local(r))], Place::local(res), false, span);
                    ty = target;
                    v = Val::Place(Place::local(res).deref());
                }
                Adjust::NeverToAny => {}
                Adjust::Deref(None) => {
                    let p = self.val_to_place(v, &ty, span);
                    ty = ty.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error);
                    v = Val::Place(p.deref());
                }
                Adjust::Deref(Some((m, substs, target))) => {
                    let p = self.val_to_place(v, &ty, span);
                    let r = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Not, ty.clone()), span);
                    self.assign(Place::local(r), Rvalue::Ref(BorrowKind::Shared, p), span);
                    let res = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Not, target.clone()), span);
                    let f = self.fn_const(m, substs);
                    self.call(f, vec![Operand::Move(Place::local(r))], Place::local(res), false, span);
                    ty = target;
                    v = Val::Place(Place::local(res).deref());
                }
                Adjust::Borrow(m) => {
                    let p = self.val_to_place(v, &ty, span);
                    let two_phase = m == Mutbl::Mut && i == n - 1 && matches!(self.hir.expr(e).kind, _) && self.is_method_recv(e);
                    let bk = match m {
                        Mutbl::Not => BorrowKind::Shared,
                        Mutbl::Mut if two_phase => BorrowKind::TwoPhase,
                        Mutbl::Mut => BorrowKind::Mut,
                    };
                    v = Val::Rv(Rvalue::Ref(bk, p));
                    ty = Ty::mk_ref(Region::Erased, m, ty);
                }
                Adjust::Unsize => {
                    let op = self.val_to_operand(v, &ty, span);
                    let nt = crate::typeck::apply_adjust_ty(&ty, &Adjust::Unsize);
                    v = Val::Rv(Rvalue::Cast(CastKind::Unsize, op, nt.clone()));
                    ty = nt;
                }
                Adjust::DynUnsize(nt) => {
                    let op = self.val_to_operand(v, &ty, span);
                    // dyn → dyn（自動トレイトを減らすだけ）は表現が同じ。上位トレイトへの変換は vtable を替える
                    v = if self.tcx.dyn_unsize_pointees(&ty, &nt).is_some() || self.tcx.is_dyn_upcast(&ty, &nt) || self.tcx.array_unsize_len(&ty, &nt).is_some() {
                        Val::Rv(Rvalue::Cast(CastKind::Unsize, op, nt.clone()))
                    } else {
                        Val::Rv(Rvalue::Use(op))
                    };
                    ty = nt.clone();
                }
                Adjust::ReifyFnPtr(nt) if matches!(ty.kind(), TyKind::Closure(..)) => {
                    // 捕捉のないクロージャ：本体への関数ポインタ（環境は空なので値は捨てる）
                    let TyKind::Closure(cd, ce, _) = ty.kind() else { unreachable!() };
                    let _ = self.val_to_operand(v, &ty, span);
                    let substs = closure_fn_substs(self.tcx, *cd, vec![]);
                    v = Val::Op(Operand::Const(Constant { kind: ConstKind::Closure(*cd, *ce, substs), ty: nt.clone() }));
                    ty = nt;
                }
                Adjust::ReifyFnPtr(nt) => {
                    let op = self.val_to_operand(v, &ty, span);
                    v = Val::Rv(Rvalue::Cast(CastKind::ReifyFnPtr, op, nt.clone()));
                    ty = nt;
                }
            }
        }
        v
    }

    /// 型が DerefMut を実装していれば、その deref_mut メソッド（Deref と同じトレイト引数）
    fn deref_mut_method(&self, substs: &Substs) -> Option<(DefId, Substs)> {
        let dm = self.tcx.lang("DerefMut")?;
        let tr = crate::ctx::TraitRef { def: dm, substs: substs.clone() };
        let mut inf = crate::typeck::infer::InferTables::default();
        match self.tcx.select(&mut inf, &self.env, &tr) {
            crate::typeck::traits::SelectResult::Ok(_) => {
                let m = self.tcx.traits[&dm].methods.iter().find(|(n, _)| n == "deref_mut")?.1;
                Some((m, substs.clone()))
            }
            _ => None,
        }
    }

    fn is_method_recv(&self, e: ExprId) -> bool {
        self.hir.exprs.iter().any(|x| matches!(&x.kind, ExprKind::MethodCall { recv, .. } if *recv == e))
    }

    fn deref_target(&self, substs: &Substs) -> Ty {
        let deref = self.tcx.lang_item("Deref");
        let ad = self.tcx.traits[&deref].assoc_tys.iter().find(|(n, _)| n == "Target").unwrap().1;
        let p = Ty::new(TyKind::Projection(deref, substs.clone(), ad));
        let mut inf = crate::typeck::infer::InferTables::default();
        self.tcx.normalize(&mut inf, &self.env, &p)
    }

    fn reified_ty(&self, t: &Ty) -> Ty {
        match t.kind() {
            TyKind::FnDef(d, s) => {
                let sig = self.tcx.fn_sig(*d);
                Ty::new(TyKind::FnPtr(Rc::new(FnPtrSig {
                    inputs: sig.inputs.iter().map(|x| erase_regions(&subst(x, s))).collect(),
                    output: erase_regions(&subst(&sig.output, s)),
                    abi_c: sig.abi_c,
                })))
            }
            _ => t.clone(),
        }
    }

    fn lower_unadjusted(&mut self, e: ExprId, mutable: bool) -> Val {
        let span = self.span(e);
        let ty = self.ety(e);
        match &self.hir.expr(e).kind {
            ExprKind::Local(l) => {
                if let Some(p) = self.upvar_map.get(l) {
                    return Val::Place(p.clone());
                }
                let m = self.local_of(*l);
                Val::Place(Place::local(m))
            }
            ExprKind::Field(base, _) | ExprKind::TupleField(base, _) => {
                let idx = self.tr.field_idx.get(&e).copied().unwrap_or(0);
                let bp = self.expr_place(*base, mutable);
                Val::Place(bp.field(idx as u32, ty))
            }
            ExprKind::Index(base, idx) => self.lower_index(e, *base, *idx, mutable),
            ExprKind::Unary(AUnOp::Deref, x) if self.is_unboxed_deref(e) => {
                // 中身を取り出して持つ Box の変数の `*b` は、その変数自身
                let ExprKind::Local(l) = self.hir.expr(*x).kind else { unreachable!() };
                Val::Place(self.var_place(l))
            }
            ExprKind::Unary(AUnOp::Deref, x) => {
                if let Some((m, substs)) = self.tr.deref_overloads.get(&e).cloned() {
                    if mutable {
                        if let Some((dm, ds)) = self.deref_mut_method(&substs) {
                            // *x を可変な場所として使う：DerefMut.deref_mut(&mut x)
                            let p = self.expr_place(*x, true);
                            let xt = self.tr.expr_ty_adjusted(*x);
                            let r = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Mut, xt), span);
                            self.assign(Place::local(r), Rvalue::Ref(BorrowKind::Mut, p), span);
                            let res = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Mut, ty), span);
                            let f = self.fn_const(dm, ds);
                            self.call(f, vec![Operand::Move(Place::local(r))], Place::local(res), false, span);
                            return Val::Place(Place::local(res).deref());
                        }
                    }
                    let p = self.expr_place(*x, false);
                    let xt = self.tr.expr_ty_adjusted(*x);
                    let r = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Not, xt), span);
                    self.assign(Place::local(r), Rvalue::Ref(BorrowKind::Shared, p), span);
                    let res = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Not, ty), span);
                    let f = self.fn_const(m, substs);
                    self.call(f, vec![Operand::Move(Place::local(r))], Place::local(res), false, span);
                    return Val::Place(Place::local(res).deref());
                }
                let op = self.expr_operand(*x);
                let xt = self.tr.expr_ty_adjusted(*x);
                let p = match op {
                    Operand::Copy(p) | Operand::Move(p) => p,
                    o => {
                        let t = self.temp(xt, span);
                        self.assign(Place::local(t), Rvalue::Use(o), span);
                        Place::local(t)
                    }
                };
                Val::Place(p.deref())
            }
            _ => {
                if ty.is_never() {
                    let t = self.temp(Ty::unit(), span);
                    self.expr_into(Place::local(t), e);
                    return Val::Op(Operand::unit());
                }
                match self.lower_rvalue(e) {
                    Some(v) => v,
                    None => {
                        let t = self.temp(ty.clone(), span);
                        if !self.lower_control(Place::local(t), e) {
                            self.terminate(TermKind::Unreachable, span);
                            self.dead_block();
                        }
                        if self.tcx.may_need_drop(&ty) {
                            self.scopes.last_mut().unwrap().push(t);
                        }
                        Val::Place(Place::local(t))
                    }
                }
            }
        }
    }

    fn lower_index(&mut self, e: ExprId, base: ExprId, idx: ExprId, mutable: bool) -> Val {
        let span = self.span(e);
        let ty = self.ety(e);
        if let Some(ov) = self.tr.index_overloads.get(&e).cloned() {
            let (m, substs, bk, rm) = match (mutable, ov.index_mut) {
                (true, Some((m, s))) => (m, s, BorrowKind::Mut, Mutbl::Mut),
                _ => (ov.index.0, ov.index.1, BorrowKind::Shared, Mutbl::Not),
            };
            let bp = self.expr_place(base, rm == Mutbl::Mut);
            let bt = self.tr.expr_ty_adjusted(base);
            let r = self.temp(Ty::mk_ref(Region::Erased, rm, bt), span);
            self.assign(Place::local(r), Rvalue::Ref(bk, bp), span);
            let i = self.expr_operand(idx);
            let res = self.temp(Ty::mk_ref(Region::Erased, rm, ty), span);
            let f = self.fn_const(m, substs);
            self.call(f, vec![Operand::Move(Place::local(r)), i], Place::local(res), false, span);
            return Val::Place(Place::local(res).deref());
        }
        let bp = self.expr_place(base, mutable);
        let bt = self.tr.expr_ty_adjusted(base);
        let iop = self.expr_operand(idx);
        let il = self.temp(Ty::usize(), span);
        self.assign(Place::local(il), Rvalue::Use(iop), span);
        let len = match bt.kind() {
            TyKind::Array(_, Const::Val(n)) => Operand::int(*n as u128, Ty::usize()),
            _ => {
                let lt = self.temp(Ty::usize(), span);
                self.assign(Place::local(lt), Rvalue::Len(bp.clone()), span);
                Operand::Copy(Place::local(lt))
            }
        };
        let c = self.temp(Ty::bool(), span);
        self.assign(Place::local(c), Rvalue::BinOp(BinOp::Lt, Operand::Copy(Place::local(il)), len.clone()), span);
        let next = self.new_block();
        self.terminate(
            TermKind::Assert {
                cond: Operand::Copy(Place::local(c)),
                expected: true,
                msg: AssertMsg::Bounds { len, index: Operand::Copy(Place::local(il)) },
                target: next,
            },
            span,
        );
        self.switch_to(next);
        Val::Place(bp.project(Proj::Index(il)))
    }

    /// 値を作る式（制御フローを持たないもの）
    fn lower_rvalue(&mut self, e: ExprId) -> Option<Val> {
        let span = self.span(e);
        let ty = self.ety(e);
        let hir = self.hir;
        Some(match &hir.expr(e).kind {
            ExprKind::Lit(l) => Val::Op(self.lit_operand(l, &ty, false)),
            ExprKind::ConstParam(i, _) => Val::Op(Operand::Const(Constant { kind: ConstKind::Param(*i), ty: ty.clone() })),
            ExprKind::Path { res, .. } => self.lower_path(e, *res, &ty),
            ExprKind::TypeRelative { .. } => {
                let (d, substs) = self.tr.callees.get(&e).cloned()?;
                if self.tcx.def(d).kind == DefKind::Const {
                    Val::Op(Operand::Const(Constant { kind: ConstKind::Item(d, substs), ty }))
                } else {
                    Val::Op(self.fn_const(d, substs))
                }
            }
            ExprKind::AddrOf(m, x) => {
                let p = self.expr_place(*x, *m);
                Val::Rv(Rvalue::Ref(if *m { BorrowKind::Mut } else { BorrowKind::Shared }, p))
            }
            ExprKind::Unary(AUnOp::Neg, x) => {
                if let ExprKind::Lit(l) = &hir.expr(*x).kind {
                    return Some(Val::Op(self.lit_operand(l, &ty, true)));
                }
                if let Some(OpKind::Overloaded { method, substs, .. }) = self.tr.op_kinds.get(&e).cloned() {
                    let a = self.expr_operand(*x);
                    let t = self.temp(ty.clone(), span);
                    let f = self.fn_const(method, substs);
                    self.call(f, vec![a], Place::local(t), false, span);
                    return Some(Val::Place(Place::local(t)));
                }
                let a = self.expr_operand(*x);
                if self.tcx.opts.overflow_checks {
                    if let TyKind::Int(it) = ty.kind() {
                        if it.signed() {
                            let min = (it.min() as u128) & mask(it.bits());
                            let c = self.temp(Ty::bool(), span);
                            self.assign(Place::local(c), Rvalue::BinOp(BinOp::Ne, a.clone(), Operand::int(min, ty.clone())), span);
                            let next = self.new_block();
                            self.terminate(
                                TermKind::Assert { cond: Operand::Copy(Place::local(c)), expected: true, msg: AssertMsg::NegOverflow, target: next },
                                span,
                            );
                            self.switch_to(next);
                        }
                    }
                }
                Val::Rv(Rvalue::UnOp(UnOp::Neg, a))
            }
            ExprKind::Unary(AUnOp::Not, x) => {
                // 演算子のトレイト Not（§8.7）
                if let Some(OpKind::Overloaded { method, substs, .. }) = self.tr.op_kinds.get(&e).cloned() {
                    let a = self.expr_operand(*x);
                    let t = self.temp(ty.clone(), span);
                    let f = self.fn_const(method, substs);
                    self.call(f, vec![a], Place::local(t), false, span);
                    return Some(Val::Place(Place::local(t)));
                }
                let a = self.expr_operand(*x);
                Val::Rv(Rvalue::UnOp(UnOp::Not, a))
            }
            ExprKind::Binary(op, a, b) if !matches!(op, BinOp::And | BinOp::Or) => self.lower_binary(e, *op, *a, *b),
            ExprKind::Cast(x, _) if self.tr.coercion_casts.contains(&e) => Val::Op(self.expr_operand(*x)),
            ExprKind::Cast(x, _) => {
                let xt = self.tr.expr_ty_adjusted(*x);
                let a = self.expr_operand(*x);
                let kind = match (xt.kind(), ty.kind()) {
                    (TyKind::Ref(..), TyKind::Ptr(..)) => CastKind::RefToPtr,
                    (TyKind::FnDef(..), _) => CastKind::ReifyFnPtr,
                    _ => CastKind::Misc,
                };
                Val::Rv(Rvalue::Cast(kind, a, ty))
            }
            ExprKind::Tuple(xs) => {
                let ops = xs.iter().map(|x| self.expr_operand(*x)).collect();
                Val::Rv(Rvalue::Aggregate(AggKind::Tuple, ops))
            }
            ExprKind::Array(xs) => {
                let et = match ty.kind() {
                    TyKind::Array(e, _) => e.clone(),
                    _ => Ty::error(),
                };
                let ops = xs.iter().map(|x| self.expr_operand(*x)).collect();
                Val::Rv(Rvalue::Aggregate(AggKind::Array(et), ops))
            }
            ExprKind::Repeat(x, n) => {
                let op = self.expr_operand(*x);
                let n = match n {
                    Const::Val(v) => *v,
                    _ => match ty.kind() {
                        TyKind::Array(_, Const::Val(v)) => *v,
                        _ => 0,
                    },
                };
                Val::Rv(Rvalue::Repeat(op, n))
            }
            ExprKind::StructLit { fields, base, .. } => {
                let (adt, vi, idxs) = self.tr.struct_lits.get(&e).cloned()?;
                let TyKind::Adt(_, substs) = ty.kind() else { return None };
                let substs = substs.clone();
                let a = self.tcx.adt(adt);
                // 共用体（§3.4a）：与えた1つのフィールドの値だけを置く（すべてのフィールドはオフセット 0）
                if a.is_union {
                    let (_, x) = fields.first()?;
                    let op = self.expr_operand(*x);
                    return Some(Val::Rv(Rvalue::Aggregate(AggKind::Adt(adt, 0, substs), vec![op])));
                }
                let v = &a.variants[vi];
                let n = v.fields.len();
                let mut ops: Vec<Option<Operand>> = vec![None; n];
                for ((_, x), fi) in fields.iter().zip(idxs.iter()) {
                    let op = self.expr_operand(*x);
                    if *fi < n {
                        ops[*fi] = Some(op);
                    }
                }
                if let Some(bx) = base {
                    let bp = self.expr_place(*bx, false);
                    for (i, o) in ops.iter_mut().enumerate() {
                        if o.is_none() {
                            let ft = self.tcx.normalize_concrete(&erase_regions(&subst(&v.fields[i].ty, &substs)));
                            let fp = bp.field(i as u32, ft.clone());
                            *o = Some(if self.is_copy(&ft) { Operand::Copy(fp) } else { Operand::Move(fp) });
                        }
                    }
                }
                let ops = ops.into_iter().map(|o| o.unwrap_or_else(Operand::unit)).collect();
                Val::Rv(Rvalue::Aggregate(AggKind::Adt(adt, vi as u32, substs), ops))
            }
            ExprKind::Comptime(..) => {
                let substs = self.tcx.identity_substs(self.owner);
                Val::Op(Operand::Const(Constant { kind: ConstKind::Comptime(self.owner, e, substs), ty }))
            }
            ExprKind::Closure { .. } => {
                let ci = &self.tr.closures[&e];
                if ci.as_fn_ptr {
                    let substs = closure_fn_substs(self.tcx, self.owner, vec![]);
                    return Some(Val::Op(Operand::Const(Constant { kind: ConstKind::Closure(self.owner, e, substs), ty })));
                }
                // 環境（捕捉した変数の参照・値の組）を作る
                let caps = ci.captures.clone();
                let mut ops = vec![];
                for c in caps {
                    let p = self.var_place(c.local);
                    let op = match c.mode {
                        CaptureMode::ByRef | CaptureMode::ByMut | CaptureMode::Reborrow => {
                            let (bk, target, m) = match c.mode {
                                CaptureMode::ByRef => (BorrowKind::Shared, p, Mutbl::Not),
                                CaptureMode::ByMut => (BorrowKind::Mut, p, Mutbl::Mut),
                                _ => (BorrowKind::Mut, p.deref(), Mutbl::Mut),
                            };
                            let tt = self.place_ty(&target);
                            let t = self.temp(Ty::mk_ref(Region::Erased, m, tt), span);
                            self.assign(Place::local(t), Rvalue::Ref(bk, target), span);
                            Operand::Move(Place::local(t))
                        }
                        CaptureMode::ByValue => {
                            if self.is_copy(&c.ty) {
                                Operand::Copy(p)
                            } else {
                                Operand::Move(p)
                            }
                        }
                    };
                    ops.push(op);
                }
                Val::Rv(Rvalue::Aggregate(AggKind::Tuple, ops))
            }
            _ => return None,
        })
    }

    fn lit_operand(&self, l: &Lit, ty: &Ty, neg: bool) -> Operand {
        let kind = match l {
            Lit::Int(raw, _) => {
                let bits = match ty.kind() {
                    TyKind::Int(i) => i.bits(),
                    _ => 64,
                };
                let v = if neg { (0u128.wrapping_sub(*raw)) & mask(bits) } else { *raw };
                if let TyKind::Float(_) = ty.kind() {
                    ConstKind::Float(if neg { -(*raw as f64) } else { *raw as f64 })
                } else {
                    ConstKind::Int(v)
                }
            }
            Lit::Float(f, _) => ConstKind::Float(if neg { -f } else { *f }),
            Lit::Bool(b) => ConstKind::Bool(*b),
            Lit::Char(c) => ConstKind::Char(*c),
            Lit::Byte(b) => ConstKind::Int(*b as u128),
            Lit::Str(s) => ConstKind::Str(s.as_str().into()),
            Lit::ByteStr(b) => ConstKind::ByteStr(b.clone().into()),
        };
        Operand::Const(Constant { kind, ty: ty.clone() })
    }

    fn lower_path(&mut self, e: ExprId, res: Res, ty: &Ty) -> Val {
        let Res::Def(d) = res else { return Val::Op(Operand::unit()) };
        let def = self.tcx.def(d);
        match def.kind {
            DefKind::Fn | DefKind::AssocFn => {
                let (d, substs) = self.tr.callees.get(&e).cloned().unwrap_or((d, empty_substs()));
                Val::Op(self.fn_const(d, substs))
            }
            DefKind::Const => {
                let substs = self.tr.callees.get(&e).map(|x| x.1.clone()).unwrap_or_else(empty_substs);
                Val::Op(Operand::Const(Constant { kind: ConstKind::Item(d, substs), ty: ty.clone() }))
            }
            DefKind::Static => {
                // static はアドレス定数を経由した場所として扱う：*(&STATIC)
                let span = self.span(e);
                // static（mut なし）は *const 経由にし、書込み・可変借用を借用検査で拒否する（E3012）
                let m = match &def.ast { DefAst::Const(c) if c.static_mut == Some(true) => Mutbl::Mut, _ => Mutbl::Not };
                let pt = Ty::new(TyKind::Ptr(m, ty.clone()));
                let t = self.temp(pt.clone(), span);
                self.assign(Place::local(t), Rvalue::Use(Operand::Const(Constant { kind: ConstKind::StaticAddr(d), ty: pt })), span);
                Val::Place(Place::local(t).deref())
            }
            DefKind::Struct | DefKind::Variant => match ty.kind() {
                TyKind::Adt(adt, substs) => {
                    let vi = self.tcx.adt(*adt).variant_index(d).unwrap_or(0);
                    Val::Rv(Rvalue::Aggregate(AggKind::Adt(*adt, vi as u32, substs.clone()), vec![]))
                }
                TyKind::FnDef(d2, s) => Val::Op(self.fn_const(*d2, s.clone())),
                _ => Val::Op(Operand::unit()),
            },
            _ => Val::Op(Operand::unit()),
        }
    }

    fn checked_op(&mut self, op: BinOp, a: Operand, b: Operand, ty: &Ty, span: Span) -> Val {
        let TyKind::Int(it) = ty.kind() else {
            return Val::Rv(Rvalue::BinOp(op, a, b));
        };
        let it = *it;
        // ゼロ除算は常に検査する（定数除数は最適化で省く）
        if matches!(op, BinOp::Div | BinOp::Rem) {
            let is_const_nonzero = matches!(&b, Operand::Const(Constant { kind: ConstKind::Int(v), .. }) if *v != 0);
            if !is_const_nonzero {
                let c = self.temp(Ty::bool(), span);
                self.assign(Place::local(c), Rvalue::BinOp(BinOp::Ne, b.clone(), Operand::int(0, ty.clone())), span);
                let next = self.new_block();
                let msg = if op == BinOp::Div { AssertMsg::DivZero } else { AssertMsg::RemZero };
                self.terminate(TermKind::Assert { cond: Operand::Copy(Place::local(c)), expected: true, msg, target: next }, span);
                self.switch_to(next);
            }
            if it.signed() {
                // MIN / -1 の溢れ
                let is_neg1 = self.temp(Ty::bool(), span);
                self.assign(Place::local(is_neg1), Rvalue::BinOp(BinOp::Eq, b.clone(), Operand::int(mask(it.bits()), ty.clone())), span);
                let is_min = self.temp(Ty::bool(), span);
                let min = (it.min() as u128) & mask(it.bits());
                self.assign(Place::local(is_min), Rvalue::BinOp(BinOp::Eq, a.clone(), Operand::int(min, ty.clone())), span);
                let both = self.temp(Ty::bool(), span);
                self.assign(
                    Place::local(both),
                    Rvalue::BinOp(BinOp::BitAnd, Operand::Copy(Place::local(is_neg1)), Operand::Copy(Place::local(is_min))),
                    span,
                );
                let next = self.new_block();
                self.terminate(
                    TermKind::Assert { cond: Operand::Copy(Place::local(both)), expected: false, msg: AssertMsg::Overflow(op), target: next },
                    span,
                );
                self.switch_to(next);
            }
            return Val::Rv(Rvalue::BinOp(op, a, b));
        }
        if !self.tcx.opts.overflow_checks {
            return Val::Rv(Rvalue::BinOp(op, a, b));
        }
        if matches!(op, BinOp::Shl | BinOp::Shr) {
            let c = self.temp(Ty::bool(), span);
            let bt = match &b {
                Operand::Const(c) => c.ty.clone(),
                Operand::Copy(p) | Operand::Move(p) => place_ty_of(&self.locals, p),
            };
            self.assign(Place::local(c), Rvalue::BinOp(BinOp::Lt, b.clone(), Operand::int(it.bits() as u128, bt)), span);
            let next = self.new_block();
            self.terminate(TermKind::Assert { cond: Operand::Copy(Place::local(c)), expected: true, msg: AssertMsg::Overflow(op), target: next }, span);
            self.switch_to(next);
            return Val::Rv(Rvalue::BinOp(op, a, b));
        }
        if !matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) {
            return Val::Rv(Rvalue::BinOp(op, a, b));
        }
        let pair = Ty::new(TyKind::Tuple(vec![ty.clone(), Ty::bool()]));
        let t = self.temp(pair, span);
        self.assign(Place::local(t), Rvalue::CheckedBinOp(op, a, b), span);
        let next = self.new_block();
        self.terminate(
            TermKind::Assert {
                cond: Operand::Copy(Place::local(t).field(1, Ty::bool())),
                expected: false,
                msg: AssertMsg::Overflow(op),
                target: next,
            },
            span,
        );
        self.switch_to(next);
        Val::Op(Operand::Copy(Place::local(t).field(0, ty.clone())))
    }

    fn lower_binary(&mut self, e: ExprId, op: BinOp, a: ExprId, b: ExprId) -> Val {
        let span = self.span(e);
        let ty = self.ety(e);
        if let Some(OpKind::Overloaded { method, substs, by_ref, negate }) = self.tr.op_kinds.get(&e).cloned() {
            let (x, y) = if by_ref {
                let pa = self.expr_place(a, false);
                let pb = self.expr_place(b, false);
                let ta = self.tr.expr_ty_adjusted(a);
                let tb = self.tr.expr_ty_adjusted(b);
                let ra = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Not, ta), span);
                self.assign(Place::local(ra), Rvalue::Ref(BorrowKind::Shared, pa), span);
                let rb = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Not, tb), span);
                self.assign(Place::local(rb), Rvalue::Ref(BorrowKind::Shared, pb), span);
                (Operand::Move(Place::local(ra)), Operand::Move(Place::local(rb)))
            } else {
                (self.expr_operand(a), self.expr_operand(b))
            };
            let rt = if negate { Ty::bool() } else { ty.clone() };
            let t = self.temp(rt, span);
            let f = self.fn_const(method, substs);
            self.call(f, vec![x, y], Place::local(t), false, span);
            if negate {
                return Val::Rv(Rvalue::UnOp(UnOp::Not, Operand::Copy(Place::local(t))));
            }
            // 値として返す：場所として使う（`(a + b).len()`・書式の引数）ときは val_to_place が
            // drop を予定した一時変数へ移す（Place のまま返すと結果が drop されなかった）
            return Val::Op(Operand::Move(Place::local(t)));
        }
        let x = self.expr_operand(a);
        let y = self.expr_operand(b);
        if op.is_comparison() {
            return Val::Rv(Rvalue::BinOp(op, x, y));
        }
        self.checked_op(op, x, y, &ty, span)
    }

    // ---------------- control flow ----------------

    /// 制御フローを持つ式を dest へ書き込む。扱ったら true
    fn lower_control(&mut self, dest: Place, e: ExprId) -> bool {
        let span = self.span(e);
        let hir = self.hir;
        match &hir.expr(e).kind {
            ExprKind::Block { stmts, tail, unsafe_ } => {
                if *unsafe_ {
                    self.unsafe_depth += 1;
                    let b = self.new_block();
                    self.goto(b, span);
                    self.switch_to(b);
                }
                self.push_scope();
                for s in stmts {
                    self.lower_stmt(s);
                }
                match tail {
                    Some(t) => {
                        if self.tr.discarded_tails.contains(&e) {
                            self.push_scope();
                            let tt = self.tr.expr_ty_adjusted(*t);
                            let tmp = self.temp(tt.clone(), span);
                            self.expr_into(Place::local(tmp), *t);
                            if self.tcx.may_need_drop(&tt) {
                                self.scopes.last_mut().unwrap().push(tmp);
                            }
                            self.pop_scope(span);
                            self.assign(dest, Rvalue::Use(Operand::unit()), span);
                        } else {
                            self.expr_into(dest, *t);
                        }
                    }
                    None => {
                        if !self.ety(e).is_never() {
                            self.assign(dest, Rvalue::Use(Operand::unit()), span);
                        }
                    }
                }
                self.pop_scope(span);
                if *unsafe_ {
                    self.unsafe_depth -= 1;
                    let b = self.new_block();
                    self.goto(b, span);
                    self.switch_to(b);
                }
                true
            }
            ExprKind::If(c, t, els) if self.is_let_chain(*c) => {
                self.lower_if_chain(dest, *c, *t, *els, span);
                true
            }
            ExprKind::If(c, t, els) => {
                let cop = self.expr_operand(*c);
                let tb = self.new_block();
                let eb = self.new_block();
                let join = self.new_block();
                self.terminate(TermKind::SwitchInt { discr: cop, targets: vec![(0, eb)], otherwise: tb }, span);
                self.switch_to(tb);
                self.expr_into(dest.clone(), *t);
                self.goto(join, span);
                self.switch_to(eb);
                match els {
                    Some(x) => self.expr_into(dest, *x),
                    None => self.assign(dest, Rvalue::Use(Operand::unit()), span),
                }
                self.goto(join, span);
                self.switch_to(join);
                true
            }
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
                let x = self.expr_operand(*a);
                let rhs = self.new_block();
                let short = self.new_block();
                let join = self.new_block();
                let (t0, other) = if *op == BinOp::And { (short, rhs) } else { (rhs, short) };
                self.terminate(TermKind::SwitchInt { discr: x, targets: vec![(0, t0)], otherwise: other }, span);
                self.switch_to(short);
                self.assign(dest.clone(), Rvalue::Use(Operand::bool(*op == BinOp::Or)), span);
                self.goto(join, span);
                self.switch_to(rhs);
                let y = self.expr_operand(*b);
                self.assign(dest, Rvalue::Use(y), span);
                self.goto(join, span);
                self.switch_to(join);
                true
            }
            ExprKind::Match(s, arms) => {
                self.lower_match(dest, *s, arms, span);
                true
            }
            ExprKind::Loop(body, _) => {
                let head = self.new_block();
                let exit = self.new_block();
                self.goto(head, span);
                self.switch_to(head);
                self.loops.push(LoopCtx { brk: exit, cont: head, dest: Some(dest.clone()), depth: self.scopes.len() });
                let ut = self.temp(Ty::unit(), span);
                self.expr_into(Place::local(ut), *body);
                self.goto(head, span);
                self.loops.pop();
                self.switch_to(exit);
                if self.ety(e).is_unit() {
                    // while 由来のループは () を返す
                }
                true
            }
            ExprKind::For { pat, iter, body } => {
                self.lower_for(dest, e, *pat, *iter, *body, span);
                true
            }
            ExprKind::Break(v, target) => {
                let Some(i) = self.loops.len().checked_sub(1 + *target as usize) else { return true };
                let lp = &self.loops[i];
                let (brk, ldest, depth) = (lp.brk, lp.dest.clone(), lp.depth);
                match (v, ldest) {
                    (Some(x), Some(d)) => self.expr_into(d, *x),
                    (None, Some(d)) => self.assign(d, Rvalue::Use(Operand::unit()), span),
                    _ => {}
                }
                self.exit_scopes(depth, span);
                self.goto(brk, span);
                self.dead_block();
                true
            }
            ExprKind::Continue(target) => {
                let Some(i) = self.loops.len().checked_sub(1 + *target as usize) else { return true };
                let lp = &self.loops[i];
                let (cont, depth) = (lp.cont, lp.depth);
                self.exit_scopes(depth, span);
                self.goto(cont, span);
                self.dead_block();
                true
            }
            ExprKind::Return(v) => {
                match v {
                    Some(x) => self.expr_into(Place::local(RETURN_PLACE), *x),
                    None => self.assign(Place::local(RETURN_PLACE), Rvalue::Use(Operand::unit()), span),
                }
                self.exit_scopes(0, span);
                self.terminate(TermKind::Return, span);
                self.dead_block();
                true
            }
            ExprKind::Call(callee, args) if self.tr.unit_method_calls.contains(&e) => {
                // 単位構造体の値を受け手とするメソッド呼出し `A.m(…)`（§5.7）
                let Some((m, substs)) = self.tr.callees.get(&e).cloned() else { return false };
                let recv = self.hir.unit_recvs[callee];
                let mut ops = vec![self.expr_operand(recv)];
                for a in args {
                    ops.push(self.expr_operand(*a));
                }
                let f = self.fn_const(m, substs);
                let div = self.ety(e).is_never();
                self.call(f, ops, dest, div, span);
                true
            }
            ExprKind::Call(callee, args) => {
                self.lower_call(dest, e, *callee, args, span);
                true
            }
            ExprKind::MethodCall { recv, args, .. } => {
                let Some((m, substs)) = self.tr.callees.get(&e).cloned() else { return false };
                let mut ops = vec![self.expr_operand(*recv)];
                for a in args {
                    ops.push(self.expr_operand(*a));
                }
                let f = self.fn_const(m, substs);
                let div = self.ety(e).is_never();
                self.call(f, ops, dest, div, span);
                true
            }
            ExprKind::Assign(l, r) => {
                let v = self.expr_operand(*r);
                let p = self.expr_place(*l, true);
                let lt = self.tr.expr_ty_adjusted(*l);
                if self.tcx.may_need_drop(&lt) {
                    self.emit_drop(p.clone(), span);
                }
                self.assign(p, Rvalue::Use(v), span);
                self.assign(dest, Rvalue::Use(Operand::unit()), span);
                true
            }
            ExprKind::AssignOp(op, l, r) => {
                let lt = self.tr.expr_ty_adjusted(*l);
                // 右辺は左辺の場所を求める前に値として取り出しておく（§5.2 条項 3a）。場所のままだと、右辺の借用
                // （`v[i - 1]` の Index::index(&v)）や右辺の変数の読み出し（`a *= a`）が、左辺の可変の借用
                // （`v[i]` の IndexMut::index_mut(&mut v)・`&mut a`）より後まで残る
                let spill = |this: &mut Self, y: Operand| -> Operand {
                    match y {
                        Operand::Copy(_) | Operand::Move(_) => {
                            let t = this.temp(this.tr.expr_ty_adjusted(*r), span);
                            this.assign(Place::local(t), Rvalue::Use(y), span);
                            Operand::Move(Place::local(t))
                        }
                        c => c,
                    }
                };
                if let Some(OpKind::Overloaded { method, substs, by_ref: true, .. }) = self.tr.op_kinds.get(&e).cloned() {
                    // 複合代入のトレイト（AddAssign など。§8.7）：op_assign(&mut a, b)
                    let y = self.expr_operand(*r);
                    let y = spill(self, y);
                    let p = self.expr_place(*l, true);
                    let rt = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Mut, lt.clone()), span);
                    self.assign(Place::local(rt), Rvalue::Ref(BorrowKind::Mut, p), span);
                    let t = self.temp(Ty::unit(), span);
                    let f = self.fn_const(method, substs);
                    self.call(f, vec![Operand::Move(Place::local(rt)), y], Place::local(t), false, span);
                } else if let Some(OpKind::Overloaded { method, substs, .. }) = self.tr.op_kinds.get(&e).cloned() {
                    let y = self.expr_operand(*r);
                    let y = spill(self, y);
                    let p = self.expr_place(*l, true);
                    let x = if self.is_copy(&lt) { Operand::Copy(p.clone()) } else { Operand::Move(p.clone()) };
                    let t = self.temp(lt.clone(), span);
                    let f = self.fn_const(method, substs);
                    self.call(f, vec![x, y], Place::local(t), false, span);
                    self.assign(p, Rvalue::Use(Operand::Move(Place::local(t))), span);
                } else {
                    let y = self.expr_operand(*r);
                    let y = spill(self, y);
                    let p = self.expr_place(*l, true);
                    let v = self.checked_op(*op, Operand::Copy(p.clone()), y, &lt, span);
                    let rv = match v {
                        Val::Rv(rv) => rv,
                        Val::Op(o) => Rvalue::Use(o),
                        Val::Place(pl) => Rvalue::Use(Operand::Copy(pl)),
                    };
                    self.assign(p, rv, span);
                }
                self.assign(dest, Rvalue::Use(Operand::unit()), span);
                true
            }
            ExprKind::Try(x) => {
                self.lower_try(dest, e, *x, span);
                true
            }
            ExprKind::Builtin { kind, args } => {
                self.lower_builtin(dest, e, *kind, args, span);
                true
            }
            ExprKind::Error => {
                self.terminate(TermKind::Unreachable, span);
                self.dead_block();
                true
            }
            _ => false,
        }
    }

    fn lower_stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let { pat, init, span, .. } => {
                // 単純な束縛は直接書き込む
                let simple = match &self.hir.pat(*pat).kind {
                    PatKind::Binding { local, sub: None } if self.tr.binding_modes.get(pat).copied().unwrap_or(BindingMode::ByValue) == BindingMode::ByValue => Some(*local),
                    _ => None,
                };
                if let Some(i) = init {
                    self.extend_temps(*i);
                }
                match (simple, init) {
                    (Some(l), Some(i)) if self.unboxed.contains_key(&l) => {
                        // 中身を取り出して持つ Box の変数：Box を作ってから中身を取り出す（§7.2a 条項 4）
                        let inner = self.unboxed[&l].clone();
                        let m = self.local_of(l);
                        self.push(StmtKind::StorageLive(m), *span);
                        self.push_scope();
                        let bt = self.tr.local_tys[l as usize].clone();
                        let t = self.temp(bt, *span);
                        self.expr_into(Place::local(t), *i);
                        let f = self.fn_const(self.lang_fn("box_into_inner"), vec![GenericArg::Ty(inner)].into());
                        self.call(f, vec![Operand::Move(Place::local(t))], Place::local(m), false, *span);
                        self.pop_scope(*span);
                        self.schedule_drop(m);
                    }
                    (Some(l), Some(i)) => {
                        let m = self.local_of(l);
                        self.push(StmtKind::StorageLive(m), *span);
                        self.push_scope();
                        self.expr_into(Place::local(m), *i);
                        self.pop_scope(*span);
                        self.schedule_drop(m);
                    }
                    (Some(l), None) => {
                        let m = self.local_of(l);
                        self.push(StmtKind::StorageLive(m), *span);
                        self.schedule_drop(m);
                    }
                    // 初期化式が場所（`r`・`r.f`・`*p`）なら、その場所から直接束縛する（§6.1）。
                    // 一時値に移さないので、Copy の部分を取り出しても元の値は使え、ムーブするのは束縛した部分だけになる
                    (None, Some(i)) if self.is_plain_place_expr(*i) => {
                        let place = self.expr_place(*i, false);
                        self.bind_pat(*pat, place);
                    }
                    // Box の中身の分解（§7.2a）：ムーブする束縛があれば Box ごと取り出し、なければ中身を借りて束縛する
                    (None, Some(i)) if self.box_move_path(*i) => {
                        let place = self.scrut_place(*i, &[*pat]);
                        self.bind_pat(*pat, place);
                    }
                    (None, Some(i)) => {
                        let it = self.tr.expr_ty_adjusted(*i);
                        let t = self.new_local(it, false, None, *span, false);
                        self.push(StmtKind::StorageLive(t), *span);
                        self.push_scope();
                        self.expr_into(Place::local(t), *i);
                        self.pop_scope(*span);
                        self.schedule_drop(t);
                        self.bind_pat(*pat, Place::local(t));
                    }
                    (None, None) => {
                        self.bind_pat_uninit(*pat);
                    }
                }
            }
            Stmt::Expr { expr, .. } => {
                let span = self.span(*expr);
                self.push_scope();
                let t = self.tr.expr_ty_adjusted(*expr);
                let tmp = self.temp(t.clone(), span);
                self.expr_into(Place::local(tmp), *expr);
                if self.tcx.may_need_drop(&t) {
                    self.scopes.last_mut().unwrap().push(tmp);
                }
                self.pop_scope(span);
            }
        }
    }

    /// 調整のない、局所変数から始まるフィールド・参照外しの連なり（`r`・`r.a.b`・`t.0`・`*p`・`(*p).f`）か
    fn is_plain_place_expr(&self, e: ExprId) -> bool {
        if !self.adjustments_of(e).is_empty() {
            return false;
        }
        match &self.hir.expr(e).kind {
            ExprKind::Local(_) => true,
            ExprKind::Field(x, ..) | ExprKind::TupleField(x, ..) => self.is_plain_place_expr(*x),
            // 参照外しは組込みの参照・生ポインタのものだけ（Deref の実装を呼ぶものは除く）
            ExprKind::Unary(AUnOp::Deref, x) => {
                matches!(self.tr.expr_ty_adjusted(*x).kind(), TyKind::Ref(..)) && self.is_plain_place_expr(*x)
            }
            _ => false,
        }
    }

    /// 一時値の生存期間の延長：`let x = &e`（e が場所でない式）の e を、let を含むブロックの終わりまで生かす。
    /// 初期化式が構造体・タプル・配列のリテラルなら、そのフィールド・要素の `&e` も延長する
    fn extend_temps(&mut self, e: ExprId) {
        // 型強制などの調整（&T → &dyn Tr など）は延長を妨げない
        let kind = self.hir.expr(e).kind.clone();
        match kind {
            ExprKind::AddrOf(_, x) => {
                let x_kind = self.hir.expr(x).kind.clone();
                let is_place = match &x_kind {
                    ExprKind::Local(_) | ExprKind::Field(..) | ExprKind::TupleField(..) | ExprKind::Index(..) | ExprKind::Unary(AUnOp::Deref, _) => true,
                    ExprKind::Path { res: Res::Def(d), .. } => self.tcx.def(*d).kind == DefKind::Static,
                    _ => false,
                };
                let adjusted = !self.adjustments_of(x).is_empty();
                if is_place || adjusted {
                    return;
                }
                // 内側の &e も延長する（&&S { .. }、&[&S { .. }]）
                self.extend_temps(x);
                let span = self.span(x);
                let t = self.tr.expr_ty_adjusted(x);
                let l = self.temp(t, span);
                self.expr_into(Place::local(l), x);
                if self.tcx.may_need_drop(&self.locals[l as usize].ty.clone()) {
                    self.scopes.last_mut().unwrap().push(l);
                }
                self.extended.insert(x, Place::local(l));
            }
            _ => {}
        }
    }

    fn bind_pat_uninit(&mut self, p: PatId) {
        if let PatKind::Binding { local, .. } = &self.hir.pat(p).kind {
            let m = self.local_of(*local);
            self.schedule_drop(m);
        }
    }

    fn lower_call(&mut self, dest: Place, e: ExprId, callee: ExprId, args: &[ExprId], span: Span) {
        let ct = self.tr.expr_ty_adjusted(callee);
        // タプル構造体・バリアントのコンストラクタ
        if let TyKind::FnDef(d, substs) = ct.kind() {
            let def = self.tcx.def(*d);
            if matches!(def.kind, DefKind::Struct | DefKind::Variant) {
                let adt = if def.kind == DefKind::Struct { *d } else { def.parent.unwrap() };
                let vi = self.tcx.adt(adt).variant_index(*d).unwrap_or(0);
                let ops = args.iter().map(|a| self.expr_operand(*a)).collect();
                self.assign(dest, Rvalue::Aggregate(AggKind::Adt(adt, vi as u32, substs.clone()), ops), span);
                return;
            }
        }
        let func = match self.tr.closure_calls.get(&e).copied() {
            // クロージャ・Fn 境界を持つ値：呼び出す値（またはその参照）を渡し、単相化で具体的な呼出しに置き換える
            Some(cc) => {
                let mut p = self.expr_place(callee, cc.mode == CallMode::Mut);
                for _ in 0..cc.derefs {
                    p = p.deref();
                }
                let pt = self.place_ty(&p);
                match cc.mode {
                    CallMode::Value => {
                        if self.is_copy(&pt) {
                            Operand::Copy(p)
                        } else {
                            Operand::Move(p)
                        }
                    }
                    CallMode::Ref | CallMode::Mut => {
                        let (bk, m) = if cc.mode == CallMode::Ref { (BorrowKind::Shared, Mutbl::Not) } else { (BorrowKind::Mut, Mutbl::Mut) };
                        let t = self.temp(Ty::mk_ref(Region::Erased, m, pt), span);
                        self.assign(Place::local(t), Rvalue::Ref(bk, p), span);
                        Operand::Move(Place::local(t))
                    }
                }
            }
            None => self.expr_operand(callee),
        };
        let ops = args.iter().map(|a| self.expr_operand(*a)).collect();
        let div = self.ety(e).is_never();
        self.call(func, ops, dest, div, span);
    }

    /// 変数の場所（クロージャ本体の中では、捕捉した変数は環境のフィールド）
    fn var_place(&mut self, l: LocalId) -> Place {
        if let Some(p) = self.upvar_map.get(&l) {
            return p.clone();
        }
        Place::local(self.local_of(l))
    }

    fn place_ty(&self, p: &Place) -> Ty {
        let mut t = self.locals[p.local as usize].ty.clone();
        for pr in p.proj.iter() {
            t = match pr {
                Proj::Field(_, ft) => ft.clone(),
                Proj::Deref => t.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error),
                Proj::Index(_) | Proj::ConstIndex(_) | Proj::ConstIndexEnd(..) => match t.kind() {
                    TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                    _ => Ty::error(),
                },
                Proj::Subslice(a, b, e) => crate::mir::subslice_ty(&t, *a, *b, *e),
                Proj::Downcast(_) => t,
            };
        }
        t
    }

    // ---------------- patterns ----------------

    fn pat_place(&self, p: PatId, place: Place) -> Place {
        let mut pl = place;
        if let Some(d) = self.tr.pat_derefs.get(&p) {
            for _ in d {
                pl = pl.deref();
            }
        }
        pl
    }

    /// パターンに束縛された変数へ値を移す（照合は済んでいる前提）。
    /// ムーブを伴わない束縛（Copy・参照）を先に、ムーブする束縛を後に行う。列挙子のフィールドの
    /// ムーブは値全体のムーブとして追跡されるため、`E.A { v, n }` で v をムーブした後に n を
    /// 読むと「ムーブ後の使用」と誤って判定されるのを避ける。
    fn bind_pat(&mut self, p: PatId, place: Place) {
        self.bind_pat_phase(p, place.clone(), false);
        self.bind_pat_phase(p, place, true);
    }

    fn bind_pat_phase(&mut self, p: PatId, place: Place, moving: bool) {
        let place = self.pat_place(p, place);
        let span = self.hir.pat(p).span;
        let ty = self.tr.pat_tys[p as usize].clone();
        match &self.hir.pat(p).kind.clone() {
            PatKind::Binding { local, sub } if self.guard_mode => {
                // ガード用：変数を「束縛する値への共有参照」の参照外しとして見せる。値は移さない
                let mode = self.tr.binding_modes.get(&p).copied().unwrap_or(BindingMode::ByValue);
                let lty = self.tr.local_tys[*local as usize].clone();
                let src = match mode {
                    BindingMode::ByValue => place.clone(),
                    BindingMode::ByRef(m) => {
                        let t = self.temp(lty.clone(), span);
                        let bk = if m == Mutbl::Mut { BorrowKind::Mut } else { BorrowKind::Shared };
                        self.assign(Place::local(t), Rvalue::Ref(bk, place.clone()), span);
                        Place::local(t)
                    }
                };
                let gname = format!("guard:{}", self.hir.locals[*local as usize].name);
                let g = self.new_local(Ty::mk_ref(Region::Erased, Mutbl::Not, lty), false, Some(gname), span, false);
                self.push(StmtKind::StorageLive(g), span);
                self.storage.last_mut().unwrap().push(g);
                self.assign(Place::local(g), Rvalue::Ref(BorrowKind::Shared, src), span);
                self.upvar_map.insert(*local, Place::local(g).deref());
                if let Some(s) = sub {
                    self.bind_pat_phase(*s, place, moving);
                }
            }
            PatKind::Binding { local, sub } => {
                let mode0 = self.tr.binding_modes.get(&p).copied().unwrap_or(BindingMode::ByValue);
                let moves = mode0 == BindingMode::ByValue && !self.is_copy(&ty);
                if moves != moving {
                    if let Some(s) = sub {
                        self.bind_pat_phase(*s, place, moving);
                    }
                    return;
                }
                let m = self.local_of(*local);
                self.push(StmtKind::StorageLive(m), span);
                if let Some(inner) = self.unboxed.get(local).cloned() {
                    // Box の中身を取り出して束縛する
                    let f = self.fn_const(self.lang_fn("box_into_inner"), vec![GenericArg::Ty(inner)].into());
                    self.call(f, vec![Operand::Move(place.clone())], Place::local(m), false, span);
                    self.schedule_drop(m);
                    return;
                }
                let mode = self.tr.binding_modes.get(&p).copied().unwrap_or(BindingMode::ByValue);
                let rv = match mode {
                    BindingMode::ByValue => Rvalue::Use(if self.is_copy(&ty) { Operand::Copy(place.clone()) } else { Operand::Move(place.clone()) }),
                    BindingMode::ByRef(Mutbl::Not) => Rvalue::Ref(BorrowKind::Shared, place.clone()),
                    BindingMode::ByRef(Mutbl::Mut) => Rvalue::Ref(BorrowKind::Mut, place.clone()),
                };
                self.assign(Place::local(m), rv, span);
                self.schedule_drop(m);
                if let Some(s) = sub {
                    self.bind_pat_phase(*s, place, moving);
                }
            }
            PatKind::Tuple(elems, rest) => {
                let tys = match ty.kind() {
                    TyKind::Tuple(v) => v.clone(),
                    _ => vec![],
                };
                let pos = expand_rest(elems.len(), *rest, tys.len());
                for (pi, fi) in elems.iter().zip(pos) {
                    self.bind_pat_phase(*pi, place.field(fi as u32, tys.get(fi).cloned().unwrap_or_else(Ty::error)), moving);
                }
            }
            PatKind::TupleStruct { elems, .. } => {
                if let Some((adt, vi, idxs)) = self.tr.pat_adts.get(&p).cloned() {
                    let base = if self.tcx.adt(adt).is_enum { place.project(Proj::Downcast(vi as u32)) } else { place };
                    for (pi, fi) in elems.iter().zip(idxs) {
                        let ft = self.field_ty(&ty, adt, vi, fi);
                        self.bind_pat_phase(*pi, base.field(fi as u32, ft), moving);
                    }
                }
            }
            PatKind::Struct { fields, .. } => {
                if let Some((adt, vi, idxs)) = self.tr.pat_adts.get(&p).cloned() {
                    let base = if self.tcx.adt(adt).is_enum { place.project(Proj::Downcast(vi as u32)) } else { place };
                    for ((_, pi), fi) in fields.iter().zip(idxs) {
                        if fi == usize::MAX {
                            continue;
                        }
                        let ft = self.field_ty(&ty, adt, vi, fi);
                        self.bind_pat_phase(*pi, base.field(fi as u32, ft), moving);
                    }
                }
            }
            PatKind::Ref(_, inner) => self.bind_pat_phase(*inner, place.deref(), moving),
            PatKind::Or(alts) => {
                if let Some(a) = alts.first() {
                    self.bind_pat_phase(*a, place, moving);
                }
            }
            PatKind::Slice { prefix, rest, suffix } => {
                if moving && !self.guard_mode {
                    if let TyKind::Array(et, c) = ty.kind() {
                        if !matches!(c, Const::Val(_)) && self.pat_moves(p) {
                            self.bind_generic_array_moves(&place, &ty, et, prefix, rest, suffix, span);
                            return;
                        }
                    }
                }
                let (pre, suf, rest_place) = self.slice_pat_places(&place, &ty, prefix.len(), suffix.len());
                for (pi, pl) in prefix.iter().zip(pre).chain(suffix.iter().zip(suf)) {
                    self.bind_pat_phase(*pi, pl, moving);
                }
                if let Some(Some(r)) = rest {
                    let mode = self.tr.binding_modes.get(r).copied().unwrap_or(BindingMode::ByValue);
                    match (mode, ty.kind()) {
                        // 配列の残りを値で束縛する：要素ごとに移して（複製して）新しい配列を作る
                        (BindingMode::ByValue, TyKind::Array(et, Const::Val(n))) if !self.guard_mode => {
                            let rty = self.tr.pat_tys[*r as usize].clone();
                            let moves = !self.is_copy(&rty);
                            if moves != moving {
                                return;
                            }
                            let PatKind::Binding { local, .. } = self.hir.pat(*r).kind.clone() else { return };
                            let rspan = self.hir.pat(*r).span;
                            let m = self.local_of(local);
                            self.push(StmtKind::StorageLive(m), rspan);
                            let start = prefix.len() as u64;
                            let end = n - suffix.len() as u64;
                            let ops = (start..end)
                                .map(|j| {
                                    let pl = place.project(Proj::ConstIndex(j));
                                    if self.is_copy(et) { Operand::Copy(pl) } else { Operand::Move(pl) }
                                })
                                .collect();
                            self.assign(Place::local(m), Rvalue::Aggregate(AggKind::Array(et.clone()), ops), rspan);
                            self.schedule_drop(m);
                        }
                        _ => self.bind_pat_phase(*r, rest_place, moving),
                    }
                }
            }
            _ => {}
        }
    }

    /// パターンが値をムーブする束縛を含むか
    fn pat_moves(&self, p: PatId) -> bool {
        match &self.hir.pat(p).kind {
            PatKind::Binding { sub, .. } => {
                let mode = self.tr.binding_modes.get(&p).copied().unwrap_or(BindingMode::ByValue);
                (mode == BindingMode::ByValue && !self.is_copy(&self.tr.pat_tys[p as usize])) || sub.is_some_and(|s| self.pat_moves(s))
            }
            PatKind::Tuple(v, _) => v.iter().any(|x| self.pat_moves(*x)),
            PatKind::Or(v) => v.first().is_some_and(|x| self.pat_moves(*x)),
            PatKind::TupleStruct { elems, .. } => elems.iter().any(|x| self.pat_moves(*x)),
            PatKind::Struct { fields, .. } => fields.iter().any(|(_, x)| self.pat_moves(*x)),
            PatKind::Ref(_, x) => self.pat_moves(*x),
            PatKind::Slice { prefix, rest, suffix } => prefix.iter().chain(suffix.iter()).chain(rest.iter().flatten()).any(|x| self.pat_moves(*x)),
            _ => false,
        }
    }

    /// 長さが型引数の配列から値をムーブする束縛（§6.2）。要素ごとの初期化の追跡はできないので、
    /// 配列全体を `ManuallyDrop` の一時変数へ移し、そこから前の要素・後ろの要素・残りをそれぞれ別の一時変数へ移してから
    /// 部分パターンを束縛する。束縛されなかった部分（`_`・束縛しない `..`・部分的にしか移さない要素）は
    /// それらの一時変数とともに、この腕（文）のスコープの終わりに drop される
    #[allow(clippy::too_many_arguments)]
    fn bind_generic_array_moves(&mut self, place: &Place, ty: &Ty, et: &Ty, prefix: &[PatId], rest: &Option<Option<PatId>>, suffix: &[PatId], span: Span) {
        let md = self.tcx.lang_item("ManuallyDrop");
        let mty = Ty::new(TyKind::Adt(md, vec![GenericArg::Ty(ty.clone())].into()));
        let whole = self.temp(mty, span);
        self.assign(Place::local(whole), Rvalue::Aggregate(AggKind::Adt(md, 0, vec![GenericArg::Ty(ty.clone())].into()), vec![Operand::Move(place.clone())]), span);
        let arr = Place::local(whole).field(0, ty.clone());
        let (pre, suf, rest_place) = self.slice_pat_places(&arr, ty, prefix.len(), suffix.len());
        for (pi, pl) in prefix.iter().zip(pre).chain(suffix.iter().zip(suf)) {
            let e = self.temp(et.clone(), span);
            self.assign(Place::local(e), Rvalue::Use(Operand::Move(pl)), span);
            self.schedule_drop(e);
            self.bind_pat_phase(*pi, Place::local(e), true);
        }
        if let Some(r) = rest {
            let rty = self.place_ty(&rest_place);
            let rt = self.temp(rty, span);
            self.assign(Place::local(rt), Rvalue::Use(Operand::Move(rest_place)), span);
            self.schedule_drop(rt);
            if let Some(r) = r {
                self.bind_pat_phase(*r, Place::local(rt), true);
            }
        }
    }

    /// 配列・スライスのパターンの、前の要素・後ろの要素・残りの場所。
    /// 長さが決まった配列は先頭からの定数の添字、スライス（と長さが型引数の配列）の後ろの要素は末尾からの添字
    fn slice_pat_places(&self, place: &Place, ty: &Ty, np: usize, ns: usize) -> (Vec<Place>, Vec<Place>, Place) {
        let min = (np + ns) as u64;
        let pre: Vec<Place> = (0..np as u64).map(|i| place.project(Proj::ConstIndex(i))).collect();
        match ty.kind() {
            TyKind::Array(_, Const::Val(n)) => {
                let suf = (0..ns as u64).map(|j| place.project(Proj::ConstIndex(n - ns as u64 + j))).collect();
                (pre, suf, place.project(Proj::Subslice(np as u64, n - ns as u64, false)))
            }
            _ => {
                let suf = (0..ns as u64).map(|j| place.project(Proj::ConstIndexEnd(ns as u64 - j, min))).collect();
                (pre, suf, place.project(Proj::Subslice(np as u64, ns as u64, true)))
            }
        }
    }

    fn field_ty(&self, ty: &Ty, adt: DefId, vi: usize, fi: usize) -> Ty {
        let TyKind::Adt(_, s) = ty.kind() else { return Ty::error() };
        let a = self.tcx.adt(adt);
        let ft = erase_regions(&subst(&a.variants[vi].fields[fi].ty, s));
        let mut inf = crate::typeck::infer::InferTables::default();
        self.tcx.normalize(&mut inf, &self.env, &ft)
    }

    /// パターンを照合する。失敗したら fail へ飛ぶ。成功時は現在のブロックで続く
    fn test_pat(&mut self, p: PatId, place: Place, fail: BB) {
        let place = self.pat_place(p, place);
        let span = self.hir.pat(p).span;
        let ty = self.tr.pat_tys[p as usize].clone();
        match &self.hir.pat(p).kind.clone() {
            PatKind::Wild | PatKind::Error => {}
            PatKind::Binding { sub, .. } => {
                if let Some(s) = sub {
                    self.test_pat(*s, place, fail);
                }
            }
            PatKind::Lit(l, neg) => {
                if let Lit::Str(s) = l {
                    // 文字列は Eq.eq で比較する
                    let eq = self.tcx.lang_item("Eq");
                    let m = self.tcx.traits[&eq].methods.iter().find(|(n, _)| n == "eq").unwrap().1;
                    let substs: Substs = vec![GenericArg::Ty(Ty::new(TyKind::Str))].into();
                    let r = self.temp(Ty::bool(), span);
                    let f = self.fn_const(m, substs);
                    let lit = self.str_const(s);
                    self.call(f, vec![Operand::Copy(place), lit], Place::local(r), false, span);
                    self.branch_if(Operand::Copy(Place::local(r)), fail, span);
                    return;
                }
                let c = self.lit_operand(l, &ty, *neg);
                let r = self.temp(Ty::bool(), span);
                self.assign(Place::local(r), Rvalue::BinOp(BinOp::Eq, Operand::Copy(place), c), span);
                self.branch_if(Operand::Copy(Place::local(r)), fail, span);
            }
            PatKind::Range { lo, hi, inclusive } => {
                // 省いた端は比べない
                if let Some(lo) = lo {
                    let a = self.lit_operand(&lo.0, &ty, lo.1);
                    let r1 = self.temp(Ty::bool(), span);
                    self.assign(Place::local(r1), Rvalue::BinOp(BinOp::Ge, Operand::Copy(place.clone()), a), span);
                    self.branch_if(Operand::Copy(Place::local(r1)), fail, span);
                }
                if let Some(hi) = hi {
                    let b = self.lit_operand(&hi.0, &ty, hi.1);
                    let r2 = self.temp(Ty::bool(), span);
                    let op = if *inclusive { BinOp::Le } else { BinOp::Lt };
                    self.assign(Place::local(r2), Rvalue::BinOp(op, Operand::Copy(place), b), span);
                    self.branch_if(Operand::Copy(Place::local(r2)), fail, span);
                }
            }
            PatKind::Tuple(elems, rest) => {
                let tys = match ty.kind() {
                    TyKind::Tuple(v) => v.clone(),
                    _ => vec![],
                };
                let pos = expand_rest(elems.len(), *rest, tys.len());
                for (pi, fi) in elems.iter().zip(pos) {
                    self.test_pat(*pi, place.field(fi as u32, tys.get(fi).cloned().unwrap_or_else(Ty::error)), fail);
                }
            }
            PatKind::Path(res) => {
                if let Some((adt, vi, _)) = self.tr.pat_adts.get(&p).cloned() {
                    self.test_variant(adt, vi, &place, fail, span);
                } else if let Res::Def(d) = res {
                    if self.tcx.def(*d).kind == DefKind::Const {
                        let c = Operand::Const(Constant { kind: ConstKind::Item(*d, empty_substs()), ty: ty.clone() });
                        let r = self.temp(Ty::bool(), span);
                        self.assign(Place::local(r), Rvalue::BinOp(BinOp::Eq, Operand::Copy(place), c), span);
                        self.branch_if(Operand::Copy(Place::local(r)), fail, span);
                    }
                }
            }
            PatKind::TupleStruct { elems, .. } => {
                if let Some((adt, vi, idxs)) = self.tr.pat_adts.get(&p).cloned() {
                    self.test_variant(adt, vi, &place, fail, span);
                    let base = if self.tcx.adt(adt).is_enum { place.project(Proj::Downcast(vi as u32)) } else { place };
                    for (pi, fi) in elems.iter().zip(idxs) {
                        let ft = self.field_ty(&ty, adt, vi, fi);
                        self.test_pat(*pi, base.field(fi as u32, ft), fail);
                    }
                }
            }
            PatKind::Struct { fields, .. } => {
                if let Some((adt, vi, idxs)) = self.tr.pat_adts.get(&p).cloned() {
                    self.test_variant(adt, vi, &place, fail, span);
                    let base = if self.tcx.adt(adt).is_enum { place.project(Proj::Downcast(vi as u32)) } else { place };
                    for ((_, pi), fi) in fields.iter().zip(idxs) {
                        if fi == usize::MAX {
                            continue;
                        }
                        let ft = self.field_ty(&ty, adt, vi, fi);
                        self.test_pat(*pi, base.field(fi as u32, ft), fail);
                    }
                }
            }
            PatKind::Ref(_, inner) => self.test_pat(*inner, place.deref(), fail),
            PatKind::Slice { prefix, rest, suffix } => {
                // スライスは長さを調べる（`..` があれば下限、なければ一致）。長さが決まった配列は調べない
                // （長さが型引数の配列は単相化の後に長さが決まるので調べる）
                if matches!(ty.kind(), TyKind::Slice(_)) || matches!(ty.kind(), TyKind::Array(_, c) if !matches!(c, Const::Val(_))) {
                    let n = (prefix.len() + suffix.len()) as u128;
                    let len = self.temp(Ty::usize(), span);
                    self.assign(Place::local(len), Rvalue::Len(place.clone()), span);
                    let r = self.temp(Ty::bool(), span);
                    let op = if rest.is_some() { BinOp::Ge } else { BinOp::Eq };
                    self.assign(Place::local(r), Rvalue::BinOp(op, Operand::Copy(Place::local(len)), Operand::int(n, Ty::usize())), span);
                    self.branch_if(Operand::Copy(Place::local(r)), fail, span);
                }
                let (pre, suf, _) = self.slice_pat_places(&place, &ty, prefix.len(), suffix.len());
                for (pi, pl) in prefix.iter().zip(pre).chain(suffix.iter().zip(suf)) {
                    self.test_pat(*pi, pl, fail);
                }
            }
            PatKind::Or(alts) => {
                let ok = self.new_block();
                for a in alts {
                    let next = self.new_block();
                    self.test_pat(*a, place.clone(), next);
                    self.goto(ok, span);
                    self.switch_to(next);
                }
                self.goto(fail, span);
                self.switch_to(ok);
            }
        }
    }

    fn test_variant(&mut self, adt: DefId, vi: usize, place: &Place, fail: BB, span: Span) {
        if !self.tcx.adt(adt).is_enum {
            return;
        }
        let d = self.temp(Ty::int(IntTy::U32), span);
        self.assign(Place::local(d), Rvalue::Discriminant(place.clone()), span);
        let ok = self.new_block();
        self.terminate(TermKind::SwitchInt { discr: Operand::Copy(Place::local(d)), targets: vec![(vi as u128, ok)], otherwise: fail }, span);
        self.switch_to(ok);
    }

    fn branch_if(&mut self, cond: Operand, fail: BB, span: Span) {
        let ok = self.new_block();
        self.terminate(TermKind::SwitchInt { discr: cond, targets: vec![(0, fail)], otherwise: ok }, span);
        self.switch_to(ok);
    }

    fn pat_has_bindings(&self, p: PatId) -> bool {
        match &self.hir.pat(p).kind {
            PatKind::Binding { .. } => true,
            PatKind::Tuple(v, _) | PatKind::Or(v) => v.iter().any(|x| self.pat_has_bindings(*x)),
            PatKind::TupleStruct { elems, .. } => elems.iter().any(|x| self.pat_has_bindings(*x)),
            PatKind::Struct { fields, .. } => fields.iter().any(|(_, x)| self.pat_has_bindings(*x)),
            PatKind::Ref(_, x) => self.pat_has_bindings(*x),
            PatKind::Slice { prefix, rest, suffix } => matches!(rest, Some(Some(_))) || prefix.iter().chain(suffix.iter()).any(|x| self.pat_has_bindings(*x)),
            _ => false,
        }
    }

    fn lower_match(&mut self, dest: Place, s: ExprId, arms: &[hir::Arm], span: Span) {
        let pats: Vec<PatId> = arms.iter().map(|a| a.pat).collect();
        let sp = self.scrut_place(s, &pats);
        let join = self.new_block();
        // 束縛を持つ or パターンは選択肢ごとの腕に展開する
        let mut expanded: Vec<(PatId, &hir::Arm)> = vec![];
        for a in arms {
            match &self.hir.pat(a.pat).kind {
                PatKind::Or(alts) if self.pat_has_bindings(a.pat) && self.tr.pat_derefs.get(&a.pat).is_none() => {
                    for alt in alts {
                        expanded.push((*alt, a));
                    }
                }
                _ => expanded.push((a.pat, a)),
            }
        }
        for (pat, arm) in expanded {
            let fail = self.new_block();
            self.test_pat(pat, sp.clone(), fail);
            self.push_scope();
            if let Some(g) = arm.guard {
                // ガードは束縛への共有参照を通して評価し、値はガードが真になってから移す（§6.3）。
                // これにより、ガードが偽のとき後の腕で元の値をそのまま使える
                let saved = self.upvar_map.clone();
                self.guard_mode = true;
                self.bind_pat_phase(pat, sp.clone(), false);
                self.guard_mode = false;
                let depth = self.scopes.len() - 1;
                if self.is_let_chain(g) {
                    // let チェーンのガード（§6.3）：ガードの let の束縛も共有参照として作って項を順に評価し、
                    // すべて真になってから、ガードの束縛、腕のパターンの束縛の順に値を移す。
                    // 失敗したら、その時点までの一時変数を drop して次の腕へ（項ごとに行き先を作る）
                    let mut ops = vec![];
                    self.chain_operands(g, &mut ops);
                    let mut pending: Vec<(PatId, Place)> = vec![];
                    for op in ops {
                        let f = self.new_block();
                        match self.hir.expr(op).kind.clone() {
                            ExprKind::Let(p, scrut) => {
                                let gp = self.scrut_place(scrut, &[p]);
                                self.test_pat(p, gp.clone(), f);
                                self.guard_mode = true;
                                self.bind_pat_phase(p, gp.clone(), false);
                                self.guard_mode = false;
                                pending.push((p, gp));
                            }
                            _ => {
                                let c = self.expr_operand(op);
                                self.branch_if(c, f, span);
                            }
                        }
                        let cont = self.cur;
                        self.switch_to(f);
                        self.exit_scopes(depth, span);
                        self.goto(fail, span);
                        self.switch_to(cont);
                    }
                    self.commit_chain(&mut pending, &saved);
                    self.upvar_map = saved;
                } else {
                    let c = self.expr_operand(g);
                    self.upvar_map = saved;
                    let gfail = self.new_block();
                    let ok = self.new_block();
                    self.terminate(TermKind::SwitchInt { discr: c, targets: vec![(0, gfail)], otherwise: ok }, span);
                    self.switch_to(gfail);
                    self.exit_scopes(depth, span);
                    self.goto(fail, span);
                    self.switch_to(ok);
                }
            }
            self.bind_pat(pat, sp.clone());
            self.expr_into(dest.clone(), arm.body);
            self.pop_scope(span);
            self.goto(join, span);
            self.switch_to(fail);
        }
        self.terminate(TermKind::Unreachable, span);
        self.switch_to(join);
    }

    fn is_let_chain(&self, c: ExprId) -> bool {
        match &self.hir.expr(c).kind {
            ExprKind::Binary(BinOp::And, a, b) => self.is_let_chain(*a) || self.is_let_chain(*b),
            ExprKind::Let(..) => true,
            _ => false,
        }
    }

    fn chain_operands(&self, c: ExprId, out: &mut Vec<ExprId>) {
        match &self.hir.expr(c).kind {
            ExprKind::Binary(BinOp::And, a, b) => {
                self.chain_operands(*a, out);
                self.chain_operands(*b, out);
            }
            _ => out.push(c),
        }
    }

    /// let チェーン `if let p1 = e1 && c1 && let p2 = e2 && c2 { … }`（§5）。
    /// let の照合が済んだら、束縛はまずガードと同じく共有参照として作り、続く bool の項を評価する。
    /// 次の let の前（または最後）まで項がすべて真になったところで値を移す（束縛を確定する）。
    /// どこかで偽・不一致になったら、それまでに確定した束縛を drop して else へ進む
    fn lower_if_chain(&mut self, dest: Place, c: ExprId, then: ExprId, els: Option<ExprId>, span: Span) {
        let mut ops = vec![];
        self.chain_operands(c, &mut ops);
        let else_bb = self.new_block();
        let join = self.new_block();
        self.push_scope();
        let depth = self.scopes.len() - 1;
        let saved = self.upvar_map.clone();
        let mut pending: Vec<(PatId, Place)> = vec![];
        for op in ops {
            let fail = self.new_block();
            match self.hir.expr(op).kind.clone() {
                ExprKind::Let(p, scrut) => {
                    self.commit_chain(&mut pending, &saved);
                    let sp = self.scrut_place(scrut, &[p]);
                    self.test_pat(p, sp.clone(), fail);
                    self.guard_mode = true;
                    self.bind_pat_phase(p, sp.clone(), false);
                    self.guard_mode = false;
                    pending.push((p, sp));
                }
                _ => {
                    let cop = self.expr_operand(op);
                    self.branch_if(cop, fail, span);
                }
            }
            // 失敗したとき：ここまでに確定した束縛と一時変数を drop して else へ
            let cont = self.cur;
            self.switch_to(fail);
            self.exit_scopes(depth, span);
            self.goto(else_bb, span);
            self.switch_to(cont);
        }
        self.commit_chain(&mut pending, &saved);
        self.expr_into(dest.clone(), then);
        self.pop_scope(span);
        self.goto(join, span);
        self.switch_to(else_bb);
        match els {
            Some(x) => self.expr_into(dest, x),
            None => self.assign(dest, Rvalue::Use(Operand::unit()), span),
        }
        self.goto(join, span);
        self.switch_to(join);
    }

    /// let チェーンの保留中の束縛を確定する（共有参照としての見せ方をやめ、値を移す）
    fn commit_chain(&mut self, pending: &mut Vec<(PatId, Place)>, saved: &HashMap<LocalId, Place>) {
        if pending.is_empty() {
            return;
        }
        self.upvar_map = saved.clone();
        for (p, pl) in std::mem::take(pending) {
            self.bind_pat(p, pl);
        }
    }

    fn lower_for(&mut self, dest: Place, e: ExprId, pat: PatId, iter: ExprId, body: ExprId, span: Span) {
        let Some(fi) = self.tr.for_info.get(&e).cloned() else { return };
        self.push_scope();
        let it = self.new_local(fi.iter_ty.clone(), true, Some("<iter>".into()), span, false);
        self.push(StmtKind::StorageLive(it), span);
        self.mark_storage(it);
        match &fi.into_iter {
            Some((m, substs)) => {
                let a = self.expr_operand(iter);
                let f = self.fn_const(*m, substs.clone());
                self.call(f, vec![a], Place::local(it), false, span);
            }
            None => self.expr_into(Place::local(it), iter),
        }
        self.schedule_drop(it);
        let head = self.new_block();
        let exit = self.new_block();
        self.goto(head, span);
        self.switch_to(head);
        let opt_ty = self.tcx.option_ty(fi.item_ty.clone());
        let next = self.temp(opt_ty, span);
        let r = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Mut, fi.iter_ty.clone()), span);
        self.assign(Place::local(r), Rvalue::Ref(BorrowKind::Mut, Place::local(it)), span);
        let f = self.fn_const(fi.next.0, fi.next.1.clone());
        self.call(f, vec![Operand::Move(Place::local(r))], Place::local(next), false, span);
        let opt = self.tcx.lang_item("Option");
        let some_idx = self.tcx.variant_index_by_name(opt, "Some");
        let d = self.temp(Ty::int(IntTy::U32), span);
        self.assign(Place::local(d), Rvalue::Discriminant(Place::local(next)), span);
        let some_bb = self.new_block();
        self.terminate(TermKind::SwitchInt { discr: Operand::Copy(Place::local(d)), targets: vec![(some_idx as u128, some_bb)], otherwise: exit }, span);
        self.switch_to(some_bb);
        self.push_scope();
        let item = self.new_local(fi.item_ty.clone(), false, None, span, false);
        self.push(StmtKind::StorageLive(item), span);
        self.mark_storage(item);
        let payload = Place::local(next).project(Proj::Downcast(some_idx)).field(0, fi.item_ty.clone());
        let op = if self.is_copy(&fi.item_ty) { Operand::Copy(payload) } else { Operand::Move(payload) };
        self.assign(Place::local(item), Rvalue::Use(op), span);
        self.schedule_drop(item);
        self.bind_pat(pat, Place::local(item));
        self.loops.push(LoopCtx { brk: exit, cont: head, dest: None, depth: self.scopes.len() - 1 });
        let ut = self.temp(Ty::unit(), span);
        self.expr_into(Place::local(ut), body);
        self.loops.pop();
        self.pop_scope(span);
        self.goto(head, span);
        self.switch_to(exit);
        self.pop_scope(span);
        self.assign(dest, Rvalue::Use(Operand::unit()), span);
    }

    fn lower_try(&mut self, dest: Place, e: ExprId, x: ExprId, span: Span) {
        let Some(ti) = self.tr.try_info.get(&e).cloned() else { return };
        let xt = self.tr.expr_ty_adjusted(x);
        let t = self.new_local(xt.clone(), false, None, span, false);
        self.push(StmtKind::StorageLive(t), span);
        self.mark_storage(t);
        self.expr_into(Place::local(t), x);
        let TyKind::Adt(adt, _) = xt.kind() else { return };
        let (ok_idx, err_idx) = if ti.is_option {
            (self.tcx.variant_index_by_name(*adt, "Some"), self.tcx.variant_index_by_name(*adt, "None"))
        } else if ti.is_cf {
            (self.tcx.variant_index_by_name(*adt, "Continue"), self.tcx.variant_index_by_name(*adt, "Break"))
        } else {
            (self.tcx.variant_index_by_name(*adt, "Ok"), self.tcx.variant_index_by_name(*adt, "Err"))
        };
        let d = self.temp(Ty::int(IntTy::U32), span);
        self.assign(Place::local(d), Rvalue::Discriminant(Place::local(t)), span);
        let ok_bb = self.new_block();
        let err_bb = self.new_block();
        self.terminate(TermKind::SwitchInt { discr: Operand::Copy(Place::local(d)), targets: vec![(ok_idx as u128, ok_bb)], otherwise: err_bb }, span);
        // エラー：早期リターン
        self.switch_to(err_bb);
        let ret_ty = self.ret_ty.clone();
        let TyKind::Adt(radt, rsubsts) = ret_ty.kind() else { return };
        if ti.is_option {
            let none_idx = self.tcx.variant_index_by_name(*radt, "None");
            self.assign(Place::local(RETURN_PLACE), Rvalue::Aggregate(AggKind::Adt(*radt, none_idx, rsubsts.clone()), vec![]), span);
        } else {
            let err_ty = ti.err_ty.clone();
            let ep = Place::local(t).project(Proj::Downcast(err_idx)).field(0, err_ty.clone());
            let mut eop = if self.is_copy(&err_ty) { Operand::Copy(ep) } else { Operand::Move(ep) };
            if let Some((m, substs)) = &ti.from {
                let target = rsubsts[1].ty();
                let conv = self.temp(target, span);
                let f = self.fn_const(*m, substs.clone());
                self.call(f, vec![eop], Place::local(conv), false, span);
                eop = Operand::Move(Place::local(conv));
            }
            let rerr = self.tcx.variant_index_by_name(*radt, if ti.is_cf { "Break" } else { "Err" });
            self.assign(Place::local(RETURN_PLACE), Rvalue::Aggregate(AggKind::Adt(*radt, rerr, rsubsts.clone()), vec![eop]), span);
        }
        self.exit_scopes(0, span);
        self.terminate(TermKind::Return, span);
        // 成功：値を取り出す
        self.switch_to(ok_bb);
        let op = Place::local(t).project(Proj::Downcast(ok_idx)).field(0, ti.ok_ty.clone());
        let o = if self.is_copy(&ti.ok_ty) { Operand::Copy(op) } else { Operand::Move(op) };
        self.assign(dest, Rvalue::Use(o), span);
    }

    // ---------------- builtins ----------------

    fn build_formatter(&mut self, e: ExprId, args: &[ExprId], span: Span) -> Option<Local> {
        self.tr.fmt_info.get(&e)?;
        let f = self.formatter_local(span);
        let newf = self.fn_const(self.lang_fn("fmt_new"), empty_substs());
        self.call(newf, vec![], Place::local(f), false, span);
        self.fmt_pieces(e, args, span, Place::local(f));
        Some(f)
    }

    fn formatter_local(&mut self, span: Span) -> Local {
        let fmt_ty = Ty::new(TyKind::Adt(self.lang_fn("Formatter"), empty_substs()));
        let f = self.new_local(fmt_ty, true, None, span, false);
        self.push(StmtKind::StorageLive(f), span);
        self.mark_storage(f);
        f
    }

    /// 書式文字列の断片と穴を、場所 fp の Formatter に順に書く
    fn fmt_pieces(&mut self, e: ExprId, args: &[ExprId], span: Span, fp: Place) {
        let Some(fi) = self.tr.fmt_info.get(&e).cloned() else { return };
        let fmt_ty = Ty::new(TyKind::Adt(self.lang_fn("Formatter"), empty_substs()));
        let write_str = self.lang_fn("fmt_write_str");
        let res_ty = self.tcx.fn_sig(write_str).output.clone();
        let rest = &args[(fi.first_arg + 1).min(args.len())..];
        // 引数は先に評価し（左から右）、評価した直後に共有参照を取って書式化が終わるまで保つ（§13.3 条項 11）。
        // これにより、後の引数がそれより前の引数を書き換えると借用の誤りになる（`v` と `v.pop()`）
        let mut arg_places = vec![];
        for a in rest {
            let p = self.expr_place(*a, false);
            let at = self.tr.expr_ty_adjusted(*a);
            let asp = self.hir.expr(*a).span;
            let ar = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Not, at), asp);
            self.assign(Place::local(ar), Rvalue::Ref(BorrowKind::Shared, p), asp);
            arg_places.push(Place::local(ar).deref());
        }
        for piece in &fi.pieces {
            let r = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Mut, fmt_ty.clone()), span);
            self.assign(Place::local(r), Rvalue::Ref(BorrowKind::Mut, fp.clone()), span);
            let out = self.temp(res_ty.clone(), span);
            match piece {
                FmtPiece::Lit(s) => {
                    let func = self.fn_const(write_str, empty_substs());
                    let lit = self.str_const(s);
                    self.call(func, vec![Operand::Move(Place::local(r)), lit], Place::local(out), false, span);
                }
                FmtPiece::Arg(h) => {
                    let index = h.index;
                    let Some(p) = arg_places.get(index).cloned() else { continue };
                    let (m, substs) = fi.arg_fns[h.func].clone();
                    let at = self.tr.expr_ty_adjusted(rest[index]);
                    // 幅・精度・フラグ：Formatter に設定し、書式化の後で幅に合わせて埋める（§13.3）
                    let start = if h.plain {
                        None
                    } else {
                        let mut flags = h.flags;
                        let count = |c: &FmtCount, places: &Vec<Place>| -> Option<Operand> {
                            match c {
                                FmtCount::None => None,
                                FmtCount::Lit(n) => Some(Operand::Const(Constant { kind: ConstKind::Int(*n as u128), ty: Ty::usize() })),
                                FmtCount::Arg(i) => places.get(*i).map(|p| Operand::Copy(p.clone())),
                            }
                        };
                        let zero = || Operand::Const(Constant { kind: ConstKind::Int(0), ty: Ty::usize() });
                        let w = count(&h.width, &arg_places);
                        let pr = count(&h.precision, &arg_places);
                        if w.is_some() {
                            flags |= crate::typeck::FMT_HAS_WIDTH;
                        }
                        if pr.is_some() {
                            flags |= crate::typeck::FMT_HAS_PREC;
                        }
                        let mut base = at.clone();
                        while let TyKind::Ref(_, _, x) = base.kind() {
                            base = x.clone();
                        }
                        if matches!(base.kind(), TyKind::Int(_) | TyKind::Float(_)) {
                            flags |= crate::typeck::FMT_NUMERIC;
                        }
                        let rb = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Mut, fmt_ty.clone()), span);
                        self.assign(Place::local(rb), Rvalue::Ref(BorrowKind::Mut, fp.clone()), span);
                        let st = self.temp(Ty::usize(), span);
                        let func = self.fn_const(self.lang_fn("fmt_begin"), empty_substs());
                        let fill = Operand::Const(Constant { kind: ConstKind::Char(h.fill), ty: Ty::new(TyKind::Char) });
                        let fl = Operand::Const(Constant { kind: ConstKind::Int(flags as u128), ty: Ty::int(IntTy::U32) });
                        self.call(
                            func,
                            vec![Operand::Move(Place::local(rb)), fill, fl, w.unwrap_or_else(zero), pr.unwrap_or_else(zero)],
                            Place::local(st),
                            false,
                            span,
                        );
                        Some(st)
                    };
                    let ar = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Not, at), span);
                    self.assign(Place::local(ar), Rvalue::Ref(BorrowKind::Shared, p), span);
                    let func = self.fn_const(m, substs);
                    self.call(func, vec![Operand::Move(Place::local(ar)), Operand::Move(Place::local(r))], Place::local(out), false, span);
                    if let Some(st) = start {
                        let re = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Mut, fmt_ty.clone()), span);
                        self.assign(Place::local(re), Rvalue::Ref(BorrowKind::Mut, fp.clone()), span);
                        let u = self.temp(Ty::unit(), span);
                        let func = self.fn_const(self.lang_fn("fmt_end"), empty_substs());
                        self.call(func, vec![Operand::Move(Place::local(re)), Operand::Move(Place::local(st))], Place::local(u), false, span);
                    }
                }
            }
        }
    }

    /// `write(dst, "…", 引数…)`（§13.3.1）。dst は再借用し、型で書き方を選ぶ：
    /// Formatter には外側の穴の指定を退避してそのまま書き足し、String はその中身を出力先にし（どちらも余分な確保をしない）、
    /// そのほかの W: Write には書式化した結果を write_str で渡す
    fn lower_write(&mut self, dest: Place, e: ExprId, args: &[ExprId], span: Span) {
        let Some(&d) = args.first() else { return };
        if !self.tr.fmt_info.contains_key(&e) {
            return;
        }
        let dt = self.tr.expr_ty_adjusted(d);
        let TyKind::Ref(_, Mutbl::Mut, inner) = dt.kind() else { return };
        let inner = inner.clone();
        let dp = self.expr_place(d, true);
        let r = self.temp(dt.clone(), span);
        self.assign(Place::local(r), Rvalue::Ref(BorrowKind::Mut, dp.deref()), span);
        let reborrow = |this: &mut Self| {
            let t = this.temp(dt.clone(), span);
            this.assign(Place::local(t), Rvalue::Ref(BorrowKind::Mut, Place::local(r).deref()), span);
            Operand::Move(Place::local(t))
        };
        let is_adt = |this: &Self, name: &str| matches!(inner.kind(), TyKind::Adt(a, _) if this.tcx.lang.get(name) == Some(a));
        if is_adt(self, "Formatter") {
            let st_ty = self.tcx.fn_sig(self.lang_fn("fmt_nested_begin")).output.clone();
            let st = self.temp(st_ty, span);
            let a = reborrow(self);
            let fb = self.fn_const(self.lang_fn("fmt_nested_begin"), empty_substs());
            self.call(fb, vec![a], Place::local(st), false, span);
            self.fmt_pieces(e, args, span, Place::local(r).deref());
            let a = reborrow(self);
            let fe = self.fn_const(self.lang_fn("fmt_nested_end"), empty_substs());
            self.call(fe, vec![a, Operand::Move(Place::local(st))], dest, false, span);
        } else if is_adt(self, "String") {
            let f = self.formatter_local(span);
            let a = reborrow(self);
            let fs = self.fn_const(self.lang_fn("fmt_from_string"), empty_substs());
            self.call(fs, vec![a], Place::local(f), false, span);
            self.fmt_pieces(e, args, span, Place::local(f));
            let a = reborrow(self);
            let fi = self.fn_const(self.lang_fn("fmt_into_string"), empty_substs());
            self.call(fi, vec![a, Operand::Move(Place::local(f))], dest, false, span);
        } else {
            let f = self.formatter_local(span);
            let newf = self.fn_const(self.lang_fn("fmt_new"), empty_substs());
            self.call(newf, vec![], Place::local(f), false, span);
            self.fmt_pieces(e, args, span, Place::local(f));
            let a = reborrow(self);
            // 結果が Result[(), std.io.Error] なら std.io.Write への書込み（§13.3.1）
            let io = matches!(self.tr.expr_ty(e).kind(), TyKind::Adt(_, s) if matches!(s.get(1), Some(GenericArg::Ty(t)) if matches!(t.kind(), TyKind::Adt(d, _) if self.tcx.lang.get("IoError") == Some(d))));
            let wt = self.fn_const(self.lang_fn(if io { "io_write_fmt" } else { "fmt_write_to" }), vec![GenericArg::Ty(inner.clone())].into());
            self.call(wt, vec![a, Operand::Move(Place::local(f))], dest, false, span);
        }
    }

    fn panic_with(&mut self, f: Local, span: Span) {
        let pf = self.fn_const(self.lang_fn("panic_fmt"), empty_substs());
        let l = self.loc_operand(span);
        let t = self.temp(Ty::never(), span);
        self.call(pf, vec![Operand::Move(Place::local(f)), l], Place::local(t), true, span);
    }

    fn panic_str(&mut self, msg: &str, span: Span) {
        let pf = self.fn_const(self.lang_fn("panic_impl"), empty_substs());
        let l = self.loc_operand(span);
        let m = self.str_const(msg);
        let t = self.temp(Ty::never(), span);
        self.call(pf, vec![m, l], Place::local(t), true, span);
    }

    /// フリースタンディングと `std = "core"` のパッケージ（§12.2）では書式化（ヒープを使う Formatter）を使えないため、
    /// 書式文字列をそのまま停止理由にする
    fn bare_panic(&mut self, kind: Builtin, args: &[ExprId], span: Span) -> bool {
        if self.tcx.opts.test_mode {
            return false;
        }
        let core_pkg = self.tcx.packages.get(self.tcx.def(self.owner).package as usize).map(|p| !p.is_std && p.layer == StdLayer::Core).unwrap_or(false);
        if !self.tcx.opts.freestanding && !core_pkg {
            return false;
        }
        let first = match kind {
            Builtin::Assert => 1,
            Builtin::AssertEq | Builtin::AssertNe => 2,
            _ => 0,
        };
        let lit = match args.get(first).map(|a| &self.hir.expr(*a).kind) {
            Some(ExprKind::Lit(Lit::Str(s))) => Some(s.to_string()),
            _ => None,
        };
        match kind {
            Builtin::Panic | Builtin::Unreachable | Builtin::Todo => {
                let base = match kind {
                    Builtin::Todo => "not yet implemented",
                    Builtin::Unreachable => "internal error: entered unreachable code",
                    _ => "explicit panic",
                };
                self.panic_str(lit.as_deref().unwrap_or(base), span);
            }
            Builtin::Assert => {
                let Some(c) = args.first() else { return true };
                let cop = self.expr_operand(*c);
                let fail = self.new_block();
                let ok = self.new_block();
                self.terminate(TermKind::SwitchInt { discr: cop, targets: vec![(0, fail)], otherwise: ok }, span);
                self.switch_to(fail);
                let src = self.tcx.sm.snippet(self.span(*c)).to_string();
                let m = lit.unwrap_or_else(|| format!("assertion failed: {}", src));
                self.panic_str(&m, span);
                self.switch_to(ok);
            }
            _ => return false,
        }
        true
    }

    fn lower_builtin(&mut self, dest: Place, e: ExprId, kind: Builtin, args: &[ExprId], span: Span) {
        if matches!(kind, Builtin::Panic | Builtin::Unreachable | Builtin::Todo | Builtin::Assert) && self.bare_panic(kind, args, span) {
            if kind == Builtin::Assert {
                self.assign(dest, Rvalue::Use(Operand::unit()), span);
            }
            return;
        }
        match kind {
            Builtin::Print | Builtin::Println | Builtin::Eprint | Builtin::Eprintln => {
                let Some(f) = self.build_formatter(e, args, span) else { return };
                let pf = self.fn_const(self.lang_fn("fmt_print"), empty_substs());
                let nl = matches!(kind, Builtin::Println | Builtin::Eprintln);
                let err = matches!(kind, Builtin::Eprint | Builtin::Eprintln);
                self.call(pf, vec![Operand::Move(Place::local(f)), Operand::bool(nl), Operand::bool(err)], dest, false, span);
            }
            Builtin::Format => {
                let Some(f) = self.build_formatter(e, args, span) else { return };
                let ff = self.fn_const(self.lang_fn("fmt_finish"), empty_substs());
                self.call(ff, vec![Operand::Move(Place::local(f))], dest, false, span);
            }
            Builtin::Write | Builtin::Writeln => self.lower_write(dest, e, args, span),
            Builtin::Panic => {
                let Some(f) = self.build_formatter(e, args, span) else { return };
                self.panic_with(f, span);
            }
            Builtin::Unreachable | Builtin::Todo => {
                let base = if kind == Builtin::Todo { "not yet implemented" } else { "internal error: entered unreachable code" };
                if args.is_empty() {
                    self.panic_str(base, span);
                } else {
                    let Some(f) = self.build_formatter(e, args, span) else { return };
                    self.panic_with(f, span);
                }
            }
            Builtin::Assert => {
                let Some(c) = args.first() else { return };
                let cop = self.expr_operand(*c);
                let fail = self.new_block();
                let ok = self.new_block();
                self.terminate(TermKind::SwitchInt { discr: cop, targets: vec![(0, fail)], otherwise: ok }, span);
                self.switch_to(fail);
                if args.len() > 1 {
                    if let Some(f) = self.build_formatter(e, args, span) {
                        self.panic_with(f, span);
                    }
                } else {
                    let src = self.tcx.sm.snippet(self.span(*c)).to_string();
                    self.panic_str(&format!("assertion failed: {}", src), span);
                }
                self.switch_to(ok);
                self.assign(dest, Rvalue::Use(Operand::unit()), span);
            }
            Builtin::AssertEq | Builtin::AssertNe => {
                let ne = kind == Builtin::AssertNe;
                let Some(fi) = self.tr.fmt_info.get(&e).cloned() else { return };
                if args.len() < 2 || fi.arg_fns.len() < 2 {
                    return;
                }
                let pa = self.expr_place(args[0], false);
                let pb = self.expr_place(args[1], false);
                let at = self.tr.expr_ty_adjusted(args[0]);
                let rty = Ty::mk_ref(Region::Erased, Mutbl::Not, at.clone());
                let ra = self.temp(rty.clone(), span);
                self.assign(Place::local(ra), Rvalue::Ref(BorrowKind::Shared, pa), span);
                let rb = self.temp(rty.clone(), span);
                self.assign(Place::local(rb), Rvalue::Ref(BorrowKind::Shared, pb), span);
                let eq = self.temp(Ty::bool(), span);
                let (em, es) = fi.arg_fns[0].clone();
                let ef = self.fn_const(em, es);
                self.call(ef, vec![Operand::Copy(Place::local(ra)), Operand::Copy(Place::local(rb))], Place::local(eq), false, span);
                let fail = self.new_block();
                let ok = self.new_block();
                // assert_eq は等しくなければ、assert_ne は等しければ失敗する
                let targets = if ne { vec![(0, ok)] } else { vec![(0, fail)] };
                let otherwise = if ne { fail } else { ok };
                self.terminate(TermKind::SwitchInt { discr: Operand::Copy(Place::local(eq)), targets, otherwise }, span);
                self.switch_to(fail);
                // 失敗時のメッセージ：利用者のメッセージ（あれば）と、left / right を Debug で表示
                let fmt_ty = Ty::new(TyKind::Adt(self.lang_fn("Formatter"), empty_substs()));
                let f = self.new_local(fmt_ty.clone(), true, None, span, false);
                let newf = self.fn_const(self.lang_fn("fmt_new"), empty_substs());
                self.call(newf, vec![], Place::local(f), false, span);
                let write_str = self.lang_fn("fmt_write_str");
                let res_ty = self.tcx.fn_sig(write_str).output.clone();
                let (dm, ds) = fi.arg_fns[1].clone();
                let head = if ne { "assertion `left != right` failed" } else { "assertion `left == right` failed" };
                {
                    let fr = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Mut, fmt_ty.clone()), span);
                    self.assign(Place::local(fr), Rvalue::Ref(BorrowKind::Mut, Place::local(f)), span);
                    let out = self.temp(res_ty.clone(), span);
                    let func = self.fn_const(write_str, empty_substs());
                    let lit = if args.len() > 2 { self.str_const(&format!("{}: ", head)) } else { self.str_const(head) };
                    self.call(func, vec![Operand::Move(Place::local(fr)), lit], Place::local(out), false, span);
                }
                // 利用者のメッセージ（`assert_eq(a, b, "書式", 引数…)`）は失敗したときだけ評価する
                if args.len() > 2 {
                    self.fmt_pieces(e, args, span, Place::local(f));
                }
                let parts: Vec<(Option<&str>, Option<Local>)> = vec![
                    (Some("\n  left: "), None),
                    (None, Some(ra)),
                    (Some("\n right: "), None),
                    (None, Some(rb)),
                ];
                for (s, r) in parts {
                    let fr = self.temp(Ty::mk_ref(Region::Erased, Mutbl::Mut, fmt_ty.clone()), span);
                    self.assign(Place::local(fr), Rvalue::Ref(BorrowKind::Mut, Place::local(f)), span);
                    let out = self.temp(res_ty.clone(), span);
                    if let Some(s) = s {
                        let func = self.fn_const(write_str, empty_substs());
                        let lit = self.str_const(s);
                        self.call(func, vec![Operand::Move(Place::local(fr)), lit], Place::local(out), false, span);
                    } else if let Some(r) = r {
                        let func = self.fn_const(dm, ds.clone());
                        self.call(func, vec![Operand::Copy(Place::local(r)), Operand::Move(Place::local(fr))], Place::local(out), false, span);
                    }
                }
                self.panic_with(f, span);
                self.switch_to(ok);
                self.assign(dest, Rvalue::Use(Operand::unit()), span);
            }
            Builtin::SizeOf | Builtin::TypeName => {}
            Builtin::Asm => {
                let lit = |b: &Self, i: usize| -> Rc<str> {
                    match args.get(i).map(|a| &b.hir.expr(*a).kind) {
                        Some(ExprKind::Lit(Lit::Str(s))) => s.as_str().into(),
                        _ => "".into(),
                    }
                };
                let tpl = lit(self, 0);
                let cons = lit(self, 1);
                let ops: Vec<Operand> = args.iter().skip(2).map(|a| self.expr_operand(*a)).collect();
                self.assign(dest, Rvalue::InlineAsm(tpl, cons, ops), span);
            }
        }
    }
}

pub fn mask(bits: u32) -> u128 {
    if bits >= 128 {
        u128::MAX
    } else {
        (1u128 << bits) - 1
    }
}

fn place_ty_of(locals: &[LocalDecl], p: &Place) -> Ty {
    let mut t = locals[p.local as usize].ty.clone();
    for pr in p.proj.iter() {
        t = match pr {
            Proj::Field(_, ft) => ft.clone(),
            Proj::Deref => t.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error),
            Proj::Index(_) | Proj::ConstIndex(_) | Proj::ConstIndexEnd(..) => match t.kind() {
                TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                _ => Ty::error(),
            },
            Proj::Subslice(a, b, e) => crate::mir::subslice_ty(&t, *a, *b, *e),
            Proj::Downcast(_) => t,
        };
    }
    t
}

fn expand_rest(n_pats: usize, rest: Option<usize>, n_fields: usize) -> Vec<usize> {
    match rest {
        None => (0..n_pats).collect(),
        Some(r) => {
            let mut v: Vec<usize> = (0..r).collect();
            let tail = n_pats.saturating_sub(r);
            v.extend(n_fields.saturating_sub(tail)..n_fields);
            v
        }
    }
}

/// クロージャ本体の環境引数の型
pub fn closure_env_param_ty(tcx: &Tcx, owner: DefId, e: ExprId, ci: &crate::typeck::ClosureInfo) -> Ty {
    let upvars: Vec<Ty> = ci.captures.iter().map(|c| c.ty.clone()).collect();
    let env = Ty::new(TyKind::Closure(owner, e, closure_fn_substs(tcx, owner, upvars)));
    match ci.kind {
        ClosureKind::Fn => Ty::mk_ref(Region::Erased, Mutbl::Not, env),
        ClosureKind::FnMut => Ty::mk_ref(Region::Erased, Mutbl::Mut, env),
        ClosureKind::FnOnce => env,
    }
}

/// クロージャ型の代入（定義元の恒等代入 + 環境のタプル）
pub fn closure_fn_substs(tcx: &Tcx, owner: DefId, upvars: Vec<Ty>) -> Substs {
    let mut v: Vec<GenericArg> = erase_regions_substs(&tcx.identity_substs(owner)).iter().cloned().collect();
    v.push(GenericArg::Ty(Ty::new(TyKind::Tuple(upvars))));
    v.into()
}

/// パターンが束縛する局所変数
fn pat_locals(hir: &hir::Body, p: PatId, out: &mut Vec<LocalId>) {
    match &hir.pat(p).kind {
        PatKind::Binding { local, sub } => {
            out.push(*local);
            if let Some(s) = sub {
                pat_locals(hir, *s, out);
            }
        }
        PatKind::Tuple(ps, _) | PatKind::TupleStruct { elems: ps, .. } | PatKind::Or(ps) => {
            for x in ps {
                pat_locals(hir, *x, out);
            }
        }
        PatKind::Struct { fields, .. } => {
            for (_, x) in fields {
                pat_locals(hir, *x, out);
            }
        }
        PatKind::Ref(_, x) => pat_locals(hir, *x, out),
        PatKind::Slice { prefix, rest, suffix } => {
            for x in prefix.iter().chain(suffix.iter()) {
                pat_locals(hir, *x, out);
            }
            if let Some(Some(r)) = rest {
                pat_locals(hir, *r, out);
            }
        }
        _ => {}
    }
}
