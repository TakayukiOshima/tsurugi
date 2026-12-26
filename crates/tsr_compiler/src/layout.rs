//! データレイアウト（詳細設計書 10.1）。両バックエンドとインタプリタで共有する。

use crate::ctx::Tcx;
use crate::ty::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Prim {
    I8,
    I16,
    I32,
    I64,
    I128,
    F32,
    F64,
    Ptr,
}

impl Prim {
    /// null ポインタ最適化の値の型（8 バイトはポインタ、それ未満は整数）
    pub fn niche(size: u64) -> Prim {
        match size {
            1 => Prim::I8,
            2 => Prim::I16,
            4 => Prim::I32,
            _ => Prim::Ptr,
        }
    }
    pub fn size(self) -> u64 {
        match self {
            Prim::I8 => 1,
            Prim::I16 => 2,
            Prim::I32 | Prim::F32 => 4,
            Prim::I64 | Prim::F64 | Prim::Ptr => 8,
            Prim::I128 => 16,
        }
    }
    pub fn llvm(self) -> &'static str {
        match self {
            Prim::I8 => "i8",
            Prim::I16 => "i16",
            Prim::I32 => "i32",
            Prim::I64 => "i64",
            Prim::I128 => "i128",
            Prim::F32 => "float",
            Prim::F64 => "double",
            Prim::Ptr => "ptr",
        }
    }
    pub fn int_of_size(n: u64) -> Prim {
        match n {
            1 => Prim::I8,
            2 => Prim::I16,
            4 => Prim::I32,
            16 => Prim::I128,
            _ => Prim::I64,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Variants {
    Single,
    /// 判別子（タグ）による列挙型
    Tagged { tag: Prim, tag_offset: u64, variants: Vec<Vec<u64>> },
    /// null ポインタ最適化：Option[&T] 等。null が null_variant を表す
    /// ptr_size はその値のバイト数（ポインタは 8、`NonZeroU32` などの整数は 1・2・4・8）
    NullPtr { dataful: u32, null_variant: u32, ptr_offset: u64, ptr_size: u64, dataful_offsets: Vec<u64> },
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub size: u64,
    pub align: u64,
    /// スカラーとしてレジスタで扱えるか
    pub scalar: Option<Prim>,
    pub fields: Vec<u64>,
    pub variants: Variants,
    /// 配列の要素の間隔
    pub stride: u64,
}

impl Layout {
    pub fn is_zst(&self) -> bool {
        self.size == 0
    }
    fn scalar(p: Prim) -> Layout {
        Layout { size: p.size(), align: p.size().min(16), scalar: Some(p), fields: vec![], variants: Variants::Single, stride: 0 }
    }
    fn zst() -> Layout {
        Layout { size: 0, align: 1, scalar: None, fields: vec![], variants: Variants::Single, stride: 0 }
    }
    fn fat_ptr() -> Layout {
        Layout { size: 16, align: 8, scalar: None, fields: vec![0, 8], variants: Variants::Single, stride: 0 }
    }
}

fn round_up(x: u64, a: u64) -> u64 {
    if a == 0 {
        return x;
    }
    x.div_ceil(a) * a
}

#[derive(Default)]
pub struct LayoutCx {
    cache: RefCell<HashMap<Ty, Rc<Layout>>>,
}

impl LayoutCx {
    pub fn of(&self, tcx: &Tcx, t: &Ty) -> Rc<Layout> {
        if let Some(l) = self.cache.borrow().get(t) {
            return l.clone();
        }
        let l = Rc::new(self.compute(tcx, t, 0));
        self.cache.borrow_mut().insert(t.clone(), l.clone());
        l
    }

    /// 構造体・タプルのフィールド配置：repr(C) 以外は配置の大きい順に並べ替えて詰める
    fn struct_layout(&self, tcx: &Tcx, tys: &[Ty], reorder: bool, depth: u32) -> (Vec<u64>, u64, u64) {
        let ls: Vec<Rc<Layout>> = tys.iter().map(|t| self.of_depth(tcx, t, depth + 1)).collect();
        let mut order: Vec<usize> = (0..tys.len()).collect();
        if reorder {
            order.sort_by(|a, b| ls[*b].align.cmp(&ls[*a].align));
        }
        let mut offsets = vec![0u64; tys.len()];
        let mut off = 0u64;
        let mut align = 1u64;
        for i in order {
            let l = &ls[i];
            off = round_up(off, l.align);
            offsets[i] = off;
            off += l.size;
            align = align.max(l.align);
        }
        (offsets, round_up(off, align), align)
    }

    fn of_depth(&self, tcx: &Tcx, t: &Ty, depth: u32) -> Rc<Layout> {
        if depth > 64 {
            panic!("layout of recursive type `{}` is infinite; use Box", tcx.ty_str(t));
        }
        if let Some(l) = self.cache.borrow().get(t) {
            return l.clone();
        }
        let l = Rc::new(self.compute(tcx, t, depth));
        self.cache.borrow_mut().insert(t.clone(), l.clone());
        l
    }

    fn compute(&self, tcx: &Tcx, t: &Ty, depth: u32) -> Layout {
        match t.kind() {
            TyKind::Bool => Layout::scalar(Prim::I8),
            TyKind::Char => Layout::scalar(Prim::I32),
            TyKind::Int(i) => Layout::scalar(Prim::int_of_size(i.bits() as u64 / 8)),
            TyKind::Float(FloatTy::F32) => Layout::scalar(Prim::F32),
            TyKind::Float(FloatTy::F64) => Layout::scalar(Prim::F64),
            TyKind::Never | TyKind::FnDef(..) | TyKind::Error => Layout::zst(),
            TyKind::Ref(_, _, p) | TyKind::Ptr(_, p) => {
                if tcx.is_unsized(p) {
                    Layout::fat_ptr()
                } else {
                    Layout::scalar(Prim::Ptr)
                }
            }
            TyKind::FnPtr(_) => Layout::scalar(Prim::Ptr),
            // クロージャは捕捉した変数のタプル（環境）と同じ配置
            TyKind::Closure(..) => (*self.of_depth(tcx, &t.closure_env_tuple().unwrap(), depth + 1)).clone(),
            TyKind::Str => Layout { size: 0, align: 1, scalar: None, fields: vec![], variants: Variants::Single, stride: 1 },
            TyKind::Slice(e) => {
                let el = self.of_depth(tcx, e, depth + 1);
                Layout { size: 0, align: el.align, scalar: None, fields: vec![], variants: Variants::Single, stride: round_up(el.size, el.align) }
            }
            TyKind::Array(e, n) => {
                let el = self.of_depth(tcx, e, depth + 1);
                let n = match n {
                    Const::Val(v) => *v,
                    _ => 0,
                };
                let stride = round_up(el.size, el.align);
                Layout { size: stride * n, align: el.align, scalar: None, fields: vec![], variants: Variants::Single, stride }
            }
            TyKind::Tuple(v) => {
                if v.is_empty() {
                    return Layout::zst();
                }
                let (offs, size, align) = self.struct_layout(tcx, v, true, depth);
                Layout { size, align, scalar: None, fields: offs, variants: Variants::Single, stride: 0 }
            }
            TyKind::Adt(d, s) => {
                let a = tcx.adt(*d);
                let reorder = !a.repr_c;
                let field_tys = |vi: usize| -> Vec<Ty> {
                    a.variants[vi].fields.iter().map(|f| tcx.normalize_concrete(&erase_regions(&subst(&f.ty, s)))).collect()
                };
                // 共用体（§3.4a）：すべてのフィールドをオフセット 0 に置き、大きさは最も大きいフィールドを整列に合わせて切り上げたもの
                if a.is_union {
                    let ls: Vec<Rc<Layout>> = field_tys(0).iter().map(|t| self.of_depth(tcx, t, depth + 1)).collect();
                    let align = ls.iter().map(|l| l.align).max().unwrap_or(1);
                    let size = round_up(ls.iter().map(|l| l.size).max().unwrap_or(0), align);
                    return Layout { size, align, scalar: None, fields: vec![0; ls.len()], variants: Variants::Single, stride: 0 };
                }
                if !a.is_enum {
                    let tys = field_tys(0);
                    let (offs, size, align) = self.struct_layout(tcx, &tys, reorder, depth);
                    return Layout { size, align, scalar: None, fields: offs, variants: Variants::Single, stride: 0 };
                }
                let nv = a.variants.len();
                if nv == 0 {
                    return Layout::zst();
                }
                // null ポインタ最適化
                if nv == 2 && !a.repr_c {
                    let f0 = field_tys(0);
                    let f1 = field_tys(1);
                    let (empty, full, ftys) = if f0.is_empty() { (0u32, 1u32, f1) } else { (1u32, 0u32, f0) };
                    let other_empty = if empty == 0 { a.variants[0].fields.is_empty() } else { a.variants[1].fields.is_empty() };
                    if other_empty && ftys.len() == 1 {
                        if let Some((ptr_offset, ptr_size)) = self.nonnull_offset(tcx, &ftys[0], depth + 1) {
                            let fl = self.of_depth(tcx, &ftys[0], depth + 1);
                            return Layout {
                                size: fl.size,
                                align: fl.align,
                                scalar: fl.scalar,
                                fields: vec![],
                                variants: Variants::NullPtr { dataful: full, null_variant: empty, ptr_offset, ptr_size, dataful_offsets: vec![0] },
                                stride: 0,
                            };
                        }
                    }
                }
                // @repr(C) の列挙型の判別値は C の enum と同じく int（4 バイト）
                let tag = if let Some(ds) = &a.discrs {
                    // 判別値を明示した列挙型（§3.4.1）：値の範囲が収まる最小の整数
                    let (lo, hi) = (*ds.iter().min().unwrap(), *ds.iter().max().unwrap());
                    let fits = |bits: u32| if lo < 0 { lo >= -(1i64 << (bits - 1)) && hi < (1i64 << (bits - 1)) } else { (hi as u64) < (1u64 << bits) };
                    if a.repr_c || (!fits(16) && fits(32)) {
                        Prim::I32
                    } else if fits(8) {
                        Prim::I8
                    } else if fits(16) {
                        Prim::I16
                    } else {
                        Prim::I64
                    }
                } else if a.repr_c || nv > 65536 {
                    Prim::I32
                } else if nv <= 256 {
                    Prim::I8
                } else {
                    Prim::I16
                };
                let mut max_size = 0u64;
                let mut align = tag.size();
                let mut vs = vec![];
                for vi in 0..nv {
                    let tys = field_tys(vi);
                    // 各バリアントのフィールドはタグの後ろに置く
                    let mut all = vec![Ty::int(match tag {
                        Prim::I8 => IntTy::U8,
                        Prim::I16 => IntTy::U16,
                        Prim::I64 => IntTy::U64,
                        _ => IntTy::U32,
                    })];
                    all.extend(tys.iter().cloned());
                    let ls: Vec<Rc<Layout>> = all.iter().map(|t| self.of_depth(tcx, t, depth + 1)).collect();
                    let mut order: Vec<usize> = (1..all.len()).collect();
                    if reorder {
                        order.sort_by(|a, b| ls[*b].align.cmp(&ls[*a].align));
                    }
                    let mut off = tag.size();
                    let mut offs = vec![0u64; tys.len()];
                    for i in order {
                        off = round_up(off, ls[i].align);
                        offs[i - 1] = off;
                        off += ls[i].size;
                        align = align.max(ls[i].align);
                    }
                    max_size = max_size.max(off);
                    vs.push(offs);
                }
                let size = round_up(max_size, align);
                let all_unit = vs.iter().all(|v| v.is_empty());
                Layout {
                    size,
                    align,
                    scalar: if all_unit && size == tag.size() { Some(tag) } else { None },
                    fields: vec![],
                    variants: Variants::Tagged { tag, tag_offset: 0, variants: vs },
                    stride: 0,
                }
            }
            TyKind::Dyn(..) => Layout { size: 0, align: 8, scalar: None, fields: vec![], variants: Variants::Single, stride: 0 },
            TyKind::Param(..) | TyKind::Projection(..) | TyKind::Opaque(..) | TyKind::Infer(_) => {
                panic!("layout of non-monomorphic type `{}`", tcx.ty_str(t))
            }
        }
    }

    /// 値の中で決して 0（null）にならない値の位置とバイト数（§15.1.4）。参照・関数ポインタと、
    /// `@nonnull` を付けた標準ライブラリの構造体（`Box`・`Rc`・`Arc`・`NonZeroU32` など）の最初のフィールド、
    /// およびそれらをフィールドに持つ構造体・タプル（`@repr(C)` でないもの）
    pub fn nonnull_offset(&self, tcx: &Tcx, t: &Ty, depth: u32) -> Option<(u64, u64)> {
        if depth > 64 {
            return None;
        }
        match t.kind() {
            TyKind::Ref(..) | TyKind::FnPtr(_) => Some((0, 8)),
            TyKind::Adt(d, s) => {
                let a = tcx.adt(*d);
                if a.is_enum {
                    return None;
                }
                let l = self.of_depth(tcx, t, depth);
                let def = tcx.def(*d);
                if def.has_attr("nonnull") && tcx.packages[def.package as usize].is_std && !a.variants[0].fields.is_empty() {
                    let ft = tcx.normalize_concrete(&erase_regions(&subst(&a.variants[0].fields[0].ty, s)));
                    // ポインタ（`*mut T`。dyn・スライスの太いポインタならデータのポインタ）は 8 バイト、整数（`NonZero`）はその大きさ
                    if !matches!(ft.kind(), TyKind::Int(_)) {
                        return Some((l.fields[0], 8));
                    }
                    let fl = self.of_depth(tcx, &ft, depth + 1);
                    if !matches!(fl.size, 1 | 2 | 4 | 8) {
                        return None;
                    }
                    return Some((l.fields[0], fl.size));
                }
                if a.repr_c {
                    return None;
                }
                for (i, f) in a.variants[0].fields.iter().enumerate() {
                    let ft = tcx.normalize_concrete(&erase_regions(&subst(&f.ty, s)));
                    if let Some((o, n)) = self.nonnull_offset(tcx, &ft, depth + 1) {
                        return Some((l.fields[i] + o, n));
                    }
                }
                None
            }
            TyKind::Tuple(v) => {
                let l = self.of_depth(tcx, t, depth);
                for (i, ft) in v.iter().enumerate() {
                    if let Some((o, n)) = self.nonnull_offset(tcx, ft, depth + 1) {
                        return Some((l.fields[i] + o, n));
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// 場所の型とフィールド番号から、オフセットとフィールド型
    pub fn field_offset(&self, tcx: &Tcx, t: &Ty, variant: Option<u32>, i: u32) -> u64 {
        let l = self.of(tcx, t);
        match (&l.variants, variant) {
            (Variants::Tagged { variants, .. }, Some(v)) => variants[v as usize][i as usize],
            (Variants::NullPtr { dataful_offsets, .. }, Some(_)) => dataful_offsets.get(i as usize).copied().unwrap_or(0),
            _ => l.fields.get(i as usize).copied().unwrap_or(0),
        }
    }
}
