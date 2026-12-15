# ADR 0230: `cave fmt`, a formatter that changes only whitespace

- **Status:** Accepted by the owner 2026-12-13, for the next beta: the
  whitespace-only formatter, `--check`, and the reviewed file-rewrite
  protections. Not in 0.1.0-beta.1.
- **Date:** 2026-12-13

## Context

CLAUDE.md §4.1 asks for "a canonical formatter". None exists: the beta's
known limitations say so, and a Sonnet evaluation run recorded "there is
no formatter" as a gap. Agents and people write Cave with inconsistent
indentation, and a reviewer cannot ask for `fmt --check` in CI.

Cave ends a statement at a line break (Go-style termination). A
formatter that moves tokens between lines can change where statements end,
which changes the program. A full pretty-printer from the AST would also
have to carry comments, which the AST does not keep.

## Decision

Add `cave fmt [--check] <file.cave>...`. It rewrites only whitespace that
cannot change a token:

- **Indentation:** four spaces for each open `{`. A line beginning with
  closers takes the level of the line that opened the last of them.
  Contents of `(` or `[` are one level deeper than the line that opened
  them; a `{` opened on a continuation line inside parentheses indents
  from the statement (so `fn f(a: i32,\n    b: i32) -> i32 {` puts the
  body at one level, not two). Several openers on one line indent their
  contents by one level in total, not one per opener. A line after a line
  ending with a binary operator (`+ - * / % = & | ^`, which covers `==`,
  `&&`, `||` and the like), outside parentheses, is one level deeper; it
  belongs to the same statement, so a `{` at its end (`if a > 0 ||\n
  b > 0 {`) indents the body one level from the statement.
- **Trailing whitespace** is removed.
- **Blank lines:** at most one in a row, none at the start or end.
- **End of file:** exactly one `\n`.

It never joins or splits lines and never changes the spacing inside a line
or the text of comments and strings. A line that begins inside a block
comment keeps its indentation.

Safety:

- A file with any syntax error is refused and left unchanged (exit 1), so
  layout never guesses at broken source.
- A file with a carriage return is refused (Cave uses `\n`).
- After layout, the original and the result are lexed again and must give
  the same token kinds in the same order, implicit statement ends
  included, and the same answer to "is there a line break before this
  token" for every token after the first and before the end of file (the
  parser reads that too). Otherwise the file is left unchanged with an
  internal error.
- Writing: a symbolic link, a file with other hard links, a read-only file
  or anything not a regular file is refused. The new text goes to a
  temporary file beside the original, created exclusively (an existing
  file or planted link of that name is never opened, so no other file
  can be written through it), given the original's permissions, and then
  renamed over the original. On failure it is removed.

`--check` writes nothing, prints each file that would change on stdout,
and exits 1 if there is one. A file that cannot be formatted makes the
exit status 2, so CI can tell "would change" from "failed". `--` ends the
options, for a file whose name begins with `-`. Directories are not
walked.

## Alternatives

- **AST pretty-printer:** canonical spacing too, but it needs comments in
  the AST and a printer for every construct, and a bug there changes
  programs. It can come later on top of this, behind the same command.
- **Leave formatting to editors:** gives no canonical form and no CI check.

## Evidence

- On the repository's `.cave` files at d50b35b, `cave fmt --check` lists 5
  files: a `while` with code after its `{` on the same line, a trailing
  comment's continuation line, two runs of two blank lines, and an
  aligned `||` continuation in a condition.
- The 163-program e2e fuzz corpus: 149 format (62 change); 14 have
  intentional syntax errors and are refused. `cave check` reports the same
  exit code and error count before and after on every one.
- Property test: for 247 sources (corpus plus repository), every line's
  indentation was randomized, trailing spaces added and leading or trailing
  blank lines added, three times each; all 699 came back identical to the
  formatted original. Formatting is idempotent on every file.

## Consequences

- A spacing-inside-lines rule (`a+b` to `a + b`) is not part of this; a
  later ADR can add it with the token check kept.
- The level for a continuation is one, whatever the operator; aligned
  continuations (`if !((a) ||\n     (b))`) are re-indented to a level.
- Diagnostics' line and column numbers change only where indentation does,
  and line numbers shift where blank-line runs are collapsed, so a saved
  `FILE:LINE` reference can go stale.
- Trailing whitespace is trimmed inside comments too (including Unicode
  spaces), which changes comment text only.
- A rename gives the file a new inode. `cave fmt` refuses a file the
  running user cannot open for writing, and one owned by another user
  (the new inode would be theirs). The mode is kept; group ownership,
  ACLs and extended attributes (such as an SELinux label) are not, and
  the directory is not synced after the rename.
- The temporary file is created with mode 0600 and given the
  original's mode through the open file once written, so a private
  file's contents are never readable by others.
- Only the named path's last component is checked for a link: a
  directory link earlier in the path is followed, as every other
  command follows it.

## Review

An independent review (request changes) found that the first version
wrote through a fixed temporary name, so a committed symbolic link at
that name let `cave fmt` overwrite a file outside the repository, and
that rewriting dropped the file's mode. Both are fixed as above, along
with the continuation-line anchor, code after a block comment's `*/`
on a line that began inside it, the exit status and `--`. It found no
input whose meaning formatting changed. A re-review approved, with
hardening applied: real writability and ownership checks, a private
temporary mode, permissions set on the open file, and a unit test that
plants links at this process's temporary names.
