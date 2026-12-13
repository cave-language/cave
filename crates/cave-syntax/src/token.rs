//! Token definitions for the Cave lexer.

use cave_diagnostics::Span;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenKind {
    // Literals and identifiers
    Ident(String),
    Int(i128),
    /// A floating-point literal (ADR 0195), as the bits of its `f64` value.
    Float(u64),
    /// A string literal's decoded UTF-8 bytes (ADR 0015); produces an owning
    /// `str`. Validated at lex time.
    Str(Vec<u8>),
    // Keywords
    Fn,
    Let,
    Var,
    Return,
    Break,
    Continue,
    If,
    Else,
    While,
    True,
    False,
    Struct,
    Mut,
    Pub,
    Use,
    Enum,
    Match,
    Extern,
    As,
    // Punctuation / operators
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    ColonColon,
    Semi,
    Dot,
    /// `..` in a `for` range (ADR 0178).
    DotDot,
    Arrow,    // ->
    FatArrow, // =>
    Eq,       // =
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    /// `&=`, `|=`, `^=` (ADR 0173). `<<=` / `>>=` are `Lt Le` / `Gt Ge`.
    AmpEq,
    PipeEq,
    CaretEq,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    /// `|`, `^`, `~` (ADR 0173). Binary `&` reuses `Amp`; `<<` and `>>` are
    /// two adjacent `Lt`/`Gt` tokens, so nested generics still close.
    Pipe,
    Caret,
    Tilde,
    Not,      // !
    Amp,      // &
    Question, // ?
    Eof,
}

impl TokenKind {
    /// If this is a fixed **closing delimiter** the parser can propose inserting
    /// when it is missing, its exact source lexeme. Restricted to `)`/`]`/`}`,
    /// where the required token is unambiguous; `None` for everything else (so no
    /// ambiguous or variable-text insertion is ever suggested).
    pub fn repair_insertion(&self) -> Option<&'static str> {
        match self {
            TokenKind::RParen => Some(")"),
            TokenKind::RBracket => Some("]"),
            TokenKind::RBrace => Some("}"),
            _ => None,
        }
    }

    /// A short, human-facing description used in parser error messages.
    pub fn describe(&self) -> String {
        match self {
            TokenKind::Ident(s) => format!("identifier `{s}`"),
            TokenKind::Int(v) => format!("integer `{v}`"),
            TokenKind::Float(bits) => format!("number `{:?}`", f64::from_bits(*bits)),
            TokenKind::Str(_) => "string literal".into(),
            TokenKind::Fn => "`fn`".into(),
            TokenKind::Let => "`let`".into(),
            TokenKind::Var => "`var`".into(),
            TokenKind::Return => "`return`".into(),
            TokenKind::Break => "`break`".into(),
            TokenKind::Continue => "`continue`".into(),
            TokenKind::If => "`if`".into(),
            TokenKind::Else => "`else`".into(),
            TokenKind::While => "`while`".into(),
            TokenKind::True => "`true`".into(),
            TokenKind::False => "`false`".into(),
            TokenKind::Struct => "`struct`".into(),
            TokenKind::Mut => "`mut`".into(),
            TokenKind::Pub => "`pub`".into(),
            TokenKind::Use => "`use`".into(),
            TokenKind::Enum => "`enum`".into(),
            TokenKind::Match => "`match`".into(),
            TokenKind::Extern => "`extern`".into(),
            TokenKind::As => "`as`".into(),
            TokenKind::LParen => "`(`".into(),
            TokenKind::RParen => "`)`".into(),
            TokenKind::LBrace => "`{`".into(),
            TokenKind::RBrace => "`}`".into(),
            TokenKind::LBracket => "`[`".into(),
            TokenKind::RBracket => "`]`".into(),
            TokenKind::Comma => "`,`".into(),
            TokenKind::Colon => "`:`".into(),
            TokenKind::ColonColon => "`::`".into(),
            TokenKind::Semi => "`;`".into(),
            TokenKind::Dot => "`.`".into(),
            TokenKind::DotDot => "`..`".into(),
            TokenKind::Arrow => "`->`".into(),
            TokenKind::FatArrow => "`=>`".into(),
            TokenKind::Eq => "`=`".into(),
            TokenKind::PlusEq => "`+=`".into(),
            TokenKind::MinusEq => "`-=`".into(),
            TokenKind::StarEq => "`*=`".into(),
            TokenKind::SlashEq => "`/=`".into(),
            TokenKind::PercentEq => "`%=`".into(),
            TokenKind::AmpEq => "`&=`".into(),
            TokenKind::PipeEq => "`|=`".into(),
            TokenKind::CaretEq => "`^=`".into(),
            TokenKind::Plus => "`+`".into(),
            TokenKind::Minus => "`-`".into(),
            TokenKind::Star => "`*`".into(),
            TokenKind::Slash => "`/`".into(),
            TokenKind::Percent => "`%`".into(),
            TokenKind::EqEq => "`==`".into(),
            TokenKind::NotEq => "`!=`".into(),
            TokenKind::Lt => "`<`".into(),
            TokenKind::Le => "`<=`".into(),
            TokenKind::Gt => "`>`".into(),
            TokenKind::Ge => "`>=`".into(),
            TokenKind::AndAnd => "`&&`".into(),
            TokenKind::OrOr => "`||`".into(),
            TokenKind::Pipe => "`|`".into(),
            TokenKind::Caret => "`^`".into(),
            TokenKind::Tilde => "`~`".into(),
            TokenKind::Not => "`!`".into(),
            TokenKind::Amp => "`&`".into(),
            TokenKind::Question => "`?`".into(),
            TokenKind::Eof => "end of file".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}
