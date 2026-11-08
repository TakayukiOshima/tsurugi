//! tsr fmt

use crate::project::{collect_tsr, fail, Flags};
use std::path::PathBuf;
use std::process::ExitCode;

pub fn run(f: &Flags) -> ExitCode {
    let files: Vec<PathBuf> = if !f.files.is_empty() {
        f.files.clone()
    } else {
        let cwd = std::env::current_dir().unwrap();
        let Some(dir) = crate::manifest::find_manifest(&cwd) else { return fail("no Tsurugi.toml found; pass files explicitly") };
        let mut v = vec![];
        collect_tsr(&dir.join("src"), &dir.join("src"), &mut v);
        collect_tsr(&dir.join("tests"), &dir.join("tests"), &mut v);
        v.into_iter().map(|x| x.1).collect()
    };
    let cfg = tsr_fmt::Config::default();
    let mut changed = 0;
    for p in files {
        let Ok(src) = std::fs::read_to_string(&p) else { continue };
        match tsr_fmt::format_source(&src, &cfg) {
            Some(out) if out != src => {
                changed += 1;
                if f.check {
                    println!("would reformat {}", p.display());
                } else if let Err(e) = std::fs::write(&p, out) {
                    return fail(&e.to_string());
                }
            }
            Some(_) => {}
            None => eprintln!("warning: skipped {} (syntax errors)", p.display()),
        }
    }
    if f.check && changed > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
