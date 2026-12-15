# Cave quick reference

A short tour of everyday Cave, for people and coding assistants. Every
program here is complete, and the test suite runs each one and checks
its output. The full rules are in
[`language-reference.md`](language-reference.md); what does not exist yet
is its "Not yet implemented" section.

## A command-line program

`main` returns the exit status. Arguments are bytes (`args::get`), a whole
file is read with `fs::read_all_bytes`, and messages go to stderr with
`fs::write_str(2, ...)` or `fs::write_all(2, &buf)`. Output is built in a
`bytes` buffer and written once.

```cave
use std::append_str
use std::append_i64_decimal

// Count the lines of FILE. Usage errors exit 2, read errors exit 1.
fn main() -> i32 {
    if args::count() != 2 {
        let w = fs::write_str(2, "usage: count FILE\n")
        return 2
    }
    var path: bytes = seq_new()
    let got = args::get(1, &mut path)
    match fs::read_all_bytes(&path) {
        Ok(data) => {
            var lines: i64 = 0
            for b in &data {
                if *b == '\n' {
                    lines += 1
                }
            }
            var out: bytes = seq_new()
            append_i64_decimal(&mut out, lines)
            append_str(&mut out, " lines\n")
            let w = fs::write_all(1, &out)
            return 0
        }
        Err(e) => {
            var msg: bytes = seq_new()
            append_str(&mut msg, "count: cannot read ")
            std::append_bytes(&mut msg, &path)
            push(msg, '\n')
            let w = fs::write_all(2, &msg)
            return 1
        }
    }
}
```

`cave run count.cave -- notes.txt` prints `2 lines` for a two-line file.
Without an argument it prints the usage line on stderr and exits 2.
`args::count()` includes the program's name, which is `args::get(0, ...)`;
the first user argument is index 1.

Control flow is `if cond { } else if cond { } else { }`, `while cond { }`,
`for i in a..b { }` (stops before `b`), `for x in &seq { }`, `break`,
`continue` and `return`. Conditions are `bool`, never an integer, and
need no parentheses.

## Text, sequences and structs

- `str` is UTF-8 text and `bytes` (`[u8]`) is binary. Both own their
  buffer. `len` counts bytes.
- Pass a borrow: `f(&s)`, `print(&b)`. `print(s)` would move `s`.
- `b[i:j]` is a read-only slice of a byte buffer. It is already a borrow:
  pass it without `&` (`f(b[i:j])` for a `&[u8]` parameter).
- A copyable field of a sequence element
  is read and assigned in place: `v[i].count`, `v[i].count = x` (ADR
  0219). `v[i].count += x` is not: write `v[i].count = v[i].count + x`.
  For an owning field (`v[i].name`) or anything else inside the element,
  borrow it first: `let r = &mut v[i]`, then `r.name`, `r.f += x`.
- A borrow held in a local lasts until the end of its block. The call
  `f(&make_bytes())` borrows the result for one call.
  To use that result again, write `let b = make_bytes()` and pass `&b`.

```cave
use std::append_str
use std::append_bytes
use std::append_i64_decimal

struct Item {
    name: str,
    qty: i64,
}

fn total(items: &[Item]) -> i64 {
    var sum: i64 = 0
    for it in &items {
        sum += it.qty
    }
    return sum
}

fn main() -> i32 {
    // `str` is UTF-8 text, `bytes` is `[u8]`; both own their buffer.
    let greeting = "hello"
    var b: bytes = seq_new()
    append_str(&mut b, &greeting)
    append_str(&mut b, ", world")
    print(&b)                       // hello, world
    print(b[0:5])                   // hello (a read-only slice)
    print(len(b))                   // 12 (bytes, not characters; `len` is an i32)
    if std::bytes_eq_str(b[7:12], "world") {
        print("found")
    }

    // A sequence of structs. Change a field through a borrow of the element.
    var items: [Item] = seq_new()
    push(items, Item { name: "apple", qty: 3 })
    push(items, Item { name: "pear", qty: 5 })
    {
        let first = &mut items[0]   // the borrow lasts to the end of this block
        first.qty += 10
    }
    print(total(&items))            // 18

    var line: bytes = seq_new()
    for i in 0..len(items) {
        if i > 0 {
            push(line, ' ')
        }
        let it = &items[i]
        append_str(&mut line, &it.name)
        push(line, '=')
        append_i64_decimal(&mut line, it.qty)
    }
    print(&line)                    // apple=13 pear=5
    return 0
}
```

```text
hello, world
hello
12
found
18
apple=13 pear=5
```

## Maps, grouping and sorting

- `std::Map<V>` maps byte-string keys to any value type. Entries keep
  insertion order in the public fields `keys` and `values`;
  `std::map_remove` moves the last entry into the removed one's place.
- `std::map_index_or_put` adds the value only when the key is new, and
  returns the entry index either way.
- Sorting goes through an index order: `std::index_order(n)`, then the
  stable `sort_order_by_bytes`, `sort_order_by_i64` and
  `sort_order_by_f64`, ascending or descending. To sort by two keys,
  sort by the second key first.

```cave
use std::Map
use std::append_str
use std::append_i64_decimal

struct Stat {
    count: i64,
    total: f64,
}

fn main() -> i32 {
    let text = "b 2.5\na 1\nb 0.5\nc 4\n"
    let data = std::bytes_from_str(&text)

    // Group by key: map_index_or_put adds the value only for a new key.
    var m: Map<Stat> = std::map_new()
    var start = 0
    for i in 0..len(data) {
        if data[i] == '\n' {
            let line = data[start:i]
            let sp = std::bytes_find_str(line, " ", 0)
            let at = std::map_index_or_put(&mut m, line[0:sp], Stat { count: 0, total: 0.0 })
            let s = &mut m.values[at]
            s.count += 1
            match std::parse_f64(line[sp + 1:len(line)]) {
                Some(x) => { s.total += x }
                None => {}
            }
            start = i + 1
        }
    }

    // Sort: by total descending, ties by key ascending (sorts are stable,
    // so sort by the second key first).
    var totals: [f64] = seq_new()
    for i in 0..std::map_len(&m) {
        let s = &m.values[i]
        push(totals, s.total)
    }
    var order = std::index_order(std::map_len(&m))
    std::sort_order_by_bytes(&mut order, &m.keys, false)
    std::sort_order_by_f64(&mut order, &totals, true)

    var out: bytes = seq_new()
    for k in order {
        let s = &m.values[k]
        std::append_bytes(&mut out, &m.keys[k])
        push(out, ' ')
        append_i64_decimal(&mut out, s.count)
        push(out, ' ')
        std::append_f64_fixed(&mut out, s.total, 2)
        push(out, '\n')
    }
    let w = fs::write_all(1, &out)
    return 0
}
```

```text
c 1 4.00
b 2 3.00
a 1 1.00
```

## Errors: `Option`, `Result` and `?`

- `use std::Result` (or `std::Option`) to write the type or a constructor:
  `Result::Ok(v)`. A path has at most two parts, so `std::Result::Ok` is `E0100`.
  `match` patterns are bare: `Ok(v)`, `Err(e)`, `Some(v)`, `None`, and a
  program enum's variants.
- `?` returns an `Err` (or `None`) early. The function's error type must
  be the same.
- `match` is a statement, not an expression: assign inside the arms.
  Blocks do not yield a value either: write `return x`, not a bare `x`
  (that is warning E0207).

```cave
use std::Result

enum ParseError {
    Empty,
    NotANumber,
    TooBig(i64),
}

// Parse a port number: a `Result` with the program's own error type.
fn parse_port(text: &[u8]) -> Result<i32, ParseError> {
    if len(text) == 0 {
        return Result::Err(ParseError::Empty)
    }
    match std::parse_i64_decimal(text) {
        Some(n) => {
            if n < 1 || n > 65535 {
                return Result::Err(ParseError::TooBig(n))
            }
            return Result::Ok(n as i32)
        }
        None => { return Result::Err(ParseError::NotANumber) }
    }
}

// `?` returns an `Err` early; the error types must be the same.
fn next_port(text: &[u8]) -> Result<i32, ParseError> {
    let p = parse_port(text)?
    return Result::Ok(p + 1)
}

fn show(text: &str) {
    let b = std::bytes_from_str(text)
    match next_port(&b) {
        Ok(p) => { print(p) }
        Err(e) => {
            match e {
                Empty => { print("empty") }
                NotANumber => { print("not a number") }
                TooBig(n) => { print(n) }
            }
        }
    }
}

fn main() -> i32 {
    show("8080")        // 8081
    show("")            // empty
    show("80x")         // not a number
    show("70000")       // 70000
    return 0
}
```

```text
8081
empty
not a number
70000
```

## Numbers

- The integer types are `i32`, `i64` and `u8`; the float type is `f64`.
  There is no `u16`, `u32`, `u64`, `i8` or `f32`. For 32-bit unsigned
  arithmetic (a hash, a checksum), compute in `i64` and keep the low bits
  with `& 4294967295`. There is no implicit conversion: write `x as i64`.
- Integer overflow wraps, and division truncates toward zero. Division
  or remainder by zero traps (the program aborts).
- `f64` to an integer truncates; an out-of-range value or NaN traps.
- `std::append_f64_fixed(&mut out, x, n)` formats with `n` decimals, as
  `%.nf` does.

```cave
fn main() -> i32 {
    let a: i32 = 7
    let b: i64 = 1000000000000      // integer literals take the expected type
    print(a / 2)                    // 3: integer division truncates
    print(-7 % 3)                   // -1
    print((a as i64) * b)           // 7000000000000: convert with `as`
    let big: i32 = 2147483647
    print(big + 1)                  // -2147483648: integer overflow wraps
    let c: u8 = 'A'                 // a character literal is a byte
    print(c + 1)                    // 66
    let x: f64 = 10.0 / 4.0
    print(x)                        // 2.5
    print(x as i32)                 // 2: truncates; out of range traps
    var out: bytes = seq_new()
    std::append_f64_fixed(&mut out, 2.0 / 3.0, 3)
    print(&out)                     // 0.667
    return 0
}
```

```text
3
-1
7000000000000
-2147483648
66
2.5
2
0.667
```

Use `std::append_i64_hex` to append lowercase hexadecimal to a byte
buffer. Its last argument gives the minimum digit count.

```cave
use std::append_str
use std::append_i64_hex

fn main() -> i32 {
    var out: bytes = seq_new()
    append_i64_hex(&mut out, 255, 2)
    append_str(&mut out, " ")
    append_i64_hex(&mut out, 3735928559, 8)
    print(&out)
    return 0
}
```

```text
ff deadbeef
```

## Common errors

| Code | Usual cause | Fix |
|---|---|---|
| E0300 | a `str` passed where `&str` (or `&[u8]`) is expected | pass `&s`, or `&name(c)` for a call's result (ADR 0217; not `&mut`); text to bytes with `std::bytes_from_str(&s)` |
| E0303 | an operator or `print` given an operand of the wrong type, such as `print(s)` on an owned `str` | borrow: `print(&s)` |
| E0500 | a value used after it was moved (passed by value, or assigned away) | pass a borrow `&s`, or use it before the move |
| E0315 | `v[i].name` (an owning field), `&v[i].f`, `push(v[i], x)` and `len(v[i])` (an owning element, such as a `Map`'s `m.keys[k]`), `len(f())`, `to_bytes("literal")` | borrow the element (`let r = &v[i]`; `let r = &mut v[i]` then `push(r, x)` to change it), or bind the value first |
| E0401, E0402, E0403 | a borrow, an assignment or `push`, or a use while another borrow is live | end the borrow in a smaller `{ }` block |
| E0200 | an undefined name, often a `std` function without `std::` or `use` | the note names the fix |
| E0304 | the wrong number of arguments | for a non-generic function the note lists the parameter types; `cave analyze FILE --inspect std::NAME` shows any signature |
| E0602 | a misspelled or private item `m::name` | the note names the nearest public item |

`cave explain CODE` explains any code, and `cave check FILE --format=json`
gives the same diagnostics as JSON.
