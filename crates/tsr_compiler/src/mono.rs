//! 単相化（詳細設計書 5.4）：main から呼出しグラフをたどり、具体的な型引数の組を集める

use crate::ctx::*;
use crate::mir::*;
use crate::ty::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub enum InstKind {
    Item(DefId),
    Closure(DefId, u32),
    DropGlue(Ty),
    Intrinsic(DefId),
    /// `dyn Fn…` の vtable の呼出し口：(具体型, dyn 型)。dynobj.rs の fn_shim_body が本体を作る
    FnShim(Ty, Ty),
    /// 呼出し元の位置を受け取る関数（@track_caller）を関数ポインタにしたときの入口：
    /// 同じ引数を受け取り、関数自身の定義の位置を渡して呼ぶ（substs は呼ぶ関数の型引数）
    LocShim(DefId),
    /// クロージャの Clone.clone：捕捉した値をそれぞれ複製して、同じ型のクロージャを作る（ty はクロージャ型）
    CloneShim(Ty),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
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
    /// トレイトの関連定数を、実装の定数（なければトレイトの既定値）に解決する（§8.4.1）。それ以外はそのまま
    pub fn resolve_const(&self, d: DefId, substs: &Substs) -> (DefId, Substs) {
        let Some(tr) = self.def(d).parent.filter(|p| self.def(*p).kind == DefKind::Trait) else { return (d, substs.clone()) };
        let s = norm_substs(self, &erase_regions_substs(substs));
        let n = self.generics_of(tr).count().min(s.len());
        let trf = TraitRef { def: tr, substs: s[..n].to_vec().into() };
        let name = self.def(d).name.clone();
        if let Some((imp, isubsts)) = self.resolve_impl(&trf) {
            let mut inf = crate::typeck::infer::InferTables::default();
            let has = |id: &ImplData| id.items.get(&name).map_or(false, |c| self.def(*c).kind == DefKind::Const);
            if let Some((imp, isubsts)) = self.inherit_item(&mut inf, imp, &isubsts, &has) {
                return (self.impls[&imp].items[&name], isubsts);
            }
        }
        (d, s)
    }

    /// 具体的な呼出し先を決める（トレイトメソッドなら impl のメソッドへ）
    pub fn resolve_instance(&self, d: DefId, substs: &Substs) -> Instance {
        let substs: Substs = erase_regions_substs(&self.complete_substs(d, substs))
            .iter()
            .map(|a| match a {
                GenericArg::Ty(t) => GenericArg::Ty(self.normalize_concrete(t)),
                GenericArg::Const(c) => GenericArg::Const(self.normalize_concrete_const(c)),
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
            // クロージャの clone は処理系が作る本体
            if self.lang("Clone") == Some(tr) {
                if let Some(GenericArg::Ty(t)) = substs.first() {
                    if matches!(t.kind(), TyKind::Closure(..)) {
                        return Instance { kind: InstKind::CloneShim(t.clone()), substs: empty_substs() };
                    }
                }
            }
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
            let found = self.resolve_impl(&tref).and_then(|(imp, isubsts)| {
                // 特殊化した impl にないメソッドは、親の impl から継承する（§8.6.1）
                let mut inf = crate::typeck::infer::InferTables::default();
                self.inherit_item(&mut inf, imp, &isubsts, &|d| d.items.contains_key(name))
            });
            if let Some((imp, isubsts)) = found {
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

    /// CloneShim の本体：`fn clone(self: &C) -> C`。Copy の捕捉はそのまま複製し、それ以外は Clone.clone を呼ぶ
    /// 構築子の本体：引数をフィールドとして値を組み立てて返す（型引数は型の型引数のまま。mono_body で置き換える）
    fn ctor_shim_body(&self, d: DefId) -> Option<Body> {
        let def = self.def(d);
        let adt_def = if def.kind == DefKind::Struct { d } else { def.parent? };
        let substs = self.identity_substs(adt_def);
        let (inputs, output) = self.ctor_fn_sig(d, &substs)?;
        let vi = self.adt(adt_def).variant_index(d).unwrap_or(0);
        let span = def.span;
        let decl = |ty: Ty| LocalDecl { ty, mutable: true, name: None, span, is_user: false };
        let mut locals = vec![decl(output)];
        locals.extend(inputs.iter().cloned().map(decl));
        let ops = (1..=inputs.len()).map(|i| Operand::Move(Place::local(i as Local))).collect();
        let stmts = vec![Statement { kind: StmtKind::Assign(Place::local(0), Rvalue::Aggregate(AggKind::Adt(adt_def, vi as u32, substs), ops)), span }];
        let blocks = vec![BlockData { stmts, term: Some(Terminator { kind: TermKind::Return, span }), is_unsafe: false }];
        let mut b = Body { owner: d, locals, blocks, arg_count: inputs.len(), span, kind: BodyKind::Fn, elaborated: true, caller_loc: None };
        self.add_missing_locs(&mut b);
        Some(b)
    }

    fn clone_shim_body(&self, t: &Ty) -> Body {
        let span = tsr_diag::Span::DUMMY;
        let decl = |ty: Ty| LocalDecl { ty, mutable: true, name: None, span, is_user: false };
        let mut locals = vec![decl(t.clone()), decl(Ty::mk_ref(Region::Erased, Mutbl::Not, t.clone()))];
        let clone_m = self.lang_item("Clone");
        let clone_fn = self.traits[&clone_m].methods.iter().find(|(n, _)| n == "clone").unwrap().1;
        // Clone.clone が呼出し元の位置を受け取るなら、shim も受け取って中の clone へ渡す
        let loc_param = self.fn_sigs.get(&clone_fn).map_or(false, |s| s.loc_param);
        let caller_loc = if loc_param {
            locals.push(decl(Ty::str_ref()));
            Some(2 as Local)
        } else {
            None
        };
        let mut blocks: Vec<BlockData> = vec![];
        let mut stmts = vec![];
        let mut ops = vec![];
        for (i, ut) in t.closure_upvars().unwrap_or_default().into_iter().enumerate() {
            let fp = Place::local(1).deref().field(i as u32, ut.clone());
            if self.is_copy(&crate::typeck::traits::ParamEnv::default(), &ut) {
                ops.push(Operand::Copy(fp));
                continue;
            }
            let r = locals.len() as Local;
            locals.push(decl(Ty::mk_ref(Region::Erased, Mutbl::Not, ut.clone())));
            let v = locals.len() as Local;
            locals.push(decl(ut.clone()));
            stmts.push(Statement { kind: StmtKind::Assign(Place::local(r), Rvalue::Ref(BorrowKind::Shared, fp)), span });
            let fs: Substs = vec![GenericArg::Ty(ut.clone())].into();
            let func = Operand::Const(Constant { kind: ConstKind::FnDef(clone_fn, fs.clone()), ty: Ty::new(TyKind::FnDef(clone_fn, fs)) });
            let next = (blocks.len() + 1) as BB;
            blocks.push(BlockData {
                stmts: std::mem::take(&mut stmts),
                term: Some(Terminator { kind: TermKind::Call { func, args: vec![Operand::Move(Place::local(r))], dest: Place::local(v), target: Some(next) }, span }),
                is_unsafe: false,
            });
            ops.push(Operand::Move(Place::local(v)));
        }
        stmts.push(Statement { kind: StmtKind::Assign(Place::local(0), Rvalue::Aggregate(AggKind::Tuple, ops)), span });
        blocks.push(BlockData { stmts, term: Some(Terminator { kind: TermKind::Return, span }), is_unsafe: false });
        let mut b = Body { owner: clone_fn, locals, blocks, arg_count: if loc_param { 2 } else { 1 }, span, kind: BodyKind::Fn, elaborated: true, caller_loc };
        self.add_missing_locs(&mut b);
        b
    }

    /// 関数項目を関数ポインタにするときの実体。呼出し元の位置を受け取る関数なら、位置を補う入口（LocShim）
    pub fn reify_instance(&self, d: DefId, substs: &Substs) -> Instance {
        let i = self.resolve_instance(d, substs);
        if let InstKind::Item(dd) = &i.kind {
            if self.fn_sigs.get(dd).map(|s| s.loc_param).unwrap_or(false) {
                return Instance { kind: InstKind::LocShim(*dd), substs: i.substs.clone() };
            }
        }
        i
    }

    /// LocShim の本体：引数をそのまま渡し、最後に関数の定義の位置を加えて d を呼ぶ
    fn loc_shim_body(&self, d: DefId, substs: &Substs) -> Body {
        let sig = self.fn_sig(d);
        let span = self.def(d).span;
        let conc = |t: &Ty| self.normalize_concrete(&erase_regions(&subst(t, substs)));
        let decl = |ty: Ty| LocalDecl { ty, mutable: true, name: None, span, is_user: false };
        let mut locals = vec![decl(conc(&sig.output))];
        for t in &sig.inputs {
            locals.push(decl(conc(t)));
        }
        let n = sig.inputs.len();
        let mut args: Vec<Operand> = (1..=n).map(|i| Operand::Move(Place::local(i as Local))).collect();
        args.push(Operand::Const(Constant { kind: ConstKind::Loc(span), ty: Ty::str_ref() }));
        let fty = Ty::new(TyKind::FnDef(d, substs.clone()));
        let blocks = vec![
            BlockData {
                stmts: vec![],
                term: Some(Terminator { kind: TermKind::Call { func: Operand::Const(Constant { kind: ConstKind::FnDef(d, substs.clone()), ty: fty }), args, dest: Place::local(0), target: Some(1) }, span }),
                is_unsafe: false,
            },
            BlockData { stmts: vec![], term: Some(Terminator { kind: TermKind::Return, span }), is_unsafe: false },
        ];
        Body { owner: d, locals, blocks, arg_count: n, span, kind: BodyKind::Fn, elaborated: true, caller_loc: None }
    }

    /// 呼出し元の位置を受け取る関数を、位置の引数なしで呼んでいる呼出しに、位置を補う（処理系が作る本体用）
    fn add_missing_locs(&self, b: &mut Body) {
        let caller_loc = b.caller_loc;
        for blk in b.blocks.iter_mut() {
            let Some(term) = blk.term.as_mut() else { continue };
            let span = term.span;
            if let TermKind::Call { func: Operand::Const(Constant { kind: ConstKind::FnDef(d, _), .. }), args, .. } = &mut term.kind {
                let Some(sig) = self.fn_sigs.get(d) else { continue };
                if sig.loc_param && args.len() == sig.inputs.len() {
                    args.push(match caller_loc {
                        Some(l) => Operand::Copy(Place::local(l)),
                        None if span.is_dummy() => Operand::Const(Constant { kind: ConstKind::Loc(self.def(*d).span), ty: Ty::str_ref() }),
                        None => Operand::Const(Constant { kind: ConstKind::Loc(span), ty: Ty::str_ref() }),
                    });
                }
            }
        }
    }

    /// 単相化した本体。クロージャ・Fn 境界を持つ値の呼出しは、具体的な型に応じた呼出しに置き換える
    pub fn instance_mir(&self, inst: &Instance) -> Option<Rc<Body>> {
        let raw = match &inst.kind {
            InstKind::Item(d) => match self.mir.get(d).cloned() {
                Some(b) => Some(b),
                // 関数の値として使う構築子（`map(Some)`・`let f: fn(i32) -> E = E.A`）：値を組み立てて返す本体
                None => Some(Rc::new(self.ctor_shim_body(*d)?)),
            },
            InstKind::Closure(d, e) => self.mir_sub.get(&(*d, *e)).cloned(),
            InstKind::FnShim(c, dt) => {
                if let Some(b) = self.mono_bodies.borrow().get(inst) {
                    return Some(b.clone());
                }
                let mut shim = self.fn_shim_body(c, dt);
                self.add_missing_locs(&mut shim);
                let raw = Rc::new(shim);
                let b = self.mono_body(&raw, &empty_substs());
                self.mono_bodies.borrow_mut().insert(inst.clone(), b.clone());
                return Some(b);
            }
            InstKind::LocShim(d) => return Some(Rc::new(self.loc_shim_body(*d, &inst.substs))),
            InstKind::CloneShim(t) => {
                if let Some(b) = self.mono_bodies.borrow().get(inst) {
                    return Some(b.clone());
                }
                let raw = Rc::new(self.clone_shim_body(t));
                let b = self.mono_body(&raw, &empty_substs());
                self.mono_bodies.borrow_mut().insert(inst.clone(), b.clone());
                return Some(b);
            }
            _ => None,
        }?;
        if let Some(b) = self.mono_bodies.borrow().get(inst) {
            return Some(b.clone());
        }
        let b = self.mono_body(&raw, &inst.substs);
        self.mono_bodies.borrow_mut().insert(inst.clone(), b.clone());
        Some(b)
    }

    /// 定数・comptime ブロックなど、インスタンスを持たない本体の単相化
    pub fn mono_body(&self, raw: &Rc<Body>, substs: &Substs) -> Rc<Body> {
        let closures = has_closure_calls(self, raw);
        let dyns = self.has_dyn_ops(raw, substs);
        if !closures && !dyns {
            return raw.clone();
        }
        let mut b = if closures { self.expand_closure_calls(raw, substs) } else { (**raw).clone() };
        if dyns || closures {
            self.expand_dyn_ops(&mut b, substs);
        }
        Rc::new(b)
    }

    /// 呼出しがトレイトオブジェクトの操作なら、その種類
    fn dyn_op(&self, func: &Operand, substs: &Substs) -> Option<DynOp> {
        let Operand::Const(Constant { kind: ConstKind::FnDef(d, cs), .. }) = func else { return None };
        let first_ty = || -> Option<Ty> {
            let cs = subst_substs(cs, substs);
            cs.iter().find_map(|a| if let GenericArg::Ty(t) = a { Some(self.normalize_concrete(&erase_regions(t))) } else { None })
        };
        let sig = self.fn_sigs.get(d)?;
        if sig.is_intrinsic {
            let op = match self.def(*d).name.as_str() {
                "drop_in_place" => DynOp::Drop,
                "size_of_val" => DynOp::Load(crate::dynobj::VT_SIZE),
                "align_of_val" => DynOp::Load(crate::dynobj::VT_ALIGN),
                _ => return None,
            };
            return matches!(first_ty()?.kind(), TyKind::Dyn(..)).then_some(op);
        }
        self.trait_of_method(*d)?;
        let st = first_ty()?;
        if !matches!(st.kind(), TyKind::Dyn(..)) {
            return None;
        }
        Some(DynOp::Method(self.vtable_index(&st, *d)?))
    }

    fn has_dyn_ops(&self, b: &Body, substs: &Substs) -> bool {
        b.blocks.iter().any(|blk| match blk.term.as_ref().map(|t| &t.kind) {
            Some(TermKind::Call { func, .. }) => self.dyn_op(func, substs).is_some(),
            _ => false,
        })
    }

    /// トレイトオブジェクトの操作を vtable を使う操作に置き換える（dynobj.rs）：
    /// - メソッド呼出し：vtable から関数ポインタを読み、データへのポインタを第1引数にして間接呼出しする
    /// - drop_in_place：vtable の解放処理を呼ぶ
    /// - size_of_val・align_of_val：vtable の大きさ・整列を読む
    fn expand_dyn_ops(&self, b: &mut Body, substs: &Substs) {
        let nblocks = b.blocks.len();
        for bi in 0..nblocks {
            let Some(term) = b.blocks[bi].term.clone() else { continue };
            let TermKind::Call { func, args, dest, target } = &term.kind else { continue };
            let Some(op) = self.dyn_op(func, substs) else { continue };
            let span = term.span;
            let Some(recv) = args.first() else { continue };
            let recv = match recv {
                Operand::Move(p) => Operand::Copy(p.clone()),
                x => x.clone(),
            };
            let op_ty = |b: &Body, o: &Operand| match o {
                Operand::Copy(p) | Operand::Move(p) => mono_ty(self, &place_ty(b, self, p), substs),
                Operand::Const(c) => mono_ty(self, &c.ty, substs),
            };
            // `self: Box[Self]` のメソッド（§3.2.1）：受け手は Box[dyn Tr]。中のポインタ（データ, vtable）から
            // データへのポインタを取り出して渡す（Box[具体的な型] はデータへのポインタと同じ表現）。
            // Box の領域は呼ばれた側が受け取るので、呼出し側では解放しない（受け手はムーブ済み）
            let boxd = self.lang("Box");
            let (recv, box_recv) = match (&recv, op_ty(b, &recv).kind()) {
                (Operand::Copy(p), TyKind::Adt(d, bs)) if Some(*d) == boxd => match bs.first() {
                    Some(GenericArg::Ty(inner)) => (Operand::Copy(p.field(0, Ty::new(TyKind::Ptr(Mutbl::Mut, inner.clone())))), true),
                    _ => (recv, false),
                },
                _ => (recv, false),
            };
            let mut push_local = |b: &mut Body, ty: Ty| {
                b.locals.push(LocalDecl { ty, mutable: true, name: None, span, is_user: false });
                (b.locals.len() - 1) as Local
            };
            match op {
                DynOp::Load(idx) => {
                    b.blocks[bi].stmts.push(Statement { kind: StmtKind::Assign(dest.clone(), Rvalue::VtableLoad(recv, idx)), span });
                    b.blocks[bi].term = Some(Terminator { kind: target.map(TermKind::Goto).unwrap_or(TermKind::Unreachable), span });
                }
                DynOp::Method(_) | DynOp::Drop => {
                    let idx = if let DynOp::Method(i) = op { i } else { crate::dynobj::VT_DROP };
                    let data_ty = Ty::new(TyKind::Ptr(Mutbl::Mut, Ty::int(IntTy::U8)));
                    // Box の受け手は Box[u8]（中のポインタをデータへのポインタにしたもの）として渡す。
                    // Box[具体的な型] と同じ表現なので、どのバックエンドでも呼ばれる側の引数と一致する
                    let box_u8 = boxd.filter(|_| box_recv).map(|d| Ty::new(TyKind::Adt(d, vec![GenericArg::Ty(Ty::int(IntTy::U8))].into())));
                    let mut inputs = vec![box_u8.clone().unwrap_or_else(|| data_ty.clone())];
                    for a in &args[1..] {
                        inputs.push(op_ty(b, a));
                    }
                    let output = mono_ty(self, &place_ty(b, self, dest), substs);
                    let fp_ty = Ty::new(TyKind::FnPtr(Rc::new(FnPtrSig { inputs, output, abi_c: false })));
                    let data = push_local(b, data_ty.clone());
                    let fp = push_local(b, fp_ty);
                    let stmts = &mut b.blocks[bi].stmts;
                    stmts.push(Statement { kind: StmtKind::Assign(Place::local(data), Rvalue::Cast(CastKind::Misc, recv.clone(), data_ty.clone())), span });
                    stmts.push(Statement { kind: StmtKind::Assign(Place::local(fp), Rvalue::VtableLoad(recv, idx)), span });
                    let first = match box_u8 {
                        Some(bt) => {
                            let bx = push_local(b, bt);
                            b.blocks[bi].stmts.push(Statement { kind: StmtKind::Assign(Place::local(bx).field(0, data_ty.clone()), Rvalue::Use(Operand::Move(Place::local(data)))), span });
                            Operand::Move(Place::local(bx))
                        }
                        None => Operand::Move(Place::local(data)),
                    };
                    let mut new_args = vec![first];
                    new_args.extend(args[1..].iter().cloned());
                    b.blocks[bi].term = Some(Terminator {
                        kind: TermKind::Call { func: Operand::Move(Place::local(fp)), args: new_args, dest: dest.clone(), target: *target },
                        span,
                    });
                }
            }
        }
    }

    /// クロージャ呼出しの展開（単相化後に型が具体的になってから行う）：
    /// - 呼び出す値の参照を外して、関数・関数ポインタ・クロージャのどれかを求める
    /// - クロージャは本体を直接呼ぶ。環境を持つなら第1引数に渡す（Fn・FnMut は環境への参照、FnOnce は環境の値）
    /// - Fn・FnMut のクロージャを値で呼ぶ（FnOnce として使う）場合は、呼出し後に環境を解放する
    fn expand_closure_calls(&self, raw: &Body, substs: &Substs) -> Body {
        let mut b = raw.clone();
        let nblocks = b.blocks.len();
        for bi in 0..nblocks {
            let Some(term) = b.blocks[bi].term.clone() else { continue };
            let TermKind::Call { func, args, dest, target } = &term.kind else { continue };
            let Some(fp) = func.place() else { continue };
            let raw_ty = place_ty(&b, self, fp);
            if !is_closure_callee(&raw_ty) {
                continue;
            }
            let span = term.span;
            // 参照と Box[dyn Fn…] を外す
            let mut place = fp.clone();
            let mut t = mono_ty(self, &raw_ty, substs);
            let mut last_ref: Option<Place> = None;
            let mut drop_after: Option<Place> = None;
            // Box[dyn FnOnce…] を値で呼ぶ：呼出し口が値を取り出して領域を解放する
            let mut box_once: Option<Place> = None;
            loop {
                match t.kind() {
                    TyKind::Ref(_, _, inner) => {
                        last_ref = Some(place.clone());
                        place = place.deref();
                        t = inner.clone();
                    }
                    TyKind::Adt(d, s) if Some(*d) == self.lang("Box") => {
                        let Some(GenericArg::Ty(inner)) = s.first() else { break };
                        let inner = inner.clone();
                        let ptr = place.field(0, Ty::new(TyKind::Ptr(Mutbl::Mut, inner.clone())));
                        let once = matches!(inner.kind(), TyKind::Dyn(tr, ..) if self.fn_trait_kind(*tr) == Some(ClosureKind::FnOnce));
                        if last_ref.is_none() && once {
                            box_once = Some(ptr);
                            t = inner;
                            break;
                        }
                        if last_ref.is_none() && self.may_need_drop(&t) {
                            // Fn・FnMut の Box を値で呼ぶ：参照を通して呼び、呼出し後に解放する
                            drop_after = Some(place.clone());
                        }
                        let r = b.locals.len() as Local;
                        b.locals.push(LocalDecl { ty: Ty::mk_ref(Region::Erased, Mutbl::Mut, inner.clone()), mutable: true, name: None, span, is_user: false });
                        b.blocks[bi].stmts.push(Statement { kind: StmtKind::Assign(Place::local(r), Rvalue::Ref(BorrowKind::Mut, ptr.deref())), span });
                        last_ref = Some(Place::local(r));
                        place = Place::local(r).deref();
                        t = inner;
                    }
                    // Rc[dyn Fn…]・Arc[dyn Fn…]：中身への共有参照を通して呼ぶ（値で呼んだときは呼出し後に drop する）
                    TyKind::Adt(d, s) if self.is_shared_ptr_adt(*d) => {
                        let Some(GenericArg::Ty(inner)) = s.first() else { break };
                        let inner = inner.clone();
                        let ptr = place.field(0, Ty::new(TyKind::Ptr(Mutbl::Mut, inner.clone())));
                        if last_ref.is_none() && self.may_need_drop(&t) {
                            drop_after = Some(place.clone());
                        }
                        let r = b.locals.len() as Local;
                        b.locals.push(LocalDecl { ty: Ty::mk_ref(Region::Erased, Mutbl::Not, inner.clone()), mutable: true, name: None, span, is_user: false });
                        b.blocks[bi].stmts.push(Statement { kind: StmtKind::Assign(Place::local(r), Rvalue::Ref(BorrowKind::Shared, ptr.deref())), span });
                        last_ref = Some(Place::local(r));
                        place = Place::local(r).deref();
                        t = inner;
                    }
                    _ => break,
                }
            }
            let mut new_args: Vec<Operand> = vec![];
            let new_func = match t.kind() {
                // dyn Fn…：vtable の呼出し口を、データへのポインタを第1引数にして呼ぶ
                TyKind::Dyn(tr, ds, _, ..) if self.fn_trait_kind(*tr).is_some() => {
                    let recv = match (&box_once, &last_ref) {
                        (Some(p), _) => Operand::Copy(p.clone()),
                        (None, Some(r)) => Operand::Copy(r.clone()),
                        (None, None) => continue,
                    };
                    let (inputs, output) = self.dyn_fn_sig(ds);
                    let data_ty = Ty::new(TyKind::Ptr(Mutbl::Mut, Ty::int(IntTy::U8)));
                    let mut fin = vec![data_ty.clone()];
                    fin.extend(inputs);
                    let fp_ty = Ty::new(TyKind::FnPtr(Rc::new(FnPtrSig { inputs: fin, output, abi_c: false })));
                    let data = b.locals.len() as Local;
                    b.locals.push(LocalDecl { ty: data_ty.clone(), mutable: true, name: None, span, is_user: false });
                    let fpl = b.locals.len() as Local;
                    b.locals.push(LocalDecl { ty: fp_ty, mutable: true, name: None, span, is_user: false });
                    let stmts = &mut b.blocks[bi].stmts;
                    stmts.push(Statement { kind: StmtKind::Assign(Place::local(data), Rvalue::Cast(CastKind::Misc, recv.clone(), data_ty.clone())), span });
                    stmts.push(Statement { kind: StmtKind::Assign(Place::local(fpl), Rvalue::VtableLoad(recv, crate::dynobj::VT_METHODS)), span });
                    new_args.push(Operand::Move(Place::local(data)));
                    Operand::Move(Place::local(fpl))
                }
                TyKind::FnDef(d, s) => Operand::Const(Constant { kind: ConstKind::FnDef(*d, s.clone()), ty: t.clone() }),
                TyKind::FnPtr(_) => Operand::Copy(place.clone()),
                TyKind::Closure(cd, ce, cs) => {
                    let sig = self.closure_sigs.borrow().get(&(*cd, *ce)).cloned().expect("closure signature");
                    let mut inputs: Vec<Ty> = vec![];
                    if sig.has_env {
                        let env_ty = match sig.kind {
                            ClosureKind::Fn => Ty::mk_ref(Region::Erased, Mutbl::Not, t.clone()),
                            ClosureKind::FnMut => Ty::mk_ref(Region::Erased, Mutbl::Mut, t.clone()),
                            ClosureKind::FnOnce => t.clone(),
                        };
                        inputs.push(env_ty.clone());
                        match (sig.kind, &last_ref) {
                            (ClosureKind::FnOnce, _) => new_args.push(Operand::Move(place.clone())),
                            (_, Some(r)) => new_args.push(Operand::Copy(r.clone())),
                            (_, None) => {
                                // 値で渡された Fn・FnMut のクロージャ：環境への参照を作り、呼出し後に解放する
                                let r = b.locals.len() as Local;
                                b.locals.push(LocalDecl { ty: env_ty, mutable: true, name: None, span, is_user: false });
                                b.blocks[bi].stmts.push(Statement { kind: StmtKind::Assign(Place::local(r), Rvalue::Ref(BorrowKind::Mut, place.clone())), span });
                                new_args.push(Operand::Move(Place::local(r)));
                                if self.may_need_drop(&t) {
                                    drop_after = Some(place.clone());
                                }
                            }
                        }
                    }
                    inputs.extend(sig.inputs.iter().map(|x| erase_regions(&subst(x, cs))));
                    let output = erase_regions(&subst(&sig.output, cs));
                    let fty = Ty::new(TyKind::FnPtr(Rc::new(FnPtrSig { inputs, output, abi_c: false })));
                    Operand::Const(Constant { kind: ConstKind::Closure(*cd, *ce, cs.clone()), ty: fty })
                }
                _ => continue,
            };
            new_args.extend(args.iter().cloned());
            // 呼出し元の位置を受け取る関数（@track_caller）を Fn の値として呼ぶ：この呼出しの位置を渡す
            // （この本体自身が位置を受け取っていれば、それを引き継ぐ）
            if let TyKind::FnDef(d, _) = t.kind() {
                if self.fn_sigs.get(d).map(|s| s.loc_param).unwrap_or(false) {
                    new_args.push(match b.caller_loc {
                        Some(l) => Operand::Copy(Place::local(l)),
                        None => Operand::Const(Constant { kind: ConstKind::Loc(span), ty: Ty::str_ref() }),
                    });
                }
            }
            let mut new_target = *target;
            if let (Some(p), Some(tgt)) = (drop_after, target) {
                let nb = b.blocks.len() as BB;
                let is_unsafe = b.blocks[bi].is_unsafe;
                b.blocks.push(BlockData { stmts: vec![], term: Some(Terminator { kind: TermKind::Drop { place: p, target: *tgt }, span }), is_unsafe });
                new_target = Some(nb);
            }
            b.blocks[bi].term = Some(Terminator { kind: TermKind::Call { func: new_func, args: new_args, dest: dest.clone(), target: new_target }, span });
        }
        b
    }

    pub fn instance_name(&self, inst: &Instance) -> String {
        // 型引数のハッシュと定義の番号には安定な番号を使う（関数を足しても、ほかの関数の記号名が変わらない。
        // 増分コンパイルで機械語を使い回せる。§15.4.1）
        let ids = self.stable_ids();
        crate::ty::def_table::with_stable_names(ids.clone(), || self.instance_name_in(inst, &ids))
    }

    fn instance_name_in(&self, inst: &Instance, ids: &[[u8; 16]]) -> String {
        let mut h: u64 = 0xcbf29ce484222325;
        let s = format!("{:?}", inst.substs);
        for b in s.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        match &inst.kind {
            InstKind::Item(d) => {
                let p = self.def_path(*d).replace(['<', '>', ' ', '[', ']', ',', '&', '(', ')', '"', '\\'], "_");
                let sid = ids.get(d.0 as usize).map(|x| u64::from_le_bytes(x[..8].try_into().unwrap())).unwrap_or(d.0 as u64);
                format!("_T{}$d{:016x}$h{:x}", p, sid, h)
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
            InstKind::FnShim(c, dt) => {
                let mut h2 = h;
                for b in format!("{:?}/{:?}", c, dt).bytes() {
                    h2 ^= b as u64;
                    h2 = h2.wrapping_mul(0x100000001b3);
                }
                format!("_Tfnshim$h{:x}", h2)
            }
            InstKind::CloneShim(t) => {
                let mut h2 = h;
                for b in format!("clone/{:?}", t).bytes() {
                    h2 ^= b as u64;
                    h2 = h2.wrapping_mul(0x100000001b3);
                }
                format!("_Tcloneshim$h{:x}", h2)
            }
            InstKind::LocShim(d) => {
                let mut h2 = h ^ (d.0 as u64);
                for b in self.def_path(*d).bytes() {
                    h2 ^= b as u64;
                    h2 = h2.wrapping_mul(0x100000001b3);
                }
                format!("_Tlocshim$h{:x}", h2)
            }
        }
    }
}

#[derive(Clone, Copy)]
enum DynOp {
    /// vtable の位置のメソッドを呼ぶ
    Method(u32),
    Drop,
    /// vtable の位置の値を読む（大きさ・整列）
    Load(u32),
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
                TyKind::Closure(..) => stack.extend(t.closure_upvars().unwrap_or_default()),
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
                if matches!(tcx.def(*d).kind, DefKind::Fn | DefKind::AssocFn) || tcx.ctor_fn_sig(*d, cs).is_some() {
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
            // 定数・static の値に含まれる関数ポインタ：その関数も必要
            ConstKind::StaticAddr(_) | ConstKind::Item(..) | ConstKind::Value(_) => {
                let cv = match &c.kind {
                    ConstKind::StaticAddr(d) => crate::interp::eval_const_item(tcx, *d, &empty_substs()).ok(),
                    ConstKind::Item(d, cs) => crate::interp::eval_const_item(tcx, *d, &erase_regions_substs(&subst_substs(cs, &s))).ok(),
                    ConstKind::Value(v) => Some((**v).clone()),
                    _ => None,
                };
                if let Some(cv) = cv {
                    let mut fns = vec![];
                    cv.alloc.collect_fns(&mut fns);
                    for i in fns {
                        if seen.insert(i.clone()) {
                            queue.push_back(i);
                        }
                    }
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
                    // 関数ポインタへの変換：位置を補う入口が必要になることがある
                    if let Rvalue::Cast(CastKind::ReifyFnPtr, Operand::Const(Constant { kind: ConstKind::FnDef(d, cs), .. }), _) = rv {
                        let i = tcx.reify_instance(*d, &subst_substs(cs, &s));
                        if seen.insert(i.clone()) {
                            queue.push_back(i);
                        }
                    }
                    // トレイトオブジェクトへの変換：vtable のメソッドが必要になる
                    if let Rvalue::Cast(CastKind::Unsize, o, to) = rv {
                        let from = match o {
                            Operand::Copy(p) | Operand::Move(p) => mono_ty(tcx, &place_ty(&body, tcx, p), &s),
                            Operand::Const(c) => mono_ty(tcx, &c.ty, &s),
                        };
                        let to = mono_ty(tcx, to, &s);
                        if let Some((concrete, dyn_ty)) = tcx.dyn_unsize_pointees(&from, &to) {
                            for i in tcx.vtable_methods(&concrete, &dyn_ty) {
                                if seen.insert(i.clone()) {
                                    queue.push_back(i);
                                }
                            }
                            add_glue(concrete, &mut glues, &mut queue, &mut seen);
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
                                    let t = tcx.normalize_concrete(&erase_regions(t));
                                    // スライス（Box[[]T] などの中身）：要素を順に drop する std の関数を呼ぶ
                                    if let Some(i) = tcx.drop_slice_instance(&t) {
                                        if seen.insert(i.clone()) {
                                            queue.push_back(i);
                                        }
                                    } else {
                                        add_glue(t, &mut glues, &mut queue, &mut seen);
                                    }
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

/// 呼び出す値の型が、単相化で解決する必要のあるもの（クロージャ・型引数・それらへの参照）か
fn is_closure_callee(t: &Ty) -> bool {
    match t.kind() {
        TyKind::Closure(..) | TyKind::Param(..) | TyKind::Projection(..) | TyKind::Opaque(..) | TyKind::Adt(..) => true,
        TyKind::Ref(_, _, inner) => matches!(
            inner.kind(),
            TyKind::Closure(..) | TyKind::Param(..) | TyKind::Projection(..) | TyKind::Opaque(..) | TyKind::Ref(..) | TyKind::FnPtr(_) | TyKind::FnDef(..) | TyKind::Dyn(..) | TyKind::Adt(..)
        ),
        _ => false,
    }
}

fn has_closure_calls(tcx: &Tcx, b: &Body) -> bool {
    b.blocks.iter().any(|blk| match blk.term.as_ref().map(|t| &t.kind) {
        Some(TermKind::Call { func, .. }) => func.place().map(|p| is_closure_callee(&place_ty(b, tcx, p))).unwrap_or(false),
        _ => false,
    })
}

pub fn norm_substs(tcx: &Tcx, s: &Substs) -> Substs {
    s.iter()
        .map(|a| match a {
            GenericArg::Ty(t) => GenericArg::Ty(tcx.normalize_concrete(t)),
            GenericArg::Const(c) => GenericArg::Const(tcx.normalize_concrete_const(c)),
            x => x.clone(),
        })
        .collect::<Vec<_>>()
        .into()
}
