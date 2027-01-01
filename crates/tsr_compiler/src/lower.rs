//! AST の関数本体を HIR に変換する：名前解決と脱糖（詳細設計書 4.3、5.1）

use crate::collect::{Elided, Holes, TyScope};
use crate::ctx::*;
use crate::hir::*;
use crate::resolve::Ns;
use crate::ty::*;
use std::rc::Rc;
use tsr_diag::{Diagnostic, Span};
use tsr_syntax::ast;

/// 型検査で新しい推論変数に置き換える「穴」
pub fn hole() -> Ty {
    Ty::new(TyKind::Infer(InferTy::Var(u32::MAX)))
}

pub struct Lowerer<'t> {
    tcx: &'t Tcx,
    scope: TyScope,
    body: Body,
    scopes: Vec<Vec<(String, LocalId)>>,
    /// 囲んでいるループのラベル（内側が後ろ）
    /// break・continue の対象（ラベル、ラベル付きブロックか）
    loops: Vec<(Option<String>, bool)>,
    /// 次に作るループに付けるラベル
    pending_label: Option<String>,
    in_closure: u32,
}

/// パスの解釈結果
enum Target {
    Value(Res, Option<Vec<GenericArgHir>>),
    Type(Ty),
    Module(DefId),
    Trait(DefId),
    TypeRelative(Ty, ast::Ident, Option<Vec<GenericArgHir>>),
}

pub fn lower_fn_body(tcx: &Tcx, d: DefId) -> Option<Body> {
    let DefAst::Fn(f) = &tcx.def(d).ast else { return None };
    let block = f.body.as_ref()?;
    let mut l = Lowerer::new(tcx, d);
    let mut params = vec![];
    if let Some(sp) = &f.self_param {
        let mutable = matches!(sp.kind, ast::SelfKind::Value { mutable: true } | ast::SelfKind::Box { mutable: true });
        let local = l.new_local("self", mutable, sp.span);
        params.push(l.add_pat(PatKind::Binding { local, sub: None }, sp.span));
    }
    for p in &f.params {
        params.push(l.lower_pat(&p.pat));
    }
    let value = l.lower_block(block, false);
    l.body.params = params;
    l.body.value = value;
    Some(l.body)
}

pub fn lower_const_body(tcx: &Tcx, d: DefId) -> Option<Body> {
    let DefAst::Const(c) = &tcx.def(d).ast else { return None };
    // 値のないトレイトの関連定数の宣言には本体がない（§8.4.1）
    if !c.has_value {
        return None;
    }
    let mut l = Lowerer::new(tcx, d);
    let value = l.lower_expr(&c.value);
    l.body.value = value;
    Some(l.body)
}

impl<'t> Lowerer<'t> {
    fn new(tcx: &'t Tcx, d: DefId) -> Self {
        Lowerer {
            tcx,
            scope: tcx.scope_for(d),
            body: Body { owner: d, exprs: vec![], pats: vec![], locals: vec![], params: vec![], value: 0, closures: vec![], desugared_wild: vec![], matches_wild: vec![], let_else: vec![], if_let_no_else: vec![], unit_recvs: Default::default() },
            scopes: vec![vec![]],
            loops: vec![],
            pending_label: None,
            in_closure: 0,
        }
    }

    fn add(&mut self, kind: ExprKind, span: Span) -> ExprId {
        self.body.exprs.push(Expr { kind, span });
        (self.body.exprs.len() - 1) as ExprId
    }
    fn add_pat(&mut self, kind: PatKind, span: Span) -> PatId {
        self.body.pats.push(Pat { kind, span });
        (self.body.pats.len() - 1) as PatId
    }
    fn new_local(&mut self, name: &str, mutable: bool, span: Span) -> LocalId {
        self.new_local_ref(name, mutable, None, span)
    }
    /// `ref`・`ref mut` の束縛も表せる局所変数
    fn new_local_ref(&mut self, name: &str, mutable: bool, by_ref: Option<bool>, span: Span) -> LocalId {
        let by_ref = by_ref.map(|m| if m { Mutbl::Mut } else { Mutbl::Not });
        self.body.locals.push(LocalDecl { name: name.to_string(), mutable, by_ref, span });
        let id = (self.body.locals.len() - 1) as LocalId;
        self.scopes.last_mut().unwrap().push((name.to_string(), id));
        id
    }
    fn find_local(&self, name: &str) -> Option<LocalId> {
        for s in self.scopes.iter().rev() {
            for (n, id) in s.iter().rev() {
                if n == name {
                    return Some(*id);
                }
            }
        }
        None
    }
    fn err(&self, d: Diagnostic) {
        self.tcx.emit(d);
    }
    fn push_loop(&mut self) {
        let l = self.pending_label.take();
        self.loops.push((l, false));
    }
    /// break・continue の対象のループ（内側から何個外側か）
    /// continue なら is_continue。ラベル付きブロック（§5.6.1）へは break だけができ、ラベルのない
    /// break・continue はラベル付きブロックを越えられない（どれを指すか紛らわしいため）
    fn loop_target(&self, label: &Option<ast::Ident>, span: Span, is_continue: bool) -> u32 {
        match label {
            None => {
                if self.loops.is_empty() {
                    self.err(Diagnostic::error("E2018", "typeck-break-outside-loop").span(span));
                } else if self.loops.last().unwrap().1 {
                    let kw = if is_continue { "continue" } else { "break" };
                    self.err(Diagnostic::error("E2086", "typeck-unlabeled-in-labeled-block").arg("kw", kw).span(span));
                }
                0
            }
            Some(l) => match self.loops.iter().rev().position(|x| x.0.as_deref() == Some(l.name.as_str())) {
                Some(i) => {
                    if is_continue && self.loops[self.loops.len() - 1 - i].1 {
                        self.err(Diagnostic::error("E2087", "typeck-continue-labeled-block").arg("name", &l.name).span(l.span));
                    }
                    i as u32
                }
                None => {
                    self.err(Diagnostic::error("E1021", "resolve-undeclared-label").arg("name", &l.name).span(l.span).note("resolve-undeclared-label.note"));
                    0
                }
            },
        }
    }
    /// パターンが束縛する局所変数（出現順）
    fn pat_bindings(&self, p: PatId, out: &mut Vec<LocalId>) {
        match &self.body.pat(p).kind {
            PatKind::Binding { local, sub } => {
                if !out.contains(local) {
                    out.push(*local);
                }
                if let Some(s) = sub {
                    self.pat_bindings(*s, out);
                }
            }
            PatKind::Tuple(ps, _) | PatKind::TupleStruct { elems: ps, .. } | PatKind::Or(ps) => {
                for x in ps.clone() {
                    self.pat_bindings(x, out);
                }
            }
            PatKind::Struct { fields, .. } => {
                for (_, x) in fields.clone() {
                    self.pat_bindings(x, out);
                }
            }
            PatKind::Ref(_, x) => self.pat_bindings(*x, out),
            PatKind::Slice { prefix, rest, suffix } => {
                let (prefix, rest, suffix) = (prefix.clone(), *rest, suffix.clone());
                for x in prefix {
                    self.pat_bindings(x, out);
                }
                if let Some(Some(r)) = rest {
                    self.pat_bindings(r, out);
                }
                for x in suffix {
                    self.pat_bindings(x, out);
                }
            }
            _ => {}
        }
    }
    /// 脱糖で補う `_` の腕
    /// let チェーンの条件を左から順に下ろす。let の束縛は今のスコープに入り、後ろの項から見える
    fn lower_let_chain(&mut self, e: &ast::Expr) -> ExprId {
        match &e.kind {
            ast::ExprKind::Binary(ast::BinOp::And, a, b) => {
                let a = self.lower_let_chain(a);
                let b = self.lower_let_chain(b);
                self.add(ExprKind::Binary(ast::BinOp::And, a, b), e.span)
            }
            ast::ExprKind::Let { pat, scrut } => {
                let s = self.lower_expr(scrut);
                let p = self.lower_pat(pat);
                self.add(ExprKind::Let(p, s), e.span)
            }
            _ => self.lower_expr(e),
        }
    }

    /// 組込みの `dbg(式…)`（§13.3）：値を評価して、位置・式の文字列・値（`{:#?}`）を標準エラー出力に書き、値をそのまま返す。
    /// `match (a, b) { (t0, t1) => { eprintln("[位置] a = {:#?}", t0); …; (t0, t1) } }` に下ろす。
    /// 引数が1つなら組にせずその値を、引数がなければ位置だけを書いて `()` を返す
    fn lower_dbg(&mut self, args: &[ast::Expr], span: Span) -> ExprId {
        let loc = self.tcx.loc_str(span);
        let esc = |s: &str| s.replace('{', "{{").replace('}', "}}");
        if args.is_empty() {
            let f = self.add(ExprKind::Lit(ast::Lit::Str(format!("[{}]", esc(&loc)))), span);
            return self.add(ExprKind::Builtin { kind: Builtin::Eprintln, args: vec![f] }, span);
        }
        let vals: Vec<ExprId> = args.iter().map(|a| self.lower_expr(a)).collect();
        let scrut = if vals.len() == 1 { vals[0] } else { self.add(ExprKind::Tuple(vals.clone()), span) };
        self.scopes.push(vec![]);
        let mut locals = vec![];
        let mut pats = vec![];
        for a in args {
            let l = self.new_local("_dbg", false, a.span);
            pats.push(self.add_pat(PatKind::Binding { local: l, sub: None }, a.span));
            locals.push(l);
        }
        let pat = if pats.len() == 1 { pats[0] } else { self.add_pat(PatKind::Tuple(pats, None), span) };
        let mut stmts = vec![];
        for (a, l) in args.iter().zip(&locals) {
            let src = self.tcx.sm.snippet(a.span).to_string();
            let f = self.add(ExprKind::Lit(ast::Lit::Str(format!("[{}] {} = {{:#?}}", esc(&loc), esc(&src)))), a.span);
            let v = self.add(ExprKind::Local(*l), a.span);
            let p = self.add(ExprKind::Builtin { kind: Builtin::Eprintln, args: vec![f, v] }, a.span);
            stmts.push(Stmt::Expr { expr: p, semi: true });
        }
        let outs: Vec<ExprId> = locals.iter().map(|l| self.add(ExprKind::Local(*l), span)).collect();
        let tail = if outs.len() == 1 { outs[0] } else { self.add(ExprKind::Tuple(outs), span) };
        let body = self.add(ExprKind::Block { stmts, tail: Some(tail), unsafe_: false }, span);
        self.scopes.pop();
        self.add(ExprKind::Match(scrut, vec![Arm { pat, guard: None, body, span }]), span)
    }

    fn wild_arm(&mut self, user_pat: Span, body: ExprId, span: Span) -> Arm {
        let w = self.add_pat(PatKind::Wild, user_pat);
        self.body.desugared_wild.push((w, user_pat));
        Arm { pat: w, guard: None, body, span }
    }

    pub fn lower_ty(&self, t: &ast::Type) -> Ty {
        let mut h = || hole();
        self.tcx.lower_ty(&self.scope, t, &mut Elided::Erased, &mut Holes::Infer(&mut h))
    }

    fn lower_generic_arg(&self, a: &ast::GenericArg) -> Option<GenericArgHir> {
        match a {
            ast::GenericArg::Type(t) => {
                // 名前1語で const 定義・const 引数なら値として扱う
                if let ast::TypeKind::Path(p) = &t.kind {
                    if p.segments.len() == 1 && p.segments[0].args.is_none() {
                        let n = &p.segments[0].ident.name;
                        let is_ty = self.tcx.lookup_scope(self.scope.module, n, Ns::Type).is_some()
                            || self.scope.params.iter().any(|(pn, a)| pn == n && matches!(a, GenericArg::Ty(_)))
                            || n == "Self";
                        if !is_ty {
                            let e = ast::Expr { kind: ast::ExprKind::Name(p.segments[0].ident.clone()), span: t.span };
                            match self.tcx.lower_const_expr(&self.scope, &e) {
                                Const::Val(v) => return Some(GenericArgHir::Const(v, None)),
                                Const::Error => {}
                                c => return Some(GenericArgHir::ConstExpr(c)),
                            }
                        }
                    }
                }
                Some(GenericArgHir::Ty(self.lower_ty(t)))
            }
            ast::GenericArg::Const(e) => match self.tcx.lower_const_expr(&self.scope, e) {
                Const::Val(v) => Some(GenericArgHir::Const(
                    v,
                    match &e.kind {
                        ast::ExprKind::Lit(ast::Lit::Bool(_)) => Some("bool"),
                        ast::ExprKind::Lit(ast::Lit::Char(_)) => Some("char"),
                        ast::ExprKind::Lit(ast::Lit::Int(..)) | ast::ExprKind::Unary(ast::UnOp::Neg, _) => Some("{integer}"),
                        _ => None,
                    },
                )),
                Const::Error => None,
                c => Some(GenericArgHir::ConstExpr(c)),
            },
            ast::GenericArg::Lifetime(_) => None,
            ast::GenericArg::Binding(n, _) => {
                self.tcx.emit(Diagnostic::error("E2063", "typeck-binding-not-allowed").arg("name", &n.name).span(n.span));
                None
            }
        }
    }

    fn lower_generic_args(&self, args: &[ast::GenericArg]) -> Vec<GenericArgHir> {
        args.iter().filter_map(|a| self.lower_generic_arg(a)).collect()
    }

    fn index_args_as_generics(&self, args: &[ast::IndexArg]) -> Option<Vec<GenericArgHir>> {
        let mut v = vec![];
        for a in args {
            match (&a.as_type, &a.as_expr) {
                (Some(g), _) => {
                    if let Some(x) = self.lower_generic_arg(g) {
                        v.push(x);
                    }
                }
                // 型として読めない式（`N * 2`）は値引数として読む。コンパイル時に決まらなければ添字の式のまま
                (None, Some(e)) => v.push(self.lower_generic_arg(&ast::GenericArg::Const(e.clone()))?),
                (None, None) => return None,
            }
        }
        Some(v)
    }

    // ---------------- path classification ----------------

    fn classify(&self, e: &ast::Expr) -> Option<Target> {
        match &e.kind {
            ast::ExprKind::Name(id) => {
                if self.find_local(&id.name).is_some() {
                    return None;
                }
                if let Some(GenericArg::Ty(t)) =
                    self.scope.params.iter().rev().find(|(n, _)| n == &id.name).map(|(_, a)| a.clone())
                {
                    return Some(Target::Type(t));
                }
                if let Some(r) = self.tcx.lookup_scope(self.scope.module, &id.name, Ns::Value) {
                    return Some(Target::Value(r, None));
                }
                match self.tcx.lookup_scope(self.scope.module, &id.name, Ns::Type)? {
                    Res::Prim(p) => Some(Target::Type(p.to_ty())),
                    Res::Def(d) => self.target_of_type_def(d, None, e.span),
                    Res::Err => None,
                }
            }
            ast::ExprKind::SelfType => self.scope.self_ty.clone().map(Target::Type),
            ast::ExprKind::IndexOrGeneric(base, args) => {
                let b = self.classify(base)?;
                // 定数・static の添字（TABLE[i]）は型引数として解釈しない
                if let Target::Value(Res::Def(d), None) = &b {
                    if matches!(self.tcx.def(*d).kind, DefKind::Const | DefKind::Static) {
                        return None;
                    }
                }
                let generics = self.index_args_as_generics(args)?;
                match b {
                    Target::Value(r, None) => Some(Target::Value(r, Some(generics))),
                    Target::TypeRelative(t, n, None) => Some(Target::TypeRelative(t, n, Some(generics))),
                    Target::Type(t) => {
                        // 型引数の適用：Vec[i32]
                        let TyKind::Adt(d, _) = t.kind() else { return None };
                        self.target_of_type_def(*d, Some(args), e.span)
                    }
                    _ => None,
                }
            }
            ast::ExprKind::Field(base, name) => match self.classify(base).map(|b| match b {
                // タプル構造体・単位構造体の名前は値（コンストラクタ）でもあるが、
                // `Meters.from_feet(…)` のような関連項目への参照では型として扱う
                Target::Value(Res::Def(d), None) if self.tcx.def(d).kind == DefKind::Struct => {
                    self.target_of_type_def(d, None, base.span).unwrap_or(b)
                }
                b => b,
            })? {
                Target::Module(m) => {
                    if let Some(r) = self.tcx.lookup_in_module(m, &name.name, Ns::Value, self.scope.module) {
                        return Some(Target::Value(r, None));
                    }
                    match self.tcx.lookup_in_module(m, &name.name, Ns::Type, self.scope.module) {
                        Some(Res::Def(d)) => self.target_of_type_def(d, None, e.span),
                        Some(Res::Prim(p)) => Some(Target::Type(p.to_ty())),
                        _ => {
                            self.err(
                                Diagnostic::error("E1011", "resolve-not-found-in-module")
                                    .arg("name", &name.name)
                                    .arg("module", self.tcx.mods[&m].path.join("."))
                                    .span(name.span),
                            );
                            Some(Target::Value(Res::Err, None))
                        }
                    }
                }
                Target::Type(t) => {
                    if let TyKind::Adt(d, _) = t.kind() {
                        if self.tcx.def(*d).kind == DefKind::Enum {
                            if let Some(v) = self.tcx.enum_ns[d].get(&name.name) {
                                return Some(Target::Value(Res::Def(*v), None));
                            }
                        }
                    }
                    Some(Target::TypeRelative(t, name.clone(), None))
                }
                Target::Trait(tr) => {
                    match self.tcx.traits[&tr].methods.iter().find(|(n, _)| *n == name.name) {
                        Some((_, m)) => Some(Target::Value(Res::Def(*m), None)),
                        None => {
                            self.err(
                                Diagnostic::error("E2016", "typeck-no-trait-method")
                                    .arg("name", &name.name)
                                    .arg("trait", self.tcx.def_name(tr))
                                    .span(name.span),
                            );
                            Some(Target::Value(Res::Err, None))
                        }
                    }
                }
                Target::Value(..) | Target::TypeRelative(..) => None,
            },
            _ => None,
        }
    }

    fn target_of_type_def(&self, d: DefId, args: Option<&Vec<ast::IndexArg>>, span: Span) -> Option<Target> {
        match self.tcx.def(d).kind {
            DefKind::Mod => Some(Target::Module(d)),
            DefKind::Trait => Some(Target::Trait(d)),
            DefKind::Struct | DefKind::Enum | DefKind::TypeAlias => {
                // 型として読み直す
                let segs = vec![ast::PathSegment {
                    ident: ast::Ident { name: self.tcx.def(d).name.clone(), span },
                    args: args.map(|a| a.iter().filter_map(|x| x.as_type.clone()).collect()),
                }];
                let _ = segs;
                let mut h = || hole();
                let g = self.tcx.generics_of(d).clone();
                let mut substs = vec![];
                let mut given = args.map(|a| a.iter().filter_map(|x| x.as_type.clone()).collect::<Vec<_>>()).unwrap_or_default().into_iter();
                for p in &g.params {
                    match &p.kind {
                        GenericParamKind::Lifetime => substs.push(GenericArg::Region(Region::Erased)),
                        GenericParamKind::Type => {
                            let t = match given.next() {
                                Some(ast::GenericArg::Type(t)) => {
                                    self.tcx.lower_ty(&self.scope, &t, &mut Elided::Erased, &mut Holes::Infer(&mut h))
                                }
                                _ => hole(),
                            };
                            substs.push(GenericArg::Ty(t));
                        }
                        GenericParamKind::Const(pty) => {
                            let c = match given.next() {
                                Some(ast::GenericArg::Const(e)) if self.tcx.const_lit_fits(pty, &e) => self.tcx.lower_const_expr(&self.scope, &e),
                                Some(ast::GenericArg::Const(_)) => Const::Error,
                                _ => Const::Infer(u32::MAX),
                            };
                            substs.push(GenericArg::Const(c));
                        }
                    }
                }
                if self.tcx.def(d).kind == DefKind::TypeAlias {
                    let DefAst::TypeAlias(a) = &self.tcx.def(d).ast else { return None };
                    let at = a.ty.as_ref()?;
                    let sc = self.tcx.scope_for(d);
                    let t = self.tcx.lower_ty(&sc, at, &mut Elided::Erased, &mut Holes::Forbid);
                    return Some(Target::Type(subst(&t, &substs)));
                }
                Some(Target::Type(Ty::new(TyKind::Adt(d, substs.into()))))
            }
            _ => None,
        }
    }

    fn path_from_ast(&self, p: &ast::Path) -> ast::Expr {
        let mut e: Option<ast::Expr> = None;
        for seg in &p.segments {
            let base = match e.take() {
                None => {
                    if seg.ident.name == "Self" {
                        ast::Expr { kind: ast::ExprKind::SelfType, span: seg.ident.span }
                    } else {
                        ast::Expr { kind: ast::ExprKind::Name(seg.ident.clone()), span: seg.ident.span }
                    }
                }
                Some(b) => {
                    let sp = b.span.to(seg.ident.span);
                    ast::Expr { kind: ast::ExprKind::Field(Box::new(b), seg.ident.clone()), span: sp }
                }
            };
            e = Some(match &seg.args {
                Some(args) => {
                    let sp = base.span;
                    let ia = args
                        .iter()
                        .map(|a| ast::IndexArg { as_type: Some(a.clone()), as_expr: None, span: sp })
                        .collect();
                    ast::Expr { kind: ast::ExprKind::IndexOrGeneric(Box::new(base), ia), span: sp }
                }
                None => base,
            });
        }
        e.unwrap()
    }

    fn resolve_ctor_path(&self, p: &ast::Path) -> (Res, Option<Ty>) {
        let e = self.path_from_ast(p);
        match self.classify(&e) {
            Some(Target::Value(r, _)) => (r, None),
            Some(Target::Type(t)) => match t.kind() {
                TyKind::Adt(d, _) => (Res::Def(*d), Some(t.clone())),
                _ => (Res::Err, None),
            },
            _ => {
                let name = p.segments.last().unwrap().ident.clone();
                let mut d = Diagnostic::error("E1012", "resolve-unknown-path")
                    .arg("name", &name.name)
                    .span(p.span)
                    .primary_label("resolve-unknown-path.label");
                if let Some(h) = self.tcx.suggest_name(self.scope.module, &name.name) {
                    d = d.arg("suggestion", &h).fix(name.span, &h, "resolve-did-you-mean");
                }
                self.err(d);
                (Res::Err, None)
            }
        }
    }

    // ---------------- patterns ----------------

    /// パターンに書いた定数の式（リテラル・符号・const・型の関連定数・整数の四則演算）を値に畳み込む（§6.2）。
    /// 値は呼んだ定数の型の接尾辞を付けたリテラルにする（型の検査はリテラルと同じ）
    fn fold_pat_const(&self, e: &ast::Expr, depth: u32) -> Option<(ast::Lit, bool)> {
        if depth > 32 {
            return None;
        }
        if let Some(l) = lit_of(e) {
            return Some(l);
        }
        match &e.kind {
            ast::ExprKind::Unary(ast::UnOp::Neg, x) => match self.fold_pat_const(x, depth + 1)? {
                (l @ (ast::Lit::Int(..) | ast::Lit::Float(..)), n) => Some((l, !n)),
                _ => None,
            },
            ast::ExprKind::Binary(op, a, b) => {
                let (ast::Lit::Int(av, asuf), an) = self.fold_pat_const(a, depth + 1)? else { return None };
                let (ast::Lit::Int(bv, bsuf), bn) = self.fold_pat_const(b, depth + 1)? else { return None };
                let to_i = |v: u128, n: bool| -> Option<i128> {
                    let x = i128::try_from(v).ok()?;
                    Some(if n { -x } else { x })
                };
                let (x, y) = (to_i(av, an)?, to_i(bv, bn)?);
                let r = match op {
                    ast::BinOp::Add => x.checked_add(y)?,
                    ast::BinOp::Sub => x.checked_sub(y)?,
                    ast::BinOp::Mul => x.checked_mul(y)?,
                    ast::BinOp::Div if y != 0 => x.checked_div(y)?,
                    ast::BinOp::Rem if y != 0 => x.checked_rem(y)?,
                    ast::BinOp::Shl if (0..128).contains(&y) => x.checked_shl(y as u32)?,
                    ast::BinOp::Shr if (0..128).contains(&y) => x >> y,
                    _ => return None,
                };
                Some((ast::Lit::Int(r.unsigned_abs(), asuf.or(bsuf)), r < 0))
            }
            ast::ExprKind::Name(_) | ast::ExprKind::Field(..) | ast::ExprKind::SelfType => {
                let cd = self.pat_const_def(e)?;
                let DefAst::Const(c) = &self.tcx.def(cd).ast else { return None };
                if !c.has_value || self.tcx.def(cd).kind != DefKind::Const {
                    return None;
                }
                let sub = Lowerer::new(self.tcx, cd);
                let (l, n) = sub.fold_pat_const(&c.value, depth + 1)?;
                let l = match (l, self.tcx.const_tys.get(&cd).map(|t| t.kind().clone())) {
                    (ast::Lit::Int(v, _), Some(TyKind::Int(i))) => ast::Lit::Int(v, Some(i.name().to_string())),
                    (l, _) => l,
                };
                Some((l, n))
            }
            _ => None,
        }
    }

    /// パターンに書いたパスが指す定数（const、型の固有の関連定数 `i32.MIN`）
    fn pat_const_def(&self, e: &ast::Expr) -> Option<DefId> {
        match self.classify(e)? {
            Target::Value(Res::Def(d), _) if self.tcx.def(d).kind == DefKind::Const => Some(d),
            Target::TypeRelative(ty, name, None) => {
                let st = simplify_ty(&ty)?;
                for imp in self.tcx.inherent_impls.get(&st).cloned().unwrap_or_default() {
                    if self.tcx.impls[&imp].self_ty != ty {
                        continue;
                    }
                    if let Some(cd) = self.tcx.impls[&imp].items.get(&name.name).copied() {
                        if self.tcx.def(cd).kind == DefKind::Const {
                            return Some(cd);
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    fn lower_pat(&mut self, p: &ast::Pat) -> PatId {
        let kind = match &p.kind {
            ast::PatKind::Wild => PatKind::Wild,
            ast::PatKind::Rest => {
                self.err(Diagnostic::error("E0015", "syntax-rest-pattern-here").span(p.span));
                PatKind::Error
            }
            ast::PatKind::Ident { name, mutable, by_ref } => {
                // 単位バリアント・単位構造体・定数なら参照パターン
                if !mutable && by_ref.is_none() {
                    if let Some(Res::Def(d)) = self.tcx.lookup_scope(self.scope.module, &name.name, Ns::Value) {
                        let k = self.tcx.def(d).kind;
                        let unit = match k {
                            DefKind::Variant => true,
                            DefKind::Struct => matches!(&self.tcx.def(d).ast, DefAst::Struct(s) if matches!(s.data, ast::VariantData::Unit)),
                            DefKind::Const => true,
                            _ => false,
                        };
                        if unit {
                            return self.add_pat(PatKind::Path(Res::Def(d)), p.span);
                        }
                    }
                }
                let local = self.new_local_ref(&name.name, *mutable, *by_ref, name.span);
                PatKind::Binding { local, sub: None }
            }
            ast::PatKind::Lit(e) => match self.fold_pat_const(e, 0) {
                Some(l) => PatKind::Lit(l.0, l.1),
                None => {
                    self.err(Diagnostic::error("E0016", "syntax-bad-pattern-literal").span(e.span));
                    PatKind::Error
                }
            },
            ast::PatKind::Range { lo, hi, inclusive } => match (lo.as_ref().map(|e| self.fold_pat_const(e, 0)), hi.as_ref().map(|e| self.fold_pat_const(e, 0))) {
                (Some(None), _) | (_, Some(None)) | (None, None) => {
                    self.err(Diagnostic::error("E0016", "syntax-bad-pattern-literal").span(p.span));
                    PatKind::Error
                }
                (a, b) => PatKind::Range { lo: a.flatten(), hi: b.flatten(), inclusive: *inclusive },
            },
            ast::PatKind::Tuple(elems) => {
                let mut rest = None;
                let mut v = vec![];
                for (i, e) in elems.iter().enumerate() {
                    if let ast::PatKind::Rest = e.kind {
                        rest = Some(i);
                    } else {
                        v.push(self.lower_pat(e));
                    }
                }
                PatKind::Tuple(v, rest)
            }
            ast::PatKind::Path(path) => {
                // 型の関連定数（`u8.MAX`・`Self.LIMIT`）：値に畳み込んでリテラルのパターンにする（§6.2）
                let e = self.path_from_ast(path);
                if let Some(Target::TypeRelative(..)) = self.classify(&e) {
                    match self.fold_pat_const(&e, 0) {
                        Some(l) => return self.add_pat(PatKind::Lit(l.0, l.1), p.span),
                        None if self.pat_const_def(&e).is_some() => {
                            self.err(Diagnostic::error("E0016", "syntax-bad-pattern-literal").span(p.span));
                            return self.add_pat(PatKind::Error, p.span);
                        }
                        None => {}
                    }
                }
                let (res, _) = self.resolve_ctor_path(path);
                PatKind::Path(res)
            }
            ast::PatKind::TupleStruct { path, elems, rest } => {
                let (res, _) = self.resolve_ctor_path(path);
                let mut v = vec![];
                let mut rest_at = if *rest { Some(elems.len()) } else { None };
                for (i, e) in elems.iter().enumerate() {
                    if let ast::PatKind::Rest = e.kind {
                        rest_at = Some(i);
                    } else {
                        v.push(self.lower_pat(e));
                    }
                }
                PatKind::TupleStruct { res, elems: v, rest: rest_at }
            }
            ast::PatKind::Struct { path, fields, rest } => {
                let (res, _) = self.resolve_ctor_path(path);
                let fs = fields.iter().map(|(n, fp)| (n.clone(), self.lower_pat(fp))).collect();
                PatKind::Struct { res, fields: fs, rest: *rest }
            }
            ast::PatKind::Ref { mutable, inner } => {
                let i = self.lower_pat(inner);
                PatKind::Ref(*mutable, i)
            }
            ast::PatKind::Bind { name, mutable, by_ref, sub } => {
                if let ast::PatKind::Rest = sub.kind {
                    // `name @ ..` は配列・スライスのパターンの要素としてだけ書ける
                    self.err(Diagnostic::error("E0015", "syntax-rest-pattern-here").span(p.span));
                    return self.add_pat(PatKind::Error, p.span);
                }
                let local = self.new_local_ref(&name.name, *mutable, *by_ref, name.span);
                let s = self.lower_pat(sub);
                PatKind::Binding { local, sub: Some(s) }
            }
            ast::PatKind::Slice(elems) => {
                let mut prefix = vec![];
                let mut suffix = vec![];
                let mut rest: Option<Option<PatId>> = None;
                for e in elems {
                    let rest_here = match &e.kind {
                        ast::PatKind::Rest => Some(None),
                        ast::PatKind::Bind { name, mutable, by_ref, sub } if matches!(sub.kind, ast::PatKind::Rest) => {
                            let local = self.new_local_ref(&name.name, *mutable, *by_ref, name.span);
                            Some(Some(self.add_pat(PatKind::Binding { local, sub: None }, e.span)))
                        }
                        _ => None,
                    };
                    match rest_here {
                        Some(r) => {
                            if rest.is_some() {
                                self.err(Diagnostic::error("E0015", "syntax-rest-pattern-here").span(e.span));
                            } else {
                                rest = Some(r);
                            }
                        }
                        None => {
                            let id = self.lower_pat(e);
                            if rest.is_some() {
                                suffix.push(id);
                            } else {
                                prefix.push(id);
                            }
                        }
                    }
                }
                PatKind::Slice { prefix, rest, suffix }
            }
            ast::PatKind::Or(alts) => {
                // 各選択肢は同じ名前を束縛する：最初の選択肢の束縛を後続でも共有する
                let mark = self.scopes.last().unwrap().len();
                let first = self.lower_pat(&alts[0]);
                let bound: Vec<(String, LocalId)> = self.scopes.last().unwrap()[mark..].to_vec();
                let mut v = vec![first];
                for a in &alts[1..] {
                    let before = self.scopes.last().unwrap().len();
                    let id = self.lower_pat(a);
                    let after: Vec<(String, LocalId)> = self.scopes.last_mut().unwrap().drain(before..).collect();
                    // 名前を最初の選択肢の局所変数へ付け替える
                    for (n, l) in &after {
                        match bound.iter().find(|(bn, _)| bn == n) {
                            Some((_, target)) => self.rebind(id, *l, *target),
                            None => self.err(
                                Diagnostic::error("E2040", "typeck-or-pattern-binding")
                                    .arg("name", n)
                                    .span(self.body.locals[*l as usize].span),
                            ),
                        }
                    }
                    if after.len() != bound.len() {
                        for (n, _) in &bound {
                            if !after.iter().any(|(an, _)| an == n) {
                                self.err(Diagnostic::error("E2040", "typeck-or-pattern-binding").arg("name", n).span(a.span));
                            }
                        }
                    }
                    v.push(id);
                }
                PatKind::Or(v)
            }
        };
        self.add_pat(kind, p.span)
    }

    fn rebind(&mut self, p: PatId, from: LocalId, to: LocalId) {
        let kind = self.body.pats[p as usize].kind.clone();
        match kind {
            PatKind::Binding { local, sub } => {
                if local == from {
                    self.body.pats[p as usize].kind = PatKind::Binding { local: to, sub };
                }
                if let Some(s) = sub {
                    self.rebind(s, from, to)
                }
            }
            PatKind::Tuple(v, _) | PatKind::Or(v) => v.iter().for_each(|x| self.rebind(*x, from, to)),
            PatKind::TupleStruct { elems, .. } => elems.iter().for_each(|x| self.rebind(*x, from, to)),
            PatKind::Struct { fields, .. } => fields.iter().for_each(|(_, x)| self.rebind(*x, from, to)),
            PatKind::Ref(_, x) => self.rebind(x, from, to),
            PatKind::Slice { prefix, rest, suffix } => {
                prefix.iter().chain(suffix.iter()).for_each(|x| self.rebind(*x, from, to));
                if let Some(Some(r)) = rest {
                    self.rebind(r, from, to);
                }
            }
            _ => {}
        }
    }

    // ---------------- blocks & statements ----------------

    fn lower_block(&mut self, b: &ast::Block, unsafe_: bool) -> ExprId {
        // 項目を含むブロックでは、その項目を置いたモジュールで名前を探す（§3.1）
        let saved_module = self.scope.module;
        if let Some(bm) = self.tcx.block_mods.get(&b.span) {
            self.scope.module = *bm;
        }
        self.scopes.push(vec![]);
        let mut stmts = vec![];
        for s in &b.stmts {
            match s {
                ast::Stmt::Let { pat, ty, init: Some(init), els: Some(els), span } => {
                    // let p = e else { b } は
                    //   let (x, y) = match e { p => (x, y), _ => b }
                    // とする。p の中の束縛は腕の中だけの変数で、外側に同名の変数を作り直す
                    let mut init = self.lower_expr(init);
                    if let Some(t) = ty {
                        let t = self.lower_ty(t);
                        let tmp = self.new_local("{let-else}", false, Span::DUMMY);
                        let tp = self.add_pat(PatKind::Binding { local: tmp, sub: None }, init_span(&self.body, init));
                        stmts.push(Stmt::Let { pat: tp, ty: Some(t), init: Some(init), span: *span });
                        init = self.add(ExprKind::Local(tmp), Span::DUMMY);
                    }
                    self.scopes.push(vec![]);
                    let p = self.lower_pat(pat);
                    self.scopes.pop();
                    let mut inner = vec![];
                    self.pat_bindings(p, &mut inner);
                    let e = self.lower_block(els, false);
                    self.body.let_else.push(e);
                    let mut outer_pats = vec![];
                    let mut vals = vec![];
                    for li in &inner {
                        let ld = self.body.locals[*li as usize].clone();
                        // 腕の中の変数は利用者に見せない（未使用・不要な mut の警告の対象外）
                        self.body.locals[*li as usize].span = Span::DUMMY;
                        vals.push(self.add(ExprKind::Local(*li), ld.span));
                        let lo = self.new_local(&ld.name, ld.mutable, ld.span);
                        outer_pats.push(self.add_pat(PatKind::Binding { local: lo, sub: None }, ld.span));
                    }
                    let pspan = pat.span;
                    let (val, opat) = if vals.len() == 1 {
                        (vals[0], outer_pats[0])
                    } else {
                        (self.add(ExprKind::Tuple(vals), pspan), self.add_pat(PatKind::Tuple(outer_pats, None), pspan))
                    };
                    let arm = Arm { pat: p, guard: None, body: val, span: pspan };
                    let w = self.wild_arm(pspan, e, *span);
                    let m = self.add(ExprKind::Match(init, vec![arm, w]), *span);
                    stmts.push(Stmt::Let { pat: opat, ty: None, init: Some(m), span: *span });
                }
                ast::Stmt::Let { pat, ty, init, span, .. } => {
                    // 初期化式は束縛より前のスコープで解決する
                    let init = init.as_ref().map(|e| self.lower_expr(e));
                    let ty = ty.as_ref().map(|t| self.lower_ty(t));
                    let pat = self.lower_pat(pat);
                    stmts.push(Stmt::Let { pat, ty, init, span: *span });
                }
                ast::Stmt::Expr { expr, semi } => {
                    let e = self.lower_expr(expr);
                    stmts.push(Stmt::Expr { expr: e, semi: *semi });
                }
                ast::Stmt::Assign { lhs, op, rhs, span } => {
                    let e = self.lower_assign(lhs, op, rhs, *span);
                    stmts.push(Stmt::Expr { expr: e, semi: true });
                }
                // 項目は名前解決でブロックのモジュールに置いた（§3.1）
                ast::Stmt::Item(_) => {}
            }
        }
        let tail = b.tail.as_ref().map(|e| self.lower_expr(e));
        self.scopes.pop();
        self.scope.module = saved_module;
        if unsafe_ {
            self.tcx.unsafe_sites.borrow_mut().push((self.body.owner, b.span));
        }
        self.add(ExprKind::Block { stmts, tail, unsafe_ }, b.span)
    }

    // ---------------- expressions ----------------

    /// 書式文字列の中で名前で参照した変数（`{x}`・`{:w$}`）を、位置引数として後ろに追加する（§13.3）
    fn capture_fmt_names(&mut self, b: Builtin, args: &mut Vec<ExprId>, named: &[String]) {
        let pos = match b {
            Builtin::Assert | Builtin::Write | Builtin::Writeln => 1,
            Builtin::AssertEq | Builtin::AssertNe => 2,
            Builtin::SizeOf | Builtin::TypeName | Builtin::Asm => return,
            _ => 0,
        };
        let Some(&fe) = args.get(pos) else { return };
        let (lit, lspan) = match &self.body.exprs[fe as usize].kind {
            ExprKind::Lit(ast::Lit::Str(s)) => (s.clone(), self.body.exprs[fe as usize].span),
            _ => return,
        };
        let Some((new_fmt, names)) = crate::fmtspec::rewrite_named(&lit, args.len() - pos - 1, named) else { return };
        self.body.exprs[fe as usize].kind = ExprKind::Lit(ast::Lit::Str(new_fmt));
        for n in names {
            let ne = ast::Expr { kind: ast::ExprKind::Name(ast::Ident { name: n, span: lspan }), span: lspan };
            let id = self.lower_expr(&ne);
            args.push(id);
        }
    }

    /// 関数・メソッドの引数。名前付きの引数（`x = 式`）は書式文字列の組込み関数でしか使えない
    fn lower_arg(&mut self, a: &ast::Expr) -> ExprId {
        match named_arg(a) {
            Some((_, rhs)) => {
                self.err(Diagnostic::error("E2077", "typeck-named-arg").span(a.span));
                self.lower_expr(rhs)
            }
            None => self.lower_expr(a),
        }
    }

    pub fn lower_expr(&mut self, e: &ast::Expr) -> ExprId {
        use ast::ExprKind as A;
        let span = e.span;
        let kind = match &e.kind {
            A::Lit(l) => ExprKind::Lit(l.clone()),
            // `_` は代入の左辺（分割代入）にだけ書ける（§6.8）
            A::Name(id) if id.name == "_" => {
                self.err(Diagnostic::error("E0010", "syntax-expected").arg("expected", "expression").arg("found", "`_`").span(span));
                ExprKind::Error
            }
            A::Name(id) => {
                let const_param = match self.scope.params.iter().rev().find(|(n, _)| n == &id.name) {
                    Some((_, GenericArg::Const(Const::Param(i, _)))) => Some(*i),
                    _ => None,
                };
                if let Some(l) = self.find_local(&id.name) {
                    ExprKind::Local(l)
                } else if let Some(i) = const_param {
                    let ty = self
                        .scope
                        .owner
                        .and_then(|o| {
                            self.tcx.all_generic_params(o).iter().find(|p| p.index == i).and_then(|p| match &p.kind {
                                GenericParamKind::Const(t) => Some(t.clone()),
                                _ => None,
                            })
                        })
                        .unwrap_or_else(Ty::error);
                    ExprKind::ConstParam(i, ty)
                } else {
                    match self.classify(e) {
                        Some(t) => self.target_to_expr(t, span),
                        None => {
                            let mut d = Diagnostic::error("E1013", "resolve-unknown-name")
                                .arg("name", &id.name)
                                .span(id.span)
                                .primary_label("resolve-unknown-name.label");
                            let mut cands: Vec<String> = self.scopes.iter().flatten().map(|(n, _)| n.clone()).collect();
                            if let Some(h) = self.tcx.suggest_name(self.scope.module, &id.name) {
                                cands.push(h);
                            }
                            if let Some(h) = crate::resolve::best_match(&id.name, cands.iter().map(|s| s.as_str())) {
                                d = d.arg("suggestion", &h).fix(id.span, &h, "resolve-did-you-mean");
                            }
                            self.err(d);
                            ExprKind::Error
                        }
                    }
                }
            }
            A::SelfValue => match self.find_local("self") {
                Some(l) => ExprKind::Local(l),
                None => {
                    self.err(Diagnostic::error("E1014", "resolve-self-value").span(span));
                    ExprKind::Error
                }
            },
            A::SelfType => match self.classify(e) {
                Some(t) => self.target_to_expr(t, span),
                None => {
                    self.err(Diagnostic::error("E1006", "resolve-self-outside-impl").span(span));
                    ExprKind::Error
                }
            },
            A::Field(base, name) => {
                if let Some(t) = self.classify(e) {
                    self.target_to_expr(t, span)
                } else {
                    let b = self.lower_expr(base);
                    ExprKind::Field(b, name.clone())
                }
            }
            A::TupleField(base, idx, _) => {
                let b = self.lower_expr(base);
                ExprKind::TupleField(b, *idx)
            }
            A::IndexOrGeneric(base, args) => {
                if let Some(t) = self.classify(e) {
                    self.target_to_expr(t, span)
                } else {
                    let b = self.lower_expr(base);
                    if args.len() != 1 || args[0].as_expr.is_none() {
                        self.err(Diagnostic::error("E2017", "typeck-bad-index").span(span));
                        ExprKind::Error
                    } else {
                        let i = self.lower_expr(args[0].as_expr.as_ref().unwrap());
                        ExprKind::Index(b, i)
                    }
                }
            }
            A::Call(callee, args) => {
                if let A::Name(id) = &callee.kind {
                    if self.find_local(&id.name).is_none()
                        && self.tcx.lookup_scope(self.scope.module, &id.name, Ns::Value).is_none()
                    {
                        if id.name == "dbg" && !args.iter().any(|a| named_arg(a).is_some()) {
                            return self.lower_dbg(args, span);
                        }
                        // debug_assert 系（§13.3a）は `if <検査する> { assert…(…) }` にする。検査しないビルドでも
                        // 引数の型は検査するが、評価はしない
                        let (bname, debug) = match id.name.as_str() {
                            "debug_assert" => ("assert", true),
                            "debug_assert_eq" => ("assert_eq", true),
                            "debug_assert_ne" => ("assert_ne", true),
                            n => (n, false),
                        };
                        if let Some(b) = Builtin::from_name(bname) {
                            // 名前付きの引数（`x = 式`）は位置引数の後ろに並べる（§13.3）
                            let takes_fmt = !matches!(b, Builtin::SizeOf | Builtin::TypeName | Builtin::Asm);
                            let mut pos_args = vec![];
                            let mut named: Vec<String> = vec![];
                            let mut named_exprs = vec![];
                            for a in args {
                                match named_arg(a) {
                                    Some((n, rhs)) if takes_fmt => {
                                        if named.contains(&n.name) {
                                            self.err(Diagnostic::error("E2061", "typeck-fmt-invalid").arg("detail", format!("duplicate argument named `{}`", n.name)).span(a.span));
                                        } else {
                                            named.push(n.name.clone());
                                            named_exprs.push(rhs);
                                        }
                                    }
                                    Some((_, rhs)) => {
                                        self.err(Diagnostic::error("E2077", "typeck-named-arg").span(a.span));
                                        pos_args.push(rhs);
                                    }
                                    None => {
                                        if !named.is_empty() {
                                            self.err(Diagnostic::error("E2061", "typeck-fmt-invalid").arg("detail", "positional arguments must come before named arguments").span(a.span));
                                        }
                                        pos_args.push(a);
                                    }
                                }
                            }
                            let mut args: Vec<ExprId> = pos_args.iter().chain(named_exprs.iter()).map(|a| self.lower_expr(a)).collect();
                            self.capture_fmt_names(b, &mut args, &named);
                            let call = self.add(ExprKind::Builtin { kind: b, args }, span);
                            if debug {
                                let on = self.add(ExprKind::Lit(ast::Lit::Bool(self.tcx.opts.debug_assertions)), span);
                                return self.add(ExprKind::If(on, call, None), span);
                            }
                            return call;
                        }
                    }
                }
                let c = self.lower_expr(callee);
                let args = args.iter().map(|a| self.lower_arg(a)).collect();
                ExprKind::Call(c, args)
            }
            A::MethodCall { recv, name, generics, args } => {
                // 型・モジュール・トレイトに対する呼出し（Vec[i32].new()、Iterator.next(x)）
                let field = ast::Expr { kind: A::Field(recv.clone(), name.clone()), span: recv.span.to(name.span) };
                if let Some(t) = self.classify(&field) {
                    let callee_kind = match (t, generics) {
                        (Target::Value(r, None), Some(g)) => ExprKind::Path { res: r, generic_args: Some(self.lower_generic_args(g)) },
                        (Target::TypeRelative(ty, n, None), Some(g)) => {
                            ExprKind::TypeRelative { ty, name: n, generic_args: Some(self.lower_generic_args(g)) }
                        }
                        (t, _) => self.target_to_expr(t, field.span),
                    };
                    let unit_recv = match &callee_kind {
                        ExprKind::TypeRelative { ty, .. } => self.unit_struct_of(ty),
                        _ => None,
                    };
                    let c = self.add(callee_kind, field.span);
                    if let Some(d) = unit_recv {
                        // `A.m(…)`：A が単位構造体なら、値 `A` を受け手にする場合に備えて式を作っておく（§5.7）
                        let r = self.add(ExprKind::Path { res: Res::Def(d), generic_args: None }, recv.span);
                        self.body.unit_recvs.insert(c, r);
                    }
                    let args = args.iter().map(|a| self.lower_arg(a)).collect();
                    ExprKind::Call(c, args)
                } else {
                    let r = self.lower_expr(recv);
                    let g = generics.as_ref().map(|g| self.lower_generic_args(g));
                    let args = args.iter().map(|a| self.lower_arg(a)).collect();
                    ExprKind::MethodCall { recv: r, name: name.clone(), generic_args: g, args }
                }
            }
            A::Unary(op, x) => {
                let x = self.lower_expr(x);
                ExprKind::Unary(*op, x)
            }
            A::Ref { mutable, inner } => {
                let x = self.lower_expr(inner);
                ExprKind::AddrOf(*mutable, x)
            }
            A::Binary(op, a, b) => {
                let a = self.lower_expr(a);
                let b = self.lower_expr(b);
                ExprKind::Binary(*op, a, b)
            }
            A::Cast(x, t) => {
                let x = self.lower_expr(x);
                ExprKind::Cast(x, self.lower_ty(t))
            }
            A::If { cond, then, els } if is_let_chain(cond) => {
                // let チェーン：条件の let の束縛は、後ろの項と then の中で使える
                self.scopes.push(vec![]);
                let c = self.lower_let_chain(cond);
                let t = self.lower_block(then, false);
                self.scopes.pop();
                let e = els.as_ref().map(|x| self.lower_expr(x));
                ExprKind::If(c, t, e)
            }
            A::Let { .. } => {
                self.err(Diagnostic::error("E0017", "syntax-let-not-in-cond").span(span));
                ExprKind::Error
            }
            A::If { cond, then, els } => {
                let c = self.lower_expr(cond);
                let t = self.lower_block(then, false);
                let e = els.as_ref().map(|x| self.lower_expr(x));
                ExprKind::If(c, t, e)
            }
            A::IfLet { pat, scrut, then, els } => {
                // if let p = e { a } else { b }  →  match e { p => a, _ => b }
                let s = self.lower_expr(scrut);
                self.scopes.push(vec![]);
                let p = self.lower_pat(pat);
                let t = self.lower_block(then, false);
                self.scopes.pop();
                let e = match els {
                    Some(x) => self.lower_expr(x),
                    None => self.add(ExprKind::Block { stmts: vec![], tail: None, unsafe_: false }, then.span.shrink_to_hi()),
                };
                let arm = Arm { pat: p, guard: None, body: t, span: pat.span.to(then.span) };
                let w = self.wild_arm(pat.span, e, span);
                let m = self.add(ExprKind::Match(s, vec![arm, w]), span);
                if els.is_none() {
                    self.body.if_let_no_else.push(m);
                }
                return m;
            }
            A::WhileLet { pat, scrut, body } => {
                // loop { match e { p => body, _ => break } }
                self.push_loop();
                let s = self.lower_expr(scrut);
                self.scopes.push(vec![]);
                let p = self.lower_pat(pat);
                let b = self.lower_block(body, false);
                self.scopes.pop();
                self.loops.pop();
                let brk = self.add(ExprKind::Break(None, 0), scrut.span);
                let arm = Arm { pat: p, guard: None, body: b, span: pat.span.to(body.span) };
                let w = self.wild_arm(pat.span, brk, span);
                let m = self.add(ExprKind::Match(s, vec![arm, w]), span);
                let blk = self.add(ExprKind::Block { stmts: vec![Stmt::Expr { expr: m, semi: true }], tail: None, unsafe_: false }, span);
                ExprKind::Loop(blk, LoopSource::While)
            }
            // ラベル付きブロック（§5.6.1）：loop { break 'a { … } } と同じ意味
            A::Labeled(label, inner) if matches!(inner.kind, A::Block(_)) => {
                let A::Block(b) = &inner.kind else { unreachable!() };
                self.loops.push((Some(label.name.clone()), true));
                let blk = self.lower_block(b, false);
                self.loops.pop();
                let brk = self.add(ExprKind::Break(Some(blk), 0), inner.span);
                let body = self.add(ExprKind::Block { stmts: vec![], tail: Some(brk), unsafe_: false }, inner.span);
                ExprKind::Loop(body, LoopSource::Block)
            }
            A::Labeled(label, inner) => {
                // 同じ名前のラベルの入れ子は内側が優先される（警告はしない）
                self.pending_label = Some(label.name.clone());
                let x = self.lower_expr(inner);
                self.pending_label = None;
                return x;
            }
            A::Matches { scrut, pat, guard, call } => {
                // `matches` という名前の関数・変数があれば、普通の呼出しとして読む
                if let Some(args) = call {
                    if self.find_local("matches").is_some() || self.tcx.lookup_scope(self.scope.module, "matches", Ns::Value).is_some() {
                        let callee = ast::Expr { kind: A::Name(ast::Ident { name: "matches".into(), span: e.span }), span: e.span };
                        let c = ast::Expr { kind: A::Call(Box::new(callee), args.clone()), span: e.span };
                        return self.lower_expr(&c);
                    }
                }
                // match 式 { パターン if ガード => true, _ => false } に下ろす
                let s = self.lower_expr(scrut);
                self.scopes.push(vec![]);
                let p = self.lower_pat(pat);
                let g = guard.as_ref().map(|g| if is_let_chain(g) { self.lower_let_chain(g) } else { self.lower_expr(g) });
                let t = self.add(ExprKind::Lit(ast::Lit::Bool(true)), e.span);
                self.scopes.pop();
                let f = self.add(ExprKind::Lit(ast::Lit::Bool(false)), e.span);
                let w = self.add_pat(PatKind::Wild, pat.span);
                self.body.matches_wild.push(w);
                let arms = vec![Arm { pat: p, guard: g, body: t, span: e.span }, Arm { pat: w, guard: None, body: f, span: e.span }];
                ExprKind::Match(s, arms)
            }
            A::Match { scrut, arms } => {
                let s = self.lower_expr(scrut);
                let mut hir_arms = vec![];
                for a in arms {
                    self.scopes.push(vec![]);
                    let pat = self.lower_pat(&a.pat);
                    // let チェーンのガードの束縛は、後ろの項と腕の本体から見える
                    let guard = a.guard.as_ref().map(|g| if is_let_chain(g) { self.lower_let_chain(g) } else { self.lower_expr(g) });
                    let body = self.lower_expr(&a.body);
                    self.scopes.pop();
                    hir_arms.push(Arm { pat, guard, body, span: a.span });
                }
                ExprKind::Match(s, hir_arms)
            }
            A::Loop(b) => {
                self.push_loop();
                let body = self.lower_block(b, false);
                self.loops.pop();
                ExprKind::Loop(body, LoopSource::Loop)
            }
            A::While { cond, body } => {
                // loop { if cond { body } else { break } }
                self.push_loop();
                let chain = is_let_chain(cond);
                if chain {
                    self.scopes.push(vec![]);
                }
                let c = if chain { self.lower_let_chain(cond) } else { self.lower_expr(cond) };
                let b = self.lower_block(body, false);
                if chain {
                    self.scopes.pop();
                }
                self.loops.pop();
                let brk = self.add(ExprKind::Break(None, 0), cond.span);
                let els = self.add(ExprKind::Block { stmts: vec![], tail: Some(brk), unsafe_: false }, cond.span);
                let iff = self.add(ExprKind::If(c, b, Some(els)), span);
                let blk = self.add(ExprKind::Block { stmts: vec![Stmt::Expr { expr: iff, semi: true }], tail: None, unsafe_: false }, span);
                ExprKind::Loop(blk, LoopSource::While)
            }
            A::For { pat, iter, body } => {
                let label = self.pending_label.take();
                let it = self.lower_expr(iter);
                self.scopes.push(vec![]);
                let p = self.lower_pat(pat);
                self.pending_label = label;
                self.push_loop();
                let b = self.lower_block(body, false);
                self.loops.pop();
                self.scopes.pop();
                ExprKind::For { pat: p, iter: it, body: b }
            }
            A::Block(b) => return self.lower_block(b, false),
            A::Unsafe(b) => return self.lower_block(b, true),
            A::Comptime(b) => {
                let first = self.body.locals.len() as LocalId;
                let x = self.lower_block(b, false);
                ExprKind::Comptime(x, first)
            }
            A::Break(label, v) => {
                let t = self.loop_target(label, span, false);
                ExprKind::Break(v.as_ref().map(|x| self.lower_expr(x)), t)
            }
            A::Continue(label) => ExprKind::Continue(self.loop_target(label, span, true)),
            A::Return(v) => ExprKind::Return(v.as_ref().map(|x| self.lower_expr(x))),
            A::StructLit { path, fields, base } => {
                let (res, ty) = match self.classify(path) {
                    Some(Target::Type(t)) => match t.kind() {
                        TyKind::Adt(d, _) => (Res::Def(*d), Some(t.clone())),
                        _ => (Res::Err, None),
                    },
                    Some(Target::Value(r @ Res::Def(d), _)) if self.tcx.def(d).kind == DefKind::Variant => (r, None),
                    _ => {
                        self.err(Diagnostic::error("E1015", "resolve-not-a-struct").span(path.span));
                        (Res::Err, None)
                    }
                };
                // 式を伴わない `..`（`S { x, .. }`）は分割代入の左辺でだけ書ける（§6.8）
                if let Some(b) = base.as_ref().filter(|b| is_bare_rest(b)) {
                    self.err(Diagnostic::error("E0010", "syntax-expected").arg("expected", "expression").arg("found", "`}`").span(b.span));
                }
                let fs = fields.iter().map(|(n, v)| (n.clone(), self.lower_expr(v))).collect();
                let b = base.as_ref().map(|x| if is_bare_rest(x) { self.add(ExprKind::Error, x.span) } else { self.lower_expr(x) });
                ExprKind::StructLit { res, ty, fields: fs, base: b }
            }
            A::Tuple(v) => ExprKind::Tuple(v.iter().map(|x| self.lower_expr(x)).collect()),
            A::Array(v) => ExprKind::Array(v.iter().map(|x| self.lower_expr(x)).collect()),
            A::ArrayRepeat(x, n) => {
                let v = self.lower_expr(x);
                let c = self.tcx.lower_const_expr(&self.scope, n);
                ExprKind::Repeat(v, c)
            }
            A::Try(x) => {
                let v = self.lower_expr(x);
                ExprKind::Try(v)
            }
            A::Range { lo, hi, inclusive } => {
                let name = match (lo.is_some(), hi.is_some(), inclusive) {
                    (true, true, false) => "Range",
                    (true, true, true) => "RangeInclusive",
                    (true, false, _) => "RangeFrom",
                    (false, true, false) => "RangeTo",
                    (false, true, true) => "RangeToInclusive",
                    (false, false, _) => "RangeFull",
                };
                let Some(d) = self.tcx.lang(name) else {
                    self.err(Diagnostic::error("E9001", "internal-missing-lang").arg("name", name).span(span));
                    return self.add(ExprKind::Error, span);
                };
                let mut fs = vec![];
                if let Some(l) = lo {
                    let x = self.lower_expr(l);
                    fs.push((ast::Ident { name: "start".into(), span: l.span }, x));
                }
                if let Some(h) = hi {
                    let x = self.lower_expr(h);
                    fs.push((ast::Ident { name: "end".into(), span: h.span }, x));
                }
                ExprKind::StructLit { res: Res::Def(d), ty: None, fields: fs, base: None }
            }
            A::Closure { params, ret, body, is_move } => {
                let first_local = self.body.locals.len() as LocalId;
                self.scopes.push(vec![]);
                let ps = params.iter().map(|p| (self.lower_pat(&p.pat), p.ty.as_ref().map(|t| self.lower_ty(t)))).collect();
                let r = ret.as_ref().map(|t| self.lower_ty(t));
                // クロージャの中から外側のループは指せない
                let saved = std::mem::take(&mut self.loops);
                self.in_closure += 1;
                let b = self.lower_expr(body);
                self.in_closure -= 1;
                self.loops = saved;
                self.scopes.pop();
                let id = self.add(ExprKind::Closure { params: ps, ret: r, body: b, first_local, is_move: *is_move }, span);
                self.body.closures.push(id);
                return id;
            }
            A::Await(_) => {
                self.err(Diagnostic::error("E2019", "typeck-await-outside-async").span(span));
                ExprKind::Error
            }
            A::Assign { lhs, op, rhs } => return self.lower_assign(lhs, op, rhs, span),
            A::TypeExpr(_) | A::Error => ExprKind::Error,
        };
        self.add(kind, span)
    }

    /// 代入。左辺がタプル・配列・構造体・タプル構造体の式か `_` なら分割代入（§6.8）で、
    ///   `(a, b.f) = e`  →  `{ let ({assign}0, {assign}1) = e; a = {assign}0; b.f = {assign}1 }`
    /// と書き換える。右辺を先に評価し、その後で左から順に各場所へ代入する
    fn lower_assign(&mut self, lhs: &ast::Expr, op: &Option<ast::BinOp>, rhs: &ast::Expr, span: Span) -> ExprId {
        if op.is_none() && self.is_destructure_target(lhs) {
            let r = self.lower_expr(rhs);
            self.scopes.push(vec![]);
            let mut leaves = vec![];
            let pat = self.assign_target_pat(lhs, &mut leaves);
            let mut stmts = vec![Stmt::Let { pat, ty: None, init: Some(r), span }];
            for (tmp, place) in leaves {
                let l = self.lower_expr(place);
                let v = self.add(ExprKind::Local(tmp), place.span);
                let a = self.add(ExprKind::Assign(l, v), place.span);
                stmts.push(Stmt::Expr { expr: a, semi: true });
            }
            self.scopes.pop();
            return self.add(ExprKind::Block { stmts, tail: None, unsafe_: false }, span);
        }
        let r = self.lower_expr(rhs);
        let l = self.lower_expr(lhs);
        let k = match op {
            None => ExprKind::Assign(l, r),
            Some(o) => ExprKind::AssignOp(*o, l, r),
        };
        self.add(k, span)
    }

    /// 分割代入の左辺の形か（タプル・配列・構造体の式、構造体・バリアントのコンストラクタの呼出し、`_`）
    fn is_destructure_target(&self, e: &ast::Expr) -> bool {
        match &e.kind {
            ast::ExprKind::Tuple(_) | ast::ExprKind::Array(_) => true,
            ast::ExprKind::Name(id) => id.name == "_",
            ast::ExprKind::StructLit { base, .. } => base.as_ref().map_or(true, |b| is_bare_rest(b)),
            ast::ExprKind::Call(callee, _) => self.ctor_res(callee).is_some(),
            ast::ExprKind::MethodCall { recv, name, generics: None, .. } => self.variant_ctor_res(recv, name).is_some(),
            _ => false,
        }
    }

    /// コンストラクタとして呼べる構造体・バリアント
    fn ctor_res(&self, callee: &ast::Expr) -> Option<Res> {
        match self.classify(callee)? {
            Target::Value(r @ Res::Def(d), _) if matches!(self.tcx.def(d).kind, DefKind::Variant | DefKind::Struct) => Some(r),
            Target::Type(t) => match t.kind() {
                TyKind::Adt(d, _) => Some(Res::Def(*d)),
                _ => None,
            },
            _ => None,
        }
    }

    /// `E.V(…)`（構文上はメソッド呼出し）の E.V がバリアントなら、そのバリアント
    fn variant_ctor_res(&self, recv: &ast::Expr, name: &ast::Ident) -> Option<Res> {
        let callee = ast::Expr { kind: ast::ExprKind::Field(Box::new(recv.clone()), name.clone()), span: recv.span.to(name.span) };
        match self.classify(&callee)? {
            Target::Value(r @ Res::Def(d), _) if self.tcx.def(d).kind == DefKind::Variant => Some(r),
            _ => None,
        }
    }

    /// 分割代入の左辺を、代入先ごとに隠れた変数を束縛するパターンにする。代入先は leaves に集める
    fn assign_target_pat<'e>(&mut self, e: &'e ast::Expr, leaves: &mut Vec<(LocalId, &'e ast::Expr)>) -> PatId {
        let elems = |this: &mut Self, xs: &'e [ast::Expr], leaves: &mut Vec<(LocalId, &'e ast::Expr)>| {
            let mut rest = None;
            let mut v = vec![];
            for (i, x) in xs.iter().enumerate() {
                if is_bare_rest(x) {
                    if rest.is_some() {
                        this.err(Diagnostic::error("E0015", "syntax-rest-pattern-here").span(x.span));
                    }
                    rest = Some(i);
                } else {
                    v.push(this.assign_target_pat(x, leaves));
                }
            }
            (v, rest)
        };
        let kind = match &e.kind {
            ast::ExprKind::Name(id) if id.name == "_" => PatKind::Wild,
            ast::ExprKind::Tuple(xs) => {
                let (v, rest) = elems(self, xs, leaves);
                PatKind::Tuple(v, rest)
            }
            ast::ExprKind::Array(xs) => {
                let (v, rest) = elems(self, xs, leaves);
                match rest {
                    Some(i) => {
                        let suffix = v[i..].to_vec();
                        PatKind::Slice { prefix: v[..i].to_vec(), rest: Some(None), suffix }
                    }
                    None => PatKind::Slice { prefix: v, rest: None, suffix: vec![] },
                }
            }
            ast::ExprKind::Call(callee, xs) if self.ctor_res(callee).is_some() => {
                let res = self.ctor_res(callee).unwrap();
                let (v, rest) = elems(self, xs, leaves);
                PatKind::TupleStruct { res, elems: v, rest }
            }
            ast::ExprKind::MethodCall { recv, name, generics: None, args } if self.variant_ctor_res(recv, name).is_some() => {
                let res = self.variant_ctor_res(recv, name).unwrap();
                let (v, rest) = elems(self, args, leaves);
                PatKind::TupleStruct { res, elems: v, rest }
            }
            ast::ExprKind::StructLit { path, fields, base } if base.as_ref().map_or(true, |b| is_bare_rest(b)) => {
                let res = match self.classify(path) {
                    Some(Target::Type(t)) => match t.kind() {
                        TyKind::Adt(d, _) => Res::Def(*d),
                        _ => Res::Err,
                    },
                    Some(Target::Value(r @ Res::Def(d), _)) if self.tcx.def(d).kind == DefKind::Variant => r,
                    _ => {
                        self.err(Diagnostic::error("E1015", "resolve-not-a-struct").span(path.span));
                        Res::Err
                    }
                };
                let fs = fields.iter().map(|(n, v)| (n.clone(), self.assign_target_pat(v, leaves))).collect();
                PatKind::Struct { res, fields: fs, rest: base.is_some() }
            }
            // それ以外は代入先の場所（場所でなければ、生成した代入で E2023 になる）
            _ => {
                let tmp = self.new_local("{assign}", false, Span::DUMMY);
                leaves.push((tmp, e));
                PatKind::Binding { local: tmp, sub: None }
            }
        };
        self.add_pat(kind, e.span)
    }

    /// 型が（型引数を持たない）単位構造体なら、その定義
    fn unit_struct_of(&self, ty: &Ty) -> Option<DefId> {
        let TyKind::Adt(d, substs) = ty.kind() else { return None };
        if self.tcx.def(*d).kind != DefKind::Struct || !substs.is_empty() {
            return None;
        }
        let a = self.tcx.adts.get(d)?;
        (a.variants[0].ctor == CtorKind::Unit).then_some(*d)
    }

    fn target_to_expr(&mut self, t: Target, span: Span) -> ExprKind {
        match t {
            Target::Value(res, g) => ExprKind::Path { res, generic_args: g },
            Target::TypeRelative(ty, name, g) => ExprKind::TypeRelative { ty, name, generic_args: g },
            Target::Type(ty) => {
                // 単位構造体の値
                if let TyKind::Adt(d, _) = ty.kind() {
                    if self.tcx.def(*d).kind == DefKind::Struct {
                        if let Some(a) = self.tcx.adts.get(d) {
                            if a.variants[0].ctor != CtorKind::Named {
                                return ExprKind::Path { res: Res::Def(*d), generic_args: None };
                            }
                        }
                    }
                }
                self.err(Diagnostic::error("E1016", "resolve-type-as-value").arg("name", self.tcx.ty_str(&ty)).span(span));
                ExprKind::Error
            }
            Target::Module(m) => {
                self.err(
                    Diagnostic::error("E1017", "resolve-module-as-value").arg("name", self.tcx.mods[&m].path.join(".")).span(span),
                );
                ExprKind::Error
            }
            Target::Trait(tr) => {
                self.err(Diagnostic::error("E1018", "resolve-trait-as-value").arg("name", self.tcx.def_name(tr)).span(span));
                ExprKind::Error
            }
        }
    }
}

fn lit_of(e: &ast::Expr) -> Option<(ast::Lit, bool)> {
    match &e.kind {
        ast::ExprKind::Lit(l) => Some((l.clone(), false)),
        ast::ExprKind::Unary(ast::UnOp::Neg, x) => match &x.kind {
            ast::ExprKind::Lit(l @ (ast::Lit::Int(..) | ast::Lit::Float(..))) => Some((l.clone(), true)),
            _ => None,
        },
        _ => None,
    }
}

pub fn lower_all(tcx: &mut Tcx) {
    let n = tcx.defs.len();
    let mut bodies = vec![];
    for i in 0..n {
        let d = DefId(i as u32);
        match tcx.def(d).kind {
            DefKind::Fn | DefKind::AssocFn => {
                if let Some(b) = lower_fn_body(tcx, d) {
                    bodies.push((d, b));
                }
            }
            DefKind::Const | DefKind::Static => {
                if let Some(b) = lower_const_body(tcx, d) {
                    bodies.push((d, b));
                }
            }
            _ => {}
        }
    }
    for (d, b) in bodies {
        tcx.hir.insert(d, Rc::new(b));
    }
}

fn init_span(body: &Body, e: ExprId) -> Span {
    body.expr(e).span
}

/// 条件が `&&` でつないだ項に `let p = e` を含む let チェーンか
fn is_let_chain(e: &ast::Expr) -> bool {
    match &e.kind {
        ast::ExprKind::Binary(ast::BinOp::And, a, b) => is_let_chain(a) || is_let_chain(b),
        ast::ExprKind::Let { .. } => true,
        _ => false,
    }
}

/// 式を伴わない `..`（分割代入の左辺の残りの要素）
fn is_bare_rest(e: &ast::Expr) -> bool {
    matches!(&e.kind, ast::ExprKind::Range { lo: None, hi: None, inclusive: false })
}

/// 呼出しの引数に書かれた `名前 = 式`（構文解析が引数の位置でだけ作る）
fn named_arg(a: &ast::Expr) -> Option<(&ast::Ident, &ast::Expr)> {
    match &a.kind {
        ast::ExprKind::Assign { lhs, op: None, rhs } => match &lhs.kind {
            ast::ExprKind::Name(n) => Some((n, rhs)),
            _ => None,
        },
        _ => None,
    }
}
