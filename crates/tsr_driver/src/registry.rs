//! パッケージレジストリ（詳細設計書 14.2〜14.3、N-S-04）
//!
//! v0.1 はファイルシステム上のレジストリ（TSR_REGISTRY、既定 ~/.tsurugi/registry）を扱う。
//! - 公開時に Ed25519 で「アーカイブの SHA-256 ＋ パッケージ名 ＋ バージョン」に署名する
//! - 公開済みバージョンの上書きは不可、取り下げ（yank）のみ可能
//! - ロックファイルに SHA-256 と署名者を記録し、取得時に照合する

use crate::manifest::{parse_toml, TomlValue};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub fn home() -> PathBuf {
    std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."))
}

pub fn registry_dir() -> PathBuf {
    std::env::var("TSR_REGISTRY").map(PathBuf::from).unwrap_or_else(|_| home().join(".tsurugi/registry"))
}

fn key_path() -> PathBuf {
    std::env::var("TSR_SIGNING_KEY").map(PathBuf::from).unwrap_or_else(|_| home().join(".tsurugi/credentials/signing.key"))
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// パッケージの内容（Tsurugi.toml と src/ 以下）を正規化してハッシュする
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

pub fn digest(files: &[(String, Vec<u8>)]) -> String {
    let mut h = Sha256::new();
    for (name, data) in files {
        h.update((name.len() as u64).to_le_bytes());
        h.update(name.as_bytes());
        h.update((data.len() as u64).to_le_bytes());
        h.update(data);
    }
    hex(&h.finalize())
}

fn signed_message(sha: &str, name: &str, version: &str) -> Vec<u8> {
    format!("{}\n{}\n{}", sha, name, version).into_bytes()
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

#[derive(Clone, Debug)]
pub struct IndexEntry {
    pub version: String,
    pub sha256: String,
    pub signer: String,
    pub signature: String,
    pub yanked: bool,
}

pub fn read_index(name: &str) -> Vec<IndexEntry> {
    let p = registry_dir().join("index").join(format!("{}.toml", name));
    let Ok(src) = std::fs::read_to_string(p) else { return vec![] };
    let Ok(t) = parse_toml(&src) else { return vec![] };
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

fn write_index(name: &str, entries: &[IndexEntry]) -> Result<(), String> {
    let dir = registry_dir().join("index");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut s = String::new();
    for e in entries {
        s.push_str(&format!(
            "[[version]]\nnum = \"{}\"\nsha256 = \"{}\"\nsigner = \"{}\"\nsignature = \"{}\"\nyanked = {}\n\n",
            e.version, e.sha256, e.signer, e.signature, e.yanked
        ));
    }
    std::fs::write(dir.join(format!("{}.toml", name)), s).map_err(|e| e.to_string())
}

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

pub fn publish(dir: &Path, name: &str, version: &str) -> Result<String, String> {
    let key = load_key()?;
    let mut entries = read_index(name);
    if entries.iter().any(|e| e.version == version) {
        return Err(format!("{} {} is already published; published versions are immutable (use a new version or `tsr yank`)", name, version));
    }
    // 所有者の鍵：初回の公開で登録し、変更時は拒否する
    let signer = hex(key.verifying_key().as_bytes());
    if let Some(prev) = entries.last() {
        if prev.signer != signer {
            return Err(format!("signing key differs from the key that published earlier versions of `{}` ({}…)", name, &prev.signer[..16]));
        }
    }
    let files = package_files(dir);
    let sha = digest(&files);
    let sig: Signature = key.sign(&signed_message(&sha, name, version));
    let dest = registry_dir().join("pkgs").join(name).join(version);
    for (rel, data) in &files {
        let p = dest.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&p, data).map_err(|e| e.to_string())?;
    }
    entries.push(IndexEntry { version: version.into(), sha256: sha.clone(), signer, signature: hex(&sig.to_bytes()), yanked: false });
    write_index(name, &entries)?;
    Ok(sha)
}

pub fn yank(name: &str, version: &str) -> Result<(), String> {
    let mut entries = read_index(name);
    let Some(e) = entries.iter_mut().find(|e| e.version == version) else {
        return Err(format!("{} {} is not published", name, version));
    };
    e.yanked = true;
    write_index(name, &entries)
}

pub struct Resolved {
    pub dir: PathBuf,
    pub version: String,
    pub sha256: String,
    pub signer: String,
}

/// 依存を解決し、内容のハッシュと署名を検証する
pub fn resolve(name: &str, req: &str, locked: Option<(&str, &str, Option<&str>)>, accept_signer: bool) -> Result<Resolved, String> {
    let entries = read_index(name);
    if entries.is_empty() {
        return Err(format!("package `{}` not found in registry {}", name, registry_dir().display()));
    }
    let pick = match locked {
        Some((v, _, _)) if matches_req(req, v) => entries.iter().find(|e| e.version == v),
        _ => entries
            .iter()
            .filter(|e| !e.yanked && matches_req(req, &e.version))
            .max_by_key(|e| parse_semver(&e.version)),
    };
    let Some(e) = pick else {
        return Err(format!("no version of `{}` matches `{}`", name, req));
    };
    let dir = registry_dir().join("pkgs").join(name).join(&e.version);
    let files = package_files(&dir);
    let sha = digest(&files);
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
                    &ls[..16.min(ls.len())],
                    &e.signer[..16.min(e.signer.len())]
                ));
            }
        }
    }
    let pk_bytes: [u8; 32] = unhex(&e.signer).and_then(|b| b.try_into().ok()).ok_or("invalid signer key in registry")?;
    let pk = VerifyingKey::from_bytes(&pk_bytes).map_err(|_| "invalid signer key in registry")?;
    let sig_bytes: [u8; 64] = unhex(&e.signature).and_then(|b| b.try_into().ok()).ok_or("invalid signature in registry")?;
    let sig = Signature::from_bytes(&sig_bytes);
    pk.verify(&signed_message(&sha, name, &e.version), &sig)
        .map_err(|_| format!("signature verification failed for {} {}", name, e.version))?;
    Ok(Resolved { dir, version: e.version.clone(), sha256: sha, signer: e.signer.clone() })
}
