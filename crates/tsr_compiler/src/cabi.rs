//! C の呼出し規約での引数・戻り値の渡し方（言語仕様 §11.5.3）。両バックエンドで共有する。
//!
//! x86-64 System V（Linux・Kura）：16 バイト以下の構造体・タプルは 8 バイトごとに INTEGER（汎用レジスタ）か
//! SSE（XMM レジスタ）に分類してレジスタで渡し、それより大きいものはスタックに値で置く（byval）。
//! 戻り値も 16 バイト以下は RAX・RDX・XMM0・XMM1 で返し、それより大きいものは呼出し側の領域に書く（sret）。
//! レジスタ（汎用 6 本・XMM 8 本）が足りない構造体は、丸ごとスタックに置く。
//! Windows x64（UEFI アプリ）：1・2・4・8 バイトの構造体は整数レジスタ 1 本、それ以外は複製へのポインタで渡す。
//! AArch64（AAPCS64、Linux）：同じ浮動小数点型 1〜4 個からなる構造体（HFA）は浮動小数点レジスタ、それ以外の
//! 16 バイト以下の構造体は汎用レジスタ（16 バイト境界のものは偶数番から）で渡し、より大きいものは複製へのポインタで
//! 渡す。戻り値も同じ分け方で、16 バイトを超えるものは x8 で渡された領域に書く。LLVM IR では clang と同じく
//! `[n x i64]`・`[n x float]` などの配列の型で表し、レジスタが足りないときにスタックへ回すのは LLVM が行う。
//! RISC-V（RV64 の LP64D、Linux）：入れ子と配列をほどいて 1〜2 個のスカラーになり、浮動小数点を含む構造体
//! （浮動小数点 1〜2 個、または浮動小数点 1 個と整数 1 個）は、浮動小数点レジスタ（と汎用レジスタ）が残っていれば
//! それで渡す（LLVM IR では clang と同じく `{ double, i32 }` などの構造体の型）。それ以外の 16 バイト以下の構造体は
//! 汎用レジスタ（`[n x i64]`、16 バイト境界のものは `i128`）、より大きいものは複製へのポインタで渡す。戻り値も同じで、
//! 16 バイトを超えるものは a0 で渡された領域に書く。32 ビット以下の整数は 64 ビットに広げて渡す（`i32` は符号の有無に
//! よらず符号拡張）。

use crate::ctx::Tcx;
use crate::layout::{LayoutCx, Prim, Variants};
use crate::ty::*;

/// 8 バイトごとの分類
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reg {
    /// 汎用レジスタ（i64 として渡す）
    Int,
    /// XMM レジスタ（f64 として渡す。f32 2つは下位 64 ビットにそのまま入る）
    Sse,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArgAbi {
    /// 大きさ 0（渡さない）
    Ignore,
    /// スカラー：従来どおり
    Scalar(Prim),
    /// 構造体を 8 バイトずつレジスタで渡す（1〜2 個）
    Regs(Vec<Reg>),
    /// 引数：スタックに値で置く（byval）。戻り値：呼出し側の領域へのポインタを隠れた第1引数で渡す（sret）
    Memory,
    /// 引数：複製へのポインタを渡す（Windows x64、AArch64 の 16 バイトを超える構造体）
    Indirect,
    /// 同じ型の要素 n 個の配列として渡す（AArch64：`[n x i64]`・`[n x double]` など）
    Block(Prim, u8),
    /// ほどいたスカラー 1〜2 個の構造体として渡す（RISC-V：`double`・`{ float, float }`・`{ double, i32 }` など）。
    /// 各スカラーは LLVM の自然な配置の位置にある（確かめてから選ぶ）
    Flat(Vec<Prim>),
}

#[derive(Clone, Debug)]
pub struct FnAbi {
    pub ret: ArgAbi,
    pub args: Vec<ArgAbi>,
}

impl FnAbi {
    pub fn sret(&self) -> bool {
        self.ret == ArgAbi::Memory
    }
}

fn is_windows(tcx: &Tcx) -> bool {
    tcx.opts.target_triple.contains("windows")
}

/// 出力の対象が RISC-V（RV64）か
pub fn is_riscv(tcx: &Tcx) -> bool {
    tcx.opts.target_triple.starts_with("riscv64")
}

/// RISC-V の浮動小数点の呼出し規約で渡せる構造体なら、ほどいたスカラーの並び（LLVM の自然な配置と一致するもの）
fn riscv_flat(tcx: &Tcx, lcx: &LayoutCx, t: &Ty) -> Option<Vec<Prim>> {
    let mut ls = vec![];
    if !leaves(tcx, lcx, t, 0, &mut ls) || ls.is_empty() || ls.len() > 2 {
        return None;
    }
    let fp = |p: Prim| matches!(p, Prim::F32 | Prim::F64);
    let int = |p: Prim| matches!(p, Prim::I8 | Prim::I16 | Prim::I32 | Prim::I64);
    let ok = match ls.as_slice() {
        [(_, a)] => fp(*a),
        [(_, a), (_, b)] => (fp(*a) && (fp(*b) || int(*b))) || (int(*a) && fp(*b)),
        _ => false,
    };
    if !ok || ls[0].0 != 0 {
        return None;
    }
    if let [(_, a), (off, b)] = ls.as_slice() {
        if *off != a.size().div_ceil(b.size()) * b.size() {
            return None;
        }
    }
    Some(ls.into_iter().map(|(_, p)| p).collect())
}

/// RISC-V の分類。gpr・fpr は残りの引数レジスタの数で、使った分を減らす
fn classify_riscv(tcx: &Tcx, lcx: &LayoutCx, t: &Ty, gpr: &mut i32, fpr: &mut i32) -> ArgAbi {
    let l = lcx.of(tcx, t);
    if l.is_zst() || t.is_never() {
        return ArgAbi::Ignore;
    }
    if let Some(p) = l.scalar {
        match p {
            Prim::F32 | Prim::F64 if *fpr > 0 => *fpr -= 1,
            Prim::I128 => *gpr -= 2,
            _ => *gpr -= 1,
        }
        return ArgAbi::Scalar(p);
    }
    if let Some(ps) = riscv_flat(tcx, lcx, t) {
        let nf = ps.iter().filter(|p| matches!(p, Prim::F32 | Prim::F64)).count() as i32;
        let ni = ps.len() as i32 - nf;
        if nf <= *fpr && ni <= *gpr {
            *fpr -= nf;
            *gpr -= ni;
            return ArgAbi::Flat(ps);
        }
    }
    if l.size > 16 {
        *gpr -= 1;
        return ArgAbi::Indirect;
    }
    if l.align >= 16 {
        *gpr -= 2;
        return ArgAbi::Block(Prim::I128, 1);
    }
    let n = l.size.div_ceil(8) as u8;
    *gpr -= n as i32;
    ArgAbi::Block(Prim::I64, n)
}

/// C の関数との受け渡しで整数を 64 ビットに広げる属性（RISC-V だけ。`i32` は符号の有無によらず符号拡張）
pub fn ext_attr(tcx: &Tcx, t: &Ty) -> &'static str {
    if !is_riscv(tcx) {
        return "";
    }
    match t.kind() {
        TyKind::Bool => "zeroext",
        TyKind::Int(IntTy::I8 | IntTy::I16 | IntTy::I32 | IntTy::U32) | TyKind::Char => "signext",
        TyKind::Int(IntTy::U8 | IntTy::U16) => "zeroext",
        _ => "",
    }
}

/// 出力の対象が AArch64 か
pub fn is_aarch64(tcx: &Tcx) -> bool {
    tcx.opts.target_triple.starts_with("aarch64")
}

/// AAPCS64 の構造体の分類
fn classify_aarch64(tcx: &Tcx, lcx: &LayoutCx, t: &Ty) -> ArgAbi {
    let l = lcx.of(tcx, t);
    let mut ls = vec![];
    if leaves(tcx, lcx, t, 0, &mut ls) && !ls.is_empty() && ls.len() <= 4 {
        // HFA：同じ浮動小数点型が隙間なく並ぶ（列挙型の判別子などがあれば HFA ではない）
        let p = ls[0].1;
        if matches!(p, Prim::F32 | Prim::F64) && ls.iter().enumerate().all(|(i, (off, q))| *q == p && *off == i as u64 * p.size()) && l.size == ls.len() as u64 * p.size() {
            return ArgAbi::Block(p, ls.len() as u8);
        }
    }
    if l.size > 16 {
        return ArgAbi::Indirect;
    }
    if l.align >= 16 {
        return ArgAbi::Block(Prim::I128, 1);
    }
    ArgAbi::Block(Prim::I64, l.size.div_ceil(8) as u8)
}

impl ArgAbi {
    /// Block の LLVM の型と、読み書きに使う領域の大きさ
    pub fn block_llvm(p: Prim, n: u8) -> (String, u64) {
        (format!("[{} x {}]", n, p.llvm()), n as u64 * p.size())
    }
    /// メモリから 1 回で読み書きする型で渡すもの（Block・Flat）の LLVM の型と大きさ
    pub fn mem_llvm(&self) -> Option<(String, u64)> {
        match self {
            ArgAbi::Block(p, n) => Some(Self::block_llvm(*p, *n)),
            ArgAbi::Flat(ps) => Some(flat_llvm(ps)),
            _ => None,
        }
    }
}

/// Flat の LLVM の型と大きさ（1 個ならそのスカラーの型）
fn flat_llvm(ps: &[Prim]) -> (String, u64) {
    match ps {
        [p] => (p.llvm().to_string(), p.size()),
        _ => {
            let mut size = 0u64;
            let mut align = 1u64;
            for p in ps {
                size = size.div_ceil(p.size()) * p.size() + p.size();
                align = align.max(p.size());
            }
            (format!("{{ {} }}", ps.iter().map(|p| p.llvm()).collect::<Vec<_>>().join(", ")), size.div_ceil(align) * align)
        }
    }
}

/// 型の中のスカラーをオフセットとともに並べる。扱えない型（動的な大きさなど）なら false
fn leaves(tcx: &Tcx, lcx: &LayoutCx, t: &Ty, base: u64, out: &mut Vec<(u64, Prim)>) -> bool {
    let l = lcx.of(tcx, t);
    if l.is_zst() {
        return true;
    }
    if let Some(p) = l.scalar {
        if p == Prim::I128 {
            out.push((base, Prim::I64));
            out.push((base + 8, Prim::I64));
        } else {
            out.push((base, p));
        }
        return true;
    }
    match t.kind() {
        TyKind::Tuple(v) => v.iter().enumerate().all(|(i, ft)| leaves(tcx, lcx, ft, base + l.fields[i], out)),
        TyKind::Closure(..) => leaves(tcx, lcx, &t.closure_env_tuple().unwrap(), base, out),
        TyKind::Array(e, n) => {
            let n = match n {
                Const::Val(v) => *v,
                _ => return false,
            };
            (0..n).all(|i| leaves(tcx, lcx, e, base + i * l.stride, out))
        }
        TyKind::Ref(..) | TyKind::Ptr(..) => {
            // 太いポインタ：データへのポインタと長さ（または vtable）
            out.push((base, Prim::Ptr));
            out.push((base + 8, Prim::I64));
            true
        }
        TyKind::Adt(d, s) => {
            let a = tcx.adt(*d);
            let fty = |f: &Ty| tcx.normalize_concrete(&erase_regions(&subst(f, s)));
            match &l.variants {
                Variants::Single => a.variants[0].fields.iter().enumerate().all(|(i, f)| leaves(tcx, lcx, &fty(&f.ty), base + l.fields[i], out)),
                Variants::Tagged { tag, tag_offset, variants } => {
                    out.push((base + tag_offset, *tag));
                    variants.iter().enumerate().all(|(vi, offs)| {
                        a.variants[vi].fields.iter().enumerate().all(|(i, f)| leaves(tcx, lcx, &fty(&f.ty), base + offs[i], out))
                    })
                }
                Variants::NullPtr { dataful, dataful_offsets, .. } => a.variants[*dataful as usize]
                    .fields
                    .iter()
                    .enumerate()
                    .all(|(i, f)| leaves(tcx, lcx, &fty(&f.ty), base + dataful_offsets.get(i).copied().unwrap_or(0), out)),
            }
        }
        _ => false,
    }
}

/// スカラーでない、大きさのある型の分類
fn classify_aggregate(tcx: &Tcx, lcx: &LayoutCx, t: &Ty) -> ArgAbi {
    let l = lcx.of(tcx, t);
    if is_windows(tcx) {
        return if matches!(l.size, 1 | 2 | 4 | 8) { ArgAbi::Regs(vec![Reg::Int]) } else { ArgAbi::Indirect };
    }
    if is_aarch64(tcx) {
        return classify_aarch64(tcx, lcx, t);
    }
    if l.size > 16 {
        return ArgAbi::Memory;
    }
    let mut ls = vec![];
    if !leaves(tcx, lcx, t, 0, &mut ls) {
        return ArgAbi::Memory;
    }
    let n = l.size.div_ceil(8) as usize;
    let mut cls: Vec<Option<Reg>> = vec![None; n];
    for (off, p) in ls {
        let i = (off / 8) as usize;
        // 8 バイトの境界をまたぐスカラー（詰めた配置）はメモリで渡す
        if off % 8 + p.size() > 8 || i >= n {
            return ArgAbi::Memory;
        }
        let c = if matches!(p, Prim::F32 | Prim::F64) { Reg::Sse } else { Reg::Int };
        cls[i] = Some(match cls[i] {
            Some(Reg::Int) => Reg::Int,
            _ => c,
        });
    }
    ArgAbi::Regs(cls.into_iter().map(|c| c.unwrap_or(Reg::Sse)).collect())
}

pub fn classify(tcx: &Tcx, lcx: &LayoutCx, t: &Ty) -> ArgAbi {
    let l = lcx.of(tcx, t);
    if l.is_zst() || t.is_never() {
        return ArgAbi::Ignore;
    }
    match l.scalar {
        Some(p) => ArgAbi::Scalar(p),
        None => classify_aggregate(tcx, lcx, t),
    }
}

/// C の関数の引数・戻り値の渡し方。System V ではレジスタの残りに入らない構造体をスタックに回す
pub fn fn_abi(tcx: &Tcx, lcx: &LayoutCx, inputs: &[Ty], output: &Ty) -> FnAbi {
    if is_riscv(tcx) {
        // 戻り値は fa0・fa1 と a0・a1。大きなものは a0 で領域を受け取るので、引数の汎用レジスタが 1 本減る
        let (mut rg, mut rf) = (2, 2);
        let mut ret = classify_riscv(tcx, lcx, output, &mut rg, &mut rf);
        let mut gpr = 8;
        if ret == ArgAbi::Indirect {
            ret = ArgAbi::Memory;
            gpr -= 1;
        }
        let mut fpr = 8;
        let args = inputs.iter().map(|t| classify_riscv(tcx, lcx, t, &mut gpr, &mut fpr)).collect();
        return FnAbi { ret, args };
    }
    let mut ret = classify(tcx, lcx, output);
    if ret == ArgAbi::Indirect {
        ret = ArgAbi::Memory;
    }
    let mut gpr: i32 = if ret == ArgAbi::Memory { 5 } else { 6 };
    let mut sse: i32 = 8;
    // Windows x64 と AArch64 はレジスタが足りないときの扱いを LLVM に任せる
    let win = is_windows(tcx) || is_aarch64(tcx);
    let args = inputs
        .iter()
        .map(|t| {
            let a = classify(tcx, lcx, t);
            if win {
                return a;
            }
            match &a {
                ArgAbi::Scalar(p) => match p {
                    Prim::F32 | Prim::F64 => sse -= 1,
                    Prim::I128 => {
                        if gpr >= 2 {
                            gpr -= 2;
                        }
                    }
                    _ => gpr -= 1,
                },
                ArgAbi::Regs(rs) => {
                    let ni = rs.iter().filter(|r| **r == Reg::Int).count() as i32;
                    let ns = rs.len() as i32 - ni;
                    if ni > gpr.max(0) || ns > sse.max(0) {
                        return ArgAbi::Memory;
                    }
                    gpr -= ni;
                    sse -= ns;
                }
                _ => {}
            }
            a
        })
        .collect();
    FnAbi { ret, args }
}

/// 関数項目・関数ポインタが C の呼出し規約か
pub fn item_is_c(tcx: &Tcx, d: DefId) -> bool {
    tcx.fn_sigs.get(&d).map(|s| s.abi_c).unwrap_or(false)
}
