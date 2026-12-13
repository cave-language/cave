# echo

A tiny loopback HTTP app that echoes request bodies — the first consumer of
[Granite](../granite/README.md)'s bounded fixed-length POST bodies
([ADR 0054](../../docs/adr/0054-granite-post-bodies.md)). It exists so the body-
reading path has a real consumer without making the read-only
[dashboard](../dashboard/README.md) accept bodies. It is native Cave over Granite
(and `net` beneath it); no external library, so no `-l` flag.

## What it does

```sh
# from packages/echo (needs the cave compiler and quarry)
quarry build --compiler /path/to/cave --manifest app/quarry.manifest

# serve on an OS-assigned loopback port, keep-alive up to 100 reqs/conn, 1 MiB max body:
./app/quarry-out serve port.txt 5000 1048576 100 5000
PORT=$(cat port.txt)

# echo a body back verbatim:
curl --data-binary @payload.bin "http://127.0.0.1:$PORT/e"
```

`echo serve <portfile> [timeout_ms] [max_body] [max_reqs] [idle_ms]` listens on
127.0.0.1 (an ephemeral port written to `<portfile>`) and serves until killed. Each
request's body is read with `granite::read_request_body` and echoed back verbatim
(`200`, `application/octet-stream`); a bodyless GET echoes an empty body.

| condition | response |
|---|---|
| valid `Content-Length` ≤ `max_body` | `200`, body echoed |
| `Content-Length` > `max_body` | `413` (nothing read), close |
| invalid / conflicting `Content-Length` | `400`, close |
| `Transfer-Encoding` (chunked) | `400`, close (chunked is a later slice) |
| header or body read past the deadline | `408`, close |
| truncated body (fewer bytes than declared, then EOF) | no response, close |

Defaults: `timeout_ms` 5000 (bounds the whole header read, the whole body read, and
the whole response write), `max_body` 65536, `max_reqs` 1 (one request then close —
keep-alive is opt-in via a larger cap), `idle_ms` 5000 (idle between requests).

## Why a separate app

The dashboard is read-only and stays that way. Granite supplies the body-reading
primitive; a consumer supplies the policy. The echo app is the smallest consumer
that exercises it — a binary body split across reads, a body with the next request
pipelined into one write, oversized/invalid/chunked rejection, a truncated body
(EOF) and a stalled sender (socket left open) that each close without echoing, and
next-client recovery, all checked in `crates/cave-cli/tests/e2e.rs`.

## Limits

Fixed-length (`Content-Length`) bodies only; chunked `Transfer-Encoding` is rejected
(`400`) until a later slice. One loopback listener, no concurrency (the dashboard's
prefork is not wired in here), no TLS. The point is to exercise Granite's body path,
not to be a general service.
