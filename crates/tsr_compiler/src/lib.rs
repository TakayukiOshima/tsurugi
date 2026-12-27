//! Tsurugi コンパイラ本体：名前解決 → 型検査 → MIR → 借用検査 → 単相化 → コード生成
pub mod appmanifest;
pub mod cfg;
pub mod collect;
pub mod alloc_hook;
pub mod incr;
pub mod frontcache;
pub mod coroutine;
pub mod testgen;
pub mod debuginfo;
pub mod dwarf_clif;
pub mod ctx;
pub mod derive;
pub mod dynobj;
pub mod fmtspec;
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
pub mod cabi;
pub mod resolve;
pub mod ty;
pub mod typeck;
pub mod verify_ir;

use ctx::{Options, Tcx};
use std::rc::Rc;
use tsr_diag::SourceMap;

/// フロントエンド（名前解決〜型検査）を実行する
pub fn analyze(sm: SourceMap, opts: Options, pkgs: Vec<resolve::SourcePackage>) -> Tcx {
    // --timings：段階ごとの時間
    let tm = opts.timings;
    let mut t0 = std::time::Instant::now();
    let mut ph = |name: &str| {
        if tm {
            eprintln!("  {}: {:?}", name, t0.elapsed());
        }
        t0 = std::time::Instant::now();
    };
    let mut tcx = Tcx::new(sm, opts);
    tcx.load_packages(pkgs);
    ph("load");
    tcx.collect_signatures();
    ph("collect signatures");
    lower::lower_all(&mut tcx);
    ph("lower");
    // 増分コンパイル（§15.4.1）：本体が前回と同じ関数は、型検査と MIR の構築を省く
    let mut front = frontcache::FrontCache::open(&tcx);
    typeck::typeck_all(&mut tcx, front.as_mut());
    ph("typeck");
    if !tcx.diags.has_errors() {
        mir_build::build_all(&mut tcx, front.as_mut());
        ph("build MIR");
        borrowck::borrowck_all(&mut tcx, front.as_mut());
        ph("borrow check");
    }
    if let Some(c) = &mut front {
        // 誤りがなければ今回作った本体を保存する。誤りがあっても、前回から使い回した本体は正しいので残す
        if !tcx.diags.has_errors() {
            c.finish(&tcx);
        }
        c.save();
        if tm {
            eprintln!("incremental: typeck+MIR {} reused, {} built", c.hits, c.misses);
        }
    }
    if !tcx.diags.has_errors() {
        check_package_layers(&tcx);
    }
    if !tcx.diags.has_errors() {
        alloc_hook::apply(&mut tcx);
    }
    if !tcx.diags.has_errors() {
        coroutine::transform_all(&mut tcx);
    }
    if !tcx.diags.has_errors() {
        eval_consts(&tcx);
    }
    ph("coroutines, consts");
    tcx
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildKind {
    Bin,
    Test,
    /// フリースタンディング：`@export` の関数を入口とし、ランタイムも main も持たない（LR-01）
    Freestanding,
}

/// alloc 層のモジュール（ヒープを使う。std = "core" では使えない。§13.1、LR-07）
const ALLOC_MODULES: &[&str] = &["vec", "string", "boxed", "rc", "collections", "error"];
/// std 層のモジュール（OS を使う。std = "core"・"alloc" では使えない。§13.1）
const OS_MODULES: &[&str] = &["fs", "net", "process", "env", "sys", "time", "io", "panic", "thread", "sync", "task"];

/// 標準ライブラリの項目が属する層（core 層なら None）と、そのモジュールの名前
pub fn std_layer_of(tcx: &Tcx, d: ty::DefId) -> Option<(ctx::StdLayer, String)> {
    let def = tcx.def(d);
    let path = &tcx.mods.get(&def.module)?.path;
    if path.first().map(|s| s.as_str()) != Some("std") {
        return None;
    }
    // パニックの入口は、core 層では @panic_handler に置き換わる
    if tcx.is_lang(d, "panic_impl") {
        return None;
    }
    // 出力は OS を使う
    if tcx.is_lang(d, "fmt_print") {
        return Some((ctx::StdLayer::Full, "std.fmt".into()));
    }
    // 書式化は String に書き込むためヒープを使う
    for l in ["fmt_new", "fmt_finish", "panic_fmt"] {
        if tcx.is_lang(d, l) {
            return Some((ctx::StdLayer::Alloc, "std.fmt".into()));
        }
    }
    let m = path.get(1)?;
    // ヒープの確保（C の malloc など）は alloc 層（OS のない環境ではランタイムのパッケージが用意する。§12.2a）
    if m == "sys" && ["malloc", "free", "realloc", "calloc", "tsr_alloc_failed"].contains(&def.name.as_str()) {
        return Some((ctx::StdLayer::Alloc, "std.sys".into()));
    }
    if ALLOC_MODULES.contains(&m.as_str()) {
        return Some((ctx::StdLayer::Alloc, format!("std.{}", m)));
    }
    if OS_MODULES.contains(&m.as_str()) {
        return Some((ctx::StdLayer::Full, format!("std.{}", m)));
    }
    None
}

/// alloc・std 層の項目なら、そのモジュールの名前（std = "core" では使えない。LR-07）
fn heap_module_of(tcx: &Tcx, d: ty::DefId) -> Option<String> {
    std_layer_of(tcx, d).map(|x| x.1)
}

/// 層の違反の診断（core のパッケージなら E5010、alloc のパッケージなら E5012）
fn layer_error(layer: ctx::StdLayer, name: String, module: &str, span: tsr_diag::Span) -> tsr_diag::Diagnostic {
    let d = if layer == ctx::StdLayer::Core {
        tsr_diag::Diagnostic::error("E5010", "typeck-core-heap-use")
    } else {
        tsr_diag::Diagnostic::error("E5012", "typeck-alloc-os-use")
    };
    d.arg("name", name).arg("module", module).span(span)
}

/// パッケージごとの層の検査（§12.2 `package.std`）：`std = "core"`・`"alloc"` のパッケージの関数の本体が、
/// 上の層の標準ライブラリの関数を直接呼ぶ（値として参照する）こと、公開する関数のシグネチャと型のフィールドが
/// 上の層の型を使うことを拒否する。ジェネリクスの型引数を通した呼出し（利用者の型のトレイト実装など）は
/// 呼び出す側の層で決まるので、ここでは見ない。実行ファイルでは、さらに単相化の後に推移的に調べる
/// （check_core_layer）。テスト（tsr test）はホストで動かすので検査しない（§11.6c）
pub fn check_package_layers(tcx: &Tcx) {
    use mir::{BodyKind, ConstKind, Operand, Rvalue, StmtKind, TermKind};
    if tcx.opts.test_mode {
        return;
    }
    let layer_of_def = |d: ty::DefId| -> Option<ctx::StdLayer> {
        let p = tcx.packages.get(tcx.def(d).package as usize)?;
        (!p.is_std && p.layer < ctx::StdLayer::Full).then_some(p.layer)
    };
    let mut reported = std::collections::HashSet::new();
    let mut check = |owner: ty::DefId, target: ty::DefId, name: &dyn Fn() -> String, span: tsr_diag::Span| {
        let Some(l) = layer_of_def(owner) else { return };
        if let Some((tl, m)) = std_layer_of(tcx, target) {
            if tl > l && reported.insert((owner, target)) {
                tcx.diags.emit(layer_error(l, name(), &m, span));
            }
        }
    };
    // 関数の本体
    let mut bodies: Vec<(ty::DefId, Rc<mir::Body>)> = tcx.mir.iter().map(|(d, b)| (*d, b.clone())).collect();
    bodies.extend(tcx.mir_sub.iter().map(|((d, _), b)| (*d, b.clone())));
    bodies.sort_by_key(|(d, b)| (*d, b.span.lo));
    for (owner, body) in bodies {
        if layer_of_def(owner).is_none() || matches!(body.kind, BodyKind::Comptime(_)) {
            continue;
        }
        // const・static の初期化式はコンパイル時に評価する
        if matches!(tcx.def(owner).kind, ctx::DefKind::Const | ctx::DefKind::Static) {
            continue;
        }
        let mut op = |o: &Operand, span: tsr_diag::Span| {
            if let Operand::Const(c) = o {
                if let ConstKind::FnDef(d, _) = &c.kind {
                    check(owner, *d, &|| tcx.def_path(*d), span);
                }
            }
        };
        for b in &body.blocks {
            for st in &b.stmts {
                if let StmtKind::Assign(_, rv) = &st.kind {
                    match rv {
                        Rvalue::Use(o) | Rvalue::UnOp(_, o) | Rvalue::Cast(_, o, _) | Rvalue::Repeat(o, _) => op(o, st.span),
                        Rvalue::Aggregate(_, os) => os.iter().for_each(|o| op(o, st.span)),
                        _ => {}
                    }
                }
            }
            if let Some(t) = &b.term {
                if let TermKind::Call { func, args, .. } = &t.kind {
                    op(func, t.span);
                    args.iter().for_each(|o| op(o, t.span));
                }
            }
        }
    }
    // シグネチャと型のフィールド
    let uses = |t: &ty::Ty, out: &mut Vec<ty::DefId>| {
        t.walk(&mut |t| {
            if let ty::TyKind::Adt(a, _) = t.kind() {
                out.push(*a);
            }
        })
    };
    for i in 0..tcx.defs.len() as u32 {
        let d = ty::DefId(i);
        if layer_of_def(d).is_none() {
            continue;
        }
        let def = tcx.def(d);
        let mut adts = vec![];
        match def.kind {
            ctx::DefKind::Fn | ctx::DefKind::AssocFn if matches!(def.ast, ctx::DefAst::Fn(_)) => {
                let sig = tcx.fn_sig(d);
                for t in sig.inputs.iter().chain(std::iter::once(&sig.output)) {
                    uses(t, &mut adts);
                }
            }
            ctx::DefKind::Struct | ctx::DefKind::Enum if tcx.adts.contains_key(&d) => {
                for v in &tcx.adt(d).variants {
                    for f in &v.fields {
                        uses(&f.ty, &mut adts);
                    }
                }
            }
            _ => continue,
        }
        for a in adts {
            check(d, a, &|| tcx.def_path(a), def.span);
        }
    }
}

/// 実行ファイルの層の検査：`std = "core"`（ヒープも OS も使わない）・`"alloc"`（OS を使わない）の実行ファイルで、
/// 上の層の関数の呼出しをコンパイル時に拒否する（LR-07、FR-06、§12.2）。単相化した後の呼出しを推移的に調べるので、
/// 依存パッケージやトレイトの実装を通した呼出しも見つかる。上の層の関数の中の呼出しは、その関数の呼出しを
/// 報告するので重ねて報告しない
pub fn check_core_layer(tcx: &Tcx, items: &mono::MonoItems) {
    check_root_layer(tcx, items, ctx::StdLayer::Core)
}

pub fn check_root_layer(tcx: &Tcx, items: &mono::MonoItems, layer: ctx::StdLayer) {
    use mir::{ConstKind, Operand, TermKind};
    // 呼び出す側の層。標準ライブラリのパニックの入口（OS の上ではメッセージを出力する）は std 層とみなす
    let module_layer = |d: ty::DefId| -> ctx::StdLayer {
        if tcx.is_lang(d, "panic_impl") && tcx.packages.get(tcx.def(d).package as usize).map(|p| p.is_std).unwrap_or(false) {
            return ctx::StdLayer::Full;
        }
        std_layer_of(tcx, d).map(|x| x.0).unwrap_or(ctx::StdLayer::Core)
    };
    let mut reported = std::collections::HashSet::new();
    for inst in &items.fns {
        let mono::InstKind::Item(caller) = inst.kind else { continue };
        if module_layer(caller) > layer {
            continue;
        }
        let Some(body) = tcx.instance_mir(inst) else { continue };
        for b in &body.blocks {
            let Some(t) = &b.term else { continue };
            let TermKind::Call { func: Operand::Const(c), .. } = &t.kind else { continue };
            let ConstKind::FnDef(d, _) = &c.kind else { continue };
            if let Some((l, m)) = std_layer_of(tcx, *d) {
                if l > layer && reported.insert((caller, *d)) {
                    tcx.diags.emit(layer_error(layer, tcx.def_path(*d), &m, t.span));
                }
            }
        }
    }
}

/// 根のパッケージの `package.std`
pub fn root_layer(tcx: &Tcx) -> ctx::StdLayer {
    tcx.packages.iter().rev().find(|p| p.is_user).map(|p| p.layer).unwrap_or_default()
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
            if root_layer(tcx) < ctx::StdLayer::Full {
                check_root_layer(tcx, &items, root_layer(tcx));
                if tcx.diags.has_errors() {
                    return Err(vec![]);
                }
            }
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
        BuildKind::Freestanding => {
            // 入口：利用者パッケージの @export 関数（アセンブリやブートローダから呼ばれる）
            let mut ds: Vec<ty::DefId> = (0..tcx.defs.len() as u32).map(ty::DefId).filter(|d| {
                let def = tcx.def(*d);
                matches!(def.kind, ctx::DefKind::Fn) && def.has_attr("export") && tcx.is_user_def(*d)
            }).collect();
            ds.sort();
            for d in ds {
                roots.push(Instance::item(d, ty::empty_substs()));
            }
            // std 層を使うフリースタンディングのプログラム（OS の上のランタイムを利用者が用意する）は main を持てる。
            // 入口（@export の _start など）から C の名前 tsr_main で呼ぶ
            let mut main_inst = None;
            if !tcx.opts.core_only {
                if let Some(m) = find_main(tcx) {
                    let mi = Instance::item(m, ty::empty_substs());
                    roots.push(mi.clone());
                    main_inst = Some(mi);
                }
            }
            if tcx.lang("panic_impl").map(|p| !tcx.is_user_def(p)).unwrap_or(true) {
                tcx.diags.emit(tsr_diag::Diagnostic::error("E5011", "typeck-core-no-panic-handler"));
                return Err(vec![]);
            }
            let items = mono::collect(tcx, roots);
            if tcx.opts.core_only {
                check_core_layer(tcx, &items);
            } else if root_layer(tcx) < ctx::StdLayer::Full {
                check_root_layer(tcx, &items, root_layer(tcx));
            }
            if tcx.diags.has_errors() {
                return Err(vec![]);
            }
            for f in &items.fns {
                gen.gen_instance(f);
            }
            for g in &items.drop_glues {
                gen.gen_drop_glue(g);
            }
            let mut entry = codegen_llvm::freestanding_support(&mut gen);
            if let Some(mi) = &main_inst {
                entry.push_str(&codegen_llvm::freestanding_main(&mut gen, mi));
            }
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
        if matches!(tcx.def(d).kind, ctx::DefKind::Const | ctx::DefKind::Static) {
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
