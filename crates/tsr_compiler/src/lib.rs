//! Tsurugi コンパイラ本体：名前解決 → 型検査 → MIR → 借用検査 → 単相化 → コード生成
pub mod appmanifest;
pub mod collect;
pub mod ctx;
pub mod derive;
pub mod hir;
pub mod interp;
pub mod layout;
pub mod lower;
pub mod mono;
pub mod codegen_llvm;
pub mod codegen_clif;
pub mod lint;
pub mod mir;
pub mod mir_build;
pub mod borrowck;
pub mod resolve;
pub mod ty;
pub mod typeck;

use ctx::{Options, Tcx};
use tsr_diag::SourceMap;

/// フロントエンド（名前解決〜型検査）を実行する
pub fn analyze(sm: SourceMap, opts: Options, pkgs: Vec<resolve::SourcePackage>) -> Tcx {
    let mut tcx = Tcx::new(sm, opts);
    tcx.load_packages(pkgs);
    tcx.collect_signatures();
    lower::lower_all(&mut tcx);
    typeck::typeck_all(&mut tcx);
    if !tcx.diags.has_errors() {
        mir_build::build_all(&mut tcx);
        borrowck::borrowck_all(&mut tcx);
    }
    if !tcx.diags.has_errors() {
        eval_consts(&tcx);
    }
    tcx
}

pub enum BuildKind {
    Bin,
    Test,
}

/// 実行ファイルの入口（利用者パッケージのルートの main）
pub fn find_main(tcx: &Tcx) -> Option<ty::DefId> {
    let pkg = tcx.packages.iter().rev().find(|p| p.is_user)?;
    match tcx.mods.get(&pkg.root)?.values.get("main")?.res {
        ctx::Res::Def(d) if tcx.def(d).kind == ctx::DefKind::Fn => Some(d),
        _ => None,
    }
}

/// LLVM IR を生成する
pub fn emit_llvm(tcx: &Tcx, kind: BuildKind) -> Result<String, Vec<String>> {
    use mono::Instance;
    let mut gen = codegen_llvm::LlvmGen::new(tcx);
    let mut roots = vec![];
    let mut tests = vec![];
    let mut report = None;
    match kind {
        BuildKind::Bin => {
            let Some(m) = find_main(tcx) else {
                return Err(vec!["no `main` function found in the package root".into()]);
            };
            let mi = Instance::item(m, ty::empty_substs());
            roots.push(mi.clone());
            let ret = tcx.fn_sig(m).output.clone();
            if let ty::TyKind::Adt(d, s) = ret.kind() {
                if tcx.is_lang(*d, "Result") {
                    let r = tcx.lang_item("report_main_error");
                    let ri = Instance::item(r, vec![s[1].clone()].into());
                    roots.push(ri.clone());
                    report = Some(ri);
                }
            }
            let items = mono::collect(tcx, roots);
            for f in &items.fns {
                gen.gen_instance(f);
            }
            for g in &items.drop_glues {
                gen.gen_drop_glue(g);
            }
            let entry = codegen_llvm::entry_point(&mut gen, &mi, report.as_ref());
            if !gen.errors.is_empty() || tcx.diags.has_errors() {
                return Err(gen.errors.clone());
            }
            Ok(gen.finish(&entry))
        }
        BuildKind::Test => {
            for t in &tcx.test_fns {
                if tcx.is_root_def(*t) {
                    let i = Instance::item(*t, ty::empty_substs());
                    roots.push(i.clone());
                    tests.push(i);
                }
            }
            let items = mono::collect(tcx, roots);
            for f in &items.fns {
                gen.gen_instance(f);
            }
            for g in &items.drop_glues {
                gen.gen_drop_glue(g);
            }
            let entry = codegen_llvm::test_entry_point(&mut gen, &tests);
            if !gen.errors.is_empty() || tcx.diags.has_errors() {
                return Err(gen.errors.clone());
            }
            Ok(gen.finish(&entry))
        }
    }
}

/// ジェネリクスを持たない const と comptime ブロックを前もって評価し、誤りを報告する
fn eval_consts(tcx: &Tcx) {
    let mut ds: Vec<ty::DefId> = tcx.mir.keys().copied().collect();
    ds.sort();
    for d in ds {
        if tcx.all_generic_params(d).iter().any(|p| p.kind != ctx::GenericParamKind::Lifetime) {
            continue;
        }
        if tcx.def(d).kind == ctx::DefKind::Const {
            let _ = interp::eval_const_item(tcx, d, &ty::empty_substs());
        }
    }
    let mut subs: Vec<(ty::DefId, u32)> = tcx.mir_sub.keys().copied().collect();
    subs.sort();
    for (d, e) in subs {
        if tcx.mir_sub[&(d, e)].kind != mir::BodyKind::Comptime(e) {
            continue;
        }
        if tcx.all_generic_params(d).iter().any(|p| p.kind != ctx::GenericParamKind::Lifetime) {
            continue;
        }
        let substs = tcx.identity_substs(d);
        let substs = ty::erase_regions_substs(&substs);
        let _ = interp::eval_comptime_block(tcx, d, e, &substs);
    }
}
