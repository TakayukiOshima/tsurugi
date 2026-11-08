//! 高速バックエンド（Cranelift、詳細設計書 10.4）
use std::path::Path;

pub fn build(tcx: &tsr_compiler::ctx::Tcx, kind: tsr_compiler::BuildKind, exe: &Path, work: &Path, libs: &[String], search: &[String], static_link: bool) -> Result<(), String> {
    let obj = tsr_compiler::codegen_clif::emit_object(tcx, kind)?;
    let opath = work.join("main.o");
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    std::fs::write(&opath, obj).map_err(|e| e.to_string())?;
    crate::build::link_object(&opath, exe, work, libs, search, static_link)
}
