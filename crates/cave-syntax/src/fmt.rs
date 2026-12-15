//! `cave fmt` (ADR 0230): canonical layout that changes only whitespace.
//!
//! Cave ends a statement at a line break (see [`crate::lexer`]), so this
//! formatter never moves a token to another line. It rewrites only:
//!
//! - each line's indentation: four spaces per open `{`, `(` or `[`, less one
//!   level for each closer that begins the line, plus one level for a line
//!   that continues an expression whose previous line ended with an
//!   operator;
//! - trailing whitespace, which is removed;
//! - blank lines: none at the start or end of the file, and at most one in
//!   a row;
//! - the end of the file, which is one newline.
//!
//! The interior of a line (spacing between tokens), comments' text and
//! string literals are untouched. A line that begins inside a block comment
//! keeps its own indentation.
//!
//! The result is checked: the original and the formatted source must lex to
//! the same token kinds, in the same order (statement ends included).
//! Otherwise the source is returned unchanged with an error, so a bug here
//! cannot change a program.

use crate::lexer::Lexer;
use crate::token::TokenKind;
use cave_diagnostics::Diagnostics;

/// Why a file was not formatted.
#[derive(Debug, PartialEq, Eq)]
pub enum FmtError {
    /// The file does not lex and parse cleanly; formatting is refused so
    /// that a layout rule never has to guess at broken source.
    Syntax(usize),
    /// A carriage return: Cave source uses `\n` line ends.
    CarriageReturn,
    /// The formatted text lexed differently (an internal error).
    TokensChanged,
}

/// Lay out `src` canonically. `Ok` holds the formatted source, which may
/// equal `src`.
pub fn format_source(src: &str) -> Result<String, FmtError> {
    if src.contains('\r') {
        return Err(FmtError::CarriageReturn);
    }
    let mut diags = Diagnostics::new();
    let _ = crate::parse(src, &mut diags);
    if diags.has_errors() {
        return Err(FmtError::Syntax(
            diags
                .iter()
                .filter(|d| d.severity == cave_diagnostics::Severity::Error)
                .count(),
        ));
    }
    let out = layout(src);
    if token_kinds(&out) != token_kinds(src) {
        return Err(FmtError::TokensChanged);
    }
    Ok(out)
}

/// Each token's kind and whether a line break comes before it: the parser
/// reads both (statement ends and `line_starts`), and layout may change
/// neither.
fn token_kinds(src: &str) -> Vec<(TokenKind, bool)> {
    let mut diags = Diagnostics::new();
    // `None` before the first token: blank lines at the start of the file
    // are layout, not a break between tokens.
    let mut prev_end: Option<usize> = None;
    Lexer::new(src, &mut diags)
        .tokenize()
        .into_iter()
        .map(|t| {
            let start = (t.span.start as usize).min(src.len());
            // Likewise blank lines and the newline at the end of the file.
            let broken = t.kind != TokenKind::Eof
                && prev_end
                    .is_some_and(|end| src.as_bytes()[end.min(start)..start].contains(&b'\n'));
            let end = (t.span.end as usize).min(src.len());
            prev_end = Some(prev_end.map_or(end, |p| p.max(end)));
            (t.kind, broken)
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Code,
    BlockComment,
}

/// Each line's indentation level, or `None` for a line that begins inside a
/// block comment (kept as written).
///
/// An opening bracket's contents sit one level deeper than the line that
/// opened it, so two openers on one line (`Ok(v) => { match v {`) indent
/// their contents by one level, not two. A line that begins with closers
/// takes the level of the line that opened the last of them. A line that
/// continues an expression outside any `(` or `[` (the previous line ended
/// with a binary operator) is one level deeper.
fn levels(src: &str) -> Vec<Option<usize>> {
    let mut out = Vec::new();
    // Open brackets: the bracket, the level of its contents, and the
    // anchor of the line that opened it (below).
    let mut stack: Vec<(char, usize, usize)> = Vec::new();
    let mut state = State::Code;
    let mut prev_continues = false;
    // The previous code line's anchor: a continuation line belongs to the
    // same statement, so a `{` at its end (`if a > 0 ||\n    b > 0 {`)
    // indents the body from the statement, not from the continuation.
    let mut prev_anchor = 0;
    for text in src.split('\n') {
        let chars: Vec<char> = text.chars().collect();
        let in_comment = state == State::BlockComment;
        // Pass 1: the line's level, from the closers that begin it, and its
        // anchor: the level of the statement it belongs to. A line inside
        // `(` or `[` has the anchor of the line that opened them, so a `{`
        // opened there (`fn f(a: i32,\n    b: i32) -> i32 {`) indents its
        // contents from the statement, not from the continuation.
        let mut anchor = match stack.last() {
            None => 0,
            Some(&('{', contents, _)) => contents,
            Some(&(_, _, opener)) => opener,
        };
        let level = if in_comment {
            // Kept as written; code after its `*/` opens brackets from
            // the enclosing level.
            None
        } else {
            let mut depth = stack.len();
            for &c in chars.iter().skip_while(|c| c.is_whitespace()) {
                match c {
                    '}' | ')' | ']' if depth > 0 => depth -= 1,
                    c if c.is_whitespace() => {}
                    _ => break,
                }
            }
            let closes = depth < stack.len();
            let base = match depth {
                0 => 0,
                d => stack[d - 1].1,
            };
            let in_parens = depth > 0 && stack[depth - 1].0 != '{';
            let blank = chars.iter().all(|c| c.is_whitespace());
            let continuation = prev_continues && !closes && !in_parens && !blank;
            let level = if continuation { base + 1 } else { base };
            anchor = if in_parens {
                stack[depth - 1].2
            } else if continuation {
                prev_anchor
            } else {
                level
            };
            Some(level)
        };
        // Pass 2: brackets, comments and literals, for the lines after.
        let mut last_code = None;
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if state == State::BlockComment {
                if c == '*' && chars.get(i + 1) == Some(&'/') {
                    state = State::Code;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            match c {
                '/' if chars.get(i + 1) == Some(&'/') => break,
                '/' if chars.get(i + 1) == Some(&'*') => {
                    state = State::BlockComment;
                    i += 2;
                    continue;
                }
                '"' | '\'' => {
                    // A string or character literal ends on its line (E0004
                    // otherwise, and the file would not have parsed).
                    i += 1;
                    while i < chars.len() && chars[i] != c {
                        if chars[i] == '\\' {
                            i += 1;
                        }
                        i += 1;
                    }
                    last_code = Some(c);
                    i += 1;
                    continue;
                }
                '{' => stack.push((c, anchor + 1, anchor + 1)),
                '(' | '[' => stack.push((c, level.unwrap_or(anchor) + 1, anchor)),
                '}' | ')' | ']' => {
                    stack.pop();
                }
                _ => {}
            }
            if !c.is_whitespace() {
                last_code = Some(c);
            }
            i += 1;
        }
        if last_code.is_some() {
            prev_continues = continues(last_code);
            prev_anchor = anchor;
        }
        out.push(level);
    }
    out
}

/// Whether a line ending in `last` continues on the next line: Cave joins
/// the next line to an expression that ends with a binary operator
/// (`+`, `==`, `&&`, `=` and the like). `<` and `>` are left out: a line
/// ending in `->`, `=>` or a generic type's `>` does not continue.
fn continues(last: Option<char>) -> bool {
    matches!(
        last,
        Some('+' | '-' | '*' | '/' | '%' | '=' | '&' | '|' | '^')
    )
}

fn layout(src: &str) -> String {
    let levels = levels(src);
    let mut out = String::with_capacity(src.len());
    let mut blank_run = 0usize;
    let mut started = false;
    for (text, level) in src.split('\n').zip(levels) {
        let trimmed = text.trim_end();
        let Some(level) = level else {
            // Inside a block comment: keep the text, drop trailing spaces.
            out.push_str(trimmed);
            out.push('\n');
            started = true;
            blank_run = 0;
            continue;
        };
        let content = trimmed.trim_start();
        if content.is_empty() {
            if started {
                blank_run += 1;
            }
            continue;
        }
        if blank_run > 0 {
            out.push('\n');
        }
        blank_run = 0;
        started = true;
        for _ in 0..level {
            out.push_str("    ");
        }
        out.push_str(content);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(src: &str) -> String {
        format_source(src).expect("formats")
    }

    #[test]
    fn reindents_blocks_and_trims() {
        let src = "fn main() -> i32 {\n  let x = 1   \n\n\n        if x == 1 {\n print(x)\n}\n  return 0\n}\n\n\n";
        assert_eq!(
            fmt(src),
            "fn main() -> i32 {\n    let x = 1\n\n    if x == 1 {\n        print(x)\n    }\n    return 0\n}\n"
        );
    }

    #[test]
    fn continuation_and_brackets() {
        let src = "fn f(a: i32,\nb: i32) -> i32 {\nlet t = a +\nb\nreturn g(\na,\nb,\n)\n}\n";
        assert_eq!(
            fmt(src),
            "fn f(a: i32,\n    b: i32) -> i32 {\n    let t = a +\n        b\n    return g(\n        a,\n        b,\n    )\n}\n"
        );
    }

    #[test]
    fn comments_and_strings_are_kept() {
        let src = "// head  \nfn main() -> i32 {\n/* a\n   b { */\n  let s = \"{ // not a comment\"\n      // note\n  return 0 // tail\n}\n";
        assert_eq!(
            fmt(src),
            "// head\nfn main() -> i32 {\n    /* a\n   b { */\n    let s = \"{ // not a comment\"\n    // note\n    return 0 // tail\n}\n"
        );
    }

    #[test]
    fn multiline_condition_and_code_after_block_comment() {
        let src = "fn f(a: i32, b: i32) -> i32 {\nif a > 0 ||\nb > 0 {\nprint(1)\n} else {\nprint(2)\n}\nif true {\n/* c\n*/ if a > 0 {\nprint(3)\n}\n}\nreturn 0\n}\n";
        assert_eq!(
            fmt(src),
            "fn f(a: i32, b: i32) -> i32 {\n    if a > 0 ||\n        b > 0 {\n        print(1)\n    } else {\n        print(2)\n    }\n    if true {\n        /* c\n*/ if a > 0 {\n            print(3)\n        }\n    }\n    return 0\n}\n"
        );
    }

    #[test]
    fn idempotent_and_refuses_broken_source() {
        let src = "fn main() -> i32 {\nreturn 0\n}\n";
        let once = fmt(src);
        assert_eq!(fmt(&once), once);
        assert_eq!(fmt("\n\nfn main() -> i32 {\nreturn 0\n}\n\n\n"), once);
        assert_eq!(fmt("fn main() -> i32 {\nreturn 0\n}"), once);
        assert!(matches!(
            format_source("fn main( {\n"),
            Err(FmtError::Syntax(_))
        ));
        assert_eq!(
            format_source("fn main() -> i32 {\r\n return 0\r\n}\r\n"),
            Err(FmtError::CarriageReturn)
        );
    }
}
