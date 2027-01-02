//! シグネチャの収集（ジェネリクス・関数シグネチャ・構造体・impl ヘッダ）と
//! ライフタイム省略規則の適用（基本設計書 5.3）

use crate::ctx::*;
use crate::resolve::Ns;
use crate::ty::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use tsr_diag::{Diagnostic, Span};
use tsr_syntax::ast;

/// 型を書ける位置の名前解決の文脈
#[derive(Clone)]
pub struct TyScope {
    pub module: DefId,
    /// 名前 → ジェネリクス引数
    pub params: Vec<(String, GenericArg)>,
    pub self_ty: Option<Ty>,
    /// トレイト定義の内側なら、そのトレイト（Self.Item の解決用）
    pub in_trait: Option<DefId>,
    /// impl の内側なら impl（Self.Item の解決用）
    pub in_impl: Option<DefId>,
    /// 関数のジェネリクス（T.Item の境界探索用）
    pub owner: Option<DefId>,
}

/// 省略された要素の扱い
pub enum Holes<'a> {
    /// シグネチャ：エラーにする
    Forbid,
    /// 本体：新しい推論変数を作る
    Infer(&'a mut dyn FnMut() -> Ty),
    /// 関数のシグネチャ：`_` はエラー、`impl Trait` はこの関数で下ろす（§8.13）
    Sig(&'a mut dyn FnMut(&TyScope, &[ast::Path], Span, &mut Elided) -> Ty),
}

pub enum Elided<'a> {
    Erased,
    Forbid,
    Synth(&'a mut dyn FnMut(Span) -> Region),
}

impl Tcx {
    pub fn scope_for(&self, d: DefId) -> TyScope {
        let def = self.def(d);
        let mut params = vec![];
        for p in self.all_generic_params(d) {
            let arg = match &p.kind {
                GenericParamKind::Type => GenericArg::Ty(Ty::new(TyKind::Param(p.index, p.name.as_str().into()))),
                GenericParamKind::Lifetime => GenericArg::Region(Region::Early(p.index)),
                GenericParamKind::Const(_) => GenericArg::Const(Const::Param(p.index, p.name.as_str().into())),
            };
            params.push((p.name.clone(), arg));
        }
        let (mut in_trait, mut in_impl, mut self_ty) = (None, None, None);
        let container = match def.kind {
            DefKind::Trait | DefKind::Impl => Some(d),
            DefKind::AssocFn | DefKind::AssocTy | DefKind::Const => def.parent,
            _ => None,
        };
        if let Some(c) = container {
            match self.def(c).kind {
                DefKind::Trait => {
                    in_trait = Some(c);
                    self_ty = Some(Ty::new(TyKind::Param(0, "Self".into())));
                }
                DefKind::Impl => {
                    in_impl = Some(c);
                    let st = &self.impls[&c].self_ty;
                    if !st.is_error() {
                        self_ty = Some(st.clone());
                    }
                }
                _ => {}
            }
        }
        if matches!(def.kind, DefKind::Struct | DefKind::Enum) {
            self_ty = Some(Ty::new(TyKind::Adt(d, self.identity_substs(d))));
        }
        TyScope { module: def.module, params, self_ty, in_trait, in_impl, owner: Some(d) }
    }

    fn scope_param(&self, scope: &TyScope, name: &str) -> Option<GenericArg> {
        scope.params.iter().rev().find(|(n, _)| n == name).map(|(_, a)| a.clone())
    }

    pub fn lower_region(&self, scope: &TyScope, lt: &Option<ast::Ident>, span: Span, elided: &mut Elided) -> Region {
        match lt {
            Some(id) if id.name == "static" => Region::Static,
            Some(id) if id.name == "_" => self.elided_region(span, elided),
            // `for['a]` で束縛した名前（構文解析で `^位置` にしてある。§8.12.1）
            Some(id) if id.name.starts_with('^') => Region::Late(id.name[1..].parse().unwrap_or(0)),
            Some(id) => match self.scope_param(scope, &id.name) {
                Some(GenericArg::Region(r)) => r,
                _ => {
                    self.emit(Diagnostic::error("E3009", "borrowck-undeclared-lifetime").arg("name", &id.name).span(id.span));
                    Region::Erased
                }
            },
            None => self.elided_region(span, elided),
        }
    }

    fn elided_region(&self, span: Span, elided: &mut Elided) -> Region {
        match elided {
            Elided::Erased => Region::Erased,
            Elided::Synth(f) => f(span),
            Elided::Forbid => {
                self.emit(
                    Diagnostic::error("E3008", "borrowck-missing-lifetime-struct")
                        .span(span)
                        .fix(span, "&'a ", "borrowck-missing-lifetime-struct.fix"),
                );
                Region::Erased
            }
        }
    }

    pub fn lower_ty(&self, scope: &TyScope, t: &ast::Type, elided: &mut Elided, holes: &mut Holes) -> Ty {
        use ast::TypeKind as T;
        match &t.kind {
            T::Ref { lifetime, mutable, inner } => {
                let r = self.lower_region(scope, lifetime, t.span, elided);
                let mut inner_ty = self.lower_ty(scope, inner, elided, holes);
                // `&'a dyn Tr`：ライフタイムを省略したトレイトオブジェクトは参照と同じ生存期間（§8.10.5）
                if let (ast::TypeKind::Dyn(bounds), TyKind::Dyn(d, s, a, _)) = (&inner.kind, inner_ty.kind()) {
                    if !bounds.iter().any(|b| b.segments.len() == 1 && b.segments[0].ident.name.starts_with('\'')) {
                        inner_ty = Ty::new(TyKind::Dyn(*d, s.clone(), *a, r));
                    }
                }
                Ty::new(TyKind::Ref(r, if *mutable { Mutbl::Mut } else { Mutbl::Not }, inner_ty))
            }
            T::Ptr { mutable, inner } => {
                Ty::new(TyKind::Ptr(if *mutable { Mutbl::Mut } else { Mutbl::Not }, self.lower_ty(scope, inner, elided, holes)))
            }
            T::Array { len, elem } => {
                let e = self.lower_ty(scope, elem, elided, holes);
                let c = self.lower_const_expr(scope, len);
                Ty::new(TyKind::Array(e, c))
            }
            T::Slice(e) => Ty::new(TyKind::Slice(self.lower_ty(scope, e, elided, holes))),
            T::Tuple(v) => Ty::new(TyKind::Tuple(v.iter().map(|x| self.lower_ty(scope, x, elided, holes)).collect())),
            T::Never => Ty::never(),
            T::Fn { params, ret, abi_c } => {
                // 関数ポインタ型の中の参照は 'static 以外を許さない（v0.1）
                let mut er = Elided::Erased;
                let mut forbid = Holes::Forbid;
                let holes = if matches!(holes, Holes::Sig(_)) { &mut forbid } else { holes };
                let inputs = params.iter().map(|p| self.lower_ty(scope, p, &mut er, holes)).collect();
                let output = ret.as_ref().map(|r| self.lower_ty(scope, r, &mut er, holes)).unwrap_or_else(Ty::unit);
                Ty::new(TyKind::FnPtr(Rc::new(FnPtrSig { inputs, output, abi_c: *abi_c })))
            }
            T::Infer => match holes {
                Holes::Infer(f) => f(),
                Holes::Forbid | Holes::Sig(_) => {
                    self.emit(Diagnostic::error("E2002", "typeck-hole-in-signature").span(t.span));
                    Ty::error()
                }
            },
            T::Impl(bounds) => match holes {
                Holes::Sig(f) => f(scope, bounds, t.span, elided),
                _ => {
                    self.emit(Diagnostic::error("E2082", "typeck-impl-trait-position").span(t.span).note("typeck-impl-trait-position.note"));
                    Ty::error()
                }
            },
            T::Dyn(bounds) => {
                // トレイトオブジェクト：主トレイトは1つだけ。ほかに自動トレイト Send・Share と
                // ライフタイム 'static を書ける（§8.10）
                let mut forbid = Holes::Forbid;
                let holes = if matches!(holes, Holes::Sig(_)) { &mut forbid } else { holes };
                let mut principal: Option<TraitRef> = None;
                // 2つ目以降の主トレイト（`dyn A + B`。合成トレイトに置き換える）
                let mut extra: Vec<TraitRef> = vec![];
                let mut autos = 0u8;
                let mut auto_principal = None;
                // 省略時は 'static（参照の中なら、参照の生存期間に置き換える）。関数本体の中の型注釈などライフタイムを
                // 推論する位置（Elided::Erased）では、参照と同じく推論する
                let mut region = if matches!(elided, Elided::Erased) { Region::Erased } else { Region::Static };
                let mut lifetimes = 0;
                let mut bindings: Vec<(ast::Ident, ast::Type)> = vec![];
                let mut bindings_span = t.span;
                for b in bounds {
                    if b.segments.len() == 1 && b.segments[0].ident.name.starts_with('\'') {
                        lifetimes += 1;
                        if lifetimes > 1 {
                            self.emit(Diagnostic::error("E2019", "typeck-dyn-lifetime").span(b.span));
                            continue;
                        }
                        let mut id = b.segments[0].ident.clone();
                        id.name = id.name.trim_start_matches('\'').into();
                        region = self.lower_region(scope, &Some(id), b.span, elided);
                        continue;
                    }
                    // `dyn Fn(&str) -> usize` の中の省略した参照は、関数ポインタ型と同じく消去する
                    let is_fn_sugar = b.segments.last().map(|s| matches!(s.ident.name.as_str(), "Fn" | "FnMut" | "FnOnce")).unwrap_or(false);
                    // 関連型の値 `dyn Iterator[Item = T]`（§8.10.3）は、トレイトの引数から分けておく
                    let mut b = b.clone();
                    let mut bs: Vec<(ast::Ident, ast::Type)> = vec![];
                    if let Some(args) = &mut b.segments.last_mut().unwrap().args {
                        args.retain(|a| {
                            if let ast::GenericArg::Binding(n, t) = a {
                                bs.push((n.clone(), t.clone()));
                                false
                            } else {
                                true
                            }
                        });
                    }
                    let b = &b;
                    let tr = if is_fn_sugar {
                        self.lower_trait_path(scope, b, Ty::error(), &mut Elided::Erased, holes)
                    } else {
                        self.lower_trait_path(scope, b, Ty::error(), elided, holes)
                    };
                    let Some(tr) = tr else { return Ty::error() };
                    if !bs.is_empty() && !(self.is_lang(tr.def, "Send") || self.is_lang(tr.def, "Share")) {
                        if bindings.is_empty() {
                            bindings_span = b.span;
                        }
                        bindings.extend(bs);
                    }
                    if self.is_lang(tr.def, "Send") || self.is_lang(tr.def, "Share") {
                        if auto_principal.is_none() {
                            auto_principal = Some(tr.clone());
                        }
                        autos |= if self.is_lang(tr.def, "Send") { AUTO_SEND } else { AUTO_SHARE };
                        continue;
                    }
                    if principal.is_some() {
                        extra.push(tr);
                        continue;
                    }
                    principal = Some(tr);
                }
                // `dyn A + B`：主トレイトをすべて上位トレイトに持つ合成トレイトの dyn にする（§8.10）。
                // 引数は主トレイトを DefId の順に並べ、それぞれの Self を除いた引数をつなげる
                if !extra.is_empty() {
                    let mut parts: Vec<TraitRef> = principal.take().into_iter().chain(extra).collect();
                    parts.sort_by_key(|p| p.def);
                    let dup = parts.windows(2).any(|w| w[0].def == w[1].def);
                    let has_fn = parts.iter().any(|p| self.fn_trait_kind(p.def).is_some());
                    let key: Vec<DefId> = parts.iter().map(|p| p.def).collect();
                    let synth = self.dyn_synth.get(&key).map(|x| x.0);
                    match synth {
                        Some(sd) if !dup && !has_fn => {
                            if self.sigs_done.get() {
                                for p in &parts {
                                    self.check_object_safety(p.def, t.span);
                                }
                            } else {
                                self.dyn_checks.borrow_mut().extend(parts.iter().map(|p| (p.def, t.span)));
                            }
                            let mut v = vec![GenericArg::Ty(Ty::error())];
                            for p in &parts {
                                v.extend(p.substs[1..].iter().cloned());
                            }
                            principal = Some(TraitRef { def: sd, substs: v.into() });
                        }
                        _ => {
                            let key = if dup { "typeck-dyn-duplicate" } else { "typeck-dyn-multiple" };
                            self.emit(Diagnostic::error("E2019", key).span(t.span));
                            return Ty::error();
                        }
                    }
                }
                // `dyn Send`・`dyn Send + Share`：自動トレイト自身を主トレイトにする（Send を優先）
                let tr = match principal {
                    Some(tr) => tr,
                    None => {
                        let Some(mut tr) = auto_principal else { return Ty::error() };
                        if autos & AUTO_SEND != 0 {
                            tr.def = self.lang_item("Send");
                        }
                        autos &= !if self.is_lang(tr.def, "Send") { AUTO_SEND } else { AUTO_SHARE };
                        tr
                    }
                };
                if self.fn_trait_kind(tr.def).is_none() && !self.is_dyn_synth(tr.def) {
                    if self.sigs_done.get() {
                        self.check_object_safety(tr.def, t.span);
                    } else {
                        self.dyn_checks.borrow_mut().push((tr.def, t.span));
                    }
                }
                // Self を除いたトレイトの引数。その後ろに、主トレイトと上位トレイトの関連型の値を
                // dyn_assoc_list の順に並べる（§8.10.3。すべて書かなければならない）
                let mut args: Vec<GenericArg> = tr.substs[1..].to_vec();
                let list = self.dyn_assoc_list(&Ty::error(), tr.def, &args.clone().into());
                let mut used = vec![false; bindings.len()];
                let mut missing = vec![];
                for (_, _, name) in &list {
                    match bindings.iter().position(|(n, _)| n.name == *name) {
                        Some(k) => {
                            if used[k] {
                                continue;
                            }
                            used[k] = true;
                            args.push(GenericArg::Ty(self.lower_ty(scope, &bindings[k].1, elided, holes)));
                        }
                        None => {
                            missing.push(name.clone());
                            args.push(GenericArg::Ty(Ty::error()));
                        }
                    }
                }
                for (k, (n, _)) in bindings.iter().enumerate() {
                    if used[k] {
                        continue;
                    }
                    if bindings[..k].iter().any(|(m, _)| m.name == n.name) {
                        self.emit(Diagnostic::error("E2064", "typeck-duplicate-binding").arg("name", &n.name).span(n.span));
                    } else {
                        self.emit(Diagnostic::error("E2013", "typeck-unknown-assoc-type").arg("name", &n.name).arg("ty", self.def_name(tr.def)).span(n.span));
                    }
                }
                if !missing.is_empty() {
                    let names = missing.iter().map(|n| format!("`{}`", n)).collect::<Vec<_>>().join(", ");
                    let hint = missing.iter().map(|n| format!("{} = …", n)).collect::<Vec<_>>().join(", ");
                    self.emit(
                        Diagnostic::error("E2099", "typeck-dyn-missing-assoc")
                            .arg("names", &names)
                            .arg("trait", self.def_name(tr.def))
                            .arg("hint", &hint)
                            .span(bindings_span)
                            .note("typeck-dyn-missing-assoc.help"),
                    );
                }
                Ty::new(TyKind::Dyn(tr.def, args.into(), autos, region))
            }
            T::Path(p) => self.lower_path_ty(scope, p, elided, holes, t.span),
        }
    }

    /// 値引数のリテラルの種類と値引数の型（整数・bool・char）を照らし合わせる（§8.1）。合わなければ E2001
    pub fn const_lit_fits(&self, pty: &Ty, e: &ast::Expr) -> bool {
        let lit = match &e.kind {
            ast::ExprKind::Lit(ast::Lit::Bool(_)) => Some(("bool", matches!(pty.kind(), TyKind::Bool))),
            ast::ExprKind::Lit(ast::Lit::Char(_)) => Some(("char", matches!(pty.kind(), TyKind::Char))),
            ast::ExprKind::Lit(ast::Lit::Int(..)) | ast::ExprKind::Unary(ast::UnOp::Neg, _) => Some(("{integer}", matches!(pty.kind(), TyKind::Int(_)))),
            _ => None,
        };
        match lit {
            Some((found, false)) => {
                self.emit(Diagnostic::error("E2001", "typeck-mismatch").arg("expected", self.ty_str(pty)).arg("found", found).span(e.span));
                false
            }
            _ => true,
        }
    }

    pub fn lower_const_expr(&self, scope: &TyScope, e: &ast::Expr) -> Const {
        match self.try_lower_const_expr(scope, e, 0) {
            Some(c) => c,
            None => {
                self.emit(Diagnostic::error("E4005", "comptime-array-len").span(e.span));
                Const::Error
            }
        }
    }

    /// 長さの式を下げる。値に畳み込めなければ、型引数・関連定数（`T.N`、§8.4.1）を含む式にする。
    /// 長さにできない式なら None（誤りは呼出し元が報告する）
    pub fn try_lower_const_expr(&self, scope: &TyScope, e: &ast::Expr, depth: u32) -> Option<Const> {
        if depth > 32 {
            return None;
        }
        if let Some(v) = self.fold_const_usize(scope, e, 0) {
            return Some(Const::Val(v));
        }
        match &e.kind {
            ast::ExprKind::Name(id) => match self.scope_param(scope, &id.name) {
                Some(GenericArg::Const(c)) => Some(c),
                _ => None,
            },
            // 型引数を含む長さの式 `N + M`・`N - 1`・`N * 2` など（§4）。単相化で計算する
            ast::ExprKind::Binary(bop, a, b) => {
                let op = match bop {
                    ast::BinOp::Add => ConstOp::Add,
                    ast::BinOp::Sub => ConstOp::Sub,
                    ast::BinOp::Mul => ConstOp::Mul,
                    ast::BinOp::Div => ConstOp::Div,
                    ast::BinOp::Rem => ConstOp::Rem,
                    _ => return None,
                };
                let a = self.try_lower_const_expr(scope, a, depth + 1)?;
                let b = self.try_lower_const_expr(scope, b, depth + 1)?;
                if matches!(op, ConstOp::Div | ConstOp::Rem) && b == Const::Val(0) {
                    return None;
                }
                Some(Const::op(op, a, b))
            }
            ast::ExprKind::Field(base, name) => self.lower_assoc_const_len(scope, base, name),
            ast::ExprKind::Block(b) if b.stmts.is_empty() => self.try_lower_const_expr(scope, b.tail.as_ref()?, depth + 1),
            _ => None,
        }
    }

    /// 長さの位置の `T.N`・`Self.N`・`A.N`（§8.4.1）。トレイトの関連定数なら `Const::Assoc`、
    /// 固有の関連定数なら値にする
    fn lower_assoc_const_len(&self, scope: &TyScope, base: &ast::Expr, name: &ast::Ident) -> Option<Const> {
        let base_ty: Ty = match &base.kind {
            ast::ExprKind::SelfType => scope.self_ty.clone()?,
            ast::ExprKind::Name(id) if id.name == "Self" => scope.self_ty.clone()?,
            ast::ExprKind::Name(id) => match self.scope_param(scope, &id.name) {
                Some(GenericArg::Ty(t)) => t,
                Some(_) => return None,
                None => match self.lookup_scope(scope.module, &id.name, Ns::Type) {
                    Some(r @ Res::Def(d)) if matches!(self.def(d).kind, DefKind::Struct | DefKind::Enum | DefKind::TypeAlias) => {
                        self.lower_res_ty(scope, r, None, &mut Elided::Erased, &mut Holes::Forbid, base.span)
                    }
                    Some(r @ Res::Prim(_)) => self.lower_res_ty(scope, r, None, &mut Elided::Erased, &mut Holes::Forbid, base.span),
                    _ => return None,
                },
            },
            _ => return None,
        };
        let nm: std::rc::Rc<str> = name.name.as_str().into();
        let trait_const = |tr: DefId| -> Option<DefId> { self.traits.get(&tr)?.consts.iter().find(|(n, _)| *n == name.name).map(|(_, d)| *d) };
        // 固有の関連定数（`impl A { const N: usize = 4 }`）
        if !base_ty.has_params() {
            if let Some(st) = simplify_ty(&base_ty) {
                for imp in self.inherent_impls.get(&st).cloned().unwrap_or_default() {
                    if self.impls[&imp].self_ty != base_ty {
                        continue;
                    }
                    if let Some(cd) = self.impls[&imp].items.get(&name.name).copied() {
                        if let DefAst::Const(c) = &self.def(cd).ast {
                            return self.fold_const_usize(&self.scope_for(cd), &c.value, 1).map(Const::Val);
                        }
                    }
                }
            }
        }
        // impl の中の Self.N：実装するトレイトの定数
        if let Some(imp) = scope.in_impl {
            if scope.self_ty.as_ref() == Some(&base_ty) {
                if let Some(tr) = self.impls[&imp].trait_ref.clone() {
                    if let Some(cd) = trait_const(tr.def) {
                        return Some(Const::Assoc(cd, tr.substs.clone(), nm));
                    }
                }
            }
        }
        // 境界から探す：トレイト内の Self、または T: Trait（上位トレイトも）
        let mut traits: Vec<TraitRef> = vec![];
        if let Some(tr) = scope.in_trait {
            if matches!(base_ty.kind(), TyKind::Param(0, _)) {
                traits.push(TraitRef { def: tr, substs: self.identity_substs(tr) });
            }
        }
        if let Some(owner) = scope.owner {
            for p in self.all_predicates(owner) {
                if let Predicate::Trait(tr) = p {
                    if tr.self_ty() == base_ty {
                        traits.push(tr);
                    }
                }
            }
        }
        let mut i = 0;
        while i < traits.len() && i < 64 {
            let tr = traits[i].clone();
            if let Some(cd) = trait_const(tr.def) {
                return Some(Const::Assoc(cd, tr.substs.clone(), nm));
            }
            if let Some(td) = self.traits.get(&tr.def) {
                for sup in &td.supertraits {
                    traits.push(TraitRef { def: sup.def, substs: subst_substs(&sup.substs, &tr.substs) });
                }
            }
            i += 1;
        }
        // 具体型：その型の impl のうち、この名前の定数を持つトレイトの impl
        if !base_ty.has_params() {
            for imps in self.trait_impls.values() {
                for imp in imps {
                    let id = &self.impls[imp];
                    if id.self_ty != base_ty {
                        continue;
                    }
                    let Some(tr) = id.trait_ref.clone() else { continue };
                    if let Some(cd) = trait_const(tr.def) {
                        return Some(Const::Assoc(cd, tr.substs.clone(), nm));
                    }
                }
            }
        }
        None
    }

    /// 関連定数 `A.N`（トレイトの定数 d、トレイトへの代入 s）の値を長さの式として求める（§8.4.1）。
    /// 実装の定数の初期化式が長さの式（整数・const・四則演算・ほかの関連定数）ならそれを、
    /// そうでなければ（単相化の後）コンパイル時評価の値を使う。Self が具体的でなければ None
    pub fn eval_assoc_len(&self, d: DefId, s: &Substs, depth: u32) -> Option<Const> {
        if depth > 16 {
            return None;
        }
        let concrete = s.iter().all(|a| match a {
            GenericArg::Ty(t) => !t.has_params() && !t.has_infer() && !t.has_error() && !crate::typeck::infer::has_const_infer(t),
            GenericArg::Const(c) => matches!(c, Const::Val(_)),
            GenericArg::Region(_) => true,
        });
        if !concrete {
            return None;
        }
        let s = crate::ty::erase_regions_substs(s);
        let key = (d, s.clone());
        if let Some(v) = self.assoc_len_cache.borrow().get(&key) {
            if v.is_some() || self.mir.is_empty() {
                return v.clone();
            }
        }
        let (cd, cs) = self.resolve_const(d, &s);
        let mut r = None;
        if let DefAst::Const(c) = &self.def(cd).ast {
            if c.has_value {
                if let Some(e) = self.try_lower_const_expr(&self.scope_for(cd), &c.value, 0) {
                    let e = crate::ty::Subst { substs: &cs }.fold_const(&e);
                    let e = e.map_leaves(&mut |x| match x {
                        Const::Assoc(d2, s2, _) => self.eval_assoc_len(*d2, s2, depth + 1).unwrap_or_else(|| x.clone()),
                        x => x.clone(),
                    });
                    if matches!(e, Const::Val(_)) {
                        r = Some(e);
                    }
                }
            }
        }
        // 初期化式が長さの式でない（関数の呼出しなど）：MIR ができていればコンパイル時評価する
        if r.is_none() && self.mir.contains_key(&cd) {
            if let Ok(v) = crate::interp::eval_const_item(self, d, &s) {
                let b = &v.alloc.bytes;
                let mut x = [0u8; 8];
                let n = b.len().min(8);
                x[..n].copy_from_slice(&b[..n]);
                r = Some(Const::Val(u64::from_le_bytes(x)));
            }
        }
        self.assoc_len_cache.borrow_mut().insert(key, r.clone());
        r
    }

    /// 配列長などの単純な定数式の畳み込み（整数リテラル・const・四則演算）
    pub fn fold_const_usize(&self, scope: &TyScope, e: &ast::Expr, depth: u32) -> Option<u64> {
        if depth > 32 {
            return None;
        }
        match &e.kind {
            ast::ExprKind::Lit(ast::Lit::Int(v, _)) => u64::try_from(*v).ok(),
            // bool・char の値引数は 0/1・符号位置で表す（§8.1）
            ast::ExprKind::Lit(ast::Lit::Bool(b)) => Some(*b as u64),
            ast::ExprKind::Lit(ast::Lit::Char(c)) => Some(*c as u64),
            ast::ExprKind::Binary(op, a, b) => {
                let a = self.fold_const_usize(scope, a, depth + 1)?;
                let b = self.fold_const_usize(scope, b, depth + 1)?;
                match op {
                    ast::BinOp::Add => a.checked_add(b),
                    ast::BinOp::Sub => a.checked_sub(b),
                    ast::BinOp::Mul => a.checked_mul(b),
                    ast::BinOp::Div => a.checked_div(b),
                    ast::BinOp::Rem => a.checked_rem(b),
                    ast::BinOp::Shl => a.checked_shl(b as u32),
                    _ => None,
                }
            }
            ast::ExprKind::Name(id) => match self.lookup_scope(scope.module, &id.name, Ns::Value) {
                Some(Res::Def(d)) if self.def(d).kind == DefKind::Const => {
                    if let DefAst::Const(c) = &self.def(d).ast {
                        let s = self.scope_for(d);
                        return self.fold_const_usize(&s, &c.value, depth + 1);
                    }
                    None
                }
                _ => None,
            },
            ast::ExprKind::Block(b) if b.stmts.is_empty() => self.fold_const_usize(scope, b.tail.as_ref()?, depth + 1),
            // 整数型への `as`（`u32.BITS as usize`。§4.7）。符号なしへは幅で切り詰め、符号付きへは最大値を越えれば定数にしない
            ast::ExprKind::Cast(inner, ty) => {
                let v = self.fold_const_usize(scope, inner, depth + 1)?;
                let ast::TypeKind::Path(p) = &ty.kind else { return None };
                if p.segments.len() != 1 || p.segments[0].args.is_some() {
                    return None;
                }
                let bits: u32 = match p.segments[0].ident.name.as_str() {
                    "u8" | "i8" => 8,
                    "u16" | "i16" => 16,
                    "u32" | "i32" => 32,
                    "u64" | "i64" | "usize" | "isize" => 64,
                    // 値は u64 に収まるので、128 ビットの型へはそのまま
                    "u128" | "i128" => return Some(v),
                    _ => return None,
                };
                if p.segments[0].ident.name.starts_with('i') {
                    if bits < 64 && v >= 1u64 << (bits - 1) { None } else if v > i64::MAX as u64 { None } else { Some(v) }
                } else if bits < 64 {
                    Some(v & ((1u64 << bits) - 1))
                } else {
                    Some(v)
                }
            }
            // 具体的な型の固有の関連定数（`u8.MAX`・`A.N`。§8.4.1）
            ast::ExprKind::Field(base, name) => match self.lower_assoc_const_len(scope, base, name) {
                Some(Const::Val(v)) => Some(v),
                _ => None,
            },
            _ => None,
        }
    }

    /// 型引数の既定値（名前 → 型の構文）
    fn param_defaults(&self, d: DefId) -> HashMap<String, ast::Type> {
        let mut m = HashMap::new();
        if let Some(ga) = self.generics_ast(d) {
            for p in &ga.params {
                if let ast::GenericParamKind::Type { default: Some(t), .. } = &p.kind {
                    m.insert(p.name.name.clone(), t.clone());
                }
            }
        }
        m
    }

    fn lower_generic_args(
        &self,
        scope: &TyScope,
        def: DefId,
        args: Option<&Vec<ast::GenericArg>>,
        span: Span,
        elided: &mut Elided,
        holes: &mut Holes,
        parent_substs: &[GenericArg],
    ) -> Substs {
        let mut g = self.generics_of(def).clone();
        let mut out: Vec<GenericArg> = parent_substs.to_vec();
        // トレイトの Self は呼出し側が与える
        if g.has_self {
            g.params.retain(|p| p.index != 0);
        }
        let empty = vec![];
        // 関連型の束縛は境界（lower_bound）でだけ書ける。ここに来たものは誤り
        let mut had_binding = false;
        let filtered: Vec<ast::GenericArg> = args
            .unwrap_or(&empty)
            .iter()
            .filter(|a| {
                if let ast::GenericArg::Binding(n, _) = a {
                    self.emit(Diagnostic::error("E2063", "typeck-binding-not-allowed").arg("name", &n.name).span(n.span));
                    had_binding = true;
                    false
                } else {
                    true
                }
            })
            .cloned()
            .collect();
        let args = &filtered;
        let n_lt = g.params.iter().filter(|p| p.kind == GenericParamKind::Lifetime && !p.synthetic).count();
        let given_lt = args.iter().filter(|a| matches!(a, ast::GenericArg::Lifetime(_))).count();
        let mut lts = args.iter().filter_map(|a| if let ast::GenericArg::Lifetime(l) = a { Some(l) } else { None });
        let mut others = args.iter().filter(|a| !matches!(a, ast::GenericArg::Lifetime(_)));
        let n_other = g.params.iter().filter(|p| p.kind != GenericParamKind::Lifetime).count();
        let given_other = args.len() - given_lt;
        // 既定値を持つ型引数は省ける（§8.1）
        let defaults = self.param_defaults(def);
        let n_required = n_other - g.params.iter().filter(|p| p.kind == GenericParamKind::Type && defaults.contains_key(&p.name)).count();
        if !had_binding && (((given_other < n_required || given_other > n_other) && given_other != 0) || (given_lt != 0 && given_lt != n_lt)) {
            self.emit(
                Diagnostic::error("E2010", "typeck-wrong-generic-count")
                    .arg("name", self.def_name(def))
                    .arg("expected", n_other)
                    .arg("found", given_other)
                    .span(span),
            );
        }
        for p in &g.params {
            match &p.kind {
                GenericParamKind::Lifetime => {
                    let lt = lts.next().cloned();
                    out.push(GenericArg::Region(self.lower_region(scope, &lt, span, elided)));
                }
                GenericParamKind::Type => {
                    let t = match others.next() {
                        Some(ast::GenericArg::Type(t)) => self.lower_ty(scope, t, elided, holes),
                        Some(ast::GenericArg::Const(e)) => {
                            self.emit(Diagnostic::error("E2011", "typeck-expected-type-arg").span(e.span));
                            Ty::error()
                        }
                        _ if defaults.contains_key(&p.name) && (given_other > 0 || !matches!(holes, Holes::Infer(_))) => {
                            // 既定値は宣言の文脈で解釈し、前の引数（Self を含む）で置き換える
                            let sc = self.scope_for(def);
                            let dt = self.lower_ty(&sc, &defaults[&p.name], &mut Elided::Erased, &mut Holes::Forbid);
                            subst(&dt, &out)
                        }
                        _ => match holes {
                            Holes::Infer(f) => f(),
                            Holes::Forbid | Holes::Sig(_) => {
                                if given_other < n_required && n_other > 0 && !had_binding {
                                    self.emit(
                                        Diagnostic::error("E2010", "typeck-wrong-generic-count")
                                            .arg("name", self.def_name(def))
                                            .arg("expected", n_other)
                                            .arg("found", 0)
                                            .span(span),
                                    );
                                }
                                Ty::error()
                            }
                        },
                    };
                    out.push(GenericArg::Ty(t));
                }
                GenericParamKind::Const(pty) => {
                    let c = match others.next() {
                        Some(ast::GenericArg::Const(e)) => {
                            if self.const_lit_fits(pty, e) {
                                self.lower_const_expr(scope, e)
                            } else {
                                Const::Error
                            }
                        }
                        Some(ast::GenericArg::Type(t)) => {
                            // 名前だけの型は const 引数の名前かもしれない
                            if let ast::TypeKind::Path(p) = &t.kind {
                                if p.segments.len() == 1 {
                                    let e = ast::Expr {
                                        kind: ast::ExprKind::Name(p.segments[0].ident.clone()),
                                        span: t.span,
                                    };
                                    self.lower_const_expr(scope, &e)
                                } else {
                                    Const::Error
                                }
                            } else {
                                Const::Error
                            }
                        }
                        _ => Const::Error,
                    };
                    out.push(GenericArg::Const(c));
                }
            }
        }
        out.into()
    }

    fn lower_path_ty(&self, scope: &TyScope, p: &ast::Path, elided: &mut Elided, holes: &mut Holes, span: Span) -> Ty {
        let segs = &p.segments;
        let first = &segs[0];
        // Self / 型引数 から始まる関連型パス：Self.Item / T.Item
        let base: Option<Ty> = if first.ident.name == "Self" {
            match &scope.self_ty {
                Some(t) => Some(t.clone()),
                None => {
                    self.emit(Diagnostic::error("E1006", "resolve-self-outside-impl").span(first.ident.span));
                    return Ty::error();
                }
            }
        } else if let Some(GenericArg::Ty(t)) = self.scope_param(scope, &first.ident.name) {
            Some(t)
        } else {
            None
        };
        if let Some(b) = base {
            if segs.len() == 1 {
                return b;
            }
            if segs.len() == 2 {
                return self.lower_assoc_projection(scope, b, &segs[1].ident, segs[1].args.as_ref());
            }
            self.emit(Diagnostic::error("E1004", "resolve-bad-path").span(span));
            return Ty::error();
        }
        // 通常のパス
        let mut res = match self.lookup_scope(scope.module, &first.ident.name, Ns::Type) {
            Some(r) => r,
            None => {
                let mut d = Diagnostic::error("E1007", "resolve-unknown-type")
                    .arg("name", &first.ident.name)
                    .span(first.ident.span)
                    .primary_label("resolve-unknown-type.label");
                if let Some(h) = self.suggest_name(scope.module, &first.ident.name) {
                    d = d.arg("suggestion", &h).fix(first.ident.span, &h, "resolve-did-you-mean");
                }
                self.emit(d);
                return Ty::error();
            }
        };
        let mut i = 1;
        while i < segs.len() {
            match self.lookup_member(res, &segs[i].ident.name, Ns::Type, scope.module) {
                Some(r) => res = r,
                None => {
                    // 型のあとに .Name が続く：関連型
                    if let Res::Def(d) = res {
                        if matches!(self.def(d).kind, DefKind::Struct | DefKind::Enum | DefKind::TypeAlias) {
                            let base =
                                self.lower_res_ty(scope, res, segs[i - 1].args.as_ref(), elided, holes, segs[i - 1].ident.span);
                            if i == segs.len() - 1 {
                                return self.lower_assoc_projection(scope, base, &segs[i].ident, segs[i].args.as_ref());
                            }
                        }
                    }
                    self.emit(
                        Diagnostic::error("E1007", "resolve-unknown-type")
                            .arg("name", &segs[i].ident.name)
                            .span(segs[i].ident.span)
                            .primary_label("resolve-unknown-type.label"),
                    );
                    return Ty::error();
                }
            }
            if i < segs.len() - 1 && segs[i].args.is_some() {
                self.emit(Diagnostic::error("E1004", "resolve-bad-path").span(span));
            }
            i += 1;
        }
        self.lower_res_ty(scope, res, segs.last().unwrap().args.as_ref(), elided, holes, span)
    }

    fn lower_res_ty(
        &self,
        scope: &TyScope,
        res: Res,
        args: Option<&Vec<ast::GenericArg>>,
        elided: &mut Elided,
        holes: &mut Holes,
        span: Span,
    ) -> Ty {
        match res {
            Res::Prim(p) => {
                if args.is_some() {
                    self.emit(Diagnostic::error("E2010", "typeck-no-generics").arg("name", format!("{:?}", p.to_ty())).span(span));
                }
                p.to_ty()
            }
            Res::Def(d) => match self.def(d).kind {
                DefKind::Struct | DefKind::Enum => {
                    let s = self.lower_generic_args(scope, d, args, span, elided, holes, &[]);
                    Ty::new(TyKind::Adt(d, s))
                }
                DefKind::TypeAlias => {
                    let s = self.lower_generic_args(scope, d, args, span, elided, holes, &[]);
                    let DefAst::TypeAlias(a) = &self.def(d).ast else { return Ty::error() };
                    let Some(at) = &a.ty else { return Ty::error() };
                    let inner_scope = self.scope_for(d);
                    let t = self.lower_ty(&inner_scope, at, &mut Elided::Erased, &mut Holes::Forbid);
                    subst(&t, &s)
                }
                DefKind::Trait => {
                    self.emit(
                        Diagnostic::error("E2012", "typeck-trait-as-type")
                            .arg("name", &self.def(d).name)
                            .span(span)
                            .fix(span, format!("dyn {}", self.def(d).name), "typeck-trait-as-type.fix"),
                    );
                    Ty::error()
                }
                _ => {
                    self.emit(
                        Diagnostic::error("E1008", "resolve-not-a-type").arg("name", &self.def(d).name).span(span),
                    );
                    Ty::error()
                }
            },
            Res::Err => Ty::error(),
        }
    }

    /// base.Name の関連型を解決する
    /// ジェネリックな関連型の引数（`Self.Item['a]`・`F.Member[T]`）を下げる（§8.4.2）。
    /// 省略したライフタイム引数は消去し、型・定数の引数の数が合わなければ E2089
    fn lower_assoc_args(&self, scope: &TyScope, ad: DefId, args: Option<&Vec<ast::GenericArg>>, span: Span) -> Option<Vec<GenericArg>> {
        let parent = self.def(ad).parent.map(|p| self.generics_count_raw(p)).unwrap_or(0);
        let own: Vec<GenericParamDef> = self.all_generic_params(ad).into_iter().filter(|p| p.index as usize >= parent).collect();
        let given: Vec<&ast::GenericArg> = args.map(|a| a.iter().collect()).unwrap_or_default();
        let n_lt = given.iter().filter(|a| matches!(a, ast::GenericArg::Lifetime(_))).count();
        let n_other = given.len() - n_lt;
        let want_lt = own.iter().filter(|p| p.kind == GenericParamKind::Lifetime).count();
        let want_other = own.len() - want_lt;
        if n_other != want_other || (n_lt != 0 && n_lt != want_lt) {
            self.emit(
                Diagnostic::error("E2089", "typeck-assoc-generic-count")
                    .arg("name", &self.def(ad).name)
                    .arg("expected", own.len().to_string())
                    .arg("found", given.len().to_string())
                    .span(span)
                    .note("typeck-assoc-generic-count.note"),
            );
            return None;
        }
        let mut lts = given.iter().filter_map(|a| match a {
            ast::GenericArg::Lifetime(l) => Some(l),
            _ => None,
        });
        let mut others = given.iter().filter(|a| !matches!(a, ast::GenericArg::Lifetime(_)));
        let mut out = vec![];
        for p in &own {
            out.push(match &p.kind {
                GenericParamKind::Lifetime => match lts.next() {
                    Some(l) => GenericArg::Region(self.lower_region(scope, &Some((*l).clone()), l.span, &mut Elided::Erased)),
                    None => GenericArg::Region(Region::Erased),
                },
                _ => match others.next() {
                    Some(ast::GenericArg::Type(t)) => GenericArg::Ty(self.lower_ty(scope, t, &mut Elided::Erased, &mut Holes::Forbid)),
                    Some(ast::GenericArg::Const(e)) => GenericArg::Const(self.lower_const_expr(scope, e)),
                    _ => GenericArg::Ty(Ty::error()),
                },
            });
        }
        Some(out)
    }

    pub fn lower_assoc_projection(&self, scope: &TyScope, base: Ty, name: &ast::Ident, args: Option<&Vec<ast::GenericArg>>) -> Ty {
        // impl の中の Self.Name。`impl[I: Iterator] IntoIterator for I { type Item = I.Item }` のように
        // Self が型引数のときは、境界からの解決を先にする（そうしないと I.Item が自分自身を指して循環する）
        let self_is_param = matches!(base.kind(), TyKind::Param(..));
        if !self_is_param {
            if let Some(t) = self.impl_assoc_alias(scope, &base, name, args) {
                return t;
            }
        }
        // 境界から探す：トレイト内の Self、または T: Trait
        let mut traits: Vec<TraitRef> = vec![];
        if let Some(tr) = scope.in_trait {
            if matches!(base.kind(), TyKind::Param(0, _)) {
                traits.push(TraitRef { def: tr, substs: self.identity_substs(tr) });
            }
        }
        if let Some(owner) = scope.owner {
            for p in self.all_predicates(owner) {
                if let Predicate::Trait(tr) = p {
                    if tr.self_ty() == base {
                        traits.push(tr);
                    }
                }
            }
        }
        // 上位トレイトも含めて探す
        let mut i = 0;
        while i < traits.len() {
            let tr = traits[i].clone();
            if let Some(td) = self.traits.get(&tr.def) {
                if let Some((_, ad)) = td.assoc_tys.iter().find(|(n, _)| *n == name.name) {
                    // 射影の引数：トレイトの引数の後ろに関連型自身の引数を続ける（§8.4.2）
                    let Some(extra) = self.lower_assoc_args(scope, *ad, args, name.span) else { return Ty::error() };
                    let mut s: Vec<GenericArg> = tr.substs.iter().cloned().collect();
                    s.extend(extra);
                    return Ty::new(TyKind::Projection(tr.def, s.into(), *ad));
                }
                for sup in &td.supertraits {
                    traits.push(TraitRef { def: sup.def, substs: subst_substs(&sup.substs, &tr.substs) });
                }
            }
            i += 1;
            if i > 64 {
                break;
            }
        }
        if self_is_param {
            if let Some(t) = self.impl_assoc_alias(scope, &base, name, args) {
                return t;
            }
        }
        // 具体型の関連型：既知の impl から探す
        if !base.has_params() {
            for imps in self.trait_impls.values() {
                for imp in imps {
                    let id = &self.impls[imp];
                    if id.self_ty == base {
                        if let Some(t) = id.assoc_tys.get(&name.name) {
                            let Some(ad) = id.items.get(&name.name).copied() else { return t.clone() };
                            let Some(extra) = self.lower_assoc_args(scope, ad, args, name.span) else { return Ty::error() };
                            let mut s: Vec<GenericArg> = self.identity_substs(*imp).iter().cloned().collect();
                            s.extend(extra);
                            return subst(t, &Substs::from(s));
                        }
                    }
                }
            }
        }
        self.emit(
            Diagnostic::error("E2013", "typeck-unknown-assoc-type")
                .arg("name", &name.name)
                .arg("ty", self.ty_str(&base))
                .span(name.span),
        );
        Ty::error()
    }

    /// impl の中で `Self.Name`（base が impl の Self 型）を、その impl の `type Name = …` で解決する
    fn impl_assoc_alias(&self, scope: &TyScope, base: &Ty, name: &ast::Ident, args: Option<&Vec<ast::GenericArg>>) -> Option<Ty> {
        let imp = scope.in_impl?;
        if Some(base) != scope.self_ty.as_ref() {
            return None;
        }
        let d = *self.impls[&imp].items.get(&name.name)?;
        if self.def(d).kind != DefKind::AssocTy {
            return None;
        }
        if let DefAst::TypeAlias(a) = &self.def(d).ast {
            if let Some(t) = &a.ty {
                // 関連型自身のスコープで下げてから、自身の引数を与えた引数で置き換える（§8.4.2）
                let t = self.lower_ty(&self.scope_for(d), t, &mut Elided::Erased, &mut Holes::Forbid);
                let extra = self.lower_assoc_args(scope, d, args, name.span)?;
                let mut s: Vec<GenericArg> = self.identity_substs(imp).iter().cloned().collect();
                s.extend(extra);
                return Some(subst(&t, &Substs::from(s)));
            }
        }
        None
    }

    /// 境界 `self_ty: Trait[Args, Name = Ty, …]` を述語にする。関連型の束縛は Projection 述語になる
    pub fn lower_bound(&self, scope: &TyScope, p: &ast::Path, self_ty: Ty) -> Vec<Predicate> {
        self.lower_bound_el(scope, p, self_ty, &mut Elided::Erased)
    }

    /// 戻り値の位置の `impl Trait` を不透明な型 `Opaque(d, k)` にする。境界の関連型の束縛や `Fn(…) -> R` の中の
    /// `impl Trait`（`impl Iterator[Item = impl Display]`、`impl Fn(i32) -> impl Fn(i32) -> i32`）は、さらに別の不透明な型になる（§8.13）
    fn lower_ret_opaque(&self, d: DefId, scope: &TyScope, bounds: &[ast::Path], span: Span, el: &mut Elided, opaques: &RefCell<Vec<(Vec<Predicate>, Span)>>) -> Ty {
        // 外側の番号を先に取る（入れ子の不透明な型はその後の番号になる）
        let k = {
            let mut o = opaques.borrow_mut();
            o.push((vec![], span));
            (o.len() - 1) as u32
        };
        let self_ty = Ty::new(TyKind::Opaque(d, k, empty_substs()));
        let mut preds = vec![];
        let mut has_trait = false;
        let mut nested = |s: &TyScope, b: &[ast::Path], sp: Span, el2: &mut Elided| -> Ty { self.lower_ret_opaque(d, s, b, sp, el2, opaques) };
        for b in bounds {
            let ps = self.lower_bound_holes(scope, b, self_ty.clone(), el, &mut Holes::Sig(&mut nested));
            has_trait |= ps.iter().any(|p| matches!(p, Predicate::Trait(_)));
            preds.extend(ps);
        }
        if !has_trait {
            self.emit(Diagnostic::error("E2082", "typeck-impl-trait-no-trait").span(span));
        }
        opaques.borrow_mut()[k as usize].0 = preds;
        self_ty
    }

    /// 省略したライフタイムを `elided` で決める版（戻り値の位置の `impl Trait` の境界。§8.13）
    pub fn lower_bound_el(&self, scope: &TyScope, p: &ast::Path, self_ty: Ty, elided: &mut Elided) -> Vec<Predicate> {
        self.lower_bound_holes(scope, p, self_ty, elided, &mut Holes::Forbid)
    }

    /// `holes` で関連型の束縛・`Fn(…) -> R` の中の `impl Trait` を下ろす版（入れ子の `impl Trait`。§8.13）
    pub fn lower_bound_holes(&self, scope: &TyScope, p: &ast::Path, self_ty: Ty, elided: &mut Elided, holes: &mut Holes) -> Vec<Predicate> {
        // ライフタイムの境界 `T: 'a`（構文解析で `'a` という名前の1区間のパスにしてある）
        if let Some(name) = p
            .segments
            .first()
            .and_then(|s| s.ident.name.strip_prefix('\''))
        {
            let id = ast::Ident {
                name: name.to_string(),
                span: p.span,
            };
            let r = self.lower_region(scope, &Some(id), p.span, &mut Elided::Erased);
            return vec![Predicate::TypeOutlives(self_ty, r)];
        }
        let mut path = p.clone();
        let mut bindings: Vec<(ast::Ident, ast::Type)> = vec![];
        if let Some(args) = &mut path.segments.last_mut().unwrap().args {
            args.retain(|a| {
                if let ast::GenericArg::Binding(n, t) = a {
                    bindings.push((n.clone(), t.clone()));
                    false
                } else {
                    true
                }
            });
        }
        // `Fn(&str) -> usize` の引数の中の省略した参照は、呼出しごとに選ばれる高階のライフタイムにする（§8.12.1。
        // 1つずつ別のもの）。戻り値の中の省略した参照は消去する（どの引数から作られてもよいとみなす）
        let is_fn_sugar = path.segments.last().map(|s| matches!(s.ident.name.as_str(), "Fn" | "FnMut" | "FnOnce")).unwrap_or(false);
        if is_fn_sugar {
            if let Some(args) = &mut path.segments.last_mut().unwrap().args {
                if let Some(ast::GenericArg::Type(t)) = args.first_mut() {
                    let mut k = 1000u32;
                    late_fill(t, &mut k);
                }
            }
        }
        let mut erased = Elided::Erased;
        let elided: &mut Elided = if is_fn_sugar { &mut erased } else { elided };
        let Some(tr) = self.lower_trait_path(scope, &path, self_ty, elided, holes) else { return vec![] };
        let mut out = vec![Predicate::Trait(tr.clone())];
        let mut seen: Vec<String> = vec![];
        for (n, t) in bindings {
            // トレイト自身と上位トレイトから関連型を探す
            let mut traits = vec![tr.clone()];
            let mut found = None;
            let mut i = 0;
            while i < traits.len() && i < 64 {
                let cur = traits[i].clone();
                if let Some(td) = self.traits.get(&cur.def) {
                    if let Some((_, ad)) = td.assoc_tys.iter().find(|(an, _)| *an == n.name) {
                        found = Some((cur, *ad));
                        break;
                    }
                    for sup in &td.supertraits {
                        traits.push(TraitRef { def: sup.def, substs: subst_substs(&sup.substs, &cur.substs) });
                    }
                }
                i += 1;
            }
            let Some((owner, ad)) = found else {
                self.emit(
                    Diagnostic::error("E2013", "typeck-unknown-assoc-type")
                        .arg("name", &n.name)
                        .arg("ty", self.def_name(tr.def))
                        .span(n.span),
                );
                continue;
            };
            if seen.contains(&n.name) {
                self.emit(Diagnostic::error("E2064", "typeck-duplicate-binding").arg("name", &n.name).span(n.span));
                continue;
            }
            seen.push(n.name.clone());
            let ty = self.lower_ty(scope, &t, elided, holes);
            out.push(Predicate::Projection(owner, ad, ty));
        }
        out
    }

    /// dyn に使うトレイトのオブジェクト安全性（§8.10）
    pub fn check_object_safety(&self, tr: DefId, span: Span) {
        if let Some((why, name)) = self.object_safety_violation(tr) {
            self.emit(
                Diagnostic::error("E2066", "typeck-not-object-safe")
                    .arg("trait", self.def_name(tr))
                    .arg("name", &name)
                    .span(span)
                    .note(why),
            );
        }
    }

    pub fn lower_trait_path(&self, scope: &TyScope, p: &ast::Path, self_ty: Ty, elided: &mut Elided, holes: &mut Holes) -> Option<TraitRef> {
        let mut res = self.lookup_scope(scope.module, &p.segments[0].ident.name, Ns::Type);
        for s in &p.segments[1..] {
            res = res.and_then(|r| self.lookup_member(r, &s.ident.name, Ns::Type, scope.module));
        }
        match res {
            Some(Res::Def(d)) if self.def(d).kind == DefKind::Trait => {
                let s = self.lower_generic_args(
                    scope,
                    d,
                    p.segments.last().unwrap().args.as_ref(),
                    p.span,
                    elided,
                    holes,
                    &[GenericArg::Ty(self_ty)],
                );
                Some(TraitRef { def: d, substs: s })
            }
            Some(_) => {
                self.emit(
                    Diagnostic::error("E2014", "typeck-not-a-trait")
                        .arg("name", p.segments.last().unwrap().ident.name.clone())
                        .span(p.span),
                );
                None
            }
            None => {
                let name = p.segments.last().unwrap().ident.name.clone();
                let mut d = Diagnostic::error("E1009", "resolve-unknown-trait").arg("name", &name).span(p.span);
                if let Some(h) = self.suggest_name(scope.module, &name) {
                    d = d.arg("suggestion", &h).fix(p.span, &h, "resolve-did-you-mean");
                }
                self.emit(d);
                None
            }
        }
    }

    // ================= collection passes =================

    /// `dyn A + B` の合成トレイトか
    pub fn is_dyn_synth(&self, d: DefId) -> bool {
        self.def(d).kind == DefKind::Trait && matches!(self.def(d).ast, DefAst::None) && self.traits.get(&d).map(|t| !t.is_marker_builtin).unwrap_or(false) && self.dyn_synth.values().any(|x| x.0 == d)
    }

    /// `dyn A + B` の主トレイト（Send・Share・ライフタイム以外）を、名前だけで DefId に解決する（失敗すれば None）
    fn dyn_principal_defs(&self, m: DefId, bs: &[ast::Path]) -> Option<Vec<DefId>> {
        let mut out = vec![];
        for b in bs {
            if b.segments.len() == 1 && b.segments[0].ident.name.starts_with('\'') {
                continue;
            }
            let mut res = self.lookup_scope(m, &b.segments[0].ident.name, Ns::Type);
            for sg in &b.segments[1..] {
                res = res.and_then(|r| self.lookup_member(r, &sg.ident.name, Ns::Type, m));
            }
            let Some(Res::Def(d)) = res else { return None };
            if self.def(d).kind != DefKind::Trait {
                return None;
            }
            if self.is_lang(d, "Send") || self.is_lang(d, "Share") {
                continue;
            }
            out.push(d);
        }
        Some(out)
    }

    /// `dyn A + B`（主トレイトが2つ以上）ごとに、`trait A + B: A + B {}` と `impl[T: A + B] (A + B) for T {}` に当たる
    /// 合成トレイトと包括実装を作る（§8.10）。主トレイトの組（DefId の昇順）ごとに1つで、書いた順・場所によらず同じ型になる
    fn create_dyn_synth(&mut self) {
        for (m, bs) in std::mem::take(&mut self.dyn_pending) {
            // 関数の中で書いた dyn は、それを囲むいちばん内側のブロックの有効範囲で名前を解く（関数の中のトレイトを使えるように）
            let sp = bs[0].span;
            let m = self
                .block_mods
                .iter()
                .filter(|(b, _)| b.file == sp.file && b.lo <= sp.lo && sp.hi <= b.hi)
                .min_by_key(|(b, _)| b.hi - b.lo)
                .map(|(_, bm)| *bm)
                .unwrap_or(m);
            let Some(mut ds) = self.dyn_principal_defs(m, &bs) else { continue };
            ds.sort();
            let n = ds.len();
            ds.dedup();
            if ds.len() < 2 || ds.len() != n || self.dyn_synth.contains_key(&ds) {
                continue;
            }
            let name = ds.iter().map(|d| self.def(*d).name.clone()).collect::<Vec<_>>().join(" + ");
            let span = bs[0].span;
            let pkg = self.def(m).package;
            let mk = |kind: DefKind, name: String| Def {
                kind,
                name,
                span,
                parent: None,
                module: m,
                is_pub: true,
                pkg_only: false,
                ast: DefAst::None,
                attrs: vec![],
                package: pkg,
                doc: String::new(),
            };
            let tr = self.add_def(mk(DefKind::Trait, name));
            let imp = self.add_def(mk(DefKind::Impl, "<impl>".into()));
            self.traits.insert(
                tr,
                TraitData { methods: vec![], assoc_tys: vec![], consts: vec![], supertraits: vec![], is_marker_builtin: false, is_unsafe: false },
            );
            self.impls.insert(
                imp,
                ImplData { trait_ref: None, self_ty: Ty::error(), items: HashMap::new(), assoc_tys: HashMap::new(), span, is_unsafe: false },
            );
            self.dyn_synth.insert(ds, (tr, imp));
        }
    }

    /// 合成トレイトの主トレイト：合成トレイト（または包括実装）の恒等代入 s（[Self, 各主トレイトの引数…]）から、
    /// 各主トレイトへの参照を作る
    fn dyn_synth_parts(&self, parts: &[DefId], s: &Substs) -> Vec<TraitRef> {
        let mut off = 1;
        parts
            .iter()
            .map(|p| {
                let k = self.generics_of(*p).params.len() - 1;
                let mut v = vec![s[0].clone()];
                v.extend(s[off..off + k].iter().cloned());
                off += k;
                TraitRef { def: *p, substs: v.into() }
            })
            .collect()
    }

    /// 合成トレイトのジェネリクス・実装の頭・上位トレイト・述語を、collect_signatures の段階 k で埋める
    fn fill_dyn_synth(&mut self, stage: u32) {
        let mut all: Vec<(Vec<DefId>, (DefId, DefId))> = self.dyn_synth.iter().map(|(k, v)| (k.clone(), *v)).collect();
        all.sort_by_key(|(_, (t, _))| *t);
        for (parts, (tr, imp)) in all {
            match stage {
                // ジェネリクス：トレイトは Self と各主トレイトの引数（Self を除く）を順に。実装は Self の代わりに T
                1 => {
                    let mut tg = Generics { parent: None, parent_count: 0, params: vec![], has_self: true };
                    tg.params.push(GenericParamDef { name: "Self".into(), index: 0, kind: GenericParamKind::Type, span: self.def(tr).span, synthetic: false, infer_from_body: false });
                    for p in &parts {
                        for q in self.generics_of(*p).params.iter().skip(1) {
                            let mut q = q.clone();
                            q.index = tg.params.len() as u32;
                            tg.params.push(q);
                        }
                    }
                    let mut ig = tg.clone();
                    ig.has_self = false;
                    ig.params[0].name = "T".into();
                    self.generics.insert(tr, tg);
                    self.generics.insert(imp, ig);
                }
                2 => {
                    let s = self.identity_substs(imp);
                    let i = self.impls.get_mut(&imp).unwrap();
                    i.self_ty = s[0].ty();
                    i.trait_ref = Some(TraitRef { def: tr, substs: s });
                }
                3 => {
                    let s = self.identity_substs(tr);
                    let sups = self.dyn_synth_parts(&parts, &s);
                    self.traits.get_mut(&tr).unwrap().supertraits = sups;
                }
                _ => {
                    let s = self.identity_substs(tr);
                    self.predicates.insert(tr, vec![Predicate::Trait(TraitRef { def: tr, substs: s })]);
                    let s = self.identity_substs(imp);
                    let preds = self.dyn_synth_parts(&parts, &s).into_iter().map(Predicate::Trait).collect();
                    self.predicates.insert(imp, preds);
                }
            }
        }
    }

    pub fn collect_signatures(&mut self) {
        self.create_dyn_synth();
        let n = self.defs.len();
        // 1. ジェネリクス（述語なし）
        for i in 0..n {
            let d = DefId(i as u32);
            let g = self.compute_generics(d);
            if let Some(g) = g {
                self.generics.insert(d, g);
            }
        }
        self.fill_dyn_synth(1);
        // 1.5 impl ヘッダで省略したライフタイム（`impl Add[&str] for T`、`impl Display for View['_]`、`impl View`）は、
        // それぞれ impl の匿名のライフタイム引数にする（§8.4）。メソッドなど impl の中の項目の引数の番号はその分ずらす
        for i in 0..n {
            let d = DefId(i as u32);
            if self.def(d).kind != DefKind::Impl {
                continue;
            }
            let DefAst::Impl(ast) = self.def(d).ast.clone() else { continue };
            let k = self.count_impl_header_elisions(d, &ast);
            if k == 0 {
                continue;
            }
            let g = self.generics.entry(d).or_default();
            let base = g.count() as u32;
            for j in 0..k {
                g.params.push(GenericParamDef {
                    name: format!("'_{}", j),
                    index: base + j,
                    kind: GenericParamKind::Lifetime,
                    span: ast.self_ty.span,
                    synthetic: true,
                    infer_from_body: false,
                });
            }
            let children: Vec<DefId> = (0..n).map(|c| DefId(c as u32)).filter(|c| self.def(*c).parent == Some(d)).collect();
            for c in children {
                if let Some(cg) = self.generics.get_mut(&c) {
                    if cg.parent == Some(d) {
                        cg.parent_count += k as usize;
                        for p in cg.params.iter_mut() {
                            p.index += k;
                        }
                    }
                }
            }
        }
        // 2. impl ヘッダ（Self 型とトレイト）
        for i in 0..n {
            let d = DefId(i as u32);
            if self.def(d).kind != DefKind::Impl {
                continue;
            }
            let DefAst::Impl(ast) = self.def(d).ast.clone() else { continue };
            let scope = self.scope_for(d);
            // 省略したライフタイムは、1.5 で加えた匿名のライフタイム引数を現れた順に当てる
            let synth: Vec<u32> = self.generics.get(&d).map(|g| g.params.iter().filter(|p| p.synthetic && matches!(p.kind, GenericParamKind::Lifetime)).map(|p| p.index).collect()).unwrap_or_default();
            let next = std::cell::Cell::new(0usize);
            let mut mk = |_: Span| -> Region {
                let j = next.get();
                next.set(j + 1);
                synth.get(j).map(|i| Region::Early(*i)).unwrap_or(Region::Erased)
            };
            let self_ty = self.lower_ty(&scope, &ast.self_ty, &mut Elided::Synth(&mut mk), &mut Holes::Forbid);
            let trait_ref = ast.trait_.as_ref().and_then(|tp| {
                self.lower_trait_path(&scope, tp, self_ty.clone(), &mut Elided::Synth(&mut mk), &mut Holes::Forbid)
            });
            // impl ヘッダのトレイトオブジェクト（`impl Fn for Box[dyn Fn…]` など）は、どの生存期間のものにも当てはまる
            let self_ty = dyn_any_lifetime(&self_ty);
            let trait_ref = trait_ref.map(|t| TraitRef { def: t.def, substs: DynAny.fold_substs(&t.substs) });
            let imp = self.impls.get_mut(&d).unwrap();
            imp.self_ty = self_ty;
            imp.trait_ref = trait_ref;
        }
        self.fill_dyn_synth(2);
        // 2.4 上位トレイト（述語の中の `I.Item` を上位トレイトから探せるよう、述語より先に求める）
        for i in 0..n {
            let d = DefId(i as u32);
            if self.def(d).kind != DefKind::Trait {
                continue;
            }
            let DefAst::Trait(t) = self.def(d).ast.clone() else { continue };
            let scope = self.scope_for(d);
            let self_ty = Ty::new(TyKind::Param(0, "Self".into()));
            // where 節の `Self: Trait` も上位トレイトとして扱う
            let mut sup_paths = t.supertraits.clone();
            for wp in &t.generics.where_preds {
                if is_self_ty(&wp.ty) {
                    sup_paths.extend(wp.bounds.iter().cloned());
                }
            }
            let sups: Vec<TraitRef> = sup_paths
                .iter()
                .filter_map(|p| self.lower_trait_path(&scope, p, self_ty.clone(), &mut Elided::Forbid, &mut Holes::Forbid))
                .collect();
            self.traits.get_mut(&d).unwrap().supertraits = sups;
        }
        self.fill_dyn_synth(3);
        // 2.5 述語（境界）
        for i in 0..n {
            let d = DefId(i as u32);
            let preds = self.compute_predicates(d);
            if !preds.is_empty() {
                self.predicates.insert(d, preds);
            }
        }
        self.fill_dyn_synth(4);
        // 3. impl の関連型
        for i in 0..n {
            let d = DefId(i as u32);
            if self.def(d).kind != DefKind::Impl {
                continue;
            }
            let items = self.impls[&d].items.clone();
            let mut assoc = HashMap::new();
            for (name, it) in items {
                if self.def(it).kind == DefKind::AssocTy {
                    if let DefAst::TypeAlias(a) = &self.def(it).ast {
                        if let Some(t) = &a.ty {
                            // 関連型自身の引数（`type Item['a] = &'a T`）も見えるスコープで下げる（§8.4.2）。
                            // 引数は impl の引数の後ろの位置になる
                            let scope = self.scope_for(it);
                            assoc.insert(name, self.lower_ty(&scope, t, &mut Elided::Forbid, &mut Holes::Forbid));
                        }
                    }
                }
            }
            self.impls.get_mut(&d).unwrap().assoc_tys = assoc;
        }
        // 4. impl の索引
        for i in 0..n {
            let d = DefId(i as u32);
            if self.def(d).kind != DefKind::Impl {
                continue;
            }
            let imp = &self.impls[&d];
            match &imp.trait_ref {
                Some(tr) => self.trait_impls.entry(tr.def).or_default().push(d),
                None => {
                    if imp.self_ty.is_error() {
                        continue;
                    }
                    match simplify_ty(&imp.self_ty) {
                        Some(s) => {
                            // 固有 impl は型を定義したパッケージでのみ可能
                            // `impl dyn Trait` はトレイトを定義したパッケージでのみ可能（§8.10.4）
                            if let SimpleTy::Adt(a) | SimpleTy::Dyn(a) = s {
                                if self.def(a).package != self.def(d).package {
                                    self.emit(
                                        Diagnostic::error("E2031", "typeck-inherent-impl-foreign")
                                            .arg("ty", self.ty_str(&imp.self_ty))
                                            .span(imp.span),
                                    );
                                }
                            } else if !self.packages[self.def(d).package as usize].is_std {
                                self.emit(
                                    Diagnostic::error("E2031", "typeck-inherent-impl-foreign")
                                        .arg("ty", self.ty_str(&imp.self_ty))
                                        .span(imp.span),
                                );
                            }
                            self.inherent_impls.entry(s).or_default().push(d)
                        }
                        None => self.emit(Diagnostic::error("E2031", "typeck-inherent-impl-foreign").arg("ty", self.ty_str(&imp.self_ty)).span(imp.span)),
                    }
                }
            }
        }
        // 4.5 宣言に @track_caller がなく、実装のどれかに付いているトレイトのメソッド。
        // そのメソッドとすべての実装は呼出し元の位置を隠れ引数で受け取る（呼出し規約をそろえる。§9.3）
        let drop_trait = self.lang("Drop");
        let mut loc_methods = std::collections::HashSet::new();
        for imp in self.impls.values() {
            let Some(tr) = &imp.trait_ref else { continue };
            if Some(tr.def) == drop_trait {
                continue;
            }
            let Some(td) = self.traits.get(&tr.def) else { continue };
            for (name, item) in &imp.items {
                if !self.def(*item).has_attr("track_caller") {
                    continue;
                }
                if let Some((_, tm)) = td.methods.iter().find(|(n, _)| n == name) {
                    if !self.def(*tm).has_attr("track_caller") {
                        loc_methods.insert(*tm);
                    }
                }
            }
        }
        self.loc_trait_methods = loc_methods;
        // 5. 構造体・列挙型・関数・定数・トレイト
        for i in 0..n {
            let d = DefId(i as u32);
            match self.def(d).kind {
                DefKind::Struct | DefKind::Enum => {
                    let a = self.compute_adt(d);
                    self.adts.insert(d, Rc::new(a));
                }
                DefKind::Fn | DefKind::AssocFn => self.compute_fn_sig(d),
                DefKind::Const | DefKind::Static => {
                    if let DefAst::Const(c) = self.def(d).ast.clone() {
                        if let Some(t) = &c.ty {
                            let scope = self.scope_for(d);
                            let ty = self.lower_ty(&scope, t, &mut Elided::Erased, &mut Holes::Forbid);
                            let ty = match ty.kind() {
                                TyKind::Ref(Region::Erased, m, i) => Ty::mk_ref(Region::Static, *m, i.clone()),
                                _ => ty,
                            };
                            self.const_tys.insert(d, ty);
                        }
                    }
                }
                _ => {}
            }
        }
        // 7. 検査
        self.sigs_done.set(true);
        for (tr, sp) in std::mem::take(&mut *self.dyn_checks.borrow_mut()) {
            self.check_object_safety(tr, sp);
        }
        self.compute_specialization();
        self.fill_impl_const_tys();
        self.compute_assoc_bounds();
        self.check_impls();
        self.check_union_fields();
        self.check_assoc_bounds();
        self.check_attr_names();
        for (k, v) in self.lang.clone() {
            if k == "main" {
                let _ = v;
            }
        }
    }

    fn generics_ast(&self, d: DefId) -> Option<ast::Generics> {
        Some(match &self.def(d).ast {
            DefAst::Fn(f) => f.generics.clone(),
            DefAst::Struct(s) => s.generics.clone(),
            DefAst::Enum(e) => e.generics.clone(),
            DefAst::Trait(t) => t.generics.clone(),
            DefAst::Impl(i) => i.generics.clone(),
            DefAst::TypeAlias(a) => a.generics.clone(),
            _ => return None,
        })
    }

    fn compute_generics(&self, d: DefId) -> Option<Generics> {
        let def = self.def(d);
        let parent = match def.kind {
            DefKind::AssocFn | DefKind::AssocTy | DefKind::Variant | DefKind::Const => def.parent,
            _ => None,
        };
        let parent_count = parent.map(|p| self.generics_count_raw(p)).unwrap_or(0);
        let mut g = Generics { parent, parent_count, params: vec![], has_self: false };
        let mut idx = parent_count as u32;
        if def.kind == DefKind::Trait {
            g.has_self = true;
            g.params.push(GenericParamDef {
                name: "Self".into(),
                index: 0,
                kind: GenericParamKind::Type,
                span: def.span,
                synthetic: false,
                infer_from_body: false,
            });
            idx += 1;
        }
        if def.kind == DefKind::Variant {
            return Some(g);
        }
        let Some(ga) = self.generics_ast(d) else {
            return if parent.is_some() { Some(g) } else { None };
        };
        let mut seen: HashMap<String, Span> = HashMap::new();
        for p in &ga.params {
            if let Some(prev) = seen.insert(p.name.name.clone(), p.name.span) {
                self.emit(
                    Diagnostic::error("E1002", "resolve-duplicate").arg("name", &p.name.name).span(p.name.span).label(prev, "resolve-duplicate.previous"),
                );
            }
            // 型引数の既定値（§8.1）：トレイト・構造体・列挙型・型別名の宣言で、既定値のない引数の後にだけ書ける
            if let ast::GenericParamKind::Type { default: Some(t), .. } = &p.kind {
                let allowed = matches!(def.kind, DefKind::Trait | DefKind::Struct | DefKind::Enum | DefKind::TypeAlias);
                if !allowed {
                    self.emit(Diagnostic::error("E2085", "typeck-param-default-here").span(t.span));
                }
            } else if matches!(p.kind, ast::GenericParamKind::Type { default: None, .. })
                && ga.params.iter().take_while(|q| q.name.span != p.name.span).any(|q| matches!(q.kind, ast::GenericParamKind::Type { default: Some(_), .. }))
            {
                self.emit(Diagnostic::error("E2085", "typeck-param-default-order").arg("name", &p.name.name).span(p.name.span));
            }
            let kind = match &p.kind {
                ast::GenericParamKind::Lifetime => GenericParamKind::Lifetime,
                ast::GenericParamKind::Type { .. } => GenericParamKind::Type,
                ast::GenericParamKind::Const { ty } => {
                    let scope = TyScope { module: def.module, params: vec![], self_ty: None, in_trait: None, in_impl: None, owner: None };
                    GenericParamKind::Const(self.lower_ty(&scope, ty, &mut Elided::Forbid, &mut Holes::Forbid))
                }
            };
            g.params.push(GenericParamDef {
                name: p.name.name.clone(),
                index: idx,
                kind,
                span: p.name.span,
                synthetic: false,
                infer_from_body: false,
            });
            idx += 1;
        }
        Some(g)
    }

    /// impl ヘッダ（Self 型とトレイト）で省略したライフタイムの数。診断は出さない（2. で下ろすときに出す）
    fn count_impl_header_elisions(&self, d: DefId, ast: &ast::ImplDef) -> u32 {
        let before = self.diags.len();
        let scope = self.scope_for(d);
        let n = std::cell::Cell::new(0u32);
        let mut mk = |_: Span| -> Region {
            n.set(n.get() + 1);
            Region::Erased
        };
        let self_ty = self.lower_ty(&scope, &ast.self_ty, &mut Elided::Synth(&mut mk), &mut Holes::Forbid);
        if let Some(tp) = &ast.trait_ {
            let _ = self.lower_trait_path(&scope, tp, self_ty, &mut Elided::Synth(&mut mk), &mut Holes::Forbid);
        }
        self.diags.truncate(before);
        n.get()
    }

    fn generics_count_raw(&self, d: DefId) -> usize {
        // 親のジェネリクス数（この時点では generics 表が埋まりかけのため AST から数える）
        if let Some(g) = self.generics.get(&d) {
            return g.count();
        }
        let def = self.def(d);
        let own = self.generics_ast(d).map(|g| g.params.len()).unwrap_or(0);
        own + if def.kind == DefKind::Trait { 1 } else { 0 }
    }

    fn compute_adt(&mut self, d: DefId) -> AdtDef {
        let scope = self.scope_for(d);
        let def = self.def(d).clone();
        let repr_c = def
            .attr("repr")
            .map(|a| a.args.iter().any(|x| matches!(x, ast::AttrArg::Ident(i) if i.name == "C")))
            .unwrap_or(false);
        let lower_fields = |tcx: &Tcx, data: &ast::VariantData, force_pub: bool| -> (Vec<FieldDef>, CtorKind) {
            let (fs, ck) = match data {
                ast::VariantData::Unit => (vec![], CtorKind::Unit),
                ast::VariantData::Tuple(f) => (f.clone(), CtorKind::Tuple),
                ast::VariantData::Named(f) => (f.clone(), CtorKind::Named),
            };
            let mut seen = HashMap::new();
            let fields = fs
                .iter()
                .map(|f| {
                    if let Some(prev) = seen.insert(f.name.name.clone(), f.name.span) {
                        tcx.emit(
                            Diagnostic::error("E1002", "resolve-duplicate")
                                .arg("name", &f.name.name)
                                .span(f.name.span)
                                .label(prev, "resolve-duplicate.previous"),
                        );
                    }
                    FieldDef {
                        name: f.name.name.clone(),
                        ty: tcx.lower_ty(&scope, &f.ty, &mut Elided::Forbid, &mut Holes::Forbid),
                        is_pub: f.is_pub || force_pub,
                        pkg_only: f.pkg_only && !force_pub,
                        span: f.name.span,
                    }
                })
                .collect();
            (fields, ck)
        };
        match &def.ast {
            DefAst::Struct(s) => {
                let (fields, ctor) = lower_fields(self, &s.data, false);
                AdtDef { def: d, is_enum: false, is_union: s.is_union, variants: vec![VariantDef { def: d, name: def.name.clone(), fields, ctor }], repr_c, discrs: None }
            }
            DefAst::Enum(e) => {
                let mut variants = vec![];
                for v in &e.variants {
                    let vd = self.enum_ns[&d][&v.name.name];
                    let (fields, ctor) = lower_fields(self, &v.data, true);
                    variants.push(VariantDef { def: vd, name: v.name.name.clone(), fields, ctor });
                }
                let discrs = self.enum_discrs(e, repr_c);
                AdtDef { def: d, is_enum: true, is_union: false, variants, repr_c, discrs }
            }
            _ => unreachable!(),
        }
    }

    /// 判別値の明示（§3.4.1）を検査して、各バリアントの値を求める。明示がひとつもなければ None
    fn enum_discrs(&self, e: &ast::EnumDef, repr_c: bool) -> Option<Vec<i64>> {
        let first = e.variants.iter().find_map(|v| v.discr.as_ref())?;
        // フィールドを持つバリアントがあれば明示できない
        if let Some(v) = e.variants.iter().find(|v| !matches!(v.data, ast::VariantData::Unit)) {
            self.emit(Diagnostic::error("E2094", "typeck-discr-with-fields").arg("name", &e.name.name).arg("variant", &v.name.name).span(first.span).label(v.name.span, "typeck-discr-with-fields.label"));
            return None;
        }
        let vals = match ast::enum_discriminants(&e.variants) {
            Ok(v) => v,
            Err((i, sp)) => {
                let v = &e.variants[i];
                if v.discr.is_some() {
                    self.emit(Diagnostic::error("E2095", "typeck-discr-not-const").span(sp).note("typeck-discr-not-const.note"));
                } else {
                    self.emit(Diagnostic::error("E2095", "typeck-discr-overflow").arg("variant", &v.name.name).span(sp));
                }
                return None;
            }
        };
        let mut ok = true;
        let mut seen: HashMap<i64, usize> = HashMap::new();
        for (i, x) in vals.iter().enumerate() {
            if let Some(j) = seen.insert(*x, i) {
                let (a, b) = (&e.variants[j], &e.variants[i]);
                let sp = b.discr.as_ref().map_or(b.name.span, |d| d.span);
                self.emit(
                    Diagnostic::error("E2096", "typeck-discr-duplicate")
                        .arg("value", x.to_string())
                        .arg("a", &a.name.name)
                        .arg("b", &b.name.name)
                        .span(sp)
                        .label(a.name.span, "typeck-discr-duplicate.previous"),
                );
                ok = false;
            }
            // @repr(C) の判別値は C の int（4 バイト）
            if repr_c && i32::try_from(*x).is_err() {
                let v = &e.variants[i];
                let sp = v.discr.as_ref().map_or(v.name.span, |d| d.span);
                self.emit(Diagnostic::error("E2097", "typeck-discr-repr-c").arg("value", x.to_string()).arg("variant", &v.name.name).span(sp));
                ok = false;
            }
        }
        if !ok {
            return None;
        }
        // 値が番号と同じ（0, 1, 2, …）なら、明示のない列挙型と同じに扱う
        if vals.iter().enumerate().all(|(i, x)| *x == i as i64) {
            return None;
        }
        Some(vals)
    }

    fn compute_fn_sig(&mut self, d: DefId) {
        let DefAst::Fn(f) = self.def(d).ast.clone() else { return };
        let def = self.def(d).clone();
        let synth: RefCell<Vec<GenericParamDef>> = RefCell::new(vec![]);
        let base_idx = self.generics.get(&d).map(|g| g.count()).unwrap_or(0) as u32;
        // `impl Trait` を書ける関数か（§8.13）：自由関数と固有 impl のメソッド。トレイトの宣言・実装のメソッドと
        // 外部関数には書けない
        let impl_trait_ok = f.abi.is_none()
            && match def.parent {
                Some(p) => match self.def(p).kind {
                    DefKind::Impl => self.impls[&p].trait_ref.is_none(),
                    DefKind::Trait => false,
                    _ => true,
                },
                None => true,
            };
        // 戻り値の位置の `impl Trait` は、トレイトの宣言と実装のメソッドにも書ける（§8.13.1）
        let ret_impl_ok = impl_trait_ok
            || (f.abi.is_none()
                && def.parent.is_some_and(|p| match self.def(p).kind {
                    DefKind::Impl => true,
                    DefKind::Trait => true,
                    _ => false,
                }));
        // 引数の位置の `impl Trait`：匿名の型引数（番号, 名前, 境界）
        let impl_args: RefCell<Vec<(u32, Rc<str>, Vec<ast::Path>)>> = RefCell::new(vec![]);
        let scope = self.scope_for(d);
        let is_intrinsic = def.has_attr("intrinsic");
        let mut input_regions: Vec<Region> = vec![];
        let mut self_region: Option<Region> = None;
        let mut inputs = vec![];
        let mut input_spans = vec![];
        let mut self_kind = None;
        {
            let mut mk = |span: Span| -> Region {
                let mut synth = synth.borrow_mut();
                let i = base_idx + synth.len() as u32;
                let name = format!("'_{}", synth.len());
                synth.push(GenericParamDef {
                    name,
                    index: i,
                    kind: GenericParamKind::Lifetime,
                    span,
                    synthetic: true,
                    infer_from_body: false,
                });
                Region::Early(i)
            };
            if let Some(sp) = &f.self_param {
                let st = scope.self_ty.clone().unwrap_or_else(|| {
                    self.emit(Diagnostic::error("E1006", "resolve-self-outside-impl").span(sp.span));
                    Ty::error()
                });
                let t = match sp.kind {
                    ast::SelfKind::Value { .. } => {
                        self_kind = Some(SelfKind::Value);
                        st
                    }
                    ast::SelfKind::Box { .. } => {
                        self_kind = Some(SelfKind::Box);
                        match self.lang("Box") {
                            Some(b) => Ty::new(TyKind::Adt(b, vec![GenericArg::Ty(st)].into())),
                            None => Ty::error(),
                        }
                    }
                    ast::SelfKind::Ref | ast::SelfKind::RefMut => {
                        let mut el = Elided::Synth(&mut mk);
                        let r = self.lower_region(&scope, &sp.lifetime, sp.span, &mut el);
                        self_region = Some(r);
                        let m = if sp.kind == ast::SelfKind::Ref { Mutbl::Not } else { Mutbl::Mut };
                        self_kind = Some(if m == Mutbl::Mut { SelfKind::RefMut } else { SelfKind::Ref });
                        Ty::mk_ref(r, m, st)
                    }
                };
                inputs.push(t);
                input_spans.push(sp.span);
            }
            let mut arg_impl = |_: &TyScope, bounds: &[ast::Path], span: Span, _: &mut Elided| -> Ty {
                if !impl_trait_ok {
                    self.emit(Diagnostic::error("E2082", "typeck-impl-trait-position").span(span).note("typeck-impl-trait-position.note"));
                    return Ty::error();
                }
                let mut synth = synth.borrow_mut();
                let i = base_idx + synth.len() as u32;
                let text = bounds.iter().map(|b| self.sm.snippet(b.span).to_string()).collect::<Vec<_>>().join(" + ");
                let name: Rc<str> = format!("impl {}", text).into();
                synth.push(GenericParamDef {
                    name: name.to_string(),
                    index: i,
                    kind: GenericParamKind::Type,
                    span,
                    synthetic: true,
                    infer_from_body: false,
                });
                impl_args.borrow_mut().push((i, name.clone(), bounds.to_vec()));
                Ty::new(TyKind::Param(i, name))
            };
            for p in &f.params {
                let mut el = Elided::Synth(&mut mk);
                let t = self.lower_ty(&scope, &p.ty, &mut el, &mut Holes::Sig(&mut arg_impl));
                inputs.push(t);
                input_spans.push(p.ty.span);
            }
        }
        for t in &inputs {
            collect_regions(t, &mut input_regions);
        }
        input_regions.dedup();
        let distinct: Vec<Region> = {
            let mut v: Vec<Region> = vec![];
            for r in &input_regions {
                if !v.contains(r) && *r != Region::Static {
                    v.push(*r);
                }
            }
            v
        };
        // 戻り値の省略規則
        let is_private_fn = !def.is_pub
            && match def.parent {
                Some(p) => self.def(p).kind == DefKind::Impl && self.impls[&p].trait_ref.is_none(),
                None => true,
            };
        let mut output_err: Option<Span> = None;
        let mut infer_param: Option<u32> = None;
        // 戻り値の位置の `impl Trait`：不透明な型の境界（Self の代入は後で恒等代入にする）
        let ret_opaques: RefCell<Vec<(Vec<Predicate>, Span)>> = RefCell::new(vec![]);
        let output = match &f.ret {
            None => Ty::unit(),
            Some(rt) => {
                let mut out_mk = |span: Span| -> Region {
                    if let Some(r) = self_region {
                        return r;
                    }
                    if distinct.len() == 1 {
                        return distinct[0];
                    }
                    if is_private_fn && !distinct.is_empty() {
                        let i = match infer_param {
                            Some(i) => i,
                            None => {
                                let mut synth = synth.borrow_mut();
                                let i = base_idx + synth.len() as u32;
                                synth.push(GenericParamDef {
                                    name: "'_ret".into(),
                                    index: i,
                                    kind: GenericParamKind::Lifetime,
                                    span,
                                    synthetic: true,
                                    infer_from_body: true,
                                });
                                infer_param = Some(i);
                                i
                            }
                        };
                        return Region::Early(i);
                    }
                    output_err.get_or_insert(span);
                    Region::Erased
                };
                let mut el = Elided::Synth(&mut out_mk);
                let mut ret_impl = |scope: &TyScope, bounds: &[ast::Path], span: Span, el: &mut Elided| -> Ty {
                    if !ret_impl_ok {
                        self.emit(Diagnostic::error("E2082", "typeck-impl-trait-position").span(span).note("typeck-impl-trait-position.note"));
                        return Ty::error();
                    }
                    self.lower_ret_opaque(d, scope, bounds, span, el, &ret_opaques)
                };
                self.lower_ty(&scope, rt, &mut el, &mut Holes::Sig(&mut ret_impl))
            }
        };
        if let Some(span) = output_err {
            let msg = if distinct.is_empty() { "borrowck-missing-lifetime-ret-none" } else { "borrowck-missing-lifetime-ret" };
            let fix = if distinct.is_empty() { "&'static " } else { "&'a " };
            self.emit(
                Diagnostic::error("E3007", msg)
                    .arg("name", &def.name)
                    .span(span)
                    .fix(span, fix, "borrowck-missing-lifetime-ret.fix"),
            );
        }
        let synth = synth.into_inner();
        if !synth.is_empty() {
            let g = self.generics.entry(d).or_default();
            g.params.extend(synth);
        }
        // 引数の位置の `impl Trait` の境界を、匿名の型引数の述語にする
        // 境界の中の `impl Trait`（`impl Iterator[Item = impl Display]`）は、さらに匿名の型引数にする（§8.13）
        let impl_args = impl_args.into_inner();
        if !impl_args.is_empty() {
            let mut extra = vec![];
            let next_idx = std::cell::Cell::new(self.generics.get(&d).map(|g| g.count()).unwrap_or(0) as u32);
            let more: RefCell<Vec<GenericParamDef>> = RefCell::new(vec![]);
            let work = RefCell::new(impl_args);
            let mut w = 0;
            loop {
                let Some((i, name, bounds)) = work.borrow().get(w).cloned() else { break };
                w += 1;
                let pt = Ty::new(TyKind::Param(i, name));
                let mut nested = |_: &TyScope, b: &[ast::Path], span: Span, _: &mut Elided| -> Ty {
                    let i = next_idx.get();
                    next_idx.set(i + 1);
                    let text = b.iter().map(|x| self.sm.snippet(x.span).to_string()).collect::<Vec<_>>().join(" + ");
                    let name: Rc<str> = format!("impl {}", text).into();
                    more.borrow_mut().push(GenericParamDef {
                        name: name.to_string(),
                        index: i,
                        kind: GenericParamKind::Type,
                        span,
                        synthetic: true,
                        infer_from_body: false,
                    });
                    work.borrow_mut().push((i, name.clone(), b.to_vec()));
                    Ty::new(TyKind::Param(i, name))
                };
                for b in &bounds {
                    extra.extend(self.lower_bound_holes(&scope, b, pt.clone(), &mut Elided::Erased, &mut Holes::Sig(&mut nested)));
                }
            }
            let more = more.into_inner();
            if !more.is_empty() {
                self.generics.entry(d).or_default().params.extend(more);
            }
            self.predicates.entry(d).or_default().extend(extra);
        }
        // 戻り値の位置の `impl Trait`：Self の代入を関数の恒等代入にする
        let ret_opaques = ret_opaques.into_inner();
        let output = if ret_opaques.is_empty() {
            output
        } else {
            let mut fix = FixOpaque(d, self.identity_substs(d));
            for (k, (preds, span)) in ret_opaques.into_iter().enumerate() {
                let preds = preds.iter().map(|p| fold_predicate(&mut fix, p)).collect();
                self.opaques.insert((d, k as u32), crate::ctx::OpaqueDef { preds, span });
            }
            fix.fold_ty(&output)
        };
        let mut must_use = def.has_attr("must_use");
        let mut track_caller = def.has_attr("track_caller");
        let mut loc_param = self.loc_trait_methods.contains(&d);
        if let Some(p) = def.parent {
            if let Some(imp) = self.impls.get(&p) {
                if let Some(tr) = &imp.trait_ref {
                    if Some(tr.def) == self.lang("Drop") {
                        // drop は処理系が暗黙に呼ぶので、呼出し元の位置はない（@track_caller は効かない）
                        track_caller = false;
                    }
                    if let Some((_, tm)) = self.traits.get(&tr.def).and_then(|t| t.methods.iter().find(|(n, _)| *n == def.name)) {
                        track_caller |= self.def(*tm).has_attr("track_caller");
                        loc_param |= self.loc_trait_methods.contains(tm);
                        // トレイトの宣言の @must_use は実装のメソッドにも及ぶ
                        must_use |= self.def(*tm).has_attr("must_use");
                    }
                }
            }
        }
        let sig = FnSig {
            inputs,
            output,
            is_unsafe: f.is_unsafe,
            abi_c: f.abi.is_some(),
            variadic: f.variadic,
            self_kind,
            has_body: f.body.is_some(),
            is_intrinsic,
            must_use,
            track_caller,
            loc_param: loc_param || track_caller,
            input_spans,
            output_span: f.ret.as_ref().map(|t| t.span),
        };
        if f.body.is_none() && f.abi.is_none() && !is_intrinsic && def.kind == DefKind::Fn {
            self.emit(Diagnostic::error("E2015", "typeck-fn-without-body").span(f.name.span));
        }
        self.fn_sigs.insert(d, sig);
    }

    /// 境界を順に下ろす。後の境界の中で前の境界の関連型を使えるよう（`I: Iterator, F: FnMut(I.Item)`）、
    /// 1つ下ろすごとに述語の表を更新する
    fn compute_predicates(&mut self, d: DefId) -> Vec<Predicate> {
        let def = self.def(d);
        let mut out = vec![];
        if def.kind == DefKind::Trait {
            out.push(Predicate::Trait(TraitRef { def: d, substs: self.identity_substs(d) }));
        }
        let Some(ga) = self.generics_ast(d) else { return out };
        let scope = self.scope_for(d);
        for p in &ga.params {
            if let ast::GenericParamKind::Type { bounds, .. } = &p.kind {
                let Some(GenericArg::Ty(pt)) = self.scope_param(&scope, &p.name.name) else { continue };
                for b in bounds {
                    out.extend(self.lower_bound(&scope, b, pt.clone()));
                    self.predicates.insert(d, out.clone());
                }
            }
        }
        // where 節：型引数そのものを主語とする述語を先に、`T.Item: …` などを後に処理する
        // （関連型のパスは先に登録した境界から探すため）
        let is_trait = self.def(d).kind == DefKind::Trait;
        let (simple, rest): (Vec<_>, Vec<_>) = ga
            .where_preds
            .iter()
            .filter(|wp| !(is_trait && is_self_ty(&wp.ty)))
            .partition(|wp| matches!(&wp.ty.kind, ast::TypeKind::Path(p) if p.segments.len() == 1));
        // ライフタイムどうしの境界 'b: 'a（§7.8）。関数・メソッド・impl に書ける。
        // 型の定義では、フィールドの型から導かれる関係で足りるので書けない（E3023）
        if !ga.lifetime_preds.is_empty() {
            let on_type = matches!(self.def(d).kind, DefKind::Struct | DefKind::Enum | DefKind::Trait | DefKind::TypeAlias);
            // トレイトの実装のメソッドは、トレイトの宣言にない境界を仮定できない（トレイトを通した呼出しでは検査されないため）
            let in_trait_impl = self.def(d).kind == DefKind::AssocFn
                && self.def(d).parent.map(|p| matches!(&self.def(p).ast, DefAst::Impl(i) if i.trait_.is_some())).unwrap_or(false);
            for lp in &ga.lifetime_preds {
                if on_type {
                    self.emit(Diagnostic::error("E3023", "borrowck-lifetime-bound-on-type").span(lp.span).note("borrowck-lifetime-bound-on-type.note"));
                    continue;
                }
                if in_trait_impl {
                    self.emit(Diagnostic::error("E3023", "borrowck-lifetime-bound-on-impl-method").span(lp.span).note("borrowck-lifetime-bound-on-impl-method.note"));
                    continue;
                }
                let a = self.lower_region(&scope, &Some(lp.lifetime.clone()), lp.span, &mut Elided::Erased);
                for b in &lp.bounds {
                    let r = self.lower_region(&scope, &Some(b.clone()), b.span, &mut Elided::Erased);
                    if a != r && r != Region::Erased && a != Region::Erased {
                        out.push(Predicate::Outlives(a, r));
                    }
                }
            }
            self.predicates.insert(d, out.clone());
        }
        for wp in simple.into_iter().chain(rest) {
            let t = self.lower_ty(&scope, &wp.ty, &mut Elided::Erased, &mut Holes::Forbid);
            if t.is_error() {
                continue;
            }
            for b in &wp.bounds {
                out.extend(self.lower_bound(&scope, b, t.clone()));
                self.predicates.insert(d, out.clone());
            }
        }
        out
    }

    /// トレイト実装の検査：必須メソッドの有無、シグネチャの一致、孤児規則
    /// 2つのトレイト実装が同じ型に当てはまりうるか（一貫性：実装の重なりの禁止）
    fn impls_overlap(&self, a: DefId, b: DefId) -> bool {
        use crate::typeck::infer::InferTables;
        use crate::typeck::traits::{ParamEnv, SelectResult};
        let (Some(ta), Some(tb)) = (&self.impls[&a].trait_ref, &self.impls[&b].trait_ref) else { return false };
        let mut inf = InferTables::default();
        let sa = self.fresh_substs_for(&mut inf, a);
        let sb = self.fresh_substs_for(&mut inf, b);
        let ra = subst_substs(&ta.substs, &sa);
        let rb = subst_substs(&tb.substs, &sb);
        if inf.unify_substs(&ra, &rb).is_err() {
            return false;
        }
        // 長さの式どうし（`[N + 1]T` と `[2 * M]T` など）：解き直して矛盾すれば重ならない。
        // 決まらない等式が残るときは重なりうるとみなす
        if inf.settle_consts_from(0).is_err() {
            return false;
        }
        // 型が一致しても、どちらかの境界が満たされないことが分かれば重ならない
        for (imp, s) in [(a, &sa), (b, &sb)] {
            for p in self.param_env(imp).preds {
                let tr = TraitRef { def: p.def, substs: subst_substs(&p.substs, s) };
                if matches!(self.select(&mut inf, &ParamEnv::default(), &tr), SelectResult::NoImpl) {
                    return false;
                }
            }
        }
        true
    }

    /// impl `b` が impl `a` を特殊化するか：`b` の対象（トレイト参照）が `a` の対象の具体化で、
    /// `b` の境界の下で `a` の境界が満たされる（§8.6.1）
    fn specializes(&self, b: DefId, a: DefId) -> bool {
        use crate::typeck::infer::InferTables;
        use crate::typeck::traits::SelectResult;
        let (Some(ta), Some(tb)) = (&self.impls[&a].trait_ref, &self.impls[&b].trait_ref) else { return false };
        if ta.def != tb.def {
            return false;
        }
        let mut inf = InferTables::default();
        let sa = self.fresh_substs_for(&mut inf, a);
        let ra = crate::ty::erase_regions_substs(&subst_substs(&ta.substs, &sa));
        let rb = crate::ty::erase_regions_substs(&tb.substs);
        if inf.unify_substs(&ra, &rb).is_err() {
            return false;
        }
        // 長さの式が b の引数から決まらなければ、具体化とは言えない
        if !matches!(inf.settle_consts_from(0), Ok(false)) {
            return false;
        }
        let env_b = self.param_env(b);
        for p in self.param_env(a).preds {
            let tr = TraitRef { def: p.def, substs: subst_substs(&p.substs, &sa) };
            if !matches!(self.select(&mut inf, &env_b, &tr), SelectResult::Ok(_)) {
                return false;
            }
        }
        true
    }

    /// 重なる impl の組のうち、一方が他方を厳密に特殊化するものを記録する（直近の親を選ぶ）
    pub(crate) fn compute_specialization(&mut self) {
        let mut parent: HashMap<DefId, DefId> = HashMap::new();
        let mut trs: Vec<&DefId> = self.trait_impls.keys().collect();
        trs.sort();
        for tr in trs {
            // 組込みの意味を持つトレイトは特殊化できない
            if ["Copy", "Send", "Share", "Drop", "Sized"].iter().any(|l| self.is_lang(*tr, l)) {
                continue;
            }
            let mut imps = self.trait_impls[tr].clone();
            imps.sort();
            for &b in &imps {
                // b が厳密に特殊化する impl のうち、最も具体的なもの
                // 親は `default` の項目を持つ impl に限る（持たなければ特殊化の意図がないので、重なりの誤り）
                let ups: Vec<DefId> = imps
                    .iter()
                    .copied()
                    .filter(|&a| a != b && self.impls[&a].items.values().any(|m| self.def(*m).has_attr("default")))
                    .filter(|&a| self.specializes(b, a) && !self.specializes(a, b))
                    .collect();
                let best = ups.iter().copied().find(|&a| ups.iter().all(|&o| o == a || self.specializes(a, o)));
                if let Some(a) = best.or_else(|| ups.first().copied()) {
                    parent.insert(b, a);
                }
            }
        }
        self.spec_parent = parent;
    }

    /// `b` の祖先（特殊化の親をたどったもの）に `a` があるか
    pub fn spec_ancestor(&self, b: DefId, a: DefId) -> bool {
        let mut cur = b;
        for _ in 0..64 {
            match self.spec_parent.get(&cur) {
                Some(&p) if p == a => return true,
                Some(&p) => cur = p,
                None => return false,
            }
        }
        false
    }

    /// 特殊化する impl の検査：上書きする項目は親で `default`、関連型・関連定数は上書きできない、
    /// 対象がライフタイムに依存しない（§8.6.1）
    fn check_specializing_impl(&self, imp: DefId) {
        let id = &self.impls[&imp];
        let tr = id.trait_ref.as_ref().unwrap();
        for (name, it) in &id.items {
            let it = *it;
            if self.def(it).kind != DefKind::AssocFn {
                self.emit(Diagnostic::error("E2079", "typeck-specialize-assoc-item").arg("name", name).span(self.def(it).span));
                continue;
            }
            // 親から祖先へ、その名前を定義する最初の impl の項目が default でなければならない
            let mut cur = self.spec_parent.get(&imp).copied();
            let mut found = None;
            while let Some(p) = cur {
                if let Some(&pm) = self.impls[&p].items.get(name) {
                    found = Some(pm);
                    break;
                }
                cur = self.spec_parent.get(&p).copied();
            }
            if !found.map(|pm| self.def(pm).has_attr("default")).unwrap_or(false) {
                let mut d = Diagnostic::error("E2078", "typeck-specialize-non-default")
                    .arg("name", name)
                    .arg("trait", self.def_name(tr.def))
                    .span(self.def(it).span)
                    .note("typeck-specialize-non-default.note");
                if let Some(pm) = found {
                    d = d.label(self.def(pm).span, "typeck-specialize-non-default.parent");
                }
                self.emit(d);
            }
        }
        // 単相化では領域を消すため、ライフタイムで選び分ける特殊化は書けない
        let mut seen = std::collections::HashSet::new();
        let mut bad = false;
        let mut check_region = |r: &Region| match r {
            Region::Static => bad = true,
            Region::Early(i) => {
                if !seen.insert(*i) {
                    bad = true
                }
            }
            _ => {}
        };
        for g in tr.substs.iter() {
            match g {
                GenericArg::Region(r) => check_region(r),
                GenericArg::Ty(t) => t.walk(&mut |x| match x.kind() {
                    TyKind::Ref(r, ..) => check_region(r),
                    TyKind::Adt(_, s) | TyKind::Projection(_, s, _) => {
                        for a in s.iter() {
                            if let GenericArg::Region(r) = a {
                                check_region(r)
                            }
                        }
                    }
                    TyKind::Dyn(.., r) => check_region(r),
                    _ => {}
                }),
                _ => {}
            }
        }
        if self.all_predicates(imp).iter().any(|p| matches!(p, Predicate::Outlives(..) | Predicate::TypeOutlives(..))) {
            bad = true;
        }
        if bad {
            self.emit(Diagnostic::error("E2080", "typeck-specialize-lifetime").span(id.span).note("typeck-specialize-lifetime.note"));
        }
    }

    /// 未知の属性（§3.1）：言語が定める属性名でなければ警告し、近い名前を示す
    fn check_attr_names(&self) {
        const KNOWN: &[&str] = &[
            "align", "app", "bench", "cfg", "default", "derive", "export", "global_allocator", "intrinsic", "lang", "must_use",
            "operation", "panic_handler", "permission", "property", "repr", "section", "should_panic", "test", "track_caller",
        ];
        let mut seen = std::collections::HashSet::new();
        for def in &self.defs {
            for a in &def.attrs {
                let n = a.name.name.as_str();
                // @nonnull は標準ライブラリの中だけで使う（ポインタが null にならないことを表す。§15.1.4）
                let std_only = (n == "nonnull" || n == "implement_one_of") && self.packages[def.package as usize].is_std;
                if KNOWN.contains(&n) || std_only || !seen.insert(a.span) {
                    continue;
                }
                let mut d = Diagnostic::warning("W0006", "resolve-unknown-attr").arg("name", n).span(a.name.span);
                if let Some(h) = crate::resolve::best_match(n, KNOWN.iter().copied()) {
                    d = d.arg("suggestion", &h).fix(a.name.span, &h, "resolve-did-you-mean");
                }
                self.emit(d);
            }
        }
    }

    /// トレイトの関連型の境界 `type IntoIter: Iterator[Item = Self.Item]`（§8.4）を述語にする
    fn compute_assoc_bounds(&mut self) {
        let mut out = vec![];
        for (tr, td) in &self.traits {
            for (_, ad) in &td.assoc_tys {
                let DefAst::TypeAlias(a) = &self.def(*ad).ast else { continue };
                if a.bounds.is_empty() {
                    continue;
                }
                // ジェネリックな関連型の境界は自身の引数も使える（§8.4.2）
                let _ = tr;
                let scope = self.scope_for(*ad);
                let proj = Ty::new(TyKind::Projection(*tr, self.identity_substs(*ad), *ad));
                let mut preds = vec![];
                for b in &a.bounds {
                    preds.extend(self.lower_bound(&scope, b, proj.clone()));
                }
                out.push((*ad, preds));
            }
        }
        for (ad, preds) in out {
            self.assoc_bounds.insert(ad, preds);
        }
    }

    /// 実装の関連型がトレイトの関連型の境界を満たすか（§8.4）
    fn check_assoc_bounds(&self) {
        use crate::typeck::infer::InferTables;
        use crate::typeck::traits::SelectResult;
        let mut imps: Vec<DefId> = self.impls.keys().copied().collect();
        imps.sort();
        for imp in imps {
            let id = &self.impls[&imp];
            let Some(trf) = &id.trait_ref else { continue };
            let Some(td) = self.traits.get(&trf.def) else { continue };
            for (name, ad) in &td.assoc_tys {
                let (Some(bs), Some(at)) = (self.assoc_bounds.get(ad), id.assoc_tys.get(name)) else { continue };
                if at.has_error() {
                    continue;
                }
                // ジェネリックな関連型（§8.4.2）：トレイト側の自身の引数を、実装側の自身の引数（impl の引数の後ろ）に対応させる。
                // 実装側の関連型の where 節も前提にする
                let iad = id.items.get(name).copied();
                let env = self.param_env(iad.unwrap_or(imp));
                let mut ext: Vec<GenericArg> = trf.substs.iter().cloned().collect();
                if let Some(iad) = iad {
                    let n_imp = self.all_generic_params(imp).len();
                    ext.extend(self.identity_substs(iad).iter().skip(n_imp).cloned());
                }
                let ext: Substs = ext.into();
                let span = self.impl_item_span(imp, name).unwrap_or(id.span);
                let mut unmet = false;
                for p in bs {
                    let mut inf = InferTables::default();
                    // 主語の射影を実装の型に置き換える
                    let fix = |s: &Substs| -> Substs {
                        let mut v = subst_substs(s, &ext).to_vec();
                        v[0] = GenericArg::Ty(at.clone());
                        v.into()
                    };
                    match p {
                        Predicate::Trait(b) => {
                            let goal = TraitRef { def: b.def, substs: fix(&b.substs) };
                            if !matches!(self.select(&mut inf, &env, &goal), SelectResult::Ok(_) | SelectResult::Ambiguous) {
                                unmet = true;
                                self.emit(
                                    Diagnostic::error("E2088", "typeck-assoc-bound-unmet")
                                        .arg("name", name)
                                        .arg("ty", self.ty_str(at))
                                        .arg("bound", self.def_name(b.def))
                                        .span(span),
                                );
                            }
                        }
                        Predicate::Projection(b, a, t) if !unmet => {
                            let goal = TraitRef { def: b.def, substs: fix(&b.substs) };
                            let want = self.normalize(&mut inf, &env, &subst(t, &ext));
                            let got = self.normalize(&mut inf, &env, &Ty::new(TyKind::Projection(goal.def, goal.substs.clone(), *a)));
                            if inf.unify(&erase_regions(&want), &erase_regions(&got)).is_err() {
                                self.emit(
                                    Diagnostic::error("E2088", "typeck-assoc-bound-proj")
                                        .arg("name", name)
                                        .arg("assoc", &self.def(*a).name)
                                        .arg("expected", self.ty_str(&inf.resolve(&want)))
                                        .arg("found", self.ty_str(&inf.resolve(&got)))
                                        .span(span),
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    fn impl_item_span(&self, imp: DefId, name: &str) -> Option<Span> {
        let DefAst::Impl(i) = &self.def(imp).ast else { return None };
        i.items.iter().find_map(|it| match &it.kind {
            ast::ItemKind::TypeAlias(a) if a.name.name == name => Some(a.name.span),
            _ => None,
        })
    }

    /// トレイトの実装の関連定数で型を省いたものは、トレイトの宣言の型にする（§8.4.1）
    fn fill_impl_const_tys(&mut self) {
        let mut fill = vec![];
        for (imp, id) in &self.impls {
            let Some(tr) = &id.trait_ref else { continue };
            let Some(td) = self.traits.get(&tr.def) else { continue };
            for (name, c) in &td.consts {
                let Some(ic) = id.items.get(name) else { continue };
                if self.def(*ic).kind != DefKind::Const || self.const_tys.contains_key(ic) {
                    continue;
                }
                if let Some(t) = self.const_tys.get(c) {
                    fill.push((*ic, subst(t, &tr.substs)));
                }
            }
            let _ = imp;
        }
        for (ic, t) in fill {
            self.const_tys.insert(ic, t);
        }
    }

    /// 共用体（§3.4a）のフィールドは Copy か ManuallyDrop[T] でなければならない（共用体は中身を解放しない）。
    /// 共用体に Drop は実装できない
    fn check_union_fields(&self) {
        let mut ids: Vec<DefId> = self.adts.iter().filter(|(_, a)| a.is_union).map(|(d, _)| *d).collect();
        ids.sort();
        for d in ids {
            let a = self.adts[&d].clone();
            let env = self.param_env(d);
            for f in &a.variants[0].fields {
                let manual = matches!(f.ty.kind(), TyKind::Adt(m, _) if self.is_lang(*m, "ManuallyDrop"));
                if !manual && !self.is_copy(&env, &f.ty) {
                    self.emit(Diagnostic::error("E2093", "typeck-union-field-drop").arg("name", &f.name).arg("ty", self.ty_str(&f.ty)).span(f.span).note("typeck-union-field-drop.note"));
                }
            }
            if let Some(imp) = self.drop_impl_of(d) {
                self.emit(Diagnostic::error("E2093", "typeck-union-drop-impl").arg("ty", self.def_name(d)).span(self.def(imp).span));
            }
        }
    }

    fn check_impls(&self) {
        // `default fn` はトレイトの impl の中にだけ書ける
        for (i, d) in self.defs.iter().enumerate() {
            if matches!(d.kind, DefKind::Fn | DefKind::AssocFn) && d.has_attr("default") {
                let in_trait_impl = d.parent.and_then(|p| self.impls.get(&p)).map(|x| x.trait_ref.is_some()).unwrap_or(false);
                if !in_trait_impl {
                    let _ = i;
                    self.emit(Diagnostic::error("E2081", "typeck-default-outside-impl").span(d.span));
                }
            }
        }
        // unsafe impl は unsafe trait（Send・Share など）の実装にだけ書き、unsafe trait の実装には必須（§11.1）
        let mut ids: Vec<&DefId> = self.impls.keys().collect();
        ids.sort();
        for d in ids {
            let id = &self.impls[d];
            let tr_unsafe = id.trait_ref.as_ref().map(|t| {
                self.traits
                    .get(&t.def)
                    .map(|x| x.is_unsafe)
                    .unwrap_or(false)
            });
            let bad = match tr_unsafe {
                None => id.is_unsafe,
                Some(u) => u != id.is_unsafe,
            };
            if bad {
                let name = id
                    .trait_ref
                    .as_ref()
                    .map(|t| self.def_name(t.def))
                    .unwrap_or_default();
                let d = if id.trait_ref.is_none() {
                    Diagnostic::error("E2067", "typeck-unsafe-inherent-impl")
                } else if id.is_unsafe {
                    Diagnostic::error("E2067", "typeck-unsafe-impl-safe-trait")
                } else {
                    Diagnostic::error("E2067", "typeck-safe-impl-unsafe-trait")
                };
                self.emit(d.arg("trait", name).span(id.span));
            }
            // Sized は組込みでだけ実装される（§4.14）
            if id.trait_ref.as_ref().map_or(false, |t| self.is_lang(t.def, "Sized")) {
                self.emit(Diagnostic::error("E2102", "typeck-impl-sized").span(id.span));
            }
        }
        // comptime 引数は impl の対象の型（とトレイトの引数）から決まらなければならない。
        // `[N + 1]T` の N は決まるが、`[N * M]T` の N・M は長さが分かっても決まらない
        let mut ids: Vec<&DefId> = self.impls.keys().collect();
        ids.sort();
        for d in ids {
            let id = &self.impls[d];
            let cparams: Vec<_> = self
                .all_generic_params(*d)
                .iter()
                .filter(|p| matches!(p.kind, GenericParamKind::Const(_)))
                .map(|p| (p.index, p.name.clone()))
                .collect();
            if cparams.is_empty() {
                continue;
            }
            let mut consts: Vec<Const> = vec![];
            let mut tys = vec![id.self_ty.clone()];
            if let Some(tr) = &id.trait_ref {
                for g in tr.substs.iter() {
                    match g {
                        GenericArg::Ty(t) => tys.push(t.clone()),
                        GenericArg::Const(c) => consts.push(c.clone()),
                        _ => {}
                    }
                }
            }
            for t in &tys {
                t.walk(&mut |x| match x.kind() {
                    TyKind::Array(_, c) => consts.push(c.clone()),
                    TyKind::Adt(_, s) | TyKind::Projection(_, s, _) | TyKind::Dyn(_, s, _, ..) => {
                        for g in s.iter() {
                            if let GenericArg::Const(c) = g {
                                consts.push(c.clone());
                            }
                        }
                    }
                    _ => {}
                });
            }
            let mut det = std::collections::HashSet::new();
            loop {
                let n = det.len();
                for c in &consts {
                    if let Some(i) = c.determines_param(&det) {
                        det.insert(i);
                    }
                }
                if det.len() == n {
                    break;
                }
            }
            let missing: Vec<String> = cparams.into_iter().filter(|(i, _)| !det.contains(i)).map(|(_, n)| format!("`{}`", n)).collect();
            if !missing.is_empty() {
                let name = missing.join(", ");
                {
                    self.emit(
                        Diagnostic::error("E2074", "typeck-unconstrained-comptime-param")
                            .arg("name", name)
                            .arg("ty", self.ty_str(&id.self_ty))
                            .span(id.span)
                            .note("typeck-unconstrained-comptime-param.note"),
                    );
                }
            }
        }
        // 型を解決できなかった（誤りを報告済みの）impl は重なりを調べない。誤りの型はどの型とも単一化するので、
        // 「衝突する実装」（E2052）が余分に出てしまう
        let has_err = |imp: &DefId| {
            self.impls.get(imp).map_or(false, |d| {
                d.self_ty.has_error() || d.trait_ref.as_ref().map_or(false, |t| t.substs.iter().any(|g| matches!(g, GenericArg::Ty(t) if t.has_error())))
            })
        };
        for (tr, imps) in &self.trait_impls {
            for (i, a) in imps.iter().enumerate() {
                if has_err(a) {
                    continue;
                }
                for b in &imps[i + 1..] {
                    if has_err(b) {
                        continue;
                    }
                    // 一方が他方を特殊化するなら重なってよい（§8.6.1）
                    if self.spec_ancestor(*a, *b) || self.spec_ancestor(*b, *a) {
                        continue;
                    }
                    if self.impls_overlap(*a, *b) {
                        let ib = &self.impls[b];
                        let mut d = Diagnostic::error("E2052", "typeck-overlapping-impls")
                            .arg("trait", self.def_name(*tr))
                            .arg("ty", self.ty_str(&ib.self_ty))
                            .span(ib.span)
                            .label(self.impls[a].span, "typeck-overlapping-impls.first");
                        if self.specializes(*a, *b) != self.specializes(*b, *a) {
                            d = d.note("typeck-overlapping-impls.specialize");
                        }
                        self.emit(d);
                    }
                }
            }
            let td = &self.traits[tr];
            if self.fn_trait_kind(*tr).is_some() {
                for imp in imps {
                    self.emit(Diagnostic::error("E2057", "typeck-fn-trait-impl").span(self.impls[imp].span));
                }
                continue;
            }
            for imp in imps {
                let id = &self.impls[imp];
                let trait_ref = id.trait_ref.as_ref().unwrap();
                // 孤児規則：トレイトか型の少なくとも一方が同じパッケージ
                let pkg = self.def(*imp).package;
                let trait_local = self.def(*tr).package == pkg;
                // Self か、トレイトの型引数（`impl Mul[V2] for f64` の V2。§8.7）のどれかが同じパッケージの型
                let is_local = |t: &Ty| match t.kind() {
                    TyKind::Adt(a, _) => self.def(*a).package == pkg,
                    TyKind::Ref(_, _, t) => matches!(t.kind(), TyKind::Adt(a, _) if self.def(*a).package == pkg),
                    _ => false,
                };
                let ty_local = is_local(&id.self_ty) || trait_ref.substs.iter().skip(1).any(|a| matches!(a, GenericArg::Ty(t) if is_local(t)));
                if !trait_local && !ty_local {
                    self.emit(
                        Diagnostic::error("E2032", "typeck-orphan-impl")
                            .arg("trait", self.def_name(*tr))
                            .arg("ty", self.ty_str(&id.self_ty))
                            .span(id.span)
                            .note("typeck-orphan-impl.note"),
                    );
                }
                let specializes = self.spec_parent.contains_key(imp);
                if specializes {
                    self.check_specializing_impl(*imp);
                }
                for (name, m) in &td.methods {
                    match id.items.get(name) {
                        None if specializes => {}
                        Some(im) => self.check_method_compat(*im, *m, trait_ref, &id.self_ty),
                        None => {
                            let has_default = matches!(&self.def(*m).ast, DefAst::Fn(f) if f.body.is_some());
                            if !has_default {
                                self.emit(
                                    Diagnostic::error("E2033", "typeck-missing-trait-item")
                                        .arg("name", name)
                                        .arg("trait", self.def_name(*tr))
                                        .span(id.span),
                                );
                            }
                        }
                    }
                }
                // `@implement_one_of("a", "b")`（標準ライブラリのトレイト）：互いの既定の実装で呼び合うメソッドのうち、
                // 少なくとも1つは実装しなければならない（Extend の extend・extend_one。§13.7）
                if !specializes {
                    if let Some(a) = self.def(*tr).attr("implement_one_of") {
                        let names: Vec<String> = a.args.iter().filter_map(|x| if let ast::AttrArg::Str(v, _) = x { Some(v.clone()) } else { None }).collect();
                        if !names.is_empty() && !names.iter().any(|n| id.items.contains_key(n.as_str())) {
                            let list = names.iter().map(|n| format!("`{}`", n)).collect::<Vec<_>>().join(", ");
                            self.emit(
                                Diagnostic::error("E2033", "typeck-missing-one-of")
                                    .arg("names", &list)
                                    .arg("trait", self.def_name(*tr))
                                    .span(id.span),
                            );
                        }
                    }
                }
                // 関連定数（§8.4.1）：既定値のないものは定義が必要。型はトレイトの宣言と同じ
                for (name, c) in &td.consts {
                    match id.items.get(name) {
                        Some(ic) if self.def(*ic).kind == DefKind::Const => {
                            if let (Some(it), Some(tt)) = (self.const_tys.get(ic), self.const_tys.get(c)) {
                                let want = erase_regions(&subst(tt, &trait_ref.substs));
                                let got = erase_regions(it);
                                if want != got && !want.has_error() && !got.has_error() {
                                    self.emit(
                                        Diagnostic::error("E2035", "typeck-impl-const-ty-mismatch")
                                            .arg("name", name)
                                            .arg("expected", self.ty_str(&want))
                                            .arg("found", self.ty_str(&got))
                                            .span(self.def(*ic).span)
                                            .label(self.def(*c).span, "typeck-impl-sig-mismatch.trait"),
                                    );
                                }
                            }
                        }
                        _ if specializes => {}
                        _ => {
                            let has_default = matches!(&self.def(*c).ast, DefAst::Const(k) if k.has_value);
                            if !has_default {
                                self.emit(
                                    Diagnostic::error("E2033", "typeck-missing-trait-item")
                                        .arg("name", name)
                                        .arg("trait", self.def_name(*tr))
                                        .span(id.span),
                                );
                            }
                        }
                    }
                }
                // ジェネリックな関連型（§8.4.2）：実装の関連型の引数はトレイトの宣言と同じ数・種類でなければならない
                for (name, tad) in &td.assoc_tys {
                    let Some(iad) = id.items.get(name).copied() else { continue };
                    if self.def(iad).kind != DefKind::AssocTy {
                        continue;
                    }
                    let own = |d: DefId| -> Vec<bool> {
                        let parent = self.def(d).parent.map(|p| self.all_generic_params(p).len()).unwrap_or(0);
                        self.all_generic_params(d).iter().filter(|p| p.index as usize >= parent).map(|p| p.kind == GenericParamKind::Lifetime).collect()
                    };
                    let (want, got) = (own(*tad), own(iad));
                    if want != got {
                        let lt = |v: &[bool]| v.iter().filter(|x| **x).count().to_string();
                        let ty = |v: &[bool]| v.iter().filter(|x| !**x).count().to_string();
                        self.emit(
                            Diagnostic::error("E2090", "typeck-impl-assoc-generics")
                                .arg("name", name)
                                .arg("elt", lt(&want))
                                .arg("ety", ty(&want))
                                .arg("flt", lt(&got))
                                .arg("fty", ty(&got))
                                .span(self.impl_item_span(*imp, name).unwrap_or(id.span)),
                        );
                    }
                }
                for (name, _) in &td.assoc_tys {
                    if !id.assoc_tys.contains_key(name) && !specializes {
                        self.emit(
                            Diagnostic::error("E2033", "typeck-missing-trait-item")
                                .arg("name", name)
                                .arg("trait", self.def_name(*tr))
                                .span(id.span),
                        );
                    }
                }
                for (name, it) in &id.items {
                    let known = td.methods.iter().any(|(n, _)| n == name) || td.assoc_tys.iter().any(|(n, _)| n == name) || td.consts.iter().any(|(n, _)| n == name);
                    if !known {
                        self.emit(
                            Diagnostic::error("E2034", "typeck-not-member-of-trait")
                                .arg("name", name)
                                .arg("trait", self.def_name(*tr))
                                .span(self.def(*it).span),
                        );
                    }
                }
            }
        }
    }

    fn check_method_compat(&self, imp_m: DefId, tr_m: DefId, trait_ref: &TraitRef, _self_ty: &Ty) {
        let (Some(isig), Some(tsig)) = (self.fn_sigs.get(&imp_m), self.fn_sigs.get(&tr_m)) else { return };
        if isig.inputs.len() != tsig.inputs.len() || isig.self_kind != tsig.self_kind {
            self.emit(
                Diagnostic::error("E2035", "typeck-impl-sig-mismatch")
                    .arg("name", &self.def(imp_m).name)
                    .span(self.def(imp_m).span)
                    .label(self.def(tr_m).span, "typeck-impl-sig-mismatch.trait"),
            );
            return;
        }
        // トレイト側のシグネチャを impl の型で具体化して比較する
        let mut substs: Vec<GenericArg> = trait_ref.substs.to_vec();
        let ig = self.all_generic_params(imp_m);
        let tg = self.generics_of(tr_m);
        let imp_own: Vec<&GenericParamDef> = ig.iter().filter(|p| !p.synthetic).skip(self.generics_of(imp_m).parent_count).collect();
        for (k, p) in tg.params.iter().enumerate() {
            substs.push(match &p.kind {
                GenericParamKind::Lifetime => GenericArg::Region(Region::Erased),
                GenericParamKind::Type => match imp_own.get(k) {
                    Some(ip) => GenericArg::Ty(Ty::new(TyKind::Param(ip.index, ip.name.as_str().into()))),
                    None => GenericArg::Ty(Ty::error()),
                },
                GenericParamKind::Const(_) => GenericArg::Const(Const::Error),
            });
        }
        let env = self.param_env(imp_m);
        let mut inf = crate::typeck::infer::InferTables::default();
        // 戻り値の `impl Trait`（§8.13.1）：トレイト側の不透明な型の位置は、実装の型（具体的な型か、
        // 実装自身の `impl Trait`）が何であってもよい。その型がトレイト側の境界を満たすかを調べる
        if self.has_own_opaque(&tsig.output, tr_m) {
            self.check_rpitit_output(imp_m, tr_m, &isig.output, &tsig.output, &substs, &env);
            for (a, b) in isig.inputs.iter().zip(&tsig.inputs) {
                let expected = self.normalize(&mut inf, &env, &erase_regions(&subst(b, &substs)));
                let got = self.normalize(&mut inf, &env, &erase_regions(a));
                if expected != got && !expected.has_error() && !got.has_error() && !matches!(expected.kind(), TyKind::Projection(..)) {
                    self.emit(
                        Diagnostic::error("E2035", "typeck-impl-sig-mismatch")
                            .arg("name", &self.def(imp_m).name)
                            .arg("expected", self.ty_str(&expected))
                            .arg("found", self.ty_str(&got))
                            .span(self.def(imp_m).span)
                            .label(self.def(tr_m).span, "typeck-impl-sig-mismatch.trait"),
                    );
                    return;
                }
            }
            return;
        }
        for (a, b) in isig.inputs.iter().zip(&tsig.inputs).chain(std::iter::once((&isig.output, &tsig.output))) {
            let expected = erase_regions(&subst(b, &substs));
            let expected = self.normalize(&mut inf, &env, &expected);
            let got = erase_regions(a);
            let got = self.normalize(&mut inf, &env, &got);
            if expected != got && !expected.has_error() && !got.has_error() && !matches!(expected.kind(), TyKind::Projection(..)) {
                self.emit(
                    Diagnostic::error("E2035", "typeck-impl-sig-mismatch")
                        .arg("name", &self.def(imp_m).name)
                        .arg("expected", self.ty_str(&expected))
                        .arg("found", self.ty_str(&got))
                        .span(self.def(imp_m).span)
                        .label(self.def(tr_m).span, "typeck-impl-sig-mismatch.trait"),
                );
                return;
            }
        }
    }
}

impl Tcx {
    /// 型の中に、関数 f 自身の不透明な型（`Opaque(f, …)`）があるか
    pub fn has_own_opaque(&self, t: &Ty, f: DefId) -> bool {
        let mut has = false;
        t.walk(&mut |x| has |= matches!(x.kind(), TyKind::Opaque(d, _, _) if *d == f));
        has
    }

    /// トレイトのメソッド f の戻り値の型 `tout`（代入 `substs` 済みにする）の不透明な型 `Opaque(f, k, _)` を推論変数に
    /// 置き換えて、実際の戻り値の型 `actual` と単一化する。成功すれば、k ごとに対応する実際の型
    pub fn match_trait_opaques(&self, f: DefId, tout: &Ty, substs: &Substs, actual: &Ty) -> Option<Vec<(u32, Ty)>> {
        self.match_opaques_in(f, &subst(tout, substs), actual)
    }

    /// 代入済みの型 `pat` の中の `Opaque(f, k, _)` を推論変数にして `actual` と単一化する
    pub fn match_opaques_in(&self, f: DefId, pat: &Ty, actual: &Ty) -> Option<Vec<(u32, Ty)>> {
        let mut inf = crate::typeck::infer::InferTables::default();
        let mut vars: Vec<(u32, Ty)> = vec![];
        struct Rep<'a>(DefId, &'a mut crate::typeck::infer::InferTables, &'a mut Vec<(u32, Ty)>);
        impl TyFolder for Rep<'_> {
            fn fold_ty(&mut self, t: &Ty) -> Ty {
                if let TyKind::Opaque(d, k, _) = t.kind() {
                    if *d == self.0 {
                        if let Some((_, v)) = self.2.iter().find(|(i, _)| i == k) {
                            return v.clone();
                        }
                        let v = self.1.new_var();
                        self.2.push((*k, v.clone()));
                        return v;
                    }
                }
                self.super_fold_ty(t)
            }
        }
        let pat = erase_regions(&Rep(f, &mut inf, &mut vars).fold_ty(pat));
        inf.unify(&pat, &erase_regions(actual)).ok()?;
        Some(vars.into_iter().map(|(k, v)| (k, inf.resolve(&v))).collect())
    }

    /// 実装のメソッドの戻り値の型が、トレイト側の `impl Trait` の境界を満たすか（§8.13.1）
    fn check_rpitit_output(&self, imp_m: DefId, tr_m: DefId, iout: &Ty, tout: &Ty, substs: &[GenericArg], env: &crate::typeck::traits::ParamEnv) {
        let substs: Substs = substs.to_vec().into();
        let Some(pairs) = self.match_trait_opaques(tr_m, tout, &substs, iout) else {
            let expected = erase_regions(&subst(tout, &substs));
            self.emit(
                Diagnostic::error("E2035", "typeck-impl-sig-mismatch")
                    .arg("name", &self.def(imp_m).name)
                    .arg("expected", self.ty_str(&expected))
                    .arg("found", self.ty_str(&erase_regions(iout)))
                    .span(self.def(imp_m).span)
                    .label(self.def(tr_m).span, "typeck-impl-sig-mismatch.trait"),
            );
            return;
        };
        // 入れ子の `impl Trait`（`Item = impl Display`）は、外側の境界を確かめるときに実装の型と突き合わせて加える
        let mut pairs = pairs;
        let mut w = 0;
        while w < pairs.len() {
            let (k, got) = pairs[w].clone();
            w += 1;
            if got.has_error() || got.has_infer() {
                continue;
            }
            let Some(od) = self.opaques.get(&(tr_m, k)) else { continue };
            for p in &od.preds {
                // 境界の Self（不透明な型自身）と対応の分かった不透明な型を実装の型に、トレイトとメソッドの型引数を実装の側の型に置き換える
                let known = pairs.clone();
                let fix = |t: &Ty| -> Ty {
                    let mut t = subst(t, &substs);
                    for (j, g) in &known {
                        t = replace_opaque(&t, tr_m, *j, g);
                    }
                    erase_regions(&t)
                };
                let fix_tr = |tr: &TraitRef| TraitRef { def: tr.def, substs: tr.substs.iter().map(|a| match a { GenericArg::Ty(t) => GenericArg::Ty(fix(t)), GenericArg::Region(_) => GenericArg::Region(Region::Erased), x => x.clone() }).collect::<Vec<_>>().into() };
                let p = match p {
                    Predicate::Trait(tr) => Predicate::Trait(fix_tr(tr)),
                    Predicate::Projection(tr, a, t) => Predicate::Projection(fix_tr(tr), *a, fix(t)),
                    x => x.clone(),
                };
                let mut inf = crate::typeck::infer::InferTables::default();
                let ok = match &p {
                    Predicate::Trait(tr) => {
                        // まだ対応の分からない入れ子の不透明な型（`impl Fn(i32) -> impl Display` の戻り値。Fn の戻り値は
                        // 関連型でなくトレイトの引数）は推論変数に置き、選んだ実装（実装の側の不透明な型の境界）から求める
                        let mut left: Vec<u32> = vec![];
                        for a in tr.substs.iter() {
                            if let GenericArg::Ty(t) = a {
                                t.walk(&mut |x| {
                                    if let TyKind::Opaque(d, j, _) = x.kind() {
                                        if *d == tr_m && !left.contains(j) {
                                            left.push(*j);
                                        }
                                    }
                                });
                            }
                        }
                        let vars: Vec<(u32, Ty)> = left.iter().map(|j| (*j, inf.new_var())).collect();
                        let mut tr = tr.clone();
                        for (j, v) in &vars {
                            tr = TraitRef { def: tr.def, substs: tr.substs.iter().map(|a| match a { GenericArg::Ty(t) => GenericArg::Ty(replace_opaque(t, tr_m, *j, v)), x => x.clone() }).collect::<Vec<_>>().into() };
                        }
                        let ok = !matches!(self.select(&mut inf, env, &tr), crate::typeck::traits::SelectResult::NoImpl);
                        if ok {
                            for (j, v) in vars {
                                let t = erase_regions(&inf.resolve(&v));
                                if !t.has_infer() && !pairs.iter().any(|(i, _)| *i == j) {
                                    pairs.push((j, t));
                                }
                            }
                        }
                        ok
                    }
                    Predicate::Projection(tr, assoc, want) => {
                        match self.normalize_projection(&mut inf, env, tr.def, &tr.substs, *assoc) {
                            Ok(Some(t)) => {
                                let t = erase_regions(&inf.resolve(&t));
                                let wt = erase_regions(want);
                                let mut has_opaque = false;
                                wt.walk(&mut |x| has_opaque |= matches!(x.kind(), TyKind::Opaque(d, ..) if *d == tr_m));
                                if has_opaque && !t.has_infer() {
                                    // 残った不透明な型を実装の型と突き合わせ、その境界も確かめる
                                    match self.match_opaques_in(tr_m, &wt, &t) {
                                        Some(found) => {
                                            for (j, g) in found {
                                                if !pairs.iter().any(|(i, _)| *i == j) {
                                                    pairs.push((j, g));
                                                }
                                            }
                                            true
                                        }
                                        None => false,
                                    }
                                } else {
                                    t == wt || t.has_infer() || matches!(t.kind(), TyKind::Projection(..))
                                }
                            }
                            _ => false,
                        }
                    }
                    _ => true,
                };
                if !ok {
                    self.emit(
                        Diagnostic::error("E2098", "typeck-rpitit-bound")
                            .arg("name", &self.def(imp_m).name)
                            .arg("ty", self.ty_str(&got))
                            .span(self.def(imp_m).span)
                            .label(od.span, "typeck-rpitit-bound.trait"),
                    );
                    return;
                }
            }
        }
    }
}

/// 型の中の不透明な型 `Opaque(f, k, _)` を `with` に置き換える
pub fn replace_opaque(t: &Ty, f: DefId, k: u32, with: &Ty) -> Ty {
    struct R<'a>(DefId, u32, &'a Ty);
    impl TyFolder for R<'_> {
        fn fold_ty(&mut self, t: &Ty) -> Ty {
            if let TyKind::Opaque(d, i, _) = t.kind() {
                if *d == self.0 && *i == self.1 {
                    return self.2.clone();
                }
            }
            self.super_fold_ty(t)
        }
    }
    R(f, k, with).fold_ty(t)
}

pub fn collect_regions(t: &Ty, out: &mut Vec<Region>) {
    match t.kind() {
        TyKind::Ref(r, _, i) => {
            out.push(*r);
            collect_regions(i, out);
        }
        TyKind::Adt(_, s) | TyKind::FnDef(_, s) | TyKind::Closure(_, _, s) | TyKind::Projection(_, s, _) | TyKind::Dyn(_, s, _, ..) | TyKind::Opaque(_, _, s) => {
            for a in s.iter() {
                match a {
                    GenericArg::Ty(t) => collect_regions(t, out),
                    GenericArg::Region(r) => out.push(*r),
                    _ => {}
                }
            }
            if let TyKind::Dyn(.., r) = t.kind() {
                out.push(*r);
            }
        }
        TyKind::Tuple(v) => v.iter().for_each(|t| collect_regions(t, out)),
        TyKind::Array(t, _) | TyKind::Slice(t) | TyKind::Ptr(_, t) => collect_regions(t, out),
        _ => {}
    }
}

/// トレイトオブジェクトの 'static（省略時の既定）を「どの生存期間でもよい」（Erased）にする
struct DynAny;
impl TyFolder for DynAny {
    fn fold_ty(&mut self, t: &Ty) -> Ty {
        let t = self.super_fold_ty(t);
        match t.kind() {
            TyKind::Dyn(d, s, a, Region::Static) => Ty::new(TyKind::Dyn(*d, s.clone(), *a, Region::Erased)),
            _ => t,
        }
    }
}
fn dyn_any_lifetime(t: &Ty) -> Ty {
    DynAny.fold_ty(t)
}

/// 型の構文が `Self` そのものか
fn is_self_ty(t: &ast::Type) -> bool {
    matches!(&t.kind, ast::TypeKind::Path(p) if p.segments.len() == 1 && p.segments[0].ident.name == "Self" && p.segments[0].args.is_none())
}

/// 収集中に作った `Opaque(d, k, [])` の代入を、関数 d の恒等代入にする
struct FixOpaque(DefId, Substs);
impl TyFolder for FixOpaque {
    fn fold_ty(&mut self, t: &Ty) -> Ty {
        let t = self.super_fold_ty(t);
        if let TyKind::Opaque(d, k, s) = t.kind() {
            if *d == self.0 && s.is_empty() {
                return Ty::new(TyKind::Opaque(*d, *k, self.1.clone()));
            }
        }
        t
    }
}

pub fn fold_predicate(f: &mut dyn TyFolder, p: &Predicate) -> Predicate {
    match p {
        Predicate::Trait(tr) => Predicate::Trait(TraitRef { def: tr.def, substs: f.fold_substs(&tr.substs) }),
        Predicate::Projection(tr, a, t) => Predicate::Projection(TraitRef { def: tr.def, substs: f.fold_substs(&tr.substs) }, *a, f.fold_ty(t)),
        Predicate::Outlives(a, b) => Predicate::Outlives(f.fold_region(*a), f.fold_region(*b)),
        Predicate::TypeOutlives(t, r) => Predicate::TypeOutlives(f.fold_ty(t), f.fold_region(*r)),
    }
}

/// Fn の糖衣構文の引数の中の省略した参照に、高階のライフタイム（`^k`、1つずつ別の番号）を付ける。
/// 関数ポインタ型・入れ子の Fn 系・dyn の中はそれぞれの規則に任せる
fn late_fill(t: &mut ast::Type, k: &mut u32) {
    match &mut t.kind {
        ast::TypeKind::Ref { lifetime, inner, .. } => {
            if lifetime.is_none() {
                *lifetime = Some(ast::Ident { name: format!("^{}", *k), span: t.span });
                *k += 1;
            }
            late_fill(inner, k);
        }
        ast::TypeKind::Path(p) if !p.segments.last().map_or(false, |s| matches!(s.ident.name.as_str(), "Fn" | "FnMut" | "FnOnce")) => {
            for s in p.segments.iter_mut() {
                for g in s.args.iter_mut().flatten() {
                    if let ast::GenericArg::Type(t) = g {
                        late_fill(t, k);
                    }
                }
            }
        }
        ast::TypeKind::Array { elem, .. } => late_fill(elem, k),
        ast::TypeKind::Slice(e) => late_fill(e, k),
        ast::TypeKind::Tuple(ts) => ts.iter_mut().for_each(|t| late_fill(t, k)),
        _ => {}
    }
}
