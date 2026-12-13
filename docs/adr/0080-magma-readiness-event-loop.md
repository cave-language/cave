# ADR 0080 — Magma: a single-worker readiness event loop (M7, first slice)

Status: adopted. Starts Magma, Cave's native I/O runtime Quarry, with the smallest
question worth answering: **can one worker wait on many connections at once, so a
client that stalls mid-request does not hold up one that is ready?** It adds the
minimum readiness primitive to `std::net` (non-blocking mode + an epoll instance)
and builds the event loop in native Cave. Plaintext, one worker; keep-alive, TLS,
a per-request handler, and Granite integration are deferred.

## Context

Granite (ADR 0049) serves with **process** workers: `prefork(n)` runs one blocking
accept loop per process, each handling a single connection at a time with a
deadline (`SO_RCVTIMEO`). A slow client therefore occupies a whole worker until its
deadline; `n` workers tolerate `n-1` stalls. That is a real baseline for parallel
throughput, but it answers a different question from the one an async runtime
exists for: letting a **single** worker make progress on whichever connection is
ready while others wait. Magma is the planned flagship async Quarry (CLAUDE.md
§10); before any scheduler, futures, or thread-sharing design, it needs one
concrete, measured reason to exist. This slice is that reason.

`std::net` (ADR 0049) had only blocking primitives. The missing piece is a
**readiness** mechanism: a way to wait on several descriptors and learn which can
make progress, plus non-blocking descriptors so acting on one never blocks on
another.

## Decision

**The minimum readiness primitive, in `std::net`** (all libc; no `-l` flag). Five
calls, routed through the header-checked `net_shim.c` like the rest of `net`:

- `set_nonblocking(fd) -> i32` — `O_NONBLOCK` via `fcntl`; `accept`/`recv`/`send`
  then return `-errno` (`-EAGAIN`) instead of blocking.
- `epoll_create() -> i32` — an epoll instance (its own descriptor; the caller
  closes it).
- `epoll_add(epfd, fd) -> i32` / `epoll_del(epfd, fd) -> i32` — register/unregister
  a descriptor for read readiness (level-triggered; `EPOLLRDHUP`/`HUP`/`ERR` are
  always reported, so a peer close also wakes the loop).
- `epoll_wait1(epfd, timeout_ms) -> i64` — wait for **one** ready descriptor up to
  `timeout_ms`. Returns the ready fd (`>= 0`), `-1` on timeout, or `-2 - errno` on
  error (`EINTR` retried internally).

`epoll_wait1` returning one descriptor per call keeps the FFI free of arrays (Cave
cannot yet pass a `&[i32]` to C); level-triggered readiness re-reports a
still-ready descriptor on the next call, so a loop drains them one at a time. epoll
(not `poll`) per CLAUDE.md §10's "epoll first".

**The event loop, in native Cave** (`packages/magma`, a Quarry). `serve_until`
keeps a table of connections and multiplexes them through one epoll instance:

- Each accepted connection is made non-blocking, registered, and given a deadline
  (`monotonic_millis() + budget_ms`).
- The loop waits only until the **nearest** connection deadline. On a readable
  connection it reads what is available and advances a CRLF-CRLF (end-of-header)
  state machine; a complete request gets a fixed minimal response and is closed
  (**served**); a connection whose deadline passes is closed (**expired**); a peer
  that closes is released. A stalled connection simply never becomes ready, so it
  costs the worker nothing until its own deadline.
- It returns a `Summary { served, expired, peer_closed }` once `served + expired`
  reaches a target (and under an absolute safety cap).

The connection table is a `[Conn]` of a **copyable** `struct Conn { fd, deadline,
crlf, state }` — all scalars. This is deliberate: the current language allows
reading an element by index (`let c = t[i]`), rewriting it (`t[i] = v`), and
swap-removing, but **not** moving an owning (buffer-bearing) element out by index,
so a per-connection byte buffer cannot live in the table. Carrying the header
terminator as a 4-step state machine in `crlf` removes the need to buffer request
bytes at all: the state advances across whatever each `recv` delivers, so chunk
boundaries do not matter.

**This slice serves a fixed response.** A per-request handler needs either closures
or a handler-object interface Cave does not have ergonomically yet; it is a
separate slice. The point here is the readiness/multiplexing mechanism, proven end
to end, not the handler abstraction.

## Verification

`magma_one_worker_serves_ready_client_while_another_stalls` (e2e, gated on a C
compiler): a single-worker Magma server, `budget_ms = 800`. Client **A** connects,
sends half a request (`GET / HTT`), and stalls. Client **B** then sends a complete
request and reads its response. Asserted: B is served (`HTTP/1.0 200 OK … magma\n`)
in **< 500 ms** — in practice ~0.2 ms, far inside A's 800 ms deadline, so B was not
held up; A is then closed by the server (its read returns EOF); and the server's
summary is `served=1 expired=1 peer_closed=0 released=2 errors=0` — both sockets
released. Driven manually with two Python clients, B's response returned in **0.2
ms** while A was closed at its ~800 ms deadline.

Full workspace suite: 513 of 514 pass. The one failure,
`imap_rejects_untrusted_certificate_or_hostname`, is **pre-existing and unrelated**
— it fails identically with this change's `std` reverted, because it needs the host
`evil.example` to resolve to loopback (an `/etc/hosts` entry this machine lacks),
so the IMAP client's `connect_host` returns a resolve error (1) instead of reaching
the TLS hostname-mismatch (3). fmt + clippy clean.

## Consequences

Cave has a working, native-Cave demonstration that one worker can multiplex
connections with per-connection deadlines — the substrate every later async feature
builds on. The new `std::net` readiness primitive is general (it is not
Magma-specific) and adds no linked library. Granite's process-worker model is
unchanged; the two now bracket the design space the next step will measure between.

## Deferred

A per-request handler interface (needs closures or a handler object); keep-alive
and request bodies; TLS (compose with ADR 0060 as Granite does); multiple workers
and any thread-sharing; `poll`/`io_uring` alternatives; a readiness `recv` that
distinguishes `EAGAIN` from a hard error (the fixture does not need it: a complete
request arrives readable, a stalled one never re-signals). The **next** step is to
integrate the loop into Granite behind a flag and **measure** it against the
existing worker model (throughput, per-connection memory, tail latency under
stalls) before designing general async syntax or thread sharing. A sanitizer sweep
of the loop's fd/buffer handling is also a follow-up (the net/Granite e2e tests are
likewise process-based rather than ASan-instrumented).
