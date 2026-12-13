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
  operator. A literal that does not fit `i64` is error `E0003`. A number
  (integer or float) followed directly by an ASCII letter is error `E0010`
  (ADR 0198): there are no hex, binary, octal, exponent-only or suffixed
  literals.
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

## Grammar (EBNF)

```ebnf
program     = { item } ;
item        = function | struct_decl ;
struct_decl = "struct" ident "{" [ field { "," field } [ "," ] ] "}" ;
field       = ident ":" type ;
function    = "fn" ident "(" [ params ] ")" [ "->" type ] block ;
params      = param { "," param } [ "," ] ;
param       = ident ":" type ;
type        = ident                          (* i32/i64/bool or a struct name *)
            | "[" type ";" int "]"           (* fixed array *)
            | "&" [ "mut" ] type ;           (* shared / exclusive reference *)

block       = "{" { statement } "}" ;
statement   = let | assign | return | break | continue | if | while | for | block | expr ;
let         = ( "let" | "var" ) ident [ ":" type ] "=" expr ;
assign      = place assign_op expr ;                 (* place is any lvalue expression *)
assign_op   = "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>=" ;
return      = "return" [ expr ] ;
break       = "break" ;                      (* ADR 0171; ends a line like an identifier *)
continue    = "continue" ;
if          = "if" cond block [ "else" ( if | block ) ] ;
while       = "while" cond block ;
for         = "for" ident "in" cond ".." cond block ;  (* ADR 0178; `for`/`in` are
                                                 identifiers, read as this rule only
                                                 at the start of a statement *)
cond        = expr ;   (* struct literals disallowed at top level; see below *)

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
array_lit   = "[" expr ( ( ";" int ) | ( { "," expr } ) ) "]" ;   (* repeat or element list *)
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
- Unary minus and the most-negative literal: `-2147483648` is currently
  rejected because the magnitude `2147483648` exceeds `i32::MAX`. Workaround:
  `-2147483647 - 1`. See `docs/spec/semantics.md`.
