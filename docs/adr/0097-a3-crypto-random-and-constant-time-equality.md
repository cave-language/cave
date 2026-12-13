# ADR 0097 — A3: the `crypto` built-in for OS randomness and constant-time equality

Status: adopted (2026-12-07, during the owner-authorized unattended session).

## Context

A3 is blocked on authentication, sessions and authorization
(`docs/ai/ROADMAP.md`). Its smallest next action is to establish the security
design and its prerequisites. Every session or CSRF design needs two
primitives first, and Cave has neither:

1. **Unpredictable secrets.** Session identifiers, CSRF tokens,
   password-reset and e-mail-verification tokens, and salts must come from the
   operating system's cryptographically secure random source.
2. **Comparison that does not leak contents through timing.** A token check
   that exits at the first differing byte lets an attacker learn a valid token
   byte by byte. `std::bytes_eq` is an ordinary early-exit comparison, and
   that is correct for ordinary data.

CLAUDE.md §8 rules out implementing cryptography for purity. §12 says a
missing capability goes into `std` or the runtime first, behind a narrow
platform interface, so that packages such as Granite stay in Cave.

## Decision

Add a built-in module `crypto` (`std/crypto.cave`) backed by the
header-checked shim `std/crypto_shim.c` (ADR 0026). It links no library.

| Item | Contract |
|---|---|
| `random_bytes(n: i32) -> Result<bytes, CryptoError>` | Exactly `n` bytes from `getrandom(2)` with flags 0, which blocks until the kernel source is initialized. Short reads and `EINTR` are retried, so a success is always complete. `n < 0` or `n > max_random_bytes()` gives `Err(InvalidLength)` before any system call. A kernel failure gives `Err(Os(errno))`. Allocates one `n`-byte buffer. |
| `token_hex(n: i32) -> Result<str, CryptoError>` | `2n` lowercase hex characters encoding `n` random bytes. `token_hex(32)` gives a 256-bit session token. Errors as `random_bytes`. |
| `equal(a: &bytes, b: &bytes) -> bool` | Content equality with no early exit. The time depends on the length only, and the accumulator is `volatile`. Lengths are not secret: different lengths are unequal at once. |
| `max_random_bytes() -> i32` | 65536. |
| `enum CryptoError { InvalidLength, Os(i32) }` | |

Safety and failure obligations:
- **No fallback.** A program never receives bytes from a weaker source such as
  the time, the pid or `rand()`. A failure is returned, and the buffer is never
  handed out.
- **No new cryptography.** No cipher, hash, MAC or key derivation. Password
  hashing (Argon2id or scrypt), HMAC for signed cookies and similar
  primitives will bind an established audited library behind this same
  boundary in later slices. Each needs its own ADR, covering the library
  choice, link flags and threat model.
- **Constant time is best effort at the C level.** The loop has no branch on
  the data, and the `volatile` accumulator stops the compiler from
  reintroducing an early exit. This is not a formally verified constant-time
  guarantee on every compiler and CPU, and the docs must not claim one.
- **Platform.** Only Linux, with glibc 2.25 or later or musl, is supported
  and verified. Some other systems also declare `getrandom` in
  `<sys/random.h>`, such as FreeBSD 12 and later; they are untested and not
  claimed. A system without the declaration fails to compile the shim,
  rather than silently using a weaker source.
- **Test doubles.** The shim's symbols are weak, so an object passed
  explicitly with `--link` can replace the random source. The tests rely on
  this. Because `--link` is an explicit build input, it is not a silent
  downgrade, but release builds should not link untrusted objects.

## Compatibility

Built-in names take precedence over dependencies and siblings (ADR 0032,
ADR 0095). A program with its own `crypto` module or dependency will now get
the built-in instead. No repository program, package or test used the name
`crypto`. This matches how `net`, `term` and `tls` were introduced.

## Alternatives considered

- **Read `/dev/urandom` through `fs`.** Rejected: it needs a file descriptor,
  fails inside chroots and sandboxes without `/dev`, and can be raced with
  descriptor exhaustion. `getrandom(2)` has none of these problems.
- **Implement equality in Cave.** Rejected for now: Cave's optimizer and
  C emission make no timing promise. A volatile accumulator in C is the
  usual, reviewable approach.
- **Bind OpenSSL `RAND_bytes`.** Rejected: it adds `-lcrypto` to every
  program that needs a token. The kernel source is the recommended one.

## Verification

- `crypto_random_bytes_tokens_and_equality` (e2e) checks:
  - exact lengths, including `0`;
  - that two draws differ;
  - equal and unequal comparisons;
  - `-1` and `65537` rejected as `InvalidLength`;
  - the hex token's length and alphabet.
- `crypto_random_failure_is_reported_not_replaced` replaces the shim function
  itself with a test double that returns `-ENOSYS`, and checks that the
  program sees `Os(38)`.
- `crypto_shim_retries_and_reports_getrandom_errors` links a scripted
  `getrandom` that returns `EINTR`, then a 1-byte short read, then known
  bytes, then `EIO`. It checks that `token_hex(4)` is exactly `0fa0a1a2` and
  that the next draw is `Os(5)`.
- `crypto_random_bytes_accepts_exactly_the_maximum` draws exactly
  `max_random_bytes()` bytes.
- `crypto_program_is_sanitizer_clean` builds the same program with
  ASan/UBSan and runs it. It skips only when the toolchain cannot sanitize a
  trivial program, so a shim compile error fails the test.
- The capabilities inventory test lists `crypto`.

## Review record

- Review of `1989f5e` (fresh Claude reviewer): APPROVE. The reviewer
  verified:
  - the FFI ABI;
  - `len == 0`;
  - the EINTR and short-read retry, and errno capture, using a fake
    `getrandom`;
  - that the `volatile` loop survives gcc `-O2` and clang `-O3`;
  - an ASan/UBSan run at the maximum length;
  - shim isolation and coexistence with the other shims;
  - the documented shadowing break.
  
  Its low findings are addressed in a follow-up commit:
  - an ENOSYS wording slip;
  - missing tests for the shim retry path, exact hex bytes and the exact
    maximum;
  - a sanitizer skip that could hide a compile error;
  - two factual slips: platform coverage and `RAND_bytes` link flags.

## Next

The A3 security design, in a follow-up ADR, covers:
- session storage and expiry;
- cookie attributes (`HttpOnly`, `Secure`, `SameSite`);
- CSRF tokens bound to sessions;
- password hashing through an audited library;
- rate limiting;
- authorization and tenant checks in Granite handlers.
