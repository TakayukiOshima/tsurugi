//! 英語を原文とし、日本語訳の欠落を検出する（詳細設計書 15.3、N-Q-03）
use tsr_diag::catalog::{catalog, Lang};

#[test]
fn japanese_translation_is_complete() {
    let c = catalog();
    let mut missing: Vec<&String> = c.keys(Lang::En).into_iter().filter(|k| !c.has(Lang::Ja, k)).collect();
    missing.sort();
    assert!(missing.is_empty(), "missing Japanese translations: {:?}", missing);
}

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
            for part in s.split('"').skip(1).step_by(2) {
                let is_id = ["syntax-", "resolve-", "typeck-", "borrowck-", "comptime-", "unsafe-", "lint-", "driver-", "audit-"]
                    .iter()
                    .any(|pre| part.starts_with(pre))
                    && part.chars().all(|c| c.is_ascii_lowercase() || c == '-' || c == '.' || c.is_ascii_digit());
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
