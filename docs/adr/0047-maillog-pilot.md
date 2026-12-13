# ADR 0047 — Mail-log analyzer: first production pilot

Status: adopted. First real-world application pilot (CLAUDE.md §11, email
infrastructure workloads). Scope: a **read-only, offline** Postfix delivery-event
counter, written in native Cave and built with Quarry (`packages/maillog`).

## Context

Cave's flagship application domain is email deliverability and high-throughput
mail infrastructure. A log analyzer is the smallest useful real workload that
exercises the pieces a mail tool needs — chunked file I/O, byte scanning, line
framing, and a counting pass — without touching mail delivery or queue state, so
it can run safely alongside a live Postfix instance. This is slice 1 of that
pilot: count delivery outcomes from a maillog.

## Decision

`packages/maillog` is a Cave package (pure Cave over `std`'s `fs`/`args`, no
foreign code in the package — CLAUDE.md §12) with a library module and a CLI app:

- `maillog <logfile> [chunk_size_bytes]` reads the file in `chunk_size`-byte reads
  (default 65536) and prints five counts, one per line: `sent`, `deferred`,
  `bounced`, `malformed`, `oversized`.

### Counting model

- A **record** is one line; the final record may lack a trailing newline. Lines
  are **reassembled across read-chunk boundaries** (a single partial line is held
  in a `carry` buffer between reads).
- Counts are **events, not messages**: a delivery can be deferred more than once,
  so a message deferred twice then sent is two `deferred` and one `sent`. Each
  record contributes at most one event.
- The delivery status is recognized **only as the record's own status field**,
  not any `status=` token: it is anchored on the Postfix field separator
  `, status=` and, for a tracked status, the ` (` that begins the reason text
  (`..., status=sent (250 ...)`). So a `status=` inside an unrelated message or
  inside a delivery's free-text reason is **not** miscounted. By field value:
  - `sent` / `deferred` / `bounced` followed by ` (` → that event is counted.
  - no letter after `, status=` (e.g. a line truncated at the field) →
    **malformed** (the delivery field is broken).
  - a tracked word not followed by ` (`, or an untracked word (e.g. `expired`) →
    **ignored**. No `, status=` field → **unrelated**, ignored. Empty lines →
    ignored.

`malformed` is reported separately so a data-quality signal (truncation or
corruption around the status field) is never silently folded into a delivery
count or lost among unrelated lines.

### Line buffering bound

The `carry` buffer is bounded by `max_line()` = **65536 bytes** (far above any
real Postfix line — the 2 GB sample's longest is 627 bytes). A line longer than
the bound is reported **once** as `oversized`, skipped to the next newline, and
counting resumes — so a single pathological or corrupt line cannot grow memory
without bound in an unattended run. An oversized line is not classified.

### Transport filter (opt-in)

By default every transport is counted. `maillog <log> [chunk] --transport <name>`
restricts counting to records whose Postfix program field names exactly that
transport. The transport is read from the **first `postfix/` in the line** — the
program field in the prefix, which precedes any free text — up to the first of
`[`, `/`, `:`, or space, so a transport name quoted in a free-text reason is not
matched. The filter **selects transport events**; it is applied before the status
rules and does not change them (a selected record is still classified by its own
`, status=WORD (` field). `--transport smtp` scopes the totals to real SMTP
delivery, excluding transports such as `discard`, `error`, `local`, and `lmtp`.
This keeps the default (count every status field, the slice-1 behavior) while
giving an smtp-only view on demand.

## Verification

- **Differential oracle** (CLAUDE.md §13): an independent reference parser (Python,
  whole-file read + split, different code from the Cave byte scanner) implements
  the same documented rules. A synthetic fixture covering unrelated lines, a blank
  line, a delivery deferred twice then sent, a bounce, an untracked `expired`
  status, a truncated `status=`, and a final line with no newline (totals
  `sent=3, deferred=2, bounced=1, malformed=1, oversized=0`) is counted by both.
  The Cave app is run at chunk sizes 1, 2, 3, 7, 64, and 1000000; **every** size
  must equal both the reference and the hand-verified totals — the 1/2/3/7-byte
  sizes split every record across reads, so agreement proves the line reassembly.
  Added fixtures pin the hardening: a `status=sent` in an unrelated banner line and
  `status=` tokens inside two deliveries' free-text reasons are **not** counted
  (only each record's own field is); an oversized line between two normal lines is
  reported once and counting resumes; an oversized final line without a newline is
  reported once. Focused tests cover an empty file, an unrelated-only file, and a
  newline-less final line.
- **Transport filter**: a mixed-transport fixture (smtp, discard, local, error,
  lmtp delivery records, plus a `local` bounce whose reason quotes
  `postfix/smtp[99]: ... status=sent`) is counted by the oracle and the Cave app
  at chunk sizes 1/2/3/7/64/1000000. The default counts all transports
  (`4 / 2 / 3`); `--transport smtp` counts only smtp (`2 / 1 / 1`) — the quoted
  `postfix/smtp` in the `local` reason is **not** read as the transport;
  `--transport local` selects the two local bounces (`0 / 0 / 2`). The 1/2/3-byte
  chunks split the prefix (and the transport token) across reads, so agreement
  proves the filter runs on the reassembled line.
- **Transport filter vs. the incumbent, on the saved log**: on the 2 GB
  `test/mail.log`, `--transport smtp` reproduces the production bucketer's
  (`bcmp-parse`) delivery-event totals **to the event — 1,566,317 sent, 8,736
  deferred, 1,131 bounced**; the default (all transports) stays `1,577,501 / 8,737
  / 1,131`, the extra being `postfix/discard` (+11,184 sent) and `postfix/error`
  (+1 deferred). The agreement is **specific to this fixture**: the two tools
  apply different record rules (the bucketer also requires a correlated
  `to=`+`dsn=` record and scopes to `postfix/smtp` by program), and they coincide
  only because every `postfix/smtp` delivery line on this log carries the full
  field shape. It is an observed match on this data, not a general equivalence.
- **Scale** (representative 2 GB production log, `test/mail.log`): the app's
  totals (`sent=1577501, deferred=8737, bounced=1131, malformed=0, oversized=0`)
  match independent `grep -c` counts exactly. Stricter parsing changed **no**
  count versus the first slice: on this clean file every `status=X` is the real
  `, status=X (` field, and the longest line (627 bytes) is far under the bound —
  the fixtures, not the real file, exercise the stricter rules. Runtime ≈ 36 s
  (~56 MB/s); **peak RSS ≈ 11 MiB** — constant in the file size.
- **Memory bound, directly**: a 200 MB file that is a single line with no newline
  is counted `oversized=1` at a **peak RSS of 11 MiB** (the carry never buffers
  the line), demonstrating the bound holds regardless of line length. Per-byte,
  bounds-checked scanning dominates the runtime; a faster newline scan is a later
  optimization, not a slice-1 requirement.
- **Cross-check against the production bucketer**: the pilot was run beside the
  existing Rust log tool (`blanketcat-mail-parser`'s `bcmp-parse -s`, a regex
  parser + queue-id correlator) on the same saved 2 GB `test/mail.log`
  (2,053,130,771 bytes, 11,855,521 lines), both read-only and offline, best of
  three runs:

  | | maillog (Cave) | bcmp-parse (Rust, `-s`) |
  |---|---|---|
  | wall (best / median) | 35.9 s / 35.9 s | 60.8 s / 61.3 s |
  | throughput | ~57 MB/s | ~34 MB/s |
  | peak RSS | 12.5 MiB | 107.3 MiB |
  | sent | 1,577,501 | 1,566,317 |
  | deferred | 8,737 | 8,736 |
  | bounced | 1,131 | 1,131 |

  The counts differ **by rule, not by error**. `bcmp-parse` scopes delivery
  events to the `postfix/smtp` transport (and requires a correlated `to=`+`dsn=`
  record); maillog counts the `, status=X (` field on **every** transport. The
  gap is exactly the non-smtp transports, confirmed by an independent `grep`
  oracle: `sent` +11,184 = `postfix/discard` lines (mail routed to the discard
  pseudo-transport, logged `status=sent`), `deferred` +1 = a single
  `postfix/error` line, `bounced` ±0. On the **common `postfix/smtp` scope the
  two agree to the line** (bcmp's `smtp_delivery` = 1,576,184 =
  1,566,317 + 8,736 + 1,131, with no record dropped for a missing `to=`/`dsn=`).
  Whether the discard transport *should* count as a delivery is a reporting
  choice, not a bug: maillog's slice-1 rule is "every status field is an event";
  a later transport filter is a candidate if the owner wants smtp-only totals.
- **Where the runtime goes** (page-cache-warm reference brackets on the same
  file): `cat >/dev/null` 3.0 s (I/O floor), `wc -l` **0.28 s** (an optimal
  SIMD/`memchr` newline scan), `grep -c ", status=sent ("` 0.95 s (an optimal
  substring search). maillog's 35.9 s is therefore **not** the newline scan
  (~0.8% of the time) nor I/O — it is the byte-at-a-time, bounds-checked
  classification walk over all 2 GB. **Runtime is not the limiting factor in the
  actual workflow**: maillog is already ~1.7× faster and ~9× lighter than the
  incumbent on the identical file, so scanner tuning is deferred. If it is ever
  pursued, the lever is bulk scanning (a `memchr`-style newline scan and a
  substring search for the `, status=` anchor, which the reference tools show do
  the whole job in ~1 s), not the newline scan taken in isolation.

## Consequences

Cave now has a first genuinely useful, verified application built with Quarry on
the native `std` file/args stack. The counting model (events, separate malformed)
and the differential-oracle method set the pattern for later mail workloads.

## Deferred

Per-message/queue-id correlation, delay/latency and per-relay statistics, time
windows, deferral-reason breakdown, streaming/follow (`tail -f`), multiple files
and compressed input, and a faster scanner. Any non-read-only or network feature
remains out of scope for the pilot.
