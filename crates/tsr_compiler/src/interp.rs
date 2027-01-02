//! MIR インタプリタ（詳細設計書 8章）。
//!
//! メモリは「割当て単位ごとの独立したバイト列」で表し、ポインタは「割当てID＋オフセット」
//! で持つ（来歴 provenance）。範囲外アクセス・解放後使用・未初期化の読み出しを確実に検出する。
//! コンパイル時評価（サンドボックス、I/O 禁止、命令数・メモリ・呼出し深さの上限）と、
//! プログラム全体を実行して未定義動作を検出するモード（tsr run --interp）の両方に使う。

use crate::ctx::*;
use crate::layout::{Layout, LayoutCx, Prim, Variants};
use crate::mir::*;
use crate::mono::{mono_ty, InstKind, Instance};
use crate::ty::*;
use std::collections::{BTreeMap, HashMap};
use std::io::Write as _;
use std::rc::Rc;
use tsr_diag::{Diagnostic, Span};
use tsr_syntax::ast::BinOp;

// ---------------- 評価結果（コード生成に渡す定数） ----------------

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
pub struct ConstAlloc {
    pub bytes: Vec<u8>,
    /// (オフセット, 指す先, 指す先でのオフセット)
    pub relocs: Vec<(u64, Rc<ConstAlloc>, u64)>,
    pub align: u64,
    /// (オフセット, 関数)：関数ポインタ。コード生成は関数のアドレスを書き込む
    #[serde(default)]
    pub fn_relocs: Vec<(u64, crate::mono::Instance)>,
}

impl ConstAlloc {
    pub fn plain(bytes: Vec<u8>, relocs: Vec<(u64, Rc<ConstAlloc>, u64)>, align: u64) -> ConstAlloc {
        ConstAlloc { bytes, relocs, align, fn_relocs: vec![] }
    }
    /// この値（とそこから指す定数）が指す関数をすべて集める
    pub fn collect_fns(&self, out: &mut Vec<crate::mono::Instance>) {
        let mut seen: Vec<*const ConstAlloc> = vec![];
        fn walk(a: &ConstAlloc, out: &mut Vec<crate::mono::Instance>, seen: &mut Vec<*const ConstAlloc>) {
            if seen.contains(&(a as *const ConstAlloc)) {
                return;
            }
            seen.push(a as *const ConstAlloc);
            for (_, i) in &a.fn_relocs {
                out.push(i.clone());
            }
            for (_, t, _) in &a.relocs {
                walk(t, out, seen);
            }
        }
        walk(self, out, &mut seen);
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct ConstValue {
    pub alloc: Rc<ConstAlloc>,
}

// ---------------- メモリ ----------------

type AllocId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AllocKind {
    Stack,
    Heap,
    Static,
}

#[derive(Clone, Debug)]
struct Alloc {
    data: Vec<u8>,
    init: Vec<bool>,
    prov: BTreeMap<usize, AllocId>,
    kind: AllocKind,
    live: bool,
    align: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ptr {
    alloc: Option<AllocId>,
    off: u64,
}

#[derive(Clone, Debug, Default)]
struct Bytes {
    data: Vec<u8>,
    init: Vec<bool>,
    prov: Vec<(usize, AllocId)>,
}

impl Bytes {
    fn zeroed(n: usize) -> Bytes {
        Bytes { data: vec![0; n], init: vec![true; n], prov: vec![] }
    }
    fn from_u128(v: u128, n: usize) -> Bytes {
        let mut b = Bytes::zeroed(n);
        b.data.copy_from_slice(&v.to_le_bytes()[..n]);
        b
    }
    fn to_u128(&self) -> u128 {
        let mut a = [0u8; 16];
        a[..self.data.len().min(16)].copy_from_slice(&self.data[..self.data.len().min(16)]);
        u128::from_le_bytes(a)
    }
    fn ptr(&self, at: usize) -> Ptr {
        let mut a = [0u8; 8];
        a.copy_from_slice(&self.data[at..at + 8]);
        let off = u64::from_le_bytes(a);
        let alloc = self.prov.iter().find(|(o, _)| *o == at).map(|x| x.1);
        match alloc {
            Some(id) => Ptr { alloc: Some(id), off },
            None => Ptr { alloc: None, off },
        }
    }
    fn set_ptr(&mut self, at: usize, p: Ptr) {
        self.data[at..at + 8].copy_from_slice(&p.off.to_le_bytes());
        for i in at..at + 8 {
            self.init[i] = true;
        }
        self.prov.retain(|(o, _)| *o != at);
        if let Some(a) = p.alloc {
            self.prov.push((at, a));
        }
    }
    fn slice(&self, at: usize, n: usize) -> Bytes {
        Bytes {
            data: self.data[at..at + n].to_vec(),
            init: self.init[at..at + n].to_vec(),
            prov: self.prov.iter().filter(|(o, _)| *o >= at && *o < at + n).map(|(o, a)| (o - at, *a)).collect(),
        }
    }
    fn write(&mut self, at: usize, b: &Bytes) {
        let n = b.data.len();
        self.data[at..at + n].copy_from_slice(&b.data);
        self.init[at..at + n].copy_from_slice(&b.init);
        self.prov.retain(|(o, _)| *o < at || *o >= at + n);
        for (o, a) in &b.prov {
            self.prov.push((o + at, *a));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// コンパイル時評価：I/O 禁止、利用者コードの unsafe 禁止
    Comptime,
    /// プログラム全体の実行（未定義動作の検出）
    Run,
}

pub struct Interp<'a> {
    tcx: &'a Tcx,
    lcx: &'a LayoutCx,
    mode: Mode,
    allocs: Vec<Alloc>,
    steps: u64,
    max_steps: u64,
    mem_used: u64,
    max_mem: u64,
    depth: u32,
    max_depth: u32,
    str_cache: HashMap<Vec<u8>, AllocId>,
    statics: HashMap<DefId, AllocId>,
    pub out: Vec<u8>,
    panic_hook: Option<Ptr>,
    /// std.process で起動した子プロセス（pid → 子）
    children: HashMap<i64, std::process::Child>,
    /// spawn（tsr_spawn_stdio）で作った子のパイプ（番号 → 端）
    pipes: HashMap<i64, ChildPipe>,
    next_pipe: i64,
    /// std.net のソケット（番号 → ソケット。番号は next_pipe と共有する）
    socks: HashMap<i64, NetSock>,
    /// 直前に失敗した OS の操作の誤り（tsr_last_os_error の値、§13.9.1）
    last_os: i64,
    panicking: bool,
    fn_ptrs: Vec<Instance>,
    /// std.thread で作ったスレッド：(関数ポインタ, 引数)。実行を始めたら None。
    /// インタプリタはスレッドを協調的に動かす：join・待機（futex）・sleep・yield のときに、まだ動いていないスレッドを最後まで実行する
    threads: Vec<Option<(Ptr, Ptr)>>,
    /// スレッドごとの値（std.thread.LocalKey）の (ポインタ, 後始末の関数)。実行中のスレッドの入れ子に合わせて積む（先頭は最初のスレッド）
    tls: Vec<(Ptr, Ptr)>,
    /// sleep で進めた単調時計の量（ナノ秒）。インタプリタは実際には待たず、時計だけ進める
    sleep_offset: u128,
    /// vtable（項目の列）。トレイトオブジェクトの vtable へのポインタは VTABLE_BASE + 番号で表す
    vtables: Vec<Vec<Bytes>>,
    vtable_ids: HashMap<(Ty, Ty), usize>,
    call_stack: Vec<(DefId, Span)>,
    pub exit_code: Option<i32>,
}

/// 子プロセスのパイプの端（インタプリタの std.process）
enum ChildPipe {
    In(std::process::ChildStdin),
    Out(std::process::ChildStdout),
    Err(std::process::ChildStderr),
}

/// std.net のソケット（ランタイムの tsr_net_* の番号 → 処理系のソケット）
enum NetSock {
    Tcp(std::net::TcpStream),
    Listen(std::net::TcpListener),
    Udp(std::net::UdpSocket),
}

/// io::Error をランタイムと同じ負の値（-種類、§13.9.6）にする
fn net_code(e: &std::io::Error) -> i64 {
    use std::io::ErrorKind as K;
    match e.kind() {
        K::ConnectionRefused => -2,
        K::ConnectionReset => -3,
        K::AddrInUse => -4,
        K::AddrNotAvailable => -5,
        K::TimedOut | K::WouldBlock => -6,
        K::NotConnected => -8,
        K::BrokenPipe => -9,
        K::InvalidInput => -10,
        K::ConnectionAborted => -12,
        K::PermissionDenied => -13,
        _ => -1,
    }
}

/// io::Error を tsr_last_os_error の値（(OS の番号 << 8) | 種類、§13.9.1）にする
fn os_code(e: &std::io::Error) -> i64 {
    use std::io::ErrorKind as K;
    let k = match e.kind() {
        K::NotFound => 11,
        K::PermissionDenied => 13,
        K::AlreadyExists => 14,
        K::InvalidInput => 10,
        K::BrokenPipe => 9,
        _ => 1,
    };
    ((e.raw_os_error().unwrap_or(0) as i64) << 8) | k
}

/// 32 バイトのアドレス（runtime/tsr_rt.c の net_to_sa と同じ形）
fn net_dec(a: &[u8]) -> std::net::SocketAddr {
    let port = u16::from_le_bytes([a[2], a[3]]);
    if a[0] == 6 {
        let mut o = [0u8; 16];
        o.copy_from_slice(&a[12..28]);
        let scope = u32::from_le_bytes([a[4], a[5], a[6], a[7]]);
        let flow = u32::from_le_bytes([a[8], a[9], a[10], a[11]]);
        std::net::SocketAddr::V6(std::net::SocketAddrV6::new(o.into(), port, flow, scope))
    } else {
        std::net::SocketAddr::V4(std::net::SocketAddrV4::new([a[12], a[13], a[14], a[15]].into(), port))
    }
}

fn net_enc(s: &std::net::SocketAddr) -> Vec<u8> {
    let mut a = vec![0u8; 32];
    a[2..4].copy_from_slice(&s.port().to_le_bytes());
    match s {
        std::net::SocketAddr::V4(v) => {
            a[0] = 4;
            a[12..16].copy_from_slice(&v.ip().octets());
        }
        std::net::SocketAddr::V6(v) => {
            a[0] = 6;
            a[4..8].copy_from_slice(&v.scope_id().to_le_bytes());
            a[8..12].copy_from_slice(&v.flowinfo().to_le_bytes());
            a[12..28].copy_from_slice(&v.ip().octets());
        }
    }
    a
}

pub enum Halt {
    Error(String, Span),
    Panic(String),
    Exit(i32),
}

type R<T> = Result<T, Halt>;

struct Frame {
    locals: Vec<Option<AllocId>>,
    tys: Vec<Ty>,
    substs: Substs,
}

#[derive(Clone, Debug)]
struct PlaceRef {
    ptr: Ptr,
    meta: Option<u64>,
    ty: Ty,
    variant: Option<u32>,
}

// 整数にしたポインタは ((割当て番号 + 1) << 32) | オフセット。割当て番号は実行中に増え続ける
// （局所変数の領域も割り当てる）ので、関数ポインタ・vtable の番号はそれより十分上に置く
const FN_PTR_BASE: u64 = 0x7000_0000_0000_0000;
const VTABLE_BASE: u64 = 0x7800_0000_0000_0000;

impl<'a> Interp<'a> {
    pub fn new(tcx: &'a Tcx, lcx: &'a LayoutCx, mode: Mode) -> Self {
        let o = &tcx.opts;
        Interp {
            tcx,
            lcx,
            mode,
            allocs: vec![],
            steps: 0,
            max_steps: if mode == Mode::Comptime { if o.comptime_max_steps > 0 { o.comptime_max_steps } else { 100_000_000 } } else { u64::MAX },
            mem_used: 0,
            max_mem: if mode == Mode::Comptime { if o.comptime_max_memory > 0 { o.comptime_max_memory } else { 512 << 20 } } else { 8 << 30 },
            depth: 0,
            max_depth: if mode == Mode::Comptime { if o.comptime_max_depth > 0 { o.comptime_max_depth } else { 1024 } } else { 20000 },
            str_cache: HashMap::new(),
            statics: HashMap::new(),
            out: vec![],
            panic_hook: None,
            children: HashMap::new(),
            pipes: HashMap::new(),
            next_pipe: 1 << 40,
            socks: HashMap::new(),
            last_os: 1,
            panicking: false,
            fn_ptrs: vec![],
            threads: vec![],
            tls: vec![(Ptr { alloc: None, off: 0 }, Ptr { alloc: None, off: 0 })],
            sleep_offset: 0,
            vtables: vec![],
            vtable_ids: HashMap::new(),
            call_stack: vec![],
            exit_code: None,
        }
    }

    fn layout(&self, t: &Ty) -> Rc<Layout> {
        self.lcx.of(self.tcx, t)
    }

    fn err<T>(&self, msg: impl Into<String>, span: Span) -> R<T> {
        Err(Halt::Error(msg.into(), span))
    }

    fn alloc(&mut self, size: u64, align: u64, kind: AllocKind, span: Span) -> R<AllocId> {
        self.mem_used += size;
        if self.mem_used > self.max_mem {
            return self.err(format!("memory limit exceeded ({} bytes)", self.max_mem), span);
        }
        self.allocs.push(Alloc {
            data: vec![0; size as usize],
            init: vec![false; size as usize],
            prov: BTreeMap::new(),
            kind,
            live: true,
            align,
        });
        Ok(self.allocs.len() - 1)
    }

    fn check_access(&self, p: Ptr, n: u64, span: Span) -> R<AllocId> {
        let Some(a) = p.alloc else {
            if n == 0 {
                return Ok(usize::MAX);
            }
            return self.err(if p.off == 0 { "null pointer dereference".to_string() } else { "dereference of a dangling pointer (no allocation)".to_string() }, span);
        };
        let al = &self.allocs[a];
        if !al.live {
            return self.err("use after free: the allocation has already been freed", span);
        }
        if p.off + n > al.data.len() as u64 {
            return self.err(format!("out-of-bounds memory access: offset {} + {} exceeds allocation of {} bytes", p.off, n, al.data.len()), span);
        }
        Ok(a)
    }

    fn read(&self, p: Ptr, n: u64, span: Span) -> R<Bytes> {
        let a = self.check_access(p, n, span)?;
        if n == 0 {
            return Ok(Bytes::default());
        }
        let al = &self.allocs[a];
        let o = p.off as usize;
        let n = n as usize;
        Ok(Bytes {
            data: al.data[o..o + n].to_vec(),
            init: al.init[o..o + n].to_vec(),
            prov: al.prov.range(o..o + n).map(|(k, v)| (k - o, *v)).collect(),
        })
    }

    fn write(&mut self, p: Ptr, b: &Bytes, span: Span) -> R<()> {
        let n = b.data.len() as u64;
        let a = self.check_access(p, n, span)?;
        if n == 0 {
            return Ok(());
        }
        if self.allocs[a].kind == AllocKind::Static {
            return self.err("write to read-only (static) memory", span);
        }
        let al = &mut self.allocs[a];
        let o = p.off as usize;
        al.data[o..o + n as usize].copy_from_slice(&b.data);
        al.init[o..o + n as usize].copy_from_slice(&b.init);
        let keys: Vec<usize> = al.prov.range(o.saturating_sub(7)..o + n as usize).map(|(k, _)| *k).collect();
        for k in keys {
            al.prov.remove(&k);
        }
        for (off, id) in &b.prov {
            al.prov.insert(o + off, *id);
        }
        Ok(())
    }

    fn read_scalar(&self, p: Ptr, n: u64, span: Span) -> R<Bytes> {
        let b = self.read(p, n, span)?;
        if b.init.iter().any(|x| !x) {
            return self.err("read of uninitialized memory", span);
        }
        Ok(b)
    }

    fn static_str(&mut self, s: &[u8]) -> R<AllocId> {
        if let Some(a) = self.str_cache.get(s) {
            return Ok(*a);
        }
        let a = self.alloc(s.len() as u64, 1, AllocKind::Static, Span::DUMMY)?;
        self.allocs[a].data.copy_from_slice(s);
        self.allocs[a].init.iter_mut().for_each(|x| *x = true);
        self.str_cache.insert(s.to_vec(), a);
        Ok(a)
    }

    fn fat(&self, p: Ptr, meta: u64) -> Bytes {
        let mut b = Bytes::zeroed(16);
        b.set_ptr(0, p);
        b.data[8..16].copy_from_slice(&meta.to_le_bytes());
        b
    }

    /// 具体型 concrete を dyn_ty として使うときの vtable の番号（配置は dynobj.rs）
    fn vtable(&mut self, concrete: &Ty, dyn_ty: &Ty) -> u64 {
        let key = (concrete.clone(), dyn_ty.clone());
        if let Some(i) = self.vtable_ids.get(&key) {
            return VTABLE_BASE + *i as u64;
        }
        let l = self.layout(concrete);
        let ptr_bytes = |p: Ptr| {
            let mut b = Bytes::zeroed(8);
            b.set_ptr(0, p);
            b
        };
        let mut v = vec![ptr_bytes(self.fn_ptr(Instance { kind: InstKind::DropGlue(concrete.clone()), substs: empty_substs() }))];
        v.push(Bytes::from_u128(l.size as u128, 8));
        v.push(Bytes::from_u128(l.align.max(1) as u128, 8));
        for m in self.tcx.vtable_methods(concrete, dyn_ty) {
            let p = self.fn_ptr(m);
            v.push(ptr_bytes(p));
        }
        for sup in self.tcx.vtable_supers(concrete, dyn_ty) {
            let id = self.vtable(concrete, &sup);
            v.push(Bytes::from_u128(id as u128, 8));
        }
        self.vtables.push(v);
        self.vtable_ids.insert(key, self.vtables.len() - 1);
        VTABLE_BASE + (self.vtables.len() - 1) as u64
    }

    fn fn_ptr(&mut self, inst: Instance) -> Ptr {
        let idx = match self.fn_ptrs.iter().position(|i| *i == inst) {
            Some(i) => i,
            None => {
                self.fn_ptrs.push(inst);
                self.fn_ptrs.len() - 1
            }
        };
        Ptr { alloc: None, off: FN_PTR_BASE + idx as u64 * 16 }
    }

    /// まだ動いていないスレッド i を最後まで実行する（協調的なスレッド）
    fn run_thread(&mut self, i: usize, span: Span) -> R<()> {
        let Some((f, arg)) = self.threads[i].take() else {
            return Ok(());
        };
        self.tls.push((Ptr { alloc: None, off: 0 }, Ptr { alloc: None, off: 0 }));
        let r = self.call_fn_ptr(f, arg, span);
        self.tls.pop();
        r
    }

    /// 関数ポインタ f（fn(*mut u8)）を arg で呼ぶ
    fn call_fn_ptr(&mut self, f: Ptr, arg: Ptr, span: Span) -> R<()> {
        if f.alloc.is_some()
            || f.off < FN_PTR_BASE
            || ((f.off - FN_PTR_BASE) / 16) as usize >= self.fn_ptrs.len()
        {
            return self.err("thread started with an invalid function pointer", span);
        }
        let inst = self.fn_ptrs[((f.off - FN_PTR_BASE) / 16) as usize].clone();
        let mut a = Bytes::zeroed(8);
        a.set_ptr(0, arg);
        self.call_instance(&inst, vec![a], span)?;
        Ok(())
    }

    // ---------------- entry points ----------------

    pub fn call_instance(&mut self, inst: &Instance, args: Vec<Bytes>, span: Span) -> R<Bytes> {
        self.depth += 1;
        if self.depth > self.max_depth {
            self.depth -= 1;
            let trace: Vec<String> = self.call_stack.iter().rev().take(10).map(|(d, _)| self.tcx.def_path(*d)).collect();
            return self.err(format!("call depth limit {} exceeded (recent calls: {})", self.max_depth, trace.join(" <- ")), span);
        }
        let r = self.call_inner(inst, args, span);
        self.depth -= 1;
        r
    }

    fn call_inner(&mut self, inst: &Instance, args: Vec<Bytes>, span: Span) -> R<Bytes> {
        // vtable の解放処理
        if let InstKind::DropGlue(t) = &inst.kind {
            if let Some(a) = args.first() {
                let p = a.ptr(0);
                self.drop_in_place(p, t, span)?;
            }
            return Ok(Bytes::zeroed(0));
        }
        if let InstKind::Item(d) = &inst.kind {
            let sig = self.tcx.fn_sigs.get(d);
            if let Some(sig) = sig {
                if sig.abi_c && !sig.has_body {
                    return self.extern_call(*d, &args, span);
                }
            }
        }
        let body = match self.tcx.instance_mir(inst) {
            Some(b) => b,
            None => return self.err(format!("cannot evaluate `{}`: no body available", self.inst_name(inst)), span),
        };
        let owner = body.owner;
        self.call_stack.push((owner, span));
        let r = self.run_body(&body, &inst.substs, args);
        self.call_stack.pop();
        r
    }

    fn inst_name(&self, inst: &Instance) -> String {
        match &inst.kind {
            InstKind::Item(d) | InstKind::Intrinsic(d) => self.tcx.def_path(*d),
            InstKind::Closure(d, _) => format!("{}::{{closure}}", self.tcx.def_path(*d)),
            InstKind::DropGlue(t) => format!("drop<{}>", self.tcx.ty_str(t)),
            InstKind::FnShim(c, d) => format!("<{} as {}>::call", self.tcx.ty_str(c), self.tcx.ty_str(d)),
            InstKind::CloneShim(t) => format!("<{} as Clone>::clone", self.tcx.ty_str(t)),
            InstKind::LocShim(d) => format!("{}::{{reify shim}}", self.tcx.def_path(*d)),
        }
    }

    fn is_library(&self, d: DefId) -> bool {
        let p = self.tcx.def(d).package;
        self.tcx.packages.get(p as usize).map(|x| x.is_std).unwrap_or(false)
    }

    fn run_body(&mut self, body: &Body, substs: &Substs, args: Vec<Bytes>) -> R<Bytes> {
        let tys: Vec<Ty> = body.locals.iter().map(|l| mono_ty(self.tcx, &l.ty, substs)).collect();
        let mut frame = Frame { locals: vec![None; body.locals.len()], tys, substs: substs.clone() };
        // 戻り値と引数は最初から領域を持つ
        for i in 0..=body.arg_count {
            let l = self.layout(&frame.tys[i].clone());
            let a = self.alloc(l.size, l.align, AllocKind::Stack, body.span)?;
            frame.locals[i] = Some(a);
        }
        for (i, a) in args.into_iter().enumerate() {
            let id = frame.locals[i + 1].unwrap();
            if !a.data.is_empty() {
                self.write(Ptr { alloc: Some(id), off: 0 }, &a, body.span)?;
            }
        }
        let user_code = !self.is_library(body.owner);
        let mut bb: BB = 0;
        loop {
            let blk = &body.blocks[bb as usize];
            if blk.is_unsafe && self.mode == Mode::Comptime && user_code {
                return self.err("`unsafe` code cannot run at compile time", blk.term().span);
            }
            for st in &blk.stmts {
                self.steps += 1;
                if self.steps > self.max_steps {
                    return self.err(format!("instruction limit of {} exceeded (possible infinite loop); raise it with `[comptime] max_steps` in Tsurugi.toml", self.max_steps), st.span);
                }
                self.stmt(&mut frame, st)?;
            }
            let t = blk.term();
            self.steps += 1;
            match &t.kind {
                TermKind::Goto(b) => bb = *b,
                TermKind::SwitchInt { discr, targets, otherwise } => {
                    let v = self.operand(&mut frame, discr, t.span)?;
                    if v.init.iter().any(|x| !x) {
                        return self.err("branch on uninitialized value", t.span);
                    }
                    let x = v.to_u128();
                    bb = targets.iter().find(|(val, _)| *val == x).map(|x| x.1).unwrap_or(*otherwise);
                }
                TermKind::Return => {
                    let rid = frame.locals[0].unwrap();
                    let n = self.layout(&frame.tys[0].clone()).size;
                    let r = self.read(Ptr { alloc: Some(rid), off: 0 }, n, t.span)?;
                    for a in frame.locals.iter().flatten() {
                        self.allocs[*a].live = false;
                        self.mem_used = self.mem_used.saturating_sub(self.allocs[*a].data.len() as u64);
                    }
                    return Ok(r);
                }
                TermKind::Unreachable => return self.err("entered unreachable code (undefined behavior)", t.span),
                TermKind::Drop { place, target } => {
                    let pr = self.place(&mut frame, place, t.span)?;
                    self.drop_in_place(pr.ptr, &pr.ty, t.span)?;
                    bb = *target;
                }
                TermKind::Assert { cond, expected, msg, target } => {
                    let v = self.operand(&mut frame, cond, t.span)?;
                    if (v.to_u128() != 0) != *expected {
                        let m = match msg {
                            AssertMsg::Bounds { len, index } => {
                                let l = self.operand(&mut frame, len, t.span)?.to_u128();
                                let i = self.operand(&mut frame, index, t.span)?.to_u128();
                                format!("index out of bounds: the len is {} but the index is {}", l, i)
                            }
                            AssertMsg::Overflow(op) => format!("attempt to {} with overflow", match op {
                                BinOp::Add => "add",
                                BinOp::Sub => "subtract",
                                BinOp::Mul => "multiply",
                                BinOp::Div => "divide",
                                BinOp::Shl => "shift left",
                                BinOp::Shr => "shift right",
                                _ => "compute",
                            }),
                            AssertMsg::NegOverflow => "attempt to negate with overflow".into(),
                            AssertMsg::DivZero => "attempt to divide by zero".into(),
                            AssertMsg::RemZero => "attempt to calculate the remainder with a divisor of zero".into(),
                        };
                        let loc = match body.caller_loc {
                            Some(l) => {
                                let a = frame.locals[l as usize].unwrap();
                                let b = self.read(Ptr { alloc: Some(a), off: 0 }, 16, t.span)?;
                                let n = u64::from_le_bytes(b.data[8..16].try_into().unwrap());
                                String::from_utf8_lossy(&self.read(b.ptr(0), n, t.span)?.data).into_owned()
                            }
                            None => self.loc_str(t.span),
                        };
                        return self.do_panic(m, loc, t.span);
                    }
                    bb = *target;
                }
                TermKind::Call { func, args, dest, target } => {
                    self.call_term(&mut frame, func, args, dest, t.span)?;
                    match target {
                        Some(b) => bb = *b,
                        None => return self.err("returned from a function that never returns", t.span),
                    }
                }
            }
        }
    }

    fn do_panic(&mut self, msg: String, loc: String, span: Span) -> R<Bytes> {
        if self.mode == Mode::Comptime {
            return Err(Halt::Panic(format!("{} (at {})", msg, loc)));
        }
        // 実行モード：std のパニック処理を呼ぶ（フックを含む）
        let p = self.tcx.lang_item("panic_impl");
        let ma = self.static_str(msg.as_bytes())?;
        let la = self.static_str(loc.as_bytes())?;
        let m = self.fat(Ptr { alloc: Some(ma), off: 0 }, msg.len() as u64);
        let l = self.fat(Ptr { alloc: Some(la), off: 0 }, loc.len() as u64);
        self.call_instance(&Instance::item(p, empty_substs()), vec![m, l], span)
    }

    fn loc_str(&self, span: Span) -> String {
        if span.is_dummy() {
            return "<unknown>".into();
        }
        let f = self.tcx.sm.file(span.file);
        let (l, c) = f.line_col(span.lo);
        format!("{}:{}:{}", f.path, l, c)
    }

    // ---------------- places / operands ----------------

    fn local_alloc(&mut self, f: &mut Frame, l: Local, span: Span) -> R<AllocId> {
        if let Some(a) = f.locals[l as usize] {
            if self.allocs[a].live {
                return Ok(a);
            }
        }
        let t = f.tys[l as usize].clone();
        let lay = self.layout(&t);
        let a = self.alloc(lay.size, lay.align, AllocKind::Stack, span)?;
        f.locals[l as usize] = Some(a);
        Ok(a)
    }

    fn field_ty(&self, t: &Ty, variant: Option<u32>, i: u32, fallback: &Ty, substs: &Substs) -> Ty {
        match t.kind() {
            TyKind::Adt(d, s) => {
                let a = self.tcx.adt(*d);
                match a.variants.get(variant.unwrap_or(0) as usize).and_then(|v| v.fields.get(i as usize)) {
                    Some(f) => mono_ty(self.tcx, &f.ty, s),
                    None => mono_ty(self.tcx, fallback, substs),
                }
            }
            TyKind::Tuple(v) => v.get(i as usize).cloned().unwrap_or_else(Ty::error),
            TyKind::Closure(..) => t.closure_upvars().and_then(|v| v.get(i as usize).cloned()).unwrap_or_else(Ty::error),
            _ => mono_ty(self.tcx, fallback, substs),
        }
    }

    fn place(&mut self, f: &mut Frame, p: &Place, span: Span) -> R<PlaceRef> {
        let a = self.local_alloc(f, p.local, span)?;
        let mut r = PlaceRef { ptr: Ptr { alloc: Some(a), off: 0 }, meta: None, ty: f.tys[p.local as usize].clone(), variant: None };
        for pr in p.proj.iter() {
            r = match pr {
                Proj::Deref => {
                    let pointee = r.ty.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error);
                    if self.tcx.is_unsized(&pointee) {
                        let b = self.read_scalar(r.ptr, 16, span)?;
                        let ptr = b.ptr(0);
                        let meta = u64::from_le_bytes(b.data[8..16].try_into().unwrap());
                        PlaceRef { ptr, meta: Some(meta), ty: pointee, variant: None }
                    } else {
                        let b = self.read_scalar(r.ptr, 8, span)?;
                        let ptr = b.ptr(0);
                        let sz = self.layout(&pointee).size;
                        if sz > 0 {
                            self.check_access(ptr, sz, span)?;
                        }
                        PlaceRef { ptr, meta: None, ty: pointee, variant: None }
                    }
                }
                Proj::Field(i, fty) => {
                    let off = self.lcx.field_offset(self.tcx, &r.ty, r.variant, *i);
                    let ft = self.field_ty(&r.ty, r.variant, *i, fty, &f.substs);
                    // 大きさが実行時に決まる構造体のフィールド：長さを引き継ぐ
                    let meta = if ft.is_unsized() { r.meta } else { None };
                    PlaceRef { ptr: Ptr { alloc: r.ptr.alloc, off: r.ptr.off + off }, meta, ty: ft, variant: None }
                }
                Proj::Index(l) => {
                    let la = self.local_alloc(f, *l, span)?;
                    let idx = self.read_scalar(Ptr { alloc: Some(la), off: 0 }, 8, span)?.to_u128() as u64;
                    let et = match r.ty.kind() {
                        TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                        _ => Ty::error(),
                    };
                    let el = self.layout(&et);
                    let stride = el.size.div_ceil(el.align.max(1)) * el.align.max(1);
                    PlaceRef { ptr: Ptr { alloc: r.ptr.alloc, off: r.ptr.off + idx * stride }, meta: None, ty: et, variant: None }
                }
                Proj::ConstIndex(i) => {
                    let et = match r.ty.kind() {
                        TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                        _ => Ty::error(),
                    };
                    let st = self.layout(&et).size;
                    PlaceRef { ptr: Ptr { alloc: r.ptr.alloc, off: r.ptr.off + i * st }, meta: None, ty: et, variant: None }
                }
                Proj::ConstIndexEnd(k, _) => {
                    let et = match r.ty.kind() {
                        TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                        _ => Ty::error(),
                    };
                    let st = self.layout(&et).size;
                    let len = match (r.ty.kind(), r.meta) {
                        (TyKind::Array(_, Const::Val(n)), _) => *n,
                        (_, Some(m)) => m,
                        _ => 0,
                    };
                    if *k > len {
                        return self.err("index from the end out of range", span);
                    }
                    PlaceRef { ptr: Ptr { alloc: r.ptr.alloc, off: r.ptr.off + (len - k) * st }, meta: None, ty: et, variant: None }
                }
                Proj::Subslice(from, end, from_end) => {
                    let et = match r.ty.kind() {
                        TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                        _ => Ty::error(),
                    };
                    let st = self.layout(&et).size;
                    let nt = crate::mir::subslice_ty(&r.ty, *from, *end, *from_end);
                    let meta = match (r.meta, from_end) {
                        (Some(m), true) => {
                            if from + end > m {
                                return self.err("subslice out of range", span);
                            }
                            Some(m - from - end)
                        }
                        _ => None,
                    };
                    PlaceRef { ptr: Ptr { alloc: r.ptr.alloc, off: r.ptr.off + from * st }, meta, ty: nt, variant: None }
                }
                Proj::Downcast(v) => PlaceRef { variant: Some(*v), ..r },
            };
        }
        Ok(r)
    }

    fn operand_ty(&self, f: &Frame, o: &Operand) -> Ty {
        match o {
            Operand::Copy(p) | Operand::Move(p) => {
                let mut t = f.tys[p.local as usize].clone();
                let mut variant = None;
                for pr in p.proj.iter() {
                    t = match pr {
                        Proj::Deref => t.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error),
                        Proj::Field(i, ft) => {
                            let r = self.field_ty(&t, variant, *i, ft, &f.substs);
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
            Operand::Const(c) => mono_ty(self.tcx, &c.ty, &f.substs),
        }
    }

    fn operand(&mut self, f: &mut Frame, o: &Operand, span: Span) -> R<Bytes> {
        match o {
            Operand::Copy(p) | Operand::Move(p) => {
                let r = self.place(f, p, span)?;
                let n = self.layout(&r.ty).size;
                self.read(r.ptr, n, span)
            }
            Operand::Const(c) => self.constant(f, c, span),
        }
    }

    fn constant(&mut self, f: &mut Frame, c: &Constant, span: Span) -> R<Bytes> {
        let ty = mono_ty(self.tcx, &c.ty, &f.substs);
        if let ConstKind::Param(i) = &c.kind {
            let k = crate::mir::resolve_param_const(&f.substs, *i, &ty);
            return self.constant(f, &Constant { kind: k, ty }, span);
        }
        if let ConstKind::Loc(sp) = &c.kind {
            return self.constant(f, &Constant { kind: ConstKind::Str(self.tcx.loc_str(*sp).into()), ty }, span);
        }
        let lay = self.layout(&ty);
        let n = lay.size as usize;
        Ok(match &c.kind {
            ConstKind::Int(v) => {
                if matches!(lay.scalar, Some(Prim::F32)) {
                    Bytes::from_u128((*v as f32).to_bits() as u128, 4)
                } else if matches!(lay.scalar, Some(Prim::F64)) {
                    Bytes::from_u128((*v as f64).to_bits() as u128, 8)
                } else {
                    Bytes::from_u128(*v, n)
                }
            }
            ConstKind::Float(x) => {
                if n == 4 {
                    Bytes::from_u128((*x as f32).to_bits() as u128, 4)
                } else {
                    Bytes::from_u128(x.to_bits() as u128, 8)
                }
            }
            ConstKind::Bool(b) => Bytes::from_u128(*b as u128, 1),
            ConstKind::Char(ch) => Bytes::from_u128(*ch as u128, 4),
            ConstKind::Unit | ConstKind::Zst | ConstKind::FnDef(..) | ConstKind::Param(_) | ConstKind::Loc(_) => Bytes::default(),
            ConstKind::Str(s) => {
                let a = self.static_str(s.as_bytes())?;
                self.fat(Ptr { alloc: Some(a), off: 0 }, s.len() as u64)
            }
            ConstKind::ByteStr(b) => {
                let a = self.static_str(b)?;
                let mut x = Bytes::zeroed(8);
                x.set_ptr(0, Ptr { alloc: Some(a), off: 0 });
                x
            }
            ConstKind::Closure(d, e, s) => {
                let inst = Instance { kind: InstKind::Closure(*d, *e), substs: crate::mono::norm_substs(self.tcx, &erase_regions_substs(&subst_substs(s, &f.substs))) };
                let p = self.fn_ptr(inst);
                let mut x = Bytes::zeroed(8);
                x.set_ptr(0, p);
                x
            }
            ConstKind::Item(d, s) => {
                let s = erase_regions_substs(&subst_substs(s, &f.substs));
                let (d, s) = self.tcx.resolve_const(*d, &s);
                let d = &d;
                let body = self.tcx.mir.get(d).cloned();
                let Some(body) = body else { return self.err("constant has no body", span) };
                let body = self.tcx.mono_body(&body, &s);
                self.depth += 1;
                let r = self.run_body(&body, &s, vec![]);
                self.depth -= 1;
                r?
            }
            ConstKind::Comptime(d, e, s) => {
                let s = erase_regions_substs(&subst_substs(s, &f.substs));
                let Some(body) = self.tcx.mir_sub.get(&(*d, *e)).cloned() else { return self.err("comptime block has no body", span) };
                let body = self.tcx.mono_body(&body, &s);
                self.run_body(&body, &s, vec![])?
            }
            ConstKind::Value(cv) => self.import_const(&cv.alloc)?,
            ConstKind::StaticAddr(d) => {
                if self.mode == Mode::Comptime {
                    return self.err(format!("static `{}` cannot be accessed during compile-time evaluation", self.tcx.def(*d).name), span);
                }
                let id = match self.statics.get(d) {
                    Some(a) => *a,
                    None => {
                        let Some(body) = self.tcx.mir.get(d).cloned() else { return self.err("static has no body", span) };
                        self.depth += 1;
                        let init = self.run_body(&body, &empty_substs(), vec![]);
                        self.depth -= 1;
                        let init = init?;
                        let st = self.tcx.const_tys.get(d).cloned().unwrap_or_else(Ty::error);
                        let al = self.layout(&st).align.max(self.tcx.def(*d).attr_int("align").unwrap_or(1) as u64);
                        let id = self.alloc(init.data.len() as u64, al, AllocKind::Stack, span)?;
                        self.write(Ptr { alloc: Some(id), off: 0 }, &init, span)?;
                        self.statics.insert(*d, id);
                        id
                    }
                };
                let mut x = Bytes::zeroed(8);
                x.set_ptr(0, Ptr { alloc: Some(id), off: 0 });
                x
            }
        })
    }

    fn import_const(&mut self, a: &Rc<ConstAlloc>) -> R<Bytes> {
        let mut b = Bytes { data: a.bytes.clone(), init: vec![true; a.bytes.len()], prov: vec![] };
        for (off, target, toff) in &a.relocs {
            let t = self.import_static(target)?;
            b.set_ptr(*off as usize, Ptr { alloc: Some(t), off: *toff });
        }
        Ok(b)
    }
    fn import_static(&mut self, a: &Rc<ConstAlloc>) -> R<AllocId> {
        let b = self.import_const(a)?;
        let id = self.alloc(b.data.len() as u64, a.align, AllocKind::Static, Span::DUMMY)?;
        let al = &mut self.allocs[id];
        al.data = b.data;
        al.init = b.init;
        for (o, t) in b.prov {
            al.prov.insert(o, t);
        }
        Ok(id)
    }

    // ---------------- statements ----------------

    fn stmt(&mut self, f: &mut Frame, st: &Statement) -> R<()> {
        match &st.kind {
            StmtKind::Assign(p, rv) => {
                let v = self.rvalue(f, rv, p, st.span)?;
                if let Some(v) = v {
                    let r = self.place(f, p, st.span)?;
                    self.write(r.ptr, &v, st.span)?;
                }
            }
            StmtKind::StorageLive(l) => {
                if let Some(a) = f.locals[*l as usize] {
                    // 生存区間の開始：未初期化に戻す
                    let al = &mut self.allocs[a];
                    al.live = true;
                    al.init.iter_mut().for_each(|x| *x = false);
                } else {
                    self.local_alloc(f, *l, st.span)?;
                }
            }
            StmtKind::StorageDead(l) => {
                if let Some(a) = f.locals[*l as usize] {
                    self.allocs[a].live = false;
                }
            }
            StmtKind::Nop => {}
        }
        Ok(())
    }

    fn int_ty(t: &Ty) -> (u32, bool) {
        match t.kind() {
            TyKind::Int(i) => (i.bits(), i.signed()),
            TyKind::Bool => (8, false),
            TyKind::Char => (32, false),
            _ => (64, false),
        }
    }

    fn sext(v: u128, bits: u32) -> i128 {
        if bits >= 128 {
            return v as i128;
        }
        let shift = 128 - bits;
        ((v << shift) as i128) >> shift
    }

    fn binop(&self, op: BinOp, t: &Ty, a: &Bytes, b: &Bytes, bt: &Ty, span: Span) -> R<(u128, bool)> {
        if a.init.iter().any(|x| !x) || b.init.iter().any(|x| !x) {
            return self.err("arithmetic on uninitialized value", span);
        }
        if let TyKind::Float(ft) = t.kind() {
            let (x, y) = if *ft == FloatTy::F32 {
                (f32::from_bits(a.to_u128() as u32) as f64, f32::from_bits(b.to_u128() as u32) as f64)
            } else {
                (f64::from_bits(a.to_u128() as u64), f64::from_bits(b.to_u128() as u64))
            };
            let r = match op {
                BinOp::Add => x + y,
                BinOp::Sub => x - y,
                BinOp::Mul => x * y,
                BinOp::Div => x / y,
                BinOp::Rem => x % y,
                BinOp::Eq => return Ok(((x == y) as u128, false)),
                BinOp::Ne => return Ok(((x != y) as u128, false)),
                BinOp::Lt => return Ok(((x < y) as u128, false)),
                BinOp::Le => return Ok(((x <= y) as u128, false)),
                BinOp::Gt => return Ok(((x > y) as u128, false)),
                BinOp::Ge => return Ok(((x >= y) as u128, false)),
                _ => return self.err("invalid float operation", span),
            };
            return Ok((if *ft == FloatTy::F32 { (r as f32).to_bits() as u128 } else { r.to_bits() as u128 }, false));
        }
        // ポインタの比較
        if matches!(t.kind(), TyKind::Ptr(..) | TyKind::FnPtr(_)) {
            let pa = a.ptr(0);
            let pb = b.ptr(0);
            let eq = pa == pb;
            return Ok(match op {
                BinOp::Eq => (eq as u128, false),
                BinOp::Ne => (!eq as u128, false),
                _ => ((pa.off.cmp(&pb.off) as i8 == -1) as u128, false),
            });
        }
        let (bits, signed) = Self::int_ty(t);
        let m = crate::mir_build::mask(bits);
        let x = a.to_u128() & m;
        let y = b.to_u128() & crate::mir_build::mask(Self::int_ty(bt).0);
        let (sx, sy) = (Self::sext(x, bits), Self::sext(y, bits));
        let cmp = |o: BinOp| -> bool {
            if signed {
                match o {
                    BinOp::Lt => sx < sy,
                    BinOp::Le => sx <= sy,
                    BinOp::Gt => sx > sy,
                    _ => sx >= sy,
                }
            } else {
                match o {
                    BinOp::Lt => x < y,
                    BinOp::Le => x <= y,
                    BinOp::Gt => x > y,
                    _ => x >= y,
                }
            }
        };
        let in_range = |v: i128| -> bool {
            if signed {
                bits == 128 || (v >= -(1i128 << (bits - 1)) && v < (1i128 << (bits - 1)))
            } else if bits == 128 {
                v >= 0
            } else {
                v >= 0 && (v as u128) <= m
            }
        };
        Ok(match op {
            BinOp::Eq => ((x == y) as u128, false),
            BinOp::Ne => ((x != y) as u128, false),
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => (cmp(op) as u128, false),
            BinOp::Add => {
                let r = x.wrapping_add(y) & m;
                let of = if signed { sx.checked_add(sy).map(|v| !in_range(v)).unwrap_or(true) } else { x.checked_add(y).map(|v| v > m).unwrap_or(true) };
                (r, of)
            }
            BinOp::Sub => {
                let r = x.wrapping_sub(y) & m;
                let of = if signed { sx.checked_sub(sy).map(|v| !in_range(v)).unwrap_or(true) } else { y > x };
                (r, of)
            }
            BinOp::Mul => {
                let r = x.wrapping_mul(y) & m;
                let of = if signed { sx.checked_mul(sy).map(|v| !in_range(v)).unwrap_or(true) } else { x.checked_mul(y).map(|v| v > m).unwrap_or(true) };
                (r, of)
            }
            BinOp::Div | BinOp::Rem => {
                if y == 0 {
                    return self.err("division by zero", span);
                }
                let r = if signed {
                    let v = if op == BinOp::Div { sx.wrapping_div(sy) } else { sx.wrapping_rem(sy) };
                    (v as u128) & m
                } else if op == BinOp::Div {
                    x / y
                } else {
                    x % y
                };
                (r, false)
            }
            BinOp::BitAnd => (x & y, false),
            BinOp::BitOr => (x | y, false),
            BinOp::BitXor => (x ^ y, false),
            BinOp::Shl => ((x << (y as u32 % bits)) & m, y as u32 >= bits),
            BinOp::Shr => {
                let s = y as u32 % bits;
                let r = if signed { ((sx >> s) as u128) & m } else { x >> s };
                (r, y as u32 >= bits)
            }
            BinOp::And | BinOp::Or => return self.err("internal: short-circuit operator in MIR", span),
        })
    }

    fn rvalue(&mut self, f: &mut Frame, rv: &Rvalue, dest: &Place, span: Span) -> R<Option<Bytes>> {
        let dty = {
            let o = Operand::Copy(dest.clone());
            self.operand_ty(f, &o)
        };
        let dl = self.layout(&dty);
        Ok(Some(match rv {
            Rvalue::Use(o) => self.operand(f, o, span)?,
            Rvalue::Ref(_, p) | Rvalue::AddrOf(_, p) => {
                let r = self.place(f, p, span)?;
                if self.tcx.is_unsized(&r.ty) {
                    self.fat(r.ptr, r.meta.unwrap_or(0))
                } else {
                    let mut b = Bytes::zeroed(8);
                    b.set_ptr(0, r.ptr);
                    b
                }
            }
            Rvalue::BinOp(op, a, b) => {
                let at = self.operand_ty(f, a);
                let bt = self.operand_ty(f, b);
                let x = self.operand(f, a, span)?;
                let y = self.operand(f, b, span)?;
                let (r, _) = self.binop(*op, &at, &x, &y, &bt, span)?;
                Bytes::from_u128(r, dl.size as usize)
            }
            Rvalue::CheckedBinOp(op, a, b) => {
                let at = self.operand_ty(f, a);
                let bt = self.operand_ty(f, b);
                let x = self.operand(f, a, span)?;
                let y = self.operand(f, b, span)?;
                let (r, of) = self.binop(*op, &at, &x, &y, &bt, span)?;
                let n = self.layout(&at).size as usize;
                let mut out = Bytes::zeroed(dl.size as usize);
                out.write(dl.fields[0] as usize, &Bytes::from_u128(r, n));
                out.write(dl.fields[1] as usize, &Bytes::from_u128(of as u128, 1));
                out
            }
            Rvalue::UnOp(op, a) => {
                let at = self.operand_ty(f, a);
                let x = self.operand(f, a, span)?;
                let n = dl.size as usize;
                match (op, at.kind()) {
                    (UnOp::Neg, TyKind::Float(FloatTy::F64)) => Bytes::from_u128((-f64::from_bits(x.to_u128() as u64)).to_bits() as u128, 8),
                    (UnOp::Neg, TyKind::Float(FloatTy::F32)) => Bytes::from_u128((-f32::from_bits(x.to_u128() as u32)).to_bits() as u128, 4),
                    (UnOp::Neg, _) => Bytes::from_u128(0u128.wrapping_sub(x.to_u128()), n),
                    (UnOp::Not, TyKind::Bool) => Bytes::from_u128((x.to_u128() == 0) as u128, 1),
                    (UnOp::Not, _) => Bytes::from_u128(!x.to_u128(), n),
                }
            }
            Rvalue::Cast(kind, o, t) => {
                let to = mono_ty(self.tcx, t, &f.substs);
                return Ok(Some(self.cast(f, *kind, o, &to, span)?));
            }
            Rvalue::Aggregate(kind, ops) => {
                let mut out = Bytes { data: vec![0; dl.size as usize], init: vec![false; dl.size as usize], prov: vec![] };
                match kind {
                    AggKind::Tuple => {
                        for (i, o) in ops.iter().enumerate() {
                            let v = self.operand(f, o, span)?;
                            out.write(dl.fields[i] as usize, &v);
                        }
                    }
                    AggKind::Array(_) => {
                        for (i, o) in ops.iter().enumerate() {
                            let v = self.operand(f, o, span)?;
                            out.write(dl.stride as usize * i, &v);
                        }
                    }
                    AggKind::Adt(ad, vi, _) => {
                        for (i, o) in ops.iter().enumerate() {
                            let v = self.operand(f, o, span)?;
                            let off = self.lcx.field_offset(self.tcx, &dty, Some(*vi), i as u32);
                            out.write(off as usize, &v);
                        }
                        match &dl.variants {
                            Variants::Tagged { tag, tag_offset, .. } => {
                                let dv = self.tcx.adt(*ad).discr_value(*vi);
                                out.write(*tag_offset as usize, &Bytes::from_u128(dv as i128 as u128, tag.size() as usize));
                            }
                            Variants::NullPtr { null_variant, ptr_offset, ptr_size, .. } => {
                                if *vi == *null_variant {
                                    out.write(*ptr_offset as usize, &Bytes::zeroed(*ptr_size as usize));
                                }
                            }
                            Variants::Single => {}
                        }
                    }
                }
                out
            }
            Rvalue::VtableLoad(o, idx) => {
                let v = self.operand(f, o, span)?;
                let meta = u64::from_le_bytes(v.data[8..16].try_into().unwrap());
                let entry = meta
                    .checked_sub(VTABLE_BASE)
                    .and_then(|i| self.vtables.get(i as usize))
                    .and_then(|t| t.get(*idx as usize))
                    .cloned();
                match entry {
                    Some(b) => b,
                    None => return self.err("use of an invalid trait object (bad vtable pointer)", span),
                }
            }
            Rvalue::Len(p) => {
                let r = self.place(f, p, span)?;
                let n = match (r.meta, r.ty.kind()) {
                    (_, TyKind::Array(_, Const::Val(n))) => *n,
                    (Some(m), _) => m,
                    _ => 0,
                };
                Bytes::from_u128(n as u128, 8)
            }
            Rvalue::Discriminant(p) => {
                let r = self.place(f, p, span)?;
                let d = self.discr(&r, span)?;
                Bytes::from_u128(d as u128, dl.size as usize)
            }
            Rvalue::InlineAsm(..) => return self.err("inline assembly cannot be executed by the interpreter", span),
            Rvalue::Repeat(o, n) => {
                let v = self.operand(f, o, span)?;
                let mut out = Bytes::zeroed(dl.size as usize);
                // 長さが型引数・関連定数の `[x; N]` は、単相化した型の長さを使う
                let n = match dty.kind() {
                    TyKind::Array(_, Const::Val(len)) => *len,
                    _ => *n,
                };
                for i in 0..n {
                    out.write((dl.stride * i) as usize, &v);
                }
                out
            }
        }))
    }

    fn discr(&self, r: &PlaceRef, span: Span) -> R<u32> {
        let l = self.layout(&r.ty);
        Ok(match &l.variants {
            Variants::Single => 0,
            Variants::Tagged { tag, tag_offset, .. } => {
                let b = self.read_scalar(Ptr { alloc: r.ptr.alloc, off: r.ptr.off + tag_offset }, tag.size(), span)?;
                // 判別値を明示した列挙型（§3.4.1）：タグの値からバリアントの番号へ
                if let TyKind::Adt(ad, _) = r.ty.kind() {
                    if let Some(ds) = &self.tcx.adt(*ad).discrs {
                        let raw = b.to_u128();
                        let bits = tag.size() * 8;
                        let m = if bits >= 128 { u128::MAX } else { (1u128 << bits) - 1 };
                        return Ok(ds.iter().position(|x| (*x as i128 as u128) & m == raw & m).unwrap_or(0) as u32);
                    }
                }
                b.to_u128() as u32
            }
            Variants::NullPtr { dataful, null_variant, ptr_offset, ptr_size, .. } => {
                let b = self.read_scalar(Ptr { alloc: r.ptr.alloc, off: r.ptr.off + ptr_offset }, *ptr_size, span)?;
                let zero = if *ptr_size == 8 {
                    let p = b.ptr(0);
                    p.alloc.is_none() && p.off == 0
                } else {
                    b.prov.is_empty() && b.to_u128() == 0
                };
                if zero {
                    *null_variant
                } else {
                    *dataful
                }
            }
        })
    }

    fn cast(&mut self, f: &mut Frame, kind: CastKind, o: &Operand, to: &Ty, span: Span) -> R<Bytes> {
        let from = self.operand_ty(f, o);
        let v = self.operand(f, o, span)?;
        let tl = self.layout(to);
        match kind {
            CastKind::Unsize => {
                // dyn Sub → dyn Super：vtable を上位トレイトの欄から読んだものに替える
                if let Some(slot) = self.tcx.dyn_upcast_slot(&from, to) {
                    let meta = u64::from_le_bytes(v.data[8..16].try_into().unwrap());
                    let entry = meta.checked_sub(VTABLE_BASE).and_then(|i| self.vtables.get(i as usize)).and_then(|t| t.get(slot as usize)).cloned();
                    let Some(e) = entry else { return self.err("use of an invalid trait object (bad vtable pointer)", span) };
                    let mut out = v.clone();
                    out.data[8..16].copy_from_slice(&e.data[0..8]);
                    return Ok(out);
                }
                if let Some((concrete, dyn_ty)) = self.tcx.dyn_unsize_pointees(&from, to) {
                    let vt = self.vtable(&concrete, &dyn_ty);
                    return Ok(self.fat(v.ptr(0), vt));
                }
                // [N]T → []T（参照・生ポインタ・Box・Rc・Arc）
                let n = self.tcx.array_unsize_len(&from, to).unwrap_or(0);
                return Ok(self.fat(v.ptr(0), n));
            }
            CastKind::ReifyFnPtr => {
                if let TyKind::FnDef(d, s) = from.kind() {
                    let inst = self.tcx.reify_instance(*d, s);
                    let p = self.fn_ptr(inst);
                    let mut b = Bytes::zeroed(8);
                    b.set_ptr(0, p);
                    return Ok(b);
                }
                return Ok(v);
            }
            CastKind::RefToPtr => return Ok(v),
            CastKind::Misc => {}
        }
        if let TyKind::Adt(..) = from.kind() {
            // 列挙型の判別子
            let tmp = self.alloc(v.data.len() as u64, 8, AllocKind::Stack, span)?;
            self.write(Ptr { alloc: Some(tmp), off: 0 }, &v, span)?;
            let d = self.discr(&PlaceRef { ptr: Ptr { alloc: Some(tmp), off: 0 }, meta: None, ty: from.clone(), variant: None }, span)?;
            self.allocs[tmp].live = false;
            // 判別値を明示した列挙型（§3.4.1）：その値（整数の `as` と同じく切り詰める）
            if let TyKind::Adt(ad, _) = from.kind() {
                let a = self.tcx.adt(*ad);
                if a.discrs.is_some() {
                    return Ok(Bytes::from_u128(a.discr_value(d) as i128 as u128, tl.size as usize));
                }
            }
            return Ok(Bytes::from_u128(d as u128, tl.size as usize));
        }
        let fl = self.layout(&from);
        // 太いポインタ → 細いポインタ：データへのポインタだけを取る
        if fl.scalar.is_none() && tl.scalar == Some(Prim::Ptr) && v.data.len() >= 8 {
            return Ok(v.slice(0, 8));
        }
        let (Some(fp), Some(tp)) = (fl.scalar, tl.scalar) else { return Ok(v) };
        if v.init.iter().any(|x| !x) {
            return self.err("cast of uninitialized value", span);
        }
        let n = tl.size as usize;
        Ok(match (fp, tp) {
            (Prim::Ptr, Prim::Ptr) => v,
            (Prim::Ptr, _) => {
                let p = v.ptr(0);
                let addr = match p.alloc {
                    Some(a) => ((a as u64 + 1) << 32) | p.off,
                    None => p.off,
                };
                Bytes::from_u128(addr as u128, n)
            }
            (_, Prim::Ptr) => {
                let x = v.to_u128() as u64;
                let alloc = if x >> 32 != 0 && x < FN_PTR_BASE { Some(((x >> 32) - 1) as usize).filter(|a| *a < self.allocs.len()) } else { None };
                let mut b = Bytes::zeroed(8);
                b.set_ptr(0, Ptr { alloc, off: if alloc.is_some() { x & 0xffff_ffff } else { x } });
                b
            }
            (Prim::F32 | Prim::F64, Prim::F32 | Prim::F64) => {
                let x = if fp == Prim::F32 { f32::from_bits(v.to_u128() as u32) as f64 } else { f64::from_bits(v.to_u128() as u64) };
                if tp == Prim::F32 {
                    Bytes::from_u128((x as f32).to_bits() as u128, 4)
                } else {
                    Bytes::from_u128(x.to_bits() as u128, 8)
                }
            }
            (Prim::F32 | Prim::F64, _) => {
                let x = if fp == Prim::F32 { f32::from_bits(v.to_u128() as u32) as f64 } else { f64::from_bits(v.to_u128() as u64) };
                let (bits, signed) = Self::int_ty(to);
                let r: u128 = if signed {
                    let lo = -(2f64.powi(bits as i32 - 1));
                    let hi = 2f64.powi(bits as i32 - 1) - 1.0;
                    (x.clamp(lo, hi).trunc() as i128 as u128) & crate::mir_build::mask(bits)
                } else {
                    x.clamp(0.0, 2f64.powi(bits as i32) - 1.0) as u128
                };
                Bytes::from_u128(if x.is_nan() { 0 } else { r }, n)
            }
            (_, Prim::F32 | Prim::F64) => {
                let (bits, signed) = Self::int_ty(&from);
                let raw = v.to_u128() & crate::mir_build::mask(bits);
                let x = if signed { Self::sext(raw, bits) as f64 } else { raw as f64 };
                if tp == Prim::F32 {
                    Bytes::from_u128((x as f32).to_bits() as u128, 4)
                } else {
                    Bytes::from_u128(x.to_bits() as u128, 8)
                }
            }
            _ => {
                let (bits, signed) = Self::int_ty(&from);
                let raw = v.to_u128() & crate::mir_build::mask(bits);
                let x = if signed { Self::sext(raw, bits) as u128 } else { raw };
                Bytes::from_u128(x, n)
            }
        })
    }

    // ---------------- calls ----------------

    fn call_term(&mut self, f: &mut Frame, func: &Operand, args: &[Operand], dest: &Place, span: Span) -> R<()> {
        let fty = self.operand_ty(f, func);
        let inst = match fty.kind() {
            TyKind::FnDef(d, s) => self.tcx.resolve_instance(*d, s),
            _ => {
                let v = self.operand(f, func, span)?;
                let p = v.ptr(0);
                if p.alloc.is_some() || p.off < FN_PTR_BASE || ((p.off - FN_PTR_BASE) / 16) as usize >= self.fn_ptrs.len() {
                    return self.err("call through an invalid function pointer", span);
                }
                self.fn_ptrs[((p.off - FN_PTR_BASE) / 16) as usize].clone()
            }
        };
        let mut argv = vec![];
        let mut arg_tys = vec![];
        for a in args {
            arg_tys.push(self.operand_ty(f, a));
            argv.push(self.operand(f, a, span)?);
        }
        let r = if let InstKind::Intrinsic(d) = &inst.kind {
            let name = self.tcx.def(*d).name.clone();
            let dty = self.operand_ty(f, &Operand::Copy(dest.clone()));
            self.intrinsic(&name, &inst.substs, argv, &arg_tys, &dty, span)?
        } else {
            self.call_instance(&inst, argv, span)?
        };
        let dr = self.place(f, dest, span)?;
        self.write(dr.ptr, &r, span)?;
        Ok(())
    }

    fn drop_in_place(&mut self, p: Ptr, t: &Ty, span: Span) -> R<()> {
        if !self.tcx.may_need_drop(t) {
            return Ok(());
        }
        match t.closure_env_tuple().unwrap_or_else(|| t.clone()).kind() {
            TyKind::Adt(d, s) => {
                if self.tcx.drop_impl_of(*d).is_some() {
                    let dr = self.tcx.lang_item("Drop");
                    let m = self.tcx.traits[&dr].methods[0].1;
                    let inst = self.tcx.resolve_instance(m, &vec![GenericArg::Ty(t.clone())].into());
                    let mut b = Bytes::zeroed(8);
                    b.set_ptr(0, p);
                    self.call_instance(&inst, vec![b], span)?;
                }
                let a = self.tcx.adt(*d);
                let l = self.layout(t);
                let vi = self.discr(&PlaceRef { ptr: p, meta: None, ty: t.clone(), variant: None }, span)? as usize;
                let v = &a.variants[if a.is_enum { vi } else { 0 }];
                for (fi, fd) in v.fields.iter().enumerate() {
                    let ft = mono_ty(self.tcx, &fd.ty, s);
                    let off = match &l.variants {
                        Variants::Tagged { variants, .. } => variants[vi][fi],
                        Variants::NullPtr { .. } => 0,
                        Variants::Single => l.fields[fi],
                    };
                    self.drop_in_place(Ptr { alloc: p.alloc, off: p.off + off }, &ft, span)?;
                }
            }
            TyKind::Tuple(v) => {
                let l = self.layout(t);
                for (i, ft) in v.iter().enumerate() {
                    self.drop_in_place(Ptr { alloc: p.alloc, off: p.off + l.fields[i] }, ft, span)?;
                }
            }
            TyKind::Array(e, Const::Val(n)) => {
                let st = self.layout(t).stride;
                for i in 0..*n {
                    self.drop_in_place(Ptr { alloc: p.alloc, off: p.off + i * st }, e, span)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn str_arg(&self, b: &Bytes, span: Span) -> R<Vec<u8>> {
        let p = b.ptr(0);
        let n = u64::from_le_bytes(b.data[8..16].try_into().unwrap());
        Ok(self.read_scalar(p, n, span)?.data)
    }

    fn intrinsic(&mut self, name: &str, substs: &Substs, args: Vec<Bytes>, arg_tys: &[Ty], dty: &Ty, span: Span) -> R<Bytes> {
        let ty0 = substs.iter().find_map(|a| if let GenericArg::Ty(t) = a { Some(t.clone()) } else { None }).unwrap_or_else(Ty::error);
        let dl = self.layout(dty);
        let n = dl.size as usize;
        Ok(match name {
            "size_of" => Bytes::from_u128(self.layout(&ty0).size as u128, 8),
            // トレイトオブジェクトの場合は単相化で vtable の読み出しに置き換えている
            "size_of_val" | "align_of_val" => {
                let (elem, is_slice) = match ty0.kind() {
                    TyKind::Slice(e) => (e.clone(), true),
                    TyKind::Str => (Ty::int(IntTy::U8), true),
                    _ => (ty0.clone(), false),
                };
                let l = self.layout(&elem);
                let v = if name == "align_of_val" {
                    l.align.max(1)
                } else if is_slice {
                    let m = args.first().map(|a| u64::from_le_bytes(a.data[8..16].try_into().unwrap())).unwrap_or(0);
                    m * (l.size.div_ceil(l.align.max(1)) * l.align.max(1))
                } else {
                    l.size
                };
                Bytes::from_u128(v as u128, 8)
            }
            "align_of" => Bytes::from_u128(self.layout(&ty0).align as u128, 8),
            "needs_drop" => Bytes::from_u128(self.tcx.may_need_drop(&ty0) as u128, 1),
            "type_id" => Bytes::from_u128(self.tcx.type_id_of(&ty0), 16),
            "type_name" => {
                let s = self.tcx.ty_str(&ty0);
                let a = self.static_str(s.as_bytes())?;
                self.fat(Ptr { alloc: Some(a), off: 0 }, s.len() as u64)
            }
            "drop_in_place" => {
                if let TyKind::Slice(e) = ty0.kind() {
                    // スライス：要素を順に drop する（長さは参照の2語目）
                    let n = u64::from_le_bytes(args[0].data[8..16].try_into().unwrap());
                    let l = self.layout(e);
                    let stride = l.size.div_ceil(l.align.max(1)) * l.align.max(1);
                    let p = args[0].ptr(0);
                    for i in 0..n {
                        self.drop_in_place(Ptr { alloc: p.alloc, off: p.off + i * stride }, e, span)?;
                    }
                    return Ok(Bytes::default());
                }
                self.drop_in_place(args[0].ptr(0), &ty0, span)?;
                Bytes::default()
            }
            "volatile_load" | "atomic_load" => {
                let sz = self.layout(&ty0).size;
                self.read(args[0].ptr(0), sz, span)?
            }
            "volatile_store" | "atomic_store" => {
                self.write(args[0].ptr(0), &args[1], span)?;
                Bytes::default()
            }
            "atomic_swap" | "atomic_fetch_add" | "atomic_fetch_sub" | "atomic_fetch_and" | "atomic_fetch_or" | "atomic_fetch_xor" | "atomic_cas" => {
                let sz = self.layout(&ty0).size;
                let old = self.read_scalar(args[0].ptr(0), sz, span)?;
                let a = old.to_u128();
                let b = args[1].to_u128();
                let m = if sz >= 16 { u128::MAX } else { (1u128 << (sz * 8)) - 1 };
                let new = match name {
                    "atomic_swap" => Some(b),
                    "atomic_fetch_add" => Some(a.wrapping_add(b) & m),
                    "atomic_fetch_sub" => Some(a.wrapping_sub(b) & m),
                    "atomic_fetch_and" => Some(a & b),
                    "atomic_fetch_or" => Some(a | b),
                    "atomic_fetch_xor" => Some(a ^ b),
                    // ポインタは来歴（どの割当てか）も比べる
                    _ => if a == b && old.prov == args[1].prov { Some(args[2].to_u128()) } else { None },
                };
                if let Some(nv) = new {
                    if name == "atomic_swap" || name == "atomic_cas" {
                        let v = if name == "atomic_cas" { args[2].clone() } else { args[1].clone() };
                        self.write(args[0].ptr(0), &v, span)?;
                    } else {
                        self.write(args[0].ptr(0), &Bytes::from_u128(nv, sz as usize), span)?;
                    }
                }
                old
            }
            "fence" => Bytes::default(),
            "ptr_read" => {
                let sz = self.layout(&ty0).size;
                self.read(args[0].ptr(0), sz, span)?
            }
            "ptr_write" => {
                self.write(args[0].ptr(0), &args[1], span)?;
                Bytes::default()
            }
            "ptr_offset" | "ptr_offset_mut" => {
                let p = args[0].ptr(0);
                let k = args[1].to_u128() as u64;
                let sz = self.layout(&ty0).size;
                let mut b = Bytes::zeroed(8);
                b.set_ptr(0, Ptr { alloc: p.alloc, off: p.off.wrapping_add(k * sz) });
                b
            }
            "copy_nonoverlapping" | "copy" => {
                let src = args[0].ptr(0);
                let dst = args[1].ptr(0);
                let k = args[2].to_u128() as u64;
                let sz = self.layout(&ty0).size * k;
                if sz > 0 {
                    let data = self.read(src, sz, span)?;
                    if name == "copy_nonoverlapping" && src.alloc == dst.alloc && src.off < dst.off + sz && dst.off < src.off + sz {
                        return self.err("copy_nonoverlapping called with overlapping regions", span);
                    }
                    self.write(dst, &data, span)?;
                }
                Bytes::default()
            }
            "slice_from_raw_parts" | "slice_from_raw_parts_mut" => self.fat(args[0].ptr(0), args[1].to_u128() as u64),
            "slice_len" => Bytes::from_u128(u64::from_le_bytes(args[0].data[8..16].try_into().unwrap()) as u128, 8),
            "slice_ptr" | "slice_ptr_mut" => {
                let mut b = Bytes::zeroed(8);
                b.set_ptr(0, args[0].ptr(0));
                b
            }
            "str_from_utf8_unchecked" | "str_as_bytes" | "str_from_utf8_unchecked_mut" | "str_as_bytes_mut" | "black_box" => args[0].clone(),
            "transmute" => {
                let a = &args[0];
                if a.data.len() != n {
                    return self.err(format!("transmute between types of different sizes ({} and {} bytes)", a.data.len(), n), span);
                }
                a.clone()
            }
            "forget" => Bytes::default(),
            // インタプリタでは 0 で埋めた値（読む前に書くのは呼ぶ側の責任）
            "uninit" => Bytes::zeroed(n),
            "abort" => return self.err("program aborted", span),
            "is_comptime" => Bytes::from_u128((self.mode == Mode::Comptime) as u128, 1),
            // spin_loop：インタプリタはスレッドを協調的に動かすので、ほかのスレッドに順番を譲る（スピン待ちが終わるように）
            "spin_loop" => {
                if let Some(i) = self.threads.iter().position(|t| t.is_some()) {
                    self.run_thread(i, span)?;
                }
                Bytes::default()
            }
            "wrapping_add" | "wrapping_sub" | "wrapping_mul" | "add_with_overflow" | "sub_with_overflow" | "mul_with_overflow" => {
                let op = if name.contains("add") { BinOp::Add } else if name.contains("sub") { BinOp::Sub } else { BinOp::Mul };
                let at = arg_tys[0].clone();
                let (r, of) = self.binop(op, &at, &args[0], &args[1], &at, span)?;
                let sz = self.layout(&at).size as usize;
                if name.starts_with("wrapping") {
                    Bytes::from_u128(r, sz)
                } else {
                    let mut out = Bytes::zeroed(n);
                    out.write(dl.fields[0] as usize, &Bytes::from_u128(r, sz));
                    out.write(dl.fields[1] as usize, &Bytes::from_u128(of as u128, 1));
                    out
                }
            }
            "sqrt_f64" => Bytes::from_u128(f64::from_bits(args[0].to_u128() as u64).sqrt().to_bits() as u128, 8),
            "floor_f64" => Bytes::from_u128(f64::from_bits(args[0].to_u128() as u64).floor().to_bits() as u128, 8),
            "type_info" => match type_info_value(self.tcx, self.lcx, &ty0) {
                Some(cv) => self.import_const(&cv.alloc)?,
                None => return self.err("type_info is not available for this type", span),
            },
            other => return self.err(format!("intrinsic `{}` is not supported by the interpreter", other), span),
        })
    }

    fn extern_call(&mut self, d: DefId, args: &[Bytes], span: Span) -> R<Bytes> {
        let name = self.tcx.def(d).name.clone();
        // libm の関数は副作用がないので、コンパイル時にも評価できる
        if let Some(v) = libm_call(name.as_str(), args) {
            return Ok(Bytes::from_u128(v.to_bits() as u128, 8));
        }
        let allowed_comptime = matches!(name.as_str(), "malloc" | "realloc" | "free" | "tsr_fmt_f64" | "tsr_fmt_f64_spec" | "tsr_parse_f64" | "tsr_parse_f32" | "tsr_alloc_failed");
        if self.mode == Mode::Comptime && !allowed_comptime {
            return self.err(format!("`{}` performs I/O and cannot run at compile time", name), span);
        }
        let ptr_bytes = |p: Ptr| {
            let mut b = Bytes::zeroed(8);
            b.set_ptr(0, p);
            b
        };
        Ok(match name.as_str() {
            "tsr_thread_spawn" => {
                self.threads.push(Some((args[0].ptr(0), args[1].ptr(0))));
                Bytes::from_u128(self.threads.len() as u128, 8)
            }
            "tsr_tls_get" => ptr_bytes(self.tls.last().map(|t| t.0).unwrap_or(Ptr { alloc: None, off: 0 })),
            "tsr_tls_set" => {
                if let Some(t) = self.tls.last_mut() {
                    *t = (args[0].ptr(0), args[1].ptr(0));
                }
                Bytes::default()
            }
            "tsr_thread_join" => {
                let h = args[0].to_u128() as usize;
                if h == 0 || h > self.threads.len() {
                    return self.err("join of an invalid thread handle", span);
                }
                self.run_thread(h - 1, span)?;
                Bytes::from_u128(0, 4)
            }
            "tsr_futex_wait" => {
                let p = args[0].ptr(0);
                let expected = args[1].to_u128() as u32;
                let cur = self.read_scalar(p, 4, span)?.to_u128() as u32;
                if cur == expected {
                    // 待っている値を変えられるのは他のスレッドだけ：まだ動いていないスレッドを1つ実行する
                    match self.threads.iter().position(|t| t.is_some()) {
                        Some(i) => self.run_thread(i, span)?,
                        None => return self.err("deadlock: the thread waits for a change that no other thread can make (the interpreter runs threads cooperatively, one at a time)", span),
                    }
                }
                Bytes::default()
            }
            "tsr_futex_wake" => Bytes::default(),
            "tsr_futex_wait_ns" => {
                // 時間切れがあるので、ほかに動けるスレッドがなくても行き詰まりではない
                let p = args[0].ptr(0);
                let expected = args[1].to_u128() as u32;
                let cur = self.read_scalar(p, 4, span)?.to_u128() as u32;
                if cur == expected {
                    match self.threads.iter().position(|t| t.is_some()) {
                        Some(i) => self.run_thread(i, span)?,
                        // 起こせるスレッドがない：時間切れまで眠ったものとして単調時計を進める
                        None => self.sleep_offset = self.sleep_offset.saturating_add(args[2].to_u128()),
                    }
                }
                Bytes::default()
            }
            "tsr_sleep_ns" | "tsr_thread_yield" => {
                if name == "tsr_sleep_ns" {
                    // 待つ代わりに単調時計を進める（sleep の後の経過時間は眠った時間以上になる）
                    if let Some(a) = args.first() {
                        self.sleep_offset = self.sleep_offset.saturating_add(a.to_u128());
                    }
                }
                if let Some(i) = self.threads.iter().position(|t| t.is_some()) {
                    self.run_thread(i, span)?;
                }
                Bytes::default()
            }
            "tsr_cpu_count" => Bytes::from_u128(
                std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(1) as u128,
                8,
            ),
            "malloc" => {
                let n = args[0].to_u128() as u64;
                let a = self.alloc(n, 16, AllocKind::Heap, span)?;
                ptr_bytes(Ptr { alloc: Some(a), off: 0 })
            }
            "realloc" => {
                let p = args[0].ptr(0);
                let n = args[1].to_u128() as u64;
                let a = self.alloc(n, 16, AllocKind::Heap, span)?;
                if let Some(old) = p.alloc {
                    if !self.allocs[old].live || self.allocs[old].kind != AllocKind::Heap || p.off != 0 {
                        return self.err("realloc of a pointer that was not returned by malloc (or already freed)", span);
                    }
                    let k = self.allocs[old].data.len().min(n as usize);
                    let b = self.read(Ptr { alloc: Some(old), off: 0 }, k as u64, span)?;
                    self.write(Ptr { alloc: Some(a), off: 0 }, &b, span)?;
                    self.allocs[old].live = false;
                } else if p.off != 0 {
                    return self.err("realloc of an invalid pointer", span);
                }
                ptr_bytes(Ptr { alloc: Some(a), off: 0 })
            }
            "free" => {
                let p = args[0].ptr(0);
                match p.alloc {
                    Some(a) => {
                        if !self.allocs[a].live {
                            return self.err("double free detected", span);
                        }
                        if self.allocs[a].kind != AllocKind::Heap || p.off != 0 {
                            return self.err("free of a pointer that was not returned by malloc", span);
                        }
                        self.allocs[a].live = false;
                        self.mem_used = self.mem_used.saturating_sub(self.allocs[a].data.len() as u64);
                    }
                    None if p.off == 0 => {}
                    None => return self.err("free of an invalid pointer", span),
                }
                Bytes::default()
            }
            "tsr_write" => {
                let fd = args[0].to_u128() as i32;
                let p = args[1].ptr(0);
                let n = args[2].to_u128() as u64;
                let data = self.read_scalar(p, n, span)?.data;
                if fd == 2 {
                    let _ = std::io::stderr().write_all(&data);
                } else {
                    self.out.extend_from_slice(&data);
                    let _ = std::io::stdout().write_all(&data);
                    let _ = std::io::stdout().flush();
                }
                Bytes::default()
            }
            // 標準入力（std.io）：Rust の標準入力の先読みバッファから読む（ランタイムの tsr_stdin_read と同じ約束）
            "tsr_stdin_read" => {
                use std::io::BufRead;
                let p = args[0].ptr(0);
                let n = args[1].to_u128() as usize;
                let line = args[2].to_u128() as u32 != 0;
                let mut got: Vec<u8> = vec![];
                let mut failed = false;
                let stdin = std::io::stdin();
                let mut lock = stdin.lock();
                while got.len() < n {
                    let avail = match lock.fill_buf() {
                        Ok(b) => b,
                        Err(_) => {
                            failed = got.is_empty();
                            break;
                        }
                    };
                    if avail.is_empty() {
                        break;
                    }
                    let mut k = avail.len().min(n - got.len());
                    let mut stop = !line;
                    if line {
                        if let Some(i) = avail[..k].iter().position(|b| *b == b'\n') {
                            k = i + 1;
                            stop = true;
                        }
                    }
                    got.extend_from_slice(&avail[..k]);
                    lock.consume(k);
                    if stop {
                        break;
                    }
                }
                drop(lock);
                if failed {
                    Bytes::from_u128((-1i64) as u64 as u128, 8)
                } else {
                    let len = got.len();
                    if len > 0 {
                        self.write(p, &Bytes { data: got, init: vec![true; len], prov: vec![] }, span)?;
                    }
                    Bytes::from_u128(len as u128, 8)
                }
            }
            "tsr_last_os_error" => Bytes::from_u128(self.last_os as u64 as u128, 8),
            "tsr_stdin_peek" => {
                use std::io::BufRead;
                let p = args[0].ptr(0);
                let n = args[1].to_u128() as usize;
                let stdin = std::io::stdin();
                let mut lock = stdin.lock();
                match lock.fill_buf() {
                    Ok(avail) => {
                        let k = avail.len().min(n);
                        let got = avail[..k].to_vec();
                        drop(lock);
                        if k > 0 {
                            self.write(p, &Bytes { data: got, init: vec![true; k], prov: vec![] }, span)?;
                        }
                        Bytes::from_u128(k as u128, 8)
                    }
                    Err(_) => Bytes::from_u128((-1i64) as u64 as u128, 8),
                }
            }
            "tsr_stdin_consume" => {
                use std::io::BufRead;
                let n = args[0].to_u128() as usize;
                let stdin = std::io::stdin();
                let mut lock = stdin.lock();
                let avail = lock.fill_buf().map(|b| b.len()).unwrap_or(0);
                lock.consume(n.min(avail));
                Bytes::default()
            }
            "tsr_fmt_f64" => {
                let v = f64::from_bits(args[0].to_u128() as u64);
                let s = fmt_f64(v);
                let p = args[1].ptr(0);
                self.write(p, &Bytes { data: s.as_bytes().to_vec(), init: vec![true; s.len()], prov: vec![] }, span)?;
                Bytes::from_u128(s.len() as u128, 8)
            }
            // 浮動小数点数の解析（構文は std.str で検査済み。Rust の解析も最も近い値に丸める）
            "tsr_parse_f64" | "tsr_parse_f32" => {
                let p = args[0].ptr(0);
                let n = args[1].to_u128() as u64;
                let data = if n == 0 { vec![] } else { self.read_scalar(p, n, span)?.data };
                let text = String::from_utf8_lossy(&data).to_string();
                if name == "tsr_parse_f64" {
                    Bytes::from_u128(text.parse::<f64>().unwrap_or(f64::NAN).to_bits() as u128, 8)
                } else {
                    Bytes::from_u128(text.parse::<f32>().unwrap_or(f32::NAN).to_bits() as u128, 4)
                }
            }
            "tsr_fmt_f64_spec" => {
                let v = f64::from_bits(args[0].to_u128() as u64);
                let mode = args[1].to_u128() as u64;
                let prec = args[2].to_u128() as u64;
                let s = fmt_f64_spec(v, mode, prec);
                let p = args[3].ptr(0);
                let cap = args[4].to_u128() as usize;
                let k = s.len().min(cap);
                self.write(p, &Bytes { data: s.as_bytes()[..k].to_vec(), init: vec![true; k], prov: vec![] }, span)?;
                Bytes::from_u128(s.len() as u128, 8)
            }
            "tsr_begin_panic" => {
                let was = self.panicking;
                self.panicking = true;
                Bytes::from_u128(was as u128, 1)
            }
            "tsr_set_hook" => {
                self.panic_hook = Some(args[0].ptr(0));
                Bytes::default()
            }
            "tsr_get_hook" => ptr_bytes(self.panic_hook.unwrap_or(Ptr { alloc: None, off: 0 })),
            "tsr_print_backtrace" => {
                if std::env::var("TSR_BACKTRACE").as_deref() == Ok("1") {
                    let mut s = String::from("stack backtrace (interpreter):\n");
                    for (d, _) in self.call_stack.iter().rev() {
                        s.push_str(&format!("  {}\n", self.tcx.def_path(*d)));
                    }
                    let _ = std::io::stderr().write_all(s.as_bytes());
                } else {
                    let _ = std::io::stderr().write_all(b"note: run with `TSR_BACKTRACE=1` to display a backtrace\n");
                }
                Bytes::default()
            }
            "tsr_abort" => return Err(Halt::Exit(134)),
            "tsr_exit" => return Err(Halt::Exit(args[0].to_u128() as i32)),
            "tsr_alloc_failed" => return self.err("memory allocation failed", span),
            "tsr_argc" => Bytes::from_u128(std::env::args().count().saturating_sub(0) as u128, 8),
            // 環境変数：値を静的な領域に写して返す（ランタイムと同じく、返した領域は解放しない）
            "tsr_getenv" | "tsr_env_at" => {
                let found: Option<Vec<u8>> = if name == "tsr_getenv" {
                    let key = self.read_scalar(args[0].ptr(0), args[1].to_u128() as u64, span)?.data;
                    std::env::var_os(String::from_utf8_lossy(&key).as_ref()).map(|v| v.to_string_lossy().into_owned().into_bytes())
                } else {
                    let i = args[0].to_u128() as usize;
                    std::env::vars_os().nth(i).map(|(k, v)| format!("{}={}", k.to_string_lossy(), v.to_string_lossy()).into_bytes())
                };
                let out = args[if name == "tsr_getenv" { 2 } else { 1 }].ptr(0);
                match found {
                    Some(v) => {
                        let a = self.static_str(&v)?;
                        self.write(out, &Bytes::from_u128(v.len() as u128, 8), span)?;
                        ptr_bytes(Ptr { alloc: Some(a), off: 0 })
                    }
                    None => ptr_bytes(Ptr { alloc: None, off: 0 }),
                }
            }
            // 環境変数の設定・削除：インタプリタのプロセスの環境を変える（子プロセスにも見える）
            "tsr_setenv" | "tsr_unsetenv" => {
                let key = self.read_scalar(args[0].ptr(0), args[1].to_u128() as u64, span)?.data;
                let key = String::from_utf8_lossy(&key).into_owned();
                if name == "tsr_setenv" {
                    let val = self.read_scalar(args[2].ptr(0), args[3].to_u128() as u64, span)?.data;
                    std::env::set_var(&key, String::from_utf8_lossy(&val).as_ref());
                } else {
                    std::env::remove_var(&key);
                }
                Bytes::from_u128(0, 4)
            }
            "tsr_clock_ns" => Bytes::from_u128(
                (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u128).unwrap_or(0) + self.sleep_offset) & (u64::MAX as u128),
                8,
            ),
            "tsr_clock_realtime_ns" => Bytes::from_u128(
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u128).unwrap_or(0),
                8,
            ),
            "tsr_getpid" => Bytes::from_u128(std::process::id() as u128, 8),
            "getpid" => Bytes::from_u128(std::process::id() as u128, 4),
            "tsr_spawn" => {
                let p = args[0].ptr(0);
                let n = args[1].to_u128() as u64;
                let data = self.read_scalar(p, n, span)?.data;
                let parts: Vec<String> = data.split(|b| *b == 0).filter(|x| !x.is_empty()).map(|x| String::from_utf8_lossy(x).into_owned()).collect();
                let r: i64 = match parts.split_first() {
                    Some((prog, rest)) => match std::process::Command::new(prog).args(rest).spawn() {
                        Ok(c) => {
                            let id = c.id() as i64;
                            self.children.insert(id, c);
                            id
                        }
                        Err(_) => -1,
                    },
                    None => -1,
                };
                Bytes::from_u128(r as u64 as u128, 8)
            }
            "tsr_spawn_stdio" => {
                use std::process::Stdio;
                let split = |d: Vec<u8>| -> Vec<String> { d.split(|b| *b == 0).filter(|x| !x.is_empty()).map(|x| String::from_utf8_lossy(x).into_owned()).collect() };
                let argv = split(self.read_scalar(args[0].ptr(0), args[1].to_u128() as u64, span)?.data);
                let cwd = String::from_utf8_lossy(&self.read_scalar(args[3].ptr(0), args[4].to_u128() as u64, span)?.data).into_owned();
                let envs = split(self.read_scalar(args[5].ptr(0), args[6].to_u128() as u64, span)?.data);
                let modes = args[8].to_u128() as u32;
                let fdp = args[9].ptr(0);
                let given = self.read_scalar(fdp, 24, span)?.data;
                let given_fd = |i: usize| i64::from_le_bytes(given[i * 8..i * 8 + 8].try_into().unwrap());
                let mut pid: i64 = -1;
                let mut out_fds = [-1i64; 3];
                if let Some((prog, rest)) = argv.split_first() {
                    let mut c = std::process::Command::new(prog);
                    c.args(rest);
                    if !cwd.is_empty() {
                        c.current_dir(&cwd);
                    }
                    for e in &envs {
                        if let Some((k, v)) = e.split_once('=') {
                            c.env(k, v);
                        }
                    }
                    for i in 0..3usize {
                        let m = (modes >> (2 * i)) & 3;
                        let st = match m {
                            1 => Stdio::null(),
                            2 => Stdio::piped(),
                            3 => match self.pipes.remove(&given_fd(i)) {
                                Some(ChildPipe::Out(o)) => Stdio::from(o),
                                Some(ChildPipe::Err(o)) => Stdio::from(o),
                                Some(ChildPipe::In(o)) => Stdio::from(o),
                                None => Stdio::null(),
                            },
                            _ => Stdio::inherit(),
                        };
                        match i {
                            0 => c.stdin(st),
                            1 => c.stdout(st),
                            _ => c.stderr(st),
                        };
                    }
                    let spawned = c.spawn();
                    if let Err(e) = &spawned {
                        self.last_os = os_code(e);
                    }
                    if let Ok(mut ch) = spawned {
                        pid = ch.id() as i64;
                        let mut put = |p: ChildPipe, slot: usize, this: &mut Self| {
                            let h = this.next_pipe;
                            this.next_pipe += 1;
                            this.pipes.insert(h, p);
                            out_fds[slot] = h;
                        };
                        if let Some(x) = ch.stdin.take() {
                            put(ChildPipe::In(x), 0, self);
                        }
                        if let Some(x) = ch.stdout.take() {
                            put(ChildPipe::Out(x), 1, self);
                        }
                        if let Some(x) = ch.stderr.take() {
                            put(ChildPipe::Err(x), 2, self);
                        }
                        self.children.insert(pid, ch);
                    }
                }
                let mut b = Bytes::zeroed(24);
                for (i, f) in out_fds.iter().enumerate() {
                    let v = Bytes::from_u128(*f as u64 as u128, 8);
                    b.data[i * 8..i * 8 + 8].copy_from_slice(&v.data);
                }
                self.write(fdp, &Bytes { data: b.data.clone(), init: vec![true; 24], prov: vec![] }, span)?;
                Bytes::from_u128(pid as u64 as u128, 8)
            }
            "tsr_pipe_read" => {
                use std::io::Read;
                let h = args[0].to_u128() as u64 as i64;
                let n = args[2].to_u128() as usize;
                let mut buf = vec![0u8; n.min(1 << 20)];
                let r: i64 = match self.pipes.get_mut(&h) {
                    Some(ChildPipe::Out(o)) => o.read(&mut buf).map(|k| k as i64).unwrap_or(-1),
                    Some(ChildPipe::Err(o)) => o.read(&mut buf).map(|k| k as i64).unwrap_or(-1),
                    _ => -1,
                };
                if r > 0 {
                    let k = r as usize;
                    self.write(args[1].ptr(0), &Bytes { data: buf[..k].to_vec(), init: vec![true; k], prov: vec![] }, span)?;
                }
                Bytes::from_u128(r as u64 as u128, 8)
            }
            "tsr_pipe_write" => {
                use std::io::Write;
                let h = args[0].to_u128() as u64 as i64;
                let data = self.read_scalar(args[1].ptr(0), args[2].to_u128() as u64, span)?.data;
                let r: i64 = match self.pipes.get_mut(&h) {
                    Some(ChildPipe::In(w)) => w.write(&data).map(|k| k as i64).unwrap_or(-1),
                    _ => -1,
                };
                Bytes::from_u128(r as u64 as u128, 8)
            }
            "tsr_net_tcp_connect" | "tsr_net_tcp_listen" | "tsr_net_udp_bind" => {
                let a = net_dec(&self.read_scalar(args[0].ptr(0), 32, span)?.data);
                let r = match name.as_str() {
                    "tsr_net_tcp_connect" => {
                        let ms = args[1].to_u128() as u64;
                        let c = if ms == 0 { std::net::TcpStream::connect(a) } else { std::net::TcpStream::connect_timeout(&a, std::time::Duration::from_millis(ms)) };
                        c.map(NetSock::Tcp)
                    }
                    "tsr_net_tcp_listen" => std::net::TcpListener::bind(a).map(NetSock::Listen),
                    _ => std::net::UdpSocket::bind(a).map(NetSock::Udp),
                };
                let v = match r {
                    Ok(sk) => {
                        let h = self.next_pipe;
                        self.next_pipe += 1;
                        self.socks.insert(h, sk);
                        h
                    }
                    Err(e) => net_code(&e),
                };
                Bytes::from_u128(v as u64 as u128, 8)
            }
            "tsr_net_accept" => {
                let h = args[0].to_u128() as u64 as i64;
                let r = match self.socks.get(&h) {
                    Some(NetSock::Listen(l)) => l.accept(),
                    _ => Err(std::io::Error::from(std::io::ErrorKind::InvalidInput)),
                };
                let v = match r {
                    Ok((s, peer)) => {
                        let a = net_enc(&peer);
                        self.write(args[1].ptr(0), &Bytes { data: a, init: vec![true; 32], prov: vec![] }, span)?;
                        let n = self.next_pipe;
                        self.next_pipe += 1;
                        self.socks.insert(n, NetSock::Tcp(s));
                        n
                    }
                    Err(e) => net_code(&e),
                };
                Bytes::from_u128(v as u64 as u128, 8)
            }
            "tsr_net_udp_connect" => {
                let h = args[0].to_u128() as u64 as i64;
                let a = net_dec(&self.read_scalar(args[1].ptr(0), 32, span)?.data);
                let v = match self.socks.get(&h) {
                    Some(NetSock::Udp(u)) => u.connect(a).map(|_| 0).unwrap_or_else(|e| net_code(&e)),
                    _ => -10,
                };
                Bytes::from_u128(v as i32 as u32 as u128, 4)
            }
            "tsr_net_recv" | "tsr_net_recv_from" => {
                use std::io::Read;
                let h = args[0].to_u128() as u64 as i64;
                let n = args[2].to_u128() as usize;
                let from = name.as_str() == "tsr_net_recv_from";
                let peek = args[if from { 4 } else { 3 }].to_u128() != 0;
                let mut buf = vec![0u8; n.min(1 << 20)];
                let r: Result<(usize, Option<std::net::SocketAddr>), std::io::Error> = match self.socks.get_mut(&h) {
                    Some(NetSock::Tcp(t)) => if peek { t.peek(&mut buf) } else { t.read(&mut buf) }.map(|k| (k, None)),
                    Some(NetSock::Udp(u)) if from => if peek { u.peek_from(&mut buf) } else { u.recv_from(&mut buf) }.map(|(k, a)| (k, Some(a))),
                    Some(NetSock::Udp(u)) => if peek { u.peek(&mut buf) } else { u.recv(&mut buf) }.map(|k| (k, None)),
                    _ => Err(std::io::Error::from(std::io::ErrorKind::InvalidInput)),
                };
                let v = match r {
                    Ok((k, a)) => {
                        if k > 0 {
                            self.write(args[1].ptr(0), &Bytes { data: buf[..k].to_vec(), init: vec![true; k], prov: vec![] }, span)?;
                        }
                        if let Some(a) = a {
                            self.write(args[3].ptr(0), &Bytes { data: net_enc(&a), init: vec![true; 32], prov: vec![] }, span)?;
                        }
                        k as i64
                    }
                    Err(e) => net_code(&e),
                };
                Bytes::from_u128(v as u64 as u128, 8)
            }
            "tsr_net_send" | "tsr_net_send_to" => {
                use std::io::Write;
                let h = args[0].to_u128() as u64 as i64;
                let data = self.read_scalar(args[1].ptr(0), args[2].to_u128() as u64, span)?.data;
                let to = if name.as_str() == "tsr_net_send_to" { Some(net_dec(&self.read_scalar(args[3].ptr(0), 32, span)?.data)) } else { None };
                let r = match (self.socks.get_mut(&h), to) {
                    (Some(NetSock::Tcp(t)), None) => t.write(&data),
                    (Some(NetSock::Udp(u)), Some(a)) => u.send_to(&data, a),
                    (Some(NetSock::Udp(u)), None) => u.send(&data),
                    _ => Err(std::io::Error::from(std::io::ErrorKind::InvalidInput)),
                };
                Bytes::from_u128(r.map(|k| k as i64).unwrap_or_else(|e| net_code(&e)) as u64 as u128, 8)
            }
            "tsr_net_addr" => {
                let h = args[0].to_u128() as u64 as i64;
                let peer = args[1].to_u128() != 0;
                let r = match self.socks.get(&h) {
                    Some(NetSock::Tcp(t)) => if peer { t.peer_addr() } else { t.local_addr() },
                    Some(NetSock::Listen(l)) if !peer => l.local_addr(),
                    Some(NetSock::Udp(u)) => if peer { u.peer_addr() } else { u.local_addr() },
                    _ => Err(std::io::Error::from(std::io::ErrorKind::NotConnected)),
                };
                let v = match r {
                    Ok(a) => {
                        self.write(args[2].ptr(0), &Bytes { data: net_enc(&a), init: vec![true; 32], prov: vec![] }, span)?;
                        0
                    }
                    Err(e) => net_code(&e),
                };
                Bytes::from_u128(v as i32 as u32 as u128, 4)
            }
            "tsr_net_shutdown" => {
                let h = args[0].to_u128() as u64 as i64;
                let how = match args[1].to_u128() { 0 => std::net::Shutdown::Read, 1 => std::net::Shutdown::Write, _ => std::net::Shutdown::Both };
                let v = match self.socks.get(&h) {
                    Some(NetSock::Tcp(t)) => t.shutdown(how).map(|_| 0).unwrap_or_else(|e| net_code(&e)),
                    _ => -8,
                };
                Bytes::from_u128(v as i32 as u32 as u128, 4)
            }
            "tsr_net_close" => {
                let h = args[0].to_u128() as u64 as i64;
                self.socks.remove(&h);
                Bytes::default()
            }
            "tsr_net_dup" => {
                let h = args[0].to_u128() as u64 as i64;
                let r = match self.socks.get(&h) {
                    Some(NetSock::Tcp(t)) => t.try_clone().map(NetSock::Tcp),
                    Some(NetSock::Listen(l)) => l.try_clone().map(NetSock::Listen),
                    Some(NetSock::Udp(u)) => u.try_clone().map(NetSock::Udp),
                    None => Err(std::io::Error::from(std::io::ErrorKind::InvalidInput)),
                };
                let v = match r {
                    Ok(sk) => {
                        let n = self.next_pipe;
                        self.next_pipe += 1;
                        self.socks.insert(n, sk);
                        n
                    }
                    Err(e) => net_code(&e),
                };
                Bytes::from_u128(v as u64 as u128, 8)
            }
            "tsr_net_option" => {
                // opt：0 読込みの時間切れ、1 書込みの時間切れ、2 TCP_NODELAY、3 SO_BROADCAST、4 TTL
                let h = args[0].to_u128() as u64 as i64;
                let opt = args[1].to_u128() as u32;
                let get = args[2].to_u128() != 0;
                let val = args[3].to_u128() as u64;
                let dur = |v: u64| if v == 0 { None } else { Some(std::time::Duration::from_millis(v)) };
                let ms = |d: Option<std::time::Duration>| d.map(|d| d.as_millis() as i64).unwrap_or(0);
                let un = || Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
                let r: std::io::Result<i64> = match (self.socks.get(&h), opt) {
                    (Some(NetSock::Tcp(t)), 0) => if get { t.read_timeout().map(ms) } else { t.set_read_timeout(dur(val)).map(|_| 0) },
                    (Some(NetSock::Tcp(t)), 1) => if get { t.write_timeout().map(ms) } else { t.set_write_timeout(dur(val)).map(|_| 0) },
                    (Some(NetSock::Tcp(t)), 2) => if get { t.nodelay().map(|b| b as i64) } else { t.set_nodelay(val != 0).map(|_| 0) },
                    (Some(NetSock::Tcp(t)), 4) => if get { t.ttl().map(|b| b as i64) } else { t.set_ttl(val as u32).map(|_| 0) },
                    (Some(NetSock::Listen(l)), 4) => if get { l.ttl().map(|b| b as i64) } else { l.set_ttl(val as u32).map(|_| 0) },
                    (Some(NetSock::Udp(u)), 0) => if get { u.read_timeout().map(ms) } else { u.set_read_timeout(dur(val)).map(|_| 0) },
                    (Some(NetSock::Udp(u)), 1) => if get { u.write_timeout().map(ms) } else { u.set_write_timeout(dur(val)).map(|_| 0) },
                    (Some(NetSock::Udp(u)), 3) => if get { u.broadcast().map(|b| b as i64) } else { u.set_broadcast(val != 0).map(|_| 0) },
                    (Some(NetSock::Udp(u)), 4) => if get { u.ttl().map(|b| b as i64) } else { u.set_ttl(val as u32).map(|_| 0) },
                    _ => un(),
                };
                Bytes::from_u128(r.unwrap_or_else(|e| net_code(&e)) as u64 as u128, 8)
            }
            "tsr_net_resolve" => {
                use std::net::ToSocketAddrs;
                let host = self.read_scalar(args[0].ptr(0), args[1].to_u128() as u64, span)?.data;
                let port = args[2].to_u128() as u16;
                let max = args[4].to_u128() as usize;
                let host = String::from_utf8_lossy(&host).into_owned();
                let v = match (host.as_str(), port).to_socket_addrs() {
                    Ok(it) => {
                        let mut out: Vec<Vec<u8>> = Vec::new();
                        for a in it {
                            let e = net_enc(&a);
                            if out.len() < max && !out.contains(&e) {
                                out.push(e);
                            }
                        }
                        let n = out.len();
                        if n > 0 {
                            let data: Vec<u8> = out.concat();
                            self.write(args[3].ptr(0), &Bytes { data, init: vec![true; 32 * n], prov: vec![] }, span)?;
                        }
                        n as i64
                    }
                    Err(_) => -11,
                };
                Bytes::from_u128(v as u64 as u128, 8)
            }
            "tsr_pipe_close" => {
                let h = args[0].to_u128() as u64 as i64;
                self.pipes.remove(&h);
                Bytes::default()
            }
            "tsr_wait" => {
                use std::os::unix::process::ExitStatusExt;
                let pid = args[0].to_u128() as u64 as i64;
                let block = args[1].to_u128() != 0;
                let r: i64 = match self.children.get_mut(&pid) {
                    Some(c) => {
                        let st = if block { c.wait().ok() } else { c.try_wait().ok().flatten() };
                        match st {
                            Some(st) => {
                                self.children.remove(&pid);
                                match (st.code(), st.signal()) {
                                    (Some(code), _) => code as i64,
                                    (None, Some(sig)) => 256 + sig as i64,
                                    _ => -1,
                                }
                            }
                            None if block => -1,
                            None => -2,
                        }
                    }
                    None => -1,
                };
                Bytes::from_u128(r as u64 as u128, 8)
            }
            "tsr_kill" => {
                let pid = args[0].to_u128() as u64 as i64;
                let r: i32 = match self.children.get_mut(&pid) { Some(c) => if c.kill().is_ok() { 0 } else { -1 }, None => -1 };
                Bytes::from_u128(r as u32 as u128, 4)
            }
            _ => return self.err(format!("external function `{}` is not supported by the interpreter", name), span),
        })
    }

    /// 結果をコンパイル時定数に変換する（ヒープを指すポインタは不可）
    fn freeze(&self, b: &Bytes, align: u64, span: Span, memo: &mut HashMap<AllocId, Rc<ConstAlloc>>) -> R<Rc<ConstAlloc>> {
        let mut relocs = vec![];
        for (off, a) in &b.prov {
            let al = &self.allocs[*a];
            if al.kind == AllocKind::Heap {
                return self.err("a compile-time value cannot contain a pointer to heap memory (e.g. `String`, `Vec`); return plain data or `&'static str`", span);
            }
            if al.kind == AllocKind::Stack {
                return self.err("a compile-time value cannot contain a reference to a local variable", span);
            }
            let target = match memo.get(a) {
                Some(t) => t.clone(),
                None => {
                    let ab = Bytes { data: al.data.clone(), init: al.init.clone(), prov: al.prov.iter().map(|(k, v)| (*k, *v)).collect() };
                    let t = self.freeze(&ab, al.align, span, memo)?;
                    memo.insert(*a, t.clone());
                    t
                }
            };
            let mut x = [0u8; 8];
            x.copy_from_slice(&b.data[*off..*off + 8]);
            relocs.push((*off as u64, target, u64::from_le_bytes(x)));
        }
        let mut data = b.data.clone();
        for (off, _) in &b.prov {
            data[*off..*off + 8].copy_from_slice(&[0; 8]);
        }
        // 関数ポインタ（来歴を持たない、この評価で作った関数の番号の値）：関数への再配置にする
        let mut fn_relocs = vec![];
        if !self.fn_ptrs.is_empty() {
            let mut off = 0usize;
            while off + 8 <= data.len() {
                if !b.prov.iter().any(|(o, _)| *o == off) && b.init.get(off..off + 8).map(|x| x.iter().all(|y| *y)).unwrap_or(false) {
                    let v = u64::from_le_bytes(data[off..off + 8].try_into().unwrap());
                    if v >= FN_PTR_BASE && (v - FN_PTR_BASE) % 16 == 0 && (((v - FN_PTR_BASE) / 16) as usize) < self.fn_ptrs.len() {
                        fn_relocs.push((off as u64, self.fn_ptrs[((v - FN_PTR_BASE) / 16) as usize].clone()));
                        data[off..off + 8].copy_from_slice(&[0; 8]);
                    }
                }
                off += 8;
            }
        }
        Ok(Rc::new(ConstAlloc { bytes: data, relocs, align, fn_relocs }))
    }
}

pub fn fmt_f64(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if v == v.trunc() && v.abs() < 1e16 {
        if v == 0.0 && v.is_sign_negative() {
            return "-0".into();
        }
        return format!("{}", v as i64);
    }
    // ランタイム（tsr_fmt_f64）と同じく、往復で同じ値に戻る最小の精度で C の `%.*g` 形式にする
    for prec in 1..=17usize {
        let s = fmt_g(v, prec);
        if s.parse::<f64>().ok() == Some(v) || prec == 17 {
            return s;
        }
    }
    unreachable!()
}

/// C の `printf("%.*g", prec, v)` と同じ文字列を作る（有限の値のみ）
fn fmt_g(v: f64, prec: usize) -> String {
    let e = format!("{:.*e}", prec - 1, v);
    let (mant, exp) = e.split_once('e').unwrap();
    let x: i32 = exp.parse().unwrap();
    let strip = |s: &str| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s.to_string()
        }
    };
    if x < -4 || x >= prec as i32 {
        format!("{}e{}{:02}", strip(mant), if x < 0 { '-' } else { '+' }, x.abs())
    } else {
        strip(&format!("{:.*}", (prec as i32 - 1 - x) as usize, v))
    }
}

// ---------------- コンパイラから使う入口 ----------------

fn report(tcx: &Tcx, halt: Halt, what: &str, d: DefId) {
    let span = tcx.def(d).span;
    match halt {
        Halt::Error(m, sp) => tcx.emit(
            Diagnostic::error("E4004", "comptime-eval-failed").arg("what", what).arg("detail", m).span(if sp.is_dummy() { span } else { sp }),
        ),
        Halt::Panic(m) => tcx.emit(Diagnostic::error("E4004", "comptime-panic").arg("what", what).arg("detail", m).span(span)),
        Halt::Exit(c) => tcx.emit(Diagnostic::error("E4004", "comptime-eval-failed").arg("what", what).arg("detail", format!("exit({})", c)).span(span)),
    }
}

fn eval_body(tcx: &Tcx, body: &Body, substs: &Substs, what: &str, d: DefId, span: Span) -> Result<ConstValue, ()> {
    let lcx = LayoutCx::default();
    let mut it = Interp::new(tcx, &lcx, Mode::Comptime);
    let r = it.run_body(body, substs, vec![]);
    match r {
        Ok(b) => {
            let ty = mono_ty(tcx, body.return_ty(), substs);
            let l = lcx.of(tcx, &ty);
            if b.init.iter().any(|x| !x) && l.size > 0 && l.scalar.is_some() {
                report(tcx, Halt::Error("result is not fully initialized".into(), span), what, d);
                return Err(());
            }
            let mut memo = HashMap::new();
            match it.freeze(&b, l.align, span, &mut memo) {
                Ok(a) => Ok(ConstValue { alloc: a }),
                Err(h) => {
                    report(tcx, h, what, d);
                    Err(())
                }
            }
        }
        Err(h) => {
            report(tcx, h, what, d);
            Err(())
        }
    }
}

pub fn eval_const_item(tcx: &Tcx, d: DefId, substs: &Substs) -> Result<ConstValue, ()> {
    // トレイトの関連定数は実装の定数にする（§8.4.1）
    let (d, substs) = tcx.resolve_const(d, substs);
    let substs = &substs;
    let key = (d, substs.clone());
    if let Some(v) = tcx.const_values.borrow().get(&key) {
        return v.clone();
    }
    let Some(body) = tcx.mir.get(&d).cloned() else { return Err(()) };
    let body = tcx.mono_body(&body, substs);
    let r = eval_body(tcx, &body, substs, &format!("const {}", tcx.def_name(d)), d, tcx.def(d).span);
    tcx.const_values.borrow_mut().insert(key, r.clone());
    r
}

pub fn eval_comptime_block(tcx: &Tcx, owner: DefId, e: u32, substs: &Substs) -> Result<ConstValue, ()> {
    let key = (owner, e, substs.clone());
    if let Some(v) = tcx.comptime_blocks.borrow().get(&key) {
        return v.clone();
    }
    let Some(body) = tcx.mir_sub.get(&(owner, e)).cloned() else { return Err(()) };
    let body = tcx.mono_body(&body, substs);
    let span = tcx.hir.get(&owner).map(|h| h.expr(e).span).unwrap_or(Span::DUMMY);
    let r = eval_body(tcx, &body, substs, "comptime block", owner, span);
    tcx.comptime_blocks.borrow_mut().insert(key, r.clone());
    r
}

/// プログラム全体を解釈実行する（tsr run --interp）。未定義動作を検出したら報告する
pub fn run_program(tcx: &Tcx, main: &Instance) -> (i32, Option<String>) {
    let lcx = LayoutCx::default();
    let mut it = Interp::new(tcx, &lcx, Mode::Run);
    // main が戻ったら、最初のスレッドのスレッドごとの値を後始末する（ネイティブのランタイムと同じ）
    let r = it.call_instance(main, vec![], Span::DUMMY).and_then(|v| {
        let (p, d) = it.tls[0];
        if p.alloc.is_some() && (d.alloc.is_some() || d.off != 0) {
            it.call_fn_ptr(d, p, Span::DUMMY)?;
        }
        Ok(v)
    });
    // 単位型でない戻り値は Termination.report で終了コードにする（§9.6）
    let r = r.and_then(|v| {
        let body = tcx.instance_mir(main).unwrap();
        let rt = mono_ty(tcx, body.return_ty(), &main.substs);
        if rt.is_unit() {
            return Ok(0);
        }
        let l = it.layout(&rt);
        let a = it.alloc(l.size.max(1), l.align.max(1), AllocKind::Stack, Span::DUMMY)?;
        let p = Ptr { alloc: Some(a), off: 0 };
        if l.size > 0 {
            it.write(p, &v, Span::DUMMY)?;
        }
        let ri = Instance::item(tcx.lang_item("report_main_error"), vec![GenericArg::Ty(rt.clone())].into());
        let mut pb = Bytes::zeroed(8);
        pb.set_ptr(0, p);
        let c = it.call_instance(&ri, vec![pb], Span::DUMMY)?;
        Ok(c.to_u128() as u32 as i32)
    });
    match r {
        Ok(c) => (c, None),
        Err(Halt::Exit(c)) => (c, None),
        Err(Halt::Panic(m)) => (101, Some(m)),
        Err(Halt::Error(m, sp)) => {
            let loc = it.loc_str(sp);
            (134, Some(format!("undefined behavior detected at {}: {}", loc, m)))
        }
    }
}

/// 型情報（std.meta.TypeInfo）を定数として作る
pub fn type_info_value(tcx: &Tcx, lcx: &LayoutCx, t: &Ty) -> Option<ConstValue> {
    let meta_mod = tcx.roots.get("std").and_then(|r| tcx.mods.get(r)).and_then(|m| m.types.get("meta")).map(|b| b.res)?;
    let Res::Def(mm) = meta_mod else { return None };
    let find = |n: &str| -> Option<DefId> {
        match tcx.mods.get(&mm)?.types.get(n)?.res {
            Res::Def(d) => Some(d),
            _ => None,
        }
    };
    let ti = find("TypeInfo")?;
    let fi = find("FieldInfo")?;
    let tk = find("TypeKind")?;
    let ti_ty = Ty::new(TyKind::Adt(ti, empty_substs()));
    let fi_ty = Ty::new(TyKind::Adt(fi, empty_substs()));
    let ti_l = lcx.of(tcx, &ti_ty);
    let fi_l = lcx.of(tcx, &fi_ty);
    let l = lcx.of(tcx, t);
    let str_alloc = |s: &str| Rc::new(ConstAlloc::plain(s.as_bytes().to_vec(), vec![], 1));
    let kind_name = match t.kind() {
        TyKind::Int(_) => "Int",
        TyKind::Float(_) => "Float",
        TyKind::Bool => "Bool",
        TyKind::Char => "Char",
        TyKind::Str => "Str",
        TyKind::Adt(d, _) if tcx.adt(*d).is_enum => "Enum",
        TyKind::Adt(..) => "Struct",
        TyKind::Tuple(v) if v.is_empty() => "Unit",
        TyKind::Tuple(_) => "Tuple",
        TyKind::Array(..) => "Array",
        TyKind::Slice(_) => "Slice",
        TyKind::Ref(..) => "Ref",
        TyKind::Ptr(..) => "Ptr",
        TyKind::FnPtr(_) | TyKind::FnDef(..) => "Fn",
        TyKind::Never => "Never",
        _ => "Other",
    };
    let kind_idx = tcx.variant_index_by_name(tk, kind_name);
    // フィールド一覧
    let mut fields: Vec<(String, Ty, u64)> = vec![];
    let mut variants: Vec<String> = vec![];
    match t.kind() {
        TyKind::Adt(d, s) => {
            let a = tcx.adt(*d);
            if a.is_enum {
                variants = a.variants.iter().map(|v| v.name.clone()).collect();
            } else {
                for (i, f) in a.variants[0].fields.iter().enumerate() {
                    fields.push((f.name.clone(), mono_ty(tcx, &f.ty, s), l.fields.get(i).copied().unwrap_or(0)));
                }
            }
        }
        TyKind::Tuple(v) => {
            for (i, ft) in v.iter().enumerate() {
                fields.push((i.to_string(), ft.clone(), l.fields[i]));
            }
        }
        _ => {}
    }
    let fsz = fi_l.size as usize;
    let mut farr = vec![0u8; fsz * fields.len()];
    let mut frel = vec![];
    let fa = tcx.adt(fi);
    let fidx = |n: &str| fa.variants[0].fields.iter().position(|f| f.name == n).unwrap();
    for (k, (name, ft, off)) in fields.iter().enumerate() {
        let base = k * fsz;
        let tn = tcx.ty_str(ft);
        let o_name = fi_l.fields[fidx("name")] as usize;
        frel.push(((base + o_name) as u64, str_alloc(name), 0));
        farr[base + o_name + 8..base + o_name + 16].copy_from_slice(&(name.len() as u64).to_le_bytes());
        let o_tn = fi_l.fields[fidx("type_name")] as usize;
        frel.push(((base + o_tn) as u64, str_alloc(&tn), 0));
        farr[base + o_tn + 8..base + o_tn + 16].copy_from_slice(&(tn.len() as u64).to_le_bytes());
        let o_off = fi_l.fields[fidx("offset")] as usize;
        farr[base + o_off..base + o_off + 8].copy_from_slice(&off.to_le_bytes());
        let o_sz = fi_l.fields[fidx("size")] as usize;
        let fs = lcx.of(tcx, ft).size;
        farr[base + o_sz..base + o_sz + 8].copy_from_slice(&fs.to_le_bytes());
    }
    let fields_alloc = Rc::new(ConstAlloc::plain(farr, frel, 8));
    let mut varr = vec![0u8; 16 * variants.len()];
    let mut vrel = vec![];
    for (k, v) in variants.iter().enumerate() {
        vrel.push(((k * 16) as u64, str_alloc(v), 0));
        varr[k * 16 + 8..k * 16 + 16].copy_from_slice(&(v.len() as u64).to_le_bytes());
    }
    let variants_alloc = Rc::new(ConstAlloc::plain(varr, vrel, 8));
    let ta = tcx.adt(ti);
    let tidx = |n: &str| ta.variants[0].fields.iter().position(|f| f.name == n).unwrap();
    let mut bytes = vec![0u8; ti_l.size as usize];
    let mut rel = vec![];
    let name = tcx.ty_str(t);
    let o = ti_l.fields[tidx("name")] as usize;
    rel.push((o as u64, str_alloc(&name), 0));
    bytes[o + 8..o + 16].copy_from_slice(&(name.len() as u64).to_le_bytes());
    let o = ti_l.fields[tidx("kind")] as usize;
    let kl = lcx.of(tcx, &Ty::new(TyKind::Adt(tk, empty_substs())));
    bytes[o..o + kl.size as usize].copy_from_slice(&(kind_idx as u64).to_le_bytes()[..kl.size as usize]);
    let o = ti_l.fields[tidx("size")] as usize;
    bytes[o..o + 8].copy_from_slice(&l.size.to_le_bytes());
    let o = ti_l.fields[tidx("align")] as usize;
    bytes[o..o + 8].copy_from_slice(&l.align.to_le_bytes());
    let o = ti_l.fields[tidx("fields")] as usize;
    rel.push((o as u64, fields_alloc, 0));
    bytes[o + 8..o + 16].copy_from_slice(&(fields.len() as u64).to_le_bytes());
    let o = ti_l.fields[tidx("variants")] as usize;
    rel.push((o as u64, variants_alloc, 0));
    bytes[o + 8..o + 16].copy_from_slice(&(variants.len() as u64).to_le_bytes());
    Some(ConstValue { alloc: Rc::new(ConstAlloc::plain(bytes, rel, ti_l.align)) })
}

/// runtime/tsr_rt.c の tsr_fmt_f64_spec と同じ書式化
fn fmt_f64_spec(v: f64, mode: u64, prec: u64) -> String {
    let is_f32 = mode & 4 != 0;
    let mode = mode & 3;
    let prec = if prec != u64::MAX { prec.min(65535) as usize } else { usize::MAX };
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if mode == 0 {
        return format!("{:.*}", prec, v);
    }
    let s = match (prec == usize::MAX, is_f32) {
        (true, true) => format!("{:e}", v as f32),
        (true, false) => format!("{:e}", v),
        (false, _) => format!("{:.*e}", prec, v),
    };
    if mode == 2 { s.replace('e', "E") } else { s }
}

mod libm {
    extern "C" {
        pub fn exp(x: f64) -> f64;
        pub fn log(x: f64) -> f64;
        pub fn sin(x: f64) -> f64;
        pub fn cos(x: f64) -> f64;
        pub fn tan(x: f64) -> f64;
        pub fn asin(x: f64) -> f64;
        pub fn acos(x: f64) -> f64;
        pub fn atan(x: f64) -> f64;
        pub fn sinh(x: f64) -> f64;
        pub fn cosh(x: f64) -> f64;
        pub fn tanh(x: f64) -> f64;
        pub fn asinh(x: f64) -> f64;
        pub fn acosh(x: f64) -> f64;
        pub fn atanh(x: f64) -> f64;
        pub fn log2(x: f64) -> f64;
        pub fn log10(x: f64) -> f64;
        pub fn cbrt(x: f64) -> f64;
        pub fn exp2(x: f64) -> f64;
        pub fn expm1(x: f64) -> f64;
        pub fn log1p(x: f64) -> f64;
        pub fn pow(x: f64, y: f64) -> f64;
        pub fn atan2(y: f64, x: f64) -> f64;
        pub fn hypot(x: f64, y: f64) -> f64;
        pub fn fma(x: f64, y: f64, z: f64) -> f64;
    }
}

extern "C" {
    fn dlopen(file: *const std::ffi::c_char, mode: i32) -> *mut std::ffi::c_void;
    fn dlsym(handle: *mut std::ffi::c_void, name: *const std::ffi::c_char) -> *mut std::ffi::c_void;
}

/// ネイティブのプログラムがリンクする libm（libm.so.6）の関数。処理系自身にリンクされた同名の関数
/// （Rust の compiler-builtins のものなど）は結果が最後の桁で異なることがあるため、共有ライブラリから直接引く
fn system_libm(name: &str) -> Option<usize> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static HANDLE: OnceLock<usize> = OnceLock::new();
    static SYMS: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();
    // SAFETY: dlopen・dlsym には NUL 終端の文字列を渡す。得たハンドルは閉じずに使い続ける
    let h = *HANDLE.get_or_init(|| unsafe { dlopen(c"libm.so.6".as_ptr(), 2) as usize });
    if h == 0 {
        return None;
    }
    let mut syms = SYMS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap();
    if let Some(&p) = syms.get(name) {
        return (p != 0).then_some(p);
    }
    let cname = std::ffi::CString::new(name).ok()?;
    // SAFETY: h は dlopen が返した有効なハンドル
    let p = unsafe { dlsym(h as *mut std::ffi::c_void, cname.as_ptr()) as usize };
    syms.insert(name.to_string(), p);
    (p != 0).then_some(p)
}

/// libm の関数（std.sys で宣言したもの）を、ネイティブのプログラムと同じ libm で評価する。libm の関数でなければ None
fn libm_call(name: &str, args: &[Bytes]) -> Option<f64> {
    const LIBM: [&str; 24] = ["exp", "log", "sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "asinh", "acosh", "atanh", "log2", "log10", "cbrt", "exp2", "expm1", "log1p", "pow", "atan2", "hypot", "fma"];
    if !LIBM.contains(&name) {
        return None;
    }
    let f = |i: usize| f64::from_bits(args[i].to_u128() as u64);
    if let Some(p) = system_libm(name) {
        // SAFETY: p は libm の同名の関数で、std.sys の宣言どおり f64 を 1〜3 個受け取って f64 を返す。メモリに触れない
        unsafe {
            match name {
                "pow" | "atan2" | "hypot" => {
                    let g: extern "C" fn(f64, f64) -> f64 = std::mem::transmute(p);
                    return Some(g(f(0), f(1)));
                }
                "fma" => {
                    let g: extern "C" fn(f64, f64, f64) -> f64 = std::mem::transmute(p);
                    return Some(g(f(0), f(1), f(2)));
                }
                "exp" | "log" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sinh" | "cosh" | "tanh" | "asinh" | "acosh" | "atanh" | "log2" | "log10" | "cbrt" | "exp2" | "expm1" | "log1p" => {
                    let g: extern "C" fn(f64) -> f64 = std::mem::transmute(p);
                    return Some(g(f(0)));
                }
                _ => return None,
            }
        }
    }
    // SAFETY: libm の関数は任意の f64 を受け付け、メモリに触れない
    Some(unsafe {
        match name {
            "exp" => libm::exp(f(0)),
            "log" => libm::log(f(0)),
            "sin" => libm::sin(f(0)),
            "cos" => libm::cos(f(0)),
            "tan" => libm::tan(f(0)),
            "asin" => libm::asin(f(0)),
            "acos" => libm::acos(f(0)),
            "atan" => libm::atan(f(0)),
            "sinh" => libm::sinh(f(0)),
            "cosh" => libm::cosh(f(0)),
            "tanh" => libm::tanh(f(0)),
            "asinh" => libm::asinh(f(0)),
            "acosh" => libm::acosh(f(0)),
            "atanh" => libm::atanh(f(0)),
            "log2" => libm::log2(f(0)),
            "log10" => libm::log10(f(0)),
            "cbrt" => libm::cbrt(f(0)),
            "exp2" => libm::exp2(f(0)),
            "expm1" => libm::expm1(f(0)),
            "log1p" => libm::log1p(f(0)),
            "pow" => libm::pow(f(0), f(1)),
            "atan2" => libm::atan2(f(0), f(1)),
            "hypot" => libm::hypot(f(0), f(1)),
            "fma" => libm::fma(f(0), f(1), f(2)),
            _ => return None,
        }
    })
}
