//! 出力の対象のアーキテクチャ（LR-10、言語仕様 §15.3）。
//!
//! `--target=<対象>`（または環境変数 `TSR_TARGET`）で Linux の x86_64 と AArch64 を選ぶ。指定がなければ `tsr` 自身の
//! アーキテクチャ。対象が `tsr` と違うとき（クロスコンパイル）は clang に `--target` を渡し、lld でリンクし、
//! 出力を `target/<三つ組>/<プロファイル>` に置く。`tsr run`・`tsr test` は qemu-user（`qemu-aarch64` など、
//! `TSR_RUNNER` で指定）で実行する。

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
}

pub const TARGETS: [Target; 2] = [
    Target { arch: "x86_64", triple: "x86_64-unknown-linux-gnu", gnu: "x86_64-linux-gnu" },
    Target { arch: "aarch64", triple: "aarch64-unknown-linux-gnu", gnu: "aarch64-linux-gnu" },
];

/// `tsr` 自身のアーキテクチャ
pub const HOST_ARCH: &str = std::env::consts::ARCH;

/// 対象の名前を解釈する。アーキテクチャ名、`aarch64-linux-gnu`、`aarch64-unknown-linux-gnu` を受け付ける
pub fn parse(s: &str) -> Result<&'static Target, String> {
    let s = s.trim();
    let alias = match s {
        "arm64" => "aarch64",
        "amd64" | "x64" => "x86_64",
        x => x,
    };
    if let Some(t) = TARGETS.iter().find(|t| t.arch == alias || t.triple == alias || t.gnu == alias) {
        return Ok(t);
    }
    if s.starts_with("riscv") {
        return Err(format!("target `{}` is not supported yet (supported: x86_64, aarch64)", s));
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
    /// `tsr` 自身と違うアーキテクチャへのクロスコンパイルか
    pub fn is_cross(&self) -> bool {
        self.arch != HOST_ARCH
    }

    /// コンパイラの `Options::target_triple`。x86_64 は従来どおり空（既定の扱い）
    pub fn compiler_triple(&self) -> String {
        if self.arch == "x86_64" {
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
            _ => vec![format!("qemu-{}", self.arch)],
        };
        let mut cmd = Command::new(&runner[0]);
        cmd.args(&runner[1..]).arg(exe);
        cmd.env_remove("TSR_TARGET");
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
        assert!(parse("riscv64").unwrap_err().contains("not supported yet"));
        assert!(parse("mips").is_err());
        assert_eq!(parse("x86_64").unwrap().compiler_triple(), "");
        assert_eq!(parse("aarch64").unwrap().compiler_triple(), "aarch64-unknown-linux-gnu");
    }
}
