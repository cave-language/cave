# Getting started: a command-line tool in Cave

This walks through a small, complete CLI tool: `lines FILE...` prints the
number of lines in each file, reports files it cannot read on stderr, and
exits 0, 1 (some file failed) or 2 (usage). It uses only `std`, `fs` and
`args`, which are in the 0.1 beta. Install Cave first (`INSTALL.md`).

## The program

Save this as `lines.cave`:

```cave
use std::Result
use std::append_str
use std::append_i64_decimal
use fs::write_all

// Count the newline bytes in `data`.
fn count_lines(data: &bytes) -> i64 {
    var n: i64 = 0
    for b in data {
        if b == 10 {
            n = n + 1
        }
    }
    return n
}

// Write `out` and a newline to `fd` (1 is stdout, 2 is stderr).
fn say(fd: i32, out: &mut bytes) -> bool {
    push(out, 10)
    return write_all(fd, out)
}

// Print "<lines> <path>" for one argument; 0 on success, 1 on failure.
fn report(arg: bytes) -> i32 {
    var out: bytes = seq_new()
    match std::try_to_str(arg) {
        Ok(path) => {
            match fs::read_all(&path) {
                Ok(data) => {
                    append_i64_decimal(&mut out, count_lines(&data))
                    let sep = " "
                    append_str(&mut out, &sep)
                    append_str(&mut out, &path)
                    let w = say(1, &mut out)
                    return 0
                }
                Err(e) => {
                    let m = "lines: cannot read "
                    append_str(&mut out, &m)
                    append_str(&mut out, &path)
                    let w = say(2, &mut out)
                    return 1
                }
            }
        }
        Err(raw) => {
            let m = "lines: an argument is not UTF-8"
            append_str(&mut out, &m)
            let w = say(2, &mut out)
            return 1
        }
    }
}

fn main() -> i32 {
    if args::count() < 2 {
        var usage: bytes = seq_new()
        let u = "usage: lines FILE..."
        append_str(&mut usage, &u)
        let w = say(2, &mut usage)
        return 2
    }
    var status = 0
    for i in 1..args::count() {
        var arg: bytes = seq_new()
        let got = args::get(i, &mut arg)
        if report(arg) != 0 {
            status = 1
        }
    }
    return status
}

// `cave test lines.cave` runs each `test_` function in its own process.
fn test_counts_newlines() -> bool {
    let text = "one\ntwo\n"
    let data = to_bytes(text)
    return count_lines(&data) == 2
}

fn test_no_newline_is_no_line() -> bool {
    let text = "no newline"
    let data = to_bytes(text)
    return count_lines(&data) == 0
}
```

Build and run it:

```sh
cave build lines.cave -o lines
printf 'a\nb\nc\n' > three.txt
./lines three.txt lines.cave     # 3 three.txt, then 85 lines.cave
./lines three.txt missing.txt    # 3 three.txt; "lines: cannot read missing.txt" on stderr; exit 1
./lines                          # usage on stderr; exit 2
cave run lines.cave -- three.txt # build and run in one step; arguments after --
cave test lines.cave             # run the test_ functions
```

`cave test` prints one line per test and a summary:

```text
test test_counts_newlines ... ok
test test_no_newline_is_no_line ... ok
test result: 2 passed; 0 failed
```

## What it shows

- **Text output.** `print` prints an integer, a `bool`, or text (ADR 0177,
  ADR 0185). Text
  for a file descriptor is built in a `bytes` buffer with `std::append_str` and `std::append_i64_decimal`,
  then written with `fs::write_all` to fd 1 (stdout) or 2 (stderr).
- **String literals are bound first.** `append_str(&mut out, &m)` borrows
  a `str` variable; `&"..."` is `E0315`.
- **Reborrowing.** `say` holds `out: &mut bytes` and passes it straight to
  `write_all`, which takes `&bytes`: the call reborrows it shared, as
  `&*out` would (ADR 0180).
- **Arguments are raw bytes.** `args::get` copies one into a `bytes`.
  `std::try_to_str` validates it as UTF-8 and **moves** it on every path:
  `Ok` owns the text, `Err` the original bytes. Converting inside an `if`
  instead (`if is_utf8(arg) { let p = to_str(arg) }`) moves it on one path
  only; it is then dropped on the other path (ADR 0181), and using `arg`
  after the `if` is `E0500`.
- **Errors are values.** `fs::read_all` returns `Result<bytes, FsError>`,
  handled with `match`. There are no exceptions.
- **Loops.** `for b in data` visits each byte of the buffer (ADR 0186);
  `for i in 1..args::count()` counts over a range (ADR 0178). `while`,
  `break` and `continue` also work (ADR 0171).
- **Tests.** Each `fn test_NAME() -> bool` in the file is a test: it
  passes by returning `true` (a `fn test_NAME()` without a result passes
  unless it stops). `cave test` runs each in its own process, so a trap or
  a hang fails only that test (ADR 0179); `--filter WORD` selects tests
  whose name contains it. `cave build` and `cave run` run only `main`.
- **Ownership.** `report(arg)` takes the argument by value; `count_lines`
  borrows the file's contents with `&bytes` and returns a count.

## Checking with tools

```sh
cave check lines.cave            # human diagnostics
cave check lines.cave --json     # the same facts as JSON, for an agent
cave explain E0500               # what a diagnostic code means
```

For an assistant, point it at `docs/ai/language-reference.md` and ask it
to run `cave check --json` after each edit. `docs/release/known-limitations.md`
lists what 0.1 does not have.

## Next steps

- Read a large file in pieces: "Reading a file in chunks" in the
  language reference.
- Store data: "Using SQLite" in the language reference
  (`examples/sqlite-named`).
- Use a package: Quartz for reading and writing JSON and escaping HTML, with `--dep` or `quarry`
  (`docs/release/pinning.md`).
