# docs/ai — AI-first documentation and evaluation

Discovery aids for humans, LLMs, and coding agents working with Cave. These are
**not** normative specs (those live in `docs/spec/` and the ADRs); they describe
only the **implemented** language so an agent does not learn features that do
not exist (CLAUDE.md §4.3).

- `language-reference.md` — compact reference of the implemented subset.
- `features.json` — machine-readable feature index (version-controlled).
- `examples/*.cave` — correct programs; compiled and run in CI.
- `rejected/*.cave` — programs that must be rejected, each tagged
  `// expect: EXXXX`; verified in CI.
- `eval/` — the AI-usability evaluation corpus and method (model runs pending).
- `evaluations.md` — AI-usability evaluation methodology and results.
- `ROADMAP.md` — the AI-native adoption program (A-series) living inventory:
  per-gate status, evidence, blockers and next actions (CLAUDE.md §§17–18; A0).

Authoritative diagnostic codes come from the compiler: `cave explain --json`.

Everything here is kept honest by regression tests (`ai_reference_examples_compile`,
`ai_rejected_examples_are_rejected_with_expected_code`): if the language changes,
the examples must be updated or the tests fail.
