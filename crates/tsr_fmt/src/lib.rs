//! 公式スタイルのフォーマッタ（T-05）。設定項目は行長のみ。
//!
//! ロスレスなトークン列（コメント・改行を含む）から出力を組み立て直すため、
//! コメントは失われない。v0.1 では行の折り返しは行わず、次を正規化する：
//! 字下げ（4空白）、演算子・カンマ・コロンの前後の空白、連続する空行（最大1行）、
//! 行末の空白、ファイル末尾の改行。

use tsr_diag::Diags;
use tsr_syntax::lexer::lex;
use tsr_syntax::token::{Token, K};

pub struct Config {
    pub max_width: usize,
}

impl Default for Config {
    fn default() -> Self {
        Config { max_width: 100 }
    }
}

fn is_operand_end(k: K) -> bool {
    use K::*;
    matches!(
        k,
        Ident | RawIdent | Int | Float | Str | RawStr | ByteStr | Char | Byte | Lifetime | RParen | RBracket | RBrace | KwTrue
            | KwFalse | KwSelfValue | KwSelfType | Question | Underscore
    )
}

fn is_keyword(k: K) -> bool {
    use K::*;
    matches!(
        k,
        KwFn | KwLet | KwMut | KwStruct | KwEnum | KwTrait | KwImpl | KwType | KwMatch | KwIf | KwElse | KwWhile | KwFor
            | KwIn | KwLoop | KwBreak | KwContinue | KwReturn | KwPub | KwUse | KwAs | KwUnsafe | KwAsync | KwComptime
            | KwExtern | KwConst | KwDyn | KwStatic
    )
}

/// ソースを整形する。構文エラーがある場合は None（壊さないため）
pub fn format_source(src: &str, _cfg: &Config) -> Option<String> {
    let diags = Diags::default();
    let _ = tsr_syntax::parse_file(src, 0, &diags);
    if diags.has_errors() {
        return None;
    }
    let toks = lex(src, 0, &diags);
    let text = |t: &Token| &src[t.span.lo as usize..t.span.hi as usize];
    // 行ごとにトークンを分ける（改行トークンで区切る）
    let mut lines: Vec<Vec<Token>> = vec![vec![]];
    for t in &toks {
        match t.kind {
            K::Newline => lines.push(vec![]),
            K::Whitespace | K::Eof => {}
            K::BlockComment => {
                // 複数行のブロックコメントはそのまま1要素として扱う
                lines.last_mut().unwrap().push(*t);
            }
            _ => lines.last_mut().unwrap().push(*t),
        }
    }
    let mut out = String::new();
    let mut depth: i32 = 0;
    let mut blank = 0;
    let mut stack: Vec<(K, bool)> = vec![];
    let mut prev_line_cont = false;
    let mut bracket_kinds: Vec<u8> = vec![];
    let mut last_bracket_impl = false;
    let mut last_bracket_type_prefix = false;
    let mut use_group = false;
    let mut in_closure = false;
    let mut closure_open_just = false;
    // 単独の行の `where` に続く述語の行（`{` まで）は1段下げる
    let mut where_block = false;
    for line in &lines {
        if line.is_empty() {
            blank += 1;
            continue;
        }
        if blank > 0 && !out.is_empty() && !out.ends_with("{\n") {
            out.push('\n');
        }
        blank = 0;
        // 行頭の閉じ括弧は字下げを1段戻す
        let mut lead_close = 0;
        for t in line {
            if matches!(t.kind, K::RBrace | K::RParen | K::RBracket) {
                lead_close += 1;
            } else {
                break;
            }
        }
        let open_at_line: i32 = stack.iter().filter(|(_, nl)| *nl).count() as i32;
        let _ = depth;
        // 行頭の閉じ括弧のうち、行末で開いた括弧に対応するものだけ字下げを戻す
        let closing_nl = stack.iter().rev().take(lead_close as usize).filter(|(_, nl)| *nl).count() as i32;
        let mut indent = (open_at_line - closing_nl).max(0);
        // 行頭の . ? による継続行
        if matches!(line[0].kind, K::Dot | K::Question) || prev_line_cont {
            indent += 1;
        }
        if where_block {
            if line[0].kind == K::LBrace {
                where_block = false;
            } else {
                indent += 1;
                if line.iter().rev().find(|t| !t.kind.is_trivia()).map(|t| t.kind) == Some(K::LBrace) {
                    where_block = false;
                }
            }
        }
        let sig: Vec<&Token> = line.iter().filter(|t| !t.kind.is_trivia()).collect();
        if sig.len() == 1 && sig[0].kind == K::Ident && text(sig[0]) == "where" {
            where_block = true;
        }
        let mut s = "    ".repeat(indent as usize);
        let mut prev: Option<K> = None;
        let mut prev_prev: Option<K> = None;
        // 直前の字句が文脈上の予約語 `move` か（`move |x| …`）
        let mut prev_is_move = false;
        for (i, t) in line.iter().enumerate() {
            let k = t.kind;
            let tx = text(t);
            if let Some(p) = prev {
                // 型の []T・[N]T：要素型の前に空白を入れない
                let type_prefix_close = p == K::RBracket && last_bracket_type_prefix;
                let in_use_group = (p == K::LBrace && use_group) || (k == K::RBrace && use_group);
                // クロージャの引数リスト |x: T| の内側には空白を入れない
                let closure_inner = (p == K::Pipe && closure_open_just) || (k == K::Pipe && in_closure);
                // 高階の束縛 `for['a]`：`for` と `[` の間に空白を入れない（`for [a, b] in …` のパターンとは次の字句で区別する）
                let for_binder = p == K::KwFor && k == K::LBracket && line.get(i + 1).map(|x| x.kind == K::Lifetime).unwrap_or(false);
                if type_prefix_close && matches!(k, K::Ident | K::KwSelfType | K::Amp | K::Star | K::LBracket | K::LParen | K::KwFn) {
                } else if in_use_group || closure_inner || for_binder {
                } else if p == K::RBracket && last_bracket_impl {
                    s.push(' ');
                } else if needs_space(p, k, prev_prev) {
                    s.push(' ');
                }
            }
            closure_open_just = false;
            if k == K::Pipe {
                if in_closure {
                    in_closure = false;
                } else if prev_is_move || !prev.map(is_operand_end).unwrap_or(false) {
                    // `move |x| …` の `|` もクロージャの引数リストの始まり
                    in_closure = true;
                    closure_open_just = true;
                }
            }
            if k == K::LBrace && prev == Some(K::Dot) {
                use_group = true;
            } else if k == K::RBrace && use_group {
                use_group = false;
            }
            if k == K::LBracket {
                let next_close = line.get(i + 1).map(|x| x.kind == K::RBracket).unwrap_or(false);
                let after_operand = prev.map(|p| is_operand_end(p) && p != K::Lifetime).unwrap_or(false);
                let for_binder = prev == Some(K::KwFor) && line.get(i + 1).map(|x| x.kind == K::Lifetime).unwrap_or(false);
                bracket_kinds.push(if prev == Some(K::KwImpl) || for_binder { 2 } else if next_close || !after_operand { 1 } else { 0 });
            }
            if k == K::RBracket {
                let kind = bracket_kinds.pop().unwrap_or(0);
                last_bracket_type_prefix = kind == 1;
                last_bracket_impl = kind == 2;
            }
            if k == K::BlockComment && tx.contains('\n') {
                s.push_str(tx);
            } else {
                s.push_str(tx);
            }
            match k {
                K::LBrace | K::LParen | K::LBracket => {
                    // 行末で開いた括弧だけが字下げを増やす
                    let ends_line = line[i + 1..].iter().all(|x| x.kind.is_trivia());
                    stack.push((k, ends_line));
                }
                K::RBrace | K::RParen | K::RBracket => {
                    stack.pop();
                }
                _ => {}
            }
            if !k.is_trivia() {
                prev_prev = prev;
                prev = Some(k);
                prev_is_move = k == K::Ident && tx == "move";
            }
        }
        let last = line.iter().rev().find(|t| !t.kind.is_trivia()).map(|t| t.kind);
        prev_line_cont = matches!(last, Some(k) if (k.is_binop() && k != K::Pipe) || k.is_assign_op() || matches!(k, K::Arrow | K::FatArrow | K::Dot))
            && !matches!(last, Some(K::LBrace));
        depth = stack.len() as i32;
        out.push_str(s.trim_end());
        out.push('\n');
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    if out.trim().is_empty() {
        return Some(String::new());
    }
    Some(out)
}

fn needs_space(p: K, k: K, pp: Option<K>) -> bool {
    use K::*;
    if p.is_trivia() || k.is_trivia() {
        return !(k == LineComment && false);
    }
    if p == Dot && k == LBrace {
        return false;
    }
    if k == LBrace {
        return true;
    }
    if p == Amp && k == Lifetime {
        return false;
    }
    if p == Lifetime && k == LBracket {
        return true;
    }
    if p == Star && matches!(k, KwMut | KwConst) {
        return false;
    }
    // 単項演算子の後には空白を入れない
    // ラベル（'a）は値ではない：`break 'a -1` の - は単項
    let unary_prev = matches!(p, Minus | Bang | Star | Amp | AndAnd) && (!pp.map(is_operand_end).unwrap_or(false) || pp == Some(Lifetime) && p == Minus);
    if unary_prev {
        return false;
    }
    match (p, k) {
        // 束縛して照合するパターン `name @ pat`・`rest @ ..`（属性 `@derive` は名前の後には来ない）
        (At, _) if matches!(pp, Some(Ident | RawIdent)) => true,
        (KwFn, LParen) => false,
        // 可視性 `pub(package)`（§3.8）
        (KwPub, LParen) => false,
        (a, Amp | Star | Minus | Bang | AndAnd) if is_keyword(a) => true,
        (_, Comma) | (_, Semi) => false,
        (Comma, _) | (Semi, _) => !matches!(k, RParen | RBracket),
        (_, Dot) | (Dot, _) => false,
        // パターンの残り `R { a, .. }`・`E.V { .. }` の `{`・`}` との間には空白を入れる
        (DotDot, RBrace) | (LBrace, DotDot) => true,
        // 片側を省いた範囲のパターン `1.. =>`・`0 | ..=9`：`=>`・`=`・`|`・`if` とは離す（`1..=>` は `..=` と読まれる）
        (DotDot, FatArrow | Eq | Pipe | KwIf) | (FatArrow | Eq | Pipe, DotDot | DotDotEq) => true,
        (_, DotDot) | (DotDot, _) | (_, DotDotEq) | (DotDotEq, _) => false,
        (_, Question) => false,
        (At, _) => false,
        (_, Colon) => false,
        (Colon, _) => true,
        (LParen, _) | (LBracket, _) => false,
        (_, RParen) | (_, RBracket) => false,
        (LBrace, RBrace) => false,
        (LBrace, _) | (_, RBrace) => true,
        (_, LParen) => !(is_operand_end(p) || matches!(p, Pipe | KwFn) && false) && !is_operand_end(p) || is_keyword(p) && !matches!(p, KwSelfValue | KwSelfType),
        (_, LBracket) => !is_operand_end(p) && !matches!(p, KwImpl),
        (_, LBrace) => true,
        (Arrow, _) | (_, Arrow) | (FatArrow, _) | (_, FatArrow) => true,
        (a, _) if a.is_assign_op() => true,
        (_, b) if b.is_assign_op() => true,
        (a, _) if a.is_binop() => !(a == Pipe && !pp.map(is_operand_end).unwrap_or(false)) || true,
        (_, b) if b.is_binop() => is_operand_end(p) || matches!(p, KwAs),
        (Pipe, _) => true,
        (a, _) if is_keyword(a) => true,
        (_, b) if is_keyword(b) => true,
        (Lifetime, _) => true,
        (_, LineComment) | (_, DocComment) | (_, BlockComment) => true,
        (Ident, Ident) | (Int, Ident) | (Ident, Int) => true,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idempotent() {
        let src = "fn  main( ) {\nlet x=1+2   // c\n    if x>2 {println(\"a\")}\n\n\n  let v = [1,2, 3]\n}\n";
        let a = format_source(src, &Config::default()).unwrap();
        let b = format_source(&a, &Config::default()).unwrap();
        assert_eq!(a, b);
        assert!(a.contains("let x = 1 + 2 // c"));
        assert!(a.contains("    if x > 2 { println(\"a\") }"));
        let t = format_source("fn f(s: &[]u8, g: fn(i32) -> i32) -> [4]u8 { [0u8; 4] }\n", &Config::default()).unwrap();
        assert_eq!(t, "fn f(s: &[]u8, g: fn(i32) -> i32) -> [4]u8 { [0u8; 4] }\n");
    }

    #[test]
    fn half_open_range_pattern() {
        let src = "fn f(n: i32) -> i32 {\n    match n {\n        ..=-1 | 100.. => 0,\n        1.. if n > 5 => 1,\n        _ => 2,\n    }\n}\n";
        assert_eq!(format_source(src, &Config::default()).unwrap(), src);
    }

    #[test]
    fn struct_pattern_rest() {
        let src = "fn f(r: R, s: S) -> S {\n    let R { a, .. } = r\n    if let E.V { .. } = e { return s }\n    S { b: a, ..s }\n}\n";
        assert_eq!(format_source(src, &Config::default()).unwrap(), src);
    }

    #[test]
    fn pub_package() {
        let src = "pub(package) struct P(pub(package) i32, pub i32)\npub struct W {\n    pub(package) a: i32\n}\n";
        assert_eq!(format_source(src, &Config::default()).unwrap(), src);
    }

    #[test]
    fn move_closure() {
        // `move |x| …` の引数リストの内側に空白を入れない
        let src = "fn f(k: i32) -> i32 {\n    let g = move |x: i32| x + k\n    g(1) | 2\n}\n";
        assert_eq!(format_source(src, &Config::default()).unwrap(), src);
    }
}
