//! 字句解析器（詳細設計書 2章）。1文字先読みで手書きし、失敗で停止しない。

use crate::token::{keyword, Token, K};
use tsr_diag::{Diagnostic, Diags, Span};

pub struct Lexer<'a> {
    src: &'a [u8],
    text: &'a str,
    pos: usize,
    file: u32,
    diags: &'a Diags,
}

/// ソース全体をトリビア込みのトークン列（ロスレス）に分解する。
pub fn lex(text: &str, file: u32, diags: &Diags) -> Vec<Token> {
    let mut lx = Lexer { src: text.as_bytes(), text, pos: 0, file, diags };
    let mut out = vec![];
    loop {
        let t = lx.next_token();
        let eof = t.kind == K::Eof;
        out.push(t);
        if eof {
            break;
        }
    }
    out
}

impl<'a> Lexer<'a> {
    fn peek(&self, n: usize) -> u8 {
        *self.src.get(self.pos + n).unwrap_or(&0)
    }
    fn span(&self, lo: usize) -> Span {
        Span::new(self.file, lo as u32, self.pos as u32)
    }
    fn err(&self, code: &str, msg: &str, lo: usize) {
        self.diags.emit(Diagnostic::error(code, msg).span(self.span(lo)));
    }

    fn next_token(&mut self) -> Token {
        let lo = self.pos;
        let kind = self.scan();
        Token { kind, span: self.span(lo) }
    }

    fn scan(&mut self) -> K {
        let c = self.peek(0);
        if self.pos >= self.src.len() {
            return K::Eof;
        }
        match c {
            b'\n' => {
                self.pos += 1;
                K::Newline
            }
            b'\r' if self.peek(1) == b'\n' => {
                self.pos += 2;
                K::Newline
            }
            b' ' | b'\t' | b'\r' => {
                while matches!(self.peek(0), b' ' | b'\t') || (self.peek(0) == b'\r' && self.peek(1) != b'\n') {
                    self.pos += 1;
                }
                K::Whitespace
            }
            b'/' if self.peek(1) == b'/' => {
                let doc = self.peek(2) == b'/' && self.peek(3) != b'/';
                while self.pos < self.src.len() && self.peek(0) != b'\n' {
                    self.pos += 1;
                }
                if doc {
                    K::DocComment
                } else {
                    K::LineComment
                }
            }
            b'/' if self.peek(1) == b'*' => {
                let lo = self.pos;
                self.pos += 2;
                let mut depth = 1;
                while depth > 0 {
                    if self.pos >= self.src.len() {
                        self.err("E0005", "syntax-unterminated-comment", lo);
                        break;
                    }
                    if self.peek(0) == b'/' && self.peek(1) == b'*' {
                        depth += 1;
                        self.pos += 2;
                    } else if self.peek(0) == b'*' && self.peek(1) == b'/' {
                        depth -= 1;
                        self.pos += 2;
                    } else {
                        self.pos += 1;
                    }
                }
                K::BlockComment
            }
            b'r' if self.peek(1) == b'#' && is_ident_start(self.peek(2)) => {
                self.pos += 2;
                while is_ident_cont(self.peek(0)) {
                    self.pos += 1;
                }
                K::RawIdent
            }
            // 生文字列 r"…"・r#"…"#（# の数は任意。同じ数の # が続く " で終わる。§1.5）
            b'r' if self.raw_str_start(1).is_some() => {
                let lo = self.pos;
                if self.raw_str(lo, 1) {
                    K::RawStr
                } else {
                    K::Error
                }
            }
            // 生バイト文字列 br"…"・br#"…"#
            b'b' if self.peek(1) == b'r' && self.raw_str_start(2).is_some() => {
                let lo = self.pos;
                if self.raw_str(lo, 2) {
                    K::ByteStr
                } else {
                    K::Error
                }
            }
            b'b' if self.peek(1) == b'"' => {
                self.pos += 1;
                self.string(self.pos - 1);
                K::ByteStr
            }
            b'b' if self.peek(1) == b'\'' => {
                self.pos += 1;
                let lo = self.pos - 1;
                self.char_lit(lo);
                K::Byte
            }
            c if is_ident_start(c) => {
                let lo = self.pos;
                while is_ident_cont(self.peek(0)) {
                    self.pos += 1;
                }
                let s = &self.text[lo..self.pos];
                match keyword(s) {
                    Some(K::KwReserved) => {
                        self.err("E0006", "syntax-reserved-word", lo);
                        K::Ident
                    }
                    Some(k) => k,
                    None => K::Ident,
                }
            }
            b'0'..=b'9' => self.number(),
            b'"' => {
                let lo = self.pos;
                if self.peek(1) == b'"' && self.peek(2) == b'"' {
                    self.pos += 3;
                    loop {
                        if self.pos >= self.src.len() {
                            self.err("E0002", "syntax-unterminated-string", lo);
                            return K::Error;
                        }
                        if self.peek(0) == b'"' && self.peek(1) == b'"' && self.peek(2) == b'"' {
                            self.pos += 3;
                            break;
                        }
                        if self.peek(0) == b'\\' {
                            self.pos += 1;
                        }
                        self.pos += 1;
                    }
                    return K::Str;
                }
                if self.string(lo) {
                    K::Str
                } else {
                    K::Error
                }
            }
            b'\'' => {
                // ライフタイムか文字リテラルか：' 識別子 の直後が ' でなければライフタイム
                if is_ident_start(self.peek(1)) {
                    let mut n = 2;
                    while is_ident_cont(self.peek(n)) {
                        n += 1;
                    }
                    if self.peek(n) != b'\'' {
                        self.pos += n;
                        return K::Lifetime;
                    }
                }
                let lo = self.pos;
                if self.char_lit(lo) {
                    K::Char
                } else {
                    K::Error
                }
            }
            _ => self.punct(),
        }
    }

    /// self.pos + off から `#`…`"` が続けば # の数を返す
    fn raw_str_start(&self, off: usize) -> Option<usize> {
        let mut n = 0;
        while self.peek(off + n) == b'#' {
            n += 1;
        }
        (self.peek(off + n) == b'"').then_some(n)
    }

    /// 生文字列を読む（off は接頭辞 r・br の長さ）。閉じていなければ E0002
    fn raw_str(&mut self, lo: usize, off: usize) -> bool {
        let n = self.raw_str_start(off).unwrap_or(0);
        self.pos += off + n + 1;
        loop {
            if self.pos >= self.src.len() {
                self.err("E0002", "syntax-unterminated-string", lo);
                return false;
            }
            if self.peek(0) == b'"' && (1..=n).all(|i| self.peek(i) == b'#') {
                self.pos += 1 + n;
                return true;
            }
            self.pos += 1;
        }
    }

    fn string(&mut self, lo: usize) -> bool {
        self.pos += 1; // opening quote
        loop {
            if self.pos >= self.src.len() || self.peek(0) == b'\n' && false {
                self.err("E0002", "syntax-unterminated-string", lo);
                return false;
            }
            match self.peek(0) {
                b'"' => {
                    self.pos += 1;
                    return true;
                }
                b'\\' => self.pos += 2,
                _ => self.pos += 1,
            }
        }
    }

    fn char_lit(&mut self, lo: usize) -> bool {
        self.pos += 1;
        if self.peek(0) == b'\\' {
            self.pos += 2;
            while self.pos < self.src.len() && self.peek(0) != b'\'' && self.peek(0) != b'\n' {
                self.pos += 1;
            }
        } else {
            // UTF-8 1文字
            let rest = &self.text[self.pos..];
            if let Some(c) = rest.chars().next() {
                self.pos += c.len_utf8();
            }
        }
        if self.peek(0) != b'\'' {
            self.err("E0007", "syntax-bad-char", lo);
            return false;
        }
        self.pos += 1;
        true
    }

    fn number(&mut self) -> K {
        let c1 = self.peek(1);
        if self.peek(0) == b'0' && matches!(c1, b'x' | b'o' | b'b') {
            self.pos += 2;
            while self.peek(0).is_ascii_hexdigit() || self.peek(0) == b'_' {
                // 0b101u8 のサフィックスを数字と混同しない
                if c1 != b'x' && self.peek(0).is_ascii_alphabetic() {
                    break;
                }
                self.pos += 1;
            }
            self.suffix();
            return K::Int;
        }
        while self.peek(0).is_ascii_digit() || self.peek(0) == b'_' {
            self.pos += 1;
        }
        let mut float = false;
        if self.peek(0) == b'.' && self.peek(1).is_ascii_digit() {
            float = true;
            self.pos += 1;
            while self.peek(0).is_ascii_digit() || self.peek(0) == b'_' {
                self.pos += 1;
            }
        }
        if matches!(self.peek(0), b'e' | b'E')
            && (self.peek(1).is_ascii_digit() || (matches!(self.peek(1), b'+' | b'-') && self.peek(2).is_ascii_digit()))
        {
            float = true;
            self.pos += 2;
            while self.peek(0).is_ascii_digit() {
                self.pos += 1;
            }
        }
        let lo_suffix = self.pos;
        self.suffix();
        let suf = &self.text[lo_suffix..self.pos];
        if suf == "f32" || suf == "f64" {
            float = true;
        }
        if float {
            K::Float
        } else {
            K::Int
        }
    }

    fn suffix(&mut self) {
        if is_ident_start(self.peek(0)) {
            while is_ident_cont(self.peek(0)) {
                self.pos += 1;
            }
        }
    }

    fn punct(&mut self) -> K {
        use K::*;
        let c = self.peek(0);
        let c1 = self.peek(1);
        let c2 = self.peek(2);
        let (k, n) = match (c, c1, c2) {
            (b'.', b'.', b'=') => (DotDotEq, 3),
            (b'.', b'.', _) => (DotDot, 2),
            (b'<', b'<', b'=') => (ShlEq, 3),
            (b'>', b'>', b'=') => (ShrEq, 3),
            (b'-', b'>', _) => (Arrow, 2),
            (b'=', b'>', _) => (FatArrow, 2),
            (b'=', b'=', _) => (EqEq, 2),
            (b'!', b'=', _) => (Ne, 2),
            (b'<', b'=', _) => (Le, 2),
            (b'>', b'=', _) => (Ge, 2),
            (b'<', b'<', _) => (Shl, 2),
            (b'>', b'>', _) => (Shr, 2),
            (b'&', b'&', _) => (AndAnd, 2),
            (b'|', b'|', _) => (OrOr, 2),
            (b'+', b'=', _) => (PlusEq, 2),
            (b'-', b'=', _) => (MinusEq, 2),
            (b'*', b'=', _) => (StarEq, 2),
            (b'/', b'=', _) => (SlashEq, 2),
            (b'%', b'=', _) => (PercentEq, 2),
            (b'^', b'=', _) => (CaretEq, 2),
            (b'&', b'=', _) => (AmpEq, 2),
            (b'|', b'=', _) => (PipeEq, 2),
            (b'{', _, _) => (LBrace, 1),
            (b'}', _, _) => (RBrace, 1),
            (b'(', _, _) => (LParen, 1),
            (b')', _, _) => (RParen, 1),
            (b'[', _, _) => (LBracket, 1),
            (b']', _, _) => (RBracket, 1),
            (b',', _, _) => (Comma, 1),
            (b'.', _, _) => (Dot, 1),
            (b':', _, _) => (Colon, 1),
            (b';', _, _) => (Semi, 1),
            (b'@', _, _) => (At, 1),
            (b'?', _, _) => (Question, 1),
            (b'#', _, _) => (Hash, 1),
            (b'+', _, _) => (Plus, 1),
            (b'-', _, _) => (Minus, 1),
            (b'*', _, _) => (Star, 1),
            (b'/', _, _) => (Slash, 1),
            (b'%', _, _) => (Percent, 1),
            (b'^', _, _) => (Caret, 1),
            (b'!', _, _) => (Bang, 1),
            (b'&', _, _) => (Amp, 1),
            (b'|', _, _) => (Pipe, 1),
            (b'=', _, _) => (Eq, 1),
            (b'<', _, _) => (Lt, 1),
            (b'>', _, _) => (Gt, 1),
            _ => {
                let lo = self.pos;
                let ch = self.text[self.pos..].chars().next().unwrap();
                self.pos += ch.len_utf8();
                self.diags.emit(
                    Diagnostic::error("E0001", "syntax-unknown-char").arg("ch", ch.escape_default()).span(self.span(lo)),
                );
                return Error;
            }
        };
        self.pos += n;
        k
    }
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}
fn is_ident_cont(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// 文字列リテラル本体（引用符を除く）のエスケープを解釈する。
/// 生文字列のトークンの中身（接頭辞 r・br、# と引用符を除く）
pub fn raw_str_body(s: &str) -> &str {
    let s = s.strip_prefix('b').unwrap_or(s);
    let s = s.strip_prefix('r').unwrap_or(s);
    let n = s.bytes().take_while(|c| *c == b'#').count();
    &s[n + 1..s.len() - 1 - n]
}

pub fn unescape(body: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut it = body.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }
        let e = it.next().ok_or("\\")?;
        match e {
            'n' => out.push(b'\n'),
            't' => out.push(b'\t'),
            'r' => out.push(b'\r'),
            '\\' => out.push(b'\\'),
            '"' => out.push(b'"'),
            '\'' => out.push(b'\''),
            '0' => out.push(0),
            '\n' => {
                while matches!(it.peek(), Some(' ') | Some('\t')) {
                    it.next();
                }
            }
            'x' => {
                let h: String = [it.next().ok_or("x")?, it.next().ok_or("x")?].iter().collect();
                out.push(u8::from_str_radix(&h, 16).map_err(|_| format!("\\x{}", h))?);
            }
            'u' => {
                if it.next() != Some('{') {
                    return Err("\\u".into());
                }
                let mut h = String::new();
                for c in it.by_ref() {
                    if c == '}' {
                        break;
                    }
                    h.push(c);
                }
                let v = u32::from_str_radix(&h.replace('_', ""), 16).map_err(|_| format!("\\u{{{}}}", h))?;
                let ch = char::from_u32(v).ok_or(format!("\\u{{{}}}", h))?;
                let mut buf = [0u8; 4];
                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            }
            other => return Err(format!("\\{}", other)),
        }
    }
    Ok(out)
}

/// 複数行文字列：終端 """ の字下げ分を各行から除去する（2.1）
pub fn dedent_multiline(body: &str) -> String {
    let body = body.strip_prefix('\n').unwrap_or(body);
    let lines: Vec<&str> = body.split('\n').collect();
    let last = lines.last().copied().unwrap_or("");
    let indent = if last.trim().is_empty() { last.len() } else { 0 };
    let mut out = Vec::new();
    let n = lines.len();
    for (i, l) in lines.iter().enumerate() {
        if i == n - 1 && l.trim().is_empty() {
            break;
        }
        let strip = l.len().min(indent);
        let cut = if l[..strip].trim().is_empty() { &l[strip..] } else { l.trim_start() };
        out.push(cut);
    }
    let mut s = out.join("\n");
    if indent > 0 || last.trim().is_empty() {
        s.push('\n');
        if lines.len() == 1 {
            s.clear();
        }
    }
    // 終端行が字下げ行の場合、最後の改行を残さない（Swift 同様）
    if s.ends_with('\n') {
        s.pop();
    }
    s
}

/// 整数リテラルを値と型サフィックスに分解する
pub fn parse_int(text: &str) -> Option<(u128, Option<String>)> {
    let t: String = text.chars().filter(|&c| c != '_').collect();
    let (radix, digits) = if let Some(r) = t.strip_prefix("0x") {
        (16, r)
    } else if let Some(r) = t.strip_prefix("0o") {
        (8, r)
    } else if let Some(r) = t.strip_prefix("0b") {
        (2, r)
    } else {
        (10, t.as_str())
    };
    let suffixes = ["i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize"];
    let mut suffix = None;
    let mut d = digits;
    for s in suffixes {
        if let Some(rest) = digits.strip_suffix(s) {
            if !rest.is_empty() && (radix != 16 || !s.starts_with('u') || true) {
                // 16進の 'u'/'i' は数字でないため曖昧さはない
                d = rest;
                suffix = Some(s.to_string());
                break;
            }
        }
    }
    let v = u128::from_str_radix(d, radix).ok()?;
    Some((v, suffix))
}

pub fn parse_float(text: &str) -> Option<(f64, Option<String>)> {
    let t: String = text.chars().filter(|&c| c != '_').collect();
    for s in ["f32", "f64"] {
        if let Some(r) = t.strip_suffix(s) {
            return r.parse::<f64>().ok().map(|v| (v, Some(s.to_string())));
        }
    }
    t.parse::<f64>().ok().map(|v| (v, None))
}
