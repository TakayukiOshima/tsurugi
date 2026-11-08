//! Tsurugi 字句・構文解析（詳細設計書 2〜3章）
pub mod ast;
pub mod lexer;
pub mod parser;
pub mod token;

pub use parser::parse_file;
