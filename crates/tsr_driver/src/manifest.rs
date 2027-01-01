//! Tsurugi.toml（詳細設計書 14.1）と Tsurugi.lock（14.2）
//! 依存を増やさないため、必要な範囲の TOML を自前で解析する。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum TomlValue {
    Str(String),
    Int(i64),
    Bool(bool),
    Array(Vec<TomlValue>),
    Table(BTreeMap<String, TomlValue>),
}

impl TomlValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            TomlValue::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_int(&self) -> Option<i64> {
        match self {
            TomlValue::Int(i) => Some(*i),
            _ => None,
        }
    }
    pub fn as_table(&self) -> Option<&BTreeMap<String, TomlValue>> {
        match self {
            TomlValue::Table(t) => Some(t),
            _ => None,
        }
    }
    pub fn as_str_array(&self) -> Vec<String> {
        match self {
            TomlValue::Array(v) => v.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect(),
            _ => vec![],
        }
    }
}

pub fn parse_toml(src: &str) -> Result<BTreeMap<String, TomlValue>, String> {
    let mut root: BTreeMap<String, TomlValue> = BTreeMap::new();
    let mut section: Vec<String> = vec![];
    let mut array_section = false;
    for (ln, raw) in src.lines().enumerate() {
        let line = strip_comment(raw).trim().to_string();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("[[") && line.ends_with("]]") {
            section = line[2..line.len() - 2].split('.').map(|s| s.trim().to_string()).collect();
            array_section = true;
            // 配列の新しい要素
            let arr = get_path(&mut root, &section[..section.len() - 1]);
            let last = section.last().unwrap().clone();
            let e = arr.entry(last).or_insert(TomlValue::Array(vec![]));
            if let TomlValue::Array(v) = e {
                v.push(TomlValue::Table(BTreeMap::new()));
            }
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].split('.').map(|s| s.trim().trim_matches('"').to_string()).collect();
            array_section = false;
            get_path(&mut root, &section);
            continue;
        }
        let Some(eq) = find_eq(&line) else {
            return Err(format!("line {}: expected `key = value`", ln + 1));
        };
        let key = line[..eq].trim().trim_matches('"').to_string();
        let (val, _) = parse_value(line[eq + 1..].trim()).map_err(|e| format!("line {}: {}", ln + 1, e))?;
        let table = if array_section {
            let arr = get_path(&mut root, &section[..section.len() - 1]);
            match arr.get_mut(section.last().unwrap()) {
                Some(TomlValue::Array(v)) => match v.last_mut() {
                    Some(TomlValue::Table(t)) => t,
                    _ => return Err("bad array table".into()),
                },
                _ => return Err("bad array table".into()),
            }
        } else {
            get_path(&mut root, &section)
        };
        table.insert(key, val);
    }
    Ok(root)
}

fn strip_comment(s: &str) -> &str {
    let mut in_str = false;
    for (i, c) in s.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '#' if !in_str => return &s[..i],
            _ => {}
        }
    }
    s
}

fn find_eq(s: &str) -> Option<usize> {
    let mut in_str = false;
    for (i, c) in s.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '=' if !in_str => return Some(i),
            _ => {}
        }
    }
    None
}

fn get_path<'m>(root: &'m mut BTreeMap<String, TomlValue>, path: &[String]) -> &'m mut BTreeMap<String, TomlValue> {
    let mut cur = root;
    for p in path {
        let e = cur.entry(p.clone()).or_insert_with(|| TomlValue::Table(BTreeMap::new()));
        cur = match e {
            TomlValue::Table(t) => t,
            TomlValue::Array(v) => match v.last_mut() {
                Some(TomlValue::Table(t)) => t,
                _ => unreachable!(),
            },
            _ => unreachable!(),
        };
    }
    cur
}

fn parse_value(s: &str) -> Result<(TomlValue, &str), String> {
    let s = s.trim_start();
    if let Some(rest) = s.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => return Ok((TomlValue::Str(out), &rest[i + 1..])),
                '\\' => {
                    if let Some((_, e)) = chars.next() {
                        out.push(match e {
                            'n' => '\n',
                            't' => '\t',
                            other => other,
                        });
                    }
                }
                c => out.push(c),
            }
        }
        return Err("unterminated string".into());
    }
    if let Some(mut rest) = s.strip_prefix('[') {
        let mut v = vec![];
        loop {
            rest = rest.trim_start();
            if let Some(r) = rest.strip_prefix(']') {
                return Ok((TomlValue::Array(v), r));
            }
            let (x, r) = parse_value(rest)?;
            v.push(x);
            rest = r.trim_start();
            if let Some(r) = rest.strip_prefix(',') {
                rest = r;
            }
        }
    }
    if let Some(mut rest) = s.strip_prefix('{') {
        let mut t = BTreeMap::new();
        loop {
            rest = rest.trim_start();
            if let Some(r) = rest.strip_prefix('}') {
                return Ok((TomlValue::Table(t), r));
            }
            let eq = rest.find('=').ok_or("expected `=` in inline table")?;
            let key = rest[..eq].trim().trim_matches('"').to_string();
            let (x, r) = parse_value(&rest[eq + 1..])?;
            t.insert(key, x);
            rest = r.trim_start();
            if let Some(r) = rest.strip_prefix(',') {
                rest = r;
            }
        }
    }
    let end = s.find([',', ']', '}']).unwrap_or(s.len());
    let tok = s[..end].trim();
    let rest = &s[end..];
    if tok == "true" {
        return Ok((TomlValue::Bool(true), rest));
    }
    if tok == "false" {
        return Ok((TomlValue::Bool(false), rest));
    }
    match tok.replace('_', "").parse::<i64>() {
        Ok(i) => Ok((TomlValue::Int(i), rest)),
        Err(_) => Err(format!("invalid value `{}`", tok)),
    }
}

// ---------------- manifest ----------------

#[derive(Clone, Debug)]
pub enum DepSource {
    Path(PathBuf),
    Registry { version_req: String, registry: Option<String> },
}

#[derive(Clone, Debug)]
pub struct Dependency {
    pub name: String,
    pub source: DepSource,
}

#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub opt: Option<i64>,
    pub overflow: Option<String>,
    pub debug: Option<bool>,
    /// `debug-assertions`：debug_assert 系を検査するか（§13.3a。None ならデバッグビルドだけ）
    pub debug_assertions: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct Manifest {
    pub dir: PathBuf,
    pub name: String,
    pub version: String,
    pub edition: String,
    pub license: Option<String>,
    pub std_layer: String,
    pub crate_type: Option<String>,
    pub deps: Vec<Dependency>,
    pub profiles: BTreeMap<String, Profile>,
    pub comptime_max_steps: Option<u64>,
    pub comptime_max_memory: Option<u64>,
    pub comptime_max_depth: Option<u32>,
    pub native_link: Vec<String>,
    pub native_search: Vec<String>,
    /// ソースの場所（package.src。既定は src/）。同じソースを別の対象（Kura など）向けにビルドするマニフェストで使う
    pub src_dir: PathBuf,
    /// [target]：ベアメタル向けの出力（LR-01、LR-03）
    pub target: Option<TargetSpec>,
}

/// `[target]` 節。kind = "kernel"（特権モード）| "freestanding"（OS なしのユーザプログラム）| "uefi"（UEFI アプリ）
#[derive(Clone, Debug, Default)]
pub struct TargetSpec {
    pub kind: String,
    pub linker_script: Option<PathBuf>,
    pub asm: Vec<PathBuf>,
    pub entry: Option<String>,
    pub cflags: Vec<String>,
    pub ldflags: Vec<String>,
    /// Intel CET 向けのコード生成：none | branch（関数の入口などに ENDBR64、IBT）| return（シャドースタックに対応）| full（両方）。
    /// 生成物には .note.gnu.property の IBT・SHSTK が付く
    pub cf_protection: String,
}

impl TargetSpec {
    pub fn triple(&self) -> &'static str {
        if self.kind == "uefi" { "x86_64-unknown-windows" } else { "x86_64-unknown-none-elf" }
    }
}

pub fn find_manifest(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start.to_path_buf());
    while let Some(d) = cur {
        let m = d.join("Tsurugi.toml");
        if m.exists() {
            return Some(d);
        }
        cur = d.parent().map(|p| p.to_path_buf());
    }
    None
}

pub fn load_manifest(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join("Tsurugi.toml");
    let src = std::fs::read_to_string(&path).map_err(|e| format!("{}: {}", path.display(), e))?;
    let t = parse_toml(&src).map_err(|e| format!("{}: {}", path.display(), e))?;
    let pkg = t.get("package").and_then(|v| v.as_table()).ok_or_else(|| format!("{}: missing [package]", path.display()))?;
    let get = |k: &str| pkg.get(k).and_then(|v| v.as_str()).map(|s| s.to_string());
    let name = get("name").ok_or("missing package.name")?;
    if name.is_empty() || name.len() > 64 || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
        return Err(format!("invalid package name `{}` (lowercase letters, digits and `-`, at most 64 characters)", name));
    }
    let version = get("version").ok_or("missing package.version")?;
    let edition = get("edition").ok_or("missing package.edition")?;
    let mut deps = vec![];
    if let Some(d) = t.get("dependencies").and_then(|v| v.as_table()) {
        for (k, v) in d {
            let source = match v {
                TomlValue::Str(s) => DepSource::Registry { version_req: s.clone(), registry: None },
                TomlValue::Table(tb) => {
                    if let Some(p) = tb.get("path").and_then(|x| x.as_str()) {
                        DepSource::Path(dir.join(p))
                    } else {
                        DepSource::Registry {
                            version_req: tb.get("version").and_then(|x| x.as_str()).unwrap_or("*").to_string(),
                            registry: tb.get("registry").and_then(|x| x.as_str()).map(|s| s.to_string()),
                        }
                    }
                }
                _ => return Err(format!("invalid dependency `{}`", k)),
            };
            deps.push(Dependency { name: k.clone(), source });
        }
    }
    let mut profiles = BTreeMap::new();
    if let Some(p) = t.get("profile").and_then(|v| v.as_table()) {
        for (k, v) in p {
            if let Some(tb) = v.as_table() {
                profiles.insert(
                    k.clone(),
                    Profile {
                        opt: tb.get("opt").and_then(|x| x.as_int()),
                        overflow: tb.get("overflow").and_then(|x| x.as_str()).map(|s| s.to_string()),
                        debug: tb.get("debug").and_then(|x| if let TomlValue::Bool(b) = x { Some(*b) } else { None }),
                        debug_assertions: tb.get("debug-assertions").and_then(|x| if let TomlValue::Bool(b) = x { Some(*b) } else { None }),
                    },
                );
            }
        }
    }
    let ct = t.get("comptime").and_then(|v| v.as_table());
    let cti = |k: &str| ct.and_then(|c| c.get(k)).and_then(|x| x.as_int());
    let native = t.get("native").and_then(|v| v.as_table());
    let target = match t.get("target").and_then(|v| v.as_table()) {
        Some(tb) => {
            let kind = tb.get("kind").and_then(|x| x.as_str()).unwrap_or("freestanding").to_string();
            if !["kernel", "freestanding", "uefi"].contains(&kind.as_str()) {
                return Err(format!("{}: unknown target.kind `{}` (kernel, freestanding or uefi)", path.display(), kind));
            }
            for k in tb.keys() {
                if !["kind", "linker-script", "asm", "entry", "cflags", "ldflags", "cf-protection"].contains(&k.as_str()) {
                    return Err(format!("{}: unknown key `target.{}`", path.display(), k));
                }
            }
            Some(TargetSpec {
                kind: kind.clone(),
                linker_script: tb.get("linker-script").and_then(|x| x.as_str()).map(|s| dir.join(s)),
                asm: tb.get("asm").map(|x| x.as_str_array()).unwrap_or_default().iter().map(|s| dir.join(s)).collect(),
                entry: tb.get("entry").and_then(|x| x.as_str()).map(|s| s.to_string()),
                cflags: tb.get("cflags").map(|x| x.as_str_array()).unwrap_or_default(),
                ldflags: tb.get("ldflags").map(|x| x.as_str_array()).unwrap_or_default(),
                cf_protection: {
                    let c = tb.get("cf-protection").and_then(|x| x.as_str()).unwrap_or("none").to_string();
                    if !["none", "branch", "return", "full"].contains(&c.as_str()) {
                        return Err(format!("{}: unknown target.cf-protection `{}` (none, branch, return or full)", path.display(), c));
                    }
                    if c != "none" && kind == "uefi" {
                        return Err(format!("{}: target.cf-protection is not supported for kind = \"uefi\"", path.display()));
                    }
                    c
                },
            })
        }
        None => None,
    };
    let std_layer = get("std").unwrap_or_else(|| "full".into());
    if !["core", "alloc", "full"].contains(&std_layer.as_str()) {
        return Err(format!("{}: unknown package.std `{}` (core, alloc or full)", path.display(), std_layer));
    }
    Ok(Manifest {
        dir: dir.to_path_buf(),
        name,
        version,
        edition,
        license: get("license"),
        std_layer,
        crate_type: get("crate-type"),
        deps,
        profiles,
        comptime_max_steps: cti("max_steps").map(|x| x as u64),
        comptime_max_memory: cti("max_memory").map(|x| x as u64),
        comptime_max_depth: cti("max_depth").map(|x| x as u32),
        native_link: native_list(native, "link"),
        native_search: native_list(native, "search"),
        src_dir: dir.join(get("src").unwrap_or_else(|| "src".into())),
        target,
    })
}

// ---------------- lock file ----------------

#[derive(Clone, Debug, PartialEq)]
pub struct LockEntry {
    pub name: String,
    pub version: String,
    pub source: String,
    pub sha256: String,
    pub signer: Option<String>,
    pub dependencies: Vec<String>,
}

pub fn read_lock(dir: &Path) -> Vec<LockEntry> {
    let Ok(src) = std::fs::read_to_string(dir.join("Tsurugi.lock")) else { return vec![] };
    let Ok(t) = parse_toml(&src) else { return vec![] };
    let mut out = vec![];
    if let Some(TomlValue::Array(v)) = t.get("package") {
        for e in v {
            let Some(tb) = e.as_table() else { continue };
            let g = |k: &str| tb.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            out.push(LockEntry {
                name: g("name"),
                version: g("version"),
                source: g("source"),
                sha256: g("sha256"),
                signer: tb.get("signer").and_then(|x| x.as_str()).map(|s| s.to_string()),
                dependencies: tb.get("dependencies").map(|x| x.as_str_array()).unwrap_or_default(),
            });
        }
    }
    out
}

pub fn write_lock(dir: &Path, entries: &[LockEntry]) -> std::io::Result<()> {
    let mut s = String::from("# このファイルは tsr が自動生成する。手で編集しないこと。\nversion = 1\n");
    for e in entries {
        s.push_str("\n[[package]]\n");
        s.push_str(&format!("name = \"{}\"\nversion = \"{}\"\nsource = \"{}\"\nsha256 = \"{}\"\n", e.name, e.version, e.source, e.sha256));
        if let Some(sg) = &e.signer {
            s.push_str(&format!("signer = \"{}\"\n", sg));
        }
        let deps: Vec<String> = e.dependencies.iter().map(|d| format!("\"{}\"", d)).collect();
        s.push_str(&format!("dependencies = [{}]\n", deps.join(", ")));
    }
    let path = dir.join("Tsurugi.lock");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    if old != s {
        std::fs::write(path, s)?;
    }
    Ok(())
}

/// `[native]` の link・search に、出力の対象の OS の `[native.<OS>]`（`linux`・`windows`・`none`・`uefi`）を続けたもの（§12.2）
fn native_list(native: Option<&BTreeMap<String, TomlValue>>, key: &str) -> Vec<String> {
    let mut v: Vec<String> = native.and_then(|n| n.get(key)).map(|x| x.as_str_array()).unwrap_or_default();
    let os = crate::target::current().os;
    if let Some(sub) = native.and_then(|n| n.get(os)).and_then(|x| x.as_table()) {
        for x in sub.get(key).map(|x| x.as_str_array()).unwrap_or_default() {
            if !v.contains(&x) {
                v.push(x);
            }
        }
    }
    v
}
