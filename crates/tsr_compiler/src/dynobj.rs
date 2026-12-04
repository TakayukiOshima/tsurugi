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
//!
//! メソッドの呼出しは単相化の後で、vtable から読み出した関数ポインタの間接呼出しに置き換える（mono.rs）。

use crate::ctx::*;
use crate::mono::Instance;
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
        let TyKind::Dyn(tr, s) = dyn_ty.kind() else { return None };
        self.dyn_methods(dyn_ty, *tr, s).iter().position(|(m, _)| *m == method).map(|i| i as u32 + VT_METHODS)
    }

    /// 具体型 concrete を dyn_ty として使うときの vtable のメソッド（具体的な呼出し先）
    pub fn vtable_methods(&self, concrete: &Ty, dyn_ty: &Ty) -> Vec<Instance> {
        let TyKind::Dyn(tr, s) = dyn_ty.kind() else { return vec![] };
        self.dyn_methods(concrete, *tr, s).into_iter().map(|(m, ts)| self.resolve_instance(m, &ts)).collect()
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
