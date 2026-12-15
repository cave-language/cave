//! Foreign-syntax refinement (ADR 0094).
//!
//! The front end reads a program once, under the documented grammar. Some forms
//! borrowed from other languages (`a and b`, `not x`, `elif`, `for x in xs`,
//! `name!(…)`, `recv.f(…)`) are valid Cave when their words are bound names, so
//! the parser has no rule for them. When the documented check already reports an
//! error *at* such a construct, this pass rewrites that one diagnostic into the
//! clearer foreign-syntax message (E0100). It never adds an error where the
//! documented check found none, and it removes only the construct's own
//! cascades (`in` and the loop variable of a `for` loop). A refined diagnostic
//! carries a fix only when ADR 0086's certainty rules hold.

use cave_diagnostics::{codes, Diagnostic, Diagnostics, Severity, Span};

use crate::lexer::Lexer;
use crate::token::{Token, TokenKind as K};

/// One source file of a program: its global base offset and its text.
pub struct SourceFile<'a> {
    pub base: u32,
    pub src: &'a str,
}

struct File<'a> {
    base: u32,
    src: &'a str,
    /// Tokens without the lexer's zero-width automatic terminators or `Eof`.
    tokens: Vec<Token>,
    /// Offsets of the automatic (newline) statement terminators.
    breaks: Vec<u32>,
}

impl File<'_> {
    fn contains(&self, offset: u32) -> bool {
        offset >= self.base && offset as usize <= self.base as usize + self.src.len()
    }

    fn text(&self, span: Span) -> &str {
        let start = (span.start - self.base) as usize;
        let end = (span.end - self.base) as usize;
        &self.src[start..end]
    }

    fn token_at(&self, offset: u32) -> Option<usize> {
        // Tokens are in source order: binary search, then skip zero-width
        // automatic terminators that share the offset.
        let first = self.tokens.partition_point(|t| t.span.start < offset);
        (first..self.tokens.len())
            .take_while(|&k| self.tokens[k].span.start == offset)
            .find(|&k| self.tokens[k].span.end > self.tokens[k].span.start)
    }

    fn same_line(&self, left: Span, right: Span) -> bool {
        let from = (left.end - self.base) as usize;
        let to = (right.start - self.base) as usize;
        from <= to && !self.src[from..to].contains('\n')
    }

    /// True when a newline statement terminator lies between tokens `j - 1` and `j`.
    fn break_before(&self, j: usize) -> bool {
        let (Some(prev), Some(next)) = (
            j.checked_sub(1).and_then(|p| self.tokens.get(p)),
            self.tokens.get(j),
        ) else {
            return false;
        };
        self.breaks
            .iter()
            .any(|&b| b >= prev.span.end && b <= next.span.start)
    }

    fn adjacent(&self, left: Span, right: Span) -> bool {
        left.end == right.start
    }

    fn kind(&self, i: usize) -> Option<&K> {
        self.tokens.get(i).map(|t| &t.kind)
    }

    fn ident(&self, i: usize) -> Option<&str> {
        match self.kind(i) {
            Some(K::Ident(name)) => Some(name.as_str()),
            _ => None,
        }
    }

    /// Index of the bracket matching the one at `i` (forward for an opening
    /// bracket, backward for a closing one).
    fn matching(&self, i: usize) -> Option<usize> {
        let (open, close, forward) = match self.kind(i)? {
            K::LParen => (K::LParen, K::RParen, true),
            K::LBracket => (K::LBracket, K::RBracket, true),
            K::LBrace => (K::LBrace, K::RBrace, true),
            K::RParen => (K::LParen, K::RParen, false),
            K::RBracket => (K::LBracket, K::RBracket, false),
            K::RBrace => (K::LBrace, K::RBrace, false),
            _ => return None,
        };
        let mut depth = 0i32;
        let mut j = i as isize;
        while j >= 0 && (j as usize) < self.tokens.len() {
            let k = &self.tokens[j as usize].kind;
            if *k == open {
                depth += 1;
            } else if *k == close {
                depth -= 1;
            }
            if depth == 0 {
                return Some(j as usize);
            }
            j += if forward { 1 } else { -1 };
        }
        None
    }
}

fn ends_operand(k: &K) -> bool {
    matches!(
        k,
        K::Ident(_)
            | K::Int(_)
            | K::Str(_)
            | K::True
            | K::False
            | K::RParen
            | K::RBracket
            | K::Question
    )
}

fn starts_operand(k: &K) -> bool {
    matches!(
        k,
        K::Ident(_)
            | K::Int(_)
            | K::Str(_)
            | K::True
            | K::False
            | K::LParen
            | K::LBracket
            | K::Not
            | K::Star
            | K::Amp
            | K::Minus
    )
}

/// The name in a message of the form "... `name`".
fn quoted_name(message: &str) -> Option<&str> {
    let start = message.find('`')? + 1;
    let end = start + message[start..].find('`')?;
    Some(&message[start..end])
}

/// The name a documented "not a usable name here" error is about: E0200 for
/// an undefined name, or E0315 for a function name used as a value (a file
/// that declares `fn elif`). Either is an error at the construct itself.
fn undefined_name(d: &Diagnostic) -> Option<&str> {
    if d.id.0 == codes::NOT_A_PLACE.0
        && d.message
            .ends_with("` is a function and cannot be used as a value or place")
    {
        return quoted_name(&d.message);
    }
    if d.id.0 != codes::UNDEFINED_NAME.0 {
        return None;
    }
    if d.message.starts_with("undefined name `")
        || d.message.starts_with("call to undefined function `")
    {
        quoted_name(&d.message)
    } else {
        None
    }
}

fn is_parse_error(d: &Diagnostic) -> bool {
    d.id.0 == codes::UNEXPECTED_TOKEN.0 && !d.message.starts_with("Cave has no ")
}

/// What a diagnostic is refined into.
struct Refined {
    message: String,
    span: Span,
    /// Spans of the construct's own cascades to drop (E0200 at these tokens).
    cascades: Vec<Span>,
    /// Regions whose errors of the given kind are the construct's cascades.
    cascade_regions: Vec<(Span, Cascade)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cascade {
    /// A parse error at a top-level comma of a macro's argument list.
    Parse,
    /// The documented reading's `!` applied to a macro's argument group; the
    /// span is the expression inside the group.
    BangOperand(Span),
}

fn is_cascade_in(d: &Diagnostic, region: Span, kind: Cascade) -> bool {
    match kind {
        // A parse error exactly at the region: one of a macro group's own
        // top-level commas (`println!("{}", x)`). Errors nested deeper are
        // independent and stay.
        Cascade::Parse => is_parse_error(d) && d.primary.start == region.start,
        // Only the error about the `!` operand itself (the group, or the
        // expression inside it), never an error nested in the arguments.
        Cascade::BangOperand(operand) => {
            (d.primary == region || d.primary == operand)
                && (d.id.0 == codes::TYPE_MISMATCH.0 || d.id.0 == codes::BAD_OPERAND.0)
                && d.message.starts_with("expected `bool`")
        }
    }
}

/// True when the token at `j` ends a complete operand: a name, literal or
/// closing bracket, or the `}` of a struct literal (`S { … }`, `m::S { … }`)
/// where the parser reads one: not after `struct`/`enum`/`fn`/`.`, and not in
/// the condition of an `if`/`while` or the subject of a `match`, where struct
/// literals are restricted outside parentheses and brackets.
fn operand_ends_at(file: &File, j: usize) -> bool {
    let Some(kind) = file.kind(j) else {
        return false;
    };
    if ends_operand(kind) {
        return true;
    }
    *kind == K::RBrace && struct_literal_start(file, j).is_some()
}

/// Whether the operand ending at `end` is a value, not a type (`let x: bool`,
/// `-> [bool; 2]`) or a function's parameter list `fn f(a: bool)`.
fn left_is_value(file: &File, end: usize) -> bool {
    let Some(start) = operand_start(file, end) else {
        return false;
    };
    if type_position(file, start) {
        return false;
    }
    // A path `m::T` is a type where its head is.
    let mut head = start;
    while head >= 2
        && matches!(file.kind(head - 1), Some(K::ColonColon))
        && file.ident(head - 2).is_some()
    {
        head -= 2;
    }
    if head != start && type_position(file, head) {
        return false;
    }
    !(matches!(file.kind(start), Some(K::LParen))
        && matches!(declaring_keyword(file, start), Some(K::Fn)))
}

/// Whether token `i` lies in a `match` arm's pattern: directly inside the
/// arms' `{`, after the previous arm's `,` (or the `{`) and before its `=>`.
fn in_match_pattern(file: &File, i: usize) -> bool {
    // `Some(not i)`: step out of a pattern's own brackets to the arms' `{`.
    let mut i = i;
    let open = loop {
        match enclosing_open(file, i) {
            Some(o) if matches!(file.kind(o), Some(K::LParen | K::LBracket)) => i = o,
            Some(o) => break o,
            None => return false,
        }
    };
    if file.kind(open) != Some(&K::LBrace) || !opens_match_arms(file, open) {
        return false;
    }
    let mut k = i;
    while k > open + 1 {
        // A line break separates arms (Go-style termination).
        if file.break_before(k) {
            return true;
        }
        k -= 1;
        match file.kind(k) {
            Some(K::RParen | K::RBracket | K::RBrace) => match file.matching(k) {
                // The previous arm's block body `=> { … }` ends here.
                Some(o)
                    if o > open
                        && file.kind(k) == Some(&K::RBrace)
                        && matches!(file.kind(o - 1), Some(K::FatArrow)) =>
                {
                    return true
                }
                Some(o) if o > open => k = o,
                _ => return false,
            },
            Some(K::FatArrow) => return false,
            // Arms are separated by `,` or a line break.
            Some(K::Comma | K::Semi) => return true,
            _ => {}
        }
    }
    true
}

/// Whether the `{` at `open` begins the arms of a `match`: scanning back over
/// the subject to the statement's start finds the `match` keyword.
fn opens_match_arms(file: &File, open: usize) -> bool {
    let mut k = open;
    loop {
        let Some(prev) = k.checked_sub(1) else {
            return false;
        };
        match file.kind(prev) {
            Some(K::RParen | K::RBracket) => match file.matching(prev) {
                Some(o) => {
                    k = o;
                    continue;
                }
                None => return false,
            },
            Some(K::Match) => return true,
            Some(K::Semi | K::LBrace | K::RBrace | K::LParen | K::LBracket) | None => return false,
            _ => {}
        }
        k = prev;
    }
}

/// The first token of the struct literal whose `}` is at `close`.
fn struct_literal_start(file: &File, close: usize) -> Option<usize> {
    struct_literal_open(file, file.matching(close)?)
}

/// The first token of the struct literal (`S {`, `m::S {`) whose `{` is at
/// `open`, when the parser reads one there.
fn struct_literal_open(file: &File, open: usize) -> Option<usize> {
    let mut start = open.checked_sub(1)?;
    // `x\n{}`: the name ends a statement; `{}` is a block.
    if file.ident(start).is_none() || file.break_before(open) {
        return None;
    }
    if start >= 2
        && !file.break_before(start)
        && matches!(file.kind(start - 1), Some(K::ColonColon))
        && file.ident(start - 2).is_some()
    {
        start -= 2;
    }
    if start > 0
        && matches!(
            file.kind(start - 1),
            Some(K::Struct | K::Enum | K::Fn | K::Dot | K::ColonColon)
        )
    {
        return None;
    }
    if type_position(file, start) {
        return None;
    }
    struct_literal_allowed(file, start).then_some(start)
}

/// The innermost unclosed `(`, `[` or `{` before token `i`.
fn enclosing_open(file: &File, i: usize) -> Option<usize> {
    let mut k = i;
    loop {
        let prev = k.checked_sub(1)?;
        match file.kind(prev)? {
            K::RParen | K::RBracket | K::RBrace => k = file.matching(prev)?,
            K::LParen | K::LBracket | K::LBrace => return Some(prev),
            _ => k = prev,
        }
    }
}

/// True when token `n` starts a type, not an expression: after `as` or `->`,
/// or after the `:` of a `let`/`var` annotation, a parameter or a struct
/// field declaration.
fn type_position(file: &File, n: usize) -> bool {
    let Some(prev) = n.checked_sub(1) else {
        return false;
    };
    match file.kind(prev) {
        Some(K::As | K::Arrow) => true,
        Some(K::Colon) => {
            (prev >= 2
                && file.ident(prev - 1).is_some()
                && matches!(file.kind(prev - 2), Some(K::Let | K::Var | K::Mut)))
                || in_declaration_list(file, n)
        }
        // Inside a type: `&T`, `&mut T`, `[T; N]`, `G<T>`, `G<A, T>`,
        // `f::<T>`: a position is a type where the enclosing constructor is.
        Some(K::Amp | K::LBracket) => type_position(file, prev),
        Some(K::Mut) if prev > 0 && matches!(file.kind(prev - 1), Some(K::Amp)) => {
            type_position(file, prev - 1)
        }
        Some(K::Lt) => generic_args_are_types(file, prev),
        // `std::Option<…>`, `sqlite::Db`: a path is a type where its head is.
        Some(K::ColonColon) if prev > 0 && file.ident(prev - 1).is_some() => {
            type_position(file, prev - 1)
        }
        // A variant payload `V(T, U)` lists types; a parameter list names.
        Some(K::LParen) => in_declaration_list(file, n),
        Some(K::Comma) => {
            generic_arg_open(file, prev).is_some_and(|lt| generic_args_are_types(file, lt))
                || in_declaration_list(file, n)
        }
        _ => false,
    }
}

/// Whether the `<` at `lt` opens type arguments: after `::` (a turbofish) or
/// after a name that is itself in a type position.
fn generic_args_are_types(file: &File, lt: usize) -> bool {
    lt > 0
        && (matches!(file.kind(lt - 1), Some(K::ColonColon))
            || (file.ident(lt - 1).is_some() && type_position(file, lt - 1)))
}

/// The unclosed `<` before the comma at `comma`, within one statement and
/// outside any bracket group.
fn generic_arg_open(file: &File, comma: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut k = comma;
    loop {
        k = k.checked_sub(1)?;
        match file.kind(k)? {
            K::RParen | K::RBracket => k = file.matching(k)?,
            K::Gt => depth += 1,
            K::Lt if depth == 0 => return Some(k),
            K::Lt => depth -= 1,
            K::Semi | K::LBrace | K::RBrace | K::LParen | K::LBracket | K::Eq => return None,
            _ => {}
        }
    }
}

/// The first token of the operand that ends at `end`: the opening bracket of
/// a closing one, else the token itself.
fn operand_start(file: &File, end: usize) -> Option<usize> {
    match file.kind(end)? {
        K::RParen | K::RBracket => file.matching(end),
        _ => Some(end),
    }
}

/// Whether the parser accepts a struct literal starting at token `start`:
/// scanning back to the statement's start, an enclosing `(` or `[` lifts the
/// restriction; an `if`, `while` or `match` at the same depth imposes it.
fn struct_literal_allowed(file: &File, start: usize) -> bool {
    let mut k = start;
    loop {
        if file.break_before(k) {
            return true;
        }
        let Some(prev) = k.checked_sub(1) else {
            return true;
        };
        match file.kind(prev) {
            Some(K::RParen | K::RBracket) => match file.matching(prev) {
                Some(open) => {
                    k = open;
                    continue;
                }
                None => return false,
            },
            Some(K::LParen | K::LBracket) => return true,
            Some(K::If | K::While | K::Match) => return false,
            Some(K::Semi | K::LBrace | K::RBrace) | None => return true,
            _ => {}
        }
        k = prev;
    }
}

/// True when token `i` sits directly in a function's parameter list or a
/// struct or enum body: declaration positions, never expressions.
/// The callee name of a call whose `(` is at `open`, as the parser reads a
/// call: a name in expression position (not a field after `.`, a type after
/// `as`, `:` or `->`), optionally with turbofish arguments (`id::<i32>(`).
fn callee_before(file: &File, open: usize) -> Option<usize> {
    let mut n = open.checked_sub(1)?;
    if matches!(file.kind(n), Some(K::Gt)) {
        let lt = generic_open(file, n)?;
        if lt < 2 || !matches!(file.kind(lt - 1), Some(K::ColonColon)) {
            return None;
        }
        n = lt - 2;
    }
    file.ident(n)?;
    if (n > 0 && matches!(file.kind(n - 1), Some(K::Dot))) || type_position(file, n) {
        return None;
    }
    Some(n)
}

/// The `<` matching the `>` at `gt`.
fn generic_open(file: &File, gt: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut n = gt;
    loop {
        match file.kind(n)? {
            K::Gt => depth += 1,
            K::Lt => {
                depth -= 1;
                if depth == 0 {
                    return Some(n);
                }
            }
            K::LBrace | K::RBrace | K::Semi => return None,
            _ => {}
        }
        n = n.checked_sub(1)?;
    }
}

/// The keyword declaring the name before `open`: `fn name(`, `struct S {`,
/// `enum E<T> {`.
fn declaring_keyword(file: &File, open: usize) -> Option<K> {
    let mut n = open;
    if n > 0 && matches!(file.kind(n - 1), Some(K::Gt)) {
        n = generic_open(file, n - 1)?;
    }
    file.ident(n.checked_sub(1)?)?;
    file.kind(n.checked_sub(2)?).cloned()
}

fn in_declaration_list(file: &File, i: usize) -> bool {
    let mut k = i;
    while let Some(prev) = k.checked_sub(1) {
        match file.kind(prev) {
            Some(K::RParen | K::RBracket | K::RBrace) => match file.matching(prev) {
                Some(open) => k = open,
                None => return false,
            },
            Some(K::LParen) => {
                // `fn f(…)`, or an enum variant's payload `V(…)`.
                return matches!(declaring_keyword(file, prev), Some(K::Fn))
                    || (prev > 0
                        && file.ident(prev - 1).is_some()
                        && enclosing_open(file, prev - 1).is_some_and(|o| {
                            matches!(file.kind(o), Some(K::LBrace))
                                && matches!(declaring_keyword(file, o), Some(K::Enum))
                        }));
            }
            Some(K::LBrace) => {
                return matches!(declaring_keyword(file, prev), Some(K::Struct | K::Enum));
            }
            // `enum E<not true>`: a type parameter list.
            Some(K::Lt)
                if prev >= 2
                    && file.ident(prev - 1).is_some()
                    && matches!(file.kind(prev - 2), Some(K::Struct | K::Enum | K::Fn)) =>
            {
                return true;
            }
            Some(K::LBracket) | None => return false,
            _ => k = prev,
        }
    }
    false
}

fn word_refinement(file: &File, i: usize) -> Option<Refined> {
    let word = file.ident(i)?;
    let replacement = match word {
        "and" => "&&",
        "or" => "||",
        "not" => "!",
        _ => return None,
    };
    let span = file.tokens[i].span;
    // `p.not`, `m::or`: a field or path segment; `let not`, `fn or`: a
    // declared name. None is an operator position.
    if i > 0
        && matches!(
            file.kind(i - 1),
            Some(
                K::Dot
                    | K::ColonColon
                    | K::Let
                    | K::Var
                    | K::Fn
                    | K::Struct
                    | K::Enum
                    | K::Use
                    | K::As
                    | K::Mut
                    | K::Extern
                    | K::Arrow
            )
        )
    {
        return None;
    }
    // `let x: not`, `f(a: or)`: a type position.
    if type_position(file, i) {
        return None;
    }
    // `[1; not true]`, `[i32; not true]`: an array length is an integer.
    if i > 0
        && matches!(file.kind(i - 1), Some(K::Semi))
        && file.tokens[i - 1].span.start < file.tokens[i - 1].span.end
        && enclosing_open(file, i).is_some_and(|o| file.kind(o) == Some(&K::LBracket))
    {
        return None;
    }
    // `S { not true }`: a struct literal's field name.
    if i > 0
        && matches!(file.kind(i - 1), Some(K::LBrace | K::Comma))
        && enclosing_open(file, i).is_some_and(|o| {
            file.kind(o) == Some(&K::LBrace) && struct_literal_open(file, o).is_some()
        })
    {
        return None;
    }
    let next = file.tokens.get(i + 1)?;
    if !starts_operand(&next.kind) || !file.same_line(span, next.span) {
        return None;
    }
    // `not!(…)`, `not![…]`: the macro spelling, never an operator.
    if next.kind == K::Not && file.adjacent(span, next.span) {
        return None;
    }
    // `not()` has no operand: `!()` is no expression either.
    // `not(a, b)`: an argument list is no single operand either.
    if next.kind == K::LParen {
        let close = file.matching(i + 1)?;
        if close == i + 2 {
            return None;
        }
        let mut depth = 0usize;
        for t in &file.tokens[i + 2..close] {
            match t.kind {
                K::LParen | K::LBracket | K::LBrace => depth += 1,
                K::RParen | K::RBracket | K::RBrace => depth = depth.saturating_sub(1),
                K::Comma if depth == 0 => return None,
                _ => {}
            }
        }
    }
    if in_declaration_list(file, i) {
        return None;
    }
    if word != "not" {
        let prev = file.tokens.get(i.checked_sub(1)?)?;
        if !operand_ends_at(file, i - 1)
            || !file.same_line(prev.span, span)
            || !left_is_value(file, i - 1)
        {
            return None;
        }
    }
    // `match e { A or B => … }`, `Some(not i) =>`: a pattern, not an
    // expression.
    if in_match_pattern(file, i) {
        return None;
    }
    Some(Refined {
        message: format!("Cave has no `{word}` operator; write `{replacement}`"),
        span,
        cascades: Vec::new(),
        cascade_regions: Vec::new(),
    })
}

/// True when the `}` at `close` ends the block of an `if` (or `else if`).
fn closes_if_block(file: &File, close: usize) -> bool {
    let mut j = match file.matching(close) {
        Some(open) => open,
        None => return false,
    };
    while j > 0 {
        j -= 1;
        match file.kind(j) {
            Some(K::If) => return true,
            // A final `else {` block: nothing can follow it.
            Some(K::Else) if matches!(file.kind(j + 1), Some(K::LBrace)) => return false,
            Some(K::RParen | K::RBracket) => match file.matching(j) {
                Some(open) => j = open,
                None => return false,
            },
            Some(K::RBrace) if matches!(file.kind(j + 1), Some(K::Else)) => {
                match file.matching(j) {
                    Some(open) => j = open,
                    None => return false,
                }
            }
            Some(K::Semi | K::LBrace | K::RBrace) => return false,
            _ => {}
        }
    }
    false
}

fn elif_refinement(file: &File, i: usize) -> Option<Refined> {
    if file.ident(i)? != "elif" || i == 0 {
        return None;
    }
    let close = i - 1;
    if !matches!(file.kind(close), Some(K::RBrace)) || !closes_if_block(file, close) {
        return None;
    }
    let span = file.tokens[i].span;
    // `else` must follow the `}` on its line (Go-style termination ends the
    // `if` at a line break), so advice for a following line says where.
    let message = if file.same_line(file.tokens[close].span, span) {
        "Cave has no `elif`; write `else if`"
    } else {
        "Cave has no `elif`; write `else if` on the same line as the closing `}`"
    };
    Some(Refined {
        message: message.to_string(),
        span,
        cascades: Vec::new(),
        cascade_regions: Vec::new(),
    })
}

fn for_refinement(file: &File, i: usize) -> Option<Refined> {
    if file.ident(i)? != "for"
        || file.ident(i + 2)? != "in"
        || file.ident(i + 1).is_none()
        || !file.same_line(file.tokens[i].span, file.tokens[i + 1].span)
        || !file.same_line(file.tokens[i + 1].span, file.tokens[i + 2].span)
    {
        return None;
    }
    // Reached only when the header has no `..` (ADR 0178: with one, the
    // parser reads a `for` loop). Only the header's own words are cascades:
    // the loop variable and `in`.
    // Every diagnostic after them, including uses of the variable in a body,
    // is reported unchanged.
    Some(Refined {
        message:
            "this is not a `for` loop: after `in` write a range (`0..n`) or a sequence (`xs`, `&xs`); a file that uses `in` as a name has only range loops"
                .to_string(),
        span: file.tokens[i].span,
        cascades: vec![file.tokens[i + 1].span, file.tokens[i + 2].span],
        cascade_regions: Vec::new(),
    })
}

fn macro_refinement(file: &File, i: usize) -> Option<Refined> {
    let name = file.ident(i)?;
    let bang = file.tokens.get(i + 1)?;
    let open = i + 2;
    if bang.kind != K::Not
        || !file.adjacent(file.tokens[i].span, bang.span)
        || !matches!(file.kind(open), Some(K::LParen | K::LBracket))
    {
        return None;
    }
    let close = file.matching(open);
    let end = close.map_or(file.tokens[open].span, |c| file.tokens[c].span);
    let group = file.tokens[open].span.to(end);
    // The expression inside the group, which the documented `!` applies to.
    let operand = match close {
        Some(c) if c > open + 1 => file.tokens[open + 1].span.to(file.tokens[c - 1].span),
        _ => group,
    };
    // The group's own top-level commas: the documented reading of `!( … )`
    // as a parenthesized expression fails at the first of them.
    let commas: Vec<Span> = match close {
        Some(c) => {
            let mut depth = 0i32;
            let mut out = Vec::new();
            for (k, t) in file.tokens[open + 1..c].iter().enumerate() {
                let out_prev_ends_operand = k > 0 && operand_ends_at(file, open + k);
                match t.kind {
                    K::LParen | K::LBracket | K::LBrace => depth += 1,
                    K::RParen | K::RBracket | K::RBrace => depth -= 1,
                    // Only a comma after a complete operand: `m![1 + , 2]`
                    // fails at the comma because `+` lacks its operand.
                    K::Comma if depth == 0 => {
                        if out_prev_ends_operand {
                            out.push(t.span)
                        }
                    }
                    _ => {}
                }
            }
            out
        }
        None => Vec::new(),
    };
    let message = match name {
        "println" | "print" | "eprintln" | "eprint" => {
            format!("Cave has no macros; write `print(value)` instead of `{name}!`")
        }
        "vec" => {
            "Cave has no macros; build a sequence with `seq_new()` and `push` instead of `vec!`"
                .to_string()
        }
        _ => format!("Cave has no macros; `{name}!` is not available"),
    };
    Some(Refined {
        message,
        span: file.tokens[i].span.to(end),
        cascades: Vec::new(),
        cascade_regions: std::iter::once((group, Cascade::BangOperand(operand)))
            .chain(commas.into_iter().map(|c| (c, Cascade::Parse)))
            .collect(),
    })
}

/// The receiver of `recv.f(` whose `.` is at `dot`: the postfix chain before it.
fn receiver_start(file: &File, dot: usize) -> Option<usize> {
    let mut j = dot.checked_sub(1)?;
    loop {
        match file.kind(j)? {
            K::RParen | K::RBracket => {
                let close_is_bracket = matches!(file.kind(j), Some(K::RBracket));
                j = file.matching(j)?;
                // As the parser reads it (spaces allowed, no statement break):
                // `[` indexes any operand before it; `(` calls only a name.
                if j == 0 || file.break_before(j) {
                    // Nothing joins across a statement break.
                } else if close_is_bracket {
                    // `1 as [i32; 1] [0]`: a cast type is not an operand.
                    if operand_ends_at(file, j - 1)
                        && !operand_start(file, j - 1).is_some_and(|o| type_position(file, o))
                    {
                        j -= 1;
                        continue;
                    }
                } else if let Some(callee) = callee_before(file, j) {
                    j = callee;
                    // A callee may itself be a path segment (`m::f(x)`).
                } else {
                    return Some(j);
                }
            }
            K::Ident(_) => {}
            // `x?.f()`: `?` is postfix on the receiver.
            K::Question => {
                j = j.checked_sub(1)?;
                continue;
            }
            // `S {}.f()`: a struct literal receiver.
            K::RBrace => return struct_literal_start(file, j),
            // `1.f()`: a literal receiver ends the receiver.
            K::Int(_) | K::Str(_) | K::True | K::False => return Some(j),
            _ => return None,
        }
        if j >= 2 && matches!(file.kind(j - 1), Some(K::Dot | K::ColonColon)) {
            j -= 2;
            continue;
        }
        return Some(j);
    }
}

/// Whether the file declares a function `name` (`fn name`).
fn defines_fn(file: &File, name: &str) -> bool {
    (1..file.tokens.len())
        .any(|i| matches!(file.kind(i - 1), Some(K::Fn)) && file.ident(i) == Some(name))
}

/// Whether the parentheses `open..close` hold a `,` outside any nested
/// bracket (more than one argument).
fn has_top_level_comma(file: &File, open: usize, close: usize) -> bool {
    let mut depth = 0i32;
    for i in open + 1..close {
        match file.kind(i) {
            Some(K::LParen | K::LBracket | K::LBrace) => depth += 1,
            Some(K::RParen | K::RBracket | K::RBrace) => depth -= 1,
            Some(K::Comma) if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

/// `recv.f(` where the field token `f` is at `field`.
fn method_refinement(file: &File, field: usize) -> Option<Refined> {
    let name = file.ident(field)?;
    let open = field + 1;
    if field == 0
        || !matches!(file.kind(field - 1), Some(K::Dot))
        || !matches!(file.kind(open), Some(K::LParen))
        || !file.adjacent(file.tokens[field].span, file.tokens[open].span)
    {
        return None;
    }
    let dot = field - 1;
    let start = receiver_start(file, dot)?;
    let close = file.matching(open)?;
    let receiver = file.text(file.tokens[start].span.to(file.tokens[dot - 1].span));
    // Rust's iterator adapters (ADR 0186): there is no `iter` function to
    // call; a `for` loop visits the sequence itself.
    let message = match name {
        "iter" | "into_iter" if close == open + 1 => format!(
            "Cave has no iterators; a `for` loop visits a sequence directly: `for x in &{receiver}` (or `for x in {receiver}` to copy each element)"
        ),
        "iter_mut" if close == open + 1 => format!(
            "Cave has no iterators; to change each element, write `for x in &mut {receiver}` and assign `*x = ...`"
        ),
        // Other languages' names for a built-in: name the built-in, not a
        // function `append` that does not exist.
        // The receiver's type is not known here, so the advice is
        // conditional; and a program with its own function of that name
        // gets the general advice (review of 06cf971).
        "append" | "push_back" | "add"
            if close > open + 1
                && !has_top_level_comma(file, open, close)
                && file.same_line(file.tokens[open].span, file.tokens[close].span)
                && !defines_fn(file, name) =>
        {
            let arg = file.text(file.tokens[open + 1].span.to(file.tokens[close - 1].span));
            format!(
                "Cave has no method calls; if `{receiver}` is a sequence or `bytes`, append with the built-in `push`: `push({receiver}, {arg})`"
            )
        }
        "length" | "size" | "count" if close == open + 1 && !defines_fn(file, name) => format!(
            "Cave has no method calls; if `{receiver}` is a sequence, `bytes` or `str`, its length is the built-in `len`: `len({receiver})`"
        ),
        _ => format!(
            "Cave has no method calls; call `{name}` as a function and pass `{receiver}` as an argument"
        ),
    };
    Some(Refined {
        message,
        span: file.tokens[start].span.to(file.tokens[close].span),
        cascades: Vec::new(),
        cascade_regions: Vec::new(),
    })
}

fn refine_one(file: &File, d: &Diagnostic) -> Option<Refined> {
    if let Some(name) = undefined_name(d) {
        let i = file.token_at(d.primary.start)?;
        if file.ident(i)? != name {
            return None;
        }
        // `not!(…)` is a macro form before it is a word.
        return macro_refinement(file, i)
            .or_else(|| word_refinement(file, i))
            .or_else(|| elif_refinement(file, i))
            .or_else(|| for_refinement(file, i));
    }
    if d.id.0 == codes::NO_SUCH_FIELD.0 || d.id.0 == codes::FIELD_ON_NON_STRUCT.0 {
        let i = file.token_at(d.primary.start)?;
        return method_refinement(file, i);
    }
    if is_parse_error(d) {
        let i = file.token_at(d.primary.start)?;
        // `if a and b {`: the parser stops at the word. Never at `not`: a
        // parser stops there only where no operand is expected (`x not in`).
        if file.ident(i) != Some("not") {
            if let Some(r) = word_refinement(file, i) {
                return Some(r);
            }
        }
        // `if not false {`: the parser stops right after `not`.
        if i > 0 && file.ident(i - 1) == Some("not") {
            if let Some(r) = word_refinement(file, i - 1) {
                return Some(r);
            }
        }
        // `f(xs.len())`: inside an argument list the parser stops at the `(`.
        if matches!(file.kind(i), Some(K::LParen)) && i >= 1 {
            if let Some(r) = method_refinement(file, i - 1) {
                return Some(r);
            }
        }
        // `xs.len()`: the parser stops at `)` of an empty `()`.
        if matches!(file.kind(i), Some(K::RParen))
            && i >= 2
            && matches!(file.kind(i - 1), Some(K::LParen))
        {
            return method_refinement(file, i - 2);
        }
    }
    None
}

/// Refine the diagnostics of a program whose files are `files` (ADR 0094).
pub fn refine(files: &[SourceFile], diags: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let files: Vec<File> = files
        .iter()
        .map(|f| {
            let mut lex = Diagnostics::new();
            let all = Lexer::with_base(f.src, f.base as usize, &mut lex).tokenize();
            let is_break = |t: &Token| t.kind == K::Semi && t.span.start == t.span.end;
            let breaks = all
                .iter()
                .filter(|t| is_break(t))
                .map(|t| t.span.start)
                .collect();
            let tokens = all
                .into_iter()
                .filter(|t| t.kind != K::Eof && !is_break(t))
                .collect();
            File {
                base: f.base,
                src: f.src,
                tokens,
                breaks,
            }
        })
        .collect();
    let file_of = |d: &Diagnostic| {
        files
            .iter()
            .rev()
            .find(|f| f.contains(d.primary.start) && d.primary.start >= f.base)
    };
    let refined: Vec<Option<(usize, Refined)>> = diags
        .iter()
        .map(|d| {
            if d.severity != Severity::Error {
                return None;
            }
            let f = file_of(d)?;
            let index = files.iter().position(|g| std::ptr::eq(g, f))?;
            refine_one(f, d).map(|r| (index, r))
        })
        .collect();
    let regions: Vec<(usize, Span, Cascade)> = refined
        .iter()
        .flatten()
        .flat_map(|(f, r)| r.cascade_regions.iter().map(move |(s, k)| (*f, *s, *k)))
        .collect();
    let cascades: Vec<(usize, Span)> = refined
        .iter()
        .flatten()
        .flat_map(|(f, r)| r.cascades.iter().map(move |s| (*f, *s)))
        .collect();
    let mut out = Vec::new();
    let mut emitted: Vec<Span> = Vec::new();
    for (d, r) in diags.iter().zip(&refined) {
        match r {
            Some((_, r)) => {
                if emitted.contains(&r.span) {
                    continue; // one construct, one diagnostic
                }
                emitted.push(r.span);
                // ADR 0094 §4: no edit. Whether `||`, `else if` or deleting
                // the word was meant is not certain (ADR 0086).
                out.push(Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    r.span,
                    r.message.clone(),
                ));
            }
            None => {
                let is_cascade = (undefined_name(d).is_some()
                    && cascades
                        .iter()
                        .any(|(f, s)| files[*f].contains(d.primary.start) && *s == d.primary))
                    || regions.iter().any(|(f, region, kind)| {
                        files[*f].contains(d.primary.start) && is_cascade_in(d, *region, *kind)
                    });
                if !is_cascade {
                    out.push(d.clone());
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str, diags: Vec<Diagnostic>) -> Vec<Diagnostic> {
        refine(&[SourceFile { base: 0, src }], diags)
    }

    fn undefined(src: &str, name: &str, nth: usize) -> Diagnostic {
        // The nth occurrence of `name` as a whole word.
        let at = src
            .match_indices(name)
            .filter(|(i, _)| {
                let before = src[..*i].chars().last();
                let after = src[i + name.len()..].chars().next();
                !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
                    && !after.is_some_and(|c| c.is_alphanumeric() || c == '_')
            })
            .nth(nth)
            .unwrap()
            .0 as u32;
        Diagnostic::error(
            codes::UNDEFINED_NAME,
            Span::new(at, at + name.len() as u32),
            format!("undefined name `{name}`"),
        )
    }

    #[test]
    fn operator_words_are_refined_without_edits() {
        let src = "fn f() -> bool { let a = true\n let c = a or false\n return c }";
        let out = run(src, vec![undefined(src, "or", 0)]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].message, "Cave has no `or` operator; write `||`");
        assert!(out[0].fix.is_none());
        let src = "fn f() { let a = true\n if a and false { } }";
        let at = src.find("and").unwrap() as u32;
        let parse = Diagnostic::error(
            codes::UNEXPECTED_TOKEN,
            Span::new(at, at + 3),
            "expected `{` to begin a block, found identifier `and`",
        );
        let out = run(src, vec![parse]);
        assert_eq!(out[0].message, "Cave has no `and` operator; write `&&`");
        assert!(out[0].fix.is_none());
    }

    #[test]
    fn words_that_are_not_operator_positions_are_left_alone() {
        // A line-final word, a field selector and a path segment.
        for (src, word, nth) in [
            (
                "fn f() -> bool { let c = true or\n effect()\n return c }",
                "or",
                0,
            ),
            ("fn f() { print(p.not 5) }", "not", 0),
            ("fn f() { let c = x or::Yes }", "or", 0),
        ] {
            let d = undefined(src, word, nth);
            let out = run(src, vec![d.clone()]);
            assert_eq!(out[0].message, d.message, "{src}");
        }
    }

    #[test]
    fn elif_only_after_an_if_block() {
        let src = "fn f() { if false { } elif true { } }";
        let out = run(src, vec![undefined(src, "elif", 0)]);
        assert_eq!(out[0].message, "Cave has no `elif`; write `else if`");
        assert!(out[0].fix.is_none());
        let other = "fn f() { { } elif }";
        let out = run(other, vec![undefined(other, "elif", 0)]);
        assert_eq!(out[0].message, "undefined name `elif`");
    }

    #[test]
    fn for_loop_drops_only_its_header_words() {
        let src = "fn f() { for i in xs { print(i) } }";
        let diags = vec![
            undefined(src, "for", 0),
            undefined(src, "i", 0),
            undefined(src, "in", 0),
            undefined(src, "xs", 0),
            undefined(src, "i", 1),
        ];
        let messages: Vec<_> = run(src, diags).into_iter().map(|d| d.message).collect();
        assert_eq!(
            messages,
            [
                "this is not a `for` loop: after `in` write a range (`0..n`) or a sequence (`xs`, `&xs`); a file that uses `in` as a name has only range loops",
                "undefined name `xs`",
                "undefined name `i`",
            ]
        );
        // Split across lines: not the construct.
        let split = "fn f() { for\n i in xs }";
        let d = undefined(split, "for", 0);
        assert_eq!(run(split, vec![d.clone()])[0].message, d.message);
    }

    #[test]
    fn macro_drops_only_its_operand_error() {
        let src = "fn f() { println!(1) }";
        let at = src.find('1').unwrap() as u32;
        let operand = Diagnostic::error(
            codes::TYPE_MISMATCH,
            Span::new(at, at + 1),
            "expected `bool`, found an integer literal",
        );
        let out = run(src, vec![undefined(src, "println", 0), operand]);
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].message,
            "Cave has no macros; write `print(value)` instead of `println!`"
        );
        let src = "fn f() { m!(g(1)) }";
        let at = src.find('1').unwrap() as u32;
        let nested = Diagnostic::error(
            codes::TYPE_MISMATCH,
            Span::new(at, at + 1),
            "expected `bool`, found an integer literal",
        );
        let out = run(src, vec![undefined(src, "m", 0), nested]);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn method_call_message_and_span() {
        let src = "fn f() { print((x . items).len()) }";
        let at = src.find(")) }").unwrap() as u32;
        let d = Diagnostic::error(
            codes::UNEXPECTED_TOKEN,
            Span::new(at, at + 1),
            "expected an expression, found `)`",
        );
        let out = run(src, vec![d]);
        assert_eq!(
            out[0].message,
            "Cave has no method calls; call `len` as a function and pass `(x . items)` as an argument"
        );
        let start = src.find("(x . items)").unwrap() as u32;
        assert_eq!(
            out[0].primary,
            Span::new(start, start + "(x . items).len()".len() as u32)
        );
        // `p.x ()`: a field read and an empty group.
        let src = "fn f() { return p.x () }";
        let at = src.find(") }").unwrap() as u32;
        let d = Diagnostic::error(
            codes::UNEXPECTED_TOKEN,
            Span::new(at, at + 1),
            "expected an expression, found `)`",
        );
        assert_eq!(run(src, vec![d.clone()])[0].message, d.message);
    }
}
