//! 条件付きコンパイル `@cfg(…)`（言語仕様 §3.12）。
//!
//! 項目（関数・型・トレイト・impl・定数・use・extern ブロック）と、impl・トレイト・extern ブロックの中の項目に付けられる。
//! 条件が偽の項目は、構文解析の直後（名前解決の前）に取り除くので、名前解決・型検査・コード生成のどれにも現れない。
//!
//! 述語：`os = "linux" | "windows" | "none" | "uefi"`、`arch = "x86_64" | "aarch64" | "riscv64"`、
//! `family = "unix" | "windows"`、短縮形の `unix`・`windows`、`test`（`tsr test` のビルド）、`debug_assertions`（debug_assert を検査するビルド。§13.3a）、
//! `not(p)`・`all(p, …)`・`any(p, …)`。

use crate::ctx::Options;
use tsr_diag::{Diagnostic, Diags};
use tsr_syntax::ast::{self, AttrArg, ItemKind};
use std::rc::Rc;

/// 対象の性質
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CfgEnv {
    pub os: String,
    pub arch: String,
    pub family: String,
    pub test: bool,
    pub debug_assertions: bool,
}

impl CfgEnv {
    /// 三つ組から求める（空なら Linux x86_64）
    pub fn from_triple(triple: &str, test: bool) -> CfgEnv {
        let t = if triple.is_empty() { "x86_64-unknown-linux-gnu" } else { triple };
        let arch = t.split('-').next().unwrap_or("x86_64").to_string();
        let os = if t.contains("unknown-windows") || t.contains("uefi") {
            "uefi"
        } else if t.contains("windows") {
            "windows"
        } else if t.contains("linux") {
            "linux"
        } else if t.contains("none") {
            "none"
        } else {
            "unknown"
        };
        let family = match os {
            "linux" => "unix",
            "windows" => "windows",
            _ => "none",
        };
        CfgEnv { os: os.into(), arch, family: family.into(), test, debug_assertions: false }
    }

    pub fn from_opts(o: &Options) -> CfgEnv {
        CfgEnv { debug_assertions: o.debug_assertions, ..CfgEnv::from_triple(&o.target_triple, o.test_mode) }
    }

    /// 述語を1つ評価する。形が正しくなければ診断を出して偽とする
    pub fn eval(&self, p: &AttrArg, diags: &Diags) -> bool {
        match p {
            AttrArg::KeyValue(k, v) => {
                let val = match &**v {
                    AttrArg::Str(s, _) => s.as_str(),
                    other => {
                        bad(diags, other.span(), "resolve-cfg-value", "");
                        return false;
                    }
                };
                match k.name.as_str() {
                    "os" => self.os == val,
                    "arch" => self.arch == val,
                    "family" => self.family == val,
                    _ => {
                        bad(diags, k.span, "resolve-cfg-key", &k.name);
                        false
                    }
                }
            }
            AttrArg::Ident(i) => match i.name.as_str() {
                "unix" => self.family == "unix",
                "windows" => self.family == "windows",
                "test" => self.test,
                "debug_assertions" => self.debug_assertions,
                _ => {
                    bad(diags, i.span, "resolve-cfg-predicate", &i.name);
                    false
                }
            },
            AttrArg::Nested(n, args) => match n.name.as_str() {
                "not" => {
                    if args.len() != 1 {
                        bad(diags, n.span, "resolve-cfg-not", "");
                        return false;
                    }
                    !self.eval(&args[0], diags)
                }
                // すべてを評価して、誤りを漏れなく報告する
                "all" => args.iter().map(|a| self.eval(a, diags)).fold(true, |x, y| x && y),
                "any" => args.iter().map(|a| self.eval(a, diags)).fold(false, |x, y| x || y),
                _ => {
                    bad(diags, n.span, "resolve-cfg-operator", &n.name);
                    false
                }
            },
            other => {
                bad(diags, other.span(), "resolve-cfg-expected", "");
                false
            }
        }
    }

    /// 項目の `@cfg` がすべて真か
    pub fn item_enabled(&self, attrs: &[ast::Attr], diags: &Diags) -> bool {
        // 試験の関数（@test・@bench・@property）は @cfg(test) を伴う：tsr test 以外のビルドには含めない
        let mut on = self.test || !attrs.iter().any(|a| matches!(a.name.name.as_str(), "test" | "bench" | "property"));
        for a in attrs.iter().filter(|a| a.name.name == "cfg") {
            if a.args.len() != 1 {
                bad(diags, a.span, "resolve-cfg-arity", "");
                on = false;
                continue;
            }
            on &= self.eval(&a.args[0], diags);
        }
        on
    }

    /// 条件が偽の項目を取り除く（impl・トレイト・extern ブロックの中も）
    pub fn strip(&self, items: &mut Vec<ast::Item>, diags: &Diags) {
        items.retain(|it| self.item_enabled(&it.attrs, diags));
        // 試験の関数は impl の中にもありうるので、@cfg がなくても試験の関数があれば中を見る
        for it in items.iter_mut() {
            match &mut it.kind {
                ItemKind::Impl(i) if i.items.iter().any(|x| has_cfg(x)) => {
                    let mut d = (**i).clone();
                    self.strip(&mut d.items, diags);
                    *i = Rc::new(d);
                }
                ItemKind::Trait(t) if t.items.iter().any(|x| has_cfg(x)) => {
                    let mut d = (**t).clone();
                    self.strip(&mut d.items, diags);
                    *t = Rc::new(d);
                }
                ItemKind::Extern(e) if e.items.iter().any(|x| has_cfg(x)) => {
                    let mut d = (**e).clone();
                    self.strip(&mut d.items, diags);
                    *e = Rc::new(d);
                }
                _ => {}
            }
        }
    }
}

fn has_cfg(it: &ast::Item) -> bool {
    it.attrs.iter().any(|a| matches!(a.name.name.as_str(), "cfg" | "test" | "bench" | "property"))
}

fn bad(diags: &Diags, span: tsr_diag::Span, id: &str, name: &str) {
    diags.emit(Diagnostic::error("E1022", id).arg("name", name).span(span));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triples() {
        let w = CfgEnv::from_triple("x86_64-pc-windows-gnu", false);
        assert_eq!((w.os.as_str(), w.arch.as_str(), w.family.as_str()), ("windows", "x86_64", "windows"));
        let l = CfgEnv::from_triple("", true);
        assert_eq!((l.os.as_str(), l.family.as_str(), l.test), ("linux", "unix", true));
        assert_eq!(CfgEnv::from_triple("aarch64-unknown-linux-gnu", false).arch, "aarch64");
        assert_eq!(CfgEnv::from_triple("x86_64-unknown-none-elf", false).os, "none");
        assert_eq!(CfgEnv::from_triple("x86_64-unknown-windows", false).os, "uefi");
    }
}
