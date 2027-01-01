//! 言語サーバー（T-04）：診断・型表示（hover）・定義ジャンプ・整形。
//! コンパイラと同じ型検査・借用検査を使うため、ビルドとエディタで判定が食い違わない。

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tsr_compiler::ctx::{Options, Res, Tcx};
use tsr_compiler::hir::ExprKind;
use tsr_compiler::resolve::SourcePackage;
use tsr_diag::catalog::{catalog, current_lang};
use tsr_diag::{Diagnostic, Level, SourceMap, Span};

fn read_msg(r: &mut impl BufRead) -> Option<Value> {
    let mut len = 0usize;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let l = line.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some(v) = l.strip_prefix("Content-Length:") {
            len = v.trim().parse().ok()?;
        }
    }
    let mut buf = vec![0; len];
    r.read_exact(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

fn send(v: &Value) {
    let s = v.to_string();
    let mut out = std::io::stdout().lock();
    let _ = write!(out, "Content-Length: {}\r\n\r\n{}", s.len(), s);
    let _ = out.flush();
}

fn uri_to_path(u: &str) -> PathBuf {
    PathBuf::from(u.strip_prefix("file://").unwrap_or(u).replace("%20", " "))
}
fn path_to_uri(p: &str) -> String {
    format!("file://{}", p)
}

struct Analysis {
    tcx: Tcx,
    diags: Vec<Diagnostic>,
}

/// エディタ上の未保存の内容を優先して解析する
fn analyze(path: &Path, docs: &HashMap<PathBuf, String>) -> Analysis {
    let mut sm = SourceMap::default();
    let pre = tsr_diag::Diags::default();
    let mut pkgs = vec![crate::project::load_std(&mut sm, &pre)];
    let read = |p: &Path| docs.get(p).cloned().or_else(|| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let dir = path.parent().and_then(crate::manifest::find_manifest);
    match dir.and_then(|d| crate::manifest::load_manifest(&d).ok()) {
        Some(m) => {
            let mut v = vec![];
            crate::project::collect_tsr(&m.dir.join("src"), &m.dir.join("src"), &mut v);
            let mut files = vec![];
            for (rel, p) in v {
                let text = read(&p);
                let fid = sm.add(p.to_string_lossy().into_owned(), text, false);
                let ast = tsr_syntax::parse_file(&sm.file(fid).text.clone(), fid, &pre);
                files.push((crate::project::module_path_of(&rel), fid, ast));
            }
            pkgs.push(SourcePackage { name: m.name.replace('-', "_"), is_std: false, is_user: true, layer: tsr_compiler::ctx::StdLayer::parse(&m.std_layer).unwrap_or_default(), files });
        }
        None => {
            let text = read(path);
            let fid = sm.add(path.to_string_lossy().into_owned(), text, false);
            let ast = tsr_syntax::parse_file(&sm.file(fid).text.clone(), fid, &pre);
            let name = path.file_stem().map(|s| s.to_string_lossy().replace('-', "_")).unwrap_or("main".into());
            pkgs.push(SourcePackage { name, is_std: false, is_user: true, layer: Default::default(), files: vec![(vec![], fid, ast)] });
        }
    }
    let tcx = tsr_compiler::analyze(sm, Options { overflow_checks: true, debug_assertions: true, ..Default::default() }, pkgs);
    let mut diags = pre.take();
    diags.extend(tcx.diags.take());
    diags.extend(tsr_compiler::lint::lints(&tcx));
    let diags = tsr_diag::suppress_after_syntax_errors(diags);
    Analysis { tcx, diags }
}

fn lsp_pos(sm: &SourceMap, file: u32, off: u32) -> Value {
    let f = sm.file(file);
    let (l, c) = f.line_col(off);
    json!({"line": l - 1, "character": c - 1})
}

fn range(sm: &SourceMap, s: Span) -> Value {
    json!({"start": lsp_pos(sm, s.file, s.lo), "end": lsp_pos(sm, s.file, s.hi)})
}

fn offset_of(sm: &SourceMap, file: u32, line: usize, ch: usize) -> u32 {
    let f = sm.file(file);
    let start = *f.line_starts.get(line).unwrap_or(&(f.text.len() as u32)) as usize;
    let rest = &f.text[start..];
    let mut off = start;
    for (i, c) in rest.char_indices() {
        if i >= rest.len() || c == '\n' {
            break;
        }
        if rest[..i].chars().count() >= ch {
            break;
        }
        off = start + i + c.len_utf8();
    }
    off as u32
}

fn publish(a: &Analysis, uris: &[String]) {
    let mut by_file: HashMap<String, Vec<Value>> = uris.iter().map(|u| (u.clone(), vec![])).collect();
    for d in &a.diags {
        let Some(sp) = d.primary else { continue };
        if sp.is_dummy() || a.tcx.sm.file(sp.file).is_library {
            continue;
        }
        let uri = path_to_uri(&a.tcx.sm.file(sp.file).path);
        let msg = catalog().format(current_lang(), &d.msg, &d.args);
        let mut full = msg;
        for f in &d.fixes {
            full.push_str(&format!("\n{}: {}", catalog().format(current_lang(), "diag-fix", &d.args), catalog().format(current_lang(), &f.msg, &d.args)));
        }
        let sev = match d.level {
            Level::Error => 1,
            Level::Warning => 2,
            Level::Note => 3,
        };
        by_file.entry(uri).or_default().push(json!({
            "range": range(&a.tcx.sm, sp),
            "severity": sev,
            "code": d.code,
            "source": "tsurugi",
            "message": full,
        }));
    }
    for (uri, ds) in by_file {
        send(&json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": {"uri": uri, "diagnostics": ds}}));
    }
}

/// 位置にある最も小さい式を探す
fn expr_at(tcx: &Tcx, file: u32, off: u32) -> Option<(tsr_compiler::ty::DefId, u32)> {
    let mut best: Option<(tsr_compiler::ty::DefId, u32, u32)> = None;
    for (d, body) in &tcx.hir {
        for (i, e) in body.exprs.iter().enumerate() {
            let s = e.span;
            if s.file == file && s.lo <= off && off <= s.hi {
                let w = s.hi - s.lo;
                if best.map(|b| w < b.2).unwrap_or(true) {
                    best = Some((*d, i as u32, w));
                }
            }
        }
    }
    best.map(|b| (b.0, b.1))
}

pub fn run() -> ExitCode {
    let stdin = std::io::stdin();
    let mut r = stdin.lock();
    let mut docs: HashMap<PathBuf, String> = HashMap::new();
    let mut last: Option<(PathBuf, Analysis)> = None;
    while let Some(msg) = read_msg(&mut r) {
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("").to_string();
        let id = msg.get("id").cloned();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        match method.as_str() {
            "initialize" => send(&json!({"jsonrpc": "2.0", "id": id, "result": {
                "capabilities": {
                    "textDocumentSync": 1,
                    "hoverProvider": true,
                    "definitionProvider": true,
                    "documentFormattingProvider": true
                },
                "serverInfo": {"name": "tsr-lsp", "version": env!("CARGO_PKG_VERSION")}
            }})),
            "shutdown" => send(&json!({"jsonrpc": "2.0", "id": id, "result": null})),
            "exit" => return ExitCode::SUCCESS,
            "textDocument/didOpen" | "textDocument/didChange" | "textDocument/didSave" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("").to_string();
                let path = uri_to_path(&uri);
                if let Some(t) = params["textDocument"]["text"].as_str() {
                    docs.insert(path.clone(), t.to_string());
                }
                if let Some(ch) = params["contentChanges"].as_array().and_then(|a| a.last()) {
                    if let Some(t) = ch["text"].as_str() {
                        docs.insert(path.clone(), t.to_string());
                    }
                }
                let a = analyze(&path, &docs);
                let uris: Vec<String> = docs.keys().map(|p| path_to_uri(&p.to_string_lossy())).collect();
                publish(&a, &uris);
                last = Some((path, a));
            }
            "textDocument/hover" | "textDocument/definition" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("").to_string();
                let path = uri_to_path(&uri);
                if last.as_ref().map(|l| l.0 != path).unwrap_or(true) {
                    last = Some((path.clone(), analyze(&path, &docs)));
                }
                let (_, a) = last.as_ref().unwrap();
                let tcx = &a.tcx;
                let line = params["position"]["line"].as_u64().unwrap_or(0) as usize;
                let ch = params["position"]["character"].as_u64().unwrap_or(0) as usize;
                let file = tcx.sm.files.iter().position(|f| Path::new(&f.path) == path);
                let mut result = Value::Null;
                if let Some(file) = file {
                    let off = offset_of(&tcx.sm, file as u32, line, ch);
                    if let Some((d, e)) = expr_at(tcx, file as u32, off) {
                        let body = &tcx.hir[&d];
                        if method == "textDocument/hover" {
                            if let Some(tr) = tcx.typeck.get(&d) {
                                let ty = tcx.ty_str(tr.expr_ty(e));
                                result = json!({"contents": {"kind": "markdown", "value": format!("```tsurugi\n{}\n```", ty)}, "range": range(&tcx.sm, body.expr(e).span)});
                            }
                        } else {
                            let target: Option<Span> = match &body.expr(e).kind {
                                ExprKind::Local(l) => Some(body.locals[*l as usize].span),
                                ExprKind::Path { res: Res::Def(t), .. } => Some(tcx.def(*t).span),
                                ExprKind::MethodCall { .. } | ExprKind::TypeRelative { .. } => {
                                    tcx.typeck.get(&d).and_then(|tr| tr.callees.get(&e)).map(|(t, _)| tcx.def(*t).span)
                                }
                                _ => None,
                            };
                            if let Some(s) = target {
                                if !s.is_dummy() {
                                    result = json!({"uri": path_to_uri(&tcx.sm.file(s.file).path), "range": range(&tcx.sm, s)});
                                }
                            }
                        }
                    }
                }
                send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
            }
            "textDocument/formatting" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("").to_string();
                let path = uri_to_path(&uri);
                let text = docs.get(&path).cloned().or_else(|| std::fs::read_to_string(&path).ok()).unwrap_or_default();
                let result = match tsr_fmt::format_source(&text, &tsr_fmt::Config::default()) {
                    Some(out) if out != text => {
                        let lines = text.lines().count() + 1;
                        json!([{"range": {"start": {"line": 0, "character": 0}, "end": {"line": lines, "character": 0}}, "newText": out}])
                    }
                    _ => json!([]),
                };
                send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
            }
            _ => {
                if id.is_some() && !method.is_empty() {
                    send(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}}));
                }
            }
        }
    }
    ExitCode::SUCCESS
}
