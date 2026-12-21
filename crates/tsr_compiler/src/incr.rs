//! 増分コンパイル（§15.4.1）：高速バックエンド（Cranelift）の関数ごとの機械語のキャッシュ
//!
//! 関数の機械語は、その関数の Cranelift IR（命令・シグネチャ・スタック領域・参照する外部の名前）と
//! ISA の設定だけで決まる。そこで IR の文字列（外部参照は記号名に置き換える）の SHA-256 を鍵にして、
//! 前回のビルドの機械語と再配置情報を `target/<profile>/incremental/` に保存し、同じ鍵の関数は
//! コンパイルせずに使い回す。再配置は記号名で保存し、今回のモジュールの番号に付け直すので、
//! 関数の順番や番号が変わっても正しい。使い回したときも、コンパイルしたときとビット単位で同じ
//! オブジェクトファイルになる（N-S-05 の再現可能ビルドを保つ）。
//!
//! キャッシュの中身は、今回のビルドで使った関数だけに入れ替える（古いものは自然に消える）。

use cranelift_codegen::binemit::Reloc;
use cranelift_codegen::ir;
use cranelift_module::{DataId, FuncId, ModuleDeclarations, ModuleReloc, ModuleRelocTarget};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const MAGIC: &[u8] = b"TSRINCR2\n";

pub fn hash(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

pub fn hash_hex(data: &[u8]) -> String {
    hash(data).iter().map(|b| format!("{:02x}", b)).collect()
}

#[derive(Clone, Debug, PartialEq)]
enum Target {
    Func(String),
    Data(String),
    LibCall(String),
    /// 自分自身の中の位置（ジャンプ表など）
    SelfOffset(u32),
}

#[derive(Clone, Debug)]
struct CReloc {
    offset: u32,
    kind: u8,
    target: Target,
    addend: i64,
}

#[derive(Clone, Debug)]
struct Entry {
    align: u64,
    bytes: Vec<u8>,
    relocs: Vec<CReloc>,
    dbg: CodeDebug,
}

/// デバッグ情報を作るための、機械語についての情報（§15.4.3）
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodeDebug {
    /// 枠の底からフレームポインタまでのバイト数
    pub fp_off: u32,
    /// スタックスロットごとの、枠の底からのバイト数（スロットの番号順）
    pub slots: Vec<u32>,
    /// (開始, 終了, 位置の番号)：機械語の範囲ごとの、関数の中の位置の番号（1 から。0 は位置なし）
    pub srclocs: Vec<(u32, u32, u32)>,
}

/// コンパイル済みの関数（モジュールに渡す形）
pub struct Compiled {
    pub align: u64,
    pub bytes: Vec<u8>,
    pub relocs: Vec<ModuleReloc>,
    pub dbg: CodeDebug,
}

/// キャッシュに書く再配置の種類（番号で書くので、足すときは末尾に足す）
const RELOCS: [Reloc; 17] = [
    Reloc::Abs4,
    Reloc::Abs8,
    Reloc::X86PCRel4,
    Reloc::X86CallPCRel4,
    Reloc::X86CallPLTRel4,
    Reloc::X86GOTPCRel4,
    Reloc::ElfX86_64TlsGd,
    Reloc::X86SecRel,
    // AArch64（§15.3）
    Reloc::Arm64Call,
    Reloc::Aarch64AdrGotPage21,
    Reloc::Aarch64Ld64GotLo12Nc,
    Reloc::Aarch64AdrPrelPgHi21,
    Reloc::Aarch64AddAbsLo12Nc,
    Reloc::Aarch64TlsDescAdrPage21,
    Reloc::Aarch64TlsDescLd64Lo12,
    Reloc::Aarch64TlsDescAddLo12,
    Reloc::Aarch64TlsDescCall,
];

/// 関数ごとの機械語のキャッシュ
pub struct CodeCache {
    path: Option<PathBuf>,
    salt: String,
    old: HashMap<[u8; 32], Entry>,
    new: HashMap<[u8; 32], Entry>,
    pub reused: usize,
    pub compiled: usize,
}

impl CodeCache {
    /// `path` のキャッシュを読む（なければ空）。`salt` が違う（コンパイラ・ISA の設定が違う）なら捨てる
    pub fn open(path: Option<&Path>) -> CodeCache {
        let mut c = CodeCache { path: path.map(|p| p.to_path_buf()), salt: String::new(), old: HashMap::new(), new: HashMap::new(), reused: 0, compiled: 0 };
        if let Some(p) = path {
            if let Ok(data) = std::fs::read(p) {
                if let Some((salt, map)) = decode(&data) {
                    c.salt = salt;
                    c.old = map;
                }
            }
        }
        c
    }

    /// 鍵に混ぜる値（コンパイラの版・ISA・フラグ）を決める。読んだキャッシュと違えば中身を捨てる
    pub fn set_salt(&mut self, salt: String) {
        if self.salt != salt {
            self.old.clear();
        }
        self.salt = salt;
    }

    /// IR の鍵：表示した IR の外部参照（`u0:12` など）を記号名に置き換えてから SHA-256 を取る
    pub fn key(&self, decls: &ModuleDeclarations, func: &ir::Function) -> [u8; 32] {
        let text = format!("{}", func.display());
        let mut out = String::with_capacity(text.len() + self.salt.len() + 1);
        out.push_str(&self.salt);
        out.push('\n');
        let b = text.as_bytes();
        let mut i = 0;
        while i < b.len() {
            // `u<ns>:<index>` を探す（直前が識別子の文字でないこと）
            if b[i] == b'u' && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) {
                let mut j = i + 1;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                if j > i + 1 && j < b.len() && b[j] == b':' {
                    let mut k = j + 1;
                    while k < b.len() && b[k].is_ascii_digit() {
                        k += 1;
                    }
                    if k > j + 1 {
                        let ns: u32 = text[i + 1..j].parse().unwrap_or(u32::MAX);
                        let idx: u32 = text[j + 1..k].parse().unwrap_or(u32::MAX);
                        if let Some(name) = sym_name(decls, ns, idx) {
                            out.push_str(if ns == 0 { "@fn:" } else { "@data:" });
                            out.push_str(&name);
                            i = k;
                            continue;
                        }
                    }
                }
            }
            // UTF-8 の途中で切らないよう、文字単位で写す
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        hash(out.as_bytes())
    }

    /// 鍵に合う機械語があれば、今回の関数の番号に付け直して返す
    pub fn lookup(&mut self, key: &[u8; 32], func: &ir::Function, fid: FuncId, decls: &ModuleDeclarations) -> Option<Compiled> {
        let e = self.old.get(key).or_else(|| self.new.get(key))?.clone();
        let mut names: HashMap<(u32, String), (u32, u32)> = HashMap::new();
        for (_, n) in func.params.user_named_funcs().iter() {
            if let Some(s) = sym_name(decls, n.namespace, n.index) {
                names.insert((n.namespace, s), (n.namespace, n.index));
            }
        }
        let mut relocs = Vec::with_capacity(e.relocs.len());
        for r in &e.relocs {
            let name = match &r.target {
                Target::Func(s) => {
                    let (ns, idx) = *names.get(&(0, s.clone()))?;
                    ModuleRelocTarget::user(ns, idx)
                }
                Target::Data(s) => {
                    let (ns, idx) = *names.get(&(1, s.clone()))?;
                    ModuleRelocTarget::user(ns, idx)
                }
                Target::LibCall(s) => ModuleRelocTarget::LibCall(s.parse().ok()?),
                Target::SelfOffset(o) => ModuleRelocTarget::FunctionOffset(fid, *o),
            };
            relocs.push(ModuleReloc { offset: r.offset, kind: *RELOCS.get(r.kind as usize)?, name, addend: r.addend });
        }
        self.new.insert(*key, e.clone());
        self.reused += 1;
        Some(Compiled { align: e.align, bytes: e.bytes, relocs, dbg: e.dbg })
    }

    /// コンパイルした関数を記録する（記号名にできない再配置を含むものは記録しない）
    pub fn insert(&mut self, key: [u8; 32], c: &Compiled, fid: FuncId, decls: &ModuleDeclarations) {
        self.compiled += 1;
        let mut relocs = Vec::with_capacity(c.relocs.len());
        for r in &c.relocs {
            let Some(kind) = RELOCS.iter().position(|k| *k == r.kind) else { return };
            let target = match &r.name {
                ModuleRelocTarget::User { namespace, index } => match sym_name(decls, *namespace, *index) {
                    Some(s) if *namespace == 0 => Target::Func(s),
                    Some(s) if *namespace == 1 => Target::Data(s),
                    _ => return,
                },
                ModuleRelocTarget::LibCall(l) => Target::LibCall(l.to_string()),
                ModuleRelocTarget::FunctionOffset(f, o) if *f == fid => Target::SelfOffset(*o),
                _ => return,
            };
            relocs.push(CReloc { offset: r.offset, kind: kind as u8, target, addend: r.addend });
        }
        self.new.insert(key, Entry { align: c.align, bytes: c.bytes.clone(), relocs, dbg: c.dbg.clone() });
    }

    /// 今回のビルドで使った関数だけを保存する（一時ファイルに書いてから置き換える）
    pub fn save(&self) {
        let Some(p) = &self.path else { return };
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let data = encode(&self.salt, &self.new);
        let tmp = p.with_extension(format!("tmp{}", std::process::id()));
        if std::fs::write(&tmp, data).is_ok() && std::fs::rename(&tmp, p).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

fn sym_name(decls: &ModuleDeclarations, ns: u32, idx: u32) -> Option<String> {
    match ns {
        0 => {
            let id = FuncId::from_u32(idx);
            Some(decls.get_function_decl(id).linkage_name(id).into_owned())
        }
        1 => {
            let id = DataId::from_u32(idx);
            Some(decls.get_data_decl(id).linkage_name(id).into_owned())
        }
        _ => None,
    }
}

// ---- 保存形式：MAGIC, salt, 件数, (鍵, 整列, 機械語, 再配置…)… ----

fn put_u32(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_le_bytes());
}
fn put_bytes(o: &mut Vec<u8>, b: &[u8]) {
    put_u32(o, b.len() as u32);
    o.extend_from_slice(b);
}

fn encode(salt: &str, map: &HashMap<[u8; 32], Entry>) -> Vec<u8> {
    let mut o = MAGIC.to_vec();
    put_bytes(&mut o, salt.as_bytes());
    // 鍵の順に並べて、同じ内容なら同じファイルにする
    let mut keys: Vec<&[u8; 32]> = map.keys().collect();
    keys.sort();
    put_u32(&mut o, keys.len() as u32);
    for k in keys {
        let e = &map[k];
        o.extend_from_slice(k);
        o.extend_from_slice(&e.align.to_le_bytes());
        put_bytes(&mut o, &e.bytes);
        put_u32(&mut o, e.relocs.len() as u32);
        for r in &e.relocs {
            put_u32(&mut o, r.offset);
            o.push(r.kind);
            o.extend_from_slice(&r.addend.to_le_bytes());
            match &r.target {
                Target::Func(s) => {
                    o.push(0);
                    put_bytes(&mut o, s.as_bytes());
                }
                Target::Data(s) => {
                    o.push(1);
                    put_bytes(&mut o, s.as_bytes());
                }
                Target::LibCall(s) => {
                    o.push(2);
                    put_bytes(&mut o, s.as_bytes());
                }
                Target::SelfOffset(v) => {
                    o.push(3);
                    put_u32(&mut o, *v);
                }
            }
        }
        put_u32(&mut o, e.dbg.fp_off);
        put_u32(&mut o, e.dbg.slots.len() as u32);
        for v in &e.dbg.slots {
            put_u32(&mut o, *v);
        }
        put_u32(&mut o, e.dbg.srclocs.len() as u32);
        for (a, b, l) in &e.dbg.srclocs {
            put_u32(&mut o, *a);
            put_u32(&mut o, *b);
            put_u32(&mut o, *l);
        }
    }
    o
}

struct Rd<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.i..self.i.checked_add(n)?)?;
        self.i += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn bytes(&mut self) -> Option<&'a [u8]> {
        let n = self.u32()? as usize;
        self.take(n)
    }
    fn string(&mut self) -> Option<String> {
        String::from_utf8(self.bytes()?.to_vec()).ok()
    }
}

/// 壊れたファイルは None（キャッシュを使わずに全部コンパイルする）
fn decode(data: &[u8]) -> Option<(String, HashMap<[u8; 32], Entry>)> {
    let mut r = Rd { b: data, i: 0 };
    if r.take(MAGIC.len())? != MAGIC {
        return None;
    }
    let salt = r.string()?;
    let n = r.u32()?;
    let mut map = HashMap::new();
    for _ in 0..n {
        let key: [u8; 32] = r.take(32)?.try_into().ok()?;
        let align = r.u64()?;
        let bytes = r.bytes()?.to_vec();
        let nr = r.u32()?;
        let mut relocs = Vec::new();
        for _ in 0..nr {
            let offset = r.u32()?;
            let kind = r.u8()?;
            let addend = r.u64()? as i64;
            let target = match r.u8()? {
                0 => Target::Func(r.string()?),
                1 => Target::Data(r.string()?),
                2 => Target::LibCall(r.string()?),
                3 => Target::SelfOffset(r.u32()?),
                _ => return None,
            };
            relocs.push(CReloc { offset, kind, target, addend });
        }
        let fp_off = r.u32()?;
        let ns = r.u32()?;
        let mut slots = Vec::new();
        for _ in 0..ns {
            slots.push(r.u32()?);
        }
        let nl = r.u32()?;
        let mut srclocs = Vec::new();
        for _ in 0..nl {
            srclocs.push((r.u32()?, r.u32()?, r.u32()?));
        }
        map.insert(key, Entry { align, bytes, relocs, dbg: CodeDebug { fp_off, slots, srclocs } });
    }
    if r.i != data.len() {
        return None;
    }
    Some((salt, map))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut m = HashMap::new();
        m.insert([7u8; 32], Entry { align: 16, bytes: vec![1, 2, 3], relocs: vec![CReloc { offset: 4, kind: 3, target: Target::Func("f".into()), addend: -4 }, CReloc { offset: 9, kind: 1, target: Target::SelfOffset(40), addend: 0 }], dbg: CodeDebug { fp_off: 16, slots: vec![0, 8], srclocs: vec![(0, 4, 1)] } });
        let enc = encode("salt", &m);
        let (s, d) = decode(&enc).unwrap();
        assert_eq!(s, "salt");
        let e = &d[&[7u8; 32]];
        assert_eq!(e.bytes, vec![1, 2, 3]);
        assert_eq!(e.relocs[0].target, Target::Func("f".into()));
        assert_eq!(e.relocs[1].target, Target::SelfOffset(40));
        assert_eq!(e.dbg.srclocs, vec![(0, 4, 1)]);
        assert!(decode(&enc[..enc.len() - 1]).is_none());
    }
}
