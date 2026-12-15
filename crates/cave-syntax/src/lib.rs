//! Lexing, parsing, and the AST for the Cave language (M1 subset).
//!
//! The entry point is [`parse`], which lexes and parses a source string into a
//! [`ast::Module`], pushing any diagnostics into the provided sink. Parsing is
//! error-tolerant: it returns a (possibly partial) module alongside the
//! diagnostics so later phases can still run on the well-formed parts.
#![forbid(unsafe_code)]

pub mod ast;
pub mod fmt;
pub mod lexer;
pub mod parser;
pub mod refine;
pub mod token;

use cave_diagnostics::Diagnostics;

/// Lex and parse `src` into a [`ast::Module`], recording diagnostics.
///
/// The returned module reflects everything that parsed successfully even when
/// `diags.has_errors()` is true.
pub fn parse(src: &str, diags: &mut Diagnostics) -> ast::Module {
    parse_with_base(src, 0, diags)
}

/// Parse a module whose source begins at global byte offset `base` in a
/// multi-file program's concatenated source (ADR 0017), so every span is
/// globally correct for one combined `SourceMap`.
pub fn parse_with_base(src: &str, base: usize, diags: &mut Diagnostics) -> ast::Module {
    let mut parsed_diags = Diagnostics::new();
    let module = parse_unvalidated(src, base, &mut parsed_diags);
    let items = parsed_diags.into_vec();
    let errors: Vec<String> = items
        .iter()
        .filter(|d| d.severity == cave_diagnostics::Severity::Error)
        .map(|d| d.message.clone())
        .collect();
    // Past the CLI's validation budget (64) none of the comma fixes would
    // be shown, and validating each re-parses the file: drop them unchecked
    // (review of 721b8b1: 500 missing commas took 14s).
    let comma_fixes = items
        .iter()
        .filter(|d| d.fix.as_ref().is_some_and(is_comma_fix))
        .count();
    for mut diagnostic in items {
        if let Some(fix) = &diagnostic.fix {
            if (comma_fixes > 64 && is_comma_fix(fix))
                || !fix_is_valid(src, base, fix, &diagnostic.message, &errors)
            {
                diagnostic.fix = None;
            }
        }
        diags.push(diagnostic);
    }
    module
}

/// An inserted `,` (a missing comma at a line end).
fn is_comma_fix(fix: &cave_diagnostics::Fix) -> bool {
    matches!(fix.edits.as_slice(), [e] if e.replacement == "," && e.span.start == e.span.end)
}

/// The parser offers two kinds of edit: `let mut` -> `var` (the adjacent
/// tokens only, never erasing a comment between them) and a missing closing
/// delimiter, kept only when the edited source parses.
///
/// A missing `,` at a line end (one inserted `,`) is also kept when the
/// edited source's only parse errors are others the original had: with
/// several missing commas no single insertion parses alone, and the CLI's
/// re-check certifies them together (review of 6aeccc1).
fn fix_is_valid(
    src: &str,
    base: usize,
    fix: &cave_diagnostics::Fix,
    message: &str,
    errors: &[String],
) -> bool {
    let [edit] = fix.edits.as_slice() else {
        return false;
    };
    let start = (edit.span.start as usize).checked_sub(base);
    let end = (edit.span.end as usize).checked_sub(base);
    let (Some(start), Some(end)) = (start, end) else {
        return false;
    };
    if start > end || src.get(start..end).is_none() {
        return false;
    }
    if edit.replacement == "var" && start < end {
        return src[start..end]
            .strip_prefix("let")
            .and_then(|s| s.strip_suffix("mut"))
            .is_some_and(|gap| gap.chars().all(char::is_whitespace));
    }
    let mut edited = src.to_owned();
    edited.replace_range(start..end, &edit.replacement);
    let mut validation_diags = Diagnostics::new();
    parse_unvalidated(&edited, base, &mut validation_diags);
    if !validation_diags.has_errors() {
        return true;
    }
    if edit.replacement != "," || start != end {
        return false;
    }
    let mut allowed: Vec<&str> = errors.iter().map(String::as_str).collect();
    let Some(i) = allowed.iter().position(|m| *m == message) else {
        return false;
    };
    allowed.remove(i);
    let ok = validation_diags
        .iter()
        .filter(|d| d.severity == cave_diagnostics::Severity::Error)
        .all(|d| match allowed.iter().position(|m| *m == d.message) {
            Some(i) => {
                allowed.remove(i);
                true
            }
            None => false,
        });
    ok
}

fn parse_unvalidated(src: &str, base: usize, diags: &mut Diagnostics) -> ast::Module {
    let tokens = lexer::Lexer::with_base(src, base, diags).tokenize();
    let line_starts = line_starts(src, base, &tokens);
    parser::Parser::new(tokens, diags)
        .with_line_starts(line_starts)
        .parse_module()
}

/// For each token, whether a newline separates it from the previous token
/// that has width (automatic terminators are zero-width), so statement
/// recovery can tell a keyword that begins a line from one in mid-line.
fn line_starts(src: &str, base: usize, tokens: &[token::Token]) -> Vec<bool> {
    let mut prev_end = base;
    tokens
        .iter()
        .map(|t| {
            let (start, end) = (t.span.start as usize, t.span.end as usize);
            let begins = src
                .get(prev_end.saturating_sub(base)..start.saturating_sub(base))
                .is_some_and(|gap| gap.contains('\n'));
            if end > start {
                prev_end = end;
            }
            begins
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cave_diagnostics::{codes, Diagnostic, Span};

    #[test]
    fn validation_uses_local_source_and_preserves_existing_diagnostics() {
        let mut diags = Diagnostics::new();
        diags.push(Diagnostic::error(
            codes::UNEXPECTED_TOKEN,
            Span::new(0, 0),
            "existing",
        ));
        parse_with_base("fn main() -> i32 { return 0\n", 100, &mut diags);
        let items: Vec<_> = diags.iter().collect();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].message, "existing");
        let edit = &items[1].fix.as_ref().unwrap().edits[0];
        assert!(edit.span.start >= 100);
        assert_eq!(edit.replacement, "}");
    }
}
