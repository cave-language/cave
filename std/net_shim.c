/* C shim for the built-in `net` module (ADR 0049): narrow TCP primitives for a
 * loopback server — listen, accept, read, write, close.
 *
 * Every socket call is routed through a `cave_net_*` function here, type-checked
 * against the real <sys/socket.h>/<netinet/in.h> declarations (ADR 0026). The
 * sockets are plain POSIX; no external library is linked (all libc), so unlike
 * `http`/`sqlite` using `net` adds no `-l` flag. Descriptors are raw `int32_t`
 * fds (negative is `-errno`); the `net` module and Granite manage their close.
 *
 * `send` takes an explicit `(off, n)` window into the buffer so a caller can
 * resume after a partial write without reallocating. SIGPIPE is suppressed
 * per-call with MSG_NOSIGNAL and once globally via `cave_net_ignore_sigpipe`, so
 * a client that disconnects mid-response cannot kill the server.
 *
 * `__attribute__((weak))` mirrors fs/http so a `--link` override could replace a
 * definition (e.g. a test double).
 */
#include <sys/socket.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <arpa/inet.h>
#include <netdb.h>
#include <unistd.h>
#include <errno.h>
#include <string.h>
#include <signal.h>
#include <stdio.h>
#include <time.h>
#include <sys/time.h>
#include <stdint.h>
#include <stddef.h>
#include <fcntl.h>
#include <sys/epoll.h>

#ifndef MSG_NOSIGNAL
#define MSG_NOSIGNAL 0
#endif

#define CAVE_NET_SHIM __attribute__((weak))

/* Shared listener setup: a TCP socket bound to `addr_be` (network byte order)
 * on `port`, listening with `backlog`. Returns the listening descriptor (>= 0)
 * or `-errno`. On a bind or listen failure the newly opened descriptor is closed
 * with the original errno preserved across that close; the descriptor is handed
 * to the caller only once `listen` has succeeded. Callers choose the address and
 * (for `listen_ipv4`) validate port and backlog before calling. */
/* Every descriptor this shim creates is close-on-exec, so a child started with
 * `proc::spawn_wait` inherits only the standard streams. `fork` without `exec`
 * (prefork workers) still shares them, as intended. Cave programs are
 * single-threaded, so setting the flag right after creation leaves no window
 * for another thread's `exec`. */
static int cave_net_cloexec(int fd) {
    if (fd >= 0 && fcntl(fd, F_SETFD, FD_CLOEXEC) != 0) {
        int e = errno;
        (void)close(fd);
        errno = e;
        return -1;
    }
    return fd;
}

static int cave_net_socket(int domain, int type, int protocol) {
    return cave_net_cloexec(socket(domain, type, protocol));
}

static int32_t cave_net_listen_inet(uint32_t addr_be, uint16_t port, int32_t backlog) {
    int fd = cave_net_socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) {
        return (int32_t)-errno;
    }
    int one = 1;
    setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = addr_be;
    addr.sin_port = htons(port);
    if (bind(fd, (struct sockaddr *)&addr, sizeof(addr)) < 0) {
        int e = errno;
        close(fd);
        return (int32_t)-e;
    }
    if (listen(fd, backlog) < 0) {
        int e = errno;
        close(fd);
        return (int32_t)-e;
    }
    return (int32_t)fd;
}

/* Create a TCP socket bound to 127.0.0.1:port (port 0 = an OS-assigned ephemeral
 * port) and listen. Returns the listening descriptor (>= 0) or `-errno`. Its
 * behavior is unchanged by `listen_ipv4`: no argument validation is added here. */
CAVE_NET_SHIM int32_t cave_net_listen_loopback(int32_t port, int32_t backlog) {
    return cave_net_listen_inet(htonl(INADDR_LOOPBACK), (uint16_t)port, backlog);
}

/* The longest dotted-decimal IPv4 text, "255.255.255.255". */
#define CAVE_NET_IPV4_TEXT_MAX 15

/* Create a TCP socket bound to the explicit numeric IPv4 `address`:`port` and
 * listen. `address` is a borrowed, length-delimited (not NUL-terminated) Cave
 * `&str`. The whole buffer is validated first — 1..15 bytes, no NUL byte — then
 * copied into bounded local storage and NUL-terminated for
 * `inet_pton(AF_INET, ...)`, so the Cave pointer is not used after the copy and
 * never retained. Only dotted-decimal IPv4 is accepted: no hostname, no IPv6, no
 * resolution. The literal "0.0.0.0" binds INADDR_ANY (every IPv4 interface); it
 * is never a default or an error fallback. `port` must be 0..65535 (0 = an
 * ephemeral port) and is range-checked before narrowing to uint16_t; `backlog`
 * must be >= 0. Invalid input returns -EINVAL before any socket is opened.
 * Returns the caller-owned listening descriptor (>= 0) or `-errno` from
 * socket/bind/listen (bind/listen failures close the new descriptor). */
CAVE_NET_SHIM int32_t cave_net_listen_ipv4(const uint8_t *address, size_t address_len,
                                           int32_t port, int32_t backlog) {
    if (address == NULL || address_len == 0 || address_len > CAVE_NET_IPV4_TEXT_MAX) {
        return (int32_t)-EINVAL;
    }
    if (memchr(address, 0, address_len) != NULL) {
        return (int32_t)-EINVAL;
    }
    if (port < 0 || port > 65535 || backlog < 0) {
        return (int32_t)-EINVAL;
    }
    char text[CAVE_NET_IPV4_TEXT_MAX + 1];
    memcpy(text, address, address_len);
    text[address_len] = '\0';
    struct in_addr parsed;
    if (inet_pton(AF_INET, text, &parsed) != 1) {
        return (int32_t)-EINVAL;
    }
    return cave_net_listen_inet(parsed.s_addr, (uint16_t)port, backlog);
}

/* The local TCP port the listening descriptor is bound to (host order), or
 * `-errno`. Lets a caller that bound port 0 learn the assigned port. */
CAVE_NET_SHIM int32_t cave_net_local_port(int32_t fd) {
    struct sockaddr_in addr;
    socklen_t len = sizeof(addr);
    if (getsockname(fd, (struct sockaddr *)&addr, &len) < 0) {
        return (int32_t)-errno;
    }
    return (int32_t)ntohs(addr.sin_port);
}

/* Accept one connection. Returns the connection descriptor (>= 0) or `-errno`. */
CAVE_NET_SHIM int32_t cave_net_accept(int32_t fd) {
    int c = cave_net_cloexec(accept(fd, 0, 0));
    if (c < 0) {
        return (int32_t)-errno;
    }
    return (int32_t)c;
}

/* Connect a TCP socket to 127.0.0.1:port. Returns the connected descriptor (>= 0)
 * or `-errno`, having closed the socket on a connect failure. */
CAVE_NET_SHIM int32_t cave_net_connect_loopback(int32_t port) {
    int fd = cave_net_socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) {
        return (int32_t)-errno;
    }
    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    addr.sin_port = htons((uint16_t)port);
    if (connect(fd, (struct sockaddr *)&addr, sizeof(addr)) < 0) {
        int e = errno;
        close(fd);
        return (int32_t)-e;
    }
    return (int32_t)fd;
}

static int64_t cave_net_now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + (int64_t)(ts.tv_nsec / 1000000);
}

/* `cave_net_connect_host`, with the connect attempts bounded by one deadline
 * `timeout_ms` after name resolution when `timeout_ms > 0` (ADR 0212). The
 * time left is shared evenly by the addresses not yet tried, so a dead first
 * address (an unreachable IPv6, say) leaves time for the others (review AP).
 * Linux bounds a blocking `connect` by SO_SNDTIMEO; when it expires the
 * attempt fails with EINPROGRESS, reported as -ETIMEDOUT. The send timeout is
 * cleared again on the connected descriptor. Name resolution is not bounded
 * here. A signal handler interrupting an attempt ends that attempt (the
 * kernel does not restart a timed connect); the next address is tried, and
 * -EINTR is returned if it was the last. */
static int32_t cave_net_connect_host_impl(const uint8_t *host, size_t host_len, int32_t port, int32_t timeout_ms);

/* Resolve `host` (NUL-terminated) and connect to it on `port`, trying every resolved
 * address in turn. Returns the connected descriptor (>= 0), `-1` if resolution fails,
 * or `-errno` if no address connected. `host_len` includes the terminating NUL (the
 * Cave caller passes a C string); the name is bounded to a fixed buffer. */
CAVE_NET_SHIM int32_t cave_net_connect_host(const uint8_t *host, size_t host_len, int32_t port) {
    return cave_net_connect_host_impl(host, host_len, port, 0);
}

/* Returns the descriptor, `-1` if resolution fails, `-ETIMEDOUT` once the
 * deadline passes, `-EINVAL` for `timeout_ms <= 0` or a bad name or port, or
 * `-errno` if no address connected. */
CAVE_NET_SHIM int32_t cave_net_connect_host_within(const uint8_t *host, size_t host_len, int32_t port, int32_t timeout_ms) {
    if (timeout_ms <= 0) {
        return (int32_t)-EINVAL;
    }
    return cave_net_connect_host_impl(host, host_len, port, timeout_ms);
}

static int32_t cave_net_connect_host_impl(const uint8_t *host, size_t host_len, int32_t port, int32_t timeout_ms) {
    /* The name is `host_len` bytes; a trailing 0 byte is allowed (callers
     * used to have to append one) but not needed. The copy is terminated
     * after the last byte rather than overwriting it, so an unterminated name
     * keeps its final character (`localhost` once became `localhos`). */
    char hbuf[257];
    if (host_len > 0 && host[host_len - 1] == 0) {
        host_len--; /* one trailing 0 is allowed */
    }
    if (host_len == 0 || host_len > sizeof(hbuf) - 1) {
        return (int32_t)-EINVAL;
    }
    if (memchr(host, 0, host_len) != NULL) {
        return (int32_t)-EINVAL; /* never a silent truncation */
    }
    memcpy(hbuf, host, host_len);
    hbuf[host_len] = '\0';
    if (port < 0 || port > 65535) {
        return (int32_t)-EINVAL;
    }
    char pbuf[8];
    snprintf(pbuf, sizeof(pbuf), "%d", (int)port);
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC; /* IPv4 or IPv6 */
    hints.ai_socktype = SOCK_STREAM;
    struct addrinfo *res = NULL;
    if (getaddrinfo(hbuf, pbuf, &hints, &res) != 0) {
        return -1; /* resolution failure */
    }
    int fd = -1;
    int lasterr = ECONNREFUSED;
    int64_t deadline = timeout_ms > 0 ? cave_net_now_ms() + (int64_t)timeout_ms : 0;
    int64_t untried = 0;
    for (struct addrinfo *rp = res; rp != NULL; rp = rp->ai_next) {
        untried++;
    }
    for (struct addrinfo *rp = res; rp != NULL; rp = rp->ai_next, untried--) {
        struct timeval tv;
        if (timeout_ms > 0) {
            int64_t left = deadline - cave_net_now_ms();
            if (left <= 0) {
                lasterr = ETIMEDOUT;
                break;
            }
            left = left / untried;
            if (left < 1) {
                left = 1;
            }
            tv.tv_sec = (time_t)(left / 1000);
            tv.tv_usec = (suseconds_t)((left % 1000) * 1000);
        }
        fd = cave_net_socket(rp->ai_family, rp->ai_socktype, rp->ai_protocol);
        if (fd < 0) {
            lasterr = errno;
            continue;
        }
        if (timeout_ms > 0 && setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv)) != 0) {
            lasterr = errno;
            close(fd);
            fd = -1;
            continue;
        }
        if (connect(fd, rp->ai_addr, rp->ai_addrlen) == 0) {
            if (timeout_ms > 0) {
                struct timeval zero = {0, 0};
                if (setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &zero, sizeof(zero)) != 0) {
                    lasterr = errno;
                    close(fd);
                    fd = -1;
                    continue;
                }
            }
            break; /* connected */
        }
        lasterr = errno;
        if (timeout_ms > 0 && lasterr == EINPROGRESS) {
            lasterr = ETIMEDOUT;
        }
        close(fd);
        fd = -1;
    }
    freeaddrinfo(res);
    if (fd < 0) {
        return (int32_t)-lasterr;
    }
    return (int32_t)fd;
}

/* Read up to `len` bytes. Returns the count (0 = peer closed) or -1 on error. */
CAVE_NET_SHIM int64_t cave_net_recv(int32_t fd, uint8_t *buf, size_t len) {
    return (int64_t)recv(fd, buf, len, 0);
}

/* Like `cave_net_recv`, but a failure returns -errno, captured at once, so a
 * caller can tell a timeout (-EAGAIN) from a reset or a bad descriptor
 * (ADR 0165). */
CAVE_NET_SHIM int64_t cave_net_recv_status(int32_t fd, uint8_t *buf, size_t len) {
    ssize_t n = recv(fd, buf, len, 0);
    if (n < 0) {
        int e = errno;
        return -(int64_t)e;
    }
    return (int64_t)n;
}

/* Write `n` bytes starting at `buf+off`. Returns the count written (may be fewer
 * than `n` — a partial write; resume at the new offset) or -1 on error. */
CAVE_NET_SHIM int64_t cave_net_send(int32_t fd, const uint8_t *buf, size_t buf_len, int32_t off, int32_t n) {
    if (off < 0 || n < 0 || (size_t)off + (size_t)n > buf_len) {
        return -1;
    }
    return (int64_t)send(fd, buf + (size_t)off, (size_t)n, MSG_NOSIGNAL);
}

/* Like cave_net_send, but a failure reports its cause (ADR 0220): -errno, so a
 * full send buffer on a non-blocking descriptor (-EAGAIN) is told apart from a
 * closed or reset peer (-EPIPE, -ECONNRESET). A bad range is -EINVAL. */
CAVE_NET_SHIM int64_t cave_net_send_status(int32_t fd, const uint8_t *buf, size_t buf_len, int32_t off, int32_t n) {
    if (off < 0 || n < 0 || (size_t)off + (size_t)n > buf_len) {
        return -(int64_t)EINVAL;
    }
    ssize_t w = send(fd, buf + (size_t)off, (size_t)n, MSG_NOSIGNAL);
    if (w < 0) {
        int e = errno;
        return -(int64_t)e;
    }
    return (int64_t)w;
}

/* Shut down the sending half of a connection (shutdown(2), SHUT_WR): the peer
 * reads end-of-stream after any data already sent, while this side can still
 * receive. Returns 0 or -errno. */
CAVE_NET_SHIM int32_t cave_net_shutdown_write(int32_t fd) {
    if (shutdown(fd, SHUT_WR) != 0) {
        return (int32_t)-errno;
    }
    return 0;
}

/* Close a descriptor. Returns 0 on success, -1 on error. */
CAVE_NET_SHIM int32_t cave_net_close(int32_t fd) {
    return (int32_t)close(fd);
}

/* Name the negative errno values `net` calls return (ADR 0166), so Cave code
 * never hard-codes a platform's numbers. `n` is the call's result. */
CAVE_NET_SHIM int32_t cave_net_is_would_block(int64_t n) {
    return n == -(int64_t)EAGAIN || n == -(int64_t)EWOULDBLOCK;
}
CAVE_NET_SHIM int32_t cave_net_is_interrupted(int64_t n) {
    return n == -(int64_t)EINTR;
}
CAVE_NET_SHIM int32_t cave_net_is_reset(int64_t n) {
    return n == -(int64_t)ECONNRESET;
}
CAVE_NET_SHIM int32_t cave_net_is_aborted(int64_t n) {
    return n == -(int64_t)ECONNABORTED;
}

/* Ignore SIGPIPE process-wide so a write to a disconnected peer returns EPIPE
 * instead of terminating the server. Idempotent; returns 0. */
CAVE_NET_SHIM int32_t cave_net_ignore_sigpipe(void) {
    signal(SIGPIPE, SIG_IGN);
    return 0;
}

/* A monotonic clock in milliseconds (unaffected by wall-clock changes). Used to
 * compute an absolute deadline for a whole phase (e.g. reading one request). */
CAVE_NET_SHIM int64_t cave_net_monotonic_millis(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + (int64_t)(ts.tv_nsec / 1000000);
}

/* Set the receive timeout (SO_RCVTIMEO) so a single blocking `recv` returns an
 * error instead of blocking past `ms` milliseconds (0 means no timeout). A
 * negative `ms` is refused with EINVAL and the setting left unchanged: passed
 * through, Linux refuses -1..-999 (EDOM) but takes -1000 and below as "return
 * at once", so a spent deadline budget meant different things by size. Callers
 * pass the remaining budget, always >= 1. Returns 0 or -1. */
CAVE_NET_SHIM int32_t cave_net_set_recv_timeout(int32_t fd, int32_t ms) {
    if (ms < 0) {
        errno = EINVAL;
        return -1;
    }
    struct timeval tv;
    tv.tv_sec = ms / 1000;
    tv.tv_usec = (ms % 1000) * 1000;
    return (int32_t)setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
}

/* Set the send timeout (SO_SNDTIMEO) so a single blocking `send` returns an
 * error instead of blocking past `ms` milliseconds (0 means no timeout; a
 * negative `ms` is refused, as for the receive timeout). Returns 0 or -1. */
CAVE_NET_SHIM int32_t cave_net_set_send_timeout(int32_t fd, int32_t ms) {
    if (ms < 0) {
        errno = EINVAL;
        return -1;
    }
    struct timeval tv;
    tv.tv_sec = ms / 1000;
    tv.tv_usec = (ms % 1000) * 1000;
    return (int32_t)setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
}

/* Disable Nagle's algorithm (TCP_NODELAY) so a small response, and a small
 * request on a kept-alive connection, are sent immediately instead of waiting for
 * a prior ACK — avoiding the ~40 ms Nagle/delayed-ACK stall per request. Returns
 * 0 or -1. */
CAVE_NET_SHIM int32_t cave_net_set_nodelay(int32_t fd) {
    int one = 1;
    return (int32_t)setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
}

/* Cap the send buffer (SO_SNDBUF), disabling kernel autotuning. With a small
 * buffer, a slow-reading peer makes `send` block (and so reach its deadline)
 * after a bounded amount in flight, instead of the kernel absorbing a large
 * response. Returns 0 or -1. */
CAVE_NET_SHIM int32_t cave_net_set_sndbuf(int32_t fd, int32_t bytes) {
    int v = bytes;
    return (int32_t)setsockopt(fd, SOL_SOCKET, SO_SNDBUF, &v, sizeof(v));
}

/* --- readiness primitive (ADR 0080) --------------------------------------- *
 * Non-blocking mode + an epoll instance let one worker wait on many connections
 * so a stalled client does not hold up a ready one. All libc; no -l flag. */

/* Put a descriptor in non-blocking mode (O_NONBLOCK): instead of blocking,
 * accept and recv_status return -EAGAIN, send_status returns -EAGAIN, and recv
 * and send return -1 (their single failure value). Returns 0 or -errno. */
CAVE_NET_SHIM int32_t cave_net_set_nonblocking(int32_t fd) {
    int flags = fcntl(fd, F_GETFL, 0);
    if (flags < 0) {
        return (int32_t)-errno;
    }
    if (fcntl(fd, F_SETFL, flags | O_NONBLOCK) < 0) {
        return (int32_t)-errno;
    }
    return 0;
}

/* Put a descriptor back in blocking mode (clear O_NONBLOCK), e.g. before a
 * graceful close drains it. Returns 0 or -errno. */
CAVE_NET_SHIM int32_t cave_net_set_blocking(int32_t fd) {
    int flags = fcntl(fd, F_GETFL, 0);
    if (flags < 0) {
        return (int32_t)-errno;
    }
    if (fcntl(fd, F_SETFL, flags & ~O_NONBLOCK) < 0) {
        return (int32_t)-errno;
    }
    return 0;
}

/* Create an epoll instance (close-on-exec). Returns the descriptor (>= 0) or
 * -errno. */
CAVE_NET_SHIM int32_t cave_net_epoll_create(void) {
    int fd = epoll_create1(EPOLL_CLOEXEC);
    if (fd < 0) {
        return (int32_t)-errno;
    }
    return (int32_t)fd;
}

/* Register `fd` for read readiness (level-triggered). EPOLLHUP/EPOLLERR are
 * always reported by the kernel and EPOLLRDHUP is requested, so a peer close
 * also wakes the loop.
 * Returns 0 or -errno. */
CAVE_NET_SHIM int32_t cave_net_epoll_add(int32_t epfd, int32_t fd) {
    struct epoll_event ev;
    memset(&ev, 0, sizeof(ev));
    ev.events = EPOLLIN | EPOLLRDHUP;
    ev.data.fd = fd;
    if (epoll_ctl(epfd, EPOLL_CTL_ADD, fd, &ev) < 0) {
        return (int32_t)-errno;
    }
    return 0;
}

/* Remove `fd` from the epoll instance. Returns 0 or -errno. */
CAVE_NET_SHIM int32_t cave_net_epoll_del(int32_t epfd, int32_t fd) {
    if (epoll_ctl(epfd, EPOLL_CTL_DEL, fd, NULL) < 0) {
        return (int32_t)-errno;
    }
    return 0;
}

/* Change `fd`'s watched events: write != 0 -> EPOLLOUT (drain a response), else
 * EPOLLIN | EPOLLRDHUP (read a request). Write mode does not ask for EPOLLRDHUP:
 * a peer that only shut down its sending side would be reported on every wait
 * (level-triggered) while its buffer is full, a busy loop (review BF). A full
 * close or reset still wakes the loop (EPOLLHUP/EPOLLERR are always reported),
 * and the next send then fails. Returns 0 or -errno. */
CAVE_NET_SHIM int32_t cave_net_epoll_mod(int32_t epfd, int32_t fd, int32_t write) {
    struct epoll_event ev;
    memset(&ev, 0, sizeof(ev));
    ev.events = write != 0 ? EPOLLOUT : (EPOLLIN | EPOLLRDHUP);
    ev.data.fd = fd;
    if (epoll_ctl(epfd, EPOLL_CTL_MOD, fd, &ev) < 0) {
        return (int32_t)-errno;
    }
    return 0;
}

/* Wait for at most one registered descriptor to become ready (for reading, or
 * for writing after cave_net_epoll_mod(..., 1)), up to
 * `timeout_ms` (0 = poll, < 0 = block indefinitely). Returns the ready descriptor
 * (>= 0), -1 on timeout (none ready), or -2 - errno on error. EINTR is retried. */
CAVE_NET_SHIM int64_t cave_net_epoll_wait1(int32_t epfd, int32_t timeout_ms) {
    struct epoll_event ev;
    for (;;) {
        int n = epoll_wait(epfd, &ev, 1, timeout_ms);
        if (n < 0) {
            if (errno == EINTR) {
                continue;
            }
            return (int64_t)-2 - (int64_t)errno;
        }
        if (n == 0) {
            return -1; /* timeout */
        }
        return (int64_t)ev.data.fd;
    }
}
