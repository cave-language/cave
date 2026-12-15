# Cave language reference (implemented subset)

- Covers: **M2–M4 (fixed data, references, ownership, sequences, strings &
  binary, adaptive placement) + M5 modules**. Reference version `0.2`.
- **This file documents only features that are implemented and tested.** Syntax
  or APIs not listed here do not exist yet; do not use them. Proposed/future
  features are in the design records (ADRs) in Cave's source repository,
  not here.
- Every example in `docs/ai/examples/` compiles (and runs, if it has `main`) in
  CI; every program in `docs/ai/rejected/` is rejected with the stated code.

**Start here.** This file is long; read what the task needs.
- **A short tour first:** [`quick-reference.md`](quick-reference.md) has
  five complete, tested programs (a command-line tool, text and structs,
  maps and sorting, errors, numbers) and a table of common errors.
- **A whole command-line tool, step by step:** arguments, reading files,
  messages on stderr and exit codes (`main`'s `i32` is the exit status) are in
  [`docs/release/getting-started-cli.md`](../release/getting-started-cli.md).
- **The core language:**
  - [Items](#items), [Bindings and statements](#bindings-and-statements),
    [Expressions and operators](#expressions-and-operators),
    [Aggregates](#aggregates).
  - [Ownership and moves](#ownership-and-moves-m30-model) and
    [Owning sequences](#owning-sequences-t-m32). The latter includes
    moving a value on only some paths (a drop flag, ADR 0181).
  - [Builtin functions](#builtin-functions): `print`, `len`, `push` and
    the rest, with signatures.
  - [Tagged unions](#tagged-unions-m5-adr-00180022) and the
    [standard library](#standard-library-std-option-result-and--m5-adr-00200021).
- **Recipes, near the end, each executed by the test suite:**
  - [Printing text](#printing-text);
  - [Reading a whole file](#reading-a-whole-file) and [in chunks](#reading-a-file-in-chunks);
  - [Parsing lines into a sequence of structs](#parsing-lines-into-a-sequence-of-structs);
  - [Sorting records that own data](#sorting-records-that-own-data);
  - [Using SQLite](#using-sqlite).
- **Habits from other languages:** [Coming from Rust, Go, Python or
  C](#coming-from-rust-go-python-or-c), which lists the diagnostic each
  habit produces.
- **What does not exist yet:** [Not yet implemented](#not-yet-implemented-do-not-use).
- **The built-in modules:**
  - The large C FFI section covers `extern "C"` and documents `fs`, `args`,
    `proc`, `crypto`, `digest` and `password`.
  - `sqlite`, `net`, `http`, `tls` and `term` are documented through
    `cave analyze <file> --inspect <module>`, which works for every built-in,
    and for a package passed with `--dep`: `cave analyze main.cave --dep
    quartz=deps/quartz --inspect quartz` lists its public API, and
    `--inspect quartz::name` shows one item with its doc comment.
    `sqlite` also has a recipe, [Using SQLite](#using-sqlite).
  - Running it with no module is a usage error whose message lists them all.
  - For `tls`: `server_ctx`/`client_ctx` build a context,
    `accept_tls`/`connect_tls` run the handshake, `recv_tls`/`send_tls`
    (ADR 0167) read and write, and `close_tls`/`free_ctx` tear down.
    `recv_tls` returns `-1` for any failure; `recv_tls_status` (ADR 0168)
    returns `-2` for its deadline, `-3` for a close without close-notify,
    and `-1` for other errors.

## Running the compiler

```sh
cave check file.cave [options] # parse, type-check, borrow-check; report diagnostics
cave run   file.cave [options] [-- args...] # compile and run; forward arguments and exit code
cave build file.cave [-o x] # produce a native executable (needs a C compiler: $CC or cc)
cave test  file.cave [--filter TEXT] [--timeout SECS]  # run the file's `fn test_NAME()` tests
cave ir    file.cave        # print the typed control-flow-graph IR
cave analyze file.cave [--borrows|--memory|--json]   # memory/borrow facts
cave analyze file.cave --explain FILE:LINE           # why this buffer is on the heap
cave analyze file.cave --explain FILE:LINE --compare data-stack  # + would another strategy move it?
cave explain E0402          # explain a diagnostic code
cave fmt [--check] file.cave...  # re-indent (4 spaces per `{`), trim; never moves a token
```


**Tests (ADR 0179).** `cave test file.cave` runs every top-level function
named `test_NAME` in the file. Checked (2026-12).
- A test takes no parameters and returns `bool` (it passes on `true`) or
  nothing (it passes unless the program stops). Any other `test_`
  signature is an error, so a misspelt test is never skipped silently.
- The file is compiled once; its own `main`, if any, is not run. Each test
  runs in its own process, so a runtime error (`FAILED (stopped: runtime
  error)`) or a hang (`--timeout`, default 60 s) fails only that test.
- A test's output is shown only when it fails. It prints `test NAME ...
  ok` or `FAILED (...)` per test, then `test result: P passed; F failed`.
- Exit 0 when every selected test passes; 1 when one fails, when the file
  has an error, or when no test is selected (`--filter TEXT` keeps tests
  whose names contain `TEXT`).
- Tests may sit next to `main` in the program they test, or in a separate
  file that `use`s its modules.

```cave
fn add(a: i32, b: i32) -> i32 {
    return a + b
}

fn test_add() -> bool {
    return add(2, 3) == 5
}

fn test_add_negative() -> bool {
    return add(-2, -3) == -5
}
```

For `cave run`, put program arguments after `--`, for example
`cave run file.cave --release -- "a b" --release`. Without `--`, an extra
operand or an unknown option is an error, not a program argument
(`cave run file.cave in.txt` fails: write `cave run file.cave -- in.txt`). With
an empty tail (`--` and nothing after it), no program arguments are passed. Compiler option operands can be
`--`; a delimiter is recognized at the next option boundary. The tail passes
directly as OS arguments without a shell or UTF-8 conversion (raw bytes on
Unix). Argument zero is the generated executable path; `args::get` copies argument
bytes into the caller-owned buffer. Compiler arguments must be valid UTF-8.

The native build (`build`/`run`) emits C and compiles it with a host C compiler.

**Temporary files:**
- **`cave build`** compiles and links in a private directory **beside the
  output**, renames the executable into place, and removes the directory.
  Nothing else beside the output is touched (ADR 0164).
- **`--keep-c`** also writes the C file beside the output, named by
  replacing the output's extension with `.c` (`app` and `app.bin` both give
  `app.c`). An existing file at that path is overwritten.
- **`cave run`** builds in a fresh directory under `$TMPDIR` (`/tmp` when it
  is unset) and removes it when it finishes. If `cave run` itself is killed,
  the directory stays.
- **The C compiler** may still put its own temporary files under
  `$TMPDIR`, for either command.

Controls (all optional; defaults unchanged):

```sh
cave build file.cave --release            # optimize the C (-O2); default is -O0
cave build file.cave --cc clang           # pick the C compiler (overrides $CC; default cc)
cave build file.cave --copt -O3 --copt -march=native  # extra C flags, repeatable
cave build file.cave --link mylib.o --keep-c          # FFI link input; keep the emitted C
```

The default `-O0` keeps builds fast, but its code is slow in tight loops.
An address-list cleaner reading a 29 MB file took 2.97 s at `-O0` and
0.81 s with `--release`, about 3.7 times faster (0.1.0-beta.1, Debian 13
x86-64, gcc 14). Use `--release` for a program you ship or time.

`-o`, `--emit-c`, `--emit-ir` and `--keep-c` are `build` options. `run`
accepts them but warns that they have no effect (`cave: warning: ... has no
effect on \`run\``), and `check` warns about every option except `--dep`
and `--dep-edge`, because it only type-checks. Use `cave build --emit-c` to
see the C.

The C compiler is chosen by `--cc`, else `$CC`, else `cc`. `--copt` flags are
appended **after** the base `-O`, so `--copt -O3` overrides `--release`'s `-O2`
(the last `-O` wins). These make the compiler/optimization choice reproducible on
the command line; the measured effect of compiler and `-O` level on generated
code is in `bench/cross/README.md`.

Emission flags change only the generated C, never behavior. **Direct-local value
inlining is the default**: single-use pure scalar values are inlined into their
consumer instead of a named temporary each (recovers a measured ~1.5× on a tight
recurrence under Clang); `--no-direct-locals` selects the previous named-temporary
emitter, and `--experimental-direct-locals` is a compatibility alias for the
default. The still-opt-in `--experimental-structured-loops` emits a C `while` for
a canonical single-loop function. See `bench/cross/README.md`.

## Lexical

- Line comments `// ...`; block comments `/* ... */` (non-nesting).
- **Doc comments.** `///` lines directly above a declaration are its doc
  comment. They are ordinary comments to the compiler. `--inspect` reports
  them in a `doc` field (ADR 0108). `////` and anything after a blank line
  are not doc comments. Keep `pub fn name` (or `pub struct`, `pub enum`) on
  one line: a doc above a split header is not reported.
- Identifiers: ASCII `[A-Za-z_][A-Za-z0-9_]*`.
- Integer literals may be decimal (`1_000`), hexadecimal (`0xFF`), binary
  (`0b1010`) or octal (`0o17`). Radix prefixes are lowercase (ADR 0235).
  Negation uses unary `-`. The value must fit its type.
- **Character literals** (ADR 0174): `'a'`, `'\n'`, `'\''`, `'\x41'`. One
  ASCII character or one escape (`\n \t \r \0 \\ \' \" \xHH`); its value
  is that byte, as an integer literal. It takes its type from context like
  `97` would: `u8` against a byte (`b[i] == ','`, `push(out, '\n')`), `i32`
  by default. `'é'`, `''` and `'ab'` are `E0008`; use a string for text.
  Checked (2026-12).
- **String literal escapes:** `\n`, `\t`, `\r`, `\0`, `\"`, `\\` and
  `\xHH` (two hex digits). There is no `\u{…}`; write the UTF-8 text
  directly.
  - `"a\nb"` has length 3.
  - A literal must stay on one line.
  - Its bytes must be valid UTF-8, so `"\xff"` is an error.

  Checked (2026-12).
- **No semicolons needed.** Statements are newline-terminated (Go-style
  automatic termination). A newline inside `( )` or `[ ]` does not end a
  statement, so argument lists may span lines. To continue an expression across
  a newline outside brackets, end the line with the operator. A statement may
  begin with a prefix operator (`*r = v`, `-x`, `&p`) without being joined to
  the previous line. Multi-line struct literals need trailing commas, and
  `} else {` keeps `else` on the closing-brace line. In a struct
  *declaration* the last field's comma is optional (ADR 0244); fields are still separated by commas.
  - A line that **begins** with a binary operator (`&&`, `||`, `+`, `==`,
    …) does not continue the line before it, because the newline already
    ended that statement. The parse error's note says to move the
    operator to the end of the previous line.

## Types

| Type | Meaning |
|---|---|
| `i32`, `i64` | signed integers; literals typed by context, default `i32` (a literal operand of `+ - * / %` or a comparison takes the other operand's type, so `d - 9223372036854775807` with `d: i64` is `i64`; a negated literal `-5` does too, for `i32`/`i64`); **no implicit conversion** between integer types (use explicit `as`, ADR 0029) |
| `u8` | unsigned 8-bit integer; wrapping arithmetic mod 2^8; the element of `bytes` |
| `f64` | IEEE-754 double (ADR 0195, for owner review): see "Floating point" below |
| `bool` | `true` / `false` |
| `[T; N]` | fixed array of `N` elements (N ≥ 1, an integer literal or a named integer constant) |
| `[T]` | owning dynamic sequence (growable, move-only) |
| `bytes` | alias for `[u8]` — an owning raw byte buffer, no encoding invariant |
| `str` | an owning UTF-8 string; a string literal is one, so a function can return one (`fn name(c: i32) -> str { return "OK" }`; print the result with `print(&n)`). Its `len` counts bytes |
| `File` | an owning file handle (`fs`); a built-in type name, written without a `use`. Naming it loads `fs` (ADR 0135) |
| `struct Name { f: T, ... }` | nominal struct (declared at top level) |
| `&T`, `&mut T` | shared / exclusive reference |

## Items

```cave
struct Point { x: i32, y: i32 }

fn add(a: i32, b: i32) -> i32 {
    return a + b
}

fn main() -> i32 {        // a runnable program needs `fn main() -> i32`
    return 0
}
```

`main`'s return value is the process exit status. The operating system
keeps its low 8 bits, so `return 300` exits 44 and `return -1` exits 255.
`main` is the entry point and cannot be called (`E0325`): put shared work
in another function.

A struct may hold a sequence of itself, which makes a tree (ADR 0183);
containing itself by value is `E0313`. Dropping one recurses per level,
so a structure about a million levels deep overflows the stack when it
is dropped; keep very deep chains flat. Walk it with a recursive function
taking `&Node` (or `&mut Node`) and borrowing each child, `&t.kids[i]`:

```cave
struct Node { val: i64, kids: [Node] }

fn sum(t: &Node) -> i64 {
    var total = t.val
    for i in 0..len(t.kids) {
        total = total + sum(&t.kids[i])
    }
    return total
}
```

Functions may be mutually recursive and referenced before declaration. A
function with no `->` returns nothing (unit). An `extern "C" fn` item declares a
foreign function with no body (see **C FFI**).

**Constants** (ADR 0234) are
top-level items with a stated type, `i32`, `i64`, `u8`, `bool` or `f64`:

```cave
const MAX_LINE: i32 = 4096
pub const RETRIES: i64 = 3
const HALF: i32 = MAX_LINE / 2      // other constants and operators
const VERBOSE: bool = false
```

- The value is computed when the program is checked, with the run-time
  rules (integer arithmetic wraps). It may use literals, other constants
  and operators; a call, `as` or `f64` arithmetic (comparisons are fine)
  is `E0326`, a division by zero or an out-of-range shift is `E0326`, a
  cycle is `E0327`, another type is `E0328`. Local variables are not in
  scope (`E0200`).
- A use is the value, of the declared type: an `i64` constant where an
  `i32` is wanted is `E0300` (convert with `as`). A local of the same name
  hides the constant. A constant cannot be assigned or borrowed (`E0315`):
  copy it first, `var n = MAX_LINE`.
- From another module: `pub const`, then `m::NAME` or `use m::NAME`.
- A constant is a `match` pattern on an integer, `u8` or `bool`
  subject (ADR 0238): `match code { OK => ... FAIL | 551 => ... _ => ... }`.
  Its type must be the subject's, and a local of the same name hides it
  (an error in a pattern). From another module, import it
  (`use codes::OK`); `codes::OK =>` is `E0100`.
- An integer constant is an array length (ADR 0241): `[u8; N]` in any
  type, including a struct field, and `[0; N]`; the length is exactly the
  constant's value, between 1 and 4294967295 (`E0312` otherwise). From
  another module, import it (`use m::N`); `[u8; m::N]` is `E0100`. A
  local's name is not a length (`E0200`; use a sequence `[T]` for a
  length known only at run time).
- Not yet: `str` constants, `const` inside a function (`E0100`).

## References and reborrowing (M2.3, ADR 0007/0036)

`&x` / `&mut x` borrow a place; `*r` dereferences. Borrows are lexical and
non-escaping: a place may have many shared `&` borrows or one exclusive `&mut`
at a time (conflicts are `E0401`), the borrowed place cannot be mutated while a
borrow is live (`E0402`/`E0403`), and references cannot be returned or stored
(`E0412`). An exclusive `&mut` is non-copyable: it is passed on with a
**reborrow**, not moved. As a call argument, a bare `&mut` name is
reborrowed for you (ADR 0180); a binding (`let d: &mut T = c`) needs the
reborrow written, or it is `E0405`.

A call can borrow another call's
result directly (ADR 0217). For a function taking `&bytes`, write
`consume(&make_bytes())`. A parameter taking `&[u8]` also accepts this
form. Inside a function returning a compatible `Result` or `Option`, use
`consume(&try_make_bytes()?)` to propagate failure. Arguments evaluate
left to right. The caller owns each temporary until the call finishes and
drops it even if a later argument returns early. To keep the result longer
or mutate it, bind it to a local first.

A **reborrow** forms a shorter borrow through a reference, in a `let` or a call
argument:

```cave
fn take(b: &mut bytes) -> i32 {
    push(*b, 65)
    return len(*b)
}
fn helper(buf: &mut bytes) -> i32 {
    let n = take(&mut *buf)   // shorter mutable reborrow, ends when the call returns
    push(*buf, 66)            // `buf` is usable again here
    let m = take(buf)         // the same reborrow, implicit (ADR 0180)
    return n + m + len(*buf)
}
```

The implicit reborrow applies to a bare name of type `&mut T` passed where a
function expects `&mut T` (it becomes `&mut *r`) or `&T` (it becomes
`&*r`). That includes a generic function whose parameter is written as a
reference, such as `fn set<T>(a: &mut T, v: T)` or `std::map_put(m: &mut
Map<V>, ...)` (ADR 0182). It is checked exactly as the written form:
`f(c, c)` with a `&mut` parameter is still `E0401`/`E0403`. Where a generic
parameter is a bare `T`, `g(c)` is `E0405` with `E0407`, since a type parameter cannot
stand for a reference. (Checked against the compiler, 2026-12-12.)

While a `&mut *r` reborrow is live, `r` (and `*r`) cannot be used (`E0403`) and no
other borrow of it may be created (`E0401`); when the reborrow ends, `r` is usable
again. `&*r` reborrows may overlap (shared). `&mut *r` through a shared `&r` is
rejected (`E0408`). A reborrow cannot outlive `r` (it still cannot escape).

## Read-only byte slices (ADR 0037)

`base[start:end]` is a **read-only byte slice**: a borrowed `(ptr, len)` view over
the half-open range `[start, end)` of a `bytes`/`[u8]` buffer (`base` may be a
`&bytes`, auto-dereferenced). The range is checked at runtime —
`0 <= start <= end <= len(base)`, and `start == end` is a valid empty slice; an
out-of-range slice traps (`slice_out_of_bounds_traps`). Either bound may be left
out (ADR 0188): `b[i:]` is `b[i:len(b)]`, `b[:j]` is `b[0:j]`, and `b[:]` is the
whole buffer. `b[i:]` reads `b` twice, so `b` must be a variable, field or
element, not a call. The bounds may be any integer
type (`i32`, `i64`, `u8`), and may differ from each other, as with an index (checked 2026-12). Forming a slice borrows `base` **shared**, so while the
slice is live the owner cannot be grown/mutated (`E0402`) or moved. `len(s)` gives
the slice length and `s[i]` reads a byte (checked). A slice may be bound with `let`
(`let line = buf[s:e]`): like `let r = &x`, it is a lexical borrow, so `buf`
cannot grow while `line` is live (`E0402`). "Stored" below means in a struct
field or sequence (`E0407`).

**A slice can be sliced (ADR 0194).** If `s` is a slice (`s: &[u8]`, or
`let s = buf[a:b]`), `s[i:j]`, `s[i:]` and `s[:j]` are narrower slices of
the same buffer, checked against `len(s)` (out of range traps). They keep
the buffer borrowed exactly as `s` does. Slice a *bound* slice: a slice
expression itself is a temporary, so `b[0:4][1:2]` is `E0315`; write
`let s = b[0:4]`, then `s[1:2]`. So a parser helper can take `line: &[u8]`
and pass `line[k:]` on.

**A whole buffer is accepted for a slice (ADR 0191).** Where a Cave
function takes a slice `&[u8]`, pass `&buf` (or a `&bytes` / `&mut bytes`
reference, a field `&h.data`, an element `&xs[i]`): it is the slice of all of
it. std's read-only byte helpers (`bytes_eq`, `bytes_cmp`, `bytes_eq_str`,
`bytes_eq_ignore_ascii_case`, `bytes_starts_with_str`, `bytes_find_str`, `bytes_find`,
`append_bytes`, `clone_bytes`, `parse_i64_decimal`, `parse_nonnegative_i64`)
take `&[u8]`, so both `std::bytes_eq_str(&buf, "x")` and
`std::bytes_eq_str(buf[s:e], "x")` work; so does a function of your own
that takes `&[u8]`: `digits(buf[s:e])` and `digits(&buf)`. The reverse is not automatic: a
function that takes a whole buffer `&bytes` (it may need the buffer itself,
e.g. to grow it through `&mut`) does not accept a slice (`E0300`); copy the
range with `std::append_byte_slice(&mut out, buf[s:e])`. An explicit
`&mut buf` is not accepted for a read-only slice (`E0300`). Checked (2026-12).

The slice type is written **`&[u8]`** (distinct from the whole-buffer reference
`&bytes`), so an ordinary function can take one: `fn f(s: &[u8]) -> …`. A slice
parameter's borrow is **call-scoped** — a slice cannot be returned (`E0412`) or
stored, so the owner is free again once the call returns. To hand back part
of a slice (a trimmed field, say), return its bounds — a struct such as
`struct Span { start: i32, end: i32 }` — and slice at the caller
(`line[t.start:t.end]`), or return an owned copy with
`std::clone_bytes(s[a:b])`, which costs a copy. Checked (2026-12). A slice is accepted
where an `extern "C"` function takes a read **`&bytes`** buffer (both pass as
`(pointer, length)`), but **not** a foreign `&str`: a slice carries no UTF-8
guarantee and may split a multibyte character. This is how a buffer is walked
without copying the remainder:

```cave
fn put_all(buf: &bytes) -> bool {
    let total = len(buf)
    var start = 0
    while start < total {
        let n = write(2, buf[start:total])   // zero-copy slice of the remainder
        if n <= 0 { return false }           // stop on error / zero progress
        start = start + (n as i32)
    }
    return true
}
```

See `slice_basic_runs`, `slice_parameter_borrow_is_call_scoped`,
`rejects_slice_return_type`, and `rejects_mutate_owner_while_slice_live`.
Mutable slices, `str` slicing, and sub-range slices of non-`u8` sequences
(`v[0:2]` on a `[i32]` is `E0300`) are not yet supported. A reference to a
whole sequence, `&[T]`, works for any element type, for example
`fn sum(s: &[i32]) -> i32` called with `let r = &v` (checked 2026-12).

## Modules (M5, ADR 0017)

One file is one module, named by its file stem. A declaration is **private to
its module** unless marked `pub`. Another module's exported items are reached by
a path `module::item`, optionally brought into scope with `use`:

```cave
// geometry.cave
pub struct Point { x: i32, y: i32 }
pub fn mag2(p: Point) -> i32 { return p.x * p.x + p.y * p.y }

// main.cave
use geometry::Point          // import an exported name
use geometry::mag2
fn main() -> i32 {
    let p = Point { x: 3, y: 4 }
    print(mag2(p))                       // via the import
    print(geometry::mag2(p))             // or a direct path, no `use`
    return 0
}
```

- Referenced modules load from the **entry file's directory** (the source
  root), or from a dependency root supplied as `--dep name=dir` (global;
  `check`, `build`, `run` and `analyze` all take it, as in `cave run
  main.cave --dep quartz=deps/quartz -- in.csv`) or `--dep-edge <importer-dir> <alias> <root>` (package-scoped: only a
  module whose package declared the alias may import it; Quarry supplies these —
  ADR 0032).
- **Built-in module names come first.** These names always mean the
  compiler's built-in module: `args`, `crypto`, `digest`, `fs`, `http`,
  `net`, `password`, `proc`, `sqlite`, `std`, `term` and `tls`.
  - A file of your own with one of these names is never loaded, whether
    it sits beside the program or comes through `--dep`, for example
    `http.cave`.
  - Using an item from it is `E0602`, with a note naming the unused file.
  - Give your module another name.

  Checked (2026-12).
- **Type identity includes the defining module**: `geometry::Point` and
  `physics::Point` are different types.
- **Visibility is per item.** Only `pub` functions, structs and enums can be
  used from another module. Using a non-`pub` one is `E0602`, with a note
  saying it exists but is not `pub`.
- **Within its own module, every item is usable**, `pub` or not. So a `pub
  fn` may call a private helper defined beside it.
- **A `use` is needed only to write a name without its module path.**
  - **No `use` needed** to call a function by its qualified name:
    `std::bytes_eq(&a, &b)` and `fs::write_all(1, &out)`. With
    `use std::bytes_eq`, `bytes_eq(&a, &b)` is the same call. Pick either.
  - **No `use` needed** to bind a value of another module's type, read its
    fields, or match its variants: `let s = stats::summarize(&xs)`, then
    `s.count`.
  - **A qualified type needs no `use` either:** `let t: stats::Summary =
    stats::Summary { … }`.
  - **To build a variant of another module's enum,** write `use stats::Kind`,
    then `Kind::Small`. A path has at most two parts, so `stats::Kind::Small`
    (and `std::Option::Some(1)`) is `E0100`.
  - **The note.** It names the working form when `stats::Kind` is an enum
    with that variant, and module `stats` is otherwise in use: a `use`, or
    another `stats::` reference.
  - **Otherwise** there is only the error. The note is never guessed.
  - Checked (2026-12).
- **Fields have no visibility of their own.** Another module can read a
  `pub` struct's fields and build it with a literal, `geometry::Point { x:
  1, y: 2 }`, so a `pub` struct does not hide its representation. Checked
  (2026-12).
- Errors: a `use` of a module whose source file is missing is `E0600`; a
  reference to a module that is otherwise unavailable is `E0601`; importing a
  non-`pub` or non-existent item is `E0602`; an import that collides with a
  local declaration or another import is `E0603`; an import cycle is `E0604`.
  Glob imports (`use m::*`) and re-exports (`pub use`) are not yet supported.
- **Packages:** the compiler itself loads only local sources and the
  dependency roots named with `--dep`. Quarry, Cave's package tool, builds
  a project from a `quarry.manifest` that names its dependencies (`quarry
  build --compiler CAVE --manifest app/quarry.manifest`), and passes the
  compiler a package-scoped `--dep-edge` for each. See
  `docs/quarry-workflow.md`. It has no versions, lockfile or registry yet.

## Bindings and statements

- `let x = e` immutable binding; `var x = e` mutable. **Both must be
  initialized.** A `let x: T = e` annotation is optional.
- **Without an annotation, a binding takes its initializer's type for
  good.**
  - `var total = 0` is `i32`, because a literal defaults to `i32`. So a later
    `total = sqlite::column_int(...)` (an `i64`) is `E0300`.
  - When it must hold an `i64`, declare it with the type: `var total: i64 =
    0`. The error's label points at the initializer, and its note says this.
- Assignment `place = e` and compound `place += e` (`-= *= /= %=`) require the
  place's root to be a `var`.
- **Through a reference, use the value directly, without `*`.** `.field`,
  `[i]` and `len` all work on a reference parameter, shared (`&`) or
  exclusive (`&mut`):
  - for a struct `s: &mut S`: `s.n = s.n + 1`;
  - for `b: &bytes`: `b[i]` and `len(b)`;
  - for `c: &mut [T]`: `c[k] = c[k] + 1`, `push(c, x)` and `pop(c)`
    (`push(*c, x)` is also accepted).

  Writing needs `&mut`.
- **Passing a reference parameter on to another function:**
  - a shared `b: &T` goes as it is: `g(b)`;
  - an exclusive `c: &mut T`, including `&mut [T]` and `&mut bytes`, goes
    as it is too, `add(c)`: the call reborrows it (`add(&mut *c)`, ADR
    0180), so `c` is usable again after the call;
  - an exclusive `c: &mut T` passed where `&T` is expected is reborrowed
    shared, `count(c)` meaning `count(&*c)`.

  Checked (2026-12).
- **Through `&mut` to a struct with a sequence field:**
  - `push(ix.words, e)` works;
  - `let e = &mut ix.words[i]` borrows one owning element exclusively, so
    `push(e.docs, 5)` and `e.n = 1` work on it;
  - while `e` is live, `ix` cannot be used at all, not even another field
    (see [diagnostics](#diagnostics)).

  Checked (2026-12).
- **A call may stand alone as a statement.** A copyable result, such as
  `close_fd(fd)`'s `i32`, is simply discarded. An owning result is `E0509`:
  bind it with `let`.
- **An empty block `{ }` is a valid body,** for example `None => { }` in a
  `match`. A function with no return type may end early with a bare
  `return`. Checked (2026-12).
- `if cond { ... } else { ... }`, `while cond { ... }`, `return [e]`.
- **`for i in start..end { ... }`** (ADR 0178) runs the body with `i` =
  `start`, `start + 1`, …, `end - 1`; nothing if `start >= end`. Checked
  (2026-12).
  - The bounds are integers of one type, which is `i`'s type (a literal
    takes the other bound's type: `for i in 0..len(xs)` is `i32`, `0..n`
    with `n: i64` is `i64`). Both are evaluated once, `start` first:
    changing `n` in the body does not change the loop.
  - `i` is immutable (`E0202`) and exists only in the body.
  - `continue` goes to the next value; `break` leaves the loop.
  - **`for i in start..=end`** (ADR 0233) includes
    `end`: nothing if `start > end`. It also works when `end` is the
    type's maximum, where `start..end + 1` would wrap to an empty range.
  - No step, no counting down.
  - `for` and `in` are not keywords: they remain usable as names.
- **`for x in xs { ... }`** (ADR 0186) visits the elements of a sequence,
  array, `str` (its bytes) or byte slice, first to last. Checked (2026-12).
  - `for x in xs` copies each element, so the elements must be copyable
    (integers, `bool`, copyable structs and enums). For owning elements,
    borrow each: `for w in &words` makes `w` a `&str`.
  - `for x in &mut xs` makes `x` a `&mut` to each element: write
    `*x = v`, or `x.f = v` for a struct. `x` itself is immutable: assigning
    to it is `E0202`.
  - `xs` is borrowed for the whole loop, so the body cannot `push` to it or
    replace it (`E0402`). Use a range loop and an index for that.
  - `xs` may be a reference parameter (`xs: &[i64]` or `&mut [P]`); `for x
    in xs` then reads through it.
  - The header is `for NAME in` and then a name or `&`, on one line, before
    `{`. A file that uses `in` as a name elsewhere keeps the old reading
    (only ranges are loops there).

```cave
fn total(xs: &[i64]) -> i64 {
    var t: i64 = 0
    for x in xs {
        t = t + x
    }
    return t
}

fn double_all(xs: &mut [i32]) {
    for x in &mut xs {
        *x = *x * 2
    }
}
```
- Conditions must be `bool` (no truthiness).
- **`break` leaves the innermost `while`; `continue` goes back to its
  condition** (ADR 0171). Neither takes a label or a value. Owning values
  declared inside the loop are dropped on the way out, as at the end of
  their blocks. Outside a loop they are `E0324`. `while true { ... break
  ... }` is the loop that exits from its middle. Checked (2026-12).
  **Moving a value declared before the loop and then `break`ing** is
  allowed: on the exits where it was not moved, it is dropped at the end
  of its scope (a drop flag, ADR 0181). Checked (2026-12).

  ```cave
  var i = 0
  while i < len(s) {
      if s[i] == 0 {
          i = i + 1
          continue        // skip zeros
      }
      if s[i] < 0 {
          break           // stop at the first negative
      }
      total = total + s[i]
      i = i + 1
  }
  ```

## Expressions and operators

Precedence low→high: `||` < `&&` < comparisons < `|` < `^` < `&` < `<< >>`
< `+ -` < `* / %` < `as` < unary (`- ! ~ * &`) < postfix (`.field`, `[index]`)
< primaries. All binary operators are left-associative; `&&`/`||`
short-circuit. As in Rust, not C, `a & mask == 0` is `(a & mask) == 0`.

- **Bitwise and shift operators** (ADR 0173) work on integers of one type,
  like arithmetic: `a & b`, `a | b`, `a ^ b`, `~a` (complement), `a << n`,
  `a >> n`, and `&= |= ^= <<= >>=`. Checked (2026-12).
  - `>>` is arithmetic (sign-extending) on `i32`/`i64` and logical on `u8`.
    `<<` discards the bits shifted out, so it wraps like `*`.
  - **The shift count has the left operand's type and must be in
    `0..width`** (0–31 for `i32`, 0–63 for `i64`, 0–7 for `u8`). Any other
    count stops the program: `cave: runtime error: shift amount out of
    range`, exit 134, as division by zero does.
  - **Bit counts and rotation** are `std` functions (ADR 0228):
    `std::count_ones_i64`, `std::leading_zeros_i64`,
    `std::trailing_zeros_i64`, `std::rotate_left_i64` and
    `std::rotate_right_i64`, and the same with `_i32`. Rotation takes its
    count modulo the width, so it never traps; for a `u8`, widen with
    `as i32`.
  - `<<` and `>>` are written without a space between their two characters.
    `~` applies only to integers; for a `bool`, write `!b`. `|`, `&` and
    `^` on `bool` are `E0303`, with a note naming `||`, `&&` or `!=`.
  - Keep a space between a type's closing `>>` and `=`:
    `let o: Option<Option<i32>> = x`. Without it, `>=` is one token and
    the type is not closed (`E0100`).
  - For ASCII case, use the codes: `c - 32` (or `c & 223`) turns `a`–`z`
    (97–122) into `A`–`Z` (65–90), and `c >= 'a' && c <= 'z'` tests for a
    lowercase letter.

- Arithmetic `+ - * / %` on matching integer types; **overflow wraps**
  (two's complement); **division/remainder by zero traps** (exit 134).
  `MIN / -1` wraps to `MIN` and `MIN % -1` is `0`; neither traps (ADR 0002).
  On `f64`, `+ - * /` follow IEEE 754 and never trap; see
  [Floating point](#floating-point).
- Comparisons and `==`/`!=` yield `bool`.
- Unary `-` (integer or `f64`), `!` (bool).
- Array indexing `a[i]` is **bounds-checked at runtime** (out-of-range traps).
- `print(e)` is a builtin that prints an integer (`i32`, `i64` or `u8`)
  in decimal, an `f64` in its shortest form (`0.1`, `2.0`), a `bool` as
  `true`/`false`, or text (`print("hi")`, `print(&s)`), followed by a newline;
  see [Printing text](#printing-text).

### Explicit integer conversions `expr as T` (ADR 0029)

`as` converts between the integer types `u8`/`i32`/`i64` — the only conversion
in the language (integers never mix implicitly). It binds looser than unary and
tighter than `* / %`, and chains left-associatively:

```cave
let b: u8 = 200
let w = b as i32            // 200 — widening never traps
let n = (count as i32)      // narrow an i64 read count to an index
let s = x + byte as i64     // `byte as i64`, then `+` (as binds tighter)
```

A cast supplies no expected type to its operand. An unannotated integer literal
therefore defaults to `i32`, so `2147483648 as i32` is rejected with `E0302` at
the literal. To check a value outside the `i32` range and exercise the runtime
conversion, give it an `i64` type first:

```cave
let v: i64 = 2147483648
let narrowed = v as i32  // traps: integer conversion out of range (exit 134)
```

A value that fits is exact; a value **outside the destination range traps**
(message `integer conversion out of range`, exit 134), including a negative
value cast to `u8` (`-1 as u8` traps) and `256 as u8`. Widening and identity
never trap. `as` also converts between the integers and `f64` (next
section). Under ADR 0236, a `bool` converts to an
integer type: `true as i32` is `1`, `false as u8` is `0`, so
`count = count + (b == 0) as i32` counts. There is no conversion to
`bool` (compare instead: `n != 0`); any other operand or target is
`E0714`.

### Floating point: `f64` (ADR 0195, for owner review)

```cave
fn mean(xs: &[f64]) -> f64 {
    var sum = 0.0
    for x in xs {
        sum = sum + x
    }
    return sum / (len(xs) as f64)
}
```

- **Literals** need a digit on both sides of the `.`: `1.5`, `2.0`,
  `0.25`, `1.0e-7`, `6.02E23`. `1.`, `.5` and `1e3` are not float literals.
  A number may not be followed directly by a letter (E0010, ADR 0198):
  `1e3`, `5u8` and `2.0f64` are errors. Write `1.0e3` and a typed
  binding (`let b: u8 = 5`). Integers may be written `0xFF`, `0b1010` or
  `0o17` (ADR 0235). The
  prefix is lowercase, and the literal is a value, not a bit pattern:
  `let x: i32 = 0xFFFFFFFF` is out of range (`E0302`).
  A float literal is always `f64`.
- **An integer literal is never an `f64`:** write `2.0`, not `2`
  (`let x: f64 = 2` and `x * 2` are `E0300`, with that fix as a note). An
  integer variable converts with `as f64`. Nothing mixes implicitly.
- **Operators:** `+ - * /`, unary `-`, and `== != < <= > >=`. `%`, bitwise
  operators and shifts are `E0303`. Arithmetic never traps: `1.0 / 0.0` is
  `inf`, and `0.0 / 0.0` is NaN. NaN is unequal to everything, itself
  included (`x != x` tests for NaN). Nothing is fused or reordered.
  `x += 1.0`, `-=`, `*=` and `/=` work on an `f64` place.
- **Conversions:**
  - `n as f64` rounds to the nearest double, exact up to 2^53.
  - `x as i32` / `i64` / `u8` truncates toward zero, so `-2.5 as i32` is
    `-2`. It **traps** (exit 134) on NaN, or when the truncated value does
    not fit.
- **Printing:** `print(x)` writes the shortest digits that read back to the
  same value, with `.0` on a whole number: `2.25`, `100.0`,
  `0.30000000000000004`, `1e+21`, `1e-7`, `-0.0`, `nan`, `inf`.
- **Works with:** struct fields, arrays, `[f64]`, generics (`Option<f64>`,
  `std::Map<f64>`).
- **Text (ADR 0196):**
  - `std::append_f64(&mut out, x)` appends `print`'s text, without the
    newline.
  - `std::parse_f64(&b) -> Option<f64>` reads `[+-]digits[.digits][e[+-]digits]`
    from a `&[u8]`, with nothing else: no spaces, `inf`, `nan`, `.5` or
    `5.`. It returns `None` when the text is invalid or too large to be
    finite. Text from `append_f64` parses back to the same value.
- **Fixed decimals:** `std::append_f64_fixed(&mut out, x, 2)` appends
  `x` rounded to 2 decimals, like C's `%.2f`. `decimals` is 0 to 17, and
  another value traps.
  - Rounding is from the exact binary value, with ties to even, so `2.675`
    gives `2.67` and `-0.001` gives `-0.00`.
  - Every finite value is written in full, as `%.Nf` does: `1e300` with 0
    decimals is 301 digits, and the longest result is 328 bytes. NaN and the
    infinities append `nan`, `inf` and `-inf`.
- **Math (ADR 0197):** `std::sqrt`, `std::fabs`, `std::trunc`,
  `std::floor`, `std::ceil` and `std::round`, with C's names and results.
  - `round` takes halves away from zero: `round(2.5)` is `3.0`.
  - Signed zeros are kept: `ceil(-0.5)` is `-0.0`.
  - `sqrt` of a negative number is NaN.
- **Sorting (ADR 0199):** `std::sort_f64(&mut v)` sorts a `[f64]` ascending
  in place, for a median or a percentile. `std::sort_order_by_f64(&mut
  order, &keys, descending)` is the stable index sort, like
  `sort_order_by_i64`. NaN sorts after every number.
- **Min and max:** `std::fmin(a, b)` and `std::fmax(a, b)`. If one argument
  is NaN, they return the other.
- **Missing:** `pow`, `exp`, `log`, trigonometry and `f32`.

## Aggregates

```cave
struct P { x: i32, y: i32 }
fn main() -> i32 {
    var p = P { x: 1, y: 2 }      // all fields required
    p.x = p.x + 10                // field mutation (p is var)
    var a = [10, 20, 30]          // array literal; type [i32; 3]
    var b = [0; 8]                // repeat: eight zeros
    a[1] = 99                     // element mutation
    print(p.x + a[1])             // 110
    return 0
}
```

Aggregates have **value-copy semantics**: binding/assigning/passing copies the
whole value; copies are independent. Struct literals must set every field
exactly once (so there are no uninitialized reads). Fields and elements are
evaluated left to right.

**Owning struct fields (ADR 0038).** A struct may own `[T]`/`str`/`File` fields
(and nested owning structs). Such a struct is **move-only** and is dropped
when it goes out of scope, which frees each field exactly once:

```cave
struct Pair { a: bytes, b: bytes }       // owns two buffers
fn main() -> i32 {
    var p = Pair { a: seq_new(), b: seq_new() }   // fields moved in
    push(p.a, 1)
    var q = p            // whole-struct move: both fields transfer; `p` is consumed
    print(len(q.a))      // using `p` here would be E0500
    return 0             // `q` dropped: both buffers freed
}
```

Construction moves each owning field in; moving the struct transfers every field
at once; assigning to an already-initialized owning struct drops the previous
value first. A field is read or borrowed (`s.f`, `&s.f`, `len(s.f)`) but **not**
moved out on its own (partial field moves are deferred), and owning elements
inside an **array** are still rejected (`E0506`). This includes string literals
in a fixed array. For a string table, declare `var names: [str] = seq_new()`,
add each string with `push(names, "low")`, and borrow an entry with `&names[i]`.
The checked examples are
`owning_field_transfers_are_rejected_at_the_field` (E0503, including nested and
intrinsic transfers), `owning_fields_can_be_borrowed_read_and_copyable_fields_copied`,
`owning_struct_moves_and_drops_runs`, and `rejects_owning_seq_in_array`.

**Owning sequence elements (ADR 0039).** A sequence `[T]` may hold owning
(move-only struct) elements:

```cave
struct Dep { alias: bytes }
fn size(d: &Dep) -> i32 { return len(d.alias) }
fn main() -> i32 {
    var deps: [Dep] = seq_new()
    push(deps, Dep { alias: seq_new() })   // the element is MOVED in
    var total = 0
    total = total + size(&deps[0])         // borrow element 0 to inspect it
    return total                           // `deps` dropped: every element freed
}
```

`push` moves the element in (reusing it afterward is `E0500`); dropping the
sequence drops each element exactly once; growth preserves every element's
ownership. `&s[i]` / `&mut s[i]` borrows an element and **loans the whole
sequence**, so growing it while an element reference is live is `E0402` (the
reference can't dangle across a reallocation). Replacing an owning element with
`s[i] = v` (ADR 0042) drops the old element and moves `v` in (drop-and-replace).
The evaluation order is: the index and the RHS are each evaluated once, and the
**RHS is evaluated before the index is bounds-checked** — so `s[i] = rhs()` runs
`rhs()` (and any side effect it has) even when `i` is out of bounds, then traps.
This is the same order as a copyable indexed assignment (`xs[i] = rhs()`) and an
out-of-bounds read. After a successful bounds check the old element is dropped and
the new one stored (so a trap drops nothing), and the moved RHS is consumed (reuse
is `E0500`). Replacing while an element is borrowed is `E0402`. Reading an owning
element out by value (`let x = s[i]`, an indexed move) is still deferred (`E0315`
— borrow it with `&s[i]`). Examples: `owning_seq_push_borrow_grow_drop_runs`,
`rejects_grow_while_element_borrowed`, `rejects_value_read_of_owning_element`,
`seq_elem_replace_runs`, `rejects_replace_while_element_borrowed`, and
`seq_elem_replace_out_of_bounds_traps` (indexed replacement bounds).

**`pop` — remove the last element (ADR 0040).** `pop(s)` removes and moves out
the **last** element, yielding `std::Option<T>` (`Some(last)`, or `None` if
empty). A non-empty pop shrinks the sequence by one; the popped value is yours to
keep or drop, and owns its resources independently of the sequence.

```cave
use std::Option
fn main() -> i32 {
    var xs: [i32] = seq_new()
    push(xs, 10)
    push(xs, 20)
    match pop(xs) {        // Some(20) — pops come out in reverse insertion order
        Some(v) => { print(v) }
        None => { print(-1) }
    }
    return 0
}
```

`pop` needs a `var` sequence (it mutates) and is a **write** for the borrow
checker, so popping while an element is borrowed is `E0402`. The result type
`std::Option<T>` must be in scope (`use std::Option`); an **owning** result that
is discarded is `E0509` (bind it with `let` so its destructor runs). Removal from
the end leaves no hole, so it is the first removal rule. See
`pop_reverse_order_and_empty_none`, `pop_owning_record_outlives_sequence`, and
`rejects_pop_while_element_borrowed`. Indexed **replacement**
(`s[i] = v`) is supported (ADR 0042, above — drop-and-replace for an owning
element, plain store for a copyable one); only indexed *removal* by moving an
owning element out (`let x = s[i]`) stays deferred (`E0315` — borrow it with
`&s[i]`, or `pop` from the end).
- **A copyable field of a struct element is read and assigned in place**
  (ADR 0219): `rows[i].count`, `rows[i].pos.x`, `rows[i].count = v`. The
  field (after any further fields) must be copyable: an integer, `bool`,
  `f64`, or a struct or fixed array of those. The element itself may own
  other fields. `s[i].f = e` evaluates `i`, then `e`, then checks the
  bounds against the length at that point (so a call in `e` that shrinks
  `s` makes it trap), then stores. A read is a use of `s` like `s[i]`
  (rejected while an exclusive borrow of `s` or an element is live); a
  store is a write to `s` (rejected while any borrow is live). Still
  `E0315`: an owning field (`len(rows[i].name)`; borrow the element
  first), an owning element itself (`len(lines[i])`, `len(m.keys[k])`
  for a `Map`'s keys: `let r = &m.keys[k]`, then `len(r)`), borrowing a field (`&rows[i].count`), and indexing inside an
  element (`rows[i].grid[j]`, `s[i][j]`). `rows[i].count += 1` is
  `E0303`: write `rows[i].count = rows[i].count + 1`.
- **`swap(s, i, j)` exchanges two elements in place** (ADR 0176), for any
  element type, owning or not. Both indices are bounds-checked before
  anything moves (exit 134). It needs a mutable sequence (`var`, or
  `&mut [T]`), and no element borrow may be live across it (`E0402`). It
  is not reserved: a program's own `fn swap` is called instead. A `str` is
  not accepted (its bytes must stay UTF-8). Checked (2026-12).
- **To sort,** use `std::sort_i32`, `std::sort_i64` or `std::sort_bytes`.
  To sort records, or by several keys, sort an index order by key
  sequences (below), or write a sort with `swap` (see
  [sorting records](#sorting-records-that-own-data)).
- **Sorting by keys (ADR 0192).** `std::index_order(n) -> [i32]` is
  `0, 1, ..., n - 1`. `std::sort_order_by_i64(order: &mut [i32], keys:
  &[i64], descending: bool)` and `std::sort_order_by_bytes(order: &mut
  [i32], keys: &[bytes], descending: bool)` reorder `order` so that
  `keys[order[0]], keys[order[1]], ...` ascend (or descend). They are
  **stable**: equal keys keep their order, ascending or descending, so
  sort by the second key first, then by the first.
  `std::sort_order_by_f64` is the same for `f64` keys (NaN sorts as the
  largest). Every index is bounds-checked (a bad one
  traps); O(n log n). For a map counted by name, most first, then by name:

  ```cave
  var counts: [i64] = seq_new()        // counts[i] belongs to m.keys[i]
  // ... push one count per entry ...
  var order = std::index_order(std::map_len(&m))
  std::sort_order_by_bytes(&mut order, &m.keys, false)
  std::sort_order_by_i64(&mut order, &counts, true)
  for i in order {
      let k = &m.keys[i]              // the next entry, in order
  }
  ```
- **To move an element to another sequence,** `pop` it and `push` it:
  `match pop(a) { Some(p) => { push(b, p) } None => { ... } }`. That moves
  the element without a copy (checked 2026-12).
- **Compare by field:** a copyable field reads in place, `s[i].score`
  (ADR 0219). For an owning field, borrow first: `let r = &s[i]`, then
  `r.name`.

**Nested owning-buffer elements (ADR 0041).** A sequence element may itself be an
owning buffer — `str`, `bytes`, or a nested sequence — so `[bytes]`, `[str]`, and
`[[i32]]` are legal. The rules are the same: `push` moves the inner buffer in,
dropping the outer sequence frees every inner buffer, growth preserves each one,
and an element is inspected by reference (`&s[i]`) or moved out with `pop` (the
popped buffer outlives the outer sequence). A reference element is rejected
(`E0407`); a `File` element is still deferred (`E0506`). An inner buffer pushed
into a sequence escapes its frame, so its backing is placed on the heap. See
`bytes_seq_push_grow_pop_drop_runs`, `nested_int_seq_runs`, and
`rejects_file_sequence_element`.

## Tagged unions (M5, ADR 0018/0022)

An `enum` is a tagged union: a value is exactly one of its variants, and each
variant carries zero or more positional payload fields. Mark it `pub` to export
the type and all its variants.

```cave
enum Shape {
    Unit,            // no payload
    Circle(i32),     // one field
    Rect(i32, i32),  // two fields
}

fn area(s: Shape) -> i32 {
    match s {                        // exhaustive: every variant, exactly once
        Unit => { return 0 }
        Circle(r) => { return r * r * 3 }
        Rect(w, h) => { return w * h }   // binders are positional
    }
}

fn main() -> i32 {
    print(area(Shape::Circle(2)))    // construction is always enum-qualified
    return 0
}
```

- Construct with `Enum::Variant` (no payload) or `Enum::Variant(args...)`. The
  enum name is always written out; payload arity and field types are checked.
- **A `match` pattern is the opposite: it names the variant alone**, as in
  `Circle(r) => { ... }`, even for `std::Option` (`Some(v) =>`, `None =>`).
  Writing `Shape::Circle(r) =>` is `E0100`, with a note giving the bare name
  (ADR 0123).
- `match` is a **statement**. It must cover every variant **exactly once**,
  by an arm naming it or by a final **`_ => { ... }`** arm, which covers
  every variant not named above it and binds nothing (ADR 0172). A missing
  variant is `E0701`, a repeated one `E0703` (also an arm after `_`, or a
  `_` that covers nothing), an unknown variant `E0702`, wrong payload arity
  `E0704` (also `_(x)`), and matching a subject that is not an enum, an
  integer or `bool` `E0700`. A `match`
  whose every arm returns satisfies a function's return obligation.
  On an owning enum, a `_` arm drops the payload it caught when the arm is
  entered. Checked (2026-12).
- Each arm binds its variant's payload fields positionally, in scope only within
  that arm's block.
  - **Every payload field needs a binder,** even one you don't use. An unused
    binder is accepted with no warning. An owning payload bound
    and not used is dropped at the end of its arm.
  - **Inside a pattern's parentheses, `_` is an ordinary name,** not a
    wildcard: `Some(_) =>` binds the
    payload to `_`, which can be read.
  - **Binder names in one pattern are not checked for repeats:** `Two(x, x)`
    is accepted and `x` is the last field. Use distinct names (checked
    2026-12).
- **Payloads may be owning** (move-only), such as `Option<str>` or
  `Option<[i32]>` (ADR 0022):
  - Construction **moves** the payload into the enum (`Option::Some(s)` moves
    `s`); a copyable payload is still copied.
  - A by-value `match` **consumes** the enum and **moves** the active payload to
    the arm binder, which then owns it (and is dropped at the end of its arm if
    not moved out). Using the enum after it is matched is a use-after-move
    (`E0500`). A copyable enum subject is copied, as before.
  - An owning enum that is never matched drops only its **active** payload at
    scope end — exactly once, on every path.
  - `?` follows the same move and cleanup rules.
  - References are not valid payloads (`E0407`), and an owning enum may not be a
    direct struct field or sequence element (`E0506`; `move_only_enum_in_struct_rejected`, `rejects_move_only_enum_sequence_element`) — it is
    fine as a local, parameter, return, `match`/`?` operand, or another enum's
    payload. An enum with only copyable payloads is itself copyable, like a
    struct.
- **Type identity includes the defining module**: `shapes::Shape` and
  `ui::Shape` are different types.
- **A copyable enum** (no owning payload) works like any copyable value:
  - it can be a sequence element and a struct field, such as
    `struct P { toks: [Tok], pos: i32 }`;
  - `p.toks[p.pos]` reads a copy, which can be matched directly
    (`match p.toks[p.pos] { … }`) or bound (`let t = p.toks[0]`).

  Checked (2026-12).
- **Matching through a reference.** A `match` takes its subject by
  value.
  - **A copyable enum:** match the value behind the reference with
    `match *r { … }`.
  - **An owning enum** (a payload such as `bytes` or `str`) cannot be
    matched through a reference. `match *r` would move it out of its
    owner, so it is `E0510`, and `match r` is `E0700`. Match it in the
    function that owns it, and pass on what the arms compute: a copyable
    kind, a number, or `&` of a payload borrowed there.
  - **The same rule for any value:** `let y = *r` cannot move an owning
    value out (`E0510`). Pass the reference on instead.

  Checked (2026-12).
- **To classify in many places, classify once.** Write one helper that lists
  every variant and returns what callers need, such as
  `fn is_op(t: Tok) -> bool`, `fn prec(t: Tok) -> i32` or an `Option`.
  Callers then test the result instead of repeating the full `match`.
- **Matching an integer, `u8` or `bool`** (ADR 0227):
  each arm is a literal of the subject's type (`0`, `-1`, `'a'`, `true`)
  or the final `_`, and binds nothing.

  ```cave
  fn describe(code: i32) -> i32 {
      match code {
          0 => {
              return 10
          }
          -1 => {
              return 20
          }
          _ => {
              return code * 2
          }
      }
  }
  ```

  - The subject is evaluated once; arms are tried in order.
  - An `i32` or `i64` match needs a final `_` arm (`E0701`). A `bool` match
    needs `true` and `false` or `_`; a `u8` match needs all 256 values or
    `_`. A `_` that covers nothing, a repeated value and an arm after `_`
    are `E0703`.
  - A literal out of the type's range is `E0302` (a pattern may name the
    minimum directly, `-2147483648` or `-9223372036854775808`), a literal of another
    kind (`true` on an `i32`) or a name such as `x =>` is `E0300`, and a
    literal on an enum subject is `E0300`.
  - **Alternatives** (ADR 0232): `1 | 2 | 3 => { ... }`
    runs when the subject equals any of them, and each counts towards
    coverage. On an enum, `A | C => { ... }` covers both variants; an arm
    with alternatives binds no names, so write `_` for each payload field
    (`B(_) | D(_) =>`). To use a payload, write one arm per variant. A
    value or variant repeated in or across arms is `E0703`; `_` as one
    alternative is `E0100` (write `_ =>` alone).
  - No ranges (`1..5`), guards or string patterns: test those with `if`.
    A string literal as a pattern is one `E0100` whose note says to compare
    in an `if` chain with `std::str_eq` (`std::bytes_eq_str` for `bytes`).
    A range or a guard after any pattern, enum arms included, is one
    `E0100` naming it.
- Not yet: `match` as an expression, nested patterns. (Enums *can* be
  generic — see below.) A nested pattern such as `Err(FsError::Os(c))` is
  `E0100`; bind the payload and match it inside the arm:
  `Err(e) => { match e { Os(c) => { ... } InteriorNul => { ... } } }`.

## Generics (M5, ADR 0019)

Structs, enums and functions can be parameterized by type. `Option<T>` and
`Result<T, E>` are ordinary library enums, not built-ins.

```cave
enum Option<T> { None, Some(T) }
enum Result<T, E> { Ok(T), Err(E) }

fn choose<T>(cond: bool, a: T, b: T) -> T {
    if cond { return a }
    return b
}

fn main() -> i32 {
    print(choose(true, 7, 9))          // T inferred as i32 -> 7
    let picked: bool = choose::<bool>(true, true, false)  // explicit turbofish
    if picked { print(1) } else { print(0) }

    let a: Option<i32> = Option::Some(42)
    let n: Option<i32> = Option::None  // T supplied by the expected type
    print(choose(false, 1, 2))         // 2
    return 0
}
```

- **Applied generic types** are written `Option<i32>`, `Result<i32, bool>`, and
  may nest.
- **Type arguments on a function call**: inferred from the argument types, or
  given explicitly with turbofish `f::<T, ...>(...)`. A parameter no argument
  pins down is taken from the expected type, through the declared return
  type (ADR 0184): `var m: Map<str> = std::map_new()`. An integer literal
  passed to a bare `T` takes the type the other arguments give `T`
  (`two(big, 4)` with `big: i64`), else `i32`. If nothing determines a
  parameter it is `E0705`: annotate the binding or use turbofish.
- **Enum construction** is `Enum::Variant[(args)]`; the type arguments are
  inferred from the payload arguments (`Option::Some(5)`) or, for a payload-free
  variant, from the expected type (`let x: Option<i32> = Option::None`).
- **Diagnostics**: an undeterminable type argument is `E0705`; a parameter
  inferred to two types is `E0706`; the wrong number of type arguments, or type
  arguments on a non-generic item, is `E0707`.
- Generics are compiled by **monomorphization**: each used `(generic, concrete
  types)` pair becomes its own concrete enum/function, so there is no runtime
  cost or type erasure.
- **Move-only type arguments** are allowed for both generic *enums* and generic
  *functions* (ADR 0022/0023): `Option<str>`, `Option<[i32]>`, and
  `identity::<Option<str>>(...)` all work. After monomorphization each instance
  is a concrete enum/function, so the ordinary copy/move/drop rules apply to the
  type argument — a copyable one (`i32`) is copied and the caller keeps it, a
  move-only one (`str`, `Option<str>`) is moved in (reuse is `E0500`) and a
  returned owner is consumed and dropped exactly once. A generic body that copies
  its parameter simply fails to check at a move-only instantiation (`E0500`).
- **References and generic functions** (ADR 0182): a **reference** is
  never a valid type argument (`E0407`), but a parameter may be written as
  a reference to one, `fn set<T>(a: &mut T, v: T)` or `fn get<T>(a: &T) ->
  T`. Pass a borrow as usual, `set(&mut x, 5)`, or a `&mut` binding, which
  is reborrowed (`set(c, 4)`). Passing any reference where the parameter
  is a bare `T` is an error (`E0407`, and also `E0405` for a `&mut` binding):
  declare the parameter `&T` or `&mut T`. A generic body
  may only use operations valid for every type (there are no trait bounds
  yet). Not yet: turbofish on construction, bounds/where-clauses. Checked
  (2026-12).
- **Generic structs** (ADR 0182) are declared `struct Pair<T> { a: T, b: T }`
  and used as `Pair<i32>`. A literal's type arguments come from the
  expected type (`let p: Pair<i64> = Pair { a: 1, b: 2 }`) or else from its
  field values (`Pair { a: 1, b: 2 }` is `Pair<i32>`); when neither pins a
  parameter down (`S { items: seq_new() }`) it is `E0705`: annotate the
  binding. An instance is an ordinary struct: fields, assignment, owning
  type arguments (`Stack<str>`), sequences of instances, and generic
  functions over them all work. A struct cannot contain itself by value
  (`E0313`); `struct Tree<T> { v: T, kids: [Tree<T>] }` is fine. Checked
  (2026-12).

  ```cave
  struct Stack<T> { items: [T], pushes: i32 }

  fn stack_push<T>(s: &mut Stack<T>, x: T) {
      push(s.items, x)
      s.pushes = s.pushes + 1
  }

  fn main() -> i32 {
      var s: Stack<str> = Stack { items: seq_new(), pushes: 0 }
      stack_push(&mut s, "a")
      stack_push(&mut s, "bc")
      print(len(s.items))     // 2
      return 0
  }
  ```
- **An unused generic function or enum is not checked at all** (ADR 0019: a
  generic is checked only when it is instantiated).
  - **When it is checked.** Only once it is instantiated from checked code:
    - a non-generic function, called or not;
    - or a generic that is itself instantiated.
    A generic used only by another uncalled generic, or only by itself, stays
    unchecked.
  - **What goes unreported.** Errors in its signature or body, even an
    undefined name or an unknown type, until then. Only declaration-level
    errors are reported earlier: syntax errors, duplicate names (functions,
    types, variants, type parameters) and invalid type-parameter names such as
    `i32`.
  - **What you see.** `cave check` says it type-checks, and the program builds
    (checked 2026-12).
  - **Generic enums.** A generic enum's variant payload types are checked only
    once some concrete `E<...>` is used.
  - **What to do.** Before relying on a clean check, use a new generic from a
    non-generic function, such as a test `main`.

## Standard library: `std`, `Option`, `Result`, and `?` (M5, ADR 0020/0021)

`Option<T>` and `Result<T, E>` live in the built-in `std` module (they are the
generic enums above, just shipped with the compiler). A call whose `Result` is
discarded by an expression statement (`f(x)` on its own line) is **warning
E0206** (ADR 0190): handle it with `match` or `?`, or write `let _ = f(x)` to
ignore it on purpose. Import them explicitly —
there is no automatic prelude yet:

```cave
use std::Option
use std::Result

fn checked_div(a: i32, b: i32) -> Result<i32, i32> {
    if b == 0 { return Result::Err(1) }
    return Result::Ok(a / b)
}

// `?` unwraps an `Ok`, or returns the `Err` early. The enclosing function must
// return a `std::Result` with the *same* error type.
fn ratio(a: i32, b: i32, c: i32) -> Result<i32, i32> {
    let x: i32 = checked_div(a, b)?   // on Err(e): `return Result::Err(e)`
    return checked_div(x, c)
}
```

- **When the `use` is needed** (checked against the compiler, 2026-12):
  - To write the bare name: the type `Result<i32, i32>`, or a constructor
    `Result::Ok(1)`. Without it, the type is `E0311` and the constructor is
    `E0601`, each with the note "bring it into scope with use std::Result". A bare `Ok(1)` is not a constructor; it is
    `E0200`, call to undefined function `Ok`, with a note giving the
    `Result::Ok(...)` form (ADR 0111).
  - **Not** to `match` on a value whose type is already a `Result` or
    `Option`, such as one returned by `sqlite::open`. The bare patterns
    `Ok(v)`, `Err(e)`, `Some(v)` and `None` need no import.
  - **Not** to write the qualified type `std::Result<i32, i32>`.
  - **`std` functions work either way.** Write `std::parse_i64_decimal(&b)`
    with no `use`, or `use std::parse_i64_decimal` and then
    `parse_i64_decimal(&b)`. The bare name without the `use` is `E0200`,
    with a note naming both forms (ADR 0119). `cave analyze <file>
    --inspect std::<name>` prints a function's signature.
  - An unused `use` is accepted silently, with no warning, so a clean check
    does not mean every `use` was needed. (Cave has four warnings,
    which never fail a check: E0205, a type parameter named like a type;
    E0206, a discarded `std::Result`; E0207, an expression statement
    whose value is unused; and E0208 (ADR 0243), an
    operation that traps if it is reached: a literal index outside a fixed array, or
    an integer `/` or `%` by a literal `0`.)
- `use std::Option` / `use std::Result` work anywhere — `std` is built into the
  compiler, no source root or `--dep` needed. Type identity still includes the
  module, so `std::Option<i32>` is one type across every module that imports it.
- **`?`** is postfix, binds like `.field`/`[i]`, and applies to a
  `std::Result<T, E>` **or** a `std::Option<T>`. It evaluates the operand once
  and yields the success payload; otherwise it returns early:
  - `result?` in a function returning `std::Result<_, E>` (same `E`): `Ok(v)` ⇒
    `v`; `Err(e)` ⇒ `return Result::Err(e)`.
  - `option?` in a function returning `std::Option<_>`: `Some(v)` ⇒ `v`;
    `None` ⇒ `return Option::None`. There is no error type, so the operand and
    return payload types may differ (an `Option<i32>?` is fine in a function
    returning `Option<bool>`).

  Live owning locals are dropped exactly once on either early-return path.

```cave
use std::Option
fn first_positive(n: i32) -> Option<i32> {
    if n == 0 { return Option::None }
    return Option::Some(n)
}
fn is_positive(n: i32) -> Option<bool> {
    let v: i32 = first_positive(n)?   // None => `return Option::None`
    return Option::Some(v > 0)
}
```

- **Diagnostics**: `result?` outside a `Result`-returning function is `E0708`;
  `option?` outside an `Option`-returning function is `E0711`; a mismatched error
  type (Result) is `E0709`; `?` on anything that is not a canonical
  `std::Result`/`std::Option` (a plain value, or a user enum named
  `Option`/`Result` in another module) is `E0710`.
- **Not yet**: an automatic prelude, and `From`-style error conversion (a
  `result?`'s error type must equal the function's).

### Index of `std` functions

Built from `std/std.cave`: a signature and the first sentence of each doc comment. The test `reference_indexes_every_std_function` checks that every public function has a row with its exact signature, and that no row is stale. `cave analyze FILE --inspect std` prints the same signatures; the sections below give details.

| Function | Signature | Does |
|---|---|---|
| `std::append_byte_slice` | `(out: &mut bytes, source: &[u8])` | Append opaque bytes from a borrowed slice in linear time and constant auxiliary space, without validation or escaping. |
| `std::append_bytes` | `(out: &mut bytes, b: &[u8])` | Append borrowed bytes in order, preserving the caller's source. |
| `std::append_f64` | `(out: &mut bytes, value: f64)` | Append an `f64`'s text (ADR 0196). |
| `std::append_f64_fixed` | `(out: &mut bytes, value: f64, decimals: i32)` | Append `value` with exactly `decimals` digits after the point (ADR 0196). |
| `std::append_i64_decimal` | `(out: &mut bytes, value: i64)` | Append canonical signed decimal ASCII to the caller-owned destination. |
| `std::append_i64_hex` | `(out: &mut bytes, value: i64, min_digits: i32)` | Append the 64 bits of `value` as lowercase hexadecimal, zero-padded to at least `min_digits` digits (ADR 0237). |
| `std::append_str` | `(out: &mut bytes, s: &str)` | Append the UTF-8 bytes of a borrowed string in order. |
| `std::ascii_lower` | `(c: u8) -> u8` | The ASCII lowercase of one byte. |
| `std::ascii_upper` | `(c: u8) -> u8` | The ASCII uppercase of one byte: `a`-`z` become `A`-`Z`; every other byte, including each byte of non-ASCII UTF-8, is returned unchanged (ADR 0242). |
| `std::byte_map_add` | `(m: &mut ByteMap, key: &[u8], delta: i64) -> i32` | Add `delta` to the value for `key` (wrapping, like `+`), starting from 0 for a new key, and return the entry index. |
| `std::byte_map_contains` | `(m: &ByteMap, key: &[u8]) -> bool` | Whether the map holds `key`. |
| `std::byte_map_get` | `(m: &ByteMap, key: &[u8]) -> Option<i64>` | The value stored for `key`, if any. |
| `std::byte_map_index` | `(m: &ByteMap, key: &[u8]) -> i32` | The entry index of `key` (its position in `m.keys` and `m.values`), or -1 if the map does not hold it. |
| `std::byte_map_len` | `(m: &ByteMap) -> i32` | The number of entries. |
| `std::byte_map_new` | `() -> ByteMap` | An empty map with room for 12 entries before it grows. |
| `std::byte_map_put` | `(m: &mut ByteMap, key: &[u8], value: i64) -> i32` | Set the value for `key`, adding an entry if it is new, and return the entry index. |
| `std::bytes_cmp` | `(a: &[u8], b: &[u8]) -> i32` | Compare two byte buffers in ascending byte order (ADR 0143). |
| `std::bytes_eq` | `(a: &[u8], b: &[u8]) -> bool` | Compare two borrowed byte buffers by content. |
| `std::bytes_eq_ignore_ascii_case` | `(a: &[u8], b: &[u8]) -> bool` | Compare borrowed bytes, treating ASCII letters `A`-`Z` and `a`-`z` as equal. |
| `std::bytes_eq_str` | `(b: &[u8], s: &str) -> bool` | Compare raw borrowed bytes with a borrowed string's UTF-8 bytes. |
| `std::bytes_eq_str_ignore_ascii_case` | `(b: &[u8], s: &str) -> bool` | Compare borrowed bytes with a borrowed string's UTF-8 bytes, treating ASCII letters as equal in either case (ADR 0242). |
| `std::bytes_find` | `(input: &[u8], needle: &[u8], from: i32) -> i32` | `bytes_find_str` for a needle held as bytes (not necessarily UTF-8). |
| `std::bytes_find_str` | `(input: &[u8], needle: &str, from: i32) -> i32` | Find `needle` in `input` at or after byte offset `from`. |
| `std::bytes_from_str` | `(s: &str) -> bytes` | A new `bytes` holding a copy of the UTF-8 bytes of borrowed text (ADR 0218). |
| `std::bytes_lower_ascii` | `(b: &mut bytes)` | Lowercase ASCII letters `A`-`Z` in place. |
| `std::bytes_upper_ascii` | `(b: &mut bytes)` | Uppercase ASCII letters `a`-`z` in place; the reverse of `bytes_lower_ascii` (ADR 0242). |
| `std::bytes_starts_with_str` | `(input: &[u8], prefix: &str) -> bool` | Compare the leading raw input bytes with the UTF-8 bytes of a borrowed prefix. |
| `std::bytes_starts_with_str_ignore_ascii_case` | `(input: &[u8], prefix: &str) -> bool` | Whether `input` begins with the UTF-8 bytes of `prefix`, treating ASCII letters as equal in either case (ADR 0242): `MAIL FROM:` and `mail from:` both start with `MAIL FROM:`. |
| `std::ceil` | `(x: f64) -> f64` | The smallest whole number not below `x` (ADR 0197). |
| `std::clone_bytes` | `(input: &[u8]) -> bytes` | Return an independent owning copy of the input without interpreting its bytes. |
| `std::count_ones_i32` | `(x: i32) -> i32` | The number of one bits in `x`; 32 for `-1` (ADR 0228). |
| `std::count_ones_i64` | `(x: i64) -> i32` | The number of one bits in `x`; 64 for `-1` (ADR 0228). |
| `std::discard_prefix` | `(input: &mut bytes, count: i32) -> bool` | Discard `count` leading bytes in the caller-owned buffer. To empty a buffer, assign a new one (`b = seq_new()`), or `let n = len(b)` and then `discard_prefix(&mut b, n)` (`len(b)` cannot be an argument beside `&mut b`: E0403). |
| `std::fabs` | `(x: f64) -> f64` | The absolute value of `x` (ADR 0197). |
| `std::floor` | `(x: f64) -> f64` | The largest whole number not above `x` (ADR 0197). |
| `std::fmax` | `(a: f64, b: f64) -> f64` | The larger of `a` and `b`, as C's `fmax` (ADR 0199). |
| `std::fmin` | `(a: f64, b: f64) -> f64` | The smaller of `a` and `b`, as C's `fmin` (ADR 0199). |
| `std::index_order` | `(n: i32) -> [i32]` | The sequence `0, 1, ..., n - 1` (empty when `n <= 0`). |
| `std::leading_zeros_i32` | `(x: i32) -> i32` | Zero bits above the highest one bit; 32 for `0`, 0 for a negative `x` (ADR 0228). |
| `std::leading_zeros_i64` | `(x: i64) -> i32` | Zero bits above the highest one bit; 64 for `0`, 0 for a negative `x` (ADR 0228). |
| `std::map_contains` | `<V>(m: &Map<V>, key: &[u8]) -> bool` | Whether the map holds `key`. |
| `std::map_index` | `<V>(m: &Map<V>, key: &[u8]) -> i32` | The entry index of `key`, or -1 if the map does not hold it. |
| `std::map_index_or_put` | `<V>(m: &mut Map<V>, key: &[u8], value: V) -> i32` | The entry index of `key`, adding an entry with `value` first if the map does not hold it. |
| `std::map_index_str` | `<V>(m: &Map<V>, key: &str) -> i32` | `map_index` for a `str` key. |
| `std::map_len` | `<V>(m: &Map<V>) -> i32` | The number of entries. |
| `std::map_new` | `<V>() -> Map<V>` | An empty map with room for 12 entries before it grows. |
| `std::map_put` | `<V>(m: &mut Map<V>, key: &[u8], value: V) -> i32` | Set the value for `key`, adding an entry if it is new, and return the entry index. |
| `std::map_put_str` | `<V>(m: &mut Map<V>, key: &str, value: V) -> i32` | `map_put` for a `str` key. |
| `std::map_remove` | `<V>(m: &mut Map<V>, key: &[u8]) -> bool` | Remove `key`'s entry and drop its key and value. |
| `std::map_remove_str` | `<V>(m: &mut Map<V>, key: &str) -> bool` | `map_remove` for a `str` key. |
| `std::parse_f64` | `(input: &[u8]) -> Option<f64>` | Parse a decimal number (ADR 0196). |
| `std::parse_i64_decimal` | `(input: &[u8]) -> Option<i64>` | Parse an optional ASCII minus followed by decimal digits from a shared borrow. |
| `std::parse_nonnegative_i64` | `(b: &[u8]) -> Option<i64>` | Parse ASCII decimal digits from a borrowed buffer, rejecting empty, invalid, or overflowing input. |
| `std::rotate_left_i32` | `(x: i32, n: i32) -> i32` | `x` rotated left by `n` bits, `n` taken modulo 32 (negative rotates right); never traps (ADR 0228). |
| `std::rotate_left_i64` | `(x: i64, n: i64) -> i64` | `x` rotated left by `n` bits, `n` taken modulo 64 (negative rotates right); never traps (ADR 0228). |
| `std::rotate_right_i32` | `(x: i32, n: i32) -> i32` | `x` rotated right by `n` bits, `n` taken modulo 32 (ADR 0228). |
| `std::rotate_right_i64` | `(x: i64, n: i64) -> i64` | `x` rotated right by `n` bits, `n` taken modulo 64 (ADR 0228). |
| `std::round` | `(x: f64) -> f64` | `x` rounded to the nearest whole number, halves away from zero, like C's `round` (ADR 0197). |
| `std::sort_bytes` | `(s: &mut [bytes])` | Sort byte strings in ascending `bytes_cmp` order (unsigned bytes, a prefix first), in place, as `sort_i64` (ADR 0176). |
| `std::sort_f64` | `(values: &mut [f64])` | Sort `values` ascending in place (ADR 0199). |
| `std::sort_i32` | `(s: &mut [i32])` | Sort in ascending order, in place, as `sort_i64` (ADR 0176). |
| `std::sort_i64` | `(s: &mut [i64])` | Sort in ascending order, in place (ADR 0176). |
| `std::sort_order_by_bytes` | `(order: &mut [i32], keys: &[bytes], descending: bool)` | `sort_order_by_i64` with byte-string keys in `bytes_cmp` order (ADR 0192). |
| `std::sort_order_by_f64` | `(order: &mut [i32], keys: &[f64], descending: bool)` | `sort_order_by_i64` with `f64` keys (ADR 0199). |
| `std::sort_order_by_i64` | `(order: &mut [i32], keys: &[i64], descending: bool)` | Reorder `order`, a sequence of indices into `keys`, so that `keys[order[0]], keys[order[1]], ...` ascend (or descend, with `descending`). Stable: equal keys keep their order, so sort by the secondary key first. |
| `std::sqrt` | `(x: f64) -> f64` | The square root of `x`, correctly rounded (ADR 0197). |
| `std::str_cmp` | `(a: &str, b: &str) -> i32` | Compare two borrowed strings in ascending byte order (ADR 0239). |
| `std::str_eq` | `(a: &str, b: &str) -> bool` | Compare two borrowed strings by their UTF-8 bytes (ADR 0239). |
| `std::trailing_zeros_i32` | `(x: i32) -> i32` | Zero bits below the lowest one bit; 32 for `0` (ADR 0228). |
| `std::trailing_zeros_i64` | `(x: i64) -> i32` | Zero bits below the lowest one bit; 64 for `0` (ADR 0228). |
| `std::trunc` | `(x: f64) -> f64` | `x` rounded toward zero to a whole number (ADR 0197). |
| `std::try_to_str` | `(input: bytes) -> Result<str, bytes>` | Consume bytes, returning validated text or the original unchanged bytes. |

### `std::bytes_eq` — compare borrowed bytes by content

```cave
use std::bytes_eq
fn is_name(key: &bytes) -> bool {
    let n = "name"
    var nk = to_bytes(n)
    return bytes_eq(key, &nk)       // exact: same length AND same bytes in order
}
```

`bytes_eq(a: &[u8], b: &[u8]) -> bool` works entirely over borrowed data, so
neither buffer is consumed. Use it to match a key/token **exactly** — a shared
prefix (`nam`, `named`) or an empty buffer is not equal to `name`. Compare a
`str` with `bytes_eq_str` below, without copying.

### `std::bytes_eq_str` — compare borrowed bytes and text

`bytes_eq_str(b: &[u8], s: &str) -> bool` compares raw bytes against the
string's UTF-8 encoding, including embedded NUL; invalid UTF-8 in `b` is simply
compared as bytes. Both inputs are shared borrows and remain owned and usable by
the caller. It copies and allocates nothing, takes linear time in the bytes
inspected, and uses constant auxiliary space. It exits on the first mismatch and
is not constant-time; do not use it to compare secrets.

### `std::str_eq` and `std::str_cmp` — compare text (ADR 0239)

`==`, `!=` and `<` do not compare `str` (`E0309`, whose note names the
call). `str_eq(a: &str, b: &str) -> bool` compares two strings byte for
byte; `str_cmp(a: &str, b: &str) -> i32` returns -1, 0 or 1 in ascending
byte order, a proper prefix first, like `bytes_cmp`. Byte order is
code-point order for UTF-8, not a locale's collation. Both borrow and
copy nothing; a literal is passed as it is:

```cave
fn command_code(verb: &str) -> i32 {
    if std::str_eq(verb, "HELO") {
        return 1
    }
    if std::str_eq(verb, "EHLO") {
        return 2
    }
    return 0
}

fn main() -> i32 {
    let v = "EHLO"
    print(command_code(&v))                 // 2
    print(std::str_cmp(&v, "HELO") < 0)     // true
    return 0
}
```

Neither is constant-time; do not use them to compare secrets. Text held
as `bytes` is compared with `bytes_eq_str` above.

### `std::bytes_starts_with_str` — test a prefix

`bytes_starts_with_str(input: &[u8], prefix: &str) -> bool` reports whether
`input` begins with the UTF-8 bytes of `prefix`. It checks the start of the
buffer only. For a line inside a larger buffer, compare from the line's start
offset byte by byte. Or copy the line into its own `bytes` first, the way
[Parsing lines into a sequence of structs](#parsing-lines-into-a-sequence-of-structs)
collects a field. Both inputs are shared borrows. Like `bytes_eq_str`, it is
not constant-time.

### `std::bytes_find_str` — find text in a buffer

`bytes_find_str(input: &[u8], needle: &str, from: i32) -> i32` returns the
first offset at or after `from` where `input` holds the UTF-8 bytes of
`needle`, or `-1` if there is none.
- An empty `needle` is found at `from`.
- A `from` below 0 or above `len(input)` gives `-1`.
- To find every occurrence, search again from the found offset plus the
  needle's length.
- To search one line of a larger buffer, pass the line's slice
  (`buf[start:end]`); offsets are then relative to the line.
- For a needle held as `bytes` (one read from a file or an argument,
  which need not be UTF-8), use `std::bytes_find(input, needle, from)`,
  with the same rules (ADR 0216).

Both inputs are shared borrows. It allocates nothing and takes
O(len(input) × len(needle)) time. Like `bytes_eq_str`, it is not
constant-time.

```cave
use std::bytes_find_str
fn main() -> i32 {
    let text = "to=<a@example.com>, status=sent"
    let line = to_bytes(text)
    let key = "status="
    let at = bytes_find_str(&line, &key, 0)   // 20; -1 if absent
    return at
}
```

### `std::bytes_eq_ignore_ascii_case` — compare bytes ignoring ASCII case

`bytes_eq_ignore_ascii_case(a: &[u8], b: &[u8]) -> bool` is `bytes_eq` with
ASCII letters `A`-`Z` and `a`-`z` treated as equal. For example, an email
domain or a header name such as `Example.COM` matches `example.com`.
- **Other bytes must match exactly.** That includes `[` and `{`, which differ
  by 32 but are not letters, and every byte of non-ASCII UTF-8. There is no
  Unicode case folding.
- **Borrowing.** Both inputs are shared borrows, so the caller keeps them.
- **Cost.** It copies and allocates nothing, and takes linear time with
  constant auxiliary space.
- **Not constant-time.** It exits on the first mismatch, so don't use it to
  compare secrets (ADR 0125).

### `std::ascii_lower` and `std::bytes_lower_ascii` — ASCII lowercase

- **`ascii_lower(c: u8) -> u8`** returns the lowercase of `A`-`Z` and any
  other byte unchanged.
- **`bytes_lower_ascii(b: &mut bytes)`** lowercases every ASCII letter in
  place. It keeps the length, allocates nothing, and leaves non-ASCII
  UTF-8 bytes alone, so valid UTF-8 stays valid. There is no Unicode case
  folding.

To compare ignoring case without changing anything, use
`bytes_eq_ignore_ascii_case`. To normalize an email domain before storing
or sorting it:

```cave
fn main() -> i32 {
    var dom: bytes = seq_new()
    let raw = "Example.COM"
    std::append_str(&mut dom, &raw)
    std::bytes_lower_ascii(&mut dom)
    let want = "example.com"
    if std::bytes_eq_str(&dom, &want) {
        return 0
    }
    return 1
}
```

`ascii_upper` and `bytes_upper_ascii` do the reverse (ADR 0242). For bytes
against text, `bytes_eq_str_ignore_ascii_case(b, s)` and
`bytes_starts_with_str_ignore_ascii_case(input, prefix)` (ADR 0242) take a
literal as it is:

```cave
fn reply(line: &[u8]) -> i32 {
    if std::bytes_eq_str_ignore_ascii_case(line, "QUIT") {
        return 221
    }
    if std::bytes_starts_with_str_ignore_ascii_case(line, "MAIL FROM:") {
        return 250
    }
    return 500
}

fn main() -> i32 {
    let a = std::bytes_from_str("quit")
    let b = std::bytes_from_str("mail from:<x@a.test>")
    print(reply(&a))   // 221
    print(reply(&b))   // 250
    return 0
}
```

### `std::append_bytes`, `std::append_byte_slice` and `std::append_str` — append borrowed data

`append_bytes(out: &mut bytes, b: &[u8])` copies the source bytes in order;
`append_byte_slice(out: &mut bytes, source: &[u8])` appends the bytes of a
checked half-open slice directly, without a temporary source allocation;
`append_str(out: &mut bytes, s: &str)` copies the string's UTF-8 bytes. Empty
sources leave the destination unchanged. The caller retains ownership of both
values; the destination is exclusively borrowed and the source shared borrowed
during the call, under the existing lexical borrowing rules. Work and destination
growth are proportional to source length, with constant auxiliary space.
Each `push` may grow or relocate backing storage. These helpers return no
recoverable error and inherit existing `push` and allocation failure behavior;
they add no capacity guarantee. They do not validate input or escape it for any
output context.

### `std::append_i64_decimal` — append a signed decimal integer

`append_i64_decimal(out: &mut bytes, value: i64)` appends 1–20 canonical
ASCII bytes, with a minus only for negative values, no leading zeros and no
newline. The caller owns the destination and grants an exclusive borrow; its
existing bytes are preserved. Each push may grow or relocate the destination.
The caller must ensure the resulting length fits `i32::MAX`. The operation
inherits sequence length and allocation failure behavior, with no recoverable
error or atomicity guarantee; failure can leave a partial append.

### `std::append_i64_hex` — append hexadecimal

`append_i64_hex(out: &mut bytes, value: i64, min_digits: i32)` (ADR 0237) appends `value` as lowercase hexadecimal with no
`0x` prefix, zero-padded to at least `min_digits` digits: `255, 2` gives
`ff`, `255, 4` gives `00ff`, `0, 0` gives `0`. A negative value is its
64-bit two's-complement pattern (`-1, 0` gives sixteen `f`s), so a
32-bit hash kept in an `i64` with `& 4294967295` prints with `8`. No
value or `min_digits` makes it trap by itself; `min_digits` is not capped
(a huge one appends that many zeros), and, as for every append, it traps
if the output's length would exceed `i32::MAX`.

### `std::parse_nonnegative_i64` — checked decimal parsing

`parse_nonnegative_i64(b: &[u8]) -> Option<i64>` reads a shared borrow of a
`bytes` buffer or a byte slice (`&line` or `line[i:j]`); the caller retains
ownership and can reuse the buffer. It accepts only ASCII digits
`0` through `9`, including leading zeros. Empty input, any other byte, or a value
above `9223372036854775807` returns `None`; otherwise it returns `Some(value)`.
It scans once with constant auxiliary space and checks for overflow before arithmetic.

### `std::parse_i64_decimal` — checked signed decimal parsing

`parse_i64_decimal(input: &[u8]) -> Option<i64>` (a `bytes` borrow or a byte
slice) accepts an optional ASCII
minus followed by one or more ASCII digits (`-?[0-9]+`), including leading
zeros and `-0`. Values from `-9223372036854775808` through
`9223372036854775807` return `Some(value)`. Empty input, a bare minus, plus,
whitespace, non-ASCII bytes, other malformed input, and out-of-range values
return `None` without trapping or wrapping. It reads a shared borrow without
modifying or allocating the caller's buffer; the caller retains ownership and may
reuse it. The scan takes linear time and constant auxiliary space.

### `std::Map<V>` — a hash map from bytes to any value type

A generic map written in Cave (ADR 0184), with the same index as
`ByteMap`. The value type `V` may be owning: `Map<str>`, `Map<[i64]>`, a
struct.

| Function | Does |
|---|---|
| `map_new<V>() -> Map<V>` | an empty map; `V` comes from the binding: `var m: Map<str> = std::map_new()` |
| `map_len<V>(m: &Map<V>) -> i32` | the number of entries |
| `map_index<V>(m: &Map<V>, key: &[u8]) -> i32` | the entry index, or -1 |
| `map_index_str<V>(m: &Map<V>, key: &str) -> i32` | the same, for a `str` key |
| `map_contains<V>(m: &Map<V>, key: &[u8]) -> bool` | whether present |
| `map_put<V>(m: &mut Map<V>, key: &[u8], value: V) -> i32` | set the value (dropping a replaced one); returns the entry index |
| `map_put_str<V>(m: &mut Map<V>, key: &str, value: V) -> i32` | the same, for a `str` key |
| `map_index_or_put<V>(m: &mut Map<V>, key: &[u8], value: V) -> i32` | the entry index, adding `value` first if the key is new (`value` is dropped otherwise) |
| `map_remove<V>(m: &mut Map<V>, key: &[u8]) -> bool` | remove the entry, dropping its key and value; whether it was there |
| `map_remove_str<V>(m: &mut Map<V>, key: &str) -> bool` | the same, for a `str` key |

- **Counting per key:** `let at = std::map_index_or_put(&mut m, line[s:e],
  Counts { sent: 0, bounced: 0 })`, then `let w = &mut m.values[at]` and
  `w.sent = w.sent + 1`.
- **Values are reached by index.** A `Map<V>` has the fields `keys: [bytes]`
  and `values: [V]` (and internal `slots`). Entry `i` is `m.keys[i]` and
  `m.values[i]`. Read a copyable value (`m.values[i]`), borrow an owning one
  (`let v = &m.values[i]`), change one in place (`let w = &mut
  m.values[i]`), or replace it (`m.values[i] = v`). Change keys only through
  the functions.
- **Removal moves the last entry** into the removed one's index, so an
  index from `map_index` is valid only until the next `map_remove`; entry
  order is insertion order until then.
- Keys and the unseeded hash are as for `ByteMap`.

```cave
use std::Map

fn main() -> i32 {
    var roles: Map<str> = std::map_new()
    let alice = "alice"
    std::map_put_str(&mut roles, &alice, "admin")
    std::map_put_str(&mut roles, &alice, "owner")   // replaces
    let at = std::map_index_str(&roles, &alice)
    if at >= 0 {
        let role = &roles.values[at]
        print(role)                                 // owner
    }
    return 0
}
```

### `std::ByteMap` — a hash map from bytes to `i64`

A map from byte-string keys to `i64` values, written in Cave (ADR 0175). Use
it for counting, totals per key, deduplication and lookup tables; a linear
search over a sequence is far slower beyond a few hundred keys. Its type
is `std::ByteMap` (or `ByteMap` after `use std::ByteMap`): `var m:
std::ByteMap = std::byte_map_new()`, and a function that adds to one takes
`m: &mut std::ByteMap`. A `std::Map<V>` is written the same way:
`m: &mut std::Map<V>`.

| Function | Does |
|---|---|
| `byte_map_new() -> ByteMap` | an empty map |
| `byte_map_len(m: &ByteMap) -> i32` | the number of entries |
| `byte_map_get(m: &ByteMap, key: &[u8]) -> Option<i64>` | the value, if present |
| `byte_map_contains(m: &ByteMap, key: &[u8]) -> bool` | whether present |
| `byte_map_index(m: &ByteMap, key: &[u8]) -> i32` | the entry index, or -1 |
| `byte_map_put(m: &mut ByteMap, key: &[u8], value: i64) -> i32` | set the value; returns the entry index (a position in `keys`/`values`, not a success flag; it cannot fail) |
| `byte_map_add(m: &mut ByteMap, key: &[u8], delta: i64) -> i32` | add to the value (0 if new); returns the entry index, as `byte_map_put` does |

- **Keys are borrowed.** A new key's bytes are copied into the map (one
  allocation); looking up or updating an existing key allocates nothing. A key
  is a `&[u8]`, so pass a buffer (`&k`) or a slice of a line (`line[s:e]`,
  ADR 0191) without copying it.
- **Entries keep insertion order.** The fields are `keys: [bytes]` and
  `values: [i64]`. Entry `i` is `m.keys[i]` and `m.values[i]`, for `0 <= i < byte_map_len(&m)`. Borrow a key with `let k =
  &m.keys[i]`. Read the fields, but change entries only through the
  functions: a key edited in place is no longer found.
- **Other value types:** use `std::Map<V>` (below).
- There is no removal. Lookups are expected constant time. The hash
  (64-bit FNV-1a) is not seeded: input chosen by an attacker can make every
  operation linear, so bound the number of keys from untrusted input.
- `std::Option` must be imported for `byte_map_get`'s result
  (`use std::Option`).

```cave
use std::Option

fn main() -> i32 {
    var counts = std::byte_map_new()
    var word: bytes = seq_new()
    push(word, 'o')
    push(word, 'k')
    std::byte_map_add(&mut counts, &word, 1)
    std::byte_map_add(&mut counts, &word, 1)
    match std::byte_map_get(&counts, &word) {
        Some(n) => { print(n) }       // 2
        None => { }
    }
    var i = 0
    while i < std::byte_map_len(&counts) {
        let k = &counts.keys[i]
        print(len(k))                 // 2
        print(counts.values[i])       // 2
        i = i + 1
    }
    return 0
}
```

Checked (2026-12).

## C FFI (M5, ADR 0024/0025/0026)

Call C functions across the native boundary. Fixed-width integers (ADR 0024) and
borrowed byte buffers (ADR 0025) cross as parameters.

```cave
extern "C" fn fixture_add(a: i32, b: i32) -> i32  // declared; no Cave body
extern "C" fn count(p: &bytes) -> i64             // &bytes -> (ptr, len)
extern "C" fn read(fd: i32, buf: &mut bytes) -> i64 = "cave_fs_read"  // link-name

fn main() -> i32 {
    print(fixture_add(2, 3)) // 5 — resolved by the host linker
    return 0
}
```

- **ABI**: only `extern "C"` (any other ABI is `E0712`).
- **Link name**: the declared (unqualified) name is the C link symbol unless an
  optional `= "symbol"` clause overrides it, decoupling the link symbol from the
  Cave name (e.g. a Cave `read` binding linking to a shim's `cave_fs_read`). A
  non-string after `=` is a parse error.
- **Scalar types**: `i32`→`int32_t`, `i64`→`int64_t`, `u8`→`uint8_t`,
  `f64`→`double` (ADR 0200, for owner review), and an omitted return
  (`void`). The mapping is identity (no marshalling).
- **Borrowed byte buffers** (parameters only): `&bytes`/`&str`→
  `const uint8_t *, size_t` and `&mut bytes`→`uint8_t *, size_t` — one Cave
  reference expands to a **pointer + length** pair read off the buffer header
  (no copy). A buffer argument is an ordinary borrow, so `f(&buf, &mut buf)` is a
  conflict (`E0401`), the owner stays live for the call, and the reference can't
  escape. An empty buffer crosses as `(NULL, 0)`. The foreign side must respect
  the length and not retain the pointer after return.
- **Rejected types** (`E0713`): `bool`, by-value `str`/`[T]`, structs, enums,
  `&mut str`, non-`u8` buffers, non-buffer references. A reference **return**
  type is `E0412` (so a buffer can be borrowed but not returned).
- **Symbol**: the declared (unqualified) name is the raw C link symbol; the Cave
  name is module-qualified as usual, and `pub` exports it.
- **Linking**: `cave build`/`run --link <file|flag>` passes a `.c`/`.o`/`.a` file
  or a `-l`/`-L` flag to the C toolchain. libc is linked automatically, so libc
  wrappers need no `--link`. The C math library is not: a libm function such
  as `extern "C" fn pow(a: f64, b: f64) -> f64` needs `--link -lm`. A missing symbol is reported as a clear FFI link
  error naming `--link`.
- **Target**: the FFI requires an LP64 target; a program with any `extern "C"`
  statically asserts `size_t`/`ssize_t`/`off_t` are 8 bytes and otherwise fails
  to compile (rather than miscompiling an `i64`↔`off_t`/`ssize_t` boundary).
- **libc shims**: Cave never emits its own prototype for a libc symbol.
  Built-in modules route libc calls through a C shim (e.g. `std/fs_shim.c`) that
  includes the real headers and calls libc through its actual declaration
  (crucial for variadic `open`), exposing fixed-width `cave_*` symbols. The shim
  is embedded and appended to the generated C, so the program links standalone
  (no `--link`). Your own `--link` C is unaffected.
- **Interpreter**: the reference interpreter has no FFI; reaching a foreign call
  traps with a message naming the symbol (it never fabricates a result).
- **Not yet**: foreign ownership, `open` creation flags/modes, non-`u8` buffers,
  slice views, `bool`/struct/enum marshalling, callbacks, varargs, errno.

### Index of `fs` functions

Built from `std/fs.cave`: a signature and the first sentence of each doc comment. The test `reference_indexes_every_std_function` checks that every public function has a row with its exact signature, and that no row is stale. `cave analyze FILE --inspect fs` prints the same signatures.

| Function | Signature | Does |
|---|---|---|
| `fs::close` | `(f: File) -> i32` | Close a handle explicitly, **consuming** it (so it is not also dropped), and return the close result. |
| `fs::close_fd` | `(fd: i32) -> i32` | Close a file descriptor. |
| `fs::create_file` | `(path: &str) -> Result<File, FsError>` | Exclusively create `path` for writing as an owning `File` (ADR 0028). |
| `fs::create_file_bytes` | `(path: &bytes) -> Result<File, FsError>` | `create_file` for a raw byte path (ADR 0208): exclusive creation, so an existing file is `Err(Os(EEXIST))` with its contents intact. |
| `fs::create_new` | `(path: &str) -> Result<i32, FsError>` | Exclusively create `path` for writing, returning `Ok(fd)` with a writable descriptor **to close with `close_fd`**, or a typed error (ADR 0027). |
| `fs::create_or_truncate` | `(path: &str) -> Result<File, FsError>` | Create `path` for writing, or **truncate it to empty** if it already exists, as an owning `File` (ADR 0141). |
| `fs::create_or_truncate_bytes` | `(path: &bytes) -> Result<File, FsError>` | `create_or_truncate` for a raw byte path, such as an argument from `args::get` that is not UTF-8 (ADR 0208). |
| `fs::dup_fd` | `(fd: i32) -> i32` | Duplicate a file descriptor, returning the lowest-numbered free descriptor, or -1 on error. |
| `fs::ignore_write_signals` | `() -> i32` | Opt-in. |
| `fs::into_fd` | `(f: File) -> i32` | **Consume** a handle and return its raw descriptor, transferring the close responsibility to the caller. |
| `fs::is_interrupted` | `(error: &FsError) -> bool` | Whether an error is the operating system's EINTR. |
| `fs::is_terminal` | `(fd: i32) -> i32` | Whether `fd` refers to a terminal. |
| `fs::open` | `(path: &str) -> i32` | Open `path` for reading, returning a descriptor (`>= 0`) **to close with `close_fd`**, or a negative error. |
| `fs::open_append` | `(path: &str) -> Result<File, FsError>` | Open `path` for **appending**, creating it if it does not exist, as an owning `File` (ADR 0163). |
| `fs::open_append_bytes` | `(path: &bytes) -> Result<File, FsError>` | `open_append` for a raw byte path (ADR 0208): every write goes to the end, only a regular file is opened, and existing contents are never changed. |
| `fs::open_file` | `(path: &str) -> Result<File, FsError>` | Open `path` for reading as an owning `File` (ADR 0028). |
| `fs::open_regular_file` | `(path: &str) -> Result<File, FsError>` | Open `path` for reading as an owning `File`, accepting **regular files only**. |
| `fs::open_regular_file_bytes` | `(path: &bytes) -> Result<File, FsError>` | Open a raw byte path as an owning regular file. |
| `fs::read` | `(fd: i32, buf: &mut bytes) -> i64` | One `read(2)` of up to `len(buf)` bytes into `buf`, whose length does not change: the count, 0 at end of file, or -1 on error. |
| `fs::read_all` | `(path: &str) -> Result<bytes, FsError>` | Read a whole file into a new buffer (ADR 0150). |
| `fs::read_all_bytes` | `(path: &bytes) -> Result<bytes, FsError>` | Read a whole **regular** file whose path is raw bytes, such as a command-line argument from `args::get` that is not UTF-8. A directory gives `Err(Os(21))`, and a FIFO, socket or device `Err(Os(19))`. |
| `fs::read_file` | `(f: &File, buf: &mut bytes) -> i64` | Read up to `len(buf)` bytes from a borrowed handle into `buf`, returning the count transferred (`0` = EOF, `-1` on error). |
| `fs::read_file_status` | `(f: &File, buf: &mut bytes) -> Result<i64, FsError>` | Read into the caller's buffer, returning the count or the original OS error. |
| `fs::read_stdin` | `(out: &mut bytes) -> Result<i64, FsError>` | Read all of standard input and append it to `out` (ADR 0162), returning the number of bytes appended. |
| `fs::read_to_end` | `(f: &File, out: &mut bytes) -> Result<i64, FsError>` | Read everything left in a borrowed handle and append it to `out` (ADR 0150), returning the number of bytes appended. |
| `fs::realpath` | `(path: &bytes, out: &mut bytes) -> i64` | Resolve `path` to its canonical, symlink-free absolute form (`realpath(3)`, ADR 0033). |
| `fs::remove` | `(path: &str) -> Result<i32, FsError>` | Remove the name `path` with `unlink(2)` (ADR 0155). |
| `fs::remove_bytes` | `(path: &bytes) -> Result<i32, FsError>` | `remove` for a raw byte path (ADR 0208). |
| `fs::rename` | `(from: &str, to: &str) -> Result<i32, FsError>` | Rename `from` to `to` with `rename(2)` (ADR 0154). |
| `fs::rename_bytes` | `(from: &bytes, to: &bytes) -> Result<i32, FsError>` | `rename` for raw byte paths (ADR 0208), such as arguments from `args::get` that are not UTF-8. |
| `fs::seek_cur` | `() -> i32` | The `whence` for `seek_fd`: relative to the current offset. |
| `fs::seek_end` | `() -> i32` | The `whence` for `seek_fd`: relative to the end of the file. |
| `fs::seek_fd` | `(fd: i32, offset: i64, whence: i32) -> i64` | Reposition the offset of `fd` to `offset` relative to `whence` (one of `seek_set`/`seek_cur`/`seek_end`). |
| `fs::seek_set` | `() -> i32` | The `whence` for `seek_fd`: relative to the start of the file. |
| `fs::sync_dir` | `(path: &str) -> Result<i32, FsError>` | Flush a directory's entries to storage (ADR 0154). |
| `fs::sync_dir_bytes` | `(path: &bytes) -> Result<i32, FsError>` | `sync_dir` for a raw byte path (ADR 0208). |
| `fs::sync_fd` | `(fd: i32) -> i32` | Flush a descriptor's in-core data to the storage device. |
| `fs::truncate_fd` | `(fd: i32, length: i64) -> i32` | Truncate or extend the file open on `fd` to exactly `length` bytes. |
| `fs::try_open` | `(path: &str) -> Result<i32, FsError>` | Open `path` for reading, returning `Ok(fd)` with a descriptor **to close with `close_fd`**, or a typed error (ADR 0027). |
| `fs::write` | `(fd: i32, buf: &bytes) -> i64` | One `write(2)` of `buf` (after flushing `print` output): the count written, which may be short, or -1 on error; `write_all` loops. |
| `fs::write_all` | `(fd: i32, buf: &[u8]) -> bool` | Write the whole buffer to `fd`, looping until every byte is written. |
| `fs::write_file` | `(f: &File, buf: &bytes) -> i64` | Write up to `len(buf)` bytes from `buf` to a borrowed handle, returning the count written (`-1` on error). |
| `fs::write_status` | `(fd: i32, buf: &bytes) -> i64` | Like `write`, but a failure reports its cause. |
| `fs::write_str` | `(fd: i32, s: &str) -> bool` | Write the text `s` to `fd` completely, as `write_all` does for bytes. |

### `fs` — the first stdlib FFI wrapper

The built-in `fs` module is ordinary Cave over libc's descriptor operations
(ADR 0024/0025). Import its items explicitly; libc links automatically:

```cave
use fs::dup_fd
use fs::close_fd
use fs::write

fn main() -> i32 {
    let d: i32 = dup_fd(1)   // duplicate stdout
    let m = "hi\n"
    var msg = to_bytes(m)
    print(write(d, &msg))    // 3 — writes "hi\n" to the duplicate
    print(close_fd(d))       // 0
    print(close_fd(d))       // -1 (already closed)
    return 0
}
```

Integer ops: `close_fd`, `dup_fd`, `sync_fd`, `truncate_fd(fd, len: i64)`,
`seek_fd(fd, off: i64, whence)` with `seek_set`/`seek_cur`/`seek_end`, and
`is_terminal`. Buffer ops over existing descriptors (ADR 0025):
`read(fd, &mut buf) -> i64` and `write(fd, &buf) -> i64`, which return the byte
count transferred (`0` = EOF for `read`, `-1` on error) and may transfer
**fewer** bytes than offered — loop on the return value. `read` reads at most
`len(buf)` bytes, so size `buf` first: with an empty buffer it returns `0`
without reading, so `0` means EOF only for a nonempty buffer (as with
`read_file`). `write_all(fd, &buf) ->
bool` does that loop for you: it writes the whole buffer, handling short writes,
and returns `false` on an error or zero-progress write — the right way to emit a
complete message (e.g. a diagnostic to stderr, `fd` 2). An empty buffer writes
nothing and returns `true`. `write_str(fd, s: &str) -> bool` does the same for
text, so a literal can be written directly: `fs::write_str(2, "usage: tool
FILE\n")` (it copies the text into a buffer first). `write_all` takes a
slice `&[u8]` (ADR 0194), so `&buf` and a range `buf[s:e]` (one line of
a larger buffer) both work without a copy.

`realpath(path: &bytes, out: &mut bytes) -> i64` (ADR 0033) resolves `path`
(just the path's bytes; a trailing 0 is allowed but not needed, and a 0 byte
inside it is `-22`, `EINVAL`) to its canonical, symlink-free absolute form, writing it into a
pre-sized `out` (e.g. 4096 bytes) and returning the canonical length (`>= 0`) or
`-errno`. Used for package identity (two paths — even via a symlink — that reach
the same directory compare equal).

Open-by-path (ADR 0026): `open(path: &str) -> i32` opens `path` read-only and
returns a descriptor `>= 0` (close it with `close_fd`), `-1` on an OS error
(e.g. a missing file), or `-2` if `path` contains an **interior NUL byte**
(rejected in Cave before any syscall). The wrapper NUL-terminates a fresh owned
buffer and borrows it for the call.

Typed errors and exclusive create (ADR 0027): `FsError` is
`enum FsError { InteriorNul, Os(i32) }` (`Os` carries libc's `errno`). Two typed
operations return `Result<i32, FsError>`:

- `try_open(path: &str)` — read-only open; `Ok(fd)`, or `Err(Os(errno))` /
  `Err(InteriorNul)`.
- `create_new(path: &str)` — exclusively create for writing
  (`O_WRONLY|O_CREAT|O_EXCL`, mode 0644). Fails with `Err(Os(17))` (`EEXIST`) if
  the path exists, **leaving its contents intact**.

```cave
use fs::create_new
use fs::try_open
use fs::read
use fs::write
use fs::close_fd
use fs::FsError
use std::Result

fn main() -> i32 {
    let p = "/tmp/cave-note.txt"
    let c = create_new(&p)            // Result<i32, FsError>
    match c {
        Ok(fd) => {
            let m = "hi"
            var msg = to_bytes(m)
            print(write(fd, &msg))    // 2
            print(close_fd(fd))       // 0 — the caller closes it
        }
        Err(e) => {
            match e {
                InteriorNul => { return 2 }
                Os(code) => { print(code) } // e.g. 17 (EEXIST) if it existed
            }
        }
    }
    return 0
}
```

**Descriptor ownership**: every `fs` call that returns a *raw descriptor* —
`open`, `try_open`, `create_new`, `dup_fd` — hands it to the caller, who must
`close_fd` it. The descriptor ops (`read`, `write`, `seek_fd`, …) do not.

### Owning file handles — `File` (ADR 0028)

`File` is a built-in **move-only** handle that owns one descriptor and **closes
it exactly once on scope exit** (no retry). Like `str`, it is a built-in type
name. Write `File` in a signature (`fn scan(f: File)`, `fn g(f: &File)`) with
no `use`: `use fs::File` is `E0602`. It reuses the ownership rules: moving
it transfers the close; reuse after a move or an explicit close is `E0500`; it
may not sit in a struct or array (`E0506`).

```cave
use fs::create_file
use fs::open_file
use fs::read_file
use fs::write_file
use fs::close
use fs::FsError
use std::Result

fn write_then_read(p: &str) -> Result<i32, FsError> {
    let w = create_file(p)?        // owning File; `?` moves it out of the Result
    let m = "hi"
    var msg = to_bytes(m)
    let n = write_file(&w, &msg)   // borrow the handle for the write
    let _ = close(w)               // explicit close consumes `w` (not also dropped)

    let r = open_file(p)?          // another owning File
    let z = "    "
    var buf = to_bytes(z)
    let k = read_file(&r, &mut buf)
    return Result::Ok(buf[0])      // `r` drops here → closed exactly once
}
```

- `open_file`/`create_file` → `Result<File, FsError>` (owning; no explicit close
  needed — the handle drops). `create_file` is exclusive-create (`EEXIST` if the
  path exists, contents intact).
- **To read a path that must be a regular file,** use
  `fs::open_regular_file(path: &str) -> Result<File, FsError>`: a directory
  is `Err(Os(21))` (EISDIR) and a FIFO, socket or device `Err(Os(19))`
  (ENODEV), never a hang. `fs::open_regular_file_bytes(path: &bytes)` takes
  the path as raw bytes, such as a command-line argument that is not UTF-8.
  To read such a file whole, `fs::read_all_bytes(path: &bytes) ->
  Result<bytes, FsError>` is `read_all` through `open_regular_file_bytes`.
- **There is no `exists` or `stat` function.** To make sure an output
  name is not taken, create it with `fs::create_file` (or
  `create_file_bytes`): `Err(Os(17))` (EEXIST) means something is there,
  whether a file, a directory or a symbolic link, even one whose target
  is missing. This also avoids the race between checking and creating.
  Opening is not a reliable test: `open_regular_file` on a dangling
  symbolic link gives `Err(Os(2))` (ENOENT), as for a missing name, and
  `Os(20)` (ENOTDIR) when a parent is not a directory. (Checked against
  the compiler, 2026-12-11.)
- **To write an output file, replacing what is there,** use
  `fs::create_or_truncate(&path) -> Result<File, FsError>` (ADR 0141), or
  `fs::create_or_truncate_bytes(&path)` when the path is raw bytes from
  `args::get` (ADR 0208), so a name that is not UTF-8 still works:
  - it creates the file, or truncates an existing **regular** file to
    empty;
  - errors:
    - a directory is `Os(21)` (`EISDIR`);
    - a device such as `/dev/null`, a terminal, or a FIFO with a reader is
      `Os(19)` (`ENODEV`);
    - a FIFO with no reader is `Os(6)` (`ENXIO`);
    - a missing directory, or an empty path, is `Os(2)` (`ENOENT`);
    - no permission is `Os(13)` (`EACCES`);
    - an interior NUL is `InteriorNul`;
  - in these error cases the file is not truncated or written. A
    non-regular target is still opened briefly, so a reader waiting on a
    FIFO sees end of file;
  - a new file gets mode 0644, less the umask;
  - it follows symbolic links, as the shell's `>` does: a dangling link
    creates its target. It is not atomic.

  To write the whole buffer, hand the descriptor to `write_all` and close
  it yourself:
  `let fd = fs::into_fd(f)`, then `fs::write_all(fd, &buf)`, then
  `fs::close_fd(fd)`.
  - `write_all` returns `false` if a write failed.
  - `close_fd` returns `0`, or `-1` on error, which is when some file
    systems report a failed write.
  - To report every failure, check both:
    `if !ok || fs::close_fd(fd) != 0 { return 1 }`.

  Checked (2026-12).
- **To add to the end of a file,** such as a log, use
  `fs::open_append(&path) -> Result<File, FsError>` (ADR 0163). It creates a
  missing file and never changes what is already there. Every write goes to
  the current end, even if another process appended in between; write each
  record with `write_all` so a short write is retried. Records from two
  processes can still interleave after a short write (see ADR 0163). Its errors and its
  regular-file-only rule are those of `create_or_truncate`.
- **To replace a file atomically,** so that a reader sees either the old
  contents or the new and never a partial file (ADR 0154):
  1. create a temporary file in the same directory with
     `fs::create_file(&tmp)`. It is exclusive: a name that already exists,
     including a planted symbolic link, is `Os(17)` (`EEXIST`), not
     followed. Give each concurrent writer its own temporary name (for
     example `path` plus `.tmp.` and `proc::self_pid()`), and expect
     `EEXIST` if a failed run left one behind;
  2. write the new contents, as above;
  3. `fs::sync_fd(fd)`, then `fs::close_fd(fd)`, checking both;
  4. `fs::rename(&tmp, &path) -> Result<i32, FsError>`, which gives
     `Ok(0)`;
  5. `fs::sync_dir(&dir) -> Result<i32, FsError>`, so that the rename
     itself survives a crash.

  If a step before the rename fails, delete the temporary with
  `fs::remove(&tmp) -> Result<i32, FsError>` (ADR 0155: `unlink`; a
  directory is refused; a link is removed itself).

  Errors:
  - `rename` needs both paths on one file system (`Os(18)`, `EXDEV`);
  - a missing source is `Os(2)`;
  - a non-empty directory as the target is `Os(39)` (`ENOTEMPTY`);
  - `sync_dir` on a file is `Os(20)` (`ENOTDIR`);
  - an interior NUL is `InteriorNul`.

  `rename` does not follow a symbolic link: it renames the link. The
  new file keeps the temporary's mode (0644 less the umask), not the
  replaced file's. If the two names are already the same file (hard
  links), `rename` does nothing. Over NFS, other clients may see the old
  contents for a while.
- **Reads/writes borrow the handle**: `read_file(&f, &mut buf)` /
  `write_file(&f, &buf)` are the normal I/O path — no raw descriptor is exposed.
  `read_file(f: &File, buf: &mut bytes) -> i64` returns the count read, `0` at
  end of file, or `-1` on error. It reads at most `len(buf)` bytes, so an
  empty buffer (`seq_new()`) also returns `0` at any position: size the
  buffer first, as in [Reading a file in chunks](#reading-a-file-in-chunks), or
  use `read_all`/`read_to_end` ([Reading a whole file](#reading-a-whole-file)). `cave analyze <file> --inspect fs`
  lists every `fs` signature.
- **Whole file in one call** (ADR 0150): `read_all(path: &str) ->
  Result<bytes, FsError>` opens, reads everything and closes;
  `read_to_end(f: &File, out: &mut bytes) -> Result<i64, FsError>` appends
  the rest of an open handle to `out`. Both retry EINTR; see [Reading a
  whole file](#reading-a-whole-file).
- **All of standard input** (ADR 0162): `read_stdin(out: &mut bytes) ->
  Result<i64, FsError>` appends everything on stdin to `out`, as
  `read_to_end` does for a file, and returns the count. A trailing newline
  stays in `out`. To bound an untrusted input more tightly than `i32::MAX`,
  read it in chunks with `read(0, &mut buf)`.
- `close(f)` consumes the handle, closes once, and returns the result (`0`, or
  `-errno`); do **not** retry (the descriptor is already released).
- `into_fd(f) -> i32` **consumes** the handle and hands you the descriptor (and
  the close duty) — the explicit way to leave the owning world; you then
  `close_fd` it. (There is no borrowing `fd(&f)` accessor: it would hand back a
  copyable descriptor that outlives the borrow; use `read_file`/`write_file` for
  I/O, or `into_fd` to take ownership.)

Every `fs` libc call is routed through a header-checked C shim (`cave_fs_*`), so
Cave emits no bare libc prototype; the shim links automatically.

### `args` — command-line arguments (ADR 0031)

Read this process's arguments. `count()` is argc (including the program name);
`get(i, out)` **copies** argument `i`'s bytes into an owned buffer. As with any
module, `args::count()` and `args::get(i, &mut buf)` work without a `use`.

```cave
use args::count
use args::get
use std::Result

fn main() -> i32 {
    if count() < 2 {
        return 2               // no argument
    }
    var buf: bytes = seq_new()
    let got = get(1, &mut buf)
    // Arguments are raw bytes. `std::try_to_str` validates them and moves
    // `buf` on every path: `Ok` owns the text, `Err` the original bytes.
    match std::try_to_str(buf) {
        Ok(path) => {
            print(len(path))   // a valid `str`: pass `&path` to open or spawn
            return 0
        }
        Err(raw) => {
            return 2           // not UTF-8
        }
    }
}
```

Convert the argument on every path, as here. Writing `if is_utf8(buf) {
let path = to_str(buf) }` moves `buf` on one path only; that compiles
(ADR 0181), but `buf` cannot be used after the `if` (`E0500`).

- `count() -> i32` — argc; argument 0 is the program name.
- `get(i: i32, out: &mut bytes) -> bool` — append argument `i`'s bytes to `out`
  (an owned copy); `false` if `i` is out of range. Arguments are **raw bytes** —
  argv is not guaranteed to be UTF-8.
- A program that uses `args` is native-only (the interpreter traps on the call).
- **To read an integer argument,** use `std::parse_i64_decimal(&buf)`. It
  returns `Some(v)`, or `None` if the bytes are not a decimal `i64`; a
  leading `-` is accepted. Match on the result without a `use`.

### `proc` — synchronous process execution (ADR 0030)

Run an external program and wait for it, inheriting stdin/stdout/stderr. Built
on a header-checked `posix_spawn` + `waitpid` shim; `execv`-style (explicit
path, no `PATH` search) and **no shell**, so arguments reach the child verbatim.

```cave
use proc::spawn_wait
use proc::arg_append
use proc::ProcResult

fn main() -> i32 {
    // Build the packed argv: each argument followed by a NUL. This IS the whole
    // argv including argv[0]; the executed file is the separate `path`.
    var argv: bytes = seq_new()
    let a0 = std::bytes_from_str("cc")
    let r0 = arg_append(&mut argv, &a0)   // argv[0]
    let a1 = std::bytes_from_str("--version")
    let r1 = arg_append(&mut argv, &a1)

    let path = "/usr/bin/cc"
    match spawn_wait(&path, &argv) {
        Exited(code) => { return code }       // normal exit (0..255)
        Signaled(sig) => { return 0 - sig }   // killed by a signal
        SpawnError(e) => { return 0 - e }     // posix_spawn failed (errno)
        WaitError(e) => { return 0 - e }      // waitpid failed (errno)
    }
}
```

- `spawn_wait(path: &str, argv: &bytes) -> ProcResult` — spaces and shell
  metacharacters in `path`/arguments are literal (no shell). `path` is run
  directly: no `PATH` search. An interior NUL in `path` gives
  `SpawnError(22)` (`EINVAL`) without a syscall. `path` is a `&str`, so a
  program whose path bytes are not valid UTF-8 cannot be named (`to_str`
  needs valid UTF-8); arguments are `bytes` and may be any bytes but NUL.
- `arg_append(buf: &mut bytes, arg: &[u8]) -> bool` — append one argument plus
  its NUL separator; returns `false` for an interior NUL in `arg`, and preserves
  an empty argument. The buffer is the **whole argv, argv[0] included**:
  append the program name (conventionally `path`) first. A helper that takes
  `buf: &mut bytes` forwards it as `proc::arg_append(buf, arg)` (an
  implicit reborrow, ADR 0180).
  `arg` may be a whole buffer (`&w`) or a slice of one (`line[s:e]`), so
  the words of a command line can be appended without copying each first
  (ADR 0223).
- `ProcResult` keeps a launch failure (`SpawnError`/`WaitError`, carrying
  `errno`) separate from how the child finished (`Exited`/`Signaled`).
  A program that cannot be started is `SpawnError`, never a child exit
  of 127 as from a shell. Treat any `SpawnError` as "cannot run"; the
  code says why, but it does not map one to one onto a cause:
  - `2` (`ENOENT`): the file is missing, **or** it is a script whose
    `#!` interpreter is missing;
  - `13` (`EACCES`): no execute permission, or a directory;
  - `8` (`ENOEXEC`): executable but not a program, such as a script with
    no `#!` line, an empty file or a damaged binary. There is no
    fallback to `/bin/sh`.

  (Checked on Linux with glibc, 2026-12-12.)
- The reference interpreter traps on the foreign call, so a `proc` program is
  native-only (as with `fs`).

#### `proc::env_get` — read an environment variable (ADR 0240)

`env_get(name: &str, out: &mut bytes) -> bool` appends the value of
environment variable `name` to `out`, like `args::get`. It returns
`false`, leaving `out` unchanged, when the variable is not set, when
`name` is empty or holds `=` or a NUL byte, or when the result would
not fit `i32::MAX` bytes. A variable set to the empty string returns
`true` and appends nothing. The value is raw bytes; check `is_utf8`
before `to_str`. There is no `set`: Cave does not change its own
environment.

```cave
use proc::env_get

fn main() -> i32 {
    var port: bytes = seq_new()
    if !env_get("PORT", &mut port) {
        std::append_str(&mut port, "8080")    // a default
    }
    print(&port)
    return 0
}
```

Native-only, like the rest of `proc`.

`quarry/quarry.cave` composes `args`, `fs` I/O, `std::bytes_eq`, and
`proc::spawn_wait` into the first Cave-native local build, driven from the
command line (`quarry build --compiler <path> --manifest <path>`): it reads a
manifest, resolves the entry/dependency paths against the manifest's directory,
and runs `cave build …` with package-scoped `--dep-edge` bindings. `quarry analyze
--manifest <m> [--explain FILE:LINE] [--json]` reuses that same graph but runs
`cave analyze …` instead, writing no object (ADR 0077). A manifest
that omits `entry` uses the conventional `src/main.cave`, and may list
**multiple** `dep:alias=root` dependencies (duplicate aliases are rejected).
Quarry reads each dependency's own manifest **transitively** (beside its
`<package>/src` root). A package may import only what resolves in its own scope,
so an app cannot import a transitive dependency without declaring it (it does not
resolve → E0600 / E0601). A missing dependency source names the declaring
manifest; a cycle (detected by **filesystem-canonical** package identity, so
symlinks and aliases don't fool it) reports the alias chain.

**Package-scoped module identity (ADR 0034).** An import alias belongs to the
importer; a module's identity is its **canonical package root** (its directory,
symlinks resolved) **plus its name within that package** — not the canonical
source *file*. So the *same* package reached under two aliases or through a
symlinked directory is **one** module and one nominal type (a public type handed
between two branches of a diamond type-checks), while **two different** packages
that each expose a module named `util` stay distinct types — even though both are
written `util::Thing`. Because identity is the root and not the file, one source
file symlinked into two distinct package roots stays two modules, each resolving
its own siblings and dependency bindings. Qualified names, types, and generated
symbols derive from this identity; diagnostics show the source-level alias you
wrote.

Committed examples are in
`quarry/example/` (one dependency), `quarry/example-multi/` (two), and
`quarry/example-chain/` (transitive, app → greet → format). The full local
workflow (command, manifest format, resolution, identity, errors) is documented
in `docs/quarry-workflow.md`.

`proc::fork`, `proc::wait_any` and `proc::exit_now` are described under
"TCP over loopback (`net`, `proc::fork`)" below.

### `crypto` — OS randomness and constant-time equality (ADR 0097)

Use `crypto` for secrets such as session ids, CSRF tokens and reset tokens.
- Randomness comes from `getrandom(2)`. A failure is returned, never replaced
  by a weaker source.
- `crypto::equal(a: &bytes, b: &bytes) -> bool` compares secrets without an
  early exit: the time depends only on the length. Lengths are not treated
  as secret, so buffers of different lengths are unequal at once. Use
  `std::bytes_eq` for ordinary data.
- `crypto` itself has no hashing or encryption. Hashing is in
  [`digest`](#digest--sha-256-and-hmac-sha-256-adr-0099), and password
  hashing is in `password`. There is no encryption API yet. Do not invent
  one.

```cave
fn main() -> i32 {
    match crypto::token_hex(32) {
        Ok(token) => {
            // 64 lowercase hex characters (256 random bits).
            if len(token) != 64 { return 1 }
        }
        Err(e) => {
            match e {
                InvalidLength => { return 2 }
                Os(code) => { return 3 }
            }
        }
    }
    return 0
}
```

### `digest` — SHA-256 and HMAC-SHA-256 (ADR 0099)

`digest::sha256(&data)` and `digest::hmac_sha256(&key, &data)` return
`Result<bytes, DigestError>` holding 32 bytes. `digest::to_hex(&d)` gives
lowercase hex. They come from OpenSSL libcrypto, so using `digest` links
`-lcrypto`.
- Compare a received MAC with `crypto::equal`. For a hex signature such as
  `sha256=<hex>`, build the expected text in a `bytes` (`std::append_str`
  with `"sha256="` and the `to_hex` result) and compare the whole header
  value with it.
- SHA-256 is **not** a password hash.

```cave
fn main() -> i32 {
    let text = "abc"
    var data: bytes = seq_new()
    std::append_str(&mut data, &text)
    match digest::sha256(&data) {
        Ok(d) => {
            let hex = digest::to_hex(&d)
            if len(hex) != 64 { return 1 }
        }
        Err(_) => { return 2 }
    }
    return 0
}
```

### `password` — Argon2id password hashing (ADR 0102)

`password::hash(&pw)` returns `Result<str, PasswordError>`. The result is a
PHC string, `$argon2id$v=19$m=19456,t=2,p=1$<salt>$<hash>`, with a fresh
16-byte salt. `password::verify(&pw, &stored)` returns `Result<bool,
PasswordError>`:
- `Ok(false)` means a wrong password;
- `Err(Malformed)` means the stored string is unsupported or out of bounds;
- `Err(InvalidLength)` means the password is empty or over 1,024 bytes.

`password::needs_rehash(&stored)` says whether to store a fresh hash after a
successful verify. Argon2id comes from OpenSSL 3.2 or later, so using
`password` links `-lcrypto`. With the default parameters, each call takes
tens of milliseconds and 19 MiB of memory. `verify` costs whatever the
stored string's parameters demand, within the bounds of ADR 0102.

**An unknown user** (ADR 0162): to make a missing account cost the same as a
wrong password, `verify` the password against a fixed decoy hash and answer
exactly as for a wrong password.
- **Make the decoy** with `password::hash` once and paste the string into the
  program, so it has the current default parameters.
- **Keep it current:** `password::needs_rehash(&decoy)` is true once the
  defaults change, which a test can check. It is also true for a mistyped
  decoy, which `verify` would reject at once as `Malformed`, answering fast
  and giving the timing away.
- **Ignore the decoy's result:** an `Ok(true)` from it must still be a denial.

```cave
fn main() -> i32 {
    let text = "correct horse"
    var pw: bytes = seq_new()
    std::append_str(&mut pw, &text)
    match password::hash(&pw) {
        Ok(stored) => {
            match password::verify(&pw, &stored) {
                Ok(ok) => { if !ok { return 1 } }
                Err(_) => { return 2 }
            }
        }
        Err(_) => { return 3 }
    }
    return 0
}
```

## References and borrowing

```cave
struct Point { x: i32, y: i32 }
fn scale(v: &mut i32, k: i32) { *v = *v * k }   // exclusive ref; write via *v
fn sum(p: &Point) -> i32 { return p.x + p.y }    // shared ref; `.`/`[]` auto-deref

fn main() -> i32 {
    var pt = Point { x: 3, y: 4 }
    scale(&mut pt.x, 10)          // &mut borrows a place
    scale(&mut pt.y, 100)         // disjoint field borrows are allowed at once
    print(sum(&pt))               // 430
    return 0
}
```

Borrow rules (conservative, lexical, checked over the control-flow graph):

- Any number of shared `&` borrows, **or** exactly one exclusive `&mut` borrow,
  of overlapping storage at a time (`E0401`).
- A place may not be assigned (`E0402`) while borrowed, nor read (`E0403`) while
  mutably borrowed. Access *through* the reference is fine.
- You cannot write through a shared `&T` (`E0404`).
- Borrow a place with `&a[i]` or `&mut p.x`. A whole call argument can also
  borrow a call result with `&make()` (ADR 0217). Arithmetic temporaries
  such as `&(1+2)` are rejected. Disjoint struct fields and distinct constant
  array indices can be borrowed separately. A dynamic index conservatively
  overlaps.
- References do not escape: no reference return types (`E0412`), no references
  in struct/array fields (`E0407`), reference bindings are `let` only (`E0413`).
- A byte slice (`b[i:j]`) may be held in a `var` and reassigned, but never
  in a binding that outlives its buffer: a buffer dropped while a binding
  still holds a slice of it is `E0414` (ADR 0187). Reassigning the `var`
  first ends the old borrow.

## Ownership and moves (M3.0 model)

- A type is **copyable** (usable after being read) or **move-only** (reading it
  transfers ownership — usable at most once). Move-only types are `&mut T` (an
  exclusive reference cannot be copied, `E0405`; use it by dereferencing `*r`)
  and the owning sequence `[T]`. The move/initialization checker enforces
  use-after-move (`E0500`) and use-before-init (`E0501`).
- **Move-only does not mean heap-allocated**; it is an ownership property.
- **Assigning to an owning `var` drops its old value first** (ADR 0011). So
  `cur = seq_new()` empties a buffer: the old contents are freed.
- **A `var` moved on every path can be assigned again,** and is usable
  after that.
  - This is the usual line-collecting loop: `push(lines, cur)`, then
    `cur = seq_new()`, both in the same branch.
  - If it was moved on only some paths, reassigning it after the branch
    drops the old value first on the paths where it was not moved (ADR
    0181).
  - Using it before the reassignment is `E0500`.

  Checked (2026-12).
- **`_` is an ordinary name, unlike Rust.** `let _ = e` binds the result
  like any `let`:
  - an owning value is released at the end of the scope, not
    immediately;
  - a borrow, such as `let _ = &v`, stays live until then;
  - `_` can even be read.

  It may be repeated, since each one shadows the last. `let _ = step(x)?`
  propagates an error. Checked (2026-12).

## Builtin functions

These need no `use`, and their names are reserved, except `pop` and
`swap`, which a program may redefine. Checked 2026-12.

| Call | Result | Notes |
|---|---|---|
| `print(x)` | none | An integer (`i32`, `i64`, `u8`) prints in decimal and a newline (`print(b)` with `b: u8 = 65` prints `65`); a `bool` prints `true` or `false`. Text prints its bytes and a newline: a string literal `print("done")`, or a borrow `print(&s)` of a `str` or `bytes`, or a slice `print(b[0:4])`. `print(s)` on a `str` is `E0303`: it would move `s`. See [Printing text](#printing-text). |
| `swap(v, i, j)` | none | Exchanges elements `i` and `j` of the `var` sequence `v` in place (ADR 0176); both indices are bounds-checked first. |
| `seq_new()` | `[T]` | An empty sequence; `T` comes from the binding's type: `var v: [i32] = seq_new()`. |
| `push(v, x)` | none | Appends; `v` is the `var` sequence itself (not `&v`); moves an owning `x`. |
| `pop(v)` | `std::Option<T>` | Removes the last element; see "`pop`" under [Aggregates](#aggregates); it needs `std` loaded (any `std::` use, or `use std::Option`). |
| `len(x)` | `i32` | Length of a sequence, `bytes`, `str` or slice, or of a reference to one. For a `str` this is the **byte** count (with `let s = "héllo"`, `len(s)` is 6). `x` must be a place (a variable, field, element or dereference): `len(f())`, `len("abc")` and `len(b[i:j])` (of a byte buffer) are `E0315`, each with a note; bind the value first (`let w = f()`, then `len(w)`). |
| `is_utf8(b)` | `bool` | Whether `bytes` are valid UTF-8. `b` is the buffer itself, not `&b` (`is_utf8(&b)` is `E0315`); it is not consumed. |
| `to_str(b)` | `str` | **Moves** `b`; traps on invalid UTF-8 (see the table under [Owning sequences](#owning-sequences-t-m32)). |
| `to_bytes(s)` | `bytes` | **Moves** `s`. |

`file_adopt` and `file_release` are also reserved names. They are
intrinsics private to the `fs` module (ADR 0028), not callable from a
program; use the `fs` functions instead.

A function parameter of type `&T` needs a borrow at the call: for a
variable `p` of type `str`, write `f(&p)`, not `f(p)`. That case is E0300,
with a note saying so.

## Owning sequences `[T]` (M3.2)

A growable, owning sequence of copyable or supported owning elements. Heap-backed in this milestone
but semantically placement-agnostic (ADR 0012/0013).

```
var a: [i32] = seq_new()   // create empty; the annotation fixes the element type
push(a, 10)                // append (may grow/relocate the backing)
let n = len(a)             // element count, as i32
let x = a[0]               // bounds-checked read (copies the element)
a[0] = 99                  // bounds-checked write
```

- `len` returns `i32`. A sequence or slice longer than `i32::MAX` (2147483647)
  is not representable: `len` traps with `length exceeds i32::MAX` (exit 134)
  rather than wrapping, in both the interpreter and the C backend. A length of
  exactly `i32::MAX` is returned. `push` does not check this bound, so the trap
  occurs at the first `len` after the sequence grows past it.
- `seq_new()`, `push`, `len`, and indexing are builtins. Their names are
  reserved: defining `fn push` or `fn len` is `E0203`. `pop` is a builtin too,
  but it is not reserved: a program may define its own `fn pop`, and calls
  then go to that function (checked 2026-12). `pop(s)` removes the last element as `std::Option<T>` (see *`pop`* above).
- Elements may be copyable *or* owning: an owning struct (ADR 0038/0039) or an
  owning buffer — `str`/`bytes`/a nested sequence (ADR 0041). A **reference**
  element is rejected (`E0407`), as is a `File` element (`E0506`, deferred). A
  sequence may itself be owned by a struct field (ADR 0038) but not by a fixed
  array (`E0506`).
- A sequence is **moved** when bound, passed, or returned by value; the source is
  then unusable (`E0500`). Pass `&[T]`/`&mut [T]` to operate without moving.
- Its destructor runs automatically at the end of its owner's scope (or when
  moved, in its new owner). **A value moved on only some paths** is dropped
  at that same point on the paths where it was not moved (ADR 0181): the
  compiler keeps a hidden drop flag, shown as `drop _N if _F` by `cave ir`.
  For example, `let key = to_bytes(s)`, then `if new { push(seen, key) }`,
  frees `key` at the end of the scope when the branch is skipped. Using
  `key` after the `if` is still `E0500`. Such a buffer stays on the heap
  under the data-stack strategies. (Before ADR 0181 this was `E0505`, which
  is no longer reported.) Checked
  2026-12 (ADR 0124). Producing an owning value and discarding it is rejected
  (`E0509`). Out-of-bounds access traps (exit 134).
- `push` requires exclusive access: it is rejected while the sequence is borrowed
  (`E0402`).
- An index may be any integer type (`i32`, `i64`, `u8`, ...); it is
  bounds-checked at run time (checked 2026-12).
- A sequence of byte buffers is `[bytes]`: `var seen: [bytes] = seq_new()`,
  then `push(seen, b)` moves `b` in. Borrow an element with `&seen[i]` (for
  example `std::bytes_eq(&seen[i], &b)`); reading one out by value is `E0315`.

**Raw bytes (`bytes` = `[u8]`).** A byte buffer is just a sequence of `u8`, so
`seq_new`/`push`/`len`/indexing work unchanged and it can be heap- or
data-stack-backed. `bytes` carries **no** UTF-8 obligation — it is for arbitrary
binary data (network buffers, parsing). Byte length is O(1); `b[i]` is a
constant-time, bounds-checked `u8` read.

**String literals.** `"..."` evaluates to an owning `str`, validated as UTF-8 at
compile time. Escapes: `\n \t \r \0 \\ \"` and `\xHH` (a raw byte; a `\xHH` that
breaks UTF-8 is a compile error). A literal currently materializes a fresh
heap-backed `str` each time it is evaluated (a zero-copy static-storage form is
a documented future extension); it is not a borrowed constant.

**UTF-8 text (`str`).** An owning, UTF-8-validated string with the same storage
as `bytes` (so placement-agnostic) but a distinct type. It is **byte-indexed**:
`len(s)` is the O(1) byte count and `s[i]` is a bounds-checked `u8`, also
through a reference (`s: &str`, checked 2026-12-11) (not a
character — code-point/grapheme iteration is a future, explicitly-not-O(1)
feature). A `str` is **not** growable and its bytes cannot be assigned
(`s[i] = _` is rejected) — that preserves the UTF-8 invariant. The conversions,
and exactly what each does:

| Operation | Borrows? | Moves? | Allocates? | Validates? | Traps? |
|---|---|---|---|---|---|
| `is_utf8(b)` → `bool` | reads `bytes` | no | no | yes | no |
| `to_str(b)` → `str` | no | **moves** `b` | no (reuses buffer) | yes | **on invalid UTF-8** |
| `to_bytes(s)` → `bytes` | no | **moves** `s` | no (reuses buffer) | no (already valid) | no |
| `len(s)`, `s[i]` | reads | no | no | no | `s[i]` on out-of-range |

`std::try_to_str(b)` consumes the bytes and returns `Result<str, bytes>`:
`Ok` owns the validated text, while `Err` owns the original unchanged bytes.
It reuses the buffer without a payload copy or allocation. Validation takes linear
time and valid input may be scanned twice because `to_str` validates again.
Embedded NUL is ordinary data. Unlike `try_to_str`, `to_str` traps on invalid
UTF-8. Invalid UTF-8 is never silently replaced.

**Views.** A whole-buffer borrow `&bytes` / `&str` (and `&mut bytes`) is an
ordinary Cave reference — a pointer, no allocation or copy — and `len`/indexing
work through it. Views obey the reference model: growing a buffer while a view
of it is live is rejected (`E0402`), so a view never dangles. For read-only
`&[u8]` sub-range views written `base[start:end]`, see
[Read-only byte slices](#read-only-byte-slices-adr-0037). Mutable, `str`, and
non-`u8` sub-range slices remain unsupported (a whole `&[T]` reference works).

**Placement independence.** `[T]` (and therefore `bytes`) has the *same*
semantics no matter where its storage lives. The compiler can back a sequence with the heap (default) or, for
eligible local sequences, a function-scoped **data stack** (an arena reclaimed
in one step at return). This is chosen by the compiler, never written in source;
you do **not** pick an allocator or a different collection type. The compiler chooses with a
measured cost model: the experimental option `--experimental-placement
data-stack` places data-stack only where it measured faster (a reclaimed loop
temporary) and uses the heap otherwise; `--experimental-placement data-stack-all`
forces it everywhere eligible (for measurement). `cave analyze --memory` reports
the backing each sequence gets and why. Write ordinary sequence code and let the
compiler place it. A sequence that is moved into a locally-`match`ed enum
(`Option::Some(seq)` built and consumed in the same frame) and back out stays
eligible (ADR 0035); a sequence moved by ownership into a **call** does not.

To ask about **one** buffer, `cave analyze <file> --explain FILE:LINE` (or a bare
`LINE`) answers *why did this buffer go to the heap?* — the allocation site,
data-stack eligibility (and the reason if not: `escapes-frame` / `mut-borrowed` /
`foreign-buffer`), the selected backing and why, and the source location(s) of the
**use(s) responsible for the reason**: the escaping use (`returned` /
`passed-to-call` / `moved-out`), every `&mut` borrow (`mut-borrow`), or a traceable
foreign origin (`call-origin`). A reason can have more than one site (e.g. two
mutable borrows); all are listed. `--json` emits the same facts (schema v8: `{query,
parsed, matches:[{function, alloc:{file,line,col,elem}, backing, eligible,
ineligibility, selection, selection_reason, sites:[{file,line,col,kind}]}]}`). The
primary result is the **current build** (the default `heap` strategy). Add
`--compare <strategy>` (`heap`/`data-stack`/`data-stack-all`) to also show what that
strategy *would* select for the same allocation — a **hypothetical**, answering
*would changing the strategy move this buffer?* In text a `hypothetical` line and a
`would move?` verdict; in JSON a `hypothetical:{strategy, backing, selection,
selection_reason, moves}` object (schema v8). It plans but never builds. So a
mut-borrowed buffer reports `would NOT move it (ineligible: mut-borrowed)` under any
strategy, while an eligible bounded loop temporary reports `WOULD move … heap ->
data-stack` under `data-stack`.

The eligibility rules are a property of **Cave's current placement rule**, which
admits a sequence to the data stack only when it does not escape its frame, is not
`&mut`-borrowed, and originates in this frame: so `escapes-frame` because a reference
into the buffer would otherwise have to stay valid after the value leaves the frame;
`mut-borrowed` because **the current rule excludes mutably-borrowed buffers from the
data stack**; `foreign-buffer` because the buffer was not created in this frame.
(This is the rule the compiler enforces today, not a claim about what any backing
guarantees.) Pass `--dep name=dir` (global) or `--dep-edge <importer-dir> <alias>
<root>` (package-scoped, as `cave build`) to analyze a package entry file that
`use`s other modules. For a Quarry package, `quarry analyze --manifest <m>
--explain FILE:LINE [--json]` resolves the same dependency graph as `quarry build`
and forwards it, so the question is answerable from the manifest alone — no
hand-written `--dep` flags, and no object is written (see `docs/quarry-workflow.md`).

## Coming from Rust, Go, Python or C

Semicolons are optional; statements end at newlines (see [Lexical](#lexical)).

| Instead of | Write in Cave | The compiler reports |
|---|---|---|
| Rust `let mut x = 1` | `var x = 1` ([bindings](#bindings-and-statements)) | `E0100`: Cave has no `let mut`; declare a mutable binding with `var` |
| Rust `let _ = e` to drop at once | `_` is an ordinary name: the value lives to the end of the scope, and a borrow stays live ([owning sequences](#owning-sequences-t-m32)). To end a borrow sooner, use an inner block `{ … }` | nothing at the `let`; a later conflicting use is `E0402`/`E0401` |
| Rust-style `x.len()` or `xs.push(v)` | `len(x)` or `push(xs, v)` ([sequences](#owning-sequences-t-m32)) | For `x.len()`: `E0100`, "Cave has no method calls; call `len` as a function and pass `x` as an argument". For `xs.push(v)`: the same, naming `push` and `xs` |
| Rust `for x in xs.iter_mut()` / Python assigning to the loop variable | `for x in &mut xs { *x = ... }` (ADR 0186) | `E0202`: cannot assign to `x`: a `for` loop variable is immutable; the note says to loop over `&mut xs` |
| C/Go style `}` then `else` on the next line | `} else {` / `} else if c {` on one line | `E0100`: expected an expression, found `else` (note: a line break after `}` ends the statement, so an `else` must be on the same line as the `}` that closes its `if` block), with a label on that `}`. When only whitespace lies between the two, `check --json` carries a certified edit that joins them with one space; a comment in between gets no edit |
| Python `elif` | `else if`, on the same line as the closing `}` | `E0100`: Cave has no `elif`; write `else if` (when `elif` starts the next line: … on the same line as the closing `}`) |
| C/Go-style `i++` | `i = i + 1` | `E0100`: Cave has no `++` operator; write `i = i + 1` |
| Go `x := 1` | `let x = 1` or `var x = 1` | `E0100`: Cave has no `:=`; declare the binding with `let x = ...` or `var x = ...` |
| `a == b` on byte buffers, or bytes against a `str` | `std::bytes_eq(&a, &b)`, `std::bytes_eq_str(&b, &s)`, `std::bytes_cmp(&a, &b) < 0` ([`std`](#stdbytes_eq--compare-borrowed-bytes-by-content)) | `E0309`: cannot compare `[u8]` with `[u8]` using `==` (note, for two names: write `std::bytes_eq(&a, &b)`) |
| `a == "HELO"` on text | `std::str_eq(&a, "HELO")`, `std::str_cmp(&a, &b) < 0` ([`std`](#stdstr_eq-and-stdstr_cmp--compare-text-adr-0239)) | `E0309`: cannot compare `str` with `str` using `==` (note, for names and plain literals: write `std::str_eq(&a, "HELO")`) |
| Rust-style `_` match arm | List every variant ([tagged unions](#tagged-unions-m5-adr-00180022)) | `E0701`: non-exhaustive `match` on `main::E`: missing variant(s) B; `E0702`: enum `main::E` has no variant `_` |
| Rust-style `Option` without an import | `use std::Option` ([standard library](#standard-library-std-option-result-and--m5-adr-00200021)) | `E0311`: unknown type `Option` (note: bring it into scope with use std::Option); `E0601`: module `Option` is not available |
| Rust-style `Result` without an import | `use std::Result` ([standard library](#standard-library-std-option-result-and--m5-adr-00200021)) | `E0311`: unknown type `Result` (note: bring it into scope with use std::Result); `E0601`: module `Result` is not available |
| Rust-style implicit final expression in a value-returning function | `return 1` ([items](#items)) | `E0306`: function `main::f` may finish without returning a value of type `i32`. When the last line is a value of the return type, it is labelled, the note says "Cave has no implicit return", and the fix inserts `return ` (not in a generic function) |
| Rust/Go-style `fn main()` | `fn main() -> i32` ([items](#items)) | `E0307`: `main` must have the signature `fn main() -> i32` |
| Rust `println!(1)` | `print(1)` for integer (`i32`/`i64`/`u8`) values ([expressions and operators](#expressions-and-operators)) | `E0100`: Cave has no macros; write `print(value)` instead of `println!` |
| Rust `usize`, C `int`, `double`, `char`, Java `boolean` | `i32`/`i64`/`u8`, `f64`, `u8`, `bool` | `E0311`: unknown type `usize`, with a note listing what Cave has (`u8`, `i32`, `i64`; `f64`; a byte is `u8`; `bool`), without choosing a width |
| Go/Rust-style `v[i].field` on a sequence of structs, for an owning field (`len(v[i].buf)`, `v[i].name`), a borrowed field (`&v[i].f`), or indexing inside (`v[i].a[j]`) | A copyable field reads and assigns in place: `v[i].count`, `v[i].count = x` (ADR 0219). Otherwise borrow the element first: `let r = &v[i]` then `r.field`, or `let w = &mut v[i]` then `w.field = x` or `len(w.buf)`. A helper that needs the whole sequence takes `&mut v` and `i`; borrow the element in a `{ ... }` block that ends before calling the next helper | `E0315`: "an owning sequence element cannot be projected or used in place", "`buf` owns a buffer", or "borrowing into a sequence element or indexing inside it in place is not supported", with a note showing the borrows. `v[i].f += x` is `E0303`: write `v[i].f = v[i].f + x` |
| A field of a call result, `f(x).valid` | Bind it first: `let r = f(x)`, then `r.valid` | `E0315`: this expression is not a place; only variables, fields, elements, and dereferences can be assigned or projected (note: "a function call's result is a temporary value, not a place; … bind it first, e.g. `let v = f(...)`") |
| Rust `Vec<i32>` or `String` | `[i32]` or `str` ([sequences](#owning-sequences-t-m32)) | One `E0311`: unknown type `Vec`, with a note (`[T]`, created with `seq_new()`; owned text is `str`, a byte buffer `bytes`). A `seq_new()` or `push(v, ...)` under the failed annotation adds nothing (`push(&mut v, ...)` still gets its own `E0315`) |
| Passing text where bytes are expected (`fs::write_all(2, &s)` with `s: str`), or bytes where text is expected | The matching form: `fs::write_str` / `fs::write_all`, `std::append_str` / `std::append_bytes`, `std::map_put_str`, the `fs` `_bytes` openers (`fs::create_or_truncate_bytes`); or convert: `to_bytes(s)` moves owned text into bytes, `std::bytes_from_str(&s)` copies it and keeps `s` (`bytes_from_str(s)` when `s` is already a `&str`), and `std::try_to_str(b)` moves an owned buffer into text after checking UTF-8 | `E0300`: expected `&[u8]` for this argument, found `&str` (or the reverse), with a note naming both forms |
| Python `import lib` / Rust `use lib;`: a bare `use lib` | `use lib::name` for each item, or call it qualified with no `use`: `lib::name(...)` | `E0100`: expected `::` after the module name in a `use`, found the end of the line (note: a `use` imports one item from a module, e.g. `use lib::name`; an item can also be called qualified, without a `use`: `lib::name(...)`) |
| Python-style `"a" + "b"` string concatenation | Use a byte buffer and `std::append_str` ([append helpers](#stdappend_bytes-stdappend_byte_slice-and-stdappend_str--append-borrowed-data)) | `E0303`: arithmetic operator `+` requires integer operands, found `str` and `str` |
| Rust-style `f(&"text")` where `f` takes `&str`, or `f("text")` where `f` takes `&mut str` | `f("text")` for `&str` (ADR 0189: the literal is a temporary that lives for the call); for `&mut str`: `var s = "text"` then `f(&mut s)`; a binding `let r: &str = "x"` is still `E0300` | `E0315`: this expression is not a place, with the note "a string literal is passed to a `&str` parameter as it is: drop the `&`, writing `"..."` instead of `&"..."`" and a certified edit that deletes the `&`. Elsewhere (`let r = &"x"`, `let r: &str = "x"`, which is `E0300`) the note is "a string literal is an owning `str` value, not a reference or a place: bind it first, e.g. `let s = "..."`, then pass `&s`" (for `&mut "text"`: "… bind it to a mutable variable first, e.g. `var s = "..."`, then pass `&mut s`") |
| A labelled `break 'outer` or a `break` with a value | A plain `break` in the inner loop and a flag tested by the outer one | `E0100` "`break` takes no value or label" (a label is also `E0008`, read as a bad character literal) |
| Python `and`, `or`, `not` | `&&`, `\|\|`, `!` ([expressions and operators](#expressions-and-operators)) | `E0100`: Cave has no `and` operator; write `&&` (likewise `or` → `\|\|`, `not` → `!`) |
| Rust `impl P { fn get(self) ... }`, `trait`, Java/Python `class`, `interface` | A top-level function taking the value: `fn get(p: &P) -> i32`, called as `get(&p)`; a distinctly named function per type | One `E0101`: Cave has no `impl` items (likewise `trait`, `class`, `interface`); the block is skipped, so its methods add nothing |
| Rust `loop { ... }` | `while true { ... }` | One `E0100`: Cave has no `loop`; write `while true { ... }`. The body is still checked |
| Tuples: `-> (i32, i32)`, `let (a, b) = ...`, `(1, 2)` | A `struct` with a field per value | One error at the `(` or `,`, with the note "Cave has no tuples" |
| `null`, `nil`, `None` without an import | `std::Option<T>`, `Option::None` after `use std::Option` | `E0200`: undefined name `null`, with a note naming `Option` |
| `xs.len`, `s.length`, `v.size` (a property) | `len(xs)`, an `i32` | `E0317`: cannot access field `len` of non-struct type ..., with a note; on a fixed array, the note says the length is in the type |
| `print("x = {}", x)`, `printf("%d", x)` habits | One `print` per value, or build the line in `bytes` with `std::append_str` and `std::append_i64_decimal` (an `i64`) | `E0304`: `print` expects exactly 1 argument, with a note that `print` has no format string |
| `for i in 0..10 step 2`, `by` | A `while` loop with a `var` counter | `E0100`: a `for` range has no `step`: it counts up by one |
| `match s { "HELO" => ... }` on text | An `if` chain with `std::str_eq` (or `std::bytes_eq_str` for bytes) | One `E0100`: a string literal is not a `match` pattern (`E0700` on a text subject gets the same advice, naming the subject) |
| `*x` on the variable of `for x in xs` | `x`: a loop without `&` gives each element by value | `E0410`: cannot dereference non-reference type, with a note to write `x` |
| A field or variant line without its `,` in a multi-line struct, struct literal or enum | Separate fields and variants with `,`; a struct declaration's last field may omit it (ADR 0244) | One `E0100` per missing comma ("expected `,` after this field, found the end of the line"), each with a certified fix inserting it (up to 64) |
| C/Go positional struct literal `P { 1, 2 }` | `P { x: 1, y: 2 }` | One `E0100`: expected a field name in the `P` literal, with a note showing the named form |
| Rust `P::new(1)` with `P` a struct | A top-level function: `fn p_new(x: i32) -> P` | One `E0601`: `P` is a struct, not a module: Cave has no associated functions |
| Rust `E::from(1)` with `E` an enum | A top-level function returning `E` | `E0702`: enum `E` has no variant `from`, with notes that Cave has no associated functions and listing the variants (a misspelled variant also gets the list) |
| `v.append(x)`, `v.push_back(x)`, `v.size()`, `append(v, x)` | `push(v, x)`, `len(v)` | `E0100`: Cave has no method calls, with the built-in form when the receiver may be a sequence; `E0200` on a call to an undefined `append`, `push_back` or `strlen` notes the built-in |
| `var v: [i32] = []` | `var v: [i32] = seq_new()` | `E0100`: empty array literals are not supported, with a note naming `seq_new()` and `push` |
| C/Go `switch x { case 1: ... }` | `match x { 1 => { ... } _ => { ... } }` | One `E0100`: Cave has no `switch`; use `match`. The block is skipped; `switch` stays usable as a name |
| C `c ? a : b` | `var y = b` then `if c { y = a }` | One `E0100`: Cave has no `? :` conditional operator; the whole expression stands for the error. Postfix `?` is unchanged |
| C/Java `do { ... } while c` | `while true { ... if !(c) { break } }` | One `E0100`: Cave has no `do { ... } while` loop; the body and condition are still checked |
| C `if x = 4 { ... }` | `if x == 4 { ... }` | One `E0100`: `=` assigns and cannot be a condition; to compare, write `==`, with a certified edit to `==` |
| Python `x ** 2` | `x * x`, or multiply in a loop | `E0410` on the dereference (`x ** 2` is `x * (*2)`), with a note that Cave has no power operator |
| Python `True` / `False` | `true` / `false` | `E0200` with a note naming `true`/`false`, unless the program declares a type or variant of that name |
| Go `func`, Python `def`, JS `function`, Kotlin `fun` | `fn name(x: i32) -> i32 { ... }` | `E0101` with a note that a function is declared with `fn` |
| Python `f"x = {x}"` | A `bytes` buffer: `std::append_str`, `std::append_i64_decimal(&mut buf, x as i64)`, `print(&buf)` | One `E0100`: Cave has no string interpolation |
| `print("x =", x)` | One `print` per value, or a `bytes` buffer | `E0304` with a note that `print` prints one value |
| `f(&b[a:b])` on a slice | `f(b[a:b])`: a slice is already a read-only borrow | `E0315` with a note (the "write it without `&`" advice only where a bare slice fits) |
| `import x`, `from x import y`, `#include`, `package main`, `use m::{A, B}`, `use m::*` | One `use module::name` per item; each file is a module | `E0101` with a note; a `{ ... }` or `*` import is one `E0100` naming `use m::A` |
| C/Go `int x;` habit: `let x: i32` or `var x: i32` with no value | `var x: i32 = 0` | One `E0100`: expected `=`; the binding is still declared, so its uses add no errors |
| Assigning to a parameter, `push(p, x)` on a parameter | Copy it into a `var` local, or take a `&mut` parameter | `E0202`/`E0402`: a parameter is immutable (ADR 0136) |
| A missing `use std::Option` used several times in a file | `use std::Option` once | One error at the first use, with a certified import; its other symptoms are not repeated when the import alone removes them |
| Python `if x > 3:` / `while c:`; TypeScript `fn f(): i32` | `if x > 3 { ... }`; `fn f() -> i32 { ... }` | One `E0100` per header ("expected `{`"), with a note naming braces, or `->` for a return type |
| Changing a match binding: `Err(msg) => { push(msg, 10) }` | `var m = msg` and change `m` | `E0202`/`E0402`/`E0408`: a match binding is immutable and cannot be declared `var`; the note names the copy |

These diagnostics apply only to programs that are invalid under the documented
grammar (ADR 0094). A block is a sequence of statements and two statements may
share a line, so with a local or function named `or`, `elif`, `in` and so on,
forms such as `let c = a or true` (three statements: `let c = a`, `or`, `true`)
or `if c { … } elif (c) { … }` still compile with that meaning throughout
0.1. ADR 0245 (accepted for 0.2, not implemented) will require `;` between two
statements on one line. The clearer messages replace the
error the documented check reports at the construct (for example "undefined name
`or`"), so a statement that is valid as written never gets one.

These diagnostics carry no repair edit (`fix: null`), except the implicit
final expression, whose `return ` insertion is certified by re-checking. A rejected word can also
be removed instead, and that changes what runs (`let c = true or hit()` without
`or` is `let c = true`, then `hit()`). The message names the Cave form, and the
author chooses. Only `let mut` → `var`, missing closing delimiters, a missing
`,` at a field or variant line end, and `=` → `==` in a condition get edits.

In `a and b and c` the second `and` is reported once the first is fixed.

## Diagnostics

Every rejection has a stable code (`cave explain E0402`). Codes are grouped:
`E00xx` lexing, `E01xx` parsing, `E02xx` name resolution, `E03xx` types and
aggregates, `E04xx` references/borrows, `E05xx` ownership/moves, `E06xx`
modules, `E070x` enums/`match`, `E0705–E0707` generics, `E0708–E0711` `?`
propagation, `E0712–E0713` C FFI, `E0714` integer `as` conversions. A borrow
error says which loan conflicts,
where it started, and whether the rejection is inherent or a conservative
approximation.

**An expression statement whose value is unused is warning E0207**
(ADR 0225): a statement built only from literals, names, operators,
fields, indexing and slicing, such as `n`, `p.x`, `-n` or `x == 1` on its
own line. Cave has no implicit return: a block does not
yield its last expression, so `if n < 2 { n }` does nothing and the
function goes on. Write `return n`. The note gives the likely fix where
it is certain: `return` for a plain value of the function's return type
outside a loop; `=` for `x == 1`; and for a line starting with `-`,
moving the operator to the end of the previous line. E0207 is reported only when the program has no
errors; next to an error it is usually about the same broken line.

A misspelled library item gets a note naming the nearest one when exactly
one is within two edits (ADR 0221): `std::apend_str` (E0602) notes
`append_str`, a bare `lenn(x)` (E0200) notes the builtin `len`, and a type
`Optoin<i32>` (E0311) notes `std::Option`. A misspelled name of one of the
program's own functions or types gets no such note.

**Borrows through a reference** (`ix: &mut Ix`):
- **An exclusive borrow blocks every use of the reference.** While
  `let e = &mut ix.words[i]` is live, nothing can use `ix`: not
  `push(ix.is, 4)` on a different field, and not `len(ix.words)`.
  - The note says the rejection may be conservative. On a local `var ix`,
    disjoint fields are told apart.
- **A shared borrow blocks writes to what it covers.**
  - While `let a = &r[0]` (with `r: &mut [i32]`) or `let s = r[0:1]` is
    live, `push(r, x)`, `pop(r)` and `r[0] = 5` are `E0402`: growth could
    move the elements `a` points to.
  - While `let a = &r.x` is live, `r.x = 5` is `E0402`, but `r.y = 5` and
    `push(r.v, 1)` are fine (ADR 0144).
- **Fix:** end the borrow in a smaller block `{ ... }`, or do the other
  access first.

Checked (2026-12).

## Printing text

`print` prints an integer in decimal, a `bool` as `true` or `false` (ADR
0185), or text, followed by a newline (ADR 0177): `print("hello")`, `print(&s)` for a `str` or `bytes` variable,
`print(b[2:5])` for part of a buffer. Its bytes are written as they are,
with no check or escaping. Pass a borrow (`&s`), not `s`: `print(s)` is
`E0303`, since it would move `s`. A `&str` or `&bytes` parameter prints as
it is, `&mut` included (`print(m)`). A computed value is bound first:
`let t = mk()`, then `print(&t)`. Checked (2026-12).

For a fixed message on stderr, `fs::write_str(2, "usage: tool FILE\n")`
writes text directly. To print text and numbers on one line, or to
stderr, or to check that the write succeeded, build a `bytes` buffer and
write it with `fs::write_all`:
fd `1` is stdout and fd `2` is stderr. Mixing `print` and
`fs::write_all` is fine: output appears in program order, also through a pipe,
and also around `proc::spawn_wait` and `proc::fork` (a forked child does not
repeat what was printed before the fork). A runtime error's message also comes
after earlier `print` output. Because `fs` and `term` writes,
`proc::spawn_wait` and `proc::fork` first flush `print`'s buffer, a program
whose stdout reader has exited gets `SIGPIPE` (exit 141, the default signal
behaviour) at the first of them while `print` output is still buffered, even
when that write targets stderr or a file. `fs::ignore_write_signals()` avoids
the signal: the buffered output is then dropped, and only a write to stdout
itself reports the failure (`-32`, `EPIPE`, from `fs::write_status`). This example is
checked, because the test suite runs it:

```cave
use std::append_str
use std::append_i64_decimal
use fs::write_all

fn main() -> i32 {
    var out: bytes = seq_new()
    let label = "total: "
    append_str(&mut out, &label)
    append_i64_decimal(&mut out, 1250)
    push(out, 10)
    if !write_all(1, &out) {
        return 1
    }
    return 0
}
```

It prints `total: 1250` and a newline. It shows:
- **Appending text.** `std::append_str(&mut out, &s)` appends a `str`'s
  bytes. A literal can be passed directly: `std::append_str(&mut out, "x")`
  (ADR 0189); `&"..."` is `E0315`.
- **Appending numbers and other bytes.** `std::append_i64_decimal` appends
  an integer in decimal. `push(out, '\n')` appends one byte, a newline;
  `'\n'` is the byte 10.
- **Checking the write.** `write_all` returns `false` if the write failed.
  It retries short writes.
- **Writing raw bytes.** `std::append_bytes` and `std::append_byte_slice`
  append another `bytes` or a `&[u8]` slice, such as a command-line
  argument read with `args::get`.

## Reading a whole file

`fs::read_all` opens a file, reads all of it into a new `bytes`, and
closes it (ADR 0150):
- `fn read_all(path: &str) -> Result<bytes, FsError>`;
- `fn read_all_bytes(path: &bytes) -> Result<bytes, FsError>` is the same
  for a path held as `bytes`, such as one from `args::get`, which need not
  be UTF-8;
- `fn read_to_end(f: &File, out: &mut bytes) -> Result<i64, FsError>`
  does the same for a handle you already opened. It **appends** to `out`
  and returns how many bytes it appended.
- **Errors:** an open failure (`FsError::Os(2)` for a missing file,
  `InteriorNul` for a path with a NUL byte), or a read failure such as
  `Os(21)` for a directory. A read interrupted by a signal is retried.
- **Size:** a `bytes` holds at most `i32::MAX` bytes, so a larger file
  traps (`length exceeds i32::MAX`), after reading about 2 GiB into memory. For a large input, or to work on it
  as it arrives, use [Reading a file in chunks](#reading-a-file-in-chunks).

A path is passed to the OS unchanged. A relative path such as
`"addrs.txt"` is resolved against the current working directory.

Checked: it builds and runs (2026-12).

```cave
fn main() -> i32 {
    let path = "input.txt"
    match fs::read_all(&path) {
        Ok(data) => {
            print(len(data))   // split `data` into lines as in the next sections
            return 0
        }
        Err(e) => { return 1 }  // e.g. FsError::Os(2): no such file
    }
}
```

## Reading a file in chunks

Read in chunks when the input may be very large, or to process it as it
arrives. The loop ends with `break` at end of file.

The two calls, as `--inspect` gives them:
- `fn open_file(path: &str) -> Result<File, FsError>`;
- `extern "C" fn read_file(f: &File, buf: &mut bytes) -> i64`. The count is an
  **`i64`**: convert it with `as i32` before comparing it with an `i32`
  index.

A path with a NUL byte inside it is rejected with `FsError::InteriorNul`.

`fs::read_file(&f, &mut buf)` reads **up to `len(buf)` bytes** into `buf`.
It returns how many it read, `0` at end of file, or `-1` on error.
- **The buffer must already have the length you want,** because
  `seq_new()` makes an empty one.
- **A loop reads until end of file,** `while true` with a `break` when
  `read_file` returns `0`.
- **Each chunk is appended to `data`,** which grows to hold the whole
  file, whatever its size, with
  `std::append_byte_slice(&mut data, buf[0:n])`.
- **After the loop,** split `data` into lines as in [Parsing lines into a
  sequence of structs](#parsing-lines-into-a-sequence-of-structs).

Checked: it builds and runs (2026-12).

```cave
// A zero-filled buffer of n bytes: `read_file` reads up to len(buf) bytes.
fn zeroed(n: i32) -> bytes {
    var b: bytes = seq_new()
    var i = 0
    while i < n {
        push(b, 0)
        i = i + 1
    }
    return b
}

fn main() -> i32 {
    let path = "input.txt"
    match fs::open_file(&path) {
        Ok(f) => {
            var buf = zeroed(4096)
            var data: bytes = seq_new() // the whole file, chunk by chunk
            while true {
                let n = fs::read_file(&f, &mut buf)
                if n < 0 { return 1 }   // read error
                if n == 0 {
                    break               // end of file
                }
                // buf[0:n] holds the bytes just read
                std::append_byte_slice(&mut data, buf[0:n])
            }
            print(len(data))
            return 0                    // `f` is closed when it goes out of scope
        }
        Err(e) => { return 1 }
    }
}
```

## Parsing lines into a sequence of structs

A complete program that splits text into lines, parses each `name,score`
line into an owning struct, keeps the structs in a `[Row]`, and reads them
back. Checked: it builds and runs (2026-12). It shows:
- **Moving into the sequence.** A struct holding a `bytes` field is pushed
  with `push(*rows, Row { ... })` through a `&mut [Row]` parameter.
  `name` moves into the struct.
- **Reading an element.** A copyable field reads and assigns in place:
  `rows[i].score`, `rows[i].score = v` (ADR 0219). An owning field, such
  as `rows[i].name`, does not: borrow the element first, `let r =
  &rows[i]`, then use `r.name`.
- **Matching an `Option` without a `use`.** `std::parse_nonnegative_i64`
  returns a `std::Option`, and its `Some(v)` / `None` patterns need no
  `use std::Option`. The built-in `pop` needs the `std` module to be
  loaded, and any `use std::…` or `std::…` reference loads it, as this
  recipe's `use std::parse_nonnegative_i64` does. In a program with no
  `std` reference, `match pop(s)` is `E0200`, with a note to add `use
  std::Option`. Checked (2026-12).
- **Bytes as numbers.** `','` is 44 and `'\n'` is 10: a character literal
  is its byte value.
- **The last line.** A final line without a newline is parsed after the
  loop. Without that step it would be dropped silently. Windows (`\r\n`)
  line endings leave a `\r` in the digits, so such a row is reported as
  malformed (exit 2) rather than misread.

To read the text from a file instead, use `fs::read_all` from [Reading a
whole file](#reading-a-whole-file).

```cave
use std::parse_nonnegative_i64

struct Row { name: bytes, score: i64 }

// Parse one `name,score` line and push a Row. Returns false if malformed.
fn parse_row(line: &bytes, rows: &mut [Row]) -> bool {
    var comma = -1
    var name: bytes = seq_new()
    var digits: bytes = seq_new()
    var i = 0
    while i < len(line) {
        let c = line[i]
        if comma < 0 && c == 44 {          // 44 is ','
            comma = i
        } else if comma < 0 {
            push(name, c)
        } else {
            push(digits, c)
        }
        i = i + 1
    }
    if comma < 0 { return false }
    match parse_nonnegative_i64(&digits) {
        Some(v) => {
            push(*rows, Row { name: name, score: v })  // `name` moves into the Row
            return true
        }
        None => { return false }
    }
}

fn main() -> i32 {
    let text = "ada,90\ngrace,75"           // the last line has no newline
    let data = to_bytes(text)
    var rows: [Row] = seq_new()
    var line: bytes = seq_new()
    var p = 0
    while p < len(data) {
        if data[p] == 10 {                 // 10 is '\n'
            if !parse_row(&line, &mut rows) { return 2 }
            line = seq_new()
        } else {
            push(line, data[p])
        }
        p = p + 1
    }
    // The text may not end with a newline: parse what is left.
    if len(line) > 0 {
        if !parse_row(&line, &mut rows) { return 2 }
    }
    var sum: i64 = 0
    var i = 0
    while i < len(rows) {
        sum = sum + rows[i].score          // a copyable field reads in place (ADR 0219)
        i = i + 1
    }
    print(len(rows))
    print(sum)
    return 0
}
```

## Sorting records that own data

`swap(s, i, j)` exchanges two elements in place (ADR 0176), so a sequence
of records with an owning field sorts in place. This insertion sort moves
each record left past the records with a greater score:
- fields are compared through borrows in a helper (`let a = &s[i]`, then
  `a.score`), so the borrows end before the `swap`;
- it swaps only on a strictly greater score, so equal scores keep their
  input order (a stable sort);
- it takes time proportional to the square of the length. For thousands of
  records, put the keys in parallel sequences and use the stable
  `std::sort_order_by_i64`/`sort_order_by_bytes` (ADR 0192).

```cave
struct Player { name: str, score: i32 }

fn out_of_order(s: &[Player], j: i32) -> bool {
    let a = &s[j - 1]
    let b = &s[j]
    return a.score > b.score
}

fn main() -> i32 {
    var ps: [Player] = seq_new()
    push(ps, Player { name: "ann", score: 30 })
    push(ps, Player { name: "bob", score: 10 })
    push(ps, Player { name: "cy", score: 40 })
    var i = 1
    while i < len(ps) {
        var j = i
        while j > 0 && out_of_order(&ps, j) {
            swap(ps, j - 1, j)
            j = j - 1
        }
        i = i + 1
    }
    i = 0
    while i < len(ps) {
        let r = &ps[i]
        print(r.score)
        i = i + 1
    }
    let top = &ps[len(ps) - 1]
    return len(top.name)
}
```

It prints `10`, `30`, `40` and exits 2 (the length of `"cy"`).

## Sorting byte strings

`std::sort_bytes(s: &mut [bytes])` sorts byte strings in place (ADR 0176).
It orders them as `std::bytes_cmp(a: &[u8], b: &[u8]) -> i32` does
(ADR 0143):
- bytes are compared as unsigned values, and a prefix sorts first, so
  `"ab"` comes before `"abc"`;
- this is C-locale `sort` order, not a Unicode collation.

`std::sort_i32` and `std::sort_i64` sort integers the same way. All three
are heapsorts: O(n log n) in the worst case, no allocation; they are not
stable, which does not matter for values that are equal only when
identical. Once sorted, duplicates are adjacent: to keep only distinct
values, skip a value equal to the last one kept.

```cave
fn word(s: &str) -> bytes {
    var b: bytes = seq_new()
    std::append_str(&mut b, s)
    return b
}

fn main() -> i32 {
    let a = "pear"
    let b = "apple"
    let c = "fig"
    var sorted: [bytes] = seq_new()
    push(sorted, word(&a))
    push(sorted, word(&b))
    push(sorted, word(&c))
    push(sorted, word(&b))
    std::sort_bytes(&mut sorted)
    var out: bytes = seq_new()
    var i = 0
    while i < len(sorted) {
        let w = &sorted[i]
        var dup = false
        if i > 0 {
            let prev = &sorted[i - 1]
            dup = std::bytes_eq(prev, w)
        }
        if !dup {
            std::append_bytes(&mut out, w)
            push(out, '\n')
        }
        i = i + 1
    }
    if !fs::write_all(1, &out) {
        return 1
    }
    return len(sorted)
}
```

It prints `apple`, `fig`, `pear` and exits 4: the sequence holds both
copies of `apple`, and the output skips the second.

## Using SQLite

The built-in `sqlite` module wraps the system's SQLite library. A
program that uses it links `libsqlite3`. Its full API comes from `cave
analyze <file> --inspect sqlite`. This complete program shows the usual
sequence. Checked: it builds and runs (2026-12).
- **Opening:** `open` returns `Result<Db, SqlError>`. `:memory:` is a
  private in-memory database. `open` **creates** a missing file. To
  require an existing database, use `open_existing` (read-write) or
  `open_read_only` (ADR 0193): a missing file is `Err(SqlError::Open(14))`
  and nothing is created; a write on a read-only connection returns `8`.
  `open_existing` falls back to read-only, silently, for a file without
  write permission. `:memory:` and `""` open a new private database through
  all three. A path starting with `file:` is a SQLite URI when the system
  library allows URIs (`mode=memory` then opens a writable in-memory
  database even through `open_read_only`); pass `./file:x` for such a name.
  For a path from `args::get`, which is `bytes`, use `open_bytes`,
  `open_existing_bytes` or `open_read_only_bytes` (ADR 0211): the same
  rules, no conversion, and the name need not be UTF-8.
- **SQL text** goes to SQLite unchanged, so its own syntax works: an
  upsert (`INSERT ... ON CONFLICT(name) DO UPDATE SET n = n + ?2`, SQLite
  3.24 or later) or `RETURNING` (3.35 or later), whose `step` yields the
  returned rows as `sqlite::row()`, like a `SELECT`. `prepare` compiles
  only the **first** statement and ignores any text after it; `exec` runs
  every statement in its text.
- **Codes:** most calls return an SQLite result code. Compare it with
  `sqlite::ok()`, and compare `step`'s result with `sqlite::row()` (a row is
  ready) or `sqlite::done()` (finished).
- **Parameters:** they are `?` placeholders, bound by **1-based** index.
  Reuse a statement with `reset`.
- **Reading a row:** `column_text` returns `Result<Option<str>, SqlError>`,
  where `None` is SQL `NULL`. `column_int` returns an `i64` directly, so a
  variable that receives it needs the type `i64` (`var n: i64 = 0`).
  - Bind an integer with `bind_int(&st, index, value)`, where `value` is an
    `i64`.
  - **Floats** (ADR 0201): `bind_f64(&st, index, x)` stores a `REAL`, and
    `column_f64(&st, col)` returns an `f64` directly. A NaN is stored as
    `NULL`. `column_f64` converts other values by SQLite's rules: an
    `INTEGER` widens, text converts from its numeric prefix (`'1.5abc'` is
    1.5, `'abc'` is `0.0`), and `NULL` is `0.0`, so check `column_is_null`
    when `NULL` matters. A `REAL` column stores `-0.0` as `0.0`.
  - An aggregate such as `SELECT COUNT(*)` gives one row: `step`, check
    for `sqlite::row()`, then `column_int(&st, 0)`.
  - Bind text with `bind_text`. `bind_bytes` stores a BLOB, even in an
    ordinary `TEXT` column (a `STRICT` table rejects it at `step`), and
    `column_text` on a BLOB is
    `Err(SqlError::Sql(20))`. Read a BLOB with `column_bytes`, which
    returns `Result<Option<bytes>, SqlError>`.
  - Exact signatures: `--inspect sqlite::bind_int`.
- **After a write:** `sqlite::last_insert_rowid(&db) -> i64` is the new
  row's `id` (its `INTEGER PRIMARY KEY`) after a one-row `INSERT` whose
  `step` returned `done()`, and 0 before any insert (ADR 0209). Exceptions:
  - an insert into a `WITHOUT ROWID` table, or an upsert that updates,
    leaves the previous value;
  - `ROLLBACK` does not restore it;
  - a failed multi-row `INSERT` may leave the id of a row it discarded.

  `sqlite::changes(&db) -> i64` counts the rows the last `INSERT`,
  `UPDATE` or `DELETE` inserted, updated or deleted. An `UPDATE` counts
  every row its `WHERE` matched, even one left unchanged, so 0 means no
  row matched (unless a trigger skipped it with `RAISE(IGNORE)`).
- **Case folding depends on the system library.** SQLite's `lower()`,
  `upper()`, `LIKE` and `NOCASE` fold ASCII letters only, unless the
  library was built with ICU, and then `lower()`, `upper()` and `LIKE` fold
  other letters too. Observed: Debian 13's SQLite 3.46.1 gives
  `lower('CAFÉ') = 'cafÉ'`, and a Gentoo build with `ENABLE_ICU` gives
  `'café'`. `LIKE` also treats `%` and `_` as wildcards. For a
  case-insensitive match that is the same everywhere, fold in Cave with
  `std::ascii_lower` or `std::bytes_eq_ignore_ascii_case`. Loading the ICU
  extension at run time has the same effect as an ICU build.
- **Explaining a failure:** `sqlite::errmsg(&db)` returns SQLite's message
  for the last failed call on `db` as `bytes`, such as `no such table: t`
  or `UNIQUE constraint failed: t.k` (ADR 0151). Read it before the next
  call on `db`. Bind it first, then write it with `fs::write_all(2, &m)`.
- **Freeing handles:** a `Db` and a `Stmt` are released by `close` and
  `finalize`. The return code of each is still checked. The handles are
  copyable values, so the compiler does not stop a later use: using one
  after its `close`/`finalize` (or a second `close`) is a runtime error,
  exit 134 (ADR 0152). `close` while a statement is still live returns
  `5` (`SQLITE_BUSY`) and closes nothing.
- **Runtime errors:** among the `sqlite` functions, only the doc comments
  of `column_int` and `column_f64` describe one. Either, on a row lost to a
  failed `column_text`/`column_bytes` read, stops the program with exit 134.
  The other readers return `Err(SqlError::Sql(7))` instead, and `reset`
  recovers the statement. See `--inspect sqlite::column_int`.

```cave
// Insert rows with a prepared statement, then read them back in a step loop.
// Every call that can fail is checked; any failure exits 100.

// Insert each name with one prepared statement: bind, step, reset.
fn insert_all(db: &sqlite::Db) -> bool {
    let sql = "INSERT INTO people (name) VALUES (?)"
    let a = "Ada"
    let g = "Grace"
    let e = "Edsger"
    match sqlite::prepare(db, &sql) {
        Ok(st) => {
            var good = insert_one(&st, &a)
            if good { good = insert_one(&st, &g) }
            if good { good = insert_one(&st, &e) }
            let f = sqlite::finalize(st)      // `finalize` frees the statement
            return good && f == sqlite::ok()
        }
        Err(err) => { return false }
    }
}

fn insert_one(st: &sqlite::Stmt, name: &str) -> bool {
    if sqlite::bind_text(st, 1, name) != sqlite::ok() { return false }   // parameters are 1-based
    if sqlite::step(st) != sqlite::done() { return false }
    return sqlite::reset(st) == sqlite::ok()                             // ready for the next row
}

// Read every name back; return the total number of bytes, or -1 on failure.
fn total_name_bytes(db: &sqlite::Db) -> i32 {
    let sql = "SELECT name FROM people ORDER BY id"
    match sqlite::prepare(db, &sql) {
        Ok(st) => {
            var total = 0
            var failed = false
            var rc = sqlite::step(&st)
            while rc == sqlite::row() && !failed {
                match sqlite::column_text(&st, 0) {     // Result<Option<str>, SqlError>
                    Ok(v) => {
                        match v {
                            Some(name) => { total = total + len(name) }
                            None => { failed = true }    // NULL: not expected here
                        }
                    }
                    Err(err) => { failed = true }
                }
                rc = sqlite::step(&st)
            }
            let f = sqlite::finalize(st)
            if failed || rc != sqlite::done() || f != sqlite::ok() { return -1 }
            return total
        }
        Err(err) => { return -1 }
    }
}

fn main() -> i32 {
    let path = ":memory:"                     // a private in-memory database
    match sqlite::open(&path) {
        Ok(db) => {
            let ddl = "CREATE TABLE people (id INTEGER PRIMARY KEY, name TEXT)"
            var status = 0
            if sqlite::exec(&db, &ddl) != sqlite::ok() { status = 100 }
            if status == 0 && !insert_all(&db) { status = 100 }
            if status == 0 {
                let n = total_name_bytes(&db)
                if n < 0 { status = 100 } else { print(n) }
            }
            if sqlite::close(db) != sqlite::ok() { return 100 }   // `close` frees the connection
            return status
        }
        Err(err) => { return 100 }
    }
}
```


## TCP over loopback (`net`, `proc::fork`)

The built-in `net` module (ADR 0049) is a narrow, blocking TCP binding.
`cave analyze FILE --inspect net` lists all of it, including the epoll
readiness calls (ADR 0080), which [Serving many connections with
epoll](#serving-many-connections-with-epoll) shows in use.
- **Descriptors are plain `i32`s.** A negative value is `-errno`, except
  that `connect_host` returns `-1` when the name does not resolve. You own
  every descriptor you are given, and release it with `net::close(fd)`.
- **Server:**
  - `net::listen_loopback(port, backlog)` listens on 127.0.0.1. Port `0`
    lets the OS pick a port; `net::local_port(lfd)` tells you which.
  - `net::listen_ipv4(&address, port, backlog)` binds an explicit dotted
    IPv4 address (a `str`; `"0.0.0.0"` means every interface).
  - `net::accept(lfd)` blocks until a client connects and returns the
    connection, or a negative errno. In a server loop:
    - `net::is_interrupted(n as i64)` and `net::is_aborted(n as i64)`
      (see below): accept again;
    - `net::is_would_block(n as i64)`: no client yet, because the receive
      timeout on `lfd` expired or `lfd` is non-blocking; accept again;
    - anything else, such as `-24` (`EMFILE`, out of descriptors), may
      fail again at once, so retrying immediately can spin the CPU. Wait
      (`proc::sleep_ms(ms)`), then accept again, and stop only if the
      error persists. On Linux, some errors belong to one failed pending
      connection (`EPROTO`, `ENETDOWN` and others in `accept(2)`), so the
      next `accept` succeeds.
- **Client:** `net::connect_loopback(port)` connects to 127.0.0.1;
  `net::connect_host(&host, port)` resolves a name first: `host`
  is a `bytes` buffer holding just the name (a trailing 0 byte is
  allowed but not needed; a 0 byte inside it is `-22`).
  `net::connect_host_within(&host, port, timeout_ms)` is the same with a
  deadline on connecting (ADR 0212): `-110` (`ETIMEDOUT`) once it
  passes, instead of the minutes the kernel can wait for an unreachable
  address. Name resolution (DNS) is not bounded by it.
- **Reading:** `net::recv(fd, &mut buf)` reads at most `len(buf)` bytes,
  so give the buffer a size first. It returns:
  - the count read, which may be less than a whole message: keep your own
    buffer and split lines yourself;
  - `0` when the peer has closed;
  - `-1` on an error or a timeout.

  To tell those apart, use `net::recv_status(fd, &mut buf)` (ADR 0165).
  It returns the same count and `0`, but a failure is `-errno` (Linux
  values): `-11` (`EAGAIN`) when nothing arrived within the timeout, or,
  on a non-blocking descriptor, nothing is ready yet; `-104`
  (`ECONNRESET`) for a reset.

  To test a result without hard-coding those numbers (ADR 0166), use
  `net::is_would_block(n)`, `net::is_reset(n)`, `net::is_interrupted(n)`
  or `net::is_aborted(n)`. Each takes the call's `i64` result; convert an
  `i32` one, such as `accept`'s, with `as i64`.
- **Writing:** `net::send(fd, &buf, off, n)` may write fewer than `n`
  bytes. Loop and resume at `off + w`. It returns `-1` on any failure;
  `net::send_status` (same arguments, ADR 0220) returns `-errno` instead:
  `-11` (`net::is_would_block`) for a full buffer on a non-blocking
  descriptor or a `set_send_timeout` bound, `-32` (`EPIPE`) once the peer
  has closed, `-104` (`net::is_reset`) for a reset.
- **Timeouts:** `net::set_recv_timeout(fd, ms)` bounds each blocking
  `recv`; `set_send_timeout` does the same for `send`. On Linux, a
  receive timeout on the listening descriptor also bounds `accept`, which
  then returns `-11` (`EAGAIN`). `ms` is at least 1 for a bound; `0`
  means no timeout, and a negative `ms` is refused (`-1`) and leaves the
  previous timeout in force. So when a deadline's remaining budget
  reaches 0 or below, treat it as a timeout yourself instead of passing
  it on.
- **Blocking mode:** `net::set_nonblocking(fd)` sets `O_NONBLOCK` and
  `net::set_blocking(fd)` clears it; both return `0` or a negative errno.
- **Closing while the peer may still send:** `net::shutdown_write(fd)`
  ends your sending side. The peer reads end-of-stream after everything
  already sent, and you can still `recv`. It returns `0` or a negative
  errno, and you still `net::close` the descriptor.
  - **Why it matters:** closing with unread input makes the kernel send a
    reset, which the peer reports as an error ("connection reset")
    instead of a clean end.
  - **Granite's `close_conn_graceful(fd, linger_ms)` (ADR 0157)** shuts
    down writing, discards input for a bounded time, then closes.
- **`net::send` never raises `SIGPIPE`**: a closed peer is an error
  return, and so is a `tls` write or close (both send with
  `MSG_NOSIGNAL`). `net::ignore_sigpipe()` is for other writes to a socket,
  such as `fs` writes to a socket descriptor.

**Two processes.** `proc::fork()` returns `0` in the child and the
child's pid in the parent. A forked child should finish with
`proc::exit_now(code)`, and the parent reaps it with `proc::wait_any()`.
Output printed before the fork is not repeated (see Printing text).

This example is checked, because the test suite runs it. The child
serves one connection, and the parent is the client:

```cave
// The child serves one connection; the parent is the client.
fn serve(lfd: i32) -> i32 {
    let a = net::set_recv_timeout(lfd, 2000)   // bounds accept too (Linux)
    let conn = net::accept(lfd)
    if conn < 0 { return 1 }
    let r = net::set_recv_timeout(conn, 2000)  // never block forever
    let s = "hello\r\n"
    let msg = to_bytes(s)
    var off = 0
    while off < len(msg) {                      // send may be partial
        let w = net::send(conn, &msg, off, len(msg) - off)
        if w <= 0 { return 1 }
        off = off + (w as i32)
    }
    let c = net::close(conn)
    return 0
}

fn main() -> i32 {
    let ign = net::ignore_sigpipe()
    let lfd = net::listen_loopback(0, 1)       // port 0: the OS picks one
    if lfd < 0 { return 1 }
    let port = net::local_port(lfd)
    let pid = proc::fork()
    if pid < 0 { return 1 }
    if pid == 0 {
        proc::exit_now(serve(lfd))             // a forked child exits with exit_now
    }
    let fd = net::connect_loopback(port)
    if fd < 0 { return 1 }
    let t = net::set_recv_timeout(fd, 2000)
    var got: bytes = seq_new()
    var chunk: bytes = seq_new()
    var i = 0
    while i < 512 {
        push(chunk, 0)
        i = i + 1
    }
    var reading = true
    while reading {
        let n = net::recv(fd, &mut chunk)      // 0: the peer closed
        if n < 0 { return 1 }
        if n == 0 {
            reading = false
        } else {
            std::append_byte_slice(&mut got, chunk[0:n as i32])
        }
    }
    let c = net::close(fd)
    let w = proc::wait_any()                   // reap the child
    let ok = fs::write_all(1, &got)
    return 0
}
```

## Serving many connections with epoll

To serve several clients at once in one thread, register the listener and
every connection with one epoll instance and handle whichever is ready. The
calls (`cave analyze FILE --inspect net` has their full contracts):
- `net::epoll_create()` returns the instance's descriptor; `close` it at
  the end.
- `net::epoll_add(ep, fd)` watches `fd` for read readiness (level-
  triggered); `net::epoll_del(ep, fd)` stops, before you `close(fd)`.
- `net::epoll_mod(ep, fd, 1)` switches `fd` to write readiness, and
  `net::epoll_mod(ep, fd, 0)` back to read readiness. It is one or the
  other, not both: while a descriptor waits to write, its input is not
  reported. Send with `net::send_status` (ADR 0220), which returns
  `-errno`: when it writes less than you asked, or gives `-11`
  (`net::is_would_block`), keep the unsent bytes for that connection,
  switch it to write readiness, send the rest when it is reported ready,
  then switch back. On any other negative result close the connection
  rather than waiting to write again: `-32` and `-104` mean the peer
  closed or reset, and `-22` or `-9` mean a bad range or descriptor (a
  bug in the program). Plain `net::send` returns `-1` for a full buffer
  and for a dead peer alike, so it cannot tell you which. A full close or
  reset is reported in either mode; a peer that has only shut down its
  sending side is reported in read mode but not in write mode (it may
  still read), so give each connection a deadline (see `epoll_wait1`
  below) to drop one that never reads again. `epoll_wait1` does not say
  which event fired: a descriptor in write mode was reported because it
  can be written (or was closed), one in read mode because it can be read
  (or hung up). The simpler alternative, when the protocol allows it, is
  to disconnect a client that cannot take its output.
- `net::epoll_wait1(ep, timeout_ms)` returns **one** ready descriptor per
  call (the listener's too, when a client is waiting to be accepted),
  `-1` after `timeout_ms` with none ready, or `-2 - errno`. A
  descriptor that stays ready is reported again on the next call, so
  handle one and loop. For per-connection timeouts, pass the time left
  until the nearest deadline and check deadlines after each call.
- Make the listener non-blocking (`net::set_nonblocking`) and `accept`
  until it returns a negative value, so one wake-up takes every pending
  connection. Make each connection non-blocking too, since an accepted
  descriptor is always blocking. Linux documents that a descriptor
  reported ready can still have nothing to read (select(2), BUGS; epoll
  reports the same readiness). `recv_status` then gives `-11`
  (`net::is_would_block`), and the read must not block the loop.
- Keep per-connection state in a sequence of structs. Borrow an element
  before using its fields (`let w = &mut conns[i]`), and replace an owning
  field by assigning to it (`w.buf = seq_new()`).

This example is checked, because the test suite runs it. It prints the
length of each complete line and returns how many it read:

```cave
// One thread serves every connection: the listener and each connection are
// registered with one epoll instance, and each connection keeps its own
// partial line. Here two clients in the same process send, for the example.
struct Conn { fd: i32, buf: bytes, open: bool }

fn main() -> i32 {
    let lfd = net::listen_loopback(0, 16)
    let ep = net::epoll_create()
    let nb = net::set_nonblocking(lfd)    // accept returns -11 when none wait
    let ad = net::epoll_add(ep, lfd)
    let c1 = net::connect_loopback(net::local_port(lfd))
    let c2 = net::connect_loopback(net::local_port(lfd))
    var msg: bytes = seq_new()
    let t1 = "hello\nwor"
    std::append_str(&mut msg, &t1)
    let s1 = net::send(c1, &msg, 0, len(msg))
    var msg2: bytes = seq_new()
    let t2 = "abc\n"
    std::append_str(&mut msg2, &t2)
    let s2 = net::send(c2, &msg2, 0, len(msg2))
    let s3 = net::shutdown_write(c1)       // c1's "wor" never ends: dropped at close

    var conns: [Conn] = seq_new()
    var chunk: bytes = seq_new()
    while len(chunk) < 512 {
        push(chunk, 0)
    }
    var lines = 0
    var running = true
    while running {
        let r = net::epoll_wait1(ep, 500)   // -1: nothing ready within 500 ms
        if r < 0 {
            running = false
        } else {
            if r as i32 == lfd {
                var more = true
                while more {                 // drain every pending connection
                    let fd = net::accept(lfd)
                    if fd < 0 {
                        more = false
                    } else {
                        let n1 = net::set_nonblocking(fd)
                        let a1 = net::epoll_add(ep, fd)
                        push(conns, Conn { fd: fd, buf: seq_new(), open: true })
                    }
                }
            } else {
                var i = 0
                while i < len(conns) {
                    let w = &mut conns[i]          // borrow the element first
                    if w.open && w.fd == r as i32 {
                        let n = net::recv_status(w.fd, &mut chunk)
                        if n == 0 || (n < 0 && !net::is_would_block(n)) {
                            let d = net::epoll_del(ep, w.fd)
                            let c = net::close(w.fd)
                            w.open = false
                        }
                        var k = 0
                        while k < n as i32 {      // n <= 0 skips this
                            if chunk[k] == 10 {
                                print(len(w.buf))  // a complete line's length
                                lines = lines + 1
                                w.buf = seq_new()  // replace the owning field
                            } else {
                                push(w.buf, chunk[k])
                            }
                            k = k + 1
                        }
                    }
                    i = i + 1
                }
            }
        }
    }
    let x1 = net::close(c1)
    let x2 = net::close(c2)
    let x3 = net::close(lfd)
    let x4 = net::close(ep)
    return lines
}
```

## Not yet implemented (do not use)

`static` items (for scalar constants see **Items**), rotate operators (rotation and bit counts are `std` functions, ADR 0228), stepped ranges (`for i in a..b` and `a..=b` count up by one; steps and counting down do not exist), labelled `break`, an automatic prelude (`std::Option`/`Result` must be imported
explicitly), `From`-style error conversion, a unit type `()` (a function that
returns nothing has no `->`; for a `Result` with no success value, use
e.g. `Result<bool, E>` and return `Result::Ok(true)`), `match` as an
expression, nested patterns (a final `_` arm exists), owning enums inside structs/arrays,
trait/where bounds, turbofish on construction,
sets (use a `std::ByteMap` or `std::Map<V>` and ignore the values; the
maps themselves exist), sorting with a custom comparison function (sort an index order by key
sequences, ADR 0192, or write a sort with `swap`), `f32`, `pow`/`exp`/`log`/trigonometry (`f64` **is** supported, ADR 0195, with `sqrt`/`floor`/`round`, ADR 0197, and sorting and `fmin`/`fmax`, ADR 0199), closures, traits/interfaces, casts to `bool` (write `n != 0`; `bool as i32` is supported by ADR 0236) and
`From`/`Into` conversions (integer `as` **is** supported, ADR 0029), a fuller
standard library, Quarry versions, lockfiles and a registry (Quarry builds
local projects from a `quarry.manifest`; see `docs/quarry-workflow.md`), and
any attribute/annotation syntax. The C
FFI covers integer, `f64` and borrowed-byte-buffer (`&bytes`/`&str`/`&mut bytes`)
`extern "C"` calls, an `= "symbol"` link-name clause, header-checked libc shims,
`fs` open-by-path (`open`/`try_open`/`create_new`, typed `FsError`), owning
`File` handles (`open_file`/`create_file`/`read_file`/`write_file`/`into_fd`/
`close`, close-on-drop), synchronous process execution (`proc::spawn_wait`, ADR
0030), and command-line arguments (`args::count`/`get`, ADR 0031); foreign
*buffer* ownership (allocator pairing), `open` creation flags/modes, non-`u8`
buffers, `bool`/struct/enum marshalling, and — for
processes — async spawning, output capture/pipes, environment control
(reading a variable is `proc::env_get`, ADR 0240), `PATH`
search, and directory enumeration (`opendir`/`readdir`) are not supported. Among
modules: glob imports (`use m::*`) and re-exports (`pub use`) are not supported.
Integer minimums can be written directly as `-2147483648` and
`-9223372036854775808` (ADR 0229).
