# Nullable SQLite parameters

Build and run from the repository root with a C compiler and SQLite development
library. Supply a fresh database path; the example creates its table there.

```sh
cargo run -p cave-cli -- build examples/sqlite-nullable/main.cave -o /tmp/cave-sqlite-nullable
/tmp/cave-sqlite-nullable /tmp/cave-nullable-example.db
```

The program inserts explicit NULL, empty TEXT, and empty BLOB using a prepared
statement. After resetting the statement it clears the retained BLOB binding and
inserts a second NULL. It reads the rows back with `column_is_null` and the
strict TEXT/BLOB readers. Success prints `1`, `2`, `3`, `4` on separate lines,
respectively, and exits 0; an argument or SQLite error exits 1. Output may be
partial on failure. Remove the database or choose a fresh path before another run.
