//! デバッグ情報（T-07）：LLVM のデバッグ用メタデータを組み立てる（Linux は DWARF、Windows は CodeView。§15.4.3）。
//!
//! LLVM バックエンドで（デバッグビルドと、`[profile.release] debug = true` のリリースビルド。§15.4.3）、
//! 関数ごとの DISubprogram、命令ごとの行・列（DILocation）、利用者が書いた変数・引数の DILocalVariable と
//! その型（整数・浮動小数点・bool・char、ポインタ・参照、`&str`・スライス・`&dyn` の太いポインタ、
//! 構造体・タプル・配列・クロージャの環境、列挙型（バリアントごとの構造体を重ねた共用体と判別子））を出力する。
//! gdb・lldb で行に止め、`info locals`・`print` で変数を見られる。
//! Cranelift バックエンドは同じ情報を dwarf_clif.rs で DWARF に直接書く。
//!
//! 再現可能ビルド（N-S-05）のため、ファイル名は生成物に埋め込む名前（SourceFile.loc_path）、ディレクトリは "." とする。

use crate::ctx::Tcx;
use crate::layout::{LayoutCx, Variants};
use crate::ty::*;
use std::collections::HashMap;
use std::fmt::Write;

/// メタデータの番号の始まり（!0 は分岐の重みに使う）
const BASE: u32 = 1;

#[derive(Default)]
pub struct DebugInfo {
    nodes: Vec<String>,
    files: HashMap<u32, u32>,
    types: HashMap<Ty, u32>,
    cu: Option<u32>,
    sub_ty: Option<u32>,
    /// リリースビルド（最適化あり）
    pub optimized: bool,
    /// Windows 向け：DWARF の代わりに CodeView を出す（§15.4.3）。CodeView は DW_TAG_variant_part を表せないので、
    /// 列挙型はバリアントを重ねた共用体と、判別子の列挙型のメンバー `variant` で表す
    pub codeview: bool,
}

fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\22"),
            '\\' => o.push_str("\\5C"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\{:02X}", c as u32);
            }
            c => o.push(c),
        }
    }
    o
}

/// タプル・タプル型のバリアントのフィールド（名前が数字）は `__0` のように書く（gdb・lldb がタプルとして表示する）
pub(crate) fn field_name(n: &str) -> String {
    if n.chars().all(|c| c.is_ascii_digit()) {
        format!("__{}", n)
    } else {
        n.to_string()
    }
}

impl DebugInfo {
    fn add(&mut self, s: String) -> u32 {
        self.nodes.push(s);
        BASE + self.nodes.len() as u32 - 1
    }
    fn reserve(&mut self) -> u32 {
        self.add(String::new())
    }
    fn set(&mut self, id: u32, s: String) {
        self.nodes[(id - BASE) as usize] = s;
    }

    pub fn file(&mut self, tcx: &Tcx, f: u32) -> u32 {
        if let Some(&id) = self.files.get(&f) {
            return id;
        }
        let name = esc(&tcx.sm.file(f).loc_path);
        let id = self.add(format!("!DIFile(filename: \"{}\", directory: \".\")", name));
        self.files.insert(f, id);
        id
    }

    fn cu(&mut self, file: u32) -> u32 {
        if let Some(c) = self.cu {
            return c;
        }
        let c = self.add(format!(
            "distinct !DICompileUnit(language: DW_LANG_Rust, file: !{}, producer: \"tsurugi\", isOptimized: {}, runtimeVersion: 0, emissionKind: FullDebug)",
            file, self.optimized
        ));
        self.cu = Some(c);
        c
    }

    /// 関数の DISubprogram
    pub fn subprogram(&mut self, name: &str, file: u32, line: u32) -> u32 {
        let cu = self.cu(file);
        let st = match self.sub_ty {
            Some(s) => s,
            None => {
                let e = self.add("!{}".into());
                let s = self.add(format!("!DISubroutineType(types: !{})", e));
                self.sub_ty = Some(s);
                s
            }
        };
        self.add(format!(
            "distinct !DISubprogram(name: \"{}\", scope: !{f}, file: !{f}, line: {l}, type: !{st}, scopeLine: {l}, spFlags: DISPFlagDefinition, unit: !{cu})",
            esc(name),
            f = file,
            l = line,
            st = st,
            cu = cu
        ))
    }

    pub fn location(&mut self, line: u32, col: u32, scope: u32) -> u32 {
        self.add(format!("!DILocation(line: {}, column: {}, scope: !{})", line, col, scope))
    }

    /// 局所変数・引数（arg は 1 から）
    pub fn variable(&mut self, name: &str, arg: Option<u32>, scope: u32, file: u32, line: u32, ty: u32) -> u32 {
        let a = arg.map(|n| format!(", arg: {}", n)).unwrap_or_default();
        self.add(format!("!DILocalVariable(name: \"{}\"{}, scope: !{}, file: !{}, line: {}, type: !{})", esc(name), a, scope, file, line, ty))
    }

    fn basic(&mut self, name: &str, bits: u64, enc: &str) -> u32 {
        self.add(format!("!DIBasicType(name: \"{}\", size: {}, encoding: {})", esc(name), bits, enc))
    }

    fn member(&mut self, name: &str, ty: u32, bits: u64, off_bits: u64) -> u32 {
        self.add(format!("!DIDerivedType(tag: DW_TAG_member, name: \"{}\", baseType: !{}, size: {}, offset: {})", esc(name), ty, bits, off_bits))
    }

    fn composite(&mut self, id: u32, tag: &str, name: &str, bits: u64, align_bits: u64, members: &[u32]) {
        let el = members.iter().map(|m| format!("!{}", m)).collect::<Vec<_>>().join(", ");
        let e = self.add(format!("!{{{}}}", el));
        self.set(id, format!("!DICompositeType(tag: {}, name: \"{}\", size: {}, align: {}, elements: !{})", tag, esc(name), bits, align_bits.max(8), e));
    }

    /// CodeView 向けの列挙型：バリアントごとの構造体（どれも列挙型と同じ大きさで、フィールドは本来の位置）を
    /// 重ねた共用体 `name`。判別子があれば、バリアントの名前を値に持つ列挙型 `name::Variant` のメンバー `variant`
    /// を判別子の位置に置く（Visual Studio・WinDbg は `variant = Rect` のように今のバリアントを表示する）。
    /// ヌルポインタ最適化の判別子はポインタそのものなので、ヌルのバリアントだけに名前を付ける
    fn codeview_enum(&mut self, id: u32, name: &str, bits: u64, align_bits: u64, vnames: &[String], vstructs: &[u32], vars: &Variants, adt: &crate::ctx::AdtDef) {
        let mut ms = vec![];
        for (vn, vs) in vnames.iter().zip(vstructs) {
            ms.push(self.member(vn, *vs, bits, 0));
        }
        let disc: Option<(u64, u64, Vec<(usize, u64)>)> = match vars {
            Variants::Tagged { tag, tag_offset, .. } => Some((tag.size() * 8, *tag_offset * 8, (0..vnames.len()).map(|v| (v, tag_bits_value(adt.discr_value(v as u32), tag.size()))).collect())),
            Variants::NullPtr { null_variant, ptr_offset, ptr_size, .. } => Some((*ptr_size * 8, *ptr_offset * 8, vec![(*null_variant as usize, 0)])),
            Variants::Single => None,
        };
        if let Some((dbits, doff, vals)) = disc {
            let tb = self.basic(&format!("u{}", dbits), dbits, "DW_ATE_unsigned");
            let es: Vec<String> = vals.iter().map(|(v, x)| format!("!{}", self.add(format!("!DIEnumerator(name: \"{}\", value: {}, isUnsigned: true)", esc(&vnames[*v]), x)))).collect();
            let el = self.add(format!("!{{{}}}", es.join(", ")));
            let et = self.add(format!(
                "!DICompositeType(tag: DW_TAG_enumeration_type, name: \"{}::Variant\", baseType: !{}, size: {}, align: {}, elements: !{})",
                esc(name),
                tb,
                dbits,
                dbits,
                el
            ));
            ms.push(self.member("variant", et, dbits, doff));
        }
        self.composite(id, "DW_TAG_union_type", name, bits, align_bits, &ms);
    }

    fn pointer(&mut self, name: &str, base: u32) -> u32 {
        self.add(format!("!DIDerivedType(tag: DW_TAG_pointer_type, name: \"{}\", baseType: !{}, size: 64)", esc(name), base))
    }

    /// 型のデバッグ情報（単相化した型）
    pub fn ty(&mut self, tcx: &Tcx, lcx: &LayoutCx, t: &Ty) -> u32 {
        if let Some(&id) = self.types.get(t) {
            return id;
        }
        let name = tcx.ty_str(t);
        let l = lcx.of(tcx, t);
        let bits = l.size * 8;
        let id = match t.kind() {
            TyKind::Bool => self.basic(&name, 8, "DW_ATE_boolean"),
            TyKind::Char => self.basic(&name, 32, "DW_ATE_UTF"),
            TyKind::Int(i) => {
                let signed = matches!(i, IntTy::I8 | IntTy::I16 | IntTy::I32 | IntTy::I64 | IntTy::I128 | IntTy::Isize);
                let enc = if signed { "DW_ATE_signed" } else { "DW_ATE_unsigned" };
                self.basic(&name, bits, enc)
            }
            TyKind::Float(_) => self.basic(&name, bits, "DW_ATE_float"),
            TyKind::Ref(_, _, p) | TyKind::Ptr(_, p) => {
                if l.size == 8 {
                    let id = self.reserve();
                    self.types.insert(t.clone(), id);
                    let base = self.ty(tcx, lcx, p);
                    let s = format!("!DIDerivedType(tag: DW_TAG_pointer_type, name: \"{}\", baseType: !{}, size: 64)", esc(&name), base);
                    self.set(id, s);
                    return id;
                }
                // 太いポインタ：(データへのポインタ, 長さ または vtable)
                let id = self.reserve();
                self.types.insert(t.clone(), id);
                let (elem, second, second_ty) = match p.kind() {
                    TyKind::Str => (Ty::int(IntTy::U8), "length", Ty::usize()),
                    TyKind::Slice(e) => (e.clone(), "length", Ty::usize()),
                    _ => (Ty::int(IntTy::U8), "vtable", Ty::usize()),
                };
                let eb = self.ty(tcx, lcx, &elem);
                let ep = self.pointer(&format!("*{}", tcx.ty_str(&elem)), eb);
                let m0 = self.member("data_ptr", ep, 64, 0);
                let sb = self.ty(tcx, lcx, &second_ty);
                let m1 = self.member(second, sb, 64, 64);
                self.composite(id, "DW_TAG_structure_type", &name, bits, l.align * 8, &[m0, m1]);
                return id;
            }
            TyKind::Array(e, _) => {
                let id = self.reserve();
                self.types.insert(t.clone(), id);
                let eb = self.ty(tcx, lcx, e);
                let n = if l.stride > 0 { l.size / l.stride } else { 0 };
                let sr = self.add(format!("!DISubrange(count: {})", n));
                let els = self.add(format!("!{{!{}}}", sr));
                self.set(id, format!("!DICompositeType(tag: DW_TAG_array_type, baseType: !{}, size: {}, align: {}, elements: !{})", eb, bits, (l.align * 8).max(8), els));
                return id;
            }
            TyKind::Tuple(ts) => {
                let id = self.reserve();
                self.types.insert(t.clone(), id);
                let mut ms = vec![];
                for (i, ft) in ts.iter().enumerate() {
                    let fb = self.ty(tcx, lcx, ft);
                    let fl = lcx.of(tcx, ft);
                    let off = l.fields.get(i).copied().unwrap_or(0);
                    ms.push(self.member(&format!("__{}", i), fb, fl.size * 8, off * 8));
                }
                self.composite(id, "DW_TAG_structure_type", &name, bits, l.align * 8, &ms);
                return id;
            }
            TyKind::Closure(..) => {
                let id = self.reserve();
                self.types.insert(t.clone(), id);
                let mut ms = vec![];
                for (i, ft) in t.closure_upvars().unwrap_or_default().iter().enumerate() {
                    let fb = self.ty(tcx, lcx, ft);
                    let fl = lcx.of(tcx, ft);
                    let off = l.fields.get(i).copied().unwrap_or(0);
                    ms.push(self.member(&format!("__{}", i), fb, fl.size * 8, off * 8));
                }
                self.composite(id, "DW_TAG_structure_type", &name, bits, l.align * 8, &ms);
                return id;
            }
            TyKind::Adt(d, s) => {
                let id = self.reserve();
                self.types.insert(t.clone(), id);
                let adt = tcx.adt(*d);
                let field_ty = |f: &crate::ctx::FieldDef| tcx.normalize_concrete(&erase_regions(&subst(&f.ty, s)));
                if !adt.is_enum {
                    let mut ms = vec![];
                    if let Some(v) = adt.variants.first() {
                        for (i, f) in v.fields.iter().enumerate() {
                            let ft = field_ty(f);
                            let fb = self.ty(tcx, lcx, &ft);
                            let fl = lcx.of(tcx, &ft);
                            let off = lcx.field_offset(tcx, t, None, i as u32);
                            ms.push(self.member(&field_name(&f.name), fb, fl.size * 8, off * 8));
                        }
                    }
                    self.composite(id, "DW_TAG_structure_type", &name, bits, l.align * 8, &ms);
                    return id;
                }
                // 列挙型：判別子で選ぶ DW_TAG_variant_part（Rust と同じ形。gdb・lldb は今のバリアントだけを表示する）。
                // バリアントの構造体のフィールドは列挙型の先頭からの位置に置く
                let mut vstructs = vec![];
                for (vi, v) in adt.variants.iter().enumerate() {
                    let vid = self.reserve();
                    let mut fs = vec![];
                    for (i, f) in v.fields.iter().enumerate() {
                        let ft = field_ty(f);
                        let fb = self.ty(tcx, lcx, &ft);
                        let fl = lcx.of(tcx, &ft);
                        let off = match &l.variants {
                            Variants::Single => l.fields.get(i).copied().unwrap_or(0),
                            Variants::NullPtr { dataful, .. } if *dataful as usize != vi => 0,
                            _ => lcx.field_offset(tcx, t, Some(vi as u32), i as u32),
                        };
                        fs.push(self.member(&field_name(&f.name), fb, fl.size * 8, off * 8));
                    }
                    self.composite(vid, "DW_TAG_structure_type", &format!("{}.{}", name, v.name), bits, l.align * 8, &fs);
                    vstructs.push(vid);
                }
                // 判別子のメンバーと、バリアントごとの値（None なら既定のバリアント）
                let (disc, values): (Option<u32>, Vec<Option<u128>>) = match &l.variants {
                    Variants::Tagged { tag, tag_offset, .. } => {
                        let tb = self.basic(&format!("u{}", tag.size() * 8), tag.size() * 8, "DW_ATE_unsigned");
                        let m = self.add(format!(
                            "!DIDerivedType(tag: DW_TAG_member, scope: !{}, baseType: !{}, size: {}, offset: {}, flags: DIFlagArtificial)",
                            id,
                            tb,
                            tag.size() * 8,
                            tag_offset * 8
                        ));
                        (Some(m), (0..adt.variants.len()).map(|v| Some(tag_bits_value(adt.discr_value(v as u32), tag.size()) as u128)).collect())
                    }
                    Variants::NullPtr { dataful, null_variant, ptr_offset, ptr_size, .. } => {
                        let bits = ptr_size * 8;
                        let tb = self.basic(&format!("u{}", bits), bits, "DW_ATE_unsigned");
                        let m = self.add(format!("!DIDerivedType(tag: DW_TAG_member, scope: !{}, baseType: !{}, size: {}, offset: {}, flags: DIFlagArtificial)", id, tb, bits, ptr_offset * 8));
                        let vals = (0..adt.variants.len())
                            .map(|v| if v as u32 == *null_variant { Some(0) } else if v as u32 == *dataful { None } else { Some(u128::MAX) })
                            .collect();
                        (Some(m), vals)
                    }
                    Variants::Single => (None, vec![None; adt.variants.len()]),
                };
                if self.codeview {
                    self.codeview_enum(id, &name, bits, l.align * 8, &adt.variants.iter().map(|v| v.name.clone()).collect::<Vec<_>>(), &vstructs, &l.variants, &adt);
                    return id;
                }
                let vp = self.reserve();
                let mut vms = vec![];
                for (vi, v) in adt.variants.iter().enumerate() {
                    if values[vi] == Some(u128::MAX) {
                        continue;
                    }
                    let extra = values[vi].map(|x| format!(", extraData: i128 {}", x)).unwrap_or_default();
                    vms.push(self.add(format!(
                        "!DIDerivedType(tag: DW_TAG_member, name: \"{}\", scope: !{}, baseType: !{}, size: {}, align: {}{})",
                        esc(&v.name),
                        vp,
                        vstructs[vi],
                        bits,
                        (l.align * 8).max(8),
                        extra
                    )));
                }
                let el = vms.iter().map(|m| format!("!{}", m)).collect::<Vec<_>>().join(", ");
                let e = self.add(format!("!{{{}}}", el));
                let d = disc.map(|m| format!(", discriminator: !{}", m)).unwrap_or_default();
                self.set(vp, format!("!DICompositeType(tag: DW_TAG_variant_part, scope: !{}{}, elements: !{})", id, d, e));
                let e2 = self.add(format!("!{{!{}}}", vp));
                self.set(id, format!("!DICompositeType(tag: DW_TAG_structure_type, name: \"{}\", size: {}, align: {}, elements: !{})", esc(&name), bits, (l.align * 8).max(8), e2));
                return id;
            }
            _ => {
                // 関数・関数ポインタ・dyn・サイズのない型など：大きさだけを持つ不透明な構造体
                let id = self.reserve();
                self.composite(id, "DW_TAG_structure_type", &name, bits, l.align * 8, &[]);
                id
            }
        };
        self.types.insert(t.clone(), id);
        id
    }

    /// モジュールの末尾に置くメタデータ
    /// extra は追加するモジュールのフラグ（RISC-V の target-abi など）。デバッグ情報がなければ空を返す
    pub fn finish(&self, extra: &[String]) -> String {
        let mut s = String::new();
        if self.cu.is_none() {
            return s;
        }
        let mut nodes = self.nodes.clone();
        let base = BASE + nodes.len() as u32;
        nodes.push(if self.codeview { "!{i32 2, !\"CodeView\", i32 1}".into() } else { "!{i32 7, !\"Dwarf Version\", i32 4}".into() });
        nodes.push("!{i32 2, !\"Debug Info Version\", i32 3}".into());
        nodes.extend(extra.iter().cloned());
        let _ = writeln!(s, "\n!llvm.dbg.cu = !{{!{}}}", self.cu.unwrap());
        let flags: Vec<String> = (0..2 + extra.len() as u32).map(|i| format!("!{}", base + i)).collect();
        let _ = writeln!(s, "!llvm.module.flags = !{{{}}}", flags.join(", "));
        for (i, n) in nodes.iter().enumerate() {
            let _ = writeln!(s, "!{} = {}", BASE + i as u32, n);
        }
        s
    }
}

/// 判別値をタグの大きさ（バイト）の符号なしの値にする（負の値は2の補数）
pub fn tag_bits_value(v: i64, size: u64) -> u64 {
    if size >= 8 {
        v as u64
    } else {
        (v as u64) & ((1u64 << (size * 8)) - 1)
    }
}
