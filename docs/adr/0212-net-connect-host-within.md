# ADR 0212: `net::connect_host_within`, a connect with a deadline

Status: Adopted (2026-12-11). An additive `std` API; new C in the `net`
shim.

## Context

`net::connect_host` resolves a name and connects with a blocking
`connect()`. For an address that does not answer, the kernel retries the
SYN for minutes before giving up, and nothing in `net` bounds that: the
send and receive timeouts can only be set on a descriptor the caller
already has. A client that promises a deadline (the `smtp` package's
`timeout_ms`, for one) cannot keep it while connecting to anything other
than loopback, and `smtp` today connects only to 127.0.0.1. Reaching a
real mail server needs a bounded connect first.

## Decision

`connect_host_within(host: &bytes, port: i32, timeout_ms: i32) -> i32`:
- the rules of `connect_host` (name or numeric address, every resolved
  address tried in turn, `-1` if resolution fails, `-errno` otherwise);
- one deadline, `timeout_ms` from the end of name resolution, over all
  the attempts. The time left is shared evenly by the addresses not yet
  tried (review AP: with all of it, an unreachable first address, such as
  an IPv6 address with no route, used up the budget and a working IPv4
  address was never tried). Once the deadline has passed the result is
  `-110` (`ETIMEDOUT`);
- a signal handler interrupting an attempt ends that attempt (Linux does
  not restart a connect with a send timeout, while `connect_host` is
  restarted): the next address is tried, and the result is `-4` (`EINTR`)
  if it was the last (review AQ);
- the tradeoff of sharing: with N addresses the first gets 1/N of the
  budget, so a live but slow first address can be abandoned where the
  whole budget would have reached it;
- `timeout_ms` below 1 is `-22` (`EINVAL`);
- the returned descriptor has no send or receive timeout.

Linux bounds a blocking `connect` by `SO_SNDTIMEO`, which the shim sets
before each attempt from the remaining budget and clears on success; an
expired attempt fails with `EINPROGRESS`, reported as `ETIMEDOUT`. Only
`EINPROGRESS` is: `EAGAIN` keeps its own code. `-1` for a failed
resolution is inherited from `connect_host` and collides with `-EPERM`,
which a firewall rule can produce.
`connect_host` now shares the same code with no deadline, unchanged in
behaviour.

**Not bounded:** name resolution. `getaddrinfo` takes as long as the
system resolver allows (its own timeouts and attempts, from
`resolv.conf`). Bounding it needs a resolver of our own or a thread, and
is left for later.

## Alternatives

- **Non-blocking connect and `poll`.** Equivalent on Linux, and portable
  to systems where `SO_SNDTIMEO` does not bound `connect`, but more C for
  the same result on the one supported target. Revisit with portability.
- **A timeout argument on `connect_host`.** Breaks every caller.

## Evidence

`net_connect_host_within_times_out`: a loopback listener with backlog 1
that never accepts. After the queue fills, each 300 ms attempt returns
`-110` in 250 to 2000 ms (observed: about 320 ms). A listener with room
connects; a closed port is `-111`; budgets 0 and -5 are `-22`.

Review AP checked, against the parent, that `connect_host` gives the same
result for every input it tried; that the send timeout is cleared on
success (`getsockopt` reads 0); that a timed-out attempt stays
unconnected and is closed; and that no descriptor leaks. After the shared
budget fix, `localhost` with a full-queue listener on `::1` and a free
one on `127.0.0.1` connects to the second
(`net_connect_host_within_tries_every_address`).
