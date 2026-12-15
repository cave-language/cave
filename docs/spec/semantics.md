# Cave Semantics — M1 subset

Status: **implemented** for M1. Normative for current compiler behavior.

## Types

| Type   | Meaning                        | C representation |
|--------|--------------------------------|------------------|
| `i32`  | 32-bit signed integer          | `int32_t`        |
| `i64`  | 64-bit signed integer          | `int64_t`        |
| `bool` | boolean (`true` / `false`)     | `bool`           |
| unit   | no value (functions w/o `->`)  | `void`           |

`unit` is not spellable in source; it is the result type of a function with no
return type and of `print`. A unit value cannot be bound (`let x = print(1)` is
`E0308`) or used as an operand.

## Bindings and mutability

- `let` introduces an **immutable** binding; assigning to it is `E0202`.
- `var` introduces a **mutable** binding.
- Both require an initializer (`let x` with no `=` is a parse error).
- Bindings are lexically scoped to the enclosing block. A binding may shadow an
  outer one; each distinct binding is independent.
- Parameters behave like `let` (immutable).

## Integer literal typing (bidirectional)

An integer literal has no intrinsic width. It acquires its type from context:

1. An explicit annotation: `let x: i64 = 5` types `5` as `i64`.
2. A function parameter or return type: `return 5` in an `-> i64` function types
   `5` as `i64`; `f(5)` types `5` as `f`'s parameter type.
3. The other operand of an arithmetic/comparison expression: in `big + 1` where
   `big: i64`, the literal `1` is typed `i64`.
4. Otherwise it defaults to `i32`.

A literal that exceeds the range of its inferred type is `E0302`. Because
literals are non-negative, the valid literal range is `0 ..= TYPE::MAX`.

**Integer minimums (ADR 0229).** Unary `-` applied directly to an integer
literal whose value is exactly one past the maximum of the expected type
(`i32` when nothing else decides, or `i64`) is one literal with the
negative value: `-2147483648` is the `i32` minimum and
`-9223372036854775808` the `i64` minimum. Parentheses, spaces and line
breaks after the `-` do not matter (`-(2147483648)`). No other negated
literal is folded, so `-5` is still `-` applied to `5`.
`9223372036854775808` anywhere else (`x - 9223372036854775808`) is
`E0003`, as it does not fit `i64` (as an array length, checked code also
gets `E0312`); the `i64` minimum where an `i32` is
inferred (`let b = -9223372036854775808`) is `E0302` for `i32`. A match
pattern may name either minimum (ADR 0227).

**No implicit numeric conversion.** `i32`, `i64`, and `u8` never convert
implicitly. Two differently typed non-literal operands (`a: i32` + `b: i64`) are
`E0300`.

## Explicit integer conversions (`as`, ADR 0029)

`expr as T` converts an integer to another integer type; `T` is one of `u8`,
`i32`, `i64`. This is the **only** conversion in the language — implicit mixing
stays disabled. The operand is typed on its own (the cast does not influence
literal typing), and both operand and target must be integers, else `E0714`
(casting an integer to its own type is an allowed no-op).

The conversion is **value-preserving or it traps**. A source value representable
in `T` is carried through unchanged; a value outside `T`'s range **traps**
(defined behavior: the runtime-error path, message `integer conversion out of
range`, exit 134) rather than truncating or wrapping. In particular:

- widening (`u8`→`i32`/`i64`, `i32`→`i64`) and identity never trap;
- `i64`→`i32` traps unless `INT32_MIN ≤ v ≤ INT32_MAX`;
- `i32`/`i64`→`u8` traps unless `0 ≤ v ≤ 255` — so a **negative** value to `u8`
  traps, as do `256 as u8` and `-1 as u8`.

For an `i64` narrowing example, `let v: i64 = 2147483648` followed by
`v as i32` traps at runtime. The bare `2147483648 as i32` is rejected at check
time with `E0302`: the operand defaults to `i32` and is out of range.

The reference interpreter and the C backend perform the identical range checks,
so a cast behaves the same under both. Precedence and associativity are in
`grammar.md`.

A `bool` converts to `u8`, `i32` or `i64` (ADR 0236, adopted 2026-12-14):
`false` is `0` and `true` is `1`; it never traps. There is no conversion to
`bool` (write `n != 0`). `From`/`Into` conversions are future work.

## Operators

- Arithmetic `+ - * / %`: both operands the same integer type; result that type.
- Comparison `< <= > >=`: integer operands of the same type; result `bool`.
- Equality `== !=`: operands the same type, both integer or both `bool`; result
  `bool`.
- Logical `&& ||`: `bool` operands; result `bool`; **short-circuiting**.
- Unary `-`: integer operand; result the same type.
- Unary `!`: `bool` operand; result `bool`.
- Bitwise `& | ^` and shifts `<< >>` (ADR 0173): both operands the same
  integer type; result that type. Unary `~`: integer operand; result the
  same type, every bit complemented. `a << n` shifts the two's-complement
  bits left, discarding those shifted out (a wrap); `a >> n` is arithmetic
  for signed types and logical for `u8`. The count `n` must satisfy
  `0 <= n < width` (32, 64 or 8); otherwise the program prints `cave:
  runtime error: shift amount out of range` and exits with status `134`.
  Compound `&= |= ^= <<= >>=` mean `p = p op e`, like `+=`.

### Overflow, division, and evaluation order (M1 definitions)

- **Signed overflow of `+ - *` and unary `-` wraps** using two's-complement.
  This is a defined operation, not undefined behavior. (A future checked/trapping
  mode is planned; see ADR 0002.)
- **Division / remainder by zero traps**: the program prints
  `cave: runtime error: integer division by zero` (or `... remainder by zero`)
  to stderr and exits with status `134`.
- `MIN / -1` and `MIN % -1` are defined: `MIN / -1` wraps to `MIN`, `MIN % -1`
  is `0`.
- **Evaluation order is left-to-right** for operands and arguments. Only `&&`
  and `||` short-circuit.

## Floating point (`f64`, ADR 0195)

`f64` is IEEE-754 binary64. Float literals are written `D.D[eX]` with
digits on both sides of the `.`, and denote the nearest double. `+ - * /`
and unary `-` are correctly rounded in round-to-nearest-even and never
trap. Comparisons follow IEEE: NaN is unordered, and `-0.0 == 0.0`.
Nothing is fused or reassociated. Integers and `f64` never mix
implicitly; `as` converts:
- integer to `f64` is nearest-even;
- `f64` to an integer truncates toward zero, and traps on NaN or when the
  truncated value is out of range.

`print` writes the shortest round-trip digits, as the ADR specifies.

## Control flow

- `if cond block [else (if | block)]`: `cond` must be `bool` (`E0301`). `else if`
  is sugar for an `else` block containing one `if`.
- `while cond block`: `cond` must be `bool`.
- `for i in a..b block` (ADR 0178): `a` and `b` are integers of one type `T`;
  `a` then `b` is evaluated once. It runs `block` with an immutable `i: T`
  bound to `a`, `a + 1`, …, `b - 1`, and not at all if `a >= b`. It means
  `{ var c = a; let e = b; while c < e { let i = c; c = c + 1; block } }`
  with `c` and `e` inaccessible, so `continue` proceeds to the next value
  and the increment cannot overflow.
- `for i in a..=b block` (ADR 0233, adopted 2026-12-14): as `..`, but `i`
  takes `a`, `a + 1`, …, `b`, and none if `a > b`. Whether another
  iteration follows is decided before the counter steps, so a loop ending
  at the type's maximum runs that value once and stops; the counter's
  wrap on the last pass is never observed.
- `return [expr]`: the value's type must match the function's return type
  (`E0305`). A value-returning function must return on every path, checked by a
  conservative definite-return analysis (`E0306`); `while` is assumed possibly
  zero-iteration and does not count as a guaranteed return.
- `break` and `continue` (ADR 0171) apply to the innermost enclosing `while`;
  outside one they are `E0324`. `break` transfers control to the statement
  after that loop; `continue` transfers control to its condition, which is
  evaluated again. Every binding declared inside the loop body, and every
  `match` binder of an arm inside it, goes out of scope on the way, innermost
  scope first and each scope in reverse declaration order, exactly as if
  control had reached the end of those blocks: still-owned values are
  dropped, and borrows held by those bindings end. Statements after a `break`
  or `continue` in the same block are unreachable. Neither counts as a
  return for `E0306`.

## Aggregates (M2.2)

### Types

- **Structs** are nominal: `struct Point { x: i32, y: i32 }`. Two structs with
  identical fields are still distinct types. Field names are unique within a
  struct (`E0314` otherwise). Struct definitions may reference each other and
  forward-reference, but a struct may **not** contain itself by value, directly
  or through other structs/arrays/enum payloads (`E0313`, infinite size).
  Through a sequence it may (`struct Node { kids: [Node] }`, ADR 0183): a
  sequence has a fixed size whatever its element.
- **Fixed arrays** `[T; N]` are structural, with a compile-time length
  `1 ≤ N ≤ 2³²−1` (`E0312`). `[i32; 4]` equals `[i32; 4]`.
- Aggregates may nest arbitrarily (arrays of structs, structs of arrays, …) and
  may be used as function parameters and return types.

### Value semantics

All M2.2 aggregates are **copyable**. Binding (`let q = p`), assigning
(`q = p`), passing as an argument, and returning all **copy** the whole value;
the source and destination are thereafter independent. (Move-only types and
references arrive in M2.3.)

### Construction and no uninitialized reads

- A struct literal `P { ... }` must set **every** field **exactly once**, with
  no unknown fields (`E0320`). There is no partial initialization, so a struct
  value is always fully initialized.
- An array literal is either an element list `[a, b, c]` or a repeat
  `[value; N]` (which evaluates `value` **once** and copies it into each slot).
  An element list's length must match an annotated type (`E0321`); all elements
  must share one type (`E0322`).
- Because every binding is initialized and every aggregate literal is complete,
  **no operation can read uninitialized memory** in M2.2.

### Places, field access, and indexing

- A *place* (lvalue) is a variable optionally followed by `.field` and `[index]`
  projections. Field access requires a struct (`E0317`); indexing requires an
  array (`E0318`) and an integer index (`E0319`); an unknown field is `E0316`.
- Assigning to a place requires its **root binding** to be `var`; a projection
  of a `let` binding is immutable (`E0202`).
- Projections apply only to places (rooted at a binding), not to arbitrary
  rvalues: write `let t = f()` then `t.x`, not `f().x` (`E0315`).
- **Array indexing is bounds-checked at runtime.** An out-of-range index traps:
  `cave: runtime error: array index out of bounds`, exit status `134`. (Indices
  are checked as signed, so negative indices also trap.)
- **A sequence element is not a place**, but a copyable field of a struct
  element is read and assigned through it (ADR 0219): `s[i].f`, `s[i].a.b`
  and `s[i].f = e`, where the projected type is copyable. A read evaluates
  `i`, checks `0 <= i < len(s)` (trap 134 otherwise) and copies the field;
  it is a shared use of `s`. `s[i].f = e` evaluates `i`, then `e`, then
  checks the bounds against the length at that point, then stores; it is
  a write to `s`. Neither runs a destructor. Owning fields, borrows of a
  field (`&s[i].f`), indexing inside an element (`s[i][j]`, `s[i].a[j]`)
  and `len` of an owning element remain `E0315`; `s[i].f op= e` is
  `E0303`.

### Evaluation order and layout

- Struct-literal fields and array-literal elements are evaluated **left to
  right** (source order), independent of declaration order. Index expressions
  in a place are evaluated once, left to right, before the access.
- Layout is currently the C backend's layout: struct fields in declaration
  order, arrays contiguous. This is **not yet a stable ABI** and may change;
  address identity and raw layout are not observable in safe Cave.

## References (M2.3)

Cave has shared references `&T` (read-only, copyable) and exclusive references
`&mut T` (read-write, not copyable). The model is **conservative, lexical, and
non-escaping**; it rejects unsafe programs rather than ever accepting one. See
`docs/adr/0007` for the full design and proof obligations.

### Creating, dereferencing, using

- `&p` / `&mut p` borrow a **place** `p` (`&mut v`, `&a[i]`, `&mut p.x`).
  As a whole argument to a function accepting a shared borrow, `&f()`
  borrows the result of the call (ADR 0217, after beta.1). `&f()?`
  borrows its success value after error propagation. The caller evaluates
  arguments left to right, materializes each result once and ends the
  borrows when the call returns. Owning temporaries are dropped in reverse
  order. A `?` that returns early drops every temporary initialized so far.
  A temporary `bytes` also supports the whole-buffer conversion to `&[u8]`
  (ADR 0191). `let r = &f()`, `&mut f()`, `&(a + b)` and explicit borrows
  of literals remain E0315.
- `*r` dereferences: as an rvalue (`*r`), and for `&mut`, as an assignable place
  (`*r = v`). Writing through a shared `&T` is rejected (`E0404`).
- `.` and `[]` **auto-dereference** a reference once: `r.x` means `(*r).x`.
- A borrow may appear **only** as a `let` initializer or a call argument
  (`E0409`). Reference bindings are `let` only (no `var`, `E0413`).

### Copying and linearity

- Shared references are copyable (`let s = r`, `f(r)` with `r: &T`).
- Exclusive references are **not** copyable or movable as values (`E0405`): an
  `&mut` may only be created and dereferenced. To pass one to a function, borrow
  freshly at the call site (`f(&mut p)`), or pass a `&mut` binding `r` where
  the parameter is written `&mut T` or `&T`, generic or not. That is an
  implicit reborrow, checked as `&mut *r` or `&*r` (ADRs 0180 and 0182).

### What the borrow checker rejects

Over the control-flow graph (so loops, branches, joins, and early returns are
all covered), at every point the set of live borrows must satisfy:

- No two conflicting borrows of overlapping places (two `&mut`, or `&mut` and
  `&`) at once (`E0401`).
- No **direct** write to a place while any borrow of it is live (`E0402`).
- No **direct** read of a place while an exclusive borrow of it is live
  (`E0403`). (Reading/writing *through* the reference is the sanctioned use.)
- No reference escape: reference **return types** (`E0412`) and reference-typed
  **struct fields / array elements** (`E0407`) are forbidden, and so are
  references to references (`E0411`). `&mut` of an immutable place is `E0408`.

### Overlap (projection sensitivity)

Two borrowed places overlap unless the compiler can prove disjointness:
references rooted at **different bindings** are disjoint; within one binding,
**different struct fields** are disjoint (`&mut p.x` and `&mut p.y` are both
allowed at once), and **two differing constant array indices** are disjoint
(`&mut a[0]`, `&mut a[1]`). **Any dynamic index** conservatively overlaps
(`a[i]` vs `a[j]`, `a[i]` vs `a[0]`).

### Lifetimes, placement, and relocation

Borrows are **lexical**: a borrow is live until the end of its binding's scope
(or the call, for an argument borrow), which is conservative but sound. Validity
is defined over **place identity and scope**, never addresses — references lower
to plain C pointers with no `restrict`/aliasing assumptions, and placement
(axis 3) cannot change a program's reference semantics. A future storage-relocating
operation (growing buffers, M3) will be rejected while any conflicting borrow is
live; that framework is reserved but unused in M2.3.

## Ownership, moves, and destruction (M3.0)

This section fixes the *model*; the first move-only owning type arrives at M3.2.
See `docs/adr/0011`.

- A type is **copyable** (usable after being read) or **move-only** (reading it
  transfers ownership; the source becomes uninitialized). Scalars and `&T` are
  copyable; `&mut T` is move-only; owning types (M3.2) will be move-only.
- A type **needs drop** if it owns a resource whose destructor must run.
  Copyability and needs-drop are **independent** (`&mut` is move-only but
  drop-free). In M3.0 no type needs drop yet.
- A **move** transfers ownership; it is not a copy, relocation, or allocation.
  **Move-only does not imply heap allocation.** A value may be used at most once
  before it is moved; using a moved-from value is rejected (`E0500`).
- **Definite initialization**: every use requires the value to be initialized on
  all paths; a value used on a path where it is uninitialized is rejected
  (`E0501`). Re-assigning after a move reinitializes the binding.
- **Destruction** of a needs-drop value runs **exactly once**, at scope exit (and
  on early-return/error paths), in reverse initialization order, **iff** the
  value is still owned there. Moved-from and uninitialized values are not
  dropped. **Traps do not run destructors** (the process exits immediately).
- **Partial moves** (moving one field/element out of an aggregate) are
  **conservatively rejected** (`E0503`); move or borrow the whole value instead.
- **Assignment** `b = c` to an owning destination: the right-hand side is
  evaluated and **moved** into `b` (a move-only source is moved, never copied),
  and the **previous value of `b` is destroyed exactly once before the store** —
  after the RHS is evaluated, so `b = f(b)` is well defined. Assigning to a
  binding that is currently unowned (first initialization, or re-assignment after
  a move) destroys nothing. So an owning value is neither leaked nor
  double-freed across reassignment.

## Constants (ADR 0234, adopted 2026-12-14)

A top-level `[pub] const NAME: T = value` has a type `T` of `i32`, `i64`,
`u8`, `bool` or `f64` (otherwise `E0328`). The value is computed once when the
program is checked, with the run-time rules of this document (`+ - *` wrap,
`MIN / -1` is `MIN`, shifts and short-circuit as at run time); a division by
zero, an out-of-range shift count, or a call, cast, index, field or `f64`
arithmetic is `E0326`, and a cycle is `E0327`. In an expression the name is
that value, of type `T`, with no implicit conversion; it is not a place. A
local binding of the same name hides it. `pub` constants are visible to other
modules as `m::NAME` or through `use`.

A constant may also be used where a literal is fixed at compile time:

- as a pattern on a literal `match` (ADR 0238): the constant's type must
  equal the subject's (`E0300` otherwise), and coverage, reachability and
  duplicates use its value;
- as a fixed-array length, `[T; N]` and `[v; N]` (ADR 0241): `N` is an
  integer constant (another type is `E0300`) with a value from 1 to
  4294967295 (`E0312` otherwise), and the type is exactly `[T; value]`.

Uses become literals before IR, so IR and backends are unchanged.

## Programs and `main`

A runnable program must define `fn main() -> i32` (`E0310` if absent for
`build`/`run`; `E0307` if `main` has the wrong signature). The process exit
status is `main`'s return value (`cave run` forwards it).

## Diagnostics

Every rejection carries a stable code (`E0001`..). Run `cave explain E0302` for
a one-line description. Codes are append-only and never renumbered.

Warnings never fail a check. E0208 (ADR 0243, adopted 2026-12-14) warns
about an operation that traps if execution reaches it: an integer-literal
index outside a fixed array's bounds, or an integer `/` or `%` by a literal
`0`. The program is valid (the code may never run, and the trap is
defined), so the warning alone leaves `cave check` successful.

## Open semantic questions

- Wider conversions (integer→`bool`, `From`/`Into`); integer `as` is done
  (ADR 0029), and `bool`→integer (ADR 0236).
- Checked vs. wrapping arithmetic modes and how they interact with cost
  contracts (`@no_panic`).
- Boolean short-circuit interaction with future side-effecting expressions.
- Definite-initialization once bindings may be declared without initializers.
