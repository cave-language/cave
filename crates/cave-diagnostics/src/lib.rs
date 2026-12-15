//! Diagnostics, source spans, and the stable error-code registry for Cave.
//!
//! This crate is backend- and frontend-agnostic. It owns the notion of a
//! byte-offset [`Span`], a [`SourceMap`] that can translate offsets into
//! line/column positions, and a [`Diagnostic`] type with a stable
//! [`DiagnosticId`]. Error codes are deliberately stable strings (`E0001`,
//! ...) so that tooling and `cave explain` can rely on them.
#![forbid(unsafe_code)]

use std::fmt;

/// A half-open byte range `[start, end)` into a single source file.
///
/// Offsets are byte offsets, not character offsets. The [`SourceMap`] is
/// responsible for turning them into human-facing line/column numbers.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub const fn new(start: u32, end: u32) -> Span {
        Span { start, end }
    }

    /// A zero-width span, useful for synthesized nodes and EOF.
    pub const fn point(at: u32) -> Span {
        Span { start: at, end: at }
    }

    /// The smallest span covering both `self` and `other`.
    pub fn to(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }

    pub fn len(self) -> u32 {
        self.end.saturating_sub(self.start)
    }

    pub fn is_empty(self) -> bool {
        self.start >= self.end
    }
}

impl fmt::Debug for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}..{}", self.start, self.end)
    }
}

/// A 1-based line/column location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineCol {
    pub line: u32,
    pub col: u32,
}

/// One source file within a program's combined offset space.
#[derive(Clone)]
struct Segment {
    name: String,
    /// Global byte offset where this file's source begins.
    base: u32,
    src: String,
    /// Byte offset (local to `src`) of the start of each line.
    line_starts: Vec<u32>,
}

/// Maps global byte offsets to (file, line, column). A single-file program has
/// one segment at base 0; a multi-file program (ADR 0017) has one segment per
/// file over a concatenated offset space.
#[derive(Clone)]
pub struct SourceMap {
    segments: Vec<Segment>,
}

fn line_starts_of(src: &str) -> Vec<u32> {
    let mut v = vec![0u32];
    for (i, b) in src.bytes().enumerate() {
        if b == b'\n' {
            v.push((i as u32) + 1);
        }
    }
    v
}

impl SourceMap {
    pub fn new(name: impl Into<String>, src: impl Into<String>) -> SourceMap {
        let src = src.into();
        SourceMap {
            segments: vec![Segment {
                name: name.into(),
                base: 0,
                line_starts: line_starts_of(&src),
                src,
            }],
        }
    }

    /// Add another file to the map, beginning at global offset `base`.
    pub fn add_file(&mut self, name: impl Into<String>, base: u32, src: impl Into<String>) {
        let src = src.into();
        self.segments.push(Segment {
            name: name.into(),
            base,
            line_starts: line_starts_of(&src),
            src,
        });
    }

    fn segment_of(&self, offset: u32) -> &Segment {
        // The segment with the largest base <= offset.
        let mut best = &self.segments[0];
        for s in &self.segments {
            if s.base <= offset && s.base >= best.base {
                best = s;
            }
        }
        best
    }

    /// Every file's global base and source, in the order added.
    pub fn files(&self) -> impl Iterator<Item = (u32, &str)> {
        self.segments.iter().map(|s| (s.base, s.src.as_str()))
    }

    /// Each segment's file name, base and source, in load order.
    pub fn named_files(&self) -> impl Iterator<Item = (&str, u32, &str)> {
        self.segments
            .iter()
            .map(|s| (s.name.as_str(), s.base, s.src.as_str()))
    }

    /// The base and retained source of the segment selected for an offset.
    pub fn segment_source(&self, offset: u32) -> (u32, &str) {
        let segment = self.segment_of(offset);
        (segment.base, &segment.src)
    }

    /// The name of the first file (for headers that are not span-specific).
    pub fn name(&self) -> &str {
        &self.segments[0].name
    }

    /// The file name containing a given global offset.
    pub fn name_at(&self, offset: u32) -> &str {
        &self.segment_of(offset).name
    }

    pub fn source(&self) -> &str {
        &self.segments[0].src
    }

    /// Translate a global byte offset into a 1-based line/column within its file.
    pub fn locate(&self, offset: u32) -> LineCol {
        let seg = self.segment_of(offset);
        let local = offset.saturating_sub(seg.base);
        let line_idx = match seg.line_starts.binary_search(&local) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let line_start = seg.line_starts[line_idx];
        // Count characters as UTF-8 lead bytes, so an offset inside a
        // character cannot panic (a `str` slice there would).
        let end = local.min(seg.src.len() as u32) as usize;
        let col = seg.src.as_bytes()[(line_start as usize).min(end)..end]
            .iter()
            .filter(|&&b| (b & 0xC0) != 0x80)
            .count() as u32;
        LineCol {
            line: (line_idx as u32) + 1,
            col: col + 1,
        }
    }

    /// Translate a global byte offset into 1-based file-local byte coordinates.
    pub fn locate_bytes(&self, offset: u32) -> LineCol {
        let seg = self.segment_of(offset);
        let local = offset.saturating_sub(seg.base).min(seg.src.len() as u32);
        let line_idx = match seg.line_starts.binary_search(&local) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        LineCol {
            line: line_idx as u32 + 1,
            col: local - seg.line_starts[line_idx] + 1,
        }
    }

    /// The full text of the line containing `offset` and that line's **global**
    /// start offset (so caret math stays in the global space).
    fn line_text(&self, offset: u32) -> (&str, u32) {
        let seg = self.segment_of(offset);
        let local = offset.saturating_sub(seg.base);
        let line_idx = match seg.line_starts.binary_search(&local) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let start = seg.line_starts[line_idx] as usize;
        let end = seg
            .line_starts
            .get(line_idx + 1)
            .map(|&s| s as usize - 1)
            .unwrap_or(seg.src.len());
        (
            &seg.src[start..end.min(seg.src.len())],
            seg.base + start as u32,
        )
    }
}

/// Severity of a diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Note,
}

impl Severity {
    fn label(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Note => "note",
        }
    }
}

/// A stable diagnostic identifier such as `E0001`.
///
/// Codes are grouped by phase: `E00xx` lexing, `E01xx` parsing, `E02xx` name
/// resolution, `E03xx` type checking. New codes must be appended, never
/// renumbered, because external tooling and documentation depend on them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiagnosticId(pub &'static str);

impl fmt::Display for DiagnosticId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// A secondary annotation attached to a diagnostic.
#[derive(Clone, Debug)]
pub struct Label {
    pub span: Span,
    pub message: String,
}

/// One source edit: replace the text covered by `span` with `replacement`. A
/// zero-width `span` (start == end) is an insertion at that point.
#[derive(Clone, Debug)]
pub struct Edit {
    pub span: Span,
    pub replacement: String,
}

/// A machine-applicable repair the compiler is confident is the precise fix for a
/// diagnostic (e.g. inserting a token the parser unambiguously expected). Only
/// attached where the correct edit is unambiguous; most diagnostics carry none.
#[derive(Clone, Debug)]
pub struct Fix {
    pub rationale: String,
    pub edits: Vec<Edit>,
}

/// A single diagnostic with a primary span and optional secondary labels/notes, and
/// an optional precise machine-applicable `fix`.
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub id: DiagnosticId,
    pub severity: Severity,
    pub message: String,
    pub primary: Span,
    pub labels: Vec<Label>,
    pub notes: Vec<String>,
    pub fix: Option<Fix>,
    /// A hint that is reported only when the set holds no error (ADR 0225):
    /// beside an error it is usually about the same broken line.
    pub only_without_errors: bool,
}

impl Diagnostic {
    /// A non-fatal diagnostic: reported, but the program still checks,
    /// builds and runs (ADR 0170).
    pub fn warning(id: DiagnosticId, span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            severity: Severity::Warning,
            ..Diagnostic::error(id, span, message)
        }
    }

    pub fn error(id: DiagnosticId, span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            id,
            severity: Severity::Error,
            message: message.into(),
            primary: span,
            labels: Vec::new(),
            notes: Vec::new(),
            fix: None,
            only_without_errors: false,
        }
    }

    /// Attach a precise machine-applicable repair.
    pub fn with_fix(mut self, fix: Fix) -> Diagnostic {
        self.fix = Some(fix);
        self
    }

    pub fn with_label(mut self, span: Span, message: impl Into<String>) -> Diagnostic {
        self.labels.push(Label {
            span,
            message: message.into(),
        });
        self
    }

    /// Report this hint only when no error is reported with it.
    pub fn only_without_errors(mut self) -> Diagnostic {
        self.only_without_errors = true;
        self
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Diagnostic {
        self.notes.push(note.into());
        self
    }

    /// Render a human-facing, multi-line representation against a source map.
    pub fn render(&self, sm: &SourceMap) -> String {
        let mut out = String::new();
        let loc = sm.locate(self.primary.start);
        out.push_str(&format!(
            "{}[{}]: {}\n",
            self.severity.label(),
            self.id,
            self.message
        ));
        out.push_str(&format!(
            "  --> {}:{}:{}\n",
            sm.name_at(self.primary.start),
            loc.line,
            loc.col
        ));
        render_snippet(&mut out, sm, self.primary, self.severity);
        for label in &self.labels {
            let lloc = sm.locate(label.span.start);
            out.push_str(&format!(
                "  --> {}:{}:{}: {}\n",
                sm.name_at(label.span.start),
                lloc.line,
                lloc.col,
                label.message
            ));
            render_snippet(&mut out, sm, label.span, Severity::Note);
        }
        for note in &self.notes {
            out.push_str(&format!("  = note: {note}\n"));
        }
        out
    }
}

fn render_snippet(out: &mut String, sm: &SourceMap, span: Span, sev: Severity) {
    let (line, line_start) = sm.line_text(span.start);
    let loc = sm.locate(span.start);
    let gutter = format!("{:>4}", loc.line);
    out.push_str(&format!("{gutter} | {line}\n"));
    // Build the caret line. Column is in scalar values; approximate the
    // underline width from the span length clamped to the visible line.
    let pad = (loc.col.saturating_sub(1)) as usize;
    let width = {
        let end = span.end.min(line_start + line.len() as u32);
        // Characters, not bytes: count UTF-8 lead bytes in the span.
        let from = (span.start.saturating_sub(line_start) as usize).min(line.len());
        let to = (end.saturating_sub(line_start) as usize).clamp(from, line.len());
        let n = line.as_bytes()[from..to]
            .iter()
            .filter(|&&b| (b & 0xC0) != 0x80)
            .count();
        n.max(1)
    };
    let caret = match sev {
        Severity::Error | Severity::Warning => "^".repeat(width),
        Severity::Note => "-".repeat(width),
    };
    out.push_str(&format!("     | {}{}\n", " ".repeat(pad), caret));
}

/// A sink that accumulates diagnostics across a compilation phase.
#[derive(Default)]
pub struct Diagnostics {
    items: Vec<Diagnostic>,
}

impl Diagnostics {
    pub fn new() -> Diagnostics {
        Diagnostics { items: Vec::new() }
    }

    pub fn push(&mut self, d: Diagnostic) {
        self.items.push(d);
    }

    pub fn has_errors(&self) -> bool {
        self.items.iter().any(|d| d.severity == Severity::Error)
    }

    /// The number of diagnostics pushed so far.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Remove each diagnostic pushed after the first `start` that repeats an
    /// earlier one from that range (same code, primary span and message).
    /// Nothing else is removed, so the set of errors stays the same.
    pub fn drop_repeats_since(&mut self, start: usize) {
        let mut kept: Vec<Diagnostic> = Vec::new();
        for d in self.items.drain(start.min(self.items.len())..) {
            if !kept
                .iter()
                .any(|k| k.id == d.id && k.primary == d.primary && k.message == d.message)
            {
                kept.push(d);
            }
        }
        self.items.extend(kept);
    }

    /// Take every diagnostic pushed after the first `len`: for a trial
    /// check whose findings are normally reported again by the real check.
    pub fn split_off(&mut self, len: usize) -> Vec<Diagnostic> {
        self.items.split_off(len.min(self.items.len()))
    }

    /// Whether any error was pushed after the first `start`.
    pub fn has_errors_since(&self, start: usize) -> bool {
        self.items
            .iter()
            .skip(start)
            .any(|d| d.severity == Severity::Error)
    }

    /// Append diagnostics taken earlier with `split_off`.
    pub fn restore(&mut self, ds: Vec<Diagnostic>) {
        self.items.extend(ds);
    }

    /// The diagnostic pushed at position `i`, to add a note found later.
    pub fn get_mut(&mut self, i: usize) -> Option<&mut Diagnostic> {
        self.items.get_mut(i)
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The diagnostics to report: all of them, except that a hint marked
    /// `only_without_errors` is left out when there is an error.
    pub fn iter(&self) -> impl Iterator<Item = &Diagnostic> {
        let errors = self.has_errors();
        self.items
            .iter()
            .filter(move |d| !(errors && d.only_without_errors))
    }

    /// As `iter`, by value.
    pub fn into_vec(self) -> Vec<Diagnostic> {
        let errors = self.has_errors();
        self.items
            .into_iter()
            .filter(|d| !(errors && d.only_without_errors))
            .collect()
    }

    /// Render all diagnostics, sorted by source position, into one string.
    pub fn render_all(&self, sm: &SourceMap) -> String {
        let mut sorted: Vec<&Diagnostic> = self.iter().collect();
        sorted.sort_by_key(|d| (d.primary.start, d.primary.end));
        let mut out = String::new();
        for d in sorted {
            out.push_str(&d.render(sm));
            out.push('\n');
        }
        out
    }
}

/// Stable diagnostic codes with a one-line explanation, powering `cave explain`.
///
/// Keep this list sorted and append-only.
pub mod codes {
    use super::DiagnosticId;

    macro_rules! codes {
        ($($name:ident = $code:literal => $explain:literal;)*) => {
            $( pub const $name: DiagnosticId = DiagnosticId($code); )*

            /// Return the one-line explanation for a code string, if known.
            pub fn explain(code: &str) -> Option<&'static str> {
                match code {
                    $( $code => Some($explain), )*
                    _ => None,
                }
            }

            /// All known (code, explanation) pairs.
            pub fn all() -> &'static [(&'static str, &'static str)] {
                &[ $( ($code, $explain), )* ]
            }
        };
    }

    codes! {
        // Lexing (E00xx)
        UNEXPECTED_CHAR   = "E0001" => "The lexer found a character that cannot begin any Cave token.";
        UNTERMINATED_COMMENT = "E0002" => "A block comment `/* ... */` was opened but never closed before end of file.";
        INT_LITERAL_TOO_LARGE = "E0003" => "An integer literal does not fit in the widest supported integer type (i64).";
        UNTERMINATED_STRING = "E0004" => "A string literal was opened with `\"` but not closed on the same line.";
        BAD_STRING_ESCAPE = "E0005" => "A string literal contains an unsupported or malformed escape sequence.";
        STRING_INVALID_UTF8 = "E0006" => "A string literal does not decode to valid UTF-8 (check `\\x` escapes).";
        BAD_CHAR_LITERAL  = "E0008" => "A character literal `'c'` must hold exactly one ASCII character or one escape (`\\n \\t \\r \\0 \\\\ \\' \\\" \\xHH`); its value is that byte. For other text, use a string literal.";
        NUMBER_FOLLOWED_BY_LETTER = "E0010" => "A number is followed directly by a letter, as in `1e3`, `0X10`, `0b102` or `5u8` (ADR 0198, 0235). Cave has no exponent-only or suffixed literals; hexadecimal, binary and octal literals take a lowercase prefix (`0x1f`, `0b101`, `0o17`) and only their base's digits. Before ADR 0198 `1e3` silently read as `1` followed by the name `e3`. Write an `f64` exponent with a decimal point (`1.0e3`), and a type with `as` or a typed binding (`let b: u8 = 5`).";
        FLOAT_LITERAL_OUT_OF_RANGE = "E0009" => "A floating-point literal is too large for `f64` (ADR 0195): its value rounds to infinity. Write a smaller value; no literal spells infinity or NaN.";
        SOURCE_INVALID_UTF8 = "E0007" => "A source file is not valid UTF-8. Cave source must be UTF-8: the error points at the first byte that does not begin or continue a UTF-8 character. Re-save the file as UTF-8, or write such bytes in a string literal with `\\x` escapes.";

        // Parsing (E01xx)
        UNEXPECTED_TOKEN  = "E0100" => "The parser expected a different token at this position.";
        EXPECTED_ITEM     = "E0101" => "Only item declarations (such as `fn`) may appear at the top level.";
        EXPECTED_TYPE     = "E0102" => "A type name (`i32`, `i64`, or `bool`) was expected here.";

        // Name resolution (E02xx)
        UNDEFINED_NAME    = "E0200" => "This name does not resolve to any binding or function in scope. Common causes: a misspelling; a function from another module called without its path (`m::f`) or a `use m::f`; or a habit from another language that Cave does not have, such as `break`, `continue`, or a bare `Ok(..)`/`Err(..)`/`Some(..)` call (write `Result::Ok(..)` after `use std::Result`). The diagnostic's notes name the fix when one is known.";
        DUPLICATE_DEF     = "E0201" => "A function or binding with this name is already defined in the same scope.";
        ASSIGN_TO_LET     = "E0202" => "`let` bindings are immutable; declare the binding with `var` to allow assignment.";
        RESERVED_NAME     = "E0203" => "This name is reserved by a Cave builtin and cannot be redefined.";
        NOT_ASSIGNABLE    = "E0204" => "The left-hand side of an assignment must be a mutable variable.";
        RESULT_DISCARDED  = "E0206" => "Warning, not an error: a call's `std::Result` is discarded by an expression statement, so its error is ignored silently (ADR 0190). Handle it with `match` or `?`; to ignore it on purpose, write `let _ = ...`.";
        VALUE_UNUSED      = "E0207" => "Warning, not an error: an expression statement computes a value and does nothing with it, such as `n` or `x == 1` on its own line (ADR 0225). Cave has no implicit return: a block does not yield its last expression, so write `return n` to return a value, and `x = 1` to assign.";
        ALWAYS_TRAPS      = "E0208" => "Warning, not an error: an operation whose operands are literals traps whenever it runs (ADR 0243): an index that is out of bounds for a fixed array (`a[5]` on `[i32; 3]`), or an integer division or remainder by a literal `0`. The program is still accepted, because the code may never run; reaching it stops the program with a runtime error. Use an index from 0 to the length minus 1, or test the divisor first.";
        TYPE_PARAM_HIDES_TYPE = "E0205" => "Warning, not an error: a generic function's or enum's type parameter has the same name as a struct or enum in scope. Inside that function or enum the name means the type parameter (ADR 0170), so the struct or enum cannot be named there. Rename the parameter (for example `T` to `U`) to use both.";

        // Type checking (E03xx)
        TYPE_MISMATCH     = "E0300" => "An expression has a type that is not allowed in this position.";
        COND_NOT_BOOL     = "E0301" => "The condition of an `if` or `while` must have type `bool`.";
        INT_OUT_OF_RANGE  = "E0302" => "An integer literal is outside the valid range of its inferred type.";
        BAD_OPERAND       = "E0303" => "An operator was applied to an operand of the wrong type.";
        ARG_COUNT         = "E0304" => "A call passed the wrong number of arguments.";
        RETURN_MISMATCH   = "E0305" => "A `return` value does not match the function's declared return type.";
        MISSING_RETURN    = "E0306" => "A value-returning function can reach its end without returning a value.";
        BAD_MAIN          = "E0307" => "`main` must have the signature `fn main() -> i32`.";
        UNIT_AS_VALUE     = "E0308" => "A unit-typed expression (a call returning nothing) cannot be used as a value.";
        CMP_MISMATCH      = "E0309" => "The two sides of a comparison have incompatible types.";
        NO_MAIN           = "E0310" => "Building or running a program requires a `fn main() -> i32`.";

        // Aggregates (E03xx continued)
        UNKNOWN_TYPE      = "E0311" => "A type name does not resolve to a primitive or a declared struct.";
        BAD_ARRAY_LEN     = "E0312" => "An array length must be at least 1 and fit in a 32-bit count.";
        RECURSIVE_TYPE    = "E0313" => "A struct or enum contains itself by value, which would require infinite size. Hold the inner values in a sequence (`kids: [Node]`), which has a fixed size.";
        DUP_FIELD         = "E0314" => "A struct declares two fields with the same name.";
        NOT_A_PLACE       = "E0315" => "This expression cannot be assigned, borrowed, or projected (field or index) here: it is not a place (a variable, field, element, or dereference), or it is a place this version does not allow, such as a borrow of a field inside a sequence element, an index inside one, or an owning field of one (borrow the element with `&s[i]` first; a copyable field `s[i].f` is read and assigned directly, ADR 0219) or a `str` byte. The same code covers reading an owning element out of a sequence by value (borrow it with `&s[i]`), a function name used as a value, and a conversion such as `to_bytes` given something that is not a place, such as a string literal, a call or `&s` (bind a string literal first: `let s = \"...\"`, then `to_bytes(s)`).";
        NO_SUCH_FIELD     = "E0316" => "The field being accessed does not exist on this struct type.";
        FIELD_ON_NON_STRUCT = "E0317" => "Field access requires a struct value.";
        NOT_INDEXABLE     = "E0318" => "Indexing requires an array value.";
        INDEX_NOT_INT     = "E0319" => "An array index must be an integer.";
        STRUCT_LIT        = "E0320" => "A struct literal must set each field exactly once, with no unknown fields.";
        ARRAY_LEN_MISMATCH = "E0321" => "An array literal's length does not match its expected type.";
        ELEM_TYPE_MISMATCH = "E0322" => "The elements of an array literal have differing types.";
        UNKNOWN_STRUCT    = "E0323" => "A struct literal names a struct that does not exist.";
        LOOP_CONTROL_OUTSIDE_LOOP = "E0324" => "`break` or `continue` appears outside the body of a `while` loop.";
        CALL_MAIN         = "E0325" => "`main` is the program's entry point and cannot be called; move its body into another function and call that.";
        CONST_NOT_COMPUTABLE = "E0326" => "A constant's value must be computable when the program is checked (ADR 0234): it may use literals, other constants, parentheses and the arithmetic, bitwise, comparison and logical operators, and the computation must not stop the program (division by zero, a shift count out of range). Calls, variables, casts and `f64` arithmetic are not allowed in a constant.";
        CONST_CYCLE       = "E0327" => "A constant's value depends on itself, directly or through other constants (ADR 0234).";
        CONST_TYPE        = "E0328" => "A constant's type must be `i32`, `i64`, `u8`, `bool` or `f64` (ADR 0234).";

        // References and borrows (E04xx)
        BORROW_NOT_PLACE  = "E0400" => "Only a place (a variable, field, or element) can be borrowed.";
        CONFLICT_BORROW   = "E0401" => "This borrow conflicts with another borrow that is still live.";
        ASSIGN_WHILE_BORROWED = "E0402" => "A place cannot be assigned, modified (`push`, `pop`, `s[i] = v`), or moved while a borrow of it is live. Also used when `push` or `pop` is applied to an immutable `let` sequence (declare it with `var`).";
        USE_WHILE_MUT_BORROWED = "E0403" => "A place cannot be used while it is mutably borrowed.";
        MUTATE_SHARED_REF = "E0404" => "A shared reference `&T` cannot be written through; use `&mut`.";
        MOVE_EXCLUSIVE_REF = "E0405" => "An exclusive reference `&mut T` cannot be copied or moved; dereference it with `*`.";
        REF_IN_AGGREGATE  = "E0407" => "Reference types are not allowed in struct fields or array elements (they could escape).";
        BORROW_OF_NON_MUT = "E0408" => "`&mut` requires a mutable place; the binding is an immutable `let`.";
        BORROW_POSITION   = "E0409" => "A reference may only be created in a `let` binding or as a function argument.";
        DEREF_NON_REF     = "E0410" => "Only a reference value can be dereferenced with `*`.";
        BORROW_OF_REFERENCE = "E0411" => "A reference cannot itself be borrowed (no references to references).";
        REF_RETURN        = "E0412" => "Reference return types are not allowed (a reference could outlive its referent).";
        VAR_REFERENCE     = "E0413" => "Reference bindings must be `let`; reseatable (`var`) references are not supported.";
        OUTLIVES_REFERENT = "E0414" => "A value is dropped while a borrow of it is still held: a byte slice (or a value containing one) was copied or assigned into a binding that lives longer than the buffer it views. Keep the slice in the buffer's own scope, or declare the buffer in the outer scope.";

        // Ownership, moves, and initialization (E05xx)
        USE_AFTER_MOVE    = "E0500" => "A value is used after it has been moved; ownership was transferred elsewhere.";
        MAYBE_UNINIT      = "E0501" => "A value may be used before it is initialized on some control-flow path.";
        COPY_MOVE_ONLY    = "E0502" => "A move-only value cannot be copied; it must be moved (used at most once).";
        PARTIAL_MOVE      = "E0503" => "Moving a single field or element out of an aggregate is not supported.";
        MOVE_WHILE_BORROWED = "E0504" => "A value cannot be moved while it is borrowed.";
        CONDITIONAL_OWNERSHIP = "E0505" => "No longer reported (ADR 0181). It rejected an owning value owned on only some paths where it must be cleaned up; such a value now gets a drop flag and is dropped exactly once on the paths that still own it. The code is kept and never reused.";
        SEQ_IN_AGGREGATE  = "E0506" => "Owning fixed-array elements, File sequence elements, and direct move-only enum fields or elements are not supported. Owning struct fields are allowed, as are supported owning sequence elements: owning structs, str, bytes, and nested sequences.";
        SEQ_ELEM_NOT_COPYABLE = "E0507" => "This code is retained for the historical copyable-only sequence element rule; the current compiler does not emit it.";
        SEQ_TYPE_UNINFERRED = "E0508" => "The element type of `seq_new()` cannot be inferred; add a type annotation.";
        OWNING_VALUE_DISCARDED = "E0509" => "An owning value produced by an expression statement would be discarded (and leak); bind it to a `let`/`var`.";
        MOVE_OUT_OF_REFERENCE = "E0510" => "A move-only value cannot be moved out through a reference (`*r`, or `match *r` on an owning enum); the referent stays owned by its owner.";
        MODULE_NOT_FOUND  = "E0600" => "A referenced module's source file could not be found under any source root.";
        UNKNOWN_MODULE    = "E0601" => "A `use` or qualified reference names a module that is not available.";
        NOT_PUBLIC        = "E0602" => "The referenced item exists but is not `pub`, or does not exist in that module.";
        IMPORT_COLLISION  = "E0603" => "An imported name collides with a local declaration or another import.";
        MODULE_CYCLE      = "E0604" => "Modules form an import cycle.";
        UNDECLARED_DEPENDENCY = "E0605" => "Retired (ADR 0034): an undeclared dependency no longer resolves in the importer's scope, so it is caught as E0600/E0601. Code reserved, not recycled.";
        NOT_AN_ENUM       = "E0700" => "A `match` subject must be an enum (tagged union).";
        MATCH_NOT_EXHAUSTIVE = "E0701" => "A `match` must cover every variant of the enum exactly once, by an arm naming it or by a final `_` arm.";
        UNKNOWN_VARIANT   = "E0702" => "The enum has no variant with this name.";
        DUPLICATE_MATCH_ARM = "E0703" => "A `match` arm repeats a variant already covered: a second arm for one variant, an arm after the `_` arm, or a `_` arm when every variant is already covered.";
        VARIANT_ARITY     = "E0704" => "A variant construction or pattern has the wrong number of payload fields.";
        AMBIGUOUS_TYPE_ARG = "E0705" => "A generic type argument could not be determined; annotate the type or give an explicit type argument.";
        CONFLICTING_TYPE_ARG = "E0706" => "A generic type parameter was inferred to two different types.";
        TYPE_ARG_COUNT    = "E0707" => "A generic type is applied to the wrong number of type arguments, or type arguments are applied to a non-generic type.";
        TRY_OUTSIDE_RESULT = "E0708" => "`?` on a `std::Result` is used in a function whose return type is not `std::Result<_, _>`.";
        TRY_ERROR_MISMATCH = "E0709" => "The error type of a `?` operand does not match the enclosing function's error type.";
        TRY_NOT_RESULT    = "E0710" => "`?` is applied to a value that is not a canonical `std::Result` or `std::Option`.";
        TRY_OUTSIDE_OPTION = "E0711" => "`?` on a `std::Option` is used in a function whose return type is not `std::Option<_>`.";
        FFI_BAD_ABI       = "E0712" => "An `extern` declaration names an unsupported ABI; only `extern \"C\"` is supported.";
        FFI_UNSUPPORTED_TYPE = "E0713" => "An `extern \"C\"` function uses a type that is not supported across the C FFI boundary; the scalars `i32`, `i64`, `u8` and `f64`, and (as a parameter) a borrowed byte buffer, are allowed.";
        BAD_CAST          = "E0714" => "An `as` conversion is only supported between the integer types `u8`, `i32` and `i64`, between those and `f64` (ADR 0195; `f64` to an integer truncates toward zero and traps on NaN or out of range), and from `bool` to an integer type, `1` or `0` (ADR 0236). Nothing converts to `bool`: compare instead (`n != 0`).";
    }
}

/// Levenshtein distance between `a` and `b`, counted in characters.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let sub = prev[j] + usize::from(ca != cb);
            cur.push(sub.min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The one candidate nearest to `bad`, with its distance, when that
/// distance is 1 or 2, at most a third of `bad`'s length, and no other
/// candidate ties it. This states a fact about the candidate list (ADR
/// 0221); it is not a guess at what the author meant, so a tie or a
/// distant match gives `None`.
pub fn nearest_name<'a>(
    bad: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<(usize, &'a str)> {
    let mut best: Vec<(usize, &'a str)> = candidates
        .into_iter()
        .filter(|c| *c != bad)
        .map(|c| (edit_distance(bad, c), c))
        // Close relative to its length, so `-v` is not "near" `-o`.
        .filter(|(d, _)| *d <= 2 && 3 * d <= bad.chars().count())
        .collect();
    best.sort_unstable();
    best.dedup();
    match best.as_slice() {
        [only] => Some(*only),
        [first, second, ..] if first.0 < second.0 => Some(*first),
        _ => None,
    }
}

/// "one edit" or "two edits", for a distance from [`nearest_name`].
pub fn edits_phrase(d: usize) -> &'static str {
    if d == 1 {
        "one edit"
    } else {
        "two edits"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locate_lines_and_columns() {
        let sm = SourceMap::new("t.cave", "ab\ncde\n");
        assert_eq!(sm.locate(0), LineCol { line: 1, col: 1 });
        assert_eq!(sm.locate(1), LineCol { line: 1, col: 2 });
        assert_eq!(sm.locate(3), LineCol { line: 2, col: 1 });
        assert_eq!(sm.locate(5), LineCol { line: 2, col: 3 });
    }

    #[test]
    fn span_union() {
        let a = Span::new(2, 5);
        let b = Span::new(4, 9);
        assert_eq!(a.to(b), Span::new(2, 9));
    }

    #[test]
    fn explain_known_and_unknown() {
        assert!(codes::explain("E0001").is_some());
        assert!(codes::explain("E9999").is_none());
    }

    #[test]
    fn render_contains_code_and_location() {
        let sm = SourceMap::new("t.cave", "fn main() {}\n");
        let d = Diagnostic::error(
            codes::UNDEFINED_NAME,
            Span::new(3, 7),
            "undefined name `main`",
        );
        let r = d.render(&sm);
        assert!(r.contains("E0200"));
        assert!(r.contains("t.cave:1:4"));
        assert!(r.contains("^"));
    }

    #[test]
    fn nearest_name_is_unique_and_close() {
        let c = ["append_str", "append_bytes", "parse_i64_decimal"];
        assert_eq!(nearest_name("apend_str", c), Some((1, "append_str")));
        assert_eq!(
            nearest_name("parse_i64_decmal", c),
            Some((1, "parse_i64_decimal"))
        );
        // Too far, and too short for its distance.
        assert_eq!(nearest_name("push", c), None);
        assert_eq!(nearest_name("ab", ["ac"]), None);
        // A tie names nothing.
        assert_eq!(nearest_name("mapx", ["mapa", "mapb"]), None);
        // The name itself is not "near" itself.
        assert_eq!(nearest_name("len", ["len"]), None);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }
}
