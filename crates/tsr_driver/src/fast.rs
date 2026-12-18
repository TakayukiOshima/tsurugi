//! 高速バックエンド（Cranelift、詳細設計書 10.4）
use std::path::Path;

/// `cache` はプロジェクトのビルドでの関数ごとの機械語のキャッシュ（増分コンパイル、§15.4.1）
pub fn build(tcx: &tsr_compiler::ctx::Tcx, kind: tsr_compiler::BuildKind, exe: &Path, work: &Path, libs: &[String], search: &[String], static_link: bool, cache: Option<&Path>) -> Result<String, String> {
    let mut cc = cache.map(|p| tsr_compiler::incr::CodeCache::open(Some(p)));
    let obj = tsr_compiler::codegen_clif::emit_object(tcx, kind, cc.as_mut())?;
    let stats = match &cc {
        Some(c) => {
            c.save();
            format!("{} reused, {} compiled", c.reused, c.compiled)
        }
        None => String::new(),
    };
    let opath = work.join("main.o");
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    std::fs::write(&opath, obj).map_err(|e| e.to_string())?;
    crate::build::link_object(&opath, exe, work, libs, search, static_link)?;
    Ok(stats)
}
