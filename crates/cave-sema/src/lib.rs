//! Semantic analysis for Cave: name resolution, type checking, and lowering
//! into the typed AST ([`tast`]).
//!
//! The public entry point is [`check::check_module`]. It consumes a parsed
//! [`cave_syntax::ast::Module`] and produces a [`tast::TModule`] when the
//! program is well-formed, or `None` (with diagnostics) otherwise.
#![forbid(unsafe_code)]

pub mod check;
pub mod modules;
pub mod tast;
pub mod ty;

pub use check::{check_module, check_module_with_consts};
pub use modules::{
    link as link_modules, link_reporting as link_modules_reporting, mentions_file_type,
    module_references, non_variant_references, referenced_modules, use_modules, SELF_ALIAS,
};
pub use tast::{CheckedConst, ConstValue};

/// The canonical standard-library module name (ADR 0020).
pub const STD_MODULE: &str = "std";

/// The embedded source of the built-in `std` module (ADR 0020). The driver
/// injects this whenever a program references module `std`, so `use std::Option`
/// resolves without a source root or `--dep`. Kept as ordinary Cave in
/// `std/std.cave` so it is dogfooded and version-controlled.
pub const STD_SOURCE: &str = include_str!("../../../std/std.cave");

/// The built-in filesystem-wrapper module name (ADR 0024). It is the first
/// ordinary-Cave stdlib module built on the C FFI: thin wrappers over libc's
/// descriptor operations. Injected by the driver like `std`.
pub const FS_MODULE: &str = "fs";

/// The embedded source of the built-in `fs` module (ADR 0024), kept as ordinary
/// Cave in `std/fs.cave`. libc is always linked by the C backend, so these
/// wrappers resolve with no `--link` flag.
pub const FS_SOURCE: &str = include_str!("../../../std/fs.cave");

/// The embedded C shim for the built-in `fs` module (ADR 0026). Every libc call
/// `fs` makes is routed through a `cave_fs_*` function here, which includes the
/// real system headers so the call is type-checked against libc's actual
/// declaration (not a Cave-emitted prototype) — covering `open`'s variadic
/// declaration and the `off_t`/`ssize_t`/`size_t`/`void *` conversions. The
/// driver appends this to the generated C whenever the `fs` module is used.
pub const FS_SHIM_C: &str = include_str!("../../../std/fs_shim.c");

/// The built-in process-execution module name (ADR 0030): synchronous
/// `posix_spawn` + `waitpid`, scoped to what Quarry needs to invoke the
/// compiler. Injected by the driver like `std`/`fs`.
pub const PROC_MODULE: &str = "proc";

/// The embedded source of the built-in `proc` module (ADR 0030), kept as
/// ordinary Cave in `std/proc.cave`.
pub const PROC_SOURCE: &str = include_str!("../../../std/proc.cave");

/// The embedded C shim for the built-in `proc` module (ADR 0030): `posix_spawn`
/// and `waitpid` through the real `<spawn.h>`/`<sys/wait.h>` declarations,
/// appended to the generated C whenever the `proc` module is used.
pub const PROC_SHIM_C: &str = include_str!("../../../std/proc_shim.c");

/// The built-in command-line-arguments module name (ADR 0031). Injected by the
/// driver like `std`/`fs`/`proc`.
pub const ARGS_MODULE: &str = "args";

/// The embedded source of the built-in `args` module (ADR 0031), kept as
/// ordinary Cave in `std/args.cave`.
pub const ARGS_SOURCE: &str = include_str!("../../../std/args.cave");

/// The embedded C shim for the built-in `args` module (ADR 0031): reads the
/// `cave_argc`/`cave_argv` globals the generated `main` fills. Appended to the
/// generated C whenever the `args` module is used.
pub const ARGS_SHIM_C: &str = include_str!("../../../std/args_shim.c");

/// The built-in HTTP-transport module name (ADR 0044): a narrow synchronous
/// transport over libcurl. Injected by the driver like `std`/`fs`; unlike those,
/// using it also makes the driver link `-lcurl`.
pub const HTTP_MODULE: &str = "http";

/// The embedded source of the built-in `http` module (ADR 0044), kept as ordinary
/// Cave in `std/http.cave`.
pub const HTTP_SOURCE: &str = include_str!("../../../std/http.cave");

/// The embedded C shim for the built-in `http` module (ADR 0044): the libcurl
/// adapter. Appended to the generated C whenever the `http` module is used, which
/// also requires `-lcurl` on the link line.
pub const HTTP_SHIM_C: &str = include_str!("../../../std/http_shim.c");

/// The built-in SQLite-binding module name (ADR 0048): a narrow synchronous
/// binding to libsqlite3. Injected by the driver like `std`/`fs`; like `http`,
/// using it also makes the driver link an external library (`-lsqlite3`).
pub const SQLITE_MODULE: &str = "sqlite";

/// The embedded source of the built-in `sqlite` module (ADR 0048), kept as
/// ordinary Cave in `std/sqlite.cave`.
pub const SQLITE_SOURCE: &str = include_str!("../../../std/sqlite.cave");

/// The embedded C shim for the built-in `sqlite` module (ADR 0048): the
/// libsqlite3 adapter. Appended to the generated C whenever the `sqlite` module
/// is used, which also requires `-lsqlite3` on the link line.
pub const SQLITE_SHIM_C: &str = include_str!("../../../std/sqlite_shim.c");

/// The built-in TCP-primitives module name (ADR 0049): narrow loopback sockets
/// for the Granite webserver. Injected by the driver like `std`/`fs`; unlike
/// `http`/`sqlite` it links no external library (plain libc sockets).
pub const NET_MODULE: &str = "net";

/// The embedded source of the built-in `net` module (ADR 0049), kept as ordinary
/// Cave in `std/net.cave`.
pub const NET_SOURCE: &str = include_str!("../../../std/net.cave");

/// The embedded C shim for the built-in `net` module (ADR 0049): the POSIX
/// socket adapter. Appended to the generated C whenever the `net` module is used;
/// no `-l` flag, since the sockets are libc.
pub const NET_SHIM_C: &str = include_str!("../../../std/net_shim.c");

/// The built-in `term` module (ADR 0055): narrow terminal primitives (raw mode,
/// size, key input, raw stdout writes) for a TUI. Injected by the driver like
/// `net`; links no external library (libc termios/ioctl/poll).
pub const TERM_MODULE: &str = "term";

/// The embedded source of the built-in `term` module (ADR 0055), kept as ordinary
/// Cave in `std/term.cave`.
pub const TERM_SOURCE: &str = include_str!("../../../std/term.cave");

/// The embedded C shim for the built-in `term` module (ADR 0055): the termios /
/// ioctl / poll adapter. Appended to the generated C whenever the `term` module is
/// used; no `-l` flag, since it is all libc.
pub const TERM_SHIM_C: &str = include_str!("../../../std/term_shim.c");

/// The built-in `crypto` module (ADR 0097): OS random bytes (`getrandom(2)`) and
/// a constant-time comparison. Links no external library.
pub const CRYPTO_MODULE: &str = "crypto";

/// The embedded source of the built-in `crypto` module (ADR 0097).
pub const CRYPTO_SOURCE: &str = include_str!("../../../std/crypto.cave");

/// The embedded C shim for the built-in `crypto` module (ADR 0097), appended to
/// the generated C whenever `crypto` is used; no `-l` flag.
pub const CRYPTO_SHIM_C: &str = include_str!("../../../std/crypto_shim.c");

/// The built-in `digest` module (ADR 0099): SHA-256 and HMAC-SHA-256 from
/// OpenSSL libcrypto. Links `-lcrypto` only when a program uses it.
pub const DIGEST_MODULE: &str = "digest";

/// The embedded source of the built-in `digest` module (ADR 0099).
pub const DIGEST_SOURCE: &str = include_str!("../../../std/digest.cave");

/// The embedded C shim for the built-in `digest` module (ADR 0099).
pub const DIGEST_SHIM_C: &str = include_str!("../../../std/digest_shim.c");

/// The built-in `password` module (ADR 0102): Argon2id password hashing from
/// OpenSSL libcrypto (3.2 or later), stored as PHC strings. Links `-lcrypto`
/// only when a program uses it.
pub const PASSWORD_MODULE: &str = "password";

/// The embedded source of the built-in `password` module (ADR 0102).
pub const PASSWORD_SOURCE: &str = include_str!("../../../std/password.cave");

/// The embedded C shim for the built-in `password` module (ADR 0102).
pub const PASSWORD_SHIM_C: &str = include_str!("../../../std/password_shim.c");

/// The built-in `tls` module (ADR 0060): a narrow, server-side TLS binding over
/// OpenSSL. Injected by the driver like `sqlite`/`http`; links `-lssl -lcrypto`
/// only when a program references it.
pub const TLS_MODULE: &str = "tls";

/// Every compiler-embedded module. A built-in module name resolves to the
/// built-in from any module of any package (it comes first in resolution), so
/// advice naming one is certain.
pub const BUILTIN_MODULE_NAMES: &[&str] = &[
    ARGS_MODULE,
    CRYPTO_MODULE,
    DIGEST_MODULE,
    FS_MODULE,
    HTTP_MODULE,
    NET_MODULE,
    PASSWORD_MODULE,
    PROC_MODULE,
    SQLITE_MODULE,
    STD_MODULE,
    TERM_MODULE,
    TLS_MODULE,
];

/// The embedded source of the built-in `tls` module (ADR 0060), kept as ordinary
/// Cave in `std/tls.cave`.
pub const TLS_SOURCE: &str = include_str!("../../../std/tls.cave");

/// The embedded C shim for the built-in `tls` module (ADR 0060): the OpenSSL
/// adapter, plus the `cave_tls_recv`/`cave_tls_send` record-layer I/O Granite
/// dispatches to. Appended to the generated C whenever the `tls` module is used.
pub const TLS_SHIM_C: &str = include_str!("../../../std/tls_shim.c");

/// The TLS transport FALLBACK stubs (ADR 0060): no-op `cave_tls_recv`/`cave_tls_send`
/// so Granite's connection I/O references resolve when a program uses the `net`
/// transport but NOT `tls`. The driver appends this (instead of the real `tls` shim)
/// exactly when `net` is used and `tls` is not, so a plaintext Granite program needs
/// no TLS library and the strong definitions never clash in the single translation
/// unit.
pub const TLS_FALLBACK_SHIM_C: &str = include_str!("../../../std/tls_fallback_shim.c");

#[cfg(test)]
mod tests {
    use super::*;
    use cave_diagnostics::Diagnostics;

    fn check(src: &str) -> (bool, String) {
        let mut diags = Diagnostics::new();
        let module = cave_syntax::parse(src, &mut diags);
        let _ = check_module(&module, &mut diags);
        let sm = cave_diagnostics::SourceMap::new("t.cave", src);
        (diags.has_errors(), diags.render_all(&sm))
    }

    fn ok(src: &str) {
        let (err, msg) = check(src);
        assert!(!err, "expected success but got:\n{msg}");
    }

    fn err_with(src: &str, code: &str) {
        let (err, msg) = check(src);
        assert!(
            err,
            "expected an error containing {code}, but checking succeeded"
        );
        assert!(msg.contains(code), "expected code {code}, got:\n{msg}");
    }

    #[test]
    fn duplicate_match_arm_has_related_span_to_first_arm() {
        let src = "enum E { A, B }
fn f(e: E) -> i32 {
    match e {
        A => { return 1 }
        B => { return 2 }
        A => { return 3 }
    }
    return 0
}
fn main() -> i32 { return 0 }";
        let mut diags = Diagnostics::new();
        let module = cave_syntax::parse(src, &mut diags);
        let _ = check_module(&module, &mut diags);
        let d: Vec<_> = diags.iter().filter(|d| d.id.0 == "E0703").collect();
        assert_eq!(
            d.len(),
            1,
            "{:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
        let first = src.find("A =>").unwrap() as u32;
        let second = src.rfind("A =>").unwrap() as u32;
        assert_eq!(d[0].primary.start, second);
        assert_eq!(d[0].labels.len(), 1);
        assert_eq!(d[0].labels[0].span.start, first);
        assert_eq!(d[0].labels[0].message, "first arm covering this variant");
    }

    #[test]
    fn minimal_program_ok() {
        ok("fn main() -> i32 { return 0 }");
    }

    #[test]
    fn locals_arithmetic_and_print_ok() {
        ok("fn main() -> i32 {
            let a = 2
            var b = 3
            b += a * 4
            print(b)
            return 0
        }");
    }

    #[test]
    fn i64_literal_coercion_ok() {
        ok("fn main() -> i32 {
            let big: i64 = 3000000000
            var x: i64 = big + 1
            print(x)
            return 0
        }");
    }

    #[test]
    fn recursion_and_forward_reference_ok() {
        ok("fn main() -> i32 { return fib(10) }
            fn fib(n: i32) -> i32 {
                if n < 2 { return n }
                return fib(n - 1) + fib(n - 2)
            }");
    }

    #[test]
    fn assign_to_let_is_error() {
        err_with("fn main() -> i32 { let x = 0\n x = 1\n return 0 }", "E0202");
    }

    #[test]
    fn undefined_name_is_error() {
        err_with("fn main() -> i32 { return y }", "E0200");
    }

    #[test]
    fn mixed_int_widths_is_error() {
        err_with(
            "fn main() -> i32 { let a: i32 = 1\n let b: i64 = 2\n let c = a + b\n return 0 }",
            "E0300",
        );
    }

    #[test]
    fn condition_must_be_bool() {
        err_with("fn main() -> i32 { if 1 { return 0 } return 1 }", "E0301");
    }

    #[test]
    fn missing_return_is_error() {
        err_with("fn f(x: i32) -> i32 { if x > 0 { return 1 } }", "E0306");
    }

    #[test]
    fn all_paths_return_ok() {
        ok(
            "fn f(x: i32) -> i32 { if x > 0 { return 1 } else { return 2 } }
            fn main() -> i32 { return f(1) }",
        );
    }

    #[test]
    fn literal_out_of_range_for_i32() {
        err_with(
            "fn main() -> i32 { let x: i32 = 3000000000\n return 0 }",
            "E0302",
        );
    }

    #[test]
    fn bad_main_signature() {
        err_with("fn main() -> bool { return true }", "E0307");
    }

    #[test]
    fn print_accepts_bool_rejects_a_sequence() {
        // `print(true)` prints `true` since ADR 0185.
        ok("fn main() -> i32 { print(true)\n return 0 }");
        err_with(
            "fn main() -> i32 { var v: [i32] = seq_new()\n print(&v)\n return 0 }",
            "E0303",
        );
    }

    #[test]
    fn wrong_arg_count() {
        err_with(
            "fn g(a: i32, b: i32) -> i32 { return a }\n fn main() -> i32 { return g(1) }",
            "E0304",
        );
    }

    #[test]
    fn cannot_redefine_print() {
        err_with(
            "fn print(x: i32) {}\n fn main() -> i32 { return 0 }",
            "E0203",
        );
    }

    #[test]
    fn unit_value_cannot_be_bound() {
        err_with("fn main() -> i32 { let x = print(1)\n return 0 }", "E0308");
    }

    // ----- references (type-level rules) --------------------------------

    #[test]
    fn shared_and_mut_references_ok() {
        ok("fn set(r: &mut i32) { *r = 1 }
            fn get(r: &i32) -> i32 { return *r }
            fn main() -> i32 { var x = 0\n set(&mut x)\n return get(&x) }");
    }

    #[test]
    fn reference_return_type_rejected() {
        err_with("fn bad(x: i32) -> &i32 { return &x }", "E0412");
    }

    #[test]
    fn reference_in_struct_rejected() {
        err_with(
            "struct S { r: &mut i32 }\n fn main() -> i32 { return 0 }",
            "E0407",
        );
    }

    #[test]
    fn var_reference_rejected() {
        err_with(
            "fn main() -> i32 { var x = 0\n var r = &mut x\n return 0 }",
            "E0413",
        );
    }

    #[test]
    fn dereference_of_non_reference_rejected() {
        err_with("fn main() -> i32 { let x = 0\n return *x }", "E0410");
    }

    #[test]
    fn mut_borrow_requires_mutable_place() {
        err_with(
            "fn main() -> i32 { let x = 0\n let r = &mut x\n return *r }",
            "E0408",
        );
    }

    #[test]
    fn exclusive_reference_not_copyable() {
        err_with(
            "fn main() -> i32 { var x = 0\n let r = &mut x\n let s = r\n return *s }",
            "E0405",
        );
    }
}
