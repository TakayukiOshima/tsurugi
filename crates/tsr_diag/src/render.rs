//! 診断の端末表示と JSON 出力（詳細設計書 15.4）

use crate::catalog::{catalog, Lang};
use crate::{Diagnostic, Level, SourceMap, Span};

fn char_width(c: char) -> usize {
    let cp = c as u32;
    if (0x1100..=0x115F).contains(&cp)
        || (0x2E80..=0xA4CF).contains(&cp)
        || (0xAC00..=0xD7A3).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0xFE30..=0xFE4F).contains(&cp)
        || (0xFF00..=0xFF60).contains(&cp)
        || (0xFFE0..=0xFFE6).contains(&cp)
        || (0x1F300..=0x1FAFF).contains(&cp)
    {
        2
    } else if c == '\t' {
        4
    } else {
        1
    }
}

fn str_width(s: &str) -> usize {
    s.chars().map(char_width).sum()
}

pub struct Renderer<'a> {
    pub sm: &'a SourceMap,
    pub lang: Lang,
    pub color: bool,
}

impl<'a> Renderer<'a> {
    fn t(&self, id: &str, d: &Diagnostic) -> String {
        catalog().format(self.lang, id, &d.args)
    }
    fn paint(&self, s: &str, code: &str) -> String {
        if self.color {
            format!("\x1b[{}m{}\x1b[0m", code, s)
        } else {
            s.to_string()
        }
    }

    pub fn render(&self, d: &Diagnostic) -> String {
        let mut out = String::new();
        let (lvl, color) = match d.level {
            Level::Error => ("error", "1;31"),
            Level::Warning => ("warning", "1;33"),
            Level::Note => ("note", "1;36"),
        };
        let head = if d.code.is_empty() { lvl.to_string() } else { format!("{}[{}]", lvl, d.code) };
        out.push_str(&self.paint(&head, color));
        out.push_str(&self.paint(&format!(": {}", self.t(&d.msg, d)), "1"));
        out.push('\n');

        // 表示するラベル群（主ラベル＋関連ラベル）
        let mut labels: Vec<(Span, Option<String>, bool)> = vec![];
        if let Some(p) = d.primary {
            labels.push((p, d.primary_label.as_ref().map(|l| self.t(l, d)), true));
        }
        for (s, l) in &d.labels {
            labels.push((*s, Some(self.t(l, d)), false));
        }
        labels.retain(|(s, _, _)| !s.is_dummy());
        if let Some((first, _, _)) = labels.first().cloned() {
            let file = self.sm.file(first.file);
            let (line, col) = file.line_col(first.lo);
            let max_line = labels
                .iter()
                .filter(|(s, _, _)| s.file == first.file)
                .map(|(s, _, _)| file.line_col(s.lo).0)
                .max()
                .unwrap_or(line);
            let gw = max_line.to_string().len();
            let pad = " ".repeat(gw);
            out.push_str(&format!("{}{} {}:{}:{}\n", pad, self.paint("-->", "1;34"), file.path, line, col));
            out.push_str(&format!("{} {}\n", pad, self.paint("|", "1;34")));
            let mut by_line: Vec<(usize, Vec<(Span, Option<String>, bool)>)> = vec![];
            for l in labels.iter().filter(|(s, _, _)| s.file == first.file) {
                let ln = file.line_col(l.0.lo).0;
                match by_line.iter_mut().find(|(x, _)| *x == ln) {
                    Some((_, v)) => v.push(l.clone()),
                    None => by_line.push((ln, vec![l.clone()])),
                }
            }
            by_line.sort_by_key(|(l, _)| *l);
            let mut prev: Option<usize> = None;
            for (ln, ls) in by_line {
                if let Some(p) = prev {
                    if ln > p + 1 {
                        out.push_str(&format!("{}\n", self.paint("...", "1;34")));
                    }
                }
                prev = Some(ln);
                let text = file.line_text(ln);
                out.push_str(&format!("{:>w$} {} {}\n", ln, self.paint("|", "1;34"), text, w = gw));
                let line_start = file.line_starts[ln - 1];
                for (s, label, primary) in ls {
                    let lo = (s.lo - line_start) as usize;
                    let hi_abs = s.hi.min(line_start + text.len() as u32).max(s.lo);
                    let hi = (hi_abs - line_start) as usize;
                    let before = str_width(text.get(..lo).unwrap_or(""));
                    let mut width = str_width(text.get(lo..hi).unwrap_or(""));
                    if width == 0 {
                        width = 1;
                    }
                    let mark = if primary { "^" } else { "-" }.repeat(width);
                    let mark = self.paint(&mark, if primary { color } else { "1;34" });
                    let lab = label.unwrap_or_default();
                    out.push_str(&format!(
                        "{} {} {}{} {}\n",
                        pad,
                        self.paint("|", "1;34"),
                        " ".repeat(before),
                        mark,
                        lab
                    ));
                }
            }
            out.push_str(&format!("{} {}\n", pad, self.paint("|", "1;34")));
        }
        for n in &d.notes {
            out.push_str(&format!("  = {}: {}\n", self.t("diag-note", d), self.t(n, d)));
        }
        for f in &d.fixes {
            let msg = self.t(&f.msg, d);
            out.push_str(&format!("  = {}: {}\n", self.t("diag-fix", d), msg));
        }
        out
    }

    pub fn json(&self, d: &Diagnostic) -> String {
        fn esc(s: &str) -> String {
            let mut o = String::new();
            for c in s.chars() {
                match c {
                    '"' => o.push_str("\\\""),
                    '\\' => o.push_str("\\\\"),
                    '\n' => o.push_str("\\n"),
                    c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
                    c => o.push(c),
                }
            }
            o
        }
        let span_json = |s: Span| -> String {
            if s.is_dummy() {
                return "null".into();
            }
            let f = self.sm.file(s.file);
            let (l1, c1) = f.line_col(s.lo);
            let (l2, c2) = f.line_col(s.hi);
            format!(
                "{{\"file\":\"{}\",\"line\":{},\"col\":{},\"end_line\":{},\"end_col\":{},\"lo\":{},\"hi\":{}}}",
                esc(&f.path), l1, c1, l2, c2, s.lo, s.hi
            )
        };
        let level = match d.level {
            Level::Error => "error",
            Level::Warning => "warning",
            Level::Note => "note",
        };
        let labels: Vec<String> = d
            .labels
            .iter()
            .map(|(s, l)| format!("{{\"span\":{},\"message\":\"{}\"}}", span_json(*s), esc(&self.t(l, d))))
            .collect();
        let fixes: Vec<String> = d
            .fixes
            .iter()
            .map(|f| {
                format!(
                    "{{\"span\":{},\"replacement\":\"{}\",\"message\":\"{}\"}}",
                    span_json(f.span),
                    esc(&f.replacement),
                    esc(&self.t(&f.msg, d))
                )
            })
            .collect();
        format!(
            "{{\"level\":\"{}\",\"code\":\"{}\",\"message\":\"{}\",\"span\":{},\"labels\":[{}],\"fixes\":[{}]}}",
            level,
            d.code,
            esc(&self.t(&d.msg, d)),
            d.primary.map(span_json).unwrap_or("null".into()),
            labels.join(","),
            fixes.join(",")
        )
    }
}
