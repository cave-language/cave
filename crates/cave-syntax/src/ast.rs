//! The Cave abstract syntax tree.
//!
//! The AST is "surface-level": it records what was written, with spans, and
//! defers meaning (types, mutability, name resolution, place validity) to
//! [`cave_sema`](../../cave_sema/index.html). `else if` chains are desugared by
//! the parser into an `else` block containing a single `if` statement.
//!
//! M2.2 adds aggregate syntax: struct declarations and literals, field access,
//! fixed-array types/literals, and indexing. Assignment targets are now
//! arbitrary *place* expressions (`a.b[i].c = ...`); the checker validates that
//! a target is a well-formed, mutable place.

use cave_diagnostics::Span;

/// A type as written in source (`i32`, a struct name, or `[T; N]`). Resolved to
/// a [`cave_sema`] `Ty` by the checker.
#[derive(Clone, Debug)]
pub struct TypeExpr {
    pub kind: TypeExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum TypeExprKind {
    /// A type name: a primitive (`i32`/`i64`/`bool`) or a struct name.
    Name(String),
    /// A module-qualified type `module::Name` (ADR 0017).
    Qualified { module: String, name: String },
    /// An applied generic type `Base<Arg, ...>` (ADR 0019). `base` is a `Name`
    /// or `Qualified`; `args` are the type arguments.
    App {
        base: Box<TypeExpr>,
        args: Vec<TypeExpr>,
    },
    /// A fixed-size array `[elem; len]`.
    Array(Box<TypeExpr>, u64),
    /// An owning dynamic sequence `[elem]`.
    Seq(Box<TypeExpr>),
    /// A reference type `&T` (shared) or `&mut T` (exclusive).
    Ref { mutable: bool, inner: Box<TypeExpr> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
    /// `~x`: bitwise complement of an integer (ADR 0173).
    BitNot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    /// Bitwise and shift operators on integers (ADR 0173).
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

impl BinaryOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Add => "+",
            BinaryOp::Sub => "-",
            BinaryOp::Mul => "*",
            BinaryOp::Div => "/",
            BinaryOp::Rem => "%",
            BinaryOp::Eq => "==",
            BinaryOp::Ne => "!=",
            BinaryOp::Lt => "<",
            BinaryOp::Le => "<=",
            BinaryOp::Gt => ">",
            BinaryOp::Ge => ">=",
            BinaryOp::And => "&&",
            BinaryOp::Or => "||",
            BinaryOp::BitAnd => "&",
            BinaryOp::BitOr => "|",
            BinaryOp::BitXor => "^",
            BinaryOp::Shl => "<<",
            BinaryOp::Shr => ">>",
        }
    }

    /// Integer operators: both operands and the result have one integer
    /// type. Includes the bitwise and shift operators (ADR 0173).
    pub fn is_arithmetic(self) -> bool {
        matches!(
            self,
            BinaryOp::Add
                | BinaryOp::Sub
                | BinaryOp::Mul
                | BinaryOp::Div
                | BinaryOp::Rem
                | BinaryOp::BitAnd
                | BinaryOp::BitOr
                | BinaryOp::BitXor
                | BinaryOp::Shl
                | BinaryOp::Shr
        )
    }

    /// Operators that stop the program on some operands (a zero divisor, a
    /// shift count outside the type's width), so their evaluation order is
    /// observable.
    pub fn may_trap(self) -> bool {
        matches!(
            self,
            BinaryOp::Div | BinaryOp::Rem | BinaryOp::Shl | BinaryOp::Shr
        )
    }

    pub fn is_ordering(self) -> bool {
        matches!(
            self,
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
        )
    }

    pub fn is_equality(self) -> bool {
        matches!(self, BinaryOp::Eq | BinaryOp::Ne)
    }

    pub fn is_logical(self) -> bool {
        matches!(self, BinaryOp::And | BinaryOp::Or)
    }
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    /// Recovery placeholder, constructed only after reporting a syntax error.
    Error,
    Int(i128),
    /// A floating-point literal (ADR 0195), as the bits of its `f64` value.
    Float(u64),
    Bool(bool),
    /// A string literal's decoded UTF-8 bytes; evaluates to an owning `str`.
    Str(Vec<u8>),
    Name(String),
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Call {
        /// `Some(m)` for a qualified call `m::f(...)` (ADR 0017).
        module: Option<String>,
        name: String,
        name_span: Span,
        /// Explicit turbofish type arguments `f::<T, ...>(...)` (ADR 0019);
        /// empty when none were written.
        type_args: Vec<TypeExpr>,
        args: Vec<Expr>,
    },
    /// `Name { field: expr, ... }` or `module::Name { ... }`
    StructLit {
        module: Option<String>,
        name: String,
        name_span: Span,
        fields: Vec<FieldInit>,
    },
    /// `base.field`
    Field {
        base: Box<Expr>,
        field: String,
        field_span: Span,
    },
    /// `base[index]`
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    /// `base[start:end]` — a read-only byte slice over the half-open range
    /// `[start, end)` (ADR 0037).
    Slice {
        base: Box<Expr>,
        start: Box<Expr>,
        end: Box<Expr>,
    },
    /// `[e1, e2, ...]`
    ArrayLit(Vec<Expr>),
    /// `[value; len]`
    ArrayRepeat {
        value: Box<Expr>,
        len: u64,
        len_span: Span,
    },
    /// `&place` or `&mut place`
    Ref {
        mutable: bool,
        place: Box<Expr>,
    },
    /// `*reference`
    Deref(Box<Expr>),
    /// `expr as T` — an explicit integer conversion (ADR 0029). `ty` is the
    /// destination type as written; the checker restricts it to `u8`/`i32`/`i64`.
    Cast {
        expr: Box<Expr>,
        ty: TypeExpr,
    },
    /// `expr?` — error propagation (ADR 0020): unwrap `Ok`, else return `Err`
    /// early. `question_span` points at the `?` for diagnostics.
    Try {
        expr: Box<Expr>,
        question_span: Span,
    },
    /// A path of three or more parts, `a::b::c` (with an optional payload
    /// `(...)`). Never valid: the linker always reports it as one E0100,
    /// noting `use a::b` then `b::c` only when `a::b` is an enum with variant
    /// `c` (ADR 0132). Sema still checks the payload.
    LongPath {
        segs: Vec<String>,
        args: Option<Vec<Expr>>,
    },
    /// A bare qualified reference `module_or_enum::name` (no call/struct-lit
    /// after it). The linker resolves it to an enum variant or reports it.
    Path {
        qualifier: String,
        name: String,
        name_span: Span,
    },
    /// Construct an enum variant (produced by the linker from a `Call`/`Path`
    /// whose qualifier is an enum type): `Shape::Circle(5)`, `Shape::Unit`.
    VariantNew {
        enum_name: String,
        variant: String,
        variant_span: Span,
        args: Vec<Expr>,
    },
}

#[derive(Clone, Debug)]
pub struct FieldInit {
    pub name: String,
    pub name_span: Span,
    pub value: Expr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignOp {
    Assign,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    /// `&= |= ^= <<= >>=` (ADR 0173).
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    Let {
        name: String,
        name_span: Span,
        mutable: bool,
        ty: Option<TypeExpr>,
        init: Expr,
    },
    /// `target <op> value`, where `target` is a place expression.
    Assign {
        target: Expr,
        op: AssignOp,
        value: Expr,
    },
    Return {
        value: Option<Expr>,
    },
    /// `break`: leave the innermost enclosing `while` (ADR 0171).
    Break,
    /// `continue`: go to the next test of the innermost `while` (ADR 0171).
    Continue,
    If {
        cond: Expr,
        then_block: Block,
        else_block: Option<Block>,
    },
    While {
        cond: Expr,
        body: Block,
    },
    /// `for name in start..end { body }` (ADR 0178). `end` is `None` when the
    /// header was not a range (already reported); the body is still checked.
    /// With `each`, the header is `for name in seq` (ADR 0186): `start` is
    /// the sequence (`xs`, `&xs` or `&mut xs`) and `end` is `None`.
    For {
        name: String,
        name_span: Span,
        start: Expr,
        /// Boxed, so a `for` statement is no larger than the others: every
        /// recursive frame that holds a statement pays for its largest kind.
        end: Option<Box<Expr>>,
        body: Block,
        each: bool,
    },
    /// `match subject { Variant(binders) => <block> ... }` (ADR 0018).
    Match {
        subject: Expr,
        arms: Vec<MatchArm>,
        span: Span,
    },
    Expr(Expr),
    Block(Block),
}

/// One arm of a `match`: a variant name, positional payload binders, a block.
#[derive(Clone, Debug)]
pub struct MatchArm {
    pub variant: String,
    pub variant_span: Span,
    pub binders: Vec<(String, Span)>,
    pub body: Block,
    /// The parser recovered from a nested pattern in this arm and emptied its
    /// body, so the checker must not report what the empty body implies,
    /// such as a missing return (E0306).
    pub recovered: bool,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub name_span: Span,
    pub ty: TypeExpr,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub is_pub: bool,
    pub name: String,
    pub name_span: Span,
    /// Generic type parameters `fn f<T, U>(...)` (ADR 0019); empty for a
    /// non-generic function.
    pub type_params: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub body: Block,
    pub span: Span,
}

/// An `extern "C" fn name(params) -> ret` declaration (ADR 0024): a foreign
/// function with no Cave body, linked and called across the C FFI boundary.
/// `abi` is the raw ABI string (only `"C"` is supported). `name` is both the
/// Cave-visible name and, in this slice, the raw C link symbol.
#[derive(Clone, Debug)]
pub struct ExternFn {
    pub is_pub: bool,
    pub abi: String,
    pub abi_span: Span,
    /// The Cave-visible name. The loader/linker qualifies it with the defining
    /// module (`fs::close`) for resolution and type identity.
    pub name: String,
    pub name_span: Span,
    /// The raw C link symbol. By default the originally-declared (unqualified)
    /// name, but an optional `= "symbol"` link-name clause (ADR 0026) overrides
    /// it, decoupling the link symbol from the Cave-visible `name` (e.g. a Cave
    /// `read` binding linking to a header-checked shim `cave_fs_read`). The
    /// linker qualifies `name` but leaves this untouched, so the foreign call
    /// targets the real C symbol regardless of which Cave module declared it.
    pub symbol: String,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct FieldDecl {
    pub name: String,
    pub name_span: Span,
    pub ty: TypeExpr,
}

#[derive(Clone, Debug)]
pub struct StructDecl {
    pub is_pub: bool,
    pub name: String,
    pub name_span: Span,
    /// Generic type parameters (ADR 0182); empty for a non-generic struct.
    pub type_params: Vec<GenericParam>,
    pub fields: Vec<FieldDecl>,
    pub span: Span,
}

#[derive(Clone, Debug, Default)]
pub struct Module {
    /// The module's name (file stem), set by the loader; `""` before loading.
    pub name: String,
    pub uses: Vec<UseDecl>,
    pub structs: Vec<StructDecl>,
    pub enums: Vec<EnumDecl>,
    pub functions: Vec<Function>,
    pub externs: Vec<ExternFn>,
    /// `fn`/`struct`/`enum`/`extern` items whose declaration failed to parse
    /// after the name. The parse error is already reported, so their uses are
    /// not reported again as undefined (a cascade); visibility and import
    /// collisions are still checked.
    pub failed_items: Vec<FailedItem>,
    /// Bare names in value position (`let f = add`) that name a function in
    /// scope there: the name's span and the function's linked name. Set by
    /// the linker, which knows the scope; a local of that name still wins.
    pub bare_fn_values: Vec<(Span, String)>,
}

/// An item whose declaration failed to parse (see `Module::failed_items`).
#[derive(Clone, Debug)]
pub struct FailedItem {
    pub name: String,
    pub is_pub: bool,
    pub kind: FailedKind,
    /// The span of the item's name.
    pub name_span: Span,
    /// True when the declaration itself failed to parse, so the item is in
    /// no other list of the module; false when it parsed and only its body
    /// reported an error (it is then also in `functions`, etc.).
    pub decl_failed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailedKind {
    /// A `fn` or an `extern "C" fn`.
    Func,
    Struct,
    Enum,
}

/// A generic type parameter declaration (`T` in `enum Option<T>`), ADR 0019.
#[derive(Clone, Debug)]
pub struct GenericParam {
    pub name: String,
    pub span: Span,
}

/// `enum Name { V, V(T), V(T, U), ... }` — a tagged union (ADR 0018),
/// optionally generic `enum Name<T, ...>` (ADR 0019).
#[derive(Clone, Debug)]
pub struct EnumDecl {
    pub is_pub: bool,
    pub name: String,
    pub name_span: Span,
    /// Generic type parameters; empty for a non-generic enum.
    pub type_params: Vec<GenericParam>,
    pub variants: Vec<VariantDecl>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct VariantDecl {
    pub name: String,
    pub name_span: Span,
    /// Positional payload field types (empty for a no-payload variant).
    pub fields: Vec<TypeExpr>,
}

/// `use <module>::<item>` — import an exported name into this module (ADR 0017).
#[derive(Clone, Debug)]
pub struct UseDecl {
    pub module: String,
    pub item: String,
    pub span: Span,
}
