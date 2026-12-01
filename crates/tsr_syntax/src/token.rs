use tsr_diag::Span;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum K {
    // trivia
    Whitespace,
    LineComment,
    DocComment,
    BlockComment,
    Newline,
    // literals / names
    Ident,
    RawIdent,
    Int,
    Float,
    Str,
    RawStr,
    ByteStr,
    Char,
    Byte,
    Lifetime,
    // keywords
    KwFn, KwLet, KwMut, KwStruct, KwEnum, KwTrait, KwImpl, KwType, KwMatch, KwIf, KwElse,
    KwWhile, KwFor, KwIn, KwLoop, KwBreak, KwContinue, KwReturn, KwPub, KwUse, KwAs,
    KwUnsafe, KwAsync, KwAwait, KwComptime, KwExtern, KwSelfValue, KwSelfType, KwTrue,
    KwFalse, KwConst, KwDyn, KwStatic,
    // reserved for future use
    KwReserved,
    // punctuation
    LBrace, RBrace, LParen, RParen, LBracket, RBracket,
    Comma, Dot, DotDot, DotDotEq, Colon, Semi, Arrow, FatArrow, At, Question, Hash,
    Plus, Minus, Star, Slash, Percent, Caret, Bang, Amp, Pipe, AndAnd, OrOr, Shl, Shr,
    Eq, EqEq, Ne, Lt, Gt, Le, Ge,
    PlusEq, MinusEq, StarEq, SlashEq, PercentEq, CaretEq, AmpEq, PipeEq, ShlEq, ShrEq,
    Underscore,
    Error,
    Eof,
}

impl K {
    pub fn is_trivia(self) -> bool {
        matches!(self, K::Whitespace | K::LineComment | K::DocComment | K::BlockComment)
    }
    pub fn is_binop(self) -> bool {
        use K::*;
        matches!(
            self,
            Plus | Minus | Star | Slash | Percent | Caret | Amp | Pipe | AndAnd | OrOr | Shl | Shr | EqEq | Ne
                | Lt | Gt | Le | Ge | DotDot | DotDotEq
        )
    }
    pub fn is_assign_op(self) -> bool {
        use K::*;
        matches!(self, Eq | PlusEq | MinusEq | StarEq | SlashEq | PercentEq | CaretEq | AmpEq | PipeEq | ShlEq | ShrEq)
    }
    pub fn describe(self) -> &'static str {
        use K::*;
        match self {
            Newline => "newline",
            Ident | RawIdent => "identifier",
            Int => "integer literal",
            Float => "float literal",
            Str | RawStr | ByteStr => "string literal",
            Char | Byte => "character literal",
            Lifetime => "lifetime",
            LBrace => "`{`",
            RBrace => "`}`",
            LParen => "`(`",
            RParen => "`)`",
            LBracket => "`[`",
            RBracket => "`]`",
            Comma => "`,`",
            Dot => "`.`",
            Colon => "`:`",
            Semi => "`;`",
            Arrow => "`->`",
            FatArrow => "`=>`",
            Eq => "`=`",
            Eof => "end of file",
            _ => "token",
        }
    }
}

pub fn keyword(s: &str) -> Option<K> {
    use K::*;
    Some(match s {
        "fn" => KwFn,
        "let" => KwLet,
        "mut" => KwMut,
        "struct" => KwStruct,
        "enum" => KwEnum,
        "trait" => KwTrait,
        "impl" => KwImpl,
        "type" => KwType,
        "match" => KwMatch,
        "if" => KwIf,
        "else" => KwElse,
        "while" => KwWhile,
        "for" => KwFor,
        "in" => KwIn,
        "loop" => KwLoop,
        "break" => KwBreak,
        "continue" => KwContinue,
        "return" => KwReturn,
        "pub" => KwPub,
        "use" => KwUse,
        "as" => KwAs,
        "unsafe" => KwUnsafe,
        "async" => KwAsync,
        "await" => KwAwait,
        "comptime" => KwComptime,
        "extern" => KwExtern,
        "self" => KwSelfValue,
        "Self" => KwSelfType,
        "true" => KwTrue,
        "false" => KwFalse,
        "const" => KwConst,
        "static" => KwStatic,
        "dyn" => KwDyn,
        "macro" | "yield" | "try" | "virtual" => KwReserved,
        "_" => Underscore,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: K,
    pub span: Span,
}
