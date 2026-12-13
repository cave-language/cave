# ADR 0076 — Source locations for every ineligibility reason in `cave analyze --explain`

Status: adopted. Refines ADR 0075: `cave analyze --explain` now points at the source
use(s) responsible for *any* data-stack ineligibility — the `&mut` borrow(s) for
`mut-borrowed` and a traceable origin for `foreign-buffer`, not only the escaping use for
`escapes-frame`. The single `escape` field becomes a `sites` list (a reason can have
several). Placement behavior is unchanged.

## Context

ADR 0075 answered "why did this buffer go to the heap?" and, for an *escaping* buffer,
pointed at the escaping use. The "show me why" evaluation (ADR 0074's follow-up) then hit
the gap on the feature's own first case: the dashboard's `send_json` `body` is heap
because it is `mut-borrowed`, and the tool named the reason but not **which** use created
the borrow — the agent had to read `build_json(c, &mut body)` itself. The decision should
be answerable from a single command.

## Decision

The placement decision record (`SeqDecision`) carries a `sites: Vec<ReasonSite>` (was
`escape: Option<EscapeSite>`), where `ReasonSite { span, kind }` and `SiteKind` is one of
`returned` / `passed-to-call` / `moved-out` (escape), `mut-borrow`, or `call-origin`. The
sites gathered for a component match its chosen ineligibility reason:

- **`escapes-frame`** → the escaping use(s), as before.
- **`mut-borrowed`** → **every** `&mut` borrow of the component, captured where the
  analysis already records the reason (the `Borrow{kind:Mut}` instruction). Listed in
  source order; the text output labels "N sites" when there is more than one.
- **`foreign-buffer`** → the **store** that brought the buffer into the frame
  (`call-origin`), reported **only when traceable**. A buffer that is foreign because it
  is a *parameter* has no such store and gets no site. A foreign buffer has no local
  `seq_new`, so `--explain` also makes it queryable by its binding line.

Captured during the existing scan (borrow site per slot, store span per stored value);
nothing new is computed about placement. Text lists each site under `caused by`; `--json`
replaces the `escape` object with a `sites` array (schema bumped to **v6**).

The docs' explanation is also corrected: the ineligibility reasons are framed as **Cave's
current placement rule** (data-stack admits only non-escaping, non-`&mut`-borrowed,
frame-local buffers). ADR 0075's wording that a mutably-borrowed buffer must avoid
"data-stack relocation" because "heap never relocates" was stronger than the compiler
establishes — heap-backed buffers can reallocate too; the rule is simply that the current
placement excludes mutably-borrowed buffers from the data stack.

## Verification

`analyze_explain_reports_why_a_buffer_is_on_the_heap` (e2e) now also covers: a
`mut-borrowed` buffer with **two** `&mut` borrows → both sites listed (text "2 sites",
lines 21 and 23; JSON two `mut-borrow` entries); a `foreign-buffer` bound from a call →
a `call-origin` site; escape and eligible cases unchanged (JSON schema v6). 512 workspace
tests.

**The dashboard question is now answerable from one command:** `cave analyze
packages/dashboard/app/src/main.cave --dep … --explain …:186` reports `send_json`'s
`body` as *heap, mut-borrowed, caused by main.cave:187:19 (mut-borrow)* — i.e. it points
straight at `build_json(c, &mut body)` — in both text and JSON.

## Consequences

Every ineligibility reason the compiler reports now carries the source location(s) that
caused it, so an agent or person can go from a buffer to the responsible code in one step.
The `sites`/`SiteKind` shape generalizes cleanly to future reasons.

## Deferred (unchanged from ADR 0075)

Parameter origins for `foreign-buffer` (no span to point at today); counterfactual
placement in `analyze`; and Quarry-manifest integration so deps need not be passed by
hand.
