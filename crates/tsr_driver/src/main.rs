//! tsr コマンド（基本設計書 11.1）
mod build;
mod doctest;
mod fingerprint;
mod fast;
mod fmt_cmd;
mod lsp;
mod manifest;
mod project;
mod registry;
mod target;
mod tools;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    project::run_cli(args)
}
