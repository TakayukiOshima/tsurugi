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
    /// dyn 型の（トレイト, Self を除いた引数）について、Self を self_ty にしたトレイト参照。
    /// dyn 型の引数の後ろに並ぶ関連型の値（`dyn Iterator[Item = T]` の T）は除く
    pub fn dyn_trait_ref(&self, self_ty: &Ty, tr: DefId, substs: &Substs) -> TraitRef {
        let mut v = vec![GenericArg::Ty(self_ty.clone())];
        let own = self.dyn_own_count(tr).min(substs.len());
        v.extend(substs[..own].iter().cloned());
        TraitRef { def: tr, substs: v.into() }
    }

    /// dyn 型の引数のうち、トレイト自身の引数（Self を除く）の数。その後ろに関連型の値が並ぶ
    pub fn dyn_own_count(&self, tr: DefId) -> usize {
        self.trait_param_count(tr).saturating_sub(1)
    }

    /// dyn に書く関連型（§8.10.3）：主トレイトと上位トレイトの関連型を、上位トレイトの展開順・宣言順に並べたもの。
    /// （関連型を持つトレイトの参照（Self は self_ty）, 関連型, 名前）。dyn 型の引数の後ろの値はこの順に並ぶ
    pub fn dyn_assoc_list(&self, self_ty: &Ty, tr: DefId, substs: &Substs) -> Vec<(TraitRef, DefId, String)> {
        if self.fn_trait_kind(tr).is_some() {
            return vec![];
        }
        let mut traits = vec![self.dyn_trait_ref(self_ty, tr, substs)];
        let mut seen: Vec<DefId> = vec![];
        let mut out: Vec<(TraitRef, DefId, String)> = vec![];
        let mut i = 0;
        while i < traits.len() && i < 64 {
            let cur = traits[i].clone();
            i += 1;
            if seen.contains(&cur.def) {
                continue;
            }
            seen.push(cur.def);
            let Some(td) = self.traits.get(&cur.def) else { continue };
            for (n, ad) in &td.assoc_tys {
                // ジェネリックな関連型は dyn にできない（E2066）ので、値も書かない
                if !self.generics_of(*ad).params.is_empty() {
                    continue;
                }
                if !out.iter().any(|(_, a, _)| a == ad) {
                    out.push((cur.clone(), *ad, n.clone()));
                }
            }
            for sup in &td.supertraits {
                traits.push(TraitRef { def: sup.def, substs: subst_substs(&sup.substs, &cur.substs) });
            }
        }
        out
    }

    /// dyn 型の関連型の値：（関連型を持つトレイトの参照（Self は dyn 型自身）, 関連型, 値）
    pub fn dyn_assoc_values(&self, dyn_ty: &Ty) -> Vec<(TraitRef, DefId, Ty)> {
        let TyKind::Dyn(tr, s, ..) = dyn_ty.kind() else { return vec![] };
        let own = self.dyn_own_count(*tr).min(s.len());
        self.dyn_assoc_list(dyn_ty, *tr, s)
            .into_iter()
            .zip(s[own..].iter())
            .filter_map(|((t, a, _), v)| match v {
                GenericArg::Ty(v) => Some((t, a, v.clone())),
                _ => None,
            })
            .collect()
    }

    /// メソッドが vtable に載る（dyn から呼べる）か：§8.10.3 の 2〜5 を満たすか。
    /// 満たさなければ、その理由（メッセージ ID）
    pub fn dyn_method_violation(&self, m: DefId) -> Option<&'static str> {
        let sig = self.fn_sigs.get(&m)?;
        // `where Self: Sized` のメソッドは dyn から除く（本体がなくても、トレイトは dyn にできる）
        if self.requires_self_sized(m) {
            return Some("typeck-not-object-safe.where-self-sized");
        }
        match sig.self_kind {
            None => return Some("typeck-not-object-safe.no-self"),
            Some(SelfKind::Value) => return Some("typeck-not-object-safe.self-by-value"),
            _ => {}
        }
        if self.generics_of(m).params.iter().any(|p| p.kind != GenericParamKind::Lifetime) {
            return Some("typeck-not-object-safe.generic");
        }
        // 戻り値の `impl Trait`（§8.13.1）：中身の型が実装ごとに違うので、vtable で呼べない
        if self.has_own_opaque(&sig.output, m) {
            return Some("typeck-not-object-safe.impl-trait");
        }
        // Self を使う（関連型 `Self.Item` の中の Self は、dyn に書いた値で決まるのでよい）
        struct StripSelfProj;
        impl TyFolder for StripSelfProj {
            fn fold_ty(&mut self, t: &Ty) -> Ty {
                match t.kind() {
                    TyKind::Projection(_, s, _) if matches!(s.first(), Some(GenericArg::Ty(x)) if matches!(x.kind(), TyKind::Param(0, _))) => Ty::unit(),
                    _ => self.super_fold_ty(t),
                }
            }
        }
        let uses_self = |t: &Ty| {
            let mut r = false;
            StripSelfProj.fold_ty(t).walk(&mut |x| r |= matches!(x.kind(), TyKind::Param(0, _)));
            r
        };
        if sig.inputs.iter().skip(1).chain(std::iter::once(&sig.output)).any(|t| uses_self(t)) {
            return Some("typeck-not-object-safe.uses-self");
        }
        None
    }

    /// メソッド自身の述語に `Self: Sized` があるか（§8.10.3）
    pub fn requires_self_sized(&self, m: DefId) -> bool {
        self.predicates.get(&m).map_or(false, |ps| {
            ps.iter().any(|p| {
                matches!(p, Predicate::Trait(tr) if self.is_lang(tr.def, "Sized")
                    && matches!(tr.substs.first(), Some(GenericArg::Ty(t)) if matches!(t.kind(), TyKind::Param(0, _))))
            })
        })
    }

    /// 既定の本体を持つメソッドか
    pub fn has_default_body(&self, m: DefId) -> bool {
        matches!(&self.def(m).ast, DefAst::Fn(f) if f.body.is_some())
    }

    /// vtable に並べるメソッド：(メソッド, そのメソッドを持つトレイトの引数)。self_ty を Self とする
    pub fn dyn_methods(&self, self_ty: &Ty, tr: DefId, substs: &Substs) -> Vec<(DefId, Substs)> {
        let mut all = vec![];
        self.elaborate(&self.dyn_trait_ref(self_ty, tr, substs), &mut all, 0);
        let mut out = vec![];
        for t in all {
            if let Some(td) = self.traits.get(&t.def) {
                for (_, m) in &td.methods {
                    // dyn から呼べないメソッド（既定の本体を持つもの。§8.10.3）は vtable に載せない
                    if self.fn_trait_kind(t.def).is_none() && self.dyn_method_violation(*m).is_some() {
                        continue;
                    }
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
        // 上位トレイトの dyn 型にも、元の dyn に書いた関連型の値を並べる（§8.10.3）
        let va = self.dyn_assoc_values(dyn_ty);
        all.into_iter()
            .skip(1)
            .filter(|t| self.traits.contains_key(&t.def) && !self.is_lang(t.def, "Send") && !self.is_lang(t.def, "Share"))
            .map(|t| {
                let mut args: Vec<GenericArg> = t.substs.iter().skip(1).cloned().collect();
                for (_, ad, _) in self.dyn_assoc_list(self_ty, t.def, &args.clone().into()) {
                    let v = va.iter().find(|(_, a, _)| *a == ad).map(|(_, _, v)| v.clone()).unwrap_or_else(Ty::error);
                    args.push(GenericArg::Ty(v));
                }
                Ty::new(TyKind::Dyn(t.def, erase_regions_substs(&args.into()), 0, Region::Erased))
            })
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

    /// 中身へのポインタを1つだけ持ち、`T → dyn Tr` の型強制ができる構造体（`Box`・`Rc`・`Arc` とそれぞれの `Weak`。§8.10.1）
    pub fn is_dyn_ptr_adt(&self, d: DefId) -> bool {
        ["Box", "Rc", "Arc", "RcWeak", "ArcWeak"].iter().any(|n| self.lang(n) == Some(d))
    }

    /// 中身を共有する所有ポインタ（`Rc`・`Arc`）。`dyn Fn` を中身に持てば呼べる（§8.10.6）
    pub fn is_shared_ptr_adt(&self, d: DefId) -> bool {
        ["Rc", "Arc"].iter().any(|n| self.lang(n) == Some(d))
    }

    /// `&T`・`*T`・`Box[T]`・`Rc[T]`・`Arc[T]` の T
    fn ptr_pointee(&self, t: &Ty) -> Option<Ty> {
        match t.kind() {
            TyKind::Ref(_, _, x) | TyKind::Ptr(_, x) => Some(x.clone()),
            TyKind::Adt(d, s) if self.is_dyn_ptr_adt(*d) => match s.first() {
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
                TyKind::Adt(d, s) if self.is_dyn_ptr_adt(*d) => match s.first() {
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

    /// `drop_in_place[[]E]`（E は drop が必要）で呼ぶ、要素を順に drop する std の関数 `drop_slice[E](p, len)`
    pub fn drop_slice_instance(&self, t: &Ty) -> Option<Instance> {
        let TyKind::Slice(e) = t.kind() else { return None };
        if !self.may_need_drop(e) {
            return None;
        }
        let d = self.lang("drop_slice")?;
        Some(self.resolve_instance(d, &vec![GenericArg::Ty(e.clone())].into()))
    }

    /// ポインタの型（参照・生ポインタ・Box・Rc・Arc）の指す先の型
    pub fn unsize_pointee(&self, t: &Ty) -> Option<Ty> {
        match t.kind() {
            TyKind::Ref(_, _, x) | TyKind::Ptr(_, x) => Some(x.clone()),
            TyKind::Adt(d, s) if self.is_dyn_ptr_adt(*d) => match s.first() {
                Some(GenericArg::Ty(x)) => Some(x.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// 型強制 from → to が配列からスライスへの変換（`Box[[N]T] → Box[[]T]` など）なら、配列の長さ
    pub fn array_unsize_len(&self, from: &Ty, to: &Ty) -> Option<u64> {
        let (a, b) = (self.unsize_pointee(from)?, self.unsize_pointee(to)?);
        match (a.kind(), b.kind()) {
            (TyKind::Array(_, Const::Val(n)), TyKind::Slice(_)) => Some(*n as u64),
            _ => None,
        }
    }

    /// オブジェクト安全でなければ、その理由（メッセージ ID と引数）
    pub fn object_safety_violation(&self, tr: DefId) -> Option<(&'static str, String)> {
        let mut all = vec![];
        self.elaborate(&TraitRef { def: tr, substs: self.identity_substs(tr) }, &mut all, 0);
        for t in all {
            // `trait Tr: Sized` は dyn にできない（dyn Tr は大きさが決まらない）
            if self.is_lang(t.def, "Sized") {
                return Some(("typeck-not-object-safe.sized", String::new()));
            }
            let Some(td) = self.traits.get(&t.def) else { continue };
            // 関連型は dyn に値を書くのでよい（`dyn Iterator[Item = i32]`）。ジェネリックな関連型（§8.4.2）は書けない
            for (n, ad) in &td.assoc_tys {
                if !self.generics_of(*ad).params.is_empty() {
                    return Some(("typeck-not-object-safe.assoc-type-generic", n.clone()));
                }
            }
            if let Some((n, _)) = td.consts.first() {
                return Some(("typeck-not-object-safe.assoc-const", n.clone()));
            }
            for (name, m) in &td.methods {
                // 条件を満たさないメソッドも、既定の本体を持てば vtable から除くだけでよい（dyn からは呼べない）
                if let Some(why) = self.dyn_method_violation(*m) {
                    if !self.has_default_body(*m) && why != "typeck-not-object-safe.where-self-sized" {
                        return Some((why, name.clone()));
                    }
                }
            }
        }
        None
    }
}
