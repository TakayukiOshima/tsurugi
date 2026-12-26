//! Cranelift バックエンドの DWARF デバッグ情報（§15.4.3）。
//!
//! LLVM バックエンドの debuginfo.rs と同じ情報（関数の DW_TAG_subprogram、行の表、利用者が書いた変数・引数と
//! その型）を、gimli で `.debug_info`・`.debug_abbrev`・`.debug_line`・`.debug_ranges` に書き、オブジェクトファイルに置く。
//!
//! - 行：MIR の文・終端の位置を、関数ごとの表の番号（1 から）として Cranelift の命令に付け（`SourceLoc`）、
//!   コンパイル後に機械語の範囲ごとの番号を読み戻して行の表にする。番号は関数の中の順番なので、
//!   関数の上の行がずれても IR は同じで、増分コンパイルのキャッシュをそのまま使える。
//! - 変数：Cranelift のスタックスロットに置く。コンパイル後の枠の配置（枠の底からの位置と、フレームポインタの位置）から、
//!   フレームポインタ（x86-64 は rbp、AArch64 は x29）からの位置 `DW_OP_fbreg` を求める。ポインタで受け取った引数は、ポインタを置いたスロットから
//!   `DW_OP_deref` で辿る。
//!
//! 再現可能ビルド（N-S-05）のため、ファイル名は SourceFile.loc_path、ディレクトリは "." とする。

use crate::ctx::Tcx;
use crate::incr::CodeDebug;
use crate::layout::{LayoutCx, Variants};
use crate::ty::*;
use cranelift_codegen::gimli::{self, constants::*, write::*, LittleEndian};
use cranelift_object::object::write::{Object, Relocation as ObjReloc, SectionId as ObjSectionId, StandardSegment, SymbolId};
use cranelift_object::object::{BinaryFormat, RelocationEncoding, RelocationFlags, RelocationKind, SectionKind};
use std::collections::HashMap;
use std::rc::Rc;

/// 関数ごとのデバッグ情報（コード生成で集める）
pub struct FnDebug {
    /// 書いた名前（クロージャなどは空で、記号名を使う）
    pub name: String,
    pub linkage: String,
    /// ソースファイル
    pub file: u32,
    pub line: u32,
    /// 位置の番号 n（1 から）の (行, 列) は locs[n - 1]
    pub locs: Vec<(u32, u32)>,
    pub loc_ix: HashMap<(u32, u32), u32>,
    pub vars: Vec<Var>,
}

/// 利用者が書いた変数・引数
pub struct Var {
    pub name: String,
    pub ty: Ty,
    /// スタックスロットの番号
    pub slot: u32,
    /// スロットにあるのは値へのポインタ
    pub deref: bool,
    /// 引数なら何番目か（1 から）
    pub arg: Option<u32>,
    pub line: u32,
}

/// 再配置を記録する書き手
#[derive(Clone)]
struct RelWriter {
    w: EndianVec<LittleEndian>,
    relocs: Vec<Relocation>,
}

impl RelocateWriter for RelWriter {
    type Writer = EndianVec<LittleEndian>;
    fn writer(&self) -> &Self::Writer {
        &self.w
    }
    fn writer_mut(&mut self) -> &mut Self::Writer {
        &mut self.w
    }
    fn relocate(&mut self, r: Relocation) {
        self.relocs.push(r);
    }
}

fn s(v: &str) -> AttributeValue {
    AttributeValue::String(v.as_bytes().to_vec())
}

struct Types<'t> {
    tcx: &'t Tcx,
    lcx: &'t LayoutCx,
    map: HashMap<Ty, UnitEntryId>,
    usize_ty: Option<UnitEntryId>,
}

impl<'t> Types<'t> {
    fn base(&mut self, u: &mut Unit, name: &str, bytes: u64, enc: DwAte) -> UnitEntryId {
        let root = u.root();
        let id = u.add(root, DW_TAG_base_type);
        let e = u.get_mut(id);
        e.set(DW_AT_name, s(name));
        e.set(DW_AT_byte_size, AttributeValue::Udata(bytes));
        e.set(DW_AT_encoding, AttributeValue::Encoding(enc));
        id
    }
    fn usize_ty(&mut self, u: &mut Unit) -> UnitEntryId {
        if let Some(id) = self.usize_ty {
            return id;
        }
        let t = Ty::usize();
        let id = self.ty(u, &t);
        self.usize_ty = Some(id);
        id
    }
    fn structure(&mut self, u: &mut Unit, name: &str, bytes: u64) -> UnitEntryId {
        let root = u.root();
        let id = u.add(root, DW_TAG_structure_type);
        let e = u.get_mut(id);
        e.set(DW_AT_name, s(name));
        e.set(DW_AT_byte_size, AttributeValue::Udata(bytes));
        id
    }
    fn member(&mut self, u: &mut Unit, parent: UnitEntryId, name: &str, ty: UnitEntryId, off: u64) -> UnitEntryId {
        let id = u.add(parent, DW_TAG_member);
        let e = u.get_mut(id);
        e.set(DW_AT_name, s(name));
        e.set(DW_AT_type, AttributeValue::UnitRef(ty));
        e.set(DW_AT_data_member_location, AttributeValue::Udata(off));
        id
    }
    fn pointer(&mut self, u: &mut Unit, name: &str, base: UnitEntryId) -> UnitEntryId {
        let root = u.root();
        let id = u.add(root, DW_TAG_pointer_type);
        let e = u.get_mut(id);
        e.set(DW_AT_name, s(name));
        e.set(DW_AT_byte_size, AttributeValue::Udata(8));
        e.set(DW_AT_type, AttributeValue::UnitRef(base));
        id
    }

    /// 型のデバッグ情報（単相化した型）。debuginfo.rs の `ty` と同じ形にする
    fn ty(&mut self, u: &mut Unit, t: &Ty) -> UnitEntryId {
        if let Some(&id) = self.map.get(t) {
            return id;
        }
        let (tcx, lcx) = (self.tcx, self.lcx);
        let name = tcx.ty_str(t);
        let l = lcx.of(tcx, t);
        let size = l.size;
        let id = match t.kind() {
            TyKind::Bool => self.base(u, &name, 1, DW_ATE_boolean),
            TyKind::Char => self.base(u, &name, 4, DW_ATE_UTF),
            TyKind::Int(i) => {
                let signed = matches!(i, IntTy::I8 | IntTy::I16 | IntTy::I32 | IntTy::I64 | IntTy::I128 | IntTy::Isize);
                self.base(u, &name, size, if signed { DW_ATE_signed } else { DW_ATE_unsigned })
            }
            TyKind::Float(_) => self.base(u, &name, size, DW_ATE_float),
            TyKind::Ref(_, _, p) | TyKind::Ptr(_, p) => {
                if l.size == 8 {
                    let root = u.root();
                    let id = u.add(root, DW_TAG_pointer_type);
                    self.map.insert(t.clone(), id);
                    let base = self.ty(u, p);
                    let e = u.get_mut(id);
                    e.set(DW_AT_name, s(&name));
                    e.set(DW_AT_byte_size, AttributeValue::Udata(8));
                    e.set(DW_AT_type, AttributeValue::UnitRef(base));
                    return id;
                }
                // 太いポインタ：(データへのポインタ, 長さ または vtable)
                let id = self.structure(u, &name, size);
                self.map.insert(t.clone(), id);
                let (elem, second) = match p.kind() {
                    TyKind::Str => (Ty::int(IntTy::U8), "length"),
                    TyKind::Slice(e) => (e.clone(), "length"),
                    _ => (Ty::int(IntTy::U8), "vtable"),
                };
                let eb = self.ty(u, &elem);
                let ep = self.pointer(u, &format!("*{}", tcx.ty_str(&elem)), eb);
                self.member(u, id, "data_ptr", ep, 0);
                let sb = self.usize_ty(u);
                self.member(u, id, second, sb, 8);
                return id;
            }
            TyKind::Array(e, _) => {
                let root = u.root();
                let id = u.add(root, DW_TAG_array_type);
                self.map.insert(t.clone(), id);
                let eb = self.ty(u, e);
                let n = if l.stride > 0 { l.size / l.stride } else { 0 };
                let ix = self.usize_ty(u);
                u.get_mut(id).set(DW_AT_type, AttributeValue::UnitRef(eb));
                let sr = u.add(id, DW_TAG_subrange_type);
                let e = u.get_mut(sr);
                e.set(DW_AT_type, AttributeValue::UnitRef(ix));
                e.set(DW_AT_count, AttributeValue::Udata(n));
                return id;
            }
            TyKind::Tuple(_) | TyKind::Closure(..) => {
                let id = self.structure(u, &name, size);
                self.map.insert(t.clone(), id);
                let fs = match t.kind() {
                    TyKind::Tuple(ts) => ts.to_vec(),
                    _ => t.closure_upvars().unwrap_or_default().to_vec(),
                };
                for (i, ft) in fs.iter().enumerate() {
                    let fb = self.ty(u, ft);
                    let off = l.fields.get(i).copied().unwrap_or(0);
                    self.member(u, id, &format!("__{}", i), fb, off);
                }
                return id;
            }
            TyKind::Adt(d, sb) => {
                let id = self.structure(u, &name, size);
                self.map.insert(t.clone(), id);
                let adt = tcx.adt(*d);
                let field_ty = |f: &crate::ctx::FieldDef| tcx.normalize_concrete(&erase_regions(&subst(&f.ty, sb)));
                if !adt.is_enum {
                    if let Some(v) = adt.variants.first() {
                        for (i, f) in v.fields.iter().enumerate() {
                            let ft = field_ty(f);
                            let fb = self.ty(u, &ft);
                            let off = lcx.field_offset(tcx, t, None, i as u32);
                            self.member(u, id, &crate::debuginfo::field_name(&f.name), fb, off);
                        }
                    }
                    return id;
                }
                // 列挙型：判別子で選ぶ DW_TAG_variant_part。バリアントの構造体のフィールドは列挙型の先頭からの位置に置く
                let mut vstructs = vec![];
                for (vi, v) in adt.variants.iter().enumerate() {
                    let vid = self.structure(u, &format!("{}.{}", name, v.name), size);
                    for (i, f) in v.fields.iter().enumerate() {
                        let ft = field_ty(f);
                        let fb = self.ty(u, &ft);
                        let off = match &l.variants {
                            Variants::Single => l.fields.get(i).copied().unwrap_or(0),
                            Variants::NullPtr { dataful, .. } if *dataful as usize != vi => 0,
                            _ => lcx.field_offset(tcx, t, Some(vi as u32), i as u32),
                        };
                        self.member(u, vid, &crate::debuginfo::field_name(&f.name), fb, off);
                    }
                    vstructs.push(vid);
                }
                let vp = u.add(id, DW_TAG_variant_part);
                let values: Vec<Option<u64>> = match &l.variants {
                    Variants::Tagged { tag, tag_offset, .. } => {
                        let tb = self.base(u, &format!("u{}", tag.size() * 8), tag.size(), DW_ATE_unsigned);
                        let m = u.add(vp, DW_TAG_member);
                        let e = u.get_mut(m);
                        e.set(DW_AT_type, AttributeValue::UnitRef(tb));
                        e.set(DW_AT_data_member_location, AttributeValue::Udata(*tag_offset));
                        e.set(DW_AT_artificial, AttributeValue::Flag(true));
                        u.get_mut(vp).set(DW_AT_discr, AttributeValue::UnitRef(m));
                        (0..adt.variants.len()).map(|v| Some(crate::debuginfo::tag_bits_value(adt.discr_value(v as u32), tag.size()))).collect()
                    }
                    Variants::NullPtr { dataful, null_variant, ptr_offset, ptr_size, .. } => {
                        let tb = match ptr_size {
                            1 => self.ty(u, &Ty::new(TyKind::Int(IntTy::U8))),
                            2 => self.ty(u, &Ty::new(TyKind::Int(IntTy::U16))),
                            4 => self.ty(u, &Ty::new(TyKind::Int(IntTy::U32))),
                            _ => self.usize_ty(u),
                        };
                        let m = u.add(vp, DW_TAG_member);
                        let e = u.get_mut(m);
                        e.set(DW_AT_type, AttributeValue::UnitRef(tb));
                        e.set(DW_AT_data_member_location, AttributeValue::Udata(*ptr_offset));
                        e.set(DW_AT_artificial, AttributeValue::Flag(true));
                        u.get_mut(vp).set(DW_AT_discr, AttributeValue::UnitRef(m));
                        (0..adt.variants.len())
                            .map(|v| if v as u32 == *null_variant { Some(0) } else if v as u32 == *dataful { None } else { Some(u64::MAX) })
                            .collect()
                    }
                    Variants::Single => vec![None; adt.variants.len()],
                };
                for (vi, v) in adt.variants.iter().enumerate() {
                    if values[vi] == Some(u64::MAX) {
                        continue;
                    }
                    let var = u.add(vp, DW_TAG_variant);
                    if let Some(x) = values[vi] {
                        u.get_mut(var).set(DW_AT_discr_value, AttributeValue::Udata(x));
                    }
                    self.member(u, var, &v.name, vstructs[vi], 0);
                }
                return id;
            }
            // 関数・関数ポインタ・dyn・サイズのない型など：大きさだけを持つ不透明な構造体
            _ => self.structure(u, &name, size),
        };
        self.map.insert(t.clone(), id);
        id
    }
}

/// デバッグ情報の節をオブジェクトファイルに加える。`funcs` は (関数の記号, 機械語の長さ, 関数の情報, 機械語の情報)
pub fn emit(tcx: &Tcx, lcx: &LayoutCx, obj: &mut Object, funcs: &[(SymbolId, u32, Rc<FnDebug>, CodeDebug)]) -> std::result::Result<(), String> {
    let enc = gimli::Encoding { format: gimli::Format::Dwarf32, version: 4, address_size: 8 };
    let first = &tcx.sm.file(funcs[0].2.file).loc_path;
    let mut dwarf = DwarfUnit::new(enc);
    dwarf.unit.line_program = LineProgram::new(enc, gimli::LineEncoding::default(), LineString::String(b".".to_vec()), None, LineString::String(first.as_bytes().to_vec()), None);
    let dir = dwarf.unit.line_program.default_directory();
    let root = dwarf.unit.root();
    {
        let e = dwarf.unit.get_mut(root);
        e.set(DW_AT_producer, s("tsurugi"));
        e.set(DW_AT_language, AttributeValue::Language(DW_LANG_Rust));
        e.set(DW_AT_name, s(first));
        e.set(DW_AT_comp_dir, s("."));
        e.set(DW_AT_low_pc, AttributeValue::Address(Address::Constant(0)));
    }
    let mut files: HashMap<u32, FileId> = HashMap::new();
    let mut types = Types { tcx, lcx, map: HashMap::new(), usize_ty: None };
    let mut ranges = vec![];
    for (fi, (_, size, d, c)) in funcs.iter().enumerate() {
        let sym = Address::Symbol { symbol: fi, addend: 0 };
        ranges.push(Range::StartLength { begin: sym, length: *size as u64 });
        let lp = &mut dwarf.unit.line_program;
        let file = *files.entry(d.file).or_insert_with(|| lp.add_file(LineString::String(tcx.sm.file(d.file).loc_path.as_bytes().to_vec()), dir, None));
        // 行の表：関数の入口は関数を書いた行、その後は機械語の範囲ごとの位置
        lp.begin_sequence(Some(sym));
        let mut last = (u32::MAX, u32::MAX);
        let mut row = |lp: &mut LineProgram, off: u32, line: u32, col: u32| {
            if (line, col) == last {
                return;
            }
            last = (line, col);
            let r = lp.row();
            r.address_offset = off as u64;
            r.file = file;
            r.line = line as u64;
            r.column = col as u64;
            r.is_statement = true;
            lp.generate_row();
        };
        row(lp, 0, d.line, 1);
        for (start, _, n) in &c.srclocs {
            if let Some(&(l, col)) = d.locs.get((*n as usize).wrapping_sub(1)) {
                row(lp, *start, l, col);
            }
        }
        lp.end_sequence(*size as u64);
        // DW_TAG_subprogram
        let sp = dwarf.unit.add(root, DW_TAG_subprogram);
        {
            let e = dwarf.unit.get_mut(sp);
            e.set(DW_AT_name, s(if d.name.is_empty() { &d.linkage } else { &d.name }));
            e.set(DW_AT_linkage_name, s(&d.linkage));
            e.set(DW_AT_decl_file, AttributeValue::FileIndex(Some(file)));
            e.set(DW_AT_decl_line, AttributeValue::Udata(d.line as u64));
            e.set(DW_AT_low_pc, AttributeValue::Address(sym));
            e.set(DW_AT_high_pc, AttributeValue::Udata(*size as u64));
            e.set(DW_AT_external, AttributeValue::Flag(true));
            let mut fb = Expression::new();
            // フレームポインタ：x86-64 は rbp、AArch64 は x29
            fb.op_breg(if crate::cabi::is_aarch64(tcx) { gimli::AArch64::X29 } else { gimli::X86_64::RBP }, 0);
            e.set(DW_AT_frame_base, AttributeValue::Exprloc(fb));
        }
        for v in &d.vars {
            let Some(&off) = c.slots.get(v.slot as usize) else { continue };
            let ty = types.ty(&mut dwarf.unit, &v.ty);
            let tag = if v.arg.is_some() { DW_TAG_formal_parameter } else { DW_TAG_variable };
            let id = dwarf.unit.add(sp, tag);
            let e = dwarf.unit.get_mut(id);
            e.set(DW_AT_name, s(&v.name));
            e.set(DW_AT_decl_file, AttributeValue::FileIndex(Some(file)));
            e.set(DW_AT_decl_line, AttributeValue::Udata(v.line as u64));
            e.set(DW_AT_type, AttributeValue::UnitRef(ty));
            let mut loc = Expression::new();
            loc.op_fbreg(off as i64 - c.fp_off as i64);
            if v.deref {
                loc.op(DW_OP_deref);
            }
            e.set(DW_AT_location, AttributeValue::Exprloc(loc));
        }
    }
    let rl = dwarf.unit.ranges.add(RangeList(ranges));
    dwarf.unit.get_mut(root).set(DW_AT_ranges, AttributeValue::RangeListRef(rl));

    let mut sections = Sections::new(RelWriter { w: EndianVec::new(LittleEndian), relocs: vec![] });
    dwarf.write(&mut sections).map_err(|e| format!("debug info: {}", e))?;
    let macho = obj.format() == BinaryFormat::MachO;
    let mut out: Vec<(gimli::SectionId, Vec<u8>, Vec<Relocation>)> = vec![];
    sections
        .for_each(|id, w| -> std::result::Result<(), ()> {
            if !w.w.slice().is_empty() {
                out.push((id, w.w.slice().to_vec(), w.relocs.clone()));
            }
            Ok(())
        })
        .ok();
    let mut ids: HashMap<gimli::SectionId, ObjSectionId> = HashMap::new();
    for (id, data, _) in &out {
        let name = if macho { format!("__{}", &id.name()[1..]) } else { id.name().to_string() };
        let seg = obj.segment_name(StandardSegment::Debug).to_vec();
        let sid = obj.add_section(seg, name.into_bytes(), SectionKind::Debug);
        obj.set_section_data(sid, data.clone(), 1);
        ids.insert(*id, sid);
    }
    for (id, _, relocs) in &out {
        let sid = ids[id];
        for r in relocs {
            let symbol = match r.target {
                RelocationTarget::Symbol(i) => funcs[i].0,
                RelocationTarget::Section(t) => {
                    let Some(&ts) = ids.get(&t) else { continue };
                    if macho {
                        // Mach-O の DWARF は節の中の位置をそのまま書く（リンカは __DWARF を結合しない）
                        let data = obj.section_mut(sid).data_mut();
                        let b = (r.addend as u64).to_le_bytes();
                        data[r.offset..r.offset + r.size as usize].copy_from_slice(&b[..r.size as usize]);
                        continue;
                    }
                    obj.section_symbol(ts)
                }
            };
            let flags = RelocationFlags::Generic { kind: RelocationKind::Absolute, encoding: RelocationEncoding::Generic, size: r.size * 8 };
            obj.add_relocation(sid, ObjReloc { offset: r.offset as u64, symbol, addend: r.addend, flags }).map_err(|e| format!("debug info: {}", e))?;
        }
    }
    Ok(())
}
