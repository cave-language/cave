//! `cave analyze` — expose the compiler's own semantic and memory facts.
//!
//! The analysis **consumes existing compiler facts** (the typed IR and the
//! borrow checker's loan analysis); it does not re-derive semantics. Output is
//! human-readable by default, or a versioned JSON document with `--json`.
//!
//! It reports only what the compiler actually knows: control-flow structure,
//! storage slots and lifetimes, physical-placement annotations, loans and their
//! referents, per-block active loans, explicit bounds checks, and verification
//! results. It does **not** claim to have analyzed data races, allocations, or
//! runtime failures — Cave does not yet implement the features those would
//! require.

use cave_diagnostics::SourceMap;
use cave_ir::borrowck::FnBorrowFacts;
use cave_ir::ir::*;
use cave_ir::placement::{Selection, SeqBacking, SeqDecision, Strategy};
use cave_ir::Program;

/// JSON schema version for `--json` output. Bump on every schema change,
/// additive ones included (v7, v8; ADR 0145), so a consumer can tell from the
/// version which fields are present.
/// v7: `--explain --compare <strategy>` adds an optional `hypothetical` object.
/// v8: each loan adds `referent_named` (fields named, as diagnostics show
/// them); `referent` keeps the positional `.fN` form.
pub const SCHEMA_VERSION: u32 = 8;
pub const CALLS_SCHEMA_VERSION: u32 = 1;
pub const TRANSITIVE_CALLERS_SCHEMA_VERSION: u32 = 1;

/// Direct calls in final lowered IR order; indices identify only this snapshot.
pub fn render_calls(program: &Program, sm: &SourceMap, json: bool) -> String {
    use cave_sema::tast::CallTarget;
    let mut out = if json {
        format!("{{\"schema_version\":{CALLS_SCHEMA_VERSION},\"kind\":\"calls\",\"functions\":[")
    } else {
        "checked direct calls (snapshot-local indices)\n".to_string()
    };
    for (fi, f) in program.functions.iter().enumerate() {
        if json {
            if fi > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"index\":{fi},\"name\":\"{}\",\"calls\":[",
                super::json_escape(&f.name)
            ));
        } else {
            out.push_str(&format!(
                "function {fi} {}\n",
                super::render_untrusted(&f.name)
            ));
        }
        let mut first = true;
        for (bi, block) in f.blocks.iter().enumerate() {
            for (ii, instr) in block.instrs.iter().enumerate() {
                let InstrKind::Call { target, .. } = &instr.kind else {
                    continue;
                };
                let (kind, name) = match target {
                    CallTarget::Func(name) => ("function", name.as_str()),
                    CallTarget::Foreign(name) => ("foreign", name.as_str()),
                    CallTarget::PrintI32 => ("print", "i32"),
                    CallTarget::PrintI64 => ("print", "i64"),
                    CallTarget::PrintF64 => ("print", "f64"),
                    CallTarget::F64Text => ("intrinsic", "std::f64_text"),
                    CallTarget::F64ParseText => ("intrinsic", "std::f64_parse_text"),
                    CallTarget::F64Sqrt => ("intrinsic", "std::f64_sqrt"),
                    CallTarget::F64FixedText => ("intrinsic", "std::f64_fixed_text"),
                    CallTarget::PrintU8 => ("print", "u8"),
                    CallTarget::PrintBool => ("print", "bool"),
                    CallTarget::PrintText => ("print", "text"),
                };
                let loc = sm.locate_bytes(instr.span.start);
                let file = sm.name_at(instr.span.start);
                if json {
                    if !first {
                        out.push(',');
                    }
                    out.push_str(&format!("{{\"block\":{bi},\"instruction\":{ii},\"target\":{{\"kind\":\"{kind}\",\"name\":\"{}\"}},\"location\":{{\"file\":\"{}\",\"line\":{},\"byte_column\":{}}}}}", super::json_escape(name), super::json_escape(file), loc.line, loc.col));
                } else {
                    out.push_str(&format!(
                        "  block {bi} instruction {ii}: {kind} {} at {}:{}:{}\n",
                        super::render_untrusted(name),
                        super::render_untrusted(file),
                        loc.line,
                        loc.col
                    ));
                }
                first = false;
            }
        }
        if json {
            out.push_str("]}");
        }
    }
    if json {
        out.push_str("]}\n");
    }
    out
}

/// Incoming direct function calls in final lowered IR order.
pub fn render_callers(program: &Program, sm: &SourceMap, query: &str, json: bool) -> String {
    use cave_sema::tast::CallTarget;
    let resolved = program.functions.iter().any(|f| f.name == query);
    let mut out = if json {
        format!("{{\"schema_version\":1,\"kind\":\"callers\",\"query\":\"{}\",\"resolved\":{resolved},\"call_sites\":[", super::json_escape(query))
    } else {
        format!(
            "checked direct callers of {} (resolved: {resolved}; snapshot-local indices)\n",
            super::render_untrusted(query)
        )
    };
    let mut first = true;
    for (fi, f) in program.functions.iter().enumerate() {
        for (bi, block) in f.blocks.iter().enumerate() {
            for (ii, instr) in block.instrs.iter().enumerate() {
                if !matches!(&instr.kind, InstrKind::Call { target: CallTarget::Func(name), .. } if name == query)
                {
                    continue;
                }
                let loc = sm.locate_bytes(instr.span.start);
                let file = sm.name_at(instr.span.start);
                if json {
                    if !first {
                        out.push(',');
                    }
                    out.push_str(&format!("{{\"caller\":\"{}\",\"function_index\":{fi},\"block\":{bi},\"instruction\":{ii},\"location\":{{\"file\":\"{}\",\"line\":{},\"byte_column\":{}}}}}", super::json_escape(&f.name), super::json_escape(file), loc.line, loc.col));
                } else {
                    out.push_str(&format!(
                        "  function {fi} {} block {bi} instruction {ii} at {}:{}:{}\n",
                        super::render_untrusted(&f.name),
                        super::render_untrusted(file),
                        loc.line,
                        loc.col
                    ));
                }
                first = false;
            }
        }
    }
    if json {
        out.push_str("]}\n");
    }
    out
}

/// Reachable incoming function calls in the checked IR snapshot.
pub fn render_transitive_callers(program: &Program, query: &str, json: bool) -> String {
    use cave_sema::tast::CallTarget;
    use std::collections::{HashMap, VecDeque};

    let indices: HashMap<&str, usize> = program
        .functions
        .iter()
        .enumerate()
        .map(|(i, f)| (f.name.as_str(), i))
        .collect();
    let target = indices.get(query).copied();
    let mut reverse = vec![Vec::new(); program.functions.len()];
    for (caller, function) in program.functions.iter().enumerate() {
        for instruction in function.blocks.iter().flat_map(|block| &block.instrs) {
            if let InstrKind::Call {
                target: CallTarget::Func(name),
                ..
            } = &instruction.kind
            {
                if let Some(&callee) = indices.get(name.as_str()) {
                    reverse[callee].push(caller);
                }
            }
        }
    }
    let mut distances = vec![None; program.functions.len()];
    let mut queue = VecDeque::new();
    if let Some(index) = target {
        distances[index] = Some(0usize);
        queue.push_back(index);
    }
    while let Some(index) = queue.pop_front() {
        let distance = distances[index].expect("queued nodes have a distance") + 1;
        for &caller in &reverse[index] {
            if distances[caller].is_none() {
                distances[caller] = Some(distance);
                queue.push_back(caller);
            }
        }
    }
    let mut rows: Vec<_> = distances
        .iter()
        .enumerate()
        .filter_map(|(index, distance)| distance.filter(|&d| d > 0).map(|d| (d, index)))
        .collect();
    rows.sort_unstable();
    let mut out = if json {
        format!("{{\"schema_version\":{TRANSITIVE_CALLERS_SCHEMA_VERSION},\"kind\":\"transitive_callers\",\"query\":\"{}\",\"resolved\":{},\"callers\":[", super::json_escape(query), target.is_some())
    } else {
        format!(
            "checked transitive callers of {} (resolved: {}; snapshot-local indices)\n",
            super::render_untrusted(query),
            target.is_some()
        )
    };
    for (row, (distance, index)) in rows.iter().enumerate() {
        let name = &program.functions[*index].name;
        if json {
            if row > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"name\":\"{}\",\"function_index\":{index},\"distance\":{distance}}}",
                super::json_escape(name)
            ));
        } else {
            out.push_str(&format!(
                "  function {index} {} distance {distance}\n",
                super::render_untrusted(name)
            ));
        }
    }
    if json {
        out.push_str("]}\n");
    }
    out
}

pub struct Options {
    pub borrows: bool,
    pub memory: bool,
    pub json: bool,
    /// `--explain FILE:LINE` (or just `LINE`): focus on the buffer allocated at
    /// that source location and answer *why did this buffer go to the heap?*
    pub explain: Option<String>,
    /// `--compare <strategy>`: alongside the current build's selection for the
    /// explained allocation, report what this requested strategy *would* select
    /// — a hypothetical, answering "would changing the strategy move this buffer?"
    pub compare: Option<Strategy>,
}

impl Options {
    /// With no selector flags, show everything.
    fn show_memory(&self) -> bool {
        self.memory || !self.borrows
    }
    fn show_borrows(&self) -> bool {
        self.borrows || !self.memory
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render(
    program: &Program,
    facts: &[FnBorrowFacts],
    placement: &cave_ir::Placement,
    build_placement: &cave_ir::Placement,
    compare_placement: Option<&cave_ir::Placement>,
    ir_errors: &[String],
    borrow_error_count: usize,
    opts: &Options,
    sm: &SourceMap,
) -> String {
    // A focused allocation query answers one question in text or JSON; it does not
    // dump the whole program. The primary result is the *current build* placement
    // (`build_placement`); `--compare <strategy>` adds a hypothetical second result.
    if let Some(q) = &opts.explain {
        let compare = match (opts.compare, compare_placement) {
            (Some(s), Some(cp)) => Some((s, cp)),
            _ => None,
        };
        return explain(program, build_placement, compare, q, opts.json, sm);
    }
    if opts.json {
        render_json(program, facts, placement, ir_errors, borrow_error_count)
    } else {
        render_human(
            program,
            facts,
            placement,
            ir_errors,
            borrow_error_count,
            opts,
        )
    }
}

/// A resolved source location, for a query and for output.
struct Loc {
    file: String,
    line: u32,
    col: u32,
}

fn locate(sm: &SourceMap, start: u32) -> Loc {
    let lc = sm.locate(start);
    Loc {
        file: sm.name_at(start).to_string(),
        line: lc.line,
        col: lc.col,
    }
}

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Parse `FILE:LINE` or bare `LINE` into (optional file, line).
fn parse_query(q: &str) -> Option<(Option<String>, u32)> {
    if let Ok(line) = q.parse::<u32>() {
        return Some((None, line));
    }
    let (file, line) = q.rsplit_once(':')?;
    let line: u32 = line.parse().ok()?;
    Some((Some(file.to_string()), line))
}

/// Does a resolved allocation location match the query location?
fn loc_matches(alloc: &Loc, want_file: &Option<String>, want_line: u32) -> bool {
    if alloc.line != want_line {
        return false;
    }
    match want_file {
        None => true,
        Some(f) => alloc.file == *f || basename(&alloc.file) == basename(f),
    }
}

fn backing_str(b: SeqBacking) -> &'static str {
    match b {
        SeqBacking::Heap => "heap",
        SeqBacking::DataStack => "data-stack",
    }
}

/// The name of a placement strategy, matching the `--compare`/`--experimental-placement`
/// spelling.
fn strategy_name(s: Strategy) -> &'static str {
    match s {
        Strategy::Heap => "heap",
        Strategy::DataStack => "data-stack",
        Strategy::DataStackAll => "data-stack-all",
    }
}

/// The decision for a given slot within a function's placement, if present. Two
/// placements planned over the same program share slot ids, so this pairs a
/// build decision with its hypothetical counterpart.
fn decision_for(
    p: &cave_ir::Placement,
    fi: usize,
    slot: cave_ir::ir::SlotId,
) -> Option<&SeqDecision> {
    p.function(fi).decisions.iter().find(|d| d.slot == slot)
}

/// A longer, human sentence for why the backend selected a backing.
fn selection_reason(sel: &Selection) -> String {
    match sel {
        Selection::StrategyHeap => {
            "the current build places every sequence on the heap (the default strategy)".to_string()
        }
        Selection::EligibleDataStack => {
            "eligible, and the strategy places every eligible site on the data stack".to_string()
        }
        Selection::IneligibleHeap(r) => format!(
            "not data-stack eligible ({}), so heap is the fallback",
            r.as_str()
        ),
        Selection::CostModelDataStack => {
            "eligible and a reclaimed loop temporary — the one case the cost model puts on the data stack"
                .to_string()
        }
        Selection::CostModelHeap => {
            "eligible, but not a reclaimed loop temporary — heap is the measured default".to_string()
        }
        Selection::CostModelHeapGrowth => {
            "eligible, but grows across loop iterations — kept on the heap to avoid the measured interleaved-growth penalty".to_string()
        }
    }
}

/// Answer *why did this buffer go to the heap?* for the allocation at a source
/// location, in text or JSON. Reuses the existing placement decision records.
fn explain(
    program: &Program,
    build_placement: &cave_ir::Placement,
    compare: Option<(Strategy, &cave_ir::Placement)>,
    query: &str,
    json: bool,
    sm: &SourceMap,
) -> String {
    let parsed = parse_query(query);
    // Collect (function index, decision, resolved alloc Loc) for every allocation
    // whose site matches the query — from the *current build* placement.
    let mut hits: Vec<(usize, &SeqDecision, Loc)> = Vec::new();
    if let Some((want_file, want_line)) = &parsed {
        for (fi, _f) in program.functions.iter().enumerate() {
            for d in &build_placement.function(fi).decisions {
                if let Some(span) = d.alloc_span {
                    let loc = locate(sm, span.start);
                    if loc_matches(&loc, want_file, *want_line) {
                        hits.push((fi, d, loc));
                    }
                }
            }
        }
    }
    if json {
        explain_json(program, query, parsed.is_some(), &hits, compare, sm)
    } else {
        explain_human(program, query, parsed.is_some(), &hits, compare, sm)
    }
}

fn explain_human(
    program: &Program,
    query: &str,
    parsed_ok: bool,
    hits: &[(usize, &SeqDecision, Loc)],
    compare: Option<(Strategy, &cave_ir::Placement)>,
    sm: &SourceMap,
) -> String {
    let mut o = String::new();
    if !parsed_ok {
        o.push_str(&format!(
            "cannot parse `{query}` — expected FILE:LINE or a bare line number\n"
        ));
        return o;
    }
    if hits.is_empty() {
        o.push_str(&format!(
            "no buffer allocation found at {query}\n(a buffer is a `bytes`/sequence created with `seq_new`)\n"
        ));
        return o;
    }
    o.push_str("why did this buffer go to the heap?\n\n");
    for (fi, d, loc) in hits {
        let fname = &program.functions[*fi].name;
        let backing = match d.selected {
            SeqBacking::Heap => "heap",
            SeqBacking::DataStack => "data-stack",
        };
        o.push_str(&format!(
            "  buffer         seq<{}>  (in fn {})\n",
            d.elem, fname
        ));
        o.push_str(&format!(
            "  allocated at   {}:{}:{}\n",
            loc.file, loc.line, loc.col
        ));
        o.push_str(&format!("  backing        {backing}\n"));
        match d.ineligibility {
            None => o.push_str("  data-stack     eligible\n"),
            Some(r) => o.push_str(&format!("  data-stack     ineligible — {}\n", r.as_str())),
        }
        // The use(s) responsible for the reason — a `&mut` borrow, the escaping
        // return/call, or a foreign origin. A reason may have several (e.g. two
        // mutable borrows); each is listed, labelled by its kind.
        if d.sites.len() > 1 {
            o.push_str(&format!("  caused by      {} sites:\n", d.sites.len()));
        }
        for site in &d.sites {
            let e = locate(sm, site.span.start);
            let label = if d.sites.len() > 1 {
                "    - at      "
            } else {
                "  caused by    "
            };
            o.push_str(&format!(
                "{label}  {}:{}:{} ({})\n",
                e.file,
                e.line,
                e.col,
                site.kind.as_str()
            ));
        }
        o.push_str(&format!(
            "  reason         {} ({})\n",
            d.selection.as_str(),
            selection_reason(&d.selection)
        ));
        // `--compare <strategy>`: what that strategy *would* select for this same
        // allocation, labelled hypothetical — the build is unchanged and no object
        // is produced. Answers "would changing the strategy move this buffer?".
        if let Some((strat, cp)) = compare {
            if let Some(cd) = decision_for(cp, *fi, d.slot) {
                o.push_str(&format!(
                    "  hypothetical   under `{}` (not built): {} ({})\n",
                    strategy_name(strat),
                    backing_str(cd.selected),
                    cd.selection.as_str()
                ));
                let verdict = if cd.selected != d.selected {
                    format!(
                        "WOULD move this buffer: {} -> {}",
                        backing_str(d.selected),
                        backing_str(cd.selected)
                    )
                } else if let Some(r) = cd.ineligibility {
                    format!("would NOT move it (ineligible: {})", r.as_str())
                } else {
                    "would NOT move it".to_string()
                };
                o.push_str(&format!("  would move?    {verdict}\n"));
            }
        }
        o.push('\n');
    }
    o
}

fn explain_json(
    program: &Program,
    query: &str,
    parsed_ok: bool,
    hits: &[(usize, &SeqDecision, Loc)],
    compare: Option<(Strategy, &cave_ir::Placement)>,
    sm: &SourceMap,
) -> String {
    let mut o = String::new();
    o.push_str(&format!("{{\"schema_version\":{SCHEMA_VERSION},"));
    o.push_str(&format!("\"query\":{},", jstr(query)));
    o.push_str(&format!("\"parsed\":{},", parsed_ok));
    o.push_str("\"matches\":[");
    for (k, (fi, d, loc)) in hits.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        let fname = &program.functions[*fi].name;
        let backing = match d.selected {
            SeqBacking::Heap => "heap",
            SeqBacking::DataStack => "data-stack",
        };
        o.push_str(&format!("{{\"function\":{},", jstr(fname)));
        o.push_str(&format!(
            "\"alloc\":{{\"file\":{},\"line\":{},\"col\":{},\"elem\":{}}},",
            jstr(&loc.file),
            loc.line,
            loc.col,
            jstr(&format!("{}", d.elem))
        ));
        o.push_str(&format!("\"backing\":{},", jstr(backing)));
        o.push_str(&format!("\"eligible\":{},", d.eligible));
        match d.ineligibility {
            None => o.push_str("\"ineligibility\":null,"),
            Some(r) => o.push_str(&format!("\"ineligibility\":{},", jstr(r.as_str()))),
        }
        o.push_str(&format!("\"selection\":{},", jstr(d.selection.as_str())));
        o.push_str(&format!(
            "\"selection_reason\":{},",
            jstr(&selection_reason(&d.selection))
        ));
        // The responsible use(s), as an array (one per `&mut` borrow / escape /
        // origin). Empty when eligible or when no site could be attributed.
        o.push_str("\"sites\":[");
        for (si, site) in d.sites.iter().enumerate() {
            if si > 0 {
                o.push(',');
            }
            let e = locate(sm, site.span.start);
            o.push_str(&format!(
                "{{\"file\":{},\"line\":{},\"col\":{},\"kind\":{}}}",
                jstr(&e.file),
                e.line,
                e.col,
                jstr(site.kind.as_str())
            ));
        }
        o.push(']');
        // The hypothetical result under `--compare <strategy>`, when requested.
        if let Some((strat, cp)) = compare {
            if let Some(cd) = decision_for(cp, *fi, d.slot) {
                o.push_str(&format!(
                    ",\"hypothetical\":{{\"strategy\":{},\"backing\":{},\"selection\":{},\"selection_reason\":{},\"moves\":{}}}",
                    jstr(strategy_name(strat)),
                    jstr(backing_str(cd.selected)),
                    jstr(cd.selection.as_str()),
                    jstr(&selection_reason(&cd.selection)),
                    cd.selected != d.selected
                ));
            }
        }
        o.push('}');
    }
    o.push_str("]}\n");
    o
}

fn placement_str(p: Placement) -> &'static str {
    match p {
        Placement::Unresolved => "unresolved",
        Placement::NativeStack => "native-stack",
    }
}

fn kind_str(k: BorrowKind) -> &'static str {
    match k {
        BorrowKind::Shared => "shared",
        BorrowKind::Mut => "mut",
    }
}

fn edge_count(f: &Function) -> usize {
    f.blocks
        .iter()
        .map(|b| match &b.term.kind {
            TermKind::Jump(_) => 1,
            TermKind::Branch { .. } => 2,
            TermKind::Return(_) | TermKind::Unreachable => 0,
        })
        .sum()
}

// ----- human-readable -----------------------------------------------------

fn render_human(
    program: &Program,
    facts: &[FnBorrowFacts],
    placement: &cave_ir::Placement,
    ir_errors: &[String],
    borrow_error_count: usize,
    opts: &Options,
) -> String {
    let mut o = String::new();
    o.push_str("== Cave analysis ==\n");
    o.push_str(&format!(
        "verification: IR {} ({} error(s)); borrow checker {} error(s)\n\n",
        if ir_errors.is_empty() {
            "verified"
        } else {
            "FAILED"
        },
        ir_errors.len(),
        borrow_error_count
    ));

    for (fi, (f, fact)) in program.functions.iter().zip(facts.iter()).enumerate() {
        let fp = placement.function(fi);
        o.push_str(&format!(
            "fn {}{} -> {}\n",
            f.name,
            if f.is_main { " [main]" } else { "" },
            f.ret
        ));
        o.push_str(&format!(
            "  cfg: {} block(s), {} edge(s), entry bb{}\n",
            f.blocks.len(),
            edge_count(f),
            f.entry.0
        ));

        if opts.show_memory() {
            o.push_str("  slots:\n");
            for (i, s) in f.slots.iter().enumerate() {
                let name = s.name.as_deref().unwrap_or("");
                o.push_str(&format!(
                    "    _{i}: {}{}{} [{}, {}]\n",
                    s.ty,
                    if s.is_param { " (param)" } else { "" },
                    if name.is_empty() {
                        String::new()
                    } else {
                        format!("  // {name}")
                    },
                    placement_str(s.placement),
                    ownership_str(&program.enums, &s.ty),
                ));
            }
            let moves = move_sites(f);
            let drops = drop_sites(f);
            if !moves.is_empty() || !drops.is_empty() {
                o.push_str("  ownership events:\n");
                for (bi, ii) in &moves {
                    o.push_str(&format!("    bb{bi}/{ii}: move\n"));
                }
                for (bi, ii) in &drops {
                    o.push_str(&format!("    bb{bi}/{ii}: drop\n"));
                }
            }
            let storage = storage_events(f);
            if !storage.is_empty() {
                o.push_str("  storage lifetime:\n");
                for (bi, ii, ev, slot) in storage {
                    o.push_str(&format!("    bb{bi}/{ii}: storage_{ev} _{slot}\n"));
                }
            }
            let bounds = bounds_checks(f);
            if !bounds.is_empty() {
                o.push_str("  bounds checks:\n");
                for (bi, ii, idx, len) in bounds {
                    o.push_str(&format!("    bb{bi}/{ii}: 0 <= %{idx} < {len}\n"));
                }
            }
            if !fp.decisions.is_empty() {
                o.push_str("  sequence placement (under data-stack strategy):\n");
                for d in &fp.decisions {
                    // Distinguish eligibility (a program property) from the
                    // selected backing and why (M4.0 decision record).
                    let elig = match d.ineligibility {
                        None => "eligible".to_string(),
                        Some(r) => format!("ineligible ({})", r.as_str()),
                    };
                    o.push_str(&format!(
                        "    _{}: [{}] {} -> {} ({})\n",
                        d.slot.0,
                        d.elem,
                        elig,
                        d.selected.as_str(),
                        d.selection.as_str()
                    ));
                }
            }
        }

        if opts.show_borrows() {
            if fact.loans.is_empty() {
                o.push_str("  loans: none\n");
            } else {
                o.push_str("  loans:\n");
                for l in &fact.loans {
                    o.push_str(&format!(
                        "    L{} = {} borrow of {} (origin bb{}/{})\n",
                        l.id,
                        kind_str(l.kind),
                        l.referent_named,
                        l.origin_block,
                        l.origin_instr
                    ));
                }
                o.push_str("  active loans on block entry:\n");
                for (bi, live) in fact.live_in.iter().enumerate() {
                    if !live.is_empty() {
                        let ids: Vec<String> = live.iter().map(|i| format!("L{i}")).collect();
                        o.push_str(&format!("    bb{bi}: {}\n", ids.join(", ")));
                    }
                }
            }
        }
        o.push('\n');
    }
    o
}

// ----- shared extraction --------------------------------------------------

fn storage_events(f: &Function) -> Vec<(usize, usize, &'static str, u32)> {
    let mut out = Vec::new();
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, instr) in b.instrs.iter().enumerate() {
            match &instr.kind {
                InstrKind::StorageLive(s) => out.push((bi, ii, "live", s.0)),
                InstrKind::StorageDead(s) => out.push((bi, ii, "dead", s.0)),
                _ => {}
            }
        }
    }
    out
}

fn bounds_checks(f: &Function) -> Vec<(usize, usize, u32, u32)> {
    let mut out = Vec::new();
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, instr) in b.instrs.iter().enumerate() {
            if let InstrKind::BoundsCheck { index, len } = &instr.kind {
                out.push((bi, ii, index.0, *len));
            }
        }
    }
    out
}

fn ownership_str(enums: &cave_sema::ty::EnumTable, ty: &cave_sema::ty::Ty) -> &'static str {
    if enums.is_move_only(ty) {
        "move-only"
    } else {
        "copyable"
    }
}

fn move_sites(f: &Function) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, instr) in b.instrs.iter().enumerate() {
            if matches!(instr.kind, InstrKind::Move { .. }) {
                out.push((bi, ii));
            }
        }
    }
    out
}

fn drop_sites(f: &Function) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, instr) in b.instrs.iter().enumerate() {
            if matches!(
                instr.kind,
                InstrKind::Drop { .. } | InstrKind::DropIf { .. }
            ) {
                out.push((bi, ii));
            }
        }
    }
    out
}

// ----- JSON (hand-rolled, no dependencies) --------------------------------

fn jstr(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            '\r' => o.push_str("\\r"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn render_json(
    program: &Program,
    facts: &[FnBorrowFacts],
    placement: &cave_ir::Placement,
    ir_errors: &[String],
    borrow_error_count: usize,
) -> String {
    let mut o = String::new();
    o.push_str(&format!("{{\"schema_version\":{SCHEMA_VERSION},"));
    o.push_str(&format!(
        "\"verification\":{{\"ir_verified\":{},\"ir_errors\":[{}],\"borrow_errors\":{}}},",
        ir_errors.is_empty(),
        ir_errors
            .iter()
            .map(|e| jstr(e))
            .collect::<Vec<_>>()
            .join(","),
        borrow_error_count
    ));
    o.push_str("\"functions\":[");
    for (fi, (f, fact)) in program.functions.iter().zip(facts.iter()).enumerate() {
        if fi > 0 {
            o.push(',');
        }
        o.push('{');
        o.push_str(&format!("\"name\":{},", jstr(&f.name)));
        o.push_str(&format!("\"is_main\":{},", f.is_main));
        o.push_str(&format!("\"ret\":{},", jstr(&f.ret.to_string())));
        o.push_str(&format!(
            "\"cfg\":{{\"blocks\":{},\"edges\":{},\"entry\":{}}},",
            f.blocks.len(),
            edge_count(f),
            f.entry.0
        ));
        // slots
        o.push_str("\"slots\":[");
        for (i, s) in f.slots.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            let name = match &s.name {
                Some(n) => jstr(n),
                None => "null".to_string(),
            };
            o.push_str(&format!(
                "{{\"id\":{i},\"type\":{},\"is_param\":{},\"placement\":{},\"ownership\":{},\"name\":{name}}}",
                jstr(&s.ty.to_string()),
                s.is_param,
                jstr(placement_str(s.placement)),
                jstr(ownership_str(&program.enums, &s.ty)),
            ));
        }
        o.push_str("],");
        // Per-allocation-site placement decision records (M4.0): eligibility is
        // distinct from selection, so M4.1's cost model can extend selection.
        o.push_str("\"seq_placement\":[");
        for (k, d) in placement.function(fi).decisions.iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            let inelig = match d.ineligibility {
                Some(r) => jstr(r.as_str()),
                None => "null".to_string(),
            };
            o.push_str(&format!(
                "{{\"slot\":{},\"elem\":{},\"eligible\":{},\"ineligibility\":{inelig},\"selected\":{},\"selection\":{}}}",
                d.slot.0,
                jstr(&d.elem.to_string()),
                d.eligible,
                jstr(d.selected.as_str()),
                jstr(d.selection.as_str())
            ));
        }
        o.push_str("],");
        // ownership events
        o.push_str("\"moves\":[");
        for (k, (bi, ii)) in move_sites(f).into_iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            o.push_str(&format!("{{\"block\":{bi},\"instr\":{ii}}}"));
        }
        o.push_str("],\"drops\":[");
        for (k, (bi, ii)) in drop_sites(f).into_iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            o.push_str(&format!("{{\"block\":{bi},\"instr\":{ii}}}"));
        }
        o.push_str("],");
        // storage events
        o.push_str("\"storage_events\":[");
        for (k, (bi, ii, ev, slot)) in storage_events(f).into_iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "{{\"block\":{bi},\"instr\":{ii},\"event\":{},\"slot\":{slot}}}",
                jstr(ev)
            ));
        }
        o.push_str("],");
        // bounds checks
        o.push_str("\"bounds_checks\":[");
        for (k, (bi, ii, idx, len)) in bounds_checks(f).into_iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "{{\"block\":{bi},\"instr\":{ii},\"index_value\":{idx},\"len\":{len}}}"
            ));
        }
        o.push_str("],");
        // loans
        o.push_str("\"loans\":[");
        for (k, l) in fact.loans.iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "{{\"id\":{},\"kind\":{},\"referent\":{},\"referent_named\":{},\"origin\":{{\"block\":{},\"instr\":{}}}}}",
                l.id,
                jstr(kind_str(l.kind)),
                jstr(&l.referent),
                jstr(&l.referent_named),
                l.origin_block,
                l.origin_instr
            ));
        }
        o.push_str("],");
        // active loans per block
        o.push_str("\"active_loans_by_block\":[");
        for (k, live) in fact.live_in.iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "[{}]",
                live.iter()
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ));
        }
        o.push(']');
        o.push('}');
    }
    o.push_str("]}");
    o.push('\n');
    o
}
