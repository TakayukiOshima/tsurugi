//! LLVM IR（テキスト形式）を生成する（詳細設計書 10.3）。
//! 局所変数はすべて alloca に置き、最適化（mem2reg・SROA）は LLVM に任せる。

use crate::cabi::{ArgAbi, FnAbi, Reg};
use crate::ctx::*;
use crate::interp::{ConstAlloc, ConstValue};
use crate::layout::{Layout, LayoutCx, Prim, Variants};
use crate::mir::*;
use crate::mono::{mono_ty, InstKind, Instance};
use crate::mir_build::mask;
use crate::ty::*;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::rc::Rc;
use tsr_syntax::ast::BinOp;

#[derive(Clone, Debug)]
enum V {
    Scalar(Prim, String),
    Mem(String),
    Zst,
}

#[derive(Clone, Debug)]
struct PRef {
    ptr: String,
    meta: Option<String>,
    ty: Ty,
    variant: Option<u32>,
}

pub struct LlvmGen<'a> {
    pub tcx: &'a Tcx,
    pub lcx: LayoutCx,
    globals: String,
    fns: String,
    decls: HashSet<String>,
    decl_text: String,
    str_cache: HashMap<Vec<u8>, String>,
    nglobal: u32,
    const_cache: HashMap<*const ConstAlloc, String>,
    static_cache: HashMap<DefId, String>,
    pub errors: Vec<String>,
    glue_needed: HashSet<Ty>,
    defined: HashSet<String>,
    vtables: HashMap<(Ty, Ty), String>,
    /// DWARF デバッグ情報（デバッグビルドのみ。debuginfo.rs）
    dbg: Option<crate::debuginfo::DebugInfo>,
}

fn llvm_bytes(b: &[u8]) -> String {
    let mut s = String::from("c\"");
    for &c in b {
        if (32..127).contains(&c) && c != b'"' && c != b'\\' {
            s.push(c as char);
        } else {
            let _ = write!(s, "\\{:02X}", c);
        }
    }
    s.push('"');
    s
}

fn int_lit(v: u128, bits: u32) -> String {
    let v = v & mask(bits);
    // 符号付き10進で表す
    if bits < 128 && v >> (bits - 1) & 1 == 1 {
        let neg = (v as i128) - (1i128 << bits);
        neg.to_string()
    } else if bits == 128 {
        (v as i128).to_string()
    } else {
        v.to_string()
    }
}

fn float_lit(v: f64, f32: bool) -> String {
    let v = if f32 { v as f32 as f64 } else { v };
    format!("0x{:016X}", v.to_bits())
}

fn prim_bits(p: Prim) -> u32 {
    (p.size() * 8) as u32
}

impl<'a> LlvmGen<'a> {
    pub fn new(tcx: &'a Tcx) -> Self {
        LlvmGen {
            tcx,
            lcx: LayoutCx::default(),
            globals: String::new(),
            fns: String::new(),
            decls: HashSet::new(),
            decl_text: String::new(),
            str_cache: HashMap::new(),
            nglobal: 0,
            const_cache: HashMap::new(),
            static_cache: HashMap::new(),
            errors: vec![],
            glue_needed: HashSet::new(),
            vtables: HashMap::new(),
            defined: HashSet::new(),
            dbg: if tcx.opts.debuginfo() {
                Some({
                    let mut d = crate::debuginfo::DebugInfo::default();
                    d.optimized = tcx.opts.release;
                    d.codeview = tcx.opts.target_triple.contains("windows");
                    d
                })
            } else {
                None
            },
        }
    }

    fn layout(&self, t: &Ty) -> Rc<Layout> {
        self.lcx.of(self.tcx, t)
    }

    fn declare(&mut self, s: &str) {
        if self.decls.insert(s.to_string()) {
            self.decl_text.push_str(s);
            self.decl_text.push('\n');
        }
    }

    pub fn str_global(&mut self, b: &[u8]) -> String {
        if let Some(g) = self.str_cache.get(b) {
            return g.clone();
        }
        let name = format!("@.str.{}", self.nglobal);
        self.nglobal += 1;
        let _ = writeln!(self.globals, "{} = private unnamed_addr constant [{} x i8] {}, align 1", name, b.len(), llvm_bytes(b));
        self.str_cache.insert(b.to_vec(), name.clone());
        name
    }

    /// static 項目のグローバル変数（書込み可能）。初期値はコンパイル時に評価する
    pub fn static_global(&mut self, d: DefId) -> String {
        if let Some(g) = self.static_cache.get(&d) {
            return g.clone();
        }
        let def = self.tcx.def(d);
        let name = format!("@\"{}\"", self.tcx.static_sym(d));
        self.static_cache.insert(d, name.clone());
        let a = match crate::interp::eval_const_item(self.tcx, d, &empty_substs()) {
            Ok(cv) => cv.alloc.clone(),
            Err(()) => {
                self.errors.push(format!("failed to evaluate the initializer of static `{}`", def.name));
                Rc::new(ConstAlloc::plain(vec![0], vec![], 1))
            }
        };
        let align = a.align.max(def.attr_int("align").unwrap_or(1) as u64).max(1);
        let linkage = if def.has_attr("export") { "dso_local global" } else { "internal global" };
        let section = def.attr_str("section").map(|s| format!(", section \"{}\"", s)).unwrap_or_default();
        if a.relocs.is_empty() && a.fn_relocs.is_empty() && a.bytes.iter().all(|b| *b == 0) {
            let _ = writeln!(self.globals, "{} = {} [{} x i8] zeroinitializer{}, align {}", name, linkage, a.bytes.len().max(1), section, align);
        } else {
            let (tys, parts) = self.const_parts(&a);
            let _ = writeln!(self.globals, "{} = {} <{{ {} }}> <{{ {} }}>{}, align {}", name, linkage, tys.join(", "), parts.join(", "), section, align);
        }
        name
    }

    /// 評価済み定数の領域をグローバル変数として出力する
    /// 具体型 concrete を dyn_ty として使うときの vtable（配置は dynobj.rs）
    fn vtable_global(&mut self, concrete: &Ty, dyn_ty: &Ty) -> String {
        let key = (concrete.clone(), dyn_ty.clone());
        if let Some(g) = self.vtables.get(&key) {
            return g.clone();
        }
        let name = format!("@.vtable.{}", self.nglobal);
        self.nglobal += 1;
        self.vtables.insert(key, name.clone());
        let l = self.layout(concrete);
        self.glue_needed.insert(concrete.clone());
        let glue = self.fn_sym(&Instance { kind: InstKind::DropGlue(concrete.clone()), substs: empty_substs() });
        let mut tys = vec!["ptr".to_string(), "i64".into(), "i64".into()];
        let mut vals = vec![format!("ptr {}", glue), format!("i64 {}", l.size), format!("i64 {}", l.align.max(1))];
        for m in self.tcx.vtable_methods(concrete, dyn_ty) {
            tys.push("ptr".into());
            vals.push(format!("ptr {}", self.fn_sym(&m)));
        }
        for sup in self.tcx.vtable_supers(concrete, dyn_ty) {
            let g = self.vtable_global(concrete, &sup);
            tys.push("ptr".into());
            vals.push(format!("ptr {}", g));
        }
        let _ = writeln!(self.globals, "{} = private unnamed_addr constant <{{ {} }}> <{{ {} }}>, align 8", name, tys.join(", "), vals.join(", "));
        name
    }

    fn const_global(&mut self, a: &Rc<ConstAlloc>) -> String {
        let key = Rc::as_ptr(a);
        if let Some(g) = self.const_cache.get(&key) {
            return g.clone();
        }
        let name = format!("@.const.{}", self.nglobal);
        self.nglobal += 1;
        self.const_cache.insert(key, name.clone());
        let (tys, parts) = self.const_parts(a);
        let _ = writeln!(
            self.globals,
            "{} = private unnamed_addr constant <{{ {} }}> <{{ {} }}>, align {}",
            name,
            tys.join(", "),
            parts.join(", "),
            a.align.max(1)
        );
        name
    }

    fn const_parts(&mut self, a: &Rc<ConstAlloc>) -> (Vec<String>, Vec<String>) {
        // 再配置（ポインタ）の位置で区切って構造体として出力する
        let mut parts: Vec<String> = vec![];
        let mut tys: Vec<String> = vec![];
        let mut pos = 0usize;
        // データへの再配置と関数への再配置を、位置の順に出す
        let mut relocs: Vec<(u64, Option<(Rc<ConstAlloc>, u64)>, Option<crate::mono::Instance>)> =
            a.relocs.iter().map(|(o, t, x)| (*o, Some((t.clone(), *x)), None)).collect();
        relocs.extend(a.fn_relocs.iter().map(|(o, i)| (*o, None, Some(i.clone()))));
        relocs.sort_by_key(|r| r.0);
        for (off, data, func) in relocs {
            let off = off as usize;
            if off > pos {
                tys.push(format!("[{} x i8]", off - pos));
                parts.push(format!("[{} x i8] {}", off - pos, llvm_bytes(&a.bytes[pos..off])));
            }
            tys.push("ptr".into());
            match (data, func) {
                (Some((target, toff)), _) => {
                    let tg = self.const_global(&target);
                    if toff == 0 {
                        parts.push(format!("ptr {}", tg));
                    } else {
                        parts.push(format!("ptr getelementptr (i8, ptr {}, i64 {})", tg, toff));
                    }
                }
                (None, Some(inst)) => {
                    let sym = self.fn_sym(&inst);
                    parts.push(format!("ptr {}", sym));
                }
                (None, None) => parts.push("ptr null".into()),
            }
            pos = off + 8;
        }
        if pos < a.bytes.len() {
            tys.push(format!("[{} x i8]", a.bytes.len() - pos));
            parts.push(format!("[{} x i8] {}", a.bytes.len() - pos, llvm_bytes(&a.bytes[pos..])));
        }
        (tys, parts)
    }

    /// フリースタンディングの出力か（C ランタイムなし）
    pub fn bare(&self) -> bool {
        self.tcx.opts.freestanding && !self.tcx.opts.test_mode
    }

    pub fn fn_sym(&self, inst: &Instance) -> String {
        if let InstKind::Item(d) = &inst.kind {
            let def = self.tcx.def(*d);
            let sig = self.tcx.fn_sigs.get(d);
            if let Some(s) = sig {
                if s.abi_c && (!s.has_body || def.has_attr("export")) {
                    return format!("@{}", def.name);
                }
            }
        }
        format!("@\"{}\"", self.tcx.instance_name(inst))
    }

    fn is_extern_c(&self, inst: &Instance) -> bool {
        if let InstKind::Item(d) = &inst.kind {
            if let Some(s) = self.tcx.fn_sigs.get(d) {
                return s.abi_c && !s.has_body;
            }
        }
        false
    }

    /// 関数の引数・戻り値の渡し方
    fn abi_param(&self, t: &Ty) -> Option<String> {
        let l = self.layout(t);
        if l.is_zst() || t.is_never() {
            return None;
        }
        Some(match l.scalar {
            Some(p) => p.llvm().to_string(),
            None => "ptr".to_string(),
        })
    }
    /// 関数の実体が C の呼出し規約か（`extern "C"` の宣言と、本体のある `extern "C" fn`）
    fn inst_is_c(&self, inst: &Instance) -> bool {
        matches!(&inst.kind, InstKind::Item(d) if crate::cabi::item_is_c(self.tcx, *d))
    }
    fn c_abi(&self, inputs: &[Ty], output: &Ty) -> FnAbi {
        crate::cabi::fn_abi(self.tcx, &self.lcx, inputs, output)
    }
    /// C の呼出し規約の引数の型（属性つき）。レジスタで渡す構造体は 8 バイトごとの型を並べる
    fn c_params(&self, inputs: &[Ty], abi: &FnAbi) -> Vec<String> {
        let mut ps = vec![];
        for (t, a) in inputs.iter().zip(&abi.args) {
            match a {
                ArgAbi::Ignore => {}
                ArgAbi::Scalar(p) => {
                    let ext = crate::cabi::ext_attr(self.tcx, t);
                    ps.push(if ext.is_empty() { p.llvm().to_string() } else { format!("{} {}", p.llvm(), ext) })
                }
                ArgAbi::Regs(rs) => ps.extend(rs.iter().map(|r| creg(*r).to_string())),
                ArgAbi::Memory => {
                    let l = self.layout(t);
                    ps.push(format!("ptr byval([{} x i8]) align {}", l.size, l.align.max(8)));
                }
                ArgAbi::Indirect => ps.push("ptr".to_string()),
                ArgAbi::Block(..) | ArgAbi::Flat(_) => ps.push(a.mem_llvm().unwrap().0),
            }
        }
        ps
    }
    /// C の呼出し規約の戻り値の型と、sret の引数の型
    fn c_ret(&self, output: &Ty, abi: &FnAbi) -> (String, Option<String>) {
        match &abi.ret {
            ArgAbi::Scalar(p) => (p.llvm().to_string(), None),
            ArgAbi::Regs(rs) => (creg_agg(rs), None),
            ArgAbi::Block(..) | ArgAbi::Flat(_) => (abi.ret.mem_llvm().unwrap().0, None),
            ArgAbi::Memory => {
                let l = self.layout(output);
                ("void".into(), Some(format!("ptr sret([{} x i8]) align {}", l.size, l.align)))
            }
            _ => ("void".into(), None),
        }
    }
    fn abi_ret(&self, t: &Ty) -> (String, bool) {
        let l = self.layout(t);
        if l.is_zst() || t.is_never() {
            return ("void".into(), false);
        }
        match l.scalar {
            Some(p) => (p.llvm().to_string(), false),
            None => ("void".into(), true),
        }
    }

    pub fn gen_instance(&mut self, inst: &Instance) {
        let sym = self.fn_sym(inst);
        if !self.defined.insert(sym.clone()) {
            return;
        }
        if self.is_extern_c(inst) {
            self.defined.remove(&sym);
            return;
        }
        let Some(body) = self.tcx.instance_mir(inst) else { return };
        if self.tcx.opts.overflow_checks && sym.ends_with('"') {
            if let Some(fast) = self.fast_sum(inst, &body) {
                self.gen_fast_sum(inst, &sym, body, fast);
                return;
            }
        }
        let mut fx = FnCx::new(self, inst.clone(), body);
        fx.gen();
        let code = fx.finish();
        self.fns.push_str(&code);
    }

    /// 再帰の和の速い版（mir::fast_sum_body）を作れるか
    fn fast_sum(&self, inst: &Instance, body: &Body) -> Option<crate::mir::FastSum> {
        let tys: Vec<Ty> = body.locals.iter().map(|l| mono_ty(self.tcx, &l.ty, &inst.substs)).collect();
        let tcx = self.tcx;
        let is_self = |o: &Operand| -> bool {
            let Operand::Const(c) = o else { return false };
            if !matches!(c.kind, ConstKind::FnDef(..)) {
                return false;
            }
            match mono_ty(tcx, &c.ty, &inst.substs).kind() {
                TyKind::FnDef(d, s) => &tcx.resolve_instance(*d, s) == inst,
                _ => false,
            }
        };
        crate::mir::fast_sum_body(body, &tys, &is_self, self.bare())
    }

    /// 元の名前の関数は「速い版を acc = 0・flag = 自分の局所変数 で呼び、flag が立たなければ結果を返し、
    /// 立てば検査ありの版を実行し直す」。速い版・検査ありの版は、自分を呼ぶ所をそれぞれ自分の版に向ける
    fn gen_fast_sum(&mut self, inst: &Instance, sym: &str, body: Rc<Body>, fast: crate::mir::FastSum) {
        let base = &sym[..sym.len() - 1];
        let slow_sym = format!("{}.checked\"", base);
        let fast_sym = format!("{}.fast\"", base);
        let arg_tys: Vec<Ty> = body.args().map(|a| mono_ty(self.tcx, &body.locals[a as usize].ty, &inst.substs)).collect();
        let ret_ty = mono_ty(self.tcx, &body.locals[0].ty, &inst.substs);
        let (ret_llvm, _) = self.abi_ret(&ret_ty);
        let cold = fast.cold;
        // 溢れの印：ふつうはスレッドごとの大域変数（速い版の引数を減らす）。freestanding（Kura）では呼出しごとの局所変数を渡す
        let tls = fast.flag;
        if tls.is_some() {
            self.declare("@tsr.sum_flag = internal thread_local global i8 0");
        }
        for (b, s) in [(body.clone(), slow_sym.clone()), (Rc::new(fast.body), fast_sym.clone())] {
            let is_fast = b.blocks.len() > body.blocks.len();
            let mut fx = FnCx::new(self, inst.clone(), b);
            fx.sym_override = Some(s.clone());
            fx.self_sym = Some((sym.to_string(), s));
            if is_fast {
                fx.cold = cold.clone();
                fx.tls_flag = tls;
            }
            fx.gen();
            let code = fx.finish();
            self.fns.push_str(&code);
        }
        let mut params = vec![];
        for (i, t) in arg_tys.iter().enumerate() {
            if let Some(ty) = self.abi_param(t) {
                params.push(format!("{} %a{}", ty, i + 1));
            }
        }
        let linkage = if let InstKind::Item(d) = &inst.kind {
            if self.tcx.def(*d).has_attr("export") { "" } else { "internal " }
        } else {
            "internal "
        };
        let a = params.join(", ");
        let mut fa = params.clone();
        fa.push(format!("{} 0", ret_llvm));
        let flag_ptr = if tls.is_some() {
            "@tsr.sum_flag"
        } else {
            fa.push("ptr %flag".into());
            "%flag"
        };
        let _ = write!(
            self.fns,
            "define {}{} {}({}) unnamed_addr #0 {{\nentry:\n  %flag = alloca i8, align 1\n  store i8 0, ptr {}\n  %r = call {} {}({})\n  %f = load i8, ptr {}\n  %ok = icmp eq i8 %f, 0\n  br i1 %ok, label %fast, label %slow\nfast:\n  ret {} %r\nslow:\n  %s = call {} {}({})\n  ret {} %s\n}}\n\n",
            linkage, ret_llvm, sym, a, flag_ptr, ret_llvm, fast_sym, fa.join(", "), flag_ptr, ret_llvm, ret_llvm, slow_sym, a, ret_llvm
        );
    }

    pub fn gen_drop_glue(&mut self, t: &Ty) {
        let inst = Instance { kind: InstKind::DropGlue(t.clone()), substs: empty_substs() };
        let sym = self.fn_sym(&inst);
        if !self.defined.insert(sym.clone()) {
            return;
        }
        let mut code = String::new();
        let _ = writeln!(code, "define internal void {}(ptr %p) unnamed_addr #0 {{\nentry:", sym);
        let mut n = 0u32;
        let mut tmp = || {
            n += 1;
            format!("%g{}", n)
        };
        match t.closure_env_tuple().unwrap_or_else(|| t.clone()).kind() {
            TyKind::Adt(d, s) => {
                if self.tcx.drop_impl_of(*d).is_some() {
                    let dr = self.tcx.lang_item("Drop");
                    let m = self.tcx.traits[&dr].methods[0].1;
                    let di = self.tcx.resolve_instance(m, &vec![GenericArg::Ty(t.clone())].into());
                    let _ = writeln!(code, "  call void {}(ptr %p)", self.fn_sym(&di));
                }
                let a = self.tcx.adt(*d);
                let l = self.layout(t);
                match &l.variants {
                    Variants::Tagged { tag, tag_offset, variants } => {
                        let tv = tmp();
                        let tp = if *tag_offset == 0 { "%p".to_string() } else {
                            let x = tmp();
                            let _ = writeln!(code, "  {} = getelementptr inbounds i8, ptr %p, i64 {}", x, tag_offset);
                            x
                        };
                        let _ = writeln!(code, "  {} = load {}, ptr {}", tv, tag.llvm(), tp);
                        let mut cases = String::new();
                        let mut blocks = String::new();
                        for (vi, offs) in variants.iter().enumerate() {
                            let mut body = String::new();
                            for (fi, f) in a.variants[vi].fields.iter().enumerate() {
                                let ft = mono_ty(self.tcx, &f.ty, s);
                                if self.tcx.may_need_drop(&ft) {
                                    self.glue_needed.insert(ft.clone());
                                    let gi = Instance { kind: InstKind::DropGlue(ft.clone()), substs: empty_substs() };
                                    let fp = tmp();
                                    let _ = writeln!(body, "  {} = getelementptr inbounds i8, ptr %p, i64 {}", fp, offs[fi]);
                                    let _ = writeln!(body, "  call void {}(ptr {})", self.fn_sym(&gi), fp);
                                }
                            }
                            if !body.is_empty() {
                                let _ = write!(cases, " {} {}, label %v{}", tag.llvm(), vi, vi);
                                let _ = writeln!(blocks, "v{}:\n{}  br label %done", vi, body);
                            }
                        }
                        let _ = writeln!(code, "  switch {} {}, label %done [{} ]", tag.llvm(), tv, cases);
                        code.push_str(&blocks);
                        code.push_str("done:\n");
                    }
                    Variants::NullPtr { dataful, ptr_offset, ptr_size, dataful_offsets, .. } => {
                        // ポインタが null でなければ、データを持つバリアントのフィールドを drop する
                        let mut body = String::new();
                        for (fi, f) in a.variants[*dataful as usize].fields.iter().enumerate() {
                            let ft = mono_ty(self.tcx, &f.ty, s);
                            if self.tcx.may_need_drop(&ft) {
                                self.glue_needed.insert(ft.clone());
                                let gi = Instance { kind: InstKind::DropGlue(ft.clone()), substs: empty_substs() };
                                let fp = tmp();
                                let _ = writeln!(body, "  {} = getelementptr inbounds i8, ptr %p, i64 {}", fp, dataful_offsets[fi]);
                                let _ = writeln!(body, "  call void {}(ptr {})", self.fn_sym(&gi), fp);
                            }
                        }
                        if !body.is_empty() {
                            let pp = tmp();
                            let _ = writeln!(code, "  {} = getelementptr inbounds i8, ptr %p, i64 {}", pp, ptr_offset);
                            let pv = tmp();
                            let np = Prim::niche(*ptr_size);
                            let _ = writeln!(code, "  {} = load {}, ptr {}", pv, np.llvm(), pp);
                            let c = tmp();
                            let _ = writeln!(code, "  {} = icmp ne {} {}, {}", c, np.llvm(), pv, if np == Prim::Ptr { "null" } else { "0" });
                            let _ = writeln!(code, "  br i1 {}, label %some, label %done", c);
                            let _ = writeln!(code, "some:\n{}  br label %done", body);
                            code.push_str("done:\n");
                        }
                    }
                    Variants::Single => {
                        for (fi, f) in a.variants[0].fields.iter().enumerate() {
                            let ft = mono_ty(self.tcx, &f.ty, s);
                            if self.tcx.may_need_drop(&ft) {
                                self.glue_needed.insert(ft.clone());
                                let gi = Instance { kind: InstKind::DropGlue(ft.clone()), substs: empty_substs() };
                                let fp = tmp();
                                let _ = writeln!(code, "  {} = getelementptr inbounds i8, ptr %p, i64 {}", fp, l.fields[fi]);
                                let _ = writeln!(code, "  call void {}(ptr {})", self.fn_sym(&gi), fp);
                            }
                        }
                    }
                }
            }
            TyKind::Tuple(v) => {
                let l = self.layout(t);
                for (i, ft) in v.iter().enumerate() {
                    if self.tcx.may_need_drop(ft) {
                        self.glue_needed.insert(ft.clone());
                        let gi = Instance { kind: InstKind::DropGlue(ft.clone()), substs: empty_substs() };
                        let fp = tmp();
                        let _ = writeln!(code, "  {} = getelementptr inbounds i8, ptr %p, i64 {}", fp, l.fields[i]);
                        let _ = writeln!(code, "  call void {}(ptr {})", self.fn_sym(&gi), fp);
                    }
                }
            }
            TyKind::Array(e, Const::Val(n)) => {
                if self.tcx.may_need_drop(e) && *n > 0 {
                    self.glue_needed.insert(e.clone());
                    let gi = Instance { kind: InstKind::DropGlue(e.clone()), substs: empty_substs() };
                    let stride = self.layout(t).stride;
                    let _ = writeln!(code, "  br label %loop\nloop:\n  %i = phi i64 [0, %entry], [%i2, %loop]");
                    let _ = writeln!(code, "  %off = mul i64 %i, {}\n  %ep = getelementptr inbounds i8, ptr %p, i64 %off", stride);
                    let _ = writeln!(code, "  call void {}(ptr %ep)", self.fn_sym(&gi));
                    let _ = writeln!(code, "  %i2 = add i64 %i, 1\n  %c = icmp ult i64 %i2, {}\n  br i1 %c, label %loop, label %done\ndone:", n);
                }
            }
            _ => {}
        }
        code.push_str("  ret void\n}\n\n");
        self.fns.push_str(&code);
    }

    pub fn finish(mut self, entry: &str) -> String {
        // 解放処理の連鎖で新たに必要になったもの
        loop {
            // glue_needed は HashSet なので、出力の順（＝関数の配置）がビルドごとに変わらないよう記号名で並べる（再現可能ビルド）
            let mut pending: Vec<(String, Ty)> = self
                .glue_needed
                .iter()
                .map(|t| (self.fn_sym(&Instance { kind: InstKind::DropGlue(t.clone()), substs: empty_substs() }), t.clone()))
                .filter(|(sym, _)| !self.defined.contains(sym))
                .collect();
            if pending.is_empty() {
                break;
            }
            pending.sort_by(|a, b| a.0.cmp(&b.0));
            for (_, t) in pending {
                self.gen_drop_glue(&t);
            }
        }
        let mut out = String::new();
        out.push_str("; Tsurugi が生成した LLVM IR\n");
        // テストはベアメタルの対象でも Linux で動かす（AArch64 などの Linux 向けと Windows 向けはその対象のまま）
        let tt = self.tcx.opts.target_triple.as_str();
        let hosted = tt.contains("linux") || tt.contains("windows-gnu");
        let triple = if tt.is_empty() || (self.tcx.opts.test_mode && !hosted) { "x86_64-pc-linux-gnu" } else { tt };
        let _ = writeln!(out, "target triple = \"{}\"\n", triple);
        out.push_str(&self.globals);
        out.push('\n');
        // 同じ記号をこのモジュールで定義している外部関数（@export で C の関数を自分で用意した場合など）は宣言しない
        let mut defs_here: HashSet<String> = HashSet::new();
        for l in self.fns.lines().chain(entry.lines()) {
            if l.starts_with("define") {
                if let Some(sym) = l.split('@').nth(1).and_then(|r| r.split('(').next()) {
                    defs_here.insert(sym.trim_matches('"').to_string());
                }
            }
        }
        for line in self.decl_text.lines() {
            let sym = line.split('@').nth(1).and_then(|r| r.split('(').next()).unwrap_or("").trim_matches('"');
            if !(line.starts_with("declare") && defs_here.contains(sym)) {
                out.push_str(line);
                out.push('\n');
            }
        }
        out.push_str("declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1)\n");
        out.push_str("declare void @llvm.memmove.p0.p0.i64(ptr, ptr, i64, i1)\n");
        out.push_str("declare void @llvm.memset.p0.i64(ptr, i8, i64, i1)\n");
        if self.dbg.is_some() {
            out.push_str("declare void @llvm.dbg.declare(metadata, metadata, metadata)\n");
        }
        if !self.bare() {
            out.push_str("declare void @tsr_panic_bounds(i64, i64, ptr, i64) noreturn nounwind cold\n");
            out.push_str("declare void @tsr_panic_msg(ptr, i64, ptr, i64) noreturn nounwind cold\n");
        }
        out.push('\n');
        out.push_str(&self.fns);
        out.push_str(entry);
        // UEFI（Windows 形式）では __chkstk を持たないため、スタックの探査呼出しを出さない
        // RISC-V：浮動小数点の呼出し規約（lp64d）と CPU の拡張（RV64GC）を IR に書く。clang がファイルごとに翻訳するときも、
        // 分割したリリースビルドを ThinLTO でまとめるときも、同じ ABI のオブジェクトになる
        let riscv = triple.starts_with("riscv64");
        let mut flags: Vec<String> = vec![];
        if triple.contains("windows-gnu") {
            // Windows x64 はスタックを .pdata・.xdata の巻き戻し情報でたどる。情報のない関数は葉関数とみなされ、
            // デバッガ（§15.4.3）の呼出し履歴が途切れるので、すべての関数に巻き戻し情報を付ける
            out.push_str("\nattributes #0 = { nounwind uwtable \"no-stack-arg-probe\" }\n");
        } else if triple.contains("windows") {
            out.push_str("\nattributes #0 = { nounwind \"no-stack-arg-probe\" }\n");
        } else if riscv {
            out.push_str("\nattributes #0 = { nounwind \"target-cpu\"=\"generic-rv64\" \"target-features\"=\"+64bit,+a,+c,+d,+f,+m,+relax,+zicsr,+zifencei\" }\n");
            flags.push("!{i32 1, !\"target-abi\", !\"lp64d\"}".to_string());
        } else {
            out.push_str("\nattributes #0 = { nounwind }\n");
        }
        let dbg = self.dbg.as_ref().map(|d| d.finish(&flags)).unwrap_or_default();
        if !dbg.is_empty() {
            out.push_str(&dbg);
        } else if !flags.is_empty() {
            let _ = writeln!(out, "\n!llvm.module.flags = !{{{}}}", (0..flags.len()).map(|i| format!("!{}", 900000 + i)).collect::<Vec<_>>().join(", "));
            for (i, f) in flags.iter().enumerate() {
                let _ = writeln!(out, "!{} = {}", 900000 + i, f);
            }
        }
        out
    }
}

struct FnCx<'g, 'a> {
    g: &'g mut LlvmGen<'a>,
    inst: Instance,
    body: Rc<Body>,
    code: String,
    allocas: String,
    n: u32,
    locals: Vec<String>,
    local_tys: Vec<Ty>,
    sret: bool,
    /// 検査を省ける加算の一時変数（mir::counter_checks）と、いま生成中の代入がそれか
    no_overflow: std::collections::HashSet<Local>,
    unchecked: bool,
    /// 別の名前で生成する（再帰の和の速い版・検査ありの版）
    sym_override: Option<String>,
    /// 自分を呼ぶ所の呼出し先を差し替える（元の名前, 差し替え先）
    self_sym: Option<(String, String)>,
    /// めったに通らないブロック（分岐の重みを付ける）
    cold: HashSet<BB>,
    /// 入口でスレッドごとの溢れの印（@tsr.sum_flag）の場所を入れる局所変数（再帰の和の速い版）
    tls_flag: Option<Local>,
    /// デバッグ情報：DISubprogram、元のファイル番号と DIFile、いまの位置、位置の重複を避ける表
    dbg_sp: Option<u32>,
    dbg_src: u32,
    dbg_file: u32,
    dbg_loc: Option<u32>,
    dbg_locs: HashMap<(u32, u32), u32>,
    /// C の呼出し規約で定義する関数（`extern "C" fn`）の引数・戻り値の渡し方
    cabi: Option<FnAbi>,
}

impl<'g, 'a> FnCx<'g, 'a> {
    fn new(g: &'g mut LlvmGen<'a>, inst: Instance, body: Rc<Body>) -> Self {
        let local_tys = body.locals.iter().map(|l| mono_ty(g.tcx, &l.ty, &inst.substs)).collect();
        let no_overflow = if g.tcx.opts.overflow_checks { crate::mir::counter_checks(&body) } else { Default::default() };
        FnCx { g, inst, body, code: String::new(), allocas: String::new(), n: 0, locals: vec![], local_tys, sret: false, no_overflow, unchecked: false, sym_override: None, self_sym: None, cold: HashSet::new(), tls_flag: None, dbg_sp: None, dbg_src: 0, dbg_file: 0, dbg_loc: None, dbg_locs: HashMap::new(), cabi: None }
    }
    fn tcx(&self) -> &'a Tcx {
        self.g.tcx
    }
    fn tmp(&mut self) -> String {
        self.n += 1;
        format!("%t{}", self.n)
    }
    fn emit(&mut self, s: &str) {
        self.code.push_str("  ");
        self.code.push_str(s);
        if let Some(l) = self.dbg_loc {
            let _ = write!(self.code, ", !dbg !{}", l);
        }
        self.code.push('\n');
    }
    /// 行・列の DILocation（同じ関数の中では同じ位置を使い回す）
    fn dbg_location(&mut self, line: u32, col: u32) -> Option<u32> {
        let sp = self.dbg_sp?;
        if let Some(&l) = self.dbg_locs.get(&(line, col)) {
            return Some(l);
        }
        let l = self.g.dbg.as_mut()?.location(line, col, sp);
        self.dbg_locs.insert((line, col), l);
        Some(l)
    }
    /// これから生成する命令の位置（関数と同じファイルの位置だけを使う）
    fn set_loc(&mut self, span: tsr_diag::Span) {
        if self.dbg_sp.is_none() || span.is_dummy() || span.file != self.dbg_src {
            return;
        }
        let (l, c) = self.tcx().sm.file(span.file).line_col(span.lo);
        if let Some(x) = self.dbg_location(l as u32, c as u32) {
            self.dbg_loc = Some(x);
        }
    }
    /// 関数の DISubprogram を作り、入口の位置を決める
    fn dbg_begin(&mut self) {
        if self.g.dbg.is_none() || self.body.span.is_dummy() {
            return;
        }
        let tcx = self.tcx();
        let span = self.body.span;
        let (line, col) = tcx.sm.file(span.file).line_col(span.lo);
        let sym = match &self.sym_override {
            Some(s) => s.clone(),
            None => self.g.fn_sym(&self.inst),
        };
        let linkage = sym.trim_start_matches('@').trim_matches('"').to_string();
        let g = &mut *self.g;
        let name = match &self.inst.kind {
            // CodeView（Windows）の関数名は修飾した名前（`a::Shape::fmt`）。デバッガは `::` で区切って探す
            _ if g.dbg.as_ref().is_some_and(|d| d.codeview) => codeview_name(tcx, &self.inst, &linkage),
            InstKind::Item(d) if self.body.kind == crate::mir::BodyKind::Fn => tcx.def(*d).name.clone(),
            _ => linkage.clone(),
        };
        let d = g.dbg.as_mut().unwrap();
        let file = d.file(tcx, span.file);
        let sp = d.subprogram(&name, file, line as u32);
        self.dbg_sp = Some(sp);
        self.dbg_src = span.file;
        self.dbg_file = file;
        self.dbg_loc = self.dbg_location(line as u32, col as u32);
    }
    /// 利用者が書いた変数・引数の DILocalVariable と llvm.dbg.declare
    fn dbg_declare_locals(&mut self) {
        let Some(sp) = self.dbg_sp else { return };
        let body = self.body.clone();
        for (i, ld) in body.locals.iter().enumerate() {
            let Some(name) = &ld.name else { continue };
            if !ld.is_user || ld.span.is_dummy() || ld.span.file != self.dbg_src || name.starts_with("__") {
                continue;
            }
            let t = self.local_tys[i].clone();
            if self.layout(&t).is_zst() {
                continue;
            }
            let (line, col) = self.tcx().sm.file(ld.span.file).line_col(ld.span.lo);
            let arg = if i >= 1 && i <= body.arg_count { Some(i as u32) } else { None };
            let tcx = self.tcx();
            let file = self.dbg_file;
            let var = {
                let g = &mut *self.g;
                let d = g.dbg.as_mut().unwrap();
                let ty = d.ty(tcx, &g.lcx, &t);
                d.variable(name, arg, sp, file, line as u32, ty)
            };
            let Some(loc) = self.dbg_location(line as u32, col as u32) else { continue };
            let ptr = self.locals[i].clone();
            let _ = writeln!(self.code, "  call void @llvm.dbg.declare(metadata ptr {}, metadata !{}, metadata !DIExpression()), !dbg !{}", ptr, var, loc);
        }
    }
    fn layout(&self, t: &Ty) -> Rc<Layout> {
        self.g.layout(t)
    }
    fn mono(&self, t: &Ty) -> Ty {
        mono_ty(self.tcx(), t, &self.inst.substs)
    }
    fn alloca(&mut self, size: u64, align: u64) -> String {
        let t = self.tmp();
        let _ = writeln!(self.allocas, "  {} = alloca [{} x i8], align {}", t, size.max(1), align.max(1));
        t
    }
    fn gep(&mut self, base: &str, off: u64) -> String {
        if off == 0 {
            return base.to_string();
        }
        let t = self.tmp();
        self.emit(&format!("{} = getelementptr inbounds i8, ptr {}, i64 {}", t, base, off));
        t
    }
    fn load(&mut self, p: Prim, ptr: &str) -> String {
        let t = self.tmp();
        self.emit(&format!("{} = load {}, ptr {}", t, p.llvm(), ptr));
        t
    }
    fn store(&mut self, p: Prim, v: &str, ptr: &str) {
        self.emit(&format!("store {} {}, ptr {}", p.llvm(), v, ptr));
    }
    fn memcpy(&mut self, dst: &str, src: &str, size: u64) {
        if size == 0 {
            return;
        }
        self.emit(&format!("call void @llvm.memcpy.p0.p0.i64(ptr {}, ptr {}, i64 {}, i1 false)", dst, src, size));
    }

    fn gen(&mut self) {
        let body = self.body.clone();
        let ret_ty = self.local_tys[0].clone();
        let (mut ret_llvm, mut sret) = self.g.abi_ret(&ret_ty);
        let mut params = vec![];
        if self.g.inst_is_c(&self.inst) {
            let tys = self.local_tys.clone();
            let abi = self.g.c_abi(&tys[1..=body.arg_count], &tys[0]);
            let (r, sp) = self.g.c_ret(&ret_ty, &abi);
            ret_llvm = r;
            sret = sp.is_some();
            if let Some(sp) = sp {
                params.push(format!("{} noalias %ret", sp));
            }
            self.cabi = Some(abi);
        } else if sret {
            params.push("ptr noalias %ret".to_string());
        }
        self.sret = sret;
        let cabi = self.cabi.clone();
        let mut arg_inits: Vec<(usize, Option<String>)> = vec![];
        // レジスタで受け取る構造体：(局所変数, 8 バイトごとの型)
        let mut reg_args: Vec<(usize, Vec<Reg>)> = vec![];
        // 配列の型で受け取る構造体（AArch64）：(局所変数, LLVM の型)
        let mut block_args: Vec<(usize, String)> = vec![];
        for a in body.args() {
            let t = self.local_tys[a as usize].clone();
            if let Some(abi) = &cabi {
                match &abi.args[a as usize - 1] {
                    ArgAbi::Regs(rs) => {
                        for (k, r) in rs.iter().enumerate() {
                            params.push(format!("{} %a{}.{}", creg(*r), a, k));
                        }
                        reg_args.push((a as usize, rs.clone()));
                        arg_inits.push((a as usize, None));
                        continue;
                    }
                    ArgAbi::Memory => {
                        let l = self.layout(&t);
                        params.push(format!("ptr byval([{} x i8]) align {} %a{}", l.size, l.align.max(8), a));
                        arg_inits.push((a as usize, None));
                        continue;
                    }
                    ab @ (ArgAbi::Block(..) | ArgAbi::Flat(_)) => {
                        let ty = ab.mem_llvm().unwrap().0;
                        params.push(format!("{} %a{}", ty, a));
                        block_args.push((a as usize, ty));
                        arg_inits.push((a as usize, None));
                        continue;
                    }
                    _ => {}
                }
            }
            match self.g.abi_param(&t) {
                Some(ty) => {
                    let mut attrs = String::new();
                    if let TyKind::Ref(_, Mutbl::Mut, p) = t.kind() {
                        if !self.tcx().is_unsized(p) {
                            let s = self.layout(p).size;
                            attrs = if s > 0 { format!(" noalias nonnull dereferenceable({})", s) } else { " noalias nonnull".into() };
                        }
                    } else if let TyKind::Ref(_, Mutbl::Not, p) = t.kind() {
                        if !self.tcx().is_unsized(p) {
                            let s = self.layout(p).size;
                            if s > 0 {
                                attrs = format!(" nonnull dereferenceable({})", s);
                            }
                        }
                    }
                    params.push(format!("{}{} %a{}", ty, attrs, a));
                    arg_inits.push((a as usize, Some(ty)));
                }
                None => arg_inits.push((a as usize, None)),
            }
        }
        // 局所変数の領域
        for (i, t) in self.local_tys.clone().iter().enumerate() {
            let l = self.layout(t);
            let is_arg = i >= 1 && i <= body.arg_count;
            let in_regs = reg_args.iter().any(|(a, _)| *a == i)
                || block_args.iter().any(|(a, _)| *a == i)
                || (i == 0 && matches!(cabi.as_ref().map(|a| &a.ret), Some(ArgAbi::Regs(_) | ArgAbi::Block(..) | ArgAbi::Flat(_))));
            if i == 0 && sret {
                self.locals.push("%ret".into());
            } else if in_regs {
                let p = self.alloca(l.size.max(16), l.align.max(8));
                self.locals.push(p);
            } else if is_arg && l.scalar.is_none() && !l.is_zst() {
                // 呼出し側が用意した複製をそのまま使う
                self.locals.push(format!("%a{}", i));
            } else {
                let p = self.alloca(l.size, l.align);
                self.locals.push(p);
            }
        }
        self.dbg_begin();
        self.dbg_declare_locals();
        // 引数の保存は前置き（prologue）に含める：位置を付けないので、関数の入口で止めると引数は保存済み
        let entry_loc = self.dbg_loc.take();
        for (a, rs) in reg_args {
            let ptr = self.locals[a].clone();
            for (k, r) in rs.iter().enumerate() {
                let q = self.gep(&ptr, 8 * k as u64);
                self.store(creg_prim(*r), &format!("%a{}.{}", a, k), &q);
            }
        }
        for (a, ty) in block_args {
            let ptr = self.locals[a].clone();
            self.emit(&format!("store {} %a{}, ptr {}", ty, a, ptr));
        }
        for (a, ty) in arg_inits {
            if let Some(ty) = ty {
                let t = self.local_tys[a].clone();
                if let Some(p) = self.layout(&t).scalar {
                    let ptr = self.locals[a].clone();
                    let _ = ty;
                    self.store(p, &format!("%a{}", a), &ptr);
                }
            }
        }
        if let Some(l) = self.tls_flag {
            let ptr = self.locals[l as usize].clone();
            self.store(Prim::Ptr, "@tsr.sum_flag", &ptr);
        }
        self.dbg_loc = entry_loc;
        let linkage = if let InstKind::Item(d) = &self.inst.kind {
            if self.tcx().def(*d).has_attr("export") {
                ""
            } else {
                "internal "
            }
        } else {
            "internal "
        };
        let (sym, linkage) = match &self.sym_override {
            Some(s) => (s.clone(), "internal "),
            None => (self.g.fn_sym(&self.inst), linkage),
        };
        let dbg_attr = self.dbg_sp.map(|s| format!(" !dbg !{}", s)).unwrap_or_default();
        // C の呼出し規約の関数が返す狭い整数は、呼んだ C の側が広がっていると見なせるようにする（RISC-V）
        let ret_ext = if self.cabi.as_ref().map(|c| matches!(c.ret, ArgAbi::Scalar(_))).unwrap_or(false) {
            crate::cabi::ext_attr(self.tcx(), &ret_ty)
        } else {
            ""
        };
        let ret_llvm = if ret_ext.is_empty() { ret_llvm } else { format!("{} {}", ret_ext, ret_llvm) };
        let header = format!("define {}{} {}({}) unnamed_addr #0{} {{\n", linkage, ret_llvm, sym, params.join(", "), dbg_attr);
        self.code.push_str("  br label %bb0\n");
        for (bi, blk) in body.blocks.iter().enumerate() {
            let _ = writeln!(self.code, "bb{}:", bi);
            for st in &blk.stmts {
                self.set_loc(st.span);
                self.stmt(st);
            }
            self.set_loc(blk.term().span);
            self.term(blk.term());
        }
        let full = format!("{}entry:\n{}{}}}\n\n", header, std::mem::take(&mut self.allocas), std::mem::take(&mut self.code));
        self.code = full;
    }

    fn finish(self) -> String {
        self.code
    }

    // ---------------- places ----------------

    fn place(&mut self, p: &Place) -> PRef {
        let mut r = PRef { ptr: self.locals[p.local as usize].clone(), meta: None, ty: self.local_tys[p.local as usize].clone(), variant: None };
        for pr in p.proj.iter() {
            r = self.project(r, pr);
        }
        r
    }

    fn project(&mut self, r: PRef, pr: &Proj) -> PRef {
        match pr {
            Proj::Deref => {
                let pointee = r.ty.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error);
                if self.tcx().is_unsized(&pointee) {
                    let ptr = self.load(Prim::Ptr, &r.ptr);
                    let mp = self.gep(&r.ptr, 8);
                    let meta = self.load(Prim::I64, &mp);
                    PRef { ptr, meta: Some(meta), ty: pointee, variant: None }
                } else {
                    let ptr = self.load(Prim::Ptr, &r.ptr);
                    PRef { ptr, meta: None, ty: pointee, variant: None }
                }
            }
            Proj::Field(i, fty) => {
                let off = self.g.lcx.field_offset(self.tcx(), &r.ty, r.variant, *i);
                let ptr = self.gep(&r.ptr, off);
                let ft = self.field_ty(&r.ty, r.variant, *i).unwrap_or_else(|| self.mono(fty));
                // 大きさが実行時に決まる構造体のフィールド：長さを引き継ぐ
                let meta = if ft.is_unsized() { r.meta.clone() } else { None };
                PRef { ptr, meta, ty: ft, variant: None }
            }
            Proj::Index(l) => {
                let et = match r.ty.kind() {
                    TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                    _ => Ty::error(),
                };
                let stride = {
                    let el = self.layout(&et);
                    el.size.div_ceil(el.align.max(1)) * el.align.max(1)
                };
                let lp = self.locals[*l as usize].clone();
                let idx = self.load(Prim::I64, &lp);
                let off = self.tmp();
                self.emit(&format!("{} = mul i64 {}, {}", off, idx, stride));
                let ptr = self.tmp();
                self.emit(&format!("{} = getelementptr inbounds i8, ptr {}, i64 {}", ptr, r.ptr, off));
                PRef { ptr, meta: None, ty: et, variant: None }
            }
            Proj::ConstIndex(i) => {
                let et = match r.ty.kind() {
                    TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                    _ => Ty::error(),
                };
                let stride = self.layout(&et).size;
                let ptr = self.gep(&r.ptr, stride * i);
                PRef { ptr, meta: None, ty: et, variant: None }
            }
            Proj::ConstIndexEnd(k, _) => {
                let et = match r.ty.kind() {
                    TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                    _ => Ty::error(),
                };
                let stride = self.layout(&et).size;
                // 長さ − k 番目：配列は型の長さ、スライスは長さの情報（meta）から
                let ptr = match (r.ty.kind(), &r.meta) {
                    (TyKind::Array(_, Const::Val(n)), _) => self.gep(&r.ptr, stride * n.saturating_sub(*k)),
                    (_, Some(m)) => {
                        let idx = self.tmp();
                        self.emit(&format!("{} = sub i64 {}, {}", idx, m, k));
                        let off = self.tmp();
                        self.emit(&format!("{} = mul i64 {}, {}", off, idx, stride));
                        let ptr = self.tmp();
                        self.emit(&format!("{} = getelementptr inbounds i8, ptr {}, i64 {}", ptr, r.ptr, off));
                        ptr
                    }
                    _ => r.ptr.clone(),
                };
                PRef { ptr, meta: None, ty: et, variant: None }
            }
            Proj::Subslice(from, end, from_end) => {
                let et = match r.ty.kind() {
                    TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                    _ => Ty::error(),
                };
                let stride = self.layout(&et).size;
                let ptr = self.gep(&r.ptr, stride * from);
                let nt = crate::mir::subslice_ty(&r.ty, *from, *end, *from_end);
                let meta = match (&r.meta, from_end) {
                    (Some(m), true) => {
                        let n = self.tmp();
                        self.emit(&format!("{} = sub i64 {}, {}", n, m, from + end));
                        Some(n)
                    }
                    _ => None,
                };
                PRef { ptr, meta, ty: nt, variant: None }
            }
            Proj::Downcast(v) => PRef { variant: Some(*v), ..r },
        }
    }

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

    fn load_place(&mut self, r: &PRef) -> V {
        let l = self.layout(&r.ty);
        if l.is_zst() {
            return V::Zst;
        }
        match l.scalar {
            Some(p) => {
                let v = self.load(p, &r.ptr);
                V::Scalar(p, v)
            }
            None => V::Mem(r.ptr.clone()),
        }
    }

    fn store_to(&mut self, v: &V, dst: &str, t: &Ty) {
        let l = self.layout(t);
        match v {
            V::Zst => {}
            V::Scalar(p, val) => self.store(*p, val, dst),
            V::Mem(src) => {
                if src != dst {
                    self.memcpy(dst, src, l.size)
                }
            }
        }
    }

    fn to_scalar(&mut self, v: &V, p: Prim) -> String {
        match v {
            V::Scalar(_, s) => s.clone(),
            V::Mem(ptr) => self.load(p, ptr),
            V::Zst => "0".into(),
        }
    }

    // ---------------- operands ----------------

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
                    };
                }
                t
            }
            Operand::Const(c) => self.mono(&c.ty),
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

    fn constant(&mut self, c: &Constant) -> V {
        let ty = self.mono(&c.ty);
        if let ConstKind::Param(i) = &c.kind {
            let k = crate::mir::resolve_param_const(&self.inst.substs, *i, &ty);
            return self.constant(&Constant { kind: k, ty });
        }
        if let ConstKind::Loc(sp) = &c.kind {
            return self.constant(&Constant { kind: ConstKind::Str(self.tcx().loc_str(*sp).into()), ty });
        }
        let l = self.layout(&ty);
        match &c.kind {
            ConstKind::Int(v) => {
                let p = l.scalar.unwrap_or(Prim::I64);
                if matches!(p, Prim::F32 | Prim::F64) {
                    return V::Scalar(p, float_lit(*v as f64, p == Prim::F32));
                }
                V::Scalar(p, int_lit(*v, prim_bits(p)))
            }
            ConstKind::Float(f) => {
                let p = l.scalar.unwrap_or(Prim::F64);
                V::Scalar(p, float_lit(*f, p == Prim::F32))
            }
            ConstKind::Bool(b) => V::Scalar(Prim::I8, if *b { "1".into() } else { "0".into() }),
            ConstKind::Char(ch) => V::Scalar(Prim::I32, (*ch as u32).to_string()),
            ConstKind::Unit | ConstKind::Zst | ConstKind::FnDef(..) | ConstKind::Param(_) | ConstKind::Loc(_) => V::Zst,
            ConstKind::Str(s) => {
                let g = self.g.str_global(s.as_bytes());
                let tmp = self.alloca(16, 8);
                self.store(Prim::Ptr, &g, &tmp);
                let mp = self.gep(&tmp, 8);
                self.store(Prim::I64, &s.len().to_string(), &mp);
                V::Mem(tmp)
            }
            ConstKind::ByteStr(b) => {
                let g = self.g.str_global(b);
                V::Scalar(Prim::Ptr, g)
            }
            ConstKind::Closure(d, e, s) => {
                let inst = Instance { kind: InstKind::Closure(*d, *e), substs: crate::mono::norm_substs(self.tcx(), &erase_regions_substs(&subst_substs(s, &self.inst.substs))) };
                V::Scalar(Prim::Ptr, self.g.fn_sym(&inst))
            }
            ConstKind::Item(d, s) => {
                let s = erase_regions_substs(&subst_substs(s, &self.inst.substs));
                match crate::interp::eval_const_item(self.tcx(), *d, &s) {
                    Ok(cv) => self.const_value(&cv, &ty),
                    Err(()) => {
                        self.g.errors.push(format!("failed to evaluate constant `{}`", self.tcx().def_name(*d)));
                        V::Zst
                    }
                }
            }
            ConstKind::Comptime(d, e, s) => {
                let s = erase_regions_substs(&subst_substs(s, &self.inst.substs));
                match crate::interp::eval_comptime_block(self.tcx(), *d, *e, &s) {
                    Ok(cv) => self.const_value(&cv, &ty),
                    Err(()) => V::Zst,
                }
            }
            ConstKind::Value(cv) => self.const_value(cv, &ty),
            ConstKind::StaticAddr(d) => V::Scalar(Prim::Ptr, self.g.static_global(*d)),
        }
    }

    fn const_value(&mut self, cv: &ConstValue, ty: &Ty) -> V {
        let l = self.layout(ty);
        if l.is_zst() {
            return V::Zst;
        }
        let g = self.g.const_global(&cv.alloc);
        match l.scalar {
            Some(p) => {
                let v = self.load(p, &g);
                V::Scalar(p, v)
            }
            None => {
                // グローバル定数は読み出し専用のため、書き換えに備えて複製する
                let tmp = self.alloca(l.size, l.align);
                self.memcpy(&tmp, &g, l.size);
                V::Mem(tmp)
            }
        }
    }

    // ---------------- statements ----------------

    fn stmt(&mut self, st: &Statement) {
        if let StmtKind::Assign(p, rv) = &st.kind {
            let dst = self.place(p);
            self.unchecked = p.proj.is_empty() && matches!(rv, Rvalue::CheckedBinOp(..)) && self.no_overflow.contains(&p.local);
            self.rvalue(rv, &dst);
            self.unchecked = false;
        }
    }

    /// 判別値を明示した列挙型なら、各バリアントの値
    fn explicit_discrs(&self, t: &Ty) -> Option<Vec<i64>> {
        match t.kind() {
            TyKind::Adt(d, _) => self.tcx().adt(*d).discrs.clone(),
            _ => None,
        }
    }

    fn discr_of(&mut self, r: &PRef) -> String {
        let l = self.layout(&r.ty);
        match &l.variants {
            Variants::Single => "0".into(),
            Variants::Tagged { tag, tag_offset, .. } => {
                let tp = self.gep(&r.ptr, *tag_offset);
                let v = self.load(*tag, &tp);
                // 判別値を明示した列挙型（§3.4.1）：タグの値からバリアントの番号へ
                if let Some(ds) = self.explicit_discrs(&r.ty) {
                    let mut acc = "0".to_string();
                    for (i, x) in ds.iter().enumerate().skip(1) {
                        let c = self.tmp();
                        self.emit(&format!("{} = icmp eq {} {}, {}", c, tag.llvm(), v, x));
                        let t = self.tmp();
                        self.emit(&format!("{} = select i1 {}, i32 {}, i32 {}", t, c, i, acc));
                        acc = t;
                    }
                    return acc;
                }
                if *tag == Prim::I32 {
                    v
                } else {
                    let t = self.tmp();
                    self.emit(&format!("{} = zext {} {} to i32", t, tag.llvm(), v));
                    t
                }
            }
            Variants::NullPtr { dataful, null_variant, ptr_offset, ptr_size, .. } => {
                let pp = self.gep(&r.ptr, *ptr_offset);
                let np = Prim::niche(*ptr_size);
                let v = self.load(np, &pp);
                let c = self.tmp();
                self.emit(&format!("{} = icmp eq {} {}, {}", c, np.llvm(), v, if np == Prim::Ptr { "null" } else { "0" }));
                let t = self.tmp();
                self.emit(&format!("{} = select i1 {}, i32 {}, i32 {}", t, c, null_variant, dataful));
                t
            }
        }
    }

    fn int_info(&self, t: &Ty) -> Option<(u32, bool)> {
        match t.kind() {
            TyKind::Int(i) => Some((i.bits(), i.signed())),
            TyKind::Bool => Some((8, false)),
            TyKind::Char => Some((32, false)),
            _ => None,
        }
    }

    fn rvalue(&mut self, rv: &Rvalue, dst: &PRef) {
        match rv {
            Rvalue::Use(o) => {
                let v = self.operand(o);
                self.store_to(&v, &dst.ptr.clone(), &dst.ty.clone());
            }
            Rvalue::Ref(_, p) | Rvalue::AddrOf(_, p) => {
                let r = self.place(p);
                self.store(Prim::Ptr, &r.ptr, &dst.ptr);
                if self.tcx().is_unsized(&r.ty) {
                    let mp = self.gep(&dst.ptr, 8);
                    let meta = r.meta.clone().unwrap_or_else(|| "0".into());
                    self.store(Prim::I64, &meta, &mp);
                }
            }
            Rvalue::BinOp(op, a, b) => {
                let at = self.operand_ty(a);
                let va = self.operand(a);
                let vb = self.operand(b);
                let bt = self.operand_ty(b);
                let r = self.binop(*op, &at, &bt, &va, &vb);
                let dl = self.layout(&dst.ty);
                if let Some(p) = dl.scalar {
                    self.store(p, &r, &dst.ptr);
                }
            }
            Rvalue::CheckedBinOp(op, a, b) => {
                let at = self.operand_ty(a);
                let p = self.layout(&at).scalar.unwrap();
                let va = self.operand(a);
                let vb = self.operand(b);
                let (x, y) = (self.to_scalar(&va, p), self.to_scalar(&vb, p));
                let (_, signed) = self.int_info(&at).unwrap_or((64, true));
                let name = match op {
                    BinOp::Add => if signed { "sadd" } else { "uadd" },
                    BinOp::Sub => if signed { "ssub" } else { "usub" },
                    _ => if signed { "smul" } else { "umul" },
                };
                let ity = p.llvm();
                if self.unchecked {
                    // 溢れ得ない加算（mir::counter_checks）：nuw/nsw を付けた普通の加算にし、溢れの印は 0
                    let v0 = self.tmp();
                    self.emit(&format!("{} = add {} {} {}, {}", v0, if signed { "nsw" } else { "nuw" }, ity, x, y));
                    let dl = self.layout(&dst.ty);
                    let p0 = self.gep(&dst.ptr, dl.fields[0]);
                    self.store(p, &v0, &p0);
                    let p1 = self.gep(&dst.ptr, dl.fields[1]);
                    self.store(Prim::I8, "0", &p1);
                    return;
                }
                let decl = format!("declare {{{}, i1}} @llvm.{}.with.overflow.{}({}, {})", ity, name, ity, ity, ity);
                self.g.declare(&decl);
                let r = self.tmp();
                self.emit(&format!("{} = call {{{}, i1}} @llvm.{}.with.overflow.{}({} {}, {} {})", r, ity, name, ity, ity, x, ity, y));
                let v0 = self.tmp();
                self.emit(&format!("{} = extractvalue {{{}, i1}} {}, 0", v0, ity, r));
                let v1 = self.tmp();
                self.emit(&format!("{} = extractvalue {{{}, i1}} {}, 1", v1, ity, r));
                let o8 = self.tmp();
                self.emit(&format!("{} = zext i1 {} to i8", o8, v1));
                let dl = self.layout(&dst.ty);
                let p0 = self.gep(&dst.ptr, dl.fields[0]);
                self.store(p, &v0, &p0);
                let p1 = self.gep(&dst.ptr, dl.fields[1]);
                self.store(Prim::I8, &o8, &p1);
            }
            Rvalue::UnOp(op, a) => {
                let at = self.operand_ty(a);
                let va = self.operand(a);
                let p = self.layout(&at).scalar.unwrap_or(Prim::I8);
                let x = self.to_scalar(&va, p);
                let r = self.tmp();
                match (op, p) {
                    (UnOp::Neg, Prim::F32 | Prim::F64) => self.emit(&format!("{} = fneg {} {}", r, p.llvm(), x)),
                    (UnOp::Neg, _) => self.emit(&format!("{} = sub {} 0, {}", r, p.llvm(), x)),
                    (UnOp::Not, _) if matches!(at.kind(), TyKind::Bool) => self.emit(&format!("{} = xor i8 {}, 1", r, x)),
                    (UnOp::Not, _) => self.emit(&format!("{} = xor {} {}, -1", r, p.llvm(), x)),
                }
                self.store(p, &r, &dst.ptr);
            }
            Rvalue::Cast(kind, o, t) => self.cast(*kind, o, &self.mono(t), dst),
            Rvalue::Aggregate(kind, ops) => self.aggregate(kind, ops, dst),
            Rvalue::VtableLoad(o, idx) => {
                let v = self.operand(o);
                let vt = match &v {
                    V::Mem(p) => {
                        let q = self.gep(p, 8);
                        self.load(Prim::Ptr, &q)
                    }
                    _ => "null".to_string(),
                };
                let e = self.gep(&vt, *idx as u64 * 8);
                let p = self.layout(&dst.ty).scalar.unwrap_or(Prim::I64);
                let x = self.load(p, &e);
                self.store(p, &x, &dst.ptr);
            }
            Rvalue::Len(p) => {
                let r = self.place(p);
                let v = match (&r.meta, r.ty.kind()) {
                    (_, TyKind::Array(_, Const::Val(n))) => n.to_string(),
                    (Some(m), _) => m.clone(),
                    _ => "0".into(),
                };
                self.store(Prim::I64, &v, &dst.ptr);
            }
            Rvalue::Discriminant(p) => {
                let r = self.place(p);
                let d = self.discr_of(&r);
                self.store(Prim::I32, &d, &dst.ptr);
            }
            Rvalue::InlineAsm(tpl, cons, ops) => {
                let mut argv = vec![];
                for o in ops {
                    let t = self.operand_ty(o);
                    let p = self.layout(&t).scalar.unwrap_or(Prim::I64);
                    let v = self.operand(o);
                    let x = self.to_scalar(&v, p);
                    argv.push(format!("{} {}", p.llvm(), x));
                }
                let esc = |s: &str| s.replace('\\', "\\5C").replace('"', "\\22").replace('\n', "\\0A");
                if cons.starts_with('=') {
                    let r = self.tmp();
                    self.emit(&format!("{} = call i64 asm sideeffect \"{}\", \"{}\"({})", r, esc(tpl), esc(cons), argv.join(", ")));
                    self.store(Prim::I64, &r, &dst.ptr);
                } else {
                    self.emit(&format!("call void asm sideeffect \"{}\", \"{}\"({})", esc(tpl), esc(cons), argv.join(", ")));
                    self.store(Prim::I64, "0", &dst.ptr);
                }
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
                if el.is_zst() || *n == 0 {
                    return;
                }
                let v = self.operand(o);
                let stride = el.size.div_ceil(el.align.max(1)) * el.align.max(1);
                if *n <= 8 {
                    for i in 0..*n {
                        let p = self.gep(&dst.ptr, i * stride);
                        self.store_to(&v, &p, &et);
                    }
                } else {
                    let id = self.n;
                    self.n += 1;
                    let pre = format!("rep{}pre", id);
                    let lp = format!("rep{}loop", id);
                    let done = format!("rep{}done", id);
                    self.emit(&format!("br label %{}", pre));
                    let _ = writeln!(self.code, "{}:", pre);
                    self.emit(&format!("br label %{}", lp));
                    let _ = writeln!(self.code, "{}:", lp);
                    let i = self.tmp();
                    let i2 = self.tmp();
                    self.emit(&format!("{} = phi i64 [0, %{}], [{}, %{}]", i, pre, i2, lp));
                    let off = self.tmp();
                    self.emit(&format!("{} = mul i64 {}, {}", off, i, stride));
                    let ep = self.tmp();
                    self.emit(&format!("{} = getelementptr inbounds i8, ptr {}, i64 {}", ep, dst.ptr, off));
                    self.store_to(&v, &ep, &et);
                    self.emit(&format!("{} = add i64 {}, 1", i2, i));
                    let c = self.tmp();
                    self.emit(&format!("{} = icmp ult i64 {}, {}", c, i2, n));
                    self.emit(&format!("br i1 {}, label %{}, label %{}", c, lp, done));
                    let _ = writeln!(self.code, "{}:", done);
                }
            }
        }
    }

    fn binop(&mut self, op: BinOp, at: &Ty, bt: &Ty, va: &V, vb: &V) -> String {
        let p = self.layout(at).scalar.unwrap_or(Prim::I8);
        let pb = self.layout(bt).scalar.unwrap_or(p);
        let x = self.to_scalar(va, p);
        let mut y = self.to_scalar(vb, pb);
        let ity = p.llvm();
        let is_float = matches!(p, Prim::F32 | Prim::F64);
        let signed = match at.kind() {
            TyKind::Int(i) => i.signed(),
            _ => false,
        };
        let r = self.tmp();
        if op.is_comparison() {
            let pred = if is_float {
                match op {
                    BinOp::Eq => "oeq",
                    BinOp::Ne => "une",
                    BinOp::Lt => "olt",
                    BinOp::Le => "ole",
                    BinOp::Gt => "ogt",
                    _ => "oge",
                }
            } else {
                match (op, signed) {
                    (BinOp::Eq, _) => "eq",
                    (BinOp::Ne, _) => "ne",
                    (BinOp::Lt, true) => "slt",
                    (BinOp::Lt, false) => "ult",
                    (BinOp::Le, true) => "sle",
                    (BinOp::Le, false) => "ule",
                    (BinOp::Gt, true) => "sgt",
                    (BinOp::Gt, false) => "ugt",
                    (BinOp::Ge, true) => "sge",
                    _ => "uge",
                }
            };
            let c = self.tmp();
            self.emit(&format!("{} = {} {} {} {}, {}", c, if is_float { "fcmp" } else { "icmp" }, pred, ity, x, y));
            self.emit(&format!("{} = zext i1 {} to i8", r, c));
            return r;
        }
        if matches!(op, BinOp::Shl | BinOp::Shr) {
            // 右辺の型を左辺に合わせ、ビット幅で剰余を取る
            if pb != p {
                let c = self.tmp();
                let conv = if pb.size() > p.size() { "trunc" } else { "zext" };
                self.emit(&format!("{} = {} {} {} to {}", c, conv, pb.llvm(), y, ity));
                y = c;
            }
            let m = self.tmp();
            self.emit(&format!("{} = and {} {}, {}", m, ity, y, prim_bits(p) - 1));
            let inst = if op == BinOp::Shl { "shl" } else if signed { "ashr" } else { "lshr" };
            self.emit(&format!("{} = {} {} {}, {}", r, inst, ity, x, m));
            return r;
        }
        let inst = match (op, is_float, signed) {
            (BinOp::Add, true, _) => "fadd",
            (BinOp::Sub, true, _) => "fsub",
            (BinOp::Mul, true, _) => "fmul",
            (BinOp::Div, true, _) => "fdiv",
            (BinOp::Rem, true, _) => "frem",
            (BinOp::Add, _, _) => "add",
            (BinOp::Sub, _, _) => "sub",
            (BinOp::Mul, _, _) => "mul",
            (BinOp::Div, _, true) => "sdiv",
            (BinOp::Div, _, false) => "udiv",
            (BinOp::Rem, _, true) => "srem",
            (BinOp::Rem, _, false) => "urem",
            (BinOp::BitAnd, _, _) => "and",
            (BinOp::BitOr, _, _) => "or",
            (BinOp::BitXor, _, _) => "xor",
            _ => "add",
        };
        self.emit(&format!("{} = {} {} {}, {}", r, inst, ity, x, y));
        r
    }

    fn cast(&mut self, kind: CastKind, o: &Operand, to: &Ty, dst: &PRef) {
        let from = self.operand_ty(o);
        let v = self.operand(o);
        match kind {
            CastKind::Unsize => {
                // dyn Sub → dyn Super：vtable を上位トレイトの欄から読んだものに替える
                if let Some(slot) = self.tcx().dyn_upcast_slot(&from, to) {
                    if let V::Mem(p) = &v {
                        let data = self.load(Prim::Ptr, p);
                        let q = self.gep(p, 8);
                        let vt = self.load(Prim::Ptr, &q);
                        let e = self.gep(&vt, slot as u64 * 8);
                        let nvt = self.load(Prim::Ptr, &e);
                        self.store(Prim::Ptr, &data, &dst.ptr);
                        let mp = self.gep(&dst.ptr, 8);
                        self.store(Prim::Ptr, &nvt, &mp);
                    }
                    return;
                }
                let ptr = self.to_scalar(&v, Prim::Ptr);
                // トレイトオブジェクトへ：vtable のアドレスを付ける
                if let Some((concrete, dyn_ty)) = self.tcx().dyn_unsize_pointees(&from, to) {
                    let vt = self.g.vtable_global(&concrete, &dyn_ty);
                    self.store(Prim::Ptr, &ptr, &dst.ptr);
                    let mp = self.gep(&dst.ptr, 8);
                    self.store(Prim::Ptr, &vt, &mp);
                    return;
                }
                // &[N]T → &[]T
                // [N]T → []T（参照・生ポインタ・Box・Rc・Arc）
                let n = self.tcx().array_unsize_len(&from, to).unwrap_or(0);
                self.store(Prim::Ptr, &ptr, &dst.ptr);
                let mp = self.gep(&dst.ptr, 8);
                self.store(Prim::I64, &n.to_string(), &mp);
                return;
            }
            CastKind::ReifyFnPtr => {
                if let TyKind::FnDef(d, s) = from.kind() {
                    let inst = self.tcx().reify_instance(*d, s);
                    let sym = self.g.fn_sym(&inst);
                    self.store(Prim::Ptr, &sym, &dst.ptr);
                }
                return;
            }
            CastKind::RefToPtr => {
                self.store_to(&v, &dst.ptr.clone(), &from);
                return;
            }
            CastKind::Misc => {}
        }
        // 列挙型 → 整数
        if let TyKind::Adt(..) = from.kind() {
            let r = match &v {
                V::Mem(p) => PRef { ptr: p.clone(), meta: None, ty: from.clone(), variant: None },
                V::Scalar(p, s) => {
                    let tmp = self.alloca(p.size(), p.size());
                    self.store(*p, s, &tmp);
                    PRef { ptr: tmp, meta: None, ty: from.clone(), variant: None }
                }
                V::Zst => {
                    let tl = self.layout(to).scalar.unwrap_or(Prim::I32);
                    self.store(tl, "0", &dst.ptr);
                    return;
                }
            };
            let tp = self.layout(to).scalar.unwrap_or(Prim::I32);
            // 判別値を明示した列挙型（§3.4.1）：タグの値そのもの
            if let (Some(_), TyKind::Adt(ad, _), Variants::Tagged { tag, tag_offset, .. }) = (self.explicit_discrs(&from), from.kind(), &self.layout(&from).variants) {
                let signed = self.tcx().adt(*ad).discr_signed();
                let tg = self.gep(&r.ptr, *tag_offset);
                let raw = self.load(*tag, &tg);
                let out = self.int_convert(&raw, *tag, tp, signed);
                self.store(tp, &out, &dst.ptr);
                return;
            }
            let d = self.discr_of(&r);
            let out = self.int_convert(&d, Prim::I32, tp, false);
            self.store(tp, &out, &dst.ptr);
            return;
        }
        let fl = self.layout(&from);
        let tl = self.layout(to);
        // 太いポインタ → 細いポインタ：データへのポインタだけを取る
        if fl.scalar.is_none() && tl.scalar == Some(Prim::Ptr) {
            let p = self.to_scalar(&v, Prim::Ptr);
            self.store(Prim::Ptr, &p, &dst.ptr);
            return;
        }
        let (Some(fp), Some(tp)) = (fl.scalar, tl.scalar) else {
            // 太いポインタ同士など
            self.store_to(&v, &dst.ptr.clone(), &from);
            return;
        };
        let x = self.to_scalar(&v, fp);
        let fsigned = matches!(from.kind(), TyKind::Int(i) if i.signed());
        let tsigned = matches!(to.kind(), TyKind::Int(i) if i.signed());
        let ffloat = matches!(fp, Prim::F32 | Prim::F64);
        let tfloat = matches!(tp, Prim::F32 | Prim::F64);
        let r = match (ffloat, tfloat) {
            (false, false) => {
                if fp == Prim::Ptr && tp == Prim::Ptr {
                    x
                } else if fp == Prim::Ptr {
                    let t = self.tmp();
                    self.emit(&format!("{} = ptrtoint ptr {} to {}", t, x, tp.llvm()));
                    t
                } else if tp == Prim::Ptr {
                    let t = self.tmp();
                    self.emit(&format!("{} = inttoptr {} {} to ptr", t, fp.llvm(), x));
                    t
                } else {
                    self.int_convert(&x, fp, tp, fsigned)
                }
            }
            (false, true) => {
                let t = self.tmp();
                self.emit(&format!("{} = {} {} {} to {}", t, if fsigned { "sitofp" } else { "uitofp" }, fp.llvm(), x, tp.llvm()));
                t
            }
            (true, false) => {
                // 飽和変換（NaN は 0）
                let name = if tsigned { "fptosi" } else { "fptoui" };
                let decl = format!("declare {} @llvm.{}.sat.{}.{}({})", tp.llvm(), name, tp.llvm(), if fp == Prim::F32 { "f32" } else { "f64" }, fp.llvm());
                self.g.declare(&decl);
                let t = self.tmp();
                self.emit(&format!(
                    "{} = call {} @llvm.{}.sat.{}.{}({} {})",
                    t,
                    tp.llvm(),
                    name,
                    tp.llvm(),
                    if fp == Prim::F32 { "f32" } else { "f64" },
                    fp.llvm(),
                    x
                ));
                t
            }
            (true, true) => {
                if fp == tp {
                    x
                } else {
                    let t = self.tmp();
                    self.emit(&format!("{} = {} {} {} to {}", t, if fp == Prim::F32 { "fpext" } else { "fptrunc" }, fp.llvm(), x, tp.llvm()));
                    t
                }
            }
        };
        self.store(tp, &r, &dst.ptr);
    }

    fn int_convert(&mut self, x: &str, fp: Prim, tp: Prim, signed: bool) -> String {
        if fp.size() == tp.size() {
            return x.to_string();
        }
        let t = self.tmp();
        if fp.size() > tp.size() {
            self.emit(&format!("{} = trunc {} {} to {}", t, fp.llvm(), x, tp.llvm()));
        } else {
            self.emit(&format!("{} = {} {} {} to {}", t, if signed { "sext" } else { "zext" }, fp.llvm(), x, tp.llvm()));
        }
        t
    }

    fn aggregate(&mut self, kind: &AggKind, ops: &[Operand], dst: &PRef) {
        let l = self.layout(&dst.ty);
        match kind {
            AggKind::Tuple => {
                for (i, o) in ops.iter().enumerate() {
                    let ft = self.operand_ty(o);
                    let v = self.operand(o);
                    let p = self.gep(&dst.ptr, l.fields.get(i).copied().unwrap_or(0));
                    self.store_to(&v, &p, &ft);
                }
            }
            AggKind::Array(_) => {
                for (i, o) in ops.iter().enumerate() {
                    let ft = self.operand_ty(o);
                    let v = self.operand(o);
                    let p = self.gep(&dst.ptr, l.stride * i as u64);
                    self.store_to(&v, &p, &ft);
                }
            }
            AggKind::Adt(adt_def, vi, _) => {
                let tag_val = self.tcx().adt(*adt_def).discr_value(*vi);
                for (i, o) in ops.iter().enumerate() {
                    let ft = self.operand_ty(o);
                    let v = self.operand(o);
                    let off = self.g.lcx.field_offset(self.tcx(), &dst.ty, Some(*vi), i as u32);
                    let p = self.gep(&dst.ptr, off);
                    self.store_to(&v, &p, &ft);
                }
                match &l.variants {
                    Variants::Tagged { tag, tag_offset, .. } => {
                        let tp = self.gep(&dst.ptr, *tag_offset);
                        self.store(*tag, &tag_val.to_string(), &tp);
                    }
                    Variants::NullPtr { null_variant, ptr_offset, ptr_size, .. } => {
                        if *vi == *null_variant {
                            let pp = self.gep(&dst.ptr, *ptr_offset);
                            let np = Prim::niche(*ptr_size);
                            self.store(np, if np == Prim::Ptr { "null" } else { "0" }, &pp);
                        }
                    }
                    Variants::Single => {}
                }
            }
        }
    }

    // ---------------- terminators ----------------

    fn term(&mut self, t: &Terminator) {
        match &t.kind {
            TermKind::Goto(b) => self.emit(&format!("br label %bb{}", b)),
            TermKind::SwitchInt { discr, targets, otherwise } => {
                let dt = self.operand_ty(discr);
                let p = self.layout(&dt).scalar.unwrap_or(Prim::I32);
                let v = self.operand(discr);
                let x = self.to_scalar(&v, p);
                if targets.len() == 1 && self.cold.contains(otherwise) {
                    // めったに通らない方へは重みを付けた br にする
                    let c = self.tmp();
                    self.emit(&format!("{} = icmp eq {} {}, {}", c, p.llvm(), x, int_lit(targets[0].0, prim_bits(p))));
                    self.emit(&format!("br i1 {}, label %bb{}, label %bb{}, !prof !0", c, targets[0].1, otherwise));
                    return;
                }
                let mut cases = String::new();
                for (val, b) in targets {
                    let _ = write!(cases, " {} {}, label %bb{}", p.llvm(), int_lit(*val, prim_bits(p)), b);
                }
                self.emit(&format!("switch {} {}, label %bb{} [{} ]", p.llvm(), x, otherwise, cases));
            }
            TermKind::Return => {
                if let Some(ArgAbi::Regs(rs)) = self.cabi.as_ref().map(|a| a.ret.clone()) {
                    let ptr = self.locals[0].clone();
                    let agg = creg_agg(&rs);
                    if rs.len() == 1 {
                        let v = self.load(creg_prim(rs[0]), &ptr);
                        self.emit(&format!("ret {} {}", agg, v));
                    } else {
                        let mut cur = "undef".to_string();
                        for (k, r) in rs.iter().enumerate() {
                            let q = self.gep(&ptr, 8 * k as u64);
                            let v = self.load(creg_prim(*r), &q);
                            let t = self.tmp();
                            self.emit(&format!("{} = insertvalue {} {}, {} {}, {}", t, agg, cur, creg(*r), v, k));
                            cur = t;
                        }
                        self.emit(&format!("ret {} {}", agg, cur));
                    }
                } else if let Some((ty, _)) = self.cabi.as_ref().and_then(|a| a.ret.mem_llvm()) {
                    let ptr = self.locals[0].clone();
                    let v = self.tmp();
                    self.emit(&format!("{} = load {}, ptr {}", v, ty, ptr));
                    self.emit(&format!("ret {} {}", ty, v));
                } else if self.sret {
                    self.emit("ret void");
                } else {
                    let rt = self.local_tys[0].clone();
                    let l = self.layout(&rt);
                    match l.scalar {
                        Some(p) if !rt.is_never() => {
                            let ptr = self.locals[0].clone();
                            let v = self.load(p, &ptr);
                            self.emit(&format!("ret {} {}", p.llvm(), v));
                        }
                        _ => self.emit("ret void"),
                    }
                }
            }
            TermKind::Unreachable => self.emit("unreachable"),
            TermKind::Drop { place, target } => {
                let r = self.place(place);
                if self.tcx().may_need_drop(&r.ty) {
                    let gi = Instance { kind: InstKind::DropGlue(r.ty.clone()), substs: empty_substs() };
                    self.g.glue_needed.insert(r.ty.clone());
                    let sym = self.g.fn_sym(&gi);
                    self.emit(&format!("call void {}(ptr {})", sym, r.ptr));
                }
                self.emit(&format!("br label %bb{}", target));
            }
            TermKind::Assert { cond, expected, msg, target } => {
                let v = self.operand(cond);
                let x = self.to_scalar(&v, Prim::I8);
                let c = self.tmp();
                self.emit(&format!("{} = icmp {} i8 {}, 0", c, if *expected { "ne" } else { "eq" }, x));
                let id = self.n;
                self.n += 1;
                let fail = format!("assert{}fail", id);
                self.emit(&format!("br i1 {}, label %bb{}, label %{}, !prof !0", c, target, fail));
                let _ = writeln!(self.code, "{}:", fail);
                let (lg, loclen) = match self.body.caller_loc {
                    Some(l) => {
                        let fat = self.locals[l as usize].clone();
                        let p = self.load(Prim::Ptr, &fat);
                        let mp = self.gep(&fat, 8);
                        let n = self.load(Prim::I64, &mp);
                        (p, n)
                    }
                    None => {
                        let loc = self.loc_str(t.span);
                        (self.g.str_global(loc.as_bytes()), loc.len().to_string())
                    }
                };
                let loc = ();
                let _ = loc;
                match msg {
                    AssertMsg::Bounds { len, index } => {
                        let lv = self.operand(len);
                        let iv = self.operand(index);
                        let l = self.to_scalar(&lv, Prim::I64);
                        let i = self.to_scalar(&iv, Prim::I64);
                        self.emit(&format!("call void @tsr_panic_bounds(i64 {}, i64 {}, ptr {}, i64 {})", i, l, lg, loclen));
                    }
                    other => {
                        let m = match other {
                            AssertMsg::Overflow(BinOp::Add) => "attempt to add with overflow",
                            AssertMsg::Overflow(BinOp::Sub) => "attempt to subtract with overflow",
                            AssertMsg::Overflow(BinOp::Mul) => "attempt to multiply with overflow",
                            AssertMsg::Overflow(BinOp::Div) => "attempt to divide with overflow",
                            AssertMsg::Overflow(BinOp::Rem) => "attempt to calculate the remainder with overflow",
                            AssertMsg::Overflow(BinOp::Shl) => "attempt to shift left with overflow",
                            AssertMsg::Overflow(BinOp::Shr) => "attempt to shift right with overflow",
                            AssertMsg::Overflow(_) => "arithmetic overflow",
                            AssertMsg::NegOverflow => "attempt to negate with overflow",
                            AssertMsg::DivZero => "attempt to divide by zero",
                            AssertMsg::RemZero => "attempt to calculate the remainder with a divisor of zero",
                            AssertMsg::Bounds { .. } => unreachable!(),
                        };
                        let mg = self.g.str_global(m.as_bytes());
                        self.emit(&format!("call void @tsr_panic_msg(ptr {}, i64 {}, ptr {}, i64 {})", mg, m.len(), lg, loclen));
                    }
                }
                self.emit("unreachable");
            }
            TermKind::Call { func, args, dest, target } => {
                self.call(func, args, dest, *target, t);
            }
        }
    }

    fn loc_str(&self, span: tsr_diag::Span) -> String {
        if span.is_dummy() {
            return "<unknown>".into();
        }
        let f = self.tcx().sm.file(span.file);
        let (l, c) = f.line_col(span.lo);
        format!("{}:{}:{}", f.loc_path, l, c)
    }

    /// 引数の渡し方：スカラーは値、集成体は複製へのポインタ
    fn pass_arg(&mut self, o: &Operand) -> Option<(String, String)> {
        let t = self.operand_ty(o);
        let l = self.layout(&t);
        if l.is_zst() || t.is_never() {
            return None;
        }
        if let Some(p) = l.scalar {
            let v = self.operand(o);
            let x = self.to_scalar(&v, p);
            return Some((p.llvm().to_string(), x));
        }
        match o {
            Operand::Move(p) => {
                let r = self.place(p);
                Some(("ptr".into(), r.ptr))
            }
            _ => {
                let v = self.operand(o);
                let tmp = self.alloca(l.size, l.align);
                self.store_to(&v, &tmp, &t);
                Some(("ptr".into(), tmp))
            }
        }
    }

    fn call(&mut self, func: &Operand, args: &[Operand], dest: &Place, target: Option<BB>, t: &Terminator) {
        let fty = self.operand_ty(func);
        let dst = self.place(dest);
        let callee: Result<Instance, String> = match fty.kind() {
            TyKind::FnDef(d, s) => Ok(self.tcx().resolve_instance(*d, s)),
            _ => {
                let v = self.operand(func);
                Err(self.to_scalar(&v, Prim::Ptr))
            }
        };
        if let Ok(inst) = &callee {
            if let InstKind::Intrinsic(d) = &inst.kind {
                let name = self.tcx().def(*d).name.clone();
                self.intrinsic(&name, &inst.substs, args, &dst, t);
                match target {
                    Some(b) => self.emit(&format!("br label %bb{}", b)),
                    None => self.emit("unreachable"),
                }
                return;
            }
        }
        let ret_ty = dst.ty.clone();
        let (mut ret_llvm, mut sret) = self.g.abi_ret(&ret_ty);
        // C の呼出し規約：実引数の型で分類する（可変長引数の部分も同じ規則）
        let is_c = match fty.kind() {
            TyKind::FnDef(..) => callee.as_ref().map(|i| self.g.inst_is_c(i)).unwrap_or(false),
            TyKind::FnPtr(s) => s.abi_c,
            _ => false,
        };
        let callee_never = match fty.kind() {
            TyKind::FnDef(d, _) => self.tcx().fn_sig(*d).output.is_never(),
            TyKind::FnPtr(s) => s.output.is_never(),
            _ => false,
        };
        let mut sret_attr: Option<String> = None;
        let cabi = if is_c {
            let tys: Vec<Ty> = args.iter().map(|a| self.operand_ty(a)).collect();
            let rt = if callee_never { Ty::new(TyKind::Never) } else { ret_ty.clone() };
            let abi = self.g.c_abi(&tys, &rt);
            let (r, sp) = self.g.c_ret(&rt, &abi);
            ret_llvm = r;
            sret = sp.is_some();
            sret_attr = sp;
            Some(abi)
        } else {
            None
        };
        let mut argv: Vec<String> = vec![];
        // 戻り値の書き込み先が引数と重なる場合は一時領域を使う
        let overlaps = args.iter().any(|a| a.place().map(|p| p.local == dest.local).unwrap_or(false));
        let sret_ptr = if sret {
            if overlaps {
                let l = self.layout(&ret_ty);
                Some(self.alloca(l.size, l.align))
            } else {
                Some(dst.ptr.clone())
            }
        } else {
            None
        };
        if let Some(p) = &sret_ptr {
            argv.push(format!("{} {}", sret_attr.as_deref().unwrap_or("ptr"), p));
        }
        let is_decl = callee.as_ref().map(|i| self.g.is_extern_c(i)).unwrap_or(false);
        for (ai, a) in args.iter().enumerate() {
            match cabi.as_ref().map(|c| &c.args[ai]) {
                Some(ArgAbi::Regs(rs)) => {
                    // 16 バイトの領域に写して 8 バイトずつ読む
                    let t = self.operand_ty(a);
                    let l = self.layout(&t);
                    let (_, src) = self.pass_arg(a).unwrap();
                    let tmp = self.alloca(16, l.align.max(8));
                    self.memcpy(&tmp, &src, l.size);
                    for (k, r) in rs.iter().enumerate() {
                        let q = self.gep(&tmp, 8 * k as u64);
                        let v = self.load(creg_prim(*r), &q);
                        argv.push(format!("{} {}", creg(*r), v));
                    }
                    continue;
                }
                Some(ArgAbi::Memory) => {
                    let t = self.operand_ty(a);
                    let l = self.layout(&t);
                    let (_, src) = self.pass_arg(a).unwrap();
                    argv.push(format!("ptr byval([{} x i8]) align {} {}", l.size, l.align.max(8), src));
                    continue;
                }
                Some(ab @ (ArgAbi::Block(..) | ArgAbi::Flat(_))) => {
                    // 配列（構造体）の型の大きさの領域に写してから読む（構造体の大きさが 8 の倍数でないとき）
                    let (ty, bytes) = ab.mem_llvm().unwrap();
                    let t = self.operand_ty(a);
                    let l = self.layout(&t);
                    let (_, src) = self.pass_arg(a).unwrap();
                    let tmp = self.alloca(bytes.max(l.size), l.align.max(8));
                    self.memcpy(&tmp, &src, l.size);
                    let v = self.tmp();
                    self.emit(&format!("{} = load {}, ptr {}", v, ty, tmp));
                    argv.push(format!("{} {}", ty, v));
                    continue;
                }
                Some(ArgAbi::Indirect) => {
                    // 呼ばれた側が書き換えてよい複製へのポインタを渡す
                    let t = self.operand_ty(a);
                    let l = self.layout(&t);
                    let (_, src) = self.pass_arg(a).unwrap();
                    let tmp = self.alloca(l.size, l.align.max(8));
                    self.memcpy(&tmp, &src, l.size);
                    argv.push(format!("ptr {}", tmp));
                    continue;
                }
                _ => {}
            }
            if let Some((ty, v)) = self.pass_arg(a) {
                let ext = if is_c { crate::cabi::ext_attr(self.tcx(), &self.operand_ty(a)) } else { "" };
                if is_c && ty == "i8" && matches!(self.operand_ty(a).kind(), TyKind::Bool) {
                    argv.push(format!("i8 zeroext {}", v));
                } else if !ext.is_empty() {
                    argv.push(format!("{} {} {}", ty, ext, v));
                } else {
                    argv.push(format!("{} {}", ty, v));
                }
            }
        }
        let fname = match &callee {
            Ok(inst) => {
                let sym = self.g.fn_sym(inst);
                if is_decl {
                    // C の関数を宣言する
                    let InstKind::Item(d) = &inst.kind else { unreachable!() };
                    let sig = self.tcx().fn_sig(*d).clone();
                    let ins: Vec<Ty> = sig.inputs.iter().map(|t| erase_regions(t)).collect();
                    let out = erase_regions(&sig.output);
                    let abi = self.g.c_abi(&ins, &out);
                    let mut ps = self.g.c_params(&ins, &abi);
                    let (r, sp) = self.g.c_ret(&out, &abi);
                    if let Some(sp) = sp {
                        ps.insert(0, sp);
                    }
                    let noret = if sig.output.is_never() { " noreturn" } else { "" };
                    let va = if sig.variadic { if ps.is_empty() { "..." } else { ", ..." } } else { "" };
                    let ext = if matches!(abi.ret, ArgAbi::Scalar(_)) { crate::cabi::ext_attr(self.tcx(), &out) } else { "" };
                    let rd = if ext.is_empty() { r.clone() } else { format!("{} {}", ext, r) };
                    let decl = format!("declare {} {}({}{}) nounwind{}", rd, sym, ps.join(", "), va, noret);
                    self.g.declare(&decl);
                    if sig.variadic {
                        // 関数の型には属性を書けないので型だけを並べる
                        let bare: Vec<&str> = ps.iter().map(|p| p.split(' ').next().unwrap_or("ptr")).collect();
                        let fnty = format!("{} ({}{})", r, bare.join(", "), va);
                        format!("{} {}", fnty, sym)
                    } else {
                        sym
                    }
                } else {
                    match &self.self_sym {
                        Some((from, to)) if *from == sym => to.clone(),
                        _ => sym,
                    }
                }
            }
            Err(ptr) => ptr.clone(),
        };
        let call_ret = if ret_ty.is_never() { "void".to_string() } else { ret_llvm.clone() };
        let call_target = if fname.contains(" (") {
            fname.clone()
        } else {
            format!("{} {}", call_ret, fname)
        };
        if let Some(ArgAbi::Regs(rs)) = cabi.as_ref().map(|c| &c.ret) {
            let r = self.tmp();
            self.emit(&format!("{} = call {}({})", r, call_target, argv.join(", ")));
            let l = self.layout(&ret_ty);
            let tmp = self.alloca(16, l.align.max(8));
            if rs.len() == 1 {
                self.store(creg_prim(rs[0]), &r, &tmp);
            } else {
                for (k, rg) in rs.clone().iter().enumerate() {
                    let v = self.tmp();
                    self.emit(&format!("{} = extractvalue {} {}, {}", v, call_ret, r, k));
                    let q = self.gep(&tmp, 8 * k as u64);
                    self.store(creg_prim(*rg), &v, &q);
                }
            }
            self.memcpy(&dst.ptr, &tmp, l.size);
        } else if let Some((ty, bytes)) = cabi.as_ref().and_then(|c| c.ret.mem_llvm()) {
            let r = self.tmp();
            self.emit(&format!("{} = call {}({})", r, call_target, argv.join(", ")));
            let l = self.layout(&ret_ty);
            let tmp = self.alloca(bytes.max(l.size), l.align.max(8));
            self.emit(&format!("store {} {}, ptr {}", ty, r, tmp));
            self.memcpy(&dst.ptr, &tmp, l.size);
        } else if call_ret != "void" && !sret {
            let r = self.tmp();
            self.emit(&format!("{} = call {}({})", r, call_target, argv.join(", ")));
            let p = self.layout(&ret_ty).scalar.unwrap();
            self.store(p, &r, &dst.ptr);
        } else {
            self.emit(&format!("call {}({})", call_target, argv.join(", ")));
            if let (Some(p), true) = (&sret_ptr, overlaps) {
                let l = self.layout(&ret_ty);
                self.memcpy(&dst.ptr, p, l.size);
            }
        }
        match target {
            Some(b) => self.emit(&format!("br label %bb{}", b)),
            None => self.emit("unreachable"),
        }
    }

    fn intrinsic(&mut self, name: &str, substs: &Substs, args: &[Operand], dst: &PRef, _t: &Terminator) {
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
                    l.align.max(1).to_string()
                } else if is_slice {
                    let a = self.operand(&args[0]);
                    let m = match &a {
                        V::Mem(p) => {
                            let q = self.gep(p, 8);
                            self.load(Prim::I64, &q)
                        }
                        _ => "0".to_string(),
                    };
                    let stride = l.size.div_ceil(l.align.max(1)) * l.align.max(1);
                    let t = self.tmp();
                    self.emit(&format!("{} = mul i64 {}, {}", t, m, stride));
                    t
                } else {
                    l.size.to_string()
                };
                self.store(Prim::I64, &v, &dst.ptr);
            }
            "size_of" | "align_of" => {
                let l = self.layout(&ty0);
                let v = if name == "size_of" { l.size } else { l.align };
                self.store(Prim::I64, &v.to_string(), &dst.ptr);
            }
            "needs_drop" => {
                let v = self.tcx().may_need_drop(&ty0);
                self.store(Prim::I8, if v { "1" } else { "0" }, &dst.ptr);
            }
            "type_id" => {
                let v = self.tcx().type_id_of(&ty0);
                self.store(Prim::I128, &v.to_string(), &dst.ptr);
            }
            "type_name" => {
                let s = self.tcx().ty_str(&ty0);
                let g = self.g.str_global(s.as_bytes());
                self.store(Prim::Ptr, &g, &dst.ptr);
                let mp = self.gep(&dst.ptr, 8);
                self.store(Prim::I64, &s.len().to_string(), &mp);
            }
            "drop_in_place" if self.tcx().drop_slice_instance(&ty0).is_some() => {
                // スライス：(先頭, 長さ) を std の drop_slice に渡して要素を順に drop する
                let inst = self.tcx().drop_slice_instance(&ty0).unwrap();
                if let V::Mem(fp) = self.operand(&args[0]) {
                    let p = self.load(Prim::Ptr, &fp);
                    let q = self.gep(&fp, 8);
                    let n = self.load(Prim::I64, &q);
                    let sym = self.g.fn_sym(&inst);
                    self.emit(&format!("call void {}(ptr {}, i64 {})", sym, p, n));
                }
            }
            "drop_in_place" => {
                if self.tcx().may_need_drop(&ty0) {
                    let v = self.operand(&args[0]);
                    let p = self.to_scalar(&v, Prim::Ptr);
                    self.g.glue_needed.insert(ty0.clone());
                    let gi = Instance { kind: InstKind::DropGlue(ty0.clone()), substs: empty_substs() };
                    let sym = self.g.fn_sym(&gi);
                    self.emit(&format!("call void {}(ptr {})", sym, p));
                }
            }
            "ptr_read" => {
                let v = self.operand(&args[0]);
                let p = self.to_scalar(&v, Prim::Ptr);
                let l = self.layout(&ty0);
                match l.scalar {
                    Some(sp) => {
                        let x = self.load(sp, &p);
                        self.store(sp, &x, &dst.ptr);
                    }
                    None => self.memcpy(&dst.ptr.clone(), &p, l.size),
                }
            }
            "ptr_write" => {
                let pv = self.operand(&args[0]);
                let p = self.to_scalar(&pv, Prim::Ptr);
                let v = self.operand(&args[1]);
                self.store_to(&v, &p, &ty0);
            }
            "ptr_offset" | "ptr_offset_mut" => {
                let pv = self.operand(&args[0]);
                let p = self.to_scalar(&pv, Prim::Ptr);
                let nv = self.operand(&args[1]);
                let n = self.to_scalar(&nv, Prim::I64);
                let sz = self.layout(&ty0).size;
                let off = self.tmp();
                self.emit(&format!("{} = mul i64 {}, {}", off, n, sz));
                let r = self.tmp();
                self.emit(&format!("{} = getelementptr i8, ptr {}, i64 {}", r, p, off));
                self.store(Prim::Ptr, &r, &dst.ptr);
            }
            "copy_nonoverlapping" | "copy" => {
                let sv = self.operand(&args[0]);
                let s = self.to_scalar(&sv, Prim::Ptr);
                let dv = self.operand(&args[1]);
                let d = self.to_scalar(&dv, Prim::Ptr);
                let nv = self.operand(&args[2]);
                let n = self.to_scalar(&nv, Prim::I64);
                let sz = self.layout(&ty0).size;
                let bytes = self.tmp();
                self.emit(&format!("{} = mul i64 {}, {}", bytes, n, sz));
                let f = if name == "copy" { "memmove" } else { "memcpy" };
                self.emit(&format!("call void @llvm.{}.p0.p0.i64(ptr {}, ptr {}, i64 {}, i1 false)", f, d, s, bytes));
            }
            "slice_from_raw_parts" | "slice_from_raw_parts_mut" => {
                let pv = self.operand(&args[0]);
                let p = self.to_scalar(&pv, Prim::Ptr);
                let nv = self.operand(&args[1]);
                let n = self.to_scalar(&nv, Prim::I64);
                self.store(Prim::Ptr, &p, &dst.ptr);
                let mp = self.gep(&dst.ptr, 8);
                self.store(Prim::I64, &n, &mp);
            }
            "slice_len" | "slice_ptr" | "slice_ptr_mut" => {
                let v = self.operand(&args[0]);
                let V::Mem(fat) = v else { return };
                if name == "slice_len" {
                    let mp = self.gep(&fat, 8);
                    let n = self.load(Prim::I64, &mp);
                    self.store(Prim::I64, &n, &dst.ptr);
                } else {
                    let p = self.load(Prim::Ptr, &fat);
                    self.store(Prim::Ptr, &p, &dst.ptr);
                }
            }
            "str_from_utf8_unchecked" | "str_as_bytes" | "str_from_utf8_unchecked_mut" | "str_as_bytes_mut" | "transmute" | "black_box" => {
                let at = self.operand_ty(&args[0]);
                let v = self.operand(&args[0]);
                match (&v, dl.scalar) {
                    (V::Scalar(p, x), Some(dp)) if *p == dp => self.store(dp, x, &dst.ptr),
                    (V::Scalar(p, x), _) => {
                        let tmp = self.alloca(p.size(), p.size());
                        self.store(*p, x, &tmp);
                        self.memcpy(&dst.ptr.clone(), &tmp, dl.size);
                    }
                    (V::Mem(src), _) => {
                        let src = src.clone();
                        self.memcpy(&dst.ptr.clone(), &src, dl.size.min(self.layout(&at).size));
                    }
                    (V::Zst, _) => {}
                }
            }
            "forget" => {}
            // 書き込み先（dst）を何もしないまま残す
            "uninit" => {}
            "abort" => {
                if !self.g.bare() {
                    self.g.declare("declare void @tsr_abort() nounwind noreturn");
                }
                self.emit("call void @tsr_abort()");
            }
            "is_comptime" => self.store(Prim::I8, "0", &dst.ptr),
            "wrapping_add" | "wrapping_sub" | "wrapping_mul" => {
                let op = match name {
                    "wrapping_add" => BinOp::Add,
                    "wrapping_sub" => BinOp::Sub,
                    _ => BinOp::Mul,
                };
                let at = self.operand_ty(&args[0]);
                let a = self.operand(&args[0]);
                let b = self.operand(&args[1]);
                let r = self.binop(op, &at, &at, &a, &b);
                if let Some(p) = dl.scalar {
                    self.store(p, &r, &dst.ptr);
                }
            }
            "add_with_overflow" | "sub_with_overflow" | "mul_with_overflow" => {
                let op = match name {
                    "add_with_overflow" => BinOp::Add,
                    "sub_with_overflow" => BinOp::Sub,
                    _ => BinOp::Mul,
                };
                self.rvalue(&Rvalue::CheckedBinOp(op, args[0].clone(), args[1].clone()), dst);
            }
            "sqrt_f64" | "floor_f64" => {
                let f = if name == "sqrt_f64" { "sqrt" } else { "floor" };
                self.g.declare(&format!("declare double @llvm.{}.f64(double)", f));
                let v = self.operand(&args[0]);
                let x = self.to_scalar(&v, Prim::F64);
                let r = self.tmp();
                self.emit(&format!("{} = call double @llvm.{}.f64(double {})", r, f, x));
                self.store(Prim::F64, &r, &dst.ptr);
            }
            "type_info" => {
                match crate::interp::type_info_value(self.tcx(), &self.g.lcx, &ty0) {
                    Some(cv) => {
                        let v = self.const_value(&cv, &dst.ty);
                        self.store_to(&v, &dst.ptr.clone(), &dst.ty.clone());
                    }
                    None => {}
                }
            }
            "volatile_load" | "atomic_load" => {
                let pv = self.operand(&args[0]);
                let p = self.to_scalar(&pv, Prim::Ptr);
                let l = self.layout(&ty0);
                let sp = l.scalar.unwrap_or(Prim::I64);
                let t = self.tmp();
                if name == "volatile_load" {
                    self.emit(&format!("{} = load volatile {}, ptr {}, align {}", t, sp.llvm(), p, l.align));
                } else {
                    let o = match ord_of(substs) { 1 => 0, 3 => 2, x => x };
                    self.emit(&format!("{} = load atomic {}, ptr {} {}, align {}", t, sp.llvm(), p, llvm_ord(o), l.size));
                }
                self.store(sp, &t, &dst.ptr);
            }
            "volatile_store" | "atomic_store" => {
                let pv = self.operand(&args[0]);
                let p = self.to_scalar(&pv, Prim::Ptr);
                let l = self.layout(&ty0);
                let sp = l.scalar.unwrap_or(Prim::I64);
                let vv = self.operand(&args[1]);
                let v = self.to_scalar(&vv, sp);
                if name == "volatile_store" {
                    self.emit(&format!("store volatile {} {}, ptr {}, align {}", sp.llvm(), v, p, l.align));
                } else {
                    let o = match ord_of(substs) { 2 => 0, 3 => 1, x => x };
                    self.emit(&format!("store atomic {} {}, ptr {} {}, align {}", sp.llvm(), v, p, llvm_ord(o), l.size));
                }
            }
            "atomic_swap" | "atomic_fetch_add" | "atomic_fetch_sub" | "atomic_fetch_and" | "atomic_fetch_or" | "atomic_fetch_xor" => {
                let op = match name {
                    "atomic_swap" => "xchg",
                    "atomic_fetch_add" => "add",
                    "atomic_fetch_sub" => "sub",
                    "atomic_fetch_and" => "and",
                    "atomic_fetch_or" => "or",
                    _ => "xor",
                };
                let pv = self.operand(&args[0]);
                let p = self.to_scalar(&pv, Prim::Ptr);
                let sp = self.layout(&ty0).scalar.unwrap_or(Prim::I64);
                let vv = self.operand(&args[1]);
                let v = self.to_scalar(&vv, sp);
                let t = self.tmp();
                self.emit(&format!("{} = atomicrmw {} ptr {}, {} {} {}", t, op, p, sp.llvm(), v, llvm_ord(ord_of(substs))));
                self.store(sp, &t, &dst.ptr);
            }
            "atomic_cas" => {
                let pv = self.operand(&args[0]);
                let p = self.to_scalar(&pv, Prim::Ptr);
                let sp = self.layout(&ty0).scalar.unwrap_or(Prim::I64);
                let ov = self.operand(&args[1]);
                let o = self.to_scalar(&ov, sp);
                let nv = self.operand(&args[2]);
                let n = self.to_scalar(&nv, sp);
                let so = ord_of(substs);
                let fo = match so { 1 => 0, 3 => 2, x => x };
                let pair = self.tmp();
                self.emit(&format!("{} = cmpxchg ptr {}, {} {}, {} {} {} {}", pair, p, sp.llvm(), o, sp.llvm(), n, llvm_ord(so), llvm_ord(fo)));
                let t = self.tmp();
                self.emit(&format!("{} = extractvalue {{ {}, i1 }} {}, 0", t, sp.llvm(), pair));
                self.store(sp, &t, &dst.ptr);
            }
            "fence" => {
                let o = match ord_of(substs) { 0 => 4, x => x };
                self.emit(&format!("fence {}", llvm_ord(o)));
            }
            other => self.g.errors.push(format!("unknown intrinsic `{}`", other)),
        }
    }
}

/// 組込み関数の値引数（メモリオーダリング）
fn ord_of(substs: &Substs) -> u8 {
    substs.iter().find_map(|a| if let GenericArg::Const(Const::Val(v)) = a { Some(*v as u8) } else { None }).unwrap_or(4)
}

fn llvm_ord(o: u8) -> &'static str {
    match o {
        0 => "monotonic",
        1 => "release",
        2 => "acquire",
        3 => "acq_rel",
        _ => "seq_cst",
    }
}

/// 実行ファイルの入口：利用者の main を呼び、戻り値から終了コードを決める（12.1）
pub fn entry_point(gen: &mut LlvmGen, main: &Instance, report_err: Option<&Instance>) -> String {
    let tcx = gen.tcx;
    let body = tcx.instance_mir(main).unwrap();
    let rt = mono_ty(tcx, body.return_ty(), &main.substs);
    let sym = gen.fn_sym(main);
    let mut s = String::from("define i32 @tsr_main() #0 {\nentry:\n");
    let l = gen.layout(&rt);
    if l.is_zst() {
        let _ = writeln!(s, "  call void {}()\n  ret i32 0", sym);
    } else if let Some(rep) = report_err {
        // Result[(), E]：Err なら内容を表示して終了コード1
        let _ = writeln!(s, "  %r = alloca [{} x i8], align {}", l.size.max(1), l.align);
        match l.scalar {
            Some(p) => {
                let _ = writeln!(s, "  %v = call {} {}()\n  store {} %v, ptr %r", p.llvm(), sym, p.llvm());
            }
            None => {
                let _ = writeln!(s, "  call void {}(ptr %r)", sym);
            }
        }
        let err_idx = tcx.variant_index_by_name(tcx.lang_item("Result"), "Err");
        let (tag_load, err_ptr) = match &l.variants {
            Variants::Tagged { tag, tag_offset, variants } => {
                let off = variants[err_idx as usize].first().copied().unwrap_or(0);
                (
                    format!("  %tp = getelementptr inbounds i8, ptr %r, i64 {}\n  %tag = load {}, ptr %tp\n  %isok = icmp ne {} %tag, {}\n", tag_offset, tag.llvm(), tag.llvm(), err_idx),
                    off,
                )
            }
            _ => ("  %isok = icmp eq i8 1, 1\n".into(), 0),
        };
        s.push_str(&tag_load);
        let _ = writeln!(s, "  br i1 %isok, label %ok, label %err\nok:\n  ret i32 0\nerr:");
        let _ = writeln!(s, "  %ep = getelementptr inbounds i8, ptr %r, i64 {}", err_ptr);
        let _ = writeln!(s, "  %code = call i32 {}(ptr %ep)\n  ret i32 %code", gen.fn_sym(rep));
    } else {
        let _ = writeln!(s, "  call void {}()\n  ret i32 0", sym);
    }
    s.push_str("}\n");
    // ランタイムからパニック処理を呼ぶための入口
    if let Some(p) = tcx.lang("panic_impl") {
        let pi = Instance::item(p, empty_substs());
        let _ = writeln!(
            s,
            "\ndefine void @tsr_rt_panic(ptr %m, i64 %ml, ptr %l, i64 %ll) #0 {{\nentry:\n  %a = alloca [16 x i8], align 8\n  %b = alloca [16 x i8], align 8\n  store ptr %m, ptr %a\n  %a1 = getelementptr inbounds i8, ptr %a, i64 8\n  store i64 %ml, ptr %a1\n  store ptr %l, ptr %b\n  %b1 = getelementptr inbounds i8, ptr %b, i64 8\n  store i64 %ll, ptr %b1\n  call void {}(ptr %a, ptr %b)\n  unreachable\n}}",
            gen.fn_sym(&pi)
        );
    }
    s.push_str("\n!0 = !{!\"branch_weights\", i32 2000, i32 1}\n");
    dbg_wrappers(gen, s, if let InstKind::Item(d) = &main.kind { Some(*d) } else { None })
}

/// フリースタンディング用の補助：パニックの入口と、LLVM が暗黙に呼ぶ mem* 関数（C ランタイムの代わり）
/// 入口の関数（tsr_main・tsr_rt_panic）にデバッグ情報を付ける。デバッグ情報を持たない関数に利用者の関数が
/// インライン展開されると、最適化したビルドでその行の情報が消えるため（§15.4.3）
fn dbg_wrappers(gen: &mut LlvmGen, s: String, anchor: Option<DefId>) -> String {
    if gen.dbg.is_none() {
        return s;
    }
    let tcx = gen.tcx;
    let span = match anchor {
        Some(d) => tcx.def(d).span,
        None => match tcx.test_fns.first() {
            Some(d) => tcx.def(*d).span,
            None => return s,
        },
    };
    if span.is_dummy() {
        return s;
    }
    let (line, _) = tcx.sm.file(span.file).line_col(span.lo);
    let d = gen.dbg.as_mut().unwrap();
    let file = d.file(tcx, span.file);
    let mut out = String::with_capacity(s.len() + 256);
    let mut loc: Option<u32> = None;
    for l in s.lines() {
        if l.starts_with("define ") && l.ends_with(" #0 {") {
            let name = l.split('@').nth(1).and_then(|x| x.split('(').next()).unwrap_or("entry").to_string();
            let sp = d.subprogram(&name, file, line as u32);
            loc = Some(d.location(line as u32, 1, sp));
            out.push_str(&l[..l.len() - 1]);
            out.push_str(&format!("!dbg !{} {{\n", sp));
            continue;
        }
        if l == "}" {
            loc = None;
        }
        let t = l.trim_start();
        let is_call = t.starts_with("call ") || (t.starts_with('%') && t.contains(" = call "));
        match loc {
            Some(x) if is_call => {
                out.push_str(l);
                out.push_str(&format!(", !dbg !{}\n", x));
            }
            _ => {
                out.push_str(l);
                out.push('\n');
            }
        }
    }
    out
}

/// フリースタンディングで main を持つプログラムの `i32 tsr_main()`（戻り値が () の main のみ）
pub fn freestanding_main(gen: &mut LlvmGen, main: &Instance) -> String {
    let sym = gen.fn_sym(main);
    let body = gen.tcx.instance_mir(main).unwrap();
    let rt = mono_ty(gen.tcx, body.return_ty(), &main.substs);
    if !gen.layout(&rt).is_zst() {
        gen.errors.push("a freestanding `main` must return `()`".into());
        return String::new();
    }
    let s = format!("\ndefine i32 @tsr_main() #0 {{\nentry:\n  call void {}()\n  ret i32 0\n}}\n", sym);
    dbg_wrappers(gen, s, if let InstKind::Item(d) = &main.kind { Some(*d) } else { None })
}

pub fn freestanding_support(gen: &mut LlvmGen) -> String {
    let mut s = String::new();
    let Some(p) = gen.tcx.lang("panic_impl") else { return s };
    let ph = gen.fn_sym(&Instance::item(p, empty_substs()));
    // パニックは利用者の @panic_handler(msg: &str, loc: &str) -> ! に渡す
    let _ = writeln!(
        s,
        "define internal void @tsr_rt_panic(ptr %m, i64 %ml, ptr %l, i64 %ll) #0 {{\nentry:\n  %a = alloca [16 x i8], align 8\n  %b = alloca [16 x i8], align 8\n  store ptr %m, ptr %a\n  %a1 = getelementptr inbounds i8, ptr %a, i64 8\n  store i64 %ml, ptr %a1\n  store ptr %l, ptr %b\n  %b1 = getelementptr inbounds i8, ptr %b, i64 8\n  store i64 %ll, ptr %b1\n  call void {}(ptr %a, ptr %b)\n  unreachable\n}}",
        ph
    );
    let bounds = gen.str_global(b"index out of bounds");
    let abort = gen.str_global(b"abort");
    let _ = writeln!(s, "define internal void @tsr_panic_bounds(i64 %i, i64 %n, ptr %l, i64 %ll) #0 {{\nentry:\n  call void @tsr_rt_panic(ptr {}, i64 19, ptr %l, i64 %ll)\n  unreachable\n}}", bounds);
    let _ = writeln!(s, "define internal void @tsr_panic_msg(ptr %m, i64 %ml, ptr %l, i64 %ll) #0 {{\nentry:\n  call void @tsr_rt_panic(ptr %m, i64 %ml, ptr %l, i64 %ll)\n  unreachable\n}}");
    let _ = writeln!(s, "define internal void @tsr_abort() #0 {{\nentry:\n  call void @tsr_rt_panic(ptr {}, i64 5, ptr {}, i64 0)\n  unreachable\n}}", abort, abort);
    // バイト単位の素朴な実装。no-builtins で自分自身の呼出しに置き換えられるのを防ぐ
    s.push_str(r#"
define weak ptr @memcpy(ptr %d, ptr %s, i64 %n) #1 {
entry:
  br label %loop
loop:
  %i = phi i64 [ 0, %entry ], [ %i1, %body ]
  %c = icmp ult i64 %i, %n
  br i1 %c, label %body, label %done
body:
  %sp = getelementptr i8, ptr %s, i64 %i
  %dp = getelementptr i8, ptr %d, i64 %i
  %v = load i8, ptr %sp
  store i8 %v, ptr %dp
  %i1 = add i64 %i, 1
  br label %loop
done:
  ret ptr %d
}
define weak ptr @memset(ptr %d, i32 %c, i64 %n) #1 {
entry:
  %b = trunc i32 %c to i8
  br label %loop
loop:
  %i = phi i64 [ 0, %entry ], [ %i1, %body ]
  %k = icmp ult i64 %i, %n
  br i1 %k, label %body, label %done
body:
  %dp = getelementptr i8, ptr %d, i64 %i
  store i8 %b, ptr %dp
  %i1 = add i64 %i, 1
  br label %loop
done:
  ret ptr %d
}
define weak ptr @memmove(ptr %d, ptr %s, i64 %n) #1 {
entry:
  %lt = icmp ult ptr %d, %s
  br i1 %lt, label %fwd, label %bwd
fwd:
  %r = call ptr @memcpy(ptr %d, ptr %s, i64 %n)
  ret ptr %d
bwd:
  br label %bloop
bloop:
  %j = phi i64 [ %n, %bwd ], [ %j1, %bbody ]
  %z = icmp eq i64 %j, 0
  br i1 %z, label %done, label %bbody
bbody:
  %j1 = sub i64 %j, 1
  %sp = getelementptr i8, ptr %s, i64 %j1
  %dp = getelementptr i8, ptr %d, i64 %j1
  %v = load i8, ptr %sp
  store i8 %v, ptr %dp
  br label %bloop
done:
  ret ptr %d
}
define weak i32 @memcmp(ptr %a, ptr %b, i64 %n) #1 {
entry:
  br label %loop
loop:
  %i = phi i64 [ 0, %entry ], [ %i1, %next ]
  %c = icmp ult i64 %i, %n
  br i1 %c, label %body, label %eq
body:
  %ap = getelementptr i8, ptr %a, i64 %i
  %bp = getelementptr i8, ptr %b, i64 %i
  %x = load i8, ptr %ap
  %y = load i8, ptr %bp
  %ne = icmp ne i8 %x, %y
  %i1 = add i64 %i, 1
  br i1 %ne, label %diff, label %next
next:
  br label %loop
diff:
  %xz = zext i8 %x to i32
  %yz = zext i8 %y to i32
  %r = sub i32 %xz, %yz
  ret i32 %r
eq:
  ret i32 0
}
attributes #1 = { nounwind "no-builtins" }
"#);
    s.push_str("\n!0 = !{!\"branch_weights\", i32 2000, i32 1}\n");
    s
}

/// テスト用の入口：TSR_TEST_INDEX のテストを1つだけ実行する
pub fn test_entry_point(gen: &mut LlvmGen, tests: &[Instance]) -> String {
    let mut s = String::from("declare i64 @tsr_test_index()\ndefine i32 @tsr_main() #0 {\nentry:\n  %i = call i64 @tsr_test_index()\n  switch i64 %i, label %none [");
    for (i, _) in tests.iter().enumerate() {
        let _ = write!(s, " i64 {}, label %t{}", i, i);
    }
    s.push_str(" ]\nnone:\n  ret i32 2\n");
    for (i, t) in tests.iter().enumerate() {
        let _ = writeln!(s, "t{}:\n  call void {}()\n  ret i32 0", i, gen.fn_sym(t));
    }
    s.push_str("}\n");
    if let Some(p) = gen.tcx.lang("panic_impl") {
        let pi = Instance::item(p, empty_substs());
        let _ = writeln!(
            s,
            "\ndefine void @tsr_rt_panic(ptr %m, i64 %ml, ptr %l, i64 %ll) #0 {{\nentry:\n  %a = alloca [16 x i8], align 8\n  %b = alloca [16 x i8], align 8\n  store ptr %m, ptr %a\n  %a1 = getelementptr inbounds i8, ptr %a, i64 8\n  store i64 %ml, ptr %a1\n  store ptr %l, ptr %b\n  %b1 = getelementptr inbounds i8, ptr %b, i64 8\n  store i64 %ll, ptr %b1\n  call void {}(ptr %a, ptr %b)\n  unreachable\n}}",
            gen.fn_sym(&pi)
        );
    }
    s.push_str("\n!0 = !{!\"branch_weights\", i32 2000, i32 1}\n");
    dbg_wrappers(gen, s, None)
}

/// C の呼出し規約の 8 バイト分のレジスタの型
fn creg(r: Reg) -> &'static str {
    match r {
        Reg::Int => "i64",
        Reg::Sse => "double",
    }
}
fn creg_prim(r: Reg) -> Prim {
    match r {
        Reg::Int => Prim::I64,
        Reg::Sse => Prim::F64,
    }
}
/// レジスタで返す構造体の戻り値の型（1つならその型、2つなら構造体）
fn creg_agg(rs: &[Reg]) -> String {
    if rs.len() == 1 {
        creg(rs[0]).to_string()
    } else {
        format!("{{ {} }}", rs.iter().map(|r| creg(*r)).collect::<Vec<_>>().join(", "))
    }
}

/// CodeView（Windows）の関数名：`a::Shape::area`、型引数があれば `std::vec::Vec::push<i32>`、
/// クロージャは `a::main::{closure#0}`。デバッガ（Visual Studio・WinDbg）は `::` で区切った名前で関数を探す
fn codeview_name(tcx: &Tcx, inst: &crate::mono::Instance, linkage: &str) -> String {
    let path = |d: DefId| tcx.def_path(d).replace('.', "::");
    let args: Vec<String> = inst.substs.iter().filter_map(|a| match a { GenericArg::Ty(t) => Some(tcx.ty_str(t)), _ => None }).collect();
    let targs = if args.is_empty() { String::new() } else { format!("<{}>", args.join(", ")) };
    match &inst.kind {
        InstKind::Item(d) => format!("{}{}", path(*d), targs),
        InstKind::Closure(d, e) => format!("{}::{{closure#{}}}{}", path(*d), e, targs),
        _ => linkage.to_string(),
    }
}
