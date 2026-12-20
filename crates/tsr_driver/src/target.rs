//! 出力の対象のアーキテクチャ（LR-10、言語仕様 §15.3）。
//!
//! `--target=<対象>`（または環境変数 `TSR_TARGET`）で Linux の x86_64・AArch64・RISC-V（RV64）と Windows の x86_64 を選ぶ。指定がなければ `tsr` 自身の
//! アーキテクチャ。対象が `tsr` と違うとき（クロスコンパイル）は clang に `--target` を渡し、lld でリンクし、
//! 出力を `target/<三つ組>/<プロファイル>` に置く。`tsr run`・`tsr test` は qemu-user（`qemu-aarch64` など、
//! `TSR_RUNNER` で指定）で実行する。Windows 向けは mingw-w64 の C ライブラリと lld で PE を作り、
//! ランタイムに Win32 版（`runtime/tsr_rt_win.c`）を使い、wine で実行する。

use std::path::Path;
use std::process::Command;

#[derive(Debug)]
pub struct Target {
    /// アーキテクチャ（`std::env::consts::ARCH` と同じ綴り）
    pub arch: &'static str,
    /// LLVM IR に書く三つ組
    pub triple: &'static str,
    /// clang・GNU の道具の三つ組（`/usr/<gnu>` に対象のライブラリがある）
    pub gnu: &'static str,
    /// OS（`linux` か `windows`）
    pub os: &'static str,
}

pub const TARGETS: [Target; 4] = [
    Target { arch: "x86_64", triple: "x86_64-unknown-linux-gnu", gnu: "x86_64-linux-gnu", os: "linux" },
    Target { arch: "aarch64", triple: "aarch64-unknown-linux-gnu", gnu: "aarch64-linux-gnu", os: "linux" },
    Target { arch: "x86_64", triple: "x86_64-pc-windows-gnu", gnu: "x86_64-w64-mingw32", os: "windows" },
    Target { arch: "riscv64", triple: "riscv64-unknown-linux-gnu", gnu: "riscv64-linux-gnu", os: "linux" },
];

/// `tsr` 自身のアーキテクチャ
pub const HOST_ARCH: &str = std::env::consts::ARCH;

/// 対象の名前を解釈する。アーキテクチャ名、`aarch64-linux-gnu`、`aarch64-unknown-linux-gnu` を受け付ける
pub fn parse(s: &str) -> Result<&'static Target, String> {
    let s = s.trim();
    let alias = match s {
        "arm64" => "aarch64",
        "amd64" | "x64" => "x86_64",
        "riscv" | "rv64" | "rv64gc" | "riscv64gc" => "riscv64",
        "windows" | "win64" | "x86_64-windows" | "x86_64-w64-windows-gnu" | "x86_64-windows-gnu" => "x86_64-pc-windows-gnu",
        x => x,
    };
    if let Some(t) = TARGETS.iter().find(|t| (t.os == "linux" && t.arch == alias) || t.triple == alias || t.gnu == alias) {
        return Ok(t);
    }
    if s.starts_with("riscv32") || s.starts_with("rv32") {
        return Err(format!("target `{}` is not supported yet (supported: x86_64, aarch64, riscv64, windows)", s));
    }
    Err(format!("unknown target `{}` (supported: {})", s, TARGETS.iter().map(|t| t.triple).collect::<Vec<_>>().join(", ")))
}

/// いま選ばれている対象（`TSR_TARGET`、なければ `tsr` 自身）
pub fn selected() -> Result<&'static Target, String> {
    match std::env::var("TSR_TARGET") {
        Ok(v) if !v.is_empty() => parse(&v),
        _ => parse(HOST_ARCH),
    }
}

/// 選ばれた対象。不正な指定は `run_cli` の入口で弾いているので、ここでは `tsr` 自身に戻す
pub fn current() -> &'static Target {
    selected().unwrap_or_else(|_| parse(HOST_ARCH).unwrap_or(&TARGETS[0]))
}

impl Target {
    /// `tsr` 自身（Linux）と違うアーキテクチャか OS へのクロスコンパイルか
    pub fn is_cross(&self) -> bool {
        self.arch != HOST_ARCH || self.os != "linux"
    }

    pub fn is_windows(&self) -> bool {
        self.os == "windows"
    }

    /// 実行ファイルの名前（Windows は `.exe` を付ける）
    pub fn exe_name(&self, name: &str) -> String {
        if self.is_windows() && !name.ends_with(".exe") {
            format!("{}.exe", name)
        } else {
            name.to_string()
        }
    }

    /// コンパイラの `Options::target_triple`。Linux の x86_64 は従来どおり空（既定の扱い）
    pub fn compiler_triple(&self) -> String {
        if self.arch == "x86_64" && self.os == "linux" {
            String::new()
        } else {
            self.triple.to_string()
        }
    }

    /// clang に足す引数（クロスコンパイルのときだけ）
    pub fn clang_args(&self) -> Vec<String> {
        if self.is_cross() {
            vec![format!("--target={}", self.gnu)]
        } else {
            vec![]
        }
    }

    /// 実行ファイルを動かすコマンド。クロスコンパイルなら `TSR_RUNNER`（空白区切り）か PATH の `qemu-<arch>` を前に置く
    /// `TSR_TARGET` はビルドの設定なので、動かすプログラム（その中で呼ぶ `tsr` など）には渡さない
    pub fn command(&self, exe: &Path) -> Command {
        if !self.is_cross() {
            let mut cmd = Command::new(exe);
            cmd.env_remove("TSR_TARGET");
            return cmd;
        }
        let runner: Vec<String> = match std::env::var("TSR_RUNNER") {
            Ok(r) if !r.trim().is_empty() => r.split_whitespace().map(|s| s.to_string()).collect(),
            _ if self.is_windows() => vec!["wine".to_string()],
            _ => vec![format!("qemu-{}", self.arch)],
        };
        let mut cmd = Command::new(&runner[0]);
        cmd.args(&runner[1..]).arg(exe);
        cmd.env_remove("TSR_TARGET");
        if self.is_windows() {
            // Ubuntu の wine は TMPDIR が設定されていると wineserver の起動で落ちる。wine 自身の診断も出さない
            cmd.env_remove("TMPDIR");
            if std::env::var_os("WINEDEBUG").is_none() {
                cmd.env("WINEDEBUG", "-all");
            }
            // wine は UTF-8 のファイル名を Unix のロケールで変換する。ロケールがなければ C.UTF-8 にする
            if std::env::var_os("LANG").map(|v| v.is_empty()).unwrap_or(true) && std::env::var_os("LC_ALL").is_none() {
                cmd.env("LANG", "C.UTF-8");
            }
            return cmd;
        }
        // 動的リンクした実行ファイルのローダとライブラリ（Debian・Ubuntu の libc6-<arch>-cross が置く場所）
        let sysroot = format!("/usr/{}", self.gnu);
        if std::env::var_os("QEMU_LD_PREFIX").is_none() && Path::new(&sysroot).is_dir() {
            cmd.env("QEMU_LD_PREFIX", sysroot);
        }
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(parse("aarch64").unwrap().triple, "aarch64-unknown-linux-gnu");
        assert_eq!(parse("arm64").unwrap().arch, "aarch64");
        assert_eq!(parse("aarch64-linux-gnu").unwrap().arch, "aarch64");
        assert_eq!(parse("x86_64-unknown-linux-gnu").unwrap().arch, "x86_64");
        assert!(parse("riscv32").unwrap_err().contains("not supported yet"));
        assert_eq!(parse("riscv64").unwrap().triple, "riscv64-unknown-linux-gnu");
        assert_eq!(parse("rv64gc").unwrap().arch, "riscv64");
        assert_eq!(parse("riscv64-linux-gnu").unwrap().compiler_triple(), "riscv64-unknown-linux-gnu");
        assert!(parse("mips").is_err());
        assert_eq!(parse("x86_64").unwrap().compiler_triple(), "");
        assert_eq!(parse("aarch64").unwrap().compiler_triple(), "aarch64-unknown-linux-gnu");
        let w = parse("windows").unwrap();
        assert_eq!(w.triple, "x86_64-pc-windows-gnu");
        assert!(w.is_cross() && w.is_windows());
        assert_eq!(w.compiler_triple(), "x86_64-pc-windows-gnu");
        assert_eq!(w.exe_name("app"), "app.exe");
        assert_eq!(parse("x86_64-w64-mingw32").unwrap().os, "windows");
        assert_eq!(parse("x86_64").unwrap().os, "linux");
        assert_eq!(parse("x86_64").unwrap().exe_name("app"), "app");
    }
}
