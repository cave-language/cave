# Quarry transitive-dependency example (app -> greet -> format)

A three-package chain used by Quarry's e2e tests.

```
example-chain/
  format/src/format.cave     # pub fn fmt() -> i32 { return 2 }   (leaf, no manifest)
  greet/
    quarry.manifest          # dep:format=../format/src
    src/greet.cave           # use format::fmt; pub fn hello() -> i32 { 40 + fmt() }
  app/
    quarry.manifest          # dep:greet=../greet/src   (no entry)
    src/main.cave            # use greet::hello; prints 42
```

`app` declares `greet`; `greet` declares `format`. Quarry reads each package's
manifest transitively, resolving every relative path against the directory of
the manifest that declared it, and gives the compiler one **package-scoped**
binding per edge. So `greet` can import `format`, but **`app` cannot import
`format` without declaring it** — the compiler rejects an undeclared import.
Building and running prints `42` (40 + 2).
