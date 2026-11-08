//! LLVM IR からの実行ファイル生成（clang を LLVM のドライバとして使う）

use crate::project::embedded;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct LinkOpts {
    pub release: bool,
    pub static_link: bool,
    pub link_libs: Vec<String>,
    pub link_search: Vec<String>,
    pub emit_ll: Option<PathBuf>,
}

pub fn find_clang() -> String {
    if let Ok(c) = std::env::var("TSR_CLANG") {
        return c;
    }
    for c in ["clang", "clang-18", "clang-17", "clang-16"] {
        if Command::new(c).arg("--version").output().map(|o| o.status.success()).unwrap_or(false) {
            return c.to_string();
        }
    }
    "clang".to_string()
}

pub fn compile(ll: &str, out: &Path, work: &Path, opts: &LinkOpts) -> Result<(), String> {
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let ll_path = work.join("main.ll");
    std::fs::write(&ll_path, ll).map_err(|e| e.to_string())?;
    if let Some(p) = &opts.emit_ll {
        std::fs::write(p, ll).map_err(|e| e.to_string())?;
    }
    let rt = work.join("tsr_rt.c");
    std::fs::write(&rt, embedded::RUNTIME_C).map_err(|e| e.to_string())?;
    let clang = find_clang();
    let mut cmd = Command::new(&clang);
    cmd.arg(if opts.release { "-O2" } else { "-O0" });
    if !opts.release {
        cmd.arg("-g");
    }
    cmd.arg("-w").arg("-Wno-override-module").arg(&ll_path).arg(&rt).arg("-o").arg(out).arg("-lm");
    if opts.static_link {
        cmd.arg("-static");
    }
    for s in &opts.link_search {
        cmd.arg(format!("-L{}", s));
    }
    for l in &opts.link_libs {
        cmd.arg(format!("-l{}", l));
    }
    let o = cmd.output().map_err(|e| format!("failed to run `{}`: {} (set TSR_CLANG)", clang, e))?;
    if !o.status.success() {
        return Err(format!("LLVM/linker failed:\n{}", String::from_utf8_lossy(&o.stderr)));
    }
    Ok(())
}

/// Cranelift が出力したオブジェクトファイルをランタイムとリンクする
pub fn link_object(obj: &Path, out: &Path, work: &Path, libs: &[String], search: &[String], static_link: bool) -> Result<(), String> {
    let rt = work.join("tsr_rt.c");
    std::fs::write(&rt, embedded::RUNTIME_C).map_err(|e| e.to_string())?;
    let clang = find_clang();
    let mut cmd = Command::new(&clang);
    cmd.arg("-O0").arg("-g").arg("-w").arg(obj).arg(&rt).arg("-o").arg(out).arg("-lm");
    if static_link {
        cmd.arg("-static");
    }
    for s in search {
        cmd.arg(format!("-L{}", s));
    }
    for l in libs {
        cmd.arg(format!("-l{}", l));
    }
    let o = cmd.output().map_err(|e| format!("failed to run `{}`: {}", clang, e))?;
    if !o.status.success() {
        return Err(format!("linker failed:\n{}", String::from_utf8_lossy(&o.stderr)));
    }
    Ok(())
}
