# ADR 0099 — A3: the `digest` built-in for SHA-256 and HMAC-SHA-256

Status: adopted (2026-12-07, owner-authorized unattended session). This is
slice 2 of ADR 0098.

## Context

The session design (ADR 0098) stores `sha256(session id)` rather than the id,
so that a leaked database does not leak usable cookies. Signed values need
HMAC-SHA-256. CLAUDE.md §8 forbids writing new cryptography. OpenSSL
libcrypto is already Cave's audited dependency, because `tls` (ADR 0060)
links it.

## Decision

Add a built-in module `digest` (`std/digest.cave`), backed by the
header-checked shim `std/digest_shim.c` (ADR 0026):

| Item | Contract |
|---|---|
| `sha256(data: &bytes) -> Result<bytes, DigestError>` | The 32-byte SHA-256 of `data`, from OpenSSL `EVP_Digest` with `EVP_sha256`. |
| `hmac_sha256(key: &bytes, data: &bytes) -> Result<bytes, DigestError>` | The 32-byte HMAC-SHA-256 (RFC 2104), from OpenSSL `HMAC`. Any key length is accepted, including empty. The shim passes a real pointer for an empty key, because OpenSSL treats a NULL key as "reuse". A key above `INT_MAX` bytes is refused. |
| `to_hex(data: &bytes) -> str` | Lowercase hex, two characters per byte. |
| `enum DigestError { Failed }` | OpenSSL reported a failure. A partial digest is never returned. |

- **Linking.** Only a program that uses `digest` links `-lcrypto`. If it also
  uses `tls`, the existing `-lssl -lcrypto` covers it. `crypto` (ADR 0097)
  still links nothing, and a program that uses neither module contains no
  OpenSSL code.
- **Build requirement.** Building a program that uses `digest` needs the
  OpenSSL development headers and libcrypto, as `tls` already does.
- **Comparing MACs.** A computed MAC must be compared with a received one
  using `crypto::equal`, never `std::bytes_eq`. The module comment and the
  language reference say so.
- **Not covered here.** Password hashing: SHA-256 is not a password hash, and
  Argon2id is slice 5 of ADR 0098. Encryption and key derivation are also
  not covered.

## Compatibility

`digest` becomes a built-in name. Built-ins take precedence over
dependencies and siblings (ADR 0032 and ADR 0095). No repository program,
package or test used a module named `digest`.

## Alternatives considered

- **Put the functions in `crypto`.** Rejected: every `crypto` user would then
  link libcrypto, including programs that need only random tokens.
- **Implement SHA-256 in Cave.** Rejected: that would be new cryptography
  (CLAUDE.md §8). A Cave implementation could later serve as a differential
  test, but never as the primary implementation.
- **Use OpenSSL's `EVP_MAC` API.** Not needed: the one-shot `HMAC()` is
  supported, and is not deprecated in OpenSSL 3.

## Verification

- `digest_sha256_and_hmac_match_published_vectors` checks:
  - SHA-256 of `""` and `"abc"` (FIPS 180-4);
  - RFC 4231 test cases 2 and 6 (case 6 uses a 131-byte key, longer than
    the block);
  - HMAC with an empty key and empty data, cross-checked with
    `openssl dgst -hmac ''`.
- `digest_failure_is_an_error_not_a_partial_digest` links a test double that
  fails both calls, and checks that both return `Err`.
- `digest_program_is_sanitizer_clean_and_only_digest_users_get_openssl`:
  - builds the vector program with ASan and UBSan and runs it. It is skipped
    only when a trivial C program cannot be built with the sanitizers and
    `-lcrypto`; a failure to build the generated program fails the test;
  - checks that a `crypto`-only program's generated C contains no OpenSSL.
- The capabilities inventory test now lists `digest`.
