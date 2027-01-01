//! 増分コンパイル（§15.4.1）：フロントエンドの結果のキャッシュ。
//!
//! 借用検査（領域の検査）は、関数本体の MIR と、本体の外のもの（シグネチャ・型の定義・impl・属性など）
//! と、呼び出す非公開関数の推論されたライフタイム関係（§7.5。呼ばれる側の本体から決まる）だけで決まる、
//! 誤りを報告するだけの検査である。そこで次の鍵で「誤りも警告もなかった」ことを覚えておき、同じ鍵の本体は
//! 次のビルドで検査を省く：
//!
//! - 本体の外の指紋：コンパイラ自身・オプション・すべての入力ファイルの、関数本体（`{ … }`）と自由関数を
//!   除いた字句の列（空白・注釈は含めない）。定義は DefId ではなく安定な番号（Tcx::stable_ids）で表す
//! - 本体の MIR（位置の情報は除く。結果に誤りがないときは位置を使わないので、行がずれても使い回せる）
//! - 本体が呼ぶ、本体から関係を推論する関数の、推論された関係
//!
//! 誤りや警告を出した本体は覚えない（毎回検査して、同じ診断を出す）。キャッシュの中身は今回のビルドで
//! 使った鍵だけに入れ替える。

use crate::ctx::{DefAst, Tcx};
use crate::mir::{Body, ConstKind, Operand, Rvalue, StmtKind, TermKind};
use crate::ty::DefId;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::PathBuf;

const MAGIC: &[u8] = b"TSRBCK2\n";

pub struct CheckCache {
    path: PathBuf,
    salt: [u8; 32],
    old: HashSet<[u8; 32]>,
    new: HashSet<[u8; 32]>,
    pub hits: usize,
    pub misses: usize,
}

impl CheckCache {
    /// tcx.opts.incr_dir があれば、そこの `name` を開く（なければ None：キャッシュしない）
    pub fn open(tcx: &Tcx, name: &str) -> Option<CheckCache> {
        let dir = tcx.opts.incr_dir.as_ref()?;
        let path = dir.join(name);
        let salt = salt(tcx);
        let mut old = HashSet::new();
        if let Ok(data) = std::fs::read(&path) {
            if data.len() >= MAGIC.len() + 32 && &data[..MAGIC.len()] == MAGIC && data[MAGIC.len()..MAGIC.len() + 32] == salt {
                for k in data[MAGIC.len() + 32..].chunks_exact(32) {
                    old.insert(k.try_into().unwrap());
                }
            }
        }
        Some(CheckCache { path, salt, old, new: HashSet::new(), hits: 0, misses: 0 })
    }

    /// 本体の鍵
    pub fn key(&self, tcx: &Tcx, body: &Body) -> [u8; 32] {
        let (h, refs) = body_fingerprint(body);
        self.key_parts(tcx, &h, &refs)
    }

    /// 本体の MIR の指紋と、本体が参照する関数（body_fingerprint）から作る鍵
    pub fn key_parts(&self, tcx: &Tcx, body_hash: &[u8; 16], refs: &[DefId]) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(self.salt);
        h.update(body_hash);
        // 呼び出す非公開関数のうち、ライフタイム関係を本体から推論するもの（§7.5）の関係
        for &d in refs {
            if tcx.all_generic_params(d).iter().any(|p| p.infer_from_body) {
                h.update(tcx.stable_ids()[d.0 as usize]);
                h.update(format!("infer {:?};", tcx.inferred_outlives_of(d)).as_bytes());
            }
        }
        h.finalize().into()
    }

    /// 前回のビルドで誤りなしと分かっている鍵か（分かっていれば今回も使った印を付ける）
    pub fn hit(&mut self, key: &[u8; 32]) -> bool {
        if self.old.contains(key) {
            self.new.insert(*key);
            self.hits += 1;
            true
        } else {
            self.misses += 1;
            false
        }
    }

    /// 誤りなしだった鍵を覚える
    pub fn insert(&mut self, key: [u8; 32]) {
        self.new.insert(key);
    }

    pub fn save(&self) {
        if let Some(d) = self.path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let mut keys: Vec<&[u8; 32]> = self.new.iter().collect();
        keys.sort();
        let mut data = MAGIC.to_vec();
        data.extend_from_slice(&self.salt);
        for k in keys {
            data.extend_from_slice(k);
        }
        let tmp = self.path.with_extension(format!("tmp{}", std::process::id()));
        if std::fs::write(&tmp, data).is_ok() && std::fs::rename(&tmp, &self.path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// 本体の MIR の指紋（位置の情報は除く）と、本体が値として参照する関数（重複なし、現れた順）
pub fn body_fingerprint(body: &Body) -> ([u8; 16], Vec<DefId>) {
    let mut hs = StableHasher::new();
    hash_body(body, &mut hs);
    let mut seen = HashSet::new();
    let mut refs = vec![];
    for_each_fn_ref(body, &mut |d| {
        if seen.insert(d) {
            refs.push(d);
        }
    });
    (hs.finish128(), refs)
}

/// 本体が値として参照する関数（呼出し・関数の値）
fn for_each_fn_ref(body: &Body, f: &mut dyn FnMut(DefId)) {
    let mut op = |o: &Operand, f: &mut dyn FnMut(DefId)| {
        if let Operand::Const(c) = o {
            if let ConstKind::FnDef(d, _) = &c.kind {
                f(*d)
            }
        }
    };
    for b in &body.blocks {
        for s in &b.stmts {
            if let StmtKind::Assign(_, rv) = &s.kind {
                match rv {
                    Rvalue::Use(o) | Rvalue::UnOp(_, o) | Rvalue::Cast(_, o, _) | Rvalue::Repeat(o, _) | Rvalue::VtableLoad(o, _) => op(o, f),
                    Rvalue::BinOp(_, a, c) | Rvalue::CheckedBinOp(_, a, c) => {
                        op(a, f);
                        op(c, f)
                    }
                    Rvalue::Aggregate(_, os) | Rvalue::InlineAsm(_, _, os) => os.iter().for_each(|o| op(o, f)),
                    _ => {}
                }
            }
        }
        if let Some(t) = &b.term {
            if let TermKind::Call { func, args, .. } = &t.kind {
                op(func, f);
                args.iter().for_each(|o| op(o, f));
            }
        }
    }
}

/// 本体の MIR の構造の指紋（位置の情報は含めない）
fn hash_body(b: &Body, h: &mut StableHasher) {
    use std::hash::Hash;
    b.owner.hash(h);
    b.arg_count.hash(h);
    b.kind.hash(h);
    b.elaborated.hash(h);
    b.caller_loc.hash(h);
    b.locals.len().hash(h);
    for l in &b.locals {
        l.ty.hash(h);
        l.mutable.hash(h);
        l.name.hash(h);
        l.is_user.hash(h);
    }
    b.blocks.len().hash(h);
    for bb in &b.blocks {
        bb.is_unsafe.hash(h);
        bb.stmts.len().hash(h);
        for s in &bb.stmts {
            s.kind.hash(h);
        }
        bb.term.as_ref().map(|t| &t.kind).hash(h);
    }
}

/// 2 つの SipHash（鍵が違う）を並べた 128 ビットの指紋。コンパイラ自身の版は外の指紋に含めるので、
/// ハッシュの実装が版によって変わってもよい
struct StableHasher {
    a: std::collections::hash_map::DefaultHasher,
    b: std::collections::hash_map::DefaultHasher,
}

impl StableHasher {
    fn new() -> StableHasher {
        use std::hash::Hasher;
        let a = std::collections::hash_map::DefaultHasher::new();
        let mut b = std::collections::hash_map::DefaultHasher::new();
        b.write_u64(0x9e37_79b9_7f4a_7c15);
        StableHasher { a, b }
    }
    fn finish128(&self) -> [u8; 16] {
        use std::hash::Hasher;
        let mut o = [0u8; 16];
        o[..8].copy_from_slice(&self.a.finish().to_le_bytes());
        o[8..].copy_from_slice(&self.b.finish().to_le_bytes());
        o
    }
}

impl std::hash::Hasher for StableHasher {
    fn finish(&self) -> u64 {
        self.a.finish()
    }
    fn write(&mut self, bytes: &[u8]) {
        self.a.write(bytes);
        self.b.write(bytes);
    }
}

/// 本体の外の指紋に入れない、自由関数（impl・trait の外の関数）の属性。ほかの関数の型検査・MIR を変えない
const FREE_FN_ATTRS: &[&str] = &["test", "bench", "inline", "cold"];

/// 本体の外の指紋（salt）と、そこから除いた自由関数のシグネチャの指紋
pub struct Outline {
    salt: [u8; 32],
    /// 自由関数 → その項目（属性・`pub`・シグネチャ。本体を除く）の字句の指紋
    free_sigs: std::collections::HashMap<DefId, [u8; 16]>,
}

/// 本体の外の指紋に入れない自由関数：本体を `{ … }` で書き、本体の中に項目がなく、属性が FREE_FN_ATTRS
/// だけのもの。こうした関数のシグネチャはほかの関数の本体からパスで参照されるだけなので、参照する本体の
/// 鍵に入れれば足りる（FrontCache::key）
fn is_free_fn(tcx: &Tcx, d: DefId) -> bool {
    let def = tcx.def(d);
    def.kind == crate::ctx::DefKind::Fn && def.parent.is_none() && def.attrs.iter().all(|a| FREE_FN_ATTRS.contains(&a.name.name.as_str())) && body_range(tcx, d).is_some()
}

fn outline(tcx: &Tcx) -> std::rc::Rc<Outline> {
    if let Some(o) = tcx.outline.borrow().as_ref() {
        return o.clone();
    }
    let o = std::rc::Rc::new(compute_outline(tcx));
    *tcx.outline.borrow_mut() = Some(o.clone());
    o
}

/// コンパイラ・オプション・入力ファイルの字句（関数本体と自由関数を除く。空白・注釈は含めない）
fn compute_outline(tcx: &Tcx) -> Outline {
    use tsr_syntax::token::K;
    let mut h = Sha256::new();
    h.update(MAGIC);
    h.update(env!("CARGO_PKG_VERSION").as_bytes());
    if let Ok(exe) = std::env::current_exe() {
        if let Ok(m) = std::fs::metadata(&exe) {
            h.update(format!("{} {} {:?};", exe.display(), m.len(), m.modified().ok()).as_bytes());
        }
    }
    let o = &tcx.opts;
    h.update(
        format!(
            "opts {} {} {} {} {} {} {} {} {} {} {};",
            o.overflow_checks, o.debug_assertions, o.release, o.comptime_max_steps, o.comptime_max_memory, o.comptime_max_depth, o.test_mode, o.freestanding, o.core_only, o.target_triple, tcx.sm.files.len()
        )
        .as_bytes(),
    );
    // パッケージの層（§12.2。MIR の構築が使う）
    for p in &tcx.packages {
        h.update(format!("pkg {} {};", p.name, p.layer.name()).as_bytes());
    }
    // ファイルごとの、関数本体の範囲（`{` で始まり `}` で終わり、中に項目を持たないもの）と自由関数の範囲
    let nf = tcx.sm.files.len();
    let mut bodies: Vec<Vec<(usize, usize)>> = vec![vec![]; nf];
    let mut frees: Vec<Vec<(usize, usize, DefId)>> = vec![vec![]; nf];
    for (i, def) in tcx.defs.iter().enumerate() {
        let d = DefId(i as u32);
        let DefAst::Fn(f) = &def.ast else { continue };
        let Some(b) = &f.body else { continue };
        if body_range(tcx, d).is_none() {
            continue;
        }
        let file = b.span.file as usize;
        if is_free_fn(tcx, d) {
            let lo = def.attrs.iter().filter(|a| a.span.file as usize == file).map(|a| a.span.lo).min().unwrap_or(f.span.lo).min(f.span.lo);
            frees[file].push((lo as usize, b.span.hi as usize, d));
        }
        bodies[file].push((b.span.lo as usize, b.span.hi as usize));
    }
    let mut free_sigs = std::collections::HashMap::new();
    let diags = tsr_diag::Diags::default();
    for (fi, sf) in tcx.sm.files.iter().enumerate() {
        h.update(format!("file {} {};", sf.path, sf.is_library).as_bytes());
        let toks = tsr_syntax::lexer::lex(&sf.text, fi as u32, &diags);
        let text = sf.text.as_str();
        let tt = |t: &tsr_syntax::token::Token| &text[t.span.lo as usize..t.span.hi as usize];
        let bs = &mut bodies[fi];
        bs.sort();
        let fs = &mut frees[fi];
        fs.sort();
        // 自由関数の範囲を、前の `pub`・`unsafe`・`async`・`const`・`extern "C"` まで広げる
        let real: Vec<usize> = (0..toks.len()).filter(|&j| !toks[j].kind.is_trivia()).collect();
        for r in fs.iter_mut() {
            let mut k = real.partition_point(|&j| (toks[j].span.lo as usize) < r.0);
            while k > 0 {
                let t = &toks[real[k - 1]];
                if matches!(t.kind, K::KwPub | K::KwUnsafe | K::KwAsync | K::KwConst | K::KwExtern) || (t.kind == K::Str && k >= 2 && toks[real[k - 2]].kind == K::KwExtern) {
                    k -= 1;
                    r.0 = t.span.lo as usize;
                } else {
                    break;
                }
            }
        }
        let (mut bi, mut fj) = (0usize, 0usize);
        let mut last_nl = true;
        let mut sig: Option<(DefId, usize, Sha256)> = None;
        for t in toks.iter() {
            if t.kind.is_trivia() || t.kind == K::Eof {
                continue;
            }
            let (lo, hi) = (t.span.lo as usize, t.span.hi as usize);
            // 自由関数の項目：字句をその関数の指紋へ（本体は除く）
            if let Some((d, end, sh)) = &mut sig {
                if lo < *end {
                    let in_body = bs.iter().any(|&(a, b)| a <= lo && hi <= b && b == *end);
                    if !in_body {
                        sh.update(tt(t).as_bytes());
                        sh.update([0u8]);
                    }
                    continue;
                }
                let (d, _, sh) = sig.take().unwrap();
                let r: [u8; 32] = sh.finalize().into();
                free_sigs.insert(d, r[..16].try_into().unwrap());
            }
            while fj < fs.len() && fs[fj].1 <= lo {
                fj += 1;
            }
            if fj < fs.len() && fs[fj].0 <= lo {
                let (_, end, d) = fs[fj];
                let mut sh = Sha256::new();
                sh.update(format!("{};{};", tcx.def(d).is_pub, tcx.def(d).pkg_only).as_bytes());
                sh.update(tt(t).as_bytes());
                sh.update([0u8]);
                sig = Some((d, end, sh));
                continue;
            }
            // 関数本体は `{}` に置き換える
            while bi < bs.len() && bs[bi].1 <= lo {
                bi += 1;
            }
            if bi < bs.len() && bs[bi].0 <= lo {
                if bs[bi].0 == lo {
                    h.update(b"{}\x00");
                    last_nl = false;
                }
                continue;
            }
            // 続く改行は 1 つにまとめる
            if t.kind == K::Newline {
                if last_nl {
                    continue;
                }
                last_nl = true;
            } else {
                last_nl = false;
            }
            h.update(tt(t).as_bytes());
            h.update([0u8]);
        }
        if let Some((d, _, sh)) = sig.take() {
            let r: [u8; 32] = sh.finalize().into();
            free_sigs.insert(d, r[..16].try_into().unwrap());
        }
        h.update(b"\x01");
    }
    Outline { salt: h.finalize().into(), free_sigs }
}

fn salt(tcx: &Tcx) -> [u8; 32] {
    outline(tcx).salt
}

// ---------------- 型検査と MIR の構築 ----------------
//
// 関数本体の型検査の結果（TypeckResults とクロージャのシグネチャ）と、そこから作った MIR（本体・クロージャ・
// comptime ブロック）を、次の鍵で保存しておき、同じ鍵の本体は次のビルドで型検査も MIR の構築も省く：
//
// - 本体の外の指紋（上の salt）
// - 定義の安定な番号と、関数の項目の文字列と、本体が名前で参照する定義（自由関数ならシグネチャの指紋も）
//
// 本体の型検査は、本体の HIR（本体の文字列と本体の外から決まる）と本体の外のもの（シグネチャ・型の定義・
// impl など）だけで決まり、ほかの関数の本体や型検査の結果を見ない（§15.4.1）。MIR の構築も同じ。
// 本体の中の位置は本体の先頭からの相対値で保存するので（tsr_diag::span_reloc）、前の関数を編集して行が
// ずれても使い回せる。本体の外を指す位置を含むもの（生成したコードなど）は、すべての入力が前回と同じとき
// だけ使い回す。誤り・警告を出した本体、汚染された本体は保存しない。

use crate::typeck::TypeckResults;
use bincode::Options as _;

const FRONT_MAGIC: &[u8] = b"TSRFRN3\n";

/// 借用検査の鍵の材料：(None なら本体、Some(番号) ならクロージャ・comptime ブロック, MIR の指紋, 参照する関数)
type BckInfo = (Option<u32>, [u8; 16], Vec<DefId>);

#[derive(serde::Serialize, serde::Deserialize)]
struct FrontEntry {
    typeck: TypeckResults,
    closure_sigs: Vec<(u32, crate::ty::ClosureSig)>,
    /// 借用検査の前の MIR。ライフタイム関係を本体から推論する関数（§7.5）だけ持つ（呼び出す側の借用検査が
    /// 本体を検査して関係を求めるため）。ほかの関数は、借用検査をやり直すときだけ型検査の結果から作り直す
    pre: Option<(Body, Vec<(u32, Body)>)>,
    /// 借用検査の後の、drop を展開した MIR（MIR と本体の外のものだけで決まる）
    elab: Body,
    elab_subs: Vec<(u32, Body)>,
    bck: Vec<BckInfo>,
}

/// 前回のビルドから読み込んだ MIR（型検査を省いた本体の分）
pub struct LoadedMir {
    pub pre: Option<(Body, Vec<(u32, Body)>)>,
    pub elab: Body,
    pub elab_subs: Vec<(u32, Body)>,
    pub bck: Vec<BckInfo>,
}

pub struct FrontCache {
    path: PathBuf,
    salt: [u8; 32],
    data: Vec<u8>,
    /// 鍵 → data の中の範囲
    old: std::collections::HashMap<[u8; 32], (usize, usize)>,
    /// 今回のビルドで使った鍵 → 保存する内容（前回のものはそのまま写す）
    new: std::collections::BTreeMap<[u8; 32], Vec<u8>>,
    /// 型検査を省いた本体の MIR（MIR の構築で使う）
    pub loaded: std::collections::HashMap<DefId, LoadedMir>,
    /// 借用検査の前の MIR を tcx に置いた本体の、drop を展開した MIR：(本体, クロージャ・comptime ブロックの番号) → MIR
    pub elab: std::collections::HashMap<(DefId, Option<u32>), Body>,
    /// drop を展開した MIR を最初から tcx に置いた本体（借用検査をやり直すときは作り直す）
    pub elaborated: HashSet<(DefId, Option<u32>)>,
    /// 読み込んだ本体の借用検査の鍵の材料
    pub bck: std::collections::HashMap<(DefId, Option<u32>), ([u8; 16], Vec<DefId>)>,
    /// 今回型検査して誤りのなかった本体（MIR を作ったら保存する）：本体 → 鍵
    pending: std::collections::HashMap<DefId, [u8; 32]>,
    /// MIR を作った本体（drop を展開したら保存する）
    staged: Vec<(DefId, [u8; 32], std::rc::Rc<TypeckResults>, Body, Vec<(u32, Body)>)>,
    /// すべての入力ファイルの全文の指紋（本体の外を指す位置を含む項目を使い回すかどうか）
    all_text: Option<[u8; 32]>,
    /// 安定な番号 → 今回の DefId
    by_stable: std::collections::HashMap<[u8; 16], DefId>,
    pub hits: usize,
    pub misses: usize,
}

/// 可変長の整数で書く（大きさが半分ほどになる）
fn bincode_opts() -> impl bincode::Options {
    use bincode::Options;
    bincode::DefaultOptions::new().with_varint_encoding()
}

fn all_text_hash(tcx: &Tcx) -> [u8; 32] {
    let mut h = Sha256::new();
    for sf in &tcx.sm.files {
        h.update((sf.text.len() as u64).to_le_bytes());
        h.update(sf.text.as_bytes());
    }
    h.finalize().into()
}

/// 型検査を使い回せる関数の範囲（本体が `{ … }` で書かれ、中に項目を持たない関数の、シグネチャと本体）
fn body_range(tcx: &Tcx, d: DefId) -> Option<tsr_diag::Span> {
    let DefAst::Fn(f) = &tcx.def(d).ast else { return None };
    let sp = f.body.as_ref()?.span;
    if tcx.block_mods.keys().any(|s| s.file == sp.file && s.lo >= sp.lo && s.hi <= sp.hi) {
        return None;
    }
    let sf = tcx.sm.files.get(sp.file as usize)?;
    let t = sf.text.as_bytes();
    let (lo, hi) = (sp.lo as usize, sp.hi as usize);
    if !(lo < hi && hi <= t.len() && t[lo] == b'{' && t[hi - 1] == b'}') || f.span.file != sp.file {
        return None;
    }
    // 引数の位置などはシグネチャを指すので、関数の項目全体を基準にする
    Some(tsr_diag::Span { file: sp.file, lo: sp.lo.min(f.span.lo), hi: sp.hi.max(f.span.hi) })
}

impl FrontCache {
    pub fn open(tcx: &Tcx) -> Option<FrontCache> {
        let dir = tcx.opts.incr_dir.as_ref()?;
        let path = dir.join(if tcx.opts.test_mode { "front-test.bin" } else { "front-bin.bin" });
        let salt = salt(tcx);
        let mut old = std::collections::HashMap::new();
        let mut data = vec![];
        if let Ok(d) = std::fs::read(&path) {
            let h = FRONT_MAGIC.len() + 32;
            if d.len() >= h && &d[..FRONT_MAGIC.len()] == FRONT_MAGIC && d[FRONT_MAGIC.len()..h] == salt {
                let mut at = h;
                while at + 36 <= d.len() {
                    let key: [u8; 32] = d[at..at + 32].try_into().unwrap();
                    let len = u32::from_le_bytes(d[at + 32..at + 36].try_into().unwrap()) as usize;
                    at += 36;
                    if at + len > d.len() {
                        break;
                    }
                    old.insert(key, (at, len));
                    at += len;
                }
                data = d;
            }
        }
        Some(FrontCache {
            path,
            salt,
            data,
            old,
            new: Default::default(),
            loaded: Default::default(),
            pending: Default::default(),
            elab: Default::default(),
            elaborated: Default::default(),
            bck: Default::default(),
            staged: vec![],
            all_text: None,
            by_stable: Default::default(),
            hits: 0,
            misses: 0,
        })
    }

    /// 鍵：本体の外の指紋、関数の安定な番号、関数の項目の文字列、本体が名前で参照する定義（安定な番号と、
    /// 自由関数ならそのシグネチャの指紋）。名前解決は毎回行うので、参照先が変われば鍵も変わる
    fn key(&self, tcx: &Tcx, d: DefId, sp: tsr_diag::Span) -> [u8; 32] {
        let ids = tcx.stable_ids();
        let ol = outline(tcx);
        let mut h = Sha256::new();
        h.update(FRONT_MAGIC);
        h.update(self.salt);
        h.update(ids[d.0 as usize]);
        h.update(sp.file.to_le_bytes());
        h.update(&tcx.sm.files[sp.file as usize].text.as_bytes()[sp.lo as usize..sp.hi as usize]);
        if let Some(s) = ol.free_sigs.get(&d) {
            h.update(b"self");
            h.update(s);
        }
        if let Some(body) = tcx.hir.get(&d) {
            use crate::hir::{ExprKind, PatKind};
            let mut dep = |r: &crate::ctx::Res| {
                if let crate::ctx::Res::Def(x) = r {
                    h.update(ids[x.0 as usize]);
                    if let Some(s) = ol.free_sigs.get(x) {
                        h.update(s);
                    }
                }
            };
            for e in &body.exprs {
                match &e.kind {
                    ExprKind::Path { res, .. } | ExprKind::StructLit { res, .. } => dep(res),
                    _ => {}
                }
            }
            for p in &body.pats {
                match &p.kind {
                    PatKind::Struct { res, .. } | PatKind::TupleStruct { res, .. } | PatKind::Path(res) => dep(res),
                    _ => {}
                }
            }
        }
        h.finalize().into()
    }

    fn all_text(&mut self, tcx: &Tcx) -> [u8; 32] {
        *self.all_text.get_or_insert_with(|| all_text_hash(tcx))
    }

    /// 前回の型検査の結果があれば読み込む（MIR は self.loaded に置く）。クロージャのシグネチャは tcx に登録する
    pub fn load(&mut self, tcx: &Tcx, d: DefId) -> Option<TypeckResults> {
        let sp = body_range(tcx, d)?;
        let key = self.key(tcx, d, sp);
        let Some(&(at, len)) = self.old.get(&key) else {
            self.misses += 1;
            self.pending.insert(d, key);
            return None;
        };
        let raw = &self.data[at..at + len];
        let (pinned, body) = match raw.first() {
            Some(0) => (None, &raw[1..]),
            Some(1) if raw.len() >= 33 => (Some(<[u8; 32]>::try_from(&raw[1..33]).unwrap()), &raw[33..]),
            _ => (None, &[][..]),
        };
        if let Some(p) = pinned {
            let now = *self.all_text.get_or_insert_with(|| all_text_hash(tcx));
            if p != now {
                self.misses += 1;
                self.pending.insert(d, key);
                return None;
            }
        }
        // 定義の表（書いたときの番号 → 安定な番号）を今回の DefId に付け直す
        if self.by_stable.is_empty() {
            self.by_stable = tcx.stable_ids().iter().enumerate().map(|(i, h)| (*h, DefId(i as u32))).collect();
        }
        let Some((table, body)) = Self::read_def_table(&self.by_stable, body) else {
            self.misses += 1;
            self.pending.insert(d, key);
            return None;
        };
        let (e, _) = tsr_diag::span_reloc::with_base(sp.file, sp.lo, sp.hi, || {
            crate::ty::def_table::read_scope(table, || crate::ty::ty_table::scope(|| bincode_opts().deserialize::<FrontEntry>(body)))
        });
        let Ok(e) = e else {
            self.misses += 1;
            self.pending.insert(d, key);
            return None;
        };
        self.hits += 1;
        // 次回も使えるように、そのまま写す
        let raw = raw.to_vec();
        self.new.insert(key, raw);
        {
            let mut cs = tcx.closure_sigs.borrow_mut();
            for (c, s) in e.closure_sigs {
                cs.insert((d, c), s);
            }
        }
        self.loaded.insert(d, LoadedMir { pre: e.pre, elab: e.elab, elab_subs: e.elab_subs, bck: e.bck });
        Some(e.typeck)
    }

    fn read_def_table<'a>(by_stable: &std::collections::HashMap<[u8; 16], DefId>, raw: &'a [u8]) -> Option<(Vec<DefId>, &'a [u8])> {
        let n = u32::from_le_bytes(raw.get(..4)?.try_into().ok()?) as usize;
        let rest = raw.get(4..)?;
        let tb = rest.get(..n.checked_mul(16)?)?;
        let mut t = Vec::with_capacity(n);
        for c in tb.chunks_exact(16) {
            t.push(*by_stable.get(<&[u8; 16]>::try_from(c).ok()?)?);
        }
        Some((t, &rest[n * 16..]))
    }

    /// 型検査で誤り・警告を出した本体：保存しない
    pub fn forget(&mut self, d: DefId) {
        self.pending.remove(&d);
    }

    /// MIR を作った本体を覚えておく（drop を展開した後で finish が保存する）
    pub fn stage(&mut self, d: DefId, typeck: std::rc::Rc<TypeckResults>, mir: &Body, subs: &[(u32, Body)]) {
        if let Some(key) = self.pending.remove(&d) {
            self.staged.push((d, key, typeck, mir.clone(), subs.to_vec()));
        }
    }

    /// 借用検査と drop の展開が誤りなく終わったら呼ぶ：覚えておいた本体を、展開した MIR とともに保存する
    pub fn finish(&mut self, tcx: &Tcx) {
        #[derive(serde::Serialize)]
        struct EntryRef<'a> {
            typeck: &'a TypeckResults,
            closure_sigs: &'a [(u32, crate::ty::ClosureSig)],
            pre: Option<(&'a Body, &'a [(u32, Body)])>,
            elab: &'a Body,
            elab_subs: &'a [(u32, Body)],
            bck: &'a [BckInfo],
        }
        for (d, key, typeck, mir, subs) in std::mem::take(&mut self.staged) {
            let Some(sp) = body_range(tcx, d) else { continue };
            let Some(elab) = tcx.mir.get(&d) else { continue };
            let Some(elab_subs) = subs.iter().map(|(k, _)| tcx.mir_sub.get(&(d, *k)).map(|b| (*k, (**b).clone()))).collect::<Option<Vec<_>>>() else { continue };
            let closure_sigs: Vec<(u32, crate::ty::ClosureSig)> = {
                let cs = tcx.closure_sigs.borrow();
                let mut v: Vec<(u32, crate::ty::ClosureSig)> = cs.iter().filter(|((o, _), _)| *o == d).map(|((_, c), s)| (*c, s.clone())).collect();
                v.sort_by_key(|x| x.0);
                v
            };
            let mut bck = vec![];
            let (h, r) = body_fingerprint(&mir);
            bck.push((None, h, r));
            for (k, b) in &subs {
                let (h, r) = body_fingerprint(b);
                bck.push((Some(*k), h, r));
            }
            let infers = tcx.all_generic_params(d).iter().any(|p| p.infer_from_body);
            let e = EntryRef { typeck: &typeck, closure_sigs: &closure_sigs, pre: infers.then_some((&mir, &subs[..])), elab, elab_subs: &elab_subs, bck: &bck };
            let ((bytes, table), abs) = tsr_diag::span_reloc::with_base(sp.file, sp.lo, sp.hi, || {
                // bincode::serialize は大きさを数える段階で型の表を埋めてしまうので、1 回で書く serialize_into を使う
                let mut v = vec![];
                crate::ty::def_table::write_scope(|| crate::ty::ty_table::scope(|| bincode_opts().serialize_into(&mut v, &e)).map(|_| v))
            });
            let Ok(bytes) = bytes else { continue };
            let ids = tcx.stable_ids();
            let mut tb = Vec::with_capacity(4 + table.len() * 16);
            tb.extend_from_slice(&(table.len() as u32).to_le_bytes());
            for x in &table {
                tb.extend_from_slice(&ids[x.0 as usize]);
            }
            let mut raw = Vec::with_capacity(bytes.len() + 33);
            if abs {
                raw.push(1);
                let p = self.all_text(tcx);
                raw.extend_from_slice(&p);
            } else {
                raw.push(0);
            }
            raw.extend_from_slice(&tb);
            raw.extend_from_slice(&bytes);
            self.new.insert(key, raw);
        }
    }

    pub fn save(&self) {
        if let Some(d) = self.path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let mut data = FRONT_MAGIC.to_vec();
        data.extend_from_slice(&self.salt);
        for (k, v) in &self.new {
            data.extend_from_slice(k);
            data.extend_from_slice(&(v.len() as u32).to_le_bytes());
            data.extend_from_slice(v);
        }
        let tmp = self.path.with_extension(format!("tmp{}", std::process::id()));
        if std::fs::write(&tmp, data).is_ok() && std::fs::rename(&tmp, &self.path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}
