# Named SQLite bindings

Build and run from the repository root (requires a C compiler and SQLite development library):

```sh
cargo run -p cave-cli -- build examples/sqlite-named/main.cave -o /tmp/cave-sqlite-named
/tmp/cave-sqlite-named
/tmp/cave-sqlite-named missing
```

The first run prints `1` and `3`, one per line. The quoted category is bound as
text, and the named integer limits the ordered results to two. The in-memory
database is discarded on close. The second run deliberately binds an absent
parameter: SQLite returns `SQLITE_RANGE` (25), the example does not execute the
query, and exits 2 with no output (other failures exit 1). Names include their SQLite prefix. Both
binding lookup errors and nonzero SQLite result codes stop the query.
