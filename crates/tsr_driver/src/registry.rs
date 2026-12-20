//! パッケージレジストリ（詳細設計書 14.2〜14.3、N-S-04、仕様 §12.5）
//!
//! レジストリはディレクトリ（ローカル）か HTTP(S) の URL（ネットワーク越し）のどちらか。
//! - 公開時に Ed25519 で「内容の SHA-256 ＋ パッケージ名 ＋ バージョン」に署名する
//! - 公開済みバージョンの上書きは不可、取り下げ（yank）のみ可能。取り下げも所有者の鍵で署名する
//! - 最初の公開の鍵が所有者の鍵。異なる鍵での公開・取り下げは拒否する
//! - ロックファイルに SHA-256 と署名者を記録し、取得時に照合する
//! - ネットワーク越しのレジストリから取得した内容は、検証してからキャッシュ（~/.tsurugi/cache）に展開する。
//!   ロックファイルと一致するキャッシュがあればネットワークに接続しない
//!
//! サーバ（`tsr registry serve`）はディレクトリのレジストリをそのまま HTTP で公開する：
//!   GET  /index/<名前>.toml              索引
//!   GET  /pkgs/<名前>/<版>.tsrpkg         内容（下記の束）
//!   PUT  /api/v1/publish/<名前>/<版>      公開（本文は束、ヘッダ Tsr-Signer・Tsr-Signature）
//!   POST /api/v1/yank/<名前>/<版>         取り下げ（ヘッダ Tsr-Signer・Tsr-Signature）
//! 束（.tsrpkg）は "TSRPKG1\n" の後に、各ファイルを「パスの長さ・パス・内容の長さ・内容」（長さは u64 LE）で
//! パスの順に連結したもの。"TSRPKG1\n" より後の SHA-256 が内容のハッシュ（§12.4）に一致する。

use crate::manifest::{parse_toml, TomlValue};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub fn home() -> PathBuf {
    std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."))
}

fn key_path() -> PathBuf {
    std::env::var("TSR_SIGNING_KEY").map(PathBuf::from).unwrap_or_else(|_| home().join(".tsurugi/credentials/signing.key"))
}

fn cache_root() -> PathBuf {
    std::env::var("TSR_CACHE").map(PathBuf::from).unwrap_or_else(|_| home().join(".tsurugi/cache"))
}

fn config() -> BTreeMap<String, TomlValue> {
    let p = std::env::var("TSR_CONFIG").map(PathBuf::from).unwrap_or_else(|_| home().join(".tsurugi/config.toml"));
    std::fs::read_to_string(p).ok().and_then(|s| parse_toml(&s).ok()).unwrap_or_default()
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

// ---------------------------------------------------------------- レジストリの選択

/// 使うレジストリ
#[derive(Clone, Debug)]
pub enum Registry {
    /// ディレクトリ（索引は index/<名前>.toml、内容は pkgs/<名前>/<版>/）
    Local(PathBuf),
    /// HTTP(S) のレジストリ（末尾の `/` を除いた URL）
    Remote(String),
}

impl Registry {
    fn from_spec(s: &str) -> Registry {
        let s = s.trim();
        if s.starts_with("http://") || s.starts_with("https://") {
            Registry::Remote(s.trim_end_matches('/').to_string())
        } else if let Some(rest) = s.strip_prefix("~/") {
            Registry::Local(home().join(rest))
        } else {
            Registry::Local(PathBuf::from(s))
        }
    }
    /// ロックファイルの source に書く文字列
    pub fn source(&self) -> String {
        match self {
            Registry::Local(p) => format!("registry+{}", p.display()),
            Registry::Remote(u) => format!("registry+{}", u),
        }
    }
    fn display(&self) -> String {
        match self {
            Registry::Local(p) => p.display().to_string(),
            Registry::Remote(u) => u.clone(),
        }
    }
}

/// レジストリを選ぶ。`name` が None なら既定のレジストリ（環境変数 TSR_REGISTRY、設定の [registry] default、
/// ~/.tsurugi/registry の順）、名前があれば環境変数 TSR_REGISTRY_<名前>、設定の [registries] の順に探す
pub fn select(name: Option<&str>) -> Result<Registry, String> {
    let cfg = config();
    match name {
        None => {
            if let Ok(s) = std::env::var("TSR_REGISTRY") {
                return Ok(Registry::from_spec(&s));
            }
            if let Some(s) = cfg.get("registry").and_then(|t| t.as_table()).and_then(|t| t.get("default")).and_then(|v| v.as_str()) {
                return Ok(Registry::from_spec(s));
            }
            Ok(Registry::Local(home().join(".tsurugi/registry")))
        }
        Some(n) => {
            let var = format!("TSR_REGISTRY_{}", n.to_ascii_uppercase().replace('-', "_"));
            if let Ok(s) = std::env::var(&var) {
                return Ok(Registry::from_spec(&s));
            }
            if let Some(s) = cfg.get("registries").and_then(|t| t.as_table()).and_then(|t| t.get(n)).and_then(|v| v.as_str()) {
                return Ok(Registry::from_spec(s));
            }
            Err(format!("unknown registry `{}`: define it under [registries] in ~/.tsurugi/config.toml or set {}", n, var))
        }
    }
}

// ---------------------------------------------------------------- 内容とハッシュ

/// パッケージの内容（Tsurugi.toml と src/ 以下の .tsr）を正規化して並べる
pub fn package_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![];
    if let Ok(b) = std::fs::read(dir.join("Tsurugi.toml")) {
        out.push(("Tsurugi.toml".to_string(), b));
    }
    let mut v = vec![];
    crate::project::collect_tsr(&dir.join("src"), &dir.join("src"), &mut v);
    for (rel, p) in v {
        if let Ok(b) = std::fs::read(&p) {
            out.push((format!("src/{}", rel), b));
        }
    }
    out.sort();
    out
}

fn encode_files(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![];
    for (name, data) in files {
        out.extend_from_slice(&(name.len() as u64).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&(data.len() as u64).to_le_bytes());
        out.extend_from_slice(data);
    }
    out
}

pub fn digest(files: &[(String, Vec<u8>)]) -> String {
    hex(&Sha256::digest(encode_files(files)))
}

const BUNDLE_MAGIC: &[u8] = b"TSRPKG1\n";
/// 束の大きさの上限
const MAX_BUNDLE: usize = 64 << 20;

pub fn bundle(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = BUNDLE_MAGIC.to_vec();
    out.extend(encode_files(files));
    out
}

/// 束に入れてよいパス：Tsurugi.toml か src/ 以下の .tsr（`..`・絶対パス・空の要素は不可）
fn valid_rel(p: &str) -> bool {
    if p == "Tsurugi.toml" {
        return true;
    }
    let Some(rest) = p.strip_prefix("src/") else { return false };
    rest.ends_with(".tsr")
        && !p.contains('\\')
        && !p.contains('\0')
        && rest.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

pub fn unbundle(b: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let bad = || "malformed package bundle".to_string();
    let mut b = b.strip_prefix(BUNDLE_MAGIC).ok_or_else(bad)?;
    let mut out: Vec<(String, Vec<u8>)> = vec![];
    let take = |b: &mut &[u8]| -> Result<Vec<u8>, String> {
        if b.len() < 8 {
            return Err(bad());
        }
        let n = u64::from_le_bytes(b[..8].try_into().unwrap());
        if n > (b.len() - 8) as u64 {
            return Err(bad());
        }
        let v = b[8..8 + n as usize].to_vec();
        *b = &b[8 + n as usize..];
        Ok(v)
    };
    while !b.is_empty() {
        let name = String::from_utf8(take(&mut b)?).map_err(|_| bad())?;
        let data = take(&mut b)?;
        if !valid_rel(&name) {
            return Err(format!("package bundle contains a disallowed path `{}`", name.escape_debug()));
        }
        if let Some((prev, _)) = out.last() {
            if *prev >= name {
                return Err("package bundle is not in canonical order".into());
            }
        }
        out.push((name, data));
    }
    if !out.iter().any(|(n, _)| n == "Tsurugi.toml") {
        return Err("package bundle has no Tsurugi.toml".into());
    }
    Ok(out)
}

fn write_files(dir: &Path, files: &[(String, Vec<u8>)]) -> Result<(), String> {
    for (rel, data) in files {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&p, data).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ---------------------------------------------------------------- 鍵と署名

fn signed_message(sha: &str, name: &str, version: &str) -> Vec<u8> {
    format!("{}\n{}\n{}", sha, name, version).into_bytes()
}

fn yank_message(name: &str, version: &str) -> Vec<u8> {
    format!("yank\n{}\n{}", name, version).into_bytes()
}

pub fn login() -> Result<String, String> {
    let kp = key_path();
    if kp.exists() {
        let k = load_key()?;
        return Ok(hex(k.verifying_key().as_bytes()));
    }
    let mut rng = rand_core::OsRng;
    let k = SigningKey::generate(&mut rng);
    std::fs::create_dir_all(kp.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&kp, hex(&k.to_bytes())).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&kp, std::fs::Permissions::from_mode(0o600));
    }
    Ok(hex(k.verifying_key().as_bytes()))
}

fn load_key() -> Result<SigningKey, String> {
    let s = std::fs::read_to_string(key_path()).map_err(|_| "no signing key; run `tsr login` first".to_string())?;
    let b = unhex(s.trim()).ok_or("corrupted signing key")?;
    let arr: [u8; 32] = b.try_into().map_err(|_| "corrupted signing key")?;
    Ok(SigningKey::from_bytes(&arr))
}

fn verify(signer: &str, signature: &str, msg: &[u8]) -> Result<(), ()> {
    let pk: [u8; 32] = unhex(signer).and_then(|b| b.try_into().ok()).ok_or(())?;
    let pk = VerifyingKey::from_bytes(&pk).map_err(|_| ())?;
    let sig: [u8; 64] = unhex(signature).and_then(|b| b.try_into().ok()).ok_or(())?;
    pk.verify(msg, &Signature::from_bytes(&sig)).map_err(|_| ())
}

fn short(k: &str) -> &str {
    &k[..16.min(k.len())]
}

// ---------------------------------------------------------------- 索引

#[derive(Clone, Debug)]
pub struct IndexEntry {
    pub version: String,
    pub sha256: String,
    pub signer: String,
    pub signature: String,
    pub yanked: bool,
}

fn parse_index(src: &str) -> Vec<IndexEntry> {
    let Ok(t) = parse_toml(src) else { return vec![] };
    let mut out = vec![];
    if let Some(TomlValue::Array(v)) = t.get("version") {
        for e in v {
            let Some(tb) = e.as_table() else { continue };
            let g = |k: &str| tb.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            out.push(IndexEntry {
                version: g("num"),
                sha256: g("sha256"),
                signer: g("signer"),
                signature: g("signature"),
                yanked: matches!(tb.get("yanked"), Some(TomlValue::Bool(true))),
            });
        }
    }
    out
}

fn render_index(entries: &[IndexEntry]) -> String {
    let mut s = String::new();
    for e in entries {
        s.push_str(&format!(
            "[[version]]\nnum = \"{}\"\nsha256 = \"{}\"\nsigner = \"{}\"\nsignature = \"{}\"\nyanked = {}\n\n",
            e.version, e.sha256, e.signer, e.signature, e.yanked
        ));
    }
    s
}

fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && n.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
}

fn valid_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.len() <= 9 && p.bytes().all(|c| c.is_ascii_digit()))
}

fn check_ident(name: &str, version: &str) -> Result<(), String> {
    if !valid_name(name) {
        return Err(format!("invalid package name `{}`", name.escape_debug()));
    }
    if !valid_version(version) {
        return Err(format!("invalid version `{}` (expected MAJOR.MINOR.PATCH)", version.escape_debug()));
    }
    Ok(())
}

// ---------------------------------------------------------------- ディレクトリのレジストリ

/// ディレクトリに置いたレジストリ。ローカルのレジストリとサーバの両方が使う
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> Store {
        Store { root }
    }
    fn index_path(&self, name: &str) -> PathBuf {
        self.root.join("index").join(format!("{}.toml", name))
    }
    pub fn index_text(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.index_path(name)).ok()
    }
    pub fn read_index(&self, name: &str) -> Vec<IndexEntry> {
        self.index_text(name).map(|s| parse_index(&s)).unwrap_or_default()
    }
    fn write_index(&self, name: &str, entries: &[IndexEntry]) -> Result<(), String> {
        let p = self.index_path(name);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        // 途中で止まっても壊れた索引を残さないよう、一時ファイルに書いてから置き換える
        let tmp = p.with_extension(format!("toml.tmp{}", std::process::id()));
        std::fs::write(&tmp, render_index(entries)).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
    }
    pub fn pkg_dir(&self, name: &str, version: &str) -> PathBuf {
        self.root.join("pkgs").join(name).join(version)
    }

    /// 署名済みの内容を公開する。署名・所有者・上書きの禁止・マニフェストの名前と版を検査する
    pub fn publish(&self, name: &str, version: &str, files: &[(String, Vec<u8>)], signer: &str, signature: &str) -> Result<String, String> {
        check_ident(name, version)?;
        let manifest = files.iter().find(|(n, _)| n == "Tsurugi.toml").ok_or("package has no Tsurugi.toml")?;
        let mt = parse_toml(&String::from_utf8_lossy(&manifest.1)).map_err(|e| format!("Tsurugi.toml: {}", e))?;
        let pkg = mt.get("package").and_then(|p| p.as_table());
        let field = |k: &str| pkg.and_then(|p| p.get(k)).and_then(|v| v.as_str()).unwrap_or("");
        if field("name") != name || field("version") != version {
            return Err(format!("Tsurugi.toml declares {} {}, not {} {}", field("name"), field("version"), name, version));
        }
        let sha = digest(files);
        if verify(signer, signature, &signed_message(&sha, name, version)).is_err() {
            return Err(format!("signature verification failed for {} {}", name, version));
        }
        let mut entries = self.read_index(name);
        if entries.iter().any(|e| e.version == version) {
            return Err(format!("{} {} is already published; published versions are immutable (use a new version or `tsr yank`)", name, version));
        }
        // 所有者の鍵：初回の公開で登録し、変更時は拒否する
        if let Some(first) = entries.first() {
            if first.signer != signer {
                return Err(format!("signing key differs from the key that published earlier versions of `{}` ({}…)", name, short(&first.signer)));
            }
        }
        let dest = self.pkg_dir(name, version);
        let tmp = self.root.join("pkgs").join(name).join(format!(".{}.tmp{}", version, std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        write_files(&tmp, files)?;
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
        entries.push(IndexEntry { version: version.into(), sha256: sha.clone(), signer: signer.into(), signature: signature.into(), yanked: false });
        self.write_index(name, &entries)?;
        Ok(sha)
    }

    /// 所有者の署名つきで取り下げる
    pub fn yank(&self, name: &str, version: &str, signer: &str, signature: &str) -> Result<(), String> {
        check_ident(name, version)?;
        let mut entries = self.read_index(name);
        let owner = entries.first().map(|e| e.signer.clone()).unwrap_or_default();
        let Some(e) = entries.iter_mut().find(|e| e.version == version) else {
            return Err(format!("{} {} is not published", name, version));
        };
        if signer != owner || verify(signer, signature, &yank_message(name, version)).is_err() {
            return Err(format!("only the owner of `{}` ({}…) can yank it", name, short(&owner)));
        }
        e.yanked = true;
        self.write_index(name, &entries)
    }
}

// ---------------------------------------------------------------- HTTP クライアント

fn is_loopback(host: &str) -> bool {
    host == "localhost" || host.starts_with("127.") || host == "[::1]" || host == "::1"
}

fn no_proxy(host: &str) -> bool {
    let v = std::env::var("NO_PROXY").or_else(|_| std::env::var("no_proxy")).unwrap_or_default();
    v.split(',').map(|s| s.trim().trim_start_matches('.')).filter(|s| !s.is_empty()).any(|s| s == "*" || host == s || host.ends_with(&format!(".{}", s)))
}

fn agent(url: &str) -> ureq::Agent {
    let mut b = ureq::AgentBuilder::new().timeout_connect(std::time::Duration::from_secs(15)).timeout_read(std::time::Duration::from_secs(120));
    let after = url.split_once("://").map(|x| x.1).unwrap_or(url);
    let authority = after.split('/').next().unwrap_or("");
    let host = if authority.starts_with('[') {
        authority.split(']').next().map(|h| format!("{}]", h)).unwrap_or_default()
    } else {
        authority.rsplit_once(':').map(|x| x.0).unwrap_or(authority).to_string()
    };
    if !is_loopback(&host) && !no_proxy(&host) {
        let vars: &[&str] = if url.starts_with("https://") { &["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] } else { &["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"] };
        if let Some(p) = vars.iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty())) {
            if let Ok(p) = ureq::Proxy::new(p) {
                b = b.proxy(p);
            }
        }
    }
    b.build()
}

enum Fetch {
    Ok(Vec<u8>),
    NotFound,
}

fn http_error(url: &str, e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, resp) => {
            let body = resp.into_string().unwrap_or_default();
            let body = body.trim();
            if body.is_empty() {
                format!("registry {} answered HTTP {}", url, code)
            } else {
                format!("registry: {}", body)
            }
        }
        ureq::Error::Transport(t) => {
            let m = t.to_string();
            let m = m.strip_prefix(&format!("{}: ", url)).unwrap_or(&m).to_string();
            format!("cannot reach registry {}: {}", url, m)
        }
    }
}

fn read_body(resp: ureq::Response, url: &str) -> Result<Vec<u8>, String> {
    let mut v = vec![];
    resp.into_reader().take(MAX_BUNDLE as u64 + 1).read_to_end(&mut v).map_err(|e| format!("cannot read from {}: {}", url, e))?;
    if v.len() > MAX_BUNDLE {
        return Err(format!("response from {} is too large", url));
    }
    Ok(v)
}

fn http_get(url: &str) -> Result<Fetch, String> {
    match agent(url).get(url).call() {
        Ok(r) => Ok(Fetch::Ok(read_body(r, url)?)),
        Err(ureq::Error::Status(404, _)) => Ok(Fetch::NotFound),
        Err(e) => Err(http_error(url, e)),
    }
}

fn http_send(method: &str, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<String, String> {
    let mut req = agent(url).request(method, url);
    for (k, v) in headers {
        req = req.set(k, v);
    }
    match req.send_bytes(body) {
        Ok(r) => Ok(String::from_utf8_lossy(&read_body(r, url)?).into_owned()),
        Err(e) => Err(http_error(url, e)),
    }
}

// ---------------------------------------------------------------- 公開・取り下げ・索引

fn index_entries(reg: &Registry, name: &str) -> Result<Vec<IndexEntry>, String> {
    match reg {
        Registry::Local(root) => Ok(Store::new(root.clone()).read_index(name)),
        Registry::Remote(base) => match http_get(&format!("{}/index/{}.toml", base, name))? {
            Fetch::Ok(b) => Ok(parse_index(&String::from_utf8_lossy(&b))),
            Fetch::NotFound => Ok(vec![]),
        },
    }
}

/// `tsr add` が使う：取り下げられていない最新のバージョン
pub fn latest(reg: &Registry, name: &str) -> Result<Option<String>, String> {
    Ok(index_entries(reg, name)?.into_iter().filter(|e| !e.yanked).max_by_key(|e| parse_semver(&e.version)).map(|e| e.version))
}

pub fn publish(reg: &Registry, dir: &Path, name: &str, version: &str) -> Result<String, String> {
    check_ident(name, version)?;
    let key = load_key()?;
    let files = package_files(dir);
    let sha = digest(&files);
    let signer = hex(key.verifying_key().as_bytes());
    let sig = hex(&key.sign(&signed_message(&sha, name, version)).to_bytes());
    match reg {
        Registry::Local(root) => Store::new(root.clone()).publish(name, version, &files, &signer, &sig),
        Registry::Remote(base) => {
            let url = format!("{}/api/v1/publish/{}/{}", base, name, version);
            http_send("PUT", &url, &[("Tsr-Signer", &signer), ("Tsr-Signature", &sig), ("Content-Type", "application/x-tsurugi-package")], &bundle(&files))?;
            Ok(sha)
        }
    }
}

pub fn yank(reg: &Registry, name: &str, version: &str) -> Result<(), String> {
    check_ident(name, version)?;
    let key = load_key()?;
    let signer = hex(key.verifying_key().as_bytes());
    let sig = hex(&key.sign(&yank_message(name, version)).to_bytes());
    match reg {
        Registry::Local(root) => Store::new(root.clone()).yank(name, version, &signer, &sig),
        Registry::Remote(base) => {
            let url = format!("{}/api/v1/yank/{}/{}", base, name, version);
            http_send("POST", &url, &[("Tsr-Signer", &signer), ("Tsr-Signature", &sig)], &[]).map(|_| ())
        }
    }
}

// ---------------------------------------------------------------- 解決

fn parse_semver(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.trim().split('.');
    let a = it.next()?.parse().ok()?;
    let b = it.next().unwrap_or("0").parse().ok()?;
    let c = it.next().unwrap_or("0").parse().ok()?;
    Some((a, b, c))
}

/// バージョン要件（キャレット互換：1.2 は >=1.2.0, <2.0.0）を満たすか
pub fn matches_req(req: &str, v: &str) -> bool {
    let req = req.trim();
    if req == "*" {
        return true;
    }
    if let Some(r) = req.strip_prefix('=') {
        return parse_semver(r) == parse_semver(v);
    }
    let r = req.trim_start_matches('^');
    let (Some(rq), Some(vv)) = (parse_semver(r), parse_semver(v)) else { return false };
    if vv < rq {
        return false;
    }
    if rq.0 > 0 {
        vv.0 == rq.0
    } else {
        vv.0 == 0 && vv.1 == rq.1
    }
}

pub struct Resolved {
    pub dir: PathBuf,
    pub version: String,
    pub sha256: String,
    pub signer: String,
}

/// ロックファイルの記録（版・ハッシュ・署名者）
pub type Locked<'a> = Option<(&'a str, &'a str, Option<&'a str>)>;

fn pick<'e>(entries: &'e [IndexEntry], name: &str, req: &str, locked: Locked) -> Result<&'e IndexEntry, String> {
    let e = match locked {
        Some((v, _, _)) if matches_req(req, v) => entries.iter().find(|e| e.version == v),
        _ => entries.iter().filter(|e| !e.yanked && matches_req(req, &e.version)).max_by_key(|e| parse_semver(&e.version)),
    };
    e.ok_or_else(|| format!("no version of `{}` matches `{}`", name, req))
}

/// 取得した内容を索引・ロックファイルと照合し、署名を検証する
fn check(entries: &[IndexEntry], e: &IndexEntry, sha: &str, name: &str, locked: Locked, accept_signer: bool) -> Result<(), String> {
    if sha != e.sha256 {
        return Err(format!("integrity check failed for {} {}: content hash {} does not match the registry record {}", name, e.version, sha, e.sha256));
    }
    if let Some((_, lsha, lsigner)) = locked {
        if !lsha.is_empty() && lsha != sha {
            return Err(format!("integrity check failed for {} {}: content hash does not match Tsurugi.lock", name, e.version));
        }
        if let Some(ls) = lsigner {
            if ls != e.signer && !accept_signer {
                return Err(format!(
                    "the signer of `{}` changed (lock: {}…, registry: {}…); verify the new key and run `tsr update --accept-signer`",
                    name,
                    short(ls),
                    short(&e.signer)
                ));
            }
        }
    }
    // 所有者の鍵（最初の公開の鍵）以外の署名は受け入れない
    if let Some(first) = entries.first() {
        if first.signer != e.signer {
            return Err(format!("{} {} is signed by {}…, not by the owner key {}… of `{}`", name, e.version, short(&e.signer), short(&first.signer), name));
        }
    }
    verify(&e.signer, &e.signature, &signed_message(sha, name, &e.version)).map_err(|_| format!("signature verification failed for {} {}", name, e.version))
}

fn cache_dir(base: &str) -> PathBuf {
    cache_root().join("registry").join(&hex(&Sha256::digest(base.as_bytes()))[..16])
}

/// 依存を解決し、内容のハッシュと署名を検証する
pub fn resolve(reg: &Registry, name: &str, req: &str, locked: Locked, accept_signer: bool) -> Result<Resolved, String> {
    if !valid_name(name) {
        return Err(format!("invalid package name `{}`", name.escape_debug()));
    }
    match reg {
        Registry::Local(root) => {
            let store = Store::new(root.clone());
            let entries = store.read_index(name);
            if entries.is_empty() {
                return Err(format!("package `{}` not found in registry {}", name, reg.display()));
            }
            let e = pick(&entries, name, req, locked)?;
            let dir = store.pkg_dir(name, &e.version);
            let sha = digest(&package_files(&dir));
            check(&entries, e, &sha, name, locked, accept_signer)?;
            Ok(Resolved { dir, version: e.version.clone(), sha256: sha, signer: e.signer.clone() })
        }
        Registry::Remote(base) => {
            let cache = cache_dir(base).join(name);
            // ロックファイルと一致する取得済みの内容があれば、ネットワークに接続しない
            if let Some((v, lsha, Some(lsigner))) = locked {
                if matches_req(req, v) && !lsha.is_empty() && valid_version(v) {
                    let dir = cache.join(v);
                    if dir.join("Tsurugi.toml").exists() && digest(&package_files(&dir)) == lsha {
                        return Ok(Resolved { dir, version: v.into(), sha256: lsha.into(), signer: lsigner.into() });
                    }
                }
            }
            let entries = index_entries(reg, name)?;
            if entries.is_empty() {
                return Err(format!("package `{}` not found in registry {}", name, base));
            }
            let e = pick(&entries, name, req, locked)?;
            if !valid_version(&e.version) {
                return Err(format!("registry {} lists an invalid version `{}` of `{}`", base, e.version.escape_debug(), name));
            }
            let url = format!("{}/pkgs/{}/{}.tsrpkg", base, name, e.version);
            let bytes = match http_get(&url)? {
                Fetch::Ok(b) => b,
                Fetch::NotFound => return Err(format!("registry {} has no content for {} {}", base, name, e.version)),
            };
            let files = unbundle(&bytes)?;
            let sha = digest(&files);
            check(&entries, e, &sha, name, locked, accept_signer)?;
            let dir = cache.join(&e.version);
            let tmp = cache.join(format!(".{}.tmp{}", e.version, std::process::id()));
            let _ = std::fs::remove_dir_all(&tmp);
            write_files(&tmp, &files)?;
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::rename(&tmp, &dir).map_err(|e| e.to_string())?;
            Ok(Resolved { dir, version: e.version.clone(), sha256: sha, signer: e.signer.clone() })
        }
    }
}

// ---------------------------------------------------------------- サーバ

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, k: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }
}

fn read_request(s: &mut BufReader<std::net::TcpStream>) -> Result<Request, (u16, String)> {
    let bad = |m: &str| (400u16, m.to_string());
    let mut line = String::new();
    s.by_ref().take(8192).read_line(&mut line).map_err(|_| bad("bad request"))?;
    let mut parts = line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else { return Err(bad("bad request line")) };
    let mut headers = vec![];
    loop {
        let mut h = String::new();
        s.by_ref().take(8192).read_line(&mut h).map_err(|_| bad("bad header"))?;
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if headers.len() > 100 {
            return Err(bad("too many headers"));
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let mut req = Request { method: method.to_string(), path: target.split('?').next().unwrap_or("").to_string(), headers, body: vec![] };
    if let Some(n) = req.header("Content-Length") {
        let n: usize = n.parse().map_err(|_| bad("bad Content-Length"))?;
        if n > MAX_BUNDLE {
            return Err((413, "package is too large".into()));
        }
        req.body = vec![0; n];
        s.read_exact(&mut req.body).map_err(|_| bad("truncated body"))?;
    } else if req.header("Transfer-Encoding").is_some() {
        return Err((411, "Content-Length is required".into()));
    }
    Ok(req)
}

fn respond(s: &mut std::net::TcpStream, code: u16, ctype: &str, body: &[u8]) {
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        _ => "Error",
    };
    let head = format!("HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", code, reason, ctype, body.len());
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
    let _ = s.flush();
}

/// 名前と版を `<名前>/<版>`（末尾に拡張子を許す）から取り出す
fn split_nv<'p>(rest: &'p str, ext: &str) -> Option<(&'p str, &'p str)> {
    let (n, v) = rest.split_once('/')?;
    let v = if ext.is_empty() { v } else { v.strip_suffix(ext)? };
    (valid_name(n) && valid_version(v)).then_some((n, v))
}

fn handle(store: &Store, lock: &Mutex<()>, req: &Request) -> (u16, &'static str, Vec<u8>) {
    let text = |c: u16, m: String| (c, "text/plain; charset=utf-8", m.into_bytes());
    let p = req.path.as_str();
    match req.method.as_str() {
        "GET" | "HEAD" => {
            if p == "/" {
                return text(200, "tsurugi package registry\n".into());
            }
            if let Some(n) = p.strip_prefix("/index/").and_then(|r| r.strip_suffix(".toml")) {
                if valid_name(n) {
                    if let Some(s) = store.index_text(n) {
                        return (200, "application/toml", s.into_bytes());
                    }
                }
                return text(404, format!("package `{}` is not published", n));
            }
            if let Some((n, v)) = p.strip_prefix("/pkgs/").and_then(|r| split_nv(r, ".tsrpkg")) {
                let dir = store.pkg_dir(n, v);
                if dir.join("Tsurugi.toml").exists() {
                    return (200, "application/x-tsurugi-package", bundle(&package_files(&dir)));
                }
                return text(404, format!("{} {} is not published", n, v));
            }
            text(404, "not found".into())
        }
        "PUT" | "POST" => {
            let signer = req.header("Tsr-Signer").unwrap_or("");
            let sig = req.header("Tsr-Signature").unwrap_or("");
            if let Some(r) = p.strip_prefix("/api/v1/publish/") {
                if req.method != "PUT" {
                    return text(405, "use PUT to publish".into());
                }
                let Some((n, v)) = split_nv(r, "") else { return text(400, "invalid package name or version".into()) };
                let files = match unbundle(&req.body) {
                    Ok(f) => f,
                    Err(e) => return text(400, e),
                };
                let _g = lock.lock().unwrap();
                return match store.publish(n, v, &files, signer, sig) {
                    Ok(sha) => text(200, format!("published {} {} (sha256 {})\n", n, v, sha)),
                    Err(e) if e.contains("immutable") => text(409, e),
                    Err(e) => text(403, e),
                };
            }
            if let Some(r) = p.strip_prefix("/api/v1/yank/") {
                let Some((n, v)) = split_nv(r, "") else { return text(400, "invalid package name or version".into()) };
                let _g = lock.lock().unwrap();
                return match store.yank(n, v, signer, sig) {
                    Ok(()) => text(200, format!("yanked {} {}\n", n, v)),
                    Err(e) if e.contains("not published") => text(404, e),
                    Err(e) => text(403, e),
                };
            }
            text(404, "not found".into())
        }
        _ => text(405, "method not allowed".into()),
    }
}

/// `tsr registry serve`：ディレクトリのレジストリを HTTP で公開する（TLS は前段のリバースプロキシで終端する）
pub fn serve(root: PathBuf, addr: &str) -> Result<(), String> {
    std::fs::create_dir_all(&root).map_err(|e| format!("{}: {}", root.display(), e))?;
    let listener = std::net::TcpListener::bind(addr).map_err(|e| format!("cannot listen on {}: {}", addr, e))?;
    let local = listener.local_addr().map_err(|e| e.to_string())?;
    println!("registry {} listening on http://{}", root.display(), local);
    let _ = std::io::stdout().flush();
    let store = Arc::new(Store::new(root));
    let lock = Arc::new(Mutex::new(()));
    for conn in listener.incoming() {
        let Ok(stream) = conn else { continue };
        let (store, lock) = (store.clone(), lock.clone());
        std::thread::spawn(move || {
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(60)));
            let Ok(mut w) = stream.try_clone() else { return };
            let mut r = BufReader::new(stream);
            match read_request(&mut r) {
                Ok(req) => {
                    let (code, ctype, body) = handle(&store, &lock, &req);
                    let body = if req.method == "HEAD" { vec![] } else { body };
                    eprintln!("{} {} {}", req.method, req.path, code);
                    respond(&mut w, code, ctype, &body);
                }
                Err((code, m)) => respond(&mut w, code, "text/plain; charset=utf-8", m.as_bytes()),
            }
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_roundtrip_and_digest() {
        let files = vec![("Tsurugi.toml".to_string(), b"[package]\n".to_vec()), ("src/main.tsr".to_string(), b"fn main() {}".to_vec())];
        let b = bundle(&files);
        assert_eq!(unbundle(&b).unwrap(), files);
        assert_eq!(hex(&Sha256::digest(&b[BUNDLE_MAGIC.len()..])), digest(&files));
    }

    #[test]
    fn bundle_rejects_bad_paths() {
        for p in ["../x.tsr", "src/../../etc/passwd.tsr", "/abs.tsr", "src//a.tsr", "src/a.txt", "build.rs"] {
            let files = vec![("Tsurugi.toml".to_string(), vec![]), (p.to_string(), vec![])];
            let mut fs = files.clone();
            fs.sort();
            assert!(unbundle(&bundle(&fs)).is_err(), "{}", p);
        }
        assert!(unbundle(b"TSRPKG1\n\xff\xff\xff\xff\xff\xff\xff\xff").is_err());
    }

    #[test]
    fn names_and_versions() {
        assert!(valid_name("tsurugi-json") && !valid_name("../x") && !valid_name("A"));
        assert!(valid_version("1.2.3") && !valid_version("1.2") && !valid_version("1.2.3/../x"));
    }
}
