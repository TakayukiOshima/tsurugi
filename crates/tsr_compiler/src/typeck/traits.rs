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
}

impl Tcx {
    pub fn param_env(&self, d: DefId) -> ParamEnv {
        let mut preds: Vec<TraitRef> = vec![];
        for p in self.all_predicates(d) {
            if let Predicate::Trait(tr) = p {
                self.elaborate(&tr, &mut preds, 0);
            }
        }
        ParamEnv { preds }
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
        self.all_generic_params(d)
            .iter()
            .map(|p| match &p.kind {
                GenericParamKind::Type => GenericArg::Ty(inf.new_var()),
                GenericParamKind::Lifetime => GenericArg::Region(Region::Erased),
                GenericParamKind::Const(_) => GenericArg::Const(inf.new_const_var()),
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
            TyKind::Closure(..) => false,
            TyKind::Param(..) | TyKind::Projection(..) => {
                let Some(copy) = self.lang("Copy") else { return Some(false) };
                env.preds.iter().any(|p| p.def == copy && p.self_ty() == t)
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
        // Copy は構造的に判定する
        if self.is_lang(tr.def, "Copy") && !matches!(self_ty.kind(), TyKind::Adt(..)) {
            return match self.builtin_copy(inf, env, &self_ty, depth) {
                Some(true) => SelectResult::Ok(Selection::Builtin),
                Some(false) => SelectResult::NoImpl,
                None => SelectResult::Ambiguous,
            };
        }
        // dyn Trait
        if let TyKind::Dyn(d, _) = self_ty.kind() {
            let mut all = vec![];
            self.elaborate(&TraitRef { def: *d, substs: vec![GenericArg::Ty(self_ty.clone())].into() }, &mut all, 0);
            if all.iter().any(|t| t.def == tr.def) {
                return SelectResult::Ok(Selection::Dyn);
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
            if probe.unify_substs(&itr_s, &tr.substs).is_err() {
                continue;
            }
            // 入れ子の義務（impl の境界）
            let mut ambiguous = false;
            let mut ok = true;
            for p in self.all_predicates(*imp) {
                if let Predicate::Trait(ptr) = p {
                    let nested = TraitRef { def: ptr.def, substs: subst_substs(&ptr.substs, &fresh) };
                    match self.select_inner(&mut probe, env, &nested, depth + 1, true) {
                        SelectResult::Ok(_) => {}
                        SelectResult::NoImpl => {
                            ok = false;
                            break;
                        }
                        SelectResult::Ambiguous => ambiguous = true,
                    }
                }
            }
            if ok {
                cands.push((*imp, fresh, probe, ambiguous));
            }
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
        let trf = TraitRef { def: tr, substs: substs.clone() };
        let name = self.def(assoc).name.clone();
        match self.select(inf, env, &trf) {
            SelectResult::Ok(Selection::Impl(imp, isubsts)) => {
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
                let t = inf.resolve(&subst(t, &isubsts));
                let n = self.normalize(inf, env, &t);
                Ok(Some(inf.resolve(&n)))
            }
            SelectResult::Ok(_) => Ok(Some(Ty::new(TyKind::Projection(tr, substs, assoc)))),
            SelectResult::Ambiguous => Ok(None),
            SelectResult::NoImpl => Err(()),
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
        }
        let mut has_proj = false;
        t.walk(&mut |x| {
            if matches!(x.kind(), TyKind::Projection(..)) {
                has_proj = true
            }
        });
        if !has_proj {
            return t.clone();
        }
        N { tcx: self, inf, env }.fold_ty(t)
    }

    /// 単相化時：具体型に対する impl を決める
    pub fn resolve_impl(&self, tr: &TraitRef) -> Option<(DefId, Substs)> {
        let mut inf = InferTables::default();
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

    /// 具体型の関連型を正規化する（単相化後）
    pub fn normalize_concrete(&self, t: &Ty) -> Ty {
        let mut inf = InferTables::default();
        self.normalize(&mut inf, &ParamEnv::default(), t)
    }
}

/// impl の宣言側の型 `pat`（ライフタイム引数は `Region::Early`）を実際の型 `actual` と構造的に照合し、
/// ライフタイム引数の番号から実際の領域への対応を集める
fn match_regions(pat: &Ty, actual: &Ty, out: &mut HashMap<u32, Region>) {
    match (pat.kind(), actual.kind()) {
        (TyKind::Ref(rp, _, a), TyKind::Ref(ra, _, b)) => {
            if let Region::Early(i) = rp {
                if !matches!(ra, Region::Erased) {
                    out.entry(*i).or_insert_with(|| ra.clone());
                }
            }
            match_regions(a, b, out);
        }
        (TyKind::Adt(d1, s1), TyKind::Adt(d2, s2)) if d1 == d2 => {
            for (x, y) in s1.iter().zip(s2.iter()) {
                match (x, y) {
                    (GenericArg::Ty(a), GenericArg::Ty(b)) => match_regions(a, b, out),
                    (GenericArg::Region(Region::Early(i)), GenericArg::Region(r)) if !matches!(r, Region::Erased) => {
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
