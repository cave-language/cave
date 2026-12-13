//! Sequence backing placement (axis 4 of ADR 0004; ADR 0014).
//!
//! Chooses, **statically and per sequence slot**, whether an owning sequence is
//! backed by the conventional heap (one allocation per object/growth) or by a
//! function-scoped **data stack** (a bump arena reclaimed collectively at
//! function exit). There is no runtime dispatch: the choice is a compile-time
//! fact the backend reads to emit specialized operations.
//!
//! The analysis is intraprocedural and conservative. A sequence is data-stack
//! eligible only if it does not escape its frame (the enclosing function):
//!
//! * it is never moved into a `return` or passed by value to a call (ADR 0013
//!   lowers both to a `Move` of the slot whose result flows to `Return`/`Call`);
//! * it is never `&mut`-borrowed (an exclusive borrow could be handed to another
//!   function that grows it in the *wrong* frame);
//! * moves to other local sequence slots join the same placement component and
//!   share the backing.
//!
//! Ineligible sequences are **not errors** — they fall back to heap, which is
//! always valid (ADR 0012). `len`/indexing read only the sequence header and
//! buffer, so they are backing-independent; only `seq_new` (a no-op empty
//! value), `push` (growth), and `drop` (reclamation) are backing-sensitive, and
//! the eligibility rules keep those on statically-known local slots.

use crate::ir::*;
use cave_diagnostics::Span;
use cave_sema::ty::Ty;
use std::collections::{HashMap, HashSet};

/// Which allocator backs a sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeqBacking {
    Heap,
    DataStack,
}

/// The placement strategy requested on the command line (experimental).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    /// Everything on the heap (the default, stable behavior).
    Heap,
    /// **Adaptive (M4.1)**: apply the measured cost model to eligible sites —
    /// data-stack for reclaimed loop temporaries, heap otherwise.
    DataStack,
    /// Force data-stack for *every* eligible site (ignores the cost model).
    /// For measurement/validation of the cost model, not a production mode.
    DataStackAll,
}

/// Why a sequence is **not eligible** for data-stack placement — a property of
/// the program (its ownership/escape facts), independent of the chosen
/// strategy. (M4.0: eligibility is recorded separately from selection so the
/// M4.1 cost model can reason over it without re-deriving placement.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ineligibility {
    /// The sequence escapes its frame (returned or passed by value).
    Escapes,
    /// The sequence is exclusively (`&mut`) borrowed.
    MutBorrowed,
    /// The sequence's buffer did not originate in this frame — a parameter, or
    /// received from a call/other non-local source.
    ForeignBuffer,
}

impl Ineligibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Ineligibility::Escapes => "escapes-frame",
            Ineligibility::MutBorrowed => "mut-borrowed",
            Ineligibility::ForeignBuffer => "foreign-buffer",
        }
    }
}

/// The kind of use responsible for a sequence's ineligibility — the thing to point
/// at when answering "why did this buffer go to the heap?". A reason may have more
/// than one site (e.g. two `&mut` borrows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteKind {
    /// Escape: returned from the function.
    Returned,
    /// Escape: passed by value as a call argument.
    PassedToCall,
    /// Escape: moved out of the frame's view by some other store (conservative).
    MovedOut,
    /// Mut-borrowed: an exclusive (`&mut`) borrow was taken here.
    MutBorrow,
    /// Foreign-buffer: the buffer entered the frame here, from a call result (or
    /// other non-local store).
    CallOrigin,
}

impl SiteKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SiteKind::Returned => "returned",
            SiteKind::PassedToCall => "passed-to-call",
            SiteKind::MovedOut => "moved-out",
            SiteKind::MutBorrow => "mut-borrow",
            SiteKind::CallOrigin => "call-origin",
        }
    }
}

/// A source location responsible for an ineligibility reason.
#[derive(Clone, Copy, Debug)]
pub struct ReasonSite {
    pub span: Span,
    pub kind: SiteKind,
}

/// Why the backend ended up with the selected backing — the *selection* step,
/// which consumes eligibility plus the strategy (and, from M4.1, a cost model).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    /// The strategy did not request data-stack placement (heap is the default).
    StrategyHeap,
    /// Eligible and force-selected for the data stack (DataStackAll).
    EligibleDataStack,
    /// Not eligible, so heap is used as the fallback.
    IneligibleHeap(Ineligibility),
    /// Cost model (M4.1): eligible and chosen for the data stack because it is a
    /// reclaimed loop temporary (measured faster, bounded memory).
    CostModelDataStack,
    /// Cost model (M4.1): eligible but kept on the heap — no measured data-stack
    /// advantage for a long-lived / non-loop sequence (block over-allocation and
    /// abandoned-storage retention make data-stack slower or larger at scale).
    CostModelHeap,
    /// Cost model (M4.2): an eligible loop temporary kept on the heap because it
    /// has **potential growth across iterations** (a push lies on a cycle that
    /// avoids its StorageLive, so elements accumulate across iterations even
    /// under a finite bound). On the data stack such a sequence relocates and,
    /// co-live with another, causes the measured interleaved-growth blowup.
    CostModelHeapGrowth,
}

impl Selection {
    pub fn as_str(self) -> &'static str {
        match self {
            Selection::StrategyHeap => "strategy-heap",
            Selection::EligibleDataStack => "eligible-data-stack",
            Selection::IneligibleHeap(_) => "ineligible-heap-fallback",
            Selection::CostModelDataStack => "cost-model-data-stack (loop temporary)",
            Selection::CostModelHeap => "cost-model-heap (no measured advantage)",
            Selection::CostModelHeapGrowth => {
                "cost-model-heap (potential growth across iterations)"
            }
        }
    }
}

/// A per-allocation-site **decision record** (M4.0): it distinguishes
/// *eligibility* (can this site use the data stack?) from *selection* (what the
/// backend will use, and why). `cave analyze` renders it; M4.1 extends the
/// selection step without touching eligibility.
#[derive(Clone, Debug)]
pub struct SeqDecision {
    pub slot: SlotId,
    pub elem: Ty,
    /// Whether the site is data-stack eligible (program property).
    pub eligible: bool,
    /// If not eligible, why (program property).
    pub ineligibility: Option<Ineligibility>,
    /// The backing the backend will use.
    pub selected: SeqBacking,
    /// Why that backing was selected.
    pub selection: Selection,
    /// Source span of the allocation site (the `seq_new` that created this
    /// buffer), when known — the "this buffer" a `cave analyze` query names by
    /// `FILE:LINE`. `None` for a buffer that has no local `seq_new` (a parameter
    /// or call-result slot).
    pub alloc_span: Option<Span>,
    /// Source location(s) responsible for the ineligibility reason: the escaping
    /// use(s) for `Escapes`, the `&mut` borrow site(s) for `MutBorrowed`, or the
    /// origin for `ForeignBuffer` when one can be traced. Empty when eligible or
    /// when no site can be attributed.
    pub sites: Vec<ReasonSite>,
}

/// Placement for one function.
#[derive(Clone, Debug)]
pub struct FnPlacement {
    /// Backing per slot id (non-sequence slots are `Heap` and unused).
    backing: Vec<SeqBacking>,
    /// Whether the function needs a data-stack frame in the backend.
    pub uses_frame: bool,
    /// Per-allocation-site decision records (sequence slots only).
    pub decisions: Vec<SeqDecision>,
}

impl FnPlacement {
    pub fn backing(&self, slot: SlotId) -> SeqBacking {
        self.backing
            .get(slot.0 as usize)
            .copied()
            .unwrap_or(SeqBacking::Heap)
    }
}

/// Placement for a whole program, indexed by function position.
#[derive(Clone, Debug)]
pub struct Placement {
    per_fn: Vec<FnPlacement>,
}

impl Placement {
    pub fn function(&self, idx: usize) -> &FnPlacement {
        &self.per_fn[idx]
    }
}

/// Plan sequence placement for every function under a strategy.
pub fn plan(program: &Program, strategy: Strategy) -> Placement {
    Placement {
        per_fn: program
            .functions
            .iter()
            .map(|f| plan_fn(f, strategy))
            .collect(),
    }
}

fn plan_fn(f: &Function, strategy: Strategy) -> FnPlacement {
    let n = f.slots.len();
    // "Sequence-like" owning buffers — `[T]`, `bytes`, and `str` — all use the
    // same storage and placement machinery (ADR 0015).
    let is_seq: Vec<bool> = f.slots.iter().map(|s| s.ty.seq_elem().is_some()).collect();
    let is_enum: Vec<bool> = f.slots.iter().map(|s| s.ty.is_enum()).collect();
    let mut backing = vec![SeqBacking::Heap; n];

    // Local enum round-trips (ADR 0035): a sequence moved into a locally-matched
    // enum and back out stays in-frame, so the `MakeEnum` move is not a real
    // escape and the extracted binder is not a foreign buffer. Recognized only
    // when the carrier enum provably does not escape (see `enum_roundtrips`);
    // every unrecognized shape keeps the pre-ADR heap behavior.
    let rt = enum_roundtrips(f, &is_seq, &is_enum);

    // Collect, across the function, the facts the eligibility rules need.
    // Value ids are unique per function, so a single pass over all blocks is
    // enough to connect each `Move`'s result to how it is consumed.
    let mut store_src_to_seq_slot: HashMap<u32, usize> = HashMap::new(); // value -> seq slot
    let mut seq_stores: Vec<(usize, u32)> = Vec::new(); // (seq slot, stored value)
    let mut escaping_values: HashSet<u32> = HashSet::new();
    let mut seqnew_vals: HashSet<u32> = HashSet::new();
    let mut move_dst_vals: HashSet<u32> = HashSet::new();
    let mut moves: Vec<(u32, usize)> = Vec::new(); // (result value, source seq slot)
    let mut mut_borrowed = vec![false; n];
    // Source spans for `cave analyze`'s "why did this buffer go to the heap?"
    // query: where each buffer is allocated, where an escaping value leaves the
    // frame (keyed by the escaped value id), where `&mut` borrows are taken (per
    // slot — a reason can have several), and where a foreign buffer is stored in
    // (keyed by the stored value id).
    let mut seqnew_span: HashMap<u32, Span> = HashMap::new();
    let mut escape_cause: HashMap<u32, ReasonSite> = HashMap::new();
    let mut move_span: HashMap<u32, Span> = HashMap::new();
    let mut mut_borrow_sites: HashMap<usize, Vec<Span>> = HashMap::new();
    let mut store_span_by_val: HashMap<u32, Span> = HashMap::new();
    // A sequence parameter's buffer belongs to the caller, not this frame.
    let mut foreign = vec![false; n];
    for s in &f.params {
        if is_seq[s.0 as usize] {
            foreign[s.0 as usize] = true;
        }
    }

    // Cost model (M4.1): a sequence whose drop (reclamation point) is inside a
    // CFG loop is a reclaimed loop temporary — the one case measurement shows
    // data-stack reliably beats heap. Everything else defaults to heap.
    let loop_blocks = loop_block_set(f);
    let mut dropped_in_loop = vec![false; n];
    let mut drop_if_sites: Vec<(usize, Span)> = Vec::new();
    // For the "grows unbounded" refinement (M4.2): a sequence grows without
    // bound iff a push to it is in a loop that iterates *without re-creating*
    // it — i.e. a cycle through the push block that avoids its StorageLive.
    let mut storage_live_block: HashMap<usize, usize> = HashMap::new();
    let mut push_blocks: Vec<(usize, usize)> = Vec::new(); // (slot, push block)

    for (bi, block) in f.blocks.iter().enumerate() {
        for instr in &block.instrs {
            match &instr.kind {
                InstrKind::StorageLive(s) => {
                    if is_seq[s.0 as usize] {
                        storage_live_block.insert(s.0 as usize, bi);
                    }
                }
                InstrKind::SeqPush { seq, .. } => {
                    if let PlaceRoot::Slot(s) = &seq.root {
                        if is_seq[s.0 as usize] {
                            push_blocks.push((s.0 as usize, bi));
                        }
                    }
                }
                InstrKind::Drop { place } => {
                    if let PlaceRoot::Slot(s) = &place.root {
                        if is_seq[s.0 as usize] && loop_blocks[bi] {
                            dropped_in_loop[s.0 as usize] = true;
                        }
                    }
                }
                InstrKind::DropIf { place, .. } => {
                    // ADR 0181: a buffer moved on some paths only. Keep it on
                    // the heap (always valid) rather than reason about a
                    // conditional data-stack release.
                    if let PlaceRoot::Slot(s) = &place.root {
                        if is_seq[s.0 as usize] {
                            drop_if_sites.push((s.0 as usize, instr.span));
                        }
                    }
                }
                InstrKind::Store { place, src } => {
                    if place.proj.is_empty() {
                        if let PlaceRoot::Slot(s) = &place.root {
                            if is_seq[s.0 as usize] {
                                store_src_to_seq_slot.insert(src.0, s.0 as usize);
                                seq_stores.push((s.0 as usize, src.0));
                                store_span_by_val.insert(src.0, instr.span);
                            }
                        }
                    }
                }
                InstrKind::SeqNew { dst } => {
                    seqnew_vals.insert(dst.0);
                    seqnew_span.insert(dst.0, instr.span);
                }
                InstrKind::Move { dst, place } => {
                    move_dst_vals.insert(dst.0);
                    move_span.insert(dst.0, instr.span);
                    if let PlaceRoot::Slot(s) = &place.root {
                        if is_seq[s.0 as usize] {
                            moves.push((dst.0, s.0 as usize));
                        }
                    }
                }
                InstrKind::Borrow {
                    kind: BorrowKind::Mut,
                    place,
                    ..
                } => {
                    if let PlaceRoot::Slot(s) = &place.root {
                        if is_seq[s.0 as usize] {
                            mut_borrowed[s.0 as usize] = true;
                            mut_borrow_sites
                                .entry(s.0 as usize)
                                .or_default()
                                .push(instr.span);
                        }
                    }
                }
                InstrKind::Call { args, .. } => {
                    for a in args {
                        escaping_values.insert(a.0);
                        escape_cause.entry(a.0).or_insert(ReasonSite {
                            span: instr.span,
                            kind: SiteKind::PassedToCall,
                        });
                    }
                }
                _ => {}
            }
        }
        if let TermKind::Return(Some(v)) = &block.term.kind {
            escaping_values.insert(v.0);
            escape_cause.entry(v.0).or_insert(ReasonSite {
                span: block.term.span,
                kind: SiteKind::Returned,
            });
        }
    }

    // Union-find over sequence slots connected by local moves.
    let mut uf = UnionFind::new(n);
    let mut escaped = vec![false; n];
    // Where each escaping slot leaves the frame (for the analyze query).
    let mut escape_site_by_slot: HashMap<usize, ReasonSite> = HashMap::new();
    for (val, src_slot) in &moves {
        if let Some(&dst_slot) = store_src_to_seq_slot.get(val) {
            uf.union(*src_slot, dst_slot);
        } else if rt.suppress_escape.contains(src_slot) {
            // The move feeds a recognized local enum round-trip (ADR 0035): the
            // buffer stays in-frame and is reclaimed at the extracted binder's
            // drop, so this move is not an escape. The matching extraction
            // unions this slot with that binder below.
        } else if escaping_values.contains(val) {
            escaped[*src_slot] = true;
            if let Some(site) = escape_cause.get(val) {
                escape_site_by_slot.entry(*src_slot).or_insert(*site);
            }
        } else {
            // A moved sequence whose result is not stored into a local sequence
            // slot leaves the frame's view: be conservative and treat it as an
            // escape.
            escaped[*src_slot] = true;
            if let Some(sp) = move_span.get(val) {
                escape_site_by_slot.entry(*src_slot).or_insert(ReasonSite {
                    span: *sp,
                    kind: SiteKind::MovedOut,
                });
            }
        }
    }
    for (s, span) in &drop_if_sites {
        escaped[*s] = true;
        escape_site_by_slot.entry(*s).or_insert(ReasonSite {
            span: *span,
            kind: SiteKind::MovedOut,
        });
    }
    // Join each recognized round-trip's extracted binder with its origin
    // sequence: they alias one physical buffer, so they share one backing.
    for (u_slot, t_slot) in &rt.unions {
        uf.union(*u_slot, *t_slot);
    }

    // The allocation site of each slot: the span of the `seq_new` whose result is
    // stored into it (the "this buffer" a `cave analyze FILE:LINE` query names).
    let mut alloc_span_by_slot: HashMap<usize, Span> = HashMap::new();
    for (slot, val) in &seq_stores {
        if let Some(sp) = seqnew_span.get(val) {
            alloc_span_by_slot.entry(*slot).or_insert(*sp);
        }
    }

    // A store whose source is neither a fresh `seq_new` nor a move from another
    // sequence slot brings in a buffer this frame does not own (a call result, a
    // parameter load, ...), so the slot cannot be data-stack-backed. The store
    // instruction is the traceable origin (where the foreign buffer entered the
    // frame); a buffer that is foreign because it is a *parameter* has no store, so
    // no origin is attributed (reported only when the analysis can trace one).
    let mut foreign_origin_by_slot: HashMap<usize, Span> = HashMap::new();
    for (slot, val) in &seq_stores {
        if !seqnew_vals.contains(val)
            && !move_dst_vals.contains(val)
            && !rt.local_extract_vals.contains(val)
        {
            foreign[*slot] = true;
            if let Some(sp) = store_span_by_val.get(val) {
                foreign_origin_by_slot.entry(*slot).or_insert(*sp);
                // A foreign buffer has no local `seq_new`, so make it queryable by
                // the line where it enters the frame (its binding store).
                alloc_span_by_slot.entry(*slot).or_insert(*sp);
            }
        }
    }

    // --- Eligibility (program property, strategy-independent) ---
    // A component is eligible iff no member escapes, is `&mut`-borrowed, or holds
    // a foreign buffer. Computed once, regardless of the requested strategy.
    let mut comp_reason: HashMap<usize, Ineligibility> = HashMap::new();
    for s in 0..n {
        if !is_seq[s] {
            continue;
        }
        let root = uf.find(s);
        if escaped[s] {
            comp_reason.insert(root, Ineligibility::Escapes);
        } else if foreign[s] {
            comp_reason
                .entry(root)
                .or_insert(Ineligibility::ForeignBuffer);
        } else if mut_borrowed[s] {
            comp_reason
                .entry(root)
                .or_insert(Ineligibility::MutBorrowed);
        }
    }

    // Per-component "is a reclaimed loop temporary": any member dropped in a
    // loop (the cost model's data-stack win condition).
    let mut comp_loop_temp: HashMap<usize, bool> = HashMap::new();
    for s in 0..n {
        if is_seq[s] && dropped_in_loop[s] {
            comp_loop_temp.insert(uf.find(s), true);
        }
    }

    // A sequence has **potential growth across iterations** (M4.2) iff a push to
    // it lies on a cycle that avoids its StorageLive — it is pushed in a loop
    // that iterates without re-creating it, so elements can accumulate across
    // iterations even when the loop bound is finite. Such a sequence relocates
    // repeatedly; co-live with another it causes the interleaved-growth penalty
    // measured at 20x time / 8x RSS, so the cost model keeps it on the heap.
    let mut grows_unbounded = vec![false; n];
    for (s, pb) in &push_blocks {
        if let Some(&lv) = storage_live_block.get(s) {
            if cycle_avoiding(f, *pb, lv) {
                grows_unbounded[*s] = true;
            }
        }
    }
    let mut comp_unbounded: HashMap<usize, bool> = HashMap::new();
    for s in 0..n {
        if is_seq[s] && grows_unbounded[s] {
            comp_unbounded.insert(uf.find(s), true);
        }
    }

    // The source sites responsible for each ineligible component's reason, so a
    // query on any member can point at the use(s) that caused the backing — the
    // escape site for `Escapes`, every `&mut` borrow for `MutBorrowed`, the
    // traceable origin for `ForeignBuffer`. Gathered to match the component's
    // chosen reason (the same priority as `comp_reason`).
    let mut comp_sites: HashMap<usize, Vec<ReasonSite>> = HashMap::new();
    for (s, &seq) in is_seq.iter().enumerate() {
        if !seq {
            continue;
        }
        let root = uf.find(s);
        match comp_reason.get(&root) {
            Some(Ineligibility::Escapes) => {
                if let Some(site) = escape_site_by_slot.get(&s) {
                    comp_sites.entry(root).or_default().push(*site);
                }
            }
            Some(Ineligibility::MutBorrowed) => {
                if let Some(spans) = mut_borrow_sites.get(&s) {
                    let v = comp_sites.entry(root).or_default();
                    for sp in spans {
                        v.push(ReasonSite {
                            span: *sp,
                            kind: SiteKind::MutBorrow,
                        });
                    }
                }
            }
            Some(Ineligibility::ForeignBuffer) => {
                if let Some(sp) = foreign_origin_by_slot.get(&s) {
                    comp_sites.entry(root).or_default().push(ReasonSite {
                        span: *sp,
                        kind: SiteKind::CallOrigin,
                    });
                }
            }
            None => {}
        }
    }
    // Deterministic order (by byte offset) within each component.
    for v in comp_sites.values_mut() {
        v.sort_by_key(|r| r.span.start);
    }

    // --- Selection (eligibility + strategy + M4.1/M4.2 cost model) ---
    let mut decisions = Vec::new();
    for s in 0..n {
        if !is_seq[s] {
            continue;
        }
        let root = uf.find(s);
        let ineligibility = comp_reason.get(&root).copied();
        let eligible = ineligibility.is_none();
        let loop_temp = comp_loop_temp.get(&root).copied().unwrap_or(false);
        let unbounded = comp_unbounded.get(&root).copied().unwrap_or(false);
        let (selected, selection) = match (strategy, ineligibility) {
            (Strategy::Heap, _) => (SeqBacking::Heap, Selection::StrategyHeap),
            (_, Some(r)) => (SeqBacking::Heap, Selection::IneligibleHeap(r)),
            // Force mode: every eligible site goes to the data stack.
            (Strategy::DataStackAll, None) => (SeqBacking::DataStack, Selection::EligibleDataStack),
            // Adaptive (cost model): data-stack only for a reclaimed loop
            // temporary that does not grow unbounded; heap otherwise (measured).
            (Strategy::DataStack, None) => {
                if loop_temp && !unbounded {
                    (SeqBacking::DataStack, Selection::CostModelDataStack)
                } else if loop_temp && unbounded {
                    (SeqBacking::Heap, Selection::CostModelHeapGrowth)
                } else {
                    (SeqBacking::Heap, Selection::CostModelHeap)
                }
            }
        };
        backing[s] = selected;
        let sites = if ineligibility.is_some() {
            comp_sites.get(&root).cloned().unwrap_or_default()
        } else {
            Vec::new()
        };
        decisions.push(SeqDecision {
            slot: SlotId(s as u32),
            elem: f.slots[s].ty.seq_elem().unwrap_or(Ty::Error),
            eligible,
            ineligibility,
            selected,
            selection,
            alloc_span: alloc_span_by_slot.get(&s).copied(),
            sites,
        });
    }

    let uses_frame = backing.contains(&SeqBacking::DataStack);
    FnPlacement {
        backing,
        uses_frame,
        decisions,
    }
}

/// A whole-slot place (no projection) → its slot index.
fn whole_slot(place: &Place) -> Option<usize> {
    if place.proj.is_empty() {
        if let PlaceRoot::Slot(s) = &place.root {
            return Some(s.0 as usize);
        }
    }
    None
}

/// Any place rooted at a slot → its slot index (ignores projection).
fn slot_root(place: &Place) -> Option<usize> {
    if let PlaceRoot::Slot(s) = &place.root {
        Some(s.0 as usize)
    } else {
        None
    }
}

/// The recognized local enum round-trips in one function (ADR 0035).
#[derive(Default)]
struct RoundTrips {
    /// Origin sequence slots whose `MakeEnum` move must not count as an escape.
    suppress_escape: HashSet<usize>,
    /// `EnumField` result values that are recognized extractions into a local
    /// sequence slot (so the slot is not a foreign buffer).
    local_extract_vals: HashSet<u32>,
    /// `(extracted binder slot, origin sequence slot)` — aliased, so unioned.
    unions: Vec<(usize, usize)>,
}

/// Recognize **local enum round-trips** (ADR 0035): a sequence moved into a
/// locally-constructed enum, carried only through in-frame enum slots, consumed
/// by a `match` (never dropped), and moved back out into a local sequence slot.
///
/// The recognizer is a pure *relaxation* of eligibility: it reports a round-trip
/// only when the carrier enum provably does not escape the frame, and on any
/// unrecognized or escaping shape it reports nothing, leaving the sequence on the
/// heap exactly as before. Soundness rests on move-only linearity (each owning
/// value is consumed exactly once — guaranteed by the init/move checker), so the
/// buffer is reachable through one live value at a time and cannot be freed twice
/// or outlive its frame.
fn enum_roundtrips(f: &Function, is_seq: &[bool], is_enum: &[bool]) -> RoundTrips {
    let nslots = f.slots.len();

    // ---- Facts (one pass over the function) ----
    let mut move_src_slot: HashMap<u32, usize> = HashMap::new(); // move result -> source slot
    let mut load_src_slot: HashMap<u32, usize> = HashMap::new(); // load result -> source slot (whole)
    let mut whole_store_val_to_slot: HashMap<u32, usize> = HashMap::new(); // stored value -> dest slot
    let mut whole_stores: Vec<(usize, u32)> = Vec::new(); // (dest slot, stored value)
    let mut whole_store_srcs: HashSet<u32> = HashSet::new();
    let mut proj_store_srcs: HashSet<u32> = HashSet::new(); // stored through a projection
    let mut makeenums: Vec<(u32, Vec<u32>)> = Vec::new(); // (dst, field values)
    let mut makeenum_field_vals: HashSet<u32> = HashSet::new();
    let mut enumfields: Vec<(u32, u32)> = Vec::new(); // (dst, src)
    let mut enumfield_srcs: HashSet<u32> = HashSet::new();
    let mut escaping: HashSet<u32> = HashSet::new(); // call args + return operand
    let mut dropped_any = vec![false; nslots];
    let mut borrowed_any = vec![false; nslots];

    for block in &f.blocks {
        for instr in &block.instrs {
            match &instr.kind {
                InstrKind::Move { dst, place } => {
                    if let Some(s) = whole_slot(place) {
                        move_src_slot.insert(dst.0, s);
                    }
                }
                InstrKind::Load { dst, place } => {
                    if let Some(s) = whole_slot(place) {
                        load_src_slot.insert(dst.0, s);
                    }
                }
                InstrKind::Store { place, src } => {
                    if let Some(s) = whole_slot(place) {
                        whole_store_val_to_slot.insert(src.0, s);
                        whole_stores.push((s, src.0));
                        whole_store_srcs.insert(src.0);
                    } else {
                        proj_store_srcs.insert(src.0);
                    }
                }
                InstrKind::MakeEnum { dst, fields, .. } => {
                    makeenums.push((dst.0, fields.iter().map(|v| v.0).collect()));
                    for v in fields {
                        makeenum_field_vals.insert(v.0);
                    }
                }
                InstrKind::EnumField { dst, src, .. } => {
                    enumfields.push((dst.0, src.0));
                    enumfield_srcs.insert(src.0);
                }
                InstrKind::Call { args, .. } => {
                    for a in args {
                        escaping.insert(a.0);
                    }
                }
                InstrKind::Drop { place } | InstrKind::DropIf { place, .. } => {
                    if let Some(s) = slot_root(place) {
                        dropped_any[s] = true;
                    }
                }
                InstrKind::Borrow { place, .. } => {
                    if let Some(s) = slot_root(place) {
                        borrowed_any[s] = true;
                    }
                }
                _ => {}
            }
        }
        if let TermKind::Return(Some(v)) = &block.term.kind {
            escaping.insert(v.0);
        }
    }

    // ---- Carrier propagation to a fixpoint ----
    // carrier_val[v]  = the origin sequence slot that enum *value* v carries.
    // carrier_slot[e] = the origin sequence slot that enum *slot* e carries.
    // A header *copy* (from a `Load`) is tracked separately: it may be used only
    // to read the tag, never to reach the payload (that would alias the buffer).
    let mut carrier_val: HashMap<u32, usize> = HashMap::new();
    let mut carrier_slot: HashMap<usize, usize> = HashMap::new();
    let mut copy_vals: HashSet<u32> = HashSet::new();
    // Origin sequences disqualified from the round-trip (fall back to heap).
    let mut poison: HashSet<usize> = HashSet::new();

    let poison_add = |poison: &mut HashSet<usize>, o: usize, changed: &mut bool| {
        if poison.insert(o) {
            *changed = true;
        }
    };

    let mut changed = true;
    while changed {
        changed = false;
        // A `MakeEnum` whose single owning field is a sequence moved from a local
        // slot carries that sequence; >1 such field, or a nested enum carrier as
        // a field, disqualifies it.
        for (dst, fields) in &makeenums {
            let seq_origins: Vec<usize> = fields
                .iter()
                .filter_map(|fv| move_src_slot.get(fv).copied().filter(|&s| is_seq[s]))
                .collect();
            for fv in fields {
                if let Some(&o) = carrier_val.get(fv) {
                    poison_add(&mut poison, o, &mut changed); // nested wrapper
                }
            }
            match seq_origins.as_slice() {
                [] => {}
                [o] => match carrier_val.get(dst) {
                    None => {
                        carrier_val.insert(*dst, *o);
                        changed = true;
                    }
                    Some(&prev) if prev != *o => {
                        poison_add(&mut poison, prev, &mut changed);
                        poison_add(&mut poison, *o, &mut changed);
                    }
                    _ => {}
                },
                many => {
                    for &o in many {
                        poison_add(&mut poison, o, &mut changed);
                    }
                }
            }
        }
        // A carrier value stored whole into an enum slot propagates to that slot;
        // a non-carrier value stored there marks the slot ambiguous.
        for (slot, val) in &whole_stores {
            if !is_enum[*slot] {
                continue;
            }
            if let Some(&o) = carrier_val.get(val) {
                match carrier_slot.get(slot) {
                    None => {
                        carrier_slot.insert(*slot, o);
                        changed = true;
                    }
                    Some(&prev) if prev != o => {
                        poison_add(&mut poison, prev, &mut changed);
                        poison_add(&mut poison, o, &mut changed);
                    }
                    _ => {}
                }
            }
        }
        // A move out of a carrier enum slot carries the value on.
        for (res, src) in &move_src_slot {
            if let Some(&o) = carrier_slot.get(src) {
                match carrier_val.get(res) {
                    None => {
                        carrier_val.insert(*res, o);
                        changed = true;
                    }
                    Some(&prev) if prev != o => {
                        poison_add(&mut poison, prev, &mut changed);
                        poison_add(&mut poison, o, &mut changed);
                    }
                    _ => {}
                }
            }
        }
        // A load out of a carrier enum slot is a header copy (tag read only).
        for (res, src) in &load_src_slot {
            if let Some(&o) = carrier_slot.get(src) {
                if !carrier_val.contains_key(res) {
                    carrier_val.insert(*res, o);
                    copy_vals.insert(*res);
                    changed = true;
                }
            }
        }
    }

    // ---- Disqualify carriers that could leave the frame ----
    // Computed after the fixpoint, so `carrier_val` is final: an enum slot that
    // holds a carrier and also received a *non-carrier* store is an ambiguous
    // join (e.g. `Some(seq)` on one path, a foreign enum on another).
    for (slot, val) in &whole_stores {
        if is_enum[*slot] {
            if let Some(&o) = carrier_slot.get(slot) {
                if !carrier_val.contains_key(val) {
                    poison.insert(o);
                }
            }
        }
    }
    for (&slot, &o) in &carrier_slot {
        if dropped_any[slot] || borrowed_any[slot] {
            poison.insert(o); // dropped (would heap-free a frame buffer) or borrowed
        }
    }
    for (&v, &o) in &carrier_val {
        if escaping.contains(&v) || proj_store_srcs.contains(&v) || makeenum_field_vals.contains(&v)
        {
            poison.insert(o); // returned, passed to a call, or nested
        }
        if copy_vals.contains(&v)
            && (enumfield_srcs.contains(&v)
                || whole_store_srcs.contains(&v)
                || escaping.contains(&v)
                || makeenum_field_vals.contains(&v)
                || proj_store_srcs.contains(&v))
        {
            poison.insert(o); // a header copy used for more than reading the tag
        }
    }

    // ---- Report the surviving round-trips ----
    let mut rt = RoundTrips::default();
    for (dst, src) in &enumfields {
        let Some(&o) = carrier_val.get(src) else {
            continue;
        };
        if copy_vals.contains(src) || poison.contains(&o) {
            continue; // a tag copy, or a disqualified carrier
        }
        let Some(&u) = whole_store_val_to_slot.get(dst) else {
            continue; // extraction not captured into a slot
        };
        if !is_seq[u] {
            continue; // not the sequence payload
        }
        rt.unions.push((u, o));
        rt.local_extract_vals.insert(*dst);
        rt.suppress_escape.insert(o);
    }
    rt
}

/// Blocks that lie on a CFG cycle (i.e. inside a loop): a block `b` is in a loop
/// iff it is reachable from one of its own successors. O(V·(V+E)), fine for the
/// small functions Cave lowers today.
fn loop_block_set(f: &Function) -> Vec<bool> {
    let n = f.blocks.len();
    let mut in_loop = vec![false; n];
    for (b, slot) in in_loop.iter_mut().enumerate() {
        // Can we get from b back to b in one or more steps?
        let mut stack: Vec<usize> = succs(&f.blocks[b].term.kind);
        let mut seen = vec![false; n];
        while let Some(x) = stack.pop() {
            if x >= n || seen[x] {
                continue;
            }
            if x == b {
                *slot = true;
                break;
            }
            seen[x] = true;
            stack.extend(succs(&f.blocks[x].term.kind));
        }
    }
    in_loop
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

/// Can `start` reach itself (a cycle) without ever passing through `avoid`? Used
/// to decide whether a push loops independently of the sequence's creation — a
/// push that repeats without re-creating the sequence, so elements can
/// **accumulate across iterations** (potential growth, M4.2). `start == avoid`
/// → false.
fn cycle_avoiding(f: &Function, start: usize, avoid: usize) -> bool {
    if start == avoid {
        return false;
    }
    let n = f.blocks.len();
    let mut seen = vec![false; n];
    let mut stack: Vec<usize> = succs(&f.blocks[start].term.kind);
    while let Some(x) = stack.pop() {
        if x == start {
            return true;
        }
        if x >= n || x == avoid || seen[x] {
            continue;
        }
        seen[x] = true;
        stack.extend(succs(&f.blocks[x].term.kind));
    }
    false
}

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> UnionFind {
        UnionFind {
            parent: (0..n).collect(),
        }
    }
    fn find(&mut self, x: usize) -> usize {
        let mut r = x;
        while self.parent[r] != r {
            r = self.parent[r];
        }
        // path compression
        let mut c = x;
        while self.parent[c] != r {
            let next = self.parent[c];
            self.parent[c] = r;
            c = next;
        }
        r
    }
    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.parent[ra] = rb;
        }
    }
}

impl SeqBacking {
    pub fn as_str(self) -> &'static str {
        match self {
            SeqBacking::Heap => "heap",
            SeqBacking::DataStack => "data-stack",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lower_module;

    /// Lower a program and return the data-stack placement decisions for a named
    /// function, with drops elaborated (so moves/returns are present).
    /// Force mode isolates *eligibility* from the cost model: an eligible site
    /// is selected for data-stack regardless of loop shape.
    fn facts_for(src: &str, func: &str) -> Vec<SeqDecision> {
        linked_decisions(src, func, Strategy::DataStackAll)
    }

    /// Decisions under the adaptive (cost-model) strategy.
    fn adaptive_for(src: &str, func: &str) -> Vec<SeqDecision> {
        linked_decisions(src, func, Strategy::DataStack)
    }

    /// Lower and link a single module (so programs that define enums —
    /// nominal `name::Enum` identity, variant resolution — type-check), elaborate
    /// drops, and return the placement decisions for a function (found by its
    /// linked, qualified name) under `strategy`.
    fn linked_decisions(src: &str, func: &str, strategy: Strategy) -> Vec<SeqDecision> {
        let mut diags = cave_diagnostics::Diagnostics::new();
        let mut ast = cave_syntax::parse(src, &mut diags);
        ast.name = "m".to_string();
        let mut import_map: std::collections::HashMap<(String, String), String> =
            std::collections::HashMap::new();
        import_map.insert(("m".to_string(), "m".to_string()), "m".to_string());
        let combined = cave_sema::link_modules(vec![ast], &import_map, &mut diags);
        let tm = cave_sema::check_module(&combined, &mut diags).expect("type-checks");
        let mut program = lower_module(&tm);
        crate::elaborate_drops(&mut program);
        let placement = plan(&program, strategy);
        let idx = program
            .functions
            .iter()
            .position(|f| f.name == func || f.name.ends_with(&format!("::{func}")))
            .expect("function exists");
        placement.function(idx).decisions.clone()
    }

    fn backing_of(ds: &[SeqDecision], slot: u32) -> (SeqBacking, Option<Ineligibility>) {
        let d = ds.iter().find(|d| d.slot.0 == slot).expect("slot decision");
        (d.selected, d.ineligibility)
    }

    #[test]
    fn local_sequence_is_data_stack_eligible() {
        let facts = facts_for(
            "fn main() -> i32 { var a: [i32] = seq_new()\n push(a, 1)\n print(a[0])\n return 0 }",
            "main",
        );
        assert_eq!(backing_of(&facts, 0).0, SeqBacking::DataStack);
    }

    #[test]
    fn returned_sequence_is_heap() {
        let facts = facts_for(
            "fn f() -> [i32] { var a: [i32] = seq_new()\n push(a, 1)\n return a }
             fn main() -> i32 { return 0 }",
            "f",
        );
        assert_eq!(
            backing_of(&facts, 0),
            (SeqBacking::Heap, Some(Ineligibility::Escapes))
        );
    }

    #[test]
    fn call_result_sequence_is_heap() {
        // `a` receives a buffer allocated by the callee, so it is foreign.
        let facts = facts_for(
            "fn f() -> [i32] { var a: [i32] = seq_new()\n push(a, 1)\n return a }
             fn main() -> i32 { var a: [i32] = f()\n print(a[0])\n return 0 }",
            "main",
        );
        assert_eq!(
            backing_of(&facts, 0),
            (SeqBacking::Heap, Some(Ineligibility::ForeignBuffer))
        );
    }

    #[test]
    fn mut_borrowed_sequence_is_heap() {
        let facts = facts_for(
            "fn g(r: &mut [i32]) { push(r, 9) }
             fn main() -> i32 { var a: [i32] = seq_new()\n push(a, 1)\n g(&mut a)\n print(a[1])\n return 0 }",
            "main",
        );
        assert_eq!(
            backing_of(&facts, 0),
            (SeqBacking::Heap, Some(Ineligibility::MutBorrowed))
        );
    }

    #[test]
    fn moved_local_sequences_share_a_component() {
        // `let b = a` keeps both frame-local and data-stack eligible.
        let facts = facts_for(
            "fn main() -> i32 { var a: [i32] = seq_new()\n push(a, 1)\n var b: [i32] = a\n print(b[0])\n return 0 }",
            "main",
        );
        assert_eq!(backing_of(&facts, 0).0, SeqBacking::DataStack);
        assert_eq!(backing_of(&facts, 1).0, SeqBacking::DataStack);
    }

    #[test]
    fn heap_strategy_leaves_everything_on_heap() {
        let mut diags = cave_diagnostics::Diagnostics::new();
        let ast = cave_syntax::parse(
            "fn main() -> i32 { var a: [i32] = seq_new()\n push(a, 1)\n return 0 }",
            &mut diags,
        );
        let tm = cave_sema::check_module(&ast, &mut diags).unwrap();
        let program = lower_module(&tm);
        let placement = plan(&program, Strategy::Heap);
        let fp = placement.function(0);
        assert!(!fp.uses_frame);
        assert_eq!(fp.decisions[0].selected, SeqBacking::Heap);
    }

    #[test]
    fn cost_model_picks_data_stack_only_for_loop_temporaries() {
        // A per-iteration loop temporary: measured faster on the data stack.
        let loop_tmp = adaptive_for(
            "fn main() -> i32 {
                var acc = 0\n var n = 0
                while n < 10 {
                    var t: [i32] = seq_new()\n push(t, n)
                    acc = acc + t[0]\n n = n + 1
                }
                print(acc)\n return 0
            }",
            "main",
        );
        let t = loop_tmp
            .iter()
            .find(|d| d.eligible)
            .expect("an eligible temp");
        assert_eq!(t.selected, SeqBacking::DataStack);
        assert_eq!(t.selection, Selection::CostModelDataStack);

        // A single long-lived accumulator (dropped at function end): measurement
        // shows heap is as-good-or-better, so the cost model keeps it on heap.
        let accum = adaptive_for(
            "fn main() -> i32 {
                var a: [i32] = seq_new()\n var n = 0
                while n < 10 { push(a, n)\n n = n + 1 }
                print(a[0])\n return 0
            }",
            "main",
        );
        let a = &accum[0];
        assert!(a.eligible, "accumulator is data-stack eligible");
        assert_eq!(a.selected, SeqBacking::Heap);
        assert_eq!(a.selection, Selection::CostModelHeap);
    }

    #[test]
    fn unbounded_growing_loop_temporary_falls_back_to_heap() {
        // A temporary pushed in a nested loop grows unbounded; co-live with
        // another it causes the measured interleaved-growth blowup, so the cost
        // model keeps such temporaries on the heap (M4.2).
        let ds = adaptive_for(
            "fn main() -> i32 {
                var acc: i32 = 0\n var i = 0
                while i < 100 {
                    var a: [i32] = seq_new()\n var b: [i32] = seq_new()
                    var j = 0
                    while j < 100 { push(a, j)\n push(b, j)\n j = j + 1 }
                    acc = acc + a[0] + b[0]\n i = i + 1
                }
                print(acc)\n return 0
            }",
            "main",
        );
        for d in &ds {
            if d.eligible {
                assert_eq!(d.selected, SeqBacking::Heap);
                assert_eq!(d.selection, Selection::CostModelHeapGrowth);
            }
        }

        // A bounded temporary pushed straight-line (even several of them) stays
        // on the data stack — it never relocates.
        let bounded = adaptive_for(
            "fn main() -> i32 {
                var acc: i32 = 0\n var n = 0
                while n < 10 {
                    var a: [i32] = seq_new()\n var b: [i32] = seq_new()
                    push(a, n)\n push(b, n)
                    acc = acc + a[0] + b[0]\n n = n + 1
                }
                print(acc)\n return 0
            }",
            "main",
        );
        let eligible: Vec<_> = bounded.iter().filter(|d| d.eligible).collect();
        assert_eq!(eligible.len(), 2);
        for d in eligible {
            assert_eq!(d.selected, SeqBacking::DataStack);
            assert_eq!(d.selection, Selection::CostModelDataStack);
        }
    }

    #[test]
    fn eligibility_is_recorded_independently_of_selection() {
        // M4.0: under the heap strategy, a data-stack-*eligible* site is still
        // marked eligible (so M4.1's cost model can see the option) even though
        // it is selected onto the heap because the strategy requested it.
        let mut diags = cave_diagnostics::Diagnostics::new();
        let ast = cave_syntax::parse(
            "fn main() -> i32 { var a: [i32] = seq_new()\n push(a, 1)\n print(a[0])\n return 0 }",
            &mut diags,
        );
        let tm = cave_sema::check_module(&ast, &mut diags).unwrap();
        let mut program = lower_module(&tm);
        crate::elaborate_drops(&mut program);
        let placement = plan(&program, Strategy::Heap);
        let d = &placement.function(0).decisions[0];
        assert!(d.eligible, "the site is data-stack eligible");
        assert_eq!(d.ineligibility, None);
        assert_eq!(d.selected, SeqBacking::Heap);
        assert_eq!(d.selection, Selection::StrategyHeap);
    }

    // ----- ADR 0035: local enum round-trip eligibility ---------------------
    // These use a local owning-payload enum (not `std::Option`) so the facts
    // helpers, which type-check without the module loader, resolve it.

    #[test]
    fn enum_round_trip_is_eligible() {
        // A sequence moved into a locally-matched enum and back out stays
        // in-frame: both the origin and the extracted binder are eligible and,
        // under force mode, data-stack — one shared component.
        let facts = facts_for(
            "enum Box { Hold([i32]) }
             fn main() -> i32 {
                var t: [i32] = seq_new()
                push(t, 1)
                push(t, 2)
                var o: Box = Box::Hold(t)
                match o { Hold(u) => { print(len(u)) } }
                return 0
             }",
            "main",
        );
        assert!(!facts.is_empty());
        assert!(
            facts
                .iter()
                .all(|d| d.eligible && d.ineligibility.is_none()),
            "every sequence slot in the round-trip is eligible: {facts:?}"
        );
        assert!(
            facts.iter().all(|d| d.selected == SeqBacking::DataStack),
            "force mode backs the eligible round-trip on the data stack: {facts:?}"
        );
    }

    #[test]
    fn enum_round_trip_in_loop_is_adaptive_data_stack() {
        // A reclaimed loop temporary that round-trips through an enum: the cost
        // model selects the data stack (the measured win, ADR 0035).
        let facts = adaptive_for(
            "enum Box { Hold([i32]) }
             fn main() -> i32 {
                var acc: i32 = 0
                var i = 0
                while i < 10 {
                    var t: [i32] = seq_new()
                    push(t, i)
                    var o: Box = Box::Hold(t)
                    match o { Hold(u) => { acc = acc + len(u) } }
                    i = i + 1
                }
                print(acc)
                return 0
             }",
            "main",
        );
        assert!(facts.iter().any(|d| d.selected == SeqBacking::DataStack));
        assert!(
            facts
                .iter()
                .all(|d| d.eligible && d.selected == SeqBacking::DataStack),
            "the whole round-trip component is data-stack in a loop: {facts:?}"
        );
    }

    #[test]
    fn enum_round_trip_outside_loop_is_cost_model_heap() {
        // Eligible, but not a loop temporary: the unchanged cost model keeps it
        // on the heap (no measured advantage) — eligibility ≠ selection.
        let facts = adaptive_for(
            "enum Box { Hold([i32]) }
             fn main() -> i32 {
                var t: [i32] = seq_new()
                push(t, 1)
                var o: Box = Box::Hold(t)
                match o { Hold(u) => { print(len(u)) } }
                return 0
             }",
            "main",
        );
        assert!(
            facts
                .iter()
                .all(|d| d.eligible && d.selected == SeqBacking::Heap),
            "eligible but heap outside a loop: {facts:?}"
        );
    }

    #[test]
    fn returned_enum_payload_is_heap() {
        // The carrier enum is returned, so the buffer leaves the frame.
        let facts = facts_for(
            "enum Box { Hold([i32]) }
             fn mk() -> Box { var t: [i32] = seq_new()\n push(t, 1)\n return Box::Hold(t) }
             fn main() -> i32 { return 0 }",
            "mk",
        );
        assert!(
            facts
                .iter()
                .all(|d| d.selected == SeqBacking::Heap && !d.eligible),
            "a returned enum payload stays on the heap: {facts:?}"
        );
    }

    #[test]
    fn enum_payload_passed_to_call_is_heap() {
        // The carrier enum is passed by value to a call: it escapes the frame.
        let facts = facts_for(
            "enum Box { Hold([i32]) }
             fn use_box(o: Box) -> i32 { match o { Hold(u) => { return len(u) } } }
             fn main() -> i32 {
                var t: [i32] = seq_new()
                push(t, 1)
                var o: Box = Box::Hold(t)
                print(use_box(o))
                return 0
             }",
            "main",
        );
        assert!(
            facts
                .iter()
                .all(|d| d.selected == SeqBacking::Heap && !d.eligible),
            "an enum payload passed to a call stays on the heap: {facts:?}"
        );
    }

    #[test]
    fn dropped_unmatched_enum_payload_is_heap() {
        // The carrier enum is dropped (never matched): the per-enum destructor
        // would heap-free the payload, so it must stay on the heap.
        let facts = facts_for(
            "enum Box { Hold([i32]) }
             fn main() -> i32 {
                var t: [i32] = seq_new()
                push(t, 1)
                let unused: Box = Box::Hold(t)
                print(0)
                return 0
             }",
            "main",
        );
        assert!(
            facts
                .iter()
                .all(|d| d.selected == SeqBacking::Heap && !d.eligible),
            "a dropped (unmatched) enum payload stays on the heap: {facts:?}"
        );
    }

    #[test]
    fn nested_enum_payload_is_heap() {
        // A nested wrapper (enum inside an enum) is not tracked.
        let facts = facts_for(
            "enum Inner { I([i32]) }
             enum Outer { O(Inner) }
             fn main() -> i32 {
                var t: [i32] = seq_new()
                push(t, 1)
                var o: Outer = Outer::O(Inner::I(t))
                match o { O(inner) => { match inner { I(u) => { print(len(u)) } } } }
                return 0
             }",
            "main",
        );
        assert!(
            facts.iter().all(|d| d.selected == SeqBacking::Heap),
            "a nested enum payload stays on the heap: {facts:?}"
        );
    }
}
