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
    // musl-gcc は tsr 自身のアーキテクチャ向けなので、クロスコンパイルでは対象の glibc（libc.a）で静的リンクする
    if crate::target::current().is_cross() {
        if want == "musl" {
            return Err("TSR_LIBC=musl is not supported when cross-compiling (--target)".into());
        }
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

/// musl で静的リンクする：オブジェクトとランタイム（musl のヘッダで翻訳する）を musl-gcc でリンクする。
/// 分割したときは ThinLTO のビットコードを lld がまとめて最適化する（gcc のドライバからでも lld が LTO を行う）
fn link_musl(cc: &str, objs: &[PathBuf], rt: &Path, out: &Path, release: bool, libs: &[String], search: &[String], lto: &[String]) -> Result<(), String> {
    let mut cmd = Command::new(cc);
    cmd.arg("-static").arg(if release { "-O2" } else { "-O0" }).arg("-w");
    repro_flags(&mut cmd, rt.parent().unwrap_or(Path::new(".")));
    if !release {
        cmd.arg("-g");
    }
    cmd.args(lto);
    if !lto.is_empty() {
        // musl-gcc の specs は -static でも -dynamic-linker を渡す。GNU ld はそれを無視するが、lld は
        // PT_INTERP を書いてしまい、静的な実行ファイルが musl の動的ローダから起動されて落ちる
        cmd.arg("-Wl,--no-dynamic-linker");
    }
    cmd.args(objs).arg(rt).arg("-o").arg(out).arg("-lm").arg("-pthread");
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
    let target = crate::target::current();
    let rt = work.join("tsr_rt.c");
    std::fs::write(&rt, if target.is_windows() { embedded::RUNTIME_WIN_C } else { embedded::RUNTIME_C }).map_err(|e| e.to_string())?;
    let clang = find_clang();
    // 大きなプログラムのリリースビルド（§15.4.2）：モジュールを分けて並列に最適化し、ThinLTO で関数をまたいだ最適化を保つ。
    // そうでなければ 1 つのモジュールのまま、IR とフラグが前回と同じならオブジェクトを使い回す（§15.4.1）
    let (objs, lto) = match split_plan(&clang, ll, opts.release).filter(|_| !target.is_windows()) {
        Some(plan) => (compile_units(&clang, &plan, ll, work)?, plan.link_flags(work)),
        None => {
            let obj = work.join("main.o");
            compile_ll_cached(&clang, &ll_path, ll, &obj, work, opts.release)?;
            (vec![obj], vec![])
        }
    };
    if opts.static_link && !target.is_windows() {
        if let Some(cc) = static_libc(&opts.link_libs)? {
            return link_musl(&cc, &objs, &rt, out, opts.release, &opts.link_libs, &opts.link_search, &lto);
        }
    }
    // Windows 向けのデバッグ情報（§15.4.3）：CodeView をリンカが PDB（<名前>.pdb）にまとめる
    let pdb = target.is_windows() && ll.contains("!llvm.dbg.cu");
    let mut cmd = Command::new(&clang);
    cmd.args(target.clang_args());
    if target.is_cross() && lto.is_empty() {
        // tsr 自身のアーキテクチャ向けの ld は対象のオブジェクトを読めない
        cmd.arg("-fuse-ld=lld");
    }
    cmd.arg(if opts.release { "-O2" } else { "-O0" });
    if !opts.release {
        cmd.arg("-g");
    }
    repro_flags(&mut cmd, work);
    if pdb {
        // PDB にはリンカのコマンド行とオブジェクトのパスが入る。同じ入力から同じ PDB（と、その GUID を持つ実行ファイル）に
        // なるよう（N-S-05）、ランタイムは決まった名前のオブジェクトに翻訳し、出力先のディレクトリで相対パスでリンクする。
        // 実行ファイルには PDB のファイル名だけを書く（置き場所によらない。GUID は -Brepro で内容のハッシュから作る）
        let rt_o = work.join("tsr_rt.o");
        let mut c = Command::new(&clang);
        c.args(target.clang_args()).arg(if opts.release { "-O2" } else { "-O0" }).arg("-g").arg("-gcodeview").arg("-gno-codeview-command-line");
        c.arg("-object-file-name=/tsr-build/tsr_rt.o");
        repro_flags(&mut c, work);
        c.arg("-w").arg("-c").arg(&rt).arg("-o").arg(&rt_o);
        run(c, &clang)?;
        let base = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_path_buf();
        let base = base.canonicalize().unwrap_or(base);
        let rel = |p: &Path| -> PathBuf {
            let a = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().map(|c| c.join(p)).unwrap_or(p.to_path_buf()) };
            let a = a.parent().and_then(|d| d.canonicalize().ok()).map(|d| d.join(a.file_name().unwrap_or_default())).unwrap_or(a);
            match a.strip_prefix(&base) {
                Ok(r) => r.to_path_buf(),
                Err(_) => a,
            }
        };
        let name = rel(out);
        cmd.current_dir(&base).arg("-gcodeview").arg("-w").args(&lto);
        for o in &objs {
            cmd.arg(rel(o));
        }
        cmd.arg(rel(&rt_o)).arg("-o").arg(&name);
        cmd.arg(format!("-Wl,--pdb={}", name.with_extension("pdb").display())).arg("-Wl,-Xlink=-pdbaltpath:%_PDB%");
        // リンカは PDB の中の相対パス（ソースファイルは tsr を動かしたディレクトリからの相対）を絶対パスにする。
        // リンカを動かすディレクトリではなく tsr のディレクトリを前に付け、デバッガがソースを見つけられるようにする
        // （PDB にはそのディレクトリの絶対パスが入る。同じ場所でのビルドなら同じ PDB・実行ファイルになる）
        let src_dir = std::env::current_dir().map(|c| c.display().to_string()).unwrap_or("/tsr-build".into());
        cmd.arg(format!("-Wl,-Xlink=-pdbsourcepath:{}", src_dir));
    } else {
        cmd.arg("-w").args(&lto).args(&objs).arg(&rt).arg("-o").arg(out);
    }
    if target.is_windows() {
        // mingw-w64 の実行時ライブラリは静的にリンクし、Windows に標準で入っている DLL だけに依存させる。
        // PE の時刻欄には時刻の代わりに内容のハッシュを書く（同じ入力から同じ実行ファイル。N-S-05）
        cmd.arg("-static").arg("-lshell32").arg("-lsynchronization").arg("-lws2_32").arg("-Wl,-Xlink=-Brepro");
    } else {
        cmd.arg("-lm").arg("-pthread");
        if opts.static_link {
            cmd.arg("-static");
        }
    }
    for s in &opts.link_search {
        // PDB を作るときはリンカを出力先のディレクトリで動かすので、相対パスは今のディレクトリから絶対パスにする
        let p = Path::new(s);
        match std::env::current_dir() {
            Ok(c) if pdb && p.is_relative() => cmd.arg(format!("-L{}", c.join(p).display())),
            _ => cmd.arg(format!("-L{}", s)),
        };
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

/// 1 つの分割単位に入れる LLVM IR（テキスト）の目安。単位の数は IR の大きさだけで決め、CPU の数によらない
/// （同じ入力からは、どの計算機でも同じ実行ファイルになる。N-S-05）
const UNIT_BYTES: usize = 4 << 20;
/// 分割単位の上限
const MAX_UNITS: usize = 16;

/// リリースビルドでモジュールを分けるときの道具と単位の数
pub struct SplitPlan {
    pub units: usize,
    pub jobs: usize,
    split: String,
    cpu: Option<String>,
}

impl SplitPlan {
    /// リンク時に lld が ThinLTO で各単位を最適化してから機械語にする（-O2 相当）。
    /// 結果の機械語は単位ごとにキャッシュし、取り込んだ関数を含めて同じなら使い回す
    fn link_flags(&self, work: &Path) -> Vec<String> {
        let mut v = vec!["-fuse-ld=lld".to_string(), "-Wl,--lto-O2".to_string(), format!("-Wl,--thinlto-jobs={}", self.jobs)];
        // IR の関数には CPU の指定がないので、clang が 1 つのモジュールを翻訳するときと同じ CPU を LTO にも渡す
        if let Some(c) = &self.cpu {
            v.push(format!("-Wl,--plugin-opt=mcpu={}", c));
        }
        if incremental_enabled() {
            v.push(format!("-Wl,--thinlto-cache-dir={}", work.join("thinlto-cache").display()));
            v.push("-Wl,--thinlto-cache-policy=cache_size_bytes=1g:prune_after=168h".to_string());
        }
        v
    }
}

fn incremental_enabled() -> bool {
    std::env::var("TSR_INCREMENTAL").map(|v| v != "0").unwrap_or(true)
}

/// 並列に動かすジョブの数（`TSR_JOBS`、既定は CPU の数）。出力には影響しない
pub fn jobs() -> usize {
    std::env::var("TSR_JOBS").ok().and_then(|v| v.parse::<usize>().ok()).filter(|j| *j > 0).unwrap_or_else(|| std::thread::available_parallelism().map(|p| p.get()).unwrap_or(1))
}

/// 分割の数：`TSR_CODEGEN_UNITS` があればそれ（1 で分割しない）、なければ IR 4 MiB ごとに 1 つ（最大 16）
pub fn codegen_units(ll_len: usize) -> usize {
    match std::env::var("TSR_CODEGEN_UNITS").ok().and_then(|v| v.parse::<usize>().ok()) {
        Some(n) => n.clamp(1, 256),
        None => ll_len.div_ceil(UNIT_BYTES).clamp(1, MAX_UNITS),
    }
}

/// clang と同じ版の道具を探す（clang-18 なら llvm-split-18 を先に試す）
fn find_tool(clang: &str, env: &str, name: &str) -> Option<String> {
    if let Ok(t) = std::env::var(env) {
        return Some(t);
    }
    let mut cands = vec![];
    if let Some(ver) = clang.rsplit_once('-').map(|(_, v)| v).filter(|v| v.chars().all(|c| c.is_ascii_digit())) {
        cands.push(format!("{}-{}", name, ver));
    }
    cands.push(name.to_string());
    for v in ["18", "17", "16"] {
        cands.push(format!("{}-{}", name, v));
    }
    cands.into_iter().find(|c| Command::new(c).arg("--version").output().map(|o| o.status.success()).unwrap_or(false))
}

/// 分割するかどうか。llvm-split か PATH の ld.lld がなければ分割しない（1 つのモジュールで最適化する）
fn split_plan(clang: &str, ll: &str, release: bool) -> Option<SplitPlan> {
    if !release {
        return None;
    }
    let units = codegen_units(ll.len());
    if units < 2 {
        return None;
    }
    let split = find_tool(clang, "TSR_LLVM_SPLIT", "llvm-split")?;
    // リンクは -fuse-ld=lld で行う（clang と gcc のドライバは PATH の ld.lld を使う）
    if !Command::new("ld.lld").arg("--version").output().map(|o| o.status.success()).unwrap_or(false) {
        return None;
    }
    Some(SplitPlan { units, jobs: jobs(), split, cpu: default_cpu(clang) })
}

/// clang が IR を翻訳するときに使う CPU（`-target-cpu`）
fn default_cpu(clang: &str) -> Option<String> {
    let o = Command::new(clang).args(crate::target::current().clang_args()).args(["-###", "-x", "ir", "-c", "/dev/null", "-o", "/dev/null"]).output().ok()?;
    let text = String::from_utf8_lossy(&o.stderr);
    let mut it = text.split_whitespace().map(|w| w.trim_matches('"'));
    while let Some(w) = it.next() {
        if w == "-target-cpu" {
            return it.next().map(|c| c.to_string());
        }
    }
    None
}

fn hex_key(h: sha2::Sha256) -> String {
    use sha2::Digest;
    h.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}

/// IR を llvm-split で units 個のモジュールに分け、それぞれを ThinLTO 用のビットコードに並列で最適化する。
/// 分割後のモジュールが前回と同じなら、その単位は clang を呼ばない。道具は作業ディレクトリの中で相対パスで呼ぶ
/// （モジュール名に絶対パスが入らないようにする。N-S-05）
fn compile_units(clang: &str, plan: &SplitPlan, ll: &str, work: &Path) -> Result<Vec<PathBuf>, String> {
    use sha2::{Digest, Sha256};
    let dir = work.join("cgu");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let objs: Vec<PathBuf> = (0..plan.units).map(|i| dir.join(format!("part{}.o", i))).collect();
    let mut h = Sha256::new();
    h.update(b"tsr-llvm-cgu-1\0");
    h.update(env!("CARGO_PKG_VERSION").as_bytes());
    h.update(clang.as_bytes());
    h.update(plan.split.as_bytes());
    h.update(plan.units.to_le_bytes());
    h.update(ll.as_bytes());
    let key = hex_key(h);
    let key_path = dir.join("split.key");
    let incr = incremental_enabled();
    if incr && objs.iter().all(|o| o.exists()) && std::fs::read_to_string(&key_path).map(|k| k == key).unwrap_or(false) {
        return Ok(objs);
    }
    let _ = std::fs::remove_file(&key_path);
    let mut cmd = Command::new(&plan.split);
    cmd.current_dir(work).arg("-j").arg(plan.units.to_string()).arg("-o").arg("cgu/part").arg("main.ll");
    run(cmd, &plan.split)?;
    let next = std::sync::atomic::AtomicUsize::new(0);
    let errors = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..plan.jobs.min(plan.units) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= plan.units {
                    break;
                }
                if let Err(e) = compile_unit(clang, &dir, i, incr) {
                    errors.lock().unwrap().push((i, e));
                }
            });
        }
    });
    let mut errors = errors.into_inner().unwrap();
    if let Some((_, e)) = { errors.sort_by_key(|x| x.0); errors.into_iter().next() } {
        return Err(e);
    }
    if incr {
        let _ = std::fs::write(&key_path, key);
    }
    Ok(objs)
}

/// 分割した 1 つの単位を -O2 で最適化し、ThinLTO の要約付きのビットコードにする
fn compile_unit(clang: &str, dir: &Path, i: usize, incr: bool) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let part = format!("part{}", i);
    let obj = dir.join(format!("{}.o", part));
    let key_path = dir.join(format!("{}.o.key", part));
    let bc = std::fs::read(dir.join(&part)).map_err(|e| format!("{}: {}", part, e))?;
    let mut h = Sha256::new();
    h.update(b"tsr-llvm-cgu-obj-1\0");
    h.update(env!("CARGO_PKG_VERSION").as_bytes());
    h.update(clang.as_bytes());
    h.update(crate::target::current().clang_args().concat().as_bytes());
    h.update(&bc);
    let key = hex_key(h);
    if incr && obj.exists() && std::fs::read_to_string(&key_path).map(|k| k == key).unwrap_or(false) {
        return Ok(());
    }
    let _ = std::fs::remove_file(&key_path);
    let mut cmd = Command::new(clang);
    cmd.current_dir(dir).args(crate::target::current().clang_args()).arg("-O2").arg("-flto=thin").arg("-w").arg("-Wno-override-module").arg("-x").arg("ir").arg("-c").arg(&part).arg("-o").arg(format!("{}.o", part));
    run(cmd, clang)?;
    if incr {
        let _ = std::fs::write(&key_path, key);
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
    h.update(crate::target::current().clang_args().concat().as_bytes());
    h.update([release as u8]);
    h.update(work.to_string_lossy().as_bytes());
    if let Ok(cwd) = std::env::current_dir() {
        h.update(cwd.to_string_lossy().as_bytes());
    }
    h.update(ll.as_bytes());
    let key = hex_key(h);
    let key_path = obj.with_extension("o.key");
    let enabled = incremental_enabled();
    if enabled && obj.exists() && std::fs::read_to_string(&key_path).map(|k| k == key).unwrap_or(false) {
        return Ok(());
    }
    let _ = std::fs::remove_file(&key_path);
    let mut cmd = Command::new(clang);
    cmd.args(crate::target::current().clang_args());
    cmd.arg(if release { "-O2" } else { "-O0" });
    if !release {
        cmd.arg("-g");
    }
    repro_flags(&mut cmd, work);
    if crate::target::current().is_windows() {
        // CodeView（§15.4.3）にコンパイラのコマンド行と作業ディレクトリのパスを書かない（N-S-05）
        cmd.arg("-gcodeview").arg("-gno-codeview-command-line");
        cmd.arg(format!("-object-file-name=/tsr-build/{}", obj.file_name().unwrap_or_default().to_string_lossy()));
    }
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
            return link_musl(&cc, &[obj.to_path_buf()], &rt, out, false, libs, search, &[]);
        }
    }
    let clang = find_clang();
    let mut cmd = Command::new(&clang);
    let target = crate::target::current();
    cmd.args(target.clang_args());
    if target.is_cross() {
        // tsr 自身のアーキテクチャ向けの ld は対象のオブジェクトを読めない
        cmd.arg("-fuse-ld=lld");
    }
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
/// clang の -fcf-protection は C から IR を作るときにしか効かないため、IR に直接書く。
/// デバッグ情報がすでに `!llvm.module.flags` を持っていればそこへ足し、メタデータの番号は使われていないものにする
pub fn with_cf_protection(ll: &str, mode: &str) -> String {
    let (branch, ret) = match mode {
        "branch" => (true, false),
        "return" => (false, true),
        "full" => (true, true),
        _ => return ll.to_string(),
    };
    let mut next = 90001u64;
    for line in ll.lines() {
        if let Some(rest) = line.strip_prefix('!') {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() && rest[digits.len()..].trim_start().starts_with('=') {
                if let Ok(n) = digits.parse::<u64>() {
                    next = next.max(n + 1);
                }
            }
        }
    }
    let mut nodes = vec![];
    if branch {
        nodes.push((next, "!{i32 8, !\"cf-protection-branch\", i32 1}"));
        next += 1;
    }
    if ret {
        nodes.push((next, "!{i32 8, !\"cf-protection-return\", i32 1}"));
    }
    let refs: Vec<String> = nodes.iter().map(|(n, _)| format!("!{}", n)).collect();
    let mut out = String::with_capacity(ll.len() + 256);
    let mut merged = false;
    for line in ll.lines() {
        if !merged {
            if let Some(inner) = line.strip_prefix("!llvm.module.flags = !{").and_then(|r| r.strip_suffix('}')) {
                let mut all: Vec<String> = inner.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                all.extend(refs.iter().cloned());
                out.push_str(&format!("!llvm.module.flags = !{{{}}}\n", all.join(", ")));
                merged = true;
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    for (n, body) in &nodes {
        out.push_str(&format!("!{} = {}\n", n, body));
    }
    if !merged {
        out.push_str(&format!("!llvm.module.flags = !{{{}}}\n", refs.join(", ")));
    }
    out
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
        // デバッグ情報の module.flags に足し、使われている番号を避ける
        let d = with_cf_protection("x\n!llvm.module.flags = !{!95000, !95001}\n!95000 = !{i32 7, !\"Dwarf Version\", i32 4}\n!95001 = !{i32 2, !\"Debug Info Version\", i32 3}\n", "full");
        assert_eq!(d.matches("!llvm.module.flags").count(), 1);
        assert!(d.contains("!llvm.module.flags = !{!95000, !95001, !95002, !95003}"), "{}", d);
        assert!(d.contains("!95002 = !{i32 8, !\"cf-protection-branch\", i32 1}") && d.contains("!95003 = !{i32 8, !\"cf-protection-return\", i32 1}"));
    }
}
