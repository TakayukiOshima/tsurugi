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

/// tests/run のプログラムを実行する。同じ名前の `.in` があれば、その内容を標準入力に渡す（なければ空の標準入力）
fn output_with_input(c: &mut std::process::Command, f: &Path) -> std::process::Output {
    let input = std::fs::read(f.with_extension("in")).unwrap_or_default();
    c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut sin = child.stdin.take().unwrap();
    let w = std::thread::spawn(move || {
        use std::io::Write;
        let _ = sin.write_all(&input);
    });
    let out = child.wait_with_output().unwrap();
    let _ = w.join();
    out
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
            let out = output_with_input(tsr().current_dir(f.parent().unwrap()).arg("run").arg(mode).arg(f.file_name().unwrap()), &f);
            let got = format!("{}[exit {}]\n", output_text(&out), out.status.code().unwrap_or(134));
            if got != want {
                failures.push(format!("{} {}:\n--- want\n{}--- got\n{}", f.display(), mode, want, got));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// 再現可能なビルド（N-S-05）：同じソースを深さの異なる2つのディレクトリでビルドすると、デバッグ・リリース・
/// Cranelift・LLVM・静的リンクのどれでも、実行ファイルがビット単位で一致する（パス・時刻・ハッシュ表の順序を埋め込まない）。
/// リポジトリ全体とすべてのパッケージの検査は scripts/check_repro.py
#[test]
fn reproducible() {
    let src = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run/task_group.tsr")).unwrap();
    let base = std::env::temp_dir().join(format!("tsr-repro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dirs = [base.join("a"), base.join("bb/ccc/dddd")];
    for d in &dirs {
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("Tsurugi.toml"), "[package]\nname = \"repro\"\nversion = \"0.1.0\"\nedition = \"2031\"\n").unwrap();
        std::fs::write(d.join("src/main.tsr"), &src).unwrap();
    }
    let mut modes: Vec<Vec<&str>> = vec![vec![], vec!["--release"], vec!["--backend=llvm"], vec!["--static", "--release"]];
    if Command::new("musl-gcc").arg("--version").output().map(|o| o.status.success()).unwrap_or(false) {
        modes.push(vec!["--static"]);
    }
    let mut failures = vec![];
    for m in &modes {
        let mut sums = vec![];
        for (i, d) in dirs.iter().enumerate() {
            let mut c = tsr();
            c.arg("build").args(m).current_dir(d);
            if i == 1 {
                c.env("TZ", "Asia/Tokyo").env("SOURCE_DATE_EPOCH", "1").env("LC_ALL", "C");
            }
            let o = c.output().unwrap();
            assert!(o.status.success(), "build {:?} failed:\n{}", m, output_text(&o));
            let prof = if m.contains(&"--release") { "release" } else { "debug" };
            sums.push(std::fs::read(d.join("target").join(prof).join("repro")).unwrap());
        }
        if sums[0] != sums[1] {
            failures.push(format!("{:?}", m));
        }
    }
    let _ = std::fs::remove_dir_all(&base);
    assert!(failures.is_empty(), "builds differ between directories: {}", failures.join(", "));
}

/// debug_assert（§13.3 条項 13.3a）：デバッグビルドと `tsr test` では検査して引数を評価し、リリースビルドでは評価しない。
/// `@cfg(debug_assertions)` も同じ。マニフェストの `[profile.*] debug-assertions` で入れ替えられる
#[test]
fn debug_assertions_profiles() {
    let dir = std::env::temp_dir().join(format!("tsr-dbgassert-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let head = "[package]\nname = \"da\"\nversion = \"0.1.0\"\nedition = \"2031\"\n";
    std::fs::write(
        dir.join("src/main.tsr"),
        "fn bump(n: &mut i32) -> bool { *n += 1; true }\n@cfg(debug_assertions)\nfn mode() -> &'static str { \"checked\" }\n@cfg(not(debug_assertions))\nfn mode() -> &'static str { \"unchecked\" }\nfn main() {\n    let mut n = 0\n    debug_assert(bump(&mut n))\n    println(\"{} {}\", mode(), n)\n    debug_assert_eq(n + 1, 3, \"n = {n}\")\n    println(\"end\")\n}\n@test\nfn t() { debug_assert(1 > 2, \"in test\") }\n",
    )
    .unwrap();
    let run = |args: &[&str]| {
        let o = tsr().arg("run").args(args).current_dir(&dir).output().unwrap();
        format!("{}[exit {}]", output_text(&o).replace(&dir.display().to_string(), ""), o.status.code().unwrap_or(134))
    };
    let checked = ["checked 1\n", "panic at <da>/src/main.tsr:10:5: assertion `left == right` failed: n = 1\n  left: 2\n right: 3\n"];
    std::fs::write(dir.join("Tsurugi.toml"), head).unwrap();
    for m in [&[][..], &["--interp"][..]] {
        let got = run(m);
        assert!(checked.iter().all(|c| got.contains(c)) && !got.contains("end") && got.ends_with("[exit 134]"), "debug {:?}:\n{}", m, got);
    }
    assert_eq!(run(&["--release"]), "unchecked 0\nend\n[exit 0]");
    let o = tsr().arg("test").current_dir(&dir).output().unwrap();
    assert!(!o.status.success() && output_text(&o).contains("in test"), "tsr test:\n{}", output_text(&o));
    std::fs::write(dir.join("Tsurugi.toml"), format!("{}\n[profile.debug]\ndebug-assertions = false\n\n[profile.release]\ndebug-assertions = true\n", head)).unwrap();
    assert_eq!(run(&[]), "unchecked 0\nend\n[exit 0]");
    let got = run(&["--release"]);
    assert!(checked.iter().all(|c| got.contains(c)) && !got.contains("end") && got.ends_with("[exit 134]"), "release with debug-assertions:\n{}", got);
    let _ = std::fs::remove_dir_all(&dir);
}

/// リリースビルドの分割（§15.4.2）：`TSR_CODEGEN_UNITS` でモジュールを分けて並列に最適化し、ThinLTO でリンクしても、
/// 1 つのモジュールのときと同じ出力になり、ディレクトリとスレッドの数（`TSR_JOBS`）によらず実行ファイルがビット単位で一致する。
/// 変更のない単位は次のビルドで最適化し直さない。llvm-split か ld.lld がなければ飛ばす
#[test]
fn release_codegen_units() {
    let have = |t: &str| ["", "-18", "-17", "-16"].iter().any(|v| Command::new(format!("{}{}", t, v)).arg("--version").output().map(|o| o.status.success()).unwrap_or(false));
    if !have("llvm-split") || Command::new("ld.lld").arg("--version").output().map(|o| !o.status.success()).unwrap_or(true) {
        eprintln!("llvm-split or ld.lld not found; release_codegen_units skipped");
        return;
    }
    let src = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run/task_group.tsr")).unwrap();
    let base = std::env::temp_dir().join(format!("tsr-cgu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dirs = [base.join("one"), base.join("a"), base.join("bb/ccc/dddd")];
    for d in &dirs {
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("Tsurugi.toml"), "[package]\nname = \"cgu\"\nversion = \"0.1.0\"\nedition = \"2031\"\n").unwrap();
        std::fs::write(d.join("src/main.tsr"), &src).unwrap();
    }
    let mut modes: Vec<Vec<&str>> = vec![vec!["--release"]];
    if Command::new("musl-gcc").arg("--version").output().map(|o| o.status.success()).unwrap_or(false) {
        modes.push(vec!["--release", "--static"]);
    }
    for m in &modes {
        let build = |d: &Path, units: &str, jobs: &str| {
            let o = tsr().arg("build").args(m).env("TSR_CODEGEN_UNITS", units).env("TSR_JOBS", jobs).current_dir(d).output().unwrap();
            assert!(o.status.success(), "build {:?} (units {}) failed:\n{}", m, units, output_text(&o));
            d.join("target/release/cgu")
        };
        let run = |exe: &Path| {
            let o = Command::new(exe).output().unwrap();
            assert!(o.status.success(), "{:?} failed: {}", exe, output_text(&o));
            o.stdout
        };
        let single = run(&build(&dirs[0], "1", "4"));
        assert!(!dirs[0].join("target/release/llvm/cgu").exists(), "a single unit must not be split");
        let a = build(&dirs[1], "4", "1");
        let b = build(&dirs[2], "4", "3");
        for i in 0..4 {
            assert!(dirs[1].join(format!("target/release/llvm/cgu/part{}.o", i)).exists(), "unit {} missing", i);
        }
        assert_eq!(run(&a), single, "{:?}: split build prints something else", m);
        assert!(std::fs::read(&a).unwrap() == std::fs::read(&b).unwrap(), "{:?}: split builds differ between directories or job counts", m);
        // 何も変えずに作り直すと、各単位のビットコードは使い回す（更新時刻が変わらない）
        let stamp = |i: usize| std::fs::metadata(dirs[1].join(format!("target/release/llvm/cgu/part{}.o", i))).unwrap().modified().unwrap();
        let before: Vec<_> = (0..4).map(stamp).collect();
        let _ = std::fs::remove_file(dirs[1].join("target/release/llvm/cgu/split.key"));
        let _ = std::fs::remove_dir_all(dirs[1].join("target/release/incremental"));
        let _ = build(&dirs[1], "4", "2");
        let after: Vec<_> = (0..4).map(stamp).collect();
        assert_eq!(before, after, "unchanged units were optimized again");
        assert!(std::fs::read(&a).unwrap() == std::fs::read(&b).unwrap());
        for d in &dirs {
            let _ = std::fs::remove_dir_all(d.join("target"));
        }
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// 静的リンク（N-P-07）：musl があれば `--static` は musl でリンクし、同じプログラムが同じ出力になる。
/// 小さなプログラムは 300 KB 以内（glibc の静的リンクでは約 1 MB）
#[test]
fn static_musl() {
    let found = Command::new("musl-gcc").arg("--version").output().map(|o| o.status.success()).unwrap_or(false);
    if !found {
        eprintln!("musl-gcc not found: static_musl skipped");
        return;
    }
    let mut failures = vec![];
    for f in files("run") {
        let want = std::fs::read_to_string(f.with_extension("out")).unwrap_or_default();
        let out = output_with_input(tsr().current_dir(f.parent().unwrap()).arg("run").arg("--backend=llvm").arg("--static").arg(f.file_name().unwrap()), &f);
        let got = format!("{}[exit {}]\n", output_text(&out), out.status.code().unwrap_or(134));
        if got != want {
            failures.push(format!("{} --static:\n--- want\n{}--- got\n{}", f.display(), want, got));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let dir = std::env::temp_dir().join(format!("tsr-static-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Tsurugi.toml"), "[package]\nname = \"small\"\nversion = \"0.1.0\"\nedition = \"2031\"\n").unwrap();
    std::fs::write(dir.join("src/main.tsr"), "fn main() {\n    let mut v = Vec[u64].new()\n    for i in 0..10 { v.push(i * i) }\n    println(\"sum {}\", v.iter().sum[u64]())\n}\n").unwrap();
    let o = tsr().arg("build").arg("--release").arg("--static").current_dir(&dir).output().unwrap();
    assert!(o.status.success(), "static build failed:\n{}", output_text(&o));
    let exe = dir.join("target/release/small");
    let size = std::fs::metadata(&exe).unwrap().len();
    let run = Command::new(&exe).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&run.stdout), "sum 285\n");
    let elf = std::fs::read(&exe).unwrap();
    // PT_INTERP（動的リンカ）がない：完全な静的リンク
    assert!(!elf.windows(16).any(|w| w == b"/lib64/ld-linux-"), "not statically linked");
    assert!(size <= 300 * 1024, "static binary is {} bytes (N-P-07: 300 KB)", size);
    let _ = std::fs::remove_dir_all(&dir);
}

/// std = "core"（フリースタンディング）：ヒープを使うとコンパイル時に拒否され（LR-07）、
/// 使わなければ @panic_handler を入口とともにベアメタル向けにリンクできる（LR-01、LR-03）
#[test]
fn core_layer() {
    let dir = std::env::temp_dir().join(format!("tsr-core-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Tsurugi.toml"),
        "[package]\nname = \"bare\"\nversion = \"0.1.0\"\nedition = \"2031\"\nstd = \"core\"\n\n[target]\nkind = \"freestanding\"\nentry = \"_start\"\n",
    )
    .unwrap();
    let ok_src = "static mut N: u64 = 0\n@panic_handler\nfn ph(m: &str, l: &str) -> ! { loop {} }\n@export\nextern \"C\" fn _start() -> ! {\n    let a = [1u64, 2, 3]\n    // SAFETY: 単一スレッド\n    unsafe { N = a[1] }\n    loop { unsafe { asm(\"hlt\", \"\") } }\n}\n";
    std::fs::write(dir.join("src/main.tsr"), ok_src).unwrap();
    let o = tsr().arg("build").current_dir(&dir).output().unwrap();
    assert!(o.status.success(), "core build failed:\n{}", output_text(&o));
    let elf = std::fs::read(dir.join("target/debug/bare")).unwrap();
    assert_eq!(&elf[0..4], b"\x7fELF");
    // ヒープ（Vec）を使うと E5010
    let bad = ok_src.replace("let a = [1u64, 2, 3]", "let mut a = Vec[u64].new()\n    a.push(1)\n    a.push(2)");
    std::fs::write(dir.join("src/main.tsr"), bad).unwrap();
    let o = tsr().arg("build").current_dir(&dir).output().unwrap();
    assert!(!o.status.success() && output_text(&o).contains("E5010"), "expected E5010:\n{}", output_text(&o));
    // @panic_handler がなければ E5011
    std::fs::write(dir.join("src/main.tsr"), "@export\nextern \"C\" fn _start() -> ! { loop {} }\n").unwrap();
    let o = tsr().arg("build").current_dir(&dir).output().unwrap();
    assert!(!o.status.success() && output_text(&o).contains("E5011"), "expected E5011:\n{}", output_text(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

/// パッケージの層（§12.2 `package.std`）：core ＜ alloc ＜ full。上の層の標準ライブラリの関数の呼出しと
/// シグネチャの型は、ライブラリのパッケージでも拒否し（core は E5010、alloc は E5012）、上の層のパッケージへの
/// 依存も拒否する。std = "alloc" の実行ファイルはヒープを使えるが OS は使えない
#[test]
fn std_layers() {
    let dir = std::env::temp_dir().join(format!("tsr-layers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for p in ["corelib", "alloclib", "app", "aapp"] {
        std::fs::create_dir_all(dir.join(p).join("src")).unwrap();
    }
    let toml = |name: &str, std: &str, deps: &str| format!("[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"2031\"\nstd = \"{}\"\n\n[dependencies]\n{}", name, std, deps);
    let w = |p: &str, s: &str| std::fs::write(dir.join(p), s).unwrap();
    w("corelib/Tsurugi.toml", &toml("corelib", "core", ""));
    let core_ok = "pub fn sum(xs: &[]u64) -> u64 {\n    let mut t: u64 = 0\n    for x in xs { t += *x }\n    if t > 1000000 { panic(\"too big: {}\", t) }\n    t\n}\n";
    w("corelib/src/lib.tsr", core_ok);
    w("alloclib/Tsurugi.toml", &toml("alloclib", "alloc", "corelib = { path = \"../corelib\" }\n"));
    let alloc_ok = "use corelib.sum\n\npub fn squares(n: u64) -> Vec[u64] {\n    let mut v = Vec.new()\n    for i in 0..n { v.push(i * i) }\n    v\n}\n\npub fn total(n: u64) -> u64 {\n    let v = squares(n)\n    sum(v.as_slice())\n}\n\npub fn show(n: u64) -> String {\n    format(\"<{}>\", n)\n}\n";
    w("alloclib/src/lib.tsr", alloc_ok);
    w("app/Tsurugi.toml", &toml("app", "full", "alloclib = { path = \"../alloclib\" }\n"));
    w("app/src/main.tsr", "use alloclib.{total, show}\n\nfn main() {\n    println(\"{} {}\", total(5), show(7))\n}\n");
    let build = |p: &str| {
        let o = tsr().arg("build").current_dir(dir.join(p)).output().unwrap();
        (o.status.success(), output_text(&o))
    };
    let (ok, text) = build("app");
    assert!(ok, "{}", text);
    let out = Command::new(dir.join("app/target/debug/app")).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "30 <7>\n");
    // core のライブラリがヒープを使う（本体・シグネチャ）
    w("corelib/src/lib.tsr", &format!("{}\npub fn bad() -> usize {{\n    let mut v = Vec[u64].new()\n    v.push(1)\n    v.len()\n}}\n", core_ok));
    let (ok, text) = build("app");
    assert!(!ok && text.contains("E5010") && text.contains("Vec[T].new"), "{}", text);
    w("corelib/src/lib.tsr", &format!("{}\npub fn keep(v: &Vec[u64]) -> u64 {{\n    0\n}}\n", core_ok));
    let (ok, text) = build("app");
    assert!(!ok && text.contains("E5010") && text.contains("std.vec.Vec"), "{}", text);
    w("corelib/src/lib.tsr", core_ok);
    // alloc のライブラリが OS を使う（出力・ファイル）
    w("alloclib/src/lib.tsr", &format!("{}\npub fn hi() {{\n    println(\"hi\")\n}}\n", alloc_ok));
    let (ok, text) = build("app");
    assert!(!ok && text.contains("E5012") && text.contains("std.fmt"), "{}", text);
    w("alloclib/src/lib.tsr", &format!("{}\npub fn rd() -> bool {{\n    std.fs.read_to_string(\"x\").is_ok()\n}}\n", alloc_ok));
    let (ok, text) = build("app");
    assert!(!ok && text.contains("E5012") && text.contains("std.fs"), "{}", text);
    w("alloclib/src/lib.tsr", alloc_ok);
    // 上の層への依存
    w("corelib/Tsurugi.toml", &toml("corelib", "core", "alloclib = { path = \"../alloclib\" }\n"));
    let (ok, text) = build("app");
    assert!(!ok && text.contains("cannot depend on `alloclib`"), "{}", text);
    w("corelib/Tsurugi.toml", &toml("corelib", "core", ""));
    // 知らない層
    w("alloclib/Tsurugi.toml", &toml("alloclib", "heap", "corelib = { path = \"../corelib\" }\n"));
    let (ok, text) = build("app");
    assert!(!ok && text.contains("unknown package.std `heap`"), "{}", text);
    w("alloclib/Tsurugi.toml", &toml("alloclib", "alloc", "corelib = { path = \"../corelib\" }\n"));
    // std = "alloc" の実行ファイル：ヒープ・書式化・コレクションは使え、出力は使えない
    w("aapp/Tsurugi.toml", &toml("aapp", "alloc", "alloclib = { path = \"../alloclib\" }\n"));
    let amain = "use alloclib.{squares, total, show}\n\nfn main() {\n    let v: Vec[u64] = squares(4).iter().map(|x| x + 1).collect()\n    let mut m = HashMap.new()\n    m.insert(show(1), total(3))\n    assert(v.len() == 4 && m.len() == 1)\n}\n";
    w("aapp/src/main.tsr", amain);
    for rel in [false, true] {
        let mut c = tsr();
        c.arg("build").current_dir(dir.join("aapp"));
        if rel {
            c.arg("--release");
        }
        let o = c.output().unwrap();
        assert!(o.status.success(), "{}", output_text(&o));
        let exe = dir.join(if rel { "aapp/target/release/aapp" } else { "aapp/target/debug/aapp" });
        assert!(Command::new(exe).status().unwrap().success());
    }
    w("aapp/src/main.tsr", &amain.replace("    assert(", "    println(\"{}\", v.len())\n    assert("));
    let (ok, text) = build("aapp");
    assert!(!ok && text.contains("E5012"), "{}", text);
    // tsr test はホストで動かすので検査しない（§11.6c）
    w("corelib/src/lib.tsr", &format!("{}\n@test\nfn uses_vec() {{\n    let v = Vec.from([1u64, 2])\n    assert_eq(sum(v.as_slice()), 3)\n}}\n", core_ok));
    let o = tsr().arg("test").current_dir(dir.join("corelib")).output().unwrap();
    assert!(o.status.success(), "{}", output_text(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 再現可能ビルド：同じソースを 2 回 --release でビルドすると、LLVM IR が 1 バイトも違わない。
/// 解放処理（drop glue）を集める表が HashSet で、出力の順がプロセスごとに変わっていた（dyn の vtable が多いと現れる）
/// `tsr registry serve` を止める
struct Server(std::process::Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `pub(package)`（§3.8 条項 2a）：同じパッケージの別のモジュールからは使え、依存する別のパッケージからは
/// 項目（E1011・E1001）・フィールド（E1020）・メソッド（E1019）とも使えない
#[test]
fn pub_package_visibility() {
    let dir = std::env::temp_dir().join(format!("tsr-pubpkg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for p in ["lib/src", "app/src"] {
        std::fs::create_dir_all(dir.join(p)).unwrap();
    }
    let w = |p: &str, s: &str| std::fs::write(dir.join(p), s).unwrap();
    w("lib/Tsurugi.toml", "[package]\nname = \"lib\"\nversion = \"0.1.0\"\nedition = \"2031\"\n");
    w(
        "lib/src/lib.tsr",
        "pub(package) fn helper() -> i32 { 40 }\npub struct Point {\n    pub x: i32\n    pub(package) y: i32\n}\nimpl Point {\n    pub fn new() -> Point { Point { x: 1, y: inner.two() } }\n    pub(package) fn sum(&self) -> i32 { self.x + self.y }\n}\npub fn answer() -> i32 { helper() + Point.new().sum() - 3 }\n",
    );
    w("lib/src/inner.tsr", "pub(package) fn two() -> i32 { lib.helper() - 38 }\n");
    w("app/Tsurugi.toml", "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2031\"\n\n[dependencies]\nlib = { path = \"../lib\" }\n");
    let main = |body: &str| format!("use lib.{{answer, Point}}\n\nfn main() {{\n    let p = Point.new()\n    {}\n}}\n", body);
    w("app/src/main.tsr", &main("println(\"{} {}\", answer(), p.x)"));
    let o = tsr().arg("run").current_dir(dir.join("app")).output().unwrap();
    assert!(o.status.success(), "{}", output_text(&o));
    assert_eq!(String::from_utf8_lossy(&o.stdout), "40 1\n");
    for (body, code) in [
        ("let _ = lib.helper()", "E1011"),
        ("let _ = lib.inner.two()", "E1011"),
        ("let _ = p.y", "E1020"),
        ("let _ = Point { x: 1, y: 2 }", "E1020"),
        ("let _ = p.sum()", "E1019"),
    ] {
        w("app/src/main.tsr", &main(body));
        let o = tsr().arg("check").current_dir(dir.join("app")).output().unwrap();
        let text = output_text(&o);
        assert!(!o.status.success() && text.contains(code), "{}: expected {}:\n{}", body, code, text);
        if code != "E1011" {
            assert!(text.contains("pub(package)"), "{}: missing note:\n{}", body, text);
        }
    }
    w("app/src/main.tsr", "use lib.helper\n\nfn main() {\n    let _ = helper()\n}\n");
    let o = tsr().arg("check").current_dir(dir.join("app")).output().unwrap();
    assert!(!o.status.success() && output_text(&o).contains("E1001"), "{}", output_text(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn registries() {
    use std::io::BufRead;
    let dir = std::env::temp_dir().join(format!("tsr-registry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for p in ["lib/src", "app/src", "home"] {
        std::fs::create_dir_all(dir.join(p)).unwrap();
    }
    let w = |p: &str, s: &str| std::fs::write(dir.join(p), s).unwrap();
    let cfg = dir.join("config.toml");
    let env = |c: &mut Command, key: &str| {
        c.env("HOME", dir.join("home"))
            .env("TSR_CONFIG", &cfg)
            .env("TSR_CACHE", dir.join("cache"))
            .env("TSR_SIGNING_KEY", dir.join(key))
            .env_remove("TSR_REGISTRY")
            .env_remove("TSR_REGISTRY_INTERNAL");
    };
    let run = |args: &[&str], cwd: &str, key: &str| {
        let mut c = tsr();
        env(&mut c, key);
        let o = c.args(args).current_dir(dir.join(cwd)).output().unwrap();
        (o.status.success(), output_text(&o))
    };
    let serve = |name: &str| {
        let mut c = tsr();
        env(&mut c, "owner.key");
        let mut ch = c
            .args(["registry", "serve", &format!("--dir={}", dir.join(name).display()), "--addr=127.0.0.1:0"])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufReader::new(ch.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let url = line.trim().rsplit(' ').next().unwrap().to_string();
        assert!(url.starts_with("http://127.0.0.1:"), "{}", line);
        (Server(ch), url)
    };
    let lib = |v: &str, body: &str| {
        w("lib/Tsurugi.toml", &format!("[package]\nname = \"netlib\"\nversion = \"{}\"\nedition = \"2031\"\nlicense = \"MIT\"\n", v));
        w("lib/src/lib.tsr", body);
    };
    assert!(run(&["login"], ".", "owner.key").0 && run(&["login"], ".", "other.key").0);

    // ディレクトリのレジストリ（既定）
    w("config.toml", &format!("[registry]\ndefault = \"{}\"\n", dir.join("local").display()));
    lib("0.1.0", "pub fn get() -> i64 { 1 }\n");
    let (ok, text) = run(&["publish"], "lib", "owner.key");
    assert!(ok, "{}", text);
    w("app/Tsurugi.toml", "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2031\"\n");
    w("app/src/main.tsr", "use netlib\n\nfn main() {\n    println(\"v{}\", netlib.get())\n}\n");
    let (ok, text) = run(&["add", "netlib"], "app", "owner.key");
    assert!(ok && text.contains("netlib = \"0.1.0\""), "{}", text);
    let (ok, text) = run(&["run"], "app", "owner.key");
    assert!(ok && text.contains("v1"), "{}", text);
    let (ok, text) = run(&["yank", "netlib", "0.1.0"], ".", "other.key");
    assert!(!ok && text.contains("only the owner"), "{}", text);

    // ネットワーク越しのレジストリ（名前つき）
    let (srv, url) = serve("srv");
    w("config.toml", &format!("[registries]\ninternal = \"{}\"\n", url));
    for (v, n) in [("1.0.0", 10), ("1.1.0", 11)] {
        lib(v, &format!("pub fn get() -> i64 {{ {} }}\n", n));
        let (ok, text) = run(&["publish", "--registry=internal"], "lib", "owner.key");
        assert!(ok && text.contains(&format!("published netlib {}", v)), "{}", text);
    }
    let (ok, text) = run(&["publish", "--registry=internal"], "lib", "owner.key");
    assert!(!ok && text.contains("immutable"), "{}", text);
    lib("1.2.0", "pub fn get() -> i64 { 12 }\n");
    let (ok, text) = run(&["publish", "--registry=internal"], "lib", "other.key");
    assert!(!ok && text.contains("signing key differs"), "{}", text);
    let (ok, text) = run(&["yank", "netlib", "1.1.0", "--registry=internal"], ".", "owner.key");
    assert!(ok, "{}", text);
    w("app/Tsurugi.toml", "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2031\"\n\n[dependencies]\nnetlib = { version = \"1\", registry = \"internal\" }\n");
    let _ = std::fs::remove_file(dir.join("app/Tsurugi.lock"));
    let (ok, text) = run(&["run"], "app", "owner.key");
    assert!(ok && text.contains("v10"), "取り下げた 1.1.0 は選ばない: {}", text);
    let lock = std::fs::read_to_string(dir.join("app/Tsurugi.lock")).unwrap();
    assert!(lock.contains(&format!("source = \"registry+{}\"", url)) && lock.contains("version = \"1.0.0\""), "{}", lock);
    let unknown = run(&["add", "netlib", "--registry=nowhere"], "app", "owner.key");
    assert!(!unknown.0 && unknown.1.contains("unknown registry `nowhere`"), "{}", unknown.1);
    // サーバ上の内容が書き換えられたら取得を拒む
    let f = dir.join("srv/pkgs/netlib/1.0.0/src/lib.tsr");
    let orig = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, "pub fn get() -> i64 { 666 }\n").unwrap();
    let _ = std::fs::remove_dir_all(dir.join("cache"));
    let (ok, text) = run(&["run"], "app", "owner.key");
    assert!(!ok && text.contains("integrity check failed"), "{}", text);
    std::fs::write(&f, orig).unwrap();
    let (ok, text) = run(&["run"], "app", "owner.key");
    assert!(ok && text.contains("v10"), "{}", text);
    // ロックファイルと一致するキャッシュがあれば、サーバなしでビルドできる
    drop(srv);
    let (ok, text) = run(&["run"], "app", "owner.key");
    assert!(ok && text.contains("v10"), "{}", text);
    let _ = std::fs::remove_dir_all(dir.join("cache"));
    let (ok, text) = run(&["run"], "app", "owner.key");
    assert!(!ok && text.contains("cannot reach registry"), "{}", text);
    // 別の鍵で署名された同名のパッケージ（別のレジストリ）に切り替えると、署名者の変更として止まる
    let (_srv2, url2) = serve("srv2");
    w("config.toml", &format!("[registries]\ninternal = \"{}\"\n", url2));
    lib("1.0.0", "pub fn get() -> i64 { 10 }\n");
    let (ok, text) = run(&["publish", "--registry=internal"], "lib", "other.key");
    assert!(ok, "{}", text);
    let (ok, text) = run(&["run"], "app", "owner.key");
    assert!(!ok && text.contains("signer of `netlib` changed"), "{}", text);
    let (ok, text) = run(&["update", "--accept-signer"], "app", "owner.key");
    assert!(ok, "{}", text);
    let (ok, text) = run(&["run"], "app", "owner.key");
    assert!(ok && text.contains("v10"), "{}", text);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn release_build_is_deterministic() {
    let dir = std::env::temp_dir().join(format!("tsr-repro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Tsurugi.toml"), "[package]\nname = \"repro\"\nversion = \"0.1.0\"\nedition = \"2031\"\n").unwrap();
    // 解放の要らない型を &dyn で使う（vtable ごとに何もしない解放処理が要る）
    let mut src = String::from("trait Shape {\n    fn area(&self) -> u64\n}\nfn total(v: &[]&dyn Shape) -> u64 {\n    let mut t: u64 = 0\n    for s in v { t += s.area() }\n    t\n}\n");
    let mut body = String::from("fn main() {\n");
    let mut refs = vec![];
    for i in 0..12 {
        src.push_str(&format!("struct S{i} {{ n: u64 }}\nimpl Shape for S{i} {{\n    fn area(&self) -> u64 {{ self.n * {i} }}\n}}\n"));
        body.push_str(&format!("    let s{i} = S{i} {{ n: {i} }}\n"));
        refs.push(format!("&s{i}"));
    }
    body.push_str(&format!("    let v: [12]&dyn Shape = [{}]\n    println(\"{{}}\", total(&v))\n}}\n", refs.join(", ")));
    src.push_str(&body);
    std::fs::write(dir.join("src/main.tsr"), src).unwrap();
    let mut irs = vec![];
    for k in 0..3 {
        let ll = dir.join(format!("out{}.ll", k));
        let o = tsr().arg("build").arg("--release").arg("--emit-llvm").arg(&ll).current_dir(&dir).output().unwrap();
        assert!(o.status.success(), "build failed:\n{}", output_text(&o));
        irs.push(std::fs::read_to_string(&ll).unwrap());
    }
    assert!(irs[0] == irs[1] && irs[1] == irs[2], "LLVM IR differs between identical release builds");
    let _ = std::fs::remove_dir_all(&dir);
}

/// デバッグ情報（T-07）：LLVM・Cranelift のデバッグビルドとリリースビルドを gdb で動かし、行に止めて変数・引数・型を読めることを確かめる。
/// gdb がなければ飛ばす
#[test]
fn debuginfo() {
    if Command::new("gdb").arg("--version").output().map(|o| !o.status.success()).unwrap_or(true) {
        eprintln!("gdb not found; debuginfo test skipped");
        return;
    }
    let dir = std::env::temp_dir().join(format!("tsr-dbg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/debuginfo/main.tsr");
    std::fs::copy(&src, dir.join("main.tsr")).unwrap();
    // LLVM と Cranelift（既定の速いバックエンド）の両方で、同じ表示になること
    for backend in ["--backend=llvm", "--backend=fast"] {
        let o = tsr().arg("build").arg(backend).arg("main.tsr").current_dir(&dir).output().unwrap();
        assert!(o.status.success(), "build failed:\n{}", output_text(&o));
        let cmds = [
            "break main.tsr:28",
            "break area",
            "break opt",
            "run",
            "info args",
            "print *s",
            "continue",
            "info locals",
            "print p.x + p.y",
            "continue",
            "info args",
            "continue",
            "info args",
            "bt",
        ];
        let mut g = Command::new("gdb");
        g.arg("-q").arg("-batch").arg("-nx");
        for c in cmds {
            g.arg("-ex").arg(c);
        }
        let out = g.arg("./main").current_dir(&dir).output().unwrap();
        let text = output_text(&out);
        for want in [
            "area (s=",
            "scale=2",
            "Shape.Rect{w: 5, h: 6}",
            "p = Point {x: 3, y: -4}",
            "name = \"tsurugi\"",
            "arr = [1, 2, 3, 4]",
            "t = (7, true, 122 'z')",
            "v = Vec[u32] {ptr: ",
            "$2 = -1",
            "o = Option[&Point].Some(",
            "r = Result[u32, String].Err(String {vec: Vec[u8] {",
            "w = Wrap (9, -1)",
            "o = Option[&Point].None",
            "r = Result[u32, String].Ok(1)",
            "in more () at main.tsr:",
        ] {
            assert!(text.contains(want), "{}: gdb output lacks `{}`:\n{}", backend, want, text);
        }
    }
    // AArch64（§15.3）：qemu-user の gdb サーバにつなぎ、x86_64 と同じ表示になること（gdb-multiarch がなければ飛ばす）
    if aarch64_available() && Command::new("gdb-multiarch").arg("--version").output().map(|o| o.status.success()).unwrap_or(false) {
        for (k, backend) in ["--backend=fast", "--backend=llvm"].iter().enumerate() {
            let o = tsr().arg("build").arg("--target=aarch64").arg(backend).arg("main.tsr").current_dir(&dir).output().unwrap();
            assert!(o.status.success(), "aarch64 build failed:\n{}", output_text(&o));
            let port = 20000 + (std::process::id() % 20000) as u16 + k as u16;
            let mut q = Command::new("qemu-aarch64")
                .args(["-g", &port.to_string(), "./main"])
                .env("QEMU_LD_PREFIX", "/usr/aarch64-linux-gnu")
                .current_dir(&dir)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(500));
            let mut g = Command::new("gdb-multiarch");
            g.args(["-q", "-batch", "-nx", "-ex", "set sysroot /usr/aarch64-linux-gnu", "-ex", "file ./main", "-ex", &format!("target remote :{}", port)]);
            for c in ["break main.tsr:28", "break area", "break opt", "continue", "info args", "print *s", "continue", "info locals", "print p.x + p.y", "continue", "info args", "continue", "info args", "bt", "kill"] {
                g.arg("-ex").arg(c);
            }
            let out = g.current_dir(&dir).output().unwrap();
            let _ = q.kill();
            let _ = q.wait();
            let text = output_text(&out);
            for want in [
                "area (s=",
                "scale=2",
                "Shape.Rect{w: 5, h: 6}",
                "p = Point {x: 3, y: -4}",
                "name = \"tsurugi\"",
                "arr = [1, 2, 3, 4]",
                "t = (7, true, 122 'z')",
                "$2 = -1",
                "o = Option[&Point].Some(",
                "w = Wrap (9, -1)",
                "o = Option[&Point].None",
                "r = Result[u32, String].Ok(1)",
                "in more () at main.tsr:",
            ] {
                assert!(text.contains(want), "aarch64 {}: gdb output lacks `{}`:\n{}", backend, want, text);
            }
        }
    } else {
        eprintln!("qemu-aarch64 or gdb-multiarch not found: aarch64 part of debuginfo skipped");
    }
    // リリースビルド：`[profile.release] debug = true` で行と変数の情報を出す（最適化後も関数の中の行に止まる）
    let rel = dir.join("rel");
    std::fs::create_dir_all(rel.join("src")).unwrap();
    std::fs::write(rel.join("Tsurugi.toml"), "[package]\nname = \"rel\"\nversion = \"0.1.0\"\nedition = \"2031\"\n\n[profile.release]\ndebug = true\n").unwrap();
    std::fs::write(
        rel.join("src/main.tsr"),
        "struct P { x: i64, y: i64 }\nfn work(n: i64) -> i64 {\n    let p = P { x: n, y: n * 2 }\n    let mut acc = 0\n    for i in 0..p.y { acc += i * p.x }\n    acc\n}\nfn main() {\n    let v = work(std.env.args().len() as i64 + 40)\n    println(\"{}\", v)\n}\n",
    )
    .unwrap();
    let o = tsr().arg("build").arg("--release").current_dir(&rel).output().unwrap();
    assert!(o.status.success(), "release build failed:\n{}", output_text(&o));
    let out = Command::new("gdb").args(["-q", "-batch", "-nx", "-ex", "break main.tsr:5", "-ex", "run", "-ex", "bt"]).arg("./target/release/rel").current_dir(&rel).output().unwrap();
    let text = output_text(&out);
    assert!(text.contains("Breakpoint 1, ") && text.contains("work (") && text.contains("main.tsr:5"), "release gdb output:\n{}", text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// [native.<OS>]：出力の対象の OS のときだけリンクするライブラリを足す（§12.2）
#[test]
fn native_per_os() {
    let dir = std::env::temp_dir().join(format!("tsr-native-os-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    // Linux では libm の cos を使い、Windows 用の存在しないライブラリはリンクしない
    std::fs::write(
        dir.join("Tsurugi.toml"),
        "[package]\nname = \"native_os\"\nversion = \"0.1.0\"\nedition = \"2031\"\n\n[native.linux]\nlink = [\"m\"]\n\n[native.windows]\nlink = [\"no_such_windows_library\"]\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/main.tsr"), "extern \"C\" {\n    fn cos(x: f64) -> f64\n}\n\nfn main() {\n    // SAFETY: libm の純粋な関数\n    let c = unsafe { cos(0.0) }\n    println(\"{}\", c == 1.0)\n}\n").unwrap();
    let o = tsr().arg("run").arg("--backend=llvm").current_dir(&dir).output().unwrap();
    assert_eq!(output_text(&o).trim(), "true", "{}", output_text(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

/// @cfg(test)：tsr test のビルドでだけ真になり、tsr build では偽になる（§3.12）
#[test]
fn cfg_test_predicate() {
    let dir = std::env::temp_dir().join(format!("tsr-cfg-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Tsurugi.toml"), "[package]\nname = \"cfg_demo\"\nversion = \"0.1.0\"\nedition = \"2031\"\n").unwrap();
    std::fs::write(
        dir.join("src/main.tsr"),
        "@cfg(test)\nfn mode() -> &'static str { \"test\" }\n@cfg(not(test))\nfn mode() -> &'static str { \"build\" }\n\n// 試験のときだけある補助\n@cfg(test)\nfn helper() -> i32 { 41 }\n\nfn main() { println(\"{}\", mode()) }\n\n@test\nfn in_test_mode() {\n    assert(mode() == \"test\")\n    assert(helper() + 1 == 42)\n}\n",
    )
    .unwrap();
    let o = tsr().arg("test").current_dir(&dir).output().unwrap();
    let text = output_text(&o);
    assert!(o.status.success() && text.contains("1 passed"), "{}", text);
    let o = tsr().arg("run").current_dir(&dir).output().unwrap();
    assert_eq!(output_text(&o).trim(), "build");
    let _ = std::fs::remove_dir_all(&dir);
}

/// tsr test：プロパティベーステスト（@property、反例の縮小）・ドキュメント内テスト・@should_panic（T-09）
#[test]
fn testing() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/testing");
    for backend in ["--backend=fast", "--backend=llvm"] {
        let dir = std::env::temp_dir().join(format!("tsr-testing-{}-{}", std::process::id(), &backend[10..]));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::copy(src.join("Tsurugi.toml"), dir.join("Tsurugi.toml")).unwrap();
        std::fs::copy(src.join("src/lib.tsr"), dir.join("src/lib.tsr")).unwrap();
        let o = tsr().arg("test").arg(backend).current_dir(&dir).env_remove("TSR_PROPTEST_SEED").env_remove("TSR_PROPTEST_CASES").output().unwrap();
        let text = output_text(&o);
        assert_eq!(o.status.code(), Some(101), "{}:\n{}", backend, text);
        for want in [
            "running 13 test(s)",
            "test testing_demo.panics_ok ... ok",
            "test testing_demo.does_not_panic ... FAILED",
            "test did not panic as expected (@should_panic)",
            "test testing_demo.add_commutes ... ok",
            "test testing_demo.sorted_is_sorted ... ok",
            "test testing_demo.rev_rev ... ok",
            "test testing_demo.below_fifty ... FAILED",
            "minimal counterexample (2 shrinks): 50\n",
            "test testing_demo.short_vec ... FAILED",
            "): [0, 0, 0]\n",
            "assertion failed: v.len() < 3",
            "test testing_demo.module (doc, line 4) ... ok",
            "test testing_demo.add (doc, line 10) ... ok",
            "test testing_demo.add (doc, line 17) ... ok",
            "test testing_demo.twice (doc, line 27) ... ok",
            "test testing_demo.twice (doc, line 34) ... ok",
            "test testing_demo.bump (doc, line 55) ... ok",
            "test result: FAILED. 10 passed; 3 failed",
        ] {
            assert!(text.contains(want), "{}: output lacks `{}`:\n{}", backend, want, text);
        }
        // シードを変えても同じ最小の反例に縮む
        let o = tsr().arg("test").arg(backend).arg("below_fifty").current_dir(&dir).env("TSR_PROPTEST_SEED", "12345").output().unwrap();
        let text = output_text(&o);
        assert!(text.contains("(seed 12345)") && text.contains("): 50\n"), "{}:\n{}", backend, text);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 増分コンパイル（§15.4.1）：関数ごとの機械語の再利用、入力が同じときのビルドの省略、
/// 使い回しても初めからビルドしたものとビット単位で同じ実行ファイルになること
#[test]
fn incremental() {
    let dir = std::env::temp_dir().join(format!("tsr-incremental-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Tsurugi.toml"), "[package]\nname = \"incr_demo\"\nversion = \"0.1.0\"\nedition = \"2031\"\n").unwrap();
    let main = |greet: &str, extra: bool| {
        let mut s = String::from("use incr_demo.shapes.{Shape, area}\n\nfn greeting() -> String {\n");
        s.push_str(&format!("    String.from(\"{}\")\n}}\n\n", greet));
        s.push_str("fn main() {\n    let v = [Shape.Square(3), Shape.Rect(2, 5)]\n    let mut total = 0\n    for s in v {\n        total += area(&s)\n    }\n");
        s.push_str("    println(\"{} {}\", greeting(), total)\n");
        if extra {
            s.push_str("    println(\"extra\")\n");
        }
        s.push_str("}\n");
        s
    };
    std::fs::write(dir.join("src/main.tsr"), main("hello", false)).unwrap();
    std::fs::write(dir.join("src/shapes.tsr"), "pub enum Shape {\n    Square(i64),\n    Rect(i64, i64),\n}\n\npub fn area(s: &Shape) -> i64 {\n    match s {\n        Shape.Square(a) => a * a,\n        Shape.Rect(w, h) => w * h,\n    }\n}\n").unwrap();
    let build = || {
        let o = tsr().arg("build").arg("--timings").current_dir(&dir).env_remove("TSR_INCREMENTAL").output().unwrap();
        let text = output_text(&o);
        assert!(o.status.success(), "{}", text);
        text
    };
    let stat = |text: &str| -> (usize, usize) {
        let line = text.lines().find(|l| l.starts_with("incremental: ") && l.contains("reused") && !l.contains("borrow check") && !l.contains("typeck+MIR")).unwrap_or_else(|| panic!("no incremental line:\n{}", text));
        let nums: Vec<usize> = line.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
        (nums[0], nums[1])
    };
    // 型検査と MIR の構築の使い回し（§15.4.1）：(使い回した数, 型検査した数)
    let front = |text: &str| -> (usize, usize) {
        let line = text.lines().find(|l| l.starts_with("incremental: typeck+MIR")).unwrap_or_else(|| panic!("no typeck+MIR line:\n{}", text));
        let nums: Vec<usize> = line.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
        (nums[0], nums[1])
    };
    let exe = dir.join("target/debug/incr_demo");
    let run = || String::from_utf8(Command::new(&exe).output().unwrap().stdout).unwrap();
    let sha = |p: &Path| std::fs::read(p).unwrap();
    // 1 回目：すべてコンパイルする
    let t1 = build();
    let (r1, c1) = stat(&t1);
    assert_eq!(r1, 0, "{}", t1);
    let (fr1, fb1) = front(&t1);
    assert!(fr1 == 0 && fb1 > 10, "{}", t1);
    assert!(c1 > 10, "{}", t1);
    assert_eq!(run(), "hello 19\n");
    // 2 回目：入力が同じなのでビルドを省く
    let t2 = build();
    assert!(t2.contains("incremental: inputs unchanged, build skipped"), "{}", t2);
    // 1 つの関数の文字列を変える：その関数だけをコンパイルし直す
    std::fs::write(dir.join("src/main.tsr"), main("bonjour", false)).unwrap();
    let t3 = build();
    let (r3, c3) = stat(&t3);
    assert!(c3 >= 1 && c3 <= 2, "{}", t3);
    // 型検査し直すのは本体を変えた greeting だけ
    assert_eq!(front(&t3), (fb1 - 1, 1), "{}", t3);
    assert_eq!(r3 + c3, c1, "{}", t3);
    assert_eq!(run(), "bonjour 19\n");
    let incr_bin = sha(&exe);
    // 初めからビルドしたものと同じ
    std::fs::remove_dir_all(dir.join("target")).unwrap();
    let t4 = build();
    assert_eq!(stat(&t4).0, 0, "{}", t4);
    assert_eq!(sha(&exe), incr_bin, "incremental build differs from a clean build");
    // 列挙型の形を変える：使う関数がコンパイルし直され、結果も正しい
    std::fs::write(dir.join("src/shapes.tsr"), "pub enum Shape {\n    Square(i64),\n    Rect(i64, i64),\n    Unit,\n}\n\npub fn area(s: &Shape) -> i64 {\n    match s {\n        Shape.Square(a) => a * a + 1,\n        Shape.Rect(w, h) => w * h,\n        Shape.Unit => 1,\n    }\n}\n").unwrap();
    std::fs::write(dir.join("src/main.tsr"), main("bonjour", true)).unwrap();
    let t5 = build();
    let (r5, c5) = stat(&t5);
    assert!(r5 > 0 && c5 >= 2, "{}", t5);
    // 列挙型（本体の外）が変わったので、すべて型検査し直す
    assert_eq!(front(&t5).0, 0, "{}", t5);
    assert_eq!(run(), "bonjour 20\nextra\n");
    // 壊れたキャッシュは捨ててビルドし直す
    for f in std::fs::read_dir(dir.join("target/debug/incremental")).unwrap() {
        let p = f.unwrap().path();
        if p.extension().map(|e| e == "bin").unwrap_or(false) {
            std::fs::write(&p, b"TSRINCR2\ngarbage").unwrap();
        } else {
            std::fs::remove_file(&p).unwrap();
        }
    }
    let t6 = build();
    assert_eq!(stat(&t6).0, 0, "{}", t6);
    assert_eq!(run(), "bonjour 20\nextra\n");
    // TSR_INCREMENTAL=0 ではキャッシュも指紋も使わない
    let o = tsr().arg("build").arg("--timings").current_dir(&dir).env("TSR_INCREMENTAL", "0").output().unwrap();
    let text = output_text(&o);
    assert!(o.status.success() && !text.contains("incremental:"), "{}", text);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn incremental_borrowck() {
    let dir = std::env::temp_dir().join(format!("tsr-incr-bck-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Tsurugi.toml"), "[package]\nname = \"bck_demo\"\nversion = \"0.1.0\"\nedition = \"2031\"\n").unwrap();
    let lib = |sig: &str| format!("pub fn first(v: &Vec[i64]{}) -> &i64 {{\n    v.get(0).unwrap()\n}}\n\npub fn twice(x: i64) -> i64 {{\n    x * 2\n}}\n", sig);
    let main = |body: &str| format!("use bck_demo.util.{{first, twice}}\n\nfn main() {{\n{}}}\n", body);
    let ok = "    let mut v = Vec.from([1, 2, 3])\n    let f = *first(&v)\n    v.push(twice(f))\n    println(\"{} {}\", v.len(), f)\n";
    let bad_borrow = "    let mut v = Vec.from([1, 2, 3])\n    let f = first(&v)\n    v.push(twice(1))\n    println(\"{} {}\", v.len(), f)\n";
    let bad_mut = "    let v = Vec.from([1, 2, 3])\n    let f = *first(&v)\n    v.push(twice(f))\n    println(\"{} {}\", v.len(), f)\n";
    std::fs::write(dir.join("src/util.tsr"), lib("")).unwrap();
    std::fs::write(dir.join("src/main.tsr"), main(ok)).unwrap();
    let build = || {
        let o = tsr().arg("build").arg("--timings").current_dir(&dir).env_remove("TSR_INCREMENTAL").output().unwrap();
        (o.status.success(), output_text(&o))
    };
    let stat = |text: &str| -> (usize, usize) {
        let line = text.lines().find(|l| l.starts_with("incremental: borrow check")).unwrap_or_else(|| panic!("no borrow check line:\n{}", text));
        let nums: Vec<usize> = line.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
        (nums[0], nums[1])
    };
    // 1 回目：すべて検査する
    let (s1, t1) = build();
    assert!(s1, "{}", t1);
    let (r1, c1) = stat(&t1);
    assert_eq!(r1, 0, "{}", t1);
    assert!(c1 > 2, "{}", t1);
    // 本体に借用エラーを入れる：キャッシュがあってもエラーになる
    std::fs::write(dir.join("src/main.tsr"), main(bad_borrow)).unwrap();
    let (s2, t2) = build();
    assert!(!s2 && t2.contains("E3"), "{}", t2);
    let (r2, c2) = stat(&t2);
    assert!(r2 > 0 && c2 >= 1, "{}", t2);
    // もう一度ビルドしても同じエラー（エラーになった結果は覚えない）
    let (s3, t3) = build();
    assert!(!s3 && t3.contains("E3"), "{}", t3);
    // mut を外す：これもエラー
    std::fs::write(dir.join("src/main.tsr"), main(bad_mut)).unwrap();
    let (s4, t4) = build();
    assert!(!s4, "{}", t4);
    // 直す：main だけを検査し直す
    std::fs::write(dir.join("src/main.tsr"), main(ok)).unwrap();
    let (s5, t5) = build();
    assert!(s5, "{}", t5);
    let (r5, c5) = stat(&t5);
    assert!(r5 > 0 && c5 >= 1 && c5 < c1, "{}", t5);
    let exe = dir.join("target/debug/bck_demo");
    assert_eq!(String::from_utf8(Command::new(&exe).output().unwrap().stdout).unwrap(), "4 1\n");
    // 本体の中に項目を足す：定義の番号がずれるので、すべて検査し直す
    std::fs::write(dir.join("src/main.tsr"), main(&format!("    fn local_one() -> i64 {{ 1 }}\n{}    println(\"{{}}\", local_one())\n", ok))).unwrap();
    let (s5b, t5b) = build();
    assert!(s5b, "{}", t5b);
    assert_eq!(stat(&t5b).0, 0, "{}", t5b);
    // 型の定義（本体の外）を変える：すべて検査し直す
    std::fs::write(dir.join("src/util.tsr"), lib("") + "\npub struct Three {\n    x: i64,\n}\n").unwrap();
    let (s6, t6) = build();
    assert!(s6, "{}", t6);
    assert_eq!(stat(&t6).0, 0, "{}", t6);
    // 壊れたキャッシュは捨てる
    for e in ["borrowck-bin.bin"] {
        std::fs::write(dir.join("target/debug/incremental").join(e), b"TSRBCK1\ngarbage").unwrap();
    }
    std::fs::write(dir.join("src/main.tsr"), main(&ok.replace("println", "println(\"x\")\n    println"))).unwrap();
    let (s7, t7) = build();
    assert!(s7, "{}", t7);
    assert_eq!(stat(&t7).0, 0, "{}", t7);
    // 本体からライフタイム関係を推論する非公開関数（§7.5）の本体だけを変える：main は型検査も MIR の構築も
    // 使い回すが、呼び出し先の関係が変わったので借用検査はやり直し、エラーを見つける（§15.4.1）
    let pick = |from: &str| format!("fn pick(a: &Vec[i64], b: &Vec[i64]) -> &i64 {{\n    {}.get(0).unwrap()\n}}\n\nfn main() {{\n    let x = Vec.from([1, 2, 3])\n    let mut y = Vec.from([4, 5])\n    let r = pick(&x, &y)\n    y.push(6)\n    println(\"{{}} {{}}\", r, y.len())\n}}\n", from);
    let front = |text: &str| -> (usize, usize) {
        let line = text.lines().find(|l| l.starts_with("incremental: typeck+MIR")).unwrap_or_else(|| panic!("no typeck+MIR line:\n{}", text));
        let nums: Vec<usize> = line.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
        (nums[0], nums[1])
    };
    std::fs::write(dir.join("src/main.tsr"), pick("a")).unwrap();
    let (s8, t8) = build();
    assert!(s8, "{}", t8);
    assert_eq!(String::from_utf8(Command::new(&exe).output().unwrap().stdout).unwrap(), "1 3\n");
    std::fs::write(dir.join("src/main.tsr"), pick("b")).unwrap();
    let (s9, t9) = build();
    assert!(!s9 && t9.contains("E3002"), "{}", t9);
    assert_eq!(front(&t9).1, 1, "{}", t9);
    std::fs::write(dir.join("src/main.tsr"), pick("x").replace("x.get(0)", "a.get(1)")).unwrap();
    let (s10, t10) = build();
    assert!(s10, "{}", t10);
    assert_eq!(front(&t10).1, 1, "{}", t10);
    assert_eq!(String::from_utf8(Command::new(&exe).output().unwrap().stdout).unwrap(), "2 3\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 自由関数を足す・シグネチャを変える・注釈を変える（§15.4.1）：ほかの本体の型検査・MIR を使い回し、
/// 参照する本体だけを作り直す。結果は初めからビルドしたものとビット単位で同じ
#[test]
fn incremental_free_fns() {
    let dir = std::env::temp_dir().join(format!("tsr-incr-free-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Tsurugi.toml"), "[package]\nname = \"free_demo\"\nversion = \"0.1.0\"\nedition = \"2031\"\n").unwrap();
    let util = |twice: &str, extra: &str| format!("// util\npub fn twice({}\n\npub fn helper() -> i64 {{\n    10\n}}\n\npub fn unrelated(x: i64) -> i64 {{\n    let v = [x, x + 1]\n    v[1]\n}}\n{}", twice, extra);
    let ok_twice = "x: i64) -> i64 {\n    x * 2\n}";
    let main = |local: &str| format!("use free_demo.util.*\n\n{}fn other() -> i64 {{\n    unrelated(4)\n}}\n\nfn main() {{\n    println(\"{{}} {{}} {{}}\", twice(3), helper(), other())\n}}\n", local);
    std::fs::write(dir.join("src/util.tsr"), util(ok_twice, "")).unwrap();
    std::fs::write(dir.join("src/main.tsr"), main("")).unwrap();
    let build = || {
        let o = tsr().arg("build").arg("--timings").current_dir(&dir).env_remove("TSR_INCREMENTAL").output().unwrap();
        (o.status.success(), output_text(&o))
    };
    let front = |text: &str| -> (usize, usize) {
        let line = text.lines().find(|l| l.starts_with("incremental: typeck+MIR")).unwrap_or_else(|| panic!("no typeck+MIR line:\n{}", text));
        let nums: Vec<usize> = line.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
        (nums[0], nums[1])
    };
    let exe = dir.join("target/debug/free_demo");
    let run = || String::from_utf8(Command::new(&exe).output().unwrap().stdout).unwrap();
    // 初めからビルドしたものと同じか（キャッシュを外してビルドし直して比べ、キャッシュを戻す）
    let same_as_clean = || {
        let inc = std::fs::read(&exe).unwrap();
        let cache = dir.join("target/debug/incremental");
        let keep = dir.join("incremental.keep");
        std::fs::rename(&cache, &keep).unwrap();
        let (ok, t) = build();
        assert!(ok, "{}", t);
        assert_eq!(std::fs::read(&exe).unwrap(), inc, "incremental build differs from a clean build");
        std::fs::remove_dir_all(&cache).unwrap();
        std::fs::rename(&keep, &cache).unwrap();
    };
    let (ok, t1) = build();
    assert!(ok, "{}", t1);
    let (_, all) = front(&t1);
    assert_eq!(run(), "6 10 5\n");
    // 注釈と空行を変え、使わない関数を足す：足した関数だけを型検査する
    std::fs::write(dir.join("src/util.tsr"), util(ok_twice, "\n\n/// new\npub fn three() -> i64 {\n    3\n}\n").replace("// util", "// utilities\n")).unwrap();
    let (ok, t2) = build();
    assert!(ok, "{}", t2);
    assert_eq!(front(&t2), (all, 1), "{}", t2);
    assert_eq!(run(), "6 10 5\n");
    same_as_clean();
    // 前に関数を足して行と定義の番号をずらす：足した関数だけを型検査し、panic の位置も正しい
    std::fs::write(dir.join("src/util.tsr"), util(ok_twice, "").replace("// util\n", "// util\npub fn first() -> i64 {\n    1\n}\n\n")).unwrap();
    let (ok, t3) = build();
    assert!(ok, "{}", t3);
    assert_eq!(front(&t3).1, 1, "{}", t3);
    assert_eq!(run(), "6 10 5\n");
    same_as_clean();
    // シグネチャを変える：使う main だけを型検査し直し、新しい型で動く
    std::fs::write(dir.join("src/util.tsr"), util("x: i32) -> i32 {\n    x * 2\n}", "")).unwrap();
    let (ok, t4) = build();
    assert!(ok, "{}", t4);
    assert_eq!(front(&t4).1, 2, "{}", t4);
    assert_eq!(run(), "6 10 5\n");
    same_as_clean();
    // 引数を増やす：呼ぶ側の誤りになる
    std::fs::write(dir.join("src/util.tsr"), util("x: i64, y: i64) -> i64 {\n    x * y\n}", "")).unwrap();
    let (ok, t5) = build();
    assert!(!ok && t5.contains("error"), "{}", t5);
    std::fs::write(dir.join("src/util.tsr"), util(ok_twice, "")).unwrap();
    let (ok, t6) = build();
    assert!(ok, "{}", t6);
    assert_eq!(run(), "6 10 5\n");
    // glob で取り込んだ名前を、同じモジュールの関数で隠す：名前解決をやり直すので main が新しい関数を呼ぶ
    std::fs::write(dir.join("src/main.tsr"), main("fn helper() -> i64 {\n    20\n}\n\n")).unwrap();
    let (ok, t7) = build();
    assert!(ok, "{}", t7);
    assert_eq!(run(), "6 20 5\n");
    same_as_clean();
    let _ = std::fs::remove_dir_all(&dir);
}

/// C の関数と構造体を値で受け渡す（§11.5.3）：tests/ffi/struct_value の C を clang で静的ライブラリにし、
/// 両方のバックエンドで C の関数の呼出し・C からの呼び返し・公開した関数の呼出しを照合する
#[test]
fn ffi_struct_value() {
    let clang = std::env::var("TSR_CLANG").unwrap_or_else(|_| "clang".into());
    if !Command::new(&clang).arg("--version").output().map(|o| o.status.success()).unwrap_or(false) {
        eprintln!("clang not found: ffi_struct_value skipped");
        return;
    }
    let src = root().join("ffi/struct_value");
    let dir = std::env::temp_dir().join(format!("tsr-ffi-struct-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("c")).unwrap();
    for f in ["Tsurugi.toml", "src/main.tsr", "c/ffitest.c"] {
        std::fs::copy(src.join(f), dir.join(f)).unwrap();
    }
    let o = Command::new(&clang).args(["-O2", "-c", "c/ffitest.c", "-o", "c/ffitest.o"]).current_dir(&dir).output().unwrap();
    assert!(o.status.success(), "clang failed:\n{}", output_text(&o));
    let o = Command::new("ar").args(["rcs", "c/libffitest.a", "c/ffitest.o"]).current_dir(&dir).output().unwrap();
    assert!(o.status.success(), "ar failed:\n{}", output_text(&o));
    let want = std::fs::read_to_string(src.join("expected.out")).unwrap();
    let mut failures = vec![];
    for m in [vec!["--backend=fast"], vec!["--backend=llvm"], vec!["--backend=llvm", "--release"]] {
        let o = tsr().arg("run").args(&m).current_dir(&dir).output().unwrap();
        let got = output_text(&o);
        if !o.status.success() || got != want {
            failures.push(format!("{:?}:\n--- want\n{}--- got\n{}", m, want, got));
        }
    }
    // AArch64（AAPCS64）：C のライブラリも AArch64 向けに作り直し、qemu-user で動かす
    if aarch64_available() {
        let o = Command::new(&clang).args(["--target=aarch64-linux-gnu", "-O2", "-c", "c/ffitest.c", "-o", "c/ffitest.o"]).current_dir(&dir).output().unwrap();
        assert!(o.status.success(), "clang (aarch64) failed:\n{}", output_text(&o));
        let _ = std::fs::remove_file(dir.join("c/libffitest.a"));
        let o = Command::new("ar").args(["rcs", "c/libffitest.a", "c/ffitest.o"]).current_dir(&dir).output().unwrap();
        assert!(o.status.success(), "ar failed:\n{}", output_text(&o));
        // デバッグビルドの既定は Cranelift（§15.3）。LLVM のデバッグビルドとリリースビルドも
        for m in [vec!["--target=aarch64"], vec!["--target=aarch64", "--backend=llvm"], vec!["--target=aarch64", "--release"]] {
            let o = tsr().arg("run").args(&m).current_dir(&dir).output().unwrap();
            let got = output_text(&o);
            if !o.status.success() || got != want {
                failures.push(format!("{:?}:\n--- want\n{}--- got\n{}", m, want, got));
            }
        }
    } else {
        eprintln!("qemu-aarch64, the aarch64 sysroot or ld.lld not found: aarch64 part of ffi_struct_value skipped");
    }
    // RISC-V（LP64D）：浮動小数点レジスタで渡す構造体、32 ビットの整数の符号拡張。分割したリリースビルド（ThinLTO）も
    if riscv64_available() {
        let o = Command::new(&clang).args(["--target=riscv64-linux-gnu", "-O2", "-c", "c/ffitest.c", "-o", "c/ffitest.o"]).current_dir(&dir).output().unwrap();
        assert!(o.status.success(), "clang (riscv64) failed:\n{}", output_text(&o));
        let _ = std::fs::remove_file(dir.join("c/libffitest.a"));
        let o = Command::new("ar").args(["rcs", "c/libffitest.a", "c/ffitest.o"]).current_dir(&dir).output().unwrap();
        assert!(o.status.success(), "ar failed:\n{}", output_text(&o));
        for (m, units) in [(vec!["--target=riscv64"], "0"), (vec!["--target=riscv64", "--release"], "0"), (vec!["--target=riscv64", "--release"], "4")] {
            let mut c = tsr();
            c.arg("run").args(&m).current_dir(&dir);
            if units != "0" {
                c.env("TSR_CODEGEN_UNITS", units);
            }
            let o = c.output().unwrap();
            let got = output_text(&o);
            if !o.status.success() || got != want {
                failures.push(format!("{:?} (units {}):\n--- want\n{}--- got\n{}", m, units, want, got));
            }
        }
    } else {
        eprintln!("qemu-riscv64, the riscv64 sysroot or ld.lld not found: riscv64 part of ffi_struct_value skipped");
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// 検証用 IR（LR-12、`tsr verify-ir`）：tests/verify/*.tsr の出力をスナップショット（.smt2）と照合する（更新は TSR_BLESS=1）。
/// 値の正しさ（実行結果と Z3 での評価の一致）は scripts/check_verify_ir.py が確かめる
#[test]
fn verify_ir() {
    let mut failures = vec![];
    for f in files("verify") {
        let out = tsr().current_dir(f.parent().unwrap()).arg("verify-ir").arg(f.file_name().unwrap()).output().unwrap();
        let got = String::from_utf8_lossy(&out.stdout).into_owned();
        let snap = f.with_extension("smt2");
        let want = std::fs::read_to_string(&snap).unwrap_or_default();
        if !out.status.success() {
            failures.push(format!("{}: verify-ir failed:\n{}", f.display(), output_text(&out)));
        } else if got != want {
            if std::env::var("TSR_BLESS").is_ok() {
                std::fs::write(&snap, &got).unwrap();
            } else {
                failures.push(format!("{}:\n--- want\n{}\n--- got\n{}", f.display(), want, got));
            }
        }
    }
    // 名前を挙げた関数が写せなければ失敗し、理由を示す
    let dir = root().join("verify");
    let out = tsr().current_dir(&dir).arg("verify-ir").arg("sample.tsr").arg("main").output().unwrap();
    let text = output_text(&out);
    if out.status.success() || !text.contains("sample.main cannot be translated: arrays and slices are not supported") {
        failures.push(format!("verify-ir main should fail:\n{}", text));
    }
    let out = tsr().current_dir(&dir).arg("verify-ir").arg("sample.tsr").arg("no_such_fn").output().unwrap();
    if out.status.success() {
        failures.push("verify-ir no_such_fn should fail".into());
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// AArch64 へのクロスコンパイルを試せるか（qemu-user、/usr/aarch64-linux-gnu の C ライブラリ、ld.lld）
fn windows_available() -> bool {
    let ok = |c: &str, a: &str| Command::new(c).arg(a).output().map(|o| o.status.success()).unwrap_or(false);
    std::env::consts::ARCH == "x86_64" && ok("wine", "--version") && ok("ld.lld", "--version") && Path::new("/usr/x86_64-w64-mingw32/lib").is_dir()
}

/// Windows 向け（LR-10）：tests/run のプログラムを `--target=windows` のデバッグ・リリースでビルドし（mingw-w64 と lld で PE、
/// ランタイムは Win32 版）、wine で動かして Linux と同じ出力（.out）になることを確かめる。`// windows: skip` の試験は除く。
/// Windows だけの試験（tests/windows：子プロセス・ファイル・UTF-8 のパス）と、fork のないプロパティテストの縮小も確かめる
#[test]
fn windows_target() {
    if !windows_available() {
        eprintln!("wine, the mingw-w64 sysroot or ld.lld not found: windows_target skipped");
        return;
    }
    // wine の設定（~/.wine）を最初に 1 回だけ作る（並べて起動すると作成が競合する）
    let _ = Command::new("wine").args(["cmd", "/c", "exit"]).env_remove("TMPDIR").env("WINEDEBUG", "-all").output();
    let mut fs: Vec<PathBuf> = files("run").into_iter().filter(|f| header(&std::fs::read_to_string(f).unwrap_or_default(), "windows").is_none()).collect();
    fs.extend(files("windows"));
    let jobs = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).min(8);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failures = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..jobs {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(f) = fs.get(i) else { break };
                let want = std::fs::read_to_string(f.with_extension("out")).unwrap_or_default();
                for mode in [None, Some("--release")] {
                    let mut c = tsr();
                    c.current_dir(f.parent().unwrap()).arg("run").arg("--target=windows").args(mode).arg(f.file_name().unwrap());
                    let out = output_with_input(&mut c, f);
                    let got = format!("{}[exit {}]\n", output_text(&out), out.status.code().unwrap_or(134));
                    if got != want {
                        failures.lock().unwrap().push(format!("{} {:?}:\n--- want\n{}--- got\n{}", f.display(), mode, want, got));
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{} failed:\n{}", failures.len(), failures.join("\n"));
    // プロパティテスト：fork がないので、テストの実行ファイルを子として動かして反例を縮める（Linux と同じ最小の反例）
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/testing");
    let out = tsr().current_dir(&dir).arg("test").arg("--target=windows").output().unwrap();
    let text = output_text(&out);
    assert!(text.contains("minimal counterexample (3 shrinks): [0, 0, 0]"), "{}", text);
    assert!(text.contains("minimal counterexample (2 shrinks): 50"), "{}", text);
    assert!(text.contains("10 passed; 3 failed"), "{}", text);
    // 高速バックエンド（Cranelift）は Windows の COFF を出さない
    let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/windows/fs.tsr");
    let out = tsr().arg("run").arg("--target=windows").arg("--backend=fast").arg(&f).output().unwrap();
    assert!(!out.status.success() && output_text(&out).contains("does not support x86_64-pc-windows-gnu"), "{}", output_text(&out));
}

/// Windows 向けのデバッグ情報（§15.4.3）：デバッグビルドで CodeView を出し、リンカが PDB（main.pdb）にまとめることを、
/// wine のデバッガ（winedbg。PDB を dbghelp で読む）で関数に止め、引数・局所変数・列挙型・呼出し履歴を読んで確かめる。
/// 同じ入力から同じ実行ファイルと PDB になることも確かめる。winedbg がなければ飛ばす
#[test]
fn windows_debuginfo() {
    if !windows_available() || Command::new("which").arg("winedbg").output().map(|o| !o.status.success()).unwrap_or(true) {
        eprintln!("wine, winedbg, the mingw-w64 sysroot or ld.lld not found: windows_debuginfo skipped");
        return;
    }
    let _ = Command::new("wine").args(["cmd", "/c", "exit"]).env_remove("TMPDIR").env("WINEDEBUG", "-all").output();
    let dir = std::env::temp_dir().join(format!("tsr-wdbg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/debuginfo/main.tsr");
    std::fs::copy(&src, dir.join("main.tsr")).unwrap();
    let mut builds = vec![];
    for _ in 0..2 {
        let o = tsr().arg("build").arg("--target=windows").arg("main.tsr").current_dir(&dir).output().unwrap();
        assert!(o.status.success(), "build failed:\n{}", output_text(&o));
        builds.push((std::fs::read(dir.join("main.exe")).unwrap(), std::fs::read(dir.join("main.pdb")).expect("main.pdb not written")));
    }
    assert!(builds[0] == builds[1], "Windows debug builds are not reproducible");
    // 実行ファイルのデバッグディレクトリ（RSDS）には PDB のファイル名だけを書く
    let exe = &builds[0].0;
    let rsds = exe.windows(4).position(|w| w == b"RSDS").expect("no CodeView debug directory");
    assert!(exe[rsds + 24..].starts_with(b"main.pdb\0"), "PDB path in the executable is not `main.pdb`");
    let cmds = "break main::area\nbreak main::opt\ncont\nnext\nnext\ninfo locals\nprint *s\ncont\nnext\nbt\nquit\n";
    let mut child = Command::new("winedbg")
        .arg(dir.join("main.exe"))
        .current_dir(&dir)
        .env_remove("TMPDIR")
        .env("WINEDEBUG", "-all")
        .env("LC_ALL", "C.UTF-8")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        child.stdin.take().unwrap().write_all(cmds.as_bytes()).unwrap();
    }
    let text = output_text(&child.wait_with_output().unwrap());
    for want in [
        "main::area [",
        "main.tsr:12",
        "fn area(s: &Shape, scale: f64) -> f64 {",
        "double scale=2.000000 (parameter",
        "union Shape* s=",
        "{Circle={__0=0.000000}, Rect={w=0x5, h=0x6}, variant=Rect}",
        "main::opt [",
        "(o={None={}, Some={__0=",
        "main::more+",
        "main::main+",
    ] {
        assert!(text.contains(want), "winedbg output lacks `{}`:\n{}", want, text);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn qemu_available(arch: &str, gnu: &str) -> bool {
    let ok = |c: &str, a: &str| Command::new(c).arg(a).output().map(|o| o.status.success()).unwrap_or(false);
    std::env::consts::ARCH == "x86_64" && ok(&format!("qemu-{}", arch), "--version") && ok("ld.lld", "--version") && Path::new(&format!("/usr/{}/lib", gnu)).is_dir()
}

fn aarch64_available() -> bool {
    qemu_available("aarch64", "aarch64-linux-gnu")
}

fn riscv64_available() -> bool {
    qemu_available("riscv64", "riscv64-linux-gnu")
}

/// tests/run のプログラムを `--target=<arch>` のデバッグ・リリースでビルドし、qemu-user で動かして x86_64 と同じ出力（.out）に
/// なることを確かめる。`// qemu: skip` の試験は除く
fn qemu_target(arch: &str) {
    let fs: Vec<PathBuf> = files("run").into_iter().filter(|f| header(&std::fs::read_to_string(f).unwrap_or_default(), "qemu").is_none()).collect();
    let jobs = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).min(8);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failures = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..jobs {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(f) = fs.get(i) else { break };
                let want = std::fs::read_to_string(f.with_extension("out")).unwrap_or_default();
                for mode in [None, Some("--release")] {
                    let mut c = tsr();
                    c.current_dir(f.parent().unwrap()).arg("run").arg(format!("--target={}", arch)).args(mode).arg(f.file_name().unwrap());
                    let out = output_with_input(&mut c, f);
                    // qemu-user は対象がシグナルで終わると自分の行を書く（終了状態は同じ）
                    let text: String = output_text(&out).lines().filter(|l| !l.starts_with("qemu: uncaught target signal")).map(|l| format!("{}\n", l)).collect();
                    let got = format!("{}[exit {}]\n", text, out.status.code().unwrap_or(134));
                    if got != want {
                        failures.lock().unwrap().push(format!("{} {:?}:\n--- want\n{}--- got\n{}", f.display(), mode, want, got));
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{} failed:\n{}", failures.len(), failures.join("\n"));
}

/// AArch64 の Linux 向け（LR-10）：tests/run のプログラムを qemu-user で動かして x86_64 と同じ出力になることを確かめる
#[test]
fn aarch64_target() {
    if !aarch64_available() {
        eprintln!("qemu-aarch64, the aarch64 sysroot or ld.lld not found: aarch64_target skipped");
        return;
    }
    qemu_target("aarch64");
    // Cranelift で表せない受け渡し（浮動小数点レジスタが足りないときの f32 の HFA）：明示すればエラー、既定なら LLVM で作る
    let f = root().join("run/ffi_hfa_stack.tsr");
    let out = tsr().current_dir(f.parent().unwrap()).args(["run", "--target=aarch64", "--backend=fast", "ffi_hfa_stack.tsr"]).output().unwrap();
    assert!(!out.status.success() && output_text(&out).contains("not supported by the fast backend"), "{}", output_text(&out));
}

/// RISC-V（RV64GC、LP64D）の Linux 向け（LR-10）：tests/run のプログラムを qemu-user で動かして x86_64 と同じ出力になることと、
/// 分割したリリースビルド（ThinLTO）が浮動小数点の ABI をそろえることを確かめる
#[test]
fn riscv64_target() {
    if !riscv64_available() {
        eprintln!("qemu-riscv64, the riscv64 sysroot or ld.lld not found: riscv64_target skipped");
        return;
    }
    qemu_target("riscv64");
    let f = root().join("run/closures.tsr");
    let f = if f.exists() { f } else { files("run").remove(0) };
    let want = std::fs::read_to_string(f.with_extension("out")).unwrap();
    let out = tsr().current_dir(f.parent().unwrap()).env("TSR_CODEGEN_UNITS", "4").args(["run", "--target=riscv64", "--release"]).arg(f.file_name().unwrap()).output().unwrap();
    assert_eq!(format!("{}[exit {}]\n", output_text(&out), out.status.code().unwrap_or(134)), want);
}
