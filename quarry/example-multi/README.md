# Quarry two-dependency example

An app that calls **two** local dependencies, one of whose source roots contains
a space.

```
example-multi/
  the greeter/src/greet.cave   # pub fn hello() -> i32 { return 40 }
  who/src/who.cave             # pub fn who() -> i32 { return 2 }
  app/
    quarry.manifest            # two dep: lines, no entry
    src/main.cave              # use greet::hello; use who::who; prints 42
```

The manifest has one `dep:alias=root` per dependency (repeatable); duplicate
aliases are rejected before the compiler runs. Quarry passes one `--dep` per
entry, so both bindings reach `cave build`. Building and running prints `42`.
