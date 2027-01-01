//! Tsurugi 診断基盤（詳細設計書 15章）
//! 診断は構造化データとして生成し、表示言語・出力形式への変換は最後に行う。

pub mod catalog;
pub mod render;

use std::cell::RefCell;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct Span {
    pub file: u32,
    pub lo: u32,
    pub hi: u32,
}

impl Span {
    pub const DUMMY: Span = Span { file: u32::MAX, lo: 0, hi: 0 };
    pub fn new(file: u32, lo: u32, hi: u32) -> Span {
        Span { file, lo, hi }
    }
    pub fn to(self, other: Span) -> Span {
        if self.file != other.file {
            return self;
        }
        Span { file: self.file, lo: self.lo.min(other.lo), hi: self.hi.max(other.hi) }
    }
    pub fn is_dummy(&self) -> bool {
        self.file == u32::MAX
    }
    pub fn shrink_to_lo(self) -> Span {
        Span { hi: self.lo, ..self }
    }
    pub fn shrink_to_hi(self) -> Span {
        Span { lo: self.hi, ..self }
    }
}

pub struct SourceFile {
    pub path: String,
    pub text: String,
    pub line_starts: Vec<u32>,
    /// 標準ライブラリなど利用者のコードでないファイル
    pub is_library: bool,
    /// 生成物に埋め込む名前（パニックの位置など）。ビルドした場所に依存しない名前にして再現可能ビルドにする
    /// （パッケージのファイルは `<パッケージ名>/src/...`）。既定は path と同じ
    pub loc_path: String,
}

impl SourceFile {
    pub fn line_col(&self, pos: u32) -> (usize, usize) {
        let line = match self.line_starts.binary_search(&pos) {
            Ok(l) => l,
            Err(l) => l - 1,
        };
        let start = self.line_starts[line] as usize;
        let end = (pos as usize).min(self.text.len());
        let col = self.text.get(start..end).map(|s| s.chars().count()).unwrap_or(0);
        (line + 1, col + 1)
    }
    pub fn line_text(&self, line: usize) -> &str {
        let start = self.line_starts[line - 1] as usize;
        let end = if line < self.line_starts.len() { self.line_starts[line] as usize } else { self.text.len() };
        self.text[start..end].trim_end_matches(['\n', '\r'])
    }
}

#[derive(Default)]
pub struct SourceMap {
    pub files: Vec<SourceFile>,
}

impl SourceMap {
    pub fn add(&mut self, path: String, text: String, is_library: bool) -> u32 {
        let loc = path.clone();
        self.add_as(path, loc, text, is_library)
    }
    /// 生成物に埋め込む名前 loc_path を指定して加える
    pub fn add_as(&mut self, path: String, loc_path: String, text: String, is_library: bool) -> u32 {
        let mut line_starts = vec![0u32];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i as u32 + 1);
            }
        }
        self.files.push(SourceFile { path, text, line_starts, is_library, loc_path });
        (self.files.len() - 1) as u32
    }
    pub fn file(&self, id: u32) -> &SourceFile {
        &self.files[id as usize]
    }
    pub fn snippet(&self, span: Span) -> &str {
        if span.is_dummy() {
            return "";
        }
        let f = self.file(span.file);
        f.text.get(span.lo as usize..span.hi as usize).unwrap_or("")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
    Note,
}

/// カタログのキーと差し込み値（引数は診断全体で共有する）
#[derive(Clone, Debug)]
pub struct Msg {
    pub id: String,
}

#[derive(Clone, Debug)]
pub struct Fix {
    pub msg: String,
    pub span: Span,
    pub replacement: String,
}

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub level: Level,
    pub code: String,
    pub msg: String,
    pub args: Vec<(String, String)>,
    pub primary: Option<Span>,
    pub primary_label: Option<String>,
    pub labels: Vec<(Span, String)>,
    pub notes: Vec<String>,
    pub fixes: Vec<Fix>,
}

impl Diagnostic {
    pub fn new(level: Level, code: &str, msg: &str) -> Diagnostic {
        Diagnostic {
            level,
            code: code.to_string(),
            msg: msg.to_string(),
            args: vec![],
            primary: None,
            primary_label: None,
            labels: vec![],
            notes: vec![],
            fixes: vec![],
        }
    }
    pub fn error(code: &str, msg: &str) -> Diagnostic {
        Diagnostic::new(Level::Error, code, msg)
    }
    pub fn warning(code: &str, msg: &str) -> Diagnostic {
        Diagnostic::new(Level::Warning, code, msg)
    }
    pub fn arg(mut self, k: &str, v: impl ToString) -> Self {
        self.args.push((k.to_string(), v.to_string()));
        self
    }
    pub fn span(mut self, s: Span) -> Self {
        self.primary = Some(s);
        self
    }
    pub fn primary_label(mut self, id: &str) -> Self {
        self.primary_label = Some(id.to_string());
        self
    }
    pub fn label(mut self, s: Span, id: &str) -> Self {
        self.labels.push((s, id.to_string()));
        self
    }
    pub fn note(mut self, id: &str) -> Self {
        self.notes.push(id.to_string());
        self
    }
    /// cond が真のときだけ注記を加える
    pub fn notes_if(self, cond: bool, id: &str) -> Self {
        if cond {
            self.note(id)
        } else {
            self
        }
    }
    pub fn fix(mut self, s: Span, replacement: impl ToString, id: &str) -> Self {
        self.fixes.push(Fix { msg: id.to_string(), span: s, replacement: replacement.to_string() });
        self
    }
    pub fn is_error(&self) -> bool {
        self.level == Level::Error
    }
}

/// 診断の収集器。内部可変性で各段階から追加できるようにする。
#[derive(Default)]
pub struct Diags {
    list: RefCell<Vec<Diagnostic>>,
}

/// 構文の誤り（E0xxx）があれば、それ以外の診断を除く（§14.1）。構文の誤りから回復した残りの部分で起きる
/// 型・借用の誤りや未使用の警告は、構文を直せば消えることが多く、本当の原因を見えにくくする
pub fn suppress_after_syntax_errors(diags: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let is_syntax = |d: &Diagnostic| d.is_error() && d.code.len() == 5 && d.code.starts_with("E0");
    if !diags.iter().any(is_syntax) {
        return diags;
    }
    diags.into_iter().filter(|d| is_syntax(d)).collect()
}

impl Diags {
    pub fn emit(&self, d: Diagnostic) {
        self.list.borrow_mut().push(d);
    }
    pub fn has_errors(&self) -> bool {
        self.list.borrow().iter().any(|d| d.is_error())
    }
    pub fn error_count(&self) -> usize {
        self.list.borrow().iter().filter(|d| d.is_error()).count()
    }
    pub fn take(&self) -> Vec<Diagnostic> {
        std::mem::take(&mut *self.list.borrow_mut())
    }
    pub fn len(&self) -> usize {
        self.list.borrow().len()
    }
    /// 先頭の n 件だけを残す（試しに行った検査の診断を取り消す）
    pub fn truncate(&self, n: usize) {
        self.list.borrow_mut().truncate(n);
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// 増分コンパイルのキャッシュ（tsr_compiler の frontcache）での位置の保存。
///
/// 関数本体の中の位置は本体の先頭からの相対値で保存し、読み込むときに今回の本体の位置に付け替える。
/// こうすると、前にある関数を編集して本体の位置がずれても、キャッシュを使い回せる。本体の外を指す位置は
/// そのまま保存し、[`span_reloc::absolute_used`] で分かるようにする（呼び出し側は位置が変わらないときだけ使い回す）
pub mod span_reloc {
    use super::Span;
    use std::cell::Cell;

    #[derive(Clone, Copy)]
    struct Base {
        file: u32,
        lo: u32,
        hi: u32,
    }

    thread_local! {
        static BASE: Cell<Option<Base>> = const { Cell::new(None) };
        static ABS: Cell<bool> = const { Cell::new(false) };
    }

    /// 本体の範囲（file の lo..hi）を基準にして f を実行する。f の中で本体の外を指す位置を保存したら true も返す
    pub fn with_base<R>(file: u32, lo: u32, hi: u32, f: impl FnOnce() -> R) -> (R, bool) {
        let old = BASE.with(|b| b.replace(Some(Base { file, lo, hi })));
        let old_abs = ABS.with(|a| a.replace(false));
        let r = f();
        let abs = ABS.with(|a| a.replace(old_abs));
        BASE.with(|b| b.set(old));
        (r, abs)
    }

    pub(super) fn encode(s: &Span) -> (u8, u32, u32, u32) {
        if *s == Span::DUMMY {
            return (0, 0, 0, 0);
        }
        if let Some(b) = BASE.with(|b| b.get()) {
            if s.file == b.file && s.lo >= b.lo && s.hi <= b.hi && s.lo <= s.hi {
                return (1, 0, s.lo - b.lo, s.hi - b.lo);
            }
        }
        ABS.with(|a| a.set(true));
        (2, s.file, s.lo, s.hi)
    }

    pub(super) fn decode(t: (u8, u32, u32, u32)) -> Span {
        match t.0 {
            0 => Span::DUMMY,
            1 => {
                let b = BASE.with(|b| b.get()).unwrap_or(Base { file: u32::MAX, lo: 0, hi: 0 });
                Span { file: b.file, lo: b.lo + t.2, hi: b.lo + t.3 }
            }
            _ => Span { file: t.1, lo: t.2, hi: t.3 },
        }
    }
}

impl serde::Serialize for Span {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(&span_reloc::encode(self), s)
    }
}

impl<'de> serde::Deserialize<'de> for Span {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Span, D::Error> {
        let t: (u8, u32, u32, u32) = serde::Deserialize::deserialize(d)?;
        Ok(span_reloc::decode(t))
    }
}
