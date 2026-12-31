//! Project Fluent（.ftl）形式のメッセージカタログ（詳細設計書 15.3）。
//! 本実装は Fluent の部分集合（メッセージ、属性、`{ $var }` 差し込み）を扱う。

use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Ja,
}

pub struct Catalog {
    en: HashMap<String, String>,
    ja: HashMap<String, String>,
}

static EN_SOURCES: &[&str] = &[
    include_str!("../../../locales/en/diag.ftl"),
    include_str!("../../../locales/en/syntax.ftl"),
    include_str!("../../../locales/en/resolve.ftl"),
    include_str!("../../../locales/en/typeck.ftl"),
    include_str!("../../../locales/en/borrowck.ftl"),
    include_str!("../../../locales/en/comptime.ftl"),
    include_str!("../../../locales/en/driver.ftl"),
];
static JA_SOURCES: &[&str] = &[
    include_str!("../../../locales/ja/diag.ftl"),
    include_str!("../../../locales/ja/syntax.ftl"),
    include_str!("../../../locales/ja/resolve.ftl"),
    include_str!("../../../locales/ja/typeck.ftl"),
    include_str!("../../../locales/ja/borrowck.ftl"),
    include_str!("../../../locales/ja/comptime.ftl"),
    include_str!("../../../locales/ja/driver.ftl"),
];
pub static EXPLAIN_EN: &str = include_str!("../../../locales/en/explain.txt");
pub static EXPLAIN_JA: &str = include_str!("../../../locales/ja/explain.txt");

pub fn parse_ftl(src: &str, out: &mut HashMap<String, String>) {
    let mut cur: Option<String> = None;
    let mut cur_attr: Option<String> = None;
    for raw in src.lines() {
        let line = raw.trim_end();
        if line.trim_start().starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let indented = line.starts_with(' ') || line.starts_with('\t');
        let t = line.trim_start();
        if indented && t.starts_with('.') {
            if let (Some(base), Some(eq)) = (&cur, t.find('=')) {
                let key = format!("{}{}", base, t[..eq].trim());
                out.insert(key.clone(), t[eq + 1..].trim().to_string());
                cur_attr = Some(key);
            }
        } else if indented {
            let key = cur_attr.clone().or_else(|| cur.clone());
            if let Some(k) = key {
                let e = out.entry(k).or_default();
                if !e.is_empty() {
                    e.push(' ');
                }
                e.push_str(t);
            }
        } else if let Some(eq) = line.find('=') {
            let key = line[..eq].trim().to_string();
            out.insert(key.clone(), line[eq + 1..].trim().to_string());
            cur = Some(key);
            cur_attr = None;
        }
    }
}

pub fn catalog() -> &'static Catalog {
    static C: OnceLock<Catalog> = OnceLock::new();
    C.get_or_init(|| {
        let mut en = HashMap::new();
        let mut ja = HashMap::new();
        for s in EN_SOURCES {
            parse_ftl(s, &mut en);
        }
        for s in JA_SOURCES {
            parse_ftl(s, &mut ja);
        }
        Catalog { en, ja }
    })
}

pub fn current_lang() -> Lang {
    let pick = |v: &str| -> Option<Lang> {
        let v = v.to_ascii_lowercase();
        if v.is_empty() {
            None
        } else if v.starts_with("ja") {
            Some(Lang::Ja)
        } else {
            Some(Lang::En)
        }
    };
    for var in ["TSR_LANG", "LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(var) {
            if let Some(l) = pick(&v) {
                return l;
            }
        }
    }
    Lang::En
}

impl Catalog {
    pub fn raw(&self, lang: Lang, id: &str) -> Option<&str> {
        let m = match lang {
            Lang::Ja => self.ja.get(id).or_else(|| self.en.get(id)),
            Lang::En => self.en.get(id),
        };
        m.map(|s| s.as_str())
    }
    pub fn has(&self, lang: Lang, id: &str) -> bool {
        match lang {
            Lang::Ja => self.ja.contains_key(id),
            Lang::En => self.en.contains_key(id),
        }
    }
    pub fn keys(&self, lang: Lang) -> Vec<&String> {
        match lang {
            Lang::Ja => self.ja.keys().collect(),
            Lang::En => self.en.keys().collect(),
        }
    }
    /// メッセージを整形する。訳がないキーは英語、英語もなければキー自体を返す。
    pub fn format(&self, lang: Lang, id: &str, args: &[(String, String)]) -> String {
        let Some(tpl) = self.raw(lang, id) else {
            return id.to_string();
        };
        let mut out = String::new();
        let mut rest = tpl;
        while let Some(start) = rest.find('{') {
            out.push_str(&rest[..start]);
            // 文字列リテラルの置換（`{"}"}`）は、引用符の中の `}` で終わらない
            let after = &rest[start + 1..];
            let lit_end = after.trim_start().strip_prefix('"').and_then(|q| q.find('"').map(|i| start + 1 + (after.len() - q.len()) + i + 1));
            let found = match lit_end {
                Some(e) => rest[e..].find('}').map(|i| e - start + i),
                None => rest[start..].find('}'),
            };
            let Some(end) = found else {
                out.push_str(&rest[start..]);
                rest = "";
                break;
            };
            let inner = rest[start + 1..start + end].trim();
            if let Some(name) = inner.strip_prefix('$') {
                match args.iter().find(|(k, _)| k == name) {
                    Some((_, v)) => out.push_str(v),
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
            } else if inner.starts_with('"') && inner.ends_with('"') && inner.len() >= 2 {
                out.push_str(&inner[1..inner.len() - 1]);
            } else {
                out.push_str(&rest[start..start + end + 1]);
            }
            rest = &rest[start + end + 1..];
        }
        out.push_str(rest);
        out
    }
}

/// tsr explain 用の長い説明を取り出す。形式: `## E3002` 見出しから次の見出しまで。
pub fn explain(lang: Lang, code: &str) -> Option<String> {
    let find = |src: &str| -> Option<String> {
        let head = format!("## {}", code);
        let start = src.find(&head)?;
        let body = &src[start..];
        let end = body[head.len()..].find("\n## ").map(|e| e + head.len()).unwrap_or(body.len());
        Some(body[..end].trim_end().to_string())
    };
    match lang {
        Lang::Ja => find(EXPLAIN_JA).or_else(|| find(EXPLAIN_EN)),
        Lang::En => find(EXPLAIN_EN),
    }
}
