//! プロジェクトの読み込みとサブコマンド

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
    SourcePackage { name: "std".into(), is_std: true, is_user: false, files }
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

pub fn render_diags(tcx_sm: &SourceMap, diags: Vec<tsr_diag::Diagnostic>, json: bool) -> (usize, usize) {
    let r = Renderer { sm: tcx_sm, lang: current_lang(), color: !json && std::env::var("NO_COLOR").is_err() && is_tty() };
    let mut errors = 0;
    let mut warnings = 0;
    let mut sorted = diags;
    sorted.sort_by_key(|d| (d.primary.map(|s| (s.file, s.lo)).unwrap_or((u32::MAX, 0))));
    let mut seen = std::collections::HashSet::new();
    for d in sorted {
        // 同じ位置・同じ内容の重複を除く
        let key = (d.code.clone(), d.primary, d.msg.clone());
        if !seen.insert(key) {
            continue;
        }
        // 標準ライブラリ内の警告は表示しない
        if !d.is_error() {
            if let Some(p) = d.primary {
                if !p.is_dummy() && tcx_sm.file(p.file).is_library {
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

pub fn single_file_package(sm: &mut SourceMap, path: &Path, diags: &tsr_diag::Diags) -> Option<SourcePackage> {
    let text = std::fs::read_to_string(path).ok()?;
    let name = path.file_stem()?.to_string_lossy().replace('-', "_");
    let fid = sm.add(path.to_string_lossy().into_owned(), text, false);
    let ast = tsr_syntax::parse_file(&sm.file(fid).text.clone(), fid, diags);
    Some(SourcePackage { name, is_std: false, is_user: true, files: vec![(vec![], fid, ast)] })
}

pub fn frontend(paths: &[PathBuf], opts: Options) -> Tcx {
    let mut sm = SourceMap::default();
    let pre = tsr_diag::Diags::default();
    let mut pkgs = vec![load_std(&mut sm, &pre)];
    for p in paths {
        match single_file_package(&mut sm, p, &pre) {
            Some(pk) => pkgs.push(pk),
            None => eprintln!("{}", t("driver-cannot-read", &[("path", p.display().to_string())])),
        }
    }
    let tcx = tsr_compiler::analyze(sm, opts, pkgs);
    for d in pre.take() {
        tcx.diags.emit(d);
    }
    tcx
}

pub fn run_cli(args: Vec<String>) -> ExitCode {
    let Some(cmd) = args.first().cloned() else {
        eprintln!("usage: tsr <new|init|build|run|check|test|fmt|lint|doc|audit|explain|lsp> ...");
        return ExitCode::from(2);
    };
    let rest: Vec<String> = args[1..].to_vec();
    match cmd.as_str() {
        "check" => {
            let json = rest.iter().any(|a| a == "--json");
            let files: Vec<PathBuf> = rest.iter().filter(|a| !a.starts_with("--")).map(PathBuf::from).collect();
            let tcx = frontend(&files, Options::default());
            let (e, _) = render_diags(&tcx.sm, tcx.diags.take(), json);
            if e > 0 {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        "run" | "build" => {
            let release = rest.iter().any(|a| a == "--release");
            let interp = rest.iter().any(|a| a == "--interp");
            let emit_ll = rest.iter().position(|a| a == "--emit-llvm").and_then(|i| rest.get(i + 1)).map(PathBuf::from);
            let files: Vec<PathBuf> = rest.iter().filter(|a| a.ends_with(".tsr")).map(PathBuf::from).collect();
            let prog_args: Vec<String> = match rest.iter().position(|a| a == "--") {
                Some(i) => rest[i + 1..].to_vec(),
                None => vec![],
            };
            let opts = Options { overflow_checks: true, release, ..Default::default() };
            let tcx = frontend(&files, opts);
            let (e, _) = render_diags(&tcx.sm, tcx.diags.take(), false);
            if e > 0 {
                eprintln!("{}", t("diag-aborting", &[("count", e.to_string())]));
                return ExitCode::from(1);
            }
            if interp {
                let Some(m) = tsr_compiler::find_main(&tcx) else { return ExitCode::from(1) };
                let (code, msg) = tsr_compiler::interp::run_program(&tcx, &tsr_compiler::mono::Instance::item(m, tsr_compiler::ty::empty_substs()));
                if let Some(m) = msg {
                    eprintln!("{}", m);
                }
                return ExitCode::from(code as u8);
            }
            let ll = match tsr_compiler::emit_llvm(&tcx, tsr_compiler::BuildKind::Bin) {
                Ok(ll) => ll,
                Err(errs) => {
                    render_diags(&tcx.sm, tcx.diags.take(), false);
                    for e in errs {
                        eprintln!("error: {}", e);
                    }
                    return ExitCode::from(1);
                }
            };
            let stem = files.first().and_then(|f| f.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or("main".into());
            let work = std::env::temp_dir().join(format!("tsr-build-{}-{}", stem, std::process::id()));
            let exe = PathBuf::from(if cmd == "build" { stem.clone() } else { work.join(&stem).to_string_lossy().into_owned() });
            let lo = crate::build::LinkOpts { release, static_link: false, link_libs: vec![], link_search: vec![], emit_ll };
            if let Err(e) = crate::build::compile(&ll, &exe, &work, &lo) {
                eprintln!("error: {}", e);
                return ExitCode::from(1);
            }
            if cmd == "build" {
                let _ = std::fs::remove_dir_all(&work);
                return ExitCode::SUCCESS;
            }
            let st = std::process::Command::new(&exe).args(&prog_args).status();
            let _ = std::fs::remove_dir_all(&work);
            match st {
                Ok(s) => match s.code() {
                    Some(c) => ExitCode::from(c as u8),
                    None => ExitCode::from(134),
                },
                Err(e) => {
                    eprintln!("error: {}", e);
                    ExitCode::from(1)
                }
            }
        }
        _ => {
            eprintln!("unknown command: {}", cmd);
            ExitCode::from(2)
        }
    }
}
