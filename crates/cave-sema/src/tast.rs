//! The typed AST (TAST): the output of semantic analysis and the input to the
//! IR lowering.
//!
//! Every expression carries a concrete [`Ty`] (never `Error` in a program that
//! checked successfully) and a source [`Span`]. Local variables and parameters
//! are identified by a globally unique numeric id.
//!
//! ## Places
//!
//! A [`TPlace`] is a typed *lvalue*: a binding, optionally followed by field
//! and index projections (`a.b[i].c`). Places are the unit of reading, writing,
//! and — in later milestones — ownership and borrowing. Reading a place copies
//! its value (all M2.2 aggregate types are copyable).
//!
//! Compound assignments keep their operator (`TStmt::Assign::op`) rather than
//! being pre-expanded, so the IR can evaluate the place's index expressions
//! exactly once across the implied load and store.

use crate::ty::{EnumTable, StructTable, Ty};
use cave_diagnostics::Span;
pub use cave_syntax::ast::{BinaryOp, UnaryOp};

/// A constant whose own check succeeded (ADR 0234): its qualified name
/// (`module::NAME`), checked type, and the value computed when checking.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedConst {
    pub name: String,
    pub ty: Ty,
    pub value: ConstValue,
}

/// A constant's computed value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ConstValue {
    /// An integer (`i32`, `i64` or `u8`, by the constant's type).
    Int(i128),
    /// An `f64`'s bits.
    Float(u64),
    Bool(bool),
}

#[derive(Clone, Debug)]
pub struct TModule {
    pub structs: StructTable,
    pub enums: EnumTable,
    pub functions: Vec<TFunction>,
    /// Foreign `extern "C"` function declarations (ADR 0024).
    pub externs: Vec<TForeign>,
}

/// A checked foreign function declaration (ADR 0024): its Cave-qualified name,
/// raw C link symbol, and the (FFI-supported) parameter and return types.
#[derive(Clone, Debug)]
pub struct TForeign {
    pub name: String,
    pub symbol: String,
    pub params: Vec<Ty>,
    pub ret: Ty,
}

#[derive(Clone, Debug)]
pub struct TParam {
    pub id: u32,
    pub name: String,
    pub ty: Ty,
}

#[derive(Clone, Debug)]
pub struct TFunction {
    pub name: String,
    pub is_main: bool,
    pub params: Vec<TParam>,
    pub ret: Ty,
    pub body: TBlock,
}

#[derive(Clone, Debug)]
pub struct TBlock {
    pub stmts: Vec<TStmt>,
    /// The source block, braces included. Its closing `}` locates the end of
    /// the scope of the block's locals (for example in an E0505 diagnostic).
    pub span: Span,
}

impl TBlock {
    /// The span of the closing `}`, where the block's locals go out of scope.
    /// A synthesized block with an empty span yields that empty span.
    pub fn close_span(&self) -> Span {
        if self.span.end > self.span.start {
            Span {
                start: self.span.end - 1,
                end: self.span.end,
            }
        } else {
            self.span
        }
    }
}

#[derive(Clone, Debug)]
pub enum TStmt {
    Let {
        id: u32,
        name: String,
        ty: Ty,
        init: TExpr,
        span: Span,
    },
    /// Store into (or compound-update) a place. `op` is `None` for a plain
    /// assignment and `Some(binop)` for `+=`, `-=`, etc.
    Assign {
        place: TPlace,
        op: Option<BinaryOp>,
        value: TExpr,
        span: Span,
    },
    Return(Option<TExpr>),
    /// `break` / `continue` in the innermost `while` (ADR 0171).
    Break(Span),
    Continue(Span),
    If {
        cond: TExpr,
        then_block: TBlock,
        else_block: Option<TBlock>,
    },
    While {
        cond: TExpr,
        body: TBlock,
    },
    /// `match` over an enum (ADR 0018): the subject and an arm per variant.
    Match {
        subject: TExpr,
        /// The enum's qualified name (for IR/codegen to find the layout).
        enum_name: String,
        arms: Vec<TMatchArm>,
    },
    Expr(TExpr),
    Block(TBlock),
}

/// A checked match arm: a variant index, payload binder ids/types, a body.
#[derive(Clone, Debug)]
pub struct TMatchArm {
    /// The variant this arm matches; unused for a wildcard arm.
    pub variant: u32,
    /// A `_ =>` arm (ADR 0172): it matches every variant no earlier arm
    /// covers, binds nothing, and is always the last arm.
    pub wildcard: bool,
    /// Binder (id, type) per payload field, in order.
    pub binders: Vec<(u32, Ty)>,
    /// Source name of each binder, parallel to `binders`, for diagnostics.
    pub binder_names: Vec<String>,
    pub body: TBlock,
    /// The other variants of an arm written `A | B =>` (ADR 0232); the
    /// first is `variant`.
    pub also: Vec<u32>,
    /// The arm was written with alternatives, so it binds nothing: the
    /// subject is consumed whole on entry, as by `_`.
    pub binds_nothing: bool,
}

#[derive(Clone, Debug)]
pub struct TExpr {
    pub kind: TExprKind,
    pub ty: Ty,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum TExprKind {
    Int(i128),
    /// An `f64` literal (ADR 0195), as its bits.
    Float(u64),
    Bool(bool),
    /// Read (copy) the value at a place.
    Place(TPlace),
    Unary {
        op: UnaryOp,
        expr: Box<TExpr>,
    },
    Binary {
        op: BinaryOp,
        lhs: Box<TExpr>,
        rhs: Box<TExpr>,
    },
    Call {
        target: CallTarget,
        args: Vec<TExpr>,
    },
    /// `Name { ... }` — initializer expressions in source order, paired with
    /// their declaration-order field indices.
    StructLit {
        name: String,
        fields: Vec<(u32, TExpr)>,
    },
    /// `[e1, ..., en]`
    ArrayLit(Vec<TExpr>),
    /// `[value; len]` — `value` is evaluated once.
    ArrayRepeat {
        value: Box<TExpr>,
        len: u32,
    },
    /// A shared borrow of a call-scoped temporary: a string literal for
    /// `&str` (ADR 0189), or an explicitly borrowed call result (ADR 0217).
    TempRef(Box<TExpr>),
    /// A reference to a whole `bytes` buffer passed where a call expects a
    /// slice `&[u8]` (ADR 0191): the slice of all of it, made at the call.
    /// Only ever a call argument.
    WholeSlice(Box<TExpr>),
    /// `&place` / `&mut place` — create a reference to a place.
    Ref {
        mutable: bool,
        place: TPlace,
    },
    /// `expr as T` — an explicit integer conversion (ADR 0029). The destination
    /// type is this expression's `ty`; `expr` carries the (integer) source type.
    /// Value-preserving, or traps when the value is out of the destination range.
    Cast {
        expr: Box<TExpr>,
    },
    /// Move a move-only value out of a place (by-value consumption).
    Move(TPlace),
    /// `seq_new()` — a new empty owning sequence (type from context).
    SeqNew,
    /// `len(seq)` — the sequence's length.
    SeqLen {
        seq: TPlace,
    },
    /// `push(seq, value)` — append; may grow/relocate the backing.
    SeqPush {
        seq: TPlace,
        value: Box<TExpr>,
    },
    /// `seq[index]` — bounds-checked element read (copy). With `fields`, a
    /// copyable field of a struct element, `seq[index].a.b` (ADR 0219): the
    /// field indices from the element inward, empty for the whole element.
    SeqGet {
        seq: TPlace,
        index: Box<TExpr>,
        fields: FieldPath,
    },
    /// `pop(seq)` — remove and move out the LAST element, yielding `Option<T>`
    /// (`Some(last)` or `None` if empty); shrinks the sequence (ADR 0040). The
    /// variant indices are of the `Option<T>` instance this expression's `ty`.
    SeqPop {
        seq: TPlace,
        some_variant: u32,
        none_variant: u32,
    },
    /// `seq[index] = value` — bounds-checked element write. With `fields`,
    /// `seq[index].a.b = value` writes one copyable field (ADR 0219).
    SeqSet {
        seq: TPlace,
        index: Box<TExpr>,
        fields: FieldPath,
        value: Box<TExpr>,
    },
    /// `swap(seq, a, b)` — exchange two elements in place, both indices
    /// bounds-checked first (ADR 0176). Nothing is moved out or dropped.
    SeqSwap {
        seq: TPlace,
        a: Box<TExpr>,
        b: Box<TExpr>,
    },
    /// `base[start:end]` — a read-only byte slice over `[start, end)` (ADR 0037).
    /// `base` is the sliced buffer place; forming the slice borrows it shared.
    Slice {
        base: TPlace,
        start: Box<TExpr>,
        end: Box<TExpr>,
    },
    /// `&seq[index]` / `&mut seq[index]` — a reference to a sequence element
    /// (ADR 0039). Borrows the sequence (of the given mutability).
    SeqElemRef {
        seq: TPlace,
        index: Box<TExpr>,
        mutable: bool,
    },
    /// `len(slice)` — a byte slice's length.
    SliceLen {
        slice: Box<TExpr>,
    },
    /// `slice[index]` — a byte slice's bounds-checked element read (copy).
    SliceGet {
        slice: Box<TExpr>,
        index: Box<TExpr>,
    },
    /// A string literal's bytes, materialized into an owning `str` (ADR 0015).
    StrLit(Vec<u8>),
    /// `is_utf8(&bytes) -> bool` — non-trapping UTF-8 validation (ADR 0015).
    /// Reads the byte buffer without consuming it.
    Utf8Valid {
        bytes: TPlace,
    },
    /// `to_str(bytes) -> str` — validate-or-trap conversion. **Moves** the byte
    /// buffer (zero-copy; same storage), traps on invalid UTF-8.
    ToStr {
        value: TPlace,
    },
    /// `to_bytes(str) -> bytes` — **moves** a string to its bytes (always valid;
    /// zero-copy).
    ToBytes {
        value: TPlace,
    },
    /// `file_adopt(fd) -> File` (ADR 0028): wrap a descriptor value into an
    /// owning file handle (identity at runtime; the handle now owns the close).
    FileAdopt(Box<TExpr>),
    /// `file_release(File) -> i32` (ADR 0028): consume a handle (by move) and
    /// yield its descriptor without closing it.
    FileRelease(TPlace),
    /// Construct an enum variant (ADR 0018): `enum_name` qualified, `variant`
    /// by index, with evaluated payload fields.
    MakeEnum {
        enum_name: String,
        variant: u32,
        fields: Vec<TExpr>,
    },
    /// `operand?` — error propagation on `std::Result` or `std::Option` (ADR
    /// 0020/0021). Evaluates `operand` once; on the success variant the value is
    /// its payload (this expression's `ty`); on the early variant the enclosing
    /// function returns `ret_enum::<early>(payload?)` early.
    Try {
        operand: Box<TExpr>,
        /// Operand's success variant index (`Ok` / `Some`).
        ok_variant: u32,
        /// Operand's early-return variant index (`Err` / `None`).
        early_variant: u32,
        /// The enclosing function's return instance and its early variant index.
        ret_enum: String,
        ret_early_variant: u32,
        /// The early variant's payload type: `Some(E)` for `Result::Err`, `None`
        /// for `Option::None` (which carries nothing).
        early_payload: Option<Ty>,
    },
}

/// The root of a place: a local binding, or the dereference of a reference.
#[derive(Clone, Debug)]
pub enum TPlaceRoot {
    Local(u32),
    /// `*reference` — the boxed expression has a reference type.
    Deref(Box<TExpr>),
}

/// A typed lvalue: a root (binding or deref) plus field/index projections.
#[derive(Clone, Debug)]
pub struct TPlace {
    pub root: TPlaceRoot,
    pub proj: Vec<TProj>,
    /// The type of the place after applying all projections.
    pub ty: Ty,
}

#[derive(Clone, Debug)]
pub enum TProj {
    /// Field projection by declaration index.
    Field(u32),
    /// Array index; `len` is the array length, used for the bounds check.
    Index { index: Box<TExpr>, len: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallTarget {
    Func(String),
    /// A foreign `extern "C"` function (ADR 0024): the payload is the raw C link
    /// symbol, called directly (no name mangling) and never executed by the
    /// reference interpreter.
    Foreign(String),
    PrintI32,
    PrintI64,
    PrintU8,
    /// `print` of an `f64` (ADR 0195): its shortest round-trip form.
    PrintF64,
    /// `std`-internal (ADR 0196): an `f64`'s `print` text as a `[u8; 32]`,
    /// the length in byte 31.
    F64Text,
    /// `std`-internal (ADR 0196): the nearest `f64` to a byte slice that
    /// `std::parse_f64` has already validated as a decimal number.
    F64ParseText,
    /// `std`-internal (ADR 0196): `x` with exactly `d` decimals (0..=17) as
    /// a `[u8; 336]`, the length big-endian in bytes 334..336; traps on
    /// another `d`.
    F64FixedText,
    /// `std`-internal (ADR 0197): the correctly rounded square root of an
    /// `f64` (IEEE 754 `squareRoot`; NaN for a negative operand, `-0.0` for
    /// `-0.0`).
    F64Sqrt,
    /// `print` of a `bool`: `true` or `false`, then a newline (ADR 0185).
    PrintBool,
    /// `print` of text (ADR 0177): its bytes, then a newline. The argument is
    /// a borrowed `str`/`bytes` (`&s`), a byte slice, or an owning string
    /// literal temporary, which the print consumes and drops.
    PrintText,
}

/// The field path of a sequence element access (ADR 0219): field indices from
/// the element inward, `None` for the whole element. Pointer-sized, so it does
/// not enlarge `TExprKind`, which every recursive checker frame holds several
/// of (the 8 MiB nesting test).
pub type FieldPath = Option<Box<Vec<u32>>>;

/// A `FieldPath` from field indices: `None` when there are none.
pub fn field_path(fields: Vec<u32>) -> FieldPath {
    if fields.is_empty() {
        None
    } else {
        Some(Box::new(fields))
    }
}

/// The field indices of a `FieldPath`, empty for the whole element.
pub fn field_slice(path: &FieldPath) -> &[u32] {
    path.as_deref().map_or(&[], |v| v.as_slice())
}
