//! @derive の展開（基本設計書 8.3）
//!
//! @derive(T) は「トレイト T を実装する impl」を宣言する意味とする。v0.1 では、
//! 型情報をたどってフィールドごとの処理を展開する部分をコンパイラが Tsurugi の
//! ソースとして生成し、通常のコードと同じく型検査・借用検査に通す。

use crate::ctx::Tcx;
use std::fmt::Write;
use tsr_diag::Diagnostic;
use tsr_syntax::ast::{self, AttrArg, ItemKind, VariantData};

const SUPPORTED: &[&str] = &["Debug", "Clone", "Copy", "Eq", "Ord", "Default", "Hash"];

/// 列挙型のバリアントの属性を検査する（§8.8）：`@default` は `@derive(Default)` の列挙型のデータのないバリアントに1つだけ
fn check_variant_attrs(tcx: &Tcx, item: &ast::Item) -> Option<String> {
    let ItemKind::Enum(e) = &item.kind else { return None };
    let derives_default = item.attr("derive").is_some_and(|a| a.args.iter().any(|x| matches!(x, AttrArg::Ident(t) if t.name == "Default")));
    let mut chosen: Option<&ast::Variant> = None;
    let mut ok = true;
    for v in &e.variants {
        for a in &v.attrs {
            if a.name.name != "default" {
                tcx.emit(Diagnostic::warning("W0006", "resolve-unknown-attr").arg("name", &a.name.name).span(a.name.span));
                continue;
            }
            if !derives_default {
                tcx.emit(Diagnostic::error("E2051", "typeck-default-attr-unused").span(a.span));
                ok = false;
            } else if !matches!(v.data, VariantData::Unit) {
                tcx.emit(Diagnostic::error("E2051", "typeck-derive-default-not-unit").arg("name", &v.name.name).span(a.span));
                ok = false;
            } else if chosen.is_some() {
                tcx.emit(Diagnostic::error("E2051", "typeck-derive-default-many").span(a.span));
                ok = false;
            } else {
                chosen = Some(v);
            }
        }
    }
    if !derives_default || !ok {
        return None;
    }
    if chosen.is_none() {
        let sp = item.attr("derive").and_then(|a| a.args.iter().find_map(|x| match x {
            AttrArg::Ident(t) if t.name == "Default" => Some(t.span),
            _ => None,
        }));
        if let Some(sp) = sp {
            tcx.emit(Diagnostic::error("E2051", "typeck-derive-default-no-variant").arg("name", &e.name.name).span(sp).note("typeck-derive-default-no-variant.note"));
        }
    }
    chosen.map(|v| v.name.name.clone())
}

pub fn expand_derives(tcx: &Tcx, items: &[ast::Item], _file: u32) -> String {
    let mut out = String::new();
    for item in items {
        let default_variant = check_variant_attrs(tcx, item);
        let Some(attr) = item.attr("derive") else { continue };
        let (name, generics, shape) = match &item.kind {
            ItemKind::Struct(s) if s.is_union => (s.name.name.clone(), &s.generics, Shape::Union),
            ItemKind::Struct(s) => (s.name.name.clone(), &s.generics, Shape::Struct(&s.data)),
            ItemKind::Enum(e) => (e.name.name.clone(), &e.generics, Shape::Enum(&e.variants)),
            _ => {
                tcx.emit(Diagnostic::error("E2050", "typeck-derive-bad-item").span(attr.span));
                continue;
            }
        };
        for a in &attr.args {
            let AttrArg::Ident(tr) = a else { continue };
            if !SUPPORTED.contains(&tr.name.as_str()) {
                tcx.emit(
                    Diagnostic::error("E2051", "typeck-derive-unknown")
                        .arg("name", &tr.name)
                        .arg("list", SUPPORTED.join(", "))
                        .span(tr.span),
                );
                continue;
            }
            // 共用体（§3.4a）はどのフィールドが有効か分からないので、Copy と Clone（コピーで複製する）だけを導出できる
            if matches!(shape, Shape::Union) && !matches!(tr.name.as_str(), "Copy" | "Clone") {
                tcx.emit(Diagnostic::error("E2051", "typeck-derive-union").arg("name", &tr.name).span(tr.span));
                continue;
            }
            // 列挙型の Default は `@default` を付けたバリアント（なければ導出しない。上で報告済み）
            if tr.name == "Default" && matches!(shape, Shape::Enum(_)) {
                let Some(v) = &default_variant else { continue };
                let path = trait_path("Default");
                let (params, args) = generic_text(tcx, generics, &path);
                let _ = writeln!(out, "impl{} {} for {}{} {{", params, path, name, args);
                let _ = writeln!(out, "    fn default() -> Self {{\n        {}.{}\n    }}", name, v);
                out.push_str("}\n");
                continue;
            }
            let path = trait_path(&tr.name);
            let bound = if matches!(shape, Shape::Union) { trait_path("Copy") } else { path.clone() };
            let (params, args) = generic_text(tcx, generics, &bound);
            let _ = writeln!(out, "impl{} {} for {}{} {{", params, path, name, args);
            out.push_str(&body(&tr.name, &name, &shape));
            out.push_str("}\n");
        }
    }
    out
}

enum Shape<'a> {
    Struct(&'a VariantData),
    Union,
    Enum(&'a [ast::Variant]),
}

fn trait_path(n: &str) -> String {
    match n {
        "Debug" => "std.fmt.Debug".into(),
        "Clone" => "std.clone.Clone".into(),
        "Copy" => "std.marker.Copy".into(),
        "Eq" => "std.cmp.Eq".into(),
        "Ord" => "std.cmp.Ord".into(),
        "Default" => "std.default.Default".into(),
        "Hash" => "std.hash.Hash".into(),
        _ => n.into(),
    }
}

fn generic_text(tcx: &Tcx, g: &ast::Generics, bound: &str) -> (String, String) {
    if g.params.is_empty() {
        return (String::new(), String::new());
    }
    let mut params = vec![];
    let mut args = vec![];
    for p in &g.params {
        match &p.kind {
            ast::GenericParamKind::Lifetime => {
                params.push(format!("'{}", p.name.name));
                args.push(format!("'{}", p.name.name));
            }
            ast::GenericParamKind::Type { bounds, .. } => {
                let mut bs: Vec<String> = bounds.iter().map(|b| tcx.sm.snippet(b.span).to_string()).collect();
                bs.push(bound.to_string());
                params.push(format!("{}: {}", p.name.name, bs.join(" + ")));
                args.push(p.name.name.clone());
            }
            ast::GenericParamKind::Const { ty } => {
                params.push(format!("comptime {}: {}", p.name.name, tcx.sm.snippet(ty.span)));
                args.push(p.name.name.clone());
            }
        }
    }
    (format!("[{}]", params.join(", ")), format!("[{}]", args.join(", ")))
}

fn fields_of(d: &VariantData) -> Vec<String> {
    match d {
        VariantData::Unit => vec![],
        VariantData::Tuple(f) | VariantData::Named(f) => f.iter().map(|f| f.name.name.clone()).collect(),
    }
}

/// enum のバリアントを束縛するパターン（束縛名 prefix0, prefix1 ...）
fn variant_pat(ty: &str, v: &ast::Variant, prefix: &str) -> (String, Vec<String>) {
    match &v.data {
        VariantData::Unit => (format!("{}.{}", ty, v.name.name), vec![]),
        VariantData::Tuple(f) => {
            let names: Vec<String> = (0..f.len()).map(|i| format!("{}{}", prefix, i)).collect();
            (format!("{}.{}({})", ty, v.name.name, names.join(", ")), names)
        }
        VariantData::Named(f) => {
            let names: Vec<String> = (0..f.len()).map(|i| format!("{}{}", prefix, i)).collect();
            let binds: Vec<String> = f.iter().zip(&names).map(|(f, n)| format!("{}: {}", f.name.name, n)).collect();
            (format!("{}.{} {{ {} }}", ty, v.name.name, binds.join(", ")), names)
        }
    }
}

fn body(tr: &str, ty: &str, shape: &Shape) -> String {
    let mut s = String::new();
    match (tr, shape) {
        ("Copy", _) => {}
        ("Clone", Shape::Union) => {
            s.push_str("    fn clone(&self) -> Self { *self }\n");
        }
        (_, Shape::Union) => {}
        ("Debug", Shape::Struct(d)) => {
            s.push_str("    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {\n");
            match d {
                VariantData::Unit => {
                    let _ = writeln!(s, "        f.write_str(\"{}\")", ty);
                }
                VariantData::Tuple(fs) => {
                    let _ = writeln!(s, "        f.write_str(\"{}(\")?", ty);
                    for i in 0..fs.len() {
                        if i > 0 {
                            s.push_str("        f.write_str(\", \")?\n");
                        }
                        let _ = writeln!(s, "        std.fmt.Debug.fmt(&self.{}, f)?", i);
                    }
                    s.push_str("        f.write_str(\")\")\n");
                }
                // フィールドのない `struct S {}` は名前だけ（Rust と同じ）
                VariantData::Named(fs) if fs.is_empty() => {
                    let _ = writeln!(s, "        f.write_str(\"{}\")", ty);
                }
                VariantData::Named(fs) => {
                    let _ = writeln!(s, "        f.write_str(\"{} {{ \")?", ty);
                    for (i, fd) in fs.iter().enumerate() {
                        if i > 0 {
                            s.push_str("        f.write_str(\", \")?\n");
                        }
                        let _ = writeln!(s, "        f.write_str(\"{}: \")?", fd.name.name);
                        let _ = writeln!(s, "        std.fmt.Debug.fmt(&self.{}, f)?", fd.name.name);
                    }
                    s.push_str("        f.write_str(\" }\")\n");
                }
            }
            s.push_str("    }\n");
        }
        ("Debug", Shape::Enum(vs)) => {
            s.push_str("    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {\n        match self {\n");
            for v in vs.iter() {
                let (pat, names) = variant_pat(ty, v, "x");
                let _ = writeln!(s, "            {} => {{", pat);
                match &v.data {
                    VariantData::Unit => {
                        let _ = writeln!(s, "                f.write_str(\"{}\")", v.name.name);
                    }
                    VariantData::Tuple(_) => {
                        let _ = writeln!(s, "                f.write_str(\"{}(\")?", v.name.name);
                        for (i, n) in names.iter().enumerate() {
                            if i > 0 {
                                s.push_str("                f.write_str(\", \")?\n");
                            }
                            let _ = writeln!(s, "                std.fmt.Debug.fmt({}, f)?", n);
                        }
                        s.push_str("                f.write_str(\")\")\n");
                    }
                    VariantData::Named(fs) if fs.is_empty() => {
                        let _ = writeln!(s, "                f.write_str(\"{}\")", v.name.name);
                    }
                    VariantData::Named(fs) => {
                        let _ = writeln!(s, "                f.write_str(\"{} {{ \")?", v.name.name);
                        for (i, (fd, n)) in fs.iter().zip(&names).enumerate() {
                            if i > 0 {
                                s.push_str("                f.write_str(\", \")?\n");
                            }
                            let _ = writeln!(s, "                f.write_str(\"{}: \")?", fd.name.name);
                            let _ = writeln!(s, "                std.fmt.Debug.fmt({}, f)?", n);
                        }
                        s.push_str("                f.write_str(\" }\")\n");
                    }
                }
                s.push_str("            }\n");
            }
            s.push_str("        }\n    }\n");
        }
        ("Clone", Shape::Struct(d)) => {
            s.push_str("    fn clone(&self) -> Self {\n");
            match d {
                VariantData::Unit => {
                    let _ = writeln!(s, "        {}", ty);
                }
                VariantData::Tuple(fs) => {
                    let parts: Vec<String> = (0..fs.len()).map(|i| format!("std.clone.Clone.clone(&self.{})", i)).collect();
                    let _ = writeln!(s, "        {}({})", ty, parts.join(", "));
                }
                VariantData::Named(fs) => {
                    let parts: Vec<String> = fs
                        .iter()
                        .map(|f| format!("{}: std.clone.Clone.clone(&self.{})", f.name.name, f.name.name))
                        .collect();
                    let _ = writeln!(s, "        {} {{ {} }}", ty, parts.join(", "));
                }
            }
            s.push_str("    }\n");
        }
        ("Clone", Shape::Enum(vs)) => {
            s.push_str("    fn clone(&self) -> Self {\n        match self {\n");
            for v in vs.iter() {
                let (pat, names) = variant_pat(ty, v, "x");
                let cloned: Vec<String> = names.iter().map(|n| format!("std.clone.Clone.clone({})", n)).collect();
                let rebuilt = match &v.data {
                    VariantData::Unit => format!("{}.{}", ty, v.name.name),
                    VariantData::Tuple(_) => format!("{}.{}({})", ty, v.name.name, cloned.join(", ")),
                    VariantData::Named(fs) => {
                        let parts: Vec<String> =
                            fs.iter().zip(&cloned).map(|(f, c)| format!("{}: {}", f.name.name, c)).collect();
                        format!("{}.{} {{ {} }}", ty, v.name.name, parts.join(", "))
                    }
                };
                let _ = writeln!(s, "            {} => {}", pat, rebuilt);
            }
            s.push_str("        }\n    }\n");
        }
        ("Eq", Shape::Struct(d)) => {
            s.push_str("    fn eq(&self, other: &Self) -> bool {\n");
            let fs = fields_of(d);
            if fs.is_empty() {
                s.push_str("        true\n");
            } else {
                let parts: Vec<String> =
                    fs.iter().map(|f| format!("std.cmp.Eq.eq(&self.{}, &other.{})", f, f)).collect();
                let _ = writeln!(s, "        {}", parts.join(" && "));
            }
            s.push_str("    }\n");
        }
        ("Eq", Shape::Enum(vs)) => {
            s.push_str("    fn eq(&self, other: &Self) -> bool {\n        match (self, other) {\n");
            for v in vs.iter() {
                let (pa, na) = variant_pat(ty, v, "a");
                let (pb, nb) = variant_pat(ty, v, "b");
                let cond = if na.is_empty() {
                    "true".to_string()
                } else {
                    na.iter().zip(&nb).map(|(a, b)| format!("std.cmp.Eq.eq({}, {})", a, b)).collect::<Vec<_>>().join(" && ")
                };
                let _ = writeln!(s, "            ({}, {}) => {}", pa, pb, cond);
            }
            if vs.len() > 1 {
                s.push_str("            _ => false\n");
            }
            s.push_str("        }\n    }\n");
        }
        ("Ord", Shape::Struct(d)) => {
            s.push_str("    fn cmp(&self, other: &Self) -> std.cmp.Ordering {\n");
            for f in fields_of(d) {
                let _ = writeln!(
                    s,
                    "        let c = std.cmp.Ord.cmp(&self.{}, &other.{})\n        if c != std.cmp.Ordering.Equal {{ return c }}",
                    f, f
                );
            }
            s.push_str("        std.cmp.Ordering.Equal\n    }\n");
        }
        ("Ord", Shape::Enum(vs)) => {
            s.push_str("    fn cmp(&self, other: &Self) -> std.cmp.Ordering {\n");
            // 判別値を明示した列挙型（§3.4.1）は判別値の順、それ以外は宣言の順に並べる
            let keys: Vec<i64> = match ast::enum_discriminants(vs) {
                Ok(ds) if vs.iter().any(|v| v.discr.is_some()) => ds,
                _ => (0..vs.len() as i64).collect(),
            };
            s.push_str("        let ia: i64 = match self {\n");
            for (v, k) in vs.iter().zip(&keys) {
                let _ = writeln!(s, "            {} => {}", rest_pat(ty, v), i64_lit(*k));
            }
            s.push_str("        }\n        let ib: i64 = match other {\n");
            for (v, k) in vs.iter().zip(&keys) {
                let _ = writeln!(s, "            {} => {}", rest_pat(ty, v), i64_lit(*k));
            }
            s.push_str("        }\n        if ia != ib { return std.cmp.Ord.cmp(&ia, &ib) }\n        match (self, other) {\n");
            for v in vs.iter() {
                let (pa, na) = variant_pat(ty, v, "a");
                let (pb, nb) = variant_pat(ty, v, "b");
                let _ = writeln!(s, "            ({}, {}) => {{", pa, pb);
                for (a, b) in na.iter().zip(&nb) {
                    let _ = writeln!(
                        s,
                        "                let c = std.cmp.Ord.cmp({}, {})\n                if c != std.cmp.Ordering.Equal {{ return c }}",
                        a, b
                    );
                }
                s.push_str("                std.cmp.Ordering.Equal\n            }\n");
            }
            if vs.len() > 1 {
                s.push_str("            _ => std.cmp.Ordering.Equal\n");
            }
            s.push_str("        }\n    }\n");
        }
        ("Default", Shape::Struct(d)) => {
            s.push_str("    fn default() -> Self {\n");
            match d {
                VariantData::Unit => {
                    let _ = writeln!(s, "        {}", ty);
                }
                VariantData::Tuple(fs) => {
                    let parts: Vec<String> = fs.iter().map(|_| "std.default.Default.default()".to_string()).collect();
                    let _ = writeln!(s, "        {}({})", ty, parts.join(", "));
                }
                VariantData::Named(fs) => {
                    let parts: Vec<String> =
                        fs.iter().map(|f| format!("{}: std.default.Default.default()", f.name.name)).collect();
                    let _ = writeln!(s, "        {} {{ {} }}", ty, parts.join(", "));
                }
            }
            s.push_str("    }\n");
        }
        ("Hash", Shape::Struct(d)) => {
            s.push_str("    fn hash(&self, h: &mut std.hash.Hasher) {\n");
            for f in fields_of(d) {
                let _ = writeln!(s, "        std.hash.Hash.hash(&self.{}, h)", f);
            }
            s.push_str("    }\n");
        }
        ("Hash", Shape::Enum(vs)) => {
            s.push_str("    fn hash(&self, h: &mut std.hash.Hasher) {\n        match self {\n");
            for (i, v) in vs.iter().enumerate() {
                let (pat, names) = variant_pat(ty, v, "x");
                let _ = writeln!(s, "            {} => {{\n                h.write_u64({})", pat, i);
                for n in names {
                    let _ = writeln!(s, "                std.hash.Hash.hash({}, h)", n);
                }
                s.push_str("            }\n");
            }
            s.push_str("        }\n    }\n");
        }
        _ => {}
    }
    s
}

fn rest_pat(ty: &str, v: &ast::Variant) -> String {
    match &v.data {
        VariantData::Unit => format!("{}.{}", ty, v.name.name),
        VariantData::Tuple(_) => format!("{}.{}(..)", ty, v.name.name),
        VariantData::Named(_) => format!("{}.{} {{ .. }}", ty, v.name.name),
    }
}

/// i64 の値をリテラルの式にする（i64.MIN はリテラルで書けないので式にする）
fn i64_lit(k: i64) -> String {
    if k == i64::MIN {
        "(-9223372036854775807 - 1)".into()
    } else {
        k.to_string()
    }
}
