//! グローバルアロケータの差し替え（L-M-09、§13.6）
//!
//! 利用者が `@global_allocator static A: T = …` を置くと、標準ライブラリのヒープ確保の入口
//! （`std.alloc.alloc_raw`・`dealloc_raw`・`realloc_raw`。lang 項目 `global_alloc`・`global_dealloc`・`global_realloc`）
//! の MIR の中の既定のアロケータ（static `SYSTEM`・型 `System`）を、利用者の static とその型に置き換える。
//! 入口の本体は `allocate_with[System](&SYSTEM, …)` の形なので、型 `System` を `T` に、`SYSTEM` のアドレスを `A` の
//! アドレスに置き換えるだけで、トレイトのメソッドの呼出しは単相化のときに `T` の実装へ解決される。
//!
//! 検査（E2075）：static であること、1 つだけであること、型が `Allocator` と `Share` を実装すること。

use crate::ctx::{DefKind, Tcx};
use crate::mir::{AggKind, Body, ConstKind, Constant, Operand, Place, Proj, Rvalue, StmtKind, TermKind};
use crate::ty::{DefId, Ty, TyFolder, TyKind};
use std::rc::Rc;
use tsr_diag::Diagnostic;

struct Replace {
    from: DefId,
    to: Ty,
}

impl TyFolder for Replace {
    fn fold_ty(&mut self, t: &Ty) -> Ty {
        if let TyKind::Adt(d, _) = t.kind() {
            if *d == self.from {
                return self.to.clone();
            }
        }
        self.super_fold_ty(t)
    }
}

pub fn apply(tcx: &mut Tcx) {
    let cands: Vec<DefId> = (0..tcx.defs.len() as u32).map(DefId).filter(|d| tcx.def(*d).has_attr("global_allocator")).collect();
    if cands.is_empty() {
        return;
    }
    let mut ok = true;
    for d in &cands {
        if tcx.def(*d).kind != DefKind::Static {
            tcx.diags.emit(Diagnostic::error("E2075", "typeck-global-allocator-not-static").span(tcx.def(*d).span));
            ok = false;
        }
    }
    if cands.len() > 1 {
        tcx.diags.emit(Diagnostic::error("E2075", "typeck-global-allocator-multiple").span(tcx.def(cands[1]).span));
        ok = false;
    }
    if !ok {
        return;
    }
    let g = cands[0];
    let Some(gty) = tcx.const_tys.get(&g).cloned() else { return };
    for (tr, name) in [("Allocator", "Allocator"), ("Share", "Share")] {
        if !tcx.implements(&gty, tr) {
            tcx.diags.emit(
                Diagnostic::error("E2075", "typeck-global-allocator-trait")
                    .arg("ty", tcx.ty_str(&gty))
                    .arg("trait", name)
                    .span(tcx.def(g).span),
            );
            ok = false;
        }
    }
    if !ok {
        return;
    }
    let (Some(sys_ty), Some(sys_static)) = (tcx.lang("alloc_system"), tcx.lang("alloc_system_static")) else { return };
    for l in ["global_alloc", "global_dealloc", "global_realloc"] {
        let Some(f) = tcx.lang(l) else { continue };
        let Some(b) = tcx.mir.get(&f) else { continue };
        let mut b: Body = (**b).clone();
        let mut r = Replace { from: sys_ty, to: gty.clone() };
        rewrite(&mut b, &mut r, sys_static, g);
        tcx.mir.insert(f, Rc::new(b));
    }
}

fn rewrite(b: &mut Body, r: &mut Replace, from: DefId, to: DefId) {
    for l in b.locals.iter_mut() {
        l.ty = r.fold_ty(&l.ty);
    }
    for bb in b.blocks.iter_mut() {
        for s in bb.stmts.iter_mut() {
            if let StmtKind::Assign(p, rv) = &mut s.kind {
                place(p, r);
                rvalue(rv, r, from, to);
            }
        }
        if let Some(t) = bb.term.as_mut() {
            match &mut t.kind {
                TermKind::SwitchInt { discr, .. } => operand(discr, r, from, to),
                TermKind::Call { func, args, dest, .. } => {
                    operand(func, r, from, to);
                    args.iter_mut().for_each(|a| operand(a, r, from, to));
                    place(dest, r);
                }
                TermKind::Drop { place: p, .. } => place(p, r),
                TermKind::Assert { cond, .. } => operand(cond, r, from, to),
                _ => {}
            }
        }
    }
}

fn place(p: &mut Place, r: &mut Replace) {
    if p.proj.iter().any(|x| matches!(x, Proj::Field(..))) {
        let v: Vec<Proj> = p.proj.iter().map(|x| if let Proj::Field(i, t) = x { Proj::Field(*i, r.fold_ty(t)) } else { x.clone() }).collect();
        p.proj = v.into();
    }
}

fn operand(o: &mut Operand, r: &mut Replace, from: DefId, to: DefId) {
    match o {
        Operand::Copy(p) | Operand::Move(p) => place(p, r),
        Operand::Const(c) => constant(c, r, from, to),
    }
}

fn constant(c: &mut Constant, r: &mut Replace, from: DefId, to: DefId) {
    c.ty = r.fold_ty(&c.ty);
    match &mut c.kind {
        ConstKind::StaticAddr(d) if *d == from => *d = to,
        ConstKind::FnDef(_, s) | ConstKind::Item(_, s) | ConstKind::Comptime(_, _, s) | ConstKind::Closure(_, _, s) => {
            *s = r.fold_substs(s);
        }
        _ => {}
    }
}

fn rvalue(rv: &mut Rvalue, r: &mut Replace, from: DefId, to: DefId) {
    match rv {
        Rvalue::Use(o) | Rvalue::UnOp(_, o) | Rvalue::Repeat(o, _) | Rvalue::VtableLoad(o, _) => operand(o, r, from, to),
        Rvalue::Ref(_, p) | Rvalue::AddrOf(_, p) | Rvalue::Len(p) | Rvalue::Discriminant(p) => place(p, r),
        Rvalue::BinOp(_, a, b) | Rvalue::CheckedBinOp(_, a, b) => {
            operand(a, r, from, to);
            operand(b, r, from, to);
        }
        Rvalue::Cast(_, o, t) => {
            operand(o, r, from, to);
            *t = r.fold_ty(t);
        }
        Rvalue::Aggregate(k, ops) => {
            match k {
                AggKind::Array(t) => *t = r.fold_ty(t),
                AggKind::Adt(_, _, s) => *s = r.fold_substs(s),
                AggKind::Tuple => {}
            }
            ops.iter_mut().for_each(|o| operand(o, r, from, to));
        }
        Rvalue::InlineAsm(_, _, ops) => ops.iter_mut().for_each(|o| operand(o, r, from, to)),
    }
}
