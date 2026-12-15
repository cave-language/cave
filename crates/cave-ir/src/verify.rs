//! The IR verifier.
//!
//! The verifier catches lowering or optimization bugs before code generation
//! (`CLAUDE.md` pipeline step 6). A verification failure is a **compiler bug**,
//! never a user error — the IR is malformed. The verifier does **not** trust
//! that IR came from the frontend; adversarial malformed IR is rejected too
//! (see the `adversarial` tests).
//!
//! # Validity layers
//!
//! The checks are organized into three explicit layers:
//!
//! 1. **Structural validity** — a valid entry block; every block/slot/value
//!    index in range; terminator targets in range; SSA discipline (each value
//!    assigned exactly once and used only within its defining block, after its
//!    definition — "block-local dominance").
//! 2. **Type validity** — operand/result types of every instruction and
//!    terminator, place projections (resolved against the struct table),
//!    aggregate construction, borrow dst types, call signatures, the `print`
//!    builtin, and bounds-check operands.
//! 3. **Storage & provenance well-formedness** — the IR invariants a correct
//!    frontend always maintains and on which later passes (notably the
//!    dereference-skip in the borrow checker, ADR 0007) depend:
//!    * *storage liveness*: on every reachable path, a slot is `StorageLive`
//!      (and not yet `StorageDead`) at every access to it;
//!    * *reference provenance*: borrows are of concrete (slot-rooted) places
//!      only (no reborrow), and a non-parameter reference slot is written at
//!      most once (no reseating). These mechanically enforce the restrictions
//!      that make the dereference-skip sound.
//!
//! *Aliasing safety* (loans, overlap, mutation-while-borrowed) is **not** here:
//! it concerns the correctness of the user's source program and lives in
//! [`crate::borrowck`], which reports user diagnostics rather than compiler-bug
//! errors.

use crate::ir::*;
use cave_sema::tast::CallTarget;
use cave_sema::ty::{EnumTable, StructTable, Ty};
use std::collections::{HashMap, HashSet};

/// Verify a whole program. Returns a list of human-readable errors; empty means
/// the IR is well-formed.
pub fn verify_program(program: &Program) -> Vec<String> {
    let mut sigs: HashMap<&str, (Vec<Ty>, Ty)> = HashMap::new();
    for f in &program.functions {
        let params = f.params.iter().map(|s| f.slot(*s).ty.clone()).collect();
        sigs.insert(&f.name, (params, f.ret.clone()));
    }
    // Foreign calls target a raw C symbol (ADR 0024); verify them against the
    // declared signature keyed by that symbol.
    let mut foreign: HashMap<&str, (Vec<Ty>, Ty)> = HashMap::new();
    for e in &program.externs {
        foreign.insert(&e.symbol, (e.params.clone(), e.ret.clone()));
    }
    let mut errors = Vec::new();
    for f in &program.functions {
        FnVerifier {
            f,
            structs: &program.structs,
            enums: &program.enums,
            sigs: &sigs,
            foreign: &foreign,
            errors: &mut errors,
        }
        .run();
    }
    errors
}

struct FnVerifier<'a> {
    f: &'a Function,
    structs: &'a StructTable,
    enums: &'a EnumTable,
    sigs: &'a HashMap<&'a str, (Vec<Ty>, Ty)>,
    foreign: &'a HashMap<&'a str, (Vec<Ty>, Ty)>,
    errors: &'a mut Vec<String>,
}

impl FnVerifier<'_> {
    fn err(&mut self, ctx: &str, msg: impl AsRef<str>) {
        self.errors
            .push(format!("fn `{}`: {ctx}: {}", self.f.name, msg.as_ref()));
    }

    fn vty(&self, v: ValueId) -> Ty {
        // Bounds-safe: malformed IR may reference an out-of-range value id.
        // That is reported by the structural checks; here we must not panic.
        self.f
            .value_types
            .get(v.0 as usize)
            .cloned()
            .unwrap_or(Ty::Error)
    }

    fn run(&mut self) {
        let n_blocks = self.f.blocks.len();
        if n_blocks == 0 {
            self.err("<function>", "has no basic blocks");
            return;
        }
        if self.f.entry.0 as usize >= n_blocks {
            self.err("<function>", "entry block index is out of range");
        }

        let mut defined_globally: HashSet<u32> = HashSet::new();
        for (bi, block) in self.f.blocks.iter().enumerate() {
            for (ii, instr) in block.instrs.iter().enumerate() {
                if let Some(dst) = instr_dst(&instr.kind) {
                    if !defined_globally.insert(dst.0) {
                        self.err(
                            &format!("bb{bi} instr {ii}"),
                            format!("value %{} is assigned more than once", dst.0),
                        );
                    }
                    if dst.0 as usize >= self.f.value_types.len() {
                        self.err(
                            &format!("bb{bi} instr {ii}"),
                            format!("value %{} has no registered type", dst.0),
                        );
                    }
                }
            }
        }

        for (bi, block) in self.f.blocks.iter().enumerate() {
            self.check_block(bi, block, n_blocks);
        }

        // Layer 3: storage & provenance well-formedness.
        self.check_storage_liveness();
        self.check_reference_provenance();
    }

    // ----- layer 3: storage & provenance --------------------------------

    /// Reachable blocks from the entry, by forward traversal of the CFG.
    fn reachable(&self) -> Vec<bool> {
        let n = self.f.blocks.len();
        let mut seen = vec![false; n];
        let entry = self.f.entry.0 as usize;
        if entry >= n {
            return seen;
        }
        let mut stack = vec![entry];
        seen[entry] = true;
        while let Some(b) = stack.pop() {
            for s in successors(&self.f.blocks[b].term.kind) {
                if s < n && !seen[s] {
                    seen[s] = true;
                    stack.push(s);
                }
            }
        }
        seen
    }

    /// Verify that every slot access occurs while the slot's storage is live on
    /// all reachable paths (a "must-be-live" intersection dataflow). Only
    /// reachable blocks are checked: unreachable code never executes, and its
    /// structural/type validity is already checked above.
    fn check_storage_liveness(&mut self) {
        let n = self.f.blocks.len();
        let reachable = self.reachable();
        let n_slots = self.f.slots.len();

        // Parameters are live on entry (before any instruction runs).
        let mut entry_live = vec![false; n_slots];
        for s in &self.f.params {
            if (s.0 as usize) < n_slots {
                entry_live[s.0 as usize] = true;
            }
        }

        let preds = self.predecessors();
        // out[B] = live slots at the end of block B. Fixpoint with intersection
        // at joins (must-be-live): initialize to "all live" (the top element)
        // so meets converge downward correctly. Unreachable blocks are ignored.
        let mut outs: Vec<Vec<bool>> = vec![vec![true; n_slots]; n];
        let mut changed = true;
        while changed {
            changed = false;
            for b in 0..n {
                if !reachable[b] {
                    continue;
                }
                let mut inb = if b == self.f.entry.0 as usize {
                    entry_live.clone()
                } else {
                    // Intersection of reachable predecessors' outs.
                    let rp: Vec<usize> =
                        preds[b].iter().copied().filter(|&p| reachable[p]).collect();
                    if rp.is_empty() {
                        vec![false; n_slots]
                    } else {
                        let mut acc = outs[rp[0]].clone();
                        for &p in &rp[1..] {
                            for i in 0..n_slots {
                                acc[i] = acc[i] && outs[p][i];
                            }
                        }
                        acc
                    }
                };
                for instr in &self.f.blocks[b].instrs {
                    apply_storage(&instr.kind, &mut inb, n_slots);
                }
                if inb != outs[b] {
                    outs[b] = inb;
                    changed = true;
                }
            }
        }

        // Check each access against the live-in of its point.
        for b in 0..n {
            if !reachable[b] {
                continue;
            }
            let mut live = if b == self.f.entry.0 as usize {
                entry_live.clone()
            } else {
                let rp: Vec<usize> = preds[b].iter().copied().filter(|&p| reachable[p]).collect();
                if rp.is_empty() {
                    vec![false; n_slots]
                } else {
                    let mut acc = outs[rp[0]].clone();
                    for &p in &rp[1..] {
                        for i in 0..n_slots {
                            acc[i] = acc[i] && outs[p][i];
                        }
                    }
                    acc
                }
            };
            for (ii, instr) in self.f.blocks[b].instrs.iter().enumerate() {
                let ctx = format!("bb{b} instr {ii}");
                for s in accessed_slots(&instr.kind) {
                    let idx = s.0 as usize;
                    if idx < n_slots && !live[idx] {
                        self.err(
                            &ctx,
                            format!("slot _{} is accessed while its storage is not live", s.0),
                        );
                    }
                }
                apply_storage(&instr.kind, &mut live, n_slots);
            }
        }
    }

    /// Enforce the reference-provenance invariants that keep the borrow
    /// checker's dereference-skip sound (ADR 0007 / 0008): borrows are of
    /// concrete slot-rooted places (no reborrow), and a non-parameter reference
    /// slot is written at most once (no reseating).
    fn check_reference_provenance(&mut self) {
        // Values that are a `Load` of a bare (unprojected) reference slot — the
        // only sanctioned source for a reborrow's dereference, so the borrow
        // checker can attribute a reborrow loan to that reference slot.
        let mut reborrow_source: HashSet<u32> = HashSet::new();
        for block in &self.f.blocks {
            for instr in &block.instrs {
                if let InstrKind::Load { dst, place } = &instr.kind {
                    if place.proj.is_empty() {
                        if let PlaceRoot::Slot(s) = &place.root {
                            if (s.0 as usize) < self.f.slots.len() && self.f.slot(*s).ty.is_ref() {
                                reborrow_source.insert(dst.0);
                            }
                        }
                    }
                }
            }
        }
        let mut ref_slot_stores: HashMap<u32, u32> = HashMap::new();
        for (bi, block) in self.f.blocks.iter().enumerate() {
            for (ii, instr) in block.instrs.iter().enumerate() {
                let ctx = format!("bb{bi} instr {ii}");
                match &instr.kind {
                    InstrKind::Borrow { place, .. } => {
                        // A borrow is of a concrete slot-rooted place, or a
                        // reborrow through a reference: `Deref(v)` where `v` is a
                        // load of a bare reference slot (ADR 0007). Any other
                        // dereferenced root is not an attributable reborrow.
                        let ok = match &place.root {
                            PlaceRoot::Slot(_) => true,
                            PlaceRoot::Deref(v) => reborrow_source.contains(&v.0),
                        };
                        if !ok {
                            self.err(
                                &ctx,
                                "borrow of a dereference must reborrow through a reference slot",
                            );
                        }
                    }
                    InstrKind::Store { place, .. } => {
                        if let PlaceRoot::Slot(s) = &place.root {
                            if place.proj.is_empty()
                                && (s.0 as usize) < self.f.slots.len()
                                && self.f.slot(*s).ty.is_ref()
                                && !self.f.slot(*s).is_param
                            {
                                *ref_slot_stores.entry(s.0).or_insert(0) += 1;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        for (slot, count) in ref_slot_stores {
            if count > 1 {
                self.err(
                    "<provenance>",
                    format!("reference slot _{slot} is written {count} times (references may not be reseated)"),
                );
            }
        }
    }

    fn predecessors(&self) -> Vec<Vec<usize>> {
        let n = self.f.blocks.len();
        let mut preds = vec![Vec::new(); n];
        for (bi, block) in self.f.blocks.iter().enumerate() {
            for s in successors(&block.term.kind) {
                if s < n {
                    preds[s].push(bi);
                }
            }
        }
        preds
    }

    fn check_block(&mut self, bi: usize, block: &BasicBlock, n_blocks: usize) {
        let mut defined_here: HashSet<u32> = HashSet::new();

        for (ii, instr) in block.instrs.iter().enumerate() {
            let ctx = format!("bb{bi} instr {ii}");
            for used in instr_uses(&instr.kind) {
                if !defined_here.contains(&used.0) {
                    self.err(
                        &ctx,
                        format!(
                            "value %{} is used before definition in this block \
                             (values may not cross blocks; use a slot)",
                            used.0
                        ),
                    );
                }
            }
            self.check_instr_types(&ctx, &instr.kind);
            if let Some(dst) = instr_dst(&instr.kind) {
                defined_here.insert(dst.0);
            }
        }

        let ctx = format!("bb{bi} terminator");
        match &block.term.kind {
            TermKind::Jump(t) => self.check_target(&ctx, *t, n_blocks),
            TermKind::Branch {
                cond,
                then_blk,
                else_blk,
            } => {
                if !defined_here.contains(&cond.0) {
                    self.err(
                        &ctx,
                        format!("branch condition %{} not defined in block", cond.0),
                    );
                } else if self.vty(*cond) != Ty::Bool {
                    self.err(&ctx, "branch condition is not of type `bool`");
                }
                self.check_target(&ctx, *then_blk, n_blocks);
                self.check_target(&ctx, *else_blk, n_blocks);
            }
            TermKind::Return(Some(v)) => {
                if !defined_here.contains(&v.0) {
                    self.err(&ctx, format!("return value %{} not defined in block", v.0));
                } else if self.vty(*v) != self.f.ret {
                    self.err(
                        &ctx,
                        format!(
                            "return value type `{}` does not match function return type `{}`",
                            self.vty(*v),
                            self.f.ret
                        ),
                    );
                }
            }
            TermKind::Return(None) => {
                if self.f.ret != Ty::Unit {
                    self.err(
                        &ctx,
                        format!(
                            "`return` with no value in a function returning `{}`",
                            self.f.ret
                        ),
                    );
                }
            }
            TermKind::Unreachable => {}
        }
    }

    fn check_target(&mut self, ctx: &str, target: BlockId, n_blocks: usize) {
        if target.0 as usize >= n_blocks {
            self.err(ctx, format!("jumps to nonexistent block bb{}", target.0));
        }
    }

    /// Resolve the type at a place, reporting malformed projections.
    /// The type of a sequence element's field path (ADR 0219): `elem` itself
    /// for an empty path. Each step must be a field of a struct, and a
    /// non-empty path must end at a copyable type, since `SeqGet` copies it
    /// out and `SeqSet` overwrites it without a drop.
    fn elem_field_type(&mut self, ctx: &str, what: &str, elem: Ty, fields: &[u32]) -> Ty {
        let mut ty = elem;
        for i in fields {
            let next = match &ty {
                Ty::Struct(name) => match self.structs.get(name) {
                    Some(def) => match def.fields.get(*i as usize) {
                        Some(fd) => fd.ty.clone(),
                        None => {
                            self.err(
                                ctx,
                                format!("{what} field index {i} out of range for `{name}`"),
                            );
                            return Ty::Error;
                        }
                    },
                    None => {
                        self.err(ctx, format!("{what} through unknown struct `{name}`"));
                        return Ty::Error;
                    }
                },
                Ty::Error => return Ty::Error,
                other => {
                    self.err(ctx, format!("{what} field of non-struct `{other}`"));
                    return Ty::Error;
                }
            };
            ty = next;
        }
        if !fields.is_empty() && ty != Ty::Error && self.enums.is_move_only(&ty) {
            self.err(ctx, format!("{what} field `{ty}` is not copyable"));
            return Ty::Error;
        }
        ty
    }

    fn place_type(&mut self, ctx: &str, place: &Place) -> Ty {
        let mut ty = match &place.root {
            PlaceRoot::Slot(s) => {
                if s.0 as usize >= self.f.slots.len() {
                    self.err(ctx, format!("references nonexistent slot _{}", s.0));
                    return Ty::Error;
                }
                self.f.slot(*s).ty.clone()
            }
            PlaceRoot::Deref(v) => match self.vty(*v) {
                Ty::Ref { inner, .. } => (*inner).clone(),
                other => {
                    self.err(
                        ctx,
                        format!("dereference of non-reference value of type `{other}`"),
                    );
                    return Ty::Error;
                }
            },
        };
        for p in &place.proj {
            match p {
                Proj::Field(i) => match &ty {
                    Ty::Struct(name) => match self.structs.get(name) {
                        Some(def) => match def.fields.get(*i as usize) {
                            Some(fd) => ty = fd.ty.clone(),
                            None => {
                                self.err(ctx, format!("field index {i} out of range for `{name}`"));
                                return Ty::Error;
                            }
                        },
                        None => {
                            self.err(ctx, format!("unknown struct `{name}` in place"));
                            return Ty::Error;
                        }
                    },
                    other => {
                        self.err(
                            ctx,
                            format!("field projection on non-struct type `{other}`"),
                        );
                        return Ty::Error;
                    }
                },
                Proj::Index { index, len } => {
                    // Any integer type, as for `BoundsCheck`: the checker
                    // accepts a `u8` index (always non-negative), and C
                    // subscripts take it as it is.
                    if !self.vty(*index).is_int() {
                        self.err(ctx, "array index projection value is not an integer");
                    }
                    match &ty {
                        Ty::Array(elem, n) => {
                            if n != len {
                                self.err(
                                    ctx,
                                    format!(
                                        "index projection len {len} disagrees with array len {n}"
                                    ),
                                );
                            }
                            ty = (**elem).clone();
                        }
                        other => {
                            self.err(ctx, format!("index projection on non-array type `{other}`"));
                            return Ty::Error;
                        }
                    }
                }
            }
        }
        ty
    }

    fn check_instr_types(&mut self, ctx: &str, kind: &InstrKind) {
        match kind {
            InstrKind::StorageLive(s) | InstrKind::StorageDead(s) => {
                if s.0 as usize >= self.f.slots.len() {
                    self.err(ctx, format!("references nonexistent slot _{}", s.0));
                }
            }
            InstrKind::Const { dst, val } => {
                let dt = self.vty(*dst);
                match val {
                    ConstVal::Int(_) if !dt.is_int() => {
                        self.err(ctx, format!("integer const assigned to `{dt}` value"))
                    }
                    ConstVal::Bool(_) if dt != Ty::Bool => {
                        self.err(ctx, format!("bool const assigned to `{dt}` value"))
                    }
                    ConstVal::Float(_) if dt != Ty::F64 => {
                        self.err(ctx, format!("f64 const assigned to `{dt}` value"))
                    }
                    // A literal is finite and non-negative (ADR 0195).
                    ConstVal::Float(bits)
                        if !f64::from_bits(*bits).is_finite()
                            || f64::from_bits(*bits).is_sign_negative() =>
                    {
                        self.err(ctx, "f64 const must be finite and non-negative")
                    }
                    _ => {}
                }
            }
            InstrKind::Load { dst, place } => {
                let pt = self.place_type(ctx, place);
                if pt != Ty::Error && self.vty(*dst) != pt {
                    self.err(
                        ctx,
                        format!(
                            "load produces `{}` from place of type `{pt}`",
                            self.vty(*dst)
                        ),
                    );
                }
            }
            InstrKind::Store { place, src } => {
                let pt = self.place_type(ctx, place);
                if pt != Ty::Error && self.vty(*src) != pt {
                    self.err(
                        ctx,
                        format!("store of `{}` into place of type `{pt}`", self.vty(*src)),
                    );
                }
            }
            InstrKind::Unary { dst, op, src } => {
                use cave_sema::tast::UnaryOp;
                match op {
                    UnaryOp::Neg | UnaryOp::BitNot => {
                        let float_neg = *op == UnaryOp::Neg && self.vty(*src).is_float();
                        if !(self.vty(*src).is_int() || float_neg)
                            || self.vty(*dst) != self.vty(*src)
                        {
                            self.err(
                                ctx,
                                "unary `-`/`~` requires matching integer operand and result",
                            );
                        }
                    }
                    UnaryOp::Not => {
                        if self.vty(*src) != Ty::Bool || self.vty(*dst) != Ty::Bool {
                            self.err(ctx, "unary `!` requires bool operand and result");
                        }
                    }
                }
            }
            InstrKind::Binary { dst, op, lhs, rhs } => {
                self.check_binary(ctx, *op, *dst, *lhs, *rhs)
            }
            InstrKind::Call { dst, target, args } => self.check_call(ctx, dst, target, args),
            InstrKind::MakeStruct {
                dst,
                struct_name,
                fields,
            } => {
                match self.vty(*dst) {
                    Ty::Struct(ref n) if n == struct_name => {}
                    other => self.err(
                        ctx,
                        format!("MakeStruct dst type `{other}` is not struct `{struct_name}`"),
                    ),
                }
                match self.structs.get(struct_name) {
                    Some(def) => {
                        let def_fields: Vec<Ty> = def.fields.iter().map(|f| f.ty.clone()).collect();
                        if def_fields.len() != fields.len() {
                            self.err(
                                ctx,
                                format!(
                                    "MakeStruct `{struct_name}` given {} fields, expected {}",
                                    fields.len(),
                                    def_fields.len()
                                ),
                            );
                        }
                        for (i, (fv, ft)) in fields.iter().zip(def_fields.iter()).enumerate() {
                            if self.vty(*fv) != *ft {
                                self.err(
                                    ctx,
                                    format!(
                                        "MakeStruct field {i} has type `{}`, expected `{ft}`",
                                        self.vty(*fv)
                                    ),
                                );
                            }
                        }
                    }
                    None => self.err(ctx, format!("MakeStruct of unknown struct `{struct_name}`")),
                }
            }
            InstrKind::MakeArray { dst, elems } => match self.vty(*dst) {
                Ty::Array(elem, n) => {
                    if n as usize != elems.len() {
                        self.err(
                            ctx,
                            format!("MakeArray has {} elements, type expects {n}", elems.len()),
                        );
                    }
                    for (i, ev) in elems.iter().enumerate() {
                        if self.vty(*ev) != *elem {
                            self.err(
                                ctx,
                                format!(
                                    "MakeArray element {i} has type `{}`, expected `{elem}`",
                                    self.vty(*ev)
                                ),
                            );
                        }
                    }
                }
                other => self.err(ctx, format!("MakeArray dst type `{other}` is not an array")),
            },
            InstrKind::MakeArrayRepeat { dst, elem, len } => match self.vty(*dst) {
                Ty::Array(elem_ty, n) => {
                    if n != *len {
                        self.err(
                            ctx,
                            format!("MakeArrayRepeat len {len} disagrees with type len {n}"),
                        );
                    }
                    if self.vty(*elem) != *elem_ty {
                        self.err(
                            ctx,
                            format!(
                                "MakeArrayRepeat element has type `{}`, expected `{elem_ty}`",
                                self.vty(*elem)
                            ),
                        );
                    }
                }
                other => self.err(
                    ctx,
                    format!("MakeArrayRepeat dst type `{other}` is not an array"),
                ),
            },
            InstrKind::BoundsCheck { index, .. } => {
                if !self.vty(*index).is_int() {
                    self.err(ctx, "BoundsCheck index is not an integer");
                }
            }
            InstrKind::Borrow { dst, kind, place } => {
                let pt = self.place_type(ctx, place);
                let mutable = matches!(kind, BorrowKind::Mut);
                match self.vty(*dst) {
                    Ty::Ref { mutable: dm, inner } if dm == mutable && *inner == pt => {}
                    other => self.err(
                        ctx,
                        format!("Borrow dst type `{other}` does not match a reference to `{pt}`"),
                    ),
                }
            }
            InstrKind::Move { dst, place } => {
                let pt = self.place_type(ctx, place);
                // A move targets a whole slot (no partial moves) of a move-only
                // type; `Load` is the copy for copyable types (ADR 0011).
                if !matches!(place.root, PlaceRoot::Slot(_)) || !place.proj.is_empty() {
                    self.err(
                        ctx,
                        "Move must target a whole slot; partial moves are unsupported",
                    );
                }
                if pt != Ty::Error && !self.enums.is_move_only(&pt) {
                    self.err(
                        ctx,
                        format!("Move of copyable type `{pt}` (use Load to copy)"),
                    );
                }
                // A move normally preserves type, but `bytes` (`[u8]`) and `str`
                // share a representation, so a validated/unvalidated ownership
                // transfer between them is a reinterpreting move (ADR 0015).
                if pt != Ty::Error && !same_repr(&self.vty(*dst), &pt) {
                    self.err(
                        ctx,
                        format!(
                            "Move dst type `{}` does not match source `{pt}`",
                            self.vty(*dst)
                        ),
                    );
                }
            }
            InstrKind::Drop { place } => {
                // Validate the place is well-formed; destruction effect checked
                // by the initialization/move checker.
                let _ = self.place_type(ctx, place);
            }
            InstrKind::DropIf { place, flag } => {
                if !(place.proj.is_empty() && matches!(place.root, PlaceRoot::Slot(_))) {
                    self.err(ctx, "DropIf place is not a whole slot");
                }
                let _ = self.place_type(ctx, place);
                match self.f.slots.get(flag.0 as usize) {
                    Some(s) if s.ty == Ty::Bool => {}
                    _ => self.err(ctx, "DropIf flag is not a `bool` slot"),
                }
            }
            InstrKind::MayInvalidate { place } => {
                let _ = self.place_type(ctx, place);
            }
            InstrKind::SeqNew { dst } => {
                if !matches!(self.vty(*dst), Ty::Seq(_)) {
                    self.err(ctx, "SeqNew result is not a sequence type");
                }
            }
            InstrKind::SeqPush { seq, value } => match self.place_type(ctx, seq) {
                Ty::Seq(elem) => {
                    if self.vty(*value) != *elem {
                        self.err(
                            ctx,
                            format!("SeqPush of `{}` into `[{elem}]`", self.vty(*value)),
                        );
                    }
                }
                Ty::Error => {}
                other => self.err(ctx, format!("SeqPush on non-sequence `{other}`")),
            },
            InstrKind::SeqLen { dst, seq } => {
                let t = self.place_type(ctx, seq);
                if t.seq_elem().is_none() && t != Ty::Error {
                    self.err(ctx, "SeqLen on a non-sequence");
                }
                if self.vty(*dst) != Ty::I32 {
                    self.err(ctx, "SeqLen result must be i32");
                }
            }
            InstrKind::SeqGet {
                dst,
                seq,
                index,
                fields,
            } => {
                if !self.vty(*index).is_int() {
                    self.err(ctx, "SeqGet index is not an integer");
                }
                let t = self.place_type(ctx, seq);
                match t.seq_elem() {
                    Some(elem) => {
                        let elem = self.elem_field_type(
                            ctx,
                            "SeqGet",
                            elem,
                            cave_sema::tast::field_slice(fields),
                        );
                        if elem != Ty::Error && self.vty(*dst) != elem {
                            self.err(
                                ctx,
                                format!("SeqGet result `{}` != element `{elem}`", self.vty(*dst)),
                            );
                        }
                    }
                    None if t == Ty::Error => {}
                    None => self.err(ctx, format!("SeqGet on non-sequence `{t}`")),
                }
            }
            InstrKind::SeqPop {
                dst,
                seq,
                some_variant,
                none_variant,
            } => {
                let t = self.place_type(ctx, seq);
                match t.seq_elem() {
                    Some(elem) => match self.vty(*dst) {
                        Ty::Enum(name) => match self.enums.get(&name) {
                            Some(def) => {
                                // `Some` carries one field of the element type;
                                // `None` carries none.
                                match def.variants.get(*some_variant as usize) {
                                    Some(v) if v.fields.as_slice() == [elem.clone()] => {}
                                    Some(_) => self
                                        .err(ctx, "SeqPop `Some` variant payload != element type"),
                                    None => self.err(ctx, "SeqPop `Some` variant out of range"),
                                }
                                match def.variants.get(*none_variant as usize) {
                                    Some(v) if v.fields.is_empty() => {}
                                    Some(_) => {
                                        self.err(ctx, "SeqPop `None` variant must carry no payload")
                                    }
                                    None => self.err(ctx, "SeqPop `None` variant out of range"),
                                }
                            }
                            None => self.err(ctx, format!("SeqPop result enum `{name}` unknown")),
                        },
                        Ty::Error => {}
                        other => self.err(
                            ctx,
                            format!("SeqPop result must be an enum, found `{other}`"),
                        ),
                    },
                    None if t == Ty::Error => {}
                    None => self.err(ctx, format!("SeqPop on non-sequence `{t}`")),
                }
            }
            InstrKind::SeqSet {
                seq,
                index,
                fields,
                value,
            } => {
                if !self.vty(*index).is_int() {
                    self.err(ctx, "SeqSet index is not an integer");
                }
                match self.place_type(ctx, seq) {
                    Ty::Seq(elem) => {
                        let elem = self.elem_field_type(
                            ctx,
                            "SeqSet",
                            (*elem).clone(),
                            cave_sema::tast::field_slice(fields),
                        );
                        if elem != Ty::Error && self.vty(*value) != elem {
                            self.err(
                                ctx,
                                format!("SeqSet of `{}` into `[{elem}]`", self.vty(*value)),
                            );
                        }
                    }
                    Ty::Error => {}
                    other => self.err(ctx, format!("SeqSet on non-sequence `{other}`")),
                }
            }
            InstrKind::SeqSwap { seq, a, b } => {
                if !self.vty(*a).is_int() || !self.vty(*b).is_int() {
                    self.err(ctx, "SeqSwap index is not an integer");
                }
                match self.place_type(ctx, seq) {
                    Ty::Seq(_) | Ty::Error => {}
                    other => self.err(ctx, format!("SeqSwap on non-sequence `{other}`")),
                }
            }
            InstrKind::SliceNew {
                dst,
                seq,
                start,
                end,
            } => {
                if !self.vty(*start).is_int() || !self.vty(*end).is_int() {
                    self.err(ctx, "SliceNew bounds are not integers");
                }
                let t = self.place_type(ctx, seq);
                if !matches!(&t, Ty::Seq(e) if **e == Ty::U8) && t != Ty::Error {
                    self.err(ctx, format!("SliceNew of non-`bytes` `{t}`"));
                }
                if self.vty(*dst) != Ty::ByteSlice {
                    self.err(ctx, "SliceNew result must be a byte slice");
                }
            }
            InstrKind::SliceSub {
                dst,
                src,
                start,
                end,
            } => {
                if !self.vty(*start).is_int() || !self.vty(*end).is_int() {
                    self.err(ctx, "SliceSub bounds are not integers");
                }
                if self.vty(*src) != Ty::ByteSlice && self.vty(*src) != Ty::Error {
                    self.err(ctx, "SliceSub of a non-slice");
                }
                if self.vty(*dst) != Ty::ByteSlice {
                    self.err(ctx, "SliceSub result must be a byte slice");
                }
            }
            InstrKind::SliceLen { dst, slice } => {
                if self.vty(*slice) != Ty::ByteSlice && self.vty(*slice) != Ty::Error {
                    self.err(ctx, "SliceLen on a non-slice");
                }
                if self.vty(*dst) != Ty::I32 {
                    self.err(ctx, "SliceLen result must be i32");
                }
            }
            InstrKind::SliceGet { dst, slice, index } => {
                if !self.vty(*index).is_int() {
                    self.err(ctx, "SliceGet index is not an integer");
                }
                if self.vty(*slice) != Ty::ByteSlice && self.vty(*slice) != Ty::Error {
                    self.err(ctx, "SliceGet on a non-slice");
                }
                if self.vty(*dst) != Ty::U8 {
                    self.err(ctx, "SliceGet result must be u8");
                }
            }
            InstrKind::SeqElemRef {
                dst,
                seq,
                index,
                kind,
            } => {
                if !self.vty(*index).is_int() {
                    self.err(ctx, "SeqElemRef index is not an integer");
                }
                let t = self.place_type(ctx, seq);
                match (t.seq_elem(), self.vty(*dst)) {
                    (Some(elem), Ty::Ref { mutable, inner }) => {
                        if *inner != elem {
                            self.err(
                                ctx,
                                format!("SeqElemRef result `&{inner}` != element `{elem}`"),
                            );
                        }
                        if mutable != matches!(kind, BorrowKind::Mut) {
                            self.err(ctx, "SeqElemRef result mutability != borrow kind");
                        }
                    }
                    (None, _) if t == Ty::Error => {}
                    (None, _) => self.err(ctx, format!("SeqElemRef on non-sequence `{t}`")),
                    (_, _) => self.err(ctx, "SeqElemRef result must be a reference"),
                }
            }
            InstrKind::Utf8Valid { dst, bytes } => {
                if self.place_type(ctx, bytes).seq_elem() != Some(Ty::U8)
                    && self.place_type(ctx, bytes) != Ty::Error
                {
                    self.err(ctx, "Utf8Valid on a non-byte-buffer");
                }
                if self.vty(*dst) != Ty::Bool {
                    self.err(ctx, "Utf8Valid result must be bool");
                }
            }
            InstrKind::Utf8Check { bytes } => {
                let t = self.place_type(ctx, bytes);
                if t.seq_elem() != Some(Ty::U8) && t != Ty::Error {
                    self.err(ctx, "Utf8Check on a non-byte-buffer");
                }
            }
            InstrKind::ConstStr { dst, .. } => {
                if self.vty(*dst) != Ty::Str {
                    self.err(ctx, "ConstStr result must be `str`");
                }
            }
            InstrKind::MakeEnum {
                dst,
                enum_name,
                variant,
                fields,
            } => match self.enums.get(enum_name) {
                Some(def) => {
                    if self.vty(*dst) != Ty::Enum(enum_name.clone()) {
                        self.err(ctx, "MakeEnum result type mismatch");
                    }
                    match def.variants.get(*variant as usize) {
                        Some(v) => {
                            if v.fields.len() != fields.len() {
                                self.err(ctx, "MakeEnum field count mismatch");
                            } else {
                                for (f, ft) in fields.iter().zip(&v.fields) {
                                    if self.vty(*f) != *ft {
                                        self.err(ctx, "MakeEnum field type mismatch");
                                    }
                                }
                            }
                        }
                        None => self.err(ctx, "MakeEnum variant index out of range"),
                    }
                }
                None => self.err(ctx, format!("MakeEnum of unknown enum `{enum_name}`")),
            },
            InstrKind::EnumTag { dst, src } => {
                if !matches!(self.vty(*src), Ty::Enum(_)) {
                    self.err(ctx, "EnumTag on a non-enum");
                }
                if self.vty(*dst) != Ty::I32 {
                    self.err(ctx, "EnumTag result must be i32");
                }
            }
            InstrKind::EnumField {
                dst,
                src,
                variant,
                field,
            } => {
                if let Ty::Enum(name) = self.vty(*src) {
                    let fty = self
                        .enums
                        .get(&name)
                        .and_then(|d| d.variants.get(*variant as usize))
                        .and_then(|v| v.fields.get(*field as usize));
                    match fty {
                        Some(t) if self.vty(*dst) == *t => {}
                        Some(_) => self.err(ctx, "EnumField result type mismatch"),
                        None => self.err(ctx, "EnumField variant/field out of range"),
                    }
                } else {
                    self.err(ctx, "EnumField on a non-enum");
                }
            }
            InstrKind::Cast { dst, src, from, to } => {
                let numeric = |t: &Ty| t.is_int() || t.is_float();
                if !numeric(from) || !numeric(to) {
                    self.err(ctx, "Cast operands must be integer or f64 types");
                }
                if self.vty(*src) != *from {
                    self.err(ctx, "Cast source type does not match its `from` type");
                }
                if self.vty(*dst) != *to {
                    self.err(ctx, "Cast result type does not match its `to` type");
                }
            }
            InstrKind::FileAdopt { dst, src } => {
                if self.vty(*src) != Ty::I32 {
                    self.err(ctx, "FileAdopt source must be i32");
                }
                if self.vty(*dst) != Ty::File {
                    self.err(ctx, "FileAdopt result must be File");
                }
            }
            InstrKind::FileIntoFd { dst, src } => {
                if self.vty(*src) != Ty::File {
                    self.err(ctx, "FileIntoFd source must be File");
                }
                if self.vty(*dst) != Ty::I32 {
                    self.err(ctx, "FileIntoFd result must be i32");
                }
            }
        }
    }

    fn check_binary(
        &mut self,
        ctx: &str,
        op: cave_sema::tast::BinaryOp,
        dst: ValueId,
        lhs: ValueId,
        rhs: ValueId,
    ) {
        let (lt, rt, dt) = (self.vty(lhs), self.vty(rhs), self.vty(dst));
        if op.is_logical() {
            self.err(
                ctx,
                "logical `&&`/`||` must be lowered to control flow, not a Binary instr",
            );
        } else if op.is_arithmetic() {
            use cave_sema::tast::BinaryOp as B;
            let float_ok = lt.is_float() && matches!(op, B::Add | B::Sub | B::Mul | B::Div);
            if !(lt.is_int() || float_ok) || lt != rt || dt != lt {
                self.err(
                    ctx,
                    format!(
                        "arithmetic `{}` requires matching integer types, got {lt}/{rt} -> {dt}",
                        op.symbol()
                    ),
                );
            }
        } else if op.is_ordering() {
            if !(lt.is_int() || lt.is_float()) || lt != rt || dt != Ty::Bool {
                self.err(
                    ctx,
                    format!(
                        "ordering `{}` requires matching integer operands and bool result",
                        op.symbol()
                    ),
                );
            }
        } else if op.is_equality() {
            let operands_ok = lt == rt && (lt.is_int() || lt.is_float() || lt == Ty::Bool);
            if !operands_ok || dt != Ty::Bool {
                self.err(
                    ctx,
                    format!(
                        "equality `{}` requires matching scalar operands and bool result",
                        op.symbol()
                    ),
                );
            }
        }
    }

    fn check_call(
        &mut self,
        ctx: &str,
        dst: &Option<ValueId>,
        target: &CallTarget,
        args: &[ValueId],
    ) {
        match target {
            CallTarget::Func(name) => {
                let Some((params, ret)) = self.sigs.get(name.as_str()).cloned() else {
                    self.err(ctx, format!("call to unknown function `{name}`"));
                    return;
                };
                self.check_call_sig(ctx, dst, args, &params, &ret, name, false);
            }
            CallTarget::F64FixedText => {
                if args.len() != 2 || self.vty(args[0]) != Ty::F64 || self.vty(args[1]) != Ty::I32 {
                    self.err(ctx, "f64_fixed_text takes `f64` and `i32`");
                }
                match dst {
                    Some(d) if self.vty(*d) == Ty::Array(Box::new(Ty::U8), 336) => {}
                    _ => self.err(ctx, "f64_fixed_text produces `[u8; 336]`"),
                }
            }
            CallTarget::F64Text | CallTarget::F64ParseText | CallTarget::F64Sqrt => {
                let (want, ret) = match target {
                    CallTarget::F64Text => (Ty::F64, Ty::Array(Box::new(Ty::U8), 32)),
                    CallTarget::F64Sqrt => (Ty::F64, Ty::F64),
                    _ => (Ty::ByteSlice, Ty::F64),
                };
                let what = match target {
                    CallTarget::F64Text => "f64_text",
                    CallTarget::F64Sqrt => "f64_sqrt",
                    _ => "f64_parse_text",
                };
                if args.len() != 1 || self.vty(args[0]) != want {
                    self.err(ctx, format!("{what} takes one `{want}`"));
                }
                match dst {
                    Some(d) if self.vty(*d) == ret => {}
                    _ => self.err(ctx, format!("{what} produces `{ret}`")),
                }
            }
            CallTarget::Foreign(symbol) => {
                let Some((params, ret)) = self.foreign.get(symbol.as_str()).cloned() else {
                    self.err(ctx, format!("call to unknown foreign symbol `{symbol}`"));
                    return;
                };
                self.check_call_sig(ctx, dst, args, &params, &ret, symbol, true);
            }
            CallTarget::PrintText => {
                if dst.is_some() {
                    self.err(ctx, "`print` produces no value");
                }
                let text = |t: &Ty| match t {
                    Ty::Ref { inner, .. } => {
                        matches!(&**inner, Ty::Str)
                            || matches!(&**inner, Ty::Seq(e) if **e == Ty::U8)
                    }
                    Ty::ByteSlice | Ty::Str => true,
                    _ => false,
                };
                if args.len() != 1 {
                    self.err(ctx, format!("`print` takes 1 argument, got {}", args.len()));
                } else if !text(&self.vty(args[0])) {
                    self.err(ctx, format!("`print` (text) given `{}`", self.vty(args[0])));
                }
            }
            CallTarget::PrintI32
            | CallTarget::PrintI64
            | CallTarget::PrintU8
            | CallTarget::PrintF64
            | CallTarget::PrintBool => {
                let want = match target {
                    CallTarget::PrintI64 => Ty::I64,
                    CallTarget::PrintF64 => Ty::F64,
                    CallTarget::PrintU8 => Ty::U8,
                    CallTarget::PrintBool => Ty::Bool,
                    _ => Ty::I32,
                };
                if dst.is_some() {
                    self.err(ctx, "`print` produces no value");
                }
                if args.len() != 1 {
                    self.err(ctx, format!("`print` takes 1 argument, got {}", args.len()));
                } else if self.vty(args[0]) != want {
                    self.err(
                        ctx,
                        format!("`print` ({want}) given `{}`", self.vty(args[0])),
                    );
                }
            }
        }
    }

    /// Shared argument/return type checking for an ordinary or foreign call.
    #[allow(clippy::too_many_arguments)]
    fn check_call_sig(
        &mut self,
        ctx: &str,
        dst: &Option<ValueId>,
        args: &[ValueId],
        params: &[Ty],
        ret: &Ty,
        label: &str,
        foreign: bool,
    ) {
        if args.len() != params.len() {
            self.err(
                ctx,
                format!(
                    "call to `{label}` passes {} args, expected {}",
                    args.len(),
                    params.len()
                ),
            );
        }
        for (i, (a, p)) in args.iter().zip(params.iter()).enumerate() {
            // A read-only byte slice (ADR 0037) is an accepted actual for an
            // `extern "C"` **read `&bytes`** parameter (same `(ptr, len)` ABI,
            // ADR 0025) — but not `&str`, which carries a UTF-8 guarantee a slice
            // cannot provide.
            let slice_to_ffi_read = foreign
                && self.vty(*a) == Ty::ByteSlice
                && matches!(p, Ty::Ref { mutable: false, inner }
                    if matches!(&**inner, Ty::Seq(e) if **e == Ty::U8));
            if self.vty(*a) != *p && !slice_to_ffi_read {
                self.err(
                    ctx,
                    format!(
                        "argument {i} to `{label}` has type `{}`, expected `{p}`",
                        self.vty(*a)
                    ),
                );
            }
        }
        match (dst, ret) {
            (None, Ty::Unit) => {}
            (Some(_), Ty::Unit) => self.err(
                ctx,
                format!("call to unit function `{label}` has a result value"),
            ),
            (None, r) => self.err(
                ctx,
                format!("call to `{label}` returning `{r}` discards its result"),
            ),
            (Some(d), r) => {
                if self.vty(*d) != *r {
                    self.err(
                        ctx,
                        format!("call result `{}` does not match return `{r}`", self.vty(*d)),
                    );
                }
            }
        }
    }
}

/// Whether two types share a physical representation such that a move between
/// them is sound: equal types, or the `bytes`(`[u8]`)/`str` pair (ADR 0015).
fn same_repr(a: &Ty, b: &Ty) -> bool {
    if a == b {
        return true;
    }
    let is_bytes = |t: &Ty| matches!(t, Ty::Seq(e) if **e == Ty::U8);
    (is_bytes(a) && *b == Ty::Str) || (*a == Ty::Str && is_bytes(b))
}

fn successors(term: &TermKind) -> Vec<usize> {
    match term {
        TermKind::Jump(b) => vec![b.0 as usize],
        TermKind::Branch {
            then_blk, else_blk, ..
        } => vec![then_blk.0 as usize, else_blk.0 as usize],
        TermKind::Return(_) | TermKind::Unreachable => Vec::new(),
    }
}

/// Apply a storage marker's effect to a liveness bitset.
fn apply_storage(kind: &InstrKind, live: &mut [bool], n_slots: usize) {
    match kind {
        InstrKind::StorageLive(s) if (s.0 as usize) < n_slots => live[s.0 as usize] = true,
        InstrKind::StorageDead(s) if (s.0 as usize) < n_slots => live[s.0 as usize] = false,
        _ => {}
    }
}

/// Slots directly accessed (read or written) by an instruction — i.e. a
/// slot-rooted place or a slot-rooted borrow. Dereference-rooted accesses go
/// through a reference value, not a named slot, and are not listed.
fn accessed_slots(kind: &InstrKind) -> Vec<SlotId> {
    if let InstrKind::DropIf { place, flag } = kind {
        let mut v = vec![*flag];
        if let PlaceRoot::Slot(s) = &place.root {
            v.push(*s);
        }
        return v;
    }
    let place = match kind {
        InstrKind::Load { place, .. }
        | InstrKind::Store { place, .. }
        | InstrKind::Borrow { place, .. }
        | InstrKind::Move { place, .. }
        | InstrKind::Drop { place }
        | InstrKind::MayInvalidate { place }
        | InstrKind::SeqPush { seq: place, .. }
        | InstrKind::SeqLen { seq: place, .. }
        | InstrKind::SeqGet { seq: place, .. }
        | InstrKind::SeqPop { seq: place, .. }
        | InstrKind::SeqSet { seq: place, .. }
        | InstrKind::SeqSwap { seq: place, .. }
        | InstrKind::SliceNew { seq: place, .. }
        | InstrKind::SeqElemRef { seq: place, .. }
        | InstrKind::Utf8Valid { bytes: place, .. }
        | InstrKind::Utf8Check { bytes: place } => place,
        _ => return Vec::new(),
    };
    match &place.root {
        PlaceRoot::Slot(s) => vec![*s],
        PlaceRoot::Deref(_) => Vec::new(),
    }
}

fn instr_dst(kind: &InstrKind) -> Option<ValueId> {
    match kind {
        InstrKind::Const { dst, .. }
        | InstrKind::Load { dst, .. }
        | InstrKind::Unary { dst, .. }
        | InstrKind::Binary { dst, .. }
        | InstrKind::MakeStruct { dst, .. }
        | InstrKind::MakeArray { dst, .. }
        | InstrKind::MakeArrayRepeat { dst, .. }
        | InstrKind::Borrow { dst, .. }
        | InstrKind::Move { dst, .. }
        | InstrKind::SeqNew { dst }
        | InstrKind::SeqLen { dst, .. }
        | InstrKind::SeqGet { dst, .. }
        | InstrKind::SeqPop { dst, .. }
        | InstrKind::SliceNew { dst, .. }
        | InstrKind::SliceSub { dst, .. }
        | InstrKind::SliceLen { dst, .. }
        | InstrKind::SliceGet { dst, .. }
        | InstrKind::SeqElemRef { dst, .. }
        | InstrKind::Utf8Valid { dst, .. }
        | InstrKind::ConstStr { dst, .. }
        | InstrKind::MakeEnum { dst, .. }
        | InstrKind::EnumTag { dst, .. }
        | InstrKind::EnumField { dst, .. }
        | InstrKind::Cast { dst, .. }
        | InstrKind::FileAdopt { dst, .. }
        | InstrKind::FileIntoFd { dst, .. } => Some(*dst),
        InstrKind::Call { dst, .. } => *dst,
        InstrKind::Store { .. }
        | InstrKind::StorageLive(_)
        | InstrKind::StorageDead(_)
        | InstrKind::BoundsCheck { .. }
        | InstrKind::Drop { .. }
        | InstrKind::DropIf { .. }
        | InstrKind::MayInvalidate { .. }
        | InstrKind::SeqPush { .. }
        | InstrKind::SeqSet { .. }
        | InstrKind::SeqSwap { .. }
        | InstrKind::Utf8Check { .. } => None,
    }
}

fn place_uses(place: &Place, out: &mut Vec<ValueId>) {
    if let PlaceRoot::Deref(v) = &place.root {
        out.push(*v);
    }
    for p in &place.proj {
        if let Proj::Index { index, .. } = p {
            out.push(*index);
        }
    }
}

pub(crate) fn instr_uses(kind: &InstrKind) -> Vec<ValueId> {
    let mut v = Vec::new();
    match kind {
        InstrKind::Load { place, .. } => place_uses(place, &mut v),
        InstrKind::Store { place, src } => {
            v.push(*src);
            place_uses(place, &mut v);
        }
        InstrKind::Unary { src, .. } => v.push(*src),
        InstrKind::Binary { lhs, rhs, .. } => {
            v.push(*lhs);
            v.push(*rhs);
        }
        InstrKind::Call { args, .. } => v.extend_from_slice(args),
        InstrKind::MakeStruct { fields, .. } => v.extend_from_slice(fields),
        InstrKind::MakeArray { elems, .. } => v.extend_from_slice(elems),
        InstrKind::MakeArrayRepeat { elem, .. } => v.push(*elem),
        InstrKind::BoundsCheck { index, .. } => v.push(*index),
        InstrKind::Borrow { place, .. } | InstrKind::Move { place, .. } => {
            place_uses(place, &mut v)
        }
        InstrKind::Drop { place }
        | InstrKind::DropIf { place, .. }
        | InstrKind::MayInvalidate { place } => place_uses(place, &mut v),
        InstrKind::SeqLen { seq, .. } => place_uses(seq, &mut v),
        InstrKind::SeqPush { seq, value } => {
            place_uses(seq, &mut v);
            v.push(*value);
        }
        InstrKind::SeqGet { seq, index, .. } => {
            place_uses(seq, &mut v);
            v.push(*index);
        }
        InstrKind::SeqPop { seq, .. } => place_uses(seq, &mut v),
        InstrKind::SeqSet {
            seq, index, value, ..
        } => {
            place_uses(seq, &mut v);
            v.push(*index);
            v.push(*value);
        }
        InstrKind::SeqSwap { seq, a, b } => {
            place_uses(seq, &mut v);
            v.push(*a);
            v.push(*b);
        }
        InstrKind::Utf8Valid { bytes, .. } | InstrKind::Utf8Check { bytes } => {
            place_uses(bytes, &mut v)
        }
        InstrKind::SliceNew {
            seq, start, end, ..
        } => {
            place_uses(seq, &mut v);
            v.push(*start);
            v.push(*end);
        }
        InstrKind::SliceLen { slice, .. } => v.push(*slice),
        InstrKind::SliceSub {
            src, start, end, ..
        } => {
            v.push(*src);
            v.push(*start);
            v.push(*end);
        }
        InstrKind::SliceGet { slice, index, .. } => {
            v.push(*slice);
            v.push(*index);
        }
        InstrKind::SeqElemRef { seq, index, .. } => {
            place_uses(seq, &mut v);
            v.push(*index);
        }
        InstrKind::MakeEnum { fields, .. } => v.extend_from_slice(fields),
        InstrKind::EnumTag { src, .. } | InstrKind::EnumField { src, .. } => v.push(*src),
        InstrKind::Cast { src, .. } => v.push(*src),
        InstrKind::FileAdopt { src, .. } | InstrKind::FileIntoFd { src, .. } => v.push(*src),
        InstrKind::Const { .. }
        | InstrKind::StorageLive(_)
        | InstrKind::StorageDead(_)
        | InstrKind::SeqNew { .. }
        | InstrKind::ConstStr { .. } => {}
    }
    v
}
