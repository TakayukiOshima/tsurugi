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
    cmd.arg("-w").arg("-Wno-override-module").arg(&ll_path).arg(&rt).arg("-o").arg(out).arg("-lm").arg("-pthread");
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
    cmd.arg("-O0").arg("-g").arg("-w").arg(obj).arg(&rt).arg("-o").arg(out).arg("-lm").arg("-pthread");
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

/// ベアメタル向けのビルド：LLVM IR とアセンブリをオブジェクトにし、リンカスクリプトでリンクする（LR-01、LR-03）
pub fn compile_bare(ll: &str, out: &Path, work: &Path, t: &crate::manifest::TargetSpec, release: bool, emit_ll: Option<&Path>) -> Result<(), String> {
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let ll_path = work.join("main.ll");
    std::fs::write(&ll_path, ll).map_err(|e| e.to_string())?;
    if let Some(p) = emit_ll {
        std::fs::write(p, ll).map_err(|e| e.to_string())?;
    }
    let clang = find_clang();
    let triple = t.triple();
    let mut common: Vec<String> = vec![format!("--target={}", triple), "-ffreestanding".into(), "-fno-stack-protector".into(), "-w".into()];
    match t.kind.as_str() {
        // カーネル：上位アドレスに置くため kernel コードモデル。割込みがスタックを壊さないよう red zone を使わず、
        // カーネル内では SSE/AVX のレジスタを使わない（ユーザの FPU 状態を退避せずに済むようにする）
        // 位置独立（PIE）にして、ブートローダが乱数で決めた位置へ再配置できるようにする（KASLR、SR-04）
        "kernel" => common.extend(["-fpie", "-mno-red-zone", "-mgeneral-regs-only"].iter().map(|s| s.to_string())),
        "uefi" => common.extend(["-mno-red-zone", "-mgeneral-regs-only", "-mno-stack-arg-probe"].iter().map(|s| s.to_string())),
        _ => common.extend(["-fno-pic"].iter().map(|s| s.to_string())),
    }
    common.extend(t.cflags.iter().cloned());
    let mut objs = vec![];
    let obj = work.join("main.o");
    let mut cmd = Command::new(&clang);
    cmd.args(&common).arg(if release { "-O2" } else { "-O1" }).arg("-Wno-override-module").arg("-c").arg(&ll_path).arg("-o").arg(&obj);
    run(cmd, &clang)?;
    objs.push(obj);
    for (i, a) in t.asm.iter().enumerate() {
        let o = work.join(format!("asm{}.o", i));
        let mut cmd = Command::new(&clang);
        cmd.args(&common).arg("-c").arg(a).arg("-o").arg(&o);
        run(cmd, &clang)?;
        objs.push(o);
    }
    if t.kind == "uefi" {
        let mut cmd = Command::new("lld-link");
        cmd.arg("/nologo").arg("/subsystem:efi_application").arg("/nodefaultlib").arg("/dll").arg("/machine:x64");
        cmd.arg(format!("/entry:{}", t.entry.clone().unwrap_or_else(|| "efi_main".into())));
        cmd.arg(format!("/out:{}", out.display()));
        cmd.args(&t.ldflags).args(&objs);
        return run(cmd, "lld-link");
    }
    let mut cmd = Command::new("ld.lld");
    cmd.arg("-nostdlib").arg("-z").arg("max-page-size=4096").arg("--build-id=none");
    if t.kind == "kernel" {
        cmd.arg("-pie").arg("--no-dynamic-linker").arg("-z").arg("text").arg("-z").arg("norelro").arg("--pack-dyn-relocs=none");
    } else {
        cmd.arg("-static").arg("--no-pie");
    }
    cmd.arg("-e").arg(t.entry.clone().unwrap_or_else(|| "_start".into()));
    if let Some(ls) = &t.linker_script {
        cmd.arg("-T").arg(ls);
    }
    cmd.args(&t.ldflags).args(&objs).arg("-o").arg(out);
    run(cmd, "ld.lld")
}

fn run(mut cmd: Command, tool: &str) -> Result<(), String> {
    let o = cmd.output().map_err(|e| format!("failed to run `{}`: {}", tool, e))?;
    if !o.status.success() {
        return Err(format!("{} failed:\n{}{}", tool, String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)));
    }
    Ok(())
}
