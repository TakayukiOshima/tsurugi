//! tsr コマンド（基本設計書 11章、詳細設計書 14章）：プロジェクトの読み込みとサブコマンド

use crate::manifest::{self, DepSource, LockEntry, Manifest};
use crate::registry;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tsr_compiler::ctx::{Options, Tcx};
use tsr_compiler::resolve::SourcePackage;
use tsr_diag::catalog::{catalog, current_lang};
use tsr_diag::render::Renderer;
use tsr_diag::SourceMap;

pub mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded.rs"));
}

pub fn t(id: &str, args: &[(&str, String)]) -> String {
    let a: Vec<(String, String)> = args.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    catalog().format(current_lang(), id, &a)
}

fn info(msg: &str) {
    eprintln!("{}", msg);
}

/// 標準ライブラリを読み込む。TSR_LIBRARY があればそのディレクトリを優先する
pub fn load_std(sm: &mut SourceMap, diags: &tsr_diag::Diags) -> SourcePackage {
    let mut files = vec![];
    let override_dir = std::env::var("TSR_LIBRARY").ok().map(PathBuf::from);
    let list: Vec<(String, String)> = match &override_dir {
        Some(dir) => {
            let mut v = vec![];
            collect_tsr(dir, dir, &mut v);
            v.into_iter().map(|(rel, p)| (rel, std::fs::read_to_string(p).unwrap_or_default())).collect()
        }
        None => embedded::STD_FILES.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
    };
    for (rel, text) in list {
        let modpath = module_path_of(&rel);
        let fid = sm.add(format!("<std>/{}", rel), text, true);
        let ast = tsr_syntax::parse_file(&sm.file(fid).text.clone(), fid, diags);
        files.push((modpath, fid, ast));
    }
    SourcePackage { name: "std".into(), is_std: true, is_user: false, layer: Default::default(), files }
}

pub fn collect_tsr(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect_tsr(&p, base, out);
        } else if p.extension().map(|e| e == "tsr").unwrap_or(false) {
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            out.push((rel, p));
        }
    }
}

/// ファイルの相対パスからモジュールパス（lib.tsr / main.tsr はルート）
pub fn module_path_of(rel: &str) -> Vec<String> {
    let rel = rel.trim_end_matches(".tsr");
    let mut parts: Vec<String> = rel.split('/').map(|s| s.to_string()).collect();
    if parts.len() == 1 && (parts[0] == "lib" || parts[0] == "main") {
        return vec![];
    }
    if parts.last().map(|s| s == "mod").unwrap_or(false) {
        parts.pop();
    }
    parts
}

pub fn render_diags(sm: &SourceMap, diags: Vec<tsr_diag::Diagnostic>, json: bool) -> (usize, usize) {
    let r = Renderer { sm, lang: current_lang(), color: !json && std::env::var("NO_COLOR").is_err() && is_tty() };
    let mut errors = 0;
    let mut warnings = 0;
    let mut sorted = tsr_diag::suppress_after_syntax_errors(diags);
    sorted.sort_by_key(|d| (d.primary.map(|s| (s.file, s.lo)).unwrap_or((u32::MAX, 0))));
    let mut seen = std::collections::HashSet::new();
    for d in sorted {
        let key = (d.code.clone(), d.primary, d.msg.clone());
        if !seen.insert(key) {
            continue;
        }
        if !d.is_error() {
            if let Some(p) = d.primary {
                if !p.is_dummy() && sm.file(p.file).is_library {
                    continue;
                }
            }
        }
        if d.is_error() {
            errors += 1
        } else {
            warnings += 1
        }
        if json {
            println!("{}", r.json(&d));
        } else {
            eprintln!("{}", r.render(&d));
        }
    }
    (errors, warnings)
}

fn is_tty() -> bool {
    extern "C" {
        fn isatty(fd: i32) -> i32;
    }
    unsafe { isatty(2) == 1 }
}

fn read_package_dir(sm: &mut SourceMap, name: &str, src_dir: &Path, diags: &tsr_diag::Diags, is_user: bool, layer: &str) -> SourcePackage {
    let mut v = vec![];
    collect_tsr(src_dir, src_dir, &mut v);
    let mut files = vec![];
    for (rel, p) in v {
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        let fid = sm.add_as(p.to_string_lossy().into_owned(), format!("<{}>/src/{}", name.replace('-', "_"), rel), text, false);
        let ast = tsr_syntax::parse_file(&sm.file(fid).text.clone(), fid, diags);
        files.push((module_path_of(&rel), fid, ast));
    }
    SourcePackage { name: name.replace('-', "_"), is_std: false, is_user, layer: tsr_compiler::ctx::StdLayer::parse(layer).unwrap_or_default(), files }
}

pub struct Loaded {
    pub sm: SourceMap,
    pub pkgs: Vec<SourcePackage>,
    pub manifest: Option<Manifest>,
    pub pre_diags: tsr_diag::Diags,
}

/// プロジェクト（または単一ファイル）を読み込む
/// ドキュメント内テスト（tsr test のみ）：根のパッケージの src のファイルのコードブロックを子モジュールとして加える
fn add_doc_tests(sm: &mut SourceMap, pkg: &mut SourcePackage, diags: &tsr_diag::Diags) {
    let mut extra = vec![];
    for (mp, fid, _) in &pkg.files {
        if mp.first().map(|s| s == "tests").unwrap_or(false) {
            continue;
        }
        let (text, path, loc) = {
            let f = sm.file(*fid);
            (f.text.clone(), f.path.clone(), f.loc_path.clone())
        };
        let use_path = std::iter::once(pkg.name.clone()).chain(mp.iter().cloned()).collect::<Vec<_>>().join(".");
        for dt in crate::doctest::extract(&text) {
            let src = crate::doctest::render(&dt, &use_path);
            let nfid = sm.add_as(path.clone(), loc.clone(), src, false);
            let ast = tsr_syntax::parse_file(&sm.file(nfid).text.clone(), nfid, diags);
            let mut nmp = mp.clone();
            nmp.push(format!("__doctest_{}", dt.line));
            extra.push((nmp, nfid, ast));
        }
    }
    pkg.files.extend(extra);
}

pub fn load(files: &[PathBuf], accept_signer: bool, extra_test_files: bool) -> Result<Loaded, String> {
    let mut sm = SourceMap::default();
    let pre = tsr_diag::Diags::default();
    let mut pkgs = vec![load_std(&mut sm, &pre)];
    if !files.is_empty() {
        for p in files {
            let text = std::fs::read_to_string(p).map_err(|_| t("driver-cannot-read", &[("path", p.display().to_string())]))?;
            let name = p.file_stem().unwrap().to_string_lossy().replace('-', "_");
            let fid = sm.add(p.to_string_lossy().into_owned(), text, false);
            let ast = tsr_syntax::parse_file(&sm.file(fid).text.clone(), fid, &pre);
            let mut sp = SourcePackage { name, is_std: false, is_user: true, layer: Default::default(), files: vec![(vec![], fid, ast)] };
            if extra_test_files {
                add_doc_tests(&mut sm, &mut sp, &pre);
            }
            pkgs.push(sp);
        }
        return Ok(Loaded { sm, pkgs, manifest: None, pre_diags: pre });
    }
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let dir = manifest::find_manifest(&cwd).ok_or_else(|| t("driver-no-manifest", &[]))?;
    let m = manifest::load_manifest(&dir)?;
    // 依存（深さ優先、名前で重複除去）
    let lock = manifest::read_lock(&dir);
    let mut new_lock: Vec<LockEntry> = vec![];
    // 読み込んだ依存 → その package.std
    let mut loaded: HashMap<String, String> = HashMap::new();
    let mut dep_pkgs = vec![];
    /// 標準ライブラリの層（§12.2）：パッケージは、自分より上の層（core ＜ alloc ＜ full）のパッケージに依存できない
    fn check_layer(m: &Manifest, dep: &str, dep_layer: &str) -> Result<(), String> {
        let rank = |s: &str| tsr_compiler::ctx::StdLayer::parse(s).unwrap_or_default();
        if rank(dep_layer) > rank(&m.std_layer) {
            return Err(t(
                "driver-std-layer-dep",
                &[("package", m.name.clone()), ("layer", m.std_layer.clone()), ("dep", dep.to_string()), ("dep_layer", dep_layer.to_string())],
            ));
        }
        Ok(())
    }
    fn load_deps(
        m: &Manifest,
        sm: &mut SourceMap,
        pre: &tsr_diag::Diags,
        lock: &[LockEntry],
        new_lock: &mut Vec<LockEntry>,
        loaded: &mut HashMap<String, String>,
        out: &mut Vec<SourcePackage>,
        accept_signer: bool,
        depth: u32,
        natives: &mut (Vec<String>, Vec<String>),
    ) -> Result<(), String> {
        if depth > 32 {
            return Err("dependency graph is too deep (cycle?)".into());
        }
        for d in &m.deps {
            if let Some(layer) = loaded.get(&d.name) {
                check_layer(m, &d.name, layer)?;
                continue;
            }
            let (dir, entry) = match &d.source {
                DepSource::Path(p) => {
                    let dm = manifest::load_manifest(p)?;
                    let sha = registry::digest(&registry::package_files(p));
                    (
                        p.clone(),
                        LockEntry {
                            name: d.name.clone(),
                            version: dm.version.clone(),
                            source: format!("path+{}", p.display()),
                            sha256: sha,
                            signer: None,
                            dependencies: dm.deps.iter().map(|x| x.name.clone()).collect(),
                        },
                    )
                }
                DepSource::Registry { version_req, registry: reg_name } => {
                    let le = lock.iter().find(|l| l.name == d.name);
                    let reg = registry::select(reg_name.as_deref())?;
                    let r = registry::resolve(&reg, &d.name, version_req, le.map(|l| (l.version.as_str(), l.sha256.as_str(), l.signer.as_deref())), accept_signer)?;
                    let dm = manifest::load_manifest(&r.dir)?;
                    (
                        r.dir.clone(),
                        LockEntry {
                            name: d.name.clone(),
                            version: r.version,
                            source: reg.source(),
                            sha256: r.sha256,
                            signer: Some(r.signer),
                            dependencies: dm.deps.iter().map(|x| x.name.clone()).collect(),
                        },
                    )
                }
            };
            let dm = manifest::load_manifest(&dir)?;
            check_layer(m, &d.name, &dm.std_layer)?;
            loaded.insert(d.name.clone(), dm.std_layer.clone());
            // 依存パッケージが宣言したネイティブライブラリも最終リンクに加える（検索パスは依存側のディレクトリ基準）
            for l in &dm.native_link {
                if !natives.0.contains(l) {
                    natives.0.push(l.clone());
                }
            }
            for sp in &dm.native_search {
                let abs = dir.join(sp).to_string_lossy().into_owned();
                if !natives.1.contains(&abs) {
                    natives.1.push(abs);
                }
            }
            load_deps(&dm, sm, pre, lock, new_lock, loaded, out, accept_signer, depth + 1, natives)?;
            out.push(read_package_dir(sm, &d.name, &dm.src_dir, pre, true, &dm.std_layer));
            new_lock.push(entry);
        }
        Ok(())
    }
    let mut natives = (vec![], vec![]);
    load_deps(&m, &mut sm, &pre, &lock, &mut new_lock, &mut loaded, &mut dep_pkgs, accept_signer, 0, &mut natives)?;
    let mut m = m;
    for l in natives.0 {
        if !m.native_link.contains(&l) {
            m.native_link.push(l);
        }
    }
    for sp in natives.1 {
        if !m.native_search.contains(&sp) {
            m.native_search.push(sp);
        }
    }
    pkgs.extend(dep_pkgs);
    if !m.deps.is_empty() || dir.join("Tsurugi.lock").exists() {
        new_lock.sort_by(|a, b| a.name.cmp(&b.name));
        let _ = manifest::write_lock(&dir, &new_lock);
    }
    let mut root = read_package_dir(&mut sm, &m.name, &m.src_dir, &pre, true, &m.std_layer);
    if extra_test_files {
        // 結合テスト（tests/ 以下）はパッケージ内のモジュール tests.<名前> として加える
        let mut v = vec![];
        collect_tsr(&dir.join("tests"), &dir.join("tests"), &mut v);
        for (rel, p) in v {
            let text = std::fs::read_to_string(&p).unwrap_or_default();
            let fid = sm.add_as(p.to_string_lossy().into_owned(), format!("<{}>/tests/{}", m.name.replace('-', "_"), rel), text, false);
            let ast = tsr_syntax::parse_file(&sm.file(fid).text.clone(), fid, &pre);
            let mut mp = vec!["tests".to_string()];
            mp.extend(module_path_of(&rel));
            root.files.push((mp, fid, ast));
        }
    }
    if extra_test_files {
        add_doc_tests(&mut sm, &mut root, &pre);
    }
    pkgs.push(root);
    Ok(Loaded { sm, pkgs, manifest: Some(m), pre_diags: pre })
}

pub struct Flags {
    pub release: bool,
    pub json: bool,
    pub interp: bool,
    pub emit_ll: Option<PathBuf>,
    pub emit_mir: bool,
    pub backend: String,
    pub static_link: bool,
    pub accept_signer: bool,
    pub files: Vec<PathBuf>,
    pub prog_args: Vec<String>,
    pub positional: Vec<String>,
    pub check: bool,
    pub timings: bool,
    pub lib: bool,
}

fn parse_flags(rest: &[String]) -> Flags {
    let mut f = Flags {
        release: false,
        json: false,
        interp: false,
        emit_ll: None,
        emit_mir: false,
        backend: String::new(),
        static_link: false,
        accept_signer: false,
        files: vec![],
        prog_args: vec![],
        positional: vec![],
        check: false,
        timings: false,
        lib: false,
    };
    let mut i = 0;
    while i < rest.len() {
        let a = &rest[i];
        match a.as_str() {
            "--" => {
                f.prog_args = rest[i + 1..].to_vec();
                break;
            }
            "--release" => f.release = true,
            "--json" => f.json = true,
            "--interp" => f.interp = true,
            "--emit-mir" => f.emit_mir = true,
            "--static" => f.static_link = true,
            "--accept-signer" => f.accept_signer = true,
            "--check" => f.check = true,
            "--timings" => f.timings = true,
            "--lib" => f.lib = true,
            "--emit-llvm" => {
                f.emit_ll = rest.get(i + 1).map(PathBuf::from);
                i += 1;
            }
            // 出力の対象（LR-10）。以降の処理は TSR_TARGET で受け取る（指紋にも入る）
            "--target" => {
                if let Some(t) = rest.get(i + 1) {
                    std::env::set_var("TSR_TARGET", t);
                }
                i += 1;
            }
            x if x.starts_with("--target=") => std::env::set_var("TSR_TARGET", &x["--target=".len()..]),
            x if x.starts_with("--backend=") => f.backend = x["--backend=".len()..].to_string(),
            x if x.ends_with(".tsr") => f.files.push(PathBuf::from(x)),
            x => f.positional.push(x.to_string()),
        }
        i += 1;
    }
    f
}

pub fn options_for(m: Option<&Manifest>, release: bool, test: bool) -> Options {
    let mut o = Options { overflow_checks: true, debug_assertions: !release, release, test_mode: test, ..Default::default() };
    if let Some(m) = m {
        let prof = m.profiles.get(if release { "release" } else { "debug" });
        if let Some(p) = prof {
            o.debug_override = p.debug;
            if let Some(d) = p.debug_assertions {
                o.debug_assertions = d;
            }
            if let Some(ov) = &p.overflow {
                // 既定は trap（詳細設計書 1.1）。wrap を選んだ場合のみ検査を外す
                o.overflow_checks = ov != "wrap";
            }
        }
        o.comptime_max_steps = m.comptime_max_steps.unwrap_or(0);
        o.comptime_max_memory = m.comptime_max_memory.unwrap_or(0);
        o.comptime_max_depth = m.comptime_max_depth.unwrap_or(0);
        // std = "core" の層は OS もヒープも持たない（LR-01、LR-07）
        o.freestanding = m.std_layer == "core" || m.target.is_some();
        o.core_only = m.std_layer == "core";
        if let Some(t) = &m.target {
            o.target_triple = t.triple().to_string();
        }
    }
    if o.target_triple.is_empty() {
        o.target_triple = crate::target::current().compiler_triple();
    }
    if std::env::var("TSR_OVERFLOW").as_deref() == Ok("wrap") {
        o.overflow_checks = false;
    }
    if let Some(v) = std::env::var("TSR_COMPTIME_MAX_STEPS").ok().and_then(|v| v.parse().ok()) {
        o.comptime_max_steps = v;
    }
    o
}

/// 名前解決〜借用検査まで
pub fn analyze(files: &[PathBuf], release: bool, test: bool, accept_signer: bool) -> Result<(Tcx, Option<Manifest>), String> {
    analyze_with(files, release, test, accept_signer, false)
}

/// analyze と同じ。timings なら段階ごとの時間を表示する
pub fn analyze_with(files: &[PathBuf], release: bool, test: bool, accept_signer: bool, timings: bool) -> Result<(Tcx, Option<Manifest>), String> {
    let l = load(files, accept_signer, test)?;
    let mut opts = options_for(l.manifest.as_ref(), release, test);
    opts.timings = timings;
    // 増分コンパイル（§15.4.1）：プロジェクトでは、フロントエンドの結果も target/<profile>/incremental に覚える
    if l.manifest.is_some() && std::env::var("TSR_INCREMENTAL").map(|v| v != "0").unwrap_or(true) {
        opts.incr_dir = Some(target_dir(l.manifest.as_ref(), release).join("incremental"));
    }
    let tcx = tsr_compiler::analyze(l.sm, opts, l.pkgs);
    for d in l.pre_diags.take() {
        tcx.diags.emit(d);
    }
    Ok((tcx, l.manifest))
}

fn report_and_abort(tcx: &Tcx, json: bool) -> bool {
    let (e, _) = render_diags(&tcx.sm, tcx.diags.take(), json);
    if e > 0 {
        if !json {
            eprintln!("{}", t("diag-aborting", &[("count", e.to_string())]));
        }
        return true;
    }
    false
}

fn target_dir(m: Option<&Manifest>, release: bool) -> PathBuf {
    let profile = if release { "release" } else { "debug" };
    let t = crate::target::current();
    match m {
        // クロスコンパイルの出力は対象ごとに分ける（target/aarch64-unknown-linux-gnu/debug など）
        Some(m) if t.is_cross() => m.dir.join("target").join(t.triple).join(profile),
        Some(m) => m.dir.join("target").join(profile),
        None => std::env::temp_dir().join(format!("tsr-{}", std::process::id())),
    }
}

fn build_exe(tcx: &Tcx, m: Option<&Manifest>, f: &Flags, kind: tsr_compiler::BuildKind, name: &str) -> Result<PathBuf, String> {
    let start = std::time::Instant::now();
    let work = target_dir(m, f.release);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let exe = work.join(crate::target::current().exe_name(name));
    if let (Some(m), tsr_compiler::BuildKind::Bin) = (m, &kind) {
        if let Some(t) = &m.target {
            let ll = tsr_compiler::emit_llvm(tcx, tsr_compiler::BuildKind::Freestanding).map_err(|errs| {
                render_diags(&tcx.sm, tcx.diags.take(), false);
                errs.join("\n")
            })?;
            let out = if t.kind == "uefi" { work.join(format!("{}.efi", name)) } else { exe.clone() };
            crate::build::compile_bare(&ll, &out, &work.join("llvm"), t, f.release, f.emit_ll.as_deref())?;
            if f.timings {
                info(&format!("codegen+link (llvm, {}): {:?}", t.kind, start.elapsed()));
            }
            return Ok(out);
        }
    }
    let target = crate::target::current();
    if m.and_then(|m| m.target.as_ref()).is_some() && std::env::var("TSR_TARGET").map(|v| !v.is_empty()).unwrap_or(false) {
        return Err("--target cannot be used with a package that has a [target] section".into());
    }
    let mut backend = if f.backend.is_empty() { if f.release { "llvm" } else { "fast" } } else { f.backend.as_str() };
    // 高速バックエンド（Cranelift）は Linux の x86_64 と AArch64 を出力する。ほかの対象はデバッグビルドも LLVM で作る
    if !(target.os == "linux" && matches!(target.arch, "x86_64" | "aarch64")) {
        if f.backend == "fast" {
            return Err(format!("--backend=fast does not support {} (use the LLVM backend)", target.triple));
        }
        backend = "llvm";
    }
    let (link_libs, link_search) = m.map(|m| (m.native_link.clone(), m.native_search.clone())).unwrap_or_default();
    if backend == "fast" {
        // 高速バックエンド（Cranelift）：デバッグビルドの既定
        // 増分コンパイル（§15.4.1）：プロジェクトのビルドでは関数ごとの機械語を target/<profile>/incremental に残す
        let incremental = m.is_some() && std::env::var("TSR_INCREMENTAL").map(|v| v != "0").unwrap_or(true);
        let cache = incremental.then(|| work.join("incremental").join(if matches!(kind, tsr_compiler::BuildKind::Test) { "clif-test.bin" } else { "clif-bin.bin" }));
        match crate::fast::build(tcx, kind, &exe, &work, &link_libs, &link_search, f.static_link, cache.as_deref()) {
            Ok(stats) => {
                if f.timings {
                    if !stats.is_empty() {
                        info(&format!("incremental: {}", stats));
                    }
                    info(&format!("codegen+link (cranelift): {:?}", start.elapsed()));
                }
                return Ok(exe);
            }
            // Cranelift で表せない C の呼出し規約の受け渡し（AArch64 の一部）：既定の選択なら LLVM で作り直す
            Err(e) if e.contains(tsr_compiler::codegen_clif::UNSUPPORTED) && f.backend.is_empty() => {
                if f.timings {
                    info(&format!("cranelift: {}; using the LLVM backend", e));
                }
            }
            Err(e) => {
                render_diags(&tcx.sm, tcx.diags.take(), false);
                return Err(e);
            }
        }
    }
    let ll = tsr_compiler::emit_llvm(tcx, kind).map_err(|errs| {
        render_diags(&tcx.sm, tcx.diags.take(), false);
        errs.join("\n")
    })?;
    let lo = crate::build::LinkOpts { release: f.release, static_link: f.static_link, link_libs, link_search, emit_ll: f.emit_ll.clone() };
    crate::build::compile(&ll, &exe, &work.join("llvm"), &lo)?;
    if f.timings {
        info(&format!("codegen+link (llvm): {:?}", start.elapsed()));
    }
    Ok(exe)
}

fn exit_of(st: std::process::ExitStatus) -> ExitCode {
    match st.code() {
        Some(c) => ExitCode::from(c as u8),
        None => ExitCode::from(134),
    }
}

pub fn run_cli(args: Vec<String>) -> ExitCode {
    let Some(cmd) = args.first().cloned() else {
        eprintln!("{}", USAGE);
        return ExitCode::from(2);
    };
    let rest: Vec<String> = args[1..].to_vec();
    let f = parse_flags(&rest);
    if let Err(e) = crate::target::selected() {
        return fail(&e);
    }
    match cmd.as_str() {
        "new" | "init" => cmd_new(&cmd, &f),
        "check" => {
            let (tcx, _) = match analyze(&f.files, f.release, false, f.accept_signer) {
                Ok(x) => x,
                Err(e) => return fail(&e),
            };
            if f.emit_mir {
                for (d, b) in &tcx.mir {
                    if tcx.is_user_def(*d) {
                        println!("fn {}:\n{}", tcx.def_path(*d), b.dump());
                    }
                }
            }
            for w in tsr_compiler::lint::lints(&tcx) {
                tcx.diags.emit(w);
            }
            if tcx.diags.error_count() == 0 {
                for d in tsr_compiler::appmanifest::extract(&tcx).1 {
                    tcx.diags.emit(d);
                }
            }
            if report_and_abort(&tcx, f.json) {
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        "verify-ir" => {
            // 検証用 IR（LR-12）：副作用のない関数を SMT-LIB2 の定義に写す
            let mut out: Option<PathBuf> = None;
            let mut pats = vec![];
            let mut it = f.positional.iter();
            while let Some(a) = it.next() {
                if a == "-o" {
                    out = it.next().map(PathBuf::from);
                } else {
                    pats.push(a.clone());
                }
            }
            let (tcx, _) = match analyze(&f.files, f.release, false, f.accept_signer) {
                Ok(x) => x,
                Err(e) => return fail(&e),
            };
            if report_and_abort(&tcx, f.json) {
                return ExitCode::from(1);
            }
            let (text, skipped, n) = tsr_compiler::verify_ir::emit(&tcx, &pats);
            // 名前を指定した関数が写せなければ失敗にする
            let named_fail = !pats.is_empty() && !skipped.is_empty();
            for (p, e) in &skipped {
                if !pats.is_empty() {
                    eprintln!("error: {} cannot be translated: {}", p, e);
                }
            }
            if !pats.is_empty() && n == 0 && skipped.is_empty() {
                return fail(&format!("no function matches {}", pats.join(", ")));
            }
            match &out {
                Some(o) => {
                    if let Err(e) = std::fs::write(o, &text) {
                        return fail(&e.to_string());
                    }
                    info(&format!("verify-ir: {} function(s) written to {}, {} not translated", n, o.display(), skipped.len()));
                }
                None => print!("{}", text),
            }
            if named_fail {
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        "build" | "run" => {
            let started = std::time::Instant::now();
            // 増分コンパイル（§15.4.1）：入力が前回と同じなら、ビルドを丸ごと省く
            let fp_args: Vec<String> = rest.iter().take_while(|a| a.as_str() != "--").filter(|a| a.as_str() != "--timings").cloned().collect();
            let fp_pkg = if f.files.is_empty() && !f.interp && f.emit_ll.is_none() {
                std::env::current_dir().ok().and_then(|c| manifest::find_manifest(&c)).and_then(|d| manifest::load_manifest(&d).ok())
            } else {
                None
            };
            if let Some(pm) = &fp_pkg {
                if let Some(exe) = crate::fingerprint::up_to_date(&target_dir(Some(pm), f.release), &pm.name, &fp_args) {
                    if f.timings {
                        info("incremental: inputs unchanged, build skipped");
                    }
                    if cmd == "build" {
                        info(&t("driver-built", &[("path", exe.display().to_string())]));
                        return ExitCode::SUCCESS;
                    }
                    return match crate::target::current().command(&exe).args(&f.prog_args).status() {
                        Ok(s) => exit_of(s),
                        Err(e) => fail(&e.to_string()),
                    };
                }
                crate::fingerprint::clear(&target_dir(Some(pm), f.release), &pm.name);
            }
            let (tcx, m) = match analyze_with(&f.files, f.release, false, f.accept_signer, f.timings) {
                Ok(x) => x,
                Err(e) => return fail(&e),
            };
            if f.timings {
                info(&format!("frontend+borrowck: {:?}", started.elapsed()));
            }
            let fp_inputs = fp_pkg.as_ref().zip(m.as_ref()).map(|(_, m)| {
                let files: Vec<String> = tcx.sm.files.iter().map(|sf| sf.path.clone()).collect();
                let root = m.dir.canonicalize().unwrap_or(m.dir.clone());
                crate::fingerprint::Inputs { pkg_dirs: crate::fingerprint::package_dirs(&files, &root), native_dirs: m.native_search.iter().map(|d| m.dir.join(d)).collect() }
            });
            // アプリのマニフェスト属性（@app・@permission・@operation）の検査
            let (app, mds) = if tcx.diags.error_count() == 0 { tsr_compiler::appmanifest::extract(&tcx) } else { (None, vec![]) };
            for d in mds {
                tcx.diags.emit(d);
            }
            let (nerr, nwarn) = render_diags(&tcx.sm, tcx.diags.take(), false);
            if nerr > 0 {
                eprintln!("{}", t("diag-aborting", &[("count", nerr.to_string())]));
                return ExitCode::from(1);
            }
            if let (Some(app), Some(m)) = (&app, m.as_ref()) {
                let dir = target_dir(Some(m), f.release);
                let _ = std::fs::create_dir_all(&dir);
                let v = app.to_value();
                let mut cb = vec![];
                tsr_compiler::appmanifest::encode_cbor(&v, &mut cb);
                let mut js = String::new();
                tsr_compiler::appmanifest::to_json(&v, 0, &mut js);
                js.push('\n');
                if std::fs::write(dir.join("manifest.cbor"), &cb).is_err() || std::fs::write(dir.join("manifest.json"), js).is_err() {
                    return fail("cannot write manifest.cbor");
                }
            }
            if f.interp {
                let Some(main) = tsr_compiler::find_main(&tcx) else { return fail(&t("driver-no-main", &[])) };
                let inst = tsr_compiler::mono::Instance::item(main, tsr_compiler::ty::empty_substs());
                let (code, msg) = std::thread::Builder::new()
                    .stack_size(1 << 30)
                    .spawn_scoped_compat(&tcx, inst)
                    .unwrap_or((1, Some("interpreter failed to start".into())));
                if let Some(m) = msg {
                    eprintln!("{}", m);
                }
                return ExitCode::from(code as u8);
            }
            let name = m.as_ref().map(|m| m.name.clone()).or_else(|| f.files.first().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned())).unwrap_or("main".into());
            let exe = match build_exe(&tcx, m.as_ref(), &f, tsr_compiler::BuildKind::Bin, &name) {
                Ok(e) => e,
                Err(e) => return fail(&e),
            };
            if f.timings {
                info(&format!("total: {:?}", started.elapsed()));
            }
            if let (Some(inp), Some(m)) = (&fp_inputs, m.as_ref()) {
                if nwarn == 0 {
                    let compiled: Vec<(&str, &str)> = tcx.sm.files.iter().map(|sf| (sf.path.as_str(), sf.text.as_str())).collect();
                    crate::fingerprint::record(&target_dir(Some(m), f.release), &m.name, &fp_args, inp, &exe, &compiled);
                }
            }
            if cmd == "build" {
                if m.is_none() {
                    // 単一ファイル：実行ファイル（Windows 向けは .exe）と、あれば PDB（§15.4.3）を今のディレクトリに置く
                    let dest = PathBuf::from(exe.file_name().map(|n| n.to_os_string()).unwrap_or(name.clone().into()));
                    let _ = std::fs::copy(&exe, &dest);
                    let _ = std::fs::remove_file(&exe);
                    let pdb = exe.with_extension("pdb");
                    if pdb.is_file() {
                        let _ = std::fs::copy(&pdb, dest.with_extension("pdb"));
                        let _ = std::fs::remove_file(&pdb);
                    }
                    info(&t("driver-built", &[("path", dest.display().to_string())]));
                } else {
                    info(&t("driver-built", &[("path", exe.display().to_string())]));
                }
                return ExitCode::SUCCESS;
            }
            let st = crate::target::current().command(&exe).args(&f.prog_args).status();
            if m.is_none() {
                let _ = std::fs::remove_file(&exe);
            }
            match st {
                Ok(s) => exit_of(s),
                Err(e) => fail(&e.to_string()),
            }
        }
        "test" | "bench" => cmd_test(&cmd, &f),
        "fmt" => crate::fmt_cmd::run(&f),
        "lint" => {
            let (tcx, _) = match analyze(&f.files, false, false, f.accept_signer) {
                Ok(x) => x,
                Err(e) => return fail(&e),
            };
            for w in tsr_compiler::lint::lints(&tcx) {
                tcx.diags.emit(w);
            }
            let (e, w) = render_diags(&tcx.sm, tcx.diags.take(), f.json);
            info(&t("driver-lint-summary", &[("errors", e.to_string()), ("warnings", w.to_string())]));
            if e > 0 {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        "audit" => crate::tools::audit(&f),
        "manifest" => {
            let (tcx, _) = match analyze(&f.files, false, false, f.accept_signer) {
                Ok(x) => x,
                Err(e) => return fail(&e),
            };
            let (app, mds) = if tcx.diags.error_count() == 0 { tsr_compiler::appmanifest::extract(&tcx) } else { (None, vec![]) };
            for d in mds {
                tcx.diags.emit(d);
            }
            if report_and_abort(&tcx, f.json) {
                return ExitCode::from(1);
            }
            let Some(app) = app else { return fail(&t("driver-no-app", &[])) };
            let v = app.to_value();
            if let Some(out) = f.positional.first() {
                let mut cb = vec![];
                tsr_compiler::appmanifest::encode_cbor(&v, &mut cb);
                if let Some(parent) = std::path::Path::new(out).parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if std::fs::write(out, &cb).is_err() {
                    return fail(&format!("cannot write {}", out));
                }
                info(&t("driver-manifest-written", &[("path", out.clone())]));
            } else {
                let mut js = String::new();
                tsr_compiler::appmanifest::to_json(&v, 0, &mut js);
                println!("{}", js);
            }
            ExitCode::SUCCESS
        }
        "doc" => crate::tools::doc(&f),
        "bindgen" => crate::tools::bindgen(&f),
        "explain" => {
            let Some(code) = f.positional.first() else { return fail("usage: tsr explain <E0000>") };
            match tsr_diag::catalog::explain(current_lang(), &code.to_uppercase()) {
                Some(s) => {
                    println!("{}", s);
                    ExitCode::SUCCESS
                }
                None => fail(&t("driver-no-explain", &[("code", code.clone())])),
            }
        }
        "demangle" => {
            for s in &f.positional {
                println!("{}", crate::tools::demangle(s));
            }
            ExitCode::SUCCESS
        }
        "lsp" => crate::lsp::run(),
        "login" => match registry::login() {
            Ok(pk) => {
                println!("{}", t("driver-login", &[("key", pk)]));
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        },
        "publish" => cmd_publish(&f),
        "yank" => {
            let args: Vec<&String> = f.positional.iter().filter(|a| !a.starts_with("--")).collect();
            let (Some(n), Some(v)) = (args.first(), args.get(1)) else { return fail("usage: tsr yank <name> <version> [--registry=<name>]") };
            let reg = match registry::select(registry_flag(&f)) {
                Ok(r) => r,
                Err(e) => return fail(&e),
            };
            match registry::yank(&reg, n, v) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(&e),
            }
        }
        "add" => cmd_add(&f),
        "registry" => cmd_registry(&f),
        "update" => match analyze(&[], false, false, f.accept_signer) {
            Ok(_) => {
                info(&t("driver-updated", &[]));
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        },
        "version" | "--version" | "-V" => {
            println!("tsr {} (Tsurugi language, edition 2031, spec v0.1)", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "help" | "--help" | "-h" => {
            println!("{}", USAGE);
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("unknown command: {}\n{}", cmd, USAGE);
            ExitCode::from(2)
        }
    }
}

trait SpawnCompat {
    fn spawn_scoped_compat(self, tcx: &Tcx, inst: tsr_compiler::mono::Instance) -> Option<(i32, Option<String>)>;
}
impl SpawnCompat for std::thread::Builder {
    fn spawn_scoped_compat(self, tcx: &Tcx, inst: tsr_compiler::mono::Instance) -> Option<(i32, Option<String>)> {
        // Tcx は Send ではないため、現在のスレッドで実行する（スタックは環境変数で調整）
        let _ = self;
        Some(tsr_compiler::interp::run_program(tcx, &inst))
    }
}

pub const USAGE: &str = "usage: tsr <command> [options]

commands:
  new <name> [--lib]   create a new project
  init                 create a project in the current directory
  build [--release]    build (debug: Cranelift backend, --release: LLVM -O2)
  run [--release] [--interp] [-- args]
                       build and run (--interp: run in the MIR interpreter with UB checks)
  check [--json]       type and borrow check only
  test [filter]        run @test functions (each in its own process)
  bench                run @bench functions in release mode
  fmt [--check]        format sources in the official style
  lint                 static analysis warnings
  verify-ir [fn...] [-o out.smt2]   write pure functions as SMT-LIB2 definitions (verification IR)
  doc                  generate documentation into target/doc
  audit                list unsafe code and verify dependency signatures
  manifest [out.cbor]  check @app/@permission/@operation and print the app manifest (JSON), or write it as CBOR
  bindgen <header.h>   generate extern declarations from a C header
  add <pkg>[@ver] [--path=dir]   add a dependency
  update [--accept-signer]       re-resolve dependencies and refresh Tsurugi.lock
  login | publish | yank <pkg> <ver>   package registry
  explain <code>       explain an error code (e.g. tsr explain E3002)
  lsp                  start the language server (stdio)

options: --backend=llvm|fast  --target=x86_64|aarch64|riscv64|windows  --emit-llvm <file>  --emit-mir  --static  --timings
environment: TSR_LANG=ja|en  TSR_BACKTRACE=1  TSR_REGISTRY=<dir>";

pub fn fail(msg: &str) -> ExitCode {
    eprintln!("error: {}", msg);
    ExitCode::from(1)
}

fn cmd_new(cmd: &str, f: &Flags) -> ExitCode {
    let cwd = std::env::current_dir().unwrap();
    let (dir, name) = if cmd == "new" {
        let Some(n) = f.positional.first() else { return fail("usage: tsr new <name> [--lib]") };
        (cwd.join(n), n.clone())
    } else {
        (cwd.clone(), cwd.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or("app".into()))
    };
    if dir.join("Tsurugi.toml").exists() {
        return fail(&t("driver-already-project", &[("path", dir.display().to_string())]));
    }
    let _ = std::fs::create_dir_all(dir.join("src"));
    let _ = std::fs::create_dir_all(dir.join("tests"));
    let toml = format!(
        "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"2031\"\nlicense = \"MIT\"\nstd = \"full\"\n\n[dependencies]\n\n[profile.release]\noverflow = \"trap\" # trap | wrap\n",
        name
    );
    let _ = std::fs::write(dir.join("Tsurugi.toml"), toml);
    if f.lib {
        let _ = std::fs::write(
            dir.join("src/lib.tsr"),
            "/// 2つの数を足す\npub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n\n@test\nfn adds() {\n    assert_eq(add(2, 3), 5)\n}\n",
        );
    } else {
        let _ = std::fs::write(dir.join("src/main.tsr"), "fn main() {\n    println(\"Hello, Tsurugi!\")\n}\n");
    }
    let _ = std::fs::write(dir.join(".gitignore"), "/target\n");
    info(&t("driver-created", &[("name", name), ("path", dir.display().to_string())]));
    ExitCode::SUCCESS
}

/// `pkg.m.__doctest_12.doctest_add` → `pkg.m.add (doc, line 12)`
fn display_test_name(p: &str) -> String {
    if let Some(i) = p.find(".__doctest_").or_else(|| if p.starts_with("__doctest_") { Some(0) } else { None }) {
        let (head, rest) = p.split_at(i);
        let rest = rest.trim_start_matches('.').trim_start_matches("__doctest_");
        if let Some((line, f)) = rest.split_once('.') {
            let item = f.strip_prefix("doctest_").unwrap_or(f);
            let sep = if head.is_empty() { "" } else { "." };
            return format!("{}{}{} (doc, line {})", head, sep, item, line);
        }
    }
    p.to_string()
}

fn cmd_test(cmd: &str, f: &Flags) -> ExitCode {
    let bench = cmd == "bench";
    let release = f.release || bench;
    let (tcx, m) = match analyze(&f.files, release, true, f.accept_signer) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    if report_and_abort(&tcx, false) {
        return ExitCode::from(1);
    }
    let filter = f.positional.first().cloned().unwrap_or_default();
    let tests: Vec<tsr_compiler::ty::DefId> = tcx
        .test_fns
        .iter()
        .copied()
        .filter(|d| tcx.is_root_def(*d))
        .filter(|d| tcx.def(*d).has_attr(if bench { "bench" } else { "test" }))
        .collect();
    let mut flags = Flags { release, ..parse_flags(&[]) };
    flags.backend = f.backend.clone();
    flags.timings = f.timings;
    let name = format!("{}-{}", m.as_ref().map(|m| m.name.as_str()).unwrap_or("tests"), if bench { "bench" } else { "test" });
    let exe = match build_exe(&tcx, m.as_ref(), &flags, tsr_compiler::BuildKind::Test, &name) {
        Ok(e) => e,
        Err(e) => return fail(&e),
    };
    let all: Vec<tsr_compiler::ty::DefId> = tcx.test_fns.iter().copied().filter(|d| tcx.is_root_def(*d)).collect();
    println!("{}", t("driver-running-tests", &[("count", tests.len().to_string())]));
    let mut passed = 0;
    let mut failed = vec![];
    let start = std::time::Instant::now();
    for d in &tests {
        let tname = display_test_name(&tcx.def_path(*d));
        let expect_panic = tcx.def(*d).has_attr("should_panic");
        if !filter.is_empty() && !tname.contains(&filter) {
            continue;
        }
        let idx = all.iter().position(|x| x == d).unwrap();
        let iters = if bench { 10 } else { 1 };
        let t0 = std::time::Instant::now();
        let mut ok = true;
        let mut output = String::new();
        for _ in 0..iters {
            let out = crate::target::current().command(&exe).env("TSR_TEST_INDEX", idx.to_string()).output();
            match out {
                Ok(o) => {
                    if expect_panic {
                        // @should_panic：パニック（異常終了）すれば成功
                        if o.status.success() {
                            ok = false;
                            output = "test did not panic as expected (@should_panic)".into();
                            break;
                        }
                    } else if !o.status.success() {
                        ok = false;
                        output = String::from_utf8_lossy(&o.stderr).into_owned() + &String::from_utf8_lossy(&o.stdout);
                        break;
                    }
                }
                Err(e) => {
                    ok = false;
                    output = e.to_string();
                    break;
                }
            }
        }
        if bench {
            println!("bench {} ... {:?}/iter", tname, t0.elapsed() / iters);
        } else if ok {
            println!("test {} ... ok", tname);
        } else {
            println!("test {} ... FAILED", tname);
        }
        if ok {
            passed += 1;
        } else {
            failed.push((tname, output));
        }
    }
    for (n, o) in &failed {
        println!("\n---- {} ----\n{}", n, o.trim_end());
    }
    println!(
        "\n{}",
        t(
            "driver-test-result",
            &[
                ("result", if failed.is_empty() { "ok".into() } else { "FAILED".into() }),
                ("passed", passed.to_string()),
                ("failed", failed.len().to_string()),
                ("time", format!("{:.2?}", start.elapsed())),
            ]
        )
    );
    if m.is_none() {
        let _ = std::fs::remove_file(&exe);
    }
    if failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(101)
    }
}

fn cmd_publish(f: &Flags) -> ExitCode {
    let cwd = std::env::current_dir().unwrap();
    let Some(dir) = manifest::find_manifest(&cwd) else { return fail(&t("driver-no-manifest", &[])) };
    let m = match manifest::load_manifest(&dir) {
        Ok(m) => m,
        Err(e) => return fail(&e),
    };
    if m.license.is_none() {
        return fail("`license` is required in [package] to publish");
    }
    // ビルドできないものは公開しない
    let (tcx, _) = match analyze(&[], false, false, f.accept_signer) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    if report_and_abort(&tcx, false) {
        return ExitCode::from(1);
    }
    let reg = match registry::select(registry_flag(f)) {
        Ok(r) => r,
        Err(e) => return fail(&e),
    };
    match registry::publish(&reg, &dir, &m.name, &m.version) {
        Ok(sha) => {
            info(&t("driver-published", &[("name", m.name), ("version", m.version), ("sha", sha)]));
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

/// `--registry=<名前>`
fn registry_flag(f: &Flags) -> Option<&str> {
    f.positional.iter().find_map(|a| a.strip_prefix("--registry="))
}

/// `tsr registry serve [--dir=<dir>] [--addr=<host:port>]`
fn cmd_registry(f: &Flags) -> ExitCode {
    let opt = |k: &str| f.positional.iter().find_map(|a| a.strip_prefix(k).map(|s| s.to_string()));
    match f.positional.first().map(|s| s.as_str()) {
        Some("serve") => {
            let dir = opt("--dir=").map(PathBuf::from).unwrap_or_else(|| match registry::select(None) {
                Ok(registry::Registry::Local(p)) => p,
                _ => registry::home().join(".tsurugi/registry"),
            });
            let addr = opt("--addr=").unwrap_or_else(|| "127.0.0.1:7870".into());
            match registry::serve(dir, &addr) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(&e),
            }
        }
        _ => fail("usage: tsr registry serve [--dir=<dir>] [--addr=<host:port>]"),
    }
}

fn cmd_add(f: &Flags) -> ExitCode {
    let cwd = std::env::current_dir().unwrap();
    let Some(dir) = manifest::find_manifest(&cwd) else { return fail(&t("driver-no-manifest", &[])) };
    let Some(spec) = f.positional.first() else { return fail("usage: tsr add <pkg>[@version] [--path=<dir>]") };
    let path = f.positional.iter().find_map(|a| a.strip_prefix("--path=").map(|s| s.to_string()));
    let (name, line) = match &path {
        Some(p) => (spec.clone(), format!("{} = {{ path = \"{}\" }}", spec, p)),
        None => {
            let (n, v) = match spec.split_once('@') {
                Some((n, v)) => (n.to_string(), v.to_string()),
                None => {
                    let reg = match registry::select(registry_flag(f)) {
                        Ok(r) => r,
                        Err(e) => return fail(&e),
                    };
                    match registry::latest(&reg, spec) {
                        Ok(Some(v)) => (spec.clone(), v),
                        Ok(None) => return fail(&format!("package `{}` not found in the registry", spec)),
                        Err(e) => return fail(&e),
                    }
                }
            };
            match registry_flag(f) {
                Some(r) => (n.clone(), format!("{} = {{ version = \"{}\", registry = \"{}\" }}", n, v, r)),
                None => (n.clone(), format!("{} = \"{}\"", n, v)),
            }
        }
    };
    let mp = dir.join("Tsurugi.toml");
    let mut s = std::fs::read_to_string(&mp).unwrap_or_default();
    if s.lines().any(|l| l.trim_start().starts_with(&format!("{} ", name)) || l.trim_start().starts_with(&format!("{}=", name))) {
        return fail(&format!("dependency `{}` already exists", name));
    }
    match s.find("[dependencies]") {
        Some(i) => {
            let end = i + "[dependencies]".len();
            s.insert_str(end, &format!("\n{}", line));
        }
        None => s.push_str(&format!("\n[dependencies]\n{}\n", line)),
    }
    if let Err(e) = std::fs::write(&mp, s) {
        return fail(&e.to_string());
    }
    info(&t("driver-added", &[("dep", line)]));
    ExitCode::SUCCESS
}
