//! 書式文字列の解析（§13.3）。
//!
//! ```text
//! 穴     := '{' [引数] [':' 指定] '}'
//! 引数   := 整数 | 識別子
//! 指定   := [[埋め文字] 揃え] ['+' | '-'] ['#'] ['0'] [幅] ['.' 精度] [種類]
//! 揃え   := '<' | '^' | '>'
//! 幅     := 整数 | 整数 '$' | 識別子 '$'
//! 精度   := 整数 | 整数 '$' | 識別子 '$' | '*'
//! 種類   := '' | '?' | 'x?' | 'X?' | 'x' | 'X' | 'b' | 'o' | 'e' | 'E'
//! ```
//!
//! 名前で参照する引数（`{x}`・`{:w$}`）は名前解決（lower.rs）で位置引数に書き換え、
//! 型検査（typeck）は位置で参照する形だけを扱う。

/// 引数の参照
#[derive(Clone, Debug, PartialEq)]
pub enum ArgRef {
    /// 次の位置引数（`{}`）
    Next,
    Index(usize),
    Name(String),
}

/// 幅・精度
#[derive(Clone, Debug, PartialEq)]
pub enum Count {
    None,
    Lit(usize),
    Arg(ArgRef),
}

/// 書式化に使うトレイト
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FmtTrait {
    Display,
    Debug,
    LowerHex,
    UpperHex,
    Binary,
    Octal,
    LowerExp,
    UpperExp,
}

impl FmtTrait {
    /// std.fmt の lang 名
    pub fn lang(self) -> &'static str {
        match self {
            FmtTrait::Display => "Display",
            FmtTrait::Debug => "Debug",
            FmtTrait::LowerHex => "LowerHex",
            FmtTrait::UpperHex => "UpperHex",
            FmtTrait::Binary => "Binary",
            FmtTrait::Octal => "Octal",
            FmtTrait::LowerExp => "LowerExp",
            FmtTrait::UpperExp => "UpperExp",
        }
    }
    fn suffix(self) -> &'static str {
        match self {
            FmtTrait::Display => "",
            FmtTrait::Debug => "?",
            FmtTrait::LowerHex => "x",
            FmtTrait::UpperHex => "X",
            FmtTrait::Binary => "b",
            FmtTrait::Octal => "o",
            FmtTrait::LowerExp => "e",
            FmtTrait::UpperExp => "E",
        }
    }
}

/// 揃え（0：指定なし、1：左、2：中央、3：右）
pub const ALIGN_NONE: u8 = 0;
pub const ALIGN_LEFT: u8 = 1;
pub const ALIGN_CENTER: u8 = 2;
pub const ALIGN_RIGHT: u8 = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub fill: char,
    pub align: u8,
    pub plus: bool,
    /// `-` フラグ（標準の実装は使わない。Formatter.sign_minus で読める）
    pub minus: bool,
    pub alternate: bool,
    pub zero: bool,
    pub width: Count,
    pub precision: Count,
    /// 精度が `*`（次の位置引数から取る）
    pub precision_star: bool,
    pub tr: FmtTrait,
    /// `x?`（1）・`X?`（2）：Debug の中の整数を16進で書く。0 はなし
    pub debug_hex: u8,
}

impl Spec {
    /// `{}`・`{:?}` のように、幅・精度・フラグを持たない
    pub fn is_plain(&self) -> bool {
        self.align == ALIGN_NONE
            && !self.plus
            && !self.minus
            && self.debug_hex == 0
            && !self.alternate
            && !self.zero
            && self.width == Count::None
            && self.precision == Count::None
            && !self.precision_star
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Lit(String),
    Hole { arg: ArgRef, spec: Spec },
}

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_ident_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

struct P<'a> {
    s: &'a [char],
    i: usize,
}

impl P<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }
    fn peek2(&self) -> Option<char> {
        self.s.get(self.i + 1).copied()
    }
    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn int(&mut self) -> Option<usize> {
        let st = self.i;
        let mut v: usize = 0;
        while let Some(c) = self.peek().filter(|c| c.is_ascii_digit()) {
            v = v.saturating_mul(10).saturating_add(c as usize - '0' as usize);
            self.i += 1;
        }
        (self.i > st).then_some(v)
    }
    fn ident(&mut self) -> Option<String> {
        if !self.peek().map(is_ident_start).unwrap_or(false) {
            return None;
        }
        let mut s = String::new();
        while let Some(c) = self.peek().filter(|c| is_ident_char(*c)) {
            s.push(c);
            self.i += 1;
        }
        Some(s)
    }
    /// 幅・精度：整数、整数$、識別子$
    fn count(&mut self) -> Result<Count, String> {
        let save = self.i;
        if let Some(n) = self.int() {
            if self.eat('$') {
                return Ok(Count::Arg(ArgRef::Index(n)));
            }
            return Ok(Count::Lit(n));
        }
        if let Some(id) = self.ident() {
            if self.eat('$') {
                return Ok(Count::Arg(ArgRef::Name(id)));
            }
            // 識別子のあとに $ がなければ、種類（x など）かもしれない
            self.i = save;
        }
        Ok(Count::None)
    }
}

fn parse_spec(p: &mut P) -> Result<Spec, String> {
    let mut sp = Spec {
        fill: ' ',
        align: ALIGN_NONE,
        plus: false,
        minus: false,
        alternate: false,
        zero: false,
        width: Count::None,
        precision: Count::None,
        precision_star: false,
        tr: FmtTrait::Display,
        debug_hex: 0,
    };
    let align_of = |c: Option<char>| match c {
        Some('<') => Some(ALIGN_LEFT),
        Some('^') => Some(ALIGN_CENTER),
        Some('>') => Some(ALIGN_RIGHT),
        _ => None,
    };
    if let (Some(f), Some(a)) = (p.peek(), align_of(p.peek2())) {
        if f != '}' {
            sp.fill = f;
            sp.align = a;
            p.i += 2;
        }
    }
    if sp.align == ALIGN_NONE {
        if let Some(a) = align_of(p.peek()) {
            sp.align = a;
            p.i += 1;
        }
    }
    if p.eat('+') {
        sp.plus = true;
    } else if p.eat('-') {
        sp.minus = true;
    }
    if p.eat('#') {
        sp.alternate = true;
    }
    // 0 フラグ：0 のあとに $ が続く（`{:0$}`）なら幅の引数
    if p.peek() == Some('0') && p.peek2() != Some('$') {
        sp.zero = true;
        p.i += 1;
    }
    sp.width = p.count()?;
    if p.eat('.') {
        if p.eat('*') {
            sp.precision_star = true;
        } else {
            sp.precision = p.count()?;
            if sp.precision == Count::None {
                return Err("expected a precision after `.`".into());
            }
        }
    }
    let rest: String = p.s[p.i..].iter().collect();
    sp.tr = match rest.as_str() {
        "" => FmtTrait::Display,
        "?" => FmtTrait::Debug,
        "x" => FmtTrait::LowerHex,
        "X" => FmtTrait::UpperHex,
        "b" => FmtTrait::Binary,
        "o" => FmtTrait::Octal,
        "e" => FmtTrait::LowerExp,
        "E" => FmtTrait::UpperExp,
        "x?" => {
            sp.debug_hex = 1;
            FmtTrait::Debug
        }
        "X?" => {
            sp.debug_hex = 2;
            FmtTrait::Debug
        }
        other => return Err(format!("unknown format type `{}`", other)),
    };
    p.i = p.s.len();
    Ok(sp)
}

/// 書式文字列を解析する
pub fn parse(s: &str) -> Result<Vec<Piece>, String> {
    let mut out = vec![];
    let mut lit = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        match c {
            '{' if chars.get(i) == Some(&'{') => {
                i += 1;
                lit.push('{');
            }
            '}' if chars.get(i) == Some(&'}') => {
                i += 1;
                lit.push('}');
            }
            '{' => {
                let st = i;
                while i < chars.len() && chars[i] != '}' {
                    if chars[i] == '{' {
                        return Err("`{` inside a placeholder (use `{{` for a literal `{`)".into());
                    }
                    i += 1;
                }
                if i >= chars.len() {
                    return Err("unterminated `{`".into());
                }
                let inner = &chars[st..i];
                i += 1;
                let mut p = P { s: inner, i: 0 };
                let arg = if let Some(n) = p.int() {
                    ArgRef::Index(n)
                } else if let Some(id) = p.ident() {
                    ArgRef::Name(id)
                } else {
                    ArgRef::Next
                };
                let spec = if p.eat(':') {
                    parse_spec(&mut p)?
                } else if p.i < inner.len() {
                    let rest: String = inner.iter().collect();
                    return Err(format!("invalid placeholder `{{{}}}`", rest));
                } else {
                    parse_spec(&mut P { s: &[], i: 0 })?
                };
                if !lit.is_empty() {
                    out.push(Piece::Lit(std::mem::take(&mut lit)));
                }
                out.push(Piece::Hole { arg, spec });
            }
            '}' => return Err("unmatched `}` (use `}}` for a literal `}`)".into()),
            c => lit.push(c),
        }
    }
    if !lit.is_empty() {
        out.push(Piece::Lit(lit));
    }
    Ok(out)
}

fn render_arg(a: &ArgRef) -> String {
    match a {
        ArgRef::Next => String::new(),
        ArgRef::Index(i) => i.to_string(),
        ArgRef::Name(n) => n.clone(),
    }
}

fn render_count(c: &Count) -> String {
    match c {
        Count::None => String::new(),
        Count::Lit(n) => n.to_string(),
        Count::Arg(a) => format!("{}$", render_arg(a)),
    }
}

/// 解析した書式文字列を文字列に戻す（名前の引数を位置に書き換えたあとに使う）
pub fn render(pieces: &[Piece]) -> String {
    let mut s = String::new();
    for p in pieces {
        match p {
            Piece::Lit(l) => s.push_str(&l.replace('{', "{{").replace('}', "}}")),
            Piece::Hole { arg, spec } => {
                s.push('{');
                s.push_str(&render_arg(arg));
                let mut sp = String::new();
                if spec.align != ALIGN_NONE {
                    if spec.fill != ' ' {
                        sp.push(spec.fill);
                    }
                    sp.push(match spec.align {
                        ALIGN_LEFT => '<',
                        ALIGN_CENTER => '^',
                        _ => '>',
                    });
                }
                if spec.plus {
                    sp.push('+');
                }
                if spec.minus {
                    sp.push('-');
                }
                if spec.alternate {
                    sp.push('#');
                }
                if spec.zero {
                    sp.push('0');
                }
                sp.push_str(&render_count(&spec.width));
                if spec.precision_star {
                    sp.push_str(".*");
                } else if spec.precision != Count::None {
                    sp.push('.');
                    sp.push_str(&render_count(&spec.precision));
                }
                match spec.debug_hex {
                    1 => sp.push('x'),
                    2 => sp.push('X'),
                    _ => {}
                }
                sp.push_str(spec.tr.suffix());
                if !sp.is_empty() {
                    s.push(':');
                    s.push_str(&sp);
                }
                s.push('}');
            }
        }
    }
    s
}

/// 名前で参照する引数を、explicit 個の明示的な引数のあとに追加する位置引数に書き換える。
/// 戻り値は（書き換えた書式文字列, 追加する引数の名前の列）。名前の参照がなければ None
pub fn rewrite_named(s: &str, explicit: usize, named: &[String]) -> Option<(String, Vec<String>)> {
    let mut pieces = parse(s).ok()?;
    let mut names: Vec<String> = vec![];
    let mut changed = false;
    // 名前付きの引数（`x = 式`）は位置引数の後ろ、explicit 個の最後の named.len() 個に並んでいる
    let first_named = explicit - named.len();
    let mut index_of = |n: &str, names: &mut Vec<String>| -> usize {
        changed = true;
        if let Some(k) = named.iter().position(|x| x == n) {
            return first_named + k;
        }
        let k = match names.iter().position(|x| x == n) {
            Some(k) => k,
            None => {
                names.push(n.to_string());
                names.len() - 1
            }
        };
        explicit + k
    };
    for p in pieces.iter_mut() {
        if let Piece::Hole { arg, spec } = p {
            if let ArgRef::Name(n) = arg {
                *arg = ArgRef::Index(index_of(n, &mut names));
            }
            for c in [&mut spec.width, &mut spec.precision] {
                if let Count::Arg(ArgRef::Name(n)) = c {
                    *c = Count::Arg(ArgRef::Index(index_of(n, &mut names)));
                }
            }
        }
    }
    if !changed {
        return None;
    }
    Some((render(&pieces), names))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        for s in ["a{}b", "{:?}", "{0:>8}", "{:*^10.3}", "{:+#010x}", "{1:.*}", "{:w$.p$e}", "{{x}}", "{:<5}", "{:08.2}", "{:#?}", "{:0$}", "{:x?}", "{:#X?}", "{:-5}", "{:>-8.2x?}"] {
            let p = parse(s).unwrap();
            assert_eq!(render(&p), s, "{}", s);
        }
    }

    #[test]
    fn named() {
        let (s, n) = rewrite_named("{x} {y:>w$} {x:?}", 1, &[]).unwrap();
        assert_eq!(s, "{1} {2:>3$} {1:?}");
        assert_eq!(n, vec!["x", "y", "w"]);
        assert!(rewrite_named("{} {0}", 2, &[]).is_none());
        // 名前付きの引数 a（位置 1）と、スコープの変数 b
        let (s, n) = rewrite_named("{} {a} {b} {a:?}", 2, &["a".to_string()]).unwrap();
        assert_eq!(s, "{} {1} {2} {1:?}");
        assert_eq!(n, vec!["b"]);
        let (s, n) = rewrite_named("{a}", 1, &["a".to_string()]).unwrap();
        assert_eq!((s.as_str(), n.len()), ("{0}", 0));
    }

    #[test]
    fn errors() {
        assert!(parse("{").is_err());
        assert!(parse("}").is_err());
        assert!(parse("{:q}").is_err());
        assert!(parse("{:+-5}").is_err());
        assert!(parse("{x y}").is_err());
    }
}
