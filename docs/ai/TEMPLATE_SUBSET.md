# Confined server-rendered templates: proposed acceptance contract

This is a proposed A3 subset, not an implemented Quartz API or an adopted language
specification. The executable reference fixtures are
[`packages/quartz/template_subset_test.py`](../../packages/quartz/template_subset_test.py)
(run with `python3 packages/quartz/template_subset_test.py`). They model this subset;
they do not exercise a production template engine. No renderer is currently shipped.

Templates and values are valid UTF-8, and templates are trusted application source;
values may be untrusted. The entire template must be validated before any rendered
bytes are committed to a response. A failed render returns an error and no result;
no partial output may be sent. Syntax and missing-value errors are failures, not
literal fallbacks. The reference model raises `TemplateError`; an eventual API must
provide a diagnostic identifying the failure, without requiring that exception type.

## Grammar and contexts

A template is a sequence of literal text, `{{name}}` interpolations, and exactly
`<p>`, `</p>`, `<span>`, `</span>`, `<div>`, `</div>` tags. Tags must nest and
balance. Literal text excludes `<`, `>`, `{`, and `}`; there is no delimiter escape
syntax. Names start with an ASCII letter and continue with ASCII letters, digits,
or `_`; names are case-sensitive and must exist in the value mapping. Repeated
names insert the same value each time. Extra values are ignored. Literal text and
markup are copied verbatim, so template authors must supply trustworthy literals;
this is not an HTML sanitizer.

All interpolation is ordinary HTML text, including top-level text. Every value is
encoded using the existing `append_html_text` rules: `&`, `<`, `>`, `"`, and `'`
become `&amp;`, `&lt;`, `&gt;`, `&quot;`, and `&#39;`; NUL becomes UTF-8 U+FFFD;
other UTF-8 bytes are preserved. Entity-looking input is escaped again. There is
no raw interpolation, expression, whitespace inside a placeholder, control flow,
include, or arbitrary HTML. Any other tag, attribute (including a fixed attribute),
comment, doctype, unmatched delimiter, malformed placeholder, or unbalanced tag is
rejected. In particular both quoted and unquoted attributes, URLs, event handlers,
script, style, raw-text and RCDATA are unsupported. Attribute interpolation requires
a separate context and security decision; the current text escaper explicitly does
not promise attribute safety. Literal entities are trusted source, not decoded or
validated by this subset.

## Bounds and failure

The caller supplies a maximum output byte count from 0 through `i32::MAX` inclusive.
The UTF-8 byte lengths of the template and each value must each be at most
`i32::MAX`, as required by the existing Cave sequence interface. Reject excess before
rendering; do not narrow a length or rely on overflowing arithmetic. The final
encoded output, including markup and literal text, must fit the caller's limit and
`i32::MAX`. The reference checks each append using remaining capacity, including
UTF-8 and escape expansion; a production implementation may instead preflight with
checked arithmetic. The existing escaper's conservative bound is six output bytes
per input byte, so any call to it must also satisfy its documented worst-case
`len(out) + 6 * len(value) <= i32::MAX` precondition. A production renderer must
account for that precondition even when the actual encoded output would fit. Buffer
allocation failure retains the runtime's existing trap behavior; this contract does
not promise recovery from allocation failure.

## Decision boundary

No protected ADR or owner decision is needed to document and test this proposal;
it changes no language semantics or existing guarantees. Shipping a renderer or
expanding the subset is a separate implementation decision and must be reviewed
against project architecture and safety obligations. In particular, supporting
attributes needs an explicit owner security/design decision before claiming that
context, because the existing public escaper excludes it. No ADR or protected
specification is modified here.
