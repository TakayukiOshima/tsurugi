//! tsr audit / doc / bindgen / demangle

use crate::project::{analyze, fail, render_diags, t, Flags};
use std::fmt::Write;
use std::process::ExitCode;
use tsr_compiler::ctx::{DefAst, DefKind};
use tsr_compiler::ty::DefId;

/// unsafe の使用箇所の一覧と、依存パッケージの検証（N-S-03, N-S-04）
pub fn audit(f: &Flags) -> ExitCode {
    let (tcx, m) = match analyze(&f.files, false, false, f.accept_signer) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    let (errs, _) = render_diags(&tcx.sm, tcx.diags.take(), false);
    if errs > 0 {
        return ExitCode::from(1);
    }
    let mut rows: Vec<(String, String, bool, String)> = vec![];
    let has_safety_comment = |span: tsr_diag::Span| -> bool {
        let file = tcx.sm.file(span.file);
        let (line, _) = file.line_col(span.lo);
        let lo = line.saturating_sub(4).max(1);
        let hi = (line + 2).min(file.line_starts.len());
        (lo..=hi).any(|l| file.line_text(l).contains("SAFETY:"))
    };
    let mut sites = tcx.unsafe_sites.borrow().clone();
    sites.sort();
    for (d, span) in sites {
        let pkg = &tcx.packages[tcx.def(d).package as usize];
        let file = tcx.sm.file(span.file);
        let (l, c) = file.line_col(span.lo);
        rows.push((pkg.name.clone(), format!("{}:{}:{} (block in {})", file.path, l, c, tcx.def_path(d)), has_safety_comment(span), "block".into()));
    }
    for (i, def) in tcx.defs.iter().enumerate() {
        if !matches!(def.kind, DefKind::Fn | DefKind::AssocFn) {
            continue;
        }
        if let DefAst::Fn(fd) = &def.ast {
            if fd.is_unsafe && fd.abi.is_none() && fd.body.is_some() {
                let pkg = &tcx.packages[def.package as usize];
                let file = tcx.sm.file(def.span.file);
                let (l, c) = file.line_col(def.span.lo);
                rows.push((pkg.name.clone(), format!("{}:{}:{} (unsafe fn {})", file.path, l, c, tcx.def_path(DefId(i as u32))), def.doc.contains("# Safety"), "fn".into()));
            }
        }
    }
    let include_std = f.positional.iter().any(|a| a == "std");
    let mut by_pkg: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    println!("{}", t("audit-header", &[]));
    for (pkg, loc, ok, _kind) in &rows {
        let e = by_pkg.entry(pkg.clone()).or_default();
        e.0 += 1;
        if *ok {
            e.1 += 1;
        }
        if pkg != "std" || include_std {
            println!("  [{}] {} {}", pkg, loc, if *ok { "" } else { "(no SAFETY comment)" });
        }
    }
    println!();
    for (pkg, (n, ok)) in &by_pkg {
        println!("{}", t("audit-summary", &[("pkg", pkg.clone()), ("count", n.to_string()), ("documented", ok.to_string())]));
    }
    if let Some(m) = &m {
        let lock = crate::manifest::read_lock(&m.dir);
        if !lock.is_empty() {
            println!();
            println!("{}", t("audit-deps", &[]));
            for e in lock {
                let sig = match &e.signer {
                    Some(s) => format!("signed by {}…", &s[..16.min(s.len())]),
                    None => "local path (unsigned)".into(),
                };
                println!("  {} {}  sha256:{}…  {}", e.name, e.version, &e.sha256[..16.min(e.sha256.len())], sig);
            }
        }
    }
    ExitCode::SUCCESS
}

/// 公開項目のドキュメントを Markdown で出力する
pub fn doc(f: &Flags) -> ExitCode {
    let (tcx, m) = match analyze(&f.files, false, false, f.accept_signer) {
        Ok(x) => x,
        Err(e) => return fail(&e),
    };
    render_diags(&tcx.sm, tcx.diags.take(), false);
    let include_std = f.positional.iter().any(|a| a == "std");
    let mut by_pkg: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>> = Default::default();
    for (i, def) in tcx.defs.iter().enumerate() {
        let d = DefId(i as u32);
        let pkg = &tcx.packages[def.package as usize];
        if !(pkg.is_user || (include_std && pkg.is_std)) || !def.is_pub || def.pkg_only {
            continue;
        }
        if matches!(def.kind, DefKind::Mod | DefKind::Impl | DefKind::Variant | DefKind::AssocTy) {
            continue;
        }
        // 関数本体の中の項目（§3.1）は文書にしない
        if tcx.mods.get(&def.module).map(|m| m.block).unwrap_or(false) {
            continue;
        }
        if def.name.starts_with('_') || (!def.span.is_dummy() && tcx.sm.file(def.span.file).path.starts_with("<derive")) {
            continue;
        }
        let module = tcx.mods[&def.module].path.join(".");
        let sig = match &def.ast {
            DefAst::Fn(fd) => {
                let s = tcx.sm.snippet(fd.span);
                let s = match s.find('{') {
                    Some(i) => &s[..i],
                    None => s,
                };
                s.trim().to_string()
            }
            DefAst::Struct(_) | DefAst::Enum(_) | DefAst::Trait(_) | DefAst::TypeAlias(_) | DefAst::Const(_) => {
                let full = tcx.sm.file(def.span.file);
                let (l, _) = full.line_col(def.span.lo);
                full.line_text(l).trim().trim_end_matches('{').trim().to_string()
            }
            _ => continue,
        };
        let entry = by_pkg.entry(pkg.name.clone()).or_default().entry(module).or_default();
        let _ = writeln!(entry, "### `{}`\n\n```tsurugi\n{}\n```\n", tcx.def_name(d), sig);
        if !def.doc.is_empty() {
            let _ = writeln!(entry, "{}\n", crate::doctest::strip_hidden(def.doc.trim()).trim_end());
        }
    }
    let out_dir = match &m {
        Some(m) => m.dir.join("target/doc"),
        None => std::path::PathBuf::from("target/doc"),
    };
    let _ = std::fs::create_dir_all(&out_dir);
    for (pkg, mods) in by_pkg {
        let mut s = format!("# パッケージ `{}`\n\n", pkg);
        for (module, body) in mods {
            let _ = writeln!(s, "## モジュール `{}`\n\n{}", module, body);
        }
        let p = out_dir.join(format!("{}.md", pkg));
        let _ = std::fs::write(&p, s);
        println!("{}", t("driver-doc-written", &[("path", p.display().to_string())]));
    }
    ExitCode::SUCCESS
}

fn c_type(s: &str) -> Option<String> {
    let s = s.trim().replace("const ", "").replace("struct ", "");
    let s = s.trim();
    let ptr = s.matches('*').count();
    let base = s.trim_end_matches(|c| c == '*' || c == ' ').trim();
    let b = match base {
        "void" if ptr == 0 => return Some("()".into()),
        "void" => "u8",
        "char" | "signed char" => "i8",
        "unsigned char" | "uint8_t" | "bool" | "_Bool" => "u8",
        "short" | "int16_t" => "i16",
        "unsigned short" | "uint16_t" => "u16",
        "int" | "int32_t" => "i32",
        "unsigned" | "unsigned int" | "uint32_t" => "u32",
        "long" | "long long" | "int64_t" | "ssize_t" | "ptrdiff_t" | "intptr_t" => "i64",
        "unsigned long" | "unsigned long long" | "uint64_t" | "size_t" | "uintptr_t" => "u64",
        "float" => "f32",
        "double" => "f64",
        _ => return None,
    };
    let mut t = b.to_string();
    for _ in 0..ptr {
        t = format!("*mut {}", t);
    }
    if base == "size_t" && ptr == 0 {
        t = "usize".into();
    }
    Some(t)
}

/// C ヘッダから extern 宣言を生成する（T-09）。v0.1 は関数宣言と基本型のみ
pub fn bindgen(f: &Flags) -> ExitCode {
    let Some(path) = f.positional.first() else { return fail("usage: tsr bindgen <header.h>") };
    let Ok(src) = std::fs::read_to_string(path) else { return fail(&format!("cannot read {}", path)) };
    // コメント・プリプロセッサ行を除き、; で区切る
    let mut clean = String::new();
    let mut in_block = false;
    for line in src.lines() {
        let mut l = line.to_string();
        if in_block {
            match l.find("*/") {
                Some(i) => {
                    l = l[i + 2..].to_string();
                    in_block = false;
                }
                None => continue,
            }
        }
        if let Some(i) = l.find("/*") {
            match l[i..].find("*/") {
                Some(j) => l = format!("{}{}", &l[..i], &l[i + j + 2..]),
                None => {
                    l = l[..i].to_string();
                    in_block = true;
                }
            }
        }
        if let Some(i) = l.find("//") {
            l = l[..i].to_string();
        }
        if l.trim_start().starts_with('#') {
            continue;
        }
        clean.push_str(&l);
        clean.push(' ');
    }
    let mut out = format!("// {} から tsr bindgen で生成\nextern \"C\" {{\n", path);
    let mut skipped = 0;
    for decl in clean.split(';') {
        let d = decl.trim().trim_start_matches("extern ").trim();
        if d.is_empty() || d.starts_with("typedef") || !d.contains('(') || d.contains('{') {
            continue;
        }
        let Some(lp) = d.find('(') else { continue };
        let Some(rp) = d.rfind(')') else { continue };
        let head = d[..lp].trim();
        let name_start = head.rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map(|i| i + 1).unwrap_or(0);
        let name = &head[name_start..];
        let ret = &head[..name_start];
        let Some(rt) = c_type(ret) else {
            skipped += 1;
            continue;
        };
        let mut params = vec![];
        let mut ok = true;
        let mut variadic = false;
        for (i, p) in d[lp + 1..rp].split(',').enumerate() {
            let p = p.trim();
            if p.is_empty() || p == "void" {
                continue;
            }
            if p == "..." {
                variadic = true;
                continue;
            }
            let pn_start = p.rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map(|i| i + 1).unwrap_or(0);
            let (ty, pname) = if pn_start > 0 && c_type(&p[..pn_start]).is_some() { (&p[..pn_start], &p[pn_start..]) } else { (p, "") };
            match c_type(ty) {
                Some(t) => params.push(format!("{}: {}", if pname.is_empty() { format!("a{}", i) } else { pname.to_string() }, t)),
                None => ok = false,
            }
        }
        if !ok || name.is_empty() {
            skipped += 1;
            continue;
        }
        if variadic {
            params.push("...".into());
        }
        let ret = if rt == "()" { String::new() } else { format!(" -> {}", rt) };
        let _ = writeln!(out, "    pub fn {}({}){}", name, params.join(", "), ret);
    }
    out.push_str("}\n");
    print!("{}", out);
    if skipped > 0 {
        eprintln!("note: {} declaration(s) skipped (unsupported types)", skipped);
    }
    ExitCode::SUCCESS
}

pub fn demangle(s: &str) -> String {
    let s = s.trim_start_matches('@').trim_matches('"');
    let Some(rest) = s.strip_prefix("_T") else { return s.to_string() };
    let base = rest.split('$').next().unwrap_or(rest);
    if rest.contains("$closure") {
        return format!("{}::{{closure}}", base);
    }
    base.to_string()
}
