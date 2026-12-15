//! A span-aware lexer for the Cave M1 subset.
//!
//! The lexer operates on bytes but tracks UTF-8 so that identifiers remain
//! ASCII-only for now (a deliberate, documented restriction) while byte
//! offsets stay valid for the [`SourceMap`](cave_diagnostics::SourceMap).
//! It never panics on malformed input: unexpected characters produce an
//! `E0001` diagnostic and are skipped so lexing can continue.

use crate::token::{Token, TokenKind};
use cave_diagnostics::{codes, Diagnostic, Diagnostics, Span};

pub struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    /// Global base offset added to every emitted span, so multi-file programs
    /// (ADR 0017) share one offset space over the concatenated sources.
    base: usize,
    diags: &'a mut Diagnostics,
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a str, diags: &'a mut Diagnostics) -> Lexer<'a> {
        Lexer::with_base(src, 0, diags)
    }

    pub fn with_base(src: &'a str, base: usize, diags: &'a mut Diagnostics) -> Lexer<'a> {
        Lexer {
            src: src.as_bytes(),
            pos: 0,
            base,
            diags,
        }
    }

    /// Tokenize the whole input, always terminating with an `Eof` token.
    ///
    /// Automatic statement termination: a newline between a token that can end
    /// a statement and the next token inserts an implicit `Semi`, except inside
    /// `(` / `[` (so multi-line argument lists and expressions are unaffected).
    /// This makes statements newline-terminated without requiring semicolons,
    /// and lets a statement begin with a prefix operator (`*r = v`, `-x`, `&p`)
    /// without being absorbed into the previous line.
    pub fn tokenize(mut self) -> Vec<Token> {
        let mut tokens = Vec::new();
        let mut depth: i32 = 0;
        let mut prev_can_end = false;
        let mut pending_newline = false;
        loop {
            pending_newline |= self.skip_trivia();
            let start = self.pos;
            let tok = match self.lex_one(start) {
                Some(t) => t,
                None => continue, // unexpected char recovered; keep pending_newline
            };
            let is_eof = tok.kind == TokenKind::Eof;
            if pending_newline && prev_can_end && depth == 0 && !is_eof {
                tokens.push(Token {
                    kind: TokenKind::Semi,
                    span: Span::point(tok.span.start),
                });
            }
            pending_newline = false;
            match tok.kind {
                TokenKind::LParen | TokenKind::LBracket => depth += 1,
                TokenKind::RParen | TokenKind::RBracket => depth = (depth - 1).max(0),
                _ => {}
            }
            prev_can_end = can_end_statement(&tok.kind);
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        tokens
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn peek2(&self) -> Option<u8> {
        self.src.get(self.pos + 1).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.src.get(self.pos).copied();
        if b.is_some() {
            self.pos += 1;
        }
        b
    }

    fn span(&self, start: usize) -> Span {
        Span::new((self.base + start) as u32, (self.base + self.pos) as u32)
    }

    /// Lex a single token at `start` (trivia already skipped), or `None` when a
    /// recovered error (unexpected char) was consumed and the caller should
    /// retry.
    fn lex_one(&mut self, start: usize) -> Option<Token> {
        let b = match self.peek() {
            None => {
                return Some(Token {
                    kind: TokenKind::Eof,
                    span: Span::point((self.base + start) as u32),
                })
            }
            Some(b) => b,
        };

        // Identifiers and keywords.
        if is_ident_start(b) {
            while self.peek().map(is_ident_continue).unwrap_or(false) {
                self.bump();
            }
            let text = std::str::from_utf8(&self.src[start..self.pos]).unwrap_or("");
            let kind = keyword(text).unwrap_or_else(|| TokenKind::Ident(text.to_string()));
            return Some(Token {
                kind,
                span: self.span(start),
            });
        }

        // Integer literals: decimal, or `0x`/`0b`/`0o` (ADR 0235), with
        // optional `_` separators.
        if b.is_ascii_digit() {
            return Some(self.lex_number(start));
        }

        // String literals.
        if b == b'"' {
            return Some(self.lex_string(start));
        }

        // Character literals: one byte, as an integer literal (ADR 0174).
        if b == b'\'' {
            return Some(self.lex_char(start));
        }

        // Operators and punctuation.
        if let Some(tok) = self.lex_symbol(start) {
            return Some(tok);
        }

        // Unknown character: report it and skip it. A non-ASCII character is
        // skipped whole (its UTF-8 continuation bytes too), so the error
        // names the character and its span never ends inside it (review R:
        // `let a = é` panicked while locating a mid-character span).
        self.bump();
        if b >= 0x80 {
            while self.peek().is_some_and(|c| (0x80..0xC0).contains(&c)) {
                self.bump();
            }
        }
        let ch = std::str::from_utf8(&self.src[start..self.pos])
            .map(|s| s.to_string())
            .unwrap_or_else(|_| format!("0x{b:02x}"));
        let d = Diagnostic::error(
            codes::UNEXPECTED_CHAR,
            self.span(start),
            format!("unexpected character `{ch}`"),
        );
        self.diags.push(d);
        None
    }

    /// Lex a `'c'` character literal (ADR 0174): one ASCII character or one
    /// escape, whose byte value becomes an integer literal token, so it takes
    /// its type from context like `97` would (`u8` against a byte). A
    /// non-ASCII character, an empty or multi-character literal, or a
    /// missing closing quote is `E0008`; the token is still an integer, so
    /// parsing continues.
    fn lex_char(&mut self, start: usize) -> Token {
        self.bump(); // opening quote
        let mut problem: Option<&'static str> = None;
        let value: u8 = match self.peek() {
            None | Some(b'\n') => {
                problem = Some("unterminated character literal");
                0
            }
            Some(b'\'') => {
                problem = Some("empty character literal: it must hold one character");
                0
            }
            Some(b'\\') => {
                self.bump();
                match self.bump() {
                    Some(b'n') => b'\n',
                    Some(b't') => b'\t',
                    Some(b'r') => b'\r',
                    Some(b'0') => 0,
                    Some(b'\\') => b'\\',
                    Some(b'\'') => b'\'',
                    Some(b'"') => b'"',
                    Some(b'x') => {
                        let hi = self.bump().and_then(hex_val);
                        let lo = self.bump().and_then(hex_val);
                        match (hi, lo) {
                            (Some(h), Some(l)) => (h << 4) | l,
                            _ => {
                                problem = Some("`\\x` must be followed by two hex digits");
                                0
                            }
                        }
                    }
                    _ => {
                        problem = Some(
                            "unknown escape in a character literal (supported: \\n \\t \\r \\0 \\\\ \\' \\\" \\xHH)",
                        );
                        0
                    }
                }
            }
            Some(c) if c.is_ascii() => {
                self.bump();
                c
            }
            Some(_) => {
                // Consume the whole UTF-8 character.
                self.bump();
                while self.peek().is_some_and(|b| b & 0xC0 == 0x80) {
                    self.bump();
                }
                problem = Some(
                    "a character literal holds one ASCII byte; for a non-ASCII character, use a string literal \"...\" (UTF-8 bytes)",
                );
                0
            }
        };
        if self.peek() == Some(b'\'') {
            self.bump();
        } else if problem.is_none() && matches!(self.peek(), None | Some(b'\n' | b'\r')) {
            // `'a` at the end of a line: the closing quote is missing (review
            // of f6aca65).
            problem = Some("unterminated character literal: add the closing `'`");
        } else if problem.is_none() {
            problem = Some(
                "a character literal holds exactly one character; for text, use a string literal \"...\"",
            );
            // Skip to a closing quote on this line, if there is one.
            let rest = &self.src[self.pos..];
            let line_end = rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
            if let Some(q) = rest[..line_end].iter().position(|&b| b == b'\'') {
                for _ in 0..=q {
                    self.bump();
                }
            }
        }
        if let Some(msg) = problem {
            self.diags.push(Diagnostic::error(
                codes::BAD_CHAR_LITERAL,
                self.span(start),
                msg,
            ));
        }
        Token {
            kind: TokenKind::Int(i128::from(value)),
            span: self.span(start),
        }
    }

    /// Lex a `"..."` string literal into its decoded UTF-8 bytes (ADR 0015).
    /// Supports `\n \t \r \0 \\ \"` and `\xHH`. The result must be valid UTF-8
    /// (checked here); `\xHH` that breaks UTF-8 is a compile error.
    fn lex_string(&mut self, start: usize) -> Token {
        self.bump(); // opening quote
        let mut bytes: Vec<u8> = Vec::new();
        let mut terminated = false;
        while let Some(b) = self.peek() {
            if b == b'"' {
                self.bump();
                terminated = true;
                break;
            }
            if b == b'\n' {
                break; // unterminated on this line
            }
            if b == b'\\' {
                self.bump();
                match self.bump() {
                    Some(b'n') => bytes.push(b'\n'),
                    Some(b't') => bytes.push(b'\t'),
                    Some(b'r') => bytes.push(b'\r'),
                    Some(b'0') => bytes.push(0),
                    Some(b'\\') => bytes.push(b'\\'),
                    Some(b'"') => bytes.push(b'"'),
                    Some(b'x') => {
                        let hi = self.bump().and_then(hex_val);
                        let lo = self.bump().and_then(hex_val);
                        match (hi, lo) {
                            (Some(h), Some(l)) => bytes.push((h << 4) | l),
                            _ => self.diags.push(Diagnostic::error(
                                codes::BAD_STRING_ESCAPE,
                                self.span(start),
                                "`\\x` must be followed by two hex digits",
                            )),
                        }
                    }
                    _ => self.diags.push(Diagnostic::error(
                        codes::BAD_STRING_ESCAPE,
                        self.span(start),
                        "unknown string escape (supported: \\n \\t \\r \\0 \\\\ \\\" \\xHH)",
                    )),
                }
                continue;
            }
            self.bump();
            bytes.push(b);
        }
        let span = self.span(start);
        if !terminated {
            self.diags.push(Diagnostic::error(
                codes::UNTERMINATED_STRING,
                span,
                "unterminated string literal",
            ));
        }
        if std::str::from_utf8(&bytes).is_err() {
            self.diags.push(Diagnostic::error(
                codes::STRING_INVALID_UTF8,
                span,
                "string literal is not valid UTF-8 (check `\\x` escapes)",
            ));
            bytes.clear(); // recover with an empty string
        }
        Token {
            kind: TokenKind::Str(bytes),
            span,
        }
    }

    /// The rest of a float literal after its integer digits (ADR 0195):
    /// `.` digits, then an optional exponent `e`/`E`, an optional sign and
    /// digits. `_` separators are allowed between digits, as in integers.
    /// The value is the nearest `f64` (round-to-nearest-even).
    fn lex_float_rest(&mut self, start: usize) -> Token {
        self.bump(); // `.`
        while self.peek().is_some_and(|b| b.is_ascii_digit() || b == b'_') {
            self.bump();
        }
        let exp_digit_at = match (self.peek(), self.peek2()) {
            (Some(b'e' | b'E'), Some(d)) if d.is_ascii_digit() => Some(1),
            (Some(b'e' | b'E'), Some(b'+' | b'-')) => {
                let after = self.src.get(self.pos + 2).copied();
                after.filter(u8::is_ascii_digit).map(|_| 2)
            }
            _ => None,
        };
        if let Some(n) = exp_digit_at {
            for _ in 0..n {
                self.bump();
            }
            while self.peek().is_some_and(|b| b.is_ascii_digit() || b == b'_') {
                self.bump();
            }
        }
        let span = self.span(start);
        let text: String = self.src[start..self.pos]
            .iter()
            .filter(|&&b| b != b'_')
            .map(|&b| b as char)
            .collect();
        let value: f64 = text.parse().unwrap_or(f64::INFINITY);
        if !value.is_finite() {
            self.diags.push(Diagnostic::error(
                codes::FLOAT_LITERAL_OUT_OF_RANGE,
                span,
                "floating-point literal is too large for `f64`",
            ));
            return Token {
                kind: TokenKind::Float(0f64.to_bits()),
                span,
            };
        }
        Token {
            kind: TokenKind::Float(value.to_bits()),
            span,
        }
    }

    /// Is the word at the cursor exactly the keyword `as`? `1as i64` was
    /// valid and still is (review R): a cast, not part of the number.
    fn glued_as(&self) -> bool {
        let word_end = self.src[self.pos..]
            .iter()
            .position(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
            .map_or(self.src.len(), |n| self.pos + n);
        &self.src[self.pos..word_end] == b"as"
    }

    /// ADR 0198: a number followed directly by a letter (`1e3`, `0x10`,
    /// `5u8`, `1.5f32`) was silently a number and then a name. Report E0010
    /// over the whole run, with a fix only when it is certain, and recover
    /// with the number.
    ///
    /// `int` is the value of an integer that fits `i64`; `is_float` says the
    /// number is a float literal; `reported` that it already has an error.
    fn reject_glued_letters(
        &mut self,
        start: usize,
        tok: Token,
        int: Option<i128>,
        is_float: bool,
        reported: bool,
    ) -> Token {
        if !self.peek().is_some_and(|b| b.is_ascii_alphabetic()) || self.glued_as() {
            return tok;
        }
        let num_end = self.pos;
        while self
            .peek()
            .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            self.bump();
        }
        // `1e-5`: the signed exponent belongs to the same mistake.
        let bare_e = self.pos == num_end + 1 && matches!(self.src[num_end], b'e' | b'E');
        if bare_e
            && matches!(self.peek(), Some(b'+' | b'-'))
            && self.peek2().is_some_and(|b| b.is_ascii_digit())
        {
            self.bump();
            // Digits and `_`, as in a float exponent (review T: `1e+1_0`).
            while self.peek().is_some_and(|b| b.is_ascii_digit() || b == b'_') {
                self.bump();
            }
        }
        let span = self.span(start);
        if reported {
            return Token {
                kind: tok.kind,
                span,
            };
        }
        let number = String::from_utf8_lossy(&self.src[start..num_end]).into_owned();
        let tail = String::from_utf8_lossy(&self.src[num_end..self.pos]).into_owned();
        let whole = format!("{number}{tail}");
        let mut d = Diagnostic::error(
            codes::NUMBER_FOLLOWED_BY_LETTER,
            span,
            format!("`{whole}` is not a number: a number cannot be followed directly by a letter"),
        );
        let digits = |s: &str, radix: u32| -> Option<i128> {
            let s: String = s.chars().filter(|&c| c != '_').collect();
            if s.is_empty() {
                return None;
            }
            i128::from_str_radix(&s, radix)
                .ok()
                .filter(|v| *v <= i64::MAX as i128)
        };
        // Only an exponent whose `.0` form is a finite `f64` (not `1e400`).
        let exp_tail = tail
            .strip_prefix(['e', 'E'])
            .filter(|r| {
                let r = r.strip_prefix(['+', '-']).unwrap_or(r);
                r.bytes().next().is_some_and(|b| b.is_ascii_digit())
                    && r.bytes().all(|b| b.is_ascii_digit() || b == b'_')
            })
            .filter(|_| {
                let text: String = format!("{number}.0{tail}")
                    .chars()
                    .filter(|&c| c != '_')
                    .collect();
                text.parse::<f64>().is_ok_and(f64::is_finite)
            });
        // A suffix note only when `let x: T = N` would be valid: an integer
        // that fits an integer type, or a float literal with `f64`.
        let suffix_fits = match (tail.as_str(), int) {
            ("u8", Some(v)) => (0..=255).contains(&v),
            ("i32", Some(v)) => v <= i32::MAX as i128,
            ("i64", Some(_)) => true,
            ("f64", None) => is_float && !reported,
            _ => false,
        };
        let note = match (int, tail.as_bytes()[0]) {
            // ADR 0235: the prefix is lowercase; an uppercase one is reported
            // with the lowercase spelling when its digits are valid.
            (Some(0), b'X' | b'B' | b'O') if number == "0" => {
                let radix = match tail.as_bytes()[0] {
                    b'X' => 16,
                    b'B' => 2,
                    _ => 8,
                };
                digits(&tail[1..], radix).map(|_| {
                    format!(
                        "a number's base prefix is lowercase: write `0{}{}`",
                        tail[..1].to_ascii_lowercase(),
                        &tail[1..]
                    )
                })
            }
            (Some(_), _) if exp_tail.is_some() => Some(format!(
                "an exponent needs a decimal point: `{number}.0{tail}` is an `f64`"
            )),
            _ if suffix_fits => Some(format!(
                "Cave has no literal suffixes: the type comes from context, as in `let x: {tail} = {number}`, or from `as`"
            )),
            (Some(_), _) if tail == "f64" => Some(format!(
                "Cave has no literal suffixes, and an integer literal is never an `f64`: write `{number}.0`"
            )),
            _ if matches!(
                tail.as_str(),
                "u16" | "u32" | "u64" | "i8" | "i16" | "f32" | "usize" | "isize"
            ) =>
            {
                Some("Cave has no literal suffixes, and its numeric types are `u8`, `i32`, `i64` and `f64`".to_string())
            }
            _ => None,
        };
        if let Some(note) = note {
            d = d.with_note(note);
        }
        self.diags.push(d);
        Token {
            kind: tok.kind,
            span,
        }
    }

    /// `0x1F`, `0b1010`, `0o17` (ADR 0235): an integer in base 16, 2 or 8,
    /// with optional `_` separators. Taken only when a digit of the base
    /// follows the lowercase prefix; anything else (`0x`, `0X1`, `0xg`) keeps
    /// the E0010 path. Out of line: the token loop is hot.
    #[inline(never)]
    fn lex_radix_number(&mut self, start: usize) -> Option<Token> {
        if self.peek() != Some(b'0') {
            return None;
        }
        let (radix, name) = match self.peek2()? {
            b'x' => (16u32, "a hexadecimal"),
            b'b' => (2, "a binary"),
            b'o' => (8, "an octal"),
            _ => return None,
        };
        let first = *self.src.get(self.pos + 2)?;
        if !(first as char).is_digit(radix) {
            return None;
        }
        self.bump();
        self.bump();
        let mut value: i128 = 0;
        let mut overflow = false;
        while let Some(b) = self.peek() {
            if b == b'_' {
                self.bump();
                continue;
            }
            let Some(d) = (b as char).to_digit(radix) else {
                break;
            };
            self.bump();
            if !overflow {
                match value
                    .checked_mul(i128::from(radix))
                    .and_then(|v| v.checked_add(i128::from(d)))
                {
                    Some(v) if v <= i64::MAX as i128 + 1 => value = v,
                    _ => overflow = true,
                }
            }
        }
        // `0x1.5`: no radix fractions. One E0010 over the whole literal.
        if self.peek() == Some(b'.') && self.peek2().is_some_and(|b| b.is_ascii_digit()) {
            self.bump();
            while self
                .peek()
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                self.bump();
            }
            let span = self.span(start);
            let whole = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
            self.diags.push(Diagnostic::error(
                codes::NUMBER_FOLLOWED_BY_LETTER,
                span,
                format!(
                    "`{whole}` is not a number: {name} literal is an integer, with no fraction"
                ),
            ));
            return Some(Token {
                kind: TokenKind::Int(0),
                span,
            });
        }
        // `0b102`, `0xFFg`, `0x10u8`, `0o9`: the whole run is one E0010.
        if self
            .peek()
            .is_some_and(|b| b.is_ascii_alphanumeric() && !(b == b'a' && self.glued_as()))
        {
            while self
                .peek()
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                self.bump();
            }
            let span = self.span(start);
            let whole = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
            // `0x10as i64`: hand `as` back, so the cast still parses and this
            // is the only error; the literal recovers as `0x10`. Only when
            // the rest is valid digits and a type follows on the line.
            let ty_word = {
                let mut i = self.pos;
                while matches!(self.src.get(i), Some(b' ' | b'\t')) {
                    i += 1;
                }
                let j = (i..self.src.len())
                    .find(|&k| !(self.src[k].is_ascii_alphanumeric() || self.src[k] == b'_'))
                    .unwrap_or(self.src.len());
                let word = String::from_utf8_lossy(&self.src[i..j]).into_owned();
                let starts_type = self
                    .src
                    .get(i)
                    .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'_' | b'[' | b'&'));
                (i > self.pos && starts_type).then_some(word)
            };
            let hand_back = whole.len() > 4 && whole.ends_with("as") && ty_word.is_some();
            // The note only when the digits before `as` are all valid.
            let cast = hand_back
                && radix == 16
                && whole[2..whole.len() - 2]
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() || b == b'_');
            let recovered = if hand_back {
                self.pos -= 2;
                let text: String = whole[2..whole.len() - 2]
                    .chars()
                    .filter(|&c| c != '_')
                    .collect();
                i128::from_str_radix(&text, radix)
                    .ok()
                    .filter(|v| *v <= i64::MAX as i128)
                    .unwrap_or(0)
            } else {
                0
            };
            let digits = match radix {
                16 => "`0`-`9` and `a`-`f` (or `A`-`F`)",
                8 => "`0`-`7`",
                _ => "`0` and `1`",
            };
            // A suffix note only for a type suffix (`0x10u8`, `0xFF_i64`).
            let tail = &whole[2..];
            let suffix = [
                "u8", "i32", "i64", "f64", "u16", "u32", "u64", "i8", "i16", "f32", "usize",
                "isize",
            ]
            .iter()
            .any(|t| {
                tail.strip_suffix(t).is_some_and(|head| {
                    !head.is_empty() && head.chars().all(|c| c.is_digit(radix) || c == '_')
                })
            });
            let mut d = Diagnostic::error(
                codes::NUMBER_FOLLOWED_BY_LETTER,
                span,
                format!("`{whole}` is not a number: {name} literal has only the digits {digits}"),
            );
            if cast {
                // `a` is a hexadecimal digit, so `0x10as` cannot be a cast.
                d = d.with_note(format!(
                    "`a` is a hexadecimal digit: put a space before `as`, as in `{} as {}`",
                    &whole[..whole.len() - 2],
                    ty_word.unwrap_or_default()
                ));
            } else if suffix {
                d = d.with_note(
                    "Cave has no literal suffixes: the type comes from context, or from `as`",
                );
            }
            self.diags.push(d);
            // The token stops before a handed-back `as`.
            return Some(Token {
                kind: TokenKind::Int(recovered),
                span: self.span(start),
            });
        }
        let span = self.span(start);
        if overflow {
            self.diags.push(Diagnostic::error(
                codes::INT_LITERAL_TOO_LARGE,
                span,
                "integer literal is too large for the widest integer type `i64`",
            ));
            return Some(Token {
                kind: TokenKind::Int(0),
                span,
            });
        }
        Some(Token {
            kind: TokenKind::Int(value),
            span,
        })
    }

    fn lex_number(&mut self, start: usize) -> Token {
        if let Some(tok) = self.lex_radix_number(start) {
            return tok;
        }
        let mut value: i128 = 0;
        let mut overflow = false;
        while let Some(b) = self.peek() {
            if b == b'_' {
                self.bump();
                continue;
            }
            if !b.is_ascii_digit() {
                break;
            }
            self.bump();
            if !overflow {
                let digit = (b - b'0') as i128;
                match value.checked_mul(10).and_then(|v| v.checked_add(digit)) {
                    Some(v) => value = v,
                    None => overflow = true,
                }
            }
        }
        // `D.D` (ADR 0195): a `.` followed by a digit continues a float
        // literal; `0..n`, `x.0` and `1.` keep their old lexing.
        if self.peek() == Some(b'.') && self.peek2().is_some_and(|b| b.is_ascii_digit()) {
            let before = self.diags.len();
            let tok = self.lex_float_rest(start);
            // An E0009 already covers the literal: one error, not two.
            let reported = self.diags.len() > before;
            return self.reject_glued_letters(start, tok, None, true, reported);
        }
        // `1as i64` is a cast (exempt from E0010); its number takes the
        // ordinary path below, so an oversized one is still E0003 (review S:
        // `99999999999999999999as i64` had silently become 0).
        if self.peek().is_some_and(|b| b.is_ascii_alphabetic()) && !self.glued_as() {
            // The glued run is one E0010; an oversized value recovers as 0
            // so it does not also become E0302 later (review R).
            let fits = !overflow && value <= i64::MAX as i128;
            let tok = Token {
                kind: TokenKind::Int(if fits { value } else { 0 }),
                span: self.span(start),
            };
            return self.reject_glued_letters(start, tok, fits.then_some(value), false, false);
        }
        let span = self.span(start);
        // The widest Cave integer is i64; reject literals that cannot fit it
        // even before type-directed narrowing to i32.
        // `9223372036854775808` is let through for `-9223372036854775808`
        // (ADR 0229); the parser rejects it anywhere else.
        if overflow || value > i64::MAX as i128 + 1 {
            self.diags.push(Diagnostic::error(
                codes::INT_LITERAL_TOO_LARGE,
                span,
                "integer literal is too large for the widest integer type `i64`",
            ));
            // Recover with a safe placeholder so later phases can continue.
            return Token {
                kind: TokenKind::Int(0),
                span,
            };
        }
        Token {
            kind: TokenKind::Int(value),
            span,
        }
    }

    fn lex_symbol(&mut self, start: usize) -> Option<Token> {
        let b = self.peek()?;
        let two = self.peek2();
        let (kind, len) = match (b, two) {
            (b'-', Some(b'>')) => (TokenKind::Arrow, 2),
            (b'+', Some(b'=')) => (TokenKind::PlusEq, 2),
            (b'-', Some(b'=')) => (TokenKind::MinusEq, 2),
            (b'*', Some(b'=')) => (TokenKind::StarEq, 2),
            (b'/', Some(b'=')) => (TokenKind::SlashEq, 2),
            (b'%', Some(b'=')) => (TokenKind::PercentEq, 2),
            (b'&', Some(b'=')) => (TokenKind::AmpEq, 2),
            (b'|', Some(b'=')) => (TokenKind::PipeEq, 2),
            (b'^', Some(b'=')) => (TokenKind::CaretEq, 2),
            (b'=', Some(b'=')) => (TokenKind::EqEq, 2),
            (b'!', Some(b'=')) => (TokenKind::NotEq, 2),
            (b'<', Some(b'=')) => (TokenKind::Le, 2),
            (b'>', Some(b'=')) => (TokenKind::Ge, 2),
            (b'&', Some(b'&')) => (TokenKind::AndAnd, 2),
            (b'|', Some(b'|')) => (TokenKind::OrOr, 2),
            (b'(', _) => (TokenKind::LParen, 1),
            (b')', _) => (TokenKind::RParen, 1),
            (b'{', _) => (TokenKind::LBrace, 1),
            (b'}', _) => (TokenKind::RBrace, 1),
            (b'[', _) => (TokenKind::LBracket, 1),
            (b']', _) => (TokenKind::RBracket, 1),
            (b',', _) => (TokenKind::Comma, 1),
            (b':', Some(b':')) => (TokenKind::ColonColon, 2),
            (b':', _) => (TokenKind::Colon, 1),
            (b'=', Some(b'>')) => (TokenKind::FatArrow, 2),
            (b';', _) => (TokenKind::Semi, 1),
            (b'.', Some(b'.')) => (TokenKind::DotDot, 2),
            (b'.', _) => (TokenKind::Dot, 1),
            (b'=', _) => (TokenKind::Eq, 1),
            (b'+', _) => (TokenKind::Plus, 1),
            (b'-', _) => (TokenKind::Minus, 1),
            (b'*', _) => (TokenKind::Star, 1),
            (b'/', _) => (TokenKind::Slash, 1),
            (b'%', _) => (TokenKind::Percent, 1),
            (b'<', _) => (TokenKind::Lt, 1),
            (b'>', _) => (TokenKind::Gt, 1),
            (b'!', _) => (TokenKind::Not, 1),
            (b'&', _) => (TokenKind::Amp, 1),
            (b'?', _) => (TokenKind::Question, 1),
            (b'|', _) => (TokenKind::Pipe, 1),
            (b'^', _) => (TokenKind::Caret, 1),
            (b'~', _) => (TokenKind::Tilde, 1),
            _ => return None,
        };
        for _ in 0..len {
            self.bump();
        }
        Some(Token {
            kind,
            span: self.span(start),
        })
    }

    /// Skip whitespace, `//` line comments, and `/* ... */` block comments.
    /// Returns whether a newline was skipped (for automatic statement
    /// termination).
    fn skip_trivia(&mut self) -> bool {
        let mut newline = false;
        loop {
            match self.peek() {
                Some(b) if b.is_ascii_whitespace() => {
                    if b == b'\n' {
                        newline = true;
                    }
                    self.bump();
                }
                Some(b'/') if self.peek2() == Some(b'/') => {
                    while let Some(b) = self.peek() {
                        if b == b'\n' {
                            break;
                        }
                        self.bump();
                    }
                }
                Some(b'/') if self.peek2() == Some(b'*') => {
                    let start = self.pos;
                    self.bump();
                    self.bump();
                    let mut closed = false;
                    while let Some(b) = self.bump() {
                        if b == b'*' && self.peek() == Some(b'/') {
                            self.bump();
                            closed = true;
                            break;
                        }
                    }
                    if !closed {
                        self.diags.push(Diagnostic::error(
                            codes::UNTERMINATED_COMMENT,
                            self.span(start),
                            "unterminated block comment",
                        ));
                    }
                }
                _ => break,
            }
        }
        newline
    }
}

/// Tokens that can end a statement, after which a newline inserts an implicit
/// statement terminator (Go-style automatic termination).
fn can_end_statement(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Ident(_)
            | TokenKind::Int(_)
            | TokenKind::Float(_)
            | TokenKind::Str(_)
            | TokenKind::True
            | TokenKind::False
            | TokenKind::Break
            | TokenKind::Continue
            | TokenKind::RParen
            | TokenKind::RBracket
            | TokenKind::RBrace
    )
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn is_ident_start(b: u8) -> bool {
    b == b'_' || b.is_ascii_alphabetic()
}

fn is_ident_continue(b: u8) -> bool {
    b == b'_' || b.is_ascii_alphanumeric()
}

/// Whether `text` lexes as exactly one identifier: an ASCII letter or `_`,
/// then letters, digits or `_`, and not a keyword. A module name is always one.
pub fn is_identifier(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.first().is_some_and(|&b| is_ident_start(b))
        && bytes.iter().all(|&b| is_ident_continue(b))
        && keyword(text).is_none()
}

fn keyword(text: &str) -> Option<TokenKind> {
    Some(match text {
        "fn" => TokenKind::Fn,
        "let" => TokenKind::Let,
        "var" => TokenKind::Var,
        "return" => TokenKind::Return,
        "break" => TokenKind::Break,
        "continue" => TokenKind::Continue,
        "if" => TokenKind::If,
        "else" => TokenKind::Else,
        "while" => TokenKind::While,
        "true" => TokenKind::True,
        "false" => TokenKind::False,
        "struct" => TokenKind::Struct,
        "mut" => TokenKind::Mut,
        "pub" => TokenKind::Pub,
        "use" => TokenKind::Use,
        "enum" => TokenKind::Enum,
        "match" => TokenKind::Match,
        "extern" => TokenKind::Extern,
        "as" => TokenKind::As,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex(src: &str) -> (Vec<TokenKind>, Diagnostics) {
        let mut diags = Diagnostics::new();
        let toks = Lexer::new(src, &mut diags).tokenize();
        (toks.into_iter().map(|t| t.kind).collect(), diags)
    }

    #[test]
    fn identifier_predicate_matches_the_lexer() {
        for ok in ["a", "_", "billing", "Mod_2", "_x9"] {
            assert!(is_identifier(ok), "{ok}");
        }
        for bad in [
            "", "1x", "fn", "match", "as", "a-b", "a.b", "../x", "/x", "é", "a b",
        ] {
            assert!(!is_identifier(bad), "{bad}");
        }
    }

    #[test]
    fn keywords_and_idents() {
        let (kinds, d) = lex("fn main let x var y");
        assert!(!d.has_errors());
        assert_eq!(kinds[0], TokenKind::Fn);
        assert_eq!(kinds[1], TokenKind::Ident("main".into()));
        assert_eq!(kinds[2], TokenKind::Let);
        assert_eq!(kinds.last(), Some(&TokenKind::Eof));
    }

    #[test]
    fn operators() {
        let (kinds, d) = lex("-> == != <= >= += && || %");
        assert!(!d.has_errors());
        assert_eq!(
            &kinds[..9],
            &[
                TokenKind::Arrow,
                TokenKind::EqEq,
                TokenKind::NotEq,
                TokenKind::Le,
                TokenKind::Ge,
                TokenKind::PlusEq,
                TokenKind::AndAnd,
                TokenKind::OrOr,
                TokenKind::Percent,
            ]
        );
    }

    #[test]
    fn integer_with_separators() {
        let (kinds, d) = lex("1_000_000");
        assert!(!d.has_errors());
        assert_eq!(kinds[0], TokenKind::Int(1_000_000));
    }

    #[test]
    fn comments_are_trivia() {
        let (kinds, d) = lex("// line\n/* block */ 7");
        assert!(!d.has_errors());
        assert_eq!(kinds[0], TokenKind::Int(7));
    }

    #[test]
    fn unterminated_block_comment_reports() {
        let (_k, d) = lex("/* oops");
        assert!(d.has_errors());
    }

    #[test]
    fn too_large_integer_reports() {
        let (_k, d) = lex("99999999999999999999999999");
        assert!(d.has_errors());
    }

    #[test]
    fn unexpected_char_reports_and_recovers() {
        let (kinds, d) = lex("@ 3");
        assert!(d.has_errors());
        // Lexing continued past the bad char.
        assert!(kinds.contains(&TokenKind::Int(3)));
    }
}
