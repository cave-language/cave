# ADR 0213: `smtp` connects to a named server

Status: Adopted by the owner on 2026-12-12 as reviewed (proposed
2026-12-11). Implemented, and in 0.1.0-beta.1. An additive Quarry API in
`packages/smtp`.

## Context

`smtp::connect_implicit` and `connect_plaintext` connect only to
127.0.0.1, so the package cannot deliver to a real mail server. ADR 0212
added `net::connect_host_within`, a connect by name bounded by a deadline,
which the package needs so that its `timeout_ms` still holds while
connecting.

## Decision

Two functions, alongside the loopback ones, which are unchanged:
- `connect_plaintext_to(host: &str, port: i32, timeout_ms: i32)`;
- `connect_implicit_to(host: &str, port: i32, ca_path: &str, hostname:
  &str, timeout_ms: i32)`.

Each resolves `host` (a DNS name or numeric address) and connects within
`timeout_ms` through `net::connect_host_within`: `Timeout` once the
deadline passes, `Connect` for an empty name, a name that does not
resolve, a refused connection or `timeout_ms` below 1. After that they
behave exactly as the loopback forms. The DNS lookup is not bounded
(ADR 0212), and `timeout_ms` is not one overall budget: `connect_implicit_to`
can spend it connecting and again on the handshake, as each later read and
write gets its own. The hostname checked against the certificate is a separate
argument (`starttls` takes it for the plaintext form), since the
connected name and the certificate name can differ (an address, or an MX
host).

## Open for the owner

- **Names.** `_to` follows nothing existing in the package; `connect_host`
  in `net` is the other precedent.
- **MX lookup.** Choosing the server for a domain needs an MX query, which
  `std` does not have. These functions take the server's name.
- **IPv6 literals and brackets.** A bracket-free IPv6 address works,
  as for `net::connect_host`.

- **IPv6 first.** A host whose IPv6 address does not answer used to take the
  whole budget before IPv4 was tried (review AP); ADR 0212 now shares the
  time left between the addresses not yet tried: of two, the first gets
  half and the second whatever remains. Happy
  Eyeballs (racing the families) is a later option.

## Evidence

`crates/cave-cli/tests/smtp_connect_to.rs`: `connect_plaintext_to` reaches
a server as `localhost`, greets (220) and quits (221). Against a full
accept queue, both functions return `Timeout` (code 4) within the
budget. A closed port, an empty host and a zero timeout are `Connect`
(code 1).
