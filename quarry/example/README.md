# Quarry two-package example

A minimal local build with one dependency, used by Quarry's e2e tests.

```
example/
  greet/src/greet.cave   # pub fn hello() -> i32 { return 42 }   (a dependency package)
  app/
    quarry.manifest      # dep:greet=../greet/src   (no `entry`)
    src/main.cave        # use greet::hello; prints hello()
```

The app manifest omits `entry`, so Quarry uses the **conventional
`src/main.cave`**. The dependency root is explicit (`../greet/src`, resolved
against the manifest's directory). Build it with:

```
quarry build --compiler <path-to-cave> --manifest example/app/quarry.manifest
```

which runs `cave build example/app/src/main.cave --dep greet=example/greet/src -o
example/app/quarry-out`. Running `quarry-out` prints `42`.

To use an explicit entry instead, add e.g. `entry:src/app.cave` to the manifest;
it overrides the default.
