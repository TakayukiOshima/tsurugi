//! テストの展開（T-09、§15.5.2）：`@property` の関数を、引数をランダムに作って何度も呼ぶ `@test` に展開する。
//!
//! `@property fn name(a: A, b: B) -> R { … }`（`@property(cases = 500)` でケース数）は、
//! 元の関数を `__property_name` に改名し、`@test fn name() { std.testing.forall2(__property_name, "パス", 500) }` を加える。
//! テストのビルド（`tsr test`）の、根のパッケージでだけ行う。

use crate::ctx::Tcx;
use std::rc::Rc;
use tsr_diag::Diagnostic;
use tsr_syntax::ast::{self, AttrArg, ItemKind};

pub fn expand_properties(tcx: &Tcx, items: &mut [ast::Item], modpath: &str) -> String {
    let mut out = String::new();
    for item in items.iter_mut() {
        let Some(attr) = item.attr("property").cloned() else { continue };
        let ItemKind::Fn(f) = &mut item.kind else {
            tcx.emit(Diagnostic::error("E2076", "typeck-property-bad-item").span(attr.span));
            continue;
        };
        let n = f.params.len();
        if !f.generics.params.is_empty() || f.self_param.is_some() || n == 0 || n > 4 || f.is_async {
            tcx.emit(Diagnostic::error("E2076", "typeck-property-bad-signature").arg("name", f.name.name.clone()).span(f.name.span));
            continue;
        }
        let mut cases: u128 = 0;
        for a in &attr.args {
            match a {
                AttrArg::Int(v, _) => cases = *v,
                AttrArg::KeyValue(k, v) if k.name == "cases" => {
                    if let AttrArg::Int(v, _) = &**v {
                        cases = *v
                    }
                }
                _ => {}
            }
        }
        let name = f.name.name.clone();
        let fm = Rc::make_mut(f);
        fm.name.name = format!("__property_{}", name);
        let path = if modpath.is_empty() { name.clone() } else { format!("{}.{}", modpath, name) };
        out.push_str(&format!(
            "@test\nfn {name}() {{ std.testing.forall{n}(__property_{name}, \"{path}\", {cases}u32) }}\n"
        ));
    }
    out
}
