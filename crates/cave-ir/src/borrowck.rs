//! The borrow checker: a conservative, lexical, non-escaping reference-safety
//! analysis over the CFG IR (ADR 0007).
//!
//! Each `Borrow` instruction creates a **loan** on a place. A loan's region is
//! its carrier reference slot's storage lifetime (lowering materializes every
//! borrow into a slot, so a loan is live exactly from its `Borrow` to the
//! `StorageDead` of its carrier). **Loan liveness is a forward gen/kill
//! dataflow** over basic blocks, taken to a fixpoint, so loops, branches,
//! joins, and early returns cannot bypass the checks.
//!
//! At each program point the live-loan set is checked against:
//! * **creating** a borrow — rejected if a live loan on an overlapping place
//!   conflicts (either is exclusive);
//! * a **direct read** of a place — rejected while an overlapping exclusive
//!   loan is live;
//! * a **direct write** to a place — rejected while any overlapping loan is
//!   live.
//!
//! A borrow made *through* a reference (`&(*r).f`, `&(*r)[i]`, a reborrow
//! `&mut *r`) is a loan on the reference slot `r`, at the projection after the
//! dereference (ADR 0036, ADR 0144). A **write through** `*r` (a store, a
//! sequence mutation, `may_invalidate`) is checked against those loans like a
//! direct write: a shared loan through `r` must block growth through `r`,
//! because the `load` of `r` that the write uses is only a read. Every load of
//! `r` overlaps any loan on `r` (an empty path is a prefix of every path), so
//! an exclusive loan through `r` still blocks every use of `r`. A *read*
//! through `*r` needs no further check: it is preceded by a load of `r`.
//!
//! Overlap is **projection-sensitive**: different root slots are disjoint;
//! within a slot, diverging fields or two differing *constant* indices are
//! disjoint, while any dynamic index conservatively overlaps. A future
//! relocation effect (M3) would be checked exactly like a direct write.

use crate::ir::*;
use cave_diagnostics::{codes, Diagnostic, Span};
use std::collections::{HashMap, HashSet};

/// Run the borrow checker over a program, returning any diagnostics.
pub fn check_program(program: &Program) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for f in &program.functions {
        let mut ck = FnBorrowCk::new(f);
        ck.structs = Some(&program.structs);
        ck.tables = Some((&program.structs, &program.enums));
        ck.run(&mut out);
    }
    out
}

/// A loan, exposed for analysis tooling (`cave analyze --borrows`).
#[derive(Clone, Debug)]
pub struct LoanInfo {
    pub id: usize,
    pub kind: BorrowKind,
    /// The referent place, rendered positionally (e.g. `` `a[2]` `` or
    /// `` `p.f0` ``). Stable machine form.
    pub referent: String,
    /// The same place with struct fields named (`` `p.x` ``), as borrow
    /// diagnostics render it.
    pub referent_named: String,
    /// Where the borrow originates.
    pub origin_block: usize,
    pub origin_instr: usize,
}

/// Per-function borrow analysis facts.
#[derive(Clone, Debug)]
pub struct FnBorrowFacts {
    pub function: String,
    pub loans: Vec<LoanInfo>,
    /// For each basic block, the ids of loans live on entry (sorted).
    pub live_in: Vec<Vec<usize>>,
}

/// Produce borrow facts for every function, for compiler-analysis tooling.
/// Reuses the borrow checker's own analysis — it does not re-derive semantics.
pub fn analyze_program(program: &Program) -> Vec<FnBorrowFacts> {
    program
        .functions
        .iter()
        .map(|f| {
            let mut ck = FnBorrowCk::new(f);
            ck.tables = Some((&program.structs, &program.enums));
            let in_sets: Vec<HashSet<usize>> = ck.solve().iter().map(live_of).collect();
            let named: Vec<String> = {
                ck.structs = Some(&program.structs);
                let v = ck.loans.iter().map(|l| ck.describe(&l.place)).collect();
                ck.structs = None;
                v
            };
            let loans = ck
                .loans
                .iter()
                .enumerate()
                .map(|(id, l)| LoanInfo {
                    id,
                    kind: l.kind,
                    referent: ck.describe(&l.place),
                    referent_named: named[id].clone(),
                    origin_block: l.block,
                    origin_instr: l.instr,
                })
                .collect();
            let live_in = in_sets
                .iter()
                .map(|s| {
                    let mut v: Vec<usize> = s.iter().copied().collect();
                    v.sort_unstable();
                    v
                })
                .collect();
            FnBorrowFacts {
                function: f.name.clone(),
                loans,
                live_in,
            }
        })
        .collect()
}

/// A projection element abstracted for overlap testing: a field index, or an
/// array index that is either a known constant or dynamic.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum PathElem {
    Field(u32),
    Index(Option<i128>),
}

/// A borrowed place abstracted to a root slot and an abstract projection path.
#[derive(Clone, Debug)]
struct AbsPlace {
    slot: u32,
    path: Vec<PathElem>,
}

#[derive(Clone, Debug)]
struct Loan {
    kind: BorrowKind,
    place: AbsPlace,
    span: Span,
    /// Where the borrow was created (for analysis output).
    block: usize,
    instr: usize,
    /// The borrow was made through a reference with a projection after the
    /// dereference (`&mut (*r).f[i]`), but is modelled as a loan on the whole
    /// reference slot `r`. A conflict with it may therefore be conservative:
    /// the projection was dropped, so disjointness is not checked.
    widened: bool,
}

struct FnBorrowCk<'a> {
    f: &'a Function,
    consts: HashMap<u32, i128>,
    loans: Vec<Loan>,
    loan_of_dst: HashMap<u32, usize>,
    loans_by_carrier: HashMap<u32, Vec<usize>>,
    /// Per loan, its carrier slot (`NO_SLOT` if none).
    carrier: Vec<u32>,
    /// Per slot, the loans on it.
    loans_on: HashMap<u32, HashSet<usize>>,
    /// Per loan, its class: the first loan of the same kind on the same
    /// place. A borrow held by a slot other than its carrier is recorded as
    /// its class, so copying slices of one buffer around does not multiply
    /// the holder pairs (review F); its carrier still holds it exactly, so
    /// diagnostics name the borrow the program wrote.
    class: Vec<usize>,
    /// Value -> the bare reference slot it was loaded from (for reborrows).
    loaded_ref: HashMap<u32, u32>,
    /// Struct definitions, to name fields in diagnostics (`ix.words`, not
    /// `ix.f0`). `None` for analysis output, whose `referent` keeps the
    /// positional `.fN` form.
    structs: Option<&'a cave_sema::ty::StructTable>,
    /// Struct and enum definitions, to know which values can hold a borrow
    /// (ADR 0187). `None` treats every struct and enum as possibly holding
    /// one.
    tables: Option<(&'a cave_sema::ty::StructTable, &'a cave_sema::ty::EnumTable)>,
}

/// A loan's holder: the slot whose value may contain the borrow (ADR 0187).
/// A borrow not stored directly in a slot is held by `NO_SLOT` until the end
/// of its block (values are block-local); one written through a reference
/// whose referent is unknown is held by `ESCAPED`.
const NO_SLOT: u32 = u32::MAX;
const ESCAPED: u32 = u32::MAX - 1;

/// The dataflow state (ADR 0187): which slots may hold which loans, as
/// `(holder, loan)` pairs ordered by holder, so a slot's loans are a range.
/// A loan is live while any slot holds it.
/// The (holder slot, loan) pairs at a program point (ADR 0187), stored per
/// holder slot in shared sets: copying the state at a block boundary copies
/// one pointer per slot, and a slot's set is copied only when it changes,
/// so check time no longer grows with the number of pairs at every block
/// (review G). Iteration order is (slot, loan), as before.
#[derive(Clone, Default)]
struct Holders {
    by_slot: std::collections::BTreeMap<u32, std::rc::Rc<std::collections::BTreeSet<usize>>>,
    /// Per loan, how many slots hold it: the live loans are its keys.
    count: std::collections::BTreeMap<usize, u32>,
}

impl PartialEq for Holders {
    fn eq(&self, other: &Self) -> bool {
        self.by_slot == other.by_slot
    }
}

impl Holders {
    fn new() -> Self {
        Self::default()
    }

    fn insert(&mut self, (slot, l): (u32, usize)) {
        if self.by_slot.get(&slot).is_some_and(|set| set.contains(&l)) {
            return;
        }
        std::rc::Rc::make_mut(self.by_slot.entry(slot).or_default()).insert(l);
        *self.count.entry(l).or_default() += 1;
    }

    fn uncount(&mut self, l: usize) {
        if let Some(c) = self.count.get_mut(&l) {
            *c -= 1;
            if *c == 0 {
                self.count.remove(&l);
            }
        }
    }

    /// End everything `slot` holds.
    fn release(&mut self, slot: u32) {
        if let Some(set) = self.by_slot.remove(&slot) {
            for &l in set.iter() {
                self.uncount(l);
            }
        }
    }

    fn iter(&self) -> impl Iterator<Item = (u32, usize)> + '_ {
        self.by_slot
            .iter()
            .flat_map(|(&slot, set)| set.iter().map(move |&l| (slot, l)))
    }

    /// Keep only the pairs whose loan satisfies `keep`.
    fn retain_loans(&mut self, keep: impl Fn(usize) -> bool) {
        let mut dropped = Vec::new();
        for set in self.by_slot.values_mut() {
            if set.iter().any(|&l| !keep(l)) {
                dropped.extend(set.iter().copied().filter(|&l| !keep(l)));
                std::rc::Rc::make_mut(set).retain(|&l| keep(l));
            }
        }
        self.by_slot.retain(|_, set| !set.is_empty());
        for l in dropped {
            self.uncount(l);
        }
    }

    /// Add every pair of `other` (a CFG join).
    fn union_with(&mut self, other: &Holders) {
        if self.by_slot.is_empty() {
            *self = other.clone();
            return;
        }
        for (&slot, theirs) in &other.by_slot {
            match self.by_slot.get_mut(&slot) {
                None => {
                    self.by_slot.insert(slot, theirs.clone());
                    for &l in theirs.iter() {
                        *self.count.entry(l).or_default() += 1;
                    }
                }
                Some(mine) => {
                    if std::rc::Rc::ptr_eq(mine, theirs) || theirs.is_subset(mine) {
                        continue;
                    }
                    let added: Vec<usize> = theirs.difference(mine).copied().collect();
                    if mine.is_subset(theirs) {
                        *mine = theirs.clone();
                    } else {
                        std::rc::Rc::make_mut(mine).extend(added.iter().copied());
                    }
                    for l in added {
                        *self.count.entry(l).or_default() += 1;
                    }
                }
            }
        }
    }
}

fn live_of(h: &Holders) -> HashSet<usize> {
    h.count.keys().copied().collect()
}

/// The loans `slot` holds.
fn held_by(h: &Holders, slot: u32) -> impl Iterator<Item = usize> + '_ {
    h.by_slot
        .get(&slot)
        .into_iter()
        .flat_map(|set| set.iter().copied())
}

/// End everything `slot` holds.
fn release(h: &mut Holders, slot: u32) {
    h.release(slot);
}

/// Within a block, the loans each value may carry. Values are block-local.
type Taint = HashMap<u32, std::collections::BTreeSet<usize>>;

impl<'a> FnBorrowCk<'a> {
    fn new(f: &'a Function) -> FnBorrowCk<'a> {
        let mut consts = HashMap::new();
        for block in &f.blocks {
            for instr in &block.instrs {
                if let InstrKind::Const {
                    dst,
                    val: ConstVal::Int(v),
                } = &instr.kind
                {
                    consts.insert(dst.0, *v);
                }
            }
        }
        let mut ck = FnBorrowCk {
            f,
            consts,
            loans: Vec::new(),
            loan_of_dst: HashMap::new(),
            loans_by_carrier: HashMap::new(),
            carrier: Vec::new(),
            loans_on: HashMap::new(),
            class: Vec::new(),
            loaded_ref: HashMap::new(),
            structs: None,
            tables: None,
        };
        ck.loaded_ref = ck.loaded_ref_slots();
        ck.collect_loans();
        ck
    }

    /// Resolve a borrow's place to the abstract place the loan is on: a concrete
    /// slot-rooted place directly, or a reborrow `Deref(v)` to the reference slot
    /// `v` was loaded from (modeled as a whole-slot loan). `None` if a deref root
    /// is not an attributable reborrow source (the verifier rejects that).
    fn borrow_abs(&self, place: &Place) -> Option<AbsPlace> {
        match &place.root {
            PlaceRoot::Slot(s) => Some(self.abstract_place(s.0, &place.proj)),
            // The projection after the dereference is kept, relative to the
            // reference slot (ADR 0144): `&(*r).f0` is a loan on `r` at
            // `[f0]`. Any load of `r` itself (empty path) still overlaps it,
            // so an exclusive loan through `r` blocks every use of `r`.
            PlaceRoot::Deref(v) => self
                .loaded_ref
                .get(&v.0)
                .map(|&slot| self.abstract_place(slot, &place.proj)),
        }
    }

    fn abstract_place(&self, slot: u32, proj: &[Proj]) -> AbsPlace {
        let path = proj
            .iter()
            .map(|p| match p {
                Proj::Field(i) => PathElem::Field(*i),
                Proj::Index { index, .. } => PathElem::Index(self.consts.get(&index.0).copied()),
            })
            .collect();
        AbsPlace { slot, path }
    }

    /// Map each value that is a `Load` of a bare reference slot to that slot, so
    /// a reborrow `&mut *r` (`Borrow` of `Deref(v)`, `v = Load(r)`) can be
    /// attributed to the reference slot `r`. The IR verifier guarantees a
    /// reborrow's dereferenced value is exactly such a load.
    fn loaded_ref_slots(&self) -> HashMap<u32, u32> {
        let mut m = HashMap::new();
        for block in &self.f.blocks {
            for instr in &block.instrs {
                if let InstrKind::Load { dst, place } = &instr.kind {
                    if place.proj.is_empty() {
                        if let PlaceRoot::Slot(s) = &place.root {
                            m.insert(dst.0, s.0);
                        }
                    }
                }
            }
        }
        m
    }

    fn collect_loans(&mut self) {
        let mut classes: HashMap<(u32, Vec<PathElem>, bool, bool), usize> = HashMap::new();
        for (bi, block) in self.f.blocks.iter().enumerate() {
            for (ii, instr) in block.instrs.iter().enumerate() {
                // A loan-creating instruction: an explicit `Borrow`, or a byte
                // slice `SliceNew`, which borrows its source buffer **shared**
                // (ADR 0037). A `Borrow` of a concrete slot-rooted place loans
                // that place; a reborrow `&mut *r` (or a slice through a `&bytes`)
                // is modeled as a whole-slot loan on the underlying reference slot
                // `r` — every access through `*r` first loads `r`, so the existing
                // read/write/overlap checks on `r` already enforce exclusivity
                // (ADR 0007).
                let (dst, kind, place) = match &instr.kind {
                    InstrKind::Borrow { dst, kind, place } => (*dst, *kind, place),
                    InstrKind::SliceNew { dst, seq, .. } => (*dst, BorrowKind::Shared, seq),
                    // A sequence-element reference loans the whole sequence of the
                    // given kind (ADR 0039), so growth/mutation while it is live
                    // is rejected.
                    InstrKind::SeqElemRef { dst, kind, seq, .. } => (*dst, *kind, seq),
                    _ => continue,
                };
                let Some(abs) = self.borrow_abs(place) else {
                    continue;
                };
                let carrier = find_carrier(block, ii, dst);
                let id = self.loans.len();
                self.loan_of_dst.insert(dst.0, id);
                if let Some(c) = carrier {
                    self.loans_by_carrier.entry(c).or_default().push(id);
                }
                self.carrier.push(carrier.unwrap_or(NO_SLOT));
                self.loans_on.entry(abs.slot).or_default().insert(id);
                let widened = matches!(place.root, PlaceRoot::Deref(_)) && !place.proj.is_empty();
                let key = (
                    abs.slot,
                    abs.path.clone(),
                    matches!(kind, BorrowKind::Mut),
                    widened,
                );
                self.class.push(*classes.entry(key).or_insert(id));
                self.loans.push(Loan {
                    kind,
                    place: abs,
                    span: instr.span,
                    block: bi,
                    instr: ii,
                    widened,
                });
            }
        }
    }

    // ----- dataflow ------------------------------------------------------

    fn predecessors(&self) -> Vec<Vec<usize>> {
        let n = self.f.blocks.len();
        let mut preds = vec![Vec::new(); n];
        for (bi, block) in self.f.blocks.iter().enumerate() {
            for succ in successors(&block.term.kind) {
                preds[succ].push(bi);
            }
        }
        preds
    }

    /// Whether a value of type `ty` can contain a borrow (ADR 0187).
    fn may_hold_borrow(&self, ty: &cave_sema::ty::Ty) -> bool {
        self.may_hold_borrow_in(ty, &mut HashSet::new())
    }

    fn may_hold_borrow_in(&self, ty: &cave_sema::ty::Ty, seen: &mut HashSet<String>) -> bool {
        use cave_sema::ty::Ty;
        match ty {
            Ty::Ref { .. } | Ty::ByteSlice => true,
            Ty::Array(e, _) | Ty::Seq(e) => self.may_hold_borrow_in(e, seen),
            Ty::Struct(n) | Ty::Enum(n) => {
                let Some((structs, enums)) = self.tables else {
                    return true;
                };
                if !seen.insert(n.clone()) {
                    return false;
                }
                let fields: Vec<Ty> = match ty {
                    Ty::Struct(_) => match structs.get(n) {
                        Some(d) => d.fields.iter().map(|f| f.ty.clone()).collect(),
                        None => return true,
                    },
                    _ => match enums.get(n) {
                        Some(d) => d.variants.iter().flat_map(|v| v.fields.clone()).collect(),
                        None => return true,
                    },
                };
                fields.iter().any(|f| self.may_hold_borrow_in(f, seen))
            }
            _ => false,
        }
    }

    /// The loans a read of `place` may yield: those held by its root slot,
    /// or, through a reference, those its referents hold. The reference's
    /// own loan is not among them: the value read is a copy of the
    /// referent's contents, which never contain the reference.
    fn read_taint(&self, place: &Place, h: &Holders, taint: &Taint) -> Vec<usize> {
        match &place.root {
            PlaceRoot::Slot(s) => held_by(h, s.0).collect(),
            PlaceRoot::Deref(v) => self.referent_contents(v, h, taint),
        }
    }

    /// The loans held by the referents of the reference value `v`.
    fn referent_contents(&self, v: &ValueId, h: &Holders, taint: &Taint) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        if let Some(t) = taint.get(&v.0) {
            for &l in t {
                let slot = self.loans[l].place.slot;
                // A reborrow's loan is on the reference slot, which holds the
                // loan on the referent; the reborrow carries that loan too, so
                // the referent's contents come from it (review G, f1).
                if self.is_ref_slot(slot) {
                    continue;
                }
                out.extend(held_by(h, slot));
            }
        }
        out
    }

    /// What a value passed on may bring into what it is stored in: a
    /// reference brings its referents' contents (a reference itself is never
    /// stored inside a value); any other value, the loans it carries.
    fn contents(&self, v: &ValueId, h: &Holders, taint: &Taint) -> Vec<usize> {
        if matches!(self.f.value_ty(*v), cave_sema::ty::Ty::Ref { .. }) {
            self.referent_contents(v, h, taint)
        } else {
            taint
                .get(&v.0)
                .map(|t| t.iter().copied().collect())
                .unwrap_or_default()
        }
    }

    /// The slots a write to `place` stores into: its root slot, or, through
    /// a reference, the referents of the loans it carries (`ESCAPED` when
    /// none is known, as for a parameter).
    fn write_holders(&self, place: &Place, taint: &Taint) -> Vec<u32> {
        match &place.root {
            PlaceRoot::Slot(s) => vec![s.0],
            PlaceRoot::Deref(v) => {
                // A loan on a reference slot (a reborrow, `&mut r.f`,
                // `&mut r[i]`) is not a referent: the reference's own referent
                // is, and the value carries that loan too when it is local.
                // With none, the referent is the caller's (review H).
                let slots: Vec<u32> = taint
                    .get(&v.0)
                    .map(|t| {
                        t.iter()
                            .map(|&l| self.loans[l].place.slot)
                            .filter(|&slot| !self.is_ref_slot(slot))
                            .collect()
                    })
                    .unwrap_or_default();
                if slots.is_empty() {
                    vec![ESCAPED]
                } else {
                    slots
                }
            }
        }
    }

    /// One instruction's effect on the holders (ADR 0187):
    /// * a borrow creates its loan, held by its carrier slot;
    /// * a value that can hold a borrow carries the loans of its operands and
    ///   of the places it reads;
    /// * a store (or push/set) of such a value makes the written slot a holder;
    ///   a store to a whole slot first ends what it held;
    /// * a slot's `StorageDead` ends what it holds.
    fn step(&self, instr: &Instr, h: &mut Holders, taint: &mut Taint) {
        let carried = |taint: &Taint, v: &ValueId| -> Vec<usize> {
            taint
                .get(&v.0)
                .map(|t| t.iter().copied().collect())
                .unwrap_or_default()
        };
        match &instr.kind {
            InstrKind::Borrow { dst, place, .. }
            | InstrKind::SliceNew {
                dst, seq: place, ..
            }
            | InstrKind::SeqElemRef {
                dst, seq: place, ..
            } => {
                if let Some(&id) = self.loan_of_dst.get(&dst.0) {
                    let carrier = self.carrier_of(id);
                    h.insert((carrier, id));
                    let mut t: std::collections::BTreeSet<usize> = [id].into();
                    // A slice through `&bytes` also carries what the
                    // reference does.
                    if let PlaceRoot::Deref(v) = &place.root {
                        t.extend(carried(taint, v));
                    }
                    taint.insert(dst.0, t);
                }
            }
            InstrKind::StorageDead(s) => {
                // What it holds ends; so do loans *on* it that something
                // still holds (`check_outlives` reported them), so one error
                // does not cascade.
                release(h, s.0);
                if let Some(on) = self.loans_on.get(&s.0) {
                    h.retain_loans(|l| !on.contains(&l));
                }
            }
            InstrKind::Store { place, src } => {
                let t = carried(taint, src);
                if place.proj.is_empty() {
                    if let PlaceRoot::Slot(s) = &place.root {
                        release(h, s.0);
                    }
                }
                for slot in self.write_holders(place, taint) {
                    for &l in &t {
                        h.insert((slot, self.held_as(l, slot)));
                    }
                }
            }
            InstrKind::SeqPush { seq, value } | InstrKind::SeqSet { seq, value, .. } => {
                let t = carried(taint, value);
                for slot in self.write_holders(seq, taint) {
                    for &l in &t {
                        h.insert((slot, self.held_as(l, slot)));
                    }
                }
            }
            // A call may store any argument's contents through a `&mut`
            // argument whose referent can hold a borrow (`set(&mut keep,
            // O::Some(c[0:1]))`): that referent then holds them. Its result
            // carries every argument's contents.
            InstrKind::Call { dst, args, .. } => {
                let all: Vec<Vec<usize>> =
                    args.iter().map(|a| self.contents(a, h, taint)).collect();
                for (k, a) in args.iter().enumerate() {
                    let cave_sema::ty::Ty::Ref {
                        mutable: true,
                        inner,
                    } = self.f.value_ty(*a)
                    else {
                        continue;
                    };
                    if !self.may_hold_borrow(inner) {
                        continue;
                    }
                    let place = Place {
                        root: PlaceRoot::Deref(*a),
                        proj: Vec::new(),
                    };
                    let holders = self.write_holders(&place, taint);
                    for (m, c) in all.iter().enumerate() {
                        if m == k {
                            continue;
                        }
                        for &l in c {
                            for &slot in &holders {
                                if self.loans[l].place.slot != slot {
                                    h.insert((slot, self.held_as(l, slot)));
                                }
                            }
                        }
                    }
                }
                if let Some(d) = dst {
                    if self.may_hold_borrow(self.f.value_ty(*d)) {
                        let t: std::collections::BTreeSet<usize> =
                            all.into_iter().flatten().collect();
                        if !t.is_empty() {
                            taint.insert(d.0, t);
                        }
                    }
                }
            }
            kind => {
                let Some(dst) = instr_dst(kind) else {
                    return;
                };
                if !self.may_hold_borrow(self.f.value_ty(dst)) {
                    return;
                }
                let mut t: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
                for v in crate::verify::instr_uses(kind) {
                    t.extend(self.contents(&v, h, taint));
                }
                let read = match kind {
                    InstrKind::Load { place, .. } | InstrKind::Move { place, .. } => Some(place),
                    InstrKind::SeqGet { seq, .. } | InstrKind::SeqPop { seq, .. } => Some(seq),
                    _ => None,
                };
                if let Some(p) = read {
                    t.extend(self.read_taint(p, h, taint));
                }
                if !t.is_empty() {
                    taint.insert(dst.0, t);
                }
            }
        }
    }

    fn is_ref_slot(&self, slot: u32) -> bool {
        matches!(
            self.f.slots.get(slot as usize).map(|s| &s.ty),
            Some(cave_sema::ty::Ty::Ref { .. })
        )
    }

    /// The label for loan `l` in E0414. A loan recorded as its class may stand
    /// for a later borrow of the same place (review G).
    fn borrow_label(&self, l: usize) -> &'static str {
        let class = self.class[l];
        if l == class && self.class.iter().filter(|&&c| c == class).count() > 1 {
            "borrowed here (or by a later borrow of the same place)"
        } else {
            "borrowed here"
        }
    }

    /// How `slot` records holding loan `l`: exactly when it is `l`'s carrier,
    /// otherwise as `l`'s class.
    fn held_as(&self, l: usize, slot: u32) -> usize {
        if self.carrier_of(l) == slot {
            l
        } else {
            self.class[l]
        }
    }

    fn carrier_of(&self, id: usize) -> u32 {
        self.carrier.get(id).copied().unwrap_or(NO_SLOT)
    }

    /// Apply a block's effect to incoming holders.
    fn transfer(&self, bi: usize, mut h: Holders) -> Holders {
        let mut taint = Taint::new();
        for instr in &self.f.blocks[bi].instrs {
            self.step(instr, &mut h, &mut taint);
        }
        // A borrow held by no slot lives in a value, and values are
        // block-local: it ends with the block. Where it was stored, its
        // holders keep it live.
        release(&mut h, NO_SLOT);
        h
    }

    fn solve(&self) -> Vec<Holders> {
        let n = self.f.blocks.len();
        let preds = self.predecessors();
        let mut in_sets: Vec<Holders> = vec![Holders::new(); n];
        let mut out_sets: Vec<Holders> = vec![Holders::new(); n];
        let mut changed = true;
        while changed {
            changed = false;
            for bi in 0..n {
                let mut inb = Holders::new();
                for &p in &preds[bi] {
                    inb.union_with(&out_sets[p]);
                }
                let outb = self.transfer(bi, inb.clone());
                if inb != in_sets[bi] || outb != out_sets[bi] {
                    in_sets[bi] = inb;
                    out_sets[bi] = outb;
                    changed = true;
                }
            }
        }
        in_sets
    }

    // ----- checks --------------------------------------------------------

    fn run(&self, out: &mut Vec<Diagnostic>) {
        let in_sets = self.solve();
        let mut reported: HashSet<usize> = HashSet::new();
        for (bi, inb) in in_sets.iter().enumerate() {
            let mut h = inb.clone();
            let mut taint = Taint::new();
            let mut live = live_of(&h);
            for instr in &self.f.blocks[bi].instrs {
                self.check_instr(&instr.kind, instr.span, &live, out);
                if let InstrKind::StorageDead(s) = &instr.kind {
                    self.check_outlives(s.0, instr.span, &h, &mut reported, out);
                }
                let changes = matches!(
                    instr.kind,
                    InstrKind::Borrow { .. }
                        | InstrKind::SliceNew { .. }
                        | InstrKind::SeqElemRef { .. }
                        | InstrKind::StorageDead(_)
                        | InstrKind::Store { .. }
                        | InstrKind::SeqPush { .. }
                        | InstrKind::SeqSet { .. }
                );
                self.step(instr, &mut h, &mut taint);
                if changes {
                    live = live_of(&h);
                }
            }
            if let TermKind::Return(ret) = &self.f.blocks[bi].term.kind {
                self.check_escape(
                    ret.as_ref(),
                    self.f.blocks[bi].term.span,
                    &h,
                    &taint,
                    &mut reported,
                    out,
                );
            }
        }
    }

    /// Review G of ADR 0187: a borrow made in this function never leaves it.
    /// Only a generic instance can try (a `T` that is an enum of slices): its
    /// result, or a place behind a reference parameter, would hold a view of
    /// a local or of a parameter's referent, and the caller does not see
    /// that borrow. Non-generic code cannot write such a type.
    fn check_escape(
        &self,
        ret: Option<&ValueId>,
        span: Span,
        h: &Holders,
        taint: &Taint,
        reported: &mut HashSet<usize>,
        out: &mut Vec<Diagnostic>,
    ) {
        let mut escaping: Vec<(usize, &str)> = Vec::new();
        if let Some(v) = ret {
            if self.may_hold_borrow(self.f.value_ty(*v)) {
                for l in self.contents(v, h, taint) {
                    escaping.push((l, "the returned value"));
                }
            }
        }
        for (holder, l) in h.iter() {
            if holder == ESCAPED {
                escaping.push((l, "a place behind a reference parameter"));
            }
        }
        for (l, held_by) in escaping {
            if !reported.insert(l) {
                continue;
            }
            let loan = &self.loans[l];
            let owner = self.describe(&AbsPlace {
                slot: loan.place.slot,
                path: Vec::new(),
            });
            // The implicit return of a unit function has no source span; the
            // borrow is where the author can act.
            let at = if span.start == 0 && span.end == 0 {
                loan.span
            } else {
                span
            };
            let mut d = Diagnostic::error(
                codes::OUTLIVES_REFERENT,
                at,
                format!(
                    "a borrow of {owner} leaves `{}`: {held_by} holds it when the function returns",
                    cave_sema::ty::display_name(&self.f.name)
                ),
            );
            if at != loan.span {
                d = d.with_label(loan.span, self.borrow_label(l));
            }
            out.push(d.with_note(
                "a byte slice is a view of its buffer and cannot leave the function \
                     that made it; a generic function's `T` may be moved, copied and \
                     stored, but a slice made inside the function cannot become a `T`",
            ));
        }
    }

    /// ADR 0187: a slot's storage ends while another slot still holds a
    /// borrow of it.
    fn check_outlives(
        &self,
        slot: u32,
        span: Span,
        h: &Holders,
        reported: &mut HashSet<usize>,
        out: &mut Vec<Diagnostic>,
    ) {
        if !self.loans_on.contains_key(&slot) {
            return;
        }
        // A loan *through* a reference is modelled on the reference slot
        // (ADR 0036); the value also carries the loan on the referent itself
        // (or the referent outlives the function, for a parameter), so the
        // reference slot's own end is never the dangling one.
        if matches!(
            self.f.slots.get(slot as usize).map(|s| &s.ty),
            Some(cave_sema::ty::Ty::Ref { .. })
        ) {
            return;
        }
        for (holder, l) in h.iter() {
            let loan = &self.loans[l];
            if loan.place.slot != slot || holder == slot || holder == NO_SLOT {
                continue;
            }
            // A compiler temporary (a `match` subject, a call argument) is
            // never read after its construct ends, so it cannot use a dangling
            // borrow; only a named binding can.
            if holder != ESCAPED
                && self
                    .f
                    .slots
                    .get(holder as usize)
                    .map_or(true, |s| s.name.is_none())
            {
                continue;
            }
            if !reported.insert(l) {
                continue;
            }
            let owner = self.describe(&AbsPlace {
                slot,
                path: Vec::new(),
            });
            let held_by = if holder == ESCAPED {
                "a place behind a reference".to_string()
            } else {
                format!(
                    "`{}`",
                    self.describe(&AbsPlace {
                        slot: holder,
                        path: Vec::new()
                    })
                    .trim_matches('`')
                )
            };
            out.push(
                Diagnostic::error(
                    codes::OUTLIVES_REFERENT,
                    span,
                    format!(
                        "{owner} does not live long enough: {held_by} still holds a borrow of it here"
                    ),
                )
                .with_label(loan.span, self.borrow_label(l))
                .with_note(
                    "a byte slice is a view of its buffer; keep the slice in the buffer's \
                     scope, or declare the buffer in an outer scope",
                ),
            );
        }
    }

    fn check_instr(
        &self,
        kind: &InstrKind,
        span: Span,
        live: &HashSet<usize>,
        out: &mut Vec<Diagnostic>,
    ) {
        match kind {
            InstrKind::Borrow {
                kind: bk, place, ..
            } => self.check_create_borrow(*bk, place, span, live, out),
            // Forming a byte slice borrows its source buffer shared (ADR 0037),
            // so it conflicts with a live exclusive loan exactly like a `&buf`.
            InstrKind::SliceNew { seq, .. } => {
                self.check_create_borrow(BorrowKind::Shared, seq, span, live, out)
            }
            // A sequence-element reference borrows the whole sequence (ADR 0039).
            InstrKind::SeqElemRef { kind, seq, .. } => {
                self.check_create_borrow(*kind, seq, span, live, out)
            }
            InstrKind::Store { place, .. } => {
                self.check_write(place, span, live, out, "assign to");
            }
            // Sequence mutations and the explicit relocation effect are writes to
            // the sequence place: no borrow into it may be live across them.
            InstrKind::SeqPush { seq, .. }
            | InstrKind::SeqSet { seq, .. }
            | InstrKind::SeqSwap { seq, .. }
            | InstrKind::SeqPop { seq, .. } => {
                self.check_write(seq, span, live, out, "modify");
            }
            InstrKind::MayInvalidate { place } => {
                self.check_write(place, span, live, out, "grow");
            }
            // A move consumes the value; no borrow into it may be live.
            InstrKind::Move { place, .. } => {
                self.check_write(place, span, live, out, "move");
            }
            InstrKind::Load { place, .. } => {
                self.check_read(place, span, live, out);
            }
            // Reading the length or an element reads the sequence place.
            InstrKind::SeqLen { seq, .. } | InstrKind::SeqGet { seq, .. } => {
                self.check_read(seq, span, live, out);
            }
            // UTF-8 validation reads the byte buffer without consuming it.
            InstrKind::Utf8Valid { bytes, .. } | InstrKind::Utf8Check { bytes } => {
                self.check_read(bytes, span, live, out);
            }
            _ => {}
        }
    }

    /// Creating a borrow of kind `bk` on `place`: rejected if a live loan on an
    /// overlapping place conflicts (either is exclusive). Shared with `SliceNew`,
    /// whose loan is shared.
    fn check_create_borrow(
        &self,
        bk: BorrowKind,
        place: &Place,
        span: Span,
        live: &HashSet<usize>,
        out: &mut Vec<Diagnostic>,
    ) {
        let Some(q) = self.borrow_abs(place) else {
            return;
        };
        let direct = matches!(place.root, PlaceRoot::Slot(_));
        for id in in_order(live) {
            let m = &self.loans[id];
            let conflicts = matches!(bk, BorrowKind::Mut) || matches!(m.kind, BorrowKind::Mut);
            let Some(conservative) = overlap_reason(&m.place, &q) else {
                continue;
            };
            if conflicts {
                let mut d = Diagnostic::error(
                    codes::CONFLICT_BORROW,
                    span,
                    format!(
                        "cannot borrow {} as {} because {} is already borrowed",
                        self.describe(&q),
                        kind_word(bk),
                        self.describe(&m.place),
                    ),
                )
                .with_label(
                    m.span,
                    format!(
                        "{} borrow of {} starts here",
                        kind_word(m.kind),
                        self.describe(&m.place)
                    ),
                )
                .with_note(borrow_conflict_note(bk, m.kind))
                .with_note(region_note());
                for n in disjointness_notes(conservative, m.widened && direct, &m.place, &q) {
                    d = d.with_note(n);
                }
                out.push(d);
                break;
            }
        }
    }

    /// A write to `place`: conflicts with any live loan overlapping it.
    fn check_write(
        &self,
        place: &Place,
        span: Span,
        live: &HashSet<usize>,
        out: &mut Vec<Diagnostic>,
        verb: &str,
    ) {
        // A write through a reference (`store (*%v).f`, `seq_push (*%v)`,
        // `may_invalidate (*%v)`) is checked against the loans on the
        // reference slot `%v` was loaded from (ADR 0144). A shared loan made
        // through the same reference (`let a = &r[0]`) must block growth or
        // a write through `r`: the load of `r` is only a read, which a
        // shared loan permits.
        let (q, direct) = match &place.root {
            PlaceRoot::Slot(s) => (self.abstract_place(s.0, &place.proj), true),
            PlaceRoot::Deref(_) => match self.borrow_abs(place) {
                Some(q) => (q, false),
                None => return,
            },
        };
        for id in in_order(live) {
            let m = &self.loans[id];
            let Some(conservative) = overlap_reason(&m.place, &q) else {
                continue;
            };
            // One statement can lower to several writes of the same place
            // (`push` is a `MayInvalidate` then a `SeqPush`): report the
            // conflict with this loan once, as the first (most specific)
            // write (A2 evaluation, 2026-12).
            if out.iter().any(|d| {
                d.id == codes::ASSIGN_WHILE_BORROWED
                    && d.primary == span
                    && d.labels.first().is_some_and(|l| l.span == m.span)
            }) {
                break;
            }
            // Through a reference, the load of `r` inside this statement may
            // already have reported this loan (an exclusive loan conflicts
            // with any use of `r`): report it once.
            if !direct && self.reported_through(out, span, q.slot) {
                break;
            }
            let mut d = Diagnostic::error(
                codes::ASSIGN_WHILE_BORROWED,
                span,
                format!("cannot {verb} {} because it is borrowed", self.describe(&q)),
            )
            .with_label(
                m.span,
                format!(
                    "{} borrow of {} is still live",
                    kind_word(m.kind),
                    self.describe(&m.place)
                ),
            )
            .with_note(region_note());
            for n in disjointness_notes(conservative, m.widened && direct, &m.place, &q) {
                d = d.with_note(n);
            }
            out.push(d);
            break;
        }
    }

    /// A read of `place`: conflicts only with a live exclusive (`&mut`) loan.
    fn check_read(
        &self,
        place: &Place,
        span: Span,
        live: &HashSet<usize>,
        out: &mut Vec<Diagnostic>,
    ) {
        // A read through a reference (`load (*%v).f`) is checked against the
        // loans on the reference slot `%v` was loaded from, as a write is
        // (ADR 0144). Lowering loads `r` afresh for each use, and that load
        // is itself checked; this covers IR that reuses one load of `r`
        // after an exclusive loan through it (the open item of ADR 0144).
        let (q, direct) = match &place.root {
            PlaceRoot::Slot(s) => (self.abstract_place(s.0, &place.proj), true),
            PlaceRoot::Deref(_) => match self.borrow_abs(place) {
                Some(q) => (q, false),
                None => return,
            },
        };
        for id in in_order(live) {
            let m = &self.loans[id];
            if !matches!(m.kind, BorrowKind::Mut) {
                continue;
            }
            let Some(conservative) = overlap_reason(&m.place, &q) else {
                continue;
            };
            // The load of `r` in this statement may already have reported
            // this loan: report it once.
            if !direct && self.reported_through(out, span, q.slot) {
                break;
            }
            let mut d = Diagnostic::error(
                codes::USE_WHILE_MUT_BORROWED,
                span,
                format!(
                    "cannot use {} because it is mutably borrowed",
                    self.describe(&q)
                ),
            )
            .with_label(
                m.span,
                format!(
                    "exclusive borrow of {} is still live",
                    self.describe(&m.place)
                ),
            )
            .with_note(region_note());
            for n in disjointness_notes(conservative, m.widened && direct, &m.place, &q) {
                d = d.with_note(n);
            }
            out.push(d);
            break;
        }
    }

    /// Whether a diagnostic inside this statement's span already reports a
    /// loan on reference slot `slot`: the statement's load of `r` overlaps
    /// every loan through `r`, so a read or write through `*r` adds nothing
    /// (review of 45419c3: with `&mut r.x` and `&mut r.y` live, the load
    /// labelled one and the access through `*r` reported the other).
    fn reported_through(&self, out: &[Diagnostic], span: Span, slot: u32) -> bool {
        out.iter().any(|d| {
            d.primary.start >= span.start
                && d.primary.end <= span.end
                && d.labels.first().is_some_and(|l| {
                    self.loans
                        .iter()
                        .any(|ln| ln.span == l.span && ln.place.slot == slot)
                })
        })
    }

    /// Render a place as `` `name`.f0[2] `` for diagnostics.
    fn describe(&self, p: &AbsPlace) -> String {
        let base = self
            .f
            .slots
            .get(p.slot as usize)
            .and_then(|s| s.name.clone())
            .unwrap_or_else(|| format!("_{}", p.slot));
        let mut s = base;
        // The type at the current point of the path, to name fields; a
        // reference is looked through, as the source writes `r.x` for `(*r).x`.
        let mut ty = self
            .structs
            .and_then(|_| self.f.slots.get(p.slot as usize))
            .map(|s| s.ty.clone());
        for e in &p.path {
            while let Some(cave_sema::ty::Ty::Ref { inner, .. }) = &ty {
                ty = Some((**inner).clone());
            }
            match e {
                PathElem::Field(i) => {
                    let field = match (&ty, self.structs) {
                        (Some(cave_sema::ty::Ty::Struct(name)), Some(t)) => t
                            .get(name)
                            .and_then(|d| d.fields.get(*i as usize))
                            .map(|fd| (fd.name.clone(), fd.ty.clone())),
                        _ => None,
                    };
                    match field {
                        Some((name, fty)) => {
                            s.push('.');
                            s.push_str(&name);
                            ty = Some(fty);
                        }
                        None => {
                            s.push_str(&format!(".f{i}"));
                            ty = None;
                        }
                    }
                    continue;
                }
                PathElem::Index(_) => {
                    ty = match &ty {
                        Some(cave_sema::ty::Ty::Array(e, _)) | Some(cave_sema::ty::Ty::Seq(e)) => {
                            Some((**e).clone())
                        }
                        _ => None,
                    };
                }
            }
            match e {
                PathElem::Field(_) => {}
                PathElem::Index(Some(n)) => s.push_str(&format!("[{n}]")),
                PathElem::Index(None) => s.push_str("[_]"),
            }
        }
        format!("`{s}`")
    }
}

fn kind_word(k: BorrowKind) -> &'static str {
    match k {
        BorrowKind::Shared => "shared (`&`)",
        BorrowKind::Mut => "exclusive (`&mut`)",
    }
}

fn region_note() -> String {
    "the borrow is held until the end of its enclosing scope (Cave uses lexical \
     borrow lifetimes); end the borrow earlier by limiting it to a smaller block \
     `{ ... }`, or do this operation before the borrow is created"
        .to_string()
}

/// Notes distinguishing an inherent conflict from a conservative one, and
/// explaining why disjointness could not be proven.
fn disjointness_notes(
    conservative: bool,
    widened: bool,
    _a: &AbsPlace,
    _b: &AbsPlace,
) -> Vec<String> {
    // A borrow made through a reference covers the whole reference here (its
    // projection is dropped), so whether the accesses overlap was not checked:
    // never call this inherent (ADR 0142).
    if widened {
        return vec![
            "this rejection may be conservative: a borrow made through a reference \
             (such as `&mut r.f[i]` with `r: &mut S`) is treated as covering \
             everything the reference reaches, so any use of the reference while it is \
             live is rejected, even of a different field"
                .to_string(),
            "end the borrow sooner, in a smaller block `{ ... }`, or do this access \
             before creating the borrow"
                .to_string(),
        ];
    }
    if conservative {
        vec![
            "this is a conservative rejection: the two accesses use a dynamic array \
             index, and the compiler cannot prove they refer to different elements"
                .to_string(),
            "restructure so the indices are compile-time constants, or so the borrow \
             does not overlap this access"
                .to_string(),
        ]
    } else {
        vec![
            "the two accesses refer to the same storage (or one contains the other), \
             so this conflict is inherent, not a conservative approximation"
                .to_string(),
        ]
    }
}

/// The value an instruction defines, if any.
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
        | InstrKind::SeqNew { dst, .. }
        | InstrKind::SeqLen { dst, .. }
        | InstrKind::SeqGet { dst, .. }
        | InstrKind::SeqPop { dst, .. }
        | InstrKind::SliceNew { dst, .. }
        | InstrKind::SliceSub { dst, .. }
        | InstrKind::SeqElemRef { dst, .. }
        | InstrKind::SliceLen { dst, .. }
        | InstrKind::SliceGet { dst, .. }
        | InstrKind::ConstStr { dst, .. }
        | InstrKind::MakeEnum { dst, .. }
        | InstrKind::EnumTag { dst, .. }
        | InstrKind::EnumField { dst, .. }
        | InstrKind::Cast { dst, .. }
        | InstrKind::FileAdopt { dst, .. }
        | InstrKind::FileIntoFd { dst, .. } => Some(*dst),
        InstrKind::Call { dst, .. } => *dst,
        InstrKind::Utf8Valid { dst, .. } => Some(*dst),
        _ => None,
    }
}

/// Find the slot a borrow's result is immediately stored into (its carrier).
fn find_carrier(block: &BasicBlock, borrow_idx: usize, dst: ValueId) -> Option<u32> {
    for instr in block.instrs.iter().skip(borrow_idx + 1) {
        if let InstrKind::Store { place, src } = &instr.kind {
            if src.0 == dst.0 && place.proj.is_empty() {
                if let PlaceRoot::Slot(s) = &place.root {
                    return Some(s.0);
                }
            }
        }
    }
    None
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

/// Live loan ids in ascending order, so which conflicting loan a diagnostic
/// names does not depend on hash order (review of 45419c3).
fn in_order(live: &HashSet<usize>) -> Vec<usize> {
    let mut ids: Vec<usize> = live.iter().copied().collect();
    ids.sort_unstable();
    ids
}

/// Do two borrowed places overlap? (Used by property tests; the checker uses
/// [`overlap_reason`] to also report *why*.)
#[cfg(test)]
fn overlap(a: &AbsPlace, b: &AbsPlace) -> bool {
    overlap_reason(a, b).is_some()
}

/// Overlap with a reason: `None` = provably disjoint; `Some(false)` = a
/// *definite* overlap (same or nested storage); `Some(true)` = a *conservative*
/// overlap that could not be proven disjoint because a dynamic array index is
/// involved. Different roots are disjoint; within a root, a prefix relation
/// overlaps, diverging fields or two differing *constant* indices are disjoint,
/// and any dynamic index conservatively overlaps.
fn overlap_reason(a: &AbsPlace, b: &AbsPlace) -> Option<bool> {
    if a.slot != b.slot {
        return None;
    }
    let mut conservative = false;
    for (pa, pb) in a.path.iter().zip(b.path.iter()) {
        match (pa, pb) {
            (PathElem::Field(i), PathElem::Field(j)) if i != j => return None,
            (PathElem::Index(Some(i)), PathElem::Index(Some(j))) if i != j => return None,
            (PathElem::Index(Some(_)), PathElem::Index(Some(_))) => {} // equal constants: precise
            (PathElem::Index(_), PathElem::Index(_)) => conservative = true, // a dynamic index
            _ => {}
        }
    }
    Some(conservative)
}

fn borrow_conflict_note(new: BorrowKind, existing: BorrowKind) -> String {
    match (new, existing) {
        (BorrowKind::Mut, BorrowKind::Mut) => {
            "a place may have only one exclusive `&mut` borrow at a time".into()
        }
        (BorrowKind::Mut, BorrowKind::Shared) => {
            "cannot borrow `&mut` while a shared `&` borrow is live".into()
        }
        (BorrowKind::Shared, BorrowKind::Mut) => {
            "cannot borrow `&` while an exclusive `&mut` borrow is live".into()
        }
        (BorrowKind::Shared, BorrowKind::Shared) => {
            "multiple shared borrows are allowed; this note should not appear".into()
        }
    }
}

#[cfg(test)]
mod proptests {
    //! Deterministic property-based tests for the overlap relation and the
    //! loan dataflow's transfer function, using a std-only seeded RNG. Seeds
    //! are fixed, so any failure is reproducible by re-running the test; the
    //! assertion messages print the offending inputs.

    use super::*;
    use std::collections::HashSet;

    /// SplitMix64 — a tiny deterministic PRNG (no dependencies).
    struct Rng(u64);
    impl Rng {
        fn new(seed: u64) -> Rng {
            Rng(seed)
        }
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next_u64() % n
        }
    }

    fn rand_place(r: &mut Rng) -> AbsPlace {
        // Few slots and small indices to make overlaps common.
        let slot = r.below(3) as u32;
        let depth = r.below(4) as usize;
        let mut path = Vec::new();
        for _ in 0..depth {
            match r.below(3) {
                0 => path.push(PathElem::Field(r.below(3) as u32)),
                1 => path.push(PathElem::Index(Some(r.below(3) as i128))),
                _ => path.push(PathElem::Index(None)),
            }
        }
        AbsPlace { slot, path }
    }

    /// Independent specification of overlap: disjoint only if there is a
    /// witness (different slot, or a diverging field / constant index) in the
    /// common prefix.
    fn spec_overlap(a: &AbsPlace, b: &AbsPlace) -> bool {
        if a.slot != b.slot {
            return false;
        }
        for (pa, pb) in a.path.iter().zip(b.path.iter()) {
            match (pa, pb) {
                (PathElem::Field(i), PathElem::Field(j)) if i != j => return false,
                (PathElem::Index(Some(i)), PathElem::Index(Some(j))) if i != j => return false,
                _ => {}
            }
        }
        true
    }

    #[test]
    fn overlap_is_symmetric_reflexive_and_justified() {
        let mut r = Rng::new(0xCA7E_5EED_0000_0001);
        for i in 0..5000u64 {
            let a = rand_place(&mut r);
            let b = rand_place(&mut r);
            assert_eq!(
                overlap(&a, &b),
                overlap(&b, &a),
                "symmetry failed at iter {i}: {a:?} vs {b:?}"
            );
            assert!(overlap(&a, &a), "reflexivity failed at iter {i}: {a:?}");
            // Disjointness is reported only when justified by the spec.
            assert_eq!(
                overlap(&a, &b),
                spec_overlap(&a, &b),
                "overlap disagrees with spec at iter {i}: {a:?} vs {b:?}"
            );
        }
    }

    #[test]
    fn dynamic_index_conservatively_overlaps() {
        let mut r = Rng::new(0xD17A_D1CE_0000_0002);
        for i in 0..3000u64 {
            let p = rand_place(&mut r);
            if p.path.is_empty() {
                continue;
            }
            let pos = r.below(p.path.len() as u64) as usize;
            if matches!(p.path[pos], PathElem::Index(_)) {
                let mut q = p.clone();
                q.path[pos] = PathElem::Index(None);
                // Making one index dynamic cannot create a disjointness witness.
                assert!(
                    overlap(&p, &q),
                    "dynamic index must overlap at iter {i}: {p:?} vs {q:?}"
                );
            }
        }
    }

    #[test]
    fn genkill_transfer_is_monotone() {
        // A ⊆ B ⇒ (A\kill)∪gen ⊆ (B\kill)∪gen, so merging more predecessors
        // (a larger in-set) never removes a loan — the dataflow is sound and,
        // over a finite lattice with a monotone transfer, converges.
        let mut r = Rng::new(0x3310_1317_0000_0003);
        for _ in 0..3000 {
            let gen: HashSet<usize> = (0..8).filter(|_| r.below(2) == 0).collect();
            let kill: HashSet<usize> = (0..8).filter(|_| r.below(2) == 0).collect();
            let b: HashSet<usize> = (0..8).filter(|_| r.below(2) == 0).collect();
            let a: HashSet<usize> = b.iter().copied().filter(|_| r.below(2) == 0).collect();
            let transfer = |s: &HashSet<usize>| -> HashSet<usize> {
                s.difference(&kill)
                    .copied()
                    .collect::<HashSet<_>>()
                    .union(&gen)
                    .copied()
                    .collect()
            };
            assert!(transfer(&a).is_subset(&transfer(&b)));
        }
    }
}
