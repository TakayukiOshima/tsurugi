//! match の網羅性検査（L-T-03）。有用性（usefulness）判定のアルゴリズムで、
//! 漏れているパターンの具体例を示す。

use super::TypeckResults;
use crate::ctx::*;
use crate::hir::{self, PatId, PatKind};
use crate::ty::*;
use tsr_diag::Diagnostic;
use tsr_syntax::ast::Lit;

#[derive(Clone, Debug, PartialEq)]
enum Ctor {
    Wild,
    Variant(usize),
    Single,
    Bool(bool),
    Range(i128, i128),
    /// 文字列リテラル：同じ文字列どうしだけが等しい
    Str(String),
    /// 照合できない構成子（浮動小数点など）。どの行も覆わない
    Opaque,
    /// スライスの長さちょうど n（フィールドは n 個）
    SliceFixed(u64),
    /// スライスの長さ p + s 以上（フィールドは前の p 個と後ろの s 個）。
    /// 網羅性の分割では「長さ L 以上」を SliceVar(L, 0) で表す
    SliceVar(u64, u64),
}

#[derive(Clone, Debug)]
struct DPat {
    ctor: Ctor,
    fields: Vec<DPat>,
    ty: Ty,
}

impl DPat {
    fn wild(ty: Ty) -> DPat {
        DPat { ctor: Ctor::Wild, fields: vec![], ty }
    }
}

struct Cx<'a> {
    tcx: &'a Tcx,
    body: &'a hir::Body,
    res: &'a TypeckResults,
}

fn lit_value(l: &Lit, neg: bool) -> Option<i128> {
    let v = match l {
        Lit::Int(v, _) => *v as i128,
        Lit::Char(c) => *c as i128,
        Lit::Byte(b) => *b as i128,
        _ => return None,
    };
    Some(if neg { -v } else { v })
}

fn int_range(t: &Ty) -> Option<(i128, i128)> {
    match t.kind() {
        TyKind::Int(i) => Some((i.min(), i.max().min(i128::MAX as u128) as i128)),
        TyKind::Char => Some((0, 0x10FFFF)),
        _ => None,
    }
}

impl<'a> Cx<'a> {
    /// パターンを分解する（or パターンは選択肢の列に展開）
    fn lower(&self, p: PatId) -> Vec<DPat> {
        let pat = self.body.pat(p);
        // pat_tys は暗黙の参照外しをした後（内側）の型。外側の参照の型を組み立て直す
        let ty = self.res.pat_tys[p as usize].clone();
        let derefs = self.res.pat_derefs.get(&p).cloned().unwrap_or_default();
        let mut ref_tys = vec![];
        let mut cur = ty.clone();
        for m in derefs.iter().rev() {
            cur = Ty::mk_ref(Region::Erased, *m, cur);
            ref_tys.push(cur.clone());
        }
        ref_tys.reverse(); // ref_tys[0] が最も外側
        let inner = self.lower_inner(&pat.kind, ty.clone(), p);
        // 外側に Ref の Single を被せる
        inner
            .into_iter()
            .map(|mut d| {
                for rt in ref_tys.iter().rev() {
                    d = DPat { ctor: Ctor::Single, fields: vec![d], ty: rt.clone() };
                }
                d
            })
            .collect()
    }

    fn lower_inner(&self, k: &PatKind, ty: Ty, p: PatId) -> Vec<DPat> {
        match k {
            PatKind::Wild | PatKind::Error => vec![DPat::wild(ty)],
            PatKind::Binding { sub, .. } => match sub {
                Some(s) => self.lower(*s),
                None => vec![DPat::wild(ty)],
            },
            PatKind::Lit(l, neg) => match l {
                Lit::Bool(b) => vec![DPat { ctor: Ctor::Bool(*b), fields: vec![], ty }],
                Lit::Str(st) => vec![DPat { ctor: Ctor::Str(st.clone()), fields: vec![], ty }],
                _ => match lit_value(l, *neg) {
                    Some(v) => vec![DPat { ctor: Ctor::Range(v, v), fields: vec![], ty }],
                    None => vec![DPat { ctor: Ctor::Opaque, fields: vec![], ty }],
                },
            },
            PatKind::Range { lo, hi, inclusive } => {
                // 省いた端は型の最小値・最大値
                let full = int_range(&ty);
                let a = match lo {
                    Some(l) => lit_value(&l.0, l.1),
                    None => full.map(|f| f.0),
                };
                let b = match hi {
                    Some(h) => lit_value(&h.0, h.1).map(|b| if *inclusive { b } else { b - 1 }),
                    None => full.map(|f| f.1),
                };
                let (Some(a), Some(b)) = (a, b) else {
                    return vec![DPat { ctor: Ctor::Opaque, fields: vec![], ty }];
                };
                vec![DPat { ctor: Ctor::Range(a, b), fields: vec![], ty }]
            }
            PatKind::Tuple(elems, _) => {
                let tys = match ty.kind() {
                    TyKind::Tuple(v) => v.clone(),
                    _ => return vec![DPat::wild(ty)],
                };
                // .. を含む場合の位置合わせ
                let positions = super::expand_rest(elems.len(), match k { PatKind::Tuple(_, r) => *r, _ => None }, tys.len())
                    .unwrap_or_default();
                let mut slots: Vec<Vec<DPat>> = tys.iter().map(|t| vec![DPat::wild(t.clone())]).collect();
                for (pi, fi) in elems.iter().zip(positions) {
                    slots[fi] = self.lower(*pi);
                }
                product(slots).into_iter().map(|f| DPat { ctor: Ctor::Single, fields: f, ty: ty.clone() }).collect()
            }
            PatKind::Path(res) => {
                if let Some((adt, vi, _)) = self.res.pat_adts.get(&p) {
                    let a = self.tcx.adt(*adt);
                    let ctor = if a.is_enum { Ctor::Variant(*vi) } else { Ctor::Single };
                    let fields = self.field_tys(&ty, &ctor).into_iter().map(DPat::wild).collect();
                    return vec![DPat { ctor, fields, ty }];
                }
                let _ = res;
                vec![DPat { ctor: Ctor::Opaque, fields: vec![], ty }]
            }
            PatKind::TupleStruct { elems, .. } => {
                let names: Vec<(Option<String>, PatId)> = elems.iter().map(|e| (None, *e)).collect();
                self.lower_adt(p, ty, &names)
            }
            PatKind::Struct { fields, .. } => {
                let names: Vec<(Option<String>, PatId)> = fields.iter().map(|(n, e)| (Some(n.name.clone()), *e)).collect();
                self.lower_adt(p, ty, &names)
            }
            PatKind::Ref(_, inner) => {
                self.lower(*inner).into_iter().map(|d| DPat { ctor: Ctor::Single, fields: vec![d], ty: ty.clone() }).collect()
            }
            PatKind::Or(alts) => alts.iter().flat_map(|a| self.lower(*a)).collect(),
            PatKind::Slice { prefix, rest, suffix } => {
                let (elem, len) = match ty.kind() {
                    TyKind::Array(e, Const::Val(n)) => (e.clone(), Some(*n)),
                    TyKind::Array(e, _) => (e.clone(), None),
                    TyKind::Slice(e) => (e.clone(), None),
                    _ => return vec![DPat::wild(ty)],
                };
                let pre: Vec<Vec<DPat>> = prefix.iter().map(|x| self.lower(*x)).collect();
                let suf: Vec<Vec<DPat>> = suffix.iter().map(|x| self.lower(*x)).collect();
                match (ty.kind(), len) {
                    // 長さが決まった配列：要素を n 個のフィールドとする単一の構成子
                    (TyKind::Array(..), Some(n)) => {
                        let mid = (n as usize).saturating_sub(pre.len() + suf.len());
                        let mut slots = pre;
                        slots.extend((0..mid).map(|_| vec![DPat::wild(elem.clone())]));
                        slots.extend(suf);
                        product(slots).into_iter().map(|f| DPat { ctor: Ctor::Single, fields: f, ty: ty.clone() }).collect()
                    }
                    // スライスと長さが型引数の配列：長さで場合分けする構成子
                    _ => {
                        let ctor = if rest.is_some() {
                            Ctor::SliceVar(pre.len() as u64, suf.len() as u64)
                        } else {
                            Ctor::SliceFixed(pre.len() as u64)
                        };
                        let mut slots = pre;
                        slots.extend(suf);
                        product(slots).into_iter().map(|f| DPat { ctor: ctor.clone(), fields: f, ty: ty.clone() }).collect()
                    }
                }
            }
        }
    }

    /// スライスの行の先頭 h を構成子 c で特殊化したフィールド（覆わなければ None）
    fn slice_fields(&self, h: &DPat, c: &Ctor, elem: &Ty) -> Option<Vec<DPat>> {
        let arity = match c {
            Ctor::SliceFixed(n) => *n,
            Ctor::SliceVar(p, s) => p + s,
            _ => return None,
        };
        match (&h.ctor, c) {
            (Ctor::Wild, _) => Some((0..arity).map(|_| DPat::wild(elem.clone())).collect()),
            (Ctor::SliceFixed(n), Ctor::SliceFixed(m)) if n == m => Some(h.fields.clone()),
            (Ctor::SliceVar(p, s), _) if p + s <= arity && (matches!(c, Ctor::SliceFixed(_)) || matches!(c, Ctor::SliceVar(..))) => {
                let (p, s) = (*p as usize, *s as usize);
                let mut f: Vec<DPat> = h.fields[..p].to_vec();
                f.extend((0..arity as usize - p - s).map(|_| DPat::wild(elem.clone())));
                f.extend(h.fields[p..p + s].iter().cloned());
                Some(f)
            }
            _ => None,
        }
    }

    /// スライスの列の構成子をすべて覆う分割：長さ 0〜L−1 と「長さ L 以上」
    fn slice_split(&self, column: &[&Ctor]) -> Vec<Ctor> {
        let mut l = 0u64;
        for c in column {
            match c {
                Ctor::SliceFixed(n) => l = l.max(n + 1),
                Ctor::SliceVar(p, s) => l = l.max(p + s),
                _ => {}
            }
        }
        let mut out: Vec<Ctor> = (0..l).map(Ctor::SliceFixed).collect();
        out.push(Ctor::SliceVar(l, 0));
        out
    }

    fn lower_adt(&self, p: PatId, ty: Ty, elems: &[(Option<String>, PatId)]) -> Vec<DPat> {
        let Some((adt, vi, idxs)) = self.res.pat_adts.get(&p) else { return vec![DPat::wild(ty)] };
        let a = self.tcx.adt(*adt);
        let ctor = if a.is_enum { Ctor::Variant(*vi) } else { Ctor::Single };
        let ftys = self.field_tys(&ty, &ctor);
        let mut slots: Vec<Vec<DPat>> = ftys.iter().map(|t| vec![DPat::wild(t.clone())]).collect();
        for ((_, pe), fi) in elems.iter().zip(idxs.iter()) {
            if *fi < slots.len() {
                slots[*fi] = self.lower(*pe);
            }
        }
        product(slots).into_iter().map(|f| DPat { ctor: ctor.clone(), fields: f, ty: ty.clone() }).collect()
    }

    fn field_tys(&self, ty: &Ty, ctor: &Ctor) -> Vec<Ty> {
        match (ty.kind(), ctor) {
            (TyKind::Adt(d, s), Ctor::Variant(vi)) => {
                let a = self.tcx.adt(*d);
                a.variants[*vi].fields.iter().map(|f| self.tcx.normalize_concrete(&erase_regions(&subst(&f.ty, s)))).collect()
            }
            (TyKind::Adt(d, s), Ctor::Single) => {
                let a = self.tcx.adt(*d);
                a.variants[0].fields.iter().map(|f| self.tcx.normalize_concrete(&erase_regions(&subst(&f.ty, s)))).collect()
            }
            (TyKind::Tuple(v), Ctor::Single) => v.clone(),
            (TyKind::Ref(_, _, t), Ctor::Single) => vec![t.clone()],
            (TyKind::Array(e, Const::Val(n)), Ctor::Single) => (0..*n).map(|_| e.clone()).collect(),
            (_, Ctor::SliceFixed(n)) if slice_like(ty).is_some() => (0..*n).map(|_| slice_like(ty).unwrap()).collect(),
            (_, Ctor::SliceVar(p, s)) if slice_like(ty).is_some() => (0..p + s).map(|_| slice_like(ty).unwrap()).collect(),
            _ => vec![],
        }
    }

    /// 型の構成子の全体（有限なら列挙、無限なら None）
    fn all_ctors(&self, ty: &Ty, column: &[&Ctor]) -> Option<Vec<Ctor>> {
        match ty.kind() {
            TyKind::Bool => Some(vec![Ctor::Bool(false), Ctor::Bool(true)]),
            TyKind::Adt(d, _) => {
                let a = self.tcx.adt(*d);
                if a.is_enum {
                    Some((0..a.variants.len()).map(Ctor::Variant).collect())
                } else {
                    Some(vec![Ctor::Single])
                }
            }
            TyKind::Tuple(_) | TyKind::Ref(..) | TyKind::Array(_, Const::Val(_)) => Some(vec![Ctor::Single]),
            TyKind::Slice(_) | TyKind::Array(..) => Some(self.slice_split(column)),
            TyKind::Never => Some(vec![]),
            _ => {
                let (lo, hi) = int_range(ty)?;
                // 列の範囲の境界で全域を分割する
                let mut bounds: Vec<i128> = vec![lo];
                for c in column {
                    if let Ctor::Range(a, b) = c {
                        bounds.push(*a);
                        if *b < hi {
                            bounds.push(b + 1);
                        }
                    }
                }
                bounds.sort();
                bounds.dedup();
                let mut out = vec![];
                for (i, b) in bounds.iter().enumerate() {
                    if *b < lo || *b > hi {
                        continue;
                    }
                    let end = bounds.get(i + 1).map(|n| n - 1).unwrap_or(hi).min(hi);
                    out.push(Ctor::Range(*b, end));
                }
                Some(out)
            }
        }
    }

    fn covers(&self, row_ctor: &Ctor, c: &Ctor) -> bool {
        match (row_ctor, c) {
            (Ctor::Wild, _) => true,
            (Ctor::Range(a, b), Ctor::Range(x, y)) => a <= x && y <= b,
            (Ctor::SliceVar(p, s), Ctor::SliceFixed(n)) => p + s <= *n,
            (Ctor::SliceVar(p, s), Ctor::SliceVar(x, y)) => p + s <= x + y,
            (Ctor::Opaque, _) | (_, Ctor::Opaque) => false,
            (a, b) => a == b,
        }
    }

    fn specialize(&self, rows: &[Vec<DPat>], c: &Ctor, ftys: &[Ty]) -> Vec<Vec<DPat>> {
        let mut out = vec![];
        for r in rows {
            let h = &r[0];
            if !self.covers(&h.ctor, c) {
                continue;
            }
            if let (Some(e), Ctor::SliceFixed(_) | Ctor::SliceVar(..)) = (slice_like(&h.ty), c) {
                let Some(mut nr) = self.slice_fields(h, c, &e) else { continue };
                nr.extend(r[1..].iter().cloned());
                out.push(nr);
                continue;
            }
            let mut nr: Vec<DPat> = if h.ctor == Ctor::Wild {
                ftys.iter().map(|t| DPat::wild(t.clone())).collect()
            } else {
                let mut f = h.fields.clone();
                f.truncate(ftys.len());
                while f.len() < ftys.len() {
                    f.push(DPat::wild(ftys[f.len()].clone()));
                }
                f
            };
            nr.extend(r[1..].iter().cloned());
            out.push(nr);
        }
        out
    }

    /// v が rows に対して有用なら、その具体例（v と同じ長さ）を返す
    fn useful(&self, rows: &[Vec<DPat>], v: &[DPat], depth: u32) -> Option<Vec<DPat>> {
        if depth > 64 {
            return None;
        }
        if v.is_empty() {
            return if rows.is_empty() { Some(vec![]) } else { None };
        }
        let head = &v[0];
        let ty = head.ty.clone();
        // 先頭が「長さ p+s 以上」のスライスなら、行の長さに合わせて分割したそれぞれを調べる
        if let (Ctor::SliceVar(..), Some(e)) = (&head.ctor, slice_like(&ty)) {
            let e = &e;
            let mut column: Vec<&Ctor> = rows.iter().map(|r| &r[0].ctor).filter(|c| **c != Ctor::Wild).collect();
            column.push(&head.ctor);
            for c in self.slice_split(&column) {
                if !self.covers(&head.ctor, &c) {
                    continue;
                }
                let ftys = self.field_tys(&ty, &c);
                let spec = self.specialize(rows, &c, &ftys);
                let Some(mut nv) = self.slice_fields(head, &c, e) else { continue };
                let n = nv.len();
                nv.extend(v[1..].iter().cloned());
                if let Some(w) = self.useful(&spec, &nv, depth + 1) {
                    let mut out = vec![DPat { ctor: c.clone(), fields: w[..n].to_vec(), ty: ty.clone() }];
                    out.extend(w[n..].iter().cloned());
                    return Some(out);
                }
            }
            return None;
        }
        if head.ctor != Ctor::Wild {
            let ftys = self.field_tys(&ty, &head.ctor);
            let spec = self.specialize(rows, &head.ctor, &ftys);
            let mut nv = head.fields.clone();
            nv.truncate(ftys.len());
            while nv.len() < ftys.len() {
                nv.push(DPat::wild(ftys[nv.len()].clone()));
            }
            let head = DPat { ctor: head.ctor.clone(), fields: nv.clone(), ty: ty.clone() };
            nv.extend(v[1..].iter().cloned());
            let w = self.useful(&spec, &nv, depth + 1)?;
            let n = head.fields.len();
            let mut out = vec![DPat { ctor: head.ctor.clone(), fields: w[..n].to_vec(), ty }];
            out.extend(w[n..].iter().cloned());
            return Some(out);
        }
        let column: Vec<&Ctor> = rows.iter().map(|r| &r[0].ctor).filter(|c| **c != Ctor::Wild).collect();
        let all = self.all_ctors(&ty, &column);
        if let Some(all) = &all {
            let complete = all.iter().all(|c| column.iter().any(|rc| self.covers(rc, c)));
            if complete {
                for c in all {
                    let ftys = self.field_tys(&ty, c);
                    let spec = self.specialize(rows, c, &ftys);
                    let mut nv: Vec<DPat> = ftys.iter().map(|t| DPat::wild(t.clone())).collect();
                    let n = nv.len();
                    nv.extend(v[1..].iter().cloned());
                    if let Some(w) = self.useful(&spec, &nv, depth + 1) {
                        let mut out = vec![DPat { ctor: c.clone(), fields: w[..n].to_vec(), ty: ty.clone() }];
                        out.extend(w[n..].iter().cloned());
                        return Some(out);
                    }
                }
                return None;
            }
        }
        // 既定行列：先頭が Wild の行
        let default: Vec<Vec<DPat>> = rows.iter().filter(|r| r[0].ctor == Ctor::Wild).map(|r| r[1..].to_vec()).collect();
        let w = self.useful(&default, &v[1..], depth + 1)?;
        let missing = match &all {
            Some(all) => all.iter().find(|c| !column.iter().any(|rc| self.covers(rc, c))).cloned(),
            None => None,
        };
        let head = match missing {
            Some(c) => {
                let ftys = self.field_tys(&ty, &c);
                DPat { ctor: c, fields: ftys.into_iter().map(DPat::wild).collect(), ty: ty.clone() }
            }
            None => DPat::wild(ty.clone()),
        };
        let mut out = vec![head];
        out.extend(w);
        Some(out)
    }

    fn show(&self, d: &DPat) -> String {
        match (&d.ctor, d.ty.kind()) {
            (Ctor::Wild, _) => "_".into(),
            (Ctor::Bool(b), _) => b.to_string(),
            (Ctor::Str(s), _) => format!("{:?}", s),
            (Ctor::Range(a, b), k) => {
                let f = |v: i128| -> String {
                    if let TyKind::Char = k {
                        format!("{:?}", char::from_u32(v as u32).unwrap_or('?'))
                    } else {
                        v.to_string()
                    }
                };
                if a == b {
                    f(*a)
                } else {
                    format!("{}..={}", f(*a), f(*b))
                }
            }
            (Ctor::Variant(vi), TyKind::Adt(ad, _)) => {
                let a = self.tcx.adt(*ad);
                let v = &a.variants[*vi];
                let name = if self.tcx.lang("Option") == Some(*ad) || self.tcx.lang("Result") == Some(*ad) {
                    v.name.clone()
                } else {
                    format!("{}.{}", self.tcx.def(*ad).name, v.name)
                };
                match v.ctor {
                    CtorKind::Unit => name,
                    CtorKind::Tuple => format!("{}({})", name, d.fields.iter().map(|f| self.show(f)).collect::<Vec<_>>().join(", ")),
                    CtorKind::Named => {
                        let parts: Vec<String> =
                            v.fields.iter().zip(&d.fields).map(|(f, p)| format!("{}: {}", f.name, self.show(p))).collect();
                        format!("{} {{ {} }}", name, parts.join(", "))
                    }
                }
            }
            (Ctor::Single, TyKind::Tuple(_)) => format!("({})", d.fields.iter().map(|f| self.show(f)).collect::<Vec<_>>().join(", ")),
            (Ctor::Single, TyKind::Ref(..)) => format!("&{}", self.show(&d.fields[0])),
            (Ctor::Single, TyKind::Array(..)) | (Ctor::SliceFixed(_), _) => {
                format!("[{}]", d.fields.iter().map(|f| self.show(f)).collect::<Vec<_>>().join(", "))
            }
            (Ctor::SliceVar(p, _), _) => {
                let mut parts: Vec<String> = d.fields[..(*p as usize).min(d.fields.len())].iter().map(|f| self.show(f)).collect();
                parts.push("..".into());
                parts.extend(d.fields[(*p as usize).min(d.fields.len())..].iter().map(|f| self.show(f)));
                format!("[{}]", parts.join(", "))
            }
            (Ctor::Single, TyKind::Adt(ad, _)) => {
                let a = self.tcx.adt(*ad);
                let v = &a.variants[0];
                match v.ctor {
                    CtorKind::Unit => v.name.clone(),
                    CtorKind::Tuple => format!("{}({})", v.name, d.fields.iter().map(|f| self.show(f)).collect::<Vec<_>>().join(", ")),
                    CtorKind::Named => {
                        let parts: Vec<String> =
                            v.fields.iter().zip(&d.fields).map(|(f, p)| format!("{}: {}", f.name, self.show(p))).collect();
                        format!("{} {{ {} }}", v.name, parts.join(", "))
                    }
                }
            }
            _ => "_".into(),
        }
    }
}

fn product(slots: Vec<Vec<DPat>>) -> Vec<Vec<DPat>> {
    let mut out: Vec<Vec<DPat>> = vec![vec![]];
    for s in slots {
        let mut next = vec![];
        for prefix in &out {
            for alt in &s {
                let mut p = prefix.clone();
                p.push(alt.clone());
                next.push(p);
                if next.len() > 4096 {
                    break;
                }
            }
        }
        out = next;
    }
    out
}

pub fn check(tcx: &Tcx, body: &hir::Body, res: &TypeckResults, id: u32, is_let: bool) {
    let cx = Cx { tcx, body, res };
    if is_let {
        let p = id as PatId;
        let rows: Vec<Vec<DPat>> = cx.lower(p).into_iter().map(|d| vec![d]).collect();
        // pat_tys は暗黙の参照外しの後の型。照合する値の型（外側の参照）に戻す
        let mut ty = res.pat_tys[p as usize].clone();
        for m in res.pat_derefs.get(&p).cloned().unwrap_or_default().iter().rev() {
            ty = Ty::mk_ref(Region::Erased, *m, ty);
        }
        if ty.has_error() {
            return;
        }
        if let Some(w) = cx.useful(&rows, &[DPat::wild(ty)], 0) {
            tcx.emit(
                Diagnostic::error("E2042", "typeck-refutable-let")
                    .arg("pat", cx.show(&w[0]))
                    .span(body.pat(p).span)
                    .note("typeck-refutable-let.note"),
            );
        }
        return;
    }
    let hir::ExprKind::Match(scrut, arms) = &body.expr(id).kind else { return };
    let sty = res.expr_tys[*scrut as usize].clone();
    if sty.has_error() {
        return;
    }
    let mut rows: Vec<Vec<DPat>> = vec![];
    for arm in arms {
        let alts = cx.lower(arm.pat);
        // 到達不能な腕の警告
        let mut any_useful = false;
        for a in &alts {
            if cx.useful(&rows, &[a.clone()], 0).is_some() {
                any_useful = true;
            }
        }
        if !any_useful {
            match body.desugared_wild.iter().find(|(w, _)| *w == arm.pat) {
                // if let・while let・let … else のパターンが反駁不能
                Some((_, user)) => tcx.emit(Diagnostic::warning("W0004", "typeck-irrefutable-let").span(*user).note("typeck-irrefutable-let.note")),
                None if body.matches_wild.contains(&arm.pat) => tcx.emit(
                    Diagnostic::warning("W0004", "typeck-irrefutable-let").span(body.pat(arm.pat).span).note("typeck-irrefutable-let.matches"),
                ),
                None => tcx.emit(Diagnostic::warning("W0003", "typeck-unreachable-arm").span(body.pat(arm.pat).span)),
            }
        }
        if arm.guard.is_none() {
            for a in alts {
                rows.push(vec![a]);
            }
        }
    }
    if let Some(w) = cx.useful(&rows, &[DPat::wild(sty)], 0) {
        let pat = cx.show(&w[0]);
        let last = arms.last().map(|a| a.span).unwrap_or(body.expr(id).span);
        tcx.emit(
            Diagnostic::error("E2007", "typeck-non-exhaustive")
                .arg("pat", &pat)
                .span(body.expr(*scrut).span)
                .primary_label("typeck-non-exhaustive.label")
                .fix(last.shrink_to_hi(), format!("\n{} => todo()", pat), "typeck-non-exhaustive.fix"),
        );
    }
}

/// スライス、または長さが型引数の配列（網羅性ではスライスと同じく長さで場合分けする）の要素の型
fn slice_like(t: &Ty) -> Option<Ty> {
    match t.kind() {
        TyKind::Slice(e) => Some(e.clone()),
        TyKind::Array(e, c) if !matches!(c, Const::Val(_)) => Some(e.clone()),
        _ => None,
    }
}
