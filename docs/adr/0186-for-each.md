# ADR 0186 — `for x in xs`: visiting a sequence's elements

**Status:** Adopted (2026-12-11), for owner review. A language change made
on the night of 2026-12-10 at the owner's request to bridge the gap to the
beta; one revertible commit. It accepts programs that were rejected. A
valid program keeps its meaning (see *Compatibility*).

## Context

ADR 0178 added `for i in a..b` and gave `for x in xs` a diagnostic: "Cave
has no `for` loop over a sequence; write `for i in 0..len(xs)`". It is the
loop every model and most people write first. The index form is longer,
easy to get wrong, and, for owning elements, needs `let x = &xs[i]`.

## Decision

```cave
for x in xs { ... }       // each element, copied (copyable elements)
for x in &xs { ... }      // `x: &T` to each element
for x in &mut xs { ... }  // `x: &mut T`; write `*x = v` or `x.f = v`
```

`xs` is a sequence `[T]`, `bytes`, a fixed array `[T; N]`, a `str` (its
bytes, `u8`), a byte slice, or a reference to one of these (a parameter
`xs: &[i64]` is read through; `&mut` reborrows). The loop is checked as the
loop people write by hand, with names a program cannot write:

```text
{
    let x.seq = &xs                // `&mut xs`; a reference is reborrowed
    for x.i in 0..len(x.seq) {     // `0..N` for an array
        let x = x.seq[x.i]         // `&x.seq[x.i]`, `&mut x.seq[x.i]`
        BODY
    }
}
```

So every existing rule applies unchanged. `xs` is borrowed for the whole
loop: the body cannot `push` to it or replace it (E0402). `break` and
`continue` work. `x` is immutable (E0202). For a by-copy loop the note says
to loop over `&mut xs` to change the elements.

Errors:
- not a sequence (`for x in 5`): E0300, with a note to write a range;
- owning elements by copy (`for w in words` with `[str]`): E0315, with a
  note to borrow each element.
In both cases the body is still checked, with `x` an error, so its uses
report nothing more.

## Compatibility

`for` and `in` remain names (ADR 0178), so a header like `for x in xs {`
would otherwise be read as statements. Such a line was never valid on its
own, because two expressions on one line need a separator. It is read as a
loop when the token after `in` is a name or `&` and the header reaches `{`
on the same line, **unless the file uses `in` anywhere else** (other than
as the third word of a `for NAME in` header). A file that names a function
or variable `in` keeps the old reading and the old diagnostic. The
diagnostic now says why: "this is not a `for` loop: after `in` write a range
… a file that uses `in` as a name has only range loops".

`StmtKind::For` gains `each`, and its `end` is now boxed, which keeps a
statement no larger than before (288 bytes against 344). Recursive checking
frames hold statements, and the 8 MiB nesting-depth test is sensitive to
their size.

## Evaluation corpus

The repair task `repair-for-loop` was retired: its broken program is now
valid. `repair-for-each-mutate` replaces it, assigning to a copied
element (E0202, note names `&mut xs`). No model evaluation had used it
(docs/ai/eval/README.md).

## Tests

- `for_each_visits_elements`: sequences, a reference parameter,
  `&`/`&mut` of structs, `break`, `str`, a byte slice, owning elements by
  reference, and arrays. The C backend, the interpreter and ASan agree; a
  file using `in` as a name keeps the old reading.
- `for_loop_errors_are_specific`: a non-sequence, owning elements by copy,
  and assigning to the loop variable are each one error with its note.

## Amendment (2026-12-11): review G diagnostics

- `for x in 5 {` (an integer, string or array literal after `in`) is read
  as a for-each. An integer is the one E0300 this ADR describes, with the
  note to write a range; a string or array literal is one E0315 (not a
  place, as for a call result). It was E0100 plus an `undefined name`
  cascade. Other starts (`(`, `-`, `true`) keep the old diagnostics.
- A `{` on the line after the header (`for x in xs` then `{`) is one E0100
  from the block parser, which then reads the block as written, so the
  loop's name is bound. The same holds for `if`, `while` and `fn`.

Test: `for_header_mistakes_are_one_error`.
