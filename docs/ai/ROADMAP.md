# Cave AI-native adoption roadmap (A-series) — living inventory

This is the **A0 deliverable** (CLAUDE.md §18): a reconciliation of the owner-approved
AI-native application program (CLAUDE.md §§17–18) against the *actual* repository —
`docs/STATUS.md`, the ADRs, and the real `cave` / `quarry` CLIs and `packages/`.
It records, per gate: **what works today**, **the evidence**, **what blocks the
next step**, and the **smallest next action**. It is a living document; keep it
reconciled with STATUS and the ADRs, and do not infer implementation from CLAUDE.md.

Status legend: ✅ works today (with evidence) · 🟡 partial · ⛔ absent.
Baseline for this inventory: commit `1e90be8`, 515 workspace tests passing; Linux
developer preview baseline `2828d71` (ADR 0079). Related living docs:
`docs/ai/evaluations.md` (AI evaluation harness/results), `docs/ai/features.json`
(machine-readable language feature list), `docs/ai/language-reference.md`,
`docs/DECISIONS.md` (ADR index).

---

## 1. Verified platform baseline (what exists today)

**Compiler / language (M0–M2 complete; M3–M5 in progress).** Native-compiled
statically-typed language: scalars, structs, fixed arrays, references + borrow
checking, owning sequences/`bytes`/`str`, enums + `match`, `Option`/`Result` + `?`,
modules + `use`, C FFI (`extern "C"` + `--link`), adaptive heap/data-stack placement.
C backend. See STATUS for the commit-by-commit record.

**Agent-facing compiler interfaces (the A1/A2 foundation that already exists).**

| Interface | Status | Evidence |
|---|---|---|
| `cave analyze <f> --memory\|--borrows [--json]` | ✅ | ADR 0009; IR/memory/borrow facts, human + JSON |
| `cave analyze --explain FILE:LINE [--json]` | ✅ | ADR 0075/0076; allocation site, data-stack eligibility, backing reason, responsible source use(s); JSON schema v8 (v8 adds `referent_named` to loans, ADR 0145) |
| `cave analyze --explain --compare <strategy>` | ✅ | ADR 0078; hypothetical placement under another strategy |
| `cave analyze --dep / --dep-edge` | ✅ | ADR 0077; package-scoped module binding for analysis |
| `quarry build` / `quarry analyze` (manifest) | ✅ | ADR 0077; `analyze` reuses the real build graph, forwards `--explain/--compare/--json` |
| `cave explain <CODE>` | ✅ | stable diagnostic codes |
| `cave check --json` / `quarry check --json` | ✅ | ADR 0085/0086; structured diagnostics (code, message, primary + related spans, notes) + optional repair `fix` |
| `quarry capabilities` / `cave capabilities` | ✅ | ADR 0087; self-describing index of the queries, schema versions, invocations, repair limits (derived from the constants) |
| `quarry analyze --inspect` | ✅ | ADR 0083/0084; one public symbol or a whole module's public API |
| `quarry analyze --export` | ✅ | ADR 0088; deterministic, fingerprinted API manifest artifact |
| `quarry search` / `cave search` | ✅ | ADR 0089; offline exact-name search over exported manifests, directly or via a saved `--build-index` / `--index` artifact |
| `quarry analyze --context` | ✅ | ADR 0090; bounded, task-scoped context bundle for a declared dependency |
| `cave verify <manifest> <source>` | ✅ | ADR 0088/0089; offline check that a manifest's fingerprint matches a local source file |
| `cave doc --json` / API manifests | ⛔ | no doc/manifest generation |
| `quarry agent {capabilities,context,inspect,repair,validate}` | ⛔ | none of the §17.1 agent verbs exist |
| `quarry impact` | ⛔ | no change-impact query |

**Ecosystem packages (all native Cave, built with Quarry).**

| Package | Role | Status / evidence |
|---|---|---|
| `granite` | HTTP server building blocks | 🟡 accept/read/respond, prefork 1..n (0050), keep-alive (0052), POST bodies (0054), TLS (0060). No router/middleware/typed req-resp/static assets/graceful-shutdown abstraction (routing is manual method+target matching in the app). |
| `magma` | I/O runtime (readiness loop) | 🟡 first slices (0080/0081): one-worker epoll multiplexing, partial read + write, slow-client isolation, measured vs single-worker. No handler interface, keep-alive, TLS, multi-worker. |
| `fetch` | synchronous HTTP/HTTPS client | ✅ ADR 0046 (POST, redirects); over std `http` (libcurl) + `tls` |
| `quartz` | JSON **reader** | 🟡 read-only; no JSON writer/encoder |
| `smtp` | SMTP client | ✅ STARTTLS (0063), TLS-required guard (0064) |
| `imap` | IMAP client (**read-only**) | 🟡 resolve→verify TLS→auth/preauth→CAPABILITY/EXAMINE/UID-FETCH header; no writes (paused, ADR 0073) |
| `tui` | terminal UI | ✅ ADR 0055/0057 |
| `maillog` | Postfix delivery-event counter (offline) | ✅ |
| `echo` | tiny loopback HTTP echo app | ✅ (first POST-body consumer) |
| `dashboard` | **reference full-stack app** | ✅ end-to-end demo (0074); see §3 |

**std modules (platform bindings behind narrow shims):** `args`, `fs`, `proc`,
`net` (TCP + now epoll readiness, 0080/0081), `http` (libcurl), `tls` (OpenSSL),
`sqlite` (0048), `term`, `std`. ⛔ no crypto/password-hash surface, no Postgres, no
S3, no templating.

---

## 2. A-gate reconciliation (§18)

### A0 — Inventory and adoption plan — 🟡 **this document**
This file + ADR 0082 are the A0 artifact. Remaining A0 work is kept light: keep it
reconciled each slice. **Next action:** adopt ADR 0082 and begin the first A1 slice
(§4).

### A1 — Agent semantic intelligence — 🟡 partial (symbol inspection landed)
**Works:** `cave analyze` (memory/borrow/explain/compare) and `quarry analyze` give
stable, versioned (schema v8) read-only semantic facts with source spans, served
through a package manifest. **New (ADR 0083/0084):** `cave analyze --inspect …` /
`quarry analyze --inspect …` resolves, in the caller's declared scope (no global
lookup), either **one public symbol** (`alias::name` → signature + defining span) or
a **whole module's public API** (`alias` → functions, struct fields, enum variants,
sorted deterministically; `unsupported` explicit; private helpers excluded) — in
versioned JSON (`schema_version` 2), before the app imports it. Structural
hallucination resistance (made-up → not-found, undeclared → out-of-scope).
Verified by `quarry_inspect_resolves_a_declared_api_and_resists_hallucination` and
two fresh-agent evals (`docs/ai/evaluations.md`): one found Fetch's GET signature +
definition from a single query; one went from the bare `fetch` alias to a compiling
GET-with-timeout program, discovering the whole API (functions + `Options`/`Response`
/`FetchError`) with no source opened. Documented in `docs/ai/INTERFACE.md`.
**Structured diagnostics + repair candidates (ADR 0085/0086):** `cave check --json`
/ `quarry check --json` emit the compiler's diagnostics as JSON (code, message,
primary + related spans, notes) over the resolved graph, script-useful exit status,
building nothing — and, where the compiler is **certain** of the edit (an unambiguous
missing closing delimiter), a machine-applicable `fix` (edit + rationale + source
range + `fnv1a64` file fingerprint for staleness); ambiguous cases (e.g. E0500)
carry `fix: null`. Two fresh-agent evals closed the loop: one diagnosed a
use-after-move (invalid use *and* its causing move) and repaired it preserving the
binary payload + timeout; one applied a precise repair candidate from the JSON alone,
checking the fingerprint first, and re-verified with `quarry check`
(`docs/ai/evaluations.md`). Documented in `docs/ai/INTERFACE.md`.
**Self-describing (ADR 0087):** `quarry capabilities` / `cave capabilities` index
the queries, their schema versions, invocations, and repair limits — derived from
the live constants and the parser's allowlist, reachable from `quarry`'s bare usage.
A fresh-agent eval with **no command briefing** discovered the queries, found a
dependency's API with `inspect`, and diagnosed + repaired a compile error with
`check` end to end (`docs/ai/evaluations.md`). **A1 is now self-describing and
demonstrated end to end** (discover → inspect → diagnose → repair → verify).
**Blocks the next step:** inspection shows source-spelled types only. `check --json`
repair candidates cover three bounded producers: unambiguous missing closing
delimiters, E0202 local `let`-to-`var` replacements, and missing `use std::Option`
or `use std::Result` imports (`docs/ai/INTERFACE.md:583-613,442-449`;
`crates/cave-cli/src/main.rs:2867-2870`). The candidates are compiler-proposed
edits for the caller to apply; uncertain diagnostics have `fix: null`. The
fingerprint is a non-cryptographic staleness aid, not authentication
(`docs/ai/INTERFACE.md:605-610`). Coverage is bounded: see
`repair_preview_end_to_end_and_validation`, `immutable_local_repair_candidates`,
and `missing_std_import_repair_candidates` in `crates/cave-cli/tests/e2e.rs`.
There is no `context`/`validate` verb, workspace-wide check, or persistent
transport.
**Smallest next action (→ A2):** a stored/exported API manifest + package search
over the inspection/listing facts, adding its own entry to the capabilities index.

### A2 — Discoverable ecosystem and context — 🟡 manifests landed
**New (ADR 0088):** `quarry analyze --export <alias>` generates a **deterministic,
fingerprinted API manifest** for a declared package module from the same compiler
data as `--inspect` — public signatures, struct fields, enum variants, source
locations, a `source_fingerprint` (fnv1a64) for staleness, stable (basename) paths,
byte-identical regeneration. An offline fresh-agent eval read Fetch's `get`/`Options`
/`FetchError` from the manifest file alone, matching live inspection
(`docs/ai/evaluations.md`). Listed in `capabilities`.
**Search (ADR 0089):** `quarry search` / `cave search` does offline exact-name search
over exported manifests — every match deterministically (both packages exporting a
name), with signatures and source fingerprints; explicit no-match and unsupported
versions. An offline eval resolved which of two `get`s supports GET-with-timeout from
the manifest signatures/types alone (`docs/ai/evaluations.md`).
**Context bundle (ADR 0090/0091):** `quarry analyze --context <alias> [--budget
<bytes>] [--skip <n>]` returns a bounded, task-scoped bundle for one declared
dependency — the binding, public declarations as a deterministic prefix, a `complete`
flag, `omitted_count`, a `page` cursor, and `how_to_request`. `--budget` bounds the
**whole response** (ADR 0091): the omitted list became a fixed-size count + `--skip`
pagination; a too-small budget is a usage error. An acceptance eval (the dashboard's
Fetch integration, small budget) had an agent see the bundle was incomplete, request
the omitted declarations directly, and distinguish the declared dep from a stray
manifest by binding/fingerprint (`docs/ai/evaluations.md`); it also prompted fixing
`--inspect` to resolve struct/enum types. **A2's core is in place** (manifests,
search, context) and self-describing.
**Freshness (ADR 0088/0089):** `cave verify <manifest.json> <source.cave>` closes the
one piece search/export deliberately deferred — given both inputs, it reports whether
the manifest's recorded fingerprint matches the source's raw bytes. Both outcomes exit
0 with a deterministic `manifest-verification` object (`recorded_fingerprint`,
`computed_fingerprint`, boolean `matches`); every bad input (wrong arity, unreadable
operand, malformed/ambiguous JSON, an unresolved/unsupported manifest, a missing or
ill-formed fingerprint) exits 2 with a specific stderr diagnostic. `schema_version` is
validated as an exact integer (strict JSON reader, no `f64` rounding); the result is
scoped to fingerprint equality — not authenticity, dependency freshness, or build
validity. Listed in `capabilities`; documented in `docs/ai/INTERFACE.md`.
**Persistent index:** `cave search --build-index <manifest.json>...` (or `quarry
search --compiler <cave> --build-index …`) validates explicit exports with the strict
reader and prints one deterministic, separately versioned `api-search-index`
artifact (saved by stdout redirection; all-or-nothing, operand order does not change
the bytes). `cave search --index <index.json> [--symbol n] [--package n]` queries it
offline in a later session — after the manifests and sources are gone — returning the
same schema-v1 response as direct search over the same operands (shared ordering and
rendering). Bad artifacts and mode/argument errors exit 2 with empty stdout. Listed in
`capabilities` (`forms`, `index_schema_version`).
**Validation fix (prerequisite for the workspace graph):** Quarry's shared
build/check/analyze walk now reads each optional child manifest once. Only an
`ENOENT` open makes a package a leaf. Any other open failure, and any read
failure, fails closed before compiler launch with an escaped-path diagnostic. The
walk traverses those same bytes. A directory given as the project entry is
rejected before launch, while an empty entry file is still accepted. Evidence:
`quarry_optional_child_manifest_and_entry_probes_fail_closed` plus the existing
`quarry_*` regressions (`docs/STATUS.md`). The workspace graph query itself is
still **pending**.
**Blocks the next step:** saved-index search supports case-sensitive prefix and
substring selectors with bounded pagination; prefix results already rank exact-name
matches first, then longer prefix matches
(`docs/ai/INTERFACE.md:228-294,583-590`). Fuzzy search and task-relevance ranking
remain gaps. Context bundles list other-module types their API uses
(`external_types`, ADR 0109) but still do not follow them transitively, and
cover one declared dependency, not a module or workspace
(`docs/adr/0090-*.md`, `docs/adr/0091-*.md`). Refresh requires re-running
`--build-index` over fresh exports; there is no automatic refresh. Saved indexes
and their FNV fingerprints provide neither authentication nor automatic freshness
(`docs/ai/INTERFACE.md:292-298`).
**Module scope (ADR 0106):** `--from <id>` makes `--inspect`, `--export`
and `--context` resolve in the scope of any module the workspace graph lists.
So every loaded module, including a dependency's own siblings, has a bounded
context bundle. The exception is an entry named like a built-in, which no
query reaches. For every other recorded import, the query agrees with the
loader's binding (`module_scoped_queries_from_another_module`).
**Smallest next action:** a combined workspace context bundle with a
cross-module budget policy, or following referenced types, chosen by an
evaluation of a fresh agent walking a multi-module change.

### A3 — Complete thin web vertical slice — 🟡 incomplete
A3 targets a full web vertical: HTTP, storage, typed validation, templates,
authentication and authorization, integration tests, and Linux packaging.
**Have:**

- The experimental loopback SQLite-backed Records app composes Granite and Quartz
  for tested create, list, detail, update and delete flows, bounded escaped JSON
  list and detail responses, cursor pages, and exact title and note filters
  (`records_list_create_show_and_persist`, `records_update_submission`,
  `records_delete_confirmation`, `records_delete_submission`,
  `records_json_list_is_bounded_escaped_and_reports_errors`,
  `records_json_detail_round_trips_and_reports_errors`,
  `records_json_cursor_pages_and_filters`, `records_exact_title_filter`, and
  `records_exact_note_filter` in `crates/cave-cli/tests/records_app.rs`). The
  create (`POST /records`) and update (`POST /records/{id}`) form submissions
  return 415 for absent, repeated or unsupported Content-Type values; oversized
  bodies return 413, including with absent or unsupported media types. Delete
  submissions succeed without Content-Type.
  Dynamic routes preserve fallback responses
  (`records_submission_media_types` and
  `records_dynamic_routes_preserve_fallback_responses` in
  `crates/cave-cli/tests/records_app.rs`). Anonymous sessions and CSRF
  protect every POST (ADR 0101). Users sign in with Argon2id passwords,
  with rotation, attempt limits and audit (ADR 0102, 0103). Records are owned
  by users, behind deny-by-default routes, with isolation tests (ADR 0104).
  A relocatable release with `smoke.sh`, backup and restore, and an example
  systemd unit, is staged by `packages/records/package.sh` and was rehearsed
  on a clean Debian 13 host (ADR 0105). The app has no TLS.
- Granite request handling supports bounded dynamic route registration, exact
  route precedence over dynamic routes, and raw (not percent-decoded) captures
  selected at read time; query parsing uses caller-supplied field and byte bounds.
  Content-Type access returns the trimmed single value, or empty when absent or
  repeated; media-type matching is case-insensitive and ignores parameters.
  Header lookup distinguishes absent, single and repeated values
  (`dynamic_route_validation_and_limits` and
  `dynamic_routes_select_raw_captures_at_read_time` in
  `crates/cave-cli/tests/granite_routing.rs`, `queries_on_real_requests` in
  `crates/cave-cli/tests/granite_query.rs`,
  `content_type_values_and_media_types` in
  `crates/cave-cli/tests/granite_content_type.rs`, and
  `request_header_values` in `crates/cave-cli/tests/granite_header.rs`).
- `packages/quartz/src/quartz.cave` implements `render_template(src: &str,
  names: &[str], values: &[str], limit: i32) -> Result<bytes, TemplateError>`.
  It returns owned output or `InvalidLimit`, `Syntax(pos)`, `Missing(pos)`, or
  `Limit(pos)`. Trusted templates allow text, balanced p/span/div tags and
  placeholders; values are escaped as HTML text and attributes are rejected.
  `confined_templates_render_and_reject_invalid_input` in
  `crates/cave-cli/tests/quartz_output.rs` covers escaping and rejection.
- `packages/granite/src/granite.cave` provides bounded `parse_form` with caller
  `max_fields` and `max_field_bytes`, `form_allowed_names`, required and optional
  boolean, choice, decimal and signed-decimal accessors, and
  `form_text_length_valid`. This is form-body validation, not general request
  validation. `crates/cave-cli/tests/granite_form.rs` covers parsing limits and
  these accessors in `too_many_fields_is_rejected_with_code_2`,
  `oversized_fields_are_rejected_with_code_3`,
  `allowed_names_validate_without_modifying_forms`,
  `required_boolean_accepts_only_exact_spellings_and_reports_errors`,
  `choice_accessors_validate_and_return_first_matching_index`,
  `decimal_accessors_check_syntax_bounds_and_named_lookup`,
  `signed_decimal_accessors_validate_syntax_bounds_and_lookup`, and
  `decoded_text_length_uses_inclusive_byte_bounds`.
- SQLite checked owned and caller-buffer column reads are implemented in
  `std/sqlite.cave` and `std/sqlite_shim.c`; see
  `text_and_blob_columns_round_trip_and_reject_invalid_reads` in
  `crates/cave-cli/tests/sqlite_columns.rs` and
  `sqlite_column_into_reads_checked_payloads_into_caller_buffers` and
  `sqlite_column_into_sanitizer_clean` in `crates/cave-cli/tests/e2e.rs`.
- Linux dashboard staging uses `examples/dashboard-demo/stage.sh` and `examples/dashboard-demo/staged-run.sh`;
  `stage_build_launch_and_reproduce` in `crates/cave-cli/tests/dashboard_stage.rs`
  checks a relocated stage and build-tool stand-ins when sockets are available.
  The recorded relocation run used host runtime tools and libraries; it establishes
  neither source-tree isolation nor compatibility on other hosts, and does not
  complete the packaging gate. Other STATUS staging entries record different
  pass, failure and skip outcomes for their respective runs; they are not evidence
  of a single completed gate.

- The built-in `crypto` module (ADR 0097) supplies OS randomness
  (`random_bytes`, `token_hex`) and the constant-time `equal`. These are the
  first prerequisites for session and CSRF tokens
  (`crypto_random_bytes_tokens_and_equality`,
  `crypto_random_failure_is_reported_not_replaced` and
  `crypto_program_is_sanitizer_clean` in `crates/cave-cli/tests/e2e.rs`).

**Missing:** TLS in front of the app (a reverse proxy is documented, not
provided); concurrent connections; portability of a stage between
distributions (build on the target); running the systemd unit under test
(checked with `systemd-analyze` only). The A3 pieces (HTTP, storage,
validation, templates, sessions, CSRF, authentication, authorization,
integration tests, a Linux release) each exist for this example. **Blocks:** closing A3 waits on the owner's decision below; A1/A2
discoverability also helps. **Smallest next action:** the A3 security design is
ADR 0098, and its living plan is `docs/ai/SECURITY.md`. `digest` (ADR 0099)
supplies SHA-256 and HMAC. Granite's session and CSRF helpers are ADR 0100
(`crates/cave-cli/tests/granite_session.rs`). Records has anonymous sessions and CSRF
(ADR 0101). The `password` built-in
(ADR 0102) provides Argon2id hashing. Records has users, sign-in, sign-out,
rotation, attempt limits and audit events (ADR 0103), and records owned by
users with deny-by-default routes and isolation tests (ADR 0104), which
completes ADR 0098. Linux packaging is ADR 0105. A3's remaining decision is
whether this loopback example is enough to close the gate, or whether TLS
and concurrency must come first. Security design for A3/A5 begins now: even read-only
agent inspection treats repo/package content as untrusted data, redacts secrets,
and makes no implicit network call.

### A4 — Founder starter and core services — ⛔ absent
**Missing:**
- `quarry new` and `quarry dev`, and a SaaS starter;
- Postgres;
- billing, email, jobs, storage and observability libraries as a coherent stack.

**Exists, as an example rather than a starter** (corrected 2026-12-09; this
entry used to say auth was the first gap):
- the records app (A3, above) has sessions, CSRF, Argon2id sign-in,
  per-user ownership and its own startup schema migration;
- the dashboard (§3) is the other real vertical slice.

**Depends on:** A1 and A2 for discoverability, the §17.3 stack rows, and the
owner's A3 decision.

### A5 — Contracts and capabilities — ⛔ absent (design to start early, §17.5/17.6)
No contract system, no capability manifest/enforcement. Per CLAUDE.md, begin the
*design* and threat model early rather than after shipping features; no code claim yet.

### A6 — Safe agent maintenance — 🟡 first queries only (depends on A1/A2)
**Exists** (corrected 2026-12-09):
- **Impact and diff queries:** `cave analyze --callers` and
  `--transitive-callers` (checked IR callers), `--calls`, and the offline
  `cave api-diff` over exported manifests (callables and `--structs`);
- **Context:** `--context` bundles and the `--workspace` graph.
- **Maintenance evaluations on an existing app** (all on Haiku, all recorded
  in `docs/ai/evaluations.md`): adding a feature (records CSV export), a bug
  fix from a user report (records authorization leak) and a multi-file refactor
  (records session module). Each met its held-out done-when.
- **A two-session feature across a context reset** (records account page). A
  written `HANDOFF.md` was the only carry-over, and it met its held-out
  done-when.

**Missing:**
- a validation planner. It waits for a Cave test runner: Cave source has no
  way to declare a test yet, which is an owner decision (STATUS);
- `quarry impact`;
- unused-import reporting, an open proposal that needs an ADR (see STATUS).

Regression fixtures today include the e2e suite.

### A7 — Production operation — 🟡 earliest pieces only
Preview source-build from a clean checkout works and is verified on two distros
(ADR 0079; Gentoo + Debian 13). No release-artifact packaging, deploy plan,
backup/restore, rollback, health/readiness, or service security. Depends on A4.

### A8 — Comparative evidence and adoption — 🟡 harness exists, evidence thin
An AI evaluation methodology/harness exists (`docs/ai/evaluations.md`) and Magma has
a reproducible I/O comparison (ADR 0081: under slow readers ~7,200 req/s vs ~21 for a
blocking single worker; blocking worker faster with no stalls). No multi-model /
multi-language adoption benchmark suite yet. Extend per gate.

---

## 3. Reference founder application: the mail dashboard

The email-deliverability dashboard (`packages/dashboard`) is the program's
integration workload (CLAUDE.md §18 "Flagship founder application"). **Today it
works end to end, unauthenticated:** synthetic Postfix log → Maillog counts → SQLite
→ Granite serves `GET /counts` over loopback TLS → counts TUI (ADR 0074; one-command
`examples/dashboard-demo/run.sh`, verified in CI and on Debian 13).

**First missing prerequisite for authenticated use: secure password hashing in
`std`.** Authenticated use (§17.3 Authentication row: password hashing, sessions,
CSRF, secure cookies, reset/verification, roles, tenant isolation, rate limiting,
audit) has an entire dependency chain, none of which exists. Walking the chain to its
root:

1. **A credential primitive — ⛔ the first blocker.** There is no way to store or
   verify a login. `std` exposes no password hashing (no argon2/bcrypt/PBKDF2
   surface); OpenSSL is already linked by `std/tls` but its KDF/HMAC functions are
   not exposed. Per the Cave-native rule, extend `std` first: expose a vetted
   password hash + constant-time verify (argon2id behind a narrow `std` boundary, or
   PBKDF2-HMAC-SHA256 reusing the already-linked OpenSSL) — not hand-rolled crypto.
2. **Session management — ⛔** (depends on 1): signed or server-stored sessions,
   secure/HttpOnly cookies, CSRF tokens. Granite has POST bodies (0054) and TLS
   (0060) but no cookie/session/header-set abstraction.
3. **A user store — 🟡** (SQLite exists, 0048/0051): a `users` table + parameterized
   queries; Granite would need a login/logout route beyond manual target matching.

So the **smallest unblocking step toward an authenticated dashboard is a
password-hash/verify capability in `std`**, with session cookies in Granite as the
immediate dependent. This belongs to A4 (and its security obligations to A5), and
should not be started before the A1/A2 discoverability slices unless the owner
reprioritizes — it is recorded here as the dashboard's identified first gap, per the
A0 charge.

---

## 4. First implementation slice (A1) — ✅ delivered (ADR 0083)

**Machine-readable inspection of a real package API through Quarry** — the owner's
proposed A1 slice. Confirmed missing by this inventory, now **delivered** as
`cave analyze --inspect` / `quarry analyze --inspect` (ADR 0083; see A1 above and
`docs/ai/INTERFACE.md`). Original scope, kept for the record:

**Goal:** give a fresh agent a manifest and a symbol name and have it get the
symbol's **signature** and **source location** (file:line) from the compiler's
*resolved* package graph — without guessing the API. Concretely, find a real `fetch`
function, its signature, and where it is defined.

**Build on what exists:** reuse `quarry analyze`'s manifest → build-graph resolution
(ADR 0077) and the compiler's resolved symbol table / spans that back
`cave analyze`. Add a read-only `inspect`-style query (name TBD per §17.1, e.g.
`quarry agent inspect --symbol fetch::get` → JSON: resolved signature, parameter and
return types, ownership/borrow of params where known, defining file:line, package
provenance + schema version). Read-only; no mutation; treat package docs as
untrusted data; deterministic, stably-ordered output.

**Acceptance / rejection tests (A1 exit-gate flavored):**
- A manifest that imports `fetch`: querying a real exported symbol returns its true
  signature and the exact `packages/fetch/src/fetch.cave:<line>` location.
- A **nonexistent** symbol → an explicit "not found" (never a fabricated signature).
- A symbol in a package **not** declared by the manifest → not resolvable in that
  scope (mirrors build-time module scoping).
- Stale/edited source → location/signature reflect the queried snapshot.
- JSON carries a schema version; output is deterministic.

**Dependencies:** none beyond the current resolved-graph + analyze core. **Why
first:** it extends "show me why" from *why did this compile this way* to *what am I
allowed to call* — the discovery step an agent needs before writing code — and it is
the seam from A1 (semantic inspection) into A2 (package API discovery).

---

## 5. Cross-cutting risks and obligations

- **Security starts now, not after features (§17.5/17.6).** Even read-only agent
  inspection must treat repository/package content as untrusted data, redact
  secrets, and make no implicit network calls. Capability/contract design is a
  standing A5 obligation to sketch alongside A1/A2.
- **No fabricated support.** Every gate here is marked by verified evidence or as
  absent; do not mark a gate complete because a command name exists.
- **Cave-native rule.** Missing capabilities (e.g. password hashing) are added to
  `std`/runtime behind narrow boundaries using vetted libraries — never hand-rolled
  crypto, never a parallel non-Cave package.
- **Evidence over claims (§17.10/A8).** Adoption targets are set only after baseline
  measurement; report where Cave loses (e.g. Magma's no-stall case).
