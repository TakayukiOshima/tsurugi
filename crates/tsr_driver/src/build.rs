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

/// 静的リンクに使う C ライブラリ（N-P-07）。
/// `--static` で、ネイティブのライブラリをリンクしないときは musl（`musl-gcc`、`TSR_MUSL_GCC` で指定）があれば使う。
/// glibc の静的リンクより 1 桁小さい。`TSR_LIBC=glibc` で glibc に、`TSR_LIBC=musl` で musl に固定する
/// （musl がなければエラー）。システムのライブラリ（`-l`）は glibc 向けに作られているので、そのときは glibc を使う
pub fn static_libc(libs: &[String]) -> Result<Option<String>, String> {
    let want = std::env::var("TSR_LIBC").unwrap_or_default();
    if want == "glibc" {
        return Ok(None);
    }
    let cc = std::env::var("TSR_MUSL_GCC").unwrap_or_else(|_| "musl-gcc".to_string());
    let found = Command::new(&cc).arg("--version").output().map(|o| o.status.success()).unwrap_or(false);
    if want == "musl" {
        if !found {
            return Err(format!("TSR_LIBC=musl but `{}` was not found (install musl-tools or set TSR_MUSL_GCC)", cc));
        }
        return Ok(Some(cc));
    }
    if found && libs.is_empty() {
        Ok(Some(cc))
    } else {
        Ok(None)
    }
}

/// 再現可能なビルド（N-S-05）：デバッグ情報に作業ディレクトリ（`/tmp/tsr-<pid>` など）と
/// 現在のディレクトリの絶対パスを書かない。gcc（musl-gcc）と clang の両方が受け付ける
fn repro_flags(cmd: &mut Command, work: &Path) {
    cmd.arg(format!("-ffile-prefix-map={}=/tsr-build", work.display()));
    if let Ok(cwd) = std::env::current_dir() {
        cmd.arg(format!("-ffile-prefix-map={}=.", cwd.display()));
    }
}

/// musl で静的リンクする：オブジェクトとランタイム（musl のヘッダで翻訳する）を musl-gcc でリンクする
fn link_musl(cc: &str, obj: &Path, rt: &Path, out: &Path, release: bool, libs: &[String], search: &[String]) -> Result<(), String> {
    let mut cmd = Command::new(cc);
    cmd.arg("-static").arg(if release { "-O2" } else { "-O0" }).arg("-w");
    repro_flags(&mut cmd, rt.parent().unwrap_or(Path::new(".")));
    if !release {
        cmd.arg("-g");
    }
    cmd.arg(obj).arg(rt).arg("-o").arg(out).arg("-lm").arg("-pthread");
    for s in search {
        cmd.arg(format!("-L{}", s));
    }
    for l in libs {
        cmd.arg(format!("-l{}", l));
    }
    run(cmd, cc)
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
    if opts.static_link {
        if let Some(cc) = static_libc(&opts.link_libs)? {
            let obj = work.join("main.o");
            compile_ll_cached(&clang, &ll_path, ll, &obj, work, opts.release)?;
            return link_musl(&cc, &obj, &rt, out, opts.release, &opts.link_libs, &opts.link_search);
        }
    }
    // 増分コンパイル（§15.4.1）：LLVM IR とフラグが前回と同じなら、IR からのオブジェクトを使い回す
    let obj = work.join("main.o");
    compile_ll_cached(&clang, &ll_path, ll, &obj, work, opts.release)?;
    let mut cmd = Command::new(&clang);
    cmd.arg(if opts.release { "-O2" } else { "-O0" });
    if !opts.release {
        cmd.arg("-g");
    }
    repro_flags(&mut cmd, work);
    cmd.arg("-w").arg(&obj).arg(&rt).arg("-o").arg(out).arg("-lm").arg("-pthread");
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

/// LLVM IR をオブジェクトにする。IR・clang・フラグの SHA-256 が前回と同じでオブジェクトが残っていれば、clang を呼ばない
fn compile_ll_cached(clang: &str, ll_path: &Path, ll: &str, obj: &Path, work: &Path, release: bool) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(b"tsr-llvm-obj-1\0");
    h.update(env!("CARGO_PKG_VERSION").as_bytes());
    h.update(clang.as_bytes());
    h.update([release as u8]);
    h.update(work.to_string_lossy().as_bytes());
    if let Ok(cwd) = std::env::current_dir() {
        h.update(cwd.to_string_lossy().as_bytes());
    }
    h.update(ll.as_bytes());
    let key: String = h.finalize().iter().map(|b| format!("{:02x}", b)).collect();
    let key_path = obj.with_extension("o.key");
    let enabled = std::env::var("TSR_INCREMENTAL").map(|v| v != "0").unwrap_or(true);
    if enabled && obj.exists() && std::fs::read_to_string(&key_path).map(|k| k == key).unwrap_or(false) {
        return Ok(());
    }
    let _ = std::fs::remove_file(&key_path);
    let mut cmd = Command::new(clang);
    cmd.arg(if release { "-O2" } else { "-O0" });
    if !release {
        cmd.arg("-g");
    }
    repro_flags(&mut cmd, work);
    cmd.arg("-w").arg("-Wno-override-module").arg("-c").arg(ll_path).arg("-o").arg(obj);
    run(cmd, clang)?;
    if enabled {
        let _ = std::fs::write(&key_path, key);
    }
    Ok(())
}

/// Cranelift が出力したオブジェクトファイルをランタイムとリンクする
pub fn link_object(obj: &Path, out: &Path, work: &Path, libs: &[String], search: &[String], static_link: bool) -> Result<(), String> {
    let rt = work.join("tsr_rt.c");
    std::fs::write(&rt, embedded::RUNTIME_C).map_err(|e| e.to_string())?;
    if static_link {
        if let Some(cc) = static_libc(libs)? {
            return link_musl(&cc, obj, &rt, out, false, libs, search);
        }
    }
    let clang = find_clang();
    let mut cmd = Command::new(&clang);
    repro_flags(&mut cmd, work);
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

/// Intel CET（IBT・シャドースタック）向けのコード生成を LLVM のモジュールフラグで指定する。
/// clang の -fcf-protection は C から IR を作るときにしか効かないため、IR に直接書く
pub fn with_cf_protection(ll: &str, mode: &str) -> String {
    let (branch, ret) = match mode {
        "branch" => (true, false),
        "return" => (false, true),
        "full" => (true, true),
        _ => return ll.to_string(),
    };
    let mut flags = vec![];
    let mut s = ll.to_string();
    if !s.ends_with('\n') {
        s.push('\n');
    }
    if branch {
        s.push_str("!90001 = !{i32 8, !\"cf-protection-branch\", i32 1}\n");
        flags.push("!90001");
    }
    if ret {
        s.push_str("!90002 = !{i32 8, !\"cf-protection-return\", i32 1}\n");
        flags.push("!90002");
    }
    s.push_str(&format!("!llvm.module.flags = !{{{}}}\n", flags.join(", ")));
    s
}

/// ベアメタル向けのビルド：LLVM IR とアセンブリをオブジェクトにし、リンカスクリプトでリンクする（LR-01、LR-03）
pub fn compile_bare(ll: &str, out: &Path, work: &Path, t: &crate::manifest::TargetSpec, release: bool, emit_ll: Option<&Path>) -> Result<(), String> {
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let ll_path = work.join("main.ll");
    let ll = with_cf_protection(ll, &t.cf_protection);
    std::fs::write(&ll_path, &ll).map_err(|e| e.to_string())?;
    if let Some(p) = emit_ll {
        std::fs::write(p, &ll).map_err(|e| e.to_string())?;
    }
    let clang = find_clang();
    let triple = t.triple();
    let mut common: Vec<String> = vec![format!("--target={}", triple), "-ffreestanding".into(), "-fno-stack-protector".into(), "-w".into()];
    match t.kind.as_str() {
        // カーネル：上位アドレスに置くため kernel コードモデル。割込みがスタックを壊さないよう red zone を使わず、
        // カーネル内では SSE/AVX のレジスタを使わない（ユーザの FPU 状態を退避せずに済むようにする）
        // 位置独立（PIE）にして、ブートローダが乱数で決めた位置へ再配置できるようにする（KASLR、SR-04）
        "kernel" => common.extend(["-fpie", "-mno-red-zone", "-mgeneral-regs-only"].iter().map(|s| s.to_string())),
        // -mno-incremental-linker-compatible：COFF オブジェクトの時刻欄を 0 にする（再現可能なビルド、N-S-05）
        "uefi" => common.extend(["-mno-red-zone", "-mgeneral-regs-only", "-mno-stack-arg-probe", "-mno-incremental-linker-compatible"].iter().map(|s| s.to_string())),
        _ => common.extend(["-fno-pic"].iter().map(|s| s.to_string())),
    }
    common.extend(t.cflags.iter().cloned());
    // アセンブリでは __CET__ が定義される（入口に endbr64 を置き、.note.gnu.property を書くのはアセンブリ側）
    if t.cf_protection != "none" {
        common.push(format!("-fcf-protection={}", t.cf_protection));
    }
    let mut objs = vec![];
    let obj = work.join("main.o");
    let mut cmd = Command::new(&clang);
    repro_flags(&mut cmd, work);
    cmd.args(&common).arg(if release { "-O2" } else { "-O1" }).arg("-Wno-override-module").arg("-c").arg(&ll_path).arg("-o").arg(&obj);
    run(cmd, &clang)?;
    objs.push(obj);
    for (i, a) in t.asm.iter().enumerate() {
        let o = work.join(format!("asm{}.o", i));
        let mut cmd = Command::new(&clang);
        repro_flags(&mut cmd, work);
        cmd.args(&common).arg("-c").arg(a).arg("-o").arg(&o);
        run(cmd, &clang)?;
        objs.push(o);
    }
    if t.kind == "uefi" {
        let mut cmd = Command::new("lld-link");
        // /Brepro：PE ヘッダの時刻の代わりに内容のハッシュを書く（再現可能なビルド、N-S-05）
        cmd.arg("/nologo").arg("/Brepro").arg("/subsystem:efi_application").arg("/nodefaultlib").arg("/dll").arg("/machine:x64");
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

#[cfg(test)]
mod cf_tests {
    use super::with_cf_protection;

    #[test]
    fn cf_protection_flags() {
        assert_eq!(with_cf_protection("x\n", "none"), "x\n");
        let f = with_cf_protection("x", "full");
        assert!(f.contains("cf-protection-branch") && f.contains("cf-protection-return") && f.contains("!llvm.module.flags = !{!90001, !90002}"));
        let b = with_cf_protection("x\n", "branch");
        assert!(b.contains("cf-protection-branch") && !b.contains("cf-protection-return"));
    }
}
