//! A recursive-descent parser for Cave.
//!
//! Cave is whitespace-insensitive and uses no statement terminators: every
//! statement form is self-delimiting. (One documented consequence: a binary
//! operator starting a line continues the previous expression; see
//! `docs/spec/grammar.md`.)
//!
//! ## The `struct`-literal / block ambiguity
//!
//! `if p { ... }` could read `p` as a condition or as the start of a struct
//! literal `p { ... }`. Following Rust, struct literals are **disallowed at the
//! top level of an `if`/`while` condition**; a `{` there always begins the
//! block. Inside any delimiter (`( )`, `[ ]`, call arguments, struct-field
//! values) struct literals are allowed again. Parenthesize to use one in a
//! condition: `if x == (P { a: 1 }) { ... }`. This is tracked by the
//! `restrict_struct` flag, which every statement resets.
//!
//! The parser recovers from errors with guaranteed forward progress.

use crate::ast::*;
use crate::token::{Token, TokenKind};
use cave_diagnostics::{codes, Diagnostic, Diagnostics, Span};

type PResult<T> = Result<T, ()>;

/// The note for a tuple, in a type, a `let` or an expression.
const TUPLE_NOTE: &str = "Cave has no tuples: group the values in a `struct` with a field for \
     each (to return two values, return such a struct)";

pub struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    diags: &'a mut Diagnostics,
    /// When true, a `{` after a bare name begins a block, not a struct literal.
    restrict_struct: bool,
    /// `c ? a : b` errors so far: an expression containing one is an error
    /// as a whole, so `x > 1 ? 1 : 0` does not type as a `bool` comparison.
    /// The `?` of the last `c ? a : b` reported (`skip_ternary`).
    last_ternary: Option<Span>,
    /// Per token, whether it begins a source line (`with_line_starts`); empty
    /// when unknown, which makes recovery skip as it always did.
    line_starts: Vec<bool>,
    /// Whether the file uses `in` other than as the third word of a `for
    /// NAME in` header (ADR 0186): then `for x in xs` keeps its old reading.
    in_used_as_name: bool,
    /// The token index of the `}` that closed the last `if` (or `else if`)
    /// block not followed by `else`. A next-line `else` is the
    /// brace-placement mistake only after that `}` (review M).
    open_if_close: Option<usize>,
    /// Expression literals of `9223372036854775808` not yet known to be the
    /// operand of a unary `-` (ADR 0229). The ones left when the module
    /// ends are `E0003`: reported here, not in the checker, so a body the
    /// checker never visits (an unused generic) is still rejected.
    oversized_literals: Vec<Span>,
}

impl<'a> Parser<'a> {
    /// Supply, per token, whether it begins a source line (see `recover_to_stmt`).
    pub fn with_line_starts(mut self, line_starts: Vec<bool>) -> Parser<'a> {
        self.line_starts = line_starts;
        self
    }

    pub fn new(tokens: Vec<Token>, diags: &'a mut Diagnostics) -> Parser<'a> {
        let is = |t: &Token, w: &str| matches!(&t.kind, TokenKind::Ident(x) if x == w);
        let in_used_as_name = tokens.iter().enumerate().any(|(i, t)| {
            is(t, "in")
                && !(i >= 2
                    && is(&tokens[i - 2], "for")
                    && matches!(tokens[i - 1].kind, TokenKind::Ident(_)))
        });
        Parser {
            tokens,
            pos: 0,
            diags,
            restrict_struct: false,
            last_ternary: None,
            line_starts: Vec::new(),
            in_used_as_name,
            open_if_close: None,
            oversized_literals: Vec::new(),
        }
    }

    pub fn parse_module(mut self) -> Module {
        let mut module = Module::default();
        while !self.at_eof() {
            // Implicit/explicit statement terminators between items are ignored.
            if self.eat(&TokenKind::Semi) {
                continue;
            }
            // Optional `pub` export marker before `fn`/`struct` (ADR 0017).
            let is_pub = self.eat(&TokenKind::Pub);
            let before = self.diags.len();
            let item_name = self.item_name();
            let decl_failed = match self.peek_kind() {
                TokenKind::Use if !is_pub => match self.parse_use() {
                    Ok(u) => {
                        module.uses.push(u);
                        false
                    }
                    Err(()) => {
                        self.recover_to_item();
                        true
                    }
                },
                TokenKind::Fn => match self.parse_fn(is_pub) {
                    Ok(f) => {
                        module.functions.push(f);
                        false
                    }
                    Err(()) => {
                        self.recover_to_item();
                        true
                    }
                },
                TokenKind::Struct => match self.parse_struct(is_pub) {
                    Ok(s) => {
                        module.structs.push(s);
                        false
                    }
                    Err(()) => {
                        self.recover_to_item();
                        true
                    }
                },
                TokenKind::Enum => match self.parse_enum(is_pub) {
                    Ok(e) => {
                        module.enums.push(e);
                        false
                    }
                    Err(()) => {
                        self.recover_to_item();
                        true
                    }
                },
                TokenKind::Ident(w)
                    if w == "const" && matches!(self.peek_nth(1), TokenKind::Ident(_)) =>
                {
                    match self.parse_const(is_pub) {
                        Ok(c) => {
                            module.consts.push(c);
                            false
                        }
                        Err(()) => {
                            self.recover_to_item();
                            true
                        }
                    }
                }
                TokenKind::Extern => match self.parse_extern(is_pub) {
                    Ok(e) => {
                        module.externs.push(e);
                        false
                    }
                    Err(()) => {
                        self.recover_to_item();
                        true
                    }
                },
                TokenKind::Ident(w)
                    if matches!(w.as_str(), "impl" | "trait" | "interface" | "class") =>
                {
                    let methods = self.foreign_item_block();
                    module.failed_items.extend(methods);
                    true
                }
                _ => {
                    let tok = self.peek().clone();
                    let d = Diagnostic::error(
                        codes::EXPECTED_ITEM,
                        tok.span,
                        format!(
                            "expected an item (`fn`, `extern`, `struct`, `const`, `use`, or `pub`), found {}",
                            found_desc(&tok)
                        ),
                    );
                    self.diags.push(foreign_item_word_note(d, &tok.kind));
                    self.recover_to_item();
                    true
                }
            };
            if self.diags.len() > before {
                if let Some((name, kind, name_span)) = item_name {
                    module.failed_items.push(FailedItem {
                        name,
                        is_pub,
                        kind,
                        name_span,
                        decl_failed,
                    });
                }
            }
        }
        for span in std::mem::take(&mut self.oversized_literals) {
            self.diags.push(Diagnostic::error(
                codes::INT_LITERAL_TOO_LARGE,
                span,
                "integer literal is too large for the widest integer type `i64`",
            ));
        }
        module
    }

    /// `[pub] const NAME: T = value` (ADR 0234). `const` is not a keyword:
    /// only `const` followed by a name at the top level starts one, which
    /// was always an error (E0101).
    fn parse_const(&mut self, is_pub: bool) -> PResult<ConstDecl> {
        let kw = self.advance();
        let (name, name_span) = self.expect_ident("for the constant's name")?;
        if !self.check(&TokenKind::Colon) {
            let at = self.peek().clone();
            self.diags.push(
                Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    at.span,
                    format!(
                        "expected `:` and a type after the constant's name, found {}",
                        found_desc(&at)
                    ),
                )
                .with_note(format!(
                    "a constant states its type: `const {name}: i64 = ...`"
                )),
            );
            return Err(());
        }
        self.advance();
        let ty = self.parse_type()?;
        self.expect(&TokenKind::Eq, "before the constant's value")?;
        let value = self.parse_expr()?;
        let span = kw.span.to(value.span);
        Ok(ConstDecl {
            name,
            name_span,
            is_pub,
            ty,
            value,
            span,
        })
    }

    /// The declared name of the item starting here (`fn NAME`, `struct NAME`,
    /// `enum NAME`, `extern "C" fn NAME`), if it is spelled out.
    fn item_name(&self) -> Option<(String, FailedKind, Span)> {
        let at = |k: usize| self.tokens.get(self.pos + k).map(|t| &t.kind);
        let (offset, kind) = match at(0)? {
            TokenKind::Fn => (1, FailedKind::Func),
            TokenKind::Struct => (1, FailedKind::Struct),
            TokenKind::Enum => (1, FailedKind::Enum),
            TokenKind::Extern => match (at(1)?, at(2)?) {
                (TokenKind::Str(_), TokenKind::Fn) => (3, FailedKind::Func),
                _ => return None,
            },
            TokenKind::Ident(w) if w == "const" => (1, FailedKind::Const),
            _ => return None,
        };
        match at(offset)? {
            TokenKind::Ident(n) => Some((n.clone(), kind, self.tokens[self.pos + offset].span)),
            _ => None,
        }
    }

    // ----- token helpers -------------------------------------------------

    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    /// A binary operator that cannot begin an expression: a line starting with
    /// one cannot continue the previous line (Go-style termination).
    fn binary_only(kind: &TokenKind) -> bool {
        matches!(
            kind,
            TokenKind::Plus
                | TokenKind::Slash
                | TokenKind::Percent
                | TokenKind::EqEq
                | TokenKind::NotEq
                | TokenKind::Lt
                | TokenKind::Le
                | TokenKind::Gt
                | TokenKind::Ge
                | TokenKind::AndAnd
                | TokenKind::OrOr
        )
    }

    /// Whether the token at `i` is an automatic (newline) statement terminator.
    fn is_auto_semi(&self, i: usize) -> bool {
        self.tokens
            .get(i)
            .is_some_and(|t| t.kind == TokenKind::Semi && t.span.start == t.span.end)
    }

    /// The note for a line that begins with a binary operator meant to continue
    /// the previous line: the newline already ended the statement (DKIM
    /// evaluation, 2026-12). `op_at` is the operator's token index.
    fn leading_operator_note(&self, op_at: usize) -> Option<String> {
        let op = self.tokens.get(op_at)?;
        if op_at == 0 || !Self::binary_only(&op.kind) || !self.is_auto_semi(op_at - 1) {
            return None;
        }
        Some(format!(
            "this line begins with {op}, but the line break before it already ended the \
             statement: an expression continues onto the next line only when the line \
             ends with the operator, so move {op} to the end of the previous line \
             (before any `//` comment on it)",
            op = op.kind.describe()
        ))
    }

    fn peek_kind(&self) -> &TokenKind {
        &self.peek().kind
    }

    /// The token `n` positions ahead (0 == current), clamped to EOF.
    fn peek_nth(&self, n: usize) -> &TokenKind {
        &self.tokens[(self.pos + n).min(self.tokens.len() - 1)].kind
    }

    fn at_eof(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Eof)
    }

    fn check(&self, kind: &TokenKind) -> bool {
        self.peek_kind() == kind
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if !self.at_eof() {
            self.pos += 1;
        }
        tok
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, kind: &TokenKind, context: &str) -> PResult<Token> {
        if self.check(kind) {
            Ok(self.advance())
        } else {
            let tok = self.peek().clone();
            let mut d = Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                tok.span,
                format!(
                    "expected {} {}, found {}",
                    kind.describe(),
                    context,
                    found_desc(&tok)
                ),
            );
            if self.is_auto_semi(self.pos) {
                if let Some(n) = self.leading_operator_note(self.pos + 1) {
                    d = d.with_note(n);
                }
            }
            // Precise repair: when the missing token is an unambiguous closing
            // delimiter, propose inserting it just before the found token (ADR 0086).
            if let Some(lex) = kind.repair_insertion() {
                let at = cave_diagnostics::Span {
                    start: tok.span.start,
                    end: tok.span.start,
                };
                d = d.with_fix(cave_diagnostics::Fix {
                    rationale: format!(
                        "insert the {} the parser expected before this token",
                        kind.describe()
                    ),
                    edits: vec![cave_diagnostics::Edit {
                        span: at,
                        replacement: lex.to_string(),
                    }],
                });
            }
            self.diags.push(d);
            Err(())
        }
    }

    fn expect_ident(&mut self, context: &str) -> PResult<(String, Span)> {
        let tok = self.peek().clone();
        if let TokenKind::Ident(name) = &tok.kind {
            self.advance();
            Ok((name.clone(), tok.span))
        } else {
            self.diags.push(Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                tok.span,
                format!(
                    "expected an identifier {}, found {}",
                    context,
                    found_desc(&tok)
                ),
            ));
            Err(())
        }
    }

    /// An array length: an integer literal, or a constant's bare name
    /// (ADR 0241), returned with length 0. `m::N` is not a length: one
    /// error.
    #[inline(never)]
    fn expect_len_or_const(&mut self, context: &str) -> PResult<(u64, Span, Option<String>)> {
        let tok = self.peek().clone();
        // A name is a length when nothing continues it as an expression
        // (`N]`, or `N` then a missing `]`) or it starts a path (`m::N`);
        // `[1; not true]` keeps the literal-length error.
        let named = matches!(
            self.peek_nth(1),
            TokenKind::RBracket
                | TokenKind::ColonColon
                | TokenKind::Comma
                | TokenKind::Semi
                | TokenKind::RParen
                | TokenKind::RBrace
                | TokenKind::Eof
        );
        if let (TokenKind::Ident(name), true) = (&tok.kind, named) {
            self.advance();
            if self.check(&TokenKind::ColonColon) {
                // The whole path is underlined. No note: the parser cannot
                // tell a module's constant from an enum's variant here.
                let mut end = tok.span;
                while self.check(&TokenKind::ColonColon) {
                    end = self.advance().span;
                    if let TokenKind::Ident(_) = &self.peek().kind {
                        end = self.advance().span;
                    } else {
                        break;
                    }
                }
                self.diags.push(Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    tok.span.to(end),
                    "an array length is an integer literal or a constant's name, without a path; import a module's constant with `use`",
                ));
                return Err(());
            }
            return Ok((0, tok.span, Some(name.clone())));
        }
        let (len, span) = self.expect_len(context)?;
        Ok((len, span, None))
    }

    /// Parse a non-negative integer literal as a length (for array types and
    /// repeat expressions).
    fn expect_len(&mut self, context: &str) -> PResult<(u64, Span)> {
        let tok = self.peek().clone();
        if let TokenKind::Int(v) = tok.kind {
            self.advance();
            // ADR 0229 lets `9223372036854775808` past the lexer for
            // `-9223372036854775808`; as a length it fits no integer type.
            // Reported here (as the lexer did) so an unused generic's or
            // type's length is covered; checked code also gets `E0312`.
            if v > i128::from(i64::MAX) {
                self.diags.push(Diagnostic::error(
                    codes::INT_LITERAL_TOO_LARGE,
                    tok.span,
                    "integer literal is too large for the widest integer type `i64`",
                ));
            }
            match u64::try_from(v) {
                Ok(n) => Ok((n, tok.span)),
                Err(_) => {
                    self.diags.push(Diagnostic::error(
                        codes::UNEXPECTED_TOKEN,
                        tok.span,
                        format!("array length {v} is too large"),
                    ));
                    Err(())
                }
            }
        } else {
            self.diags.push(Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                tok.span,
                format!(
                    "expected an integer length {context}, found {}",
                    found_desc(&tok)
                ),
            ));
            Err(())
        }
    }

    // ----- recovery ------------------------------------------------------

    /// `impl P { ... }`, `trait T { ... }`, `class C { ... }` (other
    /// languages' items): one error that says what Cave writes, then the
    /// whole block is skipped, so the methods inside (with their `self`
    /// parameters) add nothing. Without a `{` on the way, it recovers as
    /// for any unknown item.
    /// The functions declared directly in the block are returned as failed
    /// items (not `decl_failed`, so two impls' `get` are not "already
    /// defined"): a call or `use` of one then adds nothing (review of
    /// de90ca6).
    #[inline(never)]
    fn foreign_item_block(&mut self) -> Vec<FailedItem> {
        let tok = self.advance();
        let TokenKind::Ident(word) = &tok.kind else {
            unreachable!("checked by the caller")
        };
        let note = match word.as_str() {
            "impl" => {
                "Cave has no `impl` blocks or methods: declare each function at the top level \
                 and pass the value as a parameter, e.g. `fn get(p: &P) -> i32`, called as \
                 `get(&p)`"
            }
            "class" => {
                "Cave has no classes: declare the data with `struct` and the behaviour as \
                 top-level functions that take it as a parameter"
            }
            _ => {
                "Cave has no traits or interfaces: write a function with its own name for \
                 each type (`show_point(p: &Point)`), since a name declares one function"
            }
        };
        self.diags.push(
            Diagnostic::error(
                codes::EXPECTED_ITEM,
                tok.span,
                format!("Cave has no `{word}` items"),
            )
            .with_note(note),
        );
        // To the block's `{` on this item's line or after it, then past its
        // matching `}`.
        let mut methods = Vec::new();
        while !self.at_eof() && !self.check(&TokenKind::LBrace) {
            if matches!(
                self.peek_kind(),
                TokenKind::Fn
                    | TokenKind::Struct
                    | TokenKind::Enum
                    | TokenKind::Use
                    | TokenKind::Pub
                    | TokenKind::Extern
            ) {
                return methods;
            }
            self.advance();
        }
        let mut depth = 0usize;
        let mut prev_pub = false;
        while !self.at_eof() {
            let t = self.advance();
            match t.kind {
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        return methods;
                    }
                }
                TokenKind::Fn if depth == 1 => {
                    if let TokenKind::Ident(name) = self.peek_kind().clone() {
                        methods.push(FailedItem {
                            name,
                            is_pub: prev_pub,
                            kind: FailedKind::Func,
                            name_span: self.peek().span,
                            decl_failed: false,
                        });
                    }
                }
                _ => {}
            }
            prev_pub = t.kind == TokenKind::Pub;
        }
        methods
    }

    fn recover_to_item(&mut self) {
        while !self.at_eof()
            && !self.check(&TokenKind::Fn)
            && !self.check(&TokenKind::Struct)
            && !self.check(&TokenKind::Enum)
            && !self.check(&TokenKind::Use)
            && !self.check(&TokenKind::Pub)
            && !self.check(&TokenKind::Extern)
        {
            self.advance();
        }
    }

    /// Skip to the end of the current statement: the next `;` (the lexer
    /// inserts one at a terminating newline), or the `}` closing the
    /// enclosing block, or EOF. Brackets opened on the way are skipped
    /// whole, so a `;` or `}` inside them does not stop the skip. Unlike
    /// `recover_to_stmt`, it never skips a following statement (review of
    /// the binary-`&` check, ADR 0121).
    fn skip_rest_of_statement(&mut self) {
        let mut depth = 0usize;
        while !self.at_eof() {
            match self.peek_kind() {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket => depth = depth.saturating_sub(1),
                TokenKind::RBrace if depth == 0 => return,
                TokenKind::RBrace => depth -= 1,
                TokenKind::Semi if depth == 0 => return,
                _ => {}
            }
            self.advance();
        }
    }

    /// Skip a failed statement that began at token `start`. When it failed on
    /// a later token that begins a line with a statement keyword (`let x = 1 +`
    /// then `return 0` on the next line), resume there: skipping it lost the
    /// `return` and caused a false E0306. Only at the start of a line: a
    /// keyword in mid-line (`if if`) is itself the mistake, and resuming there
    /// let its header swallow the next, correct line (review of bc7032f). Not
    /// at `start` itself, so the parser always moves forward, and not at `{`,
    /// which also opens struct literals.
    fn recover_to_stmt(&mut self, start: usize) {
        let keyword = matches!(
            self.peek_kind(),
            TokenKind::Let
                | TokenKind::Var
                | TokenKind::Return
                | TokenKind::Break
                | TokenKind::Continue
                | TokenKind::If
                | TokenKind::While
        );
        let begins_line = self.line_starts.get(self.pos).copied().unwrap_or(false);
        if self.pos > start && keyword && begins_line {
            return;
        }
        if !self.at_eof() && !self.check(&TokenKind::RBrace) {
            self.advance();
        }
        while !self.at_eof() && !self.check(&TokenKind::RBrace) && !self.starts_stmt() {
            self.advance();
        }
    }

    /// Whether the current token is `if` or `match` straight after an
    /// assignment's `=` on the same line. As an operand elsewhere (`if if`,
    /// `1 + match`, `0..=if`) it is a different mistake. (`return if ...` never
    /// gets here: `return` parses a value only when one can start, so it
    /// stays a `return` followed by an `if` statement.) Out of line, as below.
    #[inline(never)]
    fn statement_keyword_as_value(&self) -> bool {
        let mid_line = !self.line_starts.get(self.pos).copied().unwrap_or(true);
        mid_line
            && self.pos >= 1
            && matches!(self.peek_kind(), TokenKind::If | TokenKind::Match)
            && self.tokens[self.pos - 1].kind == TokenKind::Eq
            && (self.pos < 2 || self.tokens[self.pos - 2].kind != TokenKind::DotDot)
    }

    /// `let v = match x { ... }` or `let v = if c { 1 } else { 2 }` (gate 4,
    /// candidate 3): report it once with a note, skip the whole construct, and
    /// stand in an error value, so its arms are not parsed as statements and
    /// `v` stays declared. Out of line and cold, so `parse_primary`'s frame,
    /// which recursion multiplies, does not grow.
    #[cold]
    #[inline(never)]
    fn statement_keyword_as_expression(&mut self) -> Expr {
        let tok = self.peek().clone();
        let start = tok.span;
        let d = Diagnostic::error(
            codes::UNEXPECTED_TOKEN,
            tok.span,
            format!("expected an expression, found {}", found_desc(&tok)),
        );
        let note = if tok.kind == TokenKind::If {
            "`if` is a statement in Cave, not an expression: declare the variable \
             first, then assign it in each branch, e.g. `var v: i64 = 2` and then \
             `if c { v = 1 }`"
        } else {
            "`match` is a statement in Cave, not an expression: declare the \
             variable first, then assign it in each arm, e.g. `var v: i64 = 0` \
             and then `match x { Some(n) => { v = n } None => { v = -1 } }`"
        };
        self.diags.push(d.with_note(note));
        let end = self.skip_statement_construct();
        Expr {
            kind: ExprKind::Error,
            span: start.to(end),
        }
    }

    /// Whether the token at `pos`, inside a header being skipped, shows the
    /// header was never finished: it starts a line and is a statement keyword
    /// (`let v = if` and then `return 0`, `match`, `for`). At any bracket
    /// depth, so an unclosed `(` does not swallow the rest of the file
    /// (reviews BY, BZ). A line after a bare `if` may continue its header, so
    /// other tokens do not stop it.
    fn header_ends_here(&self) -> bool {
        if !self.line_starts.get(self.pos).copied().unwrap_or(false) {
            return false;
        }
        match self.peek_kind() {
            TokenKind::Let
            | TokenKind::Var
            | TokenKind::Return
            | TokenKind::Break
            | TokenKind::Continue
            | TokenKind::If
            | TokenKind::While
            | TokenKind::Match => true,
            TokenKind::Ident(name) => name == "for",
            _ => false,
        }
    }

    /// Skip an `if ... { } else ...` chain or a `match ... { }` that was
    /// written where an expression belongs, starting at its keyword. Returns
    /// the span of the last token skipped. Stops early, without consuming it,
    /// at a statement end or `}` outside any bracket before a block opens.
    fn skip_statement_construct(&mut self) -> Span {
        let mut last;
        loop {
            // The keyword (`if`, `match`, or `else`), then the header.
            last = self.advance().span;
            let mut depth = 0usize;
            loop {
                match self.peek_kind() {
                    TokenKind::Eof => return last,
                    TokenKind::LParen | TokenKind::LBracket => depth += 1,
                    TokenKind::RParen | TokenKind::RBracket => depth = depth.saturating_sub(1),
                    TokenKind::LBrace if depth == 0 => break,
                    TokenKind::Semi | TokenKind::RBrace if depth == 0 => return last,
                    _ if self.header_ends_here() => return last,
                    _ => {}
                }
                last = self.advance().span;
            }
            // The block, braces balanced.
            let mut braces = 0usize;
            loop {
                match self.peek_kind() {
                    TokenKind::Eof => return last,
                    TokenKind::LBrace => braces += 1,
                    TokenKind::RBrace => braces -= 1,
                    _ => {}
                }
                last = self.advance().span;
                if braces == 0 {
                    break;
                }
            }
            if self.peek_kind() == &TokenKind::Else {
                if self.tokens.get(self.pos + 1).map(|t| &t.kind) == Some(&TokenKind::If) {
                    self.advance();
                }
                continue;
            }
            return last;
        }
    }

    fn starts_stmt(&self) -> bool {
        matches!(
            self.peek_kind(),
            TokenKind::Let
                | TokenKind::Var
                | TokenKind::Return
                | TokenKind::Break
                | TokenKind::Continue
                | TokenKind::If
                | TokenKind::While
                | TokenKind::LBrace
        )
    }

    fn starts_expr(&self) -> bool {
        matches!(
            self.peek_kind(),
            TokenKind::Int(_)
                | TokenKind::Float(_)
                | TokenKind::Str(_)
                | TokenKind::True
                | TokenKind::False
                | TokenKind::Ident(_)
                | TokenKind::LParen
                | TokenKind::LBracket
                | TokenKind::Minus
                | TokenKind::Not
                | TokenKind::Amp
                | TokenKind::Star
        )
    }

    // ----- items ---------------------------------------------------------

    /// `use <module>::<item>` (ADR 0017).
    fn parse_use(&mut self) -> PResult<UseDecl> {
        let kw = self.expect(&TokenKind::Use, "to begin a `use`")?;
        let (module, module_span) = self.expect_ident("for the module name")?;
        if !self.check(&TokenKind::ColonColon) {
            // `use fs` alone: a `use` names one item. Point at the module
            // name (the found token may be on the next line).
            let tok = self.peek().clone();
            self.diags.push(
                Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    module_span,
                    format!(
                        "expected `::` after the module name in a `use`, found {}",
                        found_desc(&tok)
                    ),
                )
                .with_note(format!(
                    "a `use` imports one item from a module, e.g. `use {module}::name`; \
                     an item can also be called qualified, without a `use`: `{module}::name(...)`"
                )),
            );
            return Err(());
        }
        self.expect(&TokenKind::ColonColon, "after the module name in a `use`")?;
        // `use std::{A, B}` (Rust) and `use std::*`: one item per `use`.
        if matches!(self.peek_kind(), TokenKind::LBrace | TokenKind::Star) {
            let tok = self.peek().clone();
            let message = if tok.kind == TokenKind::Star {
                "Cave has no glob imports: a `use` imports one named item"
            } else {
                "a `use` imports one item: Cave has no `{ ... }` import lists"
            };
            // The names in `{ A, B }`, when they are plain names (`self`
            // is a keyword or not a name here; review of 59c8941).
            let named = |k: usize| match self.peek_nth(k) {
                TokenKind::Ident(n) if n != "self" => Some(n.clone()),
                _ => None,
            };
            let example = match (named(1), self.peek_nth(2), named(3), self.peek_nth(4)) {
                (Some(a), TokenKind::Comma, Some(b), TokenKind::Comma | TokenKind::RBrace) => {
                    format!("`use {module}::{a}`, then `use {module}::{b}` on the next line")
                }
                (Some(a), TokenKind::RBrace, _, _) => format!("`use {module}::{a}`"),
                _ => format!("`use {module}::Name`, once per item"),
            };
            self.diags.push(
                Diagnostic::error(codes::UNEXPECTED_TOKEN, tok.span, message)
                    .with_note(format!("write one `use` per item: {example}")),
            );
            return Err(());
        }
        let (item, item_span) = self.expect_ident("for the imported item name")?;
        Ok(UseDecl {
            module,
            item,
            span: kw.span.to(item_span),
        })
    }

    /// A field or variant whose line ends without `,` while the list goes on
    /// (Go's rule; the line break inserted a `;`): one error with a fix that
    /// adds the `,`, then the list is parsed on, so the item and the code
    /// after it are not lost. `named` is true for `name: ...` fields; a
    /// variant is a bare name. `last_optional` is true for a struct
    /// declaration, whose last field may omit `,` (ADR 0244). Returns
    /// whether the list continues.
    #[inline(never)]
    fn comma_at_line_end(&mut self, item: &str, named: bool, last_optional: bool) -> bool {
        // Only the `;` the lexer inserts at a line end (zero width): a typed
        // `;` keeps its own error (review of 6aeccc1).
        let semi = self.peek();
        let inserted = semi.kind == TokenKind::Semi && semi.span.start == semi.span.end;
        // A type ending in `>` (`a: Option<i32>`) gets no `;` from the lexer
        // (`>` may continue an expression): the next line's first token
        // follows directly.
        let after_gt = !inserted
            && self.pos > 0
            && self.tokens[self.pos - 1].kind == TokenKind::Gt
            && self.line_starts.get(self.pos).copied() == Some(true);
        if !inserted && !after_gt {
            return false;
        }
        let k = usize::from(inserted);
        let closes = matches!(self.peek_nth(k), TokenKind::RBrace);
        let next_item = matches!(self.peek_nth(k), TokenKind::Ident(_))
            && if named {
                matches!(self.peek_nth(k + 1), TokenKind::Colon)
            } else {
                matches!(
                    self.peek_nth(k + 1),
                    TokenKind::Comma | TokenKind::LParen | TokenKind::Semi | TokenKind::RBrace
                )
            };
        // After `>`, a closing `}` on the next line was accepted (the
        // grammar's trailing comma is optional): only a following item is a
        // missing `,` there (review of 44d4e33).
        let closes = closes && inserted;
        if !(closes || next_item) || self.pos == 0 {
            return false;
        }
        let end = self.tokens[self.pos - 1].span.end;
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                Span { start: end, end },
                format!("expected `,` after this {item}, found the end of the line"),
            )
            .with_note(if last_optional {
                // ADR 0244: a struct declaration's last field may omit it.
                "fields are separated by `,`, also across lines; only the last field may \
                 omit it"
                    .to_string()
            } else {
                format!(
                    "when the list continues on the next lines, every {item} ends with `,`, \
                     the last one too"
                )
            })
            .with_fix(cave_diagnostics::Fix {
                rationale: format!("end the {item} with `,`"),
                edits: vec![cave_diagnostics::Edit {
                    span: Span { start: end, end },
                    replacement: ",".to_string(),
                }],
            }),
        );
        if inserted {
            self.advance();
        }
        true
    }

    /// A `;` inserted at a line end (zero width) with `}` next: the struct
    /// declaration's last field, written without `,` (ADR 0244). A typed `;`
    /// keeps its error.
    fn final_field_line_end(&self) -> bool {
        let semi = self.peek();
        semi.kind == TokenKind::Semi
            && semi.span.start == semi.span.end
            && matches!(self.peek_nth(1), TokenKind::RBrace)
    }

    fn parse_struct(&mut self, is_pub: bool) -> PResult<StructDecl> {
        let kw = self.expect(&TokenKind::Struct, "to begin a struct")?;
        let (name, name_span) = self.expect_ident("for the struct name")?;
        let type_params = self.parse_type_params()?;
        self.expect(&TokenKind::LBrace, "to begin the struct body")?;
        let mut fields = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            let (fname, fname_span) = self.expect_ident("for a field name")?;
            self.expect(&TokenKind::Colon, "after a field name")?;
            let ty = self.parse_type()?;
            fields.push(FieldDecl {
                name: fname,
                name_span: fname_span,
                ty,
            });
            // ADR 0244: the last field's `,` is optional before `}`, also
            // when `}` is on the next line (the line break inserted a `;`).
            if self.final_field_line_end() {
                self.advance();
                break;
            }
            if !self.eat(&TokenKind::Comma) && !self.comma_at_line_end("field", true, true) {
                break;
            }
        }
        let close = self.expect(&TokenKind::RBrace, "to close the struct body")?;
        Ok(StructDecl {
            is_pub,
            name,
            name_span,
            type_params,
            fields,
            span: kw.span.to(close.span),
        })
    }

    fn parse_enum(&mut self, is_pub: bool) -> PResult<EnumDecl> {
        let kw = self.expect(&TokenKind::Enum, "to begin an enum")?;
        let (name, name_span) = self.expect_ident("for the enum name")?;
        let type_params = self.parse_type_params()?;
        self.expect(&TokenKind::LBrace, "to begin the enum body")?;
        let mut variants = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            let (vname, vname_span) = self.expect_ident("for a variant name")?;
            // `_` is the wildcard arm of a `match` (ADR 0172), so it cannot
            // also name a variant.
            if vname == "_" {
                self.diags.push(Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    vname_span,
                    "`_` cannot name a variant: in a `match`, `_ =>` is the wildcard arm",
                ));
            }
            let mut fields = Vec::new();
            if self.eat(&TokenKind::LParen) {
                if !self.check(&TokenKind::RParen) {
                    loop {
                        fields.push(self.parse_type()?);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                        if self.check(&TokenKind::RParen) {
                            break;
                        }
                    }
                }
                self.expect(&TokenKind::RParen, "to close a variant's payload")?;
            }
            variants.push(VariantDecl {
                name: vname,
                name_span: vname_span,
                fields,
            });
            if !self.eat(&TokenKind::Comma) && !self.comma_at_line_end("variant", false, false) {
                break;
            }
        }
        let close = self.expect(&TokenKind::RBrace, "to close the enum body")?;
        Ok(EnumDecl {
            is_pub,
            name,
            name_span,
            type_params,
            variants,
            span: kw.span.to(close.span),
        })
    }

    fn parse_fn(&mut self, is_pub: bool) -> PResult<Function> {
        let kw = self.expect(&TokenKind::Fn, "to begin a function")?;
        let (name, name_span) = self.expect_ident("for the function name")?;
        let type_params = self.parse_type_params()?;
        self.expect(&TokenKind::LParen, "after the function name")?;
        let mut params = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                let (pname, pname_span) = self.expect_ident("for a parameter name")?;
                self.expect(&TokenKind::Colon, "after a parameter name")?;
                let ty = self.parse_type()?;
                params.push(Param {
                    name: pname,
                    name_span: pname_span,
                    ty,
                });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                if self.check(&TokenKind::RParen) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::RParen, "to close the parameter list")?;

        let ret = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type()?)
        } else {
            None
        };

        // `fn f(): i32 {` (TypeScript, Kotlin): a return type, not a block
        // header (review of d2dda2e).
        if ret.is_none() && self.check(&TokenKind::Colon) {
            self.colon_return_type();
            return Err(());
        }
        let body = self.parse_block()?;
        let span = kw.span.to(body.span);
        Ok(Function {
            is_pub,
            name,
            name_span,
            type_params,
            params,
            ret,
            body,
            span,
        })
    }

    /// `extern "C" fn name(params) -> ret` — a foreign function declaration with
    /// no body (ADR 0024). The ABI must be a string literal (checked for `"C"`
    /// in sema, so a mistyped ABI still parses and reports cleanly).
    fn parse_extern(&mut self, is_pub: bool) -> PResult<ExternFn> {
        let kw = self.expect(&TokenKind::Extern, "to begin an extern declaration")?;
        let abi_tok = self.peek().clone();
        let (abi, abi_span) = match &abi_tok.kind {
            TokenKind::Str(bytes) => {
                self.advance();
                (String::from_utf8_lossy(bytes).into_owned(), abi_tok.span)
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    abi_tok.span,
                    format!(
                        "expected an ABI string (e.g. `\"C\"`) after `extern`, found {}",
                        found_desc(&abi_tok)
                    ),
                ));
                return Err(());
            }
        };
        self.expect(&TokenKind::Fn, "after the extern ABI")?;
        let (name, name_span) = self.expect_ident("for the extern function name")?;
        self.expect(&TokenKind::LParen, "after the extern function name")?;
        let mut params = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                let (pname, pname_span) = self.expect_ident("for a parameter name")?;
                self.expect(&TokenKind::Colon, "after a parameter name")?;
                let ty = self.parse_type()?;
                params.push(Param {
                    name: pname,
                    name_span: pname_span,
                    ty,
                });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                if self.check(&TokenKind::RParen) {
                    break;
                }
            }
        }
        let close = self.expect(&TokenKind::RParen, "to close the parameter list")?;
        let (ret, mut end) = if self.eat(&TokenKind::Arrow) {
            let t = self.parse_type()?;
            let sp = t.span;
            (Some(t), sp)
        } else {
            (None, close.span)
        };
        // An optional `= "symbol"` clause (ADR 0026) overrides the raw C link
        // symbol, decoupling it from the Cave-visible name — so a Cave binding
        // `read` can link to a differently-named C symbol (e.g. a header-checked
        // shim). Without it the declared name is the link symbol (ADR 0024).
        let mut symbol = name.clone();
        if self.eat(&TokenKind::Eq) {
            let tok = self.peek().clone();
            match &tok.kind {
                TokenKind::Str(bytes) => {
                    self.advance();
                    symbol = String::from_utf8_lossy(bytes).into_owned();
                    end = tok.span;
                }
                _ => {
                    self.diags.push(Diagnostic::error(
                        codes::UNEXPECTED_TOKEN,
                        tok.span,
                        format!(
                            "expected a link-symbol string after `=` in an `extern` \
                             declaration, found {}",
                            found_desc(&tok)
                        ),
                    ));
                    return Err(());
                }
            }
        }
        // No body: an extern declaration ends at the statement boundary.
        Ok(ExternFn {
            is_pub,
            abi,
            abi_span,
            symbol,
            name,
            name_span,
            params,
            ret,
            span: kw.span.to(end),
        })
    }

    fn parse_type(&mut self) -> PResult<TypeExpr> {
        let tok = self.peek().clone();
        match &tok.kind {
            TokenKind::Amp => {
                self.advance();
                let mutable = self.eat(&TokenKind::Mut);
                let inner = self.parse_type()?;
                let span = tok.span.to(inner.span);
                Ok(TypeExpr {
                    kind: TypeExprKind::Ref {
                        mutable,
                        inner: Box::new(inner),
                    },
                    span,
                })
            }
            TokenKind::LBracket => {
                self.advance();
                let elem = self.parse_type()?;
                // `[T; N]` is a fixed array; `[T]` is an owning dynamic sequence.
                if self.eat(&TokenKind::Semi) {
                    let (len, len_span, name) = self.expect_len_or_const("for the array length")?;
                    let close = self.expect(&TokenKind::RBracket, "to close the array type")?;
                    let kind = match name {
                        Some(n) => TypeExprKind::ArrayNamed(Box::new(elem), n, len_span),
                        None => TypeExprKind::Array(Box::new(elem), len),
                    };
                    Ok(TypeExpr {
                        kind,
                        span: tok.span.to(close.span),
                    })
                } else {
                    let close = self.expect(&TokenKind::RBracket, "to close the sequence type")?;
                    Ok(TypeExpr {
                        kind: TypeExprKind::Seq(Box::new(elem)),
                        span: tok.span.to(close.span),
                    })
                }
            }
            TokenKind::Ident(name) => {
                self.advance();
                let base = if self.check(&TokenKind::ColonColon) {
                    self.advance();
                    let (item, item_span) = self.expect_ident("after `::` in a type")?;
                    TypeExpr {
                        kind: TypeExprKind::Qualified {
                            module: name.clone(),
                            name: item,
                        },
                        span: tok.span.to(item_span),
                    }
                } else {
                    TypeExpr {
                        kind: TypeExprKind::Name(name.clone()),
                        span: tok.span,
                    }
                };
                // An applied generic type `Base<Arg, ...>` (ADR 0019).
                if self.check(&TokenKind::Lt) {
                    let (args, close) = self.parse_type_args()?;
                    Ok(TypeExpr {
                        kind: TypeExprKind::App {
                            base: Box::new(base),
                            args,
                        },
                        span: tok.span.to(close),
                    })
                } else {
                    Ok(base)
                }
            }
            other => {
                let mut d = Diagnostic::error(
                    codes::EXPECTED_TYPE,
                    tok.span,
                    format!(
                        "expected a type (`i32`, `i64`, `bool`, a struct name, or `[T; N]`), found {}",
                        found_desc(&tok)
                    ),
                );
                // `Result<(), E>` by habit (config-validator evaluation).
                if *other == TokenKind::LParen && self.tuple_at(0) {
                    d = d.with_note(TUPLE_NOTE);
                }
                if *other == TokenKind::LParen && *self.peek_nth(1) == TokenKind::RParen {
                    d = d.with_note(
                        "Cave has no unit type `()`: a function that returns nothing has no \
                         `->`, and for a `Result` with no success value, use e.g. \
                         `Result<bool, E>` and return `Result::Ok(true)`",
                    );
                }
                self.diags.push(d);
                Err(())
            }
        }
    }

    /// Parse `< Type, ... >` type arguments. Returns the args and the closing
    /// `>` span. Assumes the next token is `<`.
    fn parse_type_args(&mut self) -> PResult<(Vec<TypeExpr>, Span)> {
        self.expect(&TokenKind::Lt, "to begin type arguments")?;
        let mut args = Vec::new();
        if !self.check(&TokenKind::Gt) {
            loop {
                args.push(self.parse_type()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                if self.check(&TokenKind::Gt) {
                    break;
                }
            }
        }
        let close = self.expect(&TokenKind::Gt, "to close type arguments")?;
        if args.is_empty() {
            self.diags.push(Diagnostic::error(
                codes::EXPECTED_TYPE,
                close.span,
                "expected at least one type argument between `<` and `>`",
            ));
            return Err(());
        }
        Ok((args, close.span))
    }

    /// Parse generic type parameters `< T, ... >` on a declaration. Returns an
    /// empty list when no `<` follows.
    fn parse_type_params(&mut self) -> PResult<Vec<GenericParam>> {
        if !self.check(&TokenKind::Lt) {
            return Ok(Vec::new());
        }
        self.advance();
        let mut params = Vec::new();
        if !self.check(&TokenKind::Gt) {
            loop {
                let (name, span) = self.expect_ident("for a type parameter name")?;
                params.push(GenericParam { name, span });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                if self.check(&TokenKind::Gt) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::Gt, "to close the type parameter list")?;
        if params.is_empty() {
            self.diags.push(Diagnostic::error(
                codes::EXPECTED_TYPE,
                self.peek().span,
                "expected at least one type parameter between `<` and `>`",
            ));
            return Err(());
        }
        Ok(params)
    }

    // ----- statements ----------------------------------------------------

    /// `fn f(): i32` (TypeScript, Kotlin): "expected `{`" with a note that
    /// a return type follows `->`.
    #[inline(never)]
    fn colon_return_type(&mut self) {
        let tok = self.peek().clone();
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                tok.span,
                "expected `{` to begin a block, found `:`",
            )
            .with_note("a Cave return type is written after `->`: `fn f() -> i32 { ... }`"),
        );
    }

    /// `if x > 3:` (Python): the same "expected `{`" error, with a note
    /// that a block is in braces.
    #[inline(never)]
    fn colon_block(&mut self) {
        let tok = self.peek().clone();
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                tok.span,
                "expected `{` to begin a block, found `:`",
            )
            .with_note(
                "a Cave block is written in braces, not with `:` and indentation: \
                 `if x > 3 { ... }`",
            ),
        );
    }

    fn parse_block(&mut self) -> PResult<Block> {
        // `{` on the line after its header: the line break ended the header.
        // One error, then the block is read as written, so names its header
        // binds (`for x in xs`) are not reported again (review G).
        if self.check(&TokenKind::Semi) && matches!(self.peek_nth(1), TokenKind::LBrace) {
            let at = self.peek().clone();
            self.diags.push(
                Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    at.span,
                    "expected `{` to begin a block, found the end of the line",
                )
                .with_note(
                    "a line break ends the statement before it, so `{` must be on the same \
                     line as `if`, `while`, `for` or `fn`",
                ),
            );
            self.advance();
        }
        if self.check(&TokenKind::Colon) {
            self.colon_block();
            return Err(());
        }
        let open = self.expect(&TokenKind::LBrace, "to begin a block")?;
        let mut stmts = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            // Statement terminators (implicit newlines or explicit `;`).
            if self.eat(&TokenKind::Semi) {
                continue;
            }
            let stmt_start = self.pos;
            match self.parse_stmt() {
                Ok(s) => {
                    stmts.push(s);
                    // A `&` right after a complete statement on the same line
                    // (`if c { } & x`) would start a borrow statement, which is
                    // never valid (E0409). Binary `&` inside an expression is
                    // parsed by `parse_bits` (ADR 0173).
                    if self.check(&TokenKind::Amp) {
                        let t = self.peek().clone();
                        self.diags.push(Diagnostic::error(
                            codes::UNEXPECTED_TOKEN,
                            t.span,
                            "expected the end of the statement, found `&`; a statement \
                             cannot begin with a borrow",
                        ));
                        self.skip_rest_of_statement();
                    }
                }
                Err(()) => self.recover_to_stmt(stmt_start),
            }
        }
        let close = self.expect(&TokenKind::RBrace, "to close the block")?;
        Ok(Block {
            stmts,
            span: open.span.to(close.span),
        })
    }

    /// `const N: T = v` in a function body (ADR 0234): constants are
    /// top-level items. `const NAME :` never began a valid statement. (Here,
    /// not in `parse_stmt`, whose frame every nested statement pays for.)
    fn at_local_const(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Ident(w) if w == "const")
            && matches!(self.peek_nth(1), TokenKind::Ident(_))
            && matches!(self.peek_nth(2), TokenKind::Colon)
    }

    /// Rust's `loop { ... }`.
    fn at_loop_stmt(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Ident(w) if w == "loop") && self.at_loop_block()
    }

    /// The foreign statement forms `x++` and `x := e` (ADR 0094). Kept out of
    /// line: `parse_stmt` is on the recursion path of every nested block, and
    /// these diagnostics' locals would otherwise enlarge each of its frames.
    #[inline(never)]
    fn at_foreign_stmt(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Ident(_))
            && (self.at_local_const()
                || self.at_loop_stmt()
                || self.at_switch().is_some()
                || self.at_do_while()
                || self.at_c_for().is_some()
                || (matches!(self.peek_nth(1), TokenKind::Plus)
                    && matches!(self.peek_nth(2), TokenKind::Plus)
                    && self.tokens[self.pos + 1].span.end == self.tokens[self.pos + 2].span.start)
                || (matches!(self.peek_nth(1), TokenKind::Colon)
                    && matches!(self.peek_nth(2), TokenKind::Eq)))
    }

    /// `switch x {` (Go) or `switch (x) {` (C) at a statement's start: the
    /// position of the `{`, on the same line, after a subject with no `=`.
    #[inline(never)]
    fn at_switch(&self) -> Option<usize> {
        if !matches!(self.peek_kind(), TokenKind::Ident(w) if w == "switch") {
            return None;
        }
        // `switch (x) {`: the `{` right after the balanced parentheses (a
        // call `switch(P { x: 1 })` has its `{` inside them).
        if matches!(self.peek_nth(1), TokenKind::LParen) {
            // A program's own `fn switch`: `switch(1) { ... }` is its call
            // and a block (review of ba85882).
            if self.tokens.windows(2).any(|w| {
                matches!(w[0].kind, TokenKind::Fn)
                    && matches!(&w[1].kind, TokenKind::Ident(n) if n == "switch")
            }) {
                return None;
            }
            let mut depth = 0usize;
            let mut i = self.pos + 1;
            while let Some(t) = self.tokens.get(i) {
                match t.kind {
                    TokenKind::LParen => depth += 1,
                    TokenKind::RParen => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    TokenKind::Semi | TokenKind::Eof => return None,
                    _ => {}
                }
                i += 1;
            }
            return matches!(
                self.tokens.get(i + 1).map(|t| &t.kind),
                Some(TokenKind::LBrace)
            )
            .then_some(i + 1);
        }
        // `switch x {`, `switch p.kind {`: a name path, then the `{`.
        let mut i = self.pos + 1;
        if !matches!(
            self.tokens.get(i).map(|t| &t.kind),
            Some(TokenKind::Ident(_))
        ) {
            return None;
        }
        i += 1;
        while matches!(self.tokens.get(i).map(|t| &t.kind), Some(TokenKind::Dot))
            && matches!(
                self.tokens.get(i + 1).map(|t| &t.kind),
                Some(TokenKind::Ident(_))
            )
        {
            i += 2;
        }
        matches!(self.tokens.get(i).map(|t| &t.kind), Some(TokenKind::LBrace)).then_some(i)
    }

    /// One error for a `switch`; its block is skipped whole.
    #[inline(never)]
    fn parse_switch(&mut self, open: usize) -> Stmt {
        let start = self.peek().span;
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                start,
                "Cave has no `switch`; use `match`",
            )
            .with_note(
                "write `match x { 1 => { ... } 2 => { ... } _ => { ... } }`: each arm \
                 is a pattern, `=>` and a block, with no `case`, `:` or `break`, and `_` \
                 for the default",
            ),
        );
        while self.pos < open {
            self.advance();
        }
        let mut depth = 0usize;
        let mut end = start;
        let mut closed = false;
        while !self.at_eof() {
            // Unclosed: stop before the next item, and before a `}` that
            // closes the enclosing function (review of 06cf971). Case bodies
            // hold statements, so statement keywords are no stop.
            let item = |k: &TokenKind| {
                matches!(
                    k,
                    TokenKind::Fn
                        | TokenKind::Struct
                        | TokenKind::Enum
                        | TokenKind::Use
                        | TokenKind::Pub
                        | TokenKind::Extern
                        | TokenKind::Eof
                )
            };
            if item(self.peek_kind()) {
                break;
            }
            if depth == 1 && matches!(self.peek_kind(), TokenKind::RBrace) {
                let after = match self.peek_nth(1) {
                    TokenKind::Semi => self.peek_nth(2),
                    k => k,
                };
                if item(after) {
                    break;
                }
            }
            let t = self.advance();
            end = t.span;
            match t.kind {
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        closed = true;
                        break;
                    }
                }
                _ => {}
            }
        }
        let span = start.to(end);
        // An unclosed `switch` ran to the end of its function, so whatever
        // `return` it held was skipped: stand for a `return` of an already
        // reported error, so a missing return is not reported as well.
        if !closed {
            return Stmt {
                kind: StmtKind::Return {
                    value: Some(Expr {
                        kind: ExprKind::Error,
                        span,
                    }),
                },
                span,
            };
        }
        Stmt {
            kind: StmtKind::Block(Block {
                stmts: Vec::new(),
                span,
            }),
            span,
        }
    }

    /// `do {` at a statement's start (C, Java): unless the program declares
    /// a `struct do`, whose literal `do { ... }` is a valid statement.
    #[inline(never)]
    fn at_do_while(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Ident(w) if w == "do")
            && matches!(self.peek_nth(1), TokenKind::LBrace)
            // `do {}` and `do { x: 1 }` are struct literals (an imported
            // `struct do` is not visible here; review of c7d7782).
            && !matches!(self.peek_nth(2), TokenKind::RBrace)
            && !(matches!(self.peek_nth(2), TokenKind::Ident(_))
                && matches!(self.peek_nth(3), TokenKind::Colon))
            && !self.tokens.windows(2).any(|w| {
                matches!(w[0].kind, TokenKind::Struct)
                    && matches!(&w[1].kind, TokenKind::Ident(n) if n == "do")
            })
    }

    /// One error for `do { ... } while c`; the body and condition are still
    /// checked, as a `while c { ... }` (the run order is not the point: the
    /// program is rejected).
    #[inline(never)]
    fn parse_do_while(&mut self) -> PResult<Stmt> {
        let kw = self.advance();
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                kw.span,
                "Cave has no `do { ... } while` loop",
            )
            .with_note(
                "write `while true { ... }` and end the body with \
                 `if !(condition) { break }`",
            ),
        );
        let body = self.parse_block()?;
        if self.check(&TokenKind::While) {
            self.advance();
            let cond = self.parse_expr()?;
            let span = kw.span.to(cond.span);
            return Ok(Stmt {
                kind: StmtKind::While { cond, body },
                span,
            });
        }
        let span = kw.span.to(body.span);
        Ok(Stmt {
            kind: StmtKind::Block(body),
            span,
        })
    }

    /// `for (init; cond; step) {` (C, Java, JavaScript): the parentheses
    /// hold a typed `;`, which is never valid there. The index of `)`.
    #[inline(never)]
    fn at_c_for(&self) -> Option<usize> {
        if !matches!(self.peek_kind(), TokenKind::Ident(w) if w == "for")
            || !matches!(self.peek_nth(1), TokenKind::LParen)
        {
            return None;
        }
        let mut depth = 0usize;
        let mut typed_semi = false;
        let mut i = self.pos + 1;
        while let Some(t) = self.tokens.get(i) {
            match t.kind {
                TokenKind::LParen | TokenKind::LBracket => depth += 1,
                TokenKind::RParen | TokenKind::RBracket => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                TokenKind::Semi if depth == 1 && t.span.start < t.span.end => typed_semi = true,
                TokenKind::Semi | TokenKind::LBrace | TokenKind::RBrace | TokenKind::Eof => {
                    return None
                }
                _ => {}
            }
            i += 1;
        }
        let brace = matches!(
            self.tokens.get(i + 1).map(|t| &t.kind),
            Some(TokenKind::LBrace)
        );
        (typed_semi && brace).then_some(i)
    }

    /// One error for a C-style `for`; the header and body are skipped (the
    /// body names the counter, which is not declared). When the header is
    /// `[var] i = A; i < B; i++` (or `i += 1`, `i = i + 1`), the note
    /// gives the range loop.
    #[inline(never)]
    fn parse_c_for(&mut self, close: usize) -> Stmt {
        let start = self.peek().span;
        let range = self.c_for_range(self.pos + 2, close);
        let note = match range {
            Some((name, a, b)) => format!("write `for {name} in {a}..{b} {{ ... }}`"),
            None => "a `for` loop counts over a range (`for i in 0..n { ... }`), or use a \
                     `while` loop with a `var` counter"
                .to_string(),
        };
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                start,
                "Cave has no C-style `for (init; condition; step)` loop",
            )
            .with_note(note),
        );
        while self.pos <= close {
            self.advance();
        }
        let mut depth = 0usize;
        let mut end = start;
        while !self.at_eof() {
            if matches!(
                self.peek_kind(),
                TokenKind::Fn
                    | TokenKind::Struct
                    | TokenKind::Enum
                    | TokenKind::Use
                    | TokenKind::Pub
                    | TokenKind::Extern
            ) {
                break;
            }
            let t = self.advance();
            end = t.span;
            match t.kind {
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
        let span = start.to(end);
        Stmt {
            kind: StmtKind::Block(Block {
                stmts: Vec::new(),
                span,
            }),
            span,
        }
    }

    /// `[var|let] i = A; i < B; STEP` between token indices `from` and
    /// `close` (exclusive), STEP being `i++`, `i += 1` or `i = i + 1`, and
    /// `A`, `B` each one literal or name: the counter's name, `A` and `B`.
    fn c_for_range(&self, from: usize, close: usize) -> Option<(String, String, String)> {
        let toks = &self.tokens[from..close];
        let parts: Vec<&[Token]> = toks
            .split(|t| matches!(t.kind, TokenKind::Semi) && t.span.start < t.span.end)
            .collect();
        let [init, cond, step] = parts.as_slice() else {
            return None;
        };
        let init = match init.first().map(|t| &t.kind) {
            Some(TokenKind::Var | TokenKind::Let) => &init[1..],
            _ => init,
        };
        let name = match init {
            [Token {
                kind: TokenKind::Ident(n),
                ..
            }, Token {
                kind: TokenKind::Eq,
                ..
            }, rest @ ..]
                if !rest.is_empty() =>
            {
                (n.clone(), rest)
            }
            _ => return None,
        };
        let (name, a) = name;
        let b = match cond {
            [Token {
                kind: TokenKind::Ident(n),
                ..
            }, Token {
                kind: TokenKind::Lt,
                ..
            }, rest @ ..]
                if *n == name && !rest.is_empty() =>
            {
                rest
            }
            _ => return None,
        };
        let is = |t: &Token, k: &TokenKind| t.kind == *k;
        let named = |t: &Token| matches!(&t.kind, TokenKind::Ident(n) if *n == name);
        let one = |t: &Token| matches!(t.kind, TokenKind::Int(1));
        let step_ok = match *step {
            [i, p1, p2] => {
                named(i)
                    && ((is(p1, &TokenKind::Plus) && is(p2, &TokenKind::Plus))
                        || (is(p1, &TokenKind::PlusEq) && one(p2)))
            }
            [i, e, j, p, o] => {
                named(i) && is(e, &TokenKind::Eq) && named(j) && is(p, &TokenKind::Plus) && one(o)
            }
            _ => false,
        };
        if !step_ok {
            return None;
        }
        // The parser has no source text: a bound that is one literal or
        // name is shown; anything longer gets the general note.
        let text = |ts: &[Token]| -> Option<String> {
            match ts {
                [Token {
                    kind: TokenKind::Int(v),
                    ..
                }] => Some(v.to_string()),
                [Token {
                    kind: TokenKind::Ident(n),
                    ..
                }] => Some(n.clone()),
                _ => None,
            }
        };
        Some((name, text(a)?, text(b)?))
    }

    #[inline(never)]
    fn parse_foreign_stmt(&mut self) -> PResult<Stmt> {
        if self.at_local_const() {
            return self.parse_local_const();
        }
        if self.at_loop_stmt() {
            return self.parse_loop();
        }
        if let Some(close) = self.at_c_for() {
            return Ok(self.parse_c_for(close));
        }
        if let Some(open) = self.at_switch() {
            return Ok(self.parse_switch(open));
        }
        if self.at_do_while() {
            return self.parse_do_while();
        }
        if let TokenKind::Ident(name) = self.peek_kind() {
            let name = name.clone();
            if matches!(self.peek_nth(1), TokenKind::Plus)
                && matches!(self.peek_nth(2), TokenKind::Plus)
                && self.tokens[self.pos + 1].span.end == self.tokens[self.pos + 2].span.start
            {
                let start = self.advance().span;
                self.advance();
                let end = self.advance().span;
                let span = start.to(end);
                self.diags.push(Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    span,
                    format!("Cave has no `++` operator; write `{name} = {name} + 1`"),
                ));
                return Ok(Stmt {
                    kind: StmtKind::Block(Block {
                        stmts: Vec::new(),
                        span,
                    }),
                    span,
                });
            }
            if matches!(self.peek_nth(1), TokenKind::Colon)
                && matches!(self.peek_nth(2), TokenKind::Eq)
            {
                let name_span = self.advance().span;
                self.advance();
                let end = self.advance().span;
                self.diags.push(Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    name_span.to(end),
                    format!("Cave has no `:=`; declare the binding with `let {name} = ...` or `var {name} = ...`"),
                ));
                let init = self.parse_expr()?;
                let span = name_span.to(init.span);
                return Ok(Stmt {
                    kind: StmtKind::Let {
                        name,
                        name_span,
                        mutable: true,
                        ty: None,
                        init,
                    },
                    span,
                });
            }
        }
        unreachable!("parse_foreign_stmt called without `at_foreign_stmt`")
    }

    /// `const NAME: T = v` in a function body (ADR 0234): one error, then
    /// read as a `let`, so its uses add nothing. Out of line: `parse_stmt`
    /// is on the recursion path of every nested block.
    #[inline(never)]
    fn parse_local_const(&mut self) -> PResult<Stmt> {
        let kw = self.peek().span;
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                kw,
                "a `const` is declared at the top level, outside any function",
            )
            .with_note(
                "move it before or after the functions, or write `let` here for a local value",
            ),
        );
        self.parse_let(false)
    }

    fn parse_stmt(&mut self) -> PResult<Stmt> {
        // Every statement starts with struct literals allowed again.
        self.restrict_struct = false;
        if self.at_foreign_stmt() {
            return self.parse_foreign_stmt();
        }
        match self.peek_kind() {
            TokenKind::Let => self.parse_let(false),
            TokenKind::Var => self.parse_let(true),
            TokenKind::Return => self.parse_return(),
            TokenKind::Break | TokenKind::Continue => self.parse_loop_exit(),
            TokenKind::If => self.parse_if(),
            TokenKind::While => self.parse_while(),
            TokenKind::Match => self.parse_match(),
            TokenKind::Ident(_) if self.at_for() => self.parse_for(),
            TokenKind::Ident(_) if self.at_for_pair().is_some() => self.parse_for_pair(),
            TokenKind::LBrace => {
                let block = self.parse_block()?;
                let span = block.span;
                Ok(Stmt {
                    kind: StmtKind::Block(block),
                    span,
                })
            }
            _ => self.parse_assign_or_expr(),
        }
    }

    /// After a binding's missing `=` was reported at a line end: a value on
    /// the next line after `=`, or a mistyped `==` or `:=` (Go), is taken
    /// as the initializer, so the one mistake is one error. `skip` tokens
    /// (an inserted `;`) come first. `None` when the next line is not one.
    #[inline(never)]
    fn let_value_on_next_line(&mut self, skip: usize) -> PResult<Option<Expr>> {
        let op = match (self.peek_nth(skip), self.peek_nth(skip + 1)) {
            (TokenKind::Eq | TokenKind::EqEq, _) => 1,
            (TokenKind::Colon, TokenKind::Eq) => 2,
            _ => return Ok(None),
        };
        for _ in 0..skip + op {
            self.advance();
        }
        // A value that does not parse (reported) still leaves the binding
        // declared, so its uses are not "undefined" too (review of fb86f86).
        let at = self.peek().span;
        match self.parse_expr() {
            Ok(init) => Ok(Some(init)),
            Err(()) => {
                // Skip the rest of the line: it belongs to the failed value.
                while !matches!(
                    self.peek_kind(),
                    TokenKind::Semi | TokenKind::RBrace | TokenKind::Eof
                ) && self.line_starts.get(self.pos).copied() != Some(true)
                {
                    self.advance();
                }
                Ok(Some(Expr {
                    kind: ExprKind::Error,
                    span: at,
                }))
            }
        }
    }

    fn parse_let(&mut self, mutable: bool) -> PResult<Stmt> {
        let kw = self.advance();
        let mutable = if !mutable && self.check(&TokenKind::Mut) {
            let misplaced = self.advance();
            self.diags.push(
                Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    misplaced.span,
                    "Cave has no `let mut`; declare a mutable binding with `var`",
                )
                .with_fix(cave_diagnostics::Fix {
                    rationale: "replace `let mut` with `var`".to_string(),
                    edits: vec![cave_diagnostics::Edit {
                        span: kw.span.to(misplaced.span),
                        replacement: "var".to_string(),
                    }],
                }),
            );
            true
        } else {
            mutable
        };
        if self.check(&TokenKind::LParen) && self.tuple_at(0) {
            // `let (a, b) = ...` (Rust, Python): no tuple patterns.
            let at = self.peek().clone();
            self.diags.push(
                Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    at.span,
                    format!(
                        "expected an identifier for the binding name, found {}",
                        found_desc(&at)
                    ),
                )
                .with_note(TUPLE_NOTE),
            );
            return Err(());
        }
        let (name, name_span) = self.expect_ident("for the binding name")?;
        let ty = if self.eat(&TokenKind::Colon) {
            Some(self.parse_type()?)
        } else {
            None
        };
        // `var x: i32` with no value (C, Go): the same error, but the
        // binding is still declared, so its later uses are not "undefined"
        // too. Its value stands for the reported error.
        // A type ending in `>` (`let o: Option<i32>`) gets no `;` at the line
        // end (`>` may continue an expression): the next line's first token
        // follows directly, so the line end is found by position.
        let after_gt = !self.check(&TokenKind::Eq)
            && self.pos > 0
            && self.tokens[self.pos - 1].kind == TokenKind::Gt
            && self.line_starts.get(self.pos).copied() == Some(true);
        if after_gt {
            let end = self.tokens[self.pos - 1].span.end;
            let at = Span { start: end, end };
            self.diags.push(Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                at,
                "expected `=` in a binding; Cave bindings must be initialized, found the end \
                 of the line",
            ));
            if let Some(init) = self.let_value_on_next_line(0)? {
                let span = kw.span.to(init.span);
                return Ok(Stmt {
                    kind: StmtKind::Let {
                        name,
                        name_span,
                        mutable,
                        ty,
                        init,
                    },
                    span,
                });
            }
            return Ok(Stmt {
                kind: StmtKind::Let {
                    name,
                    name_span,
                    mutable,
                    ty,
                    init: Expr {
                        kind: ExprKind::Error,
                        span: at,
                    },
                },
                span: kw.span.to(at),
            });
        }
        if !self.check(&TokenKind::Eq)
            && matches!(
                self.peek_kind(),
                TokenKind::Semi | TokenKind::RBrace | TokenKind::Eof
            )
        {
            let at = self.peek().span;
            let _ = self.expect(
                &TokenKind::Eq,
                "in a binding; Cave bindings must be initialized",
            );
            // `= value` on the next line: the line break ended the binding
            // (reported); take the value as its initializer, so it is not a
            // second error (review of 529791d).
            let value = if matches!(self.peek_kind(), TokenKind::Semi) {
                self.let_value_on_next_line(1)?
            } else {
                None
            };
            if let Some(init) = value {
                let span = kw.span.to(init.span);
                return Ok(Stmt {
                    kind: StmtKind::Let {
                        name,
                        name_span,
                        mutable,
                        ty,
                        init,
                    },
                    span,
                });
            }
            return Ok(Stmt {
                kind: StmtKind::Let {
                    name,
                    name_span,
                    mutable,
                    ty,
                    init: Expr {
                        kind: ExprKind::Error,
                        span: at,
                    },
                },
                span: kw.span.to(at),
            });
        }
        self.expect(
            &TokenKind::Eq,
            "in a binding; Cave bindings must be initialized",
        )?;
        let init = self.parse_expr()?;
        let span = kw.span.to(init.span);
        Ok(Stmt {
            kind: StmtKind::Let {
                name,
                name_span,
                mutable,
                ty,
                init,
            },
            span,
        })
    }

    /// `break` / `continue` (ADR 0171). Out of line: `parse_stmt` recurses
    /// once per nested block.
    #[inline(never)]
    fn parse_loop_exit(&mut self) -> PResult<Stmt> {
        let kw = self.advance();
        let (kind, word) = if kw.kind == TokenKind::Break {
            (StmtKind::Break, "break")
        } else {
            (StmtKind::Continue, "continue")
        };
        // `break 5` / `continue i` / `break 'outer`: the rest of the line
        // would otherwise parse as a second, dead statement, silently
        // (review of 4a62adf). Report it once and skip to the line's end.
        if !self.check(&TokenKind::Semi) && !self.check(&TokenKind::RBrace) && !self.at_eof() {
            let start = self.peek().span;
            let mut end = start;
            // A `}` closes the enclosing block only when no `{` was skipped
            // before it (`break if c { x }`; review of 2af60fe).
            let mut depth = 0usize;
            while !self.at_eof()
                && !(depth == 0 && (self.check(&TokenKind::Semi) || self.check(&TokenKind::RBrace)))
            {
                match self.peek_kind() {
                    TokenKind::LBrace => depth += 1,
                    TokenKind::RBrace => depth -= 1,
                    _ => {}
                }
                end = self.advance().span;
            }
            self.diags.push(
                Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    start.to(end),
                    format!("`{word}` takes no value or label"),
                )
                .with_note(format!(
                    "`{word}` applies to the innermost `while`; to leave an outer loop, set a \
                     flag, `break`, and test the flag in the outer loop"
                )),
            );
        }
        Ok(Stmt {
            kind,
            span: kw.span,
        })
    }

    fn parse_return(&mut self) -> PResult<Stmt> {
        let kw = self.advance();
        let (value, span) = if self.starts_expr() {
            let e = self.parse_expr()?;
            let s = kw.span.to(e.span);
            (Some(e), s)
        } else {
            (None, kw.span)
        };
        Ok(Stmt {
            kind: StmtKind::Return { value },
            span,
        })
    }

    fn parse_if(&mut self) -> PResult<Stmt> {
        let kw = self.advance();
        let cond = self.parse_condition()?;
        let then_block = self.parse_block()?;
        let mut end = then_block.span;
        let else_block = if self.eat(&TokenKind::Else) {
            if self.check(&TokenKind::If) {
                let inner = self.parse_if()?;
                end = inner.span;
                Some(Block {
                    span: inner.span,
                    stmts: vec![inner],
                })
            } else {
                let b = self.parse_block()?;
                end = b.span;
                Some(b)
            }
        } else {
            self.open_if_close = Some(self.pos - 1);
            None
        };
        Ok(Stmt {
            kind: StmtKind::If {
                cond,
                then_block,
                else_block,
            },
            span: kw.span.to(end),
        })
    }

    /// One E0100 for a nested pattern in an arm's binders. The note's example
    /// keeps the plain binders and names each nested one `e`, `e2`, …,
    /// skipping any name the arm already binds, so the example has the arm's
    /// real binder count and no duplicate names.
    fn nested_pattern_error(
        &mut self,
        variant: &str,
        binders: &[(String, cave_diagnostics::Span)],
        nested: &[(usize, cave_diagnostics::Span)],
        span: cave_diagnostics::Span,
    ) {
        let plain: Vec<&str> = binders
            .iter()
            .enumerate()
            .filter(|(i, _)| !nested.iter().any(|&(j, _)| j == *i))
            .map(|(_, (b, _))| b.as_str())
            .collect();
        let mut names = Vec::new();
        let mut k = 0;
        for (i, (b, _)) in binders.iter().enumerate() {
            if nested.iter().any(|&(j, _)| j == i) {
                let name = loop {
                    k += 1;
                    let n = if k == 1 {
                        "e".to_string()
                    } else {
                        format!("e{k}")
                    };
                    if !plain.contains(&n.as_str()) {
                        break n;
                    }
                };
                names.push(name);
            } else {
                names.push(b.clone());
            }
        }
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                span,
                "a payload binder is a plain name; nested patterns are not supported",
            )
            .with_note(format!(
                "bind the payload to a name, as in `{variant}({})`, then `match` it inside the arm",
                names.join(", ")
            )),
        );
    }

    fn parse_match(&mut self) -> PResult<Stmt> {
        let kw = self.expect(&TokenKind::Match, "to begin a `match`")?;
        self.restrict_struct = true; // the subject stops before the `{`
        let subject = self.parse_expr()?;
        self.restrict_struct = false;
        self.expect(&TokenKind::LBrace, "to begin the match arms")?;
        let mut arms = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            let _ = self.eat(&TokenKind::Semi);
            if self.check(&TokenKind::RBrace) {
                break;
            }
            if matches!(self.peek_kind(), TokenKind::Pipe | TokenKind::OrOr) {
                // `| 1 | 2 =>` (allowed in Rust): one error, then the arm.
                let lead = self.advance();
                self.diags.push(
                    Diagnostic::error(
                        codes::UNEXPECTED_TOKEN,
                        lead.span,
                        "a pattern does not start with `|`",
                    )
                    .with_note("write the alternatives as `1 | 2 =>`"),
                );
            }
            let first = self.parse_arm_pattern()?;
            // ADR 0232: `p | q | ...` before the `=>`. A line break may come
            // before a `|` (the lexer ends the line there) or after one.
            let mut alternatives = Vec::new();
            let mut dangling = false;
            loop {
                let pipe = |k: &TokenKind| matches!(k, TokenKind::Pipe | TokenKind::OrOr);
                if !(pipe(self.peek_kind())
                    || (self.check(&TokenKind::Semi) && pipe(self.peek_nth(1))))
                {
                    break;
                }
                let _ = self.eat(&TokenKind::Semi);
                let sep = self.advance();
                if self.check(&TokenKind::FatArrow) || self.check(&TokenKind::LBrace) {
                    self.diags.push(Diagnostic::error(
                        codes::UNEXPECTED_TOKEN,
                        sep.span,
                        format!("expected a pattern after {}", found_desc(&sep)),
                    ));
                    dangling = true;
                    break;
                }
                if matches!(self.peek_kind(), TokenKind::Pipe | TokenKind::OrOr) {
                    // `1 | | 2`: one error; the next `|` continues the list.
                    let extra = self.peek().clone();
                    self.diags.push(Diagnostic::error(
                        codes::UNEXPECTED_TOKEN,
                        sep.span.to(extra.span),
                        "expected a pattern between these `|`",
                    ));
                    continue;
                }
                if sep.kind == TokenKind::OrOr {
                    // `1 || 2`: the meaning is clear, so the arm is kept.
                    self.diags.push(
                        Diagnostic::error(
                            codes::UNEXPECTED_TOKEN,
                            sep.span,
                            "alternatives in a pattern are separated by one `|`, found `||`",
                        )
                        .with_note("write `1 | 2 =>`"),
                    );
                }
                alternatives.push(self.parse_arm_pattern()?);
            }
            let whole = alternatives
                .last()
                .map_or(first.variant_span, |a: &PatAlt| {
                    first.variant_span.to(a.variant_span)
                });
            let mut recovered =
                dangling || first.recovered || alternatives.iter().any(|a| a.recovered);
            let mut clear_body = first.nested || alternatives.iter().any(|a| a.nested);
            if !alternatives.is_empty() && self.alternatives_error(&first, &alternatives) {
                recovered = true;
                clear_body = true;
            }
            let tail = self.unsupported_pattern_tail(whole);
            self.expect(&TokenKind::FatArrow, "after a match pattern")?;
            let mut body = self.parse_block()?;
            if clear_body {
                // The body names bindings the pattern could not give it;
                // checking it would only repeat the error above.
                body.stmts.clear();
            }
            let first_recovered = first.recovered;
            arms.push(MatchArm {
                variant: first.variant,
                variant_span: first.variant_span,
                binders: first.binders,
                body,
                recovered: recovered || tail,
                literal: first.literal,
                unsupported_tail: tail || dangling,
                first_recovered,
                alternatives,
            });
            let _ = self.eat(&TokenKind::Comma);
        }
        let close = self.expect(&TokenKind::RBrace, "to close the match")?;
        Ok(Stmt {
            kind: StmtKind::Match {
                subject,
                arms,
                span: kw.span.to(close.span),
            },
            span: kw.span.to(close.span),
        })
    }

    /// `"HELO" =>`: a string is not a pattern. One error that says what to
    /// write; the arm is kept as recovered, so the arms after it parse and
    /// the checker adds nothing (no "may finish without returning").
    #[inline(never)]
    fn string_pattern(&mut self) -> PatAlt {
        let t = self.advance();
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                t.span,
                "a string literal is not a `match` pattern",
            )
            .with_note(
                "a pattern is an enum variant, an integer, character or `bool` literal, a \
                 constant, or `_`; to choose by text, compare in an `if` chain with \
                 `std::str_eq` (for a `str`) or `std::bytes_eq_str` (for `bytes`)",
            ),
        );
        PatAlt {
            // Starts with `"`, which no identifier or literal pattern does:
            // the checker knows the arm was a string (`is_string_pattern`).
            variant: "\"".to_string(),
            variant_span: t.span,
            binders: Vec::new(),
            literal: Some(PatLiteral::Int(0)),
            recovered: true,
            nested: false,
        }
    }

    /// One pattern of a `match` arm: a literal (ADR 0227), `_`, or a
    /// variant with its payload binders. Reports a qualified variant
    /// (`Option::Some`) and a nested pattern, and records them in the
    /// result, so the arm can be kept and the arms after it parsed.
    fn parse_arm_pattern(&mut self) -> PResult<PatAlt> {
        // A literal pattern (ADR 0227): an integer or character literal,
        // optionally negated, or `true`/`false`. It binds nothing.
        let negative_int = matches!(self.peek_kind(), TokenKind::Minus)
            && matches!(self.peek_nth(1), TokenKind::Int(_));
        if negative_int
            || matches!(
                self.peek_kind(),
                TokenKind::Int(_) | TokenKind::True | TokenKind::False
            )
        {
            let first = self.advance();
            let (literal, text, span) = match first.kind {
                TokenKind::True => (PatLiteral::Bool(true), "true".to_string(), first.span),
                TokenKind::False => (PatLiteral::Bool(false), "false".to_string(), first.span),
                TokenKind::Int(v) => {
                    // ADR 0229 lets `9223372036854775808` past the lexer
                    // for `-9223372036854775808`; unnegated it fits no
                    // type, whatever the subject (reported here, so an
                    // unused generic's `match` is covered too).
                    if v > i128::from(i64::MAX) {
                        self.diags.push(Diagnostic::error(
                            codes::INT_LITERAL_TOO_LARGE,
                            first.span,
                            "integer literal is too large for the widest integer type `i64`",
                        ));
                    }
                    (PatLiteral::Int(v), v.to_string(), first.span)
                }
                _ => {
                    let t = self.advance();
                    let TokenKind::Int(v) = t.kind else {
                        unreachable!("checked above")
                    };
                    (PatLiteral::Int(-v), format!("-{v}"), first.span.to(t.span))
                }
            };
            // The lexer (or, for `9223372036854775808`, the code above)
            // reports a literal too large for `i64` (E0003); the checker
            // must not then treat the arm as an ordinary arm.
            let too_large = self.diags.iter().any(|d| {
                d.id == codes::INT_LITERAL_TOO_LARGE
                    && span.start <= d.primary.start
                    && d.primary.end <= span.end
            });
            return Ok(PatAlt {
                variant: text,
                variant_span: span,
                binders: Vec::new(),
                literal: Some(literal),
                recovered: too_large,
                nested: false,
            });
        }
        if matches!(self.peek_kind(), TokenKind::Str(_)) {
            return Ok(self.string_pattern());
        }
        let (mut variant, mut variant_span) = self.expect_ident("for a variant pattern")?;
        // `Option::Some(v) =>`: a pattern names the variant alone. Report
        // it once, then parse the rest of the arm from the last segment
        // so the arms that follow are not lost (A2 evaluation, 2026-12).
        if self.check(&TokenKind::ColonColon) {
            let start = variant_span;
            let mut path = variant.clone();
            let mut qualifier = variant.clone();
            while self.eat(&TokenKind::ColonColon) {
                let (seg, seg_span) = self.expect_ident("after `::` in a pattern")?;
                path = format!("{path}::{seg}");
                qualifier = std::mem::replace(&mut variant, seg);
                variant_span = seg_span;
            }
            let mut d = Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                start.to(variant_span),
                format!("a match pattern names the variant alone, found `{path}`"),
            );
            // The fix is certain only for an enum's name (capitalized). A
            // module's constant (`codes::OK`, ADR 0238) needs a `use`, and
            // whether `OK` is one is not known here.
            if qualifier.starts_with(|c: char| c.is_ascii_uppercase()) {
                d = d.with_note(format!("write `{variant}` here, without the enum's name"));
            }
            self.diags.push(d);
        }
        let mut binders = Vec::new();
        // The span of each nested binder, by binder index.
        let mut nested: Vec<(usize, cave_diagnostics::Span)> = Vec::new();
        if self.eat(&TokenKind::LParen) {
            if !self.check(&TokenKind::RParen) {
                loop {
                    let (b, bs) = self.expect_ident("for a payload binder")?;
                    // `Err(FsError::Os(c))`: a binder followed by `::` or
                    // `(` is a nested pattern, which Cave does not have.
                    // Report it once, skip the binder's tokens, and keep
                    // the arm (with an empty body) so the arms after it
                    // parse normally (job runner evaluation, 2026-12-09).
                    if self.check(&TokenKind::ColonColon) || self.check(&TokenKind::LParen) {
                        let mut end = bs;
                        let mut depth = 0usize;
                        // Stop at the binder list's `,` or `)`, or at
                        // `=>`, `{` or `}` if the parentheses are
                        // unbalanced, so the skip never runs into the body.
                        while !self.at_eof()
                            && !self.check(&TokenKind::FatArrow)
                            && !self.check(&TokenKind::LBrace)
                            && !self.check(&TokenKind::RBrace)
                        {
                            if depth == 0
                                && (self.check(&TokenKind::Comma) || self.check(&TokenKind::RParen))
                            {
                                break;
                            }
                            let t = self.advance();
                            end = t.span;
                            match t.kind {
                                TokenKind::LParen => depth += 1,
                                TokenKind::RParen => depth = depth.saturating_sub(1),
                                _ => {}
                            }
                        }
                        nested.push((binders.len(), bs.to(end)));
                    }
                    binders.push((b, bs));
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
            }
            if let Some(&(_, span)) = nested.first() {
                self.nested_pattern_error(&variant, &binders, &nested, span);
            }
            self.expect(&TokenKind::RParen, "to close a pattern's binders")?;
        }
        Ok(PatAlt {
            variant,
            variant_span,
            binders,
            literal: None,
            recovered: !nested.is_empty(),
            nested: !nested.is_empty(),
        })
    }

    /// An arm with alternatives (ADR 0232) binds no names, and `_` cannot
    /// be one of them. Reports the first such problem and returns whether
    /// there was one.
    fn alternatives_error(&mut self, first: &PatAlt, rest: &[PatAlt]) -> bool {
        let all = || std::iter::once(first).chain(rest.iter());
        if let Some(w) = all().find(|p| p.literal.is_none() && p.variant == "_") {
            self.diags.push(
                Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    w.variant_span,
                    "`_` matches every value, so it cannot be one of several alternatives",
                )
                .with_note("write `_ =>` as an arm of its own, after the others"),
            );
            return true;
        }
        // A nested pattern was reported already (its binder list is not
        // a list of names).
        let named = all()
            .filter(|p| !p.nested)
            .find_map(|p| p.binders.iter().find(|(b, _)| b != "_"));
        if let Some((b, bs)) = named {
            self.diags.push(
                Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    *bs,
                    format!("an arm with alternatives (`|`) binds no names, found `{b}`"),
                )
                .with_note(
                    "write `_` for each payload field, or write one arm per variant to use its payload",
                ),
            );
            return true;
        }
        false
    }

    /// After a pattern, before `=>`: a range (`1..5`, `1..=5`) or a guard
    /// (`x if c`), neither of which Cave has.
    /// Reports one error, skips to the `=>` (or the arm's `{`), and returns
    /// whether it did. Each of these was a parse error before.
    fn unsupported_pattern_tail(&mut self, pattern: Span) -> bool {
        let (what, note) = match self.peek_kind() {
            TokenKind::DotDot => (
                "range patterns (`..`)",
                "write `_ =>` and test the range with `if lo <= n && n < hi` inside it",
            ),
            TokenKind::If => (
                "match guards (`if` after a pattern)",
                "test the condition with an `if` inside the arm",
            ),
            _ => return false,
        };
        let start = self.peek().span;
        let mut end = start;
        while !self.at_eof()
            && !self.check(&TokenKind::FatArrow)
            && !self.check(&TokenKind::LBrace)
            && !self.check(&TokenKind::RBrace)
        {
            end = self.advance().span;
        }
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                start.to(end),
                format!("Cave has no {what}"),
            )
            .with_label(pattern, "this arm's pattern")
            .with_note(note),
        );
        true
    }

    /// Whether the `(` at `offset` from here holds a `,` before its matching
    /// `)`: a tuple, so the tuple note is certain (`(i32)` is not one; review
    /// of d951242).
    fn tuple_at(&self, offset: usize) -> bool {
        let mut depth = 0usize;
        for t in &self.tokens[(self.pos + offset).min(self.tokens.len())..] {
            match t.kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return false;
                    }
                }
                TokenKind::Comma if depth == 1 => return true,
                TokenKind::Semi | TokenKind::Eof if depth <= 1 => return false,
                _ => {}
            }
        }
        false
    }

    /// `loop {` (Rust) at the start of a statement, where the `{` does not
    /// begin a struct literal (`loop {}` or `loop { f: ...`): a struct named
    /// `loop` keeps its meaning.
    fn at_loop_block(&self) -> bool {
        matches!(self.peek_nth(1), TokenKind::LBrace)
            && !matches!(self.peek_nth(2), TokenKind::RBrace)
            && !(matches!(self.peek_nth(2), TokenKind::Ident(_))
                && matches!(self.peek_nth(3), TokenKind::Colon))
    }

    /// `loop { ... }`: one error that says to write `while true`, and the
    /// body is parsed and checked as that loop, so `break` inside it is
    /// fine and its own mistakes are still found.
    #[inline(never)]
    fn parse_loop(&mut self) -> PResult<Stmt> {
        let kw = self.advance();
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                kw.span,
                "Cave has no `loop`; write `while true { ... }`",
            )
            .with_note(
                "`break` ends the loop, as in `loop`; a function that returns from inside \
                 it still needs a `return` after it, since the check does not treat \
                 `while true` as never finishing",
            ),
        );
        let body = self.parse_block()?;
        let span = kw.span.to(body.span);
        Ok(Stmt {
            kind: StmtKind::While {
                cond: Expr {
                    kind: ExprKind::Bool(true),
                    span: kw.span,
                },
                body,
            },
            span,
        })
    }

    fn parse_while(&mut self) -> PResult<Stmt> {
        let kw = self.advance();
        let cond = self.parse_condition()?;
        let body = self.parse_block()?;
        let span = kw.span.to(body.span);
        Ok(Stmt {
            kind: StmtKind::While { cond, body },
            span,
        })
    }

    /// `for NAME in` at the start of a statement (ADR 0178). `for` and `in`
    /// are not keywords, so they stay usable as names; this sequence could
    /// never begin a valid statement before.
    ///
    /// A `..` must follow before the statement or body begins: `for i in(c)
    /// { ... }` is four valid statements (a name, a name, a call and a
    /// block) and keeps that meaning. `..` was never a token before, so a
    /// statement containing one was always an error.
    #[inline(never)]
    fn at_for(&self) -> bool {
        if !(matches!(self.peek_kind(), TokenKind::Ident(w) if w == "for")
            && matches!(self.peek_nth(1), TokenKind::Ident(_))
            && matches!(self.peek_nth(2), TokenKind::Ident(w) if w == "in"))
        {
            return false;
        }
        let mut depth = 0usize;
        let rest = &self.tokens[self.pos + 3..];
        for (k, tok) in rest.iter().enumerate() {
            match tok.kind {
                TokenKind::DotDot => return true,
                TokenKind::LParen | TokenKind::LBracket => depth += 1,
                TokenKind::RParen | TokenKind::RBracket => depth = depth.saturating_sub(1),
                TokenKind::LBrace if depth == 0 => return self.at_for_each(),
                TokenKind::LBrace | TokenKind::RBrace | TokenKind::Eof => return false,
                // A line break right before the body's `{` (review G): still
                // a loop header, so the body is parsed with its name bound,
                // and `parse_block` reports the one error.
                TokenKind::Semi if depth == 0 => {
                    return matches!(rest.get(k + 1).map(|t| &t.kind), Some(TokenKind::LBrace))
                        && self.at_for_each();
                }
                _ => {}
            }
        }
        false
    }

    /// `for NAME in SEQ {` with no range (ADR 0186): the sequence starts with
    /// a name or `&`, and the header is on one line (`at_for` stops at a
    /// line break). `for` and `in` remain
    /// names (ADR 0178), and the header would otherwise be statements, so it
    /// is read as a loop only when this file never uses `in` except as the
    /// third word of such a header: a valid program that does keeps its
    /// meaning.
    #[inline(never)]
    fn at_for_each(&self) -> bool {
        let first = &self.tokens[self.pos + 3];
        // A literal too: `for x in 5 {` was never valid either, and the
        // checker then says what can be iterated (review G). Not `(`: a
        // parenthesized sequence would be a second spelling (review J).
        matches!(
            first.kind,
            TokenKind::Ident(_)
                | TokenKind::Amp
                | TokenKind::Int(_)
                | TokenKind::Str(_)
                | TokenKind::LBracket
        ) && !self.in_used_as_name
    }

    /// `for (i, x) in` or `for i, x in` on one line (ADR 0186): the header
    /// length up to and including `in`, and the offsets of the two names.
    /// Neither was ever valid: two expressions on one line need a separator.
    #[inline(never)]
    fn at_for_pair(&self) -> Option<(usize, usize, usize)> {
        let ident = |n: usize| matches!(self.peek_nth(n), TokenKind::Ident(_));
        let word = |n: usize, w: &str| matches!(self.peek_nth(n), TokenKind::Ident(x) if x == w);
        if !word(0, "for") {
            return None;
        }
        let shape = if matches!(self.peek_nth(1), TokenKind::LParen)
            && ident(2)
            && matches!(self.peek_nth(3), TokenKind::Comma)
            && ident(4)
            && matches!(self.peek_nth(5), TokenKind::RParen)
            && word(6, "in")
        {
            (7, 2, 4)
        } else if ident(1)
            && matches!(self.peek_nth(2), TokenKind::Comma)
            && ident(3)
            && word(4, "in")
        {
            (5, 1, 3)
        } else {
            return None;
        };
        let one_line =
            (1..shape.0).all(|k| !self.line_starts.get(self.pos + k).copied().unwrap_or(false));
        one_line.then_some(shape)
    }

    /// `for (i, x) in xs { ... }`: one error, then read as `for x in xs`
    /// with `i` bound to an error value, so the body reports nothing more.
    #[inline(never)]
    fn parse_for_pair(&mut self) -> PResult<Stmt> {
        let (len, a, b) = self.at_for_pair().expect("checked by the caller");
        let name_of = |p: &Self, k: usize| match &p.tokens[p.pos + k].kind {
            TokenKind::Ident(n) => (n.clone(), p.tokens[p.pos + k].span),
            _ => unreachable!("at_for_pair checked the names"),
        };
        let (index, index_span) = name_of(self, a);
        let (elem, elem_span) = name_of(self, b);
        let kw = self.advance();
        for _ in 1..len {
            self.advance();
        }
        let header = kw.span.to(self.tokens[self.pos - 1].span);
        self.diags.push(Diagnostic::error(
            codes::UNEXPECTED_TOKEN,
            header,
            format!(
                "a `for` loop binds one name; for the index too, write `for {index} in 0..len(xs)` and `let {elem} = xs[{index}]`"
            ),
        ));
        self.restrict_struct = true;
        let start = self.parse_expr();
        let mut end = None;
        let mut inclusive = false;
        if start.is_ok() && self.check(&TokenKind::DotDot) {
            let dots = self.advance();
            if self.check(&TokenKind::Eq) && self.peek().span.start == dots.span.end {
                self.advance();
                inclusive = true;
            }
            end = Some(self.parse_expr());
        }
        self.restrict_struct = false;
        let start = start?;
        let end = match end {
            Some(e) => Some(Box::new(e?)),
            None => None,
        };
        let body = self.parse_block()?;
        let span = kw.span.to(body.span);
        let each = end.is_none();
        let index_let = Stmt {
            kind: StmtKind::Let {
                name: index,
                name_span: index_span,
                mutable: false,
                ty: None,
                init: Expr {
                    kind: ExprKind::Error,
                    span: index_span,
                },
            },
            span: index_span,
        };
        let for_stmt = Stmt {
            kind: StmtKind::For {
                name: elem,
                name_span: elem_span,
                start,
                end,
                body,
                each,
                inclusive,
            },
            span,
        };
        Ok(Stmt {
            kind: StmtKind::Block(Block {
                stmts: vec![index_let, for_stmt],
                span,
            }),
            span,
        })
    }

    /// Whether a `for` header that ended at `{` with no range is a for-each
    /// (ADR 0186), decided as `at_for` did.
    fn at_each_body(&self) -> bool {
        !self.in_used_as_name
    }

    /// `for NAME in START..END BLOCK` (ADR 0178).
    #[inline(never)]
    fn parse_for(&mut self) -> PResult<Stmt> {
        let kw = self.advance();
        let name_tok = self.advance();
        let TokenKind::Ident(name) = name_tok.kind.clone() else {
            unreachable!("at_for checked the name")
        };
        self.advance(); // `in`
        self.restrict_struct = true;
        let start = self.parse_expr();
        let mut end = None;
        let mut each = false;
        let mut inclusive = false;
        if start.is_ok() {
            let brace_next_line =
                self.check(&TokenKind::Semi) && matches!(self.peek_nth(1), TokenKind::LBrace);
            if (self.check(&TokenKind::LBrace) || brace_next_line) && self.at_each_body() {
                each = true;
            } else if self.check(&TokenKind::DotDot) {
                let dots = self.advance();
                // `..=` (ADR 0233): the `=` must touch the dots.
                if self.check(&TokenKind::Eq) && self.peek().span.start == dots.span.end {
                    self.advance();
                    inclusive = true;
                }
                end = Some(self.parse_expr());
                self.range_step_clause();
            } else {
                let at = self.peek().clone();
                self.diags.push(
                    Diagnostic::error(
                        codes::UNEXPECTED_TOKEN,
                        at.span,
                        format!("expected `..` in a `for` range, found {}", found_desc(&at)),
                    )
                    .with_note(
                        "a `for` loop counts over a range `start..end`, or visits a sequence \
                         named after `in` (`for x in xs`, `for x in &xs`); a file that uses \
                         `in` as a name has only range loops",
                    ),
                );
                // Skip what remains of the header, up to the body's `{`.
                while !self.at_eof()
                    && !self.check(&TokenKind::LBrace)
                    && !self.check(&TokenKind::Semi)
                {
                    self.advance();
                }
            }
        }
        self.restrict_struct = false;
        let start = start?;
        let end = match end {
            Some(e) => Some(Box::new(e?)),
            None => None,
        };
        let body = self.parse_block()?;
        let span = kw.span.to(body.span);
        Ok(Stmt {
            kind: StmtKind::For {
                name,
                name_span: name_tok.span,
                start,
                end,
                body,
                each,
                inclusive,
            },
            span,
        })
    }

    /// `for i in 0..10 step 2 {` (Kotlin, Swift's `by`): a range counts up
    /// by one. One error that says what to write, then the rest of the
    /// header is skipped up to the body's `{`.
    #[inline(never)]
    fn range_step_clause(&mut self) {
        let TokenKind::Ident(word) = self.peek_kind().clone() else {
            return;
        };
        if word != "step" && word != "by" {
            return;
        }
        let at = self.advance();
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                at.span,
                format!("a `for` range has no `{word}`: it counts up by one"),
            )
            .with_note(
                "for another step, or to count down, use a `while` loop with a `var` \
                 counter: `var i = 0` and `while i < n { ...; i += 2 }`",
            ),
        );
        while !self.at_eof() && !self.check(&TokenKind::LBrace) && !self.check(&TokenKind::Semi) {
            self.advance();
        }
    }

    /// Parse a condition expression with struct literals restricted at top level.
    fn parse_condition(&mut self) -> PResult<Expr> {
        self.restrict_struct = true;
        let mut e = self.parse_expr();
        // Only when a value (or the block) follows on the same line; `if x =`
        // at a line end or before `)` keeps base's single error (reviews of
        // 6bef177, e12312e).
        if self.check(&TokenKind::Eq)
            && matches!(
                self.peek_nth(1),
                TokenKind::Ident(_)
                    | TokenKind::Int(_)
                    | TokenKind::Float(_)
                    | TokenKind::Str(_)
                    | TokenKind::True
                    | TokenKind::False
                    | TokenKind::LParen
                    | TokenKind::LBracket
                    | TokenKind::LBrace
                    | TokenKind::Minus
                    | TokenKind::Not
                    | TokenKind::Amp
                    | TokenKind::Star
            )
            && self.line_starts.get(self.pos + 1).copied() != Some(true)
        {
            if let Ok(lhs) = e {
                e = self.condition_assign(lhs);
            }
        }
        self.restrict_struct = false;
        e
    }

    /// `if x = 4 {` (C's assignment-as-condition, or a typo for `==`): one
    /// error with a fix to `==`. The value is parsed and the condition
    /// stands for the reported error (not a synthesized `==`, which may not
    /// type: review of 6bef177), so the body is still checked.
    #[inline(never)]
    fn condition_assign(&mut self, lhs: Expr) -> PResult<Expr> {
        let eq = self.advance().span;
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                eq,
                "`=` assigns and cannot be a condition; to compare, write `==`",
            )
            .with_fix(cave_diagnostics::Fix {
                rationale: "compare with `==`".to_string(),
                edits: vec![cave_diagnostics::Edit {
                    span: eq,
                    replacement: "==".to_string(),
                }],
            }),
        );
        // `if x = {`: no value; the block follows.
        if self.check(&TokenKind::LBrace) {
            return Ok(Expr {
                kind: ExprKind::Error,
                span: lhs.span.to(eq),
            });
        }
        let end = match self.parse_expr() {
            Ok(rhs) => rhs.span,
            Err(()) => eq,
        };
        Ok(Expr {
            kind: ExprKind::Error,
            span: lhs.span.to(end),
        })
    }

    fn parse_assign_or_expr(&mut self) -> PResult<Stmt> {
        let target = self.parse_expr()?;
        // `<<=` / `>>=` are two adjacent tokens (ADR 0173).
        let shift_assign = self.shift_assign_op();
        if let Some(op) = shift_assign.or_else(|| assign_op(self.peek_kind())) {
            if shift_assign.is_some() {
                self.advance();
            }
            self.advance();
            let value = self.parse_expr()?;
            let span = target.span.to(value.span);
            Ok(Stmt {
                kind: StmtKind::Assign { target, op, value },
                span,
            })
        } else {
            let span = target.span;
            Ok(Stmt {
                kind: StmtKind::Expr(target),
                span,
            })
        }
    }

    // ----- expressions (precedence climbing) -----------------------------

    // `parse_expr` is on every recursive expression path: it is a tail call,
    // so its frame stays small (nesting_depth_reaches...); extra work goes in
    // `parse_or` without new locals, or in `#[inline(never)]` helpers.
    // (`parse_condition` is not on a recursive path: it returns before the
    // block it heads is parsed.)
    fn parse_expr(&mut self) -> PResult<Expr> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_and()?;
        while self.check(&TokenKind::OrOr) {
            self.advance();
            let rhs = self.parse_and()?;
            lhs = binary(BinaryOp::Or, lhs, rhs);
        }
        // An expression containing `c ? a : b` stands for the reported
        // error. Marked here, where `lhs` is already a local, so `parse_expr`
        // stays a tail call; the test reads `lhs`'s span and a field, so this
        // frame gains no local (nesting_depth_reaches...).
        if self.ternary_within(lhs.span) {
            set_error(&mut lhs);
        }
        Ok(lhs)
    }

    /// Whether the last reported `c ? a : b` is inside `span`.
    #[inline(never)]
    fn ternary_within(&self, span: Span) -> bool {
        self.last_ternary
            .is_some_and(|q| span.start <= q.start && q.start < span.end)
    }

    fn parse_and(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_cmp()?;
        while self.check(&TokenKind::AndAnd) {
            self.advance();
            let rhs = self.parse_cmp()?;
            lhs = binary(BinaryOp::And, lhs, rhs);
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_bits(0)?;
        while let Some(op) = cmp_op(self.peek_kind()).filter(|_| self.shift_assign_op().is_none()) {
            self.advance();
            let rhs = self.parse_bits(0)?;
            lhs = binary(op, lhs, rhs);
        }
        Ok(lhs)
    }

    /// The bitwise and shift operators (ADR 0173) by precedence climbing:
    /// `|` < `^` < `&` < `<<` `>>` < `+ -`, all above comparisons, so
    /// `a & b == c` is `(a & b) == c` (Rust's order, not C's). One function
    /// for the four levels, so a parenthesized expression costs one frame
    /// here rather than four: the nesting limits stay where they were.
    fn parse_bits(&mut self, min_prec: u8) -> PResult<Expr> {
        let mut lhs = self.parse_add()?;
        while let Some((op, prec, width)) = self.bit_op() {
            if prec < min_prec {
                break;
            }
            for _ in 0..width {
                self.advance();
            }
            let rhs = self.parse_bits(prec + 1)?;
            lhs = binary(op, lhs, rhs);
        }
        Ok(lhs)
    }

    /// The bitwise or shift operator at the cursor: its operator, its
    /// precedence (higher binds tighter) and how many tokens it spans.
    fn bit_op(&self) -> Option<(BinaryOp, u8, usize)> {
        match self.peek_kind() {
            TokenKind::Pipe => Some((BinaryOp::BitOr, 1, 1)),
            TokenKind::Caret => Some((BinaryOp::BitXor, 2, 1)),
            TokenKind::Amp => Some((BinaryOp::BitAnd, 3, 1)),
            _ => self.shift_op().map(|op| (op, 4, 2)),
        }
    }

    /// `<<=` / `>>=`: `<` then `<=` (or `>` then `>=`) with nothing between.
    fn shift_assign_op(&self) -> Option<AssignOp> {
        let op = match (self.peek_kind(), self.peek_nth(1)) {
            (TokenKind::Lt, TokenKind::Le) => AssignOp::Shl,
            (TokenKind::Gt, TokenKind::Ge) => AssignOp::Shr,
            _ => return None,
        };
        let adjacent = self.tokens[self.pos].span.end == self.tokens[self.pos + 1].span.start;
        adjacent.then_some(op)
    }

    /// `<<` / `>>`: two `<` (or `>`) tokens with nothing between them.
    fn shift_op(&self) -> Option<BinaryOp> {
        let op = match (self.peek_kind(), self.peek_nth(1)) {
            (TokenKind::Lt, TokenKind::Lt) => BinaryOp::Shl,
            (TokenKind::Gt, TokenKind::Gt) => BinaryOp::Shr,
            _ => return None,
        };
        let adjacent = self.tokens[self.pos].span.end == self.tokens[self.pos + 1].span.start;
        adjacent.then_some(op)
    }

    fn parse_add(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_mul()?;
            lhs = binary(op, lhs, rhs);
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_cast()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                TokenKind::Percent => BinaryOp::Rem,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_cast()?;
            lhs = binary(op, lhs, rhs);
        }
        Ok(lhs)
    }

    /// `expr as T` (ADR 0029): binds looser than unary, tighter than `* / %`.
    /// Left-associative so `a as i64 as u8` chains.
    fn parse_cast(&mut self) -> PResult<Expr> {
        let mut e = self.parse_unary()?;
        while self.check(&TokenKind::As) {
            self.advance();
            let ty = self.parse_type()?;
            let span = e.span.to(ty.span);
            e = Expr {
                kind: ExprKind::Cast {
                    expr: Box::new(e),
                    ty,
                },
                span,
            };
        }
        Ok(e)
    }

    fn parse_unary(&mut self) -> PResult<Expr> {
        match self.peek_kind() {
            TokenKind::Minus | TokenKind::Not | TokenKind::Tilde => {
                let op = match self.peek_kind() {
                    TokenKind::Minus => UnaryOp::Neg,
                    TokenKind::Not => UnaryOp::Not,
                    _ => UnaryOp::BitNot,
                };
                let tok = self.advance();
                let expr = self.parse_unary()?;
                if op == UnaryOp::Neg
                    && matches!(expr.kind, ExprKind::Int(v) if v > i128::from(i64::MAX))
                {
                    // The operand is the literal just parsed (parentheses
                    // leave no node), so it is the last one recorded.
                    self.oversized_literals.pop();
                }
                let span = tok.span.to(expr.span);
                Ok(Expr {
                    kind: ExprKind::Unary {
                        op,
                        expr: Box::new(expr),
                    },
                    span,
                })
            }
            TokenKind::Amp => {
                let tok = self.advance();
                let mutable = self.eat(&TokenKind::Mut);
                let place = self.parse_unary()?;
                let span = tok.span.to(place.span);
                Ok(Expr {
                    kind: ExprKind::Ref {
                        mutable,
                        place: Box::new(place),
                    },
                    span,
                })
            }
            TokenKind::Star => {
                let tok = self.advance();
                let inner = self.parse_unary()?;
                let span = tok.span.to(inner.span);
                Ok(Expr {
                    kind: ExprKind::Deref(Box::new(inner)),
                    span,
                })
            }
            _ => self.parse_postfix(),
        }
    }

    /// `base[start:]` ends at `len(base)` (ADR 0188). The base is read twice,
    /// so it must be a place made of names, fields, indexes and literals; a
    /// call in it is an error that says to bind it or write the end.
    fn open_slice_end(&mut self, base: &Expr, at: Span) -> Expr {
        fn pure(e: &Expr) -> bool {
            match &e.kind {
                ExprKind::Name(_) | ExprKind::Int(_) | ExprKind::Error => true,
                ExprKind::Field { base, .. } => pure(base),
                ExprKind::Deref(b) => pure(b),
                ExprKind::Index { base, index } => pure(base) && pure(index),
                ExprKind::Unary { expr, .. } => pure(expr),
                ExprKind::Binary { lhs, rhs, .. } => pure(lhs) && pure(rhs),
                _ => false,
            }
        }
        let place = matches!(
            base.kind,
            ExprKind::Name(_)
                | ExprKind::Field { .. }
                | ExprKind::Index { .. }
                | ExprKind::Deref(_)
        );
        if !pure(base) {
            // A base that is not a place at all (`f()[1:]`) is reported when
            // the slice is checked; one error is enough.
            if !place {
                return Expr {
                    kind: ExprKind::Error,
                    span: at,
                };
            }
            self.diags.push(Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                at,
                "an open-ended slice `b[i:]` reads `b` twice, so `b` must be a variable, field or element; bind this value first, or write the end: `[i:len(...)]`",
            ));
            return Expr {
                kind: ExprKind::Error,
                span: at,
            };
        }
        Expr {
            kind: ExprKind::Call {
                module: None,
                name: "len".to_string(),
                name_span: at,
                type_args: Vec::new(),
                args: vec![base.clone()],
            },
            span: at,
        }
    }

    /// Postfix projections: `.field` and `[index]`, binding tighter than unary.
    fn parse_postfix(&mut self) -> PResult<Expr> {
        let mut e = self.parse_primary()?;
        loop {
            match self.peek_kind() {
                TokenKind::Dot => {
                    self.advance();
                    let (field, field_span) = self.expect_ident("for a field access")?;
                    let span = e.span.to(field_span);
                    if matches!(e.kind, ExprKind::Error) {
                        e.span = span;
                        continue;
                    }
                    e = Expr {
                        kind: ExprKind::Field {
                            base: Box::new(e),
                            field,
                            field_span,
                        },
                        span,
                    };
                }
                TokenKind::LBracket => {
                    let base_span = e.span;
                    let base_is_error = matches!(e.kind, ExprKind::Error);
                    self.advance();
                    let saved = self.restrict_struct;
                    self.restrict_struct = false;
                    // `base[:end]` starts at 0 (ADR 0188).
                    let first = if self.check(&TokenKind::Colon) {
                        Expr {
                            kind: ExprKind::Int(0),
                            span: self.peek().span,
                        }
                    } else {
                        self.parse_expr()?
                    };
                    // `base[start:end]` is a slice (ADR 0037); `base[index]` an
                    // element access.
                    let kind = if self.eat(&TokenKind::Colon) {
                        let end = if self.check(&TokenKind::RBracket) {
                            self.open_slice_end(&e, self.peek().span)
                        } else {
                            self.parse_expr()?
                        };
                        ExprKind::Slice {
                            base: Box::new(e),
                            start: Box::new(first),
                            end: Box::new(end),
                        }
                    } else {
                        ExprKind::Index {
                            base: Box::new(e),
                            index: Box::new(first),
                        }
                    };
                    self.restrict_struct = saved;
                    let close = self.expect(&TokenKind::RBracket, "to close an index or slice")?;
                    e = Expr {
                        kind: if base_is_error { ExprKind::Error } else { kind },
                        span: base_span.to(close.span),
                    };
                }
                TokenKind::Question => {
                    if self.at_ternary() {
                        self.skip_ternary(&mut e);
                        continue;
                    }
                    let q = self.advance();
                    let span = e.span.to(q.span);
                    if matches!(e.kind, ExprKind::Error) {
                        e.span = span;
                        continue;
                    }
                    e = Expr {
                        kind: ExprKind::Try {
                            expr: Box::new(e),
                            question_span: q.span,
                        },
                        span,
                    };
                }
                _ => break,
            }
        }
        Ok(e)
    }

    /// `c ? a : b` (C's conditional operator) at a `?`: the next token starts
    /// an operand on the same line, and a `:` follows before the expression
    /// ends (a line end, or a closing bracket or `,` at this depth).
    #[inline(never)]
    fn at_ternary(&self) -> bool {
        // No automatic `;` follows a `?`, so a line ending in one is
        // followed by the next statement: the operand and the `:` must be
        // on the `?`'s line (review of c7d7782). Unknown lines: never.
        let begins_line = |i: usize| self.line_starts.get(i).copied();
        if begins_line(self.pos + 1) != Some(false) {
            return false;
        }
        if !matches!(
            self.peek_nth(1),
            TokenKind::Int(_)
                | TokenKind::Float(_)
                | TokenKind::Str(_)
                | TokenKind::Ident(_)
                | TokenKind::True
                | TokenKind::False
                | TokenKind::LParen
                | TokenKind::Not
        ) {
            return false;
        }
        let mut depth = 0usize;
        let mut i = self.pos + 2;
        while let Some(t) = self.tokens.get(i) {
            if begins_line(i) != Some(false) {
                return false;
            }
            match t.kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace if depth == 0 => {
                    return false
                }
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => depth -= 1,
                TokenKind::Colon if depth == 0 => return true,
                TokenKind::Semi | TokenKind::Comma | TokenKind::Eof if depth == 0 => return false,
                TokenKind::Eof => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    /// One error for `c ? a : b`; the rest of the expression is skipped and
    /// it stands for an already reported error.
    /// `e` (the operand before `?`) becomes the error, in place: this is
    /// called from `parse_postfix`, which recursion goes through.
    #[inline(never)]
    fn skip_ternary(&mut self, e: &mut Expr) {
        let start = e.span;
        let q = self.peek().span;
        self.last_ternary = Some(q);
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                q,
                "Cave has no `? :` conditional operator; postfix `?` propagates a \
                 `std::Result` or `std::Option` error",
            )
            .with_note(
                "`if` is a statement: declare a `var` with one value and assign the \
                 other in an `if` (`var y = 2` then `if x > 3 { y = 1 }`)",
            ),
        );
        let mut depth = 0usize;
        let mut end = q;
        while !self.at_eof() {
            match self.peek_kind() {
                // `if c ? a : b {`: the `{` begins the body.
                TokenKind::LBrace if depth == 0 && self.restrict_struct => break,
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace if depth == 0 => break,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => depth -= 1,
                TokenKind::Semi | TokenKind::Comma if depth == 0 => break,
                _ => {}
            }
            end = self.advance().span;
        }
        *e = Expr {
            kind: ExprKind::Error,
            span: start.to(end),
        };
    }

    /// `(1, 2)`: Cave has no tuples. Out of line: `parse_primary` is on
    /// every recursive expression path.
    #[inline(never)]
    fn tuple_error(&mut self) {
        let at = self.peek().span;
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                at,
                "expected `)` to close a parenthesized expression, found `,`",
            )
            .with_note(TUPLE_NOTE),
        );
    }

    /// `f"x = {x}"` (Python, C#'s `$"..."` has no identifier): an `f`
    /// written directly before a string literal, with no space.
    #[inline(never)]
    fn at_prefixed_string(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Ident(n) if n == "f" || n == "F")
            && matches!(self.peek_nth(1), TokenKind::Str(_))
            && self.tokens[self.pos + 1].span.start == self.peek().span.end
    }

    /// One error for an interpolated string; the literal is consumed.
    #[inline(never)]
    fn prefixed_string(&mut self) -> PResult<Expr> {
        let span = self.peek().span.to(self.tokens[self.pos + 1].span);
        self.advance();
        self.advance();
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                span,
                "Cave has no string interpolation (`f\"...\"`)",
            )
            .with_note(
                "build the text in a `bytes` buffer: `std::append_str(&mut buf, \"x = \")`, \
                 then `std::append_i64_decimal(&mut buf, x as i64)`, and `print(&buf)`",
            ),
        );
        Ok(Expr {
            kind: ExprKind::Error,
            span,
        })
    }

    fn parse_primary(&mut self) -> PResult<Expr> {
        if self.at_prefixed_string() {
            return self.prefixed_string();
        }
        let tok = self.peek().clone();
        match &tok.kind {
            TokenKind::Int(v) => {
                self.advance();
                if *v > i128::from(i64::MAX) {
                    self.oversized_literals.push(tok.span);
                }
                Ok(Expr {
                    kind: ExprKind::Int(*v),
                    span: tok.span,
                })
            }
            TokenKind::Float(bits) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Float(*bits),
                    span: tok.span,
                })
            }
            TokenKind::Str(bytes) => {
                let bytes = bytes.clone();
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Str(bytes),
                    span: tok.span,
                })
            }
            TokenKind::True => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Bool(true),
                    span: tok.span,
                })
            }
            TokenKind::False => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Bool(false),
                    span: tok.span,
                })
            }
            TokenKind::LBracket => self.parse_array_lit(tok.span),
            TokenKind::Ident(name) => {
                self.advance();
                // A qualified reference `module::item` (ADR 0017). `module` is
                // the leading identifier; the item follows `::`. A `::<` instead
                // is a turbofish on the unqualified name (ADR 0019).
                let turbofish_here =
                    self.check(&TokenKind::ColonColon) && matches!(self.peek_nth(1), TokenKind::Lt);
                let (module, name, name_span) =
                    if self.check(&TokenKind::ColonColon) && !turbofish_here {
                        self.advance();
                        let (item, item_span) = self.expect_ident("after `::`")?;
                        (Some(name.clone()), item, item_span)
                    } else {
                        (None, name.clone(), tok.span)
                    };
                // `m::E::V` (another module's enum variant): a path has at most
                // two parts. Consume the rest (and any payload) into one
                // `LongPath`, which the linker reports once (ADR 0132).
                if let Some(m) = &module {
                    if self.check(&TokenKind::ColonColon)
                        && matches!(self.peek_nth(1), TokenKind::Ident(_))
                    {
                        let mut segs = vec![m.clone(), name.clone()];
                        let mut end = name_span;
                        while self.check(&TokenKind::ColonColon)
                            && matches!(self.peek_nth(1), TokenKind::Ident(_))
                        {
                            self.advance();
                            let (seg, seg_span) = self.expect_ident("after `::`")?;
                            segs.push(seg);
                            end = seg_span;
                        }
                        // Reported by the linker, which can tell whether
                        // `a::b` is an enum with variant `c` (review AJ1).
                        let mut span = tok.span.to(end);
                        let mut args = None;
                        if self.check(&TokenKind::LParen) {
                            let last = segs.last().cloned().unwrap_or_default();
                            let call = self.parse_call(None, last, end, Vec::new())?;
                            span = span.to(call.span);
                            if let ExprKind::Call { args: a, .. } = call.kind {
                                args = Some(a);
                            }
                        }
                        return Ok(Expr {
                            kind: ExprKind::LongPath { segs, args },
                            span,
                        });
                    }
                }
                // Optional turbofish type arguments before a call's `(`:
                // `f::<T>(...)` or `m::f::<T>(...)`.
                let type_args = if self.check(&TokenKind::ColonColon)
                    && matches!(self.peek_nth(1), TokenKind::Lt)
                {
                    self.advance(); // `::`
                    self.parse_type_args()?.0
                } else {
                    Vec::new()
                };
                if self.check(&TokenKind::LParen) {
                    self.parse_call(module, name, name_span, type_args)
                } else if !type_args.is_empty() {
                    self.diags.push(Diagnostic::error(
                        codes::UNEXPECTED_TOKEN,
                        name_span,
                        "type arguments `::<...>` are only allowed on a function call",
                    ));
                    Err(())
                } else if self.check(&TokenKind::LBrace) && !self.restrict_struct {
                    self.parse_struct_lit(module, name, name_span)
                } else if let Some(m) = module {
                    // A bare qualified reference `m::name` — the linker resolves
                    // it (e.g. a no-payload enum variant `Shape::Unit`).
                    Ok(Expr {
                        kind: ExprKind::Path {
                            qualifier: m,
                            name,
                            name_span,
                        },
                        span: name_span,
                    })
                } else {
                    Ok(Expr {
                        kind: ExprKind::Name(name),
                        span: name_span,
                    })
                }
            }
            TokenKind::LParen => {
                self.advance();
                let saved = self.restrict_struct;
                self.restrict_struct = false;
                let mut inner = self.parse_expr()?;
                self.restrict_struct = saved;
                if self.check(&TokenKind::Comma) {
                    // `(1, 2)`: a tuple.
                    self.tuple_error();
                    return Err(());
                }
                let close =
                    self.expect(&TokenKind::RParen, "to close a parenthesized expression")?;
                inner.span = tok.span.to(close.span);
                Ok(inner)
            }
            _ => self.unexpected_primary(&tok),
        }
    }

    // Keep diagnostic formatting out of the recursive expression parser's
    // stack frame, including in debug builds.
    #[inline(never)]
    fn unexpected_primary(&mut self, tok: &Token) -> PResult<Expr> {
        if self.statement_keyword_as_value() {
            return Ok(self.statement_keyword_as_expression());
        }
        let mut d = Diagnostic::error(
            codes::UNEXPECTED_TOKEN,
            tok.span,
            format!("expected an expression, found {}", found_desc(tok)),
        );
        if let Some(n) = self.leading_operator_note(self.pos) {
            d = d.with_note(n);
        } else if tok.kind == TokenKind::Else
            && self.pos >= 2
            && self.is_auto_semi(self.pos - 1)
            && self.open_if_close == Some(self.pos - 2)
        {
            // `}` then `else` on the next line (journey 8, 2026-12-11).
            // The label marks the `}`; the CLI joins the two when only
            // whitespace lies between them (journey 15).
            d = d
                .with_label(
                    self.tokens[self.pos - 2].span,
                    "this `}` closes the `if` block",
                )
                .with_note(
                    "a line break after `}` ends the statement, so an `else` must be on the \
                 same line as the `}` that closes its `if` block: `} else {` or \
                 `} else if ... {`",
                );
        }
        self.diags.push(d);
        Err(())
    }

    fn parse_array_lit(&mut self, open_span: Span) -> PResult<Expr> {
        self.expect(&TokenKind::LBracket, "to begin an array literal")?;
        let saved = self.restrict_struct;
        self.restrict_struct = false;
        let result = self.parse_array_body(open_span);
        self.restrict_struct = saved;
        result
    }

    #[inline(never)]
    fn empty_array_literal(&mut self, span: Span) {
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                span,
                "empty array literals are not supported; arrays must have at least one element",
            )
            .with_note(
                "for an empty sequence that grows, write `var v: [i32] = seq_new()` \
                 (with the element type) and add elements with `push(v, x)`",
            ),
        );
    }

    fn parse_array_body(&mut self, open_span: Span) -> PResult<Expr> {
        if self.check(&TokenKind::RBracket) {
            let close = self.advance();
            self.empty_array_literal(open_span.to(close.span));
            return Err(());
        }
        let first = self.parse_expr()?;
        if self.eat(&TokenKind::Semi) {
            let (len, len_span, len_name) = self.expect_len_or_const("for the array length")?;
            let close = self.expect(&TokenKind::RBracket, "to close the array literal")?;
            Ok(Expr {
                kind: ExprKind::ArrayRepeat {
                    value: Box::new(first),
                    len,
                    len_span,
                    len_name,
                },
                span: open_span.to(close.span),
            })
        } else {
            let mut elems = vec![first];
            while self.eat(&TokenKind::Comma) {
                if self.check(&TokenKind::RBracket) {
                    break;
                }
                elems.push(self.parse_expr()?);
            }
            let close = self.expect(&TokenKind::RBracket, "to close the array literal")?;
            Ok(Expr {
                kind: ExprKind::ArrayLit(elems),
                span: open_span.to(close.span),
            })
        }
    }

    #[inline(never)]
    fn positional_struct_lit(&mut self, name: &str, name_span: Span, open: Span) -> Expr {
        let at = self.peek().clone();
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                at.span,
                format!(
                    "expected a field name in the `{name}` literal, found {}",
                    found_desc(&at)
                ),
            )
            .with_note(format!(
                "a struct literal names each field: `{name} {{ x: 1, y: 2 }}`"
            )),
        );
        let mut depth = 1usize;
        let mut end = open;
        while !self.at_eof() {
            // An unclosed literal: stop before the next item or statement
            // (Cave has no block expressions, so none is inside a literal),
            // so it and the enclosing block's `}` are not swallowed (review
            // of f446bb9).
            if matches!(
                self.peek_kind(),
                TokenKind::Return
                    | TokenKind::Let
                    | TokenKind::Var
                    | TokenKind::If
                    | TokenKind::While
                    | TokenKind::Match
                    | TokenKind::Fn
                    | TokenKind::Struct
                    | TokenKind::Enum
                    | TokenKind::Use
                    | TokenKind::Pub
                    | TokenKind::Extern
            ) {
                break;
            }
            // A `}` followed by an item or the end of the file closes the
            // enclosing function, not this literal.
            if depth == 1 && matches!(self.peek_kind(), TokenKind::RBrace) {
                let after = match self.peek_nth(1) {
                    TokenKind::Semi => self.peek_nth(2),
                    k => k,
                };
                if matches!(
                    after,
                    TokenKind::Fn
                        | TokenKind::Struct
                        | TokenKind::Enum
                        | TokenKind::Use
                        | TokenKind::Pub
                        | TokenKind::Extern
                        | TokenKind::Eof
                ) {
                    break;
                }
            }
            let t = self.advance();
            end = t.span;
            match t.kind {
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
        Expr {
            kind: ExprKind::Error,
            span: name_span.to(end),
        }
    }

    fn parse_struct_lit(
        &mut self,
        module: Option<String>,
        name: String,
        name_span: Span,
    ) -> PResult<Expr> {
        let open = self.expect(&TokenKind::LBrace, "to begin a struct literal")?;
        // `P { 1, 2 }` (positional, as in C or Go): one error, then the
        // literal is skipped whole and stands for an already-reported error.
        // A name keeps the field path (`S { x true }` is "expected `:`").
        if !matches!(
            self.peek_kind(),
            TokenKind::RBrace | TokenKind::Ident(_) | TokenKind::Semi
        ) {
            return Ok(self.positional_struct_lit(&name, name_span, open.span));
        }
        let saved = self.restrict_struct;
        self.restrict_struct = false;
        let mut fields = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            let (fname, fname_span) = self.expect_ident("for a field name")?;
            self.expect(&TokenKind::Colon, "after a field name in a struct literal")?;
            let value = self.parse_expr()?;
            fields.push(FieldInit {
                name: fname,
                name_span: fname_span,
                value,
            });
            if !self.eat(&TokenKind::Comma) && !self.comma_at_line_end("field", true, false) {
                break;
            }
        }
        self.restrict_struct = saved;
        let close = self.expect(&TokenKind::RBrace, "to close the struct literal")?;
        Ok(Expr {
            kind: ExprKind::StructLit {
                module,
                name,
                name_span,
                fields,
            },
            span: name_span.to(close.span),
        })
    }

    fn parse_call(
        &mut self,
        module: Option<String>,
        name: String,
        name_span: Span,
        type_args: Vec<TypeExpr>,
    ) -> PResult<Expr> {
        self.expect(&TokenKind::LParen, "to begin an argument list")?;
        let saved = self.restrict_struct;
        self.restrict_struct = false;
        let mut args = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                args.push(self.parse_expr()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                if self.check(&TokenKind::RParen) {
                    break;
                }
            }
        }
        self.restrict_struct = saved;
        let close = self.expect(&TokenKind::RParen, "to close the argument list")?;
        Ok(Expr {
            kind: ExprKind::Call {
                module,
                name,
                name_span,
                type_args,
                args,
            },
            span: name_span.to(close.span),
        })
    }
}

/// `e` stands for an already reported error (out of line: see `parse_or`).
#[inline(never)]
fn set_error(e: &mut Expr) {
    e.kind = ExprKind::Error;
}

fn binary(op: BinaryOp, lhs: Expr, rhs: Expr) -> Expr {
    let span = lhs.span.to(rhs.span);
    Expr {
        kind: ExprKind::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        },
        span,
    }
}

fn cmp_op(kind: &TokenKind) -> Option<BinaryOp> {
    Some(match kind {
        TokenKind::EqEq => BinaryOp::Eq,
        TokenKind::NotEq => BinaryOp::Ne,
        TokenKind::Lt => BinaryOp::Lt,
        TokenKind::Le => BinaryOp::Le,
        TokenKind::Gt => BinaryOp::Gt,
        TokenKind::Ge => BinaryOp::Ge,
        _ => return None,
    })
}

fn assign_op(kind: &TokenKind) -> Option<AssignOp> {
    Some(match kind {
        TokenKind::Eq => AssignOp::Assign,
        TokenKind::PlusEq => AssignOp::Add,
        TokenKind::MinusEq => AssignOp::Sub,
        TokenKind::StarEq => AssignOp::Mul,
        TokenKind::SlashEq => AssignOp::Div,
        TokenKind::PercentEq => AssignOp::Rem,
        TokenKind::AmpEq => AssignOp::BitAnd,
        TokenKind::PipeEq => AssignOp::BitOr,
        TokenKind::CaretEq => AssignOp::BitXor,
        _ => return None,
    })
}

/// E0101 at a word other languages begin a file or import with.
fn foreign_item_word_note(d: Diagnostic, kind: &TokenKind) -> Diagnostic {
    let TokenKind::Ident(word) = kind else {
        return d;
    };
    match word.as_str() {
        "import" | "from" | "require" | "using" => d.with_note(
            "Cave imports one item per `use`: `use module::name` (for example \
             `use std::Option`)",
        ),
        // `#include <stdio.h>`: C functions are declared with `extern`.
        "include" => d.with_note(
            "Cave has no `#include`: a Cave module is imported with `use module::name`, \
             and a C function is declared with an `extern \"C\" fn` item",
        ),
        "func" | "def" | "function" | "fun" => {
            d.with_note("Cave declares a function with `fn`: `fn name(x: i32) -> i32 { ... }`")
        }
        "class" => d.with_note(
            "Cave has no classes: declare the data with `struct`, and functions with `fn` \
             that take it as a parameter (Cave has no methods)",
        ),
        "package" | "module" | "namespace" => d.with_note(
            "Cave has no package or module declaration: each file is a module, named after \
             the file",
        ),
        _ => d,
    }
}

/// How a diagnostic names the token it found: an automatic terminator (the
/// zero-width `;` the lexer inserts at a terminating newline) is "the end of
/// the line", since the source has no `;` there (STARTTLS evaluation probe,
/// 2026-12-09: `use net` alone said "found `;`").
fn found_desc(tok: &Token) -> String {
    if tok.kind == TokenKind::Semi && tok.span.start == tok.span.end {
        "the end of the line".into()
    } else {
        tok.kind.describe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;

    fn parse(src: &str) -> (Module, Diagnostics) {
        let mut diags = Diagnostics::new();
        let tokens = Lexer::new(src, &mut diags).tokenize();
        let module = Parser::new(tokens, &mut diags).parse_module();
        (module, diags)
    }

    #[test]
    fn parses_minimal_main() {
        let (m, d) = parse("fn main() -> i32 { return 0 }");
        assert!(!d.has_errors());
        assert_eq!(m.functions.len(), 1);
        assert_eq!(m.functions[0].name, "main");
    }

    #[test]
    fn parses_extern_c_declaration() {
        let (m, d) = parse(
            "extern \"C\" fn fixture_add(a: i32, b: i32) -> i32\n\
             extern \"C\" fn side_effect(fd: i32)\n\
             fn main() -> i32 { return fixture_add(1, 2) }",
        );
        assert!(
            !d.has_errors(),
            "{}",
            d.render_all(&cave_diagnostics::SourceMap::new("t", ""))
        );
        assert_eq!(m.externs.len(), 2);
        assert_eq!(m.externs[0].abi, "C");
        assert_eq!(m.externs[0].name, "fixture_add");
        assert_eq!(m.externs[0].symbol, "fixture_add");
        assert_eq!(m.externs[0].params.len(), 2);
        assert!(m.externs[0].ret.is_some());
        // A declaration with no return type parses with `ret == None`.
        assert_eq!(m.externs[1].name, "side_effect");
        assert!(m.externs[1].ret.is_none());
    }

    #[test]
    fn parses_extern_link_name_clause() {
        // The optional `= "symbol"` clause (ADR 0026) sets the link symbol while
        // leaving the Cave-visible name alone.
        let (m, d) = parse(
            "pub extern \"C\" fn read(fd: i32) -> i64 = \"cave_fs_read\"\n\
             fn main() -> i32 { return 0 }",
        );
        assert!(
            !d.has_errors(),
            "{}",
            d.render_all(&cave_diagnostics::SourceMap::new("t", ""))
        );
        assert_eq!(m.externs.len(), 1);
        assert_eq!(m.externs[0].name, "read");
        assert_eq!(m.externs[0].symbol, "cave_fs_read");
        assert!(m.externs[0].is_pub);
    }

    #[test]
    fn extern_link_name_requires_a_string() {
        let (_, d) = parse(
            "extern \"C\" fn read(fd: i32) -> i64 = 3\n\
             fn main() -> i32 { return 0 }",
        );
        assert!(d.has_errors());
    }

    #[test]
    fn parses_struct_decl_and_literal() {
        let (m, d) = parse(
            "struct Point { x: i32, y: i32 }
             fn main() -> i32 { let p = Point { x: 1, y: 2 }\n return p.x }",
        );
        assert!(!d.has_errors());
        assert_eq!(m.structs.len(), 1);
        assert_eq!(m.structs[0].fields.len(), 2);
    }

    #[test]
    fn parses_array_type_literal_and_index() {
        let (m, d) = parse("fn main() -> i32 { let a: [i32; 3] = [1, 2, 3]\n return a[0] }");
        assert!(
            !d.has_errors(),
            "{}",
            d.render_all(&cave_diagnostics::SourceMap::new("t", ""))
        );
        assert_eq!(m.functions.len(), 1);
    }

    #[test]
    fn array_repeat_parses() {
        let (_m, d) = parse("fn main() -> i32 { let a = [0; 8]\n return a[1] }");
        assert!(!d.has_errors());
    }

    #[test]
    fn place_assignment_parses() {
        let (m, d) = parse(
            "struct P { x: i32 }
             fn main() -> i32 { var p = P { x: 0 }\n p.x = 5\n return p.x }",
        );
        assert!(!d.has_errors());
        assert!(matches!(
            m.functions[0].body.stmts[1].kind,
            StmtKind::Assign { .. }
        ));
    }

    #[test]
    fn condition_does_not_eat_block_as_struct_lit() {
        // `if p { ... }` must treat `{` as the block, not a struct literal.
        let (m, d) = parse(
            "struct P { x: i32 }
             fn main() -> i32 { let p = true\n if p { return 1 }\n return 0 }",
        );
        assert!(!d.has_errors());
        assert!(matches!(
            m.functions[0].body.stmts[1].kind,
            StmtKind::If { .. }
        ));
    }

    #[test]
    fn precedence_is_correct() {
        let (m, d) = parse("fn f() -> i32 { return 1 + 2 * 3 }");
        assert!(!d.has_errors());
        let StmtKind::Return { value: Some(e) } = &m.functions[0].body.stmts[0].kind else {
            panic!("expected return");
        };
        let ExprKind::Binary { op, rhs, .. } = &e.kind else {
            panic!("expected binary");
        };
        assert_eq!(*op, BinaryOp::Add);
        assert!(matches!(
            &rhs.kind,
            ExprKind::Binary {
                op: BinaryOp::Mul,
                ..
            }
        ));
    }

    #[test]
    fn cast_binds_looser_than_unary_tighter_than_mul() {
        // `-x as i64` parses as `(-x) as i64`: the cast's operand is the unary.
        let (m, d) = parse("fn f() -> i32 { let x = 1\n return -x as i64 }");
        assert!(!d.has_errors());
        let StmtKind::Return { value: Some(e) } = &m.functions[0].body.stmts[1].kind else {
            panic!("expected return");
        };
        let ExprKind::Cast { expr, .. } = &e.kind else {
            panic!("expected a cast at the top, got {:?}", e.kind);
        };
        assert!(
            matches!(
                &expr.kind,
                ExprKind::Unary {
                    op: UnaryOp::Neg,
                    ..
                }
            ),
            "cast operand should be the unary `-x`"
        );

        // `a + b as i64` parses as `a + (b as i64)`: the cast is the rhs of `+`.
        let (m, d) = parse("fn f() -> i32 { let a = 1\n let b = 2\n return a + b as i64 }");
        assert!(!d.has_errors());
        let StmtKind::Return { value: Some(e) } = &m.functions[0].body.stmts[2].kind else {
            panic!("expected return");
        };
        let ExprKind::Binary {
            op: BinaryOp::Add,
            rhs,
            ..
        } = &e.kind
        else {
            panic!("expected `+` at the top, got {:?}", e.kind);
        };
        assert!(
            matches!(&rhs.kind, ExprKind::Cast { .. }),
            "the `+` right operand should be a cast"
        );
    }

    #[test]
    fn cast_chains_left_associative() {
        let (m, d) = parse("fn f() -> i32 { let x = 1\n return x as i64 as u8 }");
        assert!(!d.has_errors());
        let StmtKind::Return { value: Some(e) } = &m.functions[0].body.stmts[1].kind else {
            panic!("expected return");
        };
        // Outer cast is `... as u8`; its operand is the inner `x as i64`.
        let ExprKind::Cast { expr, ty } = &e.kind else {
            panic!("expected a cast");
        };
        assert!(matches!(&ty.kind, TypeExprKind::Name(n) if n == "u8"));
        assert!(
            matches!(&expr.kind, ExprKind::Cast { .. }),
            "outer cast's operand should be the inner cast"
        );
    }

    #[test]
    fn missing_brace_recovers_without_hang() {
        let (_m, d) = parse("fn f() -> i32 { return 0 ");
        assert!(d.has_errors());
    }

    #[test]
    fn nth_lookahead_is_bounded() {
        // Regression: ensure nth_kind never panics at end of input.
        let (_m, _d) = parse("fn");
    }
}
