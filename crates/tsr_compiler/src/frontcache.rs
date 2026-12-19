//! 増分コンパイル（§15.4.1）：フロントエンドの結果のキャッシュ。
//!
//! 借用検査（領域の検査）は、関数本体の MIR と、本体の外のもの（シグネチャ・型の定義・impl・属性など）
//! と、呼び出す非公開関数の推論されたライフタイム関係（§7.5。呼ばれる側の本体から決まる）だけで決まる、
//! 誤りを報告するだけの検査である。そこで次の鍵で「誤りも警告もなかった」ことを覚えておき、同じ鍵の本体は
//! 次のビルドで検査を省く：
//!
//! - 本体の外の指紋：コンパイラ自身・オプション・すべての入力ファイルの、関数本体（`{ … }`）を除いた文字列。
//!   定義の番号（DefId）は本体の外の項目だけから決まるので、指紋が同じなら番号も同じになる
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

const MAGIC: &[u8] = b"TSRBCK1\n";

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
        let mut h = Sha256::new();
        h.update(self.salt);
        let mut hs = StableHasher::new();
        hash_body(body, &mut hs);
        h.update(hs.finish128());
        // 呼び出す非公開関数のうち、ライフタイム関係を本体から推論するもの（§7.5）の関係
        let mut seen = HashSet::new();
        for_each_fn_ref(body, &mut |d| {
            if seen.insert(d) && tcx.all_generic_params(d).iter().any(|p| p.infer_from_body) {
                h.update(format!("infer {} {:?};", d.0, tcx.inferred_outlives_of(d)).as_bytes());
            }
        });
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

/// 本体の外の指紋：コンパイラ・オプション・入力ファイル（関数本体を除く）
fn salt(tcx: &Tcx) -> [u8; 32] {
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
            "opts {} {} {} {} {} {} {} {} {} {};",
            o.overflow_checks, o.release, o.comptime_max_steps, o.comptime_max_memory, o.comptime_max_depth, o.test_mode, o.freestanding, o.core_only, o.target_triple, tcx.sm.files.len()
        )
        .as_bytes(),
    );
    // 定義の表（DefId の振り方）：ブロックの中の項目（§3.1）を足すと番号がずれる
    let mut dh = std::collections::hash_map::DefaultHasher::new();
    for def in &tcx.defs {
        std::hash::Hash::hash(&(def.kind as u8, &def.name, def.module.0, def.parent.map(|p| p.0)), &mut dh);
    }
    h.update(format!("defs {} {};", tcx.defs.len(), std::hash::Hasher::finish(&dh)).as_bytes());
    // ファイルごとの関数本体の範囲（`{` で始まり `}` で終わるものだけ。生成した項目の位置は除かない）。
    // 中に項目を書いた本体は除かない（項目のシグネチャが本体の外の情報になるため）
    let block_spans: Vec<tsr_diag::Span> = tcx.block_mods.keys().copied().collect();
    let mut ranges: Vec<Vec<(usize, usize)>> = vec![vec![]; tcx.sm.files.len()];
    for def in &tcx.defs {
        if let DefAst::Fn(f) = &def.ast {
            if let Some(b) = &f.body {
                let sp = b.span;
                if block_spans.iter().any(|s| s.file == sp.file && s.lo >= sp.lo && s.hi <= sp.hi) {
                    continue;
                }
                let Some(sf) = tcx.sm.files.get(sp.file as usize) else { continue };
                let (lo, hi) = (sp.lo as usize, sp.hi as usize);
                let t = sf.text.as_bytes();
                if lo < hi && hi <= t.len() && t[lo] == b'{' && t[hi - 1] == b'}' {
                    ranges[sp.file as usize].push((lo, hi));
                }
            }
        }
    }
    for (i, sf) in tcx.sm.files.iter().enumerate() {
        h.update(format!("file {} {};", sf.path, sf.is_library).as_bytes());
        let rs = &mut ranges[i];
        rs.sort();
        let t = sf.text.as_bytes();
        let mut at = 0usize;
        for &(lo, hi) in rs.iter() {
            if lo < at {
                continue;
            }
            h.update(&t[at..lo]);
            h.update(b"{}");
            at = hi;
        }
        h.update(&t[at..]);
        h.update(b"\x00");
    }
    h.finalize().into()
}
