//! A reference interpreter over the typed IR — an executable semantic model of
//! the supported Cave subset.
//!
//! It exists for **differential testing**: running a program through this
//! interpreter and through the compiled C backend (and, later, Cranelift/LLVM)
//! must agree on printed output and exit status. It reuses the same typed IR as
//! the backends, so it does not duplicate or weaken the language semantics; it
//! implements exactly the defined behavior (ADR 0002): wrapping two's-complement
//! arithmetic, trapping division-by-zero and out-of-bounds indexing (exit 134),
//! value-copy aggregates, and references as pointers into the store.
//!
//! It is intentionally simple and not performance-oriented. A fuel counter
//! bounds execution so a nonterminating program cannot hang a test.

use crate::ir::*;
use cave_sema::tast::{BinaryOp, CallTarget, UnaryOp};
use cave_sema::ty::Ty;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The result of running a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecResult {
    pub output: String,
    pub exit: i32,
    /// The message of the trap that ended the run, if any (e.g. a foreign call
    /// the reference interpreter cannot execute, ADR 0024). `None` on a normal
    /// exit; the exit status is still `134` for a trap.
    pub trap: Option<String>,
}

#[derive(Clone, Debug)]
enum Value {
    I32(i32),
    I64(i64),
    U8(u8),
    /// An `f64` (ADR 0195).
    F64(f64),
    Bool(bool),
    /// Struct fields in order, or array elements.
    Agg(Vec<Value>),
    /// An owning dynamic sequence's elements (ADR 0013). Placement-agnostic:
    /// the interpreter models the logical contents, not the backing storage.
    Seq(Vec<Value>),
    /// A tagged union value (ADR 0018): variant index and payload fields.
    Enum(u32, Vec<Value>),
    Ref(RefVal),
    /// A read-only byte slice (ADR 0037), modeled as a snapshot of the byte
    /// range. The borrow checker forbids mutating the owner while a slice is
    /// live, so a snapshot is behaviorally identical to a live view here.
    /// Shared (`Rc`), so copying a slice value (each `Load` of a slice local
    /// before `s[i]` or `len(s)`) is O(1), not a copy of its bytes (review V).
    Slice(Rc<[u8]>),
    /// A slot's value before its first store (never read in well-formed IR).
    Uninit,
}

/// A reference: a shared, mutable handle to a storage cell plus a projection
/// path into it. The `Rc` keeps the referent alive (Cave guarantees it outlives
/// the reference), so the interpreter needs no separate lifetime bookkeeping.
#[derive(Clone, Debug)]
struct RefVal {
    cell: Rc<RefCell<Value>>,
    path: Vec<Step>,
}

#[derive(Clone, Debug)]
enum Step {
    Field(usize),
    Index(usize),
}

/// A runtime trap (defined, observable behavior): message and exit status 134.
struct Trap(String);

/// Run `main` and capture its printed output and exit status.
pub fn run_program(program: &Program) -> ExecResult {
    let funcs: HashMap<&str, &Function> = program
        .functions
        .iter()
        .map(|f| (f.name.as_str(), f))
        .collect();
    let Some(main) = program.functions.iter().find(|f| f.is_main) else {
        return ExecResult {
            output: String::new(),
            exit: 2,
            trap: None,
        };
    };
    let mut out = String::new();
    let mut fuel: u64 = 50_000_000;
    match exec_fn(main, Vec::new(), &funcs, &mut out, &mut fuel) {
        Ok(Some(Value::I32(v))) => ExecResult {
            output: out,
            exit: v,
            trap: None,
        },
        Ok(_) => ExecResult {
            output: out,
            exit: 0,
            trap: None,
        },
        Err(Trap(msg)) => ExecResult {
            output: out,
            exit: 134,
            trap: Some(msg),
        },
    }
}

fn exec_fn(
    f: &Function,
    args: Vec<Value>,
    funcs: &HashMap<&str, &Function>,
    out: &mut String,
    fuel: &mut u64,
) -> Result<Option<Value>, Trap> {
    // Each slot is a mutable cell. Parameters hold the passed arguments.
    let slots: Vec<Rc<RefCell<Value>>> = f
        .slots
        .iter()
        .map(|_| Rc::new(RefCell::new(Value::Uninit)))
        .collect();
    for (param_slot, arg) in f.params.iter().zip(args.into_iter()) {
        *slots[param_slot.0 as usize].borrow_mut() = arg;
    }
    let mut temps: Vec<Option<Value>> = vec![None; f.value_types.len()];

    let mut block = f.entry.0 as usize;
    loop {
        let bb = &f.blocks[block];
        for instr in &bb.instrs {
            *fuel = fuel
                .checked_sub(1)
                .ok_or_else(|| Trap("fuel exhausted".into()))?;
            exec_instr(f, &instr.kind, &slots, &mut temps, funcs, out, fuel)?;
        }
        match &bb.term.kind {
            TermKind::Jump(b) => block = b.0 as usize,
            TermKind::Branch {
                cond,
                then_blk,
                else_blk,
            } => {
                let c = matches!(temp(&temps, *cond)?, Value::Bool(true));
                block = if c {
                    then_blk.0 as usize
                } else {
                    else_blk.0 as usize
                };
            }
            TermKind::Return(Some(v)) => return Ok(Some(temp(&temps, *v)?)),
            TermKind::Return(None) => return Ok(None),
            TermKind::Unreachable => return Err(Trap("reached unreachable IR".into())),
        }
    }
}

/// Execute one instruction. Returns `Some(Flow)` only for a control transfer
/// (none of the current instructions transfer, but the signature leaves room).
#[allow(clippy::too_many_arguments)]
fn exec_instr(
    f: &Function,
    kind: &InstrKind,
    slots: &[Rc<RefCell<Value>>],
    temps: &mut [Option<Value>],
    funcs: &HashMap<&str, &Function>,
    out: &mut String,
    fuel: &mut u64,
) -> Result<(), Trap> {
    match kind {
        InstrKind::StorageLive(_) | InstrKind::StorageDead(_) => {}
        InstrKind::Const { dst, val } => {
            let v = match val {
                ConstVal::Int(n) => match f.value_ty(*dst) {
                    cave_sema::ty::Ty::I64 => Value::I64(*n as i64),
                    cave_sema::ty::Ty::U8 => Value::U8(*n as u8),
                    _ => Value::I32(*n as i32),
                },
                ConstVal::Float(bits) => Value::F64(f64::from_bits(*bits)),
                ConstVal::Bool(b) => Value::Bool(*b),
            };
            set(temps, *dst, v);
        }
        InstrKind::Load { dst, place } => {
            let v = read_place(place, slots, temps)?;
            set(temps, *dst, v);
        }
        InstrKind::Store { place, src } => {
            let v = temp(temps, *src)?;
            write_place(place, slots, temps, v)?;
        }
        InstrKind::Unary { dst, op, src } => {
            let v = eval_unary(*op, temp(temps, *src)?);
            set(temps, *dst, v);
        }
        InstrKind::Binary { dst, op, lhs, rhs } => {
            let v = eval_binary(*op, temp(temps, *lhs)?, temp(temps, *rhs)?)?;
            set(temps, *dst, v);
        }
        InstrKind::Cast { dst, src, to, .. } => {
            let v = eval_cast(temp(temps, *src)?, to)?;
            set(temps, *dst, v);
        }
        InstrKind::Call { dst, target, args } => {
            let argv: Result<Vec<Value>, Trap> = args.iter().map(|a| temp(temps, *a)).collect();
            let argv = argv?;
            match target {
                CallTarget::PrintI32 => {
                    if let Some(Value::I32(n)) = argv.first() {
                        out.push_str(&format!("{n}\n"));
                    }
                }
                CallTarget::PrintI64 => {
                    if let Some(Value::I64(n)) = argv.first() {
                        out.push_str(&format!("{n}\n"));
                    }
                }
                CallTarget::PrintF64 => {
                    if let Some(Value::F64(x)) = argv.first() {
                        out.push_str(&fmt_f64(*x));
                        out.push('\n');
                    }
                }
                CallTarget::F64Text => {
                    let Some(Value::F64(x)) = argv.first() else {
                        return Err(Trap("f64_text of a non-f64".into()));
                    };
                    let text = fmt_f64(*x).into_bytes();
                    let mut cells = vec![Value::U8(0); 32];
                    for (c, b) in cells.iter_mut().zip(&text) {
                        *c = Value::U8(*b);
                    }
                    cells[31] = Value::U8(text.len() as u8);
                    if let Some(d) = dst {
                        set(temps, *d, Value::Agg(cells));
                    }
                }
                CallTarget::F64FixedText => {
                    let (Some(Value::F64(x)), Some(Value::I32(d))) = (argv.first(), argv.get(1))
                    else {
                        return Err(Trap("f64_fixed_text operands".into()));
                    };
                    let text = fmt_f64_fixed(*x, *d)?.into_bytes();
                    let mut cells = vec![Value::U8(0); 336];
                    for (c, b) in cells.iter_mut().zip(&text) {
                        *c = Value::U8(*b);
                    }
                    cells[334] = Value::U8((text.len() >> 8) as u8);
                    cells[335] = Value::U8(text.len() as u8);
                    if let Some(dd) = dst {
                        set(temps, *dd, Value::Agg(cells));
                    }
                }
                CallTarget::F64Sqrt => {
                    let Some(Value::F64(x)) = argv.first() else {
                        return Err(Trap("f64_sqrt of a non-f64".into()));
                    };
                    if let Some(d) = dst {
                        set(temps, *d, Value::F64(x.sqrt()));
                    }
                }
                CallTarget::F64ParseText => {
                    let Some(Value::Slice(b)) = argv.first() else {
                        return Err(Trap("f64_parse_text of a non-slice".into()));
                    };
                    // `std::parse_f64` validated the grammar, which both
                    // Rust and C read with correct rounding.
                    let v = std::str::from_utf8(b)
                        .ok()
                        .and_then(|s| s.parse::<f64>().ok())
                        .unwrap_or(f64::NAN);
                    if let Some(d) = dst {
                        set(temps, *d, Value::F64(v));
                    }
                }
                CallTarget::PrintU8 => {
                    if let Some(Value::U8(n)) = argv.first() {
                        out.push_str(&format!("{n}\n"));
                    }
                }
                CallTarget::PrintBool => {
                    if let Some(Value::Bool(b)) = argv.first() {
                        out.push_str(if *b { "true\n" } else { "false\n" });
                    }
                }
                CallTarget::PrintText => {
                    let v = match argv.first() {
                        Some(Value::Ref(r)) => nav_read(&r.cell.borrow(), &r.path),
                        Some(v) => v.clone(),
                        None => return Err(Trap("print without an argument".into())),
                    };
                    let bytes: Vec<u8> = match v {
                        Value::Slice(b) => b.to_vec(),
                        Value::Seq(xs) => xs
                            .iter()
                            .map(|x| match x {
                                Value::U8(b) => Ok(*b),
                                _ => Err(Trap("print of non-byte text".into())),
                            })
                            .collect::<Result<_, _>>()?,
                        _ => return Err(Trap("print of non-text".into())),
                    };
                    // The captured output is a `String`: bytes that are not
                    // UTF-8 are replaced (the C backend writes them as is).
                    out.push_str(&String::from_utf8_lossy(&bytes));
                    out.push('\n');
                }
                CallTarget::Func(name) => {
                    let callee = funcs
                        .get(name.as_str())
                        .ok_or_else(|| Trap(format!("call to unknown function {name}")))?;
                    let ret = exec_fn(callee, argv, funcs, out, fuel)?;
                    if let (Some(d), Some(r)) = (dst, ret) {
                        set(temps, *d, r);
                    }
                }
                CallTarget::Foreign(symbol) => {
                    // The reference interpreter is the semantic oracle; it has no
                    // FFI and cannot execute foreign code (ADR 0024). Refuse
                    // clearly rather than silently producing a wrong result.
                    return Err(Trap(format!(
                        "cannot call foreign function `{symbol}` in the reference interpreter \
                         (no FFI); run the native build to call across the C boundary"
                    )));
                }
            }
        }
        InstrKind::MakeStruct { dst, fields, .. } => {
            let vs: Result<Vec<Value>, Trap> = fields.iter().map(|v| temp(temps, *v)).collect();
            set(temps, *dst, Value::Agg(vs?));
        }
        InstrKind::MakeArray { dst, elems } => {
            let vs: Result<Vec<Value>, Trap> = elems.iter().map(|v| temp(temps, *v)).collect();
            set(temps, *dst, Value::Agg(vs?));
        }
        InstrKind::MakeArrayRepeat { dst, elem, len } => {
            let e = temp(temps, *elem)?;
            set(temps, *dst, Value::Agg(vec![e; *len as usize]));
        }
        InstrKind::BoundsCheck { index, len } => {
            let i = as_i128(&temp(temps, *index)?);
            if i < 0 || i >= *len as i128 {
                return Err(Trap("array index out of bounds".into()));
            }
        }
        InstrKind::Borrow { dst, place, .. } => {
            let r = make_ref(place, slots, temps)?;
            set(temps, *dst, Value::Ref(r));
        }
        InstrKind::SeqElemRef {
            dst, seq, index, ..
        } => {
            let i = as_i128(&temp(temps, *index)?);
            let len = with_place(seq, slots, temps, |v| match v {
                Value::Seq(xs) => Ok(xs.len() as i128),
                _ => Err(Trap("element reference of a non-sequence".into())),
            })?;
            if i < 0 || i >= len {
                return Err(Trap("sequence index out of bounds".into()));
            }
            let (cell, mut path) = resolve(seq, slots, temps)?;
            path.push(Step::Index(i as usize));
            set(temps, *dst, Value::Ref(RefVal { cell, path }));
        }
        InstrKind::Move { dst, place } => {
            // Semantically a move; the representation read is the same as a copy
            // (the init/move checker guarantees the source is not used again).
            let v = read_place(place, slots, temps)?;
            if let PlaceRoot::Slot(s) = &place.root {
                *slots[s.0 as usize].borrow_mut() = Value::Uninit;
            }
            set(temps, *dst, v);
        }
        InstrKind::Drop { place } => {
            // Releasing the logical value is enough in the interpreter; the
            // init/move checker guarantees each value is dropped at most once.
            let _ = place;
        }
        InstrKind::DropIf { place, flag } => {
            // As `Drop`: releasing is not observable here (ADR 0181).
            let _ = (place, flag);
        }
        InstrKind::MayInvalidate { .. } => {
            // A static effect only; no runtime behavior.
        }
        InstrKind::SeqNew { dst } => {
            set(temps, *dst, Value::Seq(Vec::new()));
        }
        InstrKind::SeqPush { seq, value } => {
            let v = temp(temps, *value)?;
            let (cell, steps) = resolve(seq, slots, temps)?;
            let mut cv = cell.borrow_mut();
            match nav_mut(&mut cv, &steps) {
                Value::Seq(xs) => xs.push(v),
                _ => return Err(Trap("push on non-sequence".into())),
            }
        }
        InstrKind::SeqLen { dst, seq } => {
            let n = with_place(seq, slots, temps, |v| match v {
                Value::Seq(xs) => checked_len(xs.len()),
                _ => Err(Trap("len on non-sequence".into())),
            })?;
            set(temps, *dst, Value::I32(n));
        }
        InstrKind::SeqPop {
            dst,
            seq,
            some_variant,
            none_variant,
        } => {
            // Remove and move out the last element (ADR 0040): `Some(last)`, or
            // `None` if empty. Shrinking `xs` transfers ownership of the popped
            // value into the Option, so the sequence no longer drops it.
            let (cell, steps) = resolve(seq, slots, temps)?;
            let mut cv = cell.borrow_mut();
            let popped = match nav_mut(&mut cv, &steps) {
                Value::Seq(xs) => xs.pop(),
                _ => return Err(Trap("pop on non-sequence".into())),
            };
            let v = match popped {
                Some(x) => Value::Enum(*some_variant, vec![x]),
                None => Value::Enum(*none_variant, Vec::new()),
            };
            set(temps, *dst, v);
        }
        InstrKind::SeqGet {
            dst,
            seq,
            index,
            fields,
        } => {
            let i = as_i128(&temp(temps, *index)?);
            let path: Vec<Step> = cave_sema::tast::field_slice(fields)
                .iter()
                .map(|f| Step::Field(*f as usize))
                .collect();
            let elem = with_place(seq, slots, temps, |v| match v {
                Value::Seq(xs) => {
                    if i < 0 || i as usize >= xs.len() {
                        return Err(Trap("sequence index out of bounds".into()));
                    }
                    Ok(nav_read(&xs[i as usize], &path))
                }
                _ => Err(Trap("index of non-sequence".into())),
            })?;
            set(temps, *dst, elem);
        }
        InstrKind::SeqSet {
            seq,
            index,
            fields,
            value,
        } => {
            let i = as_i128(&temp(temps, *index)?);
            let v = temp(temps, *value)?;
            let path: Vec<Step> = cave_sema::tast::field_slice(fields)
                .iter()
                .map(|f| Step::Field(*f as usize))
                .collect();
            let (cell, steps) = resolve(seq, slots, temps)?;
            let mut cv = cell.borrow_mut();
            match nav_mut(&mut cv, &steps) {
                Value::Seq(xs) => {
                    if i < 0 || i as usize >= xs.len() {
                        return Err(Trap("sequence index out of bounds".into()));
                    }
                    nav_write(&mut xs[i as usize], &path, v);
                }
                _ => return Err(Trap("index-assign of non-sequence".into())),
            }
        }
        InstrKind::SeqSwap { seq, a, b } => {
            let a = as_i128(&temp(temps, *a)?);
            let b = as_i128(&temp(temps, *b)?);
            let (cell, steps) = resolve(seq, slots, temps)?;
            let mut cv = cell.borrow_mut();
            match nav_mut(&mut cv, &steps) {
                Value::Seq(xs) => {
                    for i in [a, b] {
                        if i < 0 || i as usize >= xs.len() {
                            return Err(Trap("sequence index out of bounds".into()));
                        }
                    }
                    xs.swap(a as usize, b as usize);
                }
                _ => return Err(Trap("swap of non-sequence".into())),
            }
        }
        InstrKind::SliceNew {
            dst,
            seq,
            start,
            end,
        } => {
            let s = as_i128(&temp(temps, *start)?);
            let e = as_i128(&temp(temps, *end)?);
            let out = with_place(seq, slots, temps, |v| {
                let Value::Seq(bytes) = v else {
                    return Err(Trap("slice of non-sequence".into()));
                };
                let n = bytes.len() as i128;
                // Half-open, checked: 0 <= start <= end <= len (ADR 0037).
                if s < 0 || e < s || e > n {
                    return Err(Trap("slice range out of bounds".into()));
                }
                let mut out: Vec<u8> = Vec::with_capacity((e - s) as usize);
                for v in &bytes[s as usize..e as usize] {
                    match v {
                        Value::U8(b) => out.push(*b),
                        _ => return Err(Trap("slice of a non-byte buffer".into())),
                    }
                }
                Ok(out)
            })?;
            set(temps, *dst, Value::Slice(out.into()));
        }
        InstrKind::SliceSub {
            dst,
            src,
            start,
            end,
        } => {
            let s = as_i128(&temp(temps, *start)?);
            let e = as_i128(&temp(temps, *end)?);
            let sub = match temp_ref(temps, *src)? {
                Value::Slice(b) => {
                    // Half-open, checked: 0 <= start <= end <= len (ADR 0194).
                    if s < 0 || e < s || e > b.len() as i128 {
                        return Err(Trap("slice range out of bounds".into()));
                    }
                    Rc::from(&b[s as usize..e as usize])
                }
                _ => return Err(Trap("slice of a non-slice".into())),
            };
            set(temps, *dst, Value::Slice(sub));
        }
        InstrKind::SliceLen { dst, slice } => {
            let n = match temp_ref(temps, *slice)? {
                Value::Slice(b) => checked_len(b.len())?,
                _ => return Err(Trap("len on a non-slice".into())),
            };
            set(temps, *dst, Value::I32(n));
        }
        InstrKind::SliceGet { dst, slice, index } => {
            let i = as_i128(&temp(temps, *index)?);
            let byte = match temp_ref(temps, *slice)? {
                Value::Slice(b) => {
                    if i < 0 || i as usize >= b.len() {
                        return Err(Trap("slice index out of bounds".into()));
                    }
                    b[i as usize]
                }
                _ => return Err(Trap("index of a non-slice".into())),
            };
            set(temps, *dst, Value::U8(byte));
        }
        InstrKind::Utf8Valid { dst, bytes } => {
            let ok = with_place(bytes, slots, temps, |v| match v {
                Value::Seq(xs) => Ok(utf8_valid(xs)),
                _ => Err(Trap("is_utf8 on a non-byte-buffer".into())),
            })?;
            set(temps, *dst, Value::Bool(ok));
        }
        InstrKind::Utf8Check { bytes } => {
            let ok = with_place(bytes, slots, temps, |v| match v {
                Value::Seq(xs) => Ok(utf8_valid(xs)),
                _ => Err(Trap("utf8_check on a non-byte-buffer".into())),
            })?;
            if !ok {
                return Err(Trap("invalid UTF-8 in to_str".into()));
            }
        }
        InstrKind::ConstStr { dst, bytes } => {
            let xs = bytes.iter().map(|b| Value::U8(*b)).collect();
            set(temps, *dst, Value::Seq(xs));
        }
        InstrKind::MakeEnum {
            dst,
            variant,
            fields,
            ..
        } => {
            let vs: Result<Vec<Value>, Trap> = fields.iter().map(|f| temp(temps, *f)).collect();
            set(temps, *dst, Value::Enum(*variant, vs?));
        }
        InstrKind::EnumTag { dst, src } => {
            let tag = match temp(temps, *src)? {
                Value::Enum(t, _) => t as i32,
                _ => return Err(Trap("enum_tag on a non-enum".into())),
            };
            set(temps, *dst, Value::I32(tag));
        }
        InstrKind::EnumField {
            dst, src, field, ..
        } => {
            let val = match temp(temps, *src)? {
                Value::Enum(_, fs) => fs
                    .get(*field as usize)
                    .cloned()
                    .ok_or_else(|| Trap("enum_field out of range".into()))?,
                _ => return Err(Trap("enum_field on a non-enum".into())),
            };
            set(temps, *dst, val);
        }
        // A `File` is modeled as its descriptor (an `i32`) in the interpreter;
        // adopt/into_fd are identity (ADR 0028). In practice a `File` program
        // traps earlier at its first foreign call (open), so these are reached
        // only for well-formedness.
        InstrKind::FileAdopt { dst, src } | InstrKind::FileIntoFd { dst, src } => {
            let v = temp(temps, *src)?;
            set(temps, *dst, v);
        }
    }
    Ok(())
}

/// Validate that a buffer of `u8` elements is well-formed UTF-8 — the single
/// implementation shared by `is_utf8` (non-trapping) and `to_str` (trapping).
fn utf8_valid(xs: &[Value]) -> bool {
    let bytes: Vec<u8> = xs
        .iter()
        .map(|v| match v {
            Value::U8(b) => *b,
            _ => 0,
        })
        .collect();
    std::str::from_utf8(&bytes).is_ok()
}

// ----- places and references ----------------------------------------------

/// The (cell, steps) a place resolves to.
fn resolve(
    place: &Place,
    slots: &[Rc<RefCell<Value>>],
    temps: &[Option<Value>],
) -> Result<(Rc<RefCell<Value>>, Vec<Step>), Trap> {
    let (cell, mut steps) = match &place.root {
        PlaceRoot::Slot(s) => (slots[s.0 as usize].clone(), Vec::new()),
        PlaceRoot::Deref(v) => match temp(temps, *v)? {
            Value::Ref(r) => (r.cell, r.path),
            _ => return Err(Trap("dereference of non-reference".into())),
        },
    };
    for p in &place.proj {
        match p {
            Proj::Field(i) => steps.push(Step::Field(*i as usize)),
            Proj::Index { index, .. } => {
                let i = as_i128(&temp(temps, *index)?);
                steps.push(Step::Index(i as usize));
            }
        }
    }
    Ok((cell, steps))
}

fn make_ref(
    place: &Place,
    slots: &[Rc<RefCell<Value>>],
    temps: &[Option<Value>],
) -> Result<RefVal, Trap> {
    let (cell, path) = resolve(place, slots, temps)?;
    Ok(RefVal { cell, path })
}

fn read_place(
    place: &Place,
    slots: &[Rc<RefCell<Value>>],
    temps: &[Option<Value>],
) -> Result<Value, Trap> {
    let (cell, steps) = resolve(place, slots, temps)?;
    let v = cell.borrow();
    Ok(nav_read(&v, &steps))
}

/// Run `f` on the value at `place` without copying it. `len(v)`, `v[i]` and
/// the other inspecting operations use this: `read_place` clones the whole
/// referent, which made every element read O(n) and an index sort of n
/// elements about O(n^2 log n) (review U: 5,000 elements took 11 s).
fn with_place<R>(
    place: &Place,
    slots: &[Rc<RefCell<Value>>],
    temps: &[Option<Value>],
    f: impl FnOnce(&Value) -> Result<R, Trap>,
) -> Result<R, Trap> {
    let (cell, steps) = resolve(place, slots, temps)?;
    let v = cell.borrow();
    match nav_ref(&v, &steps) {
        Some(x) => f(x),
        None => f(&Value::Uninit),
    }
}

/// `nav_read` without the copy: the value at `steps`, if the path exists.
fn nav_ref<'a>(v: &'a Value, steps: &[Step]) -> Option<&'a Value> {
    match steps.split_first() {
        None => Some(v),
        Some((Step::Field(i), rest)) | Some((Step::Index(i), rest)) => match v {
            Value::Agg(xs) | Value::Seq(xs) => nav_ref(xs.get(*i)?, rest),
            _ => None,
        },
    }
}

fn write_place(
    place: &Place,
    slots: &[Rc<RefCell<Value>>],
    temps: &[Option<Value>],
    new: Value,
) -> Result<(), Trap> {
    let (cell, steps) = resolve(place, slots, temps)?;
    let mut v = cell.borrow_mut();
    nav_write(&mut v, &steps, new);
    Ok(())
}

fn nav_read(v: &Value, steps: &[Step]) -> Value {
    match steps.split_first() {
        None => v.clone(),
        Some((Step::Field(i), rest)) | Some((Step::Index(i), rest)) => match v {
            // A sequence element reference (ADR 0039) navigates into `Seq`.
            Value::Agg(xs) | Value::Seq(xs) => nav_read(&xs[*i], rest),
            _ => Value::Uninit,
        },
    }
}

fn nav_mut<'a>(v: &'a mut Value, steps: &[Step]) -> &'a mut Value {
    match steps.split_first() {
        None => v,
        Some((Step::Field(i), rest)) | Some((Step::Index(i), rest)) => match v {
            Value::Agg(xs) | Value::Seq(xs) => nav_mut(&mut xs[*i], rest),
            other => other,
        },
    }
}

fn nav_write(v: &mut Value, steps: &[Step], new: Value) {
    match steps.split_first() {
        None => *v = new,
        Some((Step::Field(i), rest)) | Some((Step::Index(i), rest)) => {
            // A sequence element reference (ADR 0039) writes into `Seq`, as
            // `nav_read` reads from it.
            if let Value::Agg(xs) | Value::Seq(xs) = v {
                nav_write(&mut xs[*i], rest, new);
            }
        }
    }
}

// ----- scalars ------------------------------------------------------------

fn temp(temps: &[Option<Value>], v: ValueId) -> Result<Value, Trap> {
    temps
        .get(v.0 as usize)
        .and_then(|o| o.clone())
        .ok_or_else(|| Trap(format!("use of undefined value %{}", v.0)))
}

/// `temp` without the copy, for operations that only inspect a value (a
/// slice's length or one byte: copying the slice made each O(n)).
fn temp_ref(temps: &[Option<Value>], v: ValueId) -> Result<&Value, Trap> {
    temps
        .get(v.0 as usize)
        .and_then(|o| o.as_ref())
        .ok_or_else(|| Trap(format!("use of undefined value %{}", v.0)))
}

fn set(temps: &mut [Option<Value>], v: ValueId, val: Value) {
    temps[v.0 as usize] = Some(val);
}

/// The text of an `f64` (ADR 0195), identical to the C runtime's
/// `cave_fmt_f64` and computed the same way: `nan`, `inf`, `-inf`;
/// otherwise JavaScript's Number#toString digits (fewest significant digits
/// that read back; of those the nearest, ties to even), placed as JavaScript
/// places them, with `.0` added to a plain integer. Rust's `{:.*e}` rounds
/// exactly like glibc's `%.*e` (checked on 300,000 values at every
/// precision), and Rust's `parse` like `strtod`.
pub fn fmt_f64(v: f64) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let neg = v.is_sign_negative();
    let a = v.abs();
    let split = |e: &str| -> (u64, i32, usize) {
        let (mant, exp) = e.split_once('e').expect("exponent form");
        let ds: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
        let p = ds.len();
        let s = exp.parse::<i32>().expect("exponent") - (p as i32 - 1);
        (ds.parse::<u64>().expect("digits"), s, p)
    };
    let mut chosen: Option<(u64, i32)> = None;
    for p in 1..=17usize {
        let e = format!("{:.*e}", p - 1, a);
        let (d, s, _) = split(&e);
        if e.parse::<f64>() == Ok(a) {
            chosen = Some((d, s));
            break;
        }
        for c in [d + 1, d.wrapping_sub(1)] {
            if c != 0 && c != u64::MAX && format!("{c}e{s}").parse::<f64>() == Ok(a) {
                chosen = Some((c, s));
                break;
            }
        }
        if chosen.is_some() {
            break;
        }
    }
    let (d, mut scale) = chosen.expect("17 digits always read back");
    let mut digits: Vec<u8> = d.to_string().into_bytes();
    while digits.len() > 1 && digits[digits.len() - 1] == b'0' {
        digits.pop();
        scale += 1;
    }
    let nd = digits.len() as i32;
    let n = scale + nd;
    let ds = |r: std::ops::Range<i32>| -> String {
        digits[r.start as usize..r.end as usize]
            .iter()
            .map(|&b| b as char)
            .collect()
    };
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if nd <= n && n <= 21 {
        out += &ds(0..nd);
        out += &"0".repeat((n - nd) as usize);
        out += ".0";
    } else if 0 < n && n <= 21 {
        out += &ds(0..n);
        out.push('.');
        out += &ds(n..nd);
    } else if -6 < n && n <= 0 {
        out += "0.";
        out += &"0".repeat((-n) as usize);
        out += &ds(0..nd);
    } else {
        out += &ds(0..1);
        if nd > 1 {
            out.push('.');
            out += &ds(1..nd);
        }
        let x = n - 1;
        out += &format!("e{}{}", if x < 0 { '-' } else { '+' }, x.abs());
    }
    out
}

/// `x` with exactly `d` decimals (ADR 0196), as the C runtime's
/// `cave_f64_fixed_text`: correctly rounded from the exact binary value
/// (ties to even), exactly C's `%.*f` for every finite value; NaN and
/// infinities use `fmt_f64`. `d` must be 0..=17.
fn fmt_f64_fixed(x: f64, d: i32) -> Result<String, Trap> {
    if !(0..=17).contains(&d) {
        return Err(Trap("f64 decimals out of range (0..17)".into()));
    }
    if !x.is_finite() {
        return Ok(fmt_f64(x));
    }
    Ok(format!("{:.*}", d as usize, x))
}

fn as_i128(v: &Value) -> i128 {
    match v {
        Value::I32(n) => *n as i128,
        Value::I64(n) => *n as i128,
        Value::U8(n) => *n as i128,
        _ => 0,
    }
}

fn eval_unary(op: UnaryOp, v: Value) -> Value {
    match (op, v) {
        (UnaryOp::Neg, Value::I32(n)) => Value::I32(n.wrapping_neg()),
        (UnaryOp::Neg, Value::I64(n)) => Value::I64(n.wrapping_neg()),
        (UnaryOp::Neg, Value::U8(n)) => Value::U8(n.wrapping_neg()),
        (UnaryOp::Neg, Value::F64(x)) => Value::F64(-x),
        (UnaryOp::Not, Value::Bool(b)) => Value::Bool(!b),
        (UnaryOp::BitNot, Value::I32(n)) => Value::I32(!n),
        (UnaryOp::BitNot, Value::I64(n)) => Value::I64(!n),
        (UnaryOp::BitNot, Value::U8(n)) => Value::U8(!n),
        (_, other) => other,
    }
}

fn eval_binary(op: BinaryOp, a: Value, b: Value) -> Result<Value, Trap> {
    use BinaryOp::*;
    Ok(match (a, b) {
        (Value::I32(x), Value::I32(y)) => match op {
            Add => Value::I32(x.wrapping_add(y)),
            Sub => Value::I32(x.wrapping_sub(y)),
            Mul => Value::I32(x.wrapping_mul(y)),
            Div => Value::I32(div_i32(x, y)?),
            Rem => Value::I32(rem_i32(x, y)?),
            BitAnd => Value::I32(x & y),
            BitOr => Value::I32(x | y),
            BitXor => Value::I32(x ^ y),
            Shl => Value::I32(x.wrapping_shl(shift_count(y as i64, i32::BITS)?)),
            // Arithmetic for signed types, logical for `u8`, as in Rust.
            Shr => Value::I32(x >> shift_count(y as i64, i32::BITS)?),
            Eq => Value::Bool(x == y),
            Ne => Value::Bool(x != y),
            Lt => Value::Bool(x < y),
            Le => Value::Bool(x <= y),
            Gt => Value::Bool(x > y),
            Ge => Value::Bool(x >= y),
            And | Or => unreachable!("logical ops are control flow"),
        },
        (Value::I64(x), Value::I64(y)) => match op {
            Add => Value::I64(x.wrapping_add(y)),
            Sub => Value::I64(x.wrapping_sub(y)),
            Mul => Value::I64(x.wrapping_mul(y)),
            Div => Value::I64(div_i64(x, y)?),
            Rem => Value::I64(rem_i64(x, y)?),
            BitAnd => Value::I64(x & y),
            BitOr => Value::I64(x | y),
            BitXor => Value::I64(x ^ y),
            Shl => Value::I64(x.wrapping_shl(shift_count(y, i64::BITS)?)),
            // Arithmetic for signed types, logical for `u8`, as in Rust.
            Shr => Value::I64(x >> shift_count(y, i64::BITS)?),
            Eq => Value::Bool(x == y),
            Ne => Value::Bool(x != y),
            Lt => Value::Bool(x < y),
            Le => Value::Bool(x <= y),
            Gt => Value::Bool(x > y),
            Ge => Value::Bool(x >= y),
            And | Or => unreachable!("logical ops are control flow"),
        },
        (Value::U8(x), Value::U8(y)) => match op {
            Add => Value::U8(x.wrapping_add(y)),
            Sub => Value::U8(x.wrapping_sub(y)),
            Mul => Value::U8(x.wrapping_mul(y)),
            Div => Value::U8(div_u8(x, y)?),
            Rem => Value::U8(rem_u8(x, y)?),
            BitAnd => Value::U8(x & y),
            BitOr => Value::U8(x | y),
            BitXor => Value::U8(x ^ y),
            Shl => Value::U8(x.wrapping_shl(shift_count(y as i64, u8::BITS)?)),
            // Arithmetic for signed types, logical for `u8`, as in Rust.
            Shr => Value::U8(x >> shift_count(y as i64, u8::BITS)?),
            Eq => Value::Bool(x == y),
            Ne => Value::Bool(x != y),
            Lt => Value::Bool(x < y),
            Le => Value::Bool(x <= y),
            Gt => Value::Bool(x > y),
            Ge => Value::Bool(x >= y),
            And | Or => unreachable!("logical ops are control flow"),
        },
        (Value::Bool(x), Value::Bool(y)) => match op {
            Eq => Value::Bool(x == y),
            Ne => Value::Bool(x != y),
            _ => Value::Bool(false),
        },
        // IEEE-754 binary64 (ADR 0195): no traps; a NaN compares unequal
        // to everything, itself included.
        (Value::F64(x), Value::F64(y)) => match op {
            Add => Value::F64(x + y),
            Sub => Value::F64(x - y),
            Mul => Value::F64(x * y),
            Div => Value::F64(x / y),
            Eq => Value::Bool(x == y),
            Ne => Value::Bool(x != y),
            Lt => Value::Bool(x < y),
            Le => Value::Bool(x <= y),
            Gt => Value::Bool(x > y),
            Ge => Value::Bool(x >= y),
            _ => return Err(Trap(format!("`{}` on f64", op.symbol()))),
        },
        _ => Value::Uninit,
    })
}

/// An explicit integer conversion (ADR 0029). Reads the source as an `i128`
/// (lossless for all three integer types), range-checks against the destination,
/// and traps on overflow — matching the C backend's checked helpers exactly.
fn eval_cast(v: Value, to: &Ty) -> Result<Value, Trap> {
    // `f64` (ADR 0195), matching the C runtime's checks and rounding.
    if let Value::F64(x) = v {
        let ok = match to {
            Ty::I32 => x > -2147483649.0 && x < 2147483648.0,
            Ty::I64 => (-9223372036854775808.0..9223372036854775808.0).contains(&x),
            Ty::U8 => x > -1.0 && x < 256.0,
            Ty::F64 => return Ok(Value::F64(x)),
            _ => return Err(Trap("cast to a non-numeric type".into())),
        };
        if !ok {
            return Err(Trap("f64 conversion out of range or NaN".into()));
        }
        return Ok(match to {
            Ty::I32 => Value::I32(x as i32),
            Ty::I64 => Value::I64(x as i64),
            _ => Value::U8(x as u8),
        });
    }
    if *to == Ty::F64 {
        return match v {
            Value::I32(x) => Ok(Value::F64(f64::from(x))),
            Value::I64(x) => Ok(Value::F64(x as f64)),
            Value::U8(x) => Ok(Value::F64(f64::from(x))),
            _ => Err(Trap("cast of a non-numeric value".into())),
        };
    }
    let n: i128 = match v {
        Value::I32(x) => x as i128,
        Value::I64(x) => x as i128,
        Value::U8(x) => x as i128,
        _ => return Err(Trap("cast of a non-integer value".into())),
    };
    let out = match to {
        Ty::I32 => {
            if n < i32::MIN as i128 || n > i32::MAX as i128 {
                return Err(Trap("integer conversion out of range".into()));
            }
            Value::I32(n as i32)
        }
        Ty::I64 => {
            // Every source type fits in i64; no check needed.
            Value::I64(n as i64)
        }
        Ty::U8 => {
            if !(0..=u8::MAX as i128).contains(&n) {
                return Err(Trap("integer conversion out of range".into()));
            }
            Value::U8(n as u8)
        }
        _ => return Err(Trap("cast to a non-integer type".into())),
    };
    Ok(out)
}

/// A shift count must be in `0..width` (ADR 0173); otherwise the program
/// stops, as the C backend's helpers do.
fn shift_count(n: i64, width: u32) -> Result<u32, Trap> {
    if n < 0 || n >= i64::from(width) {
        return Err(Trap("shift amount out of range".into()));
    }
    Ok(n as u32)
}

fn div_u8(a: u8, b: u8) -> Result<u8, Trap> {
    if b == 0 {
        return Err(Trap("integer division by zero".into()));
    }
    Ok(a / b)
}
fn rem_u8(a: u8, b: u8) -> Result<u8, Trap> {
    if b == 0 {
        return Err(Trap("integer remainder by zero".into()));
    }
    Ok(a % b)
}

fn div_i32(a: i32, b: i32) -> Result<i32, Trap> {
    if b == 0 {
        return Err(Trap("integer division by zero".into()));
    }
    Ok(if a == i32::MIN && b == -1 {
        i32::MIN
    } else {
        a / b
    })
}
fn rem_i32(a: i32, b: i32) -> Result<i32, Trap> {
    if b == 0 {
        return Err(Trap("integer remainder by zero".into()));
    }
    Ok(if a == i32::MIN && b == -1 { 0 } else { a % b })
}
fn div_i64(a: i64, b: i64) -> Result<i64, Trap> {
    if b == 0 {
        return Err(Trap("integer division by zero".into()));
    }
    Ok(if a == i64::MIN && b == -1 {
        i64::MIN
    } else {
        a / b
    })
}
fn rem_i64(a: i64, b: i64) -> Result<i64, Trap> {
    if b == 0 {
        return Err(Trap("integer remainder by zero".into()));
    }
    Ok(if a == i64::MIN && b == -1 { 0 } else { a % b })
}

/// `len` yields `i32`; a longer sequence traps rather than narrowing (matches
/// the C backend's inline checked `len`).
fn checked_len(n: usize) -> Result<i32, Trap> {
    i32::try_from(n).map_err(|_| Trap("length exceeds i32::MAX".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_len_boundary_never_truncates() {
        assert!(matches!(checked_len(0), Ok(0)));
        assert!(matches!(checked_len(i32::MAX as usize), Ok(i32::MAX)));
        // 2^32 + 5 would narrow to 5 under `as i32`; it must trap instead.
        assert!(checked_len(i32::MAX as usize + 1).is_err());
        assert!(checked_len((1usize << 32) + 5).is_err());
    }

    fn interp_src(src: &str) -> ExecResult {
        interp_multi(&[("main", src)])
    }

    /// Link several named modules, check, lower, and interpret (the entry module
    /// is named "main"). Lets interpreter tests exercise cross-module programs.
    fn interp_multi(modules: &[(&str, &str)]) -> ExecResult {
        let mut diags = cave_diagnostics::Diagnostics::new();
        let asts: Vec<_> = modules
            .iter()
            .map(|(name, src)| {
                let mut a = cave_syntax::parse(src, &mut diags);
                a.name = (*name).to_string();
                a
            })
            .collect();
        // Permissive import map: every module may reference every other by its
        // name (the interpreter's tests name modules directly).
        let mut import_map: std::collections::HashMap<(String, String), String> =
            std::collections::HashMap::new();
        for from in &asts {
            for to in &asts {
                import_map.insert((from.name.clone(), to.name.clone()), to.name.clone());
            }
        }
        let combined = cave_sema::link_modules(asts, &import_map, &mut diags);
        let tm = cave_sema::check_module(&combined, &mut diags).expect("type-checks");
        let mut program = crate::lower_module(&tm);
        assert!(crate::borrow_check(&program).is_empty(), "borrow errors");
        assert!(crate::init_check(&program).is_empty(), "init errors");
        assert!(
            crate::elaborate_drops(&mut program).is_empty(),
            "drop-elaboration errors"
        );
        assert!(crate::verify_program(&program).is_empty(), "verify errors");
        run_program(&program)
    }

    #[test]
    fn foreign_call_refused_by_interpreter() {
        // The reference interpreter has no FFI (ADR 0024): reaching a foreign
        // call traps with a clear message instead of silently misbehaving.
        let r = interp_src(
            "extern \"C\" fn fixture_add(a: i32, b: i32) -> i32\n\
             fn main() -> i32 { print(fixture_add(2, 3))\n return 0 }",
        );
        assert_eq!(r.exit, 134);
        assert_eq!(r.output, ""); // nothing printed before the foreign call
        let msg = r.trap.expect("a trap message");
        assert!(
            msg.contains("foreign function") && msg.contains("fixture_add"),
            "unexpected trap message: {msg}"
        );
    }

    #[test]
    fn foreign_buffer_call_refused_by_interpreter() {
        // A foreign call taking a borrowed byte buffer (ADR 0025) still traps in
        // the interpreter — the whole pipeline (lower, borrow-check, drop
        // elaboration, verify) accepts the `&mut bytes` parameter, and the
        // buffer local is dropped on the trapping path without a fabricated
        // result.
        let r = interp_src(
            "extern \"C\" fn sink(buf: &mut bytes) -> i64\n\
             fn main() -> i32 {\n\
               let s = \"ab\"\n\
               var b = to_bytes(s)\n\
               print(sink(&mut b))\n\
               return 0 }",
        );
        assert_eq!(r.exit, 134);
        let msg = r.trap.expect("a trap message");
        assert!(
            msg.contains("foreign function") && msg.contains("sink"),
            "unexpected trap message: {msg}"
        );
    }

    #[test]
    fn program_without_foreign_calls_still_interprets() {
        // Declaring an extern that is never *called* does not disturb the
        // interpreter (the declaration carries no body to run).
        let r = interp_src(
            "extern \"C\" fn unused_sym(a: i32) -> i32\n\
             fn main() -> i32 { print(21 + 21)\n return 0 }",
        );
        assert_eq!(r.output, "42\n");
        assert_eq!(r.exit, 0);
        assert_eq!(r.trap, None);
    }

    #[test]
    fn sum_loop() {
        let r = interp_src(
            "fn main() -> i32 { var i = 0\n var s = 0\n while i < 10 { s += i\n i += 1 }\n print(s)\n return 0 }",
        );
        assert_eq!(r.output, "45\n");
        assert_eq!(r.exit, 0);
    }

    #[test]
    fn recursion_and_exit_code() {
        let r = interp_src(
            "fn fib(n: i32) -> i32 { if n < 2 { return n } return fib(n-1) + fib(n-2) }
             fn main() -> i32 { print(fib(10))\n return 7 }",
        );
        assert_eq!(r.output, "55\n");
        assert_eq!(r.exit, 7);
    }

    #[test]
    fn aggregates_and_bounds_trap() {
        let ok = interp_src(
            "struct P { x: i32, y: i32 }
             fn main() -> i32 { var p = P { x: 3, y: 4 }\n p.x = p.x + 10\n print(p.x)\n return 0 }",
        );
        assert_eq!(ok.output, "13\n");

        let trap =
            interp_src("fn main() -> i32 { let a = [1,2,3]\n var i = 5\n print(a[i])\n return 0 }");
        assert_eq!(trap.exit, 134);
    }

    #[test]
    fn references_mutate_referent() {
        let r = interp_src(
            "fn addone(r: &mut i32) { *r = *r + 1 }
             fn main() -> i32 { var x = 10\n addone(&mut x)\n addone(&mut x)\n print(x)\n return 0 }",
        );
        assert_eq!(r.output, "12\n");
    }

    #[test]
    fn signed_overflow_wraps() {
        let r =
            interp_src("fn main() -> i32 { var m = 2147483647\n m += 1\n print(m)\n return 0 }");
        assert_eq!(r.output, "-2147483648\n");
    }

    // ----- M3.2 owning sequences ------------------------------------------

    #[test]
    fn enum_construct_and_match() {
        let r = interp_src(
            "enum Shape { Unit, Circle(i32), Rect(i32, i32) }
             fn area(s: Shape) -> i32 {
                match s {
                    Unit => { return 0 }
                    Circle(r) => { return r * r * 3 }
                    Rect(w, h) => { return w * h }
                }
             }
             fn main() -> i32 {
                print(area(Shape::Circle(2)))
                print(area(Shape::Rect(3, 4)))
                print(area(Shape::Unit))
                return 0
             }",
        );
        assert_eq!(r.output, "12\n12\n0\n");
    }

    #[test]
    fn enum_cross_module_in_interpreter() {
        // A public enum defined in `shapes`, consumed in `main`, through the
        // interpreter (ADR 0018) — matching the C-backend e2e test.
        let r = interp_multi(&[
            (
                "shapes",
                "pub enum Shape { Unit, Circle(i32), Rect(i32, i32) }
                 pub fn area(s: Shape) -> i32 {
                    match s {
                        Unit => { return 0 }
                        Circle(r) => { return r * r * 3 }
                        Rect(w, h) => { return w * h }
                    }
                 }",
            ),
            (
                "main",
                "use shapes::Shape
                 use shapes::area
                 fn main() -> i32 {
                    print(area(Shape::Rect(3, 4)))
                    print(area(Shape::Circle(5)))
                    return 0
                 }",
            ),
        ]);
        assert_eq!(r.output, "12\n75\n");
    }

    #[test]
    fn generics_option_result_cross_module() {
        // A library exports generic enums Option/Result and a generic function;
        // the consumer instantiates the function at two types and constructs and
        // matches both enums (ADR 0019). This output must match the C backend.
        let r = interp_multi(&[
            (
                "lib",
                "pub enum Option<T> { None, Some(T) }
                 pub enum Result<T, E> { Ok(T), Err(E) }
                 pub fn choose<T>(cond: bool, a: T, b: T) -> T {
                    if cond { return a }
                    return b
                 }",
            ),
            (
                "main",
                "use lib::Option
                 use lib::Result
                 use lib::choose
                 fn unwrap_or(o: Option<i32>, d: i32) -> i32 {
                    match o { None => { return d } Some(v) => { return v } }
                 }
                 fn describe(r: Result<i32, bool>) -> i32 {
                    match r { Ok(v) => { return v } Err(e) => { return 0 } }
                 }
                 fn main() -> i32 {
                    print(choose(true, 7, 9))
                    let picked: bool = choose::<bool>(true, true, false)
                    if picked { print(1) } else { print(0) }
                    let a: Option<i32> = Option::Some(42)
                    let b: Option<i32> = Option::None
                    print(unwrap_or(a, 0))
                    print(unwrap_or(b, 99))
                    let r: Result<i32, bool> = Result::Ok(5)
                    print(describe(r))
                    let r2: Result<i32, bool> = Result::Err(true)
                    print(describe(r2))
                    return 0
                 }",
            ),
        ]);
        assert_eq!(r.output, "7\n1\n42\n99\n5\n0\n");
    }

    #[test]
    fn try_result_propagation_through_interpreter() {
        // `?` on `std::Result` (ADR 0020): Ok unwraps, Err returns early. The
        // output must match the C backend's. `std` is supplied as a module.
        let r = interp_multi(&[
            ("std", cave_sema::STD_SOURCE),
            (
                "main",
                "use std::Result
                 fn checked(a: i32, b: i32) -> Result<i32, i32> {
                    if b == 0 { return Result::Err(1) }
                    return Result::Ok(a / b)
                 }
                 fn compute(a: i32, b: i32, c: i32) -> Result<i32, i32> {
                    let x: i32 = checked(a, b)?
                    let y: i32 = checked(x, c)?
                    return Result::Ok(y + 100)
                 }
                 fn unwrap(r: Result<i32, i32>) -> i32 {
                    match r { Ok(v) => { return v } Err(e) => { return 0 - e } }
                 }
                 fn main() -> i32 {
                    print(unwrap(compute(100, 5, 2)))
                    print(unwrap(compute(100, 0, 2)))
                    print(unwrap(compute(100, 5, 0)))
                    return 0
                 }",
            ),
        ]);
        assert_eq!(r.output, "110\n-1\n-1\n");
        assert_eq!(r.exit, 0);
    }

    #[test]
    fn try_option_propagation_through_interpreter() {
        // `Option<i32>?` inside a function returning `Option<bool>` (ADR 0021):
        // the operand runs once, `None` returns early (skipping code after `?`).
        // Output must match the C backend's.
        let r = interp_multi(&[
            ("std", cave_sema::STD_SOURCE),
            (
                "main",
                "use std::Option
                 fn first_positive(n: i32) -> Option<i32> {
                    if n == 0 { return Option::None }
                    return Option::Some(n)
                 }
                 fn is_pos(n: i32) -> Option<bool> {
                    let v: i32 = first_positive(n)?
                    return Option::Some(v > 0)
                 }
                 fn show(o: Option<bool>) -> i32 {
                    match o { None => { return 0 - 1 } Some(b) => { if b { return 1 } else { return 0 } } }
                 }
                 fn main() -> i32 {
                    print(show(is_pos(7)))
                    print(show(is_pos(0)))
                    return 0
                 }",
            ),
        ]);
        assert_eq!(r.output, "1\n-1\n");
        assert_eq!(r.exit, 0);
    }

    #[test]
    fn move_only_enum_payload_construct_match_drop() {
        // `Option<str>`/`Option<[i32]>` carry owning payloads (ADR 0022):
        // construction moves in, `match` moves the payload to the binder, and an
        // unmatched enum drops its active payload. Output must match the C
        // backend's.
        let r = interp_multi(&[
            ("std", cave_sema::STD_SOURCE),
            (
                "main",
                "use std::Option
                 fn describe(o: Option<str>) -> i32 {
                    match o { None => { return 0 } Some(s) => { return len(s) } }
                 }
                 fn make_and_drop(n: i32) -> i32 {
                    let o: Option<str> = Option::Some(\"hello\")
                    if n > 0 { return describe(o) }
                    return 0 - 1  // o never matched: its str is dropped here
                 }
                 fn main() -> i32 {
                    let s: str = \"worldly\"
                    let o: Option<str> = Option::Some(s)
                    print(describe(o))       // 7
                    print(make_and_drop(1))  // 5
                    print(make_and_drop(0))  // -1 (dropped)
                    var xs: [i32] = seq_new()
                    push(xs, 10)\n push(xs, 20)
                    let oxs: Option<[i32]> = Option::Some(xs)
                    match oxs { None => { print(0) } Some(v) => { print(len(v)) } } // 2
                    return 0
                 }",
            ),
        ]);
        assert_eq!(r.output, "7\n5\n-1\n2\n");
        assert_eq!(r.exit, 0);
    }

    #[test]
    fn try_with_owning_payload_in_interpreter() {
        // `?` on an owning-payload `Option`/`Result` follows the same move and
        // cleanup rules as a by-value `match` (ADR 0022).
        let r = interp_multi(&[
            ("std", cave_sema::STD_SOURCE),
            (
                "main",
                "use std::Option
                 use std::Result
                 fn find(n: i32) -> Option<str> {
                    if n == 0 { return Option::None }
                    return Option::Some(\"found\")
                 }
                 fn describe(n: i32) -> Option<i32> {
                    var log: [i32] = seq_new()
                    push(log, n)
                    let s: str = find(n)?       // None path drops `log` once
                    push(log, 1)                // Some path: `log` still usable
                    return Option::Some(len(s) + len(log))
                 }
                 fn load(n: i32) -> Result<str, i32> {
                    if n < 0 { return Result::Err(42) }
                    return Result::Ok(\"data\")
                 }
                 fn use_it(n: i32) -> Result<i32, i32> {
                    var buf: [i32] = seq_new()
                    push(buf, n)
                    let s: str = load(n)?       // Err path drops `buf` once
                    return Result::Ok(len(s))
                 }
                 fn opt(o: Option<i32>) -> i32 { match o { None => { return 0 - 1 } Some(v) => { return v } } }
                 fn res(r: Result<i32, i32>) -> i32 { match r { Ok(v) => { return v } Err(e) => { return 0 - e } } }
                 fn main() -> i32 {
                    print(opt(describe(3)))  // 5 + 2 => 7
                    print(opt(describe(0)))  // -1
                    print(res(use_it(5)))    // 4
                    print(res(use_it(0 - 1)))// -42
                    return 0
                 }",
            ),
        ]);
        assert_eq!(r.output, "7\n-1\n4\n-42\n");
        assert_eq!(r.exit, 0);
    }

    #[test]
    fn try_transfers_owning_payload_through_interpreter() {
        // `?` must *transfer* an owning payload (ADR 0022 close-out):
        //  - `Option<str>?` on `Some` moves the owning `str` through `?` and on
        //    out through the success continuation; the caller consumes it.
        //  - `Result<i32, str>?` on `Err` moves the owning error `str` out
        //    through the `?` early return; the caller consumes the propagated
        //    string. A live owning `[i32]` local drops exactly once on each path.
        let r = interp_multi(&[
            ("std", cave_sema::STD_SOURCE),
            (
                "main",
                "use std::Option
                 use std::Result
                 fn find(n: i32) -> Option<str> {
                    if n == 0 { return Option::None }
                    return Option::Some(\"payload\")
                 }
                 fn pick(n: i32) -> Option<str> {
                    var log: [i32] = seq_new()
                    push(log, n)
                    let s: str = find(n)?      // Some: s owns the payload; None: drop log, early None
                    push(log, 1)
                    return Option::Some(s)     // success continuation moves s out
                 }
                 fn load(n: i32) -> Result<i32, str> {
                    if n < 0 { return Result::Err(\"bad input\") }
                    return Result::Ok(n * 2)
                 }
                 fn process(n: i32) -> Result<i32, str> {
                    var buf: [i32] = seq_new()
                    push(buf, n)
                    let v: i32 = load(n)?      // Err: the owning error str moves out via early return
                    return Result::Ok(v + 1)
                 }
                 fn show_opt(o: Option<str>) -> i32 {
                    match o { None => { return 0 - 1 } Some(s) => { return len(s) } }
                 }
                 fn show_res(r: Result<i32, str>) -> i32 {
                    match r { Ok(v) => { return v } Err(s) => { return 0 - len(s) } }
                 }
                 fn main() -> i32 {
                    print(show_opt(pick(5)))        // Some(\"payload\") => 7
                    print(show_opt(pick(0)))        // None => -1
                    print(show_res(process(3)))     // Ok(7) => 7
                    print(show_res(process(0 - 1))) // Err(\"bad input\") => -9
                    return 0
                 }",
            ),
        ]);
        assert_eq!(r.output, "7\n-1\n7\n-9\n");
        assert_eq!(r.exit, 0);
    }

    #[test]
    fn generic_fn_move_only_type_args_through_interpreter() {
        // A generic function instantiated at a copyable type (`i32`) and two
        // move-only types (`str`, `Option<str>`) (ADR 0023). After
        // monomorphization the ordinary copy/move/drop rules apply: the copyable
        // argument is retained by the caller, the owning ones are moved in and
        // the returned owner is consumed.
        let r = interp_multi(&[
            ("std", cave_sema::STD_SOURCE),
            (
                "main",
                "use std::Option
                 fn identity<T>(value: T) -> T { return value }
                 fn show(o: Option<str>) -> i32 {
                    match o { None => { return 0 - 1 } Some(s) => { return len(s) } }
                 }
                 fn main() -> i32 {
                    let a: i32 = 5
                    let b: i32 = identity(a)
                    print(a + b)                         // 10 (a still usable)
                    let s: str = identity(\"hello\")
                    print(len(s))                        // 5
                    let o: Option<str> = identity::<Option<str>>(Option::Some(\"worldly\"))
                    print(show(o))                       // 7
                    return 0
                 }",
            ),
        ]);
        assert_eq!(r.output, "10\n5\n7\n");
        assert_eq!(r.exit, 0);
    }

    #[test]
    fn try_early_return_drops_owning_local_in_interpreter() {
        // The `?` Err path must run the destructor of a live owning local
        // exactly once; the interpreter models the logical contents, so this
        // checks the early-return path produces the right observable result.
        let r = interp_multi(&[
            ("std", cave_sema::STD_SOURCE),
            (
                "main",
                "use std::Result
                 fn checked(b: i32) -> Result<i32, i32> {
                    if b == 0 { return Result::Err(9) }
                    return Result::Ok(b)
                 }
                 fn run(b: i32) -> Result<i32, i32> {
                    var buf: [i32] = seq_new()
                    push(buf, 1)\n push(buf, 2)
                    let x: i32 = checked(b)?
                    push(buf, x)
                    return Result::Ok(len(buf))
                 }
                 fn unwrap(r: Result<i32, i32>) -> i32 {
                    match r { Ok(v) => { return v } Err(e) => { return 0 - e } }
                 }
                 fn main() -> i32 {
                    print(unwrap(run(5)))
                    print(unwrap(run(0)))
                    return 0
                 }",
            ),
        ]);
        assert_eq!(r.output, "3\n-9\n");
        assert_eq!(r.exit, 0);
    }

    #[test]
    fn sequence_push_len_index() {
        let r = interp_src(
            "fn main() -> i32 {
                var a: [i32] = seq_new()
                push(a, 10)\n push(a, 20)\n push(a, 30)
                var i = 0\n var s = 0
                while i < len(a) { s = s + a[i]\n i = i + 1 }
                a[1] = 99
                print(s)\n print(a[1])\n print(len(a))
                return 0
            }",
        );
        assert_eq!(r.output, "60\n99\n3\n");
        assert_eq!(r.exit, 0);
    }

    #[test]
    fn sequence_move_transfers_contents() {
        let r = interp_src(
            "fn build() -> [i32] { var a: [i32] = seq_new()\n push(a, 7)\n push(a, 8)\n return a }
             fn main() -> i32 {
                var a: [i32] = build()
                var b: [i32] = a
                print(len(b))\n print(b[0] + b[1])
                return 0
             }",
        );
        assert_eq!(r.output, "2\n15\n");
    }

    #[test]
    fn sequence_index_out_of_bounds_traps() {
        let r = interp_src(
            "fn main() -> i32 {
                var a: [i32] = seq_new()\n push(a, 1)
                print(a[3])
                return 0
             }",
        );
        assert_eq!(r.exit, 134);
    }

    #[test]
    fn string_literals() {
        // The Cave source string contains a literal `"Hi!"`, a 2-byte `"é"`, and
        // an empty `""`; Rust source is UTF-8 so `é` passes through verbatim.
        let r = interp_src(
            "fn main() -> i32 {
                var s: str = \"Hi!\"
                print(len(s))\n print(s[0])
                var t: str = \"é\"
                print(len(t))
                var e: str = \"\"
                print(len(e))
                var b: bytes = to_bytes(s)
                print(b[1])
                return 0
            }",
        );
        assert_eq!(r.output, "3\n72\n2\n0\n105\n");
    }

    #[test]
    fn utf8_validation_classes() {
        // empty=valid, 'é'(C3 A9)=valid, 0xFF=invalid, truncated E2=invalid,
        // overlong C0 80=invalid, surrogate ED A0 80=invalid.
        let r = interp_src(
            "fn main() -> i32 {
                var a: bytes = seq_new()
                if is_utf8(a) { print(1) } else { print(0) }
                var b: bytes = seq_new()\n push(b, 195)\n push(b, 169)
                if is_utf8(b) { print(1) } else { print(0) }
                var c: bytes = seq_new()\n push(c, 255)
                if is_utf8(c) { print(1) } else { print(0) }
                var d: bytes = seq_new()\n push(d, 226)
                if is_utf8(d) { print(1) } else { print(0) }
                var e: bytes = seq_new()\n push(e, 192)\n push(e, 128)
                if is_utf8(e) { print(1) } else { print(0) }
                var g: bytes = seq_new()\n push(g, 237)\n push(g, 160)\n push(g, 128)
                if is_utf8(g) { print(1) } else { print(0) }
                return 0
            }",
        );
        assert_eq!(r.output, "1\n1\n0\n0\n0\n0\n");
    }

    #[test]
    fn to_str_roundtrip_and_trap() {
        let ok = interp_src(
            "fn main() -> i32 {
                var b: bytes = seq_new()\n push(b, 72)\n push(b, 105)
                var s: str = to_str(b)
                print(len(s))\n print(s[1])
                var back: bytes = to_bytes(s)
                print(len(back))
                return 0
            }",
        );
        assert_eq!(ok.output, "2\n105\n2\n");

        let trap = interp_src(
            "fn main() -> i32 {
                var b: bytes = seq_new()\n push(b, 255)
                var s: str = to_str(b)
                print(len(s))
                return 0
            }",
        );
        assert_eq!(trap.exit, 134);
    }

    #[test]
    fn bytes_buffer_and_u8_wrapping() {
        let r = interp_src(
            "fn main() -> i32 {
                var b: bytes = seq_new()
                push(b, 72)\n push(b, 105)\n push(b, 255)
                var sum: u8 = 0\n var i = 0
                while i < len(b) { sum = sum + b[i]\n i = i + 1 }
                print(b[0])\n print(sum)
                var w: u8 = 255\n w = w + 1\n print(w)
                return 0
            }",
        );
        assert_eq!(r.output, "72\n176\n0\n");
        assert_eq!(r.exit, 0);
    }

    #[test]
    fn sequence_grows_past_initial_capacity() {
        let r = interp_src(
            "fn main() -> i32 {
                var a: [i32] = seq_new()
                var i = 0
                while i < 100 { push(a, i)\n i = i + 1 }
                print(len(a))\n print(a[0])\n print(a[99])
                return 0
             }",
        );
        assert_eq!(r.output, "100\n0\n99\n");
    }
}
