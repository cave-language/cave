# Typed Granite form example

This native stdin program decodes an `application/x-www-form-urlencoded` body.
It accepts at most 1024 encoded body bytes, 8 fields, and 128 decoded bytes per
name or value. `note` is optional UTF-8 text (an empty value is present);
`amount` is required ASCII decimal in `1..=100`, with leading zeros allowed.
`choice` is required and must be `red` or `blue` (case sensitive). Other names
are accepted within the same limits. The program reports note presence, the
parsed number and the choice index (0 for red, 1 for blue), without echoing
untrusted text.

From the repository root, with a C compiler:

```sh
cargo run -p cave-cli -- build --dep granite=packages/granite/src examples/granite-form/main.cave -o /tmp/granite-form
printf 'note=hello&amount=42&choice=red' | /tmp/granite-form
```

Parser and accessor failures print `error <code>`: malformed form 1, too many
fields 2, field too large 3, duplicate decoded name 4, missing amount or choice 5,
invalid note UTF-8 6, invalid decimal 7, overflow 8, invalid choice 10. A parsed
amount outside 1 through 100 prints `error amount out of range`. Parsing happens
first, then note validation, amount parsing and range validation, then choice
validation. An oversized body prints `body too
large`; an input read failure exits 1. Successful processing and reported
validation failures exit 0. This is a form-body example, not an HTTP server;
an HTTP caller must enforce framing, body limits and content type separately.
