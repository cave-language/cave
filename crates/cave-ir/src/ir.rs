//! Cave's typed control-flow-graph IR (the first intermediate representation
//! below the typed AST).
//!
//! # Shape
//!
//! A [`Function`] is a list of [`BasicBlock`]s. Each block is a straight-line
//! sequence of [`Instr`]s ending in exactly one [`Terminator`]. The IR uses a
//! hybrid value model:
//!
//! * **Slots** ([`SlotId`]) are mutable storage locations — one per binding
//!   (parameters and `let`/`var`). They are read and written through a
//!   [`Place`]: a slot plus a path of field/index [`Proj`]ections. A place with
//!   no projections is the whole slot.
//! * **Values** ([`ValueId`]) are single-assignment temporaries. By
//!   construction a value is used only within the block that defines it;
//!   cross-block data flows through slots. Values may be aggregate-typed
//!   (structs/arrays are copied by value).
//!
//! Every [`Instr`] and [`Terminator`] carries a source [`Span`]. Each slot
//! carries `StorageLive`/`StorageDead` markers and a [`Placement`] annotation
//! (axis 3 of the memory model; see ADR 0004) — storage decisions live in
//! annotations the backend reads, not in the control flow.

use cave_diagnostics::Span;
use cave_sema::tast::{BinaryOp, CallTarget, TForeign, UnaryOp};
use cave_sema::ty::{EnumTable, StructTable, Ty};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ValueId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SlotId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct BlockId(pub u32);

#[derive(Clone, Copy, Debug)]
pub enum ConstVal {
    Int(i128),
    /// An `f64` constant (ADR 0195), as its bits.
    Float(u64),
    Bool(bool),
}

/// Physical storage placement for a slot — axis 3 of the memory model. In M2
/// the lowering leaves this `Unresolved` and the backend treats slots as
/// native-stack; a placement pass (M4) refines it from ownership facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    Unresolved,
    NativeStack,
}

/// A projection step on a place.
#[derive(Clone, Debug)]
pub enum Proj {
    /// Struct field, by declaration index.
    Field(u32),
    /// Array element at a (block-local) index value. `len` is the array length,
    /// retained for bounds checking and documentation.
    Index { index: ValueId, len: u32 },
}

/// The root of a place: a storage slot, or the dereference of a reference value.
#[derive(Clone, Debug)]
pub enum PlaceRoot {
    Slot(SlotId),
    /// `*ref` — the value holds a reference.
    Deref(ValueId),
}

/// A place: a root (slot or deref) followed by field/index projections.
#[derive(Clone, Debug)]
pub struct Place {
    pub root: PlaceRoot,
    pub proj: Vec<Proj>,
}

impl Place {
    pub fn slot(base: SlotId) -> Place {
        Place {
            root: PlaceRoot::Slot(base),
            proj: Vec::new(),
        }
    }
}

/// The kind of a borrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BorrowKind {
    Shared,
    Mut,
}

#[derive(Clone, Debug)]
pub struct Instr {
    pub kind: InstrKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum InstrKind {
    StorageLive(SlotId),
    StorageDead(SlotId),
    Const {
        dst: ValueId,
        val: ConstVal,
    },
    /// `dst = load place` — copies the (possibly aggregate) value at `place`.
    Load {
        dst: ValueId,
        place: Place,
    },
    /// `store place, src` — copies `src` into `place`.
    Store {
        place: Place,
        src: ValueId,
    },
    Unary {
        dst: ValueId,
        op: UnaryOp,
        src: ValueId,
    },
    /// Arithmetic/comparison/equality only; `&&`/`||` are lowered to control
    /// flow and never appear here.
    Binary {
        dst: ValueId,
        op: BinaryOp,
        lhs: ValueId,
        rhs: ValueId,
    },
    Call {
        dst: Option<ValueId>,
        target: CallTarget,
        args: Vec<ValueId>,
    },
    /// Build a struct value from its fields, in declaration order.
    MakeStruct {
        dst: ValueId,
        struct_name: String,
        fields: Vec<ValueId>,
    },
    /// Build an array value from its elements.
    MakeArray {
        dst: ValueId,
        elems: Vec<ValueId>,
    },
    /// Build an array value by repeating one element `len` times.
    MakeArrayRepeat {
        dst: ValueId,
        elem: ValueId,
        len: u32,
    },
    /// Trap unless `0 <= index < len`. Emitted before each indexed access.
    BoundsCheck {
        index: ValueId,
        len: u32,
    },
    /// `dst = &place` / `&mut place` — create a reference to a place. `dst` has
    /// a reference type; the borrow checker tracks the loan this creates.
    Borrow {
        dst: ValueId,
        kind: BorrowKind,
        place: Place,
    },
    /// `dst = move place` — move a move-only value out of a whole slot,
    /// transferring ownership. The source becomes uninitialized (ADR 0011).
    /// Distinct from `Load`, which is a copy. `place` is always a bare slot
    /// (partial moves are unsupported).
    Move {
        dst: ValueId,
        place: Place,
    },
    /// `drop place` — run the destructor of the value at `place` (a no-op for
    /// drop-free types). Requires the place to be definitely initialized.
    Drop {
        place: Place,
    },
    /// `drop place if flag` (ADR 0181) — a drop flag: run the destructor of
    /// the whole slot `place` only if the `bool` slot `flag` holds `true`.
    /// Inserted by drop elaboration only where ownership of the slot is
    /// conditional; the flag tracks, on every path, whether it is owned.
    DropIf {
        place: Place,
        flag: SlotId,
    },
    /// Declares that an instruction may relocate/invalidate the storage at
    /// `place` (ADR 0013). The borrow checker treats it like a write: no borrow
    /// into `place` may be live across it.
    MayInvalidate {
        place: Place,
    },
    /// `dst = seq_new()` — a new empty owning sequence.
    SeqNew {
        dst: ValueId,
    },
    /// `push(seq, value)` — append; may grow/relocate (paired with a preceding
    /// `MayInvalidate`). `seq` is a sequence place.
    SeqPush {
        seq: Place,
        value: ValueId,
    },
    /// `dst = len(seq)` — the sequence length (as i32).
    SeqLen {
        dst: ValueId,
        seq: Place,
    },
    /// `dst = seq[index]` — bounds-checked element read (copy). A non-empty
    /// `fields` reads a copyable field of a struct element instead,
    /// `seq[index].a.b` (ADR 0219): field indices from the element inward.
    SeqGet {
        dst: ValueId,
        seq: Place,
        index: ValueId,
        fields: cave_sema::tast::FieldPath,
    },
    /// `dst = pop(seq)` (ADR 0040) — remove and move out the LAST element,
    /// producing `Some(elem)`, or `None` when empty. On a non-empty pop this
    /// shrinks `seq.len` by one and the moved-out element becomes the caller's to
    /// drop (the sequence no longer owns it). `dst` is the `Option<T>` value.
    /// A write to `seq` for the borrow checker (like `SeqPush`): no reference into
    /// the sequence may be live across it.
    SeqPop {
        dst: ValueId,
        seq: Place,
        some_variant: u32,
        none_variant: u32,
    },
    /// `seq[index] = value` — bounds-checked element write. A non-empty
    /// `fields` writes one copyable field, `seq[index].a.b = value` (ADR
    /// 0219): no drop runs, since a copyable field has no destructor.
    SeqSet {
        seq: Place,
        index: ValueId,
        fields: cave_sema::tast::FieldPath,
        value: ValueId,
    },
    /// `swap(seq, a, b)` (ADR 0176) — exchange elements `a` and `b`; both are
    /// bounds-checked before either moves. Ownership stays with the sequence;
    /// nothing is dropped. A write to `seq` for the borrow checker.
    SeqSwap {
        seq: Place,
        a: ValueId,
        b: ValueId,
    },
    /// `dst = seq[start:end]` — form a read-only byte slice over `[start, end)`
    /// (ADR 0037). Traps unless `0 <= start <= end <= len(seq)`. For the borrow
    /// checker this creates a shared loan on `seq` (like a `Borrow`).
    SliceNew {
        dst: ValueId,
        seq: Place,
        start: ValueId,
        end: ValueId,
    },
    /// `dst = &seq[index]` / `&mut seq[index]` — a reference to a sequence element
    /// (ADR 0039). Traps unless `0 <= index < len(seq)`. For the borrow checker
    /// this creates a loan on `seq` (of `kind`), so the sequence cannot grow or be
    /// moved while the element reference is live.
    SeqElemRef {
        dst: ValueId,
        kind: BorrowKind,
        seq: Place,
        index: ValueId,
    },
    /// `dst = src[start:end]` — a narrower read-only byte slice of the slice
    /// value `src` (ADR 0194). Traps unless `0 <= start <= end <= len(src)`.
    /// It views the same buffer, so it carries `src`'s loans and adds none.
    SliceSub {
        dst: ValueId,
        src: ValueId,
        start: ValueId,
        end: ValueId,
    },
    /// `dst = len(slice)` — a byte slice's length (as i32).
    SliceLen {
        dst: ValueId,
        slice: ValueId,
    },
    /// `dst = slice[index]` — a byte slice's bounds-checked element read (copy).
    SliceGet {
        dst: ValueId,
        slice: ValueId,
        index: ValueId,
    },
    /// `dst = is_utf8(bytes)` — non-trapping UTF-8 validation of a byte buffer
    /// (ADR 0015). Reads the buffer; `dst` is a `bool`.
    Utf8Valid {
        dst: ValueId,
        bytes: Place,
    },
    /// Trap unless the byte buffer at `bytes` is valid UTF-8. Emitted before a
    /// `to_str` move so the resulting `str` upholds its invariant.
    Utf8Check {
        bytes: Place,
    },
    /// `dst = "<bytes>"` — materialize an owning `str` from a string literal's
    /// (compile-time validated) bytes (ADR 0015). Currently heap-allocated; a
    /// static-storage path is a documented future optimization.
    ConstStr {
        dst: ValueId,
        bytes: Vec<u8>,
    },
    /// `dst = Enum::variant(fields)` — construct a tagged union value (ADR 0018).
    MakeEnum {
        dst: ValueId,
        enum_name: String,
        variant: u32,
        fields: Vec<ValueId>,
    },
    /// `dst = tag(src)` — read an enum value's variant index as `i32`.
    EnumTag {
        dst: ValueId,
        src: ValueId,
    },
    /// `dst = src.<variant>.<field>` — read a payload field of a known variant
    /// (the match arm has already established `src`'s tag).
    EnumField {
        dst: ValueId,
        src: ValueId,
        variant: u32,
        field: u32,
    },
    /// `dst = src as <to>` (ADR 0029): an explicit integer conversion between
    /// `u8`/`i32`/`i64`. Value-preserving when it fits; **traps** when the source
    /// value is outside the destination range (checked before narrowing). `from`
    /// and `to` are the source and destination integer types (`to == dst`'s type).
    Cast {
        dst: ValueId,
        src: ValueId,
        from: Ty,
        to: Ty,
    },
    /// `dst = adopt(src)` (ADR 0028): reinterpret an `i32` descriptor as an
    /// owning `File` value (identity at runtime; the File now owns the close).
    FileAdopt {
        dst: ValueId,
        src: ValueId,
    },
    /// `dst = into_fd(src)` (ADR 0028): reinterpret a (moved) `File` value as its
    /// `i32` descriptor without closing it. Paired with a preceding `Move` of the
    /// File place so drop elaboration does not also close it.
    FileIntoFd {
        dst: ValueId,
        src: ValueId,
    },
}

#[derive(Clone, Debug)]
pub struct Terminator {
    pub kind: TermKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum TermKind {
    Jump(BlockId),
    Branch {
        cond: ValueId,
        then_blk: BlockId,
        else_blk: BlockId,
    },
    Return(Option<ValueId>),
    Unreachable,
}

#[derive(Clone, Debug)]
pub struct BasicBlock {
    pub instrs: Vec<Instr>,
    pub term: Terminator,
}

#[derive(Clone, Debug)]
pub struct SlotInfo {
    pub ty: Ty,
    pub name: Option<String>,
    pub is_param: bool,
    pub placement: Placement,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub name: String,
    pub is_main: bool,
    pub params: Vec<SlotId>,
    pub ret: Ty,
    pub slots: Vec<SlotInfo>,
    pub value_types: Vec<Ty>,
    pub blocks: Vec<BasicBlock>,
    pub entry: BlockId,
}

impl Function {
    pub fn slot(&self, s: SlotId) -> &SlotInfo {
        &self.slots[s.0 as usize]
    }

    pub fn value_ty(&self, v: ValueId) -> &Ty {
        &self.value_types[v.0 as usize]
    }

    pub fn block(&self, b: BlockId) -> &BasicBlock {
        &self.blocks[b.0 as usize]
    }
}

#[derive(Clone, Debug)]
pub struct Program {
    /// The program's struct definitions, needed to interpret `Ty::Struct` and
    /// to emit aggregate layout in the backend.
    pub structs: StructTable,
    /// Enum (tagged union) definitions (ADR 0018).
    pub enums: EnumTable,
    pub functions: Vec<Function>,
    /// Foreign `extern "C"` declarations (ADR 0024): no CFG body; the backend
    /// emits a prototype and a direct call, and the interpreter refuses them.
    pub externs: Vec<TForeign>,
}
