//! トレイト解決（詳細設計書 5.3）

use std::collections::HashMap;
use super::infer::InferTables;
use crate::ctx::*;
use crate::ty::*;

#[derive(Clone, Debug)]
pub enum Selection {
    Impl(DefId, Substs),
    Param,
    Builtin,
    Dyn,
}

#[derive(Clone, Debug)]
pub enum SelectResult {
    Ok(Selection),
    NoImpl,
    Ambiguous,
}

#[derive(Clone, Default, Debug)]
pub struct ParamEnv {
    pub preds: Vec<TraitRef>,
    /// 関連型の束縛：(トレイト参照, 関連型, 型)
    pub projs: Vec<(TraitRef, DefId, Ty)>,
}

impl Tcx {
    /// 不透明な型 t（`impl Trait`。§8.13）の境界を、型引数の境界と同じ形（t を Self とし、上位トレイトに広げたもの）で返す
    pub fn opaque_env(&self, t: &Ty) -> Option<ParamEnv> {
        // 正規化できない射影（`I.IntoIter`）：関連型の境界（§8.4）
        // 推論変数を含む射影はまだ決まっていない（後で正規化できる）ので使わない
        if let TyKind::Projection(_, s, ad) = t.kind() {
            if t.has_infer() {
                return None;
            }
            let bs = self.assoc_bounds.get(ad)?;
            let mut env = ParamEnv::default();
            for p in bs {
                match p {
                    Predicate::Trait(tr) => self.elaborate(&TraitRef { def: tr.def, substs: subst_substs(&tr.substs, s) }, &mut env.preds, 0),
                    Predicate::Projection(tr, a, ty) => env.projs.push((TraitRef { def: tr.def, substs: subst_substs(&tr.substs, s) }, *a, subst(ty, s))),
                    _ => {}
                }
            }
            return Some(env);
        }
        let TyKind::Opaque(d, k, s) = t.kind() else { return None };
        let od = self.opaques.get(&(*d, *k))?;
        let mut env = ParamEnv::default();
        for p in &od.preds {
            match p {
                Predicate::Trait(tr) => self.elaborate(&TraitRef { def: tr.def, substs: subst_substs(&tr.substs, s) }, &mut env.preds, 0),
                Predicate::Projection(tr, a, ty) => env.projs.push((TraitRef { def: tr.def, substs: subst_substs(&tr.substs, s) }, *a, subst(ty, s))),
                _ => {}
            }
        }
        Some(env)
    }

    pub fn param_env(&self, d: DefId) -> ParamEnv {
        let mut preds: Vec<TraitRef> = vec![];
        let mut projs = vec![];
        for p in self.all_predicates(d) {
            match p {
                Predicate::Trait(tr) => self.elaborate(&tr, &mut preds, 0),
                Predicate::Projection(tr, a, t) => projs.push((tr, a, t)),
                Predicate::Outlives(..) | Predicate::TypeOutlives(..) => {}
            }
        }
        let mut env = ParamEnv { preds, projs };
        if !env.projs.is_empty() {
            // 束縛した関連型を述語の中でも具体化する（`I: Iterator[Item = T], I.Item: Debug` → `T: Debug`）
            let mut inf = InferTables::default();
            let norm = |tcx: &Tcx, inf: &mut InferTables, env: &ParamEnv, s: &Substs| -> Substs {
                s.iter()
                    .map(|a| match a {
                        GenericArg::Ty(t) => GenericArg::Ty(tcx.normalize(inf, env, t)),
                        x => x.clone(),
                    })
                    .collect::<Vec<_>>()
                    .into()
            };
            let preds: Vec<TraitRef> =
                env.preds.iter().map(|p| TraitRef { def: p.def, substs: norm(self, &mut inf, &env, &p.substs) }).collect();
            let projs: Vec<(TraitRef, DefId, Ty)> = env
                .projs
                .iter()
                .map(|(tr, a, t)| (tr.clone(), *a, self.normalize(&mut inf, &env, t)))
                .collect();
            env = ParamEnv { preds, projs };
        }
        env
    }

    /// 上位トレイトを展開する（T: Ord なら T: Eq も成り立つ）
    pub fn elaborate(&self, tr: &TraitRef, out: &mut Vec<TraitRef>, depth: u32) {
        if out.contains(tr) || depth > 16 {
            return;
        }
        out.push(tr.clone());
        if let Some(td) = self.traits.get(&tr.def) {
            for sup in td.supertraits.clone() {
                let s = TraitRef { def: sup.def, substs: subst_substs(&sup.substs, &tr.substs) };
                self.elaborate(&s, out, depth + 1);
            }
        }
    }

    pub fn fresh_substs_for(&self, inf: &mut InferTables, d: DefId) -> Substs {
        let params = self.all_generic_params(d);
        // 長さの推論変数の由来（診断用）。comptime 引数があるときだけ作る
        let owner = if params.iter().any(|p| matches!(p.kind, GenericParamKind::Const(_))) {
            match self.impls.get(&d) {
                Some(i) => format!("impl {}", self.ty_str(&i.self_ty)),
                None => self.def_name(d),
            }
        } else {
            String::new()
        };
        params
            .iter()
            .map(|p| match &p.kind {
                GenericParamKind::Type => GenericArg::Ty(inf.new_var()),
                GenericParamKind::Lifetime => GenericArg::Region(Region::Erased),
                GenericParamKind::Const(_) => GenericArg::Const(inf.new_named_const_var(&p.name, owner.clone())),
            })
            .collect::<Vec<_>>()
            .into()
    }

    /// 組込みの Copy 判定（None は未確定）
    pub fn builtin_copy(&self, inf: &InferTables, env: &ParamEnv, t: &Ty, depth: u32) -> Option<bool> {
        let t = inf.shallow(t);
        if depth > 32 {
            return Some(false);
        }
        Some(match t.kind() {
            TyKind::Bool | TyKind::Char | TyKind::Int(_) | TyKind::Float(_) | TyKind::Never => true,
            TyKind::Ptr(..) | TyKind::FnPtr(_) | TyKind::FnDef(..) => true,
            TyKind::Ref(_, Mutbl::Not, _) => true,
            TyKind::Ref(_, Mutbl::Mut, _) => false,
            TyKind::Str | TyKind::Slice(_) | TyKind::Dyn(..) => false,
            TyKind::Tuple(v) => {
                for x in v {
                    if !self.builtin_copy(inf, env, x, depth + 1)? {
                        return Some(false);
                    }
                }
                true
            }
            TyKind::Array(e, _) => self.builtin_copy(inf, env, e, depth + 1)?,
            TyKind::Infer(InferTy::Int(_) | InferTy::Float(_)) => true,
            TyKind::Infer(_) => return None,
            TyKind::Error => true,
            // クロージャは捕捉した値（参照で捕捉したものは参照）がすべて Copy なら Copy（§5.11）
            TyKind::Closure(_, _, cs) => match cs.last() {
                Some(GenericArg::Ty(u)) => match inf.shallow(u).kind() {
                    TyKind::Tuple(v) => {
                        for x in v {
                            if !self.builtin_copy(inf, env, x, depth + 1)? {
                                return Some(false);
                            }
                        }
                        true
                    }
                    TyKind::Infer(_) => return None,
                    _ => true,
                },
                _ => true,
            },
            TyKind::Param(..) | TyKind::Projection(..) => {
                let Some(copy) = self.lang("Copy") else { return Some(false) };
                env.preds.iter().any(|p| p.def == copy && p.self_ty() == t) || self.opaque_env(&t).map_or(false, |oe| oe.preds.iter().any(|p| p.def == copy))
            }
            TyKind::Opaque(..) => {
                let Some(copy) = self.lang("Copy") else { return Some(false) };
                self.opaque_env(&t).map_or(false, |oe| oe.preds.iter().any(|p| p.def == copy))
            }
            TyKind::Adt(..) => {
                let Some(copy) = self.lang("Copy") else { return Some(false) };
                let mut inf2 = inf.clone();
                let tr = TraitRef { def: copy, substs: vec![GenericArg::Ty(t.clone())].into() };
                match self.select_impl_only(&mut inf2, env, &tr, depth + 1) {
                    SelectResult::Ok(_) => true,
                    SelectResult::NoImpl => false,
                    SelectResult::Ambiguous => return None,
                }
            }
        })
    }

    /// 型 t（構造体・列挙型）に自動トレイト tr の明示的な実装があるか
    fn has_explicit_auto_impl(&self, tr: DefId, t: &Ty) -> bool {
        let TyKind::Adt(d, _) = t.kind() else {
            return false;
        };
        self.trait_impls
            .get(&tr)
            .map(|v| {
                v.iter()
                    .any(|i| matches!(self.impls[i].self_ty.kind(), TyKind::Adt(x, _) if x == d))
            })
            .unwrap_or(false)
    }

    /// 自動トレイト Send・Share の構造的な判定。None は推論変数が残っていて決められない。
    /// - 基本型・関数は両方を満たし、生ポインタはどちらも満たさない
    /// - `&T` は T: Share なら両方、`&mut T` は T: Send なら Send、T: Share なら Share
    /// - 構造体・列挙型は、そのトレイトの明示的な実装（`unsafe impl`）があればそれに従い、なければすべてのフィールドが満たすとき。
    ///   `UnsafeCell` は Share を満たさない
    /// - クロージャは捕捉した値の型、`dyn Tr` は Tr の上位トレイトにそのトレイトがあるとき
    pub fn builtin_auto(
        &self,
        inf: &InferTables,
        env: &ParamEnv,
        tr: DefId,
        t: &Ty,
        depth: u32,
    ) -> Option<bool> {
        thread_local! {
            static IN_PROGRESS: std::cell::RefCell<Vec<(DefId, Ty)>> = std::cell::RefCell::new(vec![]);
        }
        let t = inf.shallow(t);
        if depth > 48 {
            return Some(false);
        }
        let share = self.is_lang(tr, "Share");
        let other = if share {
            self.lang("Send")
        } else {
            self.lang("Share")
        };
        let all = |v: &[Ty], tr: DefId| -> Option<bool> {
            let mut amb = false;
            for x in v {
                match self.builtin_auto(inf, env, tr, x, depth + 1) {
                    Some(true) => {}
                    Some(false) => return Some(false),
                    None => amb = true,
                }
            }
            if amb {
                None
            } else {
                Some(true)
            }
        };
        Some(match t.kind() {
            TyKind::Bool
            | TyKind::Char
            | TyKind::Int(_)
            | TyKind::Float(_)
            | TyKind::Never
            | TyKind::Str => true,
            TyKind::FnPtr(_) | TyKind::FnDef(..) => true,
            TyKind::Infer(InferTy::Int(_) | InferTy::Float(_)) | TyKind::Error => true,
            TyKind::Infer(_) => return None,
            TyKind::Ptr(..) => false,
            TyKind::Ref(_, m, x) => {
                // &T：Send・Share とも T: Share。&mut T：Send は T: Send、Share は T: Share
                let need = if *m == Mutbl::Not {
                    if share {
                        tr
                    } else {
                        other?
                    }
                } else {
                    tr
                };
                return self.builtin_auto(inf, env, need, x, depth + 1);
            }
            TyKind::Slice(x) | TyKind::Array(x, _) => return all(std::slice::from_ref(x), tr),
            TyKind::Tuple(v) => return all(v, tr),
            TyKind::Closure(_, _, cs) => {
                if let Some(GenericArg::Ty(u)) = cs.last() {
                    let u = inf.shallow(u);
                    return match u.kind() {
                        TyKind::Tuple(v) => all(v, tr),
                        TyKind::Infer(_) => None,
                        _ => Some(true),
                    };
                }
                true
            }
            TyKind::Dyn(d, ds, autos, ..) => {
                let mut sup = vec![];
                self.elaborate(&self.dyn_trait_ref(&t, *d, ds), &mut sup, 0);
                let bit = if self.is_lang(tr, "Send") { AUTO_SEND } else { AUTO_SHARE };
                autos & bit != 0 || sup.iter().any(|x| x.def == tr)
            }
            TyKind::Param(..) | TyKind::Projection(..) => {
                env.preds.iter().any(|p| p.def == tr && p.self_ty() == t) || self.opaque_env(&t).map_or(false, |oe| oe.preds.iter().any(|p| p.def == tr))
            }
            // 不透明な型は境界に書いた自動トレイトだけを実装する（中身の型からは漏らさない。§8.13）
            TyKind::Opaque(..) => self.opaque_env(&t).map_or(false, |oe| oe.preds.iter().any(|p| p.def == tr)),
            TyKind::Adt(d, s) => {
                // 明示的な実装があればそれに従う
                if self.has_explicit_auto_impl(tr, &t) {
                    let mut inf2 = inf.clone();
                    let trf = TraitRef {
                        def: tr,
                        substs: vec![GenericArg::Ty(t.clone())].into(),
                    };
                    return match self.select_impl_only(&mut inf2, env, &trf, depth + 1) {
                        SelectResult::Ok(_) => Some(true),
                        SelectResult::NoImpl => Some(false),
                        SelectResult::Ambiguous => None,
                    };
                }
                if share && self.is_lang(*d, "UnsafeCell") {
                    return Some(false);
                }
                // PhantomData[T]：T を持つものとして扱う（`PhantomData[*mut T]` を持つ型は Send でも Share でもない。§13.1）
                if self.is_lang(*d, "PhantomData") {
                    return match s.first() {
                        Some(GenericArg::Ty(x)) => all(std::slice::from_ref(x), tr),
                        _ => Some(true),
                    };
                }
                // 再帰する型（連結リストなど）：判定中の型に戻ったら満たすとみなす（余帰納的）
                let key = (tr, t.clone());
                if IN_PROGRESS.with(|p| p.borrow().contains(&key)) {
                    return Some(true);
                }
                IN_PROGRESS.with(|p| p.borrow_mut().push(key));
                let adt = self.adt(*d);
                let mut fields = vec![];
                for v in &adt.variants {
                    for f in &v.fields {
                        fields.push(erase_regions(&subst(&f.ty, s)));
                    }
                }
                let r = all(&fields, tr);
                IN_PROGRESS.with(|p| {
                    p.borrow_mut().pop();
                });
                return r;
            }
        })
    }

    pub fn is_copy(&self, env: &ParamEnv, t: &Ty) -> bool {
        let inf = InferTables::default();
        self.builtin_copy(&inf, env, t, 0).unwrap_or(false)
    }

    fn select_impl_only(&self, inf: &mut InferTables, env: &ParamEnv, tr: &TraitRef, depth: u32) -> SelectResult {
        self.select_inner(inf, env, tr, depth, false)
    }

    pub fn select(&self, inf: &mut InferTables, env: &ParamEnv, tr: &TraitRef) -> SelectResult {
        self.select_inner(inf, env, tr, 0, true)
    }

    fn select_inner(&self, inf: &mut InferTables, env: &ParamEnv, tr: &TraitRef, depth: u32, use_env: bool) -> SelectResult {
        if depth > 24 {
            return SelectResult::NoImpl;
        }
        let self_ty = inf.shallow(&tr.self_ty());
        if self_ty.is_error() {
            return SelectResult::Ok(Selection::Builtin);
        }
        if let TyKind::Infer(InferTy::Var(_)) = self_ty.kind() {
            return SelectResult::Ambiguous;
        }
        // Sized：大きさの決まらない型（str・[]T・dyn とそれをただ1つのフィールドとする構造体）以外。型引数・関連型は sized とみなす（§4.14）
        if self.is_lang(tr.def, "Sized") {
            return if self.is_unsized(&self_ty) { SelectResult::NoImpl } else { SelectResult::Ok(Selection::Builtin) };
        }
        // Copy は構造的に判定する
        if self.is_lang(tr.def, "Copy") && !matches!(self_ty.kind(), TyKind::Adt(..)) {
            return match self.builtin_copy(inf, env, &self_ty, depth) {
                Some(true) => SelectResult::Ok(Selection::Builtin),
                Some(false) => SelectResult::NoImpl,
                None => SelectResult::Ambiguous,
            };
        }
        // Clone：クロージャは捕捉した値がすべて Clone なら Clone（clone は捕捉した値をそれぞれ複製する。§5.11）
        if self.is_lang(tr.def, "Clone") {
            if let TyKind::Closure(_, _, cs) = self_ty.kind() {
                let ups = match cs.last() {
                    Some(GenericArg::Ty(u)) => match inf.shallow(u).kind() {
                        TyKind::Tuple(v) => v.clone(),
                        TyKind::Infer(_) => return SelectResult::Ambiguous,
                        _ => vec![],
                    },
                    _ => vec![],
                };
                let mut amb = false;
                for x in ups {
                    let sub = TraitRef { def: tr.def, substs: vec![GenericArg::Ty(x)].into() };
                    match self.select_inner(inf, env, &sub, depth + 1, use_env) {
                        SelectResult::Ok(_) => {}
                        SelectResult::NoImpl => return SelectResult::NoImpl,
                        SelectResult::Ambiguous => amb = true,
                    }
                }
                return if amb { SelectResult::Ambiguous } else { SelectResult::Ok(Selection::Builtin) };
            }
        }
        // Send・Share：明示的な（unsafe）実装がなければ構造的に判定する（§7.12）
        if (self.is_lang(tr.def, "Send") || self.is_lang(tr.def, "Share"))
            && !matches!(self_ty.kind(), TyKind::Param(..) | TyKind::Projection(..))
            && !self.has_explicit_auto_impl(tr.def, &self_ty)
        {
            return match self.builtin_auto(inf, env, tr.def, &self_ty, depth) {
                Some(true) => SelectResult::Ok(Selection::Builtin),
                Some(false) => SelectResult::NoImpl,
                None => SelectResult::Ambiguous,
            };
        }
        // Fn・FnMut・FnOnce：クロージャ・関数・関数ポインタとそれらへの参照に組込みの実装がある
        if let Some(want) = self.fn_trait_kind(tr.def) {
            if !matches!(self_ty.kind(), TyKind::Param(..) | TyKind::Projection(..)) {
                let Some((inputs, output, kind)) = self.callable_sig(inf, env, &self_ty, depth) else { return SelectResult::NoImpl };
                if !kind.satisfies(want) {
                    return SelectResult::NoImpl;
                }
                let mut probe = inf.clone();
                let want_args = match tr.substs.get(1) {
                    Some(GenericArg::Ty(t)) => self.normalize(&mut probe, env, t),
                    _ => return SelectResult::NoImpl,
                };
                let want_ret = match tr.substs.get(2) {
                    Some(GenericArg::Ty(t)) => self.normalize(&mut probe, env, t),
                    _ => return SelectResult::NoImpl,
                };
                // 推論変数を含むため正規化できない関連型が残っていれば、後でもう一度試す。
                // 推論変数を含まない関連型（`J.Item`・`I.IntoIter.Item`）はそれ以上正規化できない型としてそのまま照合する
                let mut unresolved = false;
                for t in [&want_args, &want_ret] {
                    probe.resolve(t).walk(&mut |x| {
                        if let TyKind::Projection(_, ps, _) = x.kind() {
                            if ps.iter().any(|a| matches!(a, GenericArg::Ty(pt) if pt.has_infer())) {
                                unresolved = true;
                            }
                        }
                    });
                }
                if unresolved {
                    return SelectResult::Ambiguous;
                }
                let args = Ty::new(TyKind::Tuple(inputs));
                if probe.unify(&want_args, &args).is_err() || probe.unify(&want_ret, &output).is_err() {
                    return SelectResult::NoImpl;
                }
                *inf = probe;
                return SelectResult::Ok(Selection::Builtin);
            }
        }
        // dyn Trait
        if let TyKind::Dyn(d, ds, _, ..) = self_ty.kind() {
            let mut all = vec![];
            self.elaborate(&self.dyn_trait_ref(&self_ty, *d, ds), &mut all, 0);
            for t in &all {
                if t.def != tr.def {
                    continue;
                }
                let mut probe = inf.clone();
                if probe.unify_substs(&t.substs, &tr.substs).is_ok() {
                    *inf = probe;
                    return SelectResult::Ok(Selection::Dyn);
                }
            }
        }
        // 不透明な型（§8.13）：自身の境界
        if let TyKind::Opaque(..) | TyKind::Projection(..) = self_ty.kind() {
            if let Some(oe) = self.opaque_env(&self_ty) {
                for p in &oe.preds {
                    if p.def != tr.def {
                        continue;
                    }
                    let mut probe = inf.clone();
                    if probe.unify_substs(&p.substs, &tr.substs).is_ok() {
                        *inf = probe;
                        return SelectResult::Ok(Selection::Param);
                    }
                }
            }
        }
        // 境界（where 句）は impl より優先する
        if use_env {
            let mut found = None;
            for p in &env.preds {
                if p.def != tr.def {
                    continue;
                }
                let mut probe = inf.clone();
                if probe.unify_substs(&p.substs, &tr.substs).is_ok() {
                    found = Some(probe);
                    break;
                }
            }
            if let Some(p) = found {
                *inf = p;
                return SelectResult::Ok(Selection::Param);
            }
        }
        let Some(impls) = self.trait_impls.get(&tr.def) else { return SelectResult::NoImpl };
        let mut cands: Vec<(DefId, Substs, InferTables, bool)> = vec![];
        for imp in impls {
            let id = &self.impls[imp];
            let Some(itr) = &id.trait_ref else { continue };
            let mut probe = inf.clone();
            let fresh = self.fresh_substs_for(&mut probe, *imp);
            let itr_s = subst_substs(&itr.substs, &fresh);
            let n0 = probe.pending_consts.len();
            if probe.unify_substs(&itr_s, &tr.substs).is_err() {
                continue;
            }
            // 長さの式（`impl[comptime N] … for [N + 1]T`）：後回しにした等式をこの候補の中で解き直す。
            // 矛盾すれば当てはまらない。決まらないまま残れば、呼び出し側の長さがまだ推論中なら保留、
            // そうでなければ（`[K]` に対する `[N + 1]` のように）当てはまるとは言えないので候補にしない
            let mut ambiguous = false;
            match probe.settle_consts_from(n0) {
                Err(()) => continue,
                Ok(true) => {
                    let caller_infer = tr.substs.iter().any(|g| match g {
                        GenericArg::Ty(t) => crate::typeck::infer::has_const_infer(&inf.resolve(t)),
                        GenericArg::Const(c) => inf.deep_const(c).any_leaf(&|x| matches!(x, Const::Infer(_))),
                        _ => false,
                    });
                    if !caller_infer {
                        continue;
                    }
                    ambiguous = true;
                }
                Ok(false) => {}
            }
            // 入れ子の義務（impl の境界）。後の境界で推論が進む（`Q: Ord` の後の `K: Borrow[Q]` が Q を決める）と
            // 前の境界が決まることがあるので、あいまいなら進んだ推論でもう一度調べる（最大3回）
            let amb0 = ambiguous;
            let mut ok = true;
            for pass in 0..3 {
            ambiguous = amb0;
            let before: Vec<Ty> = fresh.iter().filter_map(|g| match g { GenericArg::Ty(t) => Some(probe.resolve(t)), _ => None }).collect();
            for p in self.all_predicates(*imp) {
                match p {
                    Predicate::Trait(ptr) => {
                        // 境界の中の関連型（`where U.IntoIter: Iterator`）は具体化してから選ぶ
                        let ns: Vec<GenericArg> = subst_substs(&ptr.substs, &fresh)
                            .iter()
                            .map(|g| match g {
                                GenericArg::Ty(t) if { let mut hp = false; t.walk(&mut |x| hp |= matches!(x.kind(), TyKind::Projection(..))); hp } => GenericArg::Ty(self.normalize(&mut probe, env, &erase_regions(t))),
                                x => x.clone(),
                            })
                            .collect();
                        let nested = TraitRef { def: ptr.def, substs: ns.into() };
                        let nst = probe.resolve(&nested.self_ty());
                        if matches!(nst.kind(), TyKind::Projection(..)) && nst.has_infer() {
                            ambiguous = true;
                            continue;
                        }
                        match self.select_inner(&mut probe, env, &nested, depth + 1, true) {
                            SelectResult::Ok(_) => {}
                            SelectResult::NoImpl => {
                                ok = false;
                                break;
                            }
                            SelectResult::Ambiguous => ambiguous = true,
                        }
                    }
                    // 関連型の束縛：正規化した結果が束縛した型と一致すること
                    Predicate::Projection(ptr, a, t) => {
                        let s: Substs = subst_substs(&ptr.substs, &fresh)
                            .iter()
                            .map(|g| match g {
                                GenericArg::Ty(t) => GenericArg::Ty(self.normalize(&mut probe, env, &erase_regions(t))),
                                x => x.clone(),
                            })
                            .collect::<Vec<_>>()
                            .into();
                        // 推論変数のためにまだ具体化できない関連型が残れば、後で決める
                        if let Some(GenericArg::Ty(st)) = s.first() {
                            let st = probe.resolve(st);
                            if matches!(st.kind(), TyKind::Projection(..)) && st.has_infer() {
                                ambiguous = true;
                                continue;
                            }
                        }
                        match self.normalize_projection(&mut probe, env, ptr.def, &s, a) {
                            Ok(Some(n)) => {
                                let want = erase_regions(&subst(&t, &fresh));
                                let want = self.normalize(&mut probe, env, &want);
                                if probe.unify(&erase_regions(&n), &want).is_err() {
                                    ok = false;
                                    break;
                                }
                            }
                            Ok(None) => ambiguous = true,
                            Err(()) => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    Predicate::Outlives(..) | Predicate::TypeOutlives(..) => {}
                }
            }
            let after: Vec<Ty> = fresh.iter().filter_map(|g| match g { GenericArg::Ty(t) => Some(probe.resolve(t)), _ => None }).collect();
            if !ok || !ambiguous || pass == 2 || before == after {
                break;
            }
            }
            if ok {
                cands.push((*imp, fresh, probe, ambiguous));
            }
        }
        // 特殊化：他の候補の祖先である（より一般的な）候補を除く（§8.6.1）
        let has_infer = tr.substs.iter().any(|g| match g {
            GenericArg::Ty(t) => inf.resolve(t).has_infer(),
            _ => false,
        });
        if cands.len() > 1 && !self.spec_parent.is_empty() && !has_infer {
            let ids: Vec<DefId> = cands.iter().map(|c| c.0).collect();
            cands.retain(|c| !ids.iter().any(|&o| o != c.0 && self.spec_ancestor(o, c.0)));
        }
        match cands.len() {
            0 => SelectResult::NoImpl,
            1 => {
                let (imp, fresh, probe, ambiguous) = cands.pop().unwrap();
                if ambiguous {
                    return SelectResult::Ambiguous;
                }
                *inf = probe;
                SelectResult::Ok(Selection::Impl(imp, fresh))
            }
            _ => SelectResult::Ambiguous,
        }
    }

    /// トレイトが Fn・FnMut・FnOnce のどれか
    pub fn fn_trait_kind(&self, tr: DefId) -> Option<ClosureKind> {
        if self.is_lang(tr, "Fn") {
            Some(ClosureKind::Fn)
        } else if self.is_lang(tr, "FnMut") {
            Some(ClosureKind::FnMut)
        } else if self.is_lang(tr, "FnOnce") {
            Some(ClosureKind::FnOnce)
        } else {
            None
        }
    }

    /// タプル構造体・タプルのバリアントの構築子の（引数の型, 戻り値の型）（§5.10 条項 4）。構築子でなければ None
    pub fn ctor_fn_sig(&self, d: DefId, substs: &Substs) -> Option<(Vec<Ty>, Ty)> {
        let def = self.def(d);
        let adt_def = match def.kind {
            DefKind::Struct => d,
            DefKind::Variant => def.parent?,
            _ => return None,
        };
        let adt = self.adt(adt_def);
        let v = &adt.variants[adt.variant_index(d).unwrap_or(0)];
        if v.ctor != CtorKind::Tuple {
            return None;
        }
        let inputs = v.fields.iter().map(|f| erase_regions(&subst(&f.ty, substs))).collect();
        Some((inputs, Ty::new(TyKind::Adt(adt_def, substs.clone()))))
    }

    /// 呼び出せる型の（引数の型, 戻り値の型, 呼出し方）。呼び出せなければ None
    pub fn callable_sig(&self, inf: &mut InferTables, env: &ParamEnv, t: &Ty, depth: u32) -> Option<(Vec<Ty>, Ty, ClosureKind)> {
        if depth > 16 {
            return None;
        }
        let t = inf.shallow(t);
        match t.kind() {
            TyKind::Closure(d, e, s) => {
                let sig = self.closure_sigs.borrow().get(&(*d, *e)).cloned()?;
                if inf.reveal {
                    let inputs = sig.inputs.iter().map(|x| self.normalize(inf, env, &self.reveal_opaques(&erase_regions(&subst(x, s))))).collect();
                    return Some((inputs, self.normalize(inf, env, &self.reveal_opaques(&erase_regions(&subst(&sig.output, s)))), sig.kind));
                }
                // 定義元の型引数を置き換えると関連型（`J.Item`）が正規化できるようになることがある
                let inputs = sig.inputs.iter().map(|x| self.normalize(inf, env, &erase_regions(&subst(x, s)))).collect();
                Some((inputs, self.normalize(inf, env, &erase_regions(&subst(&sig.output, s))), sig.kind))
            }
            TyKind::FnPtr(sig) => Some((sig.inputs.clone(), sig.output.clone(), ClosureKind::Fn)),
            TyKind::FnDef(d, s) if matches!(self.def(*d).kind, DefKind::Fn | DefKind::AssocFn) => {
                let sig = self.fn_sig(*d);
                let inputs = sig.inputs.iter().map(|x| erase_regions(&subst(x, s))).collect();
                Some((inputs, erase_regions(&subst(&sig.output, s)), ClosureKind::Fn))
            }
            // 構築子は関数と同じく Fn を実装する（`map(Some)`。§5.10 条項 4）
            TyKind::FnDef(d, s) => {
                let (i, o) = self.ctor_fn_sig(*d, s)?;
                let i = i.iter().map(|x| self.normalize(inf, env, x)).collect();
                Some((i, self.normalize(inf, env, &o), ClosureKind::Fn))
            }
            TyKind::Ref(_, m, inner) => {
                let (i, o, k) = self.callable_sig(inf, env, inner, depth + 1)?;
                match m {
                    // &F は F: Fn のときに限り呼べる。&mut F は F: FnMut のとき
                    Mutbl::Not if k == ClosureKind::Fn => Some((i, o, ClosureKind::Fn)),
                    Mutbl::Mut if k != ClosureKind::FnOnce => Some((i, o, ClosureKind::FnMut)),
                    _ => None,
                }
            }
            // dyn Fn…（§8.10.6）
            TyKind::Dyn(d, ds, _, ..) => {
                let k = self.fn_trait_kind(*d)?;
                let (i, o) = self.dyn_fn_sig(ds);
                Some((i, o, k))
            }
            // Box[dyn Fn…] は中身と同じ呼出し方で呼べる
            TyKind::Adt(d, s) if Some(*d) == self.lang("Box") => {
                let Some(GenericArg::Ty(inner)) = s.first() else { return None };
                let inner = inf.shallow(inner);
                if !matches!(inner.kind(), TyKind::Dyn(..)) {
                    return None;
                }
                self.callable_sig(inf, env, &inner, depth + 1)
            }
            // Rc[dyn Fn…]・Arc[dyn Fn…] は共有なので、Fn に限り呼べる
            TyKind::Adt(d, s) if self.is_shared_ptr_adt(*d) => {
                let Some(GenericArg::Ty(inner)) = s.first() else { return None };
                let inner = inf.shallow(inner);
                if !matches!(inner.kind(), TyKind::Dyn(..)) {
                    return None;
                }
                match self.callable_sig(inf, env, &inner, depth + 1)? {
                    (i, o, ClosureKind::Fn) => Some((i, o, ClosureKind::Fn)),
                    _ => None,
                }
            }
            TyKind::Param(..) | TyKind::Projection(..) | TyKind::Opaque(..) => {
                // 境界のうち最も制約の緩い呼出し方（Fn → FnMut → FnOnce の順）。不透明な型は自身の境界（§8.13）
                let mut preds = env.preds.clone();
                if let Some(oe) = self.opaque_env(&t) {
                    preds.extend(oe.preds);
                }
                let preds = &preds;
                let mut best: Option<(Vec<Ty>, Ty, ClosureKind)> = None;
                for p in preds {
                    let Some(k) = self.fn_trait_kind(p.def) else { continue };
                    if p.self_ty() != t {
                        continue;
                    }
                    let (Some(GenericArg::Ty(a)), Some(GenericArg::Ty(r))) = (p.substs.get(1), p.substs.get(2)) else { continue };
                    let a = self.normalize(inf, env, a);
                    let TyKind::Tuple(ins) = a.kind() else { continue };
                    if best.as_ref().map(|b| k < b.2).unwrap_or(true) {
                        best = Some((ins.clone(), self.normalize(inf, env, r), k));
                    }
                }
                best
            }
            _ => None,
        }
    }

    /// 関連型の正規化。Ok(None) は未確定（推論変数が残っている）
    pub fn normalize_projection(&self, inf: &mut InferTables, env: &ParamEnv, tr: DefId, substs: &Substs, assoc: DefId) -> Result<Option<Ty>, ()> {
        let substs: Substs = substs
            .iter()
            .map(|a| match a {
                GenericArg::Ty(t) => GenericArg::Ty(inf.resolve(t)),
                x => x.clone(),
            })
            .collect::<Vec<_>>()
            .into();
        // ジェネリックな関連型（§8.4.2）：射影の引数はトレイトの引数の後ろに関連型自身の引数が続く
        let nt = self.trait_param_count(tr).min(substs.len());
        let assoc_args: Vec<GenericArg> = substs[nt..].to_vec();
        let full_substs = substs.clone();
        let substs: Substs = substs[..nt].to_vec().into();
        let trf = TraitRef { def: tr, substs: substs.clone() };
        let name = self.def(assoc).name.clone();
        match self.select(inf, env, &trf) {
            SelectResult::Ok(Selection::Impl(imp, isubsts)) => {
                // 特殊化した impl は関連型を親の impl から継承する
                let Some((imp, isubsts)) = self.inherit_item(inf, imp, &isubsts, &|d| d.assoc_tys.contains_key(&name)) else { return Err(()) };
                let Some(t) = self.impls[&imp].assoc_tys.get(&name) else { return Err(()) };
                // 選択では impl のライフタイム引数を消去するため、impl の宣言（`impl['a] … for &'a Vec[T]`）を
                // 実際のトレイト参照と照合して、ライフタイム引数を取り戻す。借用検査が関連型の結果
                // （`Iter['a, T]` など）と引数の借用とを結び付けるために必要
                let mut isubsts = isubsts;
                if let Some(itr) = &self.impls[&imp].trait_ref {
                    let mut found: HashMap<u32, Region> = HashMap::new();
                    for (pa, aa) in itr.substs.iter().zip(substs.iter()) {
                        if let (GenericArg::Ty(pt), GenericArg::Ty(at)) = (pa, aa) {
                            match_regions(pt, &inf.resolve(at), &mut found);
                        }
                    }
                    if !found.is_empty() {
                        let v: Vec<GenericArg> = isubsts
                            .iter()
                            .enumerate()
                            .map(|(i, a)| match (a, found.get(&(i as u32))) {
                                (GenericArg::Region(Region::Erased), Some(r)) => GenericArg::Region(r.clone()),
                                (x, _) => x.clone(),
                            })
                            .collect();
                        isubsts = v.into();
                    }
                }
                let mut isubsts: Vec<GenericArg> = isubsts.iter().cloned().collect();
                isubsts.extend(assoc_args.iter().cloned());
                let t = inf.resolve(&subst(t, &Substs::from(isubsts)));
                let n = self.normalize(inf, env, &t);
                Ok(Some(inf.resolve(&n)))
            }
            SelectResult::Ok(_) => {
                // トレイトオブジェクト：dyn に書いた関連型の値（`dyn Iterator[Item = T]`。§8.10.3）
                if let Some(GenericArg::Ty(st)) = substs.first() {
                    let st = inf.shallow(st);
                    if matches!(st.kind(), TyKind::Dyn(..)) && assoc_args.is_empty() {
                        for (otr, a, v) in self.dyn_assoc_values(&st) {
                            if a != assoc || otr.def != tr {
                                continue;
                            }
                            let mut probe = inf.clone();
                            if probe.unify_substs(&otr.substs, &substs).is_ok() {
                                *inf = probe;
                                return Ok(Some(self.normalize(inf, env, &v)));
                            }
                        }
                    }
                }
                // 境界で束縛した関連型（`I: Iterator[Item = T]`）なら、その型にする。不透明な型は自身の境界（§8.13）
                let mut projs = env.projs.clone();
                if let Some(GenericArg::Ty(st)) = substs.first() {
                    if let Some(oe) = self.opaque_env(&inf.shallow(st)) {
                        projs.extend(oe.projs);
                    }
                }
                for (ptr, a, t) in projs {
                    if a != assoc || ptr.def != tr || !assoc_args.is_empty() {
                        continue;
                    }
                    let mut probe = inf.clone();
                    if probe.unify_substs(&ptr.substs, &substs).is_ok() {
                        *inf = probe;
                        return Ok(Some(self.normalize(inf, env, &t)));
                    }
                }
                Ok(Some(Ty::new(TyKind::Projection(tr, full_substs, assoc))))
            }
            SelectResult::Ambiguous => Ok(self.uniform_assoc_var(inf, env, &trf, &name)),
            SelectResult::NoImpl => Err(()),
        }
    }

    /// impl が1つに決まらない関連型でも、当てはまりうるどの impl でも関連型が引数の中の同じ推論変数の値になるなら、
    /// その推論変数を関連型とする。例：整数ごとに `Iterator for Range[i32]` などの impl がある `Range[{integer}].Item` は、
    /// どの impl でも `{integer}` の値そのものなので `{integer}` になる（`(0..3).map(|x| x * x)` の x が整数と分かる）
    fn uniform_assoc_var(&self, inf: &mut InferTables, env: &ParamEnv, trf: &TraitRef, name: &str) -> Option<Ty> {
        let mut vars: Vec<Ty> = vec![];
        for g in trf.substs.iter() {
            if let GenericArg::Ty(t) = g {
                t.walk(&mut |x| {
                    if matches!(x.kind(), TyKind::Infer(_)) && !vars.contains(x) {
                        vars.push(x.clone());
                    }
                });
            }
        }
        // 型の推論変数がなく、長さなどの値の推論変数だけが残るとき（`ArrayWindows[i32, ?N].Item`）も、
        // 頭部で当てはまる impl がただ1つならその関連型にする（`&[?N]i32`。後で配列パターンなどが長さを決める）
        let ci = |c: &Const| c.any_leaf(&|l| matches!(l, Const::Infer(_)));
        let const_infer = trf.substs.iter().any(|g| match g {
            GenericArg::Ty(t) => {
                let mut f = false;
                t.walk(&mut |x| match x.kind() {
                    TyKind::Array(_, c) => f |= ci(c),
                    TyKind::Adt(_, s) => f |= s.iter().any(|a| matches!(a, GenericArg::Const(c) if ci(c))),
                    _ => {}
                });
                f
            }
            GenericArg::Const(c) => ci(c),
            _ => false,
        });
        if vars.is_empty() && !const_infer {
            return None;
        }
        let impls = self.trait_impls.get(&trf.def)?;
        let mut seen = 0;
        let mut uniform = vars.clone();
        // 頭部で当てはまる impl がただ1つのときの、その関連型（推論変数を含む型でもよい）
        let mut single: Option<(Ty, InferTables, DefId, Substs)> = None;
        for imp in impls {
            let id = &self.impls[imp];
            let Some(itr) = &id.trait_ref else { continue };
            let mut probe = inf.clone();
            let fresh = self.fresh_substs_for(&mut probe, *imp);
            if probe.unify_substs(&subst_substs(&itr.substs, &fresh), &trf.substs).is_err() {
                continue;
            }
            // 特殊化する impl は関連型を親から継承する（同じ型になる）ので数えない
            if self.spec_parent.contains_key(imp) {
                continue;
            }
            let Some(at) = id.assoc_tys.get(name) else { return None };
            let at = probe.resolve(&erase_regions(&subst(at, &fresh)));
            uniform.retain(|v| probe.resolve(v) == at);
            seen += 1;
            single = if seen == 1 { Some((at, probe, *imp, fresh)) } else { None };
        }
        if seen >= 1 && uniform.len() == 1 && !vars.is_empty() {
            return Some(uniform[0].clone());
        }
        // 例：`(1..10).into_iter()` の `Range[{integer}].IntoIter` は、頭部で当てはまる impl が
        // `impl[I: Iterator] IntoIterator for I` だけで、その関連型 `I` は `Range[{integer}]` に決まる。
        // 関連型が元の推論変数だけで書けるとき（impl の型引数が残らないとき）に限って使う
        let (at, mut probe, imp, fresh) = single?;
        // 関連型が impl の型引数のままなら、impl の関連型の境界で決める。
        // 例：`Map[Range[{integer}], F].Item` は `impl[B, I: Iterator, F: FnMut(I.Item) -> B] Iterator for Map[I, F]` の B で、
        // 境界 `F.Output = B` からクロージャの戻り値の型に決まる（`(0..3).map(|i| i * 2).collect[Vec[_]]()` の要素が整数と分かる）
        let at = {
            let roots: Vec<Ty> = vars.iter().map(|v| probe.resolve(v)).collect();
            let mut open = false;
            at.walk(&mut |x| {
                if matches!(x.kind(), TyKind::Infer(_)) && !roots.contains(x) {
                    open = true;
                }
            });
            if open {
                let penv = self.param_env(imp);
                // `F: FnMut(A) -> B` はトレイト引数に戻り値の型を持つ（FnMut[F, (A,), B]）。選択すると F（クロージャ）の戻り値の型が B に入る
                let fn_traits = [self.lang("FnOnce"), self.lang("FnMut"), self.lang("Fn")];
                for pr in penv.preds.iter().filter(|p| fn_traits.contains(&Some(p.def))) {
                    let ps: Substs = subst_substs(&pr.substs, &fresh)
                        .iter()
                        .map(|g| match g {
                            GenericArg::Ty(t) => GenericArg::Ty(self.normalize(&mut probe, env, &erase_regions(t))),
                            x => x.clone(),
                        })
                        .collect::<Vec<_>>()
                        .into();
                    let mut p2 = probe.clone();
                    if let SelectResult::Ok(_) = self.select(&mut p2, env, &TraitRef { def: pr.def, substs: ps }) {
                        probe = p2;
                    }
                }
                for (ptr, a, t) in penv.projs {
                    let ps = subst_substs(&ptr.substs, &fresh);
                    let want = erase_regions(&subst(&t, &fresh));
                    let got = self.normalize(&mut probe, env, &Ty::new(TyKind::Projection(ptr.def, ps, a)));
                    if !matches!(got.kind(), TyKind::Projection(..)) {
                        let mut p2 = probe.clone();
                        if p2.unify(&got, &want).is_ok() {
                            probe = p2;
                        }
                    }
                }
            }
            probe.resolve(&at)
        };
        // 関連型が引数の関連型で書かれていれば（`Zip[A, B].Item = (A.Item, B.Item)`）、先に正規化する。
        // 例：`(0..3).zip(1..)` の要素は `({integer}, {integer})`
        let mut has_proj = false;
        at.walk(&mut |x| {
            if matches!(x.kind(), TyKind::Projection(..)) {
                has_proj = true;
            }
        });
        let at = if has_proj {
            let n = self.normalize(&mut probe, env, &at);
            probe.resolve(&n)
        } else {
            at
        };
        let roots: Vec<Ty> = vars.iter().map(|v| probe.resolve(v)).collect();
        let mut ok = true;
        at.walk(&mut |x| {
            if matches!(x.kind(), TyKind::Infer(_)) && !roots.contains(x) || matches!(x.kind(), TyKind::Projection(..)) {
                ok = false;
            }
        });
        if !ok {
            return None;
        }
        *inf = probe;
        Some(at)
    }

    /// impl の頭部（`impl[…] Tr for Type` の型の形）だけで当てはまる impl がただ1つなら、その impl と型引数。
    /// 境界の検査はしない（呼び出し側が義務として保留する）
    pub fn unique_impl_by_header(&self, inf: &mut InferTables, tr: &TraitRef) -> Option<(DefId, Substs)> {
        let impls = self.trait_impls.get(&tr.def)?;
        let mut found: Option<(DefId, Substs, InferTables)> = None;
        for imp in impls {
            let Some(itr) = &self.impls[imp].trait_ref else { continue };
            let mut probe = inf.clone();
            let fresh = self.fresh_substs_for(&mut probe, *imp);
            if probe.unify_substs(&subst_substs(&itr.substs, &fresh), &tr.substs).is_err() {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some((*imp, fresh, probe));
        }
        let (imp, fresh, probe) = found?;
        *inf = probe;
        Some((imp, fresh))
    }

    /// 関連型の束縛からの推論：`<S as Tr>.A == want` で、S に推論変数が残って impl が1つに決まらないとき、
    /// 関連型が want と一致しうる impl がただ1つなら、その impl に決めて推論変数を埋める。
    /// 例：`HashSet[i64].from_iter(5..15)` の `Range[{integer}]` は、`Item == i64` を満たす
    /// `Iterator for Range[i64]` に決まる（関連型がさらに関連型なら、入れ子にたどる）
    pub fn guide_projection(&self, inf: &mut InferTables, env: &ParamEnv, tr: DefId, substs: &Substs, assoc: DefId, want: &Ty, depth: u32) -> bool {
        if depth > 8 {
            return false;
        }
        let Some(impls) = self.trait_impls.get(&tr) else { return false };
        let name = self.def(assoc).name.clone();
        let mut found: Option<InferTables> = None;
        for imp in impls {
            let id = &self.impls[imp];
            let Some(itr) = &id.trait_ref else { continue };
            let Some(at) = id.assoc_tys.get(&name) else { continue };
            let mut probe = inf.clone();
            let fresh = self.fresh_substs_for(&mut probe, *imp);
            if probe.unify_substs(&subst_substs(&itr.substs, &fresh), substs).is_err() {
                continue;
            }
            // 関連型が impl の型引数そのもの（`type Item = B`）なら、先に want と合わせてから境界を調べる。
            // そうすると `F: FnMut(I.Item) -> B` のような境界で、want と合わない候補を除ける
            let t0 = erase_regions(&subst(at, &fresh));
            let direct = !matches!(probe.resolve(&t0).kind(), TyKind::Projection(..));
            if direct && probe.unify(&t0, want).is_err() {
                continue;
            }
            // impl の境界を満たせないことが分かっている候補は除く
            let mut ok = true;
            for p in self.all_predicates(*imp) {
                if let Predicate::Trait(ptr) = p {
                    let nested = TraitRef { def: ptr.def, substs: subst_substs(&ptr.substs, &fresh) };
                    if matches!(self.select_inner(&mut probe, env, &nested, depth + 1, true), SelectResult::NoImpl) {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
            if !direct {
                let t = self.normalize(&mut probe, env, &t0);
                let t = probe.resolve(&t);
                let fits = match t.kind() {
                    TyKind::Projection(tr2, s2, a2) => self.guide_projection(&mut probe, env, *tr2, s2, *a2, want, depth + 1),
                    _ => probe.unify(&t, want).is_ok(),
                };
                if !fits {
                    continue;
                }
            }
            if found.is_some() {
                return false;
            }
            found = Some(probe);
        }
        match found {
            Some(p) => {
                *inf = p;
                true
            }
            None => false,
        }
    }

    /// 型の中の関連型をできる限り具体化する
    pub fn normalize(&self, inf: &mut InferTables, env: &ParamEnv, t: &Ty) -> Ty {
        struct N<'a> {
            tcx: &'a Tcx,
            inf: &'a mut InferTables,
            env: &'a ParamEnv,
        }
        impl TyFolder for N<'_> {
            fn fold_ty(&mut self, t: &Ty) -> Ty {
                let t = self.super_fold_ty(t);
                if let TyKind::Projection(tr, s, a) = t.kind() {
                    match self.tcx.normalize_projection(self.inf, self.env, *tr, s, *a) {
                        Ok(Some(n)) => return n,
                        Ok(None) => return t.clone(),
                        Err(()) => return t.clone(),
                    }
                }
                t
            }
            // 長さの関連定数 `[A.N]u8`：Self が決まっていれば実装の値にする（§8.4.1）
            fn fold_const(&mut self, c: &Const) -> Const {
                let c = self.super_fold_const(c);
                c.map_leaves(&mut |x| match x {
                    Const::Assoc(d, s, _) => {
                        let s: Substs = s
                            .iter()
                            .map(|a| match a {
                                GenericArg::Ty(t) => GenericArg::Ty(self.inf.resolve(t)),
                                GenericArg::Const(c) => GenericArg::Const(self.inf.deep_const(c)),
                                x => x.clone(),
                            })
                            .collect::<Vec<_>>()
                            .into();
                        self.tcx.eval_assoc_len(*d, &s, 0).unwrap_or_else(|| x.clone())
                    }
                    x => x.clone(),
                })
            }
        }
        let mut has_proj = false;
        t.walk(&mut |x| {
            if matches!(x.kind(), TyKind::Projection(..)) {
                has_proj = true
            }
            if let TyKind::Array(_, c) = x.kind() {
                if c.any_leaf(&|l| matches!(l, Const::Assoc(..))) {
                    has_proj = true
                }
            }
        });
        if !has_proj {
            return t.clone();
        }
        N { tcx: self, inf, env }.fold_ty(t)
    }

    /// 特殊化（§8.6.1）：impl `imp`（代入 `isubsts`）が `has` を満たさなければ、親の impl をたどって
    /// 満たす impl とその代入を返す。親の代入は、子のトレイト参照に親の宣言を単一化して求める
    pub fn inherit_item(&self, inf: &mut InferTables, imp: DefId, isubsts: &Substs, has: &dyn Fn(&ImplData) -> bool) -> Option<(DefId, Substs)> {
        let mut cur = (imp, isubsts.clone());
        for _ in 0..64 {
            if has(&self.impls[&cur.0]) {
                return Some(cur);
            }
            let p = *self.spec_parent.get(&cur.0)?;
            let child = erase_regions_substs(&subst_substs(&self.impls[&cur.0].trait_ref.as_ref()?.substs, &cur.1));
            let fresh = self.fresh_substs_for(inf, p);
            let parent = erase_regions_substs(&subst_substs(&self.impls[&p].trait_ref.as_ref()?.substs, &fresh));
            let n0 = inf.pending_consts.len();
            inf.unify_substs(&parent, &child).ok()?;
            let _ = inf.settle_consts_from(n0);
            let fresh: Substs = fresh
                .iter()
                .map(|a| match a {
                    GenericArg::Ty(t) => GenericArg::Ty(inf.resolve(t)),
                    GenericArg::Const(c) => GenericArg::Const(inf.shallow_const(c)),
                    x => x.clone(),
                })
                .collect::<Vec<_>>()
                .into();
            cur = (p, fresh);
        }
        None
    }

    /// 単相化時：具体型に対する impl を決める
    pub fn resolve_impl(&self, tr: &TraitRef) -> Option<(DefId, Substs)> {
        let mut inf = InferTables { reveal: true, ..Default::default() };
        let env = ParamEnv::default();
        match self.select(&mut inf, &env, tr) {
            SelectResult::Ok(Selection::Impl(i, s)) => {
                let s: Substs = s
                    .iter()
                    .map(|a| match a {
                        GenericArg::Ty(t) => GenericArg::Ty(inf.resolve(t)),
                        GenericArg::Const(c) => GenericArg::Const(inf.shallow_const(c)),
                        x => x.clone(),
                    })
                    .collect::<Vec<_>>()
                    .into();
                Some((i, s))
            }
            _ => None,
        }
    }

    pub fn implements(&self, t: &Ty, trait_name: &str) -> bool {
        let Some(tr) = self.lang(trait_name) else { return false };
        let mut inf = InferTables::default();
        matches!(
            self.select(&mut inf, &ParamEnv::default(), &TraitRef { def: tr, substs: vec![GenericArg::Ty(t.clone())].into() }),
            SelectResult::Ok(_)
        )
    }

    /// 具体型の関連型を正規化する（単相化後）。不透明な型は中身の型にする（§8.13）
    /// 単相化した長さの式（関連定数 `A.N` を含む。§8.4.1）を値にする
    pub fn normalize_concrete_const(&self, c: &Const) -> Const {
        if !c.any_leaf(&|x| matches!(x, Const::Assoc(..))) {
            return c.clone();
        }
        match self.normalize_concrete(&Ty::new(TyKind::Array(Ty::unit(), c.clone()))).kind() {
            TyKind::Array(_, c) => c.clone(),
            _ => c.clone(),
        }
    }

    pub fn normalize_concrete(&self, t: &Ty) -> Ty {
        let t = self.reveal_opaques(t);
        let mut inf = InferTables { reveal: true, ..Default::default() };
        self.normalize(&mut inf, &ParamEnv::default(), &t)
    }

    /// トレイトのメソッド d の `impl Trait` の番号ごとに、実装の戻り値の型 `actual` の中の対応する型を求める。
    /// 戻り値の型に直接現れないもの（`impl Iterator[Item = impl Display]` の `impl Display`）は、外側の
    /// 境界の関連型を実際の型で正規化して突き合わせる（§8.13.1）
    pub fn trait_opaque_pairs(&self, d: DefId, tout: &Ty, s: &Substs, actual: &Ty) -> Option<Vec<(u32, Ty)>> {
        let mut pairs = self.match_trait_opaques(d, tout, s, actual)?;
        let mut w = 0;
        while w < pairs.len() && w < 64 {
            let k = pairs[w].0;
            w += 1;
            let Some(od) = self.opaques.get(&(d, k)) else { continue };
            for p in &od.preds {
                // `impl Fn(i32) -> impl Display`：Fn の戻り値はトレイトの引数なので、推論変数に置いて具体的な実装を選び、求める
                if let Predicate::Trait(tr) = p {
                    let mut left: Vec<u32> = vec![];
                    for x in tr.substs.iter() {
                        if let GenericArg::Ty(t) = x {
                            t.walk(&mut |y| {
                                if let TyKind::Opaque(d2, j, _) = y.kind() {
                                    if *d2 == d && !pairs.iter().any(|(i, _)| i == j) && !left.contains(j) {
                                        left.push(*j);
                                    }
                                }
                            });
                        }
                    }
                    if left.is_empty() {
                        continue;
                    }
                    let mut inf = InferTables { reveal: true, ..Default::default() };
                    let vars: Vec<(u32, Ty)> = left.iter().map(|j| (*j, inf.new_var())).collect();
                    let known = pairs.clone();
                    let fix = |t: &Ty| -> Ty {
                        let mut t = subst(t, s);
                        for (j, g) in &known {
                            t = crate::collect::replace_opaque(&t, d, *j, g);
                        }
                        for (j, v) in &vars {
                            t = crate::collect::replace_opaque(&t, d, *j, v);
                        }
                        self.reveal_opaques(&erase_regions(&t))
                    };
                    let trs: Substs = tr
                        .substs
                        .iter()
                        .map(|x| match x {
                            GenericArg::Ty(t) => GenericArg::Ty(fix(t)),
                            GenericArg::Region(_) => GenericArg::Region(Region::Erased),
                            x => x.clone(),
                        })
                        .collect::<Vec<_>>()
                        .into();
                    if matches!(self.select(&mut inf, &ParamEnv::default(), &TraitRef { def: tr.def, substs: trs }), SelectResult::Ok(_)) {
                        for (j, v) in &vars {
                            let g = erase_regions(&inf.resolve(v));
                            if !g.has_infer() && !pairs.iter().any(|(i, _)| i == j) {
                                pairs.push((*j, g));
                            }
                        }
                    }
                    continue;
                }
                let Predicate::Projection(tr, a, want) = p else { continue };
                let mut missing = false;
                want.walk(&mut |x| {
                    if let TyKind::Opaque(d2, j, _) = x.kind() {
                        missing |= *d2 == d && !pairs.iter().any(|(i, _)| i == j);
                    }
                });
                if !missing {
                    continue;
                }
                let known = pairs.clone();
                let fix = |t: &Ty| -> Ty {
                    let mut t = subst(t, s);
                    for (j, g) in &known {
                        t = crate::collect::replace_opaque(&t, d, *j, g);
                    }
                    erase_regions(&t)
                };
                let trs: Substs = tr
                    .substs
                    .iter()
                    .map(|x| match x {
                        GenericArg::Ty(t) => GenericArg::Ty(fix(t)),
                        GenericArg::Region(_) => GenericArg::Region(Region::Erased),
                        x => x.clone(),
                    })
                    .collect::<Vec<_>>()
                    .into();
                let n = self.normalize_concrete(&Ty::new(TyKind::Projection(tr.def, trs, *a)));
                if let Some(found) = self.match_opaques_in(d, &fix(want), &n) {
                    for (j, g) in found {
                        if !pairs.iter().any(|(i, _)| *i == j) {
                            pairs.push((j, g));
                        }
                    }
                }
            }
        }
        Some(pairs)
    }

    /// 不透明な型を、定義した関数の本体から推論した中身の型に置き換える（単相化後。§8.13）。
    /// まだ推論していなければそのまま
    pub fn reveal_opaques(&self, t: &Ty) -> Ty {
        let mut has = false;
        t.walk(&mut |x| has |= matches!(x.kind(), TyKind::Opaque(..)));
        if !has {
            return t.clone();
        }
        struct R<'a>(&'a Tcx, u32);
        impl TyFolder for R<'_> {
            fn fold_ty(&mut self, t: &Ty) -> Ty {
                let t = self.super_fold_ty(t);
                if let TyKind::Opaque(d, k, s) = t.kind() {
                    // トレイトのメソッドの `impl Trait`（§8.13.1）：Self が具体的なら、実装のメソッドの戻り値の
                    // 型の同じ位置の型（実装自身の `impl Trait` ならさらに中身）にする
                    if self.1 < 32 && self.0.trait_of_method(*d).is_some() && !s.iter().any(|a| matches!(a, GenericArg::Ty(t) if t.has_params() || t.has_infer())) {
                        let inst = self.0.resolve_instance(*d, s);
                        if let crate::mono::InstKind::Item(m) = inst.kind {
                            if m != *d {
                                if let (Some(tsig), Some(isig)) = (self.0.fn_sigs.get(d), self.0.fn_sigs.get(&m)) {
                                    let actual = subst(&isig.output, &inst.substs);
                                    if let Some(pairs) = self.0.trait_opaque_pairs(*d, &tsig.output, s, &actual) {
                                        if let Some((_, h)) = pairs.into_iter().find(|(i, _)| i == k) {
                                            self.1 += 1;
                                            let r = self.fold_ty(&h);
                                            self.1 -= 1;
                                            return r;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if self.1 < 32 {
                        if let Some(h) = self.0.typeck.get(d).and_then(|r| r.opaque_hidden.get(*k as usize)) {
                            let h = subst(h, s);
                            self.1 += 1;
                            let r = self.fold_ty(&h);
                            self.1 -= 1;
                            return r;
                        }
                    }
                }
                t
            }
        }
        R(self, 0).fold_ty(t)
    }
}

/// impl の宣言側の型 `pat`（ライフタイム引数は `Region::Early`）を実際の型 `actual` と構造的に照合し、
/// ライフタイム引数の番号から実際の領域への対応を集める
fn match_regions(pat: &Ty, actual: &Ty, out: &mut HashMap<u32, Region>) {
    match (pat.kind(), actual.kind()) {
        (TyKind::Ref(rp, _, a), TyKind::Ref(ra, _, b)) => {
            if let Region::Early(i) = rp {
                if !matches!(ra, Region::Erased | Region::Late(_)) {
                    out.entry(*i).or_insert_with(|| ra.clone());
                }
            }
            match_regions(a, b, out);
        }
        (TyKind::Adt(d1, s1), TyKind::Adt(d2, s2)) if d1 == d2 => {
            for (x, y) in s1.iter().zip(s2.iter()) {
                match (x, y) {
                    (GenericArg::Ty(a), GenericArg::Ty(b)) => match_regions(a, b, out),
                    (GenericArg::Region(Region::Early(i)), GenericArg::Region(r)) if !matches!(r, Region::Erased | Region::Late(_)) => {
                        out.entry(*i).or_insert_with(|| r.clone());
                    }
                    _ => {}
                }
            }
        }
        (TyKind::Ptr(_, a), TyKind::Ptr(_, b)) | (TyKind::Slice(a), TyKind::Slice(b)) | (TyKind::Array(a, _), TyKind::Array(b, _)) => {
            match_regions(a, b, out)
        }
        (TyKind::Tuple(a), TyKind::Tuple(b)) => {
            for (x, y) in a.iter().zip(b.iter()) {
                match_regions(x, y, out);
            }
        }
        _ => {}
    }
}
