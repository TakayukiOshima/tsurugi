//! 静的解析による警告（T-08）

use crate::ctx::*;
use crate::hir::{ExprKind, PatKind};
use crate::typeck::Adjust;
use crate::ty::*;
use std::collections::HashSet;
use tsr_diag::Diagnostic;

pub fn lints(tcx: &Tcx) -> Vec<Diagnostic> {
    let mut out = vec![];
    let mut defs: Vec<&DefId> = tcx.hir.keys().collect();
    defs.sort();
    for d in defs {
        if !tcx.is_user_def(*d) {
            continue;
        }
        let body = &tcx.hir[d];
        let Some(tr) = tcx.typeck.get(d) else { continue };
        // 使われていない変数
        let mut used: HashSet<u32> = HashSet::new();
        let mut mutated: HashSet<u32> = HashSet::new();
        let root_local = |mut e: u32| -> Option<u32> {
            loop {
                match &body.expr(e).kind {
                    ExprKind::Local(l) => return Some(*l),
                    ExprKind::Field(b, _) | ExprKind::TupleField(b, _) | ExprKind::Index(b, _) => e = *b,
                    // DerefMut による参照外し（Box など）は元の変数を可変借用する
                    ExprKind::Unary(tsr_syntax::ast::UnOp::Deref, b) if tr.deref_overloads.contains_key(&e) => e = *b,
                    _ => return None,
                }
            }
        };
        for (i, ex) in body.exprs.iter().enumerate() {
            match &ex.kind {
                ExprKind::Local(l) => {
                    used.insert(*l);
                }
                ExprKind::Assign(l, _) | ExprKind::AssignOp(_, l, _) => {
                    if let Some(r) = root_local(*l) {
                        mutated.insert(r);
                    }
                }
                // FnMut の呼出しは呼び出す値を可変借用する
                ExprKind::Call(callee, _) if tr.closure_calls.get(&(i as u32)).map(|c| c.mode == crate::typeck::CallMode::Mut && c.derefs == 0).unwrap_or(false) => {
                    if let Some(r) = root_local(*callee) {
                        mutated.insert(r);
                    }
                }
                ExprKind::AddrOf(true, x) => {
                    if let Some(r) = root_local(*x) {
                        mutated.insert(r);
                    }
                }
                ExprKind::Index(..) => {
                    if tr.index_overloads.contains_key(&(i as u32)) {
                        if let Some(r) = root_local(i as u32) {
                            mutated.insert(r);
                        }
                    }
                }
                _ => {}
            }
            if let Some(adj) = tr.adjustments.get(&(i as u32)) {
                if adj.iter().any(|a| matches!(a, Adjust::Borrow(Mutbl::Mut))) {
                    if let Some(r) = root_local(i as u32) {
                        mutated.insert(r);
                    }
                }
            }
        }
        // for ループ・match の可変束縛は反復ごとに代入されるため対象外にする
        let mut binding_pats: HashSet<u32> = HashSet::new();
        for p in &body.pats {
            if let PatKind::Binding { local, .. } = p.kind {
                binding_pats.insert(local);
            }
        }
        for (i, l) in body.locals.iter().enumerate() {
            let i = i as u32;
            if l.name.starts_with('_') || l.name == "self" || l.span.is_dummy() {
                continue;
            }
            if tcx.sm.file(l.span.file).is_library {
                continue;
            }
            if !used.contains(&i) {
                out.push(
                    Diagnostic::warning("W0001", "lint-unused-variable")
                        .arg("name", &l.name)
                        .span(l.span)
                        .fix(l.span, format!("_{}", l.name), "lint-unused-variable.fix"),
                );
            } else if l.mutable && !mutated.contains(&i) {
                out.push(Diagnostic::warning("W0002", "lint-unused-mut").arg("name", &l.name).span(l.span));
            }
        }
    }
    // unsafe fn には # Safety 節を書く（基本設計書 5.5）
    for (i, def) in tcx.defs.iter().enumerate() {
        let d = DefId(i as u32);
        if !matches!(def.kind, DefKind::Fn | DefKind::AssocFn) || !tcx.is_user_def(d) {
            continue;
        }
        if let DefAst::Fn(f) = &def.ast {
            if f.is_unsafe && f.abi.is_none() && f.body.is_some() && !def.doc.contains("# Safety") {
                out.push(Diagnostic::warning("W0010", "lint-unsafe-fn-no-safety").arg("name", &def.name).span(def.span));
            }
        }
    }
    out
}
