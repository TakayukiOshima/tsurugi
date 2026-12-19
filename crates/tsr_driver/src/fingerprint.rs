//! 増分コンパイル（§15.4.1）：入力が前回のビルドと同じなら、ビルドを丸ごと省く
//!
//! 指紋は、tsr 本体（場所・大きさ・更新時刻。標準ライブラリとランタイムは本体に埋め込まれている）、
//! コマンドの引数、`TSR_` で始まる環境変数と `PATH`、パッケージ（ルートと依存）のディレクトリにある
//! `.tsr`・`Tsurugi.toml`・`Tsurugi.lock` と、`[target]` のビルドが使うアセンブリ・リンカスクリプト・C（`.S`・`.s`・`.ld`・`.c`・`.h`）すべての名前と内容、リンクするネイティブライブラリの
//! 検索ディレクトリのファイルの大きさと更新時刻から作る SHA-256。前回の成果物（大きさ・更新時刻）が
//! そのまま残っていて指紋が同じなら、構文解析から先をすべて省く。
//! 警告が出たビルドは指紋を残さない（次のビルドでも警告を表示するため）。

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const VERSION: &str = "tsr-fingerprint-2";

pub struct Inputs {
    /// パッケージのディレクトリ（ルートと依存）
    pub pkg_dirs: Vec<PathBuf>,
    /// ネイティブライブラリの検索ディレクトリ
    pub native_dirs: Vec<PathBuf>,
}

fn fp_path(work: &Path, name: &str) -> PathBuf {
    work.join("incremental").join(format!("{}.fingerprint", name))
}

fn meta_of(p: &Path) -> String {
    match std::fs::metadata(p) {
        Ok(m) => {
            let mt = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
            format!("{}:{}", m.len(), mt)
        }
        Err(_) => "missing".into(),
    }
}

/// ディレクトリの下の入力ファイルを名前順に集める（`target` と隠しディレクトリは見ない）
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut ents: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    ents.sort();
    for p in ents {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if p.is_dir() {
            if name.starts_with('.') || name == "target" {
                continue;
            }
            walk(&p, out);
        } else if name.ends_with(".tsr") || name == "Tsurugi.toml" || name == "Tsurugi.lock" || is_native_source(&name) {
            out.push(p);
        }
    }
}

/// `[target]` のビルドの入力（asm・linker-script）と、ネイティブのコードになりうるファイル
fn is_native_source(name: &str) -> bool {
    [".S", ".s", ".ld", ".c", ".h"].iter().any(|e| name.ends_with(e))
}

fn digest(args: &[String], inp: &Inputs) -> String {
    let mut h = Sha256::new();
    let mut put = |s: &[u8]| {
        h.update((s.len() as u64).to_le_bytes());
        h.update(s);
    };
    put(VERSION.as_bytes());
    put(env!("CARGO_PKG_VERSION").as_bytes());
    if let Ok(exe) = std::env::current_exe() {
        put(exe.to_string_lossy().as_bytes());
        put(meta_of(&exe).as_bytes());
    }
    if let Ok(cwd) = std::env::current_dir() {
        put(cwd.to_string_lossy().as_bytes());
    }
    for a in args {
        put(a.as_bytes());
    }
    let mut env: Vec<(String, String)> = std::env::vars().filter(|(k, _)| k.starts_with("TSR_") || k == "PATH").collect();
    env.sort();
    for (k, v) in env {
        put(k.as_bytes());
        put(v.as_bytes());
    }
    for d in &inp.pkg_dirs {
        put(d.to_string_lossy().as_bytes());
        let mut files = vec![];
        walk(d, &mut files);
        for f in files {
            put(f.to_string_lossy().as_bytes());
            put(&std::fs::read(&f).unwrap_or_default());
        }
    }
    for d in &inp.native_dirs {
        put(d.to_string_lossy().as_bytes());
        if let Ok(rd) = std::fs::read_dir(d) {
            let mut ents: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
            ents.sort();
            for p in ents {
                put(p.to_string_lossy().as_bytes());
                put(meta_of(&p).as_bytes());
            }
        }
    }
    h.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}

/// 前回の指紋と同じで、成果物も前回のままなら、その成果物を返す
pub fn up_to_date(work: &Path, name: &str, args: &[String]) -> Option<PathBuf> {
    if std::env::var("TSR_INCREMENTAL").map(|v| v == "0").unwrap_or(false) {
        return None;
    }
    let text = std::fs::read_to_string(fp_path(work, name)).ok()?;
    let mut lines = text.lines();
    let want = lines.next()?.to_string();
    let out = PathBuf::from(lines.next()?);
    let out_meta = lines.next()?.to_string();
    let mut inp = Inputs { pkg_dirs: vec![], native_dirs: vec![] };
    for l in lines {
        if let Some(p) = l.strip_prefix("pkg ") {
            inp.pkg_dirs.push(PathBuf::from(p));
        } else if let Some(p) = l.strip_prefix("native ") {
            inp.native_dirs.push(PathBuf::from(p));
        }
    }
    if meta_of(&out) != out_meta || out_meta == "missing" {
        return None;
    }
    if digest(args, &inp) != want {
        return None;
    }
    Some(out)
}

/// ビルドが成功したら指紋を残す。`compiled` はコンパイルしたソース（パスと内容）で、
/// ビルドの途中でファイルが書き換えられていたら（ディスクの内容と違えば）指紋を残さない
pub fn record(work: &Path, name: &str, args: &[String], inp: &Inputs, out: &Path, compiled: &[(&str, &str)]) {
    if std::env::var("TSR_INCREMENTAL").map(|v| v == "0").unwrap_or(false) {
        return;
    }
    for (path, text) in compiled {
        let p = Path::new(path);
        if p.exists() && std::fs::read_to_string(p).map(|d| d != *text).unwrap_or(true) {
            return;
        }
    }
    let mut s = format!("{}\n{}\n{}\n", digest(args, inp), out.display(), meta_of(out));
    for d in &inp.pkg_dirs {
        s.push_str(&format!("pkg {}\n", d.display()));
    }
    for d in &inp.native_dirs {
        s.push_str(&format!("native {}\n", d.display()));
    }
    let p = fp_path(work, name);
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, s);
}

/// 指紋を消す（失敗したビルドや警告の出たビルドのあと）
pub fn clear(work: &Path, name: &str) {
    let _ = std::fs::remove_file(fp_path(work, name));
}

/// ソースマップのファイルから、それを含むパッケージのディレクトリ（`Tsurugi.toml` のある祖先）を集める
pub fn package_dirs(files: &[String], root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![root.to_path_buf()];
    for f in files {
        let p = Path::new(f);
        if !p.is_absolute() && !p.exists() {
            continue;
        }
        let mut cur = p.parent();
        while let Some(d) = cur {
            if d.join("Tsurugi.toml").exists() {
                let d = d.canonicalize().unwrap_or(d.to_path_buf());
                if !dirs.contains(&d) {
                    dirs.push(d);
                }
                break;
            }
            cur = d.parent();
        }
    }
    dirs
}
