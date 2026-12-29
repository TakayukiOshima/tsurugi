//! アプリのマニフェスト属性（`@app`・`@permission`・`@operation`）の検査と抽出。
//!
//! Tsumugi（P2P 分散 AI OS）のアプリは、マニフェストと操作 API を別ファイルではなくソースに属性として書き、
//! ビルド時に検査・抽出する（Tsumugi 詳細設計書 6.1・6.2）。Tsurugi にはモジュール宣言がないため、
//! `@app` と `@permission` は入口の `main` 関数に付ける。`@operation` は公開関数に付ける。
//!
//! 抽出結果は決定的 CBOR（RFC 8949 4.2.1）の `manifest.cbor` として `tsr build` が出力する。

use crate::ctx::*;
use crate::ty::*;
use std::collections::{BTreeMap, BTreeSet};
use tsr_diag::{Diagnostic, Span};
use tsr_syntax::ast::{Attr, AttrArg};

/// 権限の種類（Tsumugi 基本設計書 5.2）と、それぞれが受け付けるパラメータ
const PERMISSIONS: &[(&str, &[&str])] = &[
    ("storage", &[]),
    ("user_files", &["read", "read_write", "scope"]),
    ("net", &["host"]),
    ("p2p", &[]),
    ("device", &["camera", "microphone", "location"]),
    ("apps", &["target", "operation"]),
    ("ai", &["local", "distributed"]),
    ("notify", &[]),
];

/// 操作 API の引数・戻り値に使える型（AI シェルが実行前に型を検査できるもの）
const OP_TYPES: &[&str] = &["bool", "i32", "i64", "u32", "u64", "usize", "f64", "String", "&str", "Vec[u8]", "Vec[String]", "Vec[i64]", "()"];

/// 取り消しにくい操作の名前（危険度 normal を付けると警告する。詳細設計書 6.2）
const RISKY_WORDS: &[&str] = &["delete", "remove", "erase", "drop", "purge", "send", "upload", "post", "publish", "pay", "purchase", "transfer", "grant", "revoke", "chmod", "share"];

#[derive(Clone, Debug, PartialEq)]
pub enum MValue {
    Uint(u64),
    Text(String),
    Bool(bool),
    Array(Vec<MValue>),
    Map(Vec<(String, MValue)>),
}

#[derive(Clone, Debug, Default)]
pub struct Permission {
    pub kind: String,
    /// 値のない指定（`read_write` など）は値を "true" とする
    pub params: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default)]
pub struct Operation {
    pub name: String,
    pub path: String,
    pub desc: String,
    pub risk: String,
    pub undo: Option<String>,
    pub params: Vec<(String, String)>,
    pub ret: String,
}

#[derive(Clone, Debug, Default)]
pub struct AppManifest {
    pub name: String,
    pub version: String,
    pub license: String,
    pub description: String,
    pub package: String,
    pub permissions: Vec<Permission>,
    pub operations: Vec<Operation>,
    /// 呼び出している外部パッケージのモジュール（標準ライブラリを除く）。権限の静的確認に使う
    pub uses: Vec<String>,
    /// unsafe ブロックの数
    pub unsafe_blocks: u64,
}

fn err(code: &str, msg: &str, span: Span) -> Diagnostic {
    Diagnostic::error(code, "manifest-invalid").arg("detail", msg).span(span)
}

fn scalar(a: &AttrArg) -> Option<String> {
    match a {
        AttrArg::Ident(i) => Some(i.name.clone()),
        AttrArg::Str(s, _) => Some(s.clone()),
        AttrArg::Int(v, _) => Some(v.to_string()),
        _ => None,
    }
}

fn kv(attr: &Attr) -> (BTreeMap<String, (String, Span)>, Vec<Diagnostic>) {
    let mut m = BTreeMap::new();
    let mut ds = vec![];
    for a in &attr.args {
        match a {
            AttrArg::KeyValue(k, v) => match scalar(v) {
                Some(s) => {
                    if m.insert(k.name.clone(), (s, v.span())).is_some() {
                        ds.push(err("E6001", &format!("`{}` is specified twice", k.name), k.span));
                    }
                }
                None => ds.push(err("E6001", &format!("`{}` must be a string, identifier or integer", k.name), v.span())),
            },
            other => ds.push(err("E6001", &format!("`@{}` takes `key = value` arguments", attr.name.name), other.span())),
        }
    }
    (m, ds)
}

fn permission(a: &AttrArg, out: &mut Vec<Permission>, ds: &mut Vec<Diagnostic>) {
    let (name, args, span) = match a {
        AttrArg::Ident(i) => (i.name.clone(), vec![], i.span),
        AttrArg::Nested(n, args) => (n.name.clone(), args.clone(), n.span),
        other => {
            ds.push(err("E6002", "a permission is written as `kind` or `kind(…)`", other.span()));
            return;
        }
    };
    let Some((_, allowed)) = PERMISSIONS.iter().find(|(k, _)| *k == name) else {
        let names: Vec<&str> = PERMISSIONS.iter().map(|x| x.0).collect();
        ds.push(err("E6002", &format!("unknown permission `{}` (expected one of: {})", name, names.join(", ")), span));
        return;
    };
    let mut p = Permission { kind: name.clone(), params: BTreeMap::new() };
    for x in &args {
        let (k, v, sp) = match x {
            AttrArg::Ident(i) => (i.name.clone(), "true".to_string(), i.span),
            AttrArg::KeyValue(k, v) => match scalar(v) {
                Some(s) => (k.name.clone(), s, k.span),
                None => {
                    ds.push(err("E6002", "permission parameters are scalars", x.span()));
                    continue;
                }
            },
            other => {
                ds.push(err("E6002", "permission parameters are `flag` or `key = value`", other.span()));
                continue;
            }
        };
        if !allowed.contains(&k.as_str()) {
            ds.push(err("E6002", &format!("permission `{}` does not take `{}` (allowed: {})", name, k, allowed.join(", ")), sp));
            continue;
        }
        p.params.insert(k, v);
    }
    match name.as_str() {
        "user_files" if !p.params.contains_key("read") && !p.params.contains_key("read_write") => {
            ds.push(err("E6002", "`user_files` needs `read` or `read_write`", span))
        }
        "net" if p.params.get("host").map(|h| h.is_empty() || h.contains('*')).unwrap_or(true) => {
            ds.push(err("E6002", "`net` needs `host = \"…\"` naming one exact destination (no wildcards)", span))
        }
        "device" if p.params.is_empty() => ds.push(err("E6002", "`device` needs `camera`, `microphone` or `location`", span)),
        "ai" if p.params.is_empty() => {
            p.params.insert("local".into(), "true".into());
        }
        _ => {}
    }
    out.push(p);
}

fn type_name(tcx: &Tcx, t: &Ty) -> String {
    tcx.ty_str(t).replace(' ', "")
}

/// ルートパッケージの属性を検査し、`@app` があればマニフェストを返す
pub fn extract(tcx: &Tcx) -> (Option<AppManifest>, Vec<Diagnostic>) {
    let mut ds = vec![];
    let mut app: Option<AppManifest> = None;
    let mut ops: Vec<(Operation, Span)> = vec![];
    let mut op_names: BTreeSet<String> = BTreeSet::new();
    for (i, def) in tcx.defs.iter().enumerate() {
        let d = DefId(i as u32);
        if !tcx.is_root_def(d) {
            continue;
        }
        let has_app = def.has_attr("app");
        let has_perm = def.has_attr("permission");
        let root_mod = tcx.packages.get(def.package as usize).map(|p| p.root);
        if (has_app || has_perm) && !(def.kind == DefKind::Fn && def.name == "main" && Some(def.module) == root_mod) {
            ds.push(err("E6003", "`@app` and `@permission` belong on the root module's `main` function", def.span));
            continue;
        }
        if has_app {
            let a = def.attr("app").unwrap();
            let (m, mut e) = kv(a);
            ds.append(&mut e);
            for k in m.keys() {
                if !["name", "version", "license", "description"].contains(&k.as_str()) {
                    ds.push(err("E6001", &format!("`@app` does not take `{}` (allowed: name, version, license, description)", k), m[k].1));
                }
            }
            let get = |k: &str| m.get(k).map(|x| x.0.clone()).unwrap_or_default();
            if get("name").is_empty() {
                ds.push(err("E6001", "`@app` needs `name = \"…\"`", a.span));
            }
            let version = get("version");
            if version.split('.').count() != 3 || !version.split('.').all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit())) {
                ds.push(err("E6001", "`@app` needs `version = \"MAJOR.MINOR.PATCH\"`", a.span));
            }
            if get("license").is_empty() {
                ds.push(err("E6001", "`@app` needs `license = \"…\"` (an SPDX identifier)", a.span));
            }
            let mut perms = vec![];
            for pa in def.attrs.iter().filter(|x| x.name.name == "permission") {
                for x in &pa.args {
                    permission(x, &mut perms, &mut ds);
                }
            }
            perms.sort_by(|a, b| (a.kind.clone(), format!("{:?}", a.params)).cmp(&(b.kind.clone(), format!("{:?}", b.params))));
            app = Some(AppManifest {
                name: get("name"),
                version,
                license: get("license"),
                description: get("description"),
                package: tcx.packages.get(def.package as usize).map(|p| p.name.clone()).unwrap_or_default(),
                permissions: perms,
                ..Default::default()
            });
        } else if has_perm {
            ds.push(err("E6003", "`@permission` needs `@app` on the same function", def.span));
        }
        if let Some(a) = def.attr("operation") {
            if def.kind != DefKind::Fn || !def.is_pub || def.pkg_only {
                ds.push(err("E6004", "`@operation` belongs on a `pub fn` at module level", def.span));
                continue;
            }
            let (m, mut e) = kv(a);
            ds.append(&mut e);
            for k in m.keys() {
                if !["desc", "risk", "undo"].contains(&k.as_str()) {
                    ds.push(err("E6004", &format!("`@operation` does not take `{}` (allowed: desc, risk, undo)", k), m[k].1));
                }
            }
            let desc = m.get("desc").map(|x| x.0.clone()).unwrap_or_default();
            if desc.trim().is_empty() {
                ds.push(err("E6004", "`@operation` needs `desc = \"…\"` (the AI chooses operations by this text)", a.span));
            }
            let risk = m.get("risk").map(|x| x.0.clone()).unwrap_or_else(|| "normal".into());
            if risk != "normal" && risk != "needs_approval" {
                ds.push(err("E6004", "`risk` is `normal` or `needs_approval`", m["risk"].1));
            }
            let sig = tcx.fn_sig(d);
            let mut params = vec![];
            if let DefAst::Fn(f) = &def.ast {
                if !f.generics.params.is_empty() {
                    ds.push(err("E6005", "operations cannot be generic", f.name.span));
                }
                for (p, t) in f.params.iter().zip(sig.inputs.iter()) {
                    let tn = type_name(tcx, t);
                    let pname = match &p.pat.kind {
                        tsr_syntax::ast::PatKind::Ident { name, .. } => name.name.clone(),
                        _ => format!("arg{}", params.len()),
                    };
                    if !OP_TYPES.contains(&tn.as_str()) && !(tn.starts_with("Option[") && OP_TYPES.contains(&&tn[7..tn.len() - 1])) {
                        ds.push(err("E6005", &format!("operation argument type `{}` cannot be checked by the AI shell (use one of: {})", tn, OP_TYPES.join(", ")), p.pat.span));
                    }
                    params.push((pname, tn));
                }
            }
            let ret = type_name(tcx, &sig.output);
            let ok_ret = |x: &str| OP_TYPES.contains(&x) || (x.starts_with("Option[") && OP_TYPES.contains(&&x[7..x.len() - 1]));
            let inner_ok = if ret.starts_with("Result[") {
                // Result[T, E] の T を検査する（E はアプリ固有のエラー型でよい）
                let body = &ret[7..ret.len() - 1];
                let mut depth = 0;
                let mut cut = body.len();
                for (i, c) in body.char_indices() {
                    match c {
                        '[' | '(' => depth += 1,
                        ']' | ')' => depth -= 1,
                        ',' if depth == 0 => {
                            cut = i;
                            break;
                        }
                        _ => {}
                    }
                }
                ok_ret(&body[..cut])
            } else {
                ok_ret(&ret)
            };
            if !inner_ok {
                ds.push(err("E6005", &format!("operation return type `{}` cannot be passed to the AI shell", ret), def.span));
            }
            op_names.insert(def.name.clone());
            ops.push((
                Operation {
                    name: def.name.clone(),
                    path: tcx.def_path(d),
                    desc,
                    risk,
                    undo: m.get("undo").map(|x| x.0.clone()),
                    params,
                    ret,
                },
                def.span,
            ));
        }
    }
    let undo_targets: BTreeSet<String> = ops.iter().filter_map(|o| o.0.undo.clone()).collect();
    for (o, sp) in &ops {
        // 取り消し操作として指定されたもの（元に戻すための補償操作）は対象外
        let lname = o.name.to_lowercase();
        if o.risk == "normal" && !undo_targets.contains(&o.name) && RISKY_WORDS.iter().any(|w| lname.split('_').any(|p| p == *w)) {
            ds.push(Diagnostic::warning("W0020", "manifest-risky-normal").arg("name", &o.name).span(*sp));
        }
        if let Some(u) = &o.undo {
            if !op_names.contains(u) {
                ds.push(err("E6006", &format!("undo operation `{}` is not an `@operation` of this package", u), *sp));
            }
        }
        if ops.iter().filter(|x| x.0.name == o.name).count() > 1 {
            ds.push(err("E6006", &format!("two operations are named `{}`", o.name), *sp));
        }
    }
    let Some(mut app) = app else {
        if let Some((_, sp)) = ops.first() {
            ds.push(err("E6003", "`@operation` needs `@app` on the root `main` function", *sp));
        }
        return (None, ds);
    };
    app.operations = ops.into_iter().map(|x| x.0).collect();
    app.operations.sort_by(|a, b| a.name.cmp(&b.name));
    // 外部パッケージの呼出し先（標準ライブラリを除く）と unsafe ブロックの数
    let mut uses = BTreeSet::new();
    let mut unsafe_blocks = 0u64;
    for (d, tr) in &tcx.typeck {
        if !tcx.is_root_def(*d) {
            continue;
        }
        for (callee, _) in tr.callees.values() {
            let cp = tcx.def(*callee).package as usize;
            let Some(pkg) = tcx.packages.get(cp) else { continue };
            if pkg.is_std || cp == tcx.def(*d).package as usize {
                continue;
            }
            let path = tcx.def_path(*callee);
            let segs: Vec<&str> = path.split('.').collect();
            let module = segs[..segs.len().saturating_sub(1).max(1).min(2)].join(".");
            uses.insert(module);
        }
        if let Some(body) = tcx.hir.get(d) {
            for e in &body.exprs {
                if let crate::hir::ExprKind::Block { unsafe_: true, .. } = e.kind {
                    unsafe_blocks += 1;
                }
            }
        }
    }
    app.uses = uses.into_iter().collect();
    app.unsafe_blocks = unsafe_blocks;
    (Some(app), ds)
}

impl AppManifest {
    pub fn to_value(&self) -> MValue {
        let t = |s: &str| MValue::Text(s.to_string());
        let perms = self
            .permissions
            .iter()
            .map(|p| {
                let mut m = vec![("kind".to_string(), t(&p.kind))];
                for (k, v) in &p.params {
                    m.push((k.clone(), t(v)));
                }
                MValue::Map(m)
            })
            .collect();
        let ops = self
            .operations
            .iter()
            .map(|o| {
                let mut m = vec![
                    ("name".to_string(), t(&o.name)),
                    ("path".to_string(), t(&o.path)),
                    ("desc".to_string(), t(&o.desc)),
                    ("risk".to_string(), t(&o.risk)),
                    ("returns".to_string(), t(&o.ret)),
                    (
                        "params".to_string(),
                        MValue::Array(o.params.iter().map(|(n, ty)| MValue::Map(vec![("name".into(), t(n)), ("type".into(), t(ty))])).collect()),
                    ),
                ];
                if let Some(u) = &o.undo {
                    m.push(("undo".to_string(), t(u)));
                }
                MValue::Map(m)
            })
            .collect();
        MValue::Map(vec![
            ("format".into(), MValue::Uint(1)),
            ("name".into(), t(&self.name)),
            ("version".into(), t(&self.version)),
            ("license".into(), t(&self.license)),
            ("description".into(), t(&self.description)),
            ("package".into(), t(&self.package)),
            ("permissions".into(), MValue::Array(perms)),
            ("operations".into(), MValue::Array(ops)),
            ("uses".into(), MValue::Array(self.uses.iter().map(|u| t(u)).collect())),
            ("unsafe_blocks".into(), MValue::Uint(self.unsafe_blocks)),
        ])
    }
}

fn head(out: &mut Vec<u8>, major: u8, v: u64) {
    let m = major << 5;
    if v < 24 {
        out.push(m | v as u8);
    } else if v < 256 {
        out.push(m | 24);
        out.push(v as u8);
    } else if v < 65536 {
        out.push(m | 25);
        out.extend_from_slice(&(v as u16).to_be_bytes());
    } else if v < 4294967296 {
        out.push(m | 26);
        out.extend_from_slice(&(v as u32).to_be_bytes());
    } else {
        out.push(m | 27);
        out.extend_from_slice(&v.to_be_bytes());
    }
}

/// 決定的 CBOR（マップのキーは符号化したバイト列の辞書順）
pub fn encode_cbor(v: &MValue, out: &mut Vec<u8>) {
    match v {
        MValue::Uint(x) => head(out, 0, *x),
        MValue::Text(s) => {
            head(out, 3, s.len() as u64);
            out.extend_from_slice(s.as_bytes());
        }
        MValue::Bool(b) => out.push(if *b { 0xf5 } else { 0xf4 }),
        MValue::Array(a) => {
            head(out, 4, a.len() as u64);
            for x in a {
                encode_cbor(x, out);
            }
        }
        MValue::Map(m) => {
            let mut es: Vec<(Vec<u8>, Vec<u8>)> = m
                .iter()
                .map(|(k, v)| {
                    let mut kb = vec![];
                    encode_cbor(&MValue::Text(k.clone()), &mut kb);
                    let mut vb = vec![];
                    encode_cbor(v, &mut vb);
                    (kb, vb)
                })
                .collect();
            es.sort();
            head(out, 5, es.len() as u64);
            for (k, v) in es {
                out.extend_from_slice(&k);
                out.extend_from_slice(&v);
            }
        }
    }
}

fn json_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// 人が読むための JSON（キーは書いた順）
pub fn to_json(v: &MValue, indent: usize, out: &mut String) {
    let pad = "  ".repeat(indent + 1);
    match v {
        MValue::Uint(x) => out.push_str(&x.to_string()),
        MValue::Text(s) => json_str(s, out),
        MValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        MValue::Array(a) => {
            if a.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (i, x) in a.iter().enumerate() {
                out.push_str(&pad);
                to_json(x, indent + 1, out);
                out.push_str(if i + 1 < a.len() { ",\n" } else { "\n" });
            }
            out.push_str(&"  ".repeat(indent));
            out.push(']');
        }
        MValue::Map(m) => {
            out.push_str("{\n");
            for (i, (k, x)) in m.iter().enumerate() {
                out.push_str(&pad);
                json_str(k, out);
                out.push_str(": ");
                to_json(x, indent + 1, out);
                out.push_str(if i + 1 < m.len() { ",\n" } else { "\n" });
            }
            out.push_str(&"  ".repeat(indent));
            out.push('}');
        }
    }
}
