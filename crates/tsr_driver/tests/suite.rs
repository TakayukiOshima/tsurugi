//! テストスイート（詳細設計書 17.1）：適合テスト・借用検査の反例集・UI テスト・差分テスト
//! 各テストは tests/ 以下のファイルから生成する。UI のスナップショット更新は TSR_BLESS=1。

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests")
}

fn tsr() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tsr"));
    c.env("NO_COLOR", "1").env_remove("TSR_BACKTRACE");
    c
}

fn files(dir: &str) -> Vec<PathBuf> {
    let mut out = vec![];
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        let mut es: Vec<PathBuf> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().path()).collect();
        es.sort();
        for p in es {
            if p.is_dir() {
                walk(&p, out)
            } else if p.extension().map(|e| e == "tsr").unwrap_or(false) {
                out.push(p)
            }
        }
    }
    walk(&root().join(dir), &mut out);
    out
}

fn header(src: &str, key: &str) -> Option<String> {
    src.lines().find_map(|l| l.trim().strip_prefix(&format!("// {}:", key)).map(|s| s.trim().to_string()))
}

fn output_text(o: &std::process::Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}

fn run_expect(dir: &str) {
    let mut failures = vec![];
    let fs = files(dir);
    assert!(!fs.is_empty());
    for f in &fs {
        let src = std::fs::read_to_string(f).unwrap();
        let exp = header(&src, "expect").expect("missing // expect: header");
        let mut cmd = tsr();
        if let Some(env) = header(&src, "run-env") {
            if let Some((k, v)) = env.split_once('=') {
                cmd.env(k, v);
            }
        }
        let out = cmd.env("TSR_LANG", "en").arg(if exp == "ok" { "run" } else { "check" }).arg(f).output().unwrap();
        let text = output_text(&out);
        let ok = if exp == "ok" {
            out.status.success()
        } else {
            let code = exp.trim_start_matches("error").trim();
            !out.status.success() && text.contains(&format!("error[{}]", code))
        };
        if !ok {
            failures.push(format!("{} (expected {}):\n{}", f.display(), exp, text));
        }
    }
    assert!(failures.is_empty(), "{} of {} failed:\n{}", failures.len(), fs.len(), failures.join("\n"));
}

#[test]
fn conformance() {
    run_expect("conformance");
}

/// 拒否されるべきプログラム：1件でも通れば失敗（詳細設計書 17.2）
#[test]
fn borrowck_reject() {
    run_expect("borrowck-reject");
}

/// 診断メッセージのスナップショット（日英）
#[test]
fn ui() {
    let mut failures = vec![];
    for f in files("ui") {
        for lang in ["en", "ja"] {
            let out = tsr().env("TSR_LANG", lang).current_dir(f.parent().unwrap()).arg("check").arg(f.file_name().unwrap()).output().unwrap();
            let got = output_text(&out);
            let snap = f.with_extension(format!("stderr.{}", lang));
            let want = std::fs::read_to_string(&snap).unwrap_or_default();
            if got != want {
                if std::env::var("TSR_BLESS").is_ok() {
                    std::fs::write(&snap, &got).unwrap();
                } else {
                    failures.push(format!("{} [{}]:\n--- want\n{}\n--- got\n{}", f.display(), lang, want, got));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// 差分テスト：同じプログラムを Cranelift・LLVM・MIR インタプリタで実行し、出力を照合する
#[test]
fn differential() {
    let mut failures = vec![];
    for f in files("run") {
        let want = std::fs::read_to_string(f.with_extension("out")).unwrap_or_default();
        // `// backends: native` の試験は、インタプリタが扱わない C の関数を呼ぶので機械語の2つだけで照合する
        let native_only = std::fs::read_to_string(&f).map(|s| s.lines().take(3).any(|l| l.trim() == "// backends: native")).unwrap_or(false);
        let modes: &[&str] = if native_only { &["--backend=fast", "--backend=llvm"] } else { &["--backend=fast", "--backend=llvm", "--interp"] };
        for mode in modes.iter().copied() {
            let out = tsr().current_dir(f.parent().unwrap()).arg("run").arg(mode).arg(f.file_name().unwrap()).output().unwrap();
            let got = format!("{}[exit {}]\n", output_text(&out), out.status.code().unwrap_or(134));
            if got != want {
                failures.push(format!("{} {}:\n--- want\n{}--- got\n{}", f.display(), mode, want, got));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
