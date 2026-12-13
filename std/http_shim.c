/* C shim for the built-in `http` transport module (ADR 0044).
 *
 * This is the only C behind Cave's HTTP transport. It keeps every libcurl
 * handle, callback, header list, and buffer on the C side; the `http` module
 * (std/http.cave) exposes just a narrow synchronous transport, and higher-level
 * HTTP semantics (a request/response API, typed errors) live in packages written
 * in Cave, such as Cave Fetch. libcurl is linked only when a program uses this
 * module — the driver adds `-lcurl` to the link line just then — so an ordinary
 * Cave program builds with no libcurl present.
 *
 * Appended to the generated translation unit like the other built-in shims
 * (ADR 0026); the `__attribute__((weak))` mirrors fs/proc so a `--link` override
 * could supply a strong definition.
 *
 * Memory: every allocation is paired with its free. The response body is
 * buffered here (bounded by CAVE_HTTP_LIMIT) and handed to Cave in a second call
 * (`cave_http_take_body`) sized to the actual length, so Cave never pre-sizes a
 * limit-sized buffer. The handoff buffer is a file-static, which is safe only
 * because the transport is synchronous and single-threaded: a perform is always
 * immediately followed by its take on the same thread.
 */
#include <curl/curl.h>
#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define CAVE_HTTP_SHIM __attribute__((weak))

/* Response-size limit for the first release: 8 MiB. A larger response aborts the
 * transfer with CAVE_HTTP_ERR_TOOLARGE rather than growing without bound. */
#define CAVE_HTTP_LIMIT ((size_t)8 * 1024 * 1024)

/* Header storage is bounded SEPARATELY from the body (64 KiB). Exceeding it aborts
 * the transfer with CAVE_HTTP_ERR_TOOLARGE, like the body limit. */
#define CAVE_HTTP_HDR_LIMIT ((size_t)64 * 1024)

/* Negative return codes from `cave_http_perform` (0 = success). */
#define CAVE_HTTP_ERR_TRANSPORT (-1)
#define CAVE_HTTP_ERR_TIMEOUT (-2)
#define CAVE_HTTP_ERR_TOOLARGE (-3)
#define CAVE_HTTP_ERR_INIT (-4)

static uint8_t *cave_http_g_body = NULL;
static size_t cave_http_g_body_len = 0;

/* The final response's headers, captured when a request opts in. Packed as
 * `name\0value\0` pairs in order (repeated fields preserved). Owned here between
 * perform and take_headers, like the body. */
static uint8_t *cave_http_g_hdrs = NULL;
static size_t cave_http_g_hdrs_len = 0;
static size_t cave_http_g_hdrs_cap = 0;
static int cave_http_g_hdr_overflow = 0;
/* Set once the blank line ending the current response's INITIAL header block is
 * seen; later header-callback lines (chunked-transfer TRAILERS) are then ignored,
 * so the captured block is only the initial headers. Cleared on each status line. */
static int cave_http_g_hdrs_done = 0;

static void cave_http_discard(void) {
    free(cave_http_g_body);
    cave_http_g_body = NULL;
    cave_http_g_body_len = 0;
    free(cave_http_g_hdrs);
    cave_http_g_hdrs = NULL;
    cave_http_g_hdrs_len = 0;
    cave_http_g_hdrs_cap = 0;
    cave_http_g_hdr_overflow = 0;
    cave_http_g_hdrs_done = 0;
}

/* Append `n` bytes to the header buffer, growing it (bounded by the header
 * limit). Returns 0 on overflow (so the caller aborts the transfer). */
static int cave_http_hdr_push(const uint8_t *p, size_t n) {
    if (n == 0) {
        return 1; /* nothing to add; the buffer may still be NULL */
    }
    if (n > CAVE_HTTP_HDR_LIMIT - cave_http_g_hdrs_len) {
        cave_http_g_hdr_overflow = 1;
        return 0;
    }
    if (n > cave_http_g_hdrs_cap - cave_http_g_hdrs_len) {
        size_t ncap = cave_http_g_hdrs_cap == 0 ? 1024 : cave_http_g_hdrs_cap;
        while (ncap - cave_http_g_hdrs_len < n) {
            ncap = ncap > CAVE_HTTP_HDR_LIMIT / 2 ? CAVE_HTTP_HDR_LIMIT : ncap * 2;
        }
        uint8_t *nb = (uint8_t *)realloc(cave_http_g_hdrs, ncap);
        if (!nb) {
            cave_http_g_hdr_overflow = 1;
            return 0;
        }
        cave_http_g_hdrs = nb;
        cave_http_g_hdrs_cap = ncap;
    }
    memcpy(cave_http_g_hdrs + cave_http_g_hdrs_len, p, n);
    cave_http_g_hdrs_len += n;
    return 1;
}

/* libcurl header callback. One header line per call, including the trailing CRLF,
 * for EVERY response in the exchange. A status line (`HTTP/...`) resets the buffer,
 * so only the FINAL response's headers survive — interim `1xx` responses and (were
 * redirects ever followed) earlier hops are dropped. Each `Name: Value` line is
 * stored as `name\0value\0`; the name keeps its original case (lookup is
 * case-insensitive on the Cave side), the value is the bytes after the colon with
 * surrounding whitespace and the CRLF trimmed. */
static size_t cave_http_hdr(char *buffer, size_t size, size_t nitems, void *ud) {
    (void)ud;
    size_t n = size * nitems;
    const uint8_t *line = (const uint8_t *)buffer;
    if (n >= 5 && memcmp(buffer, "HTTP/", 5) == 0) {
        cave_http_g_hdrs_len = 0;  /* new response: drop any interim headers */
        cave_http_g_hdrs_done = 0; /* now capturing this response's initial block */
        return n;
    }
    /* Trim a trailing CRLF / LF. */
    size_t end = n;
    while (end > 0 && (line[end - 1] == '\r' || line[end - 1] == '\n')) {
        end--;
    }
    if (end == 0) {
        cave_http_g_hdrs_done = 1; /* end of the initial header block */
        return n;
    }
    if (cave_http_g_hdrs_done) {
        return n; /* a chunked-transfer trailer: not part of the initial headers */
    }
    size_t colon = 0;
    while (colon < end && line[colon] != ':') {
        colon++;
    }
    if (colon >= end) {
        return n; /* no colon (continuation/malformed): ignore for this release */
    }
    size_t vstart = colon + 1;
    while (vstart < end && (line[vstart] == ' ' || line[vstart] == '\t')) {
        vstart++;
    }
    static const uint8_t nul = 0;
    if (!cave_http_hdr_push(line, colon)) {
        return 0;
    }
    if (!cave_http_hdr_push(&nul, 1)) {
        return 0;
    }
    if (!cave_http_hdr_push(line + vstart, end - vstart)) {
        return 0;
    }
    if (!cave_http_hdr_push(&nul, 1)) {
        return 0;
    }
    return n;
}

static int cave_http_global = 0;
static void cave_http_global_init(void) {
    if (!cave_http_global) {
        curl_global_init(CURL_GLOBAL_DEFAULT);
        atexit(curl_global_cleanup);
        cave_http_global = 1;
    }
}

struct cave_http_sink {
    uint8_t *buf;
    size_t cap;
    size_t len;
    int oom;
    int toolarge;
};

static size_t cave_http_write(char *ptr, size_t size, size_t nmemb, void *ud) {
    struct cave_http_sink *s = (struct cave_http_sink *)ud;
    size_t n = size * nmemb;
    if (n == 0) {
        return 0; /* nothing to add; `s->buf` may still be NULL */
    }
    if (n > CAVE_HTTP_LIMIT - s->len) {
        s->toolarge = 1;
        return 0;
    }
    if (n > s->cap - s->len) {
        size_t ncap = s->cap == 0 ? 4096 : s->cap;
        while (ncap - s->len < n) {
            if (ncap > CAVE_HTTP_LIMIT / 2) {
                ncap = CAVE_HTTP_LIMIT;
                break;
            }
            ncap *= 2;
        }
        uint8_t *nb = (uint8_t *)realloc(s->buf, ncap);
        if (!nb) {
            s->oom = 1;
            return 0;
        }
        s->buf = nb;
        s->cap = ncap;
    }
    memcpy(s->buf + s->len, ptr, n);
    s->len += n;
    return n;
}

/* Header injection and silent truncation guards. A URL, CA path or header line
 * reaches libcurl as a C string, so a 0 byte inside it would silently cut it
 * short; libcurl also sends a header line verbatim, so a CR or LF inside one
 * would inject extra request headers (or a body). Such input is rejected
 * before any I/O. */
static int cave_http_has_nul(const uint8_t *p, size_t len) {
    return len > 0 && memchr(p, 0, len) != NULL;
}

/* A header line may hold visible ASCII, SP and HTAB, and bytes 0x80..0xFF
 * (obs-text, which some servers accept in values). Any other control byte
 * (CR and LF above all) or DEL is rejected. */
static int cave_http_line_ok(const uint8_t *p, size_t len) {
    for (size_t k = 0; k < len; k++) {
        uint8_t c = p[k];
        if ((c < 0x20 && c != '\t') || c == 0x7f) {
            return 0;
        }
    }
    return 1;
}

static char *cave_http_cstr(const uint8_t *p, size_t len) {
    char *c = (char *)malloc(len + 1);
    if (!c) {
        return NULL;
    }
    if (len > 0) {
        memcpy(c, p, len); /* `p` is NULL for an empty Cave buffer */
    }
    c[len] = '\0';
    return c;
}

/* Perform a synchronous HTTP request. See std/http.cave for the Cave-side
 * contract. Returns 0 on success (status + body length in out_meta), else a
 * negative CAVE_HTTP_ERR_*. */
CAVE_HTTP_SHIM int64_t cave_http_perform(int32_t method, const uint8_t *url, size_t url_len,
                                         const uint8_t *hdrs, size_t hdrs_len,
                                         const uint8_t *body, size_t body_len, uint8_t *out_meta,
                                         size_t out_meta_len, int64_t timeout_ms, const uint8_t *ca,
                                         size_t ca_len, int32_t insecure, int32_t want_headers) {
    if (out_meta_len < 12) {
        return CAVE_HTTP_ERR_INIT;
    }
    cave_http_discard();
    cave_http_global_init();

    if (cave_http_has_nul(url, url_len) || cave_http_has_nul(ca, ca_len)) {
        return CAVE_HTTP_ERR_INIT; /* -> BadRequest; no I/O performed */
    }
    {
        /* Every NUL-separated header line must be free of CR and LF. */
        size_t a = 0;
        while (a < hdrs_len) {
            size_t b = a;
            while (b < hdrs_len && hdrs[b] != 0) {
                b++;
            }
            if (!cave_http_line_ok(hdrs + a, b - a)) {
                return CAVE_HTTP_ERR_INIT; /* -> BadRequest; no I/O performed */
            }
            a = b + 1;
        }
    }

    char *url_c = cave_http_cstr(url, url_len);
    if (!url_c) {
        return CAVE_HTTP_ERR_INIT;
    }
    /* Scheme allowlist (ADR 0045): the transport fetches ONLY http/https. Reject
     * anything else (ftp, file, gopher, dict, …) or an unparseable URL here —
     * before any network I/O — so no caller can drive libcurl into another
     * protocol. This is enforced centrally so every Cave entry point (get, post,
     * their header variants, and the redirect follower) gets the same boundary. */
    {
        CURLU *cu = curl_url();
        int ok = 0;
        if (cu && curl_url_set(cu, CURLUPART_URL, url_c, 0) == CURLUE_OK) {
            char *sch = NULL;
            if (curl_url_get(cu, CURLUPART_SCHEME, &sch, 0) == CURLUE_OK && sch) {
                if (strcmp(sch, "http") == 0 || strcmp(sch, "https") == 0) {
                    ok = 1;
                }
                curl_free(sch);
            }
        }
        if (cu) {
            curl_url_cleanup(cu);
        }
        if (!ok) {
            free(url_c);
            return CAVE_HTTP_ERR_INIT; /* -> BadRequest; no I/O performed */
        }
    }
    CURL *curl = curl_easy_init();
    if (!curl) {
        free(url_c);
        return CAVE_HTTP_ERR_INIT;
    }

    struct cave_http_sink sink = {NULL, 0, 0, 0, 0};
    struct curl_slist *hdr_list = NULL;
    /* Out of memory while setting up must fail the request, not send a
     * different one: a dropped header line (say Authorization) or a CA bundle
     * that silently falls back to the system store changes its meaning
     * (review AV). */
    int setup_failed = 0;
    size_t i = 0;
    while (i < hdrs_len) {
        size_t j = i;
        while (j < hdrs_len && hdrs[j] != 0) {
            j++;
        }
        if (j > i) {
            char *line = cave_http_cstr(hdrs + i, j - i);
            if (!line) {
                setup_failed = 1;
            } else {
                struct curl_slist *nl = curl_slist_append(hdr_list, line);
                free(line);
                if (nl) {
                    hdr_list = nl;
                } else {
                    setup_failed = 1;
                }
            }
        }
        i = j + 1;
    }

    curl_easy_setopt(curl, CURLOPT_URL, url_c);
    curl_easy_setopt(curl, CURLOPT_WRITEFUNCTION, cave_http_write);
    curl_easy_setopt(curl, CURLOPT_WRITEDATA, &sink);
    curl_easy_setopt(curl, CURLOPT_NOSIGNAL, 1L);
    curl_easy_setopt(curl, CURLOPT_FOLLOWLOCATION, 0L);
    if (want_headers) {
        curl_easy_setopt(curl, CURLOPT_HEADERFUNCTION, cave_http_hdr);
        /* HEADERDATA is unused (the buffer is a file-static), but set it anyway. */
        curl_easy_setopt(curl, CURLOPT_HEADERDATA, (void *)0);
    }
    if (timeout_ms > 0) {
        curl_easy_setopt(curl, CURLOPT_TIMEOUT_MS, (long)timeout_ms);
    }
    if (hdr_list) {
        curl_easy_setopt(curl, CURLOPT_HTTPHEADER, hdr_list);
    }
    if (method == 1) {
        curl_easy_setopt(curl, CURLOPT_POST, 1L);
        curl_easy_setopt(curl, CURLOPT_POSTFIELDS, (const char *)body);
        curl_easy_setopt(curl, CURLOPT_POSTFIELDSIZE_LARGE, (curl_off_t)body_len);
    }
    if (ca_len > 0) {
        char *ca_c = cave_http_cstr(ca, ca_len);
        if (ca_c) {
            if (curl_easy_setopt(curl, CURLOPT_CAINFO, ca_c) != CURLE_OK) {
                setup_failed = 1;
            }
            free(ca_c); /* libcurl copies string options */
        } else {
            setup_failed = 1;
        }
    }
    if (insecure) {
        curl_easy_setopt(curl, CURLOPT_SSL_VERIFYPEER, 0L);
        curl_easy_setopt(curl, CURLOPT_SSL_VERIFYHOST, 0L);
    }

    if (setup_failed) {
        curl_slist_free_all(hdr_list);
        curl_easy_cleanup(curl);
        free(url_c);
        return CAVE_HTTP_ERR_INIT;
    }

    CURLcode rc = curl_easy_perform(curl);
    int64_t result;
    if (rc == CURLE_OK) {
        long status = 0;
        curl_easy_getinfo(curl, CURLINFO_RESPONSE_CODE, &status);
        int32_t st = (int32_t)status;
        int32_t bl = (int32_t)sink.len;
        int32_t hl = (int32_t)cave_http_g_hdrs_len;
        memcpy(out_meta, &st, 4);
        memcpy(out_meta + 4, &bl, 4);
        memcpy(out_meta + 8, &hl, 4); /* captured header block length (0 if none) */
        cave_http_g_body = sink.buf;
        cave_http_g_body_len = sink.len;
        sink.buf = NULL;
        result = 0;
    } else if (sink.toolarge || cave_http_g_hdr_overflow) {
        result = CAVE_HTTP_ERR_TOOLARGE;
    } else if (sink.oom) {
        result = CAVE_HTTP_ERR_INIT;
    } else if (rc == CURLE_OPERATION_TIMEDOUT) {
        result = CAVE_HTTP_ERR_TIMEOUT;
    } else {
        result = CAVE_HTTP_ERR_TRANSPORT;
    }

    free(sink.buf);
    if (result != 0) {
        /* On failure the headers are not handed off; free them now. (On success
         * they persist until take_headers.) */
        free(cave_http_g_hdrs);
        cave_http_g_hdrs = NULL;
        cave_http_g_hdrs_len = 0;
        cave_http_g_hdrs_cap = 0;
    }
    cave_http_g_hdr_overflow = 0;
    curl_slist_free_all(hdr_list);
    curl_easy_cleanup(curl);
    free(url_c);
    return result;
}

/* ----- URL resolution + clock: narrow capabilities for the redirect policy ----
 *
 * The redirect POLICY (hop count, same-origin check, timeout budget) lives in
 * Cave; these are the pieces Cave's standard library lacks. URL parsing/joining
 * uses libcurl's URL API (CURLU), already linked when the `http` module is used. */

/* Resolve `loc` (possibly relative) against the base URL `base`, writing the
 * absolute URL to `out`. Returns its length, -1 on a bad URL, or -2 if it would
 * exceed `out_cap`. */
CAVE_HTTP_SHIM int64_t cave_url_resolve(const uint8_t *base, size_t base_len, const uint8_t *loc,
                                        size_t loc_len, uint8_t *out, size_t out_cap) {
    if (cave_http_has_nul(base, base_len) || cave_http_has_nul(loc, loc_len)) {
        return -1;
    }
    char *b = cave_http_cstr(base, base_len);
    char *l = cave_http_cstr(loc, loc_len);
    if (!b || !l) {
        free(b);
        free(l);
        return -1;
    }
    CURLU *u = curl_url();
    int64_t r = -1;
    if (u) {
        if (curl_url_set(u, CURLUPART_URL, b, 0) == CURLUE_OK &&
            curl_url_set(u, CURLUPART_URL, l, 0) == CURLUE_OK) {
            char *full = NULL;
            if (curl_url_get(u, CURLUPART_URL, &full, 0) == CURLUE_OK && full) {
                size_t n = strlen(full);
                if (n <= out_cap) {
                    memcpy(out, full, n);
                    r = (int64_t)n;
                } else {
                    r = -2;
                }
                curl_free(full);
            }
        }
        curl_url_cleanup(u);
    }
    free(b);
    free(l);
    return r;
}

/* Write the origin (`scheme://host:port`, with the default port filled in) of
 * `url` to `out`. Returns its length, -1 on a bad URL, or -2 on overflow. Cave
 * compares two origins to enforce same-origin. */
CAVE_HTTP_SHIM int64_t cave_url_origin(const uint8_t *url, size_t url_len, uint8_t *out,
                                       size_t out_cap) {
    if (cave_http_has_nul(url, url_len)) {
        return -1;
    }
    char *s = cave_http_cstr(url, url_len);
    if (!s) {
        return -1;
    }
    CURLU *u = curl_url();
    int64_t r = -1;
    if (u) {
        if (curl_url_set(u, CURLUPART_URL, s, 0) == CURLUE_OK) {
            char *scheme = NULL, *host = NULL, *port = NULL;
            if (curl_url_get(u, CURLUPART_SCHEME, &scheme, 0) == CURLUE_OK &&
                curl_url_get(u, CURLUPART_HOST, &host, 0) == CURLUE_OK &&
                curl_url_get(u, CURLUPART_PORT, &port, CURLU_DEFAULT_PORT) == CURLUE_OK) {
                size_t ls = strlen(scheme), lh = strlen(host), lp = strlen(port);
                size_t need = ls + 3 + lh + 1 + lp;
                if (need <= out_cap) {
                    size_t o = 0;
                    memcpy(out + o, scheme, ls);
                    o += ls;
                    memcpy(out + o, "://", 3);
                    o += 3;
                    memcpy(out + o, host, lh);
                    o += lh;
                    out[o++] = ':';
                    memcpy(out + o, port, lp);
                    o += lp;
                    r = (int64_t)o;
                } else {
                    r = -2;
                }
            }
            curl_free(scheme);
            curl_free(host);
            curl_free(port);
        }
        curl_url_cleanup(u);
    }
    free(s);
    return r;
}

/* A monotonic clock in milliseconds, for the redirect chain's single timeout
 * budget (Cave measures elapsed time between hops). */
CAVE_HTTP_SHIM int64_t cave_now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + (int64_t)ts.tv_nsec / 1000000;
}

/* Copy the captured header block of the last successful perform into `out` (sized
 * by Cave to the reported length), then free it. Returns the bytes copied. */
CAVE_HTTP_SHIM int64_t cave_http_take_headers(uint8_t *out, size_t out_len) {
    size_t n = out_len < cave_http_g_hdrs_len ? out_len : cave_http_g_hdrs_len;
    if (n > 0 && cave_http_g_hdrs != NULL) {
        memcpy(out, cave_http_g_hdrs, n);
    }
    free(cave_http_g_hdrs);
    cave_http_g_hdrs = NULL;
    cave_http_g_hdrs_len = 0;
    cave_http_g_hdrs_cap = 0;
    return (int64_t)n;
}

/* Copy the buffered body of the last successful perform into `out` (sized by Cave
 * to the reported length), then free it. Returns the bytes copied. */
CAVE_HTTP_SHIM int64_t cave_http_take_body(uint8_t *out, size_t out_len) {
    size_t n = out_len < cave_http_g_body_len ? out_len : cave_http_g_body_len;
    if (n > 0 && cave_http_g_body != NULL) {
        memcpy(out, cave_http_g_body, n);
    }
    /* Free ONLY the body: the captured headers (if any) are taken separately by
     * cave_http_take_headers, which must still see them after the body is taken. */
    free(cave_http_g_body);
    cave_http_g_body = NULL;
    cave_http_g_body_len = 0;
    return (int64_t)n;
}
