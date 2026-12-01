//! 単相化（詳細設計書 5.4）：main から呼出しグラフをたどり、具体的な型引数の組を集める

use crate::ctx::*;
use crate::mir::*;
use crate::ty::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum InstKind {
    Item(DefId),
    Closure(DefId, u32),
    DropGlue(Ty),
    Intrinsic(DefId),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Instance {
    pub kind: InstKind,
    pub substs: Substs,
}

impl Instance {
    pub fn item(d: DefId, substs: Substs) -> Instance {
        Instance { kind: InstKind::Item(d), substs }
    }
}

pub fn subst_erase(t: &Ty, s: &Substs) -> Ty {
    erase_regions(&subst(t, s))
}

impl Tcx {
    /// 具体的な呼出し先を決める（トレイトメソッドなら impl のメソッドへ）
    pub fn resolve_instance(&self, d: DefId, substs: &Substs) -> Instance {
        let substs: Substs = erase_regions_substs(&self.complete_substs(d, substs))
            .iter()
            .map(|a| match a {
                GenericArg::Ty(t) => GenericArg::Ty(self.normalize_concrete(t)),
                x => x.clone(),
            })
            .collect::<Vec<_>>()
            .into();
        if let Some(sig) = self.fn_sigs.get(&d) {
            if sig.is_intrinsic {
                return Instance { kind: InstKind::Intrinsic(d), substs };
            }
        }
        if let Some(tr) = self.trait_of_method(d) {
            let n_trait = self.generics_of(tr).count();
            let trait_substs: Substs = substs[..n_trait.min(substs.len())].to_vec().into();
            let trait_substs: Substs = trait_substs
                .iter()
                .map(|a| match a {
                    GenericArg::Ty(t) => GenericArg::Ty(self.normalize_concrete(t)),
                    x => x.clone(),
                })
                .collect::<Vec<_>>()
                .into();
            let tref = TraitRef { def: tr, substs: trait_substs.clone() };
            let name = &self.def(d).name;
            if let Some((imp, isubsts)) = self.resolve_impl(&tref) {
                if let Some(m) = self.impls[&imp].items.get(name) {
                    // impl メソッドの代入：impl の引数 + メソッド自身の型引数
                    let own_trait: Vec<GenericArg> = substs[n_trait.min(substs.len())..]
                        .iter()
                        .filter(|a| !matches!(a, GenericArg::Region(_)))
                        .cloned()
                        .collect();
                    let mut v: Vec<GenericArg> = isubsts.iter().map(|a| match a {
                        GenericArg::Region(_) => GenericArg::Region(Region::Erased),
                        x => x.clone(),
                    }).collect();
                    let mut own = own_trait.into_iter();
                    for p in &self.generics_of(*m).params {
                        v.push(match p.kind {
                            GenericParamKind::Lifetime => GenericArg::Region(Region::Erased),
                            _ => own.next().unwrap_or(GenericArg::Ty(Ty::error())),
                        });
                    }
                    return Instance::item(*m, v.into());
                }
            }
            // 既定実装（Self を具体化して使う）
            return Instance::item(d, substs);
        }
        Instance::item(d, substs)
    }

    pub fn instance_mir(&self, inst: &Instance) -> Option<Rc<Body>> {
        match &inst.kind {
            InstKind::Item(d) => self.mir.get(d).cloned(),
            InstKind::Closure(d, e) => self.mir_sub.get(&(*d, *e)).cloned(),
            _ => None,
        }
    }

    pub fn instance_name(&self, inst: &Instance) -> String {
        let mut h: u64 = 0xcbf29ce484222325;
        let s = format!("{:?}", inst.substs);
        for b in s.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        match &inst.kind {
            InstKind::Item(d) => {
                let p = self.def_path(*d).replace(['<', '>', ' ', '[', ']', ',', '&', '(', ')', '"', '\\'], "_");
                format!("_T{}$d{}$h{:x}", p, d.0, h)
            }
            InstKind::Closure(d, e) => format!("_T{}$closure{}$h{:x}", self.def_path(*d).replace(['<', '>', ' '], "_"), e, h),
            InstKind::DropGlue(t) => {
                let mut h2 = h;
                for b in format!("{:?}", t).bytes() {
                    h2 ^= b as u64;
                    h2 = h2.wrapping_mul(0x100000001b3);
                }
                format!("_Tdrop$h{:x}", h2)
            }
            InstKind::Intrinsic(d) => format!("_Tintrinsic.{}", self.def(*d).name),
        }
    }
}

pub struct MonoItems {
    pub fns: Vec<Instance>,
    pub drop_glues: Vec<Ty>,
}

/// 単相化した MIR の中の型を具体化する
pub fn mono_ty(tcx: &Tcx, t: &Ty, substs: &Substs) -> Ty {
    tcx.normalize_concrete(&subst_erase(t, substs))
}

pub fn collect(tcx: &Tcx, roots: Vec<Instance>) -> MonoItems {
    let mut seen: HashSet<Instance> = HashSet::new();
    let mut queue: VecDeque<Instance> = VecDeque::new();
    let mut fns = vec![];
    let mut glues: Vec<Ty> = vec![];
    let mut glue_seen: HashSet<Ty> = HashSet::new();
    for r in roots {
        if seen.insert(r.clone()) {
            queue.push_back(r);
        }
    }
    // パニック処理は常に必要
    if let Some(p) = tcx.lang("panic_impl") {
        let i = Instance::item(p, empty_substs());
        if seen.insert(i.clone()) {
            queue.push_back(i);
        }
    }
    let mut add_glue = |t: Ty, glues: &mut Vec<Ty>, queue: &mut VecDeque<Instance>, seen: &mut HashSet<Instance>| {
        let mut stack = vec![t];
        while let Some(t) = stack.pop() {
            if !tcx.may_need_drop(&t) || !glue_seen.insert(t.clone()) {
                continue;
            }
            glues.push(t.clone());
            match t.kind() {
                TyKind::Adt(d, s) => {
                    if let Some(imp) = tcx.drop_impl_of(*d) {
                        let dr = tcx.lang_item("Drop");
                        let m = tcx.traits[&dr].methods[0].1;
                        let _ = imp;
                        let inst = tcx.resolve_instance(m, &vec![GenericArg::Ty(t.clone())].into());
                        if seen.insert(inst.clone()) {
                            queue.push_back(inst);
                        }
                    }
                    let a = tcx.adt(*d);
                    for v in &a.variants {
                        for f in &v.fields {
                            stack.push(mono_ty(tcx, &f.ty, s));
                        }
                    }
                }
                TyKind::Tuple(v) => stack.extend(v.iter().cloned()),
                TyKind::Array(e, _) => stack.push(e.clone()),
                _ => {}
            }
        }
    };
    while let Some(inst) = queue.pop_front() {
        let Some(body) = tcx.instance_mir(&inst) else {
            fns.push(inst);
            continue;
        };
        let s = inst.substs.clone();
        let mut visit_const = |c: &Constant, queue: &mut VecDeque<Instance>, seen: &mut HashSet<Instance>| match &c.kind {
            ConstKind::FnDef(d, cs) => {
                if matches!(tcx.def(*d).kind, DefKind::Fn | DefKind::AssocFn) {
                    let cs = subst_substs(cs, &s);
                    let i = tcx.resolve_instance(*d, &cs);
                    if seen.insert(i.clone()) {
                        queue.push_back(i);
                    }
                }
            }
            ConstKind::Closure(d, e, cs) => {
                let i = Instance { kind: InstKind::Closure(*d, *e), substs: norm_substs(tcx, &erase_regions_substs(&subst_substs(cs, &s))) };
                if seen.insert(i.clone()) {
                    queue.push_back(i);
                }
            }
            _ => {}
        };
        for b in &body.blocks {
            for st in &b.stmts {
                if let StmtKind::Assign(_, rv) = &st.kind {
                    let mut ops: Vec<&Operand> = vec![];
                    match rv {
                        Rvalue::Use(o) | Rvalue::UnOp(_, o) | Rvalue::Cast(_, o, _) | Rvalue::Repeat(o, _) => ops.push(o),
                        Rvalue::BinOp(_, a, b) | Rvalue::CheckedBinOp(_, a, b) => {
                            ops.push(a);
                            ops.push(b)
                        }
                        Rvalue::Aggregate(_, v) | Rvalue::InlineAsm(_, _, v) => ops.extend(v.iter()),
                        _ => {}
                    }
                    for o in ops {
                        if let Operand::Const(c) = o {
                            visit_const(c, &mut queue, &mut seen);
                        }
                    }
                }
            }
            match &b.term().kind {
                TermKind::Call { func, args, .. } => {
                    if let Operand::Const(c) = func {
                        visit_const(c, &mut queue, &mut seen);
                        // drop_in_place は解放処理を必要とする
                        if let ConstKind::FnDef(d, cs) = &c.kind {
                            if tcx.fn_sigs.get(d).map(|x| x.is_intrinsic).unwrap_or(false) && tcx.def(*d).name == "drop_in_place" {
                                let cs = subst_substs(cs, &s);
                                if let Some(GenericArg::Ty(t)) = cs.first() {
                                    add_glue(tcx.normalize_concrete(&erase_regions(t)), &mut glues, &mut queue, &mut seen);
                                }
                            }
                        }
                    }
                    for a in args {
                        if let Operand::Const(c) = a {
                            visit_const(c, &mut queue, &mut seen);
                        }
                    }
                }
                TermKind::Drop { place, .. } => {
                    let t = mono_ty(tcx, &place_ty(&body, tcx, place), &s);
                    add_glue(t, &mut glues, &mut queue, &mut seen);
                }
                _ => {}
            }
        }
        fns.push(inst);
    }
    let _ = HashMap::<u8, u8>::new();
    MonoItems { fns, drop_glues: glues }
}

pub fn norm_substs(tcx: &Tcx, s: &Substs) -> Substs {
    s.iter()
        .map(|a| match a {
            GenericArg::Ty(t) => GenericArg::Ty(tcx.normalize_concrete(t)),
            x => x.clone(),
        })
        .collect::<Vec<_>>()
        .into()
}
