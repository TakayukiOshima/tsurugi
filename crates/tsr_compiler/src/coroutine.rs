//! async の本体の状態機械への変換（§7.13）。
//!
//! 構文解析は `async` の本体を `std.task.Future.coroutine(move |__cx: *mut Context| -> R { … })` に、
//! `.await` を「poll して、まだなら `std.task.suspend(__cx)` を呼ぶループ」に置き換える。
//! このパスは、借用検査の後のクロージャ本体のうち `suspend` を呼ぶものを、何度でも呼べる再開可能な関数に書き換える：
//!
//! - 引数の Context（最後の引数）を除くすべての局所変数（戻り値の場所・環境を含む）を、ヒープ上のフレーム
//!   （タプル `(状態: u32, 局所変数…)`）のフィールドに置き換える。フレームは最初の呼出しで
//!   `std.task.frame_alloc` で確保し、そのアドレスを Context が指す場所（Future の frame）に書く。
//!   環境（値で受け取る）は最初の呼出しでフレームへ移すので、以後の呼出しは環境を読まない
//! - `suspend` の呼出しは「状態 k を書き、Context の pending を立てて戻る」になり、
//!   入口は状態で分岐して、k の続き（suspend の呼出しの次）へ飛ぶ
//! - 本来の Return の前で、フレームの戻り値を本物の戻り値の場所へ移す
//!
//! 中断中の Future を drop するときは、Context の cancel を立てて本体を1回呼ぶ。本体は中断点から再開し、
//! `.await` の脱糖にある「取消しなら return」で抜けるので、そこで生きている局所変数は普通の return と同じに drop される。
//!
//! 借用検査と drop の展開は変換前の（まっすぐな）本体で済んでいる。フレームはヒープ上で動かないので、
//! 中断点をまたぐ局所変数への参照もそのまま正しい。中断点で生きている局所変数の型は Send でなければならない
//! （Future は他のスレッドへ送れるため。E2019）。

use crate::ctx::Tcx;
use crate::mir::*;
use crate::ty::*;
use std::collections::HashMap;
use std::rc::Rc;
use tsr_diag::{Diagnostic, Span};

pub fn transform_all(tcx: &mut Tcx) {
    let Some(susp) = tcx.lang("coroutine_suspend") else { return };
    let Some(alloc) = tcx.lang("coroutine_frame_alloc") else { return };
    let mut keys: Vec<(DefId, u32)> = tcx.mir_sub.keys().copied().collect();
    keys.sort();
    let mut out = vec![];
    for k in keys {
        let b = &tcx.mir_sub[&k];
        if !matches!(b.kind, BodyKind::Closure(_)) || !b.blocks.iter().any(|bb| is_suspend(bb, susp)) {
            continue;
        }
        check_send(tcx, b, susp);
        let nb = transform(b, susp, alloc);
        out.push((k, nb));
    }
    for (k, b) in out {
        tcx.mir_sub.insert(k, Rc::new(b));
    }
}

fn is_suspend(bb: &BlockData, susp: DefId) -> bool {
    matches!(&bb.term, Some(Terminator { kind: TermKind::Call { func: Operand::Const(Constant { kind: ConstKind::FnDef(d, _), .. }), .. }, .. }) if *d == susp)
}

/// 中断点ごとに、記憶域が生きている（StorageLive の後で StorageDead の前の）局所変数を求める
fn live_at_suspends(b: &Body, susp: DefId) -> Vec<(BB, Vec<bool>)> {
    let n = b.locals.len();
    // StorageLive を持たない局所変数（引数・戻り値など）は常に生きているとみなす
    let mut has_marker = vec![false; n];
    for bb in &b.blocks {
        for s in &bb.stmts {
            if let StmtKind::StorageLive(l) | StmtKind::StorageDead(l) = s.kind {
                has_marker[l as usize] = true;
            }
        }
    }
    let init: Vec<bool> = (0..n).map(|l| !has_marker[l]).collect();
    let mut entry: Vec<Option<Vec<bool>>> = vec![None; b.blocks.len()];
    entry[0] = Some(init);
    let mut work = vec![0 as BB];
    let transfer = |bb: &BlockData, mut s: Vec<bool>| -> Vec<bool> {
        for st in &bb.stmts {
            match st.kind {
                StmtKind::StorageLive(l) => s[l as usize] = true,
                StmtKind::StorageDead(l) => s[l as usize] = false,
                _ => {}
            }
        }
        s
    };
    while let Some(i) = work.pop() {
        let bb = &b.blocks[i as usize];
        let Some(inp) = entry[i as usize].clone() else { continue };
        let outp = transfer(bb, inp);
        if let Some(t) = &bb.term {
            for s in t.successors() {
                let cur = &mut entry[s as usize];
                let changed = match cur {
                    None => {
                        *cur = Some(outp.clone());
                        true
                    }
                    Some(v) => {
                        let mut ch = false;
                        for (a, x) in v.iter_mut().zip(outp.iter()) {
                            if *x && !*a {
                                *a = true;
                                ch = true;
                            }
                        }
                        ch
                    }
                };
                if changed {
                    work.push(s);
                }
            }
        }
    }
    let mut res = vec![];
    for (i, bb) in b.blocks.iter().enumerate() {
        if is_suspend(bb, susp) {
            if let Some(inp) = entry[i].clone() {
                res.push((i as BB, transfer(bb, inp)));
            }
        }
    }
    res
}

/// 中断点をまたいで生きている局所変数の型が Send であることを確かめる（E2019）
fn check_send(tcx: &Tcx, b: &Body, susp: DefId) {
    let Some(send) = tcx.lang("Send") else { return };
    let env = tcx.param_env(b.owner);
    let inf = crate::typeck::infer::InferTables::default();
    let cx = b.arg_count as Local;
    let mut reported = std::collections::HashSet::new();
    for (_, live) in live_at_suspends(b, susp) {
        for (l, alive) in live.iter().enumerate() {
            let l = l as Local;
            // 戻り値の場所・環境（捕捉した値はクロージャの Send で検査済み）・Context は除く
            if !*alive || l == RETURN_PLACE || l == cx || (b.arg_count >= 2 && l == 1) {
                continue;
            }
            let ld = &b.locals[l as usize];
            if tcx.builtin_auto(&inf, &env, send, &ld.ty, 0) == Some(false) && reported.insert(l) {
                let span = if ld.span.is_dummy() { b.span } else { ld.span };
                tcx.diags.emit(
                    Diagnostic::error("E2019", "typeck-async-not-send-across-await")
                        .arg("ty", tcx.ty_str(&ld.ty))
                        .arg("name", ld.name.clone().unwrap_or_else(|| "_".into()))
                        .span(span),
                );
            }
        }
    }
}

struct Rewriter {
    /// 局所変数 → フレームのフィールド番号
    slot: HashMap<Local, u32>,
    fp: Local,
    tys: Vec<Ty>,
    /// 添字の写し（Proj::Index はフィールドを指せないので、使う直前に普通の局所変数へ写す）
    new_locals: Vec<LocalDecl>,
    base: usize,
}

impl Rewriter {
    fn frame_field(&self, l: Local) -> Place {
        let f = self.slot[&l];
        Place { local: self.fp, proj: vec![Proj::Deref, Proj::Field(f, self.tys[f as usize].clone())].into() }
    }
    fn place(&mut self, p: &Place, pre: &mut Vec<Statement>, span: Span) -> Place {
        let mut proj: Vec<Proj> = vec![];
        for pr in p.proj.iter() {
            match pr {
                Proj::Index(i) if self.slot.contains_key(i) => {
                    let ty = self.tys[self.slot[i] as usize].clone();
                    let t = (self.base + self.new_locals.len()) as Local;
                    self.new_locals.push(LocalDecl { ty, mutable: true, name: None, span, is_user: false });
                    pre.push(Statement { kind: StmtKind::Assign(Place::local(t), Rvalue::Use(Operand::Copy(self.frame_field(*i)))), span });
                    proj.push(Proj::Index(t));
                }
                _ => proj.push(pr.clone()),
            }
        }
        if self.slot.contains_key(&p.local) {
            let mut v = self.frame_field(p.local).proj.to_vec();
            v.extend(proj);
            Place { local: self.fp, proj: v.into() }
        } else {
            Place { local: p.local, proj: proj.into() }
        }
    }
    fn operand(&mut self, o: &Operand, pre: &mut Vec<Statement>, span: Span) -> Operand {
        match o {
            Operand::Copy(p) => Operand::Copy(self.place(p, pre, span)),
            Operand::Move(p) => Operand::Move(self.place(p, pre, span)),
            Operand::Const(_) => o.clone(),
        }
    }
    fn rvalue(&mut self, r: &Rvalue, pre: &mut Vec<Statement>, span: Span) -> Rvalue {
        match r {
            Rvalue::Use(o) => Rvalue::Use(self.operand(o, pre, span)),
            Rvalue::Ref(k, p) => Rvalue::Ref(*k, self.place(p, pre, span)),
            Rvalue::AddrOf(m, p) => Rvalue::AddrOf(*m, self.place(p, pre, span)),
            Rvalue::BinOp(op, a, b) => Rvalue::BinOp(*op, self.operand(a, pre, span), self.operand(b, pre, span)),
            Rvalue::CheckedBinOp(op, a, b) => Rvalue::CheckedBinOp(*op, self.operand(a, pre, span), self.operand(b, pre, span)),
            Rvalue::UnOp(op, a) => Rvalue::UnOp(*op, self.operand(a, pre, span)),
            Rvalue::Cast(k, a, t) => Rvalue::Cast(*k, self.operand(a, pre, span), t.clone()),
            Rvalue::Aggregate(k, os) => Rvalue::Aggregate(k.clone(), os.iter().map(|o| self.operand(o, pre, span)).collect()),
            Rvalue::Len(p) => Rvalue::Len(self.place(p, pre, span)),
            Rvalue::Discriminant(p) => Rvalue::Discriminant(self.place(p, pre, span)),
            Rvalue::Repeat(o, n) => Rvalue::Repeat(self.operand(o, pre, span), *n),
            Rvalue::InlineAsm(a, c, os) => Rvalue::InlineAsm(a.clone(), c.clone(), os.iter().map(|o| self.operand(o, pre, span)).collect()),
            Rvalue::VtableLoad(o, i) => Rvalue::VtableLoad(self.operand(o, pre, span), *i),
        }
    }
}

fn stmt(kind: StmtKind, span: Span) -> Statement {
    Statement { kind, span }
}

fn assign(p: Place, r: Rvalue, span: Span) -> Statement {
    stmt(StmtKind::Assign(p, r), span)
}

fn block(stmts: Vec<Statement>, term: TermKind, span: Span) -> BlockData {
    BlockData { stmts, term: Some(Terminator { kind: term, span }), is_unsafe: true }
}

fn transform(b: &Body, susp: DefId, alloc: DefId) -> Body {
    let span = b.span;
    let cx = b.arg_count as Local;
    let has_env = b.arg_count >= 2;
    // フレームに置く局所変数：Context 以外すべて
    let mut tys = vec![Ty::int(IntTy::U32)];
    let mut slot = HashMap::new();
    for (l, ld) in b.locals.iter().enumerate() {
        let l = l as Local;
        if l == cx {
            continue;
        }
        slot.insert(l, tys.len() as u32);
        tys.push(ld.ty.clone());
    }
    let frame_ty = Ty::new(TyKind::Tuple(tys.clone()));
    let fp_ty = Ty::new(TyKind::Ptr(Mutbl::Mut, frame_ty.clone()));
    let mut nb = b.clone();
    let mut decl = |nb: &mut Body, ty: Ty| -> Local {
        nb.locals.push(LocalDecl { ty, mutable: true, name: None, span, is_user: false });
        (nb.locals.len() - 1) as Local
    };
    let fp = decl(&mut nb, fp_ty.clone());
    let raw = decl(&mut nb, Ty::usize());
    let isnull = decl(&mut nb, Ty::bool());
    let state = decl(&mut nb, Ty::int(IntTy::U32));
    let mut rw = Rewriter { slot, fp, tys: tys.clone(), new_locals: vec![], base: nb.locals.len() };

    let state_place = Place { local: fp, proj: vec![Proj::Deref, Proj::Field(0, Ty::int(IntTy::U32))].into() };
    let pending_place = Place { local: cx, proj: vec![Proj::Deref, Proj::Field(0, Ty::bool())].into() };
    let pusize = Ty::new(TyKind::Ptr(Mutbl::Mut, Ty::usize()));
    let frame_slot = Place { local: cx, proj: vec![Proj::Deref, Proj::Field(1, pusize), Proj::Deref].into() };
    let u32c = |v: u128| Operand::Const(Constant { kind: ConstKind::Int(v), ty: Ty::int(IntTy::U32) });

    // 本体の書換え（古いブロック 0 は末尾へ移す）
    let old_n = b.blocks.len() as BB;
    let moved0 = old_n;
    let mut blocks: Vec<BlockData> = vec![];
    let mut resumes: Vec<(u128, BB)> = vec![];
    // extra[0] は移した古いブロック 0（番号 old_n）、その後に再開ブロックが続く
    let mut extra: Vec<BlockData> = vec![block(vec![], TermKind::Unreachable, span)];
    let renum = |x: BB| if x == 0 { moved0 } else { x };
    for (i, bb) in b.blocks.iter().enumerate() {
        let mut stmts = vec![];
        for s in &bb.stmts {
            match &s.kind {
                StmtKind::StorageLive(l) | StmtKind::StorageDead(l) if rw.slot.contains_key(l) => {}
                StmtKind::Assign(p, r) => {
                    let mut pre = vec![];
                    let r2 = rw.rvalue(r, &mut pre, s.span);
                    let p2 = rw.place(p, &mut pre, s.span);
                    stmts.extend(pre);
                    stmts.push(stmt(StmtKind::Assign(p2, r2), s.span));
                }
                k => stmts.push(stmt(k.clone(), s.span)),
            }
        }
        let t = bb.term();
        let tspan = t.span;
        let mut pre = vec![];
        let kind = if is_suspend(bb, susp) {
            let TermKind::Call { dest, target, .. } = &t.kind else { unreachable!() };
            let k = resumes.len() as u128 + 1;
            let dest2 = rw.place(dest, &mut pre, tspan);
            let tgt = target.map(renum).unwrap_or(0);
            // 再開ブロック：suspend の値 () を書いて続きへ
            let rb = old_n + extra.len() as BB;
            extra.push(BlockData {
                stmts: vec![assign(dest2, Rvalue::Use(Operand::unit()), tspan)],
                term: Some(Terminator { kind: if target.is_some() { TermKind::Goto(tgt) } else { TermKind::Unreachable }, span: tspan }),
                is_unsafe: true,
            });
            resumes.push((k, rb));
            pre.push(assign(state_place.clone(), Rvalue::Use(u32c(k)), tspan));
            pre.push(assign(pending_place.clone(), Rvalue::Use(Operand::bool(true)), tspan));
            TermKind::Return
        } else {
            match &t.kind {
                TermKind::Goto(x) => TermKind::Goto(renum(*x)),
                TermKind::SwitchInt { discr, targets, otherwise } => TermKind::SwitchInt {
                    discr: rw.operand(discr, &mut pre, tspan),
                    targets: targets.iter().map(|(v, x)| (*v, renum(*x))).collect(),
                    otherwise: renum(*otherwise),
                },
                TermKind::Call { func, args, dest, target } => TermKind::Call {
                    func: rw.operand(func, &mut pre, tspan),
                    args: args.iter().map(|a| rw.operand(a, &mut pre, tspan)).collect(),
                    dest: rw.place(dest, &mut pre, tspan),
                    target: target.map(renum),
                },
                TermKind::Drop { place, target } => TermKind::Drop { place: rw.place(place, &mut pre, tspan), target: renum(*target) },
                TermKind::Assert { cond, expected, msg, target } => {
                    let msg = match msg {
                        AssertMsg::Bounds { len, index } => AssertMsg::Bounds { len: rw.operand(len, &mut pre, tspan), index: rw.operand(index, &mut pre, tspan) },
                        m => m.clone(),
                    };
                    TermKind::Assert { cond: rw.operand(cond, &mut pre, tspan), expected: *expected, msg, target: renum(*target) }
                }
                TermKind::Return => {
                    // 終わった：フレームの戻り値を本物の戻り値の場所へ
                    pre.push(assign(Place::local(RETURN_PLACE), Rvalue::Use(Operand::Move(rw.frame_field(RETURN_PLACE))), tspan));
                    TermKind::Return
                }
                TermKind::Unreachable => TermKind::Unreachable,
            }
        };
        stmts.extend(pre);
        let nbd = BlockData { stmts, term: Some(Terminator { kind, span: tspan }), is_unsafe: bb.is_unsafe };
        if i == 0 {
            blocks.push(block(vec![], TermKind::Unreachable, span)); // 入口で置き換える
            extra[0] = nbd;
        } else {
            blocks.push(nbd);
        }
    }
    blocks.extend(extra);
    // 入口：フレームがなければ確保して初期化（環境を移す）、あれば状態で分岐する
    let b_alloc = blocks.len() as BB;
    let b_init = b_alloc + 1;
    let b_load = b_alloc + 2;
    let b_bad = b_alloc + 3;
    blocks[0] = block(
        vec![
            assign(Place::local(raw), Rvalue::Use(Operand::Copy(frame_slot.clone())), span),
            assign(Place::local(isnull), Rvalue::BinOp(tsr_syntax::ast::BinOp::Eq, Operand::Copy(Place::local(raw)), Operand::int(0, Ty::usize())), span),
        ],
        TermKind::SwitchInt { discr: Operand::Copy(Place::local(isnull)), targets: vec![(0, b_load)], otherwise: b_alloc },
        span,
    );
    let substs: Substs = vec![GenericArg::Ty(frame_ty.clone())].into();
    let alloc_fn = Operand::Const(Constant { kind: ConstKind::FnDef(alloc, substs.clone()), ty: Ty::new(TyKind::FnDef(alloc, substs)) });
    blocks.push(block(vec![], TermKind::Call { func: alloc_fn, args: vec![], dest: Place::local(fp), target: Some(b_init) }, span));
    let mut init = vec![
        assign(Place::local(raw), Rvalue::Cast(CastKind::Misc, Operand::Copy(Place::local(fp)), Ty::usize()), span),
        assign(frame_slot.clone(), Rvalue::Use(Operand::Copy(Place::local(raw))), span),
        assign(state_place.clone(), Rvalue::Use(u32c(0)), span),
    ];
    if has_env {
        init.push(assign(rw.frame_field(1), Rvalue::Use(Operand::Move(Place::local(1))), span));
    }
    blocks.push(block(init, TermKind::Goto(moved0), span));
    blocks.push(block(
        vec![
            assign(Place::local(fp), Rvalue::Cast(CastKind::Misc, Operand::Copy(Place::local(raw)), fp_ty), span),
            assign(Place::local(state), Rvalue::Use(Operand::Copy(state_place)), span),
        ],
        TermKind::SwitchInt { discr: Operand::Copy(Place::local(state)), targets: resumes, otherwise: b_bad },
        span,
    ));
    blocks.push(block(vec![], TermKind::Unreachable, span));
    nb.blocks = blocks;
    nb.locals.extend(rw.new_locals);
    nb
}
