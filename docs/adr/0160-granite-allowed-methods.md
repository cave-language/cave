# ADR 0160 — Granite reports the methods an unmatched target allows

**Status:** Adopted (2026-12-09). Extends Granite's routing (exact routes and
dynamic routes); routing itself is unchanged.

## Context

In the two-session handoff evaluation (2026-12-09), both agents reported the
same obstacle: Granite never says whether a request that matched no route
targets a path that exists under another method.
- An application must hand-write its `405` answers: compare the target against
  each of its paths again and spell out each `Allow` value.
- The records app does this in about thirty lines at the end of `handle()`.
- Adding a route means also adding its `405` branch. A forgotten branch
  silently answers `404`, which is what the evaluation's agents had to watch for.

RFC 9110 §15.5.6 requires a `405` response to carry `Allow`, listing the
target's supported methods.

## Decision

- **New accessor:** `request_allowed_methods(&Request) -> bytes`.
- **For a request that matched no route**, it returns the `Allow` value: every
  method that a route for this same target accepts, each once, joined by
  `", "`:
  - exact routes whose target equals the request's byte-for-byte, in table
    order;
  - then, after `read_dynamic_request`, dynamic routes whose valid pattern
    matches the target, in table order.
- **Empty** when the request matched a route, and when no route has this
  target. The caller answers `404` in that case.
- **Matching is routing's own:** the same byte-for-byte rules, so the query
  string takes part, and a dynamic pattern never matches a target with `?`.
- **Methods are listed as the routes spell them.** Nothing is added: `HEAD` is
  not implied by `GET`, since Granite does not route `HEAD` by itself.
- **A route method that is not an RFC 9110 token is never listed** (reviews
  of c91d71f and 7c71324), for example an empty method, or one with a comma,
  space or tab. `add_route` accepts any string; such a method could make the
  list unreadable, and no request method can match one, since the parser
  accepts only tokens.
- **A dynamic match clears the list** that exact routes for the same target
  produced at read time (review of c91d71f: `POST /a` matching a dynamic
  `POST /{x}` reported `GET` from an exact `GET /a`).
- **Computed at read time**, like the route. Changing the request's method or
  target afterwards does not change it.
- **The request's own method is not removed from the list.** It cannot be
  there: a route with the request's method and target would have matched,
  except where the method's spelling differs (`get` against a `GET` route),
  and then the list is still correct.

**Limit: the list follows the patterns, not the application's resources.** A
pattern such as `/records/{id}` matches any segment, so `/records/abc` gets
`GET, POST` even if the handler answers `404` for a non-numeric id. An
application that rejects some captured values must apply that check before
answering `405`, or keep its own answers.

Applications choose whether to use it. The records app keeps its hand-written
answers for now, so its behaviour is unchanged. Adopting the accessor there is
a separate change, with its own check that each `Allow` value stays the same.

**Measured on records (2026-12-09).** A variant whose fall-through used only
the accessor was compared with the current app: 6 methods × 15 paths, signed
out and signed in, 178 requests.
- **Better:** 405 with the right `Allow` for the edit and delete paths (for
  example `PUT /records/1/edit` gives `Allow: GET`), where records answers 404.
- **Worse:** 405 with `Allow: GET, POST` for `/records/abc` and
  `/records/0`. Records validates the id after routing, and `GET` on those
  paths answers 404: they are not resources.
- **Neither right:** `/records/1.json` is a GET-only resource handled by suffix
  parsing. The accessor lists `GET, POST`, while today's records answers 404;
  the right answer is 405 with `Allow: GET`.

So records keeps its hand-written answers; adopting the accessor there needs
the id check first.

## Alternatives

- **Granite answers `405` by itself:** that would take the response away from
  the application, which decides on body, logging and session handling.
  Rejected.
- **A function over the tables, called by the application:** that would match
  against whatever the request's fields hold at call time, which differs from
  how routing works. Rejected in favour of the read-time value.

## Tests

- **`unmatched_requests_report_the_methods_their_target_allows`**
  (`crates/cave-cli/tests/granite_routing.rs`) covers:
  - matches carry no list;
  - exact methods in table order, a duplicate route listed once;
  - exact then dynamic, a method common to both listed once;
  - a dynamic-only list;
  - a differently cased method;
  - the query string taking part;
  - a target no route has;
  - the target overwritten after the read;
  - a dynamic match whose target also has an exact route under another method;
  - route methods that are not tokens: empty, `A,B`, `X Y` and a tab.
- **The test has teeth:**
  - with duplicate removal disabled, it fails ("GET, POST, GET");
  - with the dynamic-match clear removed, it fails on `POST /b/c`.
