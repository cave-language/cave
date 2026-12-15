# Cave Grammar — M1 + M2.2 subset

Status: **implemented** for the subset described here (M1 scalars/control flow
plus M2.2 aggregates). This document is normative for what the compiler
currently accepts. Features from `CLAUDE.md` not listed here (generics,
modules, `Option`/`Result`, references/borrows, `?`) are **not** part of
the current subset and are intentionally rejected. Several have since been
adopted; `docs/ai/language-reference.md` lists what the compiler accepts. The
`f64` literal syntax (ADR 0195) is given below.

## Lexical structure

Cave M1 source is UTF-8; a source file that is not is reported as `E0007` at
its first invalid byte (ADR 0159). Identifiers are ASCII (`[A-Za-z_][A-Za-z0-9_]*`); this
is a deliberate, documented restriction to be lifted later.

- **Whitespace** (space, tab, carriage return, newline) is insignificant except
  as a token separator.
- **Comments**: `// ...` to end of line, and `/* ... */` block comments
  (non-nesting). An unterminated block comment is error `E0002`.
- **Integer literals**: decimal digits with optional `_` separators
  (`1_000_000`). Literals are written non-negative; negation is the unary `-`
  operator. A literal that does not fit `i64` is error `E0003`, with one
  exception (ADR 0229): `9223372036854775808` directly after a unary `-`
  is the `i64` minimum (see `docs/spec/semantics.md`). A number
  (integer or float) followed directly by an ASCII letter is error `E0010`
  (ADR 0198): there are no exponent-only or suffixed literals.
- **Radix integer literals** (ADR 0235, adopted 2026-12-14): `0x` then
  hexadecimal digits (`0`-`9`, `a`-`f`, `A`-`F`), `0b` then binary digits,
  `0o` then octal digits, with `_` allowed after the first digit as in
  decimal. The
  prefix is lowercase (`0X1F` is `E0010`). It is the same token as a decimal
  literal: a value, typed by context and range-checked like any integer
  literal (`let x: i32 = 0xFFFFFFFF` is `E0302`, not `-1`); over `i64::MAX`
  is `E0003`, except `-0x8000000000000000`. A digit outside the base, a
  suffix or a fraction (`0b102`, `0x10u8`, `0x1.5`) is one `E0010`.
- **Float literals** (ADR 0195): digits, `.`, digits, then an optional
  exponent `e` or `E`, an optional sign and digits (`1.5`, `0.25`,
  `1.0e-3`, `1_000.0_1`). A digit is required on both sides of the `.`, so
  `1.`, `.5` and `1e3` are not float literals, and `0..n` and `a[0].f` lex as
  before. The literal's type is `f64`; a literal that rounds to infinity is
  error `E0009`, and one below the smallest subnormal becomes `0.0`.
- **Character literals** (ADR 0174): `'` then one ASCII character other than
  `'`, `\` and newline, or one escape (`\n \t \r \0 \\ \' \" \xHH`), then
  `'`. It is an integer literal whose value is that byte (0–255), typed like
  any integer literal. Anything else between the quotes is error `E0008`.
- **Keywords**: `fn let var return break continue if else while true false struct mut`.
  `const` (ADR 0234) is not a keyword: it starts a constant only when it
  begins a top-level item and a name follows; elsewhere it is an identifier.
- **Type names** (`i32 i64 bool`) are ordinary identifiers recognized in type
  position, not reserved keywords.
- **Operators / punctuation**: `( ) { } [ ] , ; . : -> = += -= *= /= %= + - * / %
  == != < <= > >= && || ! & *` (`&`/`*` are also the borrow and dereference
  prefixes; `;` is an explicit statement terminator).

## Automatic statement termination

Cave uses **Go-style automatic statement termination**: a newline ends a
statement when it follows a token that can end one (an identifier, a literal,
`true`/`false`, or a closing `)` `]` `}`). An explicit `;` is also accepted.
This means ordinary code needs no semicolons, yet a statement may begin with a
prefix operator without being absorbed into the previous line:

```cave
let r = &mut x
*r = *r + 1     // a new statement, not `x) * r`
let y = a
- b             // two statements: `let y = a` then `-b`
```

Newlines **inside `(` ... `)` or `[` ... `]`** do **not** terminate a statement,
so argument lists and parenthesized expressions may span lines. To continue an
expression across a newline outside brackets, end the line with the operator
(`a +` then `b` on the next line). Two consequences, both conventional (as in
Go): a multi-line struct literal needs trailing commas on its fields, and
`} else {` / `} else if` must keep `else` on the same line as the closing brace.
In a struct *declaration* (ADR 0244, adopted 2026-12-14) a `;` inserted at the
end of the last field's line, before `}`, ends the field list, so the last
field's comma is optional whether or not its type ends in `>`; fields are
still separated by `,`.

Two statements may share a line without `;` throughout 0.1
(`let x = 3 let y = 4`). ADR 0245, accepted for 0.2 and not yet implemented,
requires `;` between two statements on one line; a line break stays
sufficient, and a block's last statement may end at `}`.

## Grammar (EBNF)

```ebnf
program     = { item } ;
item        = function | struct_decl | const_decl ;
const_decl  = [ "pub" ] "const" ident ":" type "=" expr ;   (* ADR 0234; a scalar
                                                 type; the value is computed when
                                                 checking, see semantics.md *)
struct_decl = "struct" ident "{" [ field { "," field } [ "," ] ] "}" ;   (* the last
                                                 field's `,` is optional, also before
                                                 a `}` on the next line, ADR 0244 *)
field       = ident ":" type ;
function    = "fn" ident "(" [ params ] ")" [ "->" type ] block ;
params      = param { "," param } [ "," ] ;
param       = ident ":" type ;
type        = ident                          (* i32/i64/bool or a struct name *)
            | "[" type ";" length "]"        (* fixed array *)
            | "&" [ "mut" ] type ;           (* shared / exclusive reference *)

block       = "{" { statement } "}" ;
statement   = let | assign | return | break | continue | if | while | for | match | block | expr ;
let         = ( "let" | "var" ) ident [ ":" type ] "=" expr ;
assign      = place assign_op expr ;                 (* place is any lvalue expression *)
assign_op   = "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>=" ;
return      = "return" [ expr ] ;
break       = "break" ;                      (* ADR 0171; ends a line like an identifier *)
continue    = "continue" ;
if          = "if" cond block [ "else" ( if | block ) ] ;
while       = "while" cond block ;
for         = "for" ident "in" cond ( ".." | "..=" ) cond block ;  (* ADR 0178;
                                                 `..=`, ADR 0233, with no space
                                                 inside; `for`/`in` are identifiers,
                                                 read as this rule only at the
                                                 start of a statement *)
cond        = expr ;   (* struct literals disallowed at top level; see below *)
match       = "match" cond "{" { arm [ "," ] } "}" ;   (* a statement *)
arm         = pattern { "|" pattern } "=>" block ;   (* alternatives, ADR 0232 *)
pattern     = ident [ "(" [ ident { "," ident } [ "," ] ] ")" ]  (* enum variant, named
                                                 alone; `_` covers the rest (ADR 0172);
                                                 on a literal subject a bare ident
                                                 names a constant, ADR 0238 *)
            | [ "-" ] int | "true" | "false" ;  (* literal, ADR 0227; `int` includes a
                                                 character literal *)

expr        = or ;
or          = and { "||" and } ;
and         = cmp { "&&" cmp } ;
cmp         = bitor { ( "==" | "!=" | "<" | "<=" | ">" | ">=" ) bitor } ;
bitor       = bitxor { "|" bitxor } ;                (* ADR 0173 *)
bitxor      = bitand { "^" bitand } ;
bitand      = shift { "&" shift } ;
shift       = add { ( "<<" | ">>" ) add } ;          (* two adjacent `<` / `>` tokens *)
add         = mul { ( "+" | "-" ) mul } ;
mul         = cast { ( "*" | "/" | "%" ) cast } ;
cast        = unary { "as" type } ;   (* explicit numeric conversion, ADR 0029/0195 *)
unary       = ( "-" | "!" | "~" | "*" | ( "&" [ "mut" ] ) ) unary | postfix ;
postfix     = primary { ( "." ident ) | ( "[" expr "]" ) } ;
primary     = int | float | "true" | "false" | array_lit | ident | call | struct_lit | "(" expr ")" ;
call        = ident "(" [ expr { "," expr } [ "," ] ] ")" ;
struct_lit  = ident "{" [ field_init { "," field_init } [ "," ] ] "}" ;
field_init  = ident ":" expr ;
array_lit   = "[" expr ( ( ";" length ) | ( { "," expr } ) ) "]" ;   (* repeat or element list *)
length      = int | ident ;                  (* an integer constant's bare name, ADR 0241 *)
```

### Precedence (lowest to highest)

`||` < `&&` < comparison < `|` < `^` < `&` < `<< >>` < `+ -` < `* / %` < `as` < unary `- ! ~` < postfix
(`.`/`[]`) < primaries. An lvalue *place* is a `postfix` chain rooted at a name
(e.g. `a`, `a.b`, `a[i].c`). `as` binds looser than the unary operators and
tighter than the multiplicative ones, so `-x as u8` is `(-x) as u8` and
`a + b as i64` is `a + (b as i64)`; a chain `a as i64 as u8` is left-associative
(ADR 0029).

### Struct-literal / block ambiguity

A struct literal and a block both start with `{`, so `if p { ... }` is
ambiguous. Following Rust, **struct literals are disallowed at the top level of
an `if`/`while` condition**: there, `{` always begins the block. Inside any
delimiter (`( )`, `[ ]`, call arguments, struct-field values) they are allowed.
Parenthesize to use one in a condition: `if x == (P { a: 1 }) { ... }`.

All binary operators are left-associative. Comparison operators chain
left-associatively at the syntactic level, but the type checker requires
comparison operands to be comparable, so `a < b < c` is a type error (a `bool`
cannot be compared with `<`), not silently accepted.

## Builtins

`print` is a reserved builtin, not a user function (`fn print` is error `E0203`).
It takes exactly one argument: an integer (`i32` or `i64`; `u8` too since
M3.3a, ADR 0015), printed in decimal; an `f64` (ADR 0195), printed in its
shortest round-trip form; a `bool`; or text (ADR 0177): a string literal, a
borrowed `&str`/`&bytes`, or a byte slice, printed as its bytes. A newline
follows. Any other argument, including an owning `str` or `bytes` variable, is
`E0303`. It was the only builtin in M1; later builtins (`len`, `push`, `seq_new`,
…) are listed in `docs/ai/language-reference.md`.

## Open grammar questions

- Block-as-expression and `if`-as-expression.
- Auto-deref currently applies to `.`/`[]` on a reference; a broader deref-sugar
  policy is unspecified.
- Literal type suffixes (e.g. `5i64`) to disambiguate without annotations.
- Unary minus and the most-negative literal: settled by ADR 0229.
  `-2147483648` and `-9223372036854775808` are the `i32` and `i64`
  minimums; see `docs/spec/semantics.md`.

## Match patterns (ADR 0227)

A literal pattern matches a subject of type `i32`, `i64`, `u8` or `bool`;
a variant pattern matches an enum. The `-` belongs to the literal, so
`-2147483648 =>` names the `i32` minimum. An arm may list alternatives
(ADR 0232): `1 | 2 =>` on a literal subject, `A | B(_) =>` on an enum,
where an alternative binds no names and discards a payload with `_`; each
alternative counts for coverage and reachability, and `_` is not an
alternative. On a literal subject a bare name in scope that names a
constant of the subject's type is that constant's value (ADR 0238). There
are no ranges (`..`) or guards (`if`): each is one `E0100` naming what is
missing. The subject is evaluated once, and the arms are tried in source order; `i32` and `i64` subjects
need `_`, and `u8` and `bool` subjects need every value or `_`
(`E0701`). Full rules: ADR 0227 and `docs/ai/language-reference.md`.
