# ADR 0114 — A2: `--inspect` messages name the built-in modules

**Status:** Adopted (2026-12-08).

## Context

In the A2 CSV evaluation (`docs/ai/evaluations.md`, 2026-12), the agent
asked for a way to list the available modules. It knew of `fs` and `std`
only from the reference.
- `cave capabilities` already lists the built-in modules, but the agent did
  not find it.
- `--inspect` with no value said it "needs a qualified symbol
  `alias::name`". That is inaccurate: a bare module name (`--inspect fs`)
  works too.
- An unknown module said it was "not a built-in, a declared dependency, or
  a sibling module", without saying which built-ins exist.

## Decision

The two places an agent hits when it guesses now name the built-in modules,
from the same `BUILTIN_MODULES` table `capabilities` uses:
- **`--inspect` with no value** is the usage error (exit 2) "--inspect
  needs a module (`alias`) or a symbol (`alias::name`); built-in modules:
  args, crypto, …".
- **An unresolved module's `detail`** (`reason: out-of-scope`) appends
  "(built-in modules: …)". This is the same field in human and JSON output;
  the schema is unchanged.

## Verification

Test `inspect_names_builtin_modules` covers both messages, with the full
list.
