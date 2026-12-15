/* Process-execution shim for the built-in `proc` module (ADR 0030).
 *
 * `posix_spawn` + `waitpid` through the real system headers, so the calls are
 * type-checked against libc's actual declarations (not a Cave-emitted
 * prototype), matching the header-checked approach of the `fs` shim (ADR 0026).
 *
 * The argument vector is a caller-owned, NUL-separated *packed* buffer: each
 * argument (which may be empty) is followed by a single '\0'. argv[i] points
 * directly into that buffer in place (each segment is already NUL-terminated),
 * so no copying of argument text is needed. The packed list is the whole argv,
 * INCLUDING argv[0]; the file actually executed is the separate `path`
 * (execv-style, no PATH search, no shell — arguments reach the child verbatim).
 *
 * The buffer is validated here before argv is built: it must be non-empty and
 * end with a '\0'. The Cave wrapper is responsible for rejecting interior NULs
 * inside an individual argument (a NUL is the separator), so a well-formed
 * buffer the wrapper produced splits unambiguously.
 *
 * Return encoding (always >= 0) keeps the four outcomes separate:
 *   tag*1000 + payload, tag in {0,1,2,3}
 *     0 => child exited normally; payload = exit status (0..255)
 *     1 => child killed by a signal; payload = signal number
 *     2 => posix_spawn failed; payload = errno (or EINVAL for a bad buffer)
 *     3 => waitpid failed; payload = errno
 *   errno/signal/exit values are all < 1000 on Linux, so the split is exact.
 */
#ifndef CAVE_PROC_SHIM
#define CAVE_PROC_SHIM __attribute__((weak))
#endif

#include <spawn.h>
#include <sys/wait.h>
#include <sys/types.h>
#include <unistd.h>
#include <sys/prctl.h>
#include <signal.h>
#include <time.h>
#include <errno.h>
#include <stdlib.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

extern char **environ;

CAVE_PROC_SHIM int64_t cave_proc_spawn_wait(const uint8_t *path, size_t path_len,
                                            const uint8_t *args, size_t args_len) {
    (void)path_len; /* `path` is NUL-terminated by the Cave wrapper. */

    /* Validate the packed argv buffer: non-empty and NUL-terminated. */
    if (args_len == 0 || args[args_len - 1] != 0) {
        return (int64_t)2 * 1000 + EINVAL;
    }

    /* Each '\0' terminates one argument; count them for argv's length. */
    size_t argc = 0;
    for (size_t i = 0; i < args_len; i++) {
        if (args[i] == 0) argc++;
    }

    char **argv = (char **)malloc((argc + 1) * sizeof(char *));
    if (argv == NULL) {
        return (int64_t)2 * 1000 + ENOMEM;
    }
    size_t a = 0;
    size_t start = 0;
    for (size_t i = 0; i < args_len; i++) {
        if (args[i] == 0) {
            /* Point argv[a] at the in-place, NUL-terminated segment. The child
             * never writes it; the const is dropped only to match libc's
             * `char *const argv[]` type. */
            argv[a] = (char *)(uintptr_t)(args + start);
            a++;
            start = i + 1;
        }
    }
    argv[argc] = NULL;

    pid_t pid;
    /* stdout/stderr (and stdin) are inherited: no file actions, default attrs. */
    fflush(stdout); /* the child's output must follow what was printed before */
    int rc = posix_spawn(&pid, (const char *)path, NULL, NULL, argv, environ);
    free(argv);
    if (rc != 0) {
        /* posix_spawn reports the error through its return value, not errno. */
        return (int64_t)2 * 1000 + rc;
    }

    int status = 0;
    pid_t w;
    do {
        w = waitpid(pid, &status, 0);
    } while (w < 0 && errno == EINTR);
    if (w < 0) {
        return (int64_t)3 * 1000 + errno;
    }
    if (WIFEXITED(status)) {
        return (int64_t)0 * 1000 + (WEXITSTATUS(status) & 0xff);
    }
    if (WIFSIGNALED(status)) {
        return (int64_t)1 * 1000 + WTERMSIG(status);
    }
    /* With options 0 and no tracing, only exit/signal are reported; anything
     * else is an unexpected wait result. */
    return (int64_t)3 * 1000 + EINVAL;
}

/* Prefork concurrency (ADR 0050): fork the current process. Returns the child
 * pid in the parent, 0 in the child, or `-errno` on failure. The program is
 * single-threaded and does no exec after forking, so the child continues running
 * Cave code directly (a shared listening socket is inherited, per-request
 * resources are opened fresh in each worker). */
CAVE_PROC_SHIM int32_t cave_proc_fork(void) {
    /* Unflushed `print` output would be copied into the child and written twice. */
    fflush(stdout);
    pid_t p = fork();
    if (p < 0) {
        return (int32_t)-errno;
    }
    return (int32_t)p;
}

/* Ask the kernel to deliver SIGTERM to this process when its parent dies
 * (PR_SET_PDEATHSIG), so forked workers do not outlive the server even if it is
 * killed. Returns 0, or `-errno`. Call right after fork in the child. */
CAVE_PROC_SHIM int32_t cave_proc_set_pdeathsig_term(void) {
    if (prctl(PR_SET_PDEATHSIG, (unsigned long)SIGTERM, 0UL, 0UL, 0UL) != 0) {
        return (int32_t)-errno;
    }
    return 0;
}

/* This process's pid and its parent's pid. A worker compares `getppid()` to the
 * server pid captured before the fork: if they differ, the parent already died
 * (before PR_SET_PDEATHSIG could take effect), so the worker must exit — closing
 * the fork/arm race. */
CAVE_PROC_SHIM int32_t cave_proc_self_pid(void) {
    return (int32_t)getpid();
}
CAVE_PROC_SHIM int32_t cave_proc_parent_pid(void) {
    return (int32_t)getppid();
}

/* Terminate immediately with `code`, without running atexit handlers or flushing
 * stdio — the correct way for a forked worker to exit. Does not return. */
CAVE_PROC_SHIM int32_t cave_proc_exit_now(int32_t code) {
    _exit((int)code);
    return 0;
}

/* Sleep `ms` milliseconds (a test knob for widening the fork/arm race window).
 * Returns 0, or -1 if interrupted. */
CAVE_PROC_SHIM int32_t cave_proc_sleep_ms(int32_t ms) {
    struct timespec ts;
    ts.tv_sec = ms / 1000;
    ts.tv_nsec = (long)(ms % 1000) * 1000000L;
    return (int32_t)nanosleep(&ts, NULL);
}

/* Block until any child terminates and reap it. Returns the reaped pid (> 0), or
 * `-errno` (e.g. -ECHILD when there are no children left). The supervisor loops
 * on this to collect workers that die while it is alive. */
CAVE_PROC_SHIM int32_t cave_proc_wait_any(void) {
    int status = 0;
    pid_t w;
    do {
        w = waitpid(-1, &status, 0);
    } while (w < 0 && errno == EINTR);
    if (w < 0) {
        return (int32_t)-errno;
    }
    return (int32_t)w;
}

/* Environment variables (ADR 0240). `name` is a NUL-terminated copy made by
 * the Cave wrapper, which has already rejected an empty name, '=' and an
 * interior NUL. The value is read with getenv; Cave exposes no setenv, so the
 * environment does not change between the two calls of one `env_get`. */

/* The length in bytes of the variable's value, or -1 if it is not set (or the
 * name buffer is not NUL-terminated). */
CAVE_PROC_SHIM int64_t cave_proc_env_len(const uint8_t *name, size_t name_len) {
    if (name_len == 0 || name[name_len - 1] != 0) {
        return -1;
    }
    const char *v = getenv((const char *)name);
    if (v == NULL) {
        return -1;
    }
    return (int64_t)strlen(v);
}

/* Copy the value into `buf`, at most `len` bytes. Returns the value's full
 * length (not the number copied), or -1 if the variable is not set, so the
 * wrapper's length check catches a value that changed in either direction. */
CAVE_PROC_SHIM int64_t cave_proc_env_copy(const uint8_t *name, size_t name_len,
                                          uint8_t *buf, size_t len) {
    if (name_len == 0 || name[name_len - 1] != 0) {
        return -1;
    }
    const char *v = getenv((const char *)name);
    if (v == NULL) {
        return -1;
    }
    size_t full = strlen(v);
    size_t n = full < len ? full : len;
    if (n > 0) {
        memcpy(buf, v, n);
    }
    return (int64_t)full;
}
