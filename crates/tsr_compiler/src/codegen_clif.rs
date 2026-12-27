//! 高速バックエンド（Cranelift、詳細設計書 10.4）。デバッグビルドの既定。
//! MIR のブロックをそのまま Cranelift のブロックに対応させ、最適化は行わない。
//! データレイアウトと呼出規約は LLVM バックエンドと共有する（差分テストの前提）。

use crate::cabi::{ArgAbi, FnAbi, Reg};
use crate::ctx::*;
use crate::interp::ConstAlloc;
use crate::layout::{Layout, LayoutCx, Prim, Variants};
use crate::mir::*;
use crate::mir_build::mask;
use crate::mono::{mono_ty, InstKind, Instance};
use crate::ty::*;
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::immediates::{Ieee32, Ieee64};
use cranelift_codegen::ir::{self, types, AbiParam, Block, InstBuilder, MemFlagsData, Signature, StackSlotData, StackSlotKind, TrapCode, Type, Value};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Switch};
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use tsr_syntax::ast::BinOp;

/// C の呼出し規約の 8 バイト分のレジスタの型
fn creg(r: Reg) -> Type {
    match r {
        Reg::Int => types::I64,
        Reg::Sse => types::F64,
    }
}

fn clif_ty(p: Prim) -> Type {
    match p {
        Prim::I8 => types::I8,
        Prim::I16 => types::I16,
        Prim::I32 => types::I32,
        Prim::I64 | Prim::Ptr => types::I64,
        Prim::I128 => types::I128,
        Prim::F32 => types::F32,
        Prim::F64 => types::F64,
    }
}

#[derive(Clone, Copy)]
enum V {
    Scalar(Prim, Value),
    Mem(Value),
    Zst,
}

#[derive(Clone)]
struct Pending {
    fid: FuncId,
    func: ir::Function,
    what: String,
    /// デバッグ情報を出す関数（情報は ClifGen.fn_dbg）
    dbg: bool,
}

#[derive(Clone)]
struct PRef {
    ptr: Value,
    meta: Option<Value>,
    ty: Ty,
    variant: Option<u32>,
}

pub struct ClifGen<'a> {
    tcx: &'a Tcx,
    lcx: LayoutCx,
    module: ObjectModule,
    funcs: HashMap<String, FuncId>,
    datas: HashMap<Vec<u8>, DataId>,
    const_datas: HashMap<*const ConstAlloc, DataId>,
    static_datas: HashMap<DefId, DataId>,
    vtables: HashMap<(Ty, Ty), DataId>,
    data_names: HashSet<String>,
    isa: cranelift_codegen::isa::OwnedTargetIsa,
    pending: Vec<Pending>,
    defined: HashSet<String>,
    glue_needed: Vec<Ty>,
    glue_done: HashSet<Ty>,
    pub errors: Vec<String>,
    fctx: FunctionBuilderContext,
    /// DWARF を出すか（§15.4.3）
    debuginfo: bool,
    /// デバッグ情報を持つ関数と、その機械語の情報（モジュールに置いた順）
    dbg_funcs: Vec<(FuncId, u32, Rc<crate::dwarf_clif::FnDebug>, crate::incr::CodeDebug)>,
    fn_dbg: HashMap<FuncId, Rc<crate::dwarf_clif::FnDebug>>,
    /// Cranelift で表せない C の呼出し規約の受け渡し（このときは LLVM でビルドし直す）
    unsupported: std::cell::RefCell<Option<String>>,
}

/// 高速バックエンドで表せない受け渡しのエラーの印（ドライバは LLVM でビルドし直す）
pub const UNSUPPORTED: &str = "not supported by the fast backend";

/// C の呼出し規約の引数 1 個の Cranelift での受け渡し
#[derive(Clone, Debug, Default)]
struct CArg {
    /// 前に置くダミーの引数（AArch64：構造体を丸ごとスタックに置くために残りのレジスタを使い切る）
    pads: Vec<Type>,
    /// 構造体をレジスタの値に分けて渡すときの (型, 構造体の中の位置)
    parts: Option<Vec<(Type, i32)>>,
}

/// 構造体を分けて渡す値の並び（x86-64 の 8 バイトごとのレジスタ、AArch64 の同じ型の要素の配列）
fn abi_parts(a: &ArgAbi) -> Option<Vec<(Type, i32)>> {
    match a {
        ArgAbi::Regs(rs) => Some(rs.iter().enumerate().map(|(k, r)| (creg(*r), 8 * k as i32)).collect()),
        ArgAbi::Block(p, n) => Some((0..*n).map(|k| (clif_ty(*p), (p.size() * k as u64) as i32)).collect()),
        _ => None,
    }
}

impl<'a> ClifGen<'a> {
    pub fn new(tcx: &'a Tcx) -> Result<Self, String> {
        let mut flags = settings::builder();
        flags.set("opt_level", "none").map_err(|e| e.to_string())?;
        flags.set("is_pic", "true").map_err(|e| e.to_string())?;
        flags.set("enable_llvm_abi_extensions", "true").map_err(|e| e.to_string())?;
        let debuginfo = tcx.opts.debuginfo();
        if debuginfo {
            // デバッガが変数をフレームポインタからの位置で探すので、どの関数でもフレームポインタを使う
            flags.set("preserve_frame_pointers", "true").map_err(|e| e.to_string())?;
        }
        // 出力の対象（§15.3）：AArch64 の Linux 向けは AArch64 の ISA、それ以外は tsr 自身の ISA
        let builder = if tcx.opts.target_triple.starts_with("aarch64") {
            cranelift_codegen::isa::lookup_by_name("aarch64-unknown-linux-gnu").map_err(|e| e.to_string())?
        } else {
            cranelift_native::builder().map_err(|e| e.to_string())?
        };
        let isa = builder.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())?;
        let ob = ObjectBuilder::new(isa.clone(), "tsurugi", cranelift_module::default_libcall_names()).map_err(|e| e.to_string())?;
        Ok(ClifGen {
            tcx,
            lcx: LayoutCx::default(),
            module: ObjectModule::new(ob),
            funcs: HashMap::new(),
            datas: HashMap::new(),
            const_datas: HashMap::new(),
            static_datas: HashMap::new(),
            vtables: HashMap::new(),
            data_names: HashSet::new(),
            isa,
            pending: vec![],
            defined: HashSet::new(),
            glue_needed: vec![],
            glue_done: HashSet::new(),
            errors: vec![],
            fctx: FunctionBuilderContext::new(),
            debuginfo,
            dbg_funcs: vec![],
            fn_dbg: HashMap::new(),
            unsupported: std::cell::RefCell::new(None),
        })
    }

    /// データの名前を内容から決める（増分コンパイル：関係のない変更で名前がずれて、関数の IR が変わらないように）
    fn stable_name(&mut self, prefix: &str, content: &[u8]) -> String {
        let h = crate::incr::hash_hex(content);
        let mut name = format!("{}.{}", prefix, &h[..16]);
        let mut n = 1;
        while !self.data_names.insert(name.clone()) {
            name = format!("{}.{}.{}", prefix, &h[..16], n);
            n += 1;
        }
        name
    }

    /// 生成した関数をコンパイル待ちに置く（実際のコンパイルは compile_pending で、キャッシュと並列化を使う）
    fn define(&mut self, fid: FuncId, func: ir::Function, what: String) {
        self.pending.push(Pending { fid, func, what, dbg: false });
    }

    fn layout(&self, t: &Ty) -> Rc<Layout> {
        self.lcx.of(self.tcx, t)
    }

    fn sym(&self, inst: &Instance) -> String {
        if let InstKind::Item(d) = &inst.kind {
            let def = self.tcx.def(*d);
            if let Some(s) = self.tcx.fn_sigs.get(d) {
                if s.abi_c && (!s.has_body || def.has_attr("export")) {
                    return def.name.clone();
                }
            }
        }
        self.tcx.instance_name(inst)
    }

    fn is_extern_c(&self, inst: &Instance) -> bool {
        if let InstKind::Item(d) = &inst.kind {
            if let Some(s) = self.tcx.fn_sigs.get(d) {
                return s.abi_c && !s.has_body;
            }
        }
        false
    }

    /// 引数・戻り値の型から関数のシグネチャを作る（LLVM バックエンドと同じ規約）
    fn make_sig(&self, inputs: &[Ty], output: &Ty, c_abi: bool) -> (Signature, bool) {
        if c_abi {
            return self.make_c_sig(inputs, output);
        }
        let mut sig = self.module.make_signature();
        let ol = self.layout(output);
        let sret = !output.is_never() && !ol.is_zst() && ol.scalar.is_none();
        if sret {
            sig.params.push(AbiParam::new(types::I64));
        }
        for t in inputs {
            let l = self.layout(t);
            if l.is_zst() || t.is_never() {
                continue;
            }
            match l.scalar {
                Some(p) => {
                    let mut a = AbiParam::new(clif_ty(p));
                    if c_abi && matches!(p, Prim::I8 | Prim::I16) {
                        let signed = matches!(t.kind(), TyKind::Int(i) if i.signed());
                        a = if signed { a.sext() } else { a.uext() };
                    }
                    sig.params.push(a)
                }
                None => sig.params.push(AbiParam::new(types::I64)),
            }
        }
        if !sret && !output.is_never() && !ol.is_zst() {
            let p = ol.scalar.unwrap();
            let mut a = AbiParam::new(clif_ty(p));
            if c_abi && matches!(p, Prim::I8 | Prim::I16) {
                a = a.uext();
            }
            sig.returns.push(a);
        }
        (sig, sret)
    }

    /// C の呼出し規約の引数ごとの受け渡し。AArch64（AAPCS64）では、レジスタに入りきらない構造体は分けずに丸ごと
    /// スタックに置き、それ以降の同じ種類の引数もスタックに置く。Cranelift は値を 1 個ずつ割り当てるので、
    /// 残りのレジスタをダミーの引数で使い切ってから構造体の値を渡す
    fn c_args(&self, abi: &FnAbi) -> Vec<CArg> {
        let aarch64 = crate::cabi::is_aarch64(self.tcx);
        let (mut ngrn, mut nsrn) = (0usize, 0usize);
        let mut out = vec![];
        for a in &abi.args {
            let mut c = CArg { pads: vec![], parts: abi_parts(a) };
            if aarch64 {
                match a {
                    ArgAbi::Scalar(Prim::F32 | Prim::F64) => nsrn = (nsrn + 1).min(8),
                    ArgAbi::Scalar(Prim::I128) | ArgAbi::Block(Prim::I128, _) => {
                        ngrn += ngrn % 2;
                        ngrn = if ngrn + 2 <= 8 { ngrn + 2 } else { 8 };
                    }
                    ArgAbi::Scalar(_) | ArgAbi::Indirect => ngrn = (ngrn + 1).min(8),
                    ArgAbi::Block(p @ (Prim::F32 | Prim::F64), n) => {
                        let n = *n as usize;
                        if nsrn + n <= 8 {
                            nsrn += n;
                        } else {
                            c.pads = vec![types::F64; 8 - nsrn];
                            nsrn = 8;
                            if *p == Prim::F32 {
                                // スタック上では f32 が詰めて並ぶが、Cranelift は 1 個ずつ 8 バイトに置く
                                *self.unsupported.borrow_mut() = Some(format!("an f32 aggregate passed on the stack to a C function is {}", UNSUPPORTED));
                            }
                        }
                    }
                    ArgAbi::Block(_, n) => {
                        let n = *n as usize;
                        if ngrn + n <= 8 {
                            ngrn += n;
                        } else {
                            c.pads = vec![types::I64; 8 - ngrn];
                            ngrn = 8;
                        }
                    }
                    _ => {}
                }
            }
            out.push(c);
        }
        out
    }

    /// C の呼出し規約のシグネチャ（構造体の値渡しは cabi の分類に従う）
    fn make_c_sig(&self, inputs: &[Ty], output: &Ty) -> (Signature, bool) {
        let abi = crate::cabi::fn_abi(self.tcx, &self.lcx, inputs, output);
        let mut sig = self.module.make_signature();
        let sret = abi.sret();
        if sret {
            sig.params.push(AbiParam::special(types::I64, ir::ArgumentPurpose::StructReturn));
        }
        let cargs = self.c_args(&abi);
        for ((t, a), ca) in inputs.iter().zip(&abi.args).zip(&cargs) {
            sig.params.extend(ca.pads.iter().map(|t| AbiParam::new(*t)));
            if let Some(ps) = &ca.parts {
                sig.params.extend(ps.iter().map(|(t, _)| AbiParam::new(*t)));
                continue;
            }
            match a {
                ArgAbi::Ignore => {}
                ArgAbi::Scalar(p) => {
                    let mut a = AbiParam::new(clif_ty(*p));
                    if matches!(p, Prim::I8 | Prim::I16) {
                        let signed = matches!(t.kind(), TyKind::Int(i) if i.signed());
                        a = if signed { a.sext() } else { a.uext() };
                    }
                    sig.params.push(a)
                }
                ArgAbi::Regs(_) | ArgAbi::Block(..) => unreachable!(),
                ArgAbi::Memory => {
                    let size = self.layout(t).size.div_ceil(8) * 8;
                    sig.params.push(AbiParam::special(types::I64, ir::ArgumentPurpose::StructArgument(size as u32)));
                }
                ArgAbi::Indirect => sig.params.push(AbiParam::new(types::I64)),
                // RISC-V 向けは LLVM で生成する（project::build_exe）
                ArgAbi::Flat(_) => unreachable!("the fast backend does not target RISC-V"),
            }
        }
        match &abi.ret {
            ArgAbi::Scalar(p) => {
                let mut a = AbiParam::new(clif_ty(*p));
                if matches!(p, Prim::I8 | Prim::I16) {
                    a = a.uext();
                }
                sig.returns.push(a);
            }
            r @ (ArgAbi::Regs(_) | ArgAbi::Block(..)) => sig.returns.extend(abi_parts(r).unwrap().iter().map(|(t, _)| AbiParam::new(*t))),
            _ => {}
        }
        (sig, sret)
    }

    /// 関数の実体が C の呼出し規約か（`extern "C"` の宣言と、本体のある `extern "C" fn`）
    fn inst_is_c(&self, inst: &Instance) -> bool {
        matches!(&inst.kind, InstKind::Item(d) if crate::cabi::item_is_c(self.tcx, *d))
    }

    fn inst_sig(&self, inst: &Instance) -> (Signature, bool) {
        if let Some(body) = self.tcx.instance_mir(inst) {
            let tys: Vec<Ty> = body.locals.iter().take(body.arg_count + 1).map(|l| mono_ty(self.tcx, &l.ty, &inst.substs)).collect();
            return self.make_sig(&tys[1..], &tys[0], self.inst_is_c(inst));
        }
        if let InstKind::Item(d) = &inst.kind {
            if let Some(s) = self.tcx.fn_sigs.get(d) {
                let ins: Vec<Ty> = s.inputs.iter().map(|t| mono_ty(self.tcx, t, &inst.substs)).collect();
                return self.make_sig(&ins, &mono_ty(self.tcx, &s.output, &inst.substs), s.abi_c);
            }
        }
        (self.module.make_signature(), false)
    }

    fn func_id(&mut self, name: &str, sig: &Signature, linkage: Linkage) -> FuncId {
        if let Some(id) = self.funcs.get(name) {
            return *id;
        }
        let id = self.module.declare_function(name, linkage, sig).unwrap_or_else(|e| panic!("declare {}: {}", name, e));
        self.funcs.insert(name.to_string(), id);
        id
    }

    fn inst_func(&mut self, inst: &Instance) -> FuncId {
        let name = self.sym(inst);
        let (sig, _) = self.inst_sig(inst);
        let linkage = if self.is_extern_c(inst) {
            Linkage::Import
        } else if matches!(&inst.kind, InstKind::Item(d) if self.tcx.def(*d).has_attr("export")) {
            Linkage::Export
        } else {
            Linkage::Local
        };
        self.func_id(&name, &sig, linkage)
    }

    fn glue_func(&mut self, t: &Ty) -> FuncId {
        let inst = Instance { kind: InstKind::DropGlue(t.clone()), substs: empty_substs() };
        let name = self.tcx.instance_name(&inst);
        let mut sig = self.module.make_signature();
        sig.params.push(AbiParam::new(types::I64));
        if !self.glue_done.contains(t) {
            self.glue_done.insert(t.clone());
            self.glue_needed.push(t.clone());
        }
        self.func_id(&name, &sig, Linkage::Local)
    }

    fn rt_func(&mut self, name: &str, params: &[Type], ret: Option<Type>) -> FuncId {
        let mut sig = self.module.make_signature();
        for p in params {
            sig.params.push(AbiParam::new(*p));
        }
        if let Some(r) = ret {
            sig.returns.push(AbiParam::new(r));
        }
        self.func_id(name, &sig, Linkage::Import)
    }

    fn data_bytes(&mut self, b: &[u8]) -> DataId {
        if let Some(d) = self.datas.get(b) {
            return *d;
        }
        let name = self.stable_name(".tsr.str", b);
        let id = self.module.declare_data(&name, Linkage::Local, false, false).unwrap();
        let mut desc = DataDescription::new();
        desc.define(b.to_vec().into_boxed_slice());
        self.module.define_data(id, &desc).unwrap();
        self.datas.insert(b.to_vec(), id);
        id
    }

    fn const_data(&mut self, a: &Rc<ConstAlloc>) -> DataId {
        let key = Rc::as_ptr(a);
        if let Some(d) = self.const_datas.get(&key) {
            return *d;
        }
        let name = self.stable_name(".tsr.const", &a.bytes);
        let id = self.module.declare_data(&name, Linkage::Local, false, false).unwrap();
        self.const_datas.insert(key, id);
        let mut desc = DataDescription::new();
        let mut bytes = a.bytes.clone();
        if bytes.is_empty() {
            bytes.push(0);
        }
        desc.define(bytes.into_boxed_slice());
        desc.set_align(a.align.max(1));
        for (off, target, toff) in &a.relocs {
            let tid = self.const_data(target);
            let gv = self.module.declare_data_in_data(tid, &mut desc);
            desc.write_data_addr(*off as u32, gv, *toff as i64);
        }
        for (off, inst) in &a.fn_relocs {
            let f = self.inst_func(inst);
            let fr = self.module.declare_func_in_data(f, &mut desc);
            desc.write_function_addr(*off as u32, fr);
        }
        self.module.define_data(id, &desc).unwrap();
        id
    }

    /// 具体型 concrete を dyn_ty として使うときの vtable（配置は dynobj.rs）
    fn vtable_data(&mut self, concrete: &Ty, dyn_ty: &Ty) -> DataId {
        let key = (concrete.clone(), dyn_ty.clone());
        if let Some(d) = self.vtables.get(&key) {
            return *d;
        }
        let vkey = format!("{}|{}", self.tcx.ty_str(concrete), self.tcx.ty_str(dyn_ty));
        let name = self.stable_name(".tsr.vtable", vkey.as_bytes());
        let id = self.module.declare_data(&name, Linkage::Local, false, false).unwrap();
        self.vtables.insert(key, id);
        let methods = self.tcx.vtable_methods(concrete, dyn_ty);
        let l = self.layout(concrete);
        let n = crate::dynobj::VT_METHODS as usize + methods.len();
        let supers = self.tcx.vtable_supers(concrete, dyn_ty);
        let mut bytes = vec![0u8; (n + supers.len()) * 8];
        bytes[8..16].copy_from_slice(&l.size.to_le_bytes());
        bytes[16..24].copy_from_slice(&l.align.max(1).to_le_bytes());
        let mut desc = DataDescription::new();
        desc.define(bytes.into_boxed_slice());
        desc.set_align(8);
        let g = self.glue_func(concrete);
        let fr = self.module.declare_func_in_data(g, &mut desc);
        desc.write_function_addr(0, fr);
        for (i, m) in methods.iter().enumerate() {
            let f = self.inst_func(m);
            let fr = self.module.declare_func_in_data(f, &mut desc);
            desc.write_function_addr(((crate::dynobj::VT_METHODS as usize + i) * 8) as u32, fr);
        }
        for (k, sup) in supers.iter().enumerate() {
            let sd = self.vtable_data(concrete, sup);
            let gv = self.module.declare_data_in_data(sd, &mut desc);
            desc.write_data_addr(((n + k) * 8) as u32, gv, 0);
        }
        self.module.define_data(id, &desc).unwrap();
        id
    }

    /// static 項目の書込み可能なデータ
    fn static_data(&mut self, d: DefId) -> DataId {
        if let Some(x) = self.static_datas.get(&d) {
            return *x;
        }
        let def = self.tcx.def(d);
        let export = def.has_attr("export");
        let id = self.module.declare_data(&self.tcx.static_sym(d), if export { Linkage::Export } else { Linkage::Local }, true, false).unwrap();
        self.static_datas.insert(d, id);
        let a = match crate::interp::eval_const_item(self.tcx, d, &empty_substs()) {
            Ok(cv) => cv.alloc.clone(),
            Err(()) => Rc::new(ConstAlloc::plain(vec![0], vec![], 1)),
        };
        let mut desc = DataDescription::new();
        let mut bytes = a.bytes.clone();
        if bytes.is_empty() {
            bytes.push(0);
        }
        desc.define(bytes.into_boxed_slice());
        desc.set_align(a.align.max(def.attr_int("align").unwrap_or(1) as u64).max(1));
        for (off, target, toff) in &a.relocs {
            let tid = self.const_data(target);
            let gv = self.module.declare_data_in_data(tid, &mut desc);
            desc.write_data_addr(*off as u32, gv, *toff as i64);
        }
        for (off, inst) in &a.fn_relocs {
            let f = self.inst_func(inst);
            let fr = self.module.declare_func_in_data(f, &mut desc);
            desc.write_function_addr(*off as u32, fr);
        }
        self.module.define_data(id, &desc).unwrap();
        id
    }

    pub fn gen_instance(&mut self, inst: &Instance) {
        let name = self.sym(inst);
        if self.is_extern_c(inst) || !self.defined.insert(name.clone()) {
            return;
        }
        let Some(body) = self.tcx.instance_mir(inst) else { return };
        let fid = self.inst_func(inst);
        let (sig, sret) = self.inst_sig(inst);
        let mut func = ir::Function::with_name_signature(ir::UserFuncName::user(0, fid.as_u32()), sig);
        let mut fctx = std::mem::replace(&mut self.fctx, FunctionBuilderContext::new());
        let dbg;
        {
            let b = FunctionBuilder::new(&mut func, &mut fctx);
            let mut fx = FnCx { g: self, b, inst: inst.clone(), body: body.clone(), locals: vec![], local_tys: vec![], blocks: vec![], sret: None, frefs: HashMap::new(), cabi: None, dbg: None };
            fx.gen(sret);
            let cfg = fx.g.module.target_config();
            fx.b.seal_all_blocks();
            fx.b.finalize(cfg);
            dbg = fx.dbg.take().map(|mut d| {
                d.linkage = name.clone();
                Rc::new(d)
            });
        }
        self.fctx = fctx;
        self.define(fid, func, format!("`{}`", name));
        if let Some(d) = dbg {
            self.pending.last_mut().unwrap().dbg = true;
            self.fn_dbg.insert(fid, d);
        }
    }

    fn gen_glue(&mut self, t: &Ty) {
        let fid = self.glue_func(t);
        let mut sig = self.module.make_signature();
        sig.params.push(AbiParam::new(types::I64));
        let mut func = ir::Function::with_name_signature(ir::UserFuncName::user(0, fid.as_u32()), sig);
        let mut fctx = std::mem::replace(&mut self.fctx, FunctionBuilderContext::new());
        {
            let mut b = FunctionBuilder::new(&mut func, &mut fctx);
            let entry = b.create_block();
            b.append_block_params_for_function_params(entry);
            b.switch_to_block(entry);
            let p = b.block_params(entry)[0];
            let mut calls: Vec<(FuncId, Value)> = vec![];
            let mut drop_fields = |g: &mut Self, b: &mut FunctionBuilder, offs: &[(u64, Ty)]| {
                for (off, ft) in offs {
                    if g.tcx.may_need_drop(ft) {
                        let f = g.glue_func(ft);
                        let fr = g.module.declare_func_in_func(f, b.func);
                        let fp = b.ins().iadd_imm(p, *off as i64);
                        b.ins().call(fr, &[fp]);
                    }
                }
            };
            let _ = &mut calls;
            match t.closure_env_tuple().unwrap_or_else(|| t.clone()).kind() {
                TyKind::Adt(d, s) => {
                    if self.tcx.drop_impl_of(*d).is_some() {
                        let dr = self.tcx.lang_item("Drop");
                        let m = self.tcx.traits[&dr].methods[0].1;
                        let di = self.tcx.resolve_instance(m, &vec![GenericArg::Ty(t.clone())].into());
                        let f = self.inst_func(&di);
                        let fr = self.module.declare_func_in_func(f, b.func);
                        b.ins().call(fr, &[p]);
                    }
                    let a = self.tcx.adt(*d);
                    let l = self.layout(t);
                    match &l.variants {
                        Variants::Single => {
                            let offs: Vec<(u64, Ty)> = a.variants[0].fields.iter().enumerate().map(|(i, f)| (l.fields[i], mono_ty(self.tcx, &f.ty, s))).collect();
                            drop_fields(self, &mut b, &offs);
                        }
                        Variants::Tagged { tag, tag_offset, variants } => {
                            let tv = b.ins().load(clif_ty(*tag), MemFlagsData::new(), p, *tag_offset as i32);
                            let done = b.create_block();
                            let mut sw = Switch::new();
                            let mut vblocks = vec![];
                            for (vi, offs) in variants.iter().enumerate() {
                                let fo: Vec<(u64, Ty)> = a.variants[vi].fields.iter().enumerate().map(|(i, f)| (offs[i], mono_ty(self.tcx, &f.ty, s))).collect();
                                if fo.iter().any(|(_, t)| self.tcx.may_need_drop(t)) {
                                    let vb = b.create_block();
                                    sw.set_entry(vi as u128, vb);
                                    vblocks.push((vb, fo));
                                }
                            }
                            sw.emit(&mut b, tv, done);
                            for (vb, fo) in vblocks {
                                b.switch_to_block(vb);
                                drop_fields(self, &mut b, &fo);
                                b.ins().jump(done, &[]);
                            }
                            b.switch_to_block(done);
                        }
                        Variants::NullPtr { dataful, ptr_offset, ptr_size, dataful_offsets, .. } => {
                            // ポインタが null でなければ、データを持つバリアントのフィールドを drop する
                            let fo: Vec<(u64, Ty)> = a.variants[*dataful as usize].fields.iter().enumerate().map(|(i, f)| (dataful_offsets[i], mono_ty(self.tcx, &f.ty, s))).collect();
                            if fo.iter().any(|(_, t)| self.tcx.may_need_drop(t)) {
                                let pv = b.ins().load(clif_ty(Prim::niche(*ptr_size)), MemFlagsData::new(), p, *ptr_offset as i32);
                                let some = b.create_block();
                                let done = b.create_block();
                                b.ins().brif(pv, some, &[], done, &[]);
                                b.switch_to_block(some);
                                drop_fields(self, &mut b, &fo);
                                b.ins().jump(done, &[]);
                                b.switch_to_block(done);
                            }
                        }
                    }
                }
                TyKind::Tuple(v) => {
                    let l = self.layout(t);
                    let offs: Vec<(u64, Ty)> = v.iter().enumerate().map(|(i, ft)| (l.fields[i], ft.clone())).collect();
                    drop_fields(self, &mut b, &offs);
                }
                TyKind::Array(e, Const::Val(n)) => {
                    let st = self.layout(t).stride;
                    let offs: Vec<(u64, Ty)> = (0..*n).map(|i| (i * st, e.clone())).collect();
                    drop_fields(self, &mut b, &offs);
                }
                _ => {}
            }
            b.ins().return_(&[]);
            b.seal_all_blocks();
            let cfg = self.module.target_config();
            b.finalize(cfg);
        }
        self.fctx = fctx;
        self.define(fid, func, "drop glue".to_string());
    }

    /// tsr_main とパニック処理の入口
    fn gen_entry(&mut self, main: Option<&Instance>, report: Option<&Instance>, tests: &[Instance]) {
        let mut sig = self.module.make_signature();
        sig.returns.push(AbiParam::new(types::I32));
        let fid = self.func_id("tsr_main", &sig, Linkage::Export);
        let mut func = ir::Function::with_name_signature(ir::UserFuncName::user(0, fid.as_u32()), sig);
        let mut fctx = std::mem::replace(&mut self.fctx, FunctionBuilderContext::new());
        {
            let mut b = FunctionBuilder::new(&mut func, &mut fctx);
            let entry = b.create_block();
            b.switch_to_block(entry);
            match main {
                Some(mi) => {
                    let f = self.inst_func(mi);
                    let fr = self.module.declare_func_in_func(f, b.func);
                    let body = self.tcx.instance_mir(mi).unwrap();
                    let rt = mono_ty(self.tcx, body.return_ty(), &mi.substs);
                    let l = self.layout(&rt);
                    if let (Some(rep), false) = (report, l.is_zst()) {
                        let ss = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, l.size.max(1) as u32, 4));
                        let addr = b.ins().stack_addr(types::I64, ss, 0);
                        match l.scalar {
                            Some(p) => {
                                let c = b.ins().call(fr, &[]);
                                let v = b.inst_results(c)[0];
                                b.ins().store(MemFlagsData::new(), v, addr, 0);
                                let _ = p;
                            }
                            None => {
                                b.ins().call(fr, &[addr]);
                            }
                        }
                        let err_idx = self.tcx.variant_index_by_name(self.tcx.lang_item("Result"), "Err");
                        let ok_b = b.create_block();
                        let err_b = b.create_block();
                        if let Variants::Tagged { tag, tag_offset, variants } = &l.variants {
                            let tv = b.ins().load(clif_ty(*tag), MemFlagsData::new(), addr, *tag_offset as i32);
                            let is_err = b.ins().icmp_imm(IntCC::Equal, tv, err_idx as i64);
                            b.ins().brif(is_err, err_b, &[], ok_b, &[]);
                            b.switch_to_block(err_b);
                            let off = variants[err_idx as usize].first().copied().unwrap_or(0);
                            let ep = b.ins().iadd_imm(addr, off as i64);
                            let rf = self.inst_func(rep);
                            let rr = self.module.declare_func_in_func(rf, b.func);
                            let c = b.ins().call(rr, &[ep]);
                            let code = b.inst_results(c)[0];
                            b.ins().return_(&[code]);
                        } else {
                            b.ins().jump(ok_b, &[]);
                            b.switch_to_block(err_b);
                            b.ins().trap(TrapCode::unwrap_user(1));
                        }
                        b.switch_to_block(ok_b);
                        let z = b.ins().iconst(types::I32, 0);
                        b.ins().return_(&[z]);
                    } else {
                        b.ins().call(fr, &[]);
                        let z = b.ins().iconst(types::I32, 0);
                        b.ins().return_(&[z]);
                    }
                }
                None => {
                    let ti = self.rt_func("tsr_test_index", &[], Some(types::I64));
                    let tr = self.module.declare_func_in_func(ti, b.func);
                    let c = b.ins().call(tr, &[]);
                    let idx = b.inst_results(c)[0];
                    let none = b.create_block();
                    let mut sw = Switch::new();
                    let mut blocks = vec![];
                    for (i, t) in tests.iter().enumerate() {
                        let tb = b.create_block();
                        sw.set_entry(i as u128, tb);
                        blocks.push((tb, t.clone()));
                    }
                    sw.emit(&mut b, idx, none);
                    for (tb, t) in blocks {
                        b.switch_to_block(tb);
                        let f = self.inst_func(&t);
                        let fr = self.module.declare_func_in_func(f, b.func);
                        b.ins().call(fr, &[]);
                        let z = b.ins().iconst(types::I32, 0);
                        b.ins().return_(&[z]);
                    }
                    b.switch_to_block(none);
                    let two = b.ins().iconst(types::I32, 2);
                    b.ins().return_(&[two]);
                }
            }
            b.seal_all_blocks();
            let cfg = self.module.target_config();
            b.finalize(cfg);
        }
        self.define(fid, func, "entry".to_string());
        // tsr_rt_panic(msg, len, loc, loclen)
        if let Some(p) = self.tcx.lang("panic_impl") {
            let pi = Instance::item(p, empty_substs());
            let mut sig = self.module.make_signature();
            for _ in 0..4 {
                sig.params.push(AbiParam::new(types::I64));
            }
            let fid = self.func_id("tsr_rt_panic", &sig, Linkage::Export);
            let mut func = ir::Function::with_name_signature(ir::UserFuncName::user(0, fid.as_u32()), sig);
            {
                let mut b = FunctionBuilder::new(&mut func, &mut fctx);
                let entry = b.create_block();
                b.append_block_params_for_function_params(entry);
                b.switch_to_block(entry);
                let ps: Vec<Value> = b.block_params(entry).to_vec();
                let a = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 16, 3));
                let c = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 16, 3));
                let pa = b.ins().stack_addr(types::I64, a, 0);
                let pc = b.ins().stack_addr(types::I64, c, 0);
                b.ins().store(MemFlagsData::new(), ps[0], pa, 0);
                b.ins().store(MemFlagsData::new(), ps[1], pa, 8);
                b.ins().store(MemFlagsData::new(), ps[2], pc, 0);
                b.ins().store(MemFlagsData::new(), ps[3], pc, 8);
                let f = self.inst_func(&pi);
                let fr = self.module.declare_func_in_func(f, b.func);
                b.ins().call(fr, &[pa, pc]);
                b.ins().trap(TrapCode::unwrap_user(1));
                b.seal_all_blocks();
                let cfg = self.module.target_config();
                b.finalize(cfg);
            }
            self.define(fid, func, "panic entry".to_string());
        }
        self.fctx = fctx;
    }

    /// 待ちの関数をコンパイルしてモジュールに置く（§15.4.1）。
    /// キャッシュに同じ IR の機械語があれば使い回し、残りは複数のスレッドで並列にコンパイルする。
    /// モジュールへは元の順番で置くので、使い回しても並列にしても同じオブジェクトファイルになる
    fn compile_pending(&mut self, mut cache: Option<&mut crate::incr::CodeCache>) {
        let pending = std::mem::take(&mut self.pending);
        let n = pending.len();
        let keys: Vec<Option<[u8; 32]>> = match cache.as_deref_mut() {
            Some(c) => {
                c.set_salt(format!("tsr {} incr1 {} {} {:?}", env!("CARGO_PKG_VERSION"), self.isa.triple(), self.isa.flags(), self.isa.isa_flags().iter().map(|v| v.to_string()).collect::<Vec<_>>()));
                // 鍵（IR の表示と SHA-256）も関数ごとに独立なので、スレッドに分けて求める
                let decls = self.module.declarations();
                let c: &crate::incr::CodeCache = c;
                let threads = std::thread::available_parallelism().map(|p| p.get()).unwrap_or(1).min(n.div_ceil(64)).max(1);
                let chunk = n.div_ceil(threads).max(1);
                std::thread::scope(|sc| {
                    let hs: Vec<_> = pending.chunks(chunk).map(|ps| sc.spawn(move || ps.iter().map(|p| Some(c.key(decls, &p.func))).collect::<Vec<_>>())).collect();
                    hs.into_iter().flat_map(|h| h.join().expect("key thread panicked")).collect()
                })
            }
            None => vec![None; n],
        };
        let mut results: Vec<Option<Result<crate::incr::Compiled, String>>> = (0..n).map(|_| None).collect();
        if let Some(c) = cache.as_deref_mut() {
            let decls = self.module.declarations();
            for i in 0..n {
                if let Some(k) = &keys[i] {
                    if let Some(hit) = c.lookup(k, &pending[i].func, pending[i].fid, decls) {
                        results[i] = Some(Ok(hit));
                    }
                }
            }
        }
        let todo: Vec<usize> = (0..n).filter(|i| results[*i].is_none()).collect();
        let jobs = std::env::var("TSR_JOBS").ok().and_then(|v| v.parse::<usize>().ok()).filter(|j| *j > 0).unwrap_or_else(|| std::thread::available_parallelism().map(|p| p.get()).unwrap_or(1));
        let jobs = jobs.min(todo.len().div_ceil(16)).max(1);
        let isa = &*self.isa;
        let compile_one = |p: &Pending| -> Result<crate::incr::Compiled, String> {
            let mut ctx = cranelift_codegen::Context::for_function(p.func.clone());
            let mut cp = cranelift_codegen::control::ControlPlane::default();
            if let Err(e) = ctx.compile(isa, &mut cp) {
                return Err(format!("cranelift: failed to compile {}: {:?}", p.what, e.inner));
            }
            let code = ctx.compiled_code().expect("compiled");
            let relocs = code.buffer.relocs().iter().map(|r| cranelift_module::ModuleReloc::from_mach_reloc(r, &ctx.func, p.fid)).collect();
            let mut dbg = crate::incr::CodeDebug::default();
            if p.dbg {
                if let Some(fl) = code.buffer.frame_layout() {
                    dbg.fp_off = fl.frame_to_fp_offset;
                    dbg.slots = fl.stackslots.values().map(|s| s.offset).collect();
                }
                dbg.srclocs = code.buffer.get_srclocs_sorted().iter().filter(|l| l.loc.is_abs() && !l.loc.as_abs().is_default()).map(|l| (l.start, l.end, l.loc.as_abs().bits())).collect();
            }
            Ok(crate::incr::Compiled { align: code.buffer.min_alignment as u64, bytes: code.buffer.data().to_vec(), relocs, dbg })
        };
        let compiled: Vec<(usize, Result<crate::incr::Compiled, String>)> = if jobs <= 1 {
            todo.iter().map(|&i| (i, compile_one(&pending[i]))).collect()
        } else {
            let next = std::sync::atomic::AtomicUsize::new(0);
            let parts: Vec<Vec<(usize, Result<crate::incr::Compiled, String>)>> = std::thread::scope(|sc| {
                let hs: Vec<_> = (0..jobs)
                    .map(|_| {
                        sc.spawn(|| {
                            let mut out = vec![];
                            loop {
                                let t = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                let Some(&i) = todo.get(t) else { break };
                                out.push((i, compile_one(&pending[i])));
                            }
                            out
                        })
                    })
                    .collect();
                hs.into_iter().map(|h| h.join().expect("codegen thread panicked")).collect()
            });
            parts.into_iter().flatten().collect()
        };
        for (i, r) in compiled {
            if let (Some(c), Ok(code), Some(k)) = (cache.as_deref_mut(), &r, &keys[i]) {
                c.insert(*k, code, pending[i].fid, self.module.declarations());
            }
            results[i] = Some(r);
        }
        for (p, r) in pending.iter().zip(results) {
            match r.expect("every pending function is compiled or reused") {
                Ok(c) => {
                    if let Err(e) = self.module.define_function_bytes(p.fid, c.align, &c.bytes, &c.relocs) {
                        self.errors.push(format!("cranelift: failed to define {}: {:?}", p.what, e));
                    } else if let Some(d) = self.fn_dbg.remove(&p.fid) {
                        self.dbg_funcs.push((p.fid, c.bytes.len() as u32, d, c.dbg));
                    }
                }
                Err(e) => self.errors.push(e),
            }
        }
    }

    fn finish_glues(&mut self) {
        let mut i = 0;
        while i < self.glue_needed.len() {
            let t = self.glue_needed[i].clone();
            self.gen_glue(&t);
            i += 1;
        }
    }
}

struct FnCx<'g, 'a, 'f> {
    g: &'g mut ClifGen<'a>,
    b: FunctionBuilder<'f>,
    inst: Instance,
    body: Rc<Body>,
    locals: Vec<Value>,
    local_tys: Vec<Ty>,
    blocks: Vec<Block>,
    sret: Option<Value>,
    frefs: HashMap<FuncId, ir::FuncRef>,
    /// C の呼出し規約で定義する関数（`extern "C" fn`）の引数・戻り値の渡し方
    cabi: Option<FnAbi>,
    /// デバッグ情報（行の表と変数のスロット）
    dbg: Option<crate::dwarf_clif::FnDebug>,
}

impl<'g, 'a, 'f> FnCx<'g, 'a, 'f> {
    fn tcx(&self) -> &'a Tcx {
        self.g.tcx
    }
    fn layout(&self, t: &Ty) -> Rc<Layout> {
        self.g.layout(t)
    }
    fn mono(&self, t: &Ty) -> Ty {
        mono_ty(self.tcx(), t, &self.inst.substs)
    }
    fn fref(&mut self, f: FuncId) -> ir::FuncRef {
        if let Some(r) = self.frefs.get(&f) {
            return *r;
        }
        let r = self.g.module.declare_func_in_func(f, self.b.func);
        self.frefs.insert(f, r);
        r
    }
    fn slot(&mut self, size: u64, align: u64) -> Value {
        self.slot_ss(size, align).0
    }
    fn slot_ss(&mut self, size: u64, align: u64) -> (Value, ir::StackSlot) {
        let shift = align.max(1).trailing_zeros() as u8;
        let ss = self.b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, size.max(1) as u32, shift));
        (self.b.ins().stack_addr(types::I64, ss, 0), ss)
    }
    /// 文・終端の位置を、これから作る命令に付ける（位置は関数ごとの表の番号。行がずれても IR は変わらない）
    fn set_loc(&mut self, span: tsr_diag::Span) {
        let Some(d) = &mut self.dbg else { return };
        if span.is_dummy() || span.file != d.file {
            return;
        }
        let (l, c) = self.g.tcx.sm.file(span.file).line_col(span.lo);
        let k = (l as u32, c as u32);
        let n = match d.loc_ix.get(&k) {
            Some(n) => *n,
            None => {
                d.locs.push(k);
                let n = d.locs.len() as u32;
                d.loc_ix.insert(k, n);
                n
            }
        };
        self.b.set_srcloc(ir::SourceLoc::new(n));
    }
    fn iconst(&mut self, p: Prim, v: u128) -> Value {
        let ty = clif_ty(p);
        if p == Prim::I128 {
            let lo = self.b.ins().iconst(types::I64, v as u64 as i64);
            let hi = self.b.ins().iconst(types::I64, (v >> 64) as u64 as i64);
            return self.b.ins().iconcat(lo, hi);
        }
        let bits = p.size() * 8;
        let v = (v & mask(bits as u32)) as u64;
        // Cranelift の iconst は符号拡張済みの値を期待する
        let sv = if bits < 64 && (v >> (bits - 1)) & 1 == 1 { (v | !((1u64 << bits) - 1)) as i64 } else { v as i64 };
        self.b.ins().iconst(ty, sv)
    }
    fn load(&mut self, p: Prim, ptr: Value, off: i32) -> Value {
        self.b.ins().load(clif_ty(p), MemFlagsData::new(), ptr, off)
    }
    fn store(&mut self, v: Value, ptr: Value, off: i32) {
        self.b.ins().store(MemFlagsData::new(), v, ptr, off);
    }
    fn memcpy(&mut self, dst: Value, src: Value, size: u64) {
        if size == 0 {
            return;
        }
        let cfg = self.g.module.target_config();
        let n = self.b.ins().iconst(types::I64, size as i64);
        self.b.call_memcpy(cfg, dst, src, n);
    }
    fn gep(&mut self, p: Value, off: u64) -> Value {
        if off == 0 {
            p
        } else {
            self.b.ins().iadd_imm(p, off as i64)
        }
    }

    fn gen(&mut self, sret: bool) {
        let body = self.body.clone();
        self.local_tys = body.locals.iter().map(|l| self.mono(&l.ty)).collect();
        let entry = self.b.create_block();
        self.b.append_block_params_for_function_params(entry);
        for _ in &body.blocks {
            let bb = self.b.create_block();
            self.blocks.push(bb);
        }
        self.b.switch_to_block(entry);
        let params: Vec<Value> = self.b.block_params(entry).to_vec();
        let mut pi = 0;
        if sret {
            self.sret = Some(params[0]);
            pi = 1;
        }
        if self.g.inst_is_c(&self.inst) {
            let tys = self.local_tys.clone();
            self.cabi = Some(crate::cabi::fn_abi(self.tcx(), &self.g.lcx, &tys[1..=body.arg_count], &tys[0]));
        }
        let cabi = self.cabi.clone();
        if self.g.debuginfo && !body.span.is_dummy() {
            let tcx = self.tcx();
            let (line, _) = tcx.sm.file(body.span.file).line_col(body.span.lo);
            let name = match &self.inst.kind {
                InstKind::Item(d) if body.kind == BodyKind::Fn => tcx.def(*d).name.clone(),
                _ => String::new(),
            };
            self.dbg = Some(crate::dwarf_clif::FnDebug { name, linkage: String::new(), file: body.span.file, line: line as u32, locs: vec![], loc_ix: HashMap::new(), vars: vec![] });
        }
        // 変数ごとのスタックスロット（引数をポインタで受け取ったときは、そのポインタを置いたスロット）
        let mut var_slots: Vec<Option<(ir::StackSlot, bool)>> = vec![];
        let cargs = cabi.as_ref().map(|a| self.g.c_args(a)).unwrap_or_default();
        for (i, t) in self.local_tys.clone().iter().enumerate() {
            var_slots.push(None);
            let l = self.layout(t);
            let is_arg = i >= 1 && i <= body.arg_count;
            let parts = cabi.as_ref().and_then(|a| if i == 0 { abi_parts(&a.ret) } else { cargs.get(i - 1)?.parts.clone() });
            // 構造体の値を分けて置く領域の大きさ（AArch64 の f64 4 個は 32 バイト）
            let extent = parts.as_ref().map(|ps| ps.iter().map(|(t, o)| *o as u64 + t.bytes() as u64).max().unwrap_or(0)).unwrap_or(0);
            if is_arg {
                // 丸ごとスタックに置く構造体の前のダミーの引数は読まない
                pi += cargs.get(i - 1).map(|c| c.pads.len()).unwrap_or(0);
            }
            if i == 0 && sret {
                let p = self.sret.unwrap();
                self.locals.push(p);
            } else if is_arg && parts.is_some() {
                // レジスタで受け取った構造体を値ごとに領域に書く
                let (s, ss) = self.slot_ss(l.size.max(extent).max(16), l.align.max(8));
                var_slots[i] = Some((ss, false));
                for (_, off) in parts.unwrap() {
                    let pv = params[pi];
                    pi += 1;
                    self.store(pv, s, off);
                }
                self.locals.push(s);
            } else if i == 0 && parts.is_some() {
                let s = self.slot(l.size.max(extent).max(16), l.align.max(8));
                self.locals.push(s);
            } else if is_arg && !l.is_zst() && !t.is_never() {
                let pv = params[pi];
                pi += 1;
                match l.scalar {
                    None => {
                        if self.dbg.is_some() {
                            // デバッガのために、受け取ったポインタをスロットに置く
                            let (s, ss) = self.slot_ss(8, 8);
                            self.store(pv, s, 0);
                            var_slots[i] = Some((ss, true));
                        }
                        self.locals.push(pv)
                    }
                    Some(_) => {
                        let (s, ss) = self.slot_ss(l.size, l.align);
                        var_slots[i] = Some((ss, false));
                        self.store(pv, s, 0);
                        self.locals.push(s);
                    }
                }
            } else {
                let (s, ss) = self.slot_ss(l.size, l.align);
                var_slots[i] = Some((ss, false));
                self.locals.push(s);
            }
        }
        if let Some(d) = &mut self.dbg {
            let tcx = self.g.tcx;
            for (i, ld) in body.locals.iter().enumerate() {
                let Some(name) = &ld.name else { continue };
                if !ld.is_user || ld.span.is_dummy() || ld.span.file != d.file || name.starts_with("__") {
                    continue;
                }
                let t = self.local_tys[i].clone();
                let Some((ss, deref)) = var_slots[i] else { continue };
                if self.g.layout(&t).is_zst() || t.is_never() {
                    continue;
                }
                let (line, _) = tcx.sm.file(ld.span.file).line_col(ld.span.lo);
                let arg = if i >= 1 && i <= body.arg_count { Some(i as u32) } else { None };
                d.vars.push(crate::dwarf_clif::Var { name: name.clone(), ty: t, slot: ss.as_u32(), deref, arg, line: line as u32 });
            }
        }
        let b0 = self.blocks[0];
        self.b.ins().jump(b0, &[]);
        for (bi, blk) in body.blocks.iter().enumerate() {
            let bb = self.blocks[bi];
            self.b.switch_to_block(bb);
            for st in &blk.stmts {
                if let StmtKind::Assign(p, rv) = &st.kind {
                    self.set_loc(st.span);
                    let dst = self.place(p);
                    self.rvalue(rv, &dst);
                }
            }
            self.set_loc(blk.term().span);
            self.term(blk.term());
        }
    }

    // ---------------- places ----------------

    fn field_ty(&self, t: &Ty, variant: Option<u32>, i: u32) -> Option<Ty> {
        match t.kind() {
            TyKind::Adt(d, s) => {
                let a = self.tcx().adt(*d);
                let f = a.variants.get(variant.unwrap_or(0) as usize)?.fields.get(i as usize)?;
                Some(mono_ty(self.tcx(), &f.ty, s))
            }
            TyKind::Tuple(v) => v.get(i as usize).cloned(),
            TyKind::Closure(..) => t.closure_upvars()?.get(i as usize).cloned(),
            _ => None,
        }
    }

    fn place(&mut self, p: &Place) -> PRef {
        let mut r = PRef { ptr: self.locals[p.local as usize], meta: None, ty: self.local_tys[p.local as usize].clone(), variant: None };
        for pr in p.proj.iter() {
            r = match pr {
                Proj::Deref => {
                    let pointee = r.ty.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error);
                    let ptr = self.load(Prim::Ptr, r.ptr, 0);
                    let meta = if self.tcx().is_unsized(&pointee) { Some(self.load(Prim::I64, r.ptr, 8)) } else { None };
                    PRef { ptr, meta, ty: pointee, variant: None }
                }
                Proj::Field(i, fty) => {
                    let off = self.g.lcx.field_offset(self.tcx(), &r.ty, r.variant, *i);
                    let ft = self.field_ty(&r.ty, r.variant, *i).unwrap_or_else(|| self.mono(fty));
                    let ptr = self.gep(r.ptr, off);
                    // 大きさが実行時に決まる構造体のフィールド：長さを引き継ぐ
                    let meta = if ft.is_unsized() { r.meta } else { None };
                    PRef { ptr, meta, ty: ft, variant: None }
                }
                Proj::Index(l) => {
                    let et = match r.ty.kind() {
                        TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                        _ => Ty::error(),
                    };
                    let el = self.layout(&et);
                    let stride = el.size.div_ceil(el.align.max(1)) * el.align.max(1);
                    let lp = self.locals[*l as usize];
                    let idx = self.load(Prim::I64, lp, 0);
                    let off = self.b.ins().imul_imm(idx, stride as i64);
                    let ptr = self.b.ins().iadd(r.ptr, off);
                    PRef { ptr, meta: None, ty: et, variant: None }
                }
                Proj::ConstIndex(i) => {
                    let et = match r.ty.kind() {
                        TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                        _ => Ty::error(),
                    };
                    let st = self.layout(&et).size;
                    let ptr = self.gep(r.ptr, st * i);
                    PRef { ptr, meta: None, ty: et, variant: None }
                }
                Proj::ConstIndexEnd(k, _) => {
                    let et = match r.ty.kind() {
                        TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                        _ => Ty::error(),
                    };
                    let st = self.layout(&et).size;
                    // 長さ − k 番目：配列は型の長さ、スライスは長さの情報（meta）から
                    let ptr = match (r.ty.kind(), r.meta) {
                        (TyKind::Array(_, Const::Val(n)), _) => self.gep(r.ptr, st * n.saturating_sub(*k)),
                        (_, Some(m)) => {
                            let idx = self.b.ins().iadd_imm(m, -(*k as i64));
                            let off = self.b.ins().imul_imm(idx, st as i64);
                            self.b.ins().iadd(r.ptr, off)
                        }
                        _ => r.ptr,
                    };
                    PRef { ptr, meta: None, ty: et, variant: None }
                }
                Proj::Subslice(from, end, from_end) => {
                    let et = match r.ty.kind() {
                        TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                        _ => Ty::error(),
                    };
                    let st = self.layout(&et).size;
                    let ptr = self.gep(r.ptr, st * from);
                    let nt = crate::mir::subslice_ty(&r.ty, *from, *end, *from_end);
                    let meta = match (r.meta, from_end) {
                        (Some(m), true) => Some(self.b.ins().iadd_imm(m, -((from + end) as i64))),
                        _ => None,
                    };
                    PRef { ptr, meta, ty: nt, variant: None }
                }
                Proj::Downcast(v) => PRef { variant: Some(*v), ..r },
            };
        }
        r
    }

    fn operand_ty(&self, o: &Operand) -> Ty {
        match o {
            Operand::Copy(p) | Operand::Move(p) => {
                let mut t = self.local_tys[p.local as usize].clone();
                let mut variant = None;
                for pr in p.proj.iter() {
                    t = match pr {
                        Proj::Deref => t.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error),
                        Proj::Field(i, ft) => {
                            let r = self.field_ty(&t, variant, *i).unwrap_or_else(|| self.mono(ft));
                            variant = None;
                            r
                        }
                        Proj::Index(_) | Proj::ConstIndex(_) | Proj::ConstIndexEnd(..) => match t.kind() {
                            TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                            _ => Ty::error(),
                        },
                        Proj::Subslice(a, b, e) => crate::mir::subslice_ty(&t, *a, *b, *e),
                        Proj::Downcast(v) => {
                            variant = Some(*v);
                            t
                        }
                    }
                }
                t
            }
            Operand::Const(c) => self.mono(&c.ty),
        }
    }

    fn load_place(&mut self, r: &PRef) -> V {
        let l = self.layout(&r.ty);
        if l.is_zst() {
            return V::Zst;
        }
        match l.scalar {
            Some(p) => V::Scalar(p, self.load(p, r.ptr, 0)),
            None => V::Mem(r.ptr),
        }
    }

    fn store_to(&mut self, v: V, dst: Value, t: &Ty) {
        let l = self.layout(t);
        match v {
            V::Zst => {}
            V::Scalar(_, x) => self.store(x, dst, 0),
            V::Mem(src) => {
                if src != dst {
                    self.memcpy(dst, src, l.size);
                }
            }
        }
    }

    fn scalar(&mut self, v: V, p: Prim) -> Value {
        match v {
            V::Scalar(_, x) => x,
            V::Mem(ptr) => self.load(p, ptr, 0),
            V::Zst => self.iconst(p, 0),
        }
    }

    fn operand(&mut self, o: &Operand) -> V {
        match o {
            Operand::Copy(p) | Operand::Move(p) => {
                let r = self.place(p);
                self.load_place(&r)
            }
            Operand::Const(c) => self.constant(c),
        }
    }

    fn data_addr(&mut self, id: DataId) -> Value {
        let gv = self.g.module.declare_data_in_func(id, self.b.func);
        self.b.ins().symbol_value(types::I64, gv)
    }

    fn constant(&mut self, c: &Constant) -> V {
        let ty = self.mono(&c.ty);
        if let ConstKind::Param(i) = &c.kind {
            let k = crate::mir::resolve_param_const(&self.inst.substs, *i, &ty);
            return self.constant(&Constant { kind: k, ty });
        }
        if let ConstKind::Loc(sp) = &c.kind {
            return self.constant(&Constant { kind: ConstKind::Str(self.g.tcx.loc_str(*sp).into()), ty });
        }
        let l = self.layout(&ty);
        match &c.kind {
            ConstKind::Int(v) => {
                let p = l.scalar.unwrap_or(Prim::I64);
                match p {
                    Prim::F64 => V::Scalar(p, self.b.ins().f64const(Ieee64::with_bits((*v as f64).to_bits()))),
                    Prim::F32 => V::Scalar(p, self.b.ins().f32const(Ieee32::with_bits((*v as f32).to_bits()))),
                    _ => V::Scalar(p, self.iconst(p, *v)),
                }
            }
            ConstKind::Float(f) => {
                let p = l.scalar.unwrap_or(Prim::F64);
                if p == Prim::F32 {
                    V::Scalar(p, self.b.ins().f32const(Ieee32::with_bits((*f as f32).to_bits())))
                } else {
                    V::Scalar(p, self.b.ins().f64const(Ieee64::with_bits(f.to_bits())))
                }
            }
            ConstKind::Bool(b) => V::Scalar(Prim::I8, self.iconst(Prim::I8, *b as u128)),
            ConstKind::Char(ch) => V::Scalar(Prim::I32, self.iconst(Prim::I32, *ch as u128)),
            ConstKind::Unit | ConstKind::Zst | ConstKind::FnDef(..) | ConstKind::Param(_) | ConstKind::Loc(_) => V::Zst,
            ConstKind::Str(s) => {
                let id = self.g.data_bytes(s.as_bytes());
                let a = self.data_addr(id);
                let tmp = self.slot(16, 8);
                self.store(a, tmp, 0);
                let n = self.b.ins().iconst(types::I64, s.len() as i64);
                self.store(n, tmp, 8);
                V::Mem(tmp)
            }
            ConstKind::ByteStr(b) => {
                let id = self.g.data_bytes(b);
                V::Scalar(Prim::Ptr, self.data_addr(id))
            }
            ConstKind::Closure(d, e, s) => {
                let inst = Instance { kind: InstKind::Closure(*d, *e), substs: crate::mono::norm_substs(self.tcx(), &erase_regions_substs(&subst_substs(s, &self.inst.substs))) };
                let f = self.g.inst_func(&inst);
                let fr = self.fref(f);
                V::Scalar(Prim::Ptr, self.b.ins().func_addr(types::I64, fr))
            }
            ConstKind::Item(d, s) => {
                let s = erase_regions_substs(&subst_substs(s, &self.inst.substs));
                match crate::interp::eval_const_item(self.tcx(), *d, &s) {
                    Ok(cv) => self.const_value(&cv.alloc, &ty),
                    Err(()) => V::Zst,
                }
            }
            ConstKind::Comptime(d, e, s) => {
                let s = erase_regions_substs(&subst_substs(s, &self.inst.substs));
                match crate::interp::eval_comptime_block(self.tcx(), *d, *e, &s) {
                    Ok(cv) => self.const_value(&cv.alloc, &ty),
                    Err(()) => V::Zst,
                }
            }
            ConstKind::Value(cv) => self.const_value(&cv.alloc.clone(), &ty),
            ConstKind::StaticAddr(d) => {
                let id = self.g.static_data(*d);
                V::Scalar(Prim::Ptr, self.data_addr(id))
            }
        }
    }

    fn const_value(&mut self, a: &Rc<ConstAlloc>, ty: &Ty) -> V {
        let l = self.layout(ty);
        if l.is_zst() {
            return V::Zst;
        }
        let id = self.g.const_data(a);
        let addr = self.data_addr(id);
        match l.scalar {
            Some(p) => V::Scalar(p, self.load(p, addr, 0)),
            None => {
                let tmp = self.slot(l.size, l.align);
                self.memcpy(tmp, addr, l.size);
                V::Mem(tmp)
            }
        }
    }

    /// 判別値を明示した列挙型なら、各バリアントの値
    fn explicit_discrs(&self, t: &Ty) -> Option<Vec<i64>> {
        match t.kind() {
            TyKind::Adt(d, _) => self.tcx().adt(*d).discrs.clone(),
            _ => None,
        }
    }

    fn discr(&mut self, r: &PRef) -> Value {
        let l = self.layout(&r.ty);
        match &l.variants {
            Variants::Single => self.b.ins().iconst(types::I32, 0),
            Variants::Tagged { tag, tag_offset, .. } => {
                let v = self.load(*tag, r.ptr, *tag_offset as i32);
                // 判別値を明示した列挙型（§3.4.1）：タグの値からバリアントの番号へ
                if let Some(ds) = self.explicit_discrs(&r.ty) {
                    let mut acc = self.b.ins().iconst(types::I32, 0);
                    for (i, x) in ds.iter().enumerate().skip(1) {
                        let xv = self.iconst(*tag, *x as i128 as u128);
                        let c = self.b.ins().icmp(IntCC::Equal, v, xv);
                        let iv = self.b.ins().iconst(types::I32, i as i64);
                        acc = self.b.ins().select(c, iv, acc);
                    }
                    return acc;
                }
                if *tag == Prim::I32 {
                    v
                } else {
                    self.b.ins().uextend(types::I32, v)
                }
            }
            Variants::NullPtr { dataful, null_variant, ptr_offset, ptr_size, .. } => {
                let v = self.load(Prim::niche(*ptr_size), r.ptr, *ptr_offset as i32);
                let c = self.b.ins().icmp_imm(IntCC::Equal, v, 0);
                let a = self.b.ins().iconst(types::I32, *null_variant as i64);
                let d = self.b.ins().iconst(types::I32, *dataful as i64);
                self.b.ins().select(c, a, d)
            }
        }
    }

    fn signed(t: &Ty) -> bool {
        matches!(t.kind(), TyKind::Int(i) if i.signed())
    }

    fn binop(&mut self, op: BinOp, at: &Ty, bt: &Ty, va: V, vb: V) -> Value {
        let p = self.layout(at).scalar.unwrap_or(Prim::I8);
        let pb = self.layout(bt).scalar.unwrap_or(p);
        let x = self.scalar(va, p);
        let mut y = self.scalar(vb, pb);
        let is_float = matches!(p, Prim::F32 | Prim::F64);
        let signed = Self::signed(at);
        if op.is_comparison() {
            return if is_float {
                let cc = match op {
                    BinOp::Eq => FloatCC::Equal,
                    BinOp::Ne => FloatCC::NotEqual,
                    BinOp::Lt => FloatCC::LessThan,
                    BinOp::Le => FloatCC::LessThanOrEqual,
                    BinOp::Gt => FloatCC::GreaterThan,
                    _ => FloatCC::GreaterThanOrEqual,
                };
                self.b.ins().fcmp(cc, x, y)
            } else {
                let cc = match (op, signed) {
                    (BinOp::Eq, _) => IntCC::Equal,
                    (BinOp::Ne, _) => IntCC::NotEqual,
                    (BinOp::Lt, true) => IntCC::SignedLessThan,
                    (BinOp::Lt, false) => IntCC::UnsignedLessThan,
                    (BinOp::Le, true) => IntCC::SignedLessThanOrEqual,
                    (BinOp::Le, false) => IntCC::UnsignedLessThanOrEqual,
                    (BinOp::Gt, true) => IntCC::SignedGreaterThan,
                    (BinOp::Gt, false) => IntCC::UnsignedGreaterThan,
                    (BinOp::Ge, true) => IntCC::SignedGreaterThanOrEqual,
                    _ => IntCC::UnsignedGreaterThanOrEqual,
                };
                self.b.ins().icmp(cc, x, y)
            };
        }
        if matches!(op, BinOp::Shl | BinOp::Shr) {
            if pb != p {
                y = if pb.size() > p.size() { self.b.ins().ireduce(clif_ty(p), y) } else { self.b.ins().uextend(clif_ty(p), y) };
            }
            return match (op, signed) {
                (BinOp::Shl, _) => self.b.ins().ishl(x, y),
                (_, true) => self.b.ins().sshr(x, y),
                _ => self.b.ins().ushr(x, y),
            };
        }
        if p == Prim::I128 && matches!(op, BinOp::Div | BinOp::Rem) {
            // x64 の Cranelift は 128 ビットの除算を持たないため、compiler-rt / libgcc の関数を呼ぶ
            let name = match (op, signed) {
                (BinOp::Div, true) => "__divti3",
                (BinOp::Div, false) => "__udivti3",
                (_, true) => "__modti3",
                _ => "__umodti3",
            };
            let f = self.g.rt_func(name, &[types::I128, types::I128], Some(types::I128));
            let fr = self.fref(f);
            let c = self.b.ins().call(fr, &[x, y]);
            return self.b.inst_results(c)[0];
        }
        let i = self.b.ins();
        match (op, is_float, signed) {
            (BinOp::Add, true, _) => i.fadd(x, y),
            (BinOp::Sub, true, _) => i.fsub(x, y),
            (BinOp::Mul, true, _) => i.fmul(x, y),
            (BinOp::Div, true, _) => i.fdiv(x, y),
            (BinOp::Rem, true, _) => {
                // 浮動小数点の剰余は libm の fmod を呼ぶ
                let fm = self.g.rt_func(if p == Prim::F32 { "fmodf" } else { "fmod" }, &[clif_ty(p), clif_ty(p)], Some(clif_ty(p)));
                let fr = self.fref(fm);
                let c = self.b.ins().call(fr, &[x, y]);
                self.b.inst_results(c)[0]
            }
            (BinOp::Add, _, _) => i.iadd(x, y),
            (BinOp::Sub, _, _) => i.isub(x, y),
            (BinOp::Mul, _, _) => i.imul(x, y),
            (BinOp::Div, _, true) => i.sdiv(x, y),
            (BinOp::Div, _, false) => i.udiv(x, y),
            (BinOp::Rem, _, true) => i.srem(x, y),
            (BinOp::Rem, _, false) => i.urem(x, y),
            (BinOp::BitAnd, _, _) => i.band(x, y),
            (BinOp::BitOr, _, _) => i.bor(x, y),
            (BinOp::BitXor, _, _) => i.bxor(x, y),
            _ => i.iadd(x, y),
        }
    }

    /// 符号なし 128 ビットの積と溢れ（64 ビットの半分に分けて求める：
    /// x·y = xh·yh·2^128 + (xh·yl + xl·yh)·2^64 + xl·yl なので、xh・yh がどちらも 0 でないか、
    /// 中央の項と xl·yl の上位 64 ビットの和が 64 ビットに収まらなければ溢れる）
    fn umul128_overflow(&mut self, x: Value, y: Value) -> (Value, Value) {
        let (xl, xh) = self.b.ins().isplit(x);
        let (yl, yh) = self.b.ins().isplit(y);
        let r = self.b.ins().imul(x, y);
        let xh_nz = self.b.ins().icmp_imm(IntCC::NotEqual, xh, 0);
        let yh_nz = self.b.ins().icmp_imm(IntCC::NotEqual, yh, 0);
        let both = self.b.ins().band(xh_nz, yh_nz);
        let (c1, o1) = self.b.ins().umul_overflow(xh, yl);
        let (c2, o2) = self.b.ins().umul_overflow(xl, yh);
        let (cs, o3) = self.b.ins().uadd_overflow(c1, c2);
        let lohi = self.b.ins().umulhi(xl, yl);
        let (_, o4) = self.b.ins().uadd_overflow(lohi, cs);
        let a = self.b.ins().bor(both, o1);
        let b2 = self.b.ins().bor(o2, o3);
        let c = self.b.ins().bor(a, b2);
        let of = self.b.ins().bor(c, o4);
        (r, of)
    }

    /// 128 ビットの加減乗の結果（折り返した値）と溢れ（i8 の 0・1）
    fn checked128(&mut self, op: BinOp, signed: bool, x: Value, y: Value) -> (Value, Value) {
        let zero = self.iconst(Prim::I128, 0);
        match (op, signed) {
            (BinOp::Add, false) => {
                let r = self.b.ins().iadd(x, y);
                let of = self.b.ins().icmp(IntCC::UnsignedLessThan, r, x);
                (r, of)
            }
            (BinOp::Sub, false) => {
                let r = self.b.ins().isub(x, y);
                let of = self.b.ins().icmp(IntCC::UnsignedLessThan, x, y);
                (r, of)
            }
            (BinOp::Add, true) => {
                // 同じ符号の和で、結果の符号が変わったら溢れ
                let r = self.b.ins().iadd(x, y);
                let a = self.b.ins().bxor(x, r);
                let b2 = self.b.ins().bxor(y, r);
                let t = self.b.ins().band(a, b2);
                let of = self.b.ins().icmp(IntCC::SignedLessThan, t, zero);
                (r, of)
            }
            (BinOp::Sub, true) => {
                // 異なる符号の差で、結果の符号が x と変わったら溢れ
                let r = self.b.ins().isub(x, y);
                let a = self.b.ins().bxor(x, y);
                let b2 = self.b.ins().bxor(x, r);
                let t = self.b.ins().band(a, b2);
                let of = self.b.ins().icmp(IntCC::SignedLessThan, t, zero);
                (r, of)
            }
            (_, false) => self.umul128_overflow(x, y),
            (_, true) => {
                // 絶対値の積（符号なし）が、結果が負なら 2^127 を、非負なら 2^127 - 1 を超えれば溢れ
                let xneg = self.b.ins().icmp(IntCC::SignedLessThan, x, zero);
                let yneg = self.b.ins().icmp(IntCC::SignedLessThan, y, zero);
                let nx = self.b.ins().ineg(x);
                let ny = self.b.ins().ineg(y);
                let ax = self.b.ins().select(xneg, nx, x);
                let ay = self.b.ins().select(yneg, ny, y);
                let (up, uof) = self.umul128_overflow(ax, ay);
                let neg = self.b.ins().bxor(xneg, yneg);
                let lim = self.iconst(Prim::I128, 1u128 << 127);
                let o_neg = self.b.ins().icmp(IntCC::UnsignedGreaterThan, up, lim);
                let o_pos = self.b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, up, lim);
                let o = self.b.ins().select(neg, o_neg, o_pos);
                let of = self.b.ins().bor(uof, o);
                let r = self.b.ins().imul(x, y);
                (r, of)
            }
        }
    }

    fn checked(&mut self, op: BinOp, at: &Ty, a: &Operand, b: &Operand, dst: &PRef) {
        let p = self.layout(at).scalar.unwrap();
        let va = self.operand(a);
        let vb = self.operand(b);
        let x = self.scalar(va, p);
        let y = self.scalar(vb, p);
        let signed = Self::signed(at);
        let (r, of) = if p == Prim::I128 {
            // Cranelift は 128 ビットの *_overflow を持たないので、溢れを自分で求める
            self.checked128(op, signed, x, y)
        } else {
            match (op, signed) {
                (BinOp::Add, true) => self.b.ins().sadd_overflow(x, y),
                (BinOp::Add, false) => self.b.ins().uadd_overflow(x, y),
                (BinOp::Sub, true) => self.b.ins().ssub_overflow(x, y),
                (BinOp::Sub, false) => self.b.ins().usub_overflow(x, y),
                (_, true) => self.b.ins().smul_overflow(x, y),
                _ => self.b.ins().umul_overflow(x, y),
            }
        };
        let dl = self.layout(&dst.ty);
        let p0 = self.gep(dst.ptr, dl.fields[0]);
        self.store(r, p0, 0);
        let p1 = self.gep(dst.ptr, dl.fields[1]);
        self.store(of, p1, 0);
    }

    fn rvalue(&mut self, rv: &Rvalue, dst: &PRef) {
        match rv {
            Rvalue::Use(o) => {
                let v = self.operand(o);
                let t = dst.ty.clone();
                self.store_to(v, dst.ptr, &t);
            }
            Rvalue::Ref(_, p) | Rvalue::AddrOf(_, p) => {
                let r = self.place(p);
                self.store(r.ptr, dst.ptr, 0);
                if self.tcx().is_unsized(&r.ty) {
                    let m = r.meta.unwrap_or_else(|| self.b.ins().iconst(types::I64, 0));
                    self.store(m, dst.ptr, 8);
                }
            }
            Rvalue::BinOp(op, a, b) => {
                let at = self.operand_ty(a);
                let bt = self.operand_ty(b);
                let va = self.operand(a);
                let vb = self.operand(b);
                let r = self.binop(*op, &at, &bt, va, vb);
                if self.layout(&dst.ty).scalar.is_some() {
                    self.store(r, dst.ptr, 0);
                }
            }
            Rvalue::CheckedBinOp(op, a, b) => {
                let at = self.operand_ty(a);
                self.checked(*op, &at, a, b, dst);
            }
            Rvalue::UnOp(op, a) => {
                let at = self.operand_ty(a);
                let p = self.layout(&at).scalar.unwrap_or(Prim::I8);
                let v = self.operand(a);
                let x = self.scalar(v, p);
                let r = match (op, p) {
                    (UnOp::Neg, Prim::F32 | Prim::F64) => self.b.ins().fneg(x),
                    (UnOp::Neg, _) => self.b.ins().ineg(x),
                    (UnOp::Not, _) if matches!(at.kind(), TyKind::Bool) => self.b.ins().bxor_imm(x, 1),
                    (UnOp::Not, _) => self.b.ins().bnot(x),
                };
                self.store(r, dst.ptr, 0);
            }
            Rvalue::Cast(kind, o, t) => {
                let to = self.mono(t);
                self.cast(*kind, o, &to, dst);
            }
            Rvalue::Aggregate(kind, ops) => {
                let l = self.layout(&dst.ty);
                for (i, o) in ops.iter().enumerate() {
                    let ft = self.operand_ty(o);
                    let v = self.operand(o);
                    let off = match kind {
                        AggKind::Tuple => l.fields.get(i).copied().unwrap_or(0),
                        AggKind::Array(_) => l.stride * i as u64,
                        AggKind::Adt(_, vi, _) => self.g.lcx.field_offset(self.tcx(), &dst.ty, Some(*vi), i as u32),
                    };
                    let p = self.gep(dst.ptr, off);
                    self.store_to(v, p, &ft);
                }
                if let AggKind::Adt(ad, vi, _) = kind {
                    match &l.variants {
                        Variants::Tagged { tag, tag_offset, .. } => {
                            let dv = self.tcx().adt(*ad).discr_value(*vi);
                            let tv = self.iconst(*tag, dv as i128 as u128);
                            self.store(tv, dst.ptr, *tag_offset as i32);
                        }
                        Variants::NullPtr { null_variant, ptr_offset, ptr_size, .. } => {
                            if *vi == *null_variant {
                                let z = self.b.ins().iconst(clif_ty(Prim::niche(*ptr_size)), 0);
                                self.store(z, dst.ptr, *ptr_offset as i32);
                            }
                        }
                        Variants::Single => {}
                    }
                }
            }
            Rvalue::VtableLoad(o, idx) => {
                let v = self.operand(o);
                let vt = match v {
                    V::Mem(p) => self.load(Prim::Ptr, p, 8),
                    _ => self.b.ins().iconst(types::I64, 0),
                };
                let x = self.load(Prim::I64, vt, (*idx * 8) as i32);
                self.store(x, dst.ptr, 0);
            }
            Rvalue::Len(p) => {
                let r = self.place(p);
                let v = match (r.meta, r.ty.kind()) {
                    (_, TyKind::Array(_, Const::Val(n))) => self.b.ins().iconst(types::I64, *n as i64),
                    (Some(m), _) => m,
                    _ => self.b.ins().iconst(types::I64, 0),
                };
                self.store(v, dst.ptr, 0);
            }
            Rvalue::Discriminant(p) => {
                let r = self.place(p);
                let d = self.discr(&r);
                self.store(d, dst.ptr, 0);
            }
            Rvalue::InlineAsm(..) => {
                // Cranelift はインラインアセンブリを持たない：実行されたら停止する（カーネルは LLVM でビルドする）
                self.b.ins().trap(TrapCode::unwrap_user(3));
                let blk = self.b.create_block();
                self.b.switch_to_block(blk);
            }
            Rvalue::Repeat(o, n) => {
                let et = match dst.ty.kind() {
                    TyKind::Array(e, _) => e.clone(),
                    _ => return,
                };
                // 長さが型引数・関連定数の `[x; N]` は、単相化した型の長さを使う
                let n = &match dst.ty.kind() {
                    TyKind::Array(_, Const::Val(len)) => *len,
                    _ => *n,
                };
                let el = self.layout(&et);
                if el.is_zst() {
                    return;
                }
                let v = self.operand(o);
                let st = el.size.div_ceil(el.align.max(1)) * el.align.max(1);
                for i in 0..*n {
                    let p = self.gep(dst.ptr, i * st);
                    self.store_to(v, p, &et);
                }
            }
        }
    }

    fn cast(&mut self, kind: CastKind, o: &Operand, to: &Ty, dst: &PRef) {
        let from = self.operand_ty(o);
        let v = self.operand(o);
        match kind {
            CastKind::Unsize => {
                // dyn Sub → dyn Super：vtable を上位トレイトの欄から読んだものに替える
                if let Some(slot) = self.tcx().dyn_upcast_slot(&from, to) {
                    if let V::Mem(p) = v {
                        let data = self.load(Prim::Ptr, p, 0);
                        let vt = self.load(Prim::Ptr, p, 8);
                        let nvt = self.load(Prim::Ptr, vt, (slot * 8) as i32);
                        self.store(data, dst.ptr, 0);
                        self.store(nvt, dst.ptr, 8);
                    }
                    return;
                }
                let ptr = self.scalar(v, Prim::Ptr);
                // トレイトオブジェクトへ：vtable のアドレスを付ける
                if let Some((concrete, dyn_ty)) = self.tcx().dyn_unsize_pointees(&from, to) {
                    let vt = self.g.vtable_data(&concrete, &dyn_ty);
                    let a = self.data_addr(vt);
                    self.store(ptr, dst.ptr, 0);
                    self.store(a, dst.ptr, 8);
                    return;
                }
                // [N]T → []T（参照・生ポインタ・Box・Rc・Arc）
                let n = self.tcx().array_unsize_len(&from, to).unwrap_or(0);
                self.store(ptr, dst.ptr, 0);
                let nv = self.b.ins().iconst(types::I64, n as i64);
                self.store(nv, dst.ptr, 8);
                return;
            }
            CastKind::ReifyFnPtr => {
                if let TyKind::FnDef(d, s) = from.kind() {
                    let inst = self.tcx().reify_instance(*d, s);
                    let f = self.g.inst_func(&inst);
                    let fr = self.fref(f);
                    let a = self.b.ins().func_addr(types::I64, fr);
                    self.store(a, dst.ptr, 0);
                }
                return;
            }
            CastKind::RefToPtr => {
                self.store_to(v, dst.ptr, &from);
                return;
            }
            CastKind::Misc => {}
        }
        if let TyKind::Adt(..) = from.kind() {
            let ptr = match v {
                V::Mem(p) => p,
                V::Scalar(p, x) => {
                    let s = self.slot(p.size(), p.size());
                    self.store(x, s, 0);
                    s
                }
                V::Zst => {
                    let tp = self.layout(to).scalar.unwrap_or(Prim::I32);
                    let z = self.iconst(tp, 0);
                    self.store(z, dst.ptr, 0);
                    return;
                }
            };
            let tp = self.layout(to).scalar.unwrap_or(Prim::I32);
            // 判別値を明示した列挙型（§3.4.1）：タグの値そのもの
            if let (Some(_), TyKind::Adt(ad, _), Variants::Tagged { tag, tag_offset, .. }) = (self.explicit_discrs(&from), from.kind(), &self.layout(&from).variants) {
                let signed = self.tcx().adt(*ad).discr_signed();
                let raw = self.load(*tag, ptr, *tag_offset as i32);
                let r = self.int_conv(raw, *tag, tp, signed);
                self.store(r, dst.ptr, 0);
                return;
            }
            let d = self.discr(&PRef { ptr, meta: None, ty: from.clone(), variant: None });
            let r = self.int_conv(d, Prim::I32, tp, false);
            self.store(r, dst.ptr, 0);
            return;
        }
        let fl = self.layout(&from);
        let tl = self.layout(to);
        // 太いポインタ → 細いポインタ：データへのポインタだけを取る
        if fl.scalar.is_none() && tl.scalar == Some(Prim::Ptr) {
            let p = self.scalar(v, Prim::Ptr);
            self.store(p, dst.ptr, 0);
            return;
        }
        let (Some(fp), Some(tp)) = (fl.scalar, tl.scalar) else {
            self.store_to(v, dst.ptr, &from);
            return;
        };
        let x = self.scalar(v, fp);
        let ff = matches!(fp, Prim::F32 | Prim::F64);
        let tf = matches!(tp, Prim::F32 | Prim::F64);
        let r = match (ff, tf) {
            (false, false) => self.int_conv(x, fp, tp, Self::signed(&from)),
            (false, true) if fp == Prim::I128 => {
                let name = match (Self::signed(&from), tp) {
                    (true, Prim::F32) => "__floattisf",
                    (true, _) => "__floattidf",
                    (false, Prim::F32) => "__floatuntisf",
                    (false, _) => "__floatuntidf",
                };
                let f = self.g.rt_func(name, &[types::I128], Some(clif_ty(tp)));
                let fr = self.fref(f);
                let c = self.b.ins().call(fr, &[x]);
                self.b.inst_results(c)[0]
            }
            (false, true) => {
                if Self::signed(&from) {
                    self.b.ins().fcvt_from_sint(clif_ty(tp), x)
                } else {
                    self.b.ins().fcvt_from_uint(clif_ty(tp), x)
                }
            }
            (true, false) => {
                let signed = Self::signed(to);
                if matches!(tp, Prim::I8 | Prim::I16) {
                    // x64 の Cranelift は 8・16 ビットへの飽和変換を持たないため、
                    // 32 ビットへ飽和変換してから目的の型の範囲に切り詰める
                    let bits = if tp == Prim::I8 { 8 } else { 16 };
                    let w = if signed {
                        let v = self.b.ins().fcvt_to_sint_sat(types::I32, x);
                        let lo = self.b.ins().iconst(types::I32, -(1i64 << (bits - 1)));
                        let hi = self.b.ins().iconst(types::I32, (1i64 << (bits - 1)) - 1);
                        let v = self.b.ins().smax(v, lo);
                        self.b.ins().smin(v, hi)
                    } else {
                        let v = self.b.ins().fcvt_to_uint_sat(types::I32, x);
                        let hi = self.b.ins().iconst(types::I32, (1i64 << bits) - 1);
                        self.b.ins().umin(v, hi)
                    };
                    self.b.ins().ireduce(clif_ty(tp), w)
                } else if tp == Prim::I128 {
                    // 128 ビットへの飽和変換：範囲外と NaN をここで処理し、範囲内だけを libgcc に任せる
                    let xd = if fp == Prim::F32 { self.b.ins().fpromote(types::F64, x) } else { x };
                    let (lo_f, hi_f, lo_i, hi_i): (f64, f64, i128, i128) = if signed {
                        (-(2f64.powi(127)), 2f64.powi(127), i128::MIN, i128::MAX)
                    } else {
                        (0.0, 2f64.powi(128), 0, -1)
                    };
                    let name = if signed { "__fixdfti" } else { "__fixunsdfti" };
                    let lo_c = self.b.ins().f64const(lo_f);
                    let hi_c = self.b.ins().f64const(hi_f);
                    let zero = self.b.ins().f64const(0.0);
                    // 範囲内に収めてから変換し（上端は変換後に差し替える）、結果を選ぶ
                    let clamped = self.b.ins().fmax(xd, lo_c);
                    let clamped = self.b.ins().fmin(clamped, hi_c);
                    let is_nan = self.b.ins().fcmp(FloatCC::Unordered, xd, xd);
                    let safe = self.b.ins().select(is_nan, zero, clamped);
                    let too_big = self.b.ins().fcmp(FloatCC::GreaterThanOrEqual, xd, hi_c);
                    let too_small = self.b.ins().fcmp(FloatCC::LessThanOrEqual, xd, lo_c);
                    let safe = self.b.ins().select(too_big, zero, safe);
                    let f = self.g.rt_func(name, &[types::F64], Some(types::I128));
                    let fr = self.fref(f);
                    let c = self.b.ins().call(fr, &[safe]);
                    let v = self.b.inst_results(c)[0];
                    let lo_v = self.iconst(Prim::I128, (lo_i) as u128);
                    let hi_v = self.iconst(Prim::I128, (hi_i) as u128);
                    let zero_i = self.iconst(Prim::I128, (0) as u128);
                    let v = self.b.ins().select(too_small, lo_v, v);
                    let v = self.b.ins().select(too_big, hi_v, v);
                    self.b.ins().select(is_nan, zero_i, v)
                } else if signed {
                    self.b.ins().fcvt_to_sint_sat(clif_ty(tp), x)
                } else {
                    self.b.ins().fcvt_to_uint_sat(clif_ty(tp), x)
                }
            }
            (true, true) => {
                if fp == tp {
                    x
                } else if fp == Prim::F32 {
                    self.b.ins().fpromote(types::F64, x)
                } else {
                    self.b.ins().fdemote(types::F32, x)
                }
            }
        };
        self.store(r, dst.ptr, 0);
    }

    fn int_conv(&mut self, x: Value, fp: Prim, tp: Prim, signed: bool) -> Value {
        let (fs, ts) = (fp.size(), tp.size());
        if fs == ts {
            x
        } else if fs > ts {
            self.b.ins().ireduce(clif_ty(tp), x)
        } else if signed {
            self.b.ins().sextend(clif_ty(tp), x)
        } else {
            self.b.ins().uextend(clif_ty(tp), x)
        }
    }

    fn loc_args(&mut self, span: tsr_diag::Span) -> (Value, Value) {
        match self.body.caller_loc {
            Some(l) => {
                let fat = self.locals[l as usize];
                (self.load(Prim::Ptr, fat, 0), self.load(Prim::I64, fat, 8))
            }
            None => {
                let s = if span.is_dummy() {
                    "<unknown>".to_string()
                } else {
                    let f = self.tcx().sm.file(span.file);
                    let (l, c) = f.line_col(span.lo);
                    format!("{}:{}:{}", f.loc_path, l, c)
                };
                let id = self.g.data_bytes(s.as_bytes());
                let a = self.data_addr(id);
                let n = self.b.ins().iconst(types::I64, s.len() as i64);
                (a, n)
            }
        }
    }

    fn term(&mut self, t: &Terminator) {
        match &t.kind {
            TermKind::Goto(b) => {
                let bb = self.blocks[*b as usize];
                self.b.ins().jump(bb, &[]);
            }
            TermKind::SwitchInt { discr, targets, otherwise } => {
                let dt = self.operand_ty(discr);
                let p = self.layout(&dt).scalar.unwrap_or(Prim::I32);
                let v = self.operand(discr);
                let x = self.scalar(v, p);
                let mut sw = Switch::new();
                for (val, b) in targets {
                    sw.set_entry(*val & mask((p.size() * 8) as u32), self.blocks[*b as usize]);
                }
                let ob = self.blocks[*otherwise as usize];
                sw.emit(&mut self.b, x, ob);
            }
            TermKind::Return => {
                if let Some(ps) = self.cabi.as_ref().and_then(|a| abi_parts(&a.ret)) {
                    let p = self.locals[0];
                    let vs: Vec<Value> = ps.iter().map(|(t, off)| self.b.ins().load(*t, MemFlagsData::new(), p, *off)).collect();
                    self.b.ins().return_(&vs);
                } else if self.sret.is_some() {
                    self.b.ins().return_(&[]);
                } else {
                    let rt = self.local_tys[0].clone();
                    let l = self.layout(&rt);
                    match l.scalar {
                        Some(p) if !rt.is_never() => {
                            let v = self.load(p, self.locals[0], 0);
                            self.b.ins().return_(&[v]);
                        }
                        _ => {
                            self.b.ins().return_(&[]);
                        }
                    }
                }
            }
            TermKind::Unreachable => {
                self.b.ins().trap(TrapCode::unwrap_user(1));
            }
            TermKind::Drop { place, target } => {
                let r = self.place(place);
                if self.tcx().may_need_drop(&r.ty) {
                    let f = self.g.glue_func(&r.ty);
                    let fr = self.fref(f);
                    self.b.ins().call(fr, &[r.ptr]);
                }
                let bb = self.blocks[*target as usize];
                self.b.ins().jump(bb, &[]);
            }
            TermKind::Assert { cond, expected, msg, target } => {
                let v = self.operand(cond);
                let x = self.scalar(v, Prim::I8);
                let fail = self.b.create_block();
                let ok = self.blocks[*target as usize];
                if *expected {
                    self.b.ins().brif(x, ok, &[], fail, &[]);
                } else {
                    self.b.ins().brif(x, fail, &[], ok, &[]);
                }
                self.b.switch_to_block(fail);
                self.b.set_cold_block(fail);
                let (lp, ll) = self.loc_args(t.span);
                match msg {
                    AssertMsg::Bounds { len, index } => {
                        let lv = self.operand(len);
                        let iv = self.operand(index);
                        let l = self.scalar(lv, Prim::I64);
                        let i = self.scalar(iv, Prim::I64);
                        let f = self.g.rt_func("tsr_panic_bounds", &[types::I64; 4], None);
                        let fr = self.fref(f);
                        self.b.ins().call(fr, &[i, l, lp, ll]);
                    }
                    other => {
                        let m = match other {
                            AssertMsg::Overflow(BinOp::Add) => "attempt to add with overflow",
                            AssertMsg::Overflow(BinOp::Sub) => "attempt to subtract with overflow",
                            AssertMsg::Overflow(BinOp::Mul) => "attempt to multiply with overflow",
                            AssertMsg::Overflow(BinOp::Div) => "attempt to divide with overflow",
                            AssertMsg::Overflow(BinOp::Shl) => "attempt to shift left with overflow",
                            AssertMsg::Overflow(BinOp::Shr) => "attempt to shift right with overflow",
                            AssertMsg::Overflow(_) => "arithmetic overflow",
                            AssertMsg::NegOverflow => "attempt to negate with overflow",
                            AssertMsg::DivZero => "attempt to divide by zero",
                            AssertMsg::RemZero => "attempt to calculate the remainder with a divisor of zero",
                            AssertMsg::Bounds { .. } => unreachable!(),
                        };
                        let id = self.g.data_bytes(m.as_bytes());
                        let mp = self.data_addr(id);
                        let ml = self.b.ins().iconst(types::I64, m.len() as i64);
                        let f = self.g.rt_func("tsr_panic_msg", &[types::I64; 4], None);
                        let fr = self.fref(f);
                        self.b.ins().call(fr, &[mp, ml, lp, ll]);
                    }
                }
                self.b.ins().trap(TrapCode::unwrap_user(1));
            }
            TermKind::Call { func, args, dest, target } => self.call(func, args, dest, *target),
        }
    }

    fn pass_arg(&mut self, o: &Operand, c_abi: bool) -> Option<Value> {
        let t = self.operand_ty(o);
        let l = self.layout(&t);
        if l.is_zst() || t.is_never() {
            return None;
        }
        if let Some(p) = l.scalar {
            let v = self.operand(o);
            let _ = c_abi;
            return Some(self.scalar(v, p));
        }
        match o {
            Operand::Move(p) => {
                let r = self.place(p);
                Some(r.ptr)
            }
            _ => {
                let v = self.operand(o);
                let tmp = self.slot(l.size, l.align);
                self.store_to(v, tmp, &t);
                Some(tmp)
            }
        }
    }

    /// 引数を並べる。C の呼出し規約では、レジスタで渡す構造体を 16 バイトの領域に写して 8 バイトずつ読む
    fn push_args(&mut self, args: &[Operand], cabi: Option<&FnAbi>, c_abi: bool, argv: &mut Vec<Value>) {
        let cargs = cabi.map(|c| self.g.c_args(c)).unwrap_or_default();
        for (i, a) in args.iter().enumerate() {
            let ca = cargs.get(i).cloned().unwrap_or_default();
            for t in &ca.pads {
                // 残りのレジスタを使い切るダミーの値
                let v = if *t == types::F64 { self.b.ins().f64const(0.0) } else { self.b.ins().iconst(types::I64, 0) };
                argv.push(v);
            }
            if let Some(ps) = &ca.parts {
                let t = self.operand_ty(a);
                let l = self.layout(&t);
                let src = self.pass_arg(a, c_abi).unwrap();
                let extent = ps.iter().map(|(t, o)| *o as u64 + t.bytes() as u64).max().unwrap_or(0);
                let tmp = self.slot(l.size.max(extent).max(16), l.align.max(8));
                self.memcpy(tmp, src, l.size);
                for (ty, off) in ps {
                    let v = self.b.ins().load(*ty, MemFlagsData::new(), tmp, *off);
                    argv.push(v);
                }
            } else if let Some(ArgAbi::Indirect) = cabi.map(|c| &c.args[i]) {
                // 呼ばれた側が書き換えてよい複製へのポインタを渡す（AArch64 の 16 バイトを超える構造体）
                let t = self.operand_ty(a);
                let l = self.layout(&t);
                let src = self.pass_arg(a, c_abi).unwrap();
                let tmp = self.slot(l.size.max(1), l.align.max(8));
                self.memcpy(tmp, src, l.size);
                argv.push(tmp);
            } else if let Some(v) = self.pass_arg(a, c_abi) {
                argv.push(v);
            }
        }
    }

    fn call(&mut self, func: &Operand, args: &[Operand], dest: &Place, target: Option<BB>) {
        let fty = self.operand_ty(func);
        let dst = self.place(dest);
        // 呼び出す関数が戻らない（`-> !`）なら、行き先の型が構造体でも sret にしない（宣言の ABI に合わせる）
        let callee_never = match fty.kind() {
            TyKind::FnDef(d, _) => self.tcx().fn_sig(*d).output.is_never(),
            TyKind::FnPtr(sig) => sig.output.is_never(),
            _ => false,
        };
        let ret_ty = if callee_never { Ty::new(TyKind::Never) } else { dst.ty.clone() };
        let rl = self.layout(&ret_ty);
        // C の呼出し規約：実引数の型で分類する（可変長引数の部分も同じ規則）
        let is_c = match fty.kind() {
            TyKind::FnDef(d, _) => crate::cabi::item_is_c(self.tcx(), *d) && !self.tcx().fn_sig(*d).is_intrinsic,
            TyKind::FnPtr(s) => s.abi_c,
            _ => false,
        };
        let cabi = if is_c {
            let tys: Vec<Ty> = args.iter().map(|a| self.operand_ty(a)).collect();
            Some(crate::cabi::fn_abi(self.tcx(), &self.g.lcx, &tys, &ret_ty))
        } else {
            None
        };
        let sret = match &cabi {
            Some(a) => a.sret(),
            None => !ret_ty.is_never() && !rl.is_zst() && rl.scalar.is_none(),
        };
        let overlaps = args.iter().any(|a| a.place().map(|p| p.local == dest.local).unwrap_or(false));
        let call_inst = match fty.kind() {
            TyKind::FnDef(d, s) => {
                let inst = self.tcx().resolve_instance(*d, s);
                if let InstKind::Intrinsic(d) = &inst.kind {
                    let name = self.tcx().def(*d).name.clone();
                    self.intrinsic(&name, &inst.substs, args, &dst);
                    self.after_call(target);
                    return;
                }
                let c_abi = self.g.is_extern_c(&inst);
                let mut argv = vec![];
                let sret_ptr = if sret {
                    let p = if overlaps { self.slot(rl.size, rl.align) } else { dst.ptr };
                    argv.push(p);
                    Some(p)
                } else {
                    None
                };
                self.push_args(args, cabi.as_ref(), c_abi, &mut argv);
                let f = self.g.inst_func(&inst);
                let fr = self.fref(f);
                let variadic = matches!(&inst.kind, InstKind::Item(d) if self.tcx().fn_sigs.get(d).map(|s| s.variadic).unwrap_or(false));
                let c = if variadic {
                    // 可変長引数：実際の引数の型に合わせたシグネチャで間接呼出し
                    let tys: Vec<Ty> = args.iter().map(|a| self.operand_ty(a)).collect();
                    let InstKind::Item(d) = &inst.kind else { unreachable!() };
                    let out = self.mono(&self.tcx().fn_sig(*d).output);
                    let (sig, _) = self.g.make_sig(&tys, &out, true);
                    let sr = self.b.import_signature(sig);
                    let fp = self.b.ins().func_addr(types::I64, fr);
                    self.b.ins().call_indirect(sr, fp, &argv)
                } else {
                    self.b.ins().call(fr, &argv)
                };
                (c, sret_ptr)
            }
            _ => {
                let fv = self.operand(func);
                let fp = self.scalar(fv, Prim::Ptr);
                let (ins, out) = match fty.kind() {
                    TyKind::FnPtr(s) => (s.inputs.clone(), s.output.clone()),
                    _ => (vec![], Ty::unit()),
                };
                let (sig, _) = self.g.make_sig(&ins, &out, is_c);
                let mut argv = vec![];
                let sret_ptr = if sret {
                    let p = if overlaps { self.slot(rl.size, rl.align) } else { dst.ptr };
                    argv.push(p);
                    Some(p)
                } else {
                    None
                };
                self.push_args(args, cabi.as_ref(), is_c, &mut argv);
                let sr = self.b.import_signature(sig);
                (self.b.ins().call_indirect(sr, fp, &argv), sret_ptr)
            }
        };
        let (c, sret_ptr) = call_inst;
        if let Some(ps) = cabi.as_ref().and_then(|a| abi_parts(&a.ret)) {
            // レジスタで返った構造体を値ごとに書き、大きさの分だけ写す
            let rs: Vec<Value> = self.b.inst_results(c).to_vec();
            let extent = ps.iter().map(|(t, o)| *o as u64 + t.bytes() as u64).max().unwrap_or(0);
            let tmp = self.slot(rl.size.max(extent).max(16), rl.align.max(8));
            for (r, (_, off)) in rs.into_iter().zip(ps) {
                self.store(r, tmp, off);
            }
            self.memcpy(dst.ptr, tmp, rl.size);
        } else if !sret && !ret_ty.is_never() && !rl.is_zst() {
            let r = self.b.inst_results(c).first().copied();
            if let Some(r) = r {
                self.store(r, dst.ptr, 0);
            }
        }
        if let (Some(p), true) = (sret_ptr, overlaps) {
            self.memcpy(dst.ptr, p, rl.size);
        }
        self.after_call(target);
    }

    fn after_call(&mut self, target: Option<BB>) {
        match target {
            Some(b) => {
                let bb = self.blocks[b as usize];
                self.b.ins().jump(bb, &[]);
            }
            None => {
                self.b.ins().trap(TrapCode::unwrap_user(1));
            }
        }
    }

    fn intrinsic(&mut self, name: &str, substs: &Substs, args: &[Operand], dst: &PRef) {
        let ty0 = substs.iter().find_map(|a| if let GenericArg::Ty(t) = a { Some(t.clone()) } else { None }).unwrap_or_else(Ty::error);
        let dl = self.layout(&dst.ty);
        match name {
            // トレイトオブジェクトの場合は単相化で vtable の読み出しに置き換えている
            "size_of_val" | "align_of_val" => {
                let (elem, is_slice) = match ty0.kind() {
                    TyKind::Slice(e) => (e.clone(), true),
                    TyKind::Str => (Ty::int(IntTy::U8), true),
                    _ => (ty0.clone(), false),
                };
                let l = self.layout(&elem);
                let v = if name == "align_of_val" {
                    self.b.ins().iconst(types::I64, l.align.max(1) as i64)
                } else if is_slice {
                    let a = self.operand(&args[0]);
                    let m = match a {
                        V::Mem(p) => self.load(Prim::I64, p, 8),
                        _ => self.b.ins().iconst(types::I64, 0),
                    };
                    let stride = l.size.div_ceil(l.align.max(1)) * l.align.max(1);
                    self.b.ins().imul_imm(m, stride as i64)
                } else {
                    self.b.ins().iconst(types::I64, l.size as i64)
                };
                self.store(v, dst.ptr, 0);
            }
            "size_of" | "align_of" => {
                let l = self.layout(&ty0);
                let v = self.b.ins().iconst(types::I64, if name == "size_of" { l.size } else { l.align } as i64);
                self.store(v, dst.ptr, 0);
            }
            "needs_drop" => {
                let nd = self.tcx().may_need_drop(&ty0) as i64;
                let v = self.b.ins().iconst(types::I8, nd);
                self.store(v, dst.ptr, 0);
            }
            "type_id" => {
                let v = self.tcx().type_id_of(&ty0);
                let c = self.iconst(Prim::I128, v);
                self.store(c, dst.ptr, 0);
            }
            "type_name" => {
                let s = self.tcx().ty_str(&ty0);
                let id = self.g.data_bytes(s.as_bytes());
                let a = self.data_addr(id);
                self.store(a, dst.ptr, 0);
                let n = self.b.ins().iconst(types::I64, s.len() as i64);
                self.store(n, dst.ptr, 8);
            }
            "drop_in_place" if self.tcx().drop_slice_instance(&ty0).is_some() => {
                // スライス：(先頭, 長さ) を std の drop_slice に渡して要素を順に drop する
                let inst = self.tcx().drop_slice_instance(&ty0).unwrap();
                if let V::Mem(fp) = self.operand(&args[0]) {
                    let p = self.load(Prim::Ptr, fp, 0);
                    let n = self.load(Prim::I64, fp, 8);
                    let f = self.g.inst_func(&inst);
                    let fr = self.fref(f);
                    self.b.ins().call(fr, &[p, n]);
                }
            }
            "drop_in_place" => {
                if self.tcx().may_need_drop(&ty0) {
                    let v = self.operand(&args[0]);
                    let p = self.scalar(v, Prim::Ptr);
                    let f = self.g.glue_func(&ty0);
                    let fr = self.fref(f);
                    self.b.ins().call(fr, &[p]);
                }
            }
            "ptr_read" => {
                let v = self.operand(&args[0]);
                let p = self.scalar(v, Prim::Ptr);
                let l = self.layout(&ty0);
                match l.scalar {
                    Some(sp) => {
                        let x = self.load(sp, p, 0);
                        self.store(x, dst.ptr, 0);
                    }
                    None => self.memcpy(dst.ptr, p, l.size),
                }
            }
            "ptr_write" => {
                let pv = self.operand(&args[0]);
                let p = self.scalar(pv, Prim::Ptr);
                let v = self.operand(&args[1]);
                self.store_to(v, p, &ty0);
            }
            "ptr_offset" | "ptr_offset_mut" => {
                let pv = self.operand(&args[0]);
                let p = self.scalar(pv, Prim::Ptr);
                let nv = self.operand(&args[1]);
                let n = self.scalar(nv, Prim::I64);
                let sz = self.layout(&ty0).size;
                let off = self.b.ins().imul_imm(n, sz as i64);
                let r = self.b.ins().iadd(p, off);
                self.store(r, dst.ptr, 0);
            }
            "copy_nonoverlapping" | "copy" => {
                let sv = self.operand(&args[0]);
                let s = self.scalar(sv, Prim::Ptr);
                let dv = self.operand(&args[1]);
                let d = self.scalar(dv, Prim::Ptr);
                let nv = self.operand(&args[2]);
                let n = self.scalar(nv, Prim::I64);
                let sz = self.layout(&ty0).size;
                let bytes = self.b.ins().imul_imm(n, sz as i64);
                let cfg = self.g.module.target_config();
                self.b.call_memmove(cfg, d, s, bytes);
            }
            "slice_from_raw_parts" | "slice_from_raw_parts_mut" => {
                let pv = self.operand(&args[0]);
                let p = self.scalar(pv, Prim::Ptr);
                let nv = self.operand(&args[1]);
                let n = self.scalar(nv, Prim::I64);
                self.store(p, dst.ptr, 0);
                self.store(n, dst.ptr, 8);
            }
            "slice_len" | "slice_ptr" | "slice_ptr_mut" => {
                let V::Mem(fat) = self.operand(&args[0]) else { return };
                let v = if name == "slice_len" { self.load(Prim::I64, fat, 8) } else { self.load(Prim::Ptr, fat, 0) };
                self.store(v, dst.ptr, 0);
            }
            "str_from_utf8_unchecked" | "str_as_bytes" | "str_from_utf8_unchecked_mut" | "str_as_bytes_mut" | "transmute" | "black_box" => {
                let at = self.operand_ty(&args[0]);
                let v = self.operand(&args[0]);
                match v {
                    V::Scalar(_, x) => {
                        let s = self.slot(16, 8);
                        self.store(x, s, 0);
                        self.memcpy(dst.ptr, s, dl.size);
                    }
                    V::Mem(src) => {
                        let n = dl.size.min(self.layout(&at).size);
                        self.memcpy(dst.ptr, src, n);
                    }
                    V::Zst => {}
                }
            }
            "forget" => {}
            // 書き込み先（dst）を何もしないまま残す
            "uninit" => {}
            "abort" => {
                let f = self.g.rt_func("tsr_abort", &[], None);
                let fr = self.fref(f);
                self.b.ins().call(fr, &[]);
            }
            "is_comptime" => {
                let z = self.b.ins().iconst(types::I8, 0);
                self.store(z, dst.ptr, 0);
            }
            "wrapping_add" | "wrapping_sub" | "wrapping_mul" => {
                let op = if name == "wrapping_add" { BinOp::Add } else if name == "wrapping_sub" { BinOp::Sub } else { BinOp::Mul };
                let at = self.operand_ty(&args[0]);
                let a = self.operand(&args[0]);
                let b = self.operand(&args[1]);
                let r = self.binop(op, &at, &at, a, b);
                self.store(r, dst.ptr, 0);
            }
            "add_with_overflow" | "sub_with_overflow" | "mul_with_overflow" => {
                let op = if name.starts_with("add") { BinOp::Add } else if name.starts_with("sub") { BinOp::Sub } else { BinOp::Mul };
                let at = self.operand_ty(&args[0]);
                self.checked(op, &at, &args[0], &args[1], dst);
            }
            "sqrt_f64" | "floor_f64" => {
                let v = self.operand(&args[0]);
                let x = self.scalar(v, Prim::F64);
                let r = if name == "sqrt_f64" { self.b.ins().sqrt(x) } else { self.b.ins().floor(x) };
                self.store(r, dst.ptr, 0);
            }
            "type_info" => {
                if let Some(cv) = crate::interp::type_info_value(self.tcx(), &self.g.lcx, &ty0) {
                    let t = dst.ty.clone();
                    let v = self.const_value(&cv.alloc, &t);
                    self.store_to(v, dst.ptr, &t);
                }
            }
            "volatile_load" | "atomic_load" => {
                let v = self.operand(&args[0]);
                let p = self.scalar(v, Prim::Ptr);
                let sp = self.layout(&ty0).scalar.unwrap_or(Prim::I64);
                let x = if name == "atomic_load" && sp != Prim::I128 {
                    self.b.ins().atomic_load(clif_ty(sp), MemFlagsData::trusted(), p)
                } else {
                    self.load(sp, p, 0)
                };
                self.store(x, dst.ptr, 0);
            }
            "volatile_store" | "atomic_store" => {
                let pv = self.operand(&args[0]);
                let p = self.scalar(pv, Prim::Ptr);
                let sp = self.layout(&ty0).scalar.unwrap_or(Prim::I64);
                let vv = self.operand(&args[1]);
                let v = self.scalar(vv, sp);
                if name == "atomic_store" {
                    self.b.ins().atomic_store(MemFlagsData::trusted(), v, p);
                } else {
                    self.store(v, p, 0);
                }
            }
            "atomic_swap" | "atomic_fetch_add" | "atomic_fetch_sub" | "atomic_fetch_and" | "atomic_fetch_or" | "atomic_fetch_xor" => {
                use cranelift_codegen::ir::AtomicRmwOp as A;
                let op = match name {
                    "atomic_swap" => A::Xchg,
                    "atomic_fetch_add" => A::Add,
                    "atomic_fetch_sub" => A::Sub,
                    "atomic_fetch_and" => A::And,
                    "atomic_fetch_or" => A::Or,
                    _ => A::Xor,
                };
                let pv = self.operand(&args[0]);
                let p = self.scalar(pv, Prim::Ptr);
                let sp = self.layout(&ty0).scalar.unwrap_or(Prim::I64);
                let vv = self.operand(&args[1]);
                let v = self.scalar(vv, sp);
                let x = self.b.ins().atomic_rmw(clif_ty(sp), MemFlagsData::trusted(), op, p, v);
                self.store(x, dst.ptr, 0);
            }
            "atomic_cas" => {
                let pv = self.operand(&args[0]);
                let p = self.scalar(pv, Prim::Ptr);
                let sp = self.layout(&ty0).scalar.unwrap_or(Prim::I64);
                let ov = self.operand(&args[1]);
                let o = self.scalar(ov, sp);
                let nv = self.operand(&args[2]);
                let n = self.scalar(nv, sp);
                let x = self.b.ins().atomic_cas(MemFlagsData::trusted(), p, o, n);
                self.store(x, dst.ptr, 0);
            }
            "fence" => {
                self.b.ins().fence();
            }
            other => self.g.errors.push(format!("unknown intrinsic `{}`", other)),
        }
    }
}

/// オブジェクトファイルを生成する
/// `cache` を渡すと、前回のビルドと IR が同じ関数はコンパイルせずに機械語を使い回す（増分コンパイル）
pub fn emit_object(tcx: &Tcx, kind: crate::BuildKind, cache: Option<&mut crate::incr::CodeCache>) -> Result<Vec<u8>, String> {
    let mut g = ClifGen::new(tcx)?;
    let mut roots = vec![];
    let mut main = None;
    let mut report = None;
    let mut tests = vec![];
    match kind {
        crate::BuildKind::Freestanding => return Err("freestanding builds use the LLVM backend".into()),
        crate::BuildKind::Bin => {
            let m = crate::find_main(tcx).ok_or("no `main` function found in the package root")?;
            let mi = Instance::item(m, empty_substs());
            roots.push(mi.clone());
            if let TyKind::Adt(d, s) = tcx.fn_sig(m).output.kind() {
                if tcx.is_lang(*d, "Result") {
                    let ri = Instance::item(tcx.lang_item("report_main_error"), vec![s[1].clone()].into());
                    roots.push(ri.clone());
                    report = Some(ri);
                }
            }
            main = Some(mi);
        }
        crate::BuildKind::Test => {
            for t in &tcx.test_fns {
                if tcx.is_root_def(*t) {
                    let i = Instance::item(*t, empty_substs());
                    roots.push(i.clone());
                    tests.push(i);
                }
            }
        }
    }
    let items = crate::mono::collect(tcx, roots);
    // `std = "alloc"` の実行ファイル：OS を使う関数の呼出しを拒否する（§12.2）
    if main.is_some() && crate::root_layer(tcx) < crate::ctx::StdLayer::Full {
        crate::check_root_layer(tcx, &items, crate::root_layer(tcx));
        if tcx.diags.has_errors() {
            return Err(String::new());
        }
    }
    for f in &items.fns {
        g.gen_instance(f);
    }
    for t in &items.drop_glues {
        g.glue_func(t);
    }
    g.gen_entry(main.as_ref(), report.as_ref(), &tests);
    g.finish_glues();
    g.compile_pending(cache);
    if let Some(e) = g.unsupported.borrow().clone() {
        return Err(e);
    }
    if !g.errors.is_empty() || tcx.diags.has_errors() {
        return Err(g.errors.join("\n"));
    }
    let dbg_funcs = std::mem::take(&mut g.dbg_funcs);
    let lcx = std::mem::take(&mut g.lcx);
    let mut product = g.module.finish();
    if !dbg_funcs.is_empty() {
        let funcs: Vec<_> = dbg_funcs.into_iter().map(|(fid, size, d, c)| (product.function_symbol(fid), size, d, c)).collect();
        crate::dwarf_clif::emit(tcx, &lcx, &mut product.object, &funcs)?;
    }
    product.emit().map_err(|e| e.to_string())
}
