# ADR 0069 — Non-loopback connection support (resolve-and-connect)

Status: adopted. Adds `net::connect_host(host, port)` — resolve a name or numeric
address and connect — and switches the IMAP client to it, so a session can reach a real
server by hostname rather than only `127.0.0.1`. Tested with an isolated fixture
(`localhost`, which resolves to the loopback the fixture is bound to). Authenticated
access is the next slice.

## Context

`net` had only `connect_loopback(port)` (hardwired `127.0.0.1`), matching the project's
loopback-first rule. The IMAP and SMTP clients could therefore only reach a local
fixture. Reaching a real mail server needs name resolution and connecting to the
resolved address, and the TLS layer already verifies against a hostname — so the
hostname the client is given should also be where it connects.

## Decision

- **`std` (the platform binding):** `cave_net_connect_host(host, host_len, port)` resolves
  `host` with `getaddrinfo` (`AF_UNSPEC`, `SOCK_STREAM`) and connects, **trying every
  resolved address in turn** until one succeeds — so a name that resolves to both IPv6
  and IPv4 still reaches a server on either. Returns the connected fd, `-1` if resolution
  fails, or `-errno` if no address connected. The name is bounded to a fixed buffer; the
  Cave caller passes a NUL-terminated string. No new library is linked (`getaddrinfo` is
  libc). Exposed as `net::connect_host(host: &bytes, port)`.
- **IMAP client:** `connect_implicit` now builds the hostname into a C string and calls
  `connect_host(hostname, port)` instead of `connect_loopback(port)`. The one `hostname`
  argument is both the connect target and the certificate name, so `127.0.0.1` behaves
  exactly as before (a numeric address resolves to itself), `localhost` resolves locally,
  and a DNS name resolves over the network.

`connect_loopback` stays (the SMTP client and Granite still use it); only the IMAP client
moved. The loopback-first posture is unchanged — resolution is opt-in per call, and the
default fixtures still use `127.0.0.1`.

## Verification

`imap_connects_to_resolved_hostname` (e2e, isolated): a preauth fixture is bound to
`127.0.0.1`; the client is driven with `localhost`, which `getaddrinfo` resolves to
`127.0.0.1` (the IPv6 candidate, if any, is tried and skipped), connects, and verifies the
certificate against the name `localhost` (the test cert now carries a `DNS:localhost` SAN
alongside `IP:127.0.0.1`). An unresolvable name (`no-such-host.invalid`) is a clean
`Connect` error, not a hang. The existing loopback tests (hostname `127.0.0.1`) are
unchanged. 502 workspace tests.

## Consequences

The IMAP client can address a server by name; combined with the next slice (authenticated
read-only access) it can reach a real IMAP server. Resolution may block and, for a
non-local name, uses DNS — acceptable for a synchronous client; a non-blocking resolver is
a later concern. The SMTP client can adopt `connect_host` the same way when its non-loopback
slice comes.

## Deferred

Authenticated access (next slice); non-blocking / cancellable resolution; happy-eyeballs
(parallel IPv4/IPv6) connection racing; SMTP non-loopback; address-family selection policy.
