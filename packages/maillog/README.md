# maillog

A **read-only, offline** Postfix delivery-event counter — Cave's first
real-world application pilot ([ADR 0047](../../docs/adr/0047-maillog-pilot.md)).
The whole package is native Cave over `std`'s `fs` and `args`; it never writes,
makes no network calls, and touches neither mail delivery nor queue state, so it
is safe to run beside a live mailer.

## What it counts

Given a Postfix maillog, it reports five counts — **events, not messages**:

| count | meaning |
|---|---|
| `sent` | deliveries logged `status=sent` |
| `deferred` | delivery attempts logged `status=deferred` (a message can defer more than once — each is one event) |
| `bounced` | deliveries logged `status=bounced` |
| `malformed` | records whose `, status=` field is present but unreadable (e.g. a line truncated at the field) |
| `oversized` | lines longer than the carry bound (64 KiB), reported once and skipped |

A record is one log line. The delivery status is recognized **only as the
record's own field** — anchored on `, status=` and the ` (` that begins the
reason text — so a `status=` token in an unrelated message or inside a delivery's
free-text reason is not miscounted. Records with an untracked status (e.g.
`expired`) or no `, status=` field, and empty lines, are ignored. Lines are
reassembled across read-chunk boundaries (held in a buffer bounded by 64 KiB;
a longer line is counted `oversized`, skipped to the next newline, and counting
resumes), and a final line with no trailing newline is still counted.

## Build and run

Build the app through Quarry (needs the `cave` compiler and the `quarry` tool):

```sh
# from packages/maillog
quarry build --compiler /path/to/cave --manifest app/quarry.manifest
./app/quarry-out /var/log/mail.log
```

It prints the five counts, one per line, in the order `sent`, `deferred`,
`bounced`, `malformed`, `oversized`. Exit status is `0` on success, `1` if the
input cannot be opened or read, `2` on a usage error. No counts are printed
on an input error.

An optional second argument sets the read chunk size in bytes (default 65536); a
small value forces records to split across reads and is used by the tests to
exercise the line reassembly:

```sh
./app/quarry-out /var/log/mail.log 4096
```

To scan standard input explicitly, use `--stdin` as the source:

```sh
cat /var/log/mail.log | ./app/quarry-out --stdin 4096 --transport smtp
```

The same chunk and transport options apply to either source. A file literally
named `--stdin` can be read as `./--stdin`. The scanner borrows standard input
without closing it; path mode owns and closes its opened descriptor. Library
callers can use `count_fd` with a borrowed descriptor or `count_path`; both
accumulate into the supplied counts, including partial counts on a read error.
The 64 KiB bound applies to the line carry, while the read buffer uses the
selected chunk size.

### Multiple local files

```sh
./app/quarry-out --aggregate [--chunk-size N] [--transport NAME] -- FILE FILE [FILE ...]
```

The terminator and at least two explicit local paths are required. Options may
appear in either order before `--`, at most once each; chunk size is a decimal
integer from 1 to 65536 (default 65536), and transport must be nonempty. Every
argument after `--` is a literal UTF-8 path, even if it resembles a flag. Each
file is scanned independently, including its final unterminated line, and the
five counts are summed. An invalid invocation exits 2 before opening any file;
an input or counting failure exits 1 without printing counts. Files are processed
one at a time without concatenating them.

Aggregate mode is selected only when `--aggregate` is immediately followed by
`--`, `--chunk-size`, or `--transport`. Otherwise `--aggregate` is treated as a
legacy path; use `./--aggregate` to read a file with that name unambiguously.

### Filtering by transport

By default every transport is counted. The opt-in `--transport <name>` flag
**selects transport events** — only records whose Postfix program field
`postfix/<transport>[` names exactly that transport are counted:

```sh
./app/quarry-out /var/log/mail.log --transport smtp
```

The transport is read from the **first `postfix/` in the line** (the program
field in the prefix, which precedes any free text), up to the first of `[`, `/`,
`:`, or space — so a transport name appearing inside a free-text reason is not
matched. In the single-path and stdin forms, the flag may appear anywhere on the command line. It restricts which
records count; it does not change the status rules. `--transport smtp` scopes the
totals to real SMTP delivery, excluding transports such as `discard`, `error`,
`local`, and `lmtp`.

## Verification

The counts are checked against an independent reference parser over synthetic
fixtures (unrelated lines, a blank line, a delivery deferred twice then sent, a
bounce, an untracked `expired`, a truncated `status=`, a newline-less final line,
a `status=` in an unrelated message and in free-text reasons, mixed transports
with a transport name quoted in a free-text reason, and oversized lines), with
the Cave app run at chunk sizes from 1 byte up — every size must agree (see
`crates/cave-cli/tests/e2e.rs`). On a 2 GB production log the totals match
independent `grep -c` counts exactly, at a constant ~11 MiB peak memory; a 200 MB
single-line file is counted `oversized` at the same ~11 MiB, confirming the
line-buffer bound directly.

On that same saved 2 GB log, `--transport smtp` reproduced the counts of the
existing Rust bucketer (`blanketcat-mail-parser`'s `bcmp-parse`) to the event:
**1,566,317 sent, 8,736 deferred, 1,131 bounced**. That agreement is specific to
this fixture: the two tools apply different record rules (the bucketer also
requires a correlated `to=`+`dsn=` record), and they happen to coincide on the
`postfix/smtp` scope of this log — it is not a general guarantee. The default
(all transports) counts `1,577,501 / 8,737 / 1,131`; the difference is the
`postfix/discard` (+11,184 sent) and `postfix/error` (+1 deferred) transports.

## Limits (slice 1)

Counting only; no per-message/queue correlation, latency/relay statistics, time
windows, deferral-reason breakdown, follow (`tail -f`), automatic file discovery or compressed
files. These — and a faster scanner — are later slices.
