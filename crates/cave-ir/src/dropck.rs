//! Drop elaboration (ADR 0011, ADR 0013).
//!
//! Owning values (currently `[T]` sequences) must have their destructor run
//! exactly once, on every path, at the end of their owner's scope — unless the
//! value was *moved out*, in which case the obligation transfers with it.
//!
//! This pass inserts `Drop` instructions into the verified IR. It runs a
//! forward ownership dataflow over the CFG — for each slot, whether it is
//! *definitely owned* (`must_owned`, meet = intersection) and *possibly owned*
//! (`may_owned`, meet = union) at each point — where "owned" means initialized
//! and not since moved or dropped. A needs-drop slot is dropped:
//!
//! * just before each `StorageDead` that ends its scope on a fall-through path;
//! * just before each `Return`, for every still-owned needs-drop slot, in
//!   reverse declaration order (LIFO teardown).
//!
//! On any single path a slot leaves scope exactly once, so these points drop it
//! exactly once. Where ownership at a drop point is *conditional* — owned on
//! some incoming paths but not others — the slot gets a **drop flag** (ADR
//! 0181, replacing ADR 0011's `E0505` rejection): a `bool` slot, live for the
//! whole function, set after every instruction that changes the slot's
//! ownership (a whole-slot store sets it; a move, a drop, and the slot's
//! storage markers clear it), and the drop there becomes `DropIf`. The
//! destructor therefore runs at the same point as an unconditional drop
//! would, on exactly the paths where the value is still owned.

use crate::ir::*;
use cave_diagnostics::{codes, Diagnostic, Span};
use cave_sema::ty::{EnumTable, StructTable, Ty};

/// Insert `Drop` instructions into every function and return any conditional
/// ownership diagnostics (`E0505`, unreachable since ADR 0181). Idempotent only if not already elaborated;
/// call exactly once on a freshly lowered program.
pub fn elaborate_drops(program: &mut Program) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let enums = program.enums.clone();
    let structs = program.structs.clone();
    for f in &mut program.functions {
        elaborate_fn(f, &enums, &structs, &mut out);
    }
    out
}

/// Per-slot ownership state at a program point.
#[derive(Clone, PartialEq, Eq)]
struct Own {
    must: Vec<bool>,
    may: Vec<bool>,
}

fn elaborate_fn(
    f: &mut Function,
    enums: &EnumTable,
    structs: &StructTable,
    out: &mut Vec<Diagnostic>,
) {
    let n = f.blocks.len();
    let n_slots = f.slots.len();
    if n == 0 {
        return;
    }
    // Enum-aware: an owning-payload enum slot (e.g. `Option<str>`) needs drop,
    // which drops only its *active* payload via the backend (ADR 0022).
    let needs_drop: Vec<bool> = f.slots.iter().map(|s| enums.needs_drop(&s.ty)).collect();
    // A store through a reference or into a field overwrites a value owned
    // elsewhere; such stores exist even when no slot of this function owns
    // anything (a `&mut bytes` parameter), so check for them too.
    let has_inner_owning_store = f.blocks.iter().any(|b| {
        b.instrs.iter().any(|i| match &i.kind {
            InstrKind::Store { place, .. } => {
                !is_whole_slot(place) && enums.needs_drop(&place_ty(f, structs, place))
            }
            _ => false,
        })
    });
    if needs_drop.iter().all(|&b| !b) && !has_inner_owning_store {
        return; // nothing to drop; leave the IR untouched
    }
    let names: Vec<String> = f
        .slots
        .iter()
        .enumerate()
        .map(|(i, s)| s.name.clone().unwrap_or_else(|| format!("_{i}")))
        .collect();

    // Where each slot is moved out, for the E0505 label. Only when it is
    // moved exactly once and stored at most once (its initialization): then
    // that move is the only way it can stop being owned, so it is the
    // conditional one. Otherwise an unconditional move may sit before a
    // re-store, or a conditional re-store may be the cause (review AC1,
    // AC1b), and no label is given.
    let mut moves: Vec<Vec<Span>> = vec![Vec::new(); n_slots];
    let mut stores = vec![0usize; n_slots];
    for blk in &f.blocks {
        for instr in &blk.instrs {
            match &instr.kind {
                InstrKind::Move { place, .. } => {
                    if let (PlaceRoot::Slot(s), true) = (&place.root, place.proj.is_empty()) {
                        moves[s.0 as usize].push(instr.span);
                    }
                }
                InstrKind::Store { place, .. } => {
                    if let (PlaceRoot::Slot(s), true) = (&place.root, place.proj.is_empty()) {
                        stores[s.0 as usize] += 1;
                    }
                }
                _ => {}
            }
        }
    }
    let moved_at: Vec<Option<Span>> = moves
        .iter()
        .zip(&stores)
        .map(|(m, &n)| match m.as_slice() {
            [only] if n <= 1 => Some(*only),
            _ => None,
        })
        .collect();

    let reachable = reachable(f);
    let preds = predecessors(f);

    let entry_state = Own {
        must: (0..n_slots).map(|i| f.slots[i].is_param).collect(),
        may: (0..n_slots).map(|i| f.slots[i].is_param).collect(),
    };

    // Fixpoint for block out-states.
    let mut outs: Vec<Own> = (0..n)
        .map(|_| Own {
            must: vec![true; n_slots], // top for intersection
            may: vec![false; n_slots], // bottom for union
        })
        .collect();
    let mut changed = true;
    while changed {
        changed = false;
        for b in 0..n {
            if !reachable[b] {
                continue;
            }
            let mut st = in_state(f, b, &entry_state, &preds, &reachable, &outs, n_slots);
            for instr in &f.blocks[b].instrs {
                transfer(&instr.kind, &mut st);
            }
            if st != outs[b] {
                outs[b] = st;
                changed = true;
            }
        }
    }

    // ADR 0181: which slots are conditionally owned at some drop point (a
    // scope end, a whole-slot reassignment, or a return). Only those get a
    // flag; every other slot keeps its unconditional drops.
    let mut flagged = vec![false; n_slots];
    for b in 0..n {
        if !reachable[b] {
            continue;
        }
        let mut st = in_state(f, b, &entry_state, &preds, &reachable, &outs, n_slots);
        let conditional = |st: &Own, i: usize| needs_drop[i] && st.may[i] && !st.must[i];
        for instr in &f.blocks[b].instrs {
            match &instr.kind {
                InstrKind::StorageDead(s) if conditional(&st, s.0 as usize) => {
                    flagged[s.0 as usize] = true;
                }
                InstrKind::Store { place, .. } if place.proj.is_empty() => {
                    if let PlaceRoot::Slot(s) = &place.root {
                        if conditional(&st, s.0 as usize) {
                            flagged[s.0 as usize] = true;
                        }
                    }
                }
                _ => {}
            }
            transfer(&instr.kind, &mut st);
        }
        if let TermKind::Return(_) = &f.blocks[b].term.kind {
            for (i, fl) in flagged.iter_mut().enumerate() {
                if conditional(&st, i) {
                    *fl = true;
                }
            }
        }
    }
    let mut flag_of: Vec<Option<SlotId>> = vec![None; n_slots];
    let mut flag_init: Vec<Instr> = Vec::new();
    for i in 0..n_slots {
        if !flagged[i] {
            continue;
        }
        let flag = SlotId(f.slots.len() as u32);
        f.slots.push(SlotInfo {
            ty: Ty::Bool,
            name: None,
            is_param: false,
            placement: f.slots[i].placement,
        });
        flag_of[i] = Some(flag);
        let span = Span::point(0);
        flag_init.push(Instr {
            kind: InstrKind::StorageLive(flag),
            span,
        });
        // A parameter is owned on entry; any other slot is not.
        push_set_flag(f, flag, f.slots[i].is_param, span, &mut flag_init);
    }

    // Rewrite pass: replay each block and splice in drops.
    for b in 0..n {
        if !reachable[b] {
            continue;
        }
        let mut st = in_state(f, b, &entry_state, &preds, &reachable, &outs, n_slots);
        let old = std::mem::take(&mut f.blocks[b].instrs);
        let mut new: Vec<Instr> = Vec::with_capacity(old.len());
        for instr in old {
            // A `StorageDead` ends a slot's scope: drop it first if owned.
            if let InstrKind::StorageDead(s) = &instr.kind {
                let i = s.0 as usize;
                if needs_drop[i] {
                    emit_drop_for(
                        *s,
                        (&names, &moved_at),
                        (&st, flag_of[i]),
                        instr.span,
                        "at the end of its scope",
                        &mut new,
                        out,
                    );
                }
            }
            // Assigning to an owning slot (`b = c`) overwrites its value, so the
            // *old* value must be dropped first (ADR 0011). The right-hand side
            // has already been evaluated into `src` by a preceding instruction
            // (and a move-only source marked moved), so dropping here — after the
            // RHS, before the store — is exactly-once and in the right order. A
            // whole-slot store whose slot is not currently owned (a first
            // initialization, or a re-init after a move) drops nothing.
            // ADR 0149: a store into a field (`h.b = nb`) or through a
            // reference (`*r = nb`) overwrites an owning value just as a
            // whole-slot store does; drop the old one first. The old value is
            // always initialized: bindings must be initialized, partial moves
            // are rejected (E0503), moves out through a reference are rejected
            // (E0510), and the init checker has required the base slot to be
            // initialized. Before this, the old value leaked.
            if let InstrKind::Store { place, .. } = &instr.kind {
                if !is_whole_slot(place) && enums.needs_drop(&place_ty(f, structs, place)) {
                    new.push(Instr {
                        kind: InstrKind::Drop {
                            place: place.clone(),
                        },
                        span: instr.span,
                    });
                }
            }
            if let InstrKind::Store { place, .. } = &instr.kind {
                if place.proj.is_empty() {
                    if let PlaceRoot::Slot(s) = &place.root {
                        let i = s.0 as usize;
                        if needs_drop[i] {
                            emit_drop_for(
                                *s,
                                (&names, &moved_at),
                                (&st, flag_of[i]),
                                instr.span,
                                "when it is reassigned",
                                &mut new,
                                out,
                            );
                        }
                    }
                }
            }
            transfer(&instr.kind, &mut st);
            // Keep each drop flag equal to its slot's ownership (ADR 0181).
            let flag_update = owned_after(&instr.kind)
                .and_then(|(s, owned)| flag_of[s.0 as usize].map(|fl| (fl, owned)));
            let span = instr.span;
            new.push(instr);
            if let Some((fl, owned)) = flag_update {
                push_set_flag(f, fl, owned, span, &mut new);
            }
        }
        // Before a `Return`, drop every still-owned needs-drop slot (LIFO).
        if let TermKind::Return(_) = &f.blocks[b].term.kind {
            let span = f.blocks[b].term.span;
            for i in (0..n_slots).rev() {
                if needs_drop[i] {
                    emit_drop_for(
                        SlotId(i as u32),
                        (&names, &moved_at),
                        (&st, flag_of[i]),
                        span,
                        "before this return",
                        &mut new,
                        out,
                    );
                }
            }
        }
        f.blocks[b].instrs = new;
    }
    if !flag_init.is_empty() {
        let e = f.entry.0 as usize;
        flag_init.append(&mut f.blocks[e].instrs);
        f.blocks[e].instrs = flag_init;
    }
}

/// The slot whose ownership an instruction sets, and whether it is owned
/// afterwards: a whole-slot store makes it owned; a whole-slot move or drop,
/// and its storage markers, make it not owned. Mirrors `transfer`.
fn owned_after(kind: &InstrKind) -> Option<(SlotId, bool)> {
    match kind {
        InstrKind::StorageLive(s) | InstrKind::StorageDead(s) => Some((*s, false)),
        InstrKind::Store { place, .. } if place.proj.is_empty() => match &place.root {
            PlaceRoot::Slot(s) => Some((*s, true)),
            PlaceRoot::Deref(_) => None,
        },
        InstrKind::Move { place, .. } | InstrKind::Drop { place } if place.proj.is_empty() => {
            match &place.root {
                PlaceRoot::Slot(s) => Some((*s, false)),
                PlaceRoot::Deref(_) => None,
            }
        }
        _ => None,
    }
}

/// `flag = value`, as a block-local constant and a store.
fn push_set_flag(f: &mut Function, flag: SlotId, value: bool, span: Span, out: &mut Vec<Instr>) {
    let v = ValueId(f.value_types.len() as u32);
    f.value_types.push(Ty::Bool);
    out.push(Instr {
        kind: InstrKind::Const {
            dst: v,
            val: ConstVal::Bool(value),
        },
        span,
    });
    out.push(Instr {
        kind: InstrKind::Store {
            place: Place::slot(flag),
            src: v,
        },
        span,
    });
}

/// Emit a drop for slot `s` given the ownership state just before the drop
/// point, or an `E0505` if ownership there is conditional.
fn emit_drop_for(
    s: SlotId,
    (names, moved_at): (&[String], &[Option<Span>]),
    (st, flag): (&Own, Option<SlotId>),
    span: Span,
    whenc: &str,
    new: &mut Vec<Instr>,
    out: &mut Vec<Diagnostic>,
) {
    let i = s.0 as usize;
    if st.must[i] {
        new.push(Instr {
            kind: InstrKind::Drop {
                place: Place::slot(s),
            },
            span,
        });
    } else if let (true, Some(flag)) = (st.may[i], flag) {
        new.push(Instr {
            kind: InstrKind::DropIf {
                place: Place::slot(s),
                flag,
            },
            span,
        });
    } else if st.may[i] {
        // Unreachable: every conditionally owned slot was given a flag.
        let mut d = Diagnostic::error(
            codes::CONDITIONAL_OWNERSHIP,
            span,
            format!(
                "cannot schedule cleanup of `{}`: it is owned on some paths \
                 but not others {whenc}, so its destructor cannot run exactly \
                 once — move or keep it on every path",
                names[i]
            ),
        );
        if let Some(moved) = moved_at[i] {
            d = d.with_label(
                moved,
                format!("`{}` is moved here, on some paths only", names[i]),
            );
        }
        out.push(
            d.with_note(format!(
                "this is about releasing `{}` at scope exit; it is separate from \
                 any use of the value",
                names[i]
            ))
            .with_note(format!(
                "to fix it, either create `{0}` inside the branch that moves it, \
                 or move it on the other paths too, for example into a function \
                 that takes it by value and does nothing with it",
                names[i]
            )),
        );
    }
}

fn is_whole_slot(place: &Place) -> bool {
    place.proj.is_empty() && matches!(place.root, PlaceRoot::Slot(_))
}

/// The type of a place after its projections.
fn place_ty(f: &Function, structs: &StructTable, place: &Place) -> Ty {
    let mut ty = match &place.root {
        PlaceRoot::Slot(s) => f.slot(*s).ty.clone(),
        PlaceRoot::Deref(v) => match f.value_ty(*v) {
            Ty::Ref { inner, .. } => (**inner).clone(),
            _ => Ty::Error,
        },
    };
    for p in &place.proj {
        ty = match (p, &ty) {
            (Proj::Field(i), Ty::Struct(name)) => structs
                .get(name)
                .and_then(|s| s.fields.get(*i as usize))
                .map_or(Ty::Error, |fd| fd.ty.clone()),
            (Proj::Index { .. }, Ty::Array(elem, _)) => (**elem).clone(),
            _ => Ty::Error,
        };
    }
    ty
}

fn transfer(kind: &InstrKind, st: &mut Own) {
    match kind {
        InstrKind::StorageLive(s) | InstrKind::StorageDead(s) => {
            let i = s.0 as usize;
            st.must[i] = false;
            st.may[i] = false;
        }
        InstrKind::Store { place, .. } if place.proj.is_empty() => {
            if let PlaceRoot::Slot(s) = &place.root {
                let i = s.0 as usize;
                st.must[i] = true;
                st.may[i] = true;
            }
        }
        InstrKind::Move { place, .. } | InstrKind::Drop { place } => {
            if let PlaceRoot::Slot(s) = &place.root {
                if place.proj.is_empty() {
                    let i = s.0 as usize;
                    st.must[i] = false;
                    st.may[i] = false;
                }
            }
        }
        _ => {}
    }
}

fn in_state(
    f: &Function,
    b: usize,
    entry: &Own,
    preds: &[Vec<usize>],
    reachable: &[bool],
    outs: &[Own],
    n_slots: usize,
) -> Own {
    if b == f.entry.0 as usize {
        return entry.clone();
    }
    let rp: Vec<usize> = preds[b].iter().copied().filter(|&p| reachable[p]).collect();
    if rp.is_empty() {
        return Own {
            must: vec![true; n_slots],
            may: vec![false; n_slots],
        };
    }
    let mut st = outs[rp[0]].clone();
    for &p in &rp[1..] {
        for i in 0..n_slots {
            st.must[i] = st.must[i] && outs[p].must[i];
            st.may[i] = st.may[i] || outs[p].may[i];
        }
    }
    st
}

fn reachable(f: &Function) -> Vec<bool> {
    let n = f.blocks.len();
    let mut seen = vec![false; n];
    let entry = f.entry.0 as usize;
    if entry >= n {
        return seen;
    }
    let mut stack = vec![entry];
    seen[entry] = true;
    while let Some(b) = stack.pop() {
        for s in succs(&f.blocks[b].term.kind) {
            if s < n && !seen[s] {
                seen[s] = true;
                stack.push(s);
            }
        }
    }
    seen
}

fn predecessors(f: &Function) -> Vec<Vec<usize>> {
    let n = f.blocks.len();
    let mut preds = vec![Vec::new(); n];
    for (bi, block) in f.blocks.iter().enumerate() {
        for s in succs(&block.term.kind) {
            if s < n {
                preds[s].push(bi);
            }
        }
    }
    preds
}

fn succs(term: &TermKind) -> Vec<usize> {
    match term {
        TermKind::Jump(b) => vec![b.0 as usize],
        TermKind::Branch {
            then_blk, else_blk, ..
        } => vec![then_blk.0 as usize, else_blk.0 as usize],
        TermKind::Return(_) | TermKind::Unreachable => Vec::new(),
    }
}
