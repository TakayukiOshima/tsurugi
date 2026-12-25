//! トレイトオブジェクト（dyn Trait、§8.10）：オブジェクト安全性の検査と vtable の構成。
//!
//! `&dyn Trait`・`*const dyn Trait`・`Box[dyn Trait]` は（データへのポインタ, vtable へのポインタ）の組で表す。
//! vtable は 8 バイトの項目の列で、すべてのバックエンドで同じ配置を使う：
//!
//! | 位置 | 内容 |
//! |---|---|
//! | 0 | 具体型の解放処理（drop glue。解放の要らない型では何もしない関数） |
//! | 1 | 具体型の大きさ |
//! | 2 | 具体型の整列 |
//! | 3〜 | メソッド（トレイトと上位トレイトのメソッドを、上位トレイトの展開順・宣言順に並べたもの） |
//! | その後 | 上位トレイト（自身を除く、展開順）ごとの、同じ具体型の vtable へのポインタ（upcasting 用） |
//!
//! `&dyn Sub` → `&dyn Super`（upcasting）は、データへのポインタはそのままに、vtable を
//! 上位トレイトの欄から読んだものに替える。
//! メソッドの呼出しは単相化の後で、vtable から読み出した関数ポインタの間接呼出しに置き換える（mono.rs）。

use crate::ctx::*;
use crate::mir::*;
use crate::mono::{InstKind, Instance};
use tsr_diag::Span;
use crate::ty::*;

/// vtable のメソッドの先頭の位置
pub const VT_METHODS: u32 = 3;
pub const VT_DROP: u32 = 0;
pub const VT_SIZE: u32 = 1;
pub const VT_ALIGN: u32 = 2;

impl Tcx {
    /// dyn 型の（トレイト, Self を除いた引数）について、Self を self_ty にしたトレイト参照
    pub fn dyn_trait_ref(&self, self_ty: &Ty, tr: DefId, substs: &Substs) -> TraitRef {
        let mut v = vec![GenericArg::Ty(self_ty.clone())];
        v.extend(substs.iter().cloned());
        TraitRef { def: tr, substs: v.into() }
    }

    /// vtable に並べるメソッド：(メソッド, そのメソッドを持つトレイトの引数)。self_ty を Self とする
    pub fn dyn_methods(&self, self_ty: &Ty, tr: DefId, substs: &Substs) -> Vec<(DefId, Substs)> {
        let mut all = vec![];
        self.elaborate(&self.dyn_trait_ref(self_ty, tr, substs), &mut all, 0);
        let mut out = vec![];
        for t in all {
            if let Some(td) = self.traits.get(&t.def) {
                for (_, m) in &td.methods {
                    out.push((*m, t.substs.clone()));
                }
            }
        }
        out
    }

    /// dyn 型のメソッドの vtable での位置
    pub fn vtable_index(&self, dyn_ty: &Ty, method: DefId) -> Option<u32> {
        let TyKind::Dyn(tr, s, _, ..) = dyn_ty.kind() else { return None };
        self.dyn_methods(dyn_ty, *tr, s).iter().position(|(m, _)| *m == method).map(|i| i as u32 + VT_METHODS)
    }

    /// vtable の末尾に並べる上位トレイトの dyn 型（自身を除く、展開順）。Self は self_ty。
    /// 関数のトレイト（dyn Fn…）は呼出し口だけを持つので、上位トレイトの欄を持たない
    pub fn vtable_supers(&self, self_ty: &Ty, dyn_ty: &Ty) -> Vec<Ty> {
        let TyKind::Dyn(tr, s, _, ..) = dyn_ty.kind() else { return vec![] };
        if self.fn_trait_kind(*tr).is_some() {
            return vec![];
        }
        let mut all = vec![];
        self.elaborate(&self.dyn_trait_ref(self_ty, *tr, s), &mut all, 0);
        all.into_iter()
            .skip(1)
            .filter(|t| self.traits.contains_key(&t.def) && !self.is_lang(t.def, "Send") && !self.is_lang(t.def, "Share"))
            .map(|t| Ty::new(TyKind::Dyn(t.def, erase_regions_substs(&t.substs.iter().skip(1).cloned().collect::<Vec<_>>().into()), 0, Region::Erased)))
            .collect()
    }

    /// `&dyn Sub` → `&dyn Super`（ポインタ・Box も同じ）の、元の vtable の中の上位トレイトの欄の位置
    pub fn dyn_upcast_slot(&self, from: &Ty, to: &Ty) -> Option<u32> {
        let (a, b) = (self.ptr_pointee(from)?, self.ptr_pointee(to)?);
        let (TyKind::Dyn(ta, sa, _, ..), TyKind::Dyn(tb, sb, _, ..)) = (a.kind(), b.kind()) else { return None };
        if ta == tb {
            return None;
        }
        let want = erase_regions_substs(sb);
        let k = self.vtable_supers(&a, &a).iter().position(|t| match t.kind() {
            TyKind::Dyn(d, s, _, ..) => d == tb && *s == want,
            _ => false,
        })?;
        Some(VT_METHODS + self.dyn_methods(&a, *ta, sa).len() as u32 + k as u32)
    }

    /// 主トレイトの異なる dyn への変換（upcasting）か
    pub fn is_dyn_upcast(&self, from: &Ty, to: &Ty) -> bool {
        match (self.ptr_pointee(from), self.ptr_pointee(to)) {
            (Some(a), Some(b)) => matches!((a.kind(), b.kind()), (TyKind::Dyn(ta, ..), TyKind::Dyn(tb, ..)) if ta != tb),
            _ => false,
        }
    }

    /// `&T`・`*T`・`Box[T]` の T
    fn ptr_pointee(&self, t: &Ty) -> Option<Ty> {
        match t.kind() {
            TyKind::Ref(_, _, x) | TyKind::Ptr(_, x) => Some(x.clone()),
            TyKind::Adt(d, s) if Some(*d) == self.lang("Box") => match s.first() {
                Some(GenericArg::Ty(x)) => Some(x.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// 具体型 concrete を dyn_ty として使うときの vtable のメソッド（具体的な呼出し先）
    pub fn vtable_methods(&self, concrete: &Ty, dyn_ty: &Ty) -> Vec<Instance> {
        let TyKind::Dyn(tr, s, _, ..) = dyn_ty.kind() else { return vec![] };
        // dyn Fn…：メソッドの代わりに呼出し口を1つ置く
        if self.fn_trait_kind(*tr).is_some() {
            return vec![Instance { kind: InstKind::FnShim(concrete.clone(), dyn_ty.clone()), substs: empty_substs() }];
        }
        self.dyn_methods(concrete, *tr, s).into_iter().map(|(m, ts)| self.resolve_instance(m, &ts)).collect()
    }

    /// `dyn Fn[Args, R]` の引数（Self を除く）から（引数の型, 戻り値の型）
    pub fn dyn_fn_sig(&self, ds: &Substs) -> (Vec<Ty>, Ty) {
        let inputs = match ds.first() {
            Some(GenericArg::Ty(t)) => match t.kind() {
                TyKind::Tuple(v) => v.clone(),
                _ => vec![],
            },
            _ => vec![],
        };
        let output = match ds.get(1) {
            Some(GenericArg::Ty(t)) => t.clone(),
            _ => Ty::unit(),
        };
        (inputs, output)
    }

    /// `dyn Fn…` の vtable の呼出し口の本体（§8.10.6）。引数は（データへのポインタ, 元の引数…）。
    /// - `dyn Fn`・`dyn FnMut`：データへの参照を作って具体型の値を呼ぶ
    /// - `dyn FnOnce`：データは Box の領域。値を取り出して領域を解放してから、値で呼ぶ
    ///
    /// 具体型の値の呼出しは、単相化のクロージャ呼出しの展開（mono.rs）に任せる
    pub fn fn_shim_body(&self, concrete: &Ty, dyn_ty: &Ty) -> Body {
        let TyKind::Dyn(tr, ds, _, ..) = dyn_ty.kind() else { unreachable!() };
        let once = self.fn_trait_kind(*tr) == Some(ClosureKind::FnOnce);
        let (inputs, output) = self.dyn_fn_sig(ds);
        let span = Span::DUMMY;
        let decl = |ty: Ty| LocalDecl { ty, mutable: true, name: None, span, is_user: false };
        let mut locals = vec![decl(output), decl(Ty::new(TyKind::Ptr(Mutbl::Mut, Ty::int(IntTy::U8))))];
        let n = inputs.len();
        for t in inputs {
            locals.push(decl(t));
        }
        let args: Vec<Operand> = (0..n).map(|i| Operand::Move(Place::local((i + 2) as Local))).collect();
        let cp = locals.len() as Local;
        locals.push(decl(Ty::new(TyKind::Ptr(Mutbl::Mut, concrete.clone()))));
        let mut stmts = vec![Statement {
            kind: StmtKind::Assign(Place::local(cp), Rvalue::Cast(CastKind::Misc, Operand::Copy(Place::local(1)), locals[cp as usize].ty.clone())),
            span,
        }];
        let mut blocks = vec![];
        let callee = |locals: &mut Vec<LocalDecl>, stmts: &mut Vec<Statement>, rv: Rvalue, ty: Ty| -> Operand {
            match concrete.kind() {
                TyKind::FnDef(d, s) => Operand::Const(Constant { kind: ConstKind::FnDef(*d, s.clone()), ty: concrete.clone() }),
                _ => {
                    let k = locals.len() as Local;
                    locals.push(LocalDecl { ty, mutable: true, name: None, span, is_user: false });
                    stmts.push(Statement { kind: StmtKind::Assign(Place::local(k), rv), span });
                    if matches!(concrete.kind(), TyKind::FnPtr(_)) && !matches!(locals[k as usize].ty.kind(), TyKind::Ref(..)) {
                        Operand::Copy(Place::local(k))
                    } else {
                        Operand::Move(Place::local(k))
                    }
                }
            }
        };
        if once {
            // 値を取り出し、領域を解放してから呼ぶ
            let v = callee(&mut locals, &mut stmts, Rvalue::Use(Operand::Move(Place::local(cp).deref())), concrete.clone());
            let free = self.lang_item("box_free_moved");
            let fs: Substs = vec![GenericArg::Ty(concrete.clone())].into();
            let fty = Ty::new(TyKind::FnDef(free, fs.clone()));
            let unit = locals.len() as Local;
            locals.push(decl(Ty::unit()));
            blocks.push(BlockData {
                stmts,
                term: Some(Terminator {
                    kind: TermKind::Call { func: Operand::Const(Constant { kind: ConstKind::FnDef(free, fs), ty: fty }), args: vec![Operand::Copy(Place::local(cp))], dest: Place::local(unit), target: Some(1) },
                    span,
                }),
                is_unsafe: true,
            });
            blocks.push(BlockData { stmts: vec![], term: Some(Terminator { kind: TermKind::Call { func: v, args, dest: Place::local(0), target: Some(2) }, span }), is_unsafe: true });
        } else {
            let rt = Ty::mk_ref(Region::Erased, Mutbl::Mut, concrete.clone());
            let f = callee(&mut locals, &mut stmts, Rvalue::Ref(BorrowKind::Mut, Place::local(cp).deref()), rt);
            blocks.push(BlockData { stmts, term: Some(Terminator { kind: TermKind::Call { func: f, args, dest: Place::local(0), target: Some(1) }, span }), is_unsafe: true });
        }
        let ret = blocks.len();
        let _ = ret;
        blocks.push(BlockData { stmts: vec![], term: Some(Terminator { kind: TermKind::Return, span }), is_unsafe: true });
        Body { owner: *tr, locals, blocks, arg_count: n + 1, span, kind: BodyKind::Fn, elaborated: true, caller_loc: None }
    }

    /// 型強制 from → to が dyn への変換なら、(元の指す先の型, dyn 型)。
    /// `&T → &dyn Tr`、`*T → *dyn Tr`、`Box[T] → Box[dyn Tr]`
    pub fn dyn_unsize_pointees(&self, from: &Ty, to: &Ty) -> Option<(Ty, Ty)> {
        let pointee = |t: &Ty| -> Option<Ty> {
            match t.kind() {
                TyKind::Ref(_, _, x) | TyKind::Ptr(_, x) => Some(x.clone()),
                TyKind::Adt(d, s) if Some(*d) == self.lang("Box") => match s.first() {
                    Some(GenericArg::Ty(x)) => Some(x.clone()),
                    _ => None,
                },
                _ => None,
            }
        };
        let (a, b) = (pointee(from)?, pointee(to)?);
        if matches!(b.kind(), TyKind::Dyn(..)) && !matches!(a.kind(), TyKind::Dyn(..)) {
            Some((a, b))
        } else {
            None
        }
    }

    /// オブジェクト安全でなければ、その理由（メッセージ ID と引数）
    pub fn object_safety_violation(&self, tr: DefId) -> Option<(&'static str, String)> {
        let mut all = vec![];
        self.elaborate(&TraitRef { def: tr, substs: self.identity_substs(tr) }, &mut all, 0);
        for t in all {
            let Some(td) = self.traits.get(&t.def) else { continue };
            if let Some((n, _)) = td.assoc_tys.first() {
                return Some(("typeck-not-object-safe.assoc-type", n.clone()));
            }
            if let Some((n, _)) = td.consts.first() {
                return Some(("typeck-not-object-safe.assoc-const", n.clone()));
            }
            for (name, m) in &td.methods {
                let Some(sig) = self.fn_sigs.get(m) else { continue };
                match sig.self_kind {
                    None => return Some(("typeck-not-object-safe.no-self", name.clone())),
                    Some(SelfKind::Value) => return Some(("typeck-not-object-safe.self-by-value", name.clone())),
                    _ => {}
                }
                if self.generics_of(*m).params.iter().any(|p| p.kind != GenericParamKind::Lifetime) {
                    return Some(("typeck-not-object-safe.generic", name.clone()));
                }
                // 戻り値の `impl Trait`（§8.13.1）：中身の型が実装ごとに違うので、vtable で呼べない
                if self.has_own_opaque(&sig.output, *m) {
                    return Some(("typeck-not-object-safe.impl-trait", name.clone()));
                }
                let mut uses_self = false;
                for ty in sig.inputs.iter().skip(1).chain(std::iter::once(&sig.output)) {
                    ty.walk(&mut |x| uses_self |= matches!(x.kind(), TyKind::Param(0, _)));
                }
                if uses_self {
                    return Some(("typeck-not-object-safe.uses-self", name.clone()));
                }
            }
        }
        None
    }
}
