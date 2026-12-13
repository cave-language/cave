# ADR 0031 — Command-line arguments (`args`)

Status: adopted. Gives a Cave program access to its process arguments, so a tool
like Quarry can take an explicit invocation (`quarry build --compiler <path>
--manifest <path>`) instead of a side-channel config file. Chosen before
directory enumeration per the owner's sequencing.

## Context

Quarry's first vertical slice had to read its inputs (the compiler path, the
manifest path) from a bootstrap file `quarry.in`, because a Cave `main` took no
arguments. That is awkward and unlike a real CLI. This slice adds the smallest
argument API that lets Quarry be driven from the command line, with ownership
kept deliberately simple.

## Decision

### 1. A built-in `args` module

```cave
pub fn count() -> i32                      // argc, including the program name
pub fn get(i: i32, out: &mut bytes) -> bool // append argument i's bytes to `out`
```

`count` is argc. `get` **copies** argument `i`'s bytes into a caller-owned
`bytes` buffer (appending them), returning `false` if `i` is out of range.
Ownership is simple: the program owns the copy, which outlives any argv storage,
and nothing borrows across the FFI boundary. Argument 0 is the program name, as
usual.

Arguments are **raw bytes** — argv is not guaranteed to be valid UTF-8 — so the
API is byte-oriented. `get` is implemented in ordinary Cave over three tiny
header-checked shim primitives (`cave_args_count`/`cave_args_len`/
`cave_args_byte`) that read the process's argv; copying one byte at a time (an
`i32` byte widened with `as u8`, ADR 0029) keeps the boundary free of any
buffer-writing or pointer-retention contract.

### 2. `main` captures argv

When a program uses the `args` module, the C backend emits
`int main(int argc, char **argv)` and publishes them into file-scope globals
(`cave_argc`/`cave_argv`) that the appended args shim reads, all in the one
generated translation unit. A program that does not use `args` is unchanged
(`int main(void)`). The interpreter has no process arguments and traps on the
foreign call, so an `args` program is native-only (as with `fs`/`proc`).

### 3. UTF-8 policy for argument paths

Because arguments are raw bytes but `fs`/`proc` take `&str` paths, a program that
needs a path from an argument must decide what to do with non-UTF-8 bytes. The
rule is explicit and in the program's hands: validate the bytes with `is_utf8`
first, and on failure report an error, rather than letting `to_str` **trap**.
Quarry does exactly this — a `--compiler`/`--manifest` argument that is not valid
UTF-8 is reported (`quarry: … is not valid UTF-8`) with a nonzero exit. `to_str`
remains the validate-or-trap conversion (ADR 0015); `args` does not change it.

### 4. Quarry becomes a CLI

Quarry (now `quarry/quarry.cave`, out of the auto-run example corpus since it
errors on missing arguments) takes `quarry build --compiler <path> --manifest
<path>`: the compiler path is explicit, manifest-relative paths resolve against
the manifest's directory, and missing/unknown/valueless arguments print a usage
line to stderr with a nonzero exit. It reuses the manifest reader, `std::bytes_eq`,
`fs::write_all`, and `proc::spawn_wait`.

## Alternatives considered

- **Borrow an argument as `&bytes`/`&str` into argv storage.** Rejected for a
  first API: it entangles lifetimes with libc-owned argv memory and a
  "don't-retain" contract. Copying into an owned buffer is the simple, safe
  default; a zero-copy borrowed view can come later if measured.
- **A shim that fills a caller-sized `&mut bytes`** (like `fs::read`). Workable,
  but it requires pre-sizing the buffer and a buffer-writing FFI contract. The
  per-byte copy is trivially correct for CLI-sized arguments and needs no such
  contract.
- **A list/array of arguments.** Blocked by the aggregate restriction (owning
  sequences do not nest). Index-based access with an owned-copy `get` is the
  pragmatic shape, matching the packed-argv approach `proc` already uses.
- **Validate argv as UTF-8 up front / expose only `str`.** Rejected: paths on
  Linux are bytes, not text; forcing UTF-8 at the boundary would lose valid
  non-UTF-8 paths. The program decides where UTF-8 matters.
- **A CWD-discovered manifest and a `PATH`-searched compiler.** Deferred: both
  want capabilities not in this slice (a real CWD/env story, `PATH` search);
  explicit arguments are what Quarry needs now.

## Consequences

- A Cave program can read its arguments; Quarry is a real command-line tool, and
  `quarry.in` is gone.
- `main`'s C signature depends on whether `args` is used — a localized backend
  change; non-`args` programs and their tests are unaffected.
- One new built-in module (`args`) and its shim; no new diagnostic codes, no
  language change (the module is ordinary Cave).
- Still deferred: environment variables, a borrowed (zero-copy) argument view,
  and directory enumeration (`opendir`/`readdir`) for package-layout discovery —
  the next capability.
