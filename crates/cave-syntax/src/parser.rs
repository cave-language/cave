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

pub struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    diags: &'a mut Diagnostics,
    /// When true, a `{` after a bare name begins a block, not a struct literal.
    restrict_struct: bool,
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
            line_starts: Vec::new(),
            in_used_as_name,
            open_if_close: None,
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
                _ => {
                    let tok = self.peek().clone();
                    self.diags.push(Diagnostic::error(
                        codes::EXPECTED_ITEM,
                        tok.span,
                        format!(
                            "expected an item (`fn`, `extern`, `struct`, `use`, or `pub`), found {}",
                            found_desc(&tok)
                        ),
                    ));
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
        module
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

    /// Parse a non-negative integer literal as a length (for array types and
    /// repeat expressions).
    fn expect_len(&mut self, context: &str) -> PResult<(u64, Span)> {
        let tok = self.peek().clone();
        if let TokenKind::Int(v) = tok.kind {
            self.advance();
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
        let (item, item_span) = self.expect_ident("for the imported item name")?;
        Ok(UseDecl {
            module,
            item,
            span: kw.span.to(item_span),
        })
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
            if !self.eat(&TokenKind::Comma) {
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
            if !self.eat(&TokenKind::Comma) {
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
                    let (len, _) = self.expect_len("for the array length")?;
                    let close = self.expect(&TokenKind::RBracket, "to close the array type")?;
                    Ok(TypeExpr {
                        kind: TypeExprKind::Array(Box::new(elem), len),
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

    /// The foreign statement forms `x++` and `x := e` (ADR 0094). Kept out of
    /// line: `parse_stmt` is on the recursion path of every nested block, and
    /// these diagnostics' locals would otherwise enlarge each of its frames.
    #[inline(never)]
    fn at_foreign_stmt(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Ident(_))
            && ((matches!(self.peek_nth(1), TokenKind::Plus)
                && matches!(self.peek_nth(2), TokenKind::Plus)
                && self.tokens[self.pos + 1].span.end == self.tokens[self.pos + 2].span.start)
                || (matches!(self.peek_nth(1), TokenKind::Colon)
                    && matches!(self.peek_nth(2), TokenKind::Eq)))
    }

    #[inline(never)]
    fn parse_foreign_stmt(&mut self) -> PResult<Stmt> {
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
        let (name, name_span) = self.expect_ident("for the binding name")?;
        let ty = if self.eat(&TokenKind::Colon) {
            Some(self.parse_type()?)
        } else {
            None
        };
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
            let (mut variant, mut variant_span) = self.expect_ident("for a variant pattern")?;
            // `Option::Some(v) =>`: a pattern names the variant alone. Report
            // it once, then parse the rest of the arm from the last segment
            // so the arms that follow are not lost (A2 evaluation, 2026-12).
            if self.check(&TokenKind::ColonColon) {
                let start = variant_span;
                let mut path = variant.clone();
                while self.eat(&TokenKind::ColonColon) {
                    let (seg, seg_span) = self.expect_ident("after `::` in a pattern")?;
                    path = format!("{path}::{seg}");
                    variant = seg;
                    variant_span = seg_span;
                }
                self.diags.push(
                    Diagnostic::error(
                        codes::UNEXPECTED_TOKEN,
                        start.to(variant_span),
                        format!("a match pattern names the variant alone, found `{path}`"),
                    )
                    .with_note(format!("write `{variant}` here, without the enum's name")),
                );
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
                                    && (self.check(&TokenKind::Comma)
                                        || self.check(&TokenKind::RParen))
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
            self.expect(&TokenKind::FatArrow, "after a match pattern")?;
            let mut body = self.parse_block()?;
            let recovered = !nested.is_empty();
            if recovered {
                // The body names the nested pattern's bindings, which do not
                // exist; checking it would only repeat the error above.
                body.stmts.clear();
            }
            arms.push(MatchArm {
                variant,
                variant_span,
                binders,
                body,
                recovered,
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
        if start.is_ok() && self.check(&TokenKind::DotDot) {
            self.advance();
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
        if start.is_ok() {
            let brace_next_line =
                self.check(&TokenKind::Semi) && matches!(self.peek_nth(1), TokenKind::LBrace);
            if (self.check(&TokenKind::LBrace) || brace_next_line) && self.at_each_body() {
                each = true;
            } else if self.check(&TokenKind::DotDot) {
                let dots = self.advance();
                if self.check(&TokenKind::Eq) && self.peek().span.start == dots.span.end {
                    let eq = self.advance();
                    self.diags.push(
                        Diagnostic::error(
                            codes::UNEXPECTED_TOKEN,
                            dots.span.to(eq.span),
                            "Cave has no inclusive range `..=`",
                        )
                        .with_note(
                            "a range `a..b` excludes `b`; for `a` through `n`, write `a..n + 1`",
                        ),
                    );
                }
                end = Some(self.parse_expr());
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
            },
            span,
        })
    }

    /// Parse a condition expression with struct literals restricted at top level.
    fn parse_condition(&mut self) -> PResult<Expr> {
        self.restrict_struct = true;
        let e = self.parse_expr();
        self.restrict_struct = false;
        e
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
        Ok(lhs)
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

    fn parse_primary(&mut self) -> PResult<Expr> {
        let tok = self.peek().clone();
        match &tok.kind {
            TokenKind::Int(v) => {
                self.advance();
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
                let close =
                    self.expect(&TokenKind::RParen, "to close a parenthesized expression")?;
                inner.span = tok.span.to(close.span);
                Ok(inner)
            }
            _ => {
                let mut d = Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    tok.span,
                    format!("expected an expression, found {}", found_desc(&tok)),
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
        }
    }

    fn parse_array_lit(&mut self, open_span: Span) -> PResult<Expr> {
        self.expect(&TokenKind::LBracket, "to begin an array literal")?;
        let saved = self.restrict_struct;
        self.restrict_struct = false;
        let result = self.parse_array_body(open_span);
        self.restrict_struct = saved;
        result
    }

    fn parse_array_body(&mut self, open_span: Span) -> PResult<Expr> {
        if self.check(&TokenKind::RBracket) {
            let close = self.advance();
            self.diags.push(Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                open_span.to(close.span),
                "empty array literals are not supported; arrays must have at least one element",
            ));
            return Err(());
        }
        let first = self.parse_expr()?;
        if self.eat(&TokenKind::Semi) {
            let (len, len_span) = self.expect_len("for the array length")?;
            let close = self.expect(&TokenKind::RBracket, "to close the array literal")?;
            Ok(Expr {
                kind: ExprKind::ArrayRepeat {
                    value: Box::new(first),
                    len,
                    len_span,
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

    fn parse_struct_lit(
        &mut self,
        module: Option<String>,
        name: String,
        name_span: Span,
    ) -> PResult<Expr> {
        self.expect(&TokenKind::LBrace, "to begin a struct literal")?;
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
            if !self.eat(&TokenKind::Comma) {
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
