# ADR 0102 — A3: the `password` built-in (Argon2id through OpenSSL)

Status: adopted (first half of slice 5 of ADR 0098; self-approved under the
owner's 2026-12-07 delegation, subject to independent review).

## Context

ADR 0098 requires Argon2id password hashing through OpenSSL's `EVP_KDF`
(OpenSSL 3.2 or later), with a per-user 16-byte random salt, parameters stored
with the hash in a PHC-style string, verification by recomputation and
`crypto::equal`, and no silent fallback to a weaker KDF. Login, logout,
rotation and attempt limits in Records build on this primitive and are the
second half of slice 5.

## Decision

A new built-in module `password` (std/password.cave, shim
std/password_shim.c), wired like `digest`. Using it links `-lcrypto` (once,
together with `digest` or `tls`).

| Item | Behaviour |
|---|---|
| `hash(&bytes) -> Result<str, PasswordError>` | A fresh 16-byte salt from `crypto::random_bytes`, Argon2id with the defaults, and a 32-byte hash, as `$argon2id$v=19$m=19456,t=2,p=1$<salt>$<hash>` (standard base64, unpadded). |
| `verify(&bytes, &str) -> Result<bool, PasswordError>` | Parses the stored string strictly, recomputes with its parameters, and compares with `crypto::equal`. `Ok(false)` only for a wrong password. |
| `needs_rehash(&str) -> bool` | True when the string is malformed or differs from the current defaults in parameters, salt length or hash length. |
| `memory_kib()`, `iterations()`, `lanes()`, `max_password_bytes()` | 19,456, 2, 1 and 1,024. |
| `PasswordError` | `InvalidLength` (empty or over 1,024 bytes), `Malformed`, `Unsupported` (no Argon2id at run time), `Failed` (OpenSSL or randomness). |

- **Defaults.** The OWASP minimum configuration for Argon2id: m = 19 MiB,
  t = 2, p = 1. On the reference host one hash takes tens of milliseconds.
  They can be raised later: old hashes still verify, and `needs_rehash` says
  when to replace them.
- **Strict parsing.** Only `$argon2id$v=19$m=<m>,t=<t>,p=<p>$<salt>$<hash>` is
  accepted, in exactly that order, with canonical decimals (no sign, no
  leading zero, at most 9 digits) and canonical unpadded base64 (unused low
  bits must be zero).
- **Bounds.** Stored parameters are bounded so that a tampered or foreign
  hash cannot make `verify` demand unbounded time or memory:
  - 1 ≤ t ≤ 16;
  - 1 ≤ p ≤ 16;
  - 8p ≤ m ≤ 262,144 KiB;
  - salt 8–64 bytes;
  - hash 16–64 bytes.

  At the bounds (m = 262,144, t = 16, p = 16), one verify took about 3.1 s
  and 261 MiB on the reference host. Stored hashes come from the
  application's own database, so this bounds the damage a tampered row can do
  rather than making it free.
- **Password length.** 1–1,024 bytes. An empty password is refused, so a
  missing form field is never hashed. The upper bound limits work per
  request. Applications set their own minimum on top.
- **Single-threaded.** Hashing always uses one thread, whatever `p` is.
- **The shim** calls only `EVP_KDF_fetch("ARGON2ID")` and `EVP_KDF_derive`.
  - Building against OpenSSL older than 3.2 fails at C compile time, with a
    message naming the requirement (`#error`). This is the "build fails with a
    clear message" required by ADR 0098.
  - If the KDF is unavailable at run time (for example a provider
    configuration without it), the result is `Unsupported`, never a weaker
    hash.

## Alternatives considered

- **libsodium `crypto_pwhash`.** Rejected in ADR 0098: it is not installed,
  and it would be a second crypto dependency.
- **PHC encoding in C.** Rejected: CLAUDE.md prefers Cave wherever practical.
  The shim stays a thin KDF call, and the format logic is ordinary, testable
  Cave.
- **Accepting `argon2i`/`argon2d` or version 16 strings.** Rejected: no stored
  hash needs them, and accepting them widens the parser for no benefit.

## Verification

- `password_hashes_verifies_and_refuses_malformed_hashes` (e2e):
  - **Reference vector.** The Argon2 reference implementation's PHC vector
    (`password`/`somesalt`, m = 65,536, t = 2, p = 1) verifies. When this ADR
    was written, the vector was cross-checked against OpenSSL, and OpenSSL
    against the RFC 9106 §5.3 vector. A one-character change, and the password
    with a trailing space, do not verify.
  - **Fresh hashes.** They round-trip, have the default prefix and 97 bytes,
    use a new salt each time, and need no rehash. The reference vector does
    need one.
  - **Password length.** Empty is refused, 1,025 bytes is refused, and 1,024
    is accepted.
  - **Malformed strings.** 27 are refused, covering:
    - the variant and the version;
    - a leading zero, reordered or extra parameters;
    - each bound, plus overflow and a negative value;
    - padding, non-canonical trailing bits and a non-alphabet character;
    - a short salt and a short hash;
    - trailing, missing and leading data.
- `password_unsupported_and_failure_are_errors`: a linked test double returns
  -2 and then -1. These give `Unsupported` and `Failed` from both `verify` and
  `hash`, never `Ok`.
- `password_program_is_sanitizer_clean_and_links_libcrypto`:
  - the whole vector program runs under ASan and UBSan, and is skipped only
    when a trivial sanitized libcrypto program cannot be built;
  - the generated C contains the version guard;
  - a program without `password` contains no Argon2 code.
- The capabilities inventory lists `password`.

## Amendment: review of 5f7c639

The review approved. It verified:
- eight reference-implementation vectors, checked with the `openssl kdf`
  command;
- about 4,900 differential fuzz cases against a strict Python parser;
- base64 for all lengths from 0 to 79.

Five mutants survived; the tests now kill them. `PASSWORD_MALFORMED` gains a
65-byte hash, a salt whose length is 1 mod 4, and a 10-digit parameter.
`needs_rehash` is checked on strings that differ from the defaults in exactly
one respect: m, t, p, salt length or hash length. The cost wording now says
"with the default parameters".

## Consequences and limits

- With the default parameters, each `hash` or `verify` costs about 19 MiB and
  tens of milliseconds (about 22 ms on the reference host). `verify` costs
  whatever the stored parameters demand: 64 MiB for the reference vector, and
  up to the bounds above. A server must bound concurrent login attempts. Records serves one connection
  at a time.
- Wiping the password and derived key from memory is not attempted, since
  Cave buffers are ordinary sequences. This is recorded in SECURITY.md.
- Login, logout, session rotation, attempt limits and audit events come next
  in Records (the rest of slice 5).
