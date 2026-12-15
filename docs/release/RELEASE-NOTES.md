# Cave 0.1.0-beta.3

Cave is a statically typed language for native command-line tools and small
data-driven applications. This release ships the Linux x86-64 compiler,
Quarry, the standard library, Quartz and Fetch, and a tested quick reference.
The prebuilt binaries target Debian 13 with glibc. Building a Cave program
requires a C compiler. Rust is needed only to build Cave itself.

## Changes since beta.2

Cave and its release archive use the Apache License, Version 2.0. The
archive includes the full text in `LICENSE`. The compiler and library
features introduced in beta.2 are included below.

## Language and toolchain changes since beta.1

- **Constants and integer literals.** Declare typed scalar constants, use
  integer constants for fixed-array lengths, and match on integer or boolean
  constants. Write hexadecimal, binary and octal literals directly. Signed
  integer minimums such as `-9223372036854775808` are accepted in their
  corresponding types. A boolean can be cast to `u8`, `i32` or `i64`.
- **Loops and matches.** `for i in start..=end` includes the final value.
  Integer and boolean matches accept literal patterns. Use alternatives such
  as `1 | 2 =>` or `A | B(_) =>` when the arm needs no payload bindings.
  The final comma in a struct declaration is optional.
- **Borrowing and fields.** A call can lend a temporary to another call with
  `consume(&make_bytes())`. Read or assign copyable fields of sequence
  elements directly, including `rows[i].count = v`. Fixed arrays now accept
  a `u8` index through checking, native execution and interpretation.
- **Library additions.** Compare borrowed strings with `std::str_eq` and
  `std::str_cmp`. Format hexadecimal with `std::append_i64_hex`. The standard
  library also adds ASCII case helpers, integer bit counts and rotations.
  `proc::env_get` reads an environment variable into a byte buffer, and
  `proc::arg_append` accepts byte slices.
- **Tools.** Use `cave fmt --check file.cave` to check formatting or
  `cave fmt file.cave` to apply it. The workspace graph lists public
  constants. Symbol inspection shows a constant's checked type and value
  and resolves named lengths in array signatures. Both queries work through
  Quarry. The offline API manifest still flags declarations it cannot
  describe.
- **Diagnostics.** Unused values (E0207) and operations that would trap if
  reached (E0208) can produce warnings. A warning alone leaves a check
  successful. Errors for common syntax mistakes give more specific guidance.
  Signal reports name common signals. `cave run` stays quiet for SIGPIPE
  when a downstream pipe closes.

## Install and verify

Download `cave-0.1.0-beta.3-linux-x86_64.tar.gz` and its companion
`.sha256` file to the same directory. With GCC installed, run:

```sh
sha256sum -c cave-0.1.0-beta.3-linux-x86_64.tar.gz.sha256
tar -xzf cave-0.1.0-beta.3-linux-x86_64.tar.gz
cd cave-0.1.0-beta.3-linux-x86_64
./check-install.sh
```

`INSTALL.md` lists the optional development packages for SQLite, TLS and
HTTP. Start with `docs/ai/quick-reference.md` or build the worked example
in `docs/release/getting-started-cli.md`. See `LICENSE` for the Apache License, Version 2.0.

The 0.1 compatibility policy is in
`docs/release/0169-beta-0-1-release-contract.md`; the supported platform
and remaining limits are in `docs/release/known-limitations.md`. The
annotated release tag identifies the source recorded in `BUILD-INFO`.
