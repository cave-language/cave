# ADR 0074 — Reproducible full-stack dashboard demo

Status: adopted. Adds a one-command demo that builds and runs the whole Cave
mail-dashboard pipeline from a clean checkout — synthetic Postfix log → Maillog → SQLite
→ Granite over loopback TLS → the counts TUI — and verifies the displayed counts equal a
known fixture. To make the stack TLS end-to-end it gives the TUI a TLS fetch path and a
headless `show` form.

## Context

The ecosystem now has the pieces for a real app — Maillog (log counting), the
SQLite-backed dashboard, Granite with TLS, and the Fetch/Quartz/`tui` counts viewer — but
nothing wires them into a single thing a person can run and check. The viewer also fetched
only plaintext `http://`, so the stack could not be demonstrated over TLS as the dashboard
already serves it. A runnable demo is both a showcase and the substrate for the "show me
why" evaluation (a fresh agent making and verifying a change).

## Decision

- **TUI gains TLS + a headless form.** `fetch_counts` takes a `ca` path: non-empty →
  `https://` with `Options.ca` set (verify against that bundle), empty → plaintext as
  before. The interactive viewer accepts a trailing `[ca]` argument; a new
  `counts-tui show <port> <ca> [timeout]` fetches once and prints the five counts (the
  values the viewer displays) for scripting and verification.
- **A checked-in synthetic log.** `examples/dashboard-demo/sample-maillog.log` (10 lines)
  has known counts — sent=3, deferred=2, bounced=1, malformed=1, oversized=0 (an
  `expired` line and the non-delivery lines are ignored, and one line is truncated at
  `, status=` to produce the malformed count).
- **One script + one short guide.** `examples/dashboard-demo/run.sh` does six steps:
  build `cave` (cargo); build `quarry` (cave bootstraps it); build Maillog, the dashboard,
  and the TUI with Quarry; `dashboard end2end` to count + store + read back; mint a
  loopback cert and `dashboard serve … cert key` over HTTPS; `counts-tui show` over TLS and
  compare to the fixture. `examples/dashboard-demo/README.md` is the guide.

Everything runnable is native Cave built with Quarry; the only non-Cave parts are the
libraries `std` binds (OpenSSL, SQLite, libcurl) and the one-shot `openssl` CLI for the
throwaway certificate.

## Verification

`dashboard_demo_tui_shows_fixture_counts_over_tls` (e2e, gated on cc + libsqlite3 + libssl
+ libcurl) runs the same pipeline: `dashboard end2end` on the fixture prints and stores
`3 2 1 1 0`; the dashboard serves `/counts` over TLS; `counts-tui show` fetches it over
HTTPS (cert verified) and prints `3 2 1 1 0` — asserted equal to the fixture. The script
itself was run end to end from a clean `cargo build`. 511 workspace tests.

## Consequences

Cave has a thing people can run in one command that exercises the ecosystem — two
Quarries' libraries, `std`'s TLS/SQLite/HTTP shims, and the package tool — and a CI test
that keeps it honest. The headless `show` and the checked-in fixture also make the stack a
fixed target for the "show me why" agent evaluation (next: hand a fresh agent one real
change and see whether it can explain and verify it from the docs, diagnostics, and
tests).

## Deferred

A single Cave "demo" orchestrator binary (the shell script is deliberate — it shows the
real commands); packaging/installation; non-loopback and multi-host operation; additional
dashboard widgets.
