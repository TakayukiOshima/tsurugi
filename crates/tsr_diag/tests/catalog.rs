//! 英語を原文とし、日本語訳の欠落を検出する（詳細設計書 15.3、N-Q-03）
use tsr_diag::catalog::{catalog, Lang};

#[test]
fn japanese_translation_is_complete() {
    let c = catalog();
    let mut missing: Vec<&String> = c.keys(Lang::En).into_iter().filter(|k| !c.has(Lang::Ja, k)).collect();
    missing.sort();
    assert!(missing.is_empty(), "missing Japanese translations: {:?}", missing);
}

/// メッセージ ID と紛らわしいファイル名の拡張子
const FILE_EXTS: &[&str] = &[".bin", ".json", ".toml", ".cbor", ".txt", ".lock", ".o", ".a", ".so"];

#[test]
fn every_used_message_id_exists() {
    // コンパイラのソースに現れるメッセージIDがカタログにあること
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../");
    let mut missing = vec![];
    for dir in ["tsr_compiler/src", "tsr_compiler/src/typeck", "tsr_syntax/src", "tsr_driver/src"] {
        for e in std::fs::read_dir(format!("{}{}", root, dir)).unwrap() {
            let p = e.unwrap().path();
            if p.extension().map(|x| x != "rs").unwrap_or(true) {
                continue;
            }
            let s = std::fs::read_to_string(&p).unwrap();
            for part in string_literals(&s) {
                let part = part.as_str();
                let is_id = ["syntax-", "resolve-", "typeck-", "borrowck-", "comptime-", "unsafe-", "lint-", "driver-", "audit-"]
                    .iter()
                    .any(|pre| part.starts_with(pre))
                    && part.chars().all(|c| c.is_ascii_lowercase() || c == '-' || c == '.' || c.is_ascii_digit())
                    // ファイル名（`"borrowck-bin.bin"` などのキャッシュ）はメッセージ ID ではない
                    && !FILE_EXTS.iter().any(|ext| part.ends_with(ext));
                if is_id && !catalog().has(Lang::En, part) {
                    missing.push(format!("{} ({})", part, p.display()));
                }
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(missing.is_empty(), "message ids without English text: {:#?}", missing);
}

/// Rust のソースから文字列リテラルの中身を取り出す。注釈（`//`・`/* */`）・文字リテラル（`'"'`）・
/// エスケープ（`\"`）・生文字列（`r#"…"#`）の中の引用符で対応が崩れないように、状態を追って読む
fn string_literals(src: &str) -> Vec<String> {
    let b: Vec<char> = src.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let next = b.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if c == 'r' && (next == Some('"') || next == Some('#')) && (i == 0 || !(b[i - 1].is_alphanumeric() || b[i - 1] == '_')) {
            // 生文字列 r"…"・r#"…"#
            let mut j = i + 1;
            let mut hashes = 0;
            while j < b.len() && b[j] == '#' {
                hashes += 1;
                j += 1;
            }
            if b.get(j) != Some(&'"') {
                i += 1;
                continue;
            }
            j += 1;
            let start = j;
            loop {
                if j >= b.len() {
                    break;
                }
                if b[j] == '"' && (0..hashes).all(|k| b.get(j + 1 + k) == Some(&'#')) {
                    break;
                }
                j += 1;
            }
            out.push(b[start..j.min(b.len())].iter().collect());
            i = j + 1 + hashes;
        } else if c == '"' {
            let mut j = i + 1;
            let mut t = String::new();
            while j < b.len() && b[j] != '"' {
                if b[j] == '\\' {
                    j += 1;
                }
                if j < b.len() {
                    t.push(b[j]);
                }
                j += 1;
            }
            out.push(t);
            i = j + 1;
        } else if c == '\'' {
            // 文字リテラル（'x'・'\n'・'"'）。ライフタイム（'a）は閉じの ' がないので1文字だけ進む
            if next == Some('\\') {
                let mut j = i + 3;
                while j < b.len() && b[j] != '\'' {
                    j += 1;
                }
                i = j + 1;
            } else if b.get(i + 2) == Some(&'\'') {
                i += 3;
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}
