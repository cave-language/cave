//! The initialization & move checker (ADR 0011).
//!
//! A forward dataflow over the CFG tracks, for each slot, whether it is
//! **definitely initialized** (initialized on every path to a point) and
//! whether it **may have been moved**. Every use of a slot requires it to be
//! definitely initialized; a `Move` additionally consumes it (the source
//! becomes uninitialized), and a `Store` of a whole slot (re)initializes it.
//!
//! This composes with the borrow checker: a `Move` is, for aliasing, a
//! destructive read, so moving a borrowed value is rejected by the borrow
//! checker (ADR 0011). Here we only police initialization/move state.
//!
//! In M2/M3.0 no surface type is move-only except `&mut T`, and the frontend
//! always initializes bindings before use, so this pass accepts every current
//! program. It becomes load-bearing when M3.2 introduces owning types that are
//! moved. It is validated now by adversarial IR tests.

use crate::ir::*;
use cave_diagnostics::{codes, Diagnostic, Span};
use cave_sema::ty::Ty;
use std::collections::{HashMap, HashSet};

/// Run the initialization/move checker; returns user diagnostics.
pub fn check_program(program: &Program) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for f in &program.functions {
        FnInitCk { f }.run(&mut out);
    }
    out
}

/// The most sites we list before calling a move "attributed to several paths".
const MAX_MOVE_SITES: usize = 3;

/// Which move(s) could have left a slot moved at a program point — tracked only
/// to point a diagnostic at the move site. It forms a finite lattice (height
/// bounded by `MAX_MOVE_SITES` plus the `Many` top), so including it in the
/// dataflow state keeps the fixpoint terminating while making the set of sites
/// reaching a join complete and deterministic.
#[derive(Clone, PartialEq, Eq)]
enum MoveSite {
    /// Not moved on any path reaching this point.
    None,
    /// Moved, and every move that reaches here is at one of these sites — kept
    /// sorted by span and deduplicated. A single site is confidently attributed.
    Sites(Vec<Site>),
    /// Moved on more distinct sites than we track; too ambiguous to list.
    Many,
}

/// One reaching move, and the loops it reached here around (review BB). A
/// loop is named by its header block; a header is recorded when the state
/// crosses a back edge into it and a block holding a move at this span lies
/// inside that loop (a fixed fact of the IR, `Cfg::moves_at`, so the join
/// stays monotone: review BC), so loops before the move or unrelated to it
/// never count. `some` holds the
/// headers crossed on at least one path from the move to here, `all` those
/// crossed on every such path (joined by union and intersection, both kept
/// sorted). Only the E0500 note reads them, together with whether the use is
/// inside the loop.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Site {
    span: Span,
    some: Vec<usize>,
    all: Vec<usize>,
}

impl MoveSite {
    fn moved(span: Span) -> MoveSite {
        MoveSite::Sites(vec![Site {
            span,
            some: Vec::new(),
            all: Vec::new(),
        }])
    }

    /// The same sites, reached across a back edge into loop header `h`.
    fn crossed(&self, h: usize, cfg: &Cfg) -> MoveSite {
        match self {
            MoveSite::Sites(v) => MoveSite::Sites(
                v.iter()
                    .map(|x| {
                        let mut x = x.clone();
                        if cfg.move_in_loop(h, x.span) {
                            for set in [&mut x.some, &mut x.all] {
                                if let Err(k) = set.binary_search(&h) {
                                    set.insert(k, h);
                                }
                            }
                        }
                        x
                    })
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    fn spans(&self) -> Vec<Span> {
        match self {
            MoveSite::Sites(v) => v.iter().map(|x| x.span).collect(),
            _ => Vec::new(),
        }
    }

    /// Least upper bound of two reaching-move summaries (the join at a CFG merge).
    fn join(&self, other: &MoveSite) -> MoveSite {
        match (self, other) {
            (MoveSite::None, x) | (x, MoveSite::None) => x.clone(),
            (MoveSite::Many, _) | (_, MoveSite::Many) => MoveSite::Many,
            (MoveSite::Sites(a), MoveSite::Sites(b)) => {
                let mut v = a.clone();
                for s in b {
                    if let Some(x) = v.iter_mut().find(|x| x.span == s.span) {
                        for h in &s.some {
                            if let Err(k) = x.some.binary_search(h) {
                                x.some.insert(k, *h);
                            }
                        }
                        x.all.retain(|h| s.all.binary_search(h).is_ok());
                    } else {
                        v.push(s.clone());
                    }
                }
                if v.len() > MAX_MOVE_SITES {
                    MoveSite::Many
                } else {
                    v.sort_by_key(|s| (s.span.start, s.span.end));
                    MoveSite::Sites(v)
                }
            }
        }
    }
}

/// Per-slot dataflow state at a program point.
#[derive(Clone, PartialEq, Eq)]
struct State {
    /// Definitely initialized (meet = intersection).
    must_init: Vec<bool>,
    /// May have been moved on some path (meet = union); used to choose between
    /// a "used after move" and a "maybe uninitialized" diagnostic.
    maybe_moved: Vec<bool>,
    /// The move site(s) that could have left each slot moved, for the diagnostic
    /// (invariant: `move_site[i] == None` iff `!maybe_moved[i]`). It never
    /// changes which programs are accepted or which `must_init`/`maybe_moved`
    /// values are computed — only which move the `E0500` label points at.
    move_site: Vec<MoveSite>,
}

/// Fixed facts about a function's CFG used by the dataflow.
struct Cfg {
    reachable: Vec<bool>,
    preds: Vec<Vec<usize>>,
    /// Reverse-postorder position of each block (`usize::MAX` if unreached).
    rpo: Vec<usize>,
    /// Natural loops by header: a bitset of the blocks in the loop.
    loops: HashMap<usize, Vec<u64>>,
    /// The blocks holding a `Move` at each span (by start and end).
    moves_at: HashMap<(u32, u32), Vec<usize>>,
}

impl Cfg {
    /// An edge p -> b is retreating (a loop back edge in Cave's structured
    /// CFGs) when b does not come after p in reverse postorder.
    fn retreating(&self, p: usize, b: usize) -> bool {
        self.rpo[b] <= self.rpo[p]
    }

    /// Whether a move at `span` lies in the loop headed by `h`.
    fn move_in_loop(&self, h: usize, span: Span) -> bool {
        self.moves_at
            .get(&(span.start, span.end))
            .is_some_and(|bs| bs.iter().any(|&b| self.in_loop(h, b)))
    }

    /// How many blocks the loop headed by `h` has.
    fn loop_size(&self, h: usize) -> u32 {
        self.loops
            .get(&h)
            .map_or(u32::MAX, |bits| bits.iter().map(|w| w.count_ones()).sum())
    }

    fn in_loop(&self, h: usize, b: usize) -> bool {
        self.loops.get(&h).is_some_and(|bits| {
            bits.get(b / 64)
                .is_some_and(|w| w & (1u64 << (b % 64)) != 0)
        })
    }
}

struct FnInitCk<'a> {
    f: &'a Function,
}

impl FnInitCk<'_> {
    fn run(&self, out: &mut Vec<Diagnostic>) {
        let n = self.f.blocks.len();
        let n_slots = self.f.slots.len();
        if n == 0 {
            return;
        }
        let mut cfg = Cfg {
            reachable: self.reachable(),
            preds: self.predecessors(),
            rpo: self.rpo_index(),
            loops: HashMap::new(),
            moves_at: HashMap::new(),
        };
        cfg.loops = self.natural_loops(&cfg);
        for (bi, block) in self.f.blocks.iter().enumerate() {
            for ins in &block.instrs {
                if matches!(ins.kind, InstrKind::Move { .. }) {
                    let e = cfg
                        .moves_at
                        .entry((ins.span.start, ins.span.end))
                        .or_default();
                    if !e.contains(&bi) {
                        e.push(bi);
                    }
                }
            }
        }

        let entry_state = State {
            must_init: (0..n_slots).map(|i| self.f.slots[i].is_param).collect(),
            maybe_moved: vec![false; n_slots],
            move_site: vec![MoveSite::None; n_slots],
        };

        // Fixpoint for block out-states.
        let mut outs: Vec<State> = (0..n)
            .map(|_| State {
                must_init: vec![true; n_slots],    // top for intersection
                maybe_moved: vec![false; n_slots], // bottom for union
                move_site: vec![MoveSite::None; n_slots],
            })
            .collect();
        let mut changed = true;
        while changed {
            changed = false;
            for b in 0..n {
                if !cfg.reachable[b] {
                    continue;
                }
                let inb = self.in_state(b, &entry_state, &cfg, &outs, n_slots);
                let mut st = inb;
                for instr in &self.f.blocks[b].instrs {
                    self.transfer(&instr.kind, instr.span, &mut st);
                }
                if st != outs[b] {
                    outs[b] = st;
                    changed = true;
                }
            }
        }

        // Check pass. A single source operation can lower to several
        // init-requiring instructions on the same slot at the same span (e.g.
        // `SeqPush` emits a `MayInvalidate` then the push); report each
        // (code, slot, use-site) once so one mistake yields one diagnostic.
        let mut reported: HashSet<(&'static str, u32, u32)> = HashSet::new();
        for b in 0..n {
            if !cfg.reachable[b] {
                continue;
            }
            let mut st = self.in_state(b, &entry_state, &cfg, &outs, n_slots);
            for instr in &self.f.blocks[b].instrs {
                self.check(&instr.kind, (instr.span, b), &st, &cfg, &mut reported, out);
                self.transfer(&instr.kind, instr.span, &mut st);
            }
        }
    }

    fn in_state(
        &self,
        b: usize,
        entry: &State,
        cfg: &Cfg,
        outs: &[State],
        n_slots: usize,
    ) -> State {
        if b == self.f.entry.0 as usize {
            return entry.clone();
        }
        let (preds, reachable) = (&cfg.preds, &cfg.reachable);
        let rp: Vec<usize> = preds[b].iter().copied().filter(|&p| reachable[p]).collect();
        if rp.is_empty() {
            return State {
                must_init: vec![true; n_slots],
                maybe_moved: vec![false; n_slots],
                move_site: vec![MoveSite::None; n_slots],
            };
        }
        let mut st = outs[rp[0]].clone();
        if cfg.retreating(rp[0], b) {
            for m in &mut st.move_site {
                if matches!(m, MoveSite::Sites(_)) {
                    *m = m.crossed(b, cfg);
                }
            }
        }
        for &p in &rp[1..] {
            let back = cfg.retreating(p, b);
            for i in 0..n_slots {
                st.must_init[i] = st.must_init[i] && outs[p].must_init[i];
                st.maybe_moved[i] = st.maybe_moved[i] || outs[p].maybe_moved[i];
                // Union the reaching-move sites across predecessors.
                let m = &outs[p].move_site[i];
                st.move_site[i] = if back && matches!(m, MoveSite::Sites(_)) {
                    st.move_site[i].join(&m.crossed(b, cfg))
                } else {
                    st.move_site[i].join(m)
                };
            }
        }
        st
    }

    fn transfer(&self, kind: &InstrKind, span: Span, st: &mut State) {
        match kind {
            InstrKind::StorageLive(s) => {
                let i = s.0 as usize;
                st.must_init[i] = false;
                st.maybe_moved[i] = false;
                st.move_site[i] = MoveSite::None;
            }
            InstrKind::Store { place, .. } => {
                if let PlaceRoot::Slot(s) = &place.root {
                    if place.proj.is_empty() {
                        let i = s.0 as usize;
                        st.must_init[i] = true;
                        st.maybe_moved[i] = false;
                        st.move_site[i] = MoveSite::None;
                    }
                }
            }
            InstrKind::Move { place, .. } => {
                if let PlaceRoot::Slot(s) = &place.root {
                    let i = s.0 as usize;
                    st.must_init[i] = false;
                    st.maybe_moved[i] = true;
                    st.move_site[i] = MoveSite::moved(span);
                }
            }
            _ => {}
        }
    }

    /// Check an instruction's init-requiring uses against the current state.
    fn check(
        &self,
        kind: &InstrKind,
        (span, ub): (Span, usize),
        st: &State,
        cfg: &Cfg,
        reported: &mut HashSet<(&'static str, u32, u32)>,
        out: &mut Vec<Diagnostic>,
    ) {
        // The slot whose initialization a use requires, if any.
        let required: Option<SlotId> = match kind {
            InstrKind::Load { place, .. }
            | InstrKind::Borrow { place, .. }
            | InstrKind::Move { place, .. }
            | InstrKind::Drop { place }
            | InstrKind::DropIf { place, .. }
            | InstrKind::MayInvalidate { place }
            | InstrKind::SeqPush { seq: place, .. }
            | InstrKind::SeqLen { seq: place, .. }
            | InstrKind::SeqGet { seq: place, .. }
            | InstrKind::SeqPop { seq: place, .. }
            | InstrKind::SeqSet { seq: place, .. }
            | InstrKind::SeqSwap { seq: place, .. }
            | InstrKind::Utf8Valid { bytes: place, .. }
            | InstrKind::Utf8Check { bytes: place } => slot_root(place),
            InstrKind::Store { place, .. } => {
                // A whole-slot store initializes (no requirement); a projection
                // store requires the base to be initialized.
                if place.proj.is_empty() {
                    None
                } else {
                    slot_root(place)
                }
            }
            _ => None,
        };
        if let Some(s) = required {
            let i = s.0 as usize;
            if !st.must_init[i] {
                let (code, msg) = if st.maybe_moved[i] {
                    (
                        codes::USE_AFTER_MOVE,
                        format!("use of `{}` after it was moved", self.slot_name(s)),
                    )
                } else {
                    (
                        codes::MAYBE_UNINIT,
                        format!(
                            "`{}` may be used before it is initialized",
                            self.slot_name(s)
                        ),
                    )
                };
                // One source mistake can lower to several init-requiring uses of
                // the same slot at the same span; emit it only once.
                if !reported.insert((code.0, s.0, span.start)) {
                    return;
                }
                let mut diag = Diagnostic::error(code, span, msg);
                if st.maybe_moved[i] {
                    let name = self.slot_name(s);
                    match &st.move_site[i] {
                        // One confidently attributed move: point straight at it.
                        MoveSite::Sites(sites) if sites.len() == 1 => {
                            diag = diag.with_label(sites[0].span, format!("`{name}` moved here"));
                        }
                        // Moved on more than one path, at different sites: the
                        // compiler cannot attribute one, so label each candidate
                        // with conditional wording rather than assert a single site.
                        MoveSite::Sites(sites) => {
                            for x in sites {
                                diag = diag.with_label(
                                    x.span,
                                    format!("`{name}` may have been moved here"),
                                );
                            }
                        }
                        // Too many sites to list: say so without pointing at a span.
                        MoveSite::Many => {
                            diag = diag.with_note(format!(
                                "`{name}` is moved on several paths that reach this use"
                            ));
                        }
                        MoveSite::None => {}
                    }
                    // How to keep using it (A1 evaluation, 2026-12). Whether a
                    // move reached this use around a loop comes from the
                    // dataflow (review BA): `all` when every path from that
                    // move crossed a back edge, `some` when one did.
                    let sites: &[Site] = match &st.move_site[i] {
                        MoveSite::Sites(v) => v,
                        _ => &[],
                    };
                    // A crossing counts only for a loop that also contains the
                    // use (review BB: not a loop the use comes after).
                    let around = |hs: &[usize]| hs.iter().any(|&h| cfg.in_loop(h, ub));
                    let one_site = sites.len() == 1;
                    let certain = one_site && around(&sites[0].all);
                    let same_site = certain && sites[0].span == span;
                    // The loop meant (review BD): the innermost loop around
                    // both the move and the use, labelled at its condition, so
                    // "create it inside that loop" names the loop that fixes it.
                    let mut loop_label = false;
                    if certain {
                        let best = sites[0]
                            .all
                            .iter()
                            .copied()
                            .filter(|&h| cfg.in_loop(h, ub))
                            .min_by_key(|&h| cfg.loop_size(h));
                        // Not when the condition's first operand is the use or
                        // the move itself: the label would sit on the same token.
                        if let Some(at) = best
                            .and_then(|h| self.header_span(h))
                            .filter(|at| *at != span && *at != sites[0].span)
                        {
                            diag = diag.with_label(at, "this loop".to_string());
                            loop_label = true;
                        }
                    }
                    let which = if loop_label {
                        "the loop marked `this loop`"
                    } else {
                        "an enclosing loop"
                    };
                    let maybe_loop = !certain && sites.iter().any(|x| around(&x.some));
                    // `to_bytes(text)` consumed text used again (journey 21): a
                    // reference cannot be passed to `to_bytes`, so say how to copy.
                    let bytes_case = self.moved_into_bytes(s, &st.move_site[i]);
                    let copy = if bytes_case {
                        format!(
                            "; `to_bytes` consumes it, so to keep `{name}` as text copy it \
                             instead: `let b = std::bytes_from_str(&{name})`"
                        )
                    } else {
                        String::new()
                    };
                    let note = if maybe_loop {
                        let place = if one_site {
                            "the marked place"
                        } else {
                            "one of the marked places"
                        };
                        format!(
                            "`{name}` may have been moved at {place}, possibly in an earlier \
                             iteration of a loop; create it inside the loop, or do not move \
                             it there{copy}"
                        )
                    } else if same_site {
                        format!(
                            "`{name}` is moved here in an earlier iteration of {which}; \
                             create it inside that loop, or do not move it there{copy}"
                        )
                    } else if certain {
                        format!(
                            "`{name}` is moved at the marked place in an earlier iteration \
                             of {which}; create it inside that loop, or do not move it \
                             there{copy}"
                        )
                    } else if bytes_case {
                        format!(
                            "`to_bytes` consumes `{name}`; do these uses of `{name}` before \
                             it, or keep `{name}` as text and copy it instead: \
                             `let b = std::bytes_from_str(&{name})`, which only borrows it"
                        )
                    } else {
                        format!(
                            "passing or binding `{name}` by value moves it; do these uses \
                             of `{name}` before the move, or pass a reference (`&{name}`) \
                             where a reference parameter is accepted"
                        )
                    };
                    diag = diag.with_note(note);
                }
                out.push(diag);
            }
        }
    }

    /// Whether every recorded move of `str` slot `s` is a move into a
    /// `bytes` value: the lowering of `to_bytes(s)` (one site, or one per
    /// path, review AV).
    fn moved_into_bytes(&self, s: SlotId, site: &MoveSite) -> bool {
        let spans = site.spans();
        if spans.is_empty() {
            return false;
        }
        let Some(slot) = self.f.slots.get(s.0 as usize) else {
            return false;
        };
        if !matches!(slot.ty, Ty::Str) {
            return false;
        }
        spans.iter().all(|span| {
            self.f
                .blocks
                .iter()
                .flat_map(|b| b.instrs.iter())
                .any(|ins| {
                    ins.span == *span
                        && matches!(&ins.kind, InstrKind::Move { dst, place }
                        if place.proj.is_empty()
                            && matches!(place.root, PlaceRoot::Slot(r) if r == s)
                            && matches!(self.f.value_types.get(dst.0 as usize),
                                Some(Ty::Seq(e)) if matches!(**e, Ty::U8)))
                })
        })
    }

    fn slot_name(&self, s: SlotId) -> String {
        self.f
            .slots
            .get(s.0 as usize)
            .and_then(|sl| sl.name.clone())
            .unwrap_or_else(|| format!("_{}", s.0))
    }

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
            for s in succs(&self.f.blocks[b].term.kind) {
                if s < n && !seen[s] {
                    seen[s] = true;
                    stack.push(s);
                }
            }
        }
        seen
    }

    /// A source span for loop header `h`: its first instruction with a
    /// non-empty span (a `while` condition's first operand, a `for` range).
    fn header_span(&self, h: usize) -> Option<Span> {
        let b = self.f.blocks.get(h)?;
        b.instrs
            .iter()
            .map(|i| i.span)
            .chain(std::iter::once(b.term.span))
            .find(|sp| sp.end > sp.start)
    }

    /// Each block's position in a reverse postorder from the entry; blocks
    /// not reached get `usize::MAX`.
    fn rpo_index(&self) -> Vec<usize> {
        let n = self.f.blocks.len();
        let mut post = Vec::with_capacity(n);
        let mut seen = vec![false; n];
        let entry = self.f.entry.0 as usize;
        if entry < n {
            // Iterative DFS: (block, next successor index).
            let mut stack = vec![(entry, 0usize)];
            seen[entry] = true;
            while let Some(&mut (b, ref mut k)) = stack.last_mut() {
                let ss = succs(&self.f.blocks[b].term.kind);
                if *k < ss.len() {
                    let s = ss[*k];
                    *k += 1;
                    if s < n && !seen[s] {
                        seen[s] = true;
                        stack.push((s, 0));
                    }
                } else {
                    post.push(b);
                    stack.pop();
                }
            }
        }
        let mut idx = vec![usize::MAX; n];
        for (k, &b) in post.iter().rev().enumerate() {
            idx[b] = k;
        }
        idx
    }

    /// The natural loop of each back edge `p -> h` (h at or before p in
    /// reverse postorder): `h` plus every block that reaches `p` without
    /// passing through `h`. Back edges into one header share a loop.
    fn natural_loops(&self, cfg: &Cfg) -> HashMap<usize, Vec<u64>> {
        let n = self.f.blocks.len();
        let words = n.div_ceil(64);
        let mut loops: HashMap<usize, Vec<u64>> = HashMap::new();
        for p in 0..n {
            if !cfg.reachable[p] {
                continue;
            }
            for h in succs(&self.f.blocks[p].term.kind) {
                if h >= n || !cfg.retreating(p, h) {
                    continue;
                }
                let bits = loops.entry(h).or_insert_with(|| vec![0; words]);
                let set = |bits: &mut Vec<u64>, b: usize| -> bool {
                    let (w, m) = (b / 64, 1u64 << (b % 64));
                    let new = bits[w] & m == 0;
                    bits[w] |= m;
                    new
                };
                set(bits, h);
                let mut stack = Vec::new();
                if set(bits, p) {
                    stack.push(p);
                }
                while let Some(b) = stack.pop() {
                    for &q in &cfg.preds[b] {
                        if cfg.reachable[q] && set(bits, q) {
                            stack.push(q);
                        }
                    }
                }
            }
        }
        loops
    }

    fn predecessors(&self) -> Vec<Vec<usize>> {
        let n = self.f.blocks.len();
        let mut preds = vec![Vec::new(); n];
        for (bi, block) in self.f.blocks.iter().enumerate() {
            for s in succs(&block.term.kind) {
                if s < n {
                    preds[s].push(bi);
                }
            }
        }
        preds
    }
}

fn slot_root(place: &Place) -> Option<SlotId> {
    match &place.root {
        PlaceRoot::Slot(s) => Some(*s),
        PlaceRoot::Deref(_) => None,
    }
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
