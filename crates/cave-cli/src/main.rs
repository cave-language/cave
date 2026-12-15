//! `cave` — the Cave command-line driver.
//!
//! Subcommands implemented in M1:
//!
//! ```text
//! cave check <file.cave>              Parse and type-check; report diagnostics.
//! cave build <file.cave> [options]    Compile to a native executable.
//! cave run   <file.cave> [options]    Compile and run; forwards the exit code.
//! cave explain <CODE> [--json]        Explain a diagnostic code (e.g. E0001).
//! cave fmt [--check] <file.cave>...  Canonical indentation (ADR 0230).
//! cave --version | --help
//! ```
//!
//! The native build goes through the portable C backend: the compiler emits
//! C11, then invokes a host C compiler (`$CC`, else `cc`) to produce the
//! executable. This is the M1 end-to-end path; faster backends come later.
#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use cave_diagnostics::{codes, Diagnostics, SourceMap};

mod analyze;
// The lenient reader remains in use by e2e and search_prefix test consumers.
#[allow(dead_code)]
mod json;

/// Internal subcommand: re-check a program read from stdin and report its
/// errors and generic spans on stdout (ADR 0094). It runs in a child process
/// so that any fault the edited program reaches — a panic, a stack overflow,
/// an allocation failure — ends only the child; the edit is then simply not
/// certified, and the check of the original program is unaffected.
const RECHECK_COMMAND: &str = "__recheck";

fn main() -> ExitCode {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(RECHECK_COMMAND)) {
        return recheck_child();
    }
    // A reader that closes the pipe early (`cave ... | head`) makes `println!`
    // panic with EPIPE. That is not a compiler fault: stop quietly with the
    // shell's SIGPIPE status, 141 (ADR 0115). Every other panic is unchanged.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if !is_broken_pipe_panic(info.payload()) {
            default_hook(info);
        }
    }));
    match std::panic::catch_unwind(cli_main) {
        Ok(code) => code,
        Err(payload) if is_broken_pipe_panic(payload.as_ref()) => ExitCode::from(141),
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

/// Whether a panic payload is std's failure to print to a closed pipe.
fn is_broken_pipe_panic(payload: &(dyn std::any::Any + Send)) -> bool {
    let msg = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("");
    (msg.starts_with("failed printing to stdout") || msg.starts_with("failed printing to stderr"))
        && msg.contains("Broken pipe")
}

fn cli_main() -> ExitCode {
    // `verify` takes two raw path operands that need not be valid UTF-8 (a path on
    // Linux is bytes), so it reads them from `args_os` before the UTF-8 `args()`
    // collection below (which panics on a non-UTF-8 argument). `search` and
    // `explain` also validate their operands here; other commands are unchanged.
    let mut os = std::env::args_os().skip(1);
    let first = os.next();
    let first = first.as_deref().and_then(|s| s.to_str());
    // `cave <command> --help` (or `-h`) as the first argument after any command
    // prints the help on stdout and exits 0 (ADR 0158), including the commands
    // dispatched here before the shared handling.
    if matches!(
        first,
        Some("run" | "verify" | "search" | "explain" | "api-diff" | "repair-preview")
    ) && matches!(
        std::env::args_os()
            .nth(2)
            .as_deref()
            .and_then(|s| s.to_str()),
        Some("--help" | "-h")
    ) {
        print_help();
        return ExitCode::SUCCESS;
    }
    if first == Some("run") {
        let rest: Vec<OsString> = os.collect();
        return match run_native_args(&rest) {
            Ok(code) => code,
            Err(msg) => {
                eprintln!("cave: error: {msg}");
                ExitCode::from(2)
            }
        };
    }
    if matches!(
        first,
        Some("verify" | "search" | "explain" | "api-diff" | "repair-preview")
    ) {
        let rest: Vec<OsString> = os.collect();
        // `search` operands are labels/paths echoed into its output, so they must be
        // UTF-8; a non-UTF-8 one gets a controlled diagnostic instead of the panic
        // `args()` would raise.
        let res = if first == Some("repair-preview") {
            cmd_repair_preview(&rest)
        } else if first == Some("api-diff") {
            cmd_api_diff(&rest)
        } else if first == Some("verify") {
            cmd_verify(&rest)
        } else if first == Some("search") {
            search_args_utf8(&rest).and_then(|a| cmd_search_dispatch(&a))
        } else {
            rest.iter()
                .map(|a| {
                    a.to_str()
                        .map(str::to_owned)
                        .ok_or_else(|| EXPLAIN_USAGE.to_string())
                })
                .collect::<Result<Vec<_>, _>>()
                .and_then(|a| cmd_explain(&a))
        };
        return match res {
            Ok(code) => code,
            Err(msg) => {
                eprintln!("cave: error: {msg}");
                ExitCode::from(2)
            }
        };
    }

    // The other commands take UTF-8 arguments. A non-UTF-8 one (a path is
    // bytes on Linux) is a usage error, not a panic in `args()`.
    let mut args: Vec<String> = Vec::new();
    for (i, a) in std::env::args_os().skip(1).enumerate() {
        match a.into_string() {
            Ok(s) => args.push(s),
            Err(raw) => {
                eprintln!(
                    "cave: error: argument {} is not valid UTF-8: `{}`",
                    i + 1,
                    render_untrusted(&raw.to_string_lossy())
                );
                return ExitCode::from(2);
            }
        }
    }
    match run(&args) {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("cave: error: {msg}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some(cmd) = args.first() else {
        // No command: a usage error, so the help goes to stderr (ADR 0158).
        eprint!("{}", help_text());
        return Ok(ExitCode::from(2));
    };
    // `cave <command> --help` (or `-h`) as the first argument after the
    // command prints the same help: every command's options are listed there.
    // (`run`, `search`, `explain`, `verify`, `api-diff` and `repair-preview` are
    // dispatched before this, with their own argument handling.)
    let commands = ["check", "build", "ir", "analyze", "capabilities"];
    if commands.contains(&cmd.as_str())
        && matches!(args.get(1).map(String::as_str), Some("--help" | "-h"))
    {
        print_help();
        return Ok(ExitCode::SUCCESS);
    }
    match cmd.as_str() {
        "--help" | "-h" | "help" => {
            print_help();
            Ok(ExitCode::SUCCESS)
        }
        "--version" | "-V" | "version" => {
            println!(
                "cave {} (commit {})",
                env!("CARGO_PKG_VERSION"),
                env!("CAVE_BUILD_COMMIT")
            );
            Ok(ExitCode::SUCCESS)
        }
        "check" => cmd_check(&args[1..]),
        "build" => cmd_build(&args[1..]),
        "run" => cmd_run(&args[1..], &[]),
        "test" => cmd_test(&args[1..]),
        "ir" => cmd_ir(&args[1..]),
        "analyze" => cmd_analyze(&args[1..]),
        "explain" => cmd_explain(&args[1..]),
        "fmt" => cmd_fmt(&args[1..]),
        "capabilities" => cmd_capabilities(&args[1..]),
        "search" => cmd_search_dispatch(&args[1..]),
        other => Err(format!(
            "unknown command `{}`; try `cave --help`",
            render_untrusted(other)
        )),
    }
}

/// Requested help (`--help`, `-h`, `help`, `<command> --help`) is the command's
/// output, so it goes to stdout with exit 0 and can be piped (ADR 0158; ADR 0107
/// had it on stderr). Help after a usage error goes to stderr instead.
fn print_help() {
    print!("{}", help_text());
}

fn help_text() -> String {
    format!(
        "cave {} — the Cave compiler driver\n\n\
         USAGE:\n    \
         cave <command> [arguments]\n\n\
         COMMANDS:\n    \
         check <file.cave> [options] [--json]\n                                   \
         Parse and type-check a source file\n                                   \
         (`--json` emits structured diagnostics:\n                                   \
         code, message, primary + related spans)\n    \
         build <file.cave> [options]    Compile to a native executable\n    \
         run   <file.cave> [options] [-- args...]  Compile and run; forward args and exit code\n                                   \
         Arguments after -- pass directly as OS arguments (raw bytes on Unix).\n    \
         test  <file.cave> [--filter TEXT] [--timeout SECS] [options]\n                                   \
         Run the file's `fn test_NAME()` functions, each in its own process\n    \
         ir    <file.cave>              Print the typed control-flow-graph IR\n    \
         analyze <file.cave> [opts]     Report IR / memory / borrow facts\n    \
         \x20 (`cave analyze` options, after the file: cave analyze main.cave --inspect fs)\n    \
         \x20 --memory | --borrows        Select the memory or borrow facts\n    \
         \x20 --callers NAME              Checked direct callers of an exact IR name\n    \
         \x20 --transitive-callers NAME   Checked transitive callers of an exact IR name\n    \
         \x20 --calls                     Checked direct call sites (Cave only;\n                                   \
         byte columns, static IR, not a runtime trace;\n                                   \
         builtins only when calls, foreign bodies hidden)\n    \
         \x20 --explain FILE:LINE         Why the buffer allocated there went to\n                                   \
         the heap (allocation site, data-stack\n                                   \
         eligibility, backing reason, and the\n                                   \
         source use(s) that caused the reason)\n    \
         \x20 --compare <strategy>        With --explain: also show what this\n                                   \
         strategy (heap|data-stack|data-stack-all)\n                                   \
         would select — a hypothetical, no build\n    \
         \x20 --dep name=dir | --json     Bind a dependency module; JSON output\n    \
         \x20 --dep-edge <dir> <a> <root> Package-scoped binding (as `build`;\n                                   \
         Quarry forwards its build graph this way)\n    \
         \x20 --inspect alias[::name]     One public symbol's signature + span,\n                                   \
         or a module's public API; the module is\n                                   \
         a sibling file, a built-in, or a module\n                                   \
         bound by --dep / --dep-edge (read-only;\n                                   \
         text, or JSON with --json)\n    \
         \x20 --export alias              Deterministic API manifest (JSON,\n                                   \
         fingerprinted) of a module's public API;\n                                   \
         the same modules as --inspect\n    \
         \x20 --context alias [--budget N] Bounded, task-scoped context bundle\n                                   \
         (JSON) for a module; the same modules\n                                   \
         as --inspect\n    \
         \x20 --workspace                 Every loaded module and import binding\n                                   \
         (read-only JSON workspace graph)\n    \
         \x20 --from <id>                 With --inspect/--export/--context:\n                                   \
         resolve the alias in the scope of the\n                                   \
         module with this --workspace id\n    \
         explain <CODE> [--json]        Explain a diagnostic code (e.g. E0001)\n    \
         fmt [--check] <file.cave>...   Re-indent and trim whitespace (never moves\n                                   \
         a token; --check lists files and exits 1)\n    \
         capabilities [--json]          List the agent-facing queries, their\n                                   \
         schema versions, and repair limits\n    \
         search [--symbol n] [--package n] <manifest.json>...\n                                   \
         Offline exact-name search over exported\n                                   \
         API manifests\n    \
         search --build-index <manifest.json>...\n                                   \
         Validate exported manifests and print one\n                                   \
         versioned `api-search-index` artifact to\n                                   \
         stdout (save it with `> index.json`)\n    \
         search --index <index.json> [--symbol n] [--package n]\n                                   \
         Query a saved index (offline; same result\n                                   \
         schema as direct search). For a name that\n                                   \
         begins with `-`, use `--symbol=<name>`\n    \
         search --list-packages <index.json> [--limit n] [--offset n]\n                                   \
         List distinct packages in a saved index.\n    \
         search --index <index.json> --symbol-prefix <p>\n    \
         search --index <index.json> --symbol-contains <text>\n                                   \
         \x20 [--package n] [--kind k] [--limit n] [--offset n]\n                                   \
         Ranked prefix search of a saved index (exact name first).\n                                   \
         Substring search matches case-sensitive literal text anywhere\n                                   \
         in names, ordered by package, name, kind, manifest. Exact\n                                   \
         package and kind filters apply before pagination. Both modes\n                                   \
         default to limit 50, max 200; use nonnegative offsets and\n                                   \
         next_offset to page. Invalid arguments or index: exit 2,\n                                   \
         diagnostic on stderr, empty stdout. Offline: reads only the\n                                   \
         index; no freshness or authenticity claim.\n    \
         repair-preview <report.json> <index> <source.cave>  Preview one repair offline\n    \
         api-diff <before.json> <after.json>  Compare exported callables offline\n    api-diff --structs <before.json> <after.json>\n    \
         verify <manifest.json> <source.cave>\n                                   \
         Offline check that an exported manifest's\n                                   \
         fingerprint matches a local source file:\n                                   \
         match and mismatch both exit 0 with one\n                                   \
         JSON object (recorded + computed +\n                                   \
         `matches`); a bad input exits 2 with\n                                   \
         empty stdout and a stderr diagnostic\n    \
         --version                      Print the compiler version\n    \
         --help                         Print this help\n\n\
         BUILD OPTIONS (`check` and `run` accept them too: `check` uses only\n    \
         --dep and --dep-edge (it validates --experimental-placement), and\n    \
         `run` ignores -o, --emit-c, --emit-ir and --keep-c):\n    \
         -o <path>                      Output path\n    \
         --emit-c                       Emit C source instead of an executable\n    \
         --emit-ir                      Emit textual IR instead of an executable\n    \
         --release                      Optimize the generated code (-O2)\n    \
         --keep-c                       Keep the generated C file next to the output\n    \
         --experimental-placement <s>   Sequence backing: `heap` (default) or\n                                   \
         `data-stack` (experimental; eligible\n                                   \
         local sequences use a frame arena)\n    \
         --dep <name>=<dir>             Bind dependency module `name` under\n                                   \
         `dir` (repeatable; ADR 0017)\n    \
         --link <file|flag>             Extra C link input for the FFI: a\n                                   \
         `.c`/`.o`/`.a` file or a `-l`/`-L`\n                                   \
         flag (repeatable; ADR 0024)\n    \
         --cc <program>                 C compiler for the native build\n                                   \
         (overrides $CC; default `cc`)\n    \
         --copt <arg>                   Extra flag for the C compiler, after the\n                                   \
         base -O (repeatable; e.g. `-O3`,\n                                   \
         `-march=native`, `-flto`)\n    \
         --experimental-structured-loops   Emit a C `while` for a canonical\n                                   \
         single-loop function (opt-in; else `goto`)\n    \
         --no-direct-locals             Use the previous emitter (a named C\n                                   \
         temporary per value); direct-local\n                                   \
         inlining is the default\n    \
         --experimental-direct-locals   Compatibility alias: enable direct-local\n                                   \
         inlining (now the default)\n\n\
         Modules: one file is one module; `use m::item` imports an exported\n    \
         (`pub`) name, `m::item` also works directly. Referenced modules load\n    \
         from the entry's directory, or a `--dep` root.\n\n\
         The native build emits C and compiles it with the C compiler named by\n    \
         `--cc`, else $CC, else `cc`; `--release` adds -O2 and `--copt` appends\n    \
         further flags (the last -O wins).\n",
        env!("CARGO_PKG_VERSION")
    )
}

// ----- shared frontend ---------------------------------------------------

struct Frontend {
    program: Option<cave_ir::Program>,
    /// Spans of generic functions and enums in user sources: their bodies are
    /// checked only when instantiated, so no edit inside one is certified.
    generic_spans: Vec<cave_diagnostics::Span>,
    /// A missing `use std::Option`/`Result` reported once: the diagnostic
    /// carrying its import fix, and the file's other symptoms of it. They
    /// are dropped only when re-checking with the import adds no error (see
    /// `validate_fixes`).
    import_symptoms: Vec<(SymptomKey, Vec<SymptomKey>)>,
    diags: Diagnostics,
    sm: SourceMap,
    /// C source for built-in modules' foreign shims (ADR 0026), appended to the
    /// generated program before compiling. Empty unless such a module is used.
    support_c: String,
    /// Whether the program uses the built-in `http` transport (ADR 0044), which
    /// requires linking `-lcurl`. libcurl is added to the link line only then, so
    /// an ordinary program builds with no libcurl present.
    requires_curl: bool,
    /// Whether the program uses the built-in `sqlite` binding (ADR 0048), which
    /// requires linking `-lsqlite3`. Added to the link line only then, so an
    /// ordinary program builds with no SQLite present.
    requires_sqlite: bool,
    /// Whether the program uses the built-in `tls` binding (ADR 0060), which
    /// requires linking `-lssl -lcrypto`. Added to the link line only then, so an
    /// ordinary (plaintext) program builds with no TLS library present.
    requires_tls: bool,
    /// Whether the program uses the built-in `digest` binding (ADR 0099), which
    /// requires linking `-lcrypto` (OpenSSL libcrypto). Added only then.
    requires_libcrypto: bool,
    /// Every module this load reached, in load order, and every import binding
    /// (ADR 0096): the facts `analyze --workspace` reports.
    workspace: Workspace,
    /// Every constant whose own check succeeded, by qualified name (ADR
    /// 0234): what `analyze --inspect m::NAME` reports.
    consts: Vec<cave_sema::CheckedConst>,
    /// The linker's resolution of each constant use, by span (ADR 0234):
    /// a named array length (ADR 0241) included.
    const_refs: Vec<(cave_diagnostics::Span, String)>,
    /// Every constant declaration after linking: qualified name and `pub`.
    const_decls: Vec<(String, bool)>,
}

/// The modules one load of a program reached and how each alias was bound.
#[derive(Default)]
struct Workspace {
    modules: Vec<LoadedModule>,
    /// `(importer qualifier, alias, target qualifier)`.
    imports: Vec<(String, String, String)>,
}

/// One loaded module: its qualifier (unique in the program), source name, how
/// its importer's alias resolved (`entry`, `built-in`, `scoped-edge`,
/// `global-dep` or `same-package`), its file and its source text.
struct LoadedModule {
    qual: String,
    name: String,
    resolved_by: &'static str,
    file: String,
    src: String,
}

/// Attach one import candidate per unresolved name and source module.
/// The kind of the first real token of `text`, skipping comments and the
/// lexer's automatic terminators.
fn next_token_kind(text: &str) -> Option<cave_syntax::token::TokenKind> {
    let mut lex = cave_diagnostics::Diagnostics::new();
    cave_syntax::lexer::Lexer::new(text, &mut lex)
        .tokenize()
        .into_iter()
        .find(|t| !(t.kind == cave_syntax::token::TokenKind::Semi && t.span.start == t.span.end))
        .map(|t| t.kind)
}

/// The parser's `let mut` -> `var` edit is certain only when the binding may
/// be `var`: a reference binding cannot (E0413), so its edit is withheld.
fn withhold_var_edits_for_references(diags: &mut cave_diagnostics::Diagnostics, sm: &SourceMap) {
    let mut items = std::mem::take(diags).into_vec();
    let names: Vec<u32> = items
        .iter()
        .filter(|d| d.id == cave_diagnostics::codes::VAR_REFERENCE)
        .map(|d| d.primary.start)
        .collect();
    for d in &mut items {
        let Some(fix) = &d.fix else { continue };
        let [edit] = fix.edits.as_slice() else {
            continue;
        };
        if edit.replacement != "var" {
            continue;
        }
        let (base, src) = sm.segment_source(edit.span.end);
        let Some(rest) = src.get((edit.span.end - base) as usize..) else {
            continue;
        };
        let mut lex = cave_diagnostics::Diagnostics::new();
        let name = cave_syntax::lexer::Lexer::with_base(rest, edit.span.end as usize, &mut lex)
            .tokenize()
            .into_iter()
            .find(|t| {
                !(t.kind == cave_syntax::token::TokenKind::Semi && t.span.start == t.span.end)
            });
        if name.is_some_and(|t| names.contains(&t.span.start)) {
            d.fix = None;
        }
    }
    for d in items {
        diags.push(d);
    }
}

/// `}` then `else` on the next line (E0100 with the brace-placement note):
/// when only whitespace lies between the labelled `}` and the `else`, the
/// candidate edit replaces it with one space, giving `} else`. A comment in
/// between gets no edit, since joining the lines would comment out the
/// `else`. Certified like every fix by `validate_fixes` (journey 15).
fn add_else_join_repairs(diags: &mut cave_diagnostics::Diagnostics, sm: &SourceMap) {
    use cave_diagnostics::{codes, Edit, Fix, Span};
    const NOTE_PREFIX: &str = "a line break after `}` ends the statement";
    const LABEL: &str = "this `}` closes the `if` block";
    let mut items = std::mem::take(diags).into_vec();
    for d in &mut items {
        if d.fix.is_some()
            || d.id != codes::UNEXPECTED_TOKEN
            || !d.notes.iter().any(|n| n.starts_with(NOTE_PREFIX))
        {
            continue;
        }
        let Some(brace) = d.labels.iter().find(|l| l.message == LABEL).map(|l| l.span) else {
            continue;
        };
        let (base, src) = sm.segment_source(d.primary.start);
        let (Some(b0), Some(b1), Some(e0)) = (
            (brace.start as usize).checked_sub(base as usize),
            (brace.end as usize).checked_sub(base as usize),
            (d.primary.start as usize).checked_sub(base as usize),
        ) else {
            continue;
        };
        let (Some(b), Some(gap)) = (src.get(b0..b1), src.get(b1..e0)) else {
            continue;
        };
        if b != "}" || gap.is_empty() || !gap.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n'))
        {
            continue;
        }
        d.fix = Some(Fix {
            rationale: "join the `else` to the line of the `}` that closes the `if` block"
                .to_string(),
            edits: vec![Edit {
                span: Span::new(brace.end, d.primary.start),
                replacement: " ".to_string(),
            }],
        });
    }
    for d in items {
        diags.push(d);
    }
}

/// A string literal passed where `&str` is expected (`f("abc")`, E0300) or
/// borrowed directly (`f(&"abc")`, E0315) gets a candidate edit (ADR 0146):
/// insert `let <name> = "abc"` at the start of the literal's line, with its
/// indentation, and pass `&<name>`. `<name>` (`text`, `text2`, …) occurs
/// nowhere in the file. The candidate is certified like every fix, by
/// re-checking the edited program (`validate_fixes`): a `let` is legal only as
/// a statement, so an insertion that still checks clean sits at a statement
/// boundary of a block enclosing the use, and binding a literal there instead
/// of building it in place has no observable effect.
fn add_string_literal_binding_repairs(diags: &mut cave_diagnostics::Diagnostics, sm: &SourceMap) {
    use cave_diagnostics::{codes, Edit, Fix, Span};
    const NOTE_PREFIX: &str = "a string literal is an owning `str` value, not a reference";
    // `f(&"abc")` where `f` takes `&str`: the literal is accepted bare (ADR
    // 0189), so the edit deletes the `&` (journey 12).
    const ARG_NOTE_PREFIX: &str = "a string literal is passed to a `&str` parameter as it is";
    let mut items = std::mem::take(diags).into_vec();
    let mut taken: Vec<String> = Vec::new();
    for d in &mut items {
        let drop_amp =
            d.id == codes::NOT_A_PLACE && d.notes.iter().any(|n| n.starts_with(ARG_NOTE_PREFIX));
        if d.fix.is_some()
            || !(d.id == codes::TYPE_MISMATCH || d.id == codes::NOT_A_PLACE)
            || !(drop_amp || d.notes.iter().any(|n| n.starts_with(NOTE_PREFIX)))
        {
            continue;
        }
        let (base, src) = sm.segment_source(d.primary.start);
        let (Some(start), Some(end)) = (
            (d.primary.start as usize).checked_sub(base as usize),
            (d.primary.end as usize).checked_sub(base as usize),
        ) else {
            continue;
        };
        let Some(lit) = src.get(start..end) else {
            continue;
        };
        // Exactly one string-literal token.
        let mut lex = cave_diagnostics::Diagnostics::new();
        let toks: Vec<_> = cave_syntax::lexer::Lexer::new(lit, &mut lex)
            .tokenize()
            .into_iter()
            .filter(|t| {
                !(t.kind == cave_syntax::token::TokenKind::Semi && t.span.start == t.span.end)
                    && t.kind != cave_syntax::token::TokenKind::Eof
            })
            .collect();
        if lex.has_errors()
            || toks.len() != 1
            || !matches!(toks[0].kind, cave_syntax::token::TokenKind::Str(_))
            || toks[0].span.start != 0
            || toks[0].span.end as usize != lit.len()
        {
            continue;
        }
        // `&"abc"` (E0315): replace the `&` too.
        let before = &src[..start];
        let trimmed = before.trim_end_matches([' ', '\t']);
        let from = if d.id == codes::NOT_A_PLACE {
            match trimmed.strip_suffix('&') {
                Some(rest) if !rest.ends_with('&') => rest.len(),
                _ => continue,
            }
        } else {
            start
        };
        if drop_amp {
            // Only blanks lie between the `&` and the literal (checked
            // above), so deleting them leaves the literal as the argument.
            let at = |o: usize| base + o as u32;
            d.fix = Some(Fix {
                rationale: "delete the `&`: a string literal is passed to a `&str` parameter \
                            as it is"
                    .to_string(),
                edits: vec![Edit {
                    span: Span::new(at(from), at(start)),
                    replacement: String::new(),
                }],
            });
            continue;
        }
        let line_start = src[..from].rfind('\n').map_or(0, |i| i + 1);
        let indent: String = src[line_start..]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let name = (1..)
            .map(|k| {
                if k == 1 {
                    "text".to_string()
                } else {
                    format!("text{k}")
                }
            })
            .find(|n| !src.contains(n.as_str()) && !taken.contains(n))
            .expect("an unused name");
        // The edit must change nothing but the intended tokens: the edited
        // source must lex to the original tokens with `let <name> = <lit>` and
        // a statement end inserted before the line's first token, and the
        // literal (or `&` and the literal) replaced by `&<name>`. A line start
        // inside a block comment would change the lexical context of the
        // inserted text; such an edit is withheld (review of 47b1726).
        // The inserted line ends like the line it precedes (CRLF or LF).
        let eol = match src[line_start..].find('\n') {
            Some(i) if src[line_start..line_start + i].ends_with('\r') => "\r\n",
            _ => "\n",
        };
        let insert = format!("{indent}let {name} = {lit}{eol}");
        let replace = format!("&{name}");
        let mut edited = src.to_string();
        edited.replace_range(from..end, &replace);
        edited.insert_str(line_start, &insert);
        if !literal_edit_is_token_exact(src, &edited, line_start, from, end, &name, &toks[0].kind) {
            continue;
        }
        taken.push(name.clone());
        let at = |o: usize| base + o as u32;
        d.fix = Some(Fix {
            rationale: format!(
                "bind the string literal to `{name}` on the line before, then pass `&{name}`"
            ),
            edits: vec![
                Edit {
                    span: Span::new(at(line_start), at(line_start)),
                    replacement: insert,
                },
                Edit {
                    span: Span::new(at(from), at(end)),
                    replacement: replace,
                },
            ],
        });
    }
    for d in items {
        diags.push(d);
    }
}

/// Whether `edited` lexes to exactly the tokens of `src` with
/// `let <name> = <lit>` and a statement end inserted before the first token
/// at or after `line_start`, and the tokens in `from..end` (the literal, or `&`
/// and the literal) replaced by `&` `<name>` (ADR 0146).
fn literal_edit_is_token_exact(
    src: &str,
    edited: &str,
    line_start: usize,
    from: usize,
    end: usize,
    name: &str,
    lit: &cave_syntax::token::TokenKind,
) -> bool {
    use cave_syntax::token::TokenKind as K;
    let lex = |text: &str| {
        let mut d = cave_diagnostics::Diagnostics::new();
        let toks = cave_syntax::lexer::Lexer::new(text, &mut d).tokenize();
        (!d.has_errors()).then_some(toks)
    };
    let (Some(before), Some(after)) = (lex(src), lex(edited)) else {
        return false;
    };
    let mut expected: Vec<K> = Vec::with_capacity(before.len() + 7);
    let mut inserted = false;
    for t in &before {
        let (s, e) = (t.span.start as usize, t.span.end as usize);
        if s < line_start && e > line_start {
            return false; // a token straddles the line start
        }
        if !inserted && s >= line_start && !(t.kind == K::Semi && s == e) {
            expected.extend([
                K::Let,
                K::Ident(name.to_string()),
                K::Eq,
                lit.clone(),
                K::Semi,
            ]);
            inserted = true;
        }
        if s >= from && e <= end && s < e {
            if s == from {
                expected.extend([K::Amp, K::Ident(name.to_string())]);
            }
            continue;
        }
        if s < end && e > from {
            return false; // partly inside the replaced range
        }
        expected.push(t.kind.clone());
    }
    let got: Vec<K> = after.into_iter().map(|t| t.kind).collect();
    inserted && got == expected
}

/// A diagnostic's identity across passes: code, primary span, message.
type SymptomKey = (String, cave_diagnostics::Span, String);

fn symptom_key(d: &cave_diagnostics::Diagnostic) -> SymptomKey {
    (d.id.0.to_string(), d.primary, d.message.clone())
}

fn add_missing_std_import_repairs(
    diags: &mut cave_diagnostics::Diagnostics,
    sm: &SourceMap,
    scopes: &[(u32, [bool; 2])],
) -> Vec<(SymptomKey, Vec<SymptomKey>)> {
    use cave_diagnostics::{codes, Edit, Fix, Span};
    let mut items = std::mem::take(diags).into_vec();
    let mut groups = Vec::new();
    for &(base, allowed) in scopes {
        for (index, name) in ["Option", "Result"].iter().enumerate() {
            if !allowed[index] {
                continue;
            }
            let candidate = items
                .iter()
                .enumerate()
                .filter(|(_, d)| {
                    if sm.segment_source(d.primary.start).0 != base {
                        return false;
                    }
                    let (_, src) = sm.segment_source(d.primary.start);
                    let start = (d.primary.start - base) as usize;
                    let generic = d.id == codes::TYPE_ARG_COUNT
                        && d.message
                            == format!("type `{name}` is not generic and takes no type arguments")
                        && src.get(start..).is_some_and(|s| {
                            s.strip_prefix(name)
                                .is_some_and(|rest| rest.trim_start().starts_with('<'))
                        });
                    let unknown_type = d.id == codes::UNKNOWN_TYPE
                        && d.message == format!("unknown type `{name}`")
                        && src.get(start..).is_some_and(|s| {
                            // The whole bare name: not `OptionX`, not `Option::T`.
                            s.strip_prefix(name).is_some_and(|rest| {
                                !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_')
                                    && next_token_kind(rest)
                                        != Some(cave_syntax::token::TokenKind::ColonColon)
                            })
                        });
                    let unknown_enum = d.id == codes::UNKNOWN_TYPE
                        && d.message == format!("unknown enum `{name}`");
                    // `std::Option` has `Some`/`None`, `std::Result` has `Ok`/`Err`:
                    // an import cannot repair `Option::DefinitelyMissing`.
                    let variants: &[&str] = if index == 0 {
                        &["Some", "None"]
                    } else {
                        &["Ok", "Err"]
                    };
                    let std_variant = |item: &str| variants.contains(&item);
                    let path = d.id == codes::UNKNOWN_MODULE
                        && d.message.ends_with(&format!("(unknown enum `{name}`)"))
                        && d.message
                            .strip_prefix(&format!("`{name}::"))
                            .and_then(|rest| rest.split('`').next())
                            .is_some_and(std_variant);
                    let missing_module = d.id == codes::UNKNOWN_MODULE
                        && d.message == format!("module `{name}` is not available")
                        && src
                            .get(..start)
                            .is_some_and(|s| s.ends_with(&format!("{name}::")))
                        && src.get(start..).is_some_and(|s| {
                            let item: String = s
                                .chars()
                                .take_while(|c| c.is_alphanumeric() || *c == '_')
                                .collect();
                            // `Option::Some { … }` (comments allowed before the
                            // brace) is a struct literal: no import makes it valid.
                            std_variant(&item)
                                && next_token_kind(&s[item.len()..])
                                    != Some(cave_syntax::token::TokenKind::LBrace)
                        });
                    generic || unknown_type || unknown_enum || path || missing_module
                })
                .map(|(i, d)| (i, (d.primary.start, d.primary.end)))
                .collect::<Vec<_>>();
            // The first carries the note and fix; the others are recorded as
            // the same mistake (a Sonnet evaluation, 2026-12-14: one
            // `use std::Option` missing from a module gave E0311 and five
            // E0601), to be dropped if the import alone removes them.
            let first = candidate.iter().min_by_key(|(_, at)| *at).map(|&(i, _)| i);
            if let Some(f) = first {
                let others: Vec<SymptomKey> = candidate
                    .iter()
                    .filter(|&&(i, _)| i != f)
                    .map(|&(i, _)| symptom_key(&items[i]))
                    .collect();
                if !others.is_empty() {
                    groups.push((f, others));
                }
            }
            let candidate = first;
            if let Some(i) = candidate {
                items[i]
                    .notes
                    .push(format!("bring it into scope with use std::{name}"));
                items[i].fix = Some(Fix {
                    rationale: format!("bring it into scope with use std::{name}"),
                    edits: vec![Edit {
                        span: Span::point(base),
                        replacement: format!("use std::{name}\n"),
                    }],
                });
            }
        }
    }
    // Keys after the fixes are attached (the fix is not part of the key).
    let groups = groups
        .into_iter()
        .map(|(f, others)| (symptom_key(&items[f]), others))
        .collect();
    for item in items {
        diags.push(item);
    }
    groups
}

/// Run the front end. A program that trips a foreign-syntax rule (`elif`,
/// `for … in`, `and`/`or`/`not`, method or macro calls, `++`, `:=`, `let mut`)
/// is checked again under the documented grammar, where those tokens can be
/// valid juxtaposed statements. If that check is error-free, the program was
/// valid before the rules existed and keeps its documented meaning; otherwise
/// the clearer foreign-syntax diagnostics are reported. A grammar ADR decides
/// which of these forms should eventually be rejected.
/// Load, parse (once, under the documented grammar), link and check a
/// program, then refine foreign-syntax diagnostics (ADR 0094).
fn frontend(
    path: &Path,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
) -> Result<Frontend, String> {
    let mut fe = frontend_with(path, deps, dep_edges, None)?;
    validate_fixes(&mut fe, path, deps, dep_edges);
    Ok(fe)
}

/// Keeps a machine-applicable fix only when it is certain (ADR 0086). The
/// compiler's later passes (borrow and initialization checks, generic
/// instantiation) run only on a program free of earlier errors, so a re-check
/// certifies an edit only when the edited program checks with **no errors at
/// all**: either that edit alone repairs the program, or all the offered
/// edits together do and each one alone removes its own diagnostic without
/// adding an error. Edits inside a generic function or enum, or repairing a
/// diagnostic there, are withheld (an uninstantiated body is not checked), as
/// are edits spanning files, outside
/// user sources, or beyond the validation budget.
fn validate_fixes(
    fe: &mut Frontend,
    path: &Path,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
) {
    const BUDGET: usize = 64;
    let key = |d: &cave_diagnostics::Diagnostic| (d.id.0.to_string(), d.message.clone());
    let errors: Vec<_> = fe
        .diags
        .iter()
        .filter(|d| d.severity == cave_diagnostics::Severity::Error)
        .map(key)
        .collect();
    let mut items = std::mem::take(&mut fe.diags).into_vec();
    // A file that is not UTF-8 (E0007) stopped loading: the source map holds
    // only its valid prefix, so a re-check would check a program that does not
    // exist. No fix is certified then (ADR 0159, review of 981359b).
    if items
        .iter()
        .any(|d| d.id == cave_diagnostics::codes::SOURCE_INVALID_UTF8)
    {
        for mut d in items {
            d.fix = None;
            fe.diags.push(d);
        }
        return;
    }
    let mut validated = 0usize;
    // `Some(true)`: certain alone; `Some(false)`: harmless alone, but other
    // errors remain; `None`: withheld.
    let mut verdicts: Vec<Option<bool>> = Vec::with_capacity(items.len());
    for d in &items {
        let verdict = match &d.fix {
            Some(fix)
                if validated < BUDGET
                    && !fix
                        .edits
                        .iter()
                        .map(|e| e.span)
                        .chain([d.primary])
                        .any(|span| {
                            fe.generic_spans
                                .iter()
                                .any(|g| g.start <= span.start && span.end <= g.end)
                        }) =>
            {
                validated += 1;
                recheck(&fix.edits, Some(d.primary), &fe.sm, path, deps, dep_edges).and_then(
                    |after| {
                        let mut allowed: Vec<_> = errors.clone();
                        let i = allowed.iter().position(|e| *e == key(d))?;
                        allowed.remove(i);
                        for e in &after {
                            let i = allowed.iter().position(|a| a == e)?;
                            allowed.remove(i);
                        }
                        Some(after.is_empty())
                    },
                )
            }
            _ => None,
        };
        verdicts.push(verdict);
    }
    // A missing std import's other symptoms in the file: dropped when the
    // import's re-check added no error (verdict `Some`: every error after
    // it was already reported), so the import explains them all and no
    // real error waits behind it (review of da7334e).
    let mut drop: Vec<SymptomKey> = Vec::new();
    for (fixed, others) in &fe.import_symptoms {
        let explained = items
            .iter()
            .zip(&verdicts)
            .any(|(d, v)| v.is_some() && symptom_key(d) == *fixed);
        if explained {
            // Never the carrier itself (an identical duplicate of it would
            // otherwise remove the one with the note and fix).
            drop.extend(others.iter().filter(|k| *k != fixed).cloned());
        }
    }
    if !drop.is_empty() {
        let mut kept_items = Vec::with_capacity(items.len());
        let mut kept_verdicts = Vec::with_capacity(items.len());
        for (d, v) in items.into_iter().zip(verdicts) {
            if let Some(i) = drop.iter().position(|k| *k == symptom_key(&d)) {
                drop.remove(i);
            } else {
                kept_items.push(d);
                kept_verdicts.push(v);
            }
        }
        items = kept_items;
        verdicts = kept_verdicts;
    }
    // The edits of the chosen fixes in report order, identical edits once.
    let union_of = |chosen: &[usize]| {
        let mut union: Vec<cave_diagnostics::Edit> = Vec::new();
        for &i in chosen {
            for e in &items[i].fix.as_ref().unwrap().edits {
                if !union
                    .iter()
                    .any(|u| u.span == e.span && u.replacement == e.replacement)
                {
                    union.push(e.clone());
                }
            }
        }
        union
    };
    let alone: Vec<bool> = verdicts.iter().map(|v| *v == Some(true)).collect();
    if verdicts.contains(&Some(false)) {
        let chosen: Vec<usize> = (0..items.len())
            .filter(|&i| verdicts[i].is_some())
            .collect();
        let edits = union_of(&chosen);
        let together = recheck(&edits, None, &fe.sm, path, deps, dep_edges)
            .is_some_and(|after| after.is_empty());
        for v in &mut verdicts {
            if *v == Some(false) {
                *v = together.then_some(true);
            }
        }
    }
    // Every fix offered in one report is certified *together* (review of
    // 47b1726): an agent may apply them all in one pass. Identical edits from
    // different fixes (two E0202 on one `let`) count once. Two different
    // replacements of one non-empty range conflict. The union is applied in
    // the documented order (start, end, report position, all descending), the
    // same order an agent uses, so a set that re-checks clean is exactly what
    // a single pass produces. A conflicting set, or one that does not
    // re-check clean as a whole, is cut down to its first fix that is certain
    // alone, or to nothing.
    let offered: Vec<usize> = (0..items.len())
        .filter(|&i| verdicts[i] == Some(true))
        .collect();
    if offered.len() > 1 {
        // Overlapping edits make `recheck` refuse the set.
        let union = union_of(&offered);
        let together = recheck(&union, None, &fe.sm, path, deps, dep_edges)
            .is_some_and(|after| after.is_empty());
        if !together {
            let keep = offered.iter().copied().find(|&i| alone[i]);
            for &i in &offered {
                if Some(i) != keep {
                    verdicts[i] = None;
                }
            }
        }
    }
    for (d, v) in items.iter_mut().zip(&verdicts) {
        if *v != Some(true) {
            d.fix = None;
        }
    }
    for d in items {
        fe.diags.push(d);
    }
}

/// The errors (code and message) of the program with `edits` applied to the
/// snapshot already checked, or `None` when the edits cannot be applied or
/// when an edit (or the `target` diagnostic) falls inside a generic function
/// or enum of the *edited* program: a declaration the original could not parse
/// (`fn g<T>() { …` missing its `}`) becomes generic only once repaired.
fn recheck(
    edits: &[cave_diagnostics::Edit],
    target: Option<cave_diagnostics::Span>,
    sm: &SourceMap,
    path: &Path,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
) -> Option<Vec<(String, String)>> {
    // Every file is read from the snapshot already checked (ADR 0094: one
    // source snapshot; `/dev/stdin` cannot be read twice), with the edits
    // applied from the end so earlier offsets stay valid.
    let mut files: Vec<(String, u32, String)> = sm
        .named_files()
        .map(|(n, b, text)| (n.to_string(), b, text.to_string()))
        .collect();
    // The documented order (INTERFACE.md): start descending, then end
    // descending, then report position descending. Two insertions at one
    // position therefore leave the earlier one's text first.
    let mut sorted: Vec<_> = edits.iter().enumerate().collect();
    sorted.sort_by_key(|(i, e)| std::cmp::Reverse((e.span.start, e.span.end, *i)));
    let sorted = sorted.into_iter().map(|(_, e)| e);
    let mut last_start = u32::MAX;
    for e in sorted {
        if e.span.end < e.span.start || e.span.end > last_start {
            return None; // malformed or overlapping
        }
        last_start = e.span.start;
        let (base, src) = sm.segment_source(e.span.start);
        if e.span.end as usize > base as usize + src.len() {
            return None; // spans files
        }
        let file = files.iter_mut().find(|f| f.1 == base)?;
        let (start, end) = ((e.span.start - base) as usize, (e.span.end - base) as usize);
        file.2.get(start..end)?;
        file.2.replace_range(start..end, &e.replacement);
    }
    let sources: Vec<(String, String)> = files.into_iter().map(|(n, _, t)| (n, t)).collect();
    let after = recheck_run(path, deps, dep_edges, &sources)?;
    // Map an original offset into the edited program: every edit wholly before
    // it shifts it by the edit's change in length. Bases of later files shift
    // with the files before them, so the check uses file-local positions.
    let shifted = |offset: u32| -> Option<(String, u32)> {
        let (base, _) = sm.segment_source(offset);
        let name = sm.named_files().find(|f| f.1 == base)?.0.to_string();
        let mut local = i64::from(offset - base);
        for e in edits {
            if sm.segment_source(e.span.start).0 == base && e.span.end <= offset {
                local += e.replacement.len() as i64 - i64::from(e.span.end - e.span.start);
            }
        }
        Some((name, u32::try_from(local).ok()?))
    };
    let in_generic = |offset: u32| {
        shifted(offset).map_or(true, |(name, local)| {
            after
                .generics
                .iter()
                .any(|(n, start, end)| *n == name && *start <= local && local <= *end)
        })
    };
    if edits
        .iter()
        .map(|e| e.span.start)
        .chain(target.map(|t| t.start))
        .any(in_generic)
    {
        return None;
    }
    Some(after.errors)
}

/// What a re-check reports: the edited program's errors (code, message) and
/// its generic functions and enums as (file name, local start, local end).
struct Rechecked {
    errors: Vec<(String, String)>,
    generics: Vec<(String, u32, u32)>,
}

fn rechecked(fe: &Frontend) -> Rechecked {
    let errors = fe
        .diags
        .iter()
        .filter(|d| d.severity == cave_diagnostics::Severity::Error)
        .map(|d| (d.id.0.to_string(), d.message.clone()))
        .collect();
    let generics = fe
        .generic_spans
        .iter()
        .filter_map(|g| {
            let (base, _) = fe.sm.segment_source(g.start);
            let name = fe.sm.named_files().find(|f| f.1 == base)?.0.to_string();
            Some((name, g.start - base, g.end - base))
        })
        .collect();
    Rechecked { errors, generics }
}

/// Unit tests run in-process: the test binary is not `cave`.
#[cfg(test)]
fn recheck_run(
    path: &Path,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
    sources: &[(String, String)],
) -> Option<Rechecked> {
    frontend_with(path, deps, dep_edges, Some(sources))
        .ok()
        .map(|fe| rechecked(&fe))
}

/// Runs the re-check in a child `cave` process (see [`RECHECK_COMMAND`]). Any
/// failure — the child cannot start, crashes, or reports malformed output —
/// means the edit is not certified.
#[cfg(not(test))]
fn recheck_run(
    path: &Path,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
    sources: &[(String, String)],
) -> Option<Rechecked> {
    use std::io::Write;
    let mut input = Vec::new();
    put_os(&mut input, path.as_os_str());
    put(&mut input, deps.len().to_string().as_bytes());
    for (name, dir) in deps {
        put(&mut input, name.as_bytes());
        put_os(&mut input, dir.as_os_str());
    }
    put(&mut input, dep_edges.len().to_string().as_bytes());
    for (from, alias, to) in dep_edges {
        put_os(&mut input, from.as_os_str());
        put(&mut input, alias.as_bytes());
        put_os(&mut input, to.as_os_str());
    }
    put(&mut input, sources.len().to_string().as_bytes());
    for (name, text) in sources {
        put(&mut input, name.as_bytes());
        put(&mut input, text.as_bytes());
    }
    let mut child = std::process::Command::new(std::env::current_exe().ok()?)
        .arg(RECHECK_COMMAND)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    // The child reads all of its input before writing anything, so writing
    // the input, closing it, then reading the output cannot deadlock. No
    // helper thread: creating one can fail under a process limit.
    let written = child
        .stdin
        .take()
        .map(|mut stdin| stdin.write_all(&input).is_ok());
    if written != Some(true) {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    let mut r = Fields::new(&output.stdout);
    let mut errors = Vec::new();
    for _ in 0..r.count()? {
        errors.push((r.text()?, r.text()?));
    }
    let mut generics = Vec::new();
    for _ in 0..r.count()? {
        generics.push((r.text()?, r.count()? as u32, r.count()? as u32));
    }
    r.done().then_some(Rechecked { errors, generics })
}

/// The child side of [`recheck_run`].
fn recheck_child() -> ExitCode {
    use std::io::{Read, Write};
    let mut input = Vec::new();
    if std::io::stdin().read_to_end(&mut input).is_err() {
        return ExitCode::from(2);
    }
    let parsed = (|| {
        let mut r = Fields::new(&input);
        let path = r.path()?;
        let mut deps = Vec::new();
        for _ in 0..r.count()? {
            deps.push((r.text()?, r.path()?));
        }
        let mut dep_edges = Vec::new();
        for _ in 0..r.count()? {
            dep_edges.push((r.path()?, r.text()?, r.path()?));
        }
        let mut sources = Vec::new();
        for _ in 0..r.count()? {
            sources.push((r.text()?, r.text()?));
        }
        r.done().then_some((path, deps, dep_edges, sources))
    })();
    let Some((path, deps, dep_edges, sources)) = parsed else {
        return ExitCode::from(2);
    };
    let Ok(fe) = frontend_with(&path, &deps, &dep_edges, Some(&sources)) else {
        return ExitCode::from(1);
    };
    let result = rechecked(&fe);
    let mut out = Vec::new();
    put(&mut out, result.errors.len().to_string().as_bytes());
    for (code, message) in &result.errors {
        put(&mut out, code.as_bytes());
        put(&mut out, message.as_bytes());
    }
    put(&mut out, result.generics.len().to_string().as_bytes());
    for (name, start, end) in &result.generics {
        put(&mut out, name.as_bytes());
        put(&mut out, start.to_string().as_bytes());
        put(&mut out, end.to_string().as_bytes());
    }
    if std::io::stdout().write_all(&out).is_err() {
        return ExitCode::from(2);
    }
    ExitCode::SUCCESS
}

/// A length-prefixed field: `<decimal length>:<bytes>`.
fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(bytes.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(bytes);
}

#[cfg_attr(test, allow(dead_code))]
fn put_os(out: &mut Vec<u8>, s: &std::ffi::OsStr) {
    use std::os::unix::ffi::OsStrExt;
    put(out, s.as_bytes());
}

/// Reads the fields written by [`put`].
struct Fields<'a> {
    rest: &'a [u8],
}

impl<'a> Fields<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Fields { rest: bytes }
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let colon = self.rest.iter().position(|&b| b == b':')?;
        let len: usize = std::str::from_utf8(&self.rest[..colon])
            .ok()?
            .parse()
            .ok()?;
        let field = self.rest.get(colon + 1..colon + 1 + len)?;
        self.rest = &self.rest[colon + 1 + len..];
        Some(field)
    }

    fn text(&mut self) -> Option<String> {
        String::from_utf8(self.bytes()?.to_vec()).ok()
    }

    fn count(&mut self) -> Option<usize> {
        self.text()?.parse().ok()
    }

    fn path(&mut self) -> Option<PathBuf> {
        use std::os::unix::ffi::OsStrExt;
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(self.bytes()?)))
    }

    fn done(&self) -> bool {
        self.rest.is_empty()
    }
}

/// The frontend over the files on disk, with each of `sources` (a file name as
/// the source map records it, and its text) read in place of that file.
fn frontend_with(
    path: &Path,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
    sources: Option<&[(String, String)]>,
) -> Result<Frontend, String> {
    // A file that is not UTF-8 is an error in the code, not an unreadable file
    // (E0007, ADR 0159): `Ok(Err((prefix, offset, byte)))` carries its valid
    // prefix, the offset of the first invalid byte, and that byte.
    type Invalid = (String, usize, u8);
    let read = |file: &Path| -> std::io::Result<Result<String, Invalid>> {
        let name = file.display().to_string();
        match sources.and_then(|s| s.iter().find(|(n, _)| *n == name)) {
            Some((_, text)) => Ok(Ok(text.clone())),
            None => match String::from_utf8(std::fs::read(file)?) {
                Ok(text) => Ok(Ok(text)),
                Err(e) => {
                    let at = e.utf8_error().valid_up_to();
                    let mut bytes = e.into_bytes();
                    let byte = bytes[at];
                    bytes.truncate(at);
                    Ok(Err((
                        String::from_utf8(bytes).unwrap_or_default(),
                        at,
                        byte,
                    )))
                }
            },
        }
    };
    // The E0007 diagnostic for a file whose first invalid byte is at `at`; the
    // span is empty, at that byte, in the file's valid prefix.
    let invalid_utf8 = |base: usize, at: usize, byte: u8| {
        cave_diagnostics::Diagnostic::error(
            cave_diagnostics::codes::SOURCE_INVALID_UTF8,
            cave_diagnostics::Span::new((base + at) as u32, (base + at) as u32),
            format!("source file is not valid UTF-8: byte 0x{byte:02X} at offset {at}"),
        )
        .with_note("Cave source must be UTF-8; re-save the file as UTF-8")
    };
    use std::collections::{HashMap, HashSet};
    let parse_module = cave_syntax::parse_with_base;
    let mut diags = Diagnostics::new();
    // The entry's source root is its directory. A bare filename (`main.cave`)
    // has an EMPTY parent, which is the current directory: map it to `.` so the
    // canonical identity (ADR 0034) and scoped-edge key (ADR 0032) of the entry
    // directory match those of `./main.cave` and an absolute spelling. (An empty
    // path cannot be canonicalized, so it would otherwise register no entry
    // identity, miss `--dep-edge .` bindings, and fail to resolve even a sibling
    // module with E0600.) `path` itself is kept as given for source reporting.
    let source_root = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };

    // Package-scoped bindings (ADR 0032): resolve a referenced module *in the
    // directory of the module that imported it*. `edge_map[(importer dir, alias)]
    // = dependency root`. A directory is keyed by its string form.
    let dir_key = |p: &Path| p.to_string_lossy().into_owned();
    // Scoped-edge keys use the importer's CANONICAL directory (symlinks and `..`
    // resolved) — the same identity the loader uses for module identity (ADR
    // 0034). A build tool that de-duplicates a shared package's outgoing edges by
    // canonical root (as Quarry does) emits each edge's `from` via whichever path
    // first reached that package — e.g. a symlink on one branch of a diamond —
    // while the compiler loads the package via a different importer's path. A
    // textual key would then miss the edge; canonicalizing both the key and the
    // lookup makes scoped resolution independent of the path spelling.
    let edge_key = |p: &Path| {
        std::fs::canonicalize(p)
            .map(|c| dir_key(&c))
            .unwrap_or_else(|_| dir_key(p))
    };
    let mut edge_map: HashMap<(String, String), PathBuf> = HashMap::new();
    for (from, alias, to) in dep_edges {
        edge_map.insert((edge_key(from), alias.clone()), to.clone());
    }
    let scoped = !dep_edges.is_empty();

    let entry_src =
        match read(path).map_err(|e| format!("cannot read `{}`: {e}", path.display()))? {
            Ok(text) => text,
            Err((prefix, at, byte)) => {
                let mut diags = Diagnostics::new();
                diags.push(invalid_utf8(0, at, byte));
                return Ok(Frontend {
                    program: None,
                    generic_spans: Vec::new(),
                    import_symptoms: Vec::new(),
                    diags,
                    sm: SourceMap::new(path.display().to_string(), prefix),
                    support_c: String::new(),
                    requires_curl: false,
                    requires_sqlite: false,
                    requires_tls: false,
                    requires_libcrypto: false,
                    workspace: Workspace::default(),
                    consts: Vec::new(),
                    const_refs: Vec::new(),
                    const_decls: Vec::new(),
                });
            }
        };
    let entry_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("main")
        .to_string();

    // Package-scoped module identity (ADR 0034): a module's identity is its
    // canonical (symlink-resolved) package ROOT plus its name, NOT the alias an
    // importer uses (and not the source file; see below). Each distinct identity
    // gets one *qualifier* — the source name when free, disambiguated otherwise —
    // used for loader dedup, nominal types, and generated symbols. The
    // `import_map[(importer qualifier, alias)] = target
    // qualifier` records how each importer's alias resolves, so the same package
    // reached under different aliases (or a symlink) is one module, and two
    // packages with a same-named module stay distinct.
    //
    // Identity is the module's canonical PACKAGE ROOT (its directory, symlinks
    // resolved) plus the module's name within it — NOT the canonical source
    // *file*. Two distinct package roots that symlink to the same source file
    // must stay distinct modules: each resolves its own siblings and dependency
    // bindings, so merging them by file would apply one package's bindings to
    // the other. (A symlinked package *directory* still resolves to one root, so
    // the diamond's shared leaf remains one module and one nominal type.)
    let canon = |p: &Path| std::fs::canonicalize(p).ok().map(|c| dir_key(&c));
    // (canonical package root, module name) -> qualifier.
    let mut canon_to_qual: HashMap<(String, String), String> = HashMap::new();
    let mut used_quals: HashSet<String> = HashSet::new();
    let mut import_map: HashMap<(String, String), String> = HashMap::new();
    let disambiguate = |alias: &str, used: &mut HashSet<String>| -> String {
        if used.insert(alias.to_string()) {
            return alias.to_string();
        }
        let mut n = 2;
        loop {
            let cand = format!("{alias}__{n}");
            if used.insert(cand.clone()) {
                return cand;
            }
            n += 1;
        }
    };

    // Load modules breadth-first, concatenating sources into one offset space.
    let mut modules: Vec<cave_syntax::ast::Module> = Vec::new();
    let mut module_bases = vec![0u32];
    // Each module's source directory (None for a built-in), parallel to
    // `modules`: an alias bound there by `--dep-edge` is a real module.
    let mut module_dirs: Vec<Option<PathBuf>> = vec![Some(source_root.clone())];
    // C support source for any built-in module with a foreign shim (ADR 0026).
    let mut support_c = String::new();
    let mut requires_curl = false;
    let mut requires_sqlite = false;
    let mut requires_tls = false;
    let mut requires_libcrypto = false;
    let mut uses_net = false;
    let mut sm = SourceMap::new(path.display().to_string(), entry_src.clone());
    let mut next_base: usize = entry_src.len() + 1;
    // Quals of modules already parsed (so each distinct package module parses
    // once); and (importer qual, alias) edges already processed (to terminate on
    // cycles while still recording every import binding).
    let mut parsed: HashSet<String> = HashSet::new();
    let mut visited_edges: HashSet<(String, String)> = HashSet::new();

    // Classify each edge from its importer before deduplication. The first use
    // supplies the diagnostic span even when the alias is referenced repeatedly.
    let edges = |ast: &cave_syntax::ast::Module, qual: &str, dir: &Path| {
        let mut aliases = cave_sema::referenced_modules(ast);
        // A module naming `File` needs `fs` for the handle's destructor
        // (`cave_fs_close` and its shim), even with no `fs::` call. `fs`
        // itself names `File`, so it gets no edge to itself (ADR 0135).
        if cave_sema::mentions_file_type(ast)
            && qual != cave_sema::FS_MODULE
            && !aliases.iter().any(|a| a == cave_sema::FS_MODULE)
        {
            aliases.push(cave_sema::FS_MODULE.to_string());
        }
        aliases
            .into_iter()
            .map(|alias| {
                let span = ast.uses.iter().find(|u| u.module == alias).map(|u| u.span);
                (alias, qual.to_string(), dir.to_path_buf(), span)
            })
            .collect::<Vec<_>>()
    };

    // Embedded modules keep their canonical qualifier even when the entry has
    // the same source name. Its package identity remains unchanged.
    if builtin_module_source(&entry_name).is_some() {
        used_quals.insert(entry_name.clone());
    }
    let entry_qual = disambiguate(&entry_name, &mut used_quals);
    if entry_qual != entry_name {
        // Let the entry's own `name::item` references keep resolving to itself.
        import_map.insert(
            (entry_qual.clone(), cave_sema::SELF_ALIAS.to_string()),
            entry_name.clone(),
        );
    }
    parsed.insert(entry_qual.clone());
    if let Some(dir) = canon(&source_root) {
        canon_to_qual.insert((dir, entry_name.clone()), entry_qual.clone());
    }
    let mut workspace = Workspace::default();
    workspace.modules.push(LoadedModule {
        qual: entry_qual.clone(),
        name: entry_name.clone(),
        resolved_by: "entry",
        file: path.display().to_string(),
        src: entry_src.clone(),
    });
    let mut entry_ast = parse_module(&entry_src, 0, &mut diags);
    entry_ast.name = entry_qual.clone();
    // Each worklist entry also carries the importer's explicit-use span, if any.
    let mut queue = edges(&entry_ast, &entry_qual, &source_root);
    // An entry named like an embedded module whose every `name::item`
    // reference names one of its own declarations (and that has no `use name`)
    // refers only to itself: do not load the embedded module, or its native
    // library requirements, for those references.
    let typed = cave_sema::non_variant_references(&entry_ast);
    let self_only = entry_qual != entry_name && {
        let declared = |item: &str| {
            entry_ast.functions.iter().any(|f| f.name == item)
                || entry_ast.structs.iter().any(|s| s.name == item)
                || entry_ast.enums.iter().any(|e| e.name == item)
                || entry_ast.externs.iter().any(|e| e.name == item)
                // `tls::Ready` naming a variant of the entry's own `enum tls`,
                // in an expression (a qualified type names a module item).
                || (!typed.iter().any(|(m, i)| *m == entry_name && i == item)
                    && entry_ast
                        .enums
                        .iter()
                        .any(|e| e.name == entry_name && e.variants.iter().any(|v| v.name == item)))
        };
        !entry_ast.uses.iter().any(|u| u.module == entry_name)
            && cave_sema::module_references(&entry_ast)
                .iter()
                .filter(|(module, _)| *module == entry_name)
                .all(|(_, item)| declared(item))
    };
    modules.push(entry_ast);

    // A file that a built-in module name hides: a scoped edge, global `--dep`
    // or sibling `<alias>.cave` that would have been loaded were `alias` not
    // built in (built-ins resolve first). Reported on E0602 for that module,
    // in a file of the importing directory only: resolution depends on the
    // importer's directory alone (scoped edges are keyed by it, siblings live
    // in it), so another directory's import of the alias would not have found
    // this file (review of 41e7c67). Entries: (importer dir, alias, file).
    let dir_id = |d: &Path| {
        let d = if d.as_os_str().is_empty() {
            Path::new(".")
        } else {
            d
        };
        std::fs::canonicalize(d).ok()
    };
    let entry_id = std::fs::canonicalize(path).ok();
    let mut shadowed: Vec<(Option<PathBuf>, String, PathBuf)> = Vec::new();
    // Qualified references (`quartz::f`, no `use`) whose module file is missing:
    // (importer dir, alias, file looked for, found through `--dep`/an edge).
    // (importer dir, alias, file looked for, via a dep or in a scoped build,
    // this alias itself bound by `--dep`/`--dep-edge`).
    let mut missing: Vec<(Option<PathBuf>, String, PathBuf, bool, bool)> = Vec::new();
    let mut i = 0;
    while i < queue.len() {
        let (alias, imp_qual, importer_dir, use_span) = queue[i].clone();
        i += 1;
        if !visited_edges.insert((imp_qual.clone(), alias.clone())) {
            continue; // this importer's binding for this alias is already recorded
        }
        if self_only && imp_qual == entry_qual && alias == entry_name {
            continue; // resolved to the entry itself through SELF_ALIAS
        }
        // Built-in modules are compiled into the driver: inject their embedded
        // source rather than looking for a file on disk. Their qualifier is the
        // built-in name (unique), shared by all importers.
        let builtin = if alias == cave_sema::STD_MODULE {
            Some((cave_sema::STD_SOURCE, "<std>"))
        } else if alias == cave_sema::FS_MODULE {
            Some((cave_sema::FS_SOURCE, "<fs>"))
        } else if alias == cave_sema::PROC_MODULE {
            Some((cave_sema::PROC_SOURCE, "<proc>"))
        } else if alias == cave_sema::ARGS_MODULE {
            Some((cave_sema::ARGS_SOURCE, "<args>"))
        } else if alias == cave_sema::HTTP_MODULE {
            Some((cave_sema::HTTP_SOURCE, "<http>"))
        } else if alias == cave_sema::SQLITE_MODULE {
            Some((cave_sema::SQLITE_SOURCE, "<sqlite>"))
        } else if alias == cave_sema::NET_MODULE {
            Some((cave_sema::NET_SOURCE, "<net>"))
        } else if alias == cave_sema::TERM_MODULE {
            Some((cave_sema::TERM_SOURCE, "<term>"))
        } else if alias == cave_sema::TLS_MODULE {
            Some((cave_sema::TLS_SOURCE, "<tls>"))
        } else if alias == cave_sema::CRYPTO_MODULE {
            Some((cave_sema::CRYPTO_SOURCE, "<crypto>"))
        } else if alias == cave_sema::DIGEST_MODULE {
            Some((cave_sema::DIGEST_SOURCE, "<digest>"))
        } else if alias == cave_sema::PASSWORD_MODULE {
            Some((cave_sema::PASSWORD_SOURCE, "<password>"))
        } else {
            None
        };
        if let Some((builtin_src, label)) = builtin {
            let hidden = if let Some(root) = edge_map.get(&(edge_key(&importer_dir), alias.clone()))
            {
                root.join(format!("{alias}.cave"))
            } else if let Some((_, dir)) = deps.iter().find(|(n, _)| *n == alias) {
                dir.join(format!("{alias}.cave"))
            } else {
                importer_dir.join(format!("{alias}.cave"))
            };
            // The entry file itself is being compiled, never hidden.
            let is_entry = entry_id.is_some() && std::fs::canonicalize(&hidden).ok() == entry_id;
            let importer = dir_id(&importer_dir);
            if hidden.is_file()
                && !is_entry
                && !shadowed
                    .iter()
                    .any(|(d, a, f)| *d == importer && *a == alias && *f == hidden)
            {
                shadowed.push((importer, alias.clone(), hidden));
            }
            import_map.insert((imp_qual.clone(), alias.clone()), alias.clone());
            if !parsed.insert(alias.clone()) {
                continue; // built-in already injected
            }
            // Built-in modules with a foreign shim contribute C support source.
            if alias == cave_sema::FS_MODULE {
                support_c.push_str(cave_sema::FS_SHIM_C);
            }
            if alias == cave_sema::PROC_MODULE {
                support_c.push_str(cave_sema::PROC_SHIM_C);
            }
            if alias == cave_sema::ARGS_MODULE {
                support_c.push_str(cave_sema::ARGS_SHIM_C);
            }
            if alias == cave_sema::HTTP_MODULE {
                support_c.push_str(cave_sema::HTTP_SHIM_C);
                requires_curl = true;
            }
            if alias == cave_sema::SQLITE_MODULE {
                support_c.push_str(cave_sema::SQLITE_SHIM_C);
                requires_sqlite = true;
            }
            if alias == cave_sema::NET_MODULE {
                support_c.push_str(cave_sema::NET_SHIM_C);
                uses_net = true;
            }
            if alias == cave_sema::TERM_MODULE {
                support_c.push_str(cave_sema::TERM_SHIM_C);
            }
            if alias == cave_sema::CRYPTO_MODULE {
                support_c.push_str(cave_sema::CRYPTO_SHIM_C);
            }
            if alias == cave_sema::DIGEST_MODULE {
                support_c.push_str(cave_sema::DIGEST_SHIM_C);
                requires_libcrypto = true;
            }
            if alias == cave_sema::PASSWORD_MODULE {
                support_c.push_str(cave_sema::PASSWORD_SHIM_C);
                requires_libcrypto = true;
            }
            if alias == cave_sema::TLS_MODULE {
                support_c.push_str(cave_sema::TLS_SHIM_C);
                requires_tls = true;
            }
            let base = next_base;
            let src = builtin_src.to_string();
            workspace.modules.push(LoadedModule {
                qual: alias.clone(),
                name: alias.clone(),
                resolved_by: "built-in",
                file: label.to_string(),
                src: src.clone(),
            });
            next_base += src.len() + 1;
            let mut ast = parse_module(&src, base, &mut diags);
            ast.name = alias.clone();
            sm.add_file(label.to_string(), base as u32, src);
            queue.extend(edges(&ast, &alias, &source_root));
            module_bases.push(base as u32);
            module_dirs.push(None);
            modules.push(ast);
            continue;
        }
        // Resolve the module's file in the importing package's directory
        // (ADR 0032): a package-scoped edge first, then a global `--dep`, then a
        // same-package sibling. `mod_dir` is the directory the module lives in.
        let (file, mod_dir, resolved_by) =
            if let Some(root) = edge_map.get(&(edge_key(&importer_dir), alias.clone())) {
                (
                    root.join(format!("{alias}.cave")),
                    root.clone(),
                    "scoped-edge",
                )
            } else if let Some((_, dir)) = deps.iter().find(|(n, _)| *n == alias) {
                (dir.join(format!("{alias}.cave")), dir.clone(), "global-dep")
            } else {
                (
                    importer_dir.join(format!("{alias}.cave")),
                    importer_dir.clone(),
                    "same-package",
                )
            };
        // Identity = canonical package root (the module's directory, symlinks
        // resolved) + the module's name. The source file must still exist.
        let canon_dir = canon(&mod_dir);
        let file_ok = canon_dir.is_some() && canon(&file).is_some();
        if !file_ok {
            let via_dep = resolved_by != "same-package";
            // A `use`d module must resolve to an existing file.
            if let Some(span) = use_span {
                let hint = if scoped {
                    format!(
                        "cannot find module `{alias}` (looked for `{}`); it may not be a \
                         declared dependency of this package",
                        file.display()
                    )
                } else {
                    format!(
                        "cannot find module `{alias}` (looked for `{}`)",
                        file.display()
                    )
                };
                let mut d = cave_diagnostics::Diagnostic::error(
                    cave_diagnostics::codes::MODULE_NOT_FOUND,
                    span,
                    hint,
                );
                if (alias == "Option" || alias == "Result") && !via_dep {
                    // `use Option::Some` (review of e61f9a1): the std enum,
                    // not a module; a `--dep` would point away from it. Not
                    // when this name is bound by `--dep`/`--dep-edge` (review
                    // of d321899): a module may be called `Option`. An edge
                    // for another alias does not count (review of 1671855).
                    let v = if alias == "Option" { "Some" } else { "Ok" };
                    d = d.with_note(format!(
                        "`{alias}` is the std enum, not a module: write `use std::{alias}`, \
                         then `{alias}::{v}(...)`"
                    ));
                } else if !via_dep && !scoped {
                    d = d.with_note(dep_note(&alias));
                }
                diags.push(d);
            } else {
                // The name may be a local enum type (`Enum::Variant`), which
                // the linker resolves, or an unknown module it reports (E0601).
                let importer = dir_id(&importer_dir);
                if !missing
                    .iter()
                    .any(|(d, a, _, _, _)| *d == importer && *a == alias)
                {
                    missing.push((
                        importer,
                        alias.clone(),
                        file.clone(),
                        via_dep || scoped,
                        via_dep,
                    ));
                }
            }
            continue;
        }
        // Dedup by canonical identity (package root + module name): the same
        // package module gets one qualifier regardless of how many aliases or
        // paths reach it, but a shared file under two distinct roots does not.
        let identity = (canon_dir.unwrap(), alias.clone());
        let target_qual = if let Some(q) = canon_to_qual.get(&identity) {
            q.clone()
        } else {
            let q = disambiguate(&alias, &mut used_quals);
            canon_to_qual.insert(identity.clone(), q.clone());
            q
        };
        import_map.insert((imp_qual.clone(), alias.clone()), target_qual.clone());
        if !parsed.insert(target_qual.clone()) {
            continue; // this package module was already parsed under this qualifier
        }
        let src = match read(&file).map_err(|e| format!("cannot read `{}`: {e}", file.display()))? {
            Ok(text) => text,
            Err((prefix, at, byte)) => {
                // Stop here: the importers' uses of this module would only add
                // errors that follow from this one.
                sm.add_file(file.display().to_string(), next_base as u32, prefix);
                diags.push(invalid_utf8(next_base, at, byte));
                return Ok(Frontend {
                    program: None,
                    generic_spans: Vec::new(),
                    import_symptoms: Vec::new(),
                    diags,
                    sm,
                    support_c,
                    requires_curl,
                    requires_sqlite,
                    requires_tls,
                    requires_libcrypto,
                    workspace,
                    consts: Vec::new(),
                    const_refs: Vec::new(),
                    const_decls: Vec::new(),
                });
            }
        };
        workspace.modules.push(LoadedModule {
            qual: target_qual.clone(),
            name: alias.clone(),
            resolved_by,
            file: file.display().to_string(),
            src: src.clone(),
        });
        let base = next_base;
        next_base += src.len() + 1;
        let mut ast = parse_module(&src, base, &mut diags);
        ast.name = target_qual.clone();
        sm.add_file(file.display().to_string(), base as u32, src);
        queue.extend(edges(&ast, &target_qual, &mod_dir));
        module_bases.push(base as u32);
        module_dirs.push(Some(mod_dir.clone()));
        modules.push(ast);
    }

    // When the program uses the `net` transport but not `tls`, append the TLS
    // transport fallback stubs so Granite's `cave_tls_recv`/`cave_tls_send`
    // references resolve without a TLS library. When `tls` IS used, its shim provides
    // the real definitions, so the fallback is omitted (no clash in the single TU).
    if uses_net && !requires_tls {
        support_c.push_str(cave_sema::TLS_FALLBACK_SHIM_C);
    }

    // Link modules into one combined AST, then run the existing pipeline. Each
    // module is qualified by its package-scoped identity (ADR 0034); the linker
    // resolves each importer's aliases through `import_map`.
    let repair_scopes: Vec<_> = modules
        .iter()
        .zip(&module_bases)
        .zip(&module_dirs)
        .map(|((m, &base), dir)| {
            let allowed = ["Option", "Result"].map(|name| {
                // A module bound to this name by `--dep`/`--dep-edge`: the
                // user means that module, not `std` (review of 1671855).
                !deps.iter().any(|(n, _)| n == name)
                    && !dir.as_ref().is_some_and(|d| {
                        edge_map.contains_key(&(edge_key(d), name.to_string()))
                    })
                    && !m.functions.iter().any(|d| d.name == name)
                    && !m.externs.iter().any(|d| d.name == name)
                    && !m.structs.iter().any(|d| d.name == name)
                    && !m.enums.iter().any(|d| d.name == name)
                    && !m.uses.iter().any(|u| u.item == name)
                    // `fn g<Option>(x: Option)`: an import would change what
                    // the type parameter's uses resolve to.
                    && !m
                        .functions
                        .iter()
                        .flat_map(|f| &f.type_params)
                        .chain(m.enums.iter().flat_map(|e| &e.type_params))
                        .any(|p| p.name == name)
            });
            (base, allowed)
        })
        .collect();
    let generic_spans: Vec<cave_diagnostics::Span> = modules
        .iter()
        .flat_map(|m| {
            let fns = m
                .functions
                .iter()
                .filter(|f| !f.type_params.is_empty())
                .map(|f| f.span);
            let enums = m
                .enums
                .iter()
                .filter(|e| !e.type_params.is_empty())
                .map(|e| e.span);
            fns.chain(enums).collect::<Vec<_>>()
        })
        .collect();
    workspace.imports.extend(
        import_map
            .iter()
            .filter(|((_, alias), _)| alias != cave_sema::SELF_ALIAS)
            .map(|((from, alias), to)| (from.clone(), alias.clone(), to.clone())),
    );
    // A renamed entry's own name binds to itself only where the linker decides
    // so, per item and after its enum-qualifier and import rules; it reports
    // that decision rather than having it re-derived here.
    let (combined, self_bound) =
        cave_sema::link_modules_reporting(modules, &import_map, &mut diags);
    if self_bound.contains(&entry_qual) {
        workspace
            .imports
            .push((entry_qual.clone(), entry_name.clone(), entry_qual.clone()));
    }
    // A module the importer cannot see may still be loaded through another
    // module, e.g. a dependency's own sibling. When exactly one file of that
    // name was loaded, say where, and how this package could bind the same
    // module. It is a note, not an applied fix: with `--dep`, the binding is
    // global, so it reaches every module that has no scoped binding.
    for index in 0..diags.len() {
        let Some(d) = diags.get_mut(index) else {
            continue;
        };
        let code = d.id.0;
        if code != cave_diagnostics::codes::MODULE_NOT_FOUND.0
            && code != cave_diagnostics::codes::UNKNOWN_MODULE.0
        {
            continue;
        }
        // Both messages name the module first: "... module `name` ...".
        let Some(alias) = d
            .message
            .split_once("module `")
            .and_then(|(_, rest)| rest.split_once('`'))
            .map(|(name, _)| name.to_string())
        else {
            continue;
        };
        let mut files: Vec<&LoadedModule> = workspace
            .modules
            .iter()
            // Built-ins aside; the entry is kept so the check below sees it.
            .filter(|m| m.name == alias && m.resolved_by != "built-in")
            .collect();
        files.dedup_by(|a, b| a.file == b.file);
        let distinct: std::collections::BTreeSet<&str> =
            files.iter().map(|m| m.file.as_str()).collect();
        // Exactly one file, and not the entry. Binding a module to the entry
        // from something the entry reaches is a cycle. Had the entry and one
        // other file shared the name, a global `--dep` would rebind the
        // entry's own references, changing a valid program's meaning.
        if distinct.len() != 1 || files.iter().any(|m| m.resolved_by == "entry") {
            continue;
        }
        let m = files[0];
        let dir = Path::new(&m.file)
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let dir = if dir.is_empty() { ".".to_string() } else { dir };
        // Shown as a shell argument: quoted unless every byte is plain.
        let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+:@%,=".contains(c);
        let dep = format!("{alias}={dir}");
        let dep = if dep.chars().all(plain) {
            dep
        } else {
            format!("'{}'", dep.replace('\'', "'\\''"))
        };
        let file = render_untrusted(&m.file);
        // Print a command only when it is exactly right: a lossy path
        // (U+FFFD from non-UTF-8 bytes) or one that needs escaping for
        // display would name a different directory.
        let exact = !dir.contains('\u{fffd}') && render_untrusted(&dir) == dir;
        let note = if scoped {
            format!(
                "a module `{alias}` is loaded from `{}` (id `{}`) through another \
                 module; declare it as a dependency of this package to use it here",
                file, m.qual
            )
        } else if exact {
            format!(
                "a module `{alias}` is loaded from `{}` (id `{}`) through another \
                 module; to use the same module here, also pass `--dep {dep}`",
                file, m.qual
            )
        } else {
            format!(
                "a module `{alias}` is loaded from `{}` (id `{}`) through another \
                 module; to use the same module here, bind `{alias}` to that file's \
                 directory with `--dep`",
                file, m.qual
            )
        };
        d.notes.push(note);
    }

    workspace.imports.sort();
    let (module, consts) = cave_sema::check_module_with_consts(&combined, &mut diags);
    let const_refs = combined.const_refs.clone();
    let const_decls: Vec<(String, bool)> = combined
        .consts
        .iter()
        .map(|c| (c.name.clone(), c.is_pub))
        .collect();
    let import_symptoms = add_missing_std_import_repairs(&mut diags, &sm, &repair_scopes);
    add_string_literal_binding_repairs(&mut diags, &sm);
    add_else_join_repairs(&mut diags, &sm);
    withhold_var_edits_for_references(&mut diags, &sm);
    let mut program = module.as_ref().map(cave_ir::lower_module);
    if let Some(p) = &mut program {
        for d in cave_ir::borrow_check(p) {
            diags.push(d);
        }
        for d in cave_ir::init_check(p) {
            diags.push(d);
        }
        // Insert destructor calls for owning values (ADR 0011/0013); a value
        // owned on only some paths gets a drop flag (ADR 0181).
        for d in cave_ir::elaborate_drops(p) {
            diags.push(d);
        }
    }
    let files: Vec<cave_syntax::refine::SourceFile> = sm
        .files()
        .map(|(base, src)| cave_syntax::refine::SourceFile { base, src })
        .collect();
    let refined = cave_syntax::refine::refine(&files, diags.into_vec());
    let mut diags = Diagnostics::new();
    // One note per (directory, missing module): the first E0601 carries it.
    let mut noted: HashSet<(Option<PathBuf>, String)> = HashSet::new();
    for mut d in refined {
        // `quartz::f()` with no `quartz.cave` beside the file and no `--dep`:
        // say where the module was looked for (quartz evaluation).
        if d.id == cave_diagnostics::codes::UNKNOWN_MODULE && !missing.is_empty() {
            let (base, _) = sm.segment_source(d.primary.start);
            let in_dir = sm
                .named_files()
                .find(|f| f.1 == base)
                .and_then(|(name, _, _)| {
                    dir_id(Path::new(name).parent().unwrap_or(Path::new(".")))
                });
            for (importer, alias, file, via_dep, bound) in &missing {
                // `Result::Ok(…)` without `use std::Result`: the missing
                // import is the fix, noted above; a module file or `--dep`
                // would point away from it (review of f108e50).
                if in_dir.is_some()
                    && *importer == in_dir
                    && !((alias == "Option" || alias == "Result") && !bound)
                    && d.message == format!("module `{alias}` is not available")
                    && noted.insert((importer.clone(), alias.clone()))
                {
                    d = d.with_note(format!("no module file `{}` was found", file.display()));
                    if !via_dep {
                        d = d.with_note(dep_note(alias));
                    }
                }
            }
        }
        // `use http::get` with a local `http.cave`: the built-in wins, and the
        // file is never read (review of e80235b).
        if d.id == cave_diagnostics::codes::NOT_PUBLIC && !shadowed.is_empty() {
            // The directory of the file this error is in.
            let (base, _) = sm.segment_source(d.primary.start);
            let in_dir = sm
                .named_files()
                .find(|f| f.1 == base)
                .and_then(|(name, _, _)| {
                    dir_id(Path::new(name).parent().unwrap_or(Path::new(".")))
                });
            for (importer, alias, file) in &shadowed {
                if in_dir.is_some()
                    && *importer == in_dir
                    && d.message
                        .starts_with(&format!("module `{alias}` has no public item"))
                {
                    d = d.with_note(format!(
                        "`{alias}` is a built-in module, and a built-in always resolves \
                         first: the file `{}` is not used; rename that module to use it",
                        file.display()
                    ));
                }
            }
        }
        diags.push(d);
    }
    Ok(Frontend {
        program,
        generic_spans,
        import_symptoms,
        diags,
        sm,
        support_c,
        requires_curl,
        requires_sqlite,
        requires_tls,
        requires_libcrypto,
        workspace,
        consts,
        const_refs,
        const_decls,
    })
}

fn report(diags: &Diagnostics, sm: &SourceMap) {
    if !diags.is_empty() {
        eprint!("{}", diags.render_all(sm));
    }
}

fn count_errors(diags: &Diagnostics) -> usize {
    diags
        .iter()
        .filter(|d| d.severity == cave_diagnostics::Severity::Error)
        .count()
}

/// Verify a lowered program's IR well-formedness. A verification failure is an
/// internal compiler error (the frontend accepted a program the IR rejects),
/// surfaced loudly rather than silently miscompiled.
fn verify_ir(program: &cave_ir::Program) -> Result<(), String> {
    let errors = cave_ir::verify_program(program);
    if !errors.is_empty() {
        let mut msg = String::from("internal compiler error: IR verification failed:\n");
        for e in &errors {
            msg.push_str("  - ");
            msg.push_str(e);
            msg.push('\n');
        }
        return Err(msg);
    }
    Ok(())
}

// ----- commands -----------------------------------------------------------

fn cmd_check(args: &[String]) -> Result<ExitCode, String> {
    // `--json` (or `--format=json`) emits structured diagnostics (ADR 0085); it is
    // stripped before the shared option parse so the rest is parsed as usual.
    let json = args.iter().any(|a| a == "--json" || a == "--format=json");
    let filtered: Vec<String> = args
        .iter()
        .filter(|a| *a != "--json" && *a != "--format=json")
        .cloned()
        .collect();
    let opts = Options::parse(&filtered).map_err(|e| with_nearest_option(e, &["--json"]))?;
    warn_unused_options(&opts, "check");
    let fe = frontend(&opts.input, &opts.deps, &opts.dep_edges)?;
    // Verify the lowered IR exactly as `build` does, so `check` never says "ok"
    // for a program that `build` would stop on with an internal compiler error
    // (review of 42206df). A verification failure is a compiler bug: it is
    // reported like `build` reports it (stderr, exit 2), with nothing on stdout.
    if !fe.diags.has_errors() {
        if let Some(program) = &fe.program {
            verify_ir(program)?;
        }
    }
    if json {
        println!("{}", render_diagnostics_json(&fe.diags, &fe.sm));
        return Ok(if fe.diags.has_errors() {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        });
    }
    report(&fe.diags, &fe.sm);
    if fe.diags.has_errors() {
        eprintln!(
            "cave: check failed with {} error(s)",
            count_errors(&fe.diags)
        );
        Ok(ExitCode::FAILURE)
    } else {
        println!("ok: {} type-checks", opts.input.display());
        Ok(ExitCode::SUCCESS)
    }
}

/// Schema version for the `check --json` structured-diagnostics interface
/// (ADR 0085; v2 adds an optional per-diagnostic `fix`, ADR 0086).
const CHECK_SCHEMA_VERSION: u32 = 2;

/// A non-cryptographic content fingerprint (FNV-1a 64) of a file's bytes, used to
/// detect whether a repair candidate is stale against the current file.
fn fnv1a64_hex(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Resolve a span against its retained source without clamping invalid offsets.
fn diagnostic_byte_range(sm: &SourceMap, span: cave_diagnostics::Span) -> Option<(u64, u64)> {
    let (base, source) = sm.segment_source(span.start);
    let start = u64::from(span.start).checked_sub(u64::from(base))?;
    let end = u64::from(span.end).checked_sub(u64::from(base))?;
    if start > end || sm.segment_source(span.end).0 != base {
        return None;
    }
    let start_index = usize::try_from(start).ok()?;
    let end_index = usize::try_from(end).ok()?;
    if end_index > source.len()
        || !source.is_char_boundary(start_index)
        || !source.is_char_boundary(end_index)
    {
        return None;
    }
    Some((start, end))
}

/// Render the diagnostics as a single JSON object: `{schema_version, ok, errors,
/// diagnostics:[{code, severity, message, primary, related, notes}]}`. Each span is
/// `{file, line, col, end_line, end_col}` (1-based); `related` carries the secondary
/// labels (e.g. the move that invalidated a later use), `notes` the free-text notes.
/// Span objects end with `byte_range` (zero-based, half-open file-local UTF-8 bytes),
/// or null for invalid spans. Columns count Unicode scalar values; fix columns count bytes.
fn render_diagnostics_json(diags: &Diagnostics, sm: &SourceMap) -> String {
    let sev = |s: cave_diagnostics::Severity| match s {
        cave_diagnostics::Severity::Error => "error",
        cave_diagnostics::Severity::Warning => "warning",
        cave_diagnostics::Severity::Note => "note",
    };
    let span_obj = |span: cave_diagnostics::Span, msg: Option<&str>| -> String {
        // `locate` slices UTF-8; malformed interior offsets cannot be sliced.
        let locate = |offset| {
            let (base, source) = sm.segment_source(offset);
            let local = offset
                .checked_sub(base)
                .and_then(|n| usize::try_from(n).ok());
            if local.is_some_and(|n| n <= source.len() && !source.is_char_boundary(n)) {
                sm.locate_bytes(offset)
            } else {
                sm.locate(offset)
            }
        };
        let s = locate(span.start);
        let e = locate(span.end);
        let mut o = format!(
            "{{\"file\":\"{}\",\"line\":{},\"col\":{},\"end_line\":{},\"end_col\":{}",
            json_escape(sm.name_at(span.start)),
            s.line,
            s.col,
            e.line,
            e.col
        );
        if let Some(m) = msg {
            o.push_str(&format!(",\"message\":\"{}\"", json_escape(m)));
        }
        match diagnostic_byte_range(sm, span) {
            Some((start, end)) => o.push_str(&format!(
                ",\"byte_range\":{{\"start\":{start},\"end\":{end}}}"
            )),
            None => o.push_str(",\"byte_range\":null"),
        }
        o.push('}');
        o
    };
    let errors = count_errors(diags);
    let mut o = String::new();
    o.push_str(&format!(
        "{{\"schema_version\":{CHECK_SCHEMA_VERSION},\"ok\":{},\"errors\":{errors},\"diagnostics\":[",
        errors == 0
    ));
    for (i, d) in diags.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "{{\"code\":\"{}\",\"severity\":\"{}\",\"message\":\"{}\",\"primary\":{},\"related\":[",
            json_escape(&d.id.to_string()),
            sev(d.severity),
            json_escape(&d.message),
            span_obj(d.primary, None),
        ));
        for (j, l) in d.labels.iter().enumerate() {
            if j > 0 {
                o.push(',');
            }
            o.push_str(&span_obj(l.span, Some(&l.message)));
        }
        o.push_str("],\"notes\":[");
        for (j, n) in d.notes.iter().enumerate() {
            if j > 0 {
                o.push(',');
            }
            o.push_str(&format!("\"{}\"", json_escape(n)));
        }
        o.push(']');
        // Optional precise repair candidate (ADR 0086): the proposed edit(s), a
        // rationale, the target file, and a fingerprint of that file so an agent can
        // detect a stale candidate (apply only if the file still hashes the same).
        let safe_fix = d.fix.as_ref().and_then(|fix| {
            let first = fix.edits.first()?;
            let (base, source) = sm.segment_source(first.span.start);
            let end = u64::from(base) + source.len() as u64;
            (d.id != codes::ASSIGN_TO_LET || sm.segment_source(d.primary.start).0 == base)
                .then_some(())?;
            fix.edits
                .iter()
                .all(|edit| {
                    edit.span.start <= edit.span.end
                        && edit.span.start >= base
                        && u64::from(edit.span.end) <= end
                        && sm.segment_source(edit.span.start).0 == base
                        && sm.segment_source(edit.span.end).0 == base
                })
                .then_some((fix, source))
        });
        match safe_fix {
            Some((fix, source)) => {
                let file = sm.name_at(fix.edits[0].span.start);
                let fp = fnv1a64_hex(source.as_bytes());
                o.push_str(&format!(
                    ",\"fix\":{{\"rationale\":\"{}\",\"file\":\"{}\",\"fingerprint\":\"fnv1a64:{}\",\"edits\":[",
                    json_escape(&fix.rationale),
                    json_escape(file),
                    fp,
                ));
                for (k, e) in fix.edits.iter().enumerate() {
                    if k > 0 {
                        o.push(',');
                    }
                    let s = sm.locate_bytes(e.span.start);
                    let en = sm.locate_bytes(e.span.end);
                    o.push_str(&format!(
                        "{{\"start_line\":{},\"start_col\":{},\"end_line\":{},\"end_col\":{},\"replacement\":\"{}\"}}",
                        s.line, s.col, en.line, en.col, json_escape(&e.replacement)
                    ));
                }
                o.push_str("]}");
            }
            _ => o.push_str(",\"fix\":null"),
        }
        o.push('}');
    }
    o.push_str("]}");
    o
}

fn cmd_build(args: &[String]) -> Result<ExitCode, String> {
    let opts = Options::parse(args).map_err(|e| with_nearest_option(e, &[]))?;
    let fe = frontend(&opts.input, &opts.deps, &opts.dep_edges)?;
    report(&fe.diags, &fe.sm);
    if fe.diags.has_errors() {
        eprintln!(
            "cave: build failed with {} error(s)",
            count_errors(&fe.diags)
        );
        return Ok(ExitCode::FAILURE);
    }
    let program = fe.program.expect("no errors implies a program");
    if require_main(&program).is_err() {
        report_no_main(&fe.sm);
        return Ok(ExitCode::FAILURE);
    }
    verify_ir(&program)?;

    if opts.emit_ir {
        let out = opts
            .output
            .clone()
            .unwrap_or_else(|| default_stem(&opts.input).with_extension("ir"));
        std::fs::write(&out, cave_ir::print_program(&program))
            .map_err(|e| format!("cannot write `{}`: {e}", out.display()))?;
        println!("wrote {}", out.display());
        return Ok(ExitCode::SUCCESS);
    }

    let placement = cave_ir::plan_placement(&program, opts.placement);
    let mut c_src = cave_codegen_c::emit_program_tuned(
        &program,
        &placement,
        opts.structured_loops,
        opts.direct_locals,
    );
    // Append any built-in-module foreign shim (ADR 0026) so the emitted C is
    // self-contained (links standalone, and `--emit-c` output compiles as-is).
    c_src.push_str(&fe.support_c);

    if opts.emit_c {
        let out = opts
            .output
            .clone()
            .unwrap_or_else(|| default_stem(&opts.input).with_extension("c"));
        std::fs::write(&out, &c_src)
            .map_err(|e| format!("cannot write `{}`: {e}", out.display()))?;
        println!("wrote {}", out.display());
        return Ok(ExitCode::SUCCESS);
    }

    let out = opts
        .output
        .clone()
        .unwrap_or_else(|| default_stem(&opts.input));
    // Link inside an exclusively-created temporary directory beside `out` (same
    // filesystem), then publish with an atomic rename only after a successful
    // compile+link. Using a *reserved* directory — created with `create_dir`,
    // which fails if the name exists — means the executable path handed to `cc`
    // is one we own, with no pre-existing file to clobber or symlink to follow
    // (a bare pid+timestamp candidate passed straight to `cc` would not be
    // reserved). A failure anywhere — including the linker — leaves any existing
    // `out` untouched; a failed first build publishes nothing. (`ld` truncates
    // its `-o` target before it can fail, so compiling straight to `out` would
    // destroy the previous executable.)
    let build_dir = reserve_build_dir(&out)?;
    let tmp_exe = build_dir.join("out");
    // The C file lives in the private build directory unless `--keep-c` asks
    // for it beside the output (ADR 0164): writing `<output>.c` unasked
    // overwrote, then deleted, any file already there, such as the user's own
    // C source with the same stem.
    let c_path = if opts.keep_c {
        out.with_extension("c")
    } else {
        build_dir.join("prog.c")
    };
    if let Err(e) = std::fs::write(&c_path, &c_src) {
        let _ = std::fs::remove_dir_all(&build_dir);
        return Err(format!("cannot write `{}`: {e}", c_path.display()));
    }
    let links = link_inputs(
        &opts.links,
        fe.requires_curl,
        fe.requires_sqlite,
        fe.requires_tls,
        fe.requires_libcrypto,
    );
    let compiled = cc_compile(
        &c_path,
        &tmp_exe,
        &opts,
        &links,
        !program.externs.is_empty(),
        opts.keep_c,
    );
    if let Err(e) = compiled {
        let _ = std::fs::remove_dir_all(&build_dir); // clean up the temp dir
        return Err(e); // `out` is preserved (or absent on a first build)
    }
    // Publish: an atomic same-filesystem rename. A failed rename (e.g. `out` is
    // an existing directory) is reported distinctly and leaves no temp behind.
    if let Err(e) = std::fs::rename(&tmp_exe, &out) {
        let _ = std::fs::remove_dir_all(&build_dir);
        return Err(format!(
            "built successfully but could not publish `{}` (rename failed): {e}",
            out.display()
        ));
    }
    let _ = std::fs::remove_dir_all(&build_dir);
    println!("wrote {}", out.display());
    Ok(ExitCode::SUCCESS)
}

/// Exclusively create a temporary build directory beside `out` (same directory,
/// hence same filesystem, so publishing the executable is an atomic rename). The
/// directory is created with `create_dir`, which fails if the name already
/// exists, so the name is genuinely reserved (not just a likely-unique
/// candidate); a collision retries with a fresh name.
fn reserve_build_dir(out: &Path) -> Result<PathBuf, String> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let parent = match out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let base = out
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "out".to_string());
    for attempt in 0..128u32 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let cand = parent.join(format!(
            ".{base}.cavetmp-{}-{nanos}-{attempt}",
            std::process::id()
        ));
        match std::fs::create_dir(&cand) {
            Ok(()) => return Ok(cand),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "cannot create a temporary build directory beside `{}`: {e}",
                    out.display()
                ))
            }
        }
    }
    Err(format!(
        "cannot reserve a temporary build directory beside `{}` (too many collisions)",
        out.display()
    ))
}

// Scan only at option boundaries; operands may themselves be `--`. Keep this
// arity in sync with Options::parse (covered by parser regression tests).
fn run_delimiter(args: &[OsString]) -> usize {
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].to_str();
        if arg == Some("--") {
            break;
        }
        let arity = match arg {
            Some("-o" | "--experimental-placement" | "--dep" | "--link" | "--cc" | "--copt") => 1,
            Some("--dep-edge") => 3,
            _ => 0,
        };
        i = (i + 1 + arity).min(args.len());
    }
    i
}

fn run_native_args(args: &[OsString]) -> Result<ExitCode, String> {
    let delimiter = run_delimiter(args);
    let prefix = args[..delimiter]
        .iter()
        .map(|arg| {
            arg.to_str()
                .map(str::to_owned)
                .ok_or_else(|| "run compiler arguments must be valid UTF-8".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let tail = if delimiter < args.len() {
        &args[delimiter + 1..]
    } else {
        &[]
    };
    cmd_run(&prefix, tail)
}

/// For a module that is neither built in nor beside the importing file.
fn dep_note(alias: &str) -> String {
    format!(
        "a module in another directory is passed with `--dep {alias}=DIR` \
         (`DIR` holds `{alias}.cave`), to `check`, `build`, `run` or `analyze`"
    )
}

/// The options `Options::parse` accepts (`build`, `check`, `run`); kept in
/// sync by the `nearest_option_list_is_accepted` unit test.
const BUILD_OPTIONS: &[&str] = &[
    "-o",
    "--cc",
    "--copt",
    "--dep",
    "--dep-edge",
    "--emit-c",
    "--emit-ir",
    "--experimental-direct-locals",
    "--experimental-placement",
    "--experimental-structured-loops",
    "--keep-c",
    "--link",
    "--no-direct-locals",
    "--release",
];

/// For "unknown option `X`": the one accepted option at the smallest edit
/// distance, when that distance is 1 or 2, at most a third of `X`'s length,
/// and no other option ties. A fact
/// about the option list, stated as such, not a guess at intent.
fn nearest_option_note(err: &str, extra: &[&str]) -> Option<String> {
    let bad = err.strip_prefix("unknown option `")?.strip_suffix('`')?;
    if bad.contains('=') {
        return None;
    }
    cave_diagnostics::nearest_name(bad, BUILD_OPTIONS.iter().chain(extra).copied()).map(|(d, o)| {
        let edits = cave_diagnostics::edits_phrase(d);
        format!("note: the nearest compiler option is `{o}`, {edits} away")
    })
}

fn with_nearest_option(err: String, extra: &[&str]) -> String {
    match nearest_option_note(&err, extra) {
        Some(note) => format!("{err}\n{note}"),
        None => err,
    }
}

/// `cave run` takes program arguments only after `--`. An extra operand or an
/// unknown option before it is an error; when it is, say where program
/// arguments go. The wording is conditional: the operand may be a mistyped
/// compiler option rather than a program argument.
fn run_operand_hint(err: String) -> String {
    // The parser names the operand or option it rejected.
    let stray = err
        .strip_prefix("expected a single input file, but also got `")
        .or_else(|| err.strip_prefix("unknown option `"))
        .and_then(|r| r.strip_suffix('`'))
        .map(str::to_string);
    let nearest = nearest_option_note(&err, &[]);
    let mut out = err;
    if let Some(note) = nearest {
        out = format!("{out}\n{note}");
    }
    if let Some(arg) = stray {
        out = format!(
            "{out}\nnote: program arguments go after `--`; to pass `{arg}` to the program, write `cave run FILE [options] -- {arg} ...`"
        );
    }
    out
}

fn cmd_run(args: &[String], program_args: &[OsString]) -> Result<ExitCode, String> {
    let opts = Options::parse(args).map_err(run_operand_hint)?;
    warn_unused_options(&opts, "run");
    let fe = frontend(&opts.input, &opts.deps, &opts.dep_edges)?;
    report(&fe.diags, &fe.sm);
    if fe.diags.has_errors() {
        eprintln!("cave: run failed with {} error(s)", count_errors(&fe.diags));
        return Ok(ExitCode::FAILURE);
    }
    let program = fe.program.expect("no errors implies a program");
    if require_main(&program).is_err() {
        report_no_main(&fe.sm);
        return Ok(ExitCode::FAILURE);
    }
    verify_ir(&program)?;
    let placement = cave_ir::plan_placement(&program, opts.placement);
    let mut c_src = cave_codegen_c::emit_program_tuned(
        &program,
        &placement,
        opts.structured_loops,
        opts.direct_locals,
    );
    c_src.push_str(&fe.support_c); // built-in-module foreign shim (ADR 0026)
    let workdir = TempDir::new()?;
    let c_path = workdir.path.join("prog.c");
    let exe_path = workdir.path.join("prog");
    std::fs::write(&c_path, &c_src)
        .map_err(|e| format!("cannot write `{}`: {e}", c_path.display()))?;
    let links = link_inputs(
        &opts.links,
        fe.requires_curl,
        fe.requires_sqlite,
        fe.requires_tls,
        fe.requires_libcrypto,
    );
    cc_compile(
        &c_path,
        &exe_path,
        &opts,
        &links,
        !program.externs.is_empty(),
        false, // `run` ignores --keep-c
    )?;

    let status = Command::new(&exe_path)
        .args(program_args)
        .status()
        .map_err(|e| format!("failed to run `{}`: {e}", exe_path.display()))?;
    // Forward the program's exit code (TempDir cleans up on drop). A death
    // by a signal is still 134, and is now named (ADR 0231).
    // `SIGPIPE` (its output was closed, as in `cave run x.cave | head -1`)
    // stays silent, as before.
    if let Some(why) = signal_death(&status).filter(|w| !w.contains("(SIGPIPE)")) {
        eprintln!("cave: the program was {why}");
    }
    let code = status.code().unwrap_or(134);
    Ok(ExitCode::from(code.clamp(0, 255) as u8))
}

/// For a program that a signal killed: which one and, for `SIGSEGV`, what
/// causes it (ADR 0231).
fn signal_death(status: &std::process::ExitStatus) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status.signal().map(describe_signal)
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        None
    }
}

fn describe_signal(sig: i32) -> String {
    let name = match sig {
        1 => "SIGHUP",
        2 => "SIGINT",
        4 => "SIGILL",
        6 => "SIGABRT",
        7 => "SIGBUS",
        8 => "SIGFPE",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        15 => "SIGTERM",
        _ => "",
    };
    let mut s = if name.is_empty() {
        format!("killed by signal {sig}")
    } else {
        format!("killed by signal {sig} ({name})")
    };
    if sig == 11 {
        s.push_str(
            ": a stack overflow causes this (recursion too deep, or a local fixed array \
             too large for the stack; ADR 0224), and so can a fault in C code \
             (`extern \"C\"` or a C library std uses)",
        );
    }
    s
}

/// `cave test <file.cave> [--filter TEXT] [--timeout SECS] [build options]`
/// (ADR 0179). A test is a top-level `fn test_NAME()` in the file, with no
/// parameters, returning `bool` (`true` passes) or nothing (passes unless it
/// stops the program). The file is compiled once, with its `main` (if any)
/// renamed and a generated `main` that runs the test chosen by the number of
/// arguments; each test then runs in its own process, so a trap or a hang
/// fails that test only. Exit 0 when every selected test passes, 1 otherwise
/// (including when no test is selected).
fn cmd_test(args: &[String]) -> Result<ExitCode, String> {
    let mut rest: Vec<String> = Vec::new();
    let mut filter: Option<String> = None;
    let mut timeout = std::time::Duration::from_secs(60);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--filter" => {
                filter = Some(it.next().ok_or("`--filter` needs a text")?.clone());
            }
            "--timeout" => {
                let v = it.next().ok_or("`--timeout` needs a number of seconds")?;
                let secs: u64 = v.parse().ok().filter(|s| *s > 0).ok_or_else(|| {
                    format!(
                        "`--timeout` needs a positive whole number of seconds, found `{}`",
                        render_untrusted(v)
                    )
                })?;
                timeout = std::time::Duration::from_secs(secs);
            }
            _ => rest.push(a.clone()),
        }
    }
    let opts = Options::parse(&rest).map_err(|e| with_nearest_option(e, &[]))?;
    let text = std::fs::read_to_string(&opts.input)
        .map_err(|e| format!("cannot read `{}`: {e}", opts.input.display()))?;
    // Find the tests and `main` from the parse alone; parse errors are
    // reported by the full check below.
    let mut scratch = cave_diagnostics::Diagnostics::new();
    let module = cave_syntax::parse(&text, &mut scratch);
    let mut tests: Vec<(String, bool)> = Vec::new();
    let mut bad: Vec<String> = Vec::new();
    let mut main_span = None;
    for f in &module.functions {
        if f.name == "main" {
            main_span = Some(f.name_span);
        }
        if !f.name.starts_with("test_") {
            continue;
        }
        let returns_bool = match &f.ret {
            None => Some(false),
            Some(t) => match &t.kind {
                cave_syntax::ast::TypeExprKind::Name(n) if n == "bool" => Some(true),
                _ => None,
            },
        };
        match returns_bool {
            Some(b) if f.params.is_empty() && f.type_params.is_empty() => {
                tests.push((f.name.clone(), b))
            }
            _ => bad.push(f.name.clone()),
        }
    }
    if !bad.is_empty() {
        for name in &bad {
            eprintln!(
                "cave: test function `{name}` must take no parameters and return `bool` or nothing"
            );
        }
        return Ok(ExitCode::FAILURE);
    }
    let selected: Vec<(usize, &(String, bool))> = tests
        .iter()
        .enumerate()
        .filter(|(_, (n, _))| match &filter {
            Some(f) => n.contains(f.as_str()),
            None => true,
        })
        .collect();
    // The generated entry point: test `k` runs when the program gets `k`
    // arguments after its name. The user's `main`, if any, is renamed.
    let mut source = text.clone();
    if let Some(span) = main_span {
        source.replace_range(
            span.start as usize..span.end as usize,
            "cave_test_user_main",
        );
    }
    source.push_str("\n// Generated by `cave test` (ADR 0179).\nfn main() -> i32 {\n    let k = args::count() - 1\n");
    for (k, (name, returns_bool)) in tests.iter().enumerate() {
        if *returns_bool {
            source.push_str(&format!(
                "    if k == {k} {{\n        if {name}() {{\n            return 0\n        }}\n        return 1\n    }}\n"
            ));
        } else {
            source.push_str(&format!(
                "    if k == {k} {{\n        {name}()\n        return 0\n    }}\n"
            ));
        }
    }
    source.push_str("    return 2\n}\n");
    let name = opts.input.display().to_string();
    let overrides = [(name, source)];
    let fe = frontend_with(&opts.input, &opts.deps, &opts.dep_edges, Some(&overrides))?;
    report(&fe.diags, &fe.sm);
    if fe.diags.has_errors() {
        eprintln!(
            "cave: test failed with {} error(s)",
            count_errors(&fe.diags)
        );
        return Ok(ExitCode::FAILURE);
    }
    if selected.is_empty() {
        match &filter {
            Some(f) => eprintln!(
                "cave: no test name contains `{}` ({} test(s) in the file)",
                render_untrusted(f),
                tests.len()
            ),
            None => eprintln!(
                "cave: no tests: a test is a function `fn test_NAME()` returning `bool` or nothing"
            ),
        }
        return Ok(ExitCode::FAILURE);
    }
    let program = fe.program.expect("no errors implies a program");
    verify_ir(&program)?;
    let placement = cave_ir::plan_placement(&program, opts.placement);
    let mut c_src = cave_codegen_c::emit_program_tuned(
        &program,
        &placement,
        opts.structured_loops,
        opts.direct_locals,
    );
    c_src.push_str(&fe.support_c);
    let workdir = TempDir::new()?;
    let c_path = workdir.path.join("tests.c");
    let exe_path = workdir.path.join("tests");
    std::fs::write(&c_path, &c_src)
        .map_err(|e| format!("cannot write `{}`: {e}", c_path.display()))?;
    let links = link_inputs(
        &opts.links,
        fe.requires_curl,
        fe.requires_sqlite,
        fe.requires_tls,
        fe.requires_libcrypto,
    );
    cc_compile(
        &c_path,
        &exe_path,
        &opts,
        &links,
        !program.externs.is_empty(),
        false,
    )?;
    let mut failed: Vec<String> = Vec::new();
    for (k, (name, returns_bool)) in &selected {
        let outcome = run_one_test(&exe_path, *k, timeout)?;
        let verdict = match outcome.code {
            _ if outcome.timed_out => format!("FAILED (no result after {}s)", timeout.as_secs()),
            Some(0) => "ok".to_string(),
            Some(1) if *returns_bool => "FAILED (returned false)".to_string(),
            Some(134) => "FAILED (stopped: runtime error)".to_string(),
            Some(c) => format!("FAILED (exit {c})"),
            None => match &outcome.signal {
                Some(why) => format!("FAILED ({why})"),
                None => "FAILED (killed by a signal)".to_string(),
            },
        };
        println!("test {name} ... {verdict}");
        if verdict != "ok" {
            failed.push(name.clone());
            for (label, cap) in [("stdout", &outcome.stdout), ("stderr", &outcome.stderr)] {
                let text = String::from_utf8_lossy(&cap.tail);
                if !text.is_empty() {
                    println!("  --- {name} {label} ---");
                    if cap.dropped > 0 {
                        println!("  ... ({} earlier bytes not shown)", cap.dropped);
                    }
                    for line in text.lines() {
                        println!("  {line}");
                    }
                }
            }
        }
    }
    println!(
        "test result: {} passed; {} failed{}",
        selected.len() - failed.len(),
        failed.len(),
        if selected.len() < tests.len() {
            format!("; {} filtered out", tests.len() - selected.len())
        } else {
            String::new()
        }
    );
    Ok(if failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

struct TestOutcome {
    code: Option<i32>,
    /// A description of the signal that killed the test, if one did.
    signal: Option<String>,
    timed_out: bool,
    stdout: Captured,
    stderr: Captured,
}

/// The most of a test's stdout or stderr `cave test` keeps: the last bytes,
/// where a failure usually shows. The rest is read and discarded, so a test
/// that writes without end neither blocks nor fills memory.
const TEST_OUTPUT_KEEP: usize = 64 * 1024;

#[derive(Default)]
struct Captured {
    /// The last `TEST_OUTPUT_KEEP` bytes (or all, if fewer).
    tail: Vec<u8>,
    /// How many bytes before `tail` were discarded.
    dropped: u64,
}

fn capture_tail(mut r: impl std::io::Read) -> Captured {
    let mut c = Captured::default();
    let mut buf = [0u8; 8192];
    loop {
        match r.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                c.tail.extend_from_slice(&buf[..n]);
                if c.tail.len() > 2 * TEST_OUTPUT_KEEP {
                    let cut = c.tail.len() - TEST_OUTPUT_KEEP;
                    c.tail.drain(..cut);
                    c.dropped += cut as u64;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    if c.tail.len() > TEST_OUTPUT_KEEP {
        let cut = c.tail.len() - TEST_OUTPUT_KEEP;
        c.tail.drain(..cut);
        c.dropped += cut as u64;
    }
    // Start what is shown at a line, not partway through one, unless the
    // kept part is all one line: then it is shown from partway through
    // rather than not at all (review G).
    if c.dropped > 0 {
        if let Some(nl) = c.tail.iter().position(|&b| b == b'\n') {
            if nl + 1 < c.tail.len() {
                c.tail.drain(..=nl);
                c.dropped += nl as u64 + 1;
            }
        }
    }
    c
}

/// Run test `k` (the program gets `k` placeholder arguments), capturing its
/// output, and kill it after `timeout`.
fn run_one_test(exe: &Path, k: usize, timeout: std::time::Duration) -> Result<TestOutcome, String> {
    // A test that forks leaves children holding the output pipes, and
    // `cave test` waited on them forever (review of ADR 0179). Each test
    // carries a unique token in its environment, which its descendants
    // inherit; when the test ends, every process still carrying it is
    // killed, and the pipes are drained for at most two seconds more. The
    // test stays in `cave test`'s process group, so Ctrl-C reaches it.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let token = format!("{}-{k}-{nanos}", std::process::id());
    let mut child = Command::new(exe)
        .args(std::iter::repeat("-").take(k))
        .env("CAVE_TEST_RUN", &token)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to run `{}`: {e}", exe.display()))?;
    let (tx, rx) = std::sync::mpsc::channel::<(bool, Captured)>();
    let so = child.stdout.take().expect("piped stdout");
    let se = child.stderr.take().expect("piped stderr");
    let txo = tx.clone();
    std::thread::spawn(move || {
        let _ = txo.send((true, capture_tail(so)));
    });
    std::thread::spawn(move || {
        let _ = tx.send((false, capture_tail(se)));
    });
    let start = std::time::Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(st) = child
            .try_wait()
            .map_err(|e| format!("cannot wait for a test: {e}"))?
        {
            break st;
        }
        if start.elapsed() >= timeout {
            timed_out = true;
            let _ = child.kill();
            break child
                .wait()
                .map_err(|e| format!("cannot wait for a test: {e}"))?;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    kill_test_leftovers(&token);
    let (mut stdout, mut stderr) = (Captured::default(), Captured::default());
    let grace = std::time::Instant::now() + std::time::Duration::from_secs(2);
    for _ in 0..2 {
        let left = grace.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(left) {
            Ok((true, v)) => stdout = v,
            Ok((false, v)) => stderr = v,
            Err(_) => break,
        }
    }
    Ok(TestOutcome {
        code: status.code(),
        signal: signal_death(&status),
        timed_out,
        stdout,
        stderr,
    })
}

/// Kill every process whose environment carries `CAVE_TEST_RUN=token`: the
/// processes a finished test left behind. Linux `/proc`; elsewhere, and for
/// a process that cleared its environment, nothing is found and only the
/// bounded drain applies. Only the user's own processes are readable.
fn kill_test_leftovers(token: &str) {
    let needle = format!("CAVE_TEST_RUN={token}");
    // A process may fork while the scan runs: scan until none is found.
    for _ in 0..5 {
        let Ok(dir) = std::fs::read_dir("/proc") else {
            return;
        };
        let mut found: Vec<String> = Vec::new();
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let Ok(env) = std::fs::read(e.path().join("environ")) else {
                continue;
            };
            if env.split(|&b| b == 0).any(|v| v == needle.as_bytes()) {
                found.push(name);
            }
        }
        if found.is_empty() {
            return;
        }
        let _ = Command::new("kill")
            .arg("-KILL")
            .arg("--")
            .args(&found)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn cmd_ir(args: &[String]) -> Result<ExitCode, String> {
    let opts = Options::parse(args)?;
    let fe = frontend(&opts.input, &opts.deps, &opts.dep_edges)?;
    report(&fe.diags, &fe.sm);
    let Some(program) = fe.program else {
        eprintln!("cave: cannot emit IR: {} error(s)", count_errors(&fe.diags));
        return Ok(ExitCode::FAILURE);
    };
    // IR is printable even if borrow checking found issues (diagnostics were
    // already reported above); still refuse on type errors (no program).
    print!("{}", cave_ir::print_program(&program));
    Ok(ExitCode::SUCCESS)
}

fn cmd_analyze(args: &[String]) -> Result<ExitCode, String> {
    let mut input: Option<std::path::PathBuf> = None;
    let mut deps: Vec<(String, std::path::PathBuf)> = Vec::new();
    let mut dep_edges: Vec<(std::path::PathBuf, String, std::path::PathBuf)> = Vec::new();
    let mut inspect: Option<String> = None;
    let mut export: Option<String> = None;
    let mut context: Option<String> = None;
    let mut workspace = false;
    let mut from: Option<String> = None;
    let mut budget: Option<usize> = None;
    let mut skip: usize = 0;
    let mut skip_given = false;
    let mut calls = false;
    let mut callers: Option<String> = None;
    let mut transitive_callers: Option<String> = None;
    let mut opts = analyze::Options {
        borrows: false,
        memory: false,
        json: false,
        explain: None,
        compare: None,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--borrows" => opts.borrows = true,
            "--calls" => calls = true,
            "--callers" => {
                let value = it
                    .next()
                    .filter(|v| !v.is_empty() && !v.starts_with('-'))
                    .ok_or_else(|| {
                        "--callers needs a nonempty exact IR function name".to_string()
                    })?;
                if callers.replace(value.clone()).is_some() {
                    return Err("--callers may only be specified once".into());
                }
            }
            "--transitive-callers" => {
                let value = it
                    .next()
                    .filter(|v| !v.is_empty() && !v.starts_with('-'))
                    .ok_or_else(|| {
                        "--transitive-callers needs a nonempty exact IR function name".to_string()
                    })?;
                if transitive_callers.replace(value.clone()).is_some() {
                    return Err("--transitive-callers may only be specified once".into());
                }
            }
            "--memory" => opts.memory = true,
            "--json" => opts.json = true,
            // `--dep name=dir` binds a dependency module, so a package entry file
            // (e.g. the dashboard app) with `use` imports can be analyzed.
            "--dep" => {
                let v = it
                    .next()
                    .ok_or_else(|| "`--dep` requires `name=dir`".to_string())?;
                deps.push(parse_dep(v)?);
            }
            other if other.starts_with("--dep=") => {
                deps.push(parse_dep(other.trim_start_matches("--dep="))?);
            }
            // `--dep-edge <importer-dir> <alias> <root>`: a package-scoped binding,
            // the same form `cave build` accepts. Quarry forwards its build graph as
            // these edges so analysis resolves modules exactly as a real build does.
            "--dep-edge" => {
                let from = it.next().ok_or_else(|| {
                    "`--dep-edge` requires <importer-dir> <alias> <root>".to_string()
                })?;
                let alias = it.next().ok_or_else(|| {
                    "`--dep-edge` requires <importer-dir> <alias> <root>".to_string()
                })?;
                let root = it.next().ok_or_else(|| {
                    "`--dep-edge` requires <importer-dir> <alias> <root>".to_string()
                })?;
                if alias.is_empty() {
                    return Err("`--dep-edge` alias must not be empty".to_string());
                }
                dep_edges.push((
                    std::path::PathBuf::from(from),
                    alias.clone(),
                    std::path::PathBuf::from(root),
                ));
            }
            // `--explain FILE:LINE` (or `--explain=FILE:LINE`): focus the memory
            // analysis on the buffer allocated at that source location.
            "--explain" => {
                let v = it
                    .next()
                    .ok_or_else(|| "--explain needs a FILE:LINE (or line number)".to_string())?;
                opts.explain = Some(v.clone());
                opts.memory = true;
            }
            other if other.starts_with("--explain=") => {
                opts.explain = Some(other.trim_start_matches("--explain=").to_string());
                opts.memory = true;
            }
            // `--compare <strategy>`: add a hypothetical "what if we built with this
            // strategy?" result to the `--explain` answer (`heap`/`data-stack`/
            // `data-stack-all`). The build is unchanged; nothing is emitted.
            "--compare" => {
                let v = it.next().ok_or_else(|| {
                    "--compare needs a strategy (heap|data-stack|data-stack-all)".to_string()
                })?;
                opts.compare = Some(parse_strategy(v)?);
                opts.memory = true;
            }
            other if other.starts_with("--compare=") => {
                opts.compare = Some(parse_strategy(other.trim_start_matches("--compare="))?);
                opts.memory = true;
            }
            // `--inspect alias::name`: resolve a public symbol in a declared
            // dependency (the same package-scoped bindings `cave build` uses) and
            // report its signature and defining source span (A1, ADR 0083). It
            // reads only; it never builds or emits an object.
            "--inspect" => {
                let v = it.next().ok_or_else(|| {
                    format!(
                        "--inspect needs a module (`alias`) or a symbol (`alias::name`); \
                         built-in modules: {}",
                        builtin_module_names()
                    )
                })?;
                inspect = Some(v.clone());
            }
            other if other.starts_with("--inspect=") => {
                inspect = Some(other.trim_start_matches("--inspect=").to_string());
            }
            // `--export <alias>`: emit a deterministic exported API manifest for a
            // declared package module (A2, ADR 0088). Read-only; builds nothing.
            "--export" => {
                let v = it
                    .next()
                    .ok_or_else(|| "--export needs a package alias (e.g. `fetch`)".to_string())?;
                export = Some(v.clone());
            }
            other if other.starts_with("--export=") => {
                export = Some(other.trim_start_matches("--export=").to_string());
            }
            // `--context <alias> [--budget <bytes>]`: a bounded, task-scoped context
            // bundle for a declared dependency (A2, ADR 0090).
            "--context" => {
                let v = it.next().ok_or_else(|| {
                    "--context needs a dependency alias (e.g. `fetch`)".to_string()
                })?;
                context = Some(v.clone());
            }
            other if other.starts_with("--context=") => {
                context = Some(other.trim_start_matches("--context=").to_string());
            }
            // `--workspace`: every module one load of the entry reaches and each
            // import binding (A2, ADR 0096). Read-only; builds nothing.
            "--workspace" => workspace = true,
            // `--from <id>`: resolve the `--inspect`/`--export`/`--context` alias
            // in the scope of the module with this workspace-graph id instead of
            // the entry's (A2, ADR 0106).
            "--from" => {
                let v = it
                    .next()
                    .ok_or_else(|| "--from needs a module id from `--workspace`".to_string())?;
                from = Some(v.clone());
            }
            other if other.starts_with("--from=") => {
                from = Some(other.trim_start_matches("--from=").to_string());
            }
            "--budget" => {
                let v = it
                    .next()
                    .ok_or_else(|| "--budget needs a byte count".to_string())?;
                budget =
                    Some(v.parse::<usize>().map_err(|_| {
                        "--budget must be a non-negative integer (bytes)".to_string()
                    })?);
            }
            other if other.starts_with("--budget=") => {
                budget = Some(
                    other
                        .trim_start_matches("--budget=")
                        .parse::<usize>()
                        .map_err(|_| {
                            "--budget must be a non-negative integer (bytes)".to_string()
                        })?,
                );
            }
            // `--skip <n>`: with `--context`, page past the first `n` declarations.
            "--skip" => {
                skip_given = true;
                let v = it
                    .next()
                    .ok_or_else(|| "--skip needs a count".to_string())?;
                skip = v
                    .parse::<usize>()
                    .map_err(|_| "--skip must be a non-negative integer".to_string())?;
            }
            other if other.starts_with("--skip=") => {
                skip_given = true;
                skip = other
                    .trim_start_matches("--skip=")
                    .parse::<usize>()
                    .map_err(|_| "--skip must be a non-negative integer".to_string())?;
            }
            other if other.starts_with('-') => return Err(format!("unknown option `{other}`")),
            other => {
                if input.is_some() {
                    return Err(format!(
                        "expected a single input file, but also got `{other}`"
                    ));
                }
                input = Some(std::path::PathBuf::from(other));
            }
        }
    }
    if transitive_callers.is_some()
        && (calls
            || callers.is_some()
            || opts.borrows
            || opts.memory
            || opts.explain.is_some()
            || opts.compare.is_some()
            || inspect.is_some()
            || export.is_some()
            || context.is_some()
            || budget.is_some()
            || skip_given)
    {
        return Err(
            "`--transitive-callers` cannot be combined with other analysis selectors".into(),
        );
    }
    if callers.is_some()
        && (calls
            || opts.borrows
            || opts.memory
            || opts.explain.is_some()
            || opts.compare.is_some()
            || inspect.is_some()
            || export.is_some()
            || context.is_some()
            || budget.is_some()
            || skip_given)
    {
        return Err("`--callers` cannot be combined with other analysis selectors".into());
    }
    if calls
        && (opts.borrows
            || opts.memory
            || opts.explain.is_some()
            || opts.compare.is_some()
            || inspect.is_some()
            || export.is_some()
            || context.is_some()
            || budget.is_some()
            || skip_given)
    {
        return Err("`--calls` cannot be combined with other analysis selectors".into());
    }
    if opts.compare.is_some() && opts.explain.is_none() {
        return Err("`--compare` needs `--explain FILE:LINE` (it compares one allocation)".into());
    }
    let input = input.ok_or_else(|| "expected an input file (a `.cave` path)".to_string())?;
    if workspace {
        if calls
            || callers.is_some()
            || transitive_callers.is_some()
            || opts.borrows
            || opts.memory
            || opts.explain.is_some()
            || opts.compare.is_some()
            || inspect.is_some()
            || export.is_some()
            || context.is_some()
            || budget.is_some()
            || skip_given
            || from.is_some()
        {
            return Err("`--workspace` cannot be combined with other analysis selectors".into());
        }
        return run_workspace(&input, &deps, &dep_edges);
    }
    // The scope a module-scoped query resolves its alias from: the entry, or
    // (with `--from`) a module this load reaches.
    let scope = match &from {
        None => input.clone(),
        Some(id) => {
            if inspect.is_none() && export.is_none() && context.is_none() {
                return Err(
                    "`--from` only applies with `--inspect`, `--export` or `--context`".into(),
                );
            }
            module_scope(&input, id, &deps, &dep_edges)?
        }
    };
    if let Some(symbol) = inspect {
        return run_inspect(&scope, &symbol, &deps, &dep_edges, opts.json);
    }
    if let Some(alias) = export {
        return export_manifest(&scope, &alias, &deps, &dep_edges);
    }
    if let Some(alias) = context {
        return run_context(&scope, &alias, budget, skip, &deps, &dep_edges);
    }
    if budget.is_some() || skip != 0 {
        return Err("`--budget` / `--skip` only apply with `--context <alias>`".into());
    }
    let fe = frontend(&input, &deps, &dep_edges)?;
    if calls || callers.is_some() || transitive_callers.is_some() {
        if fe.diags.has_errors() || fe.program.is_none() {
            report(&fe.diags, &fe.sm);
            eprintln!("cave: cannot analyze: {} error(s)", count_errors(&fe.diags));
            return Ok(ExitCode::FAILURE);
        }
        let program = fe.program.as_ref().expect("checked above");
        verify_ir(program)?;
        report(&fe.diags, &fe.sm);
        if let Some(query) = transitive_callers {
            print!(
                "{}",
                analyze::render_transitive_callers(program, &query, opts.json)
            );
        } else if let Some(query) = callers {
            print!(
                "{}",
                analyze::render_callers(program, &fe.sm, &query, opts.json)
            );
        } else {
            print!("{}", analyze::render_calls(program, &fe.sm, opts.json));
        }
        return Ok(ExitCode::SUCCESS);
    }
    let Some(program) = fe.program else {
        report(&fe.diags, &fe.sm);
        eprintln!("cave: cannot analyze: {} error(s)", count_errors(&fe.diags));
        return Ok(ExitCode::FAILURE);
    };
    let facts = cave_ir::borrow_facts(&program);
    let ir_errors = cave_ir::verify_program(&program);
    let borrow_errors = count_errors(&fe.diags);
    // The `--memory` dump reports data-stack *eligibility* and the adaptive
    // selection (what the cost model would choose), independent of how the program
    // is later built.
    let placement = cave_ir::plan_placement(&program, cave_ir::Strategy::DataStack);
    // `--explain` reports the *current build's* placement (the default: heap);
    // `--compare <strategy>` plans the requested strategy for the hypothetical.
    let build_placement = cave_ir::plan_placement(&program, cave_ir::Strategy::Heap);
    let compare_placement = opts.compare.map(|s| cave_ir::plan_placement(&program, s));
    print!(
        "{}",
        analyze::render(
            &program,
            &facts,
            &placement,
            &build_placement,
            compare_placement.as_ref(),
            &ir_errors,
            borrow_errors,
            &opts,
            &fe.sm,
        )
    );
    Ok(ExitCode::SUCCESS)
}

/// Schema version for the `--inspect` machine interface (A1, ADR 0083/0084).
/// v2 adds the module-listing response (`--inspect alias`) alongside the
/// single-symbol response (`--inspect alias::name`).
const INSPECT_SCHEMA_VERSION: u32 = 2;

/// A1 read-only symbol inspection. Resolve a qualified `alias::name` in the
/// caller's *declared* scope (package-scoped `--dep-edge` bindings, as `cave build`
/// / `quarry build`; then global `--dep`; then a built-in module), parse the
/// resolved module, and report the public symbol's signature and defining source
/// span in versioned JSON (or human text). It never loads the entry's placement,
/// never builds, and emits no object — only the entry path's *directory* is used,
/// as the caller scope, so a declared dependency is inspectable before the app
/// imports it. An undeclared package does not resolve (no global symbol lookup).
/// Native-path identity of a resolved module: the selected package root, the
/// package-relative entry captured before canonicalization, and the canonical
/// source (which may be a symlink target in another directory or basename).
struct ModBinding {
    root: PathBuf,
    entry: PathBuf,
    /// Identifies the real source; converted to a display string only at output.
    canonical: PathBuf,
}

/// Outcome of resolving a module alias in the caller's declared scope.
enum ModResolve {
    Found {
        src: String,
        /// Selected package root and package-relative entry, kept as native
        /// paths (never lossily converted), plus the canonical source path.
        binding: ModBinding,
    },
    Unresolved {
        reason: &'static str,
        detail: String,
    },
}

/// Resolve the module bound to `alias` in the caller's scope, in exactly the
/// loader's order (`frontend_with`, ADR 0032/0034): a built-in module first, then
/// the package-scoped `--dep-edge` binding, then a global `--dep`, then a
/// same-package sibling `<alias>.cave` in the caller's directory (ADR 0095). So
/// an alias inspects the module a build of this entry would load for it. There
/// is NO global package lookup: an alias that is none of these is unresolved.
/// The caller is the entry file's directory, canonicalized like the loader's
/// scoped-edge keys (ADR 0034).
fn resolve_module(
    entry: &Path,
    alias: &str,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
) -> ModResolve {
    // A module reference in source is always an identifier (never a keyword),
    // so only an identifier can name a module. Anything else (`../x`, `/abs/x`,
    // `a/b`) would turn the sibling lookup into a path lookup outside the scope.
    if !cave_syntax::lexer::is_identifier(alias) {
        return ModResolve::Unresolved {
            reason: "out-of-scope",
            detail: format!("`{alias}` is not a module name (an identifier)"),
        };
    }
    if let Some(bsrc) = builtin_module_source(alias) {
        let file = format!("<{alias}> (built-in)");
        return ModResolve::Found {
            src: bsrc.to_string(),
            binding: ModBinding {
                root: PathBuf::new(),
                entry: PathBuf::from(&file),
                canonical: PathBuf::from(&file),
            },
        };
    }
    let edge_key = |p: &Path| {
        std::fs::canonicalize(p)
            .map(|c| c.to_string_lossy().into_owned())
            .unwrap_or_else(|_| p.to_string_lossy().into_owned())
    };
    let caller_dir = match entry.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let caller_key = edge_key(caller_dir);

    let entry_name = PathBuf::from(format!("{alias}.cave"));
    let mut selected: Option<(&Path, PathBuf, &'static str)> = None;
    for (from, a, root) in dep_edges {
        if a == alias && edge_key(from) == caller_key {
            selected = Some((root.as_path(), root.join(&entry_name), "dependency"));
            break;
        }
    }
    if selected.is_none() {
        for (a, dir) in deps {
            if a == alias {
                selected = Some((dir.as_path(), dir.join(&entry_name), "dependency"));
                break;
            }
        }
    }
    let selected = selected.unwrap_or((caller_dir, caller_dir.join(&entry_name), "sibling module"));
    let (sel_root, mf, what) = selected;
    // The loader requires the module's directory and file to exist (it
    // canonicalizes both); a sibling that does not exist is simply not in scope.
    let present = std::fs::canonicalize(sel_root).is_ok() && std::fs::canonicalize(&mf).is_ok();
    if what == "sibling module" && !present {
        return ModResolve::Unresolved {
            reason: "out-of-scope",
            detail: format!(
                "module `{alias}` is not a built-in, a declared dependency, or a sibling module `{}` in this scope (built-in modules: {})",
                mf.display(),
                builtin_module_names()
            ),
        };
    }
    match std::fs::read_to_string(&mf) {
        Ok(src) => {
            let canonical = std::fs::canonicalize(&mf).unwrap_or_else(|_| mf.clone());
            ModResolve::Found {
                src,
                binding: ModBinding {
                    root: sel_root.to_path_buf(),
                    entry: entry_name,
                    canonical,
                },
            }
        }
        Err(_) => ModResolve::Unresolved {
            reason: "module-source-unreadable",
            detail: format!(
                "{what} `{alias}` is in scope but its source `{}` cannot be read",
                mf.display()
            ),
        },
    }
}

/// A1 read-only inspection (ADR 0083/0084). `--inspect alias::name` reports one
/// public symbol's signature + source span; `--inspect alias` (no `::`) lists the
/// module's whole public API. Read-only: resolves through the caller's declared
/// package graph, parses the module, and reports — never builds, never emits an
/// object.
fn run_inspect(
    entry: &Path,
    value: &str,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
    json: bool,
) -> Result<ExitCode, String> {
    if let Some((alias, name)) = value.split_once("::") {
        if alias.is_empty() || name.is_empty() || name.contains("::") {
            return Err(
                "`--inspect` takes `alias::name` (one symbol) or `alias` (a whole module)".into(),
            );
        }
        inspect_symbol(entry, alias, name, value, deps, dep_edges, json)
    } else {
        if value.is_empty() {
            return Err(
                "`--inspect` takes `alias::name` (one symbol) or `alias` (a whole module)".into(),
            );
        }
        inspect_module(entry, value, deps, dep_edges, json)
    }
}

/// Inspect one public symbol `alias::name`.
#[allow(clippy::too_many_arguments)]
fn inspect_symbol(
    entry: &Path,
    alias: &str,
    name: &str,
    symbol: &str,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
    json: bool,
) -> Result<ExitCode, String> {
    let (src, binding) = match resolve_module(entry, alias, deps, dep_edges) {
        ModResolve::Found { src, binding } => (src, binding),
        ModResolve::Unresolved { reason, detail } => {
            return emit_inspect_unresolved(symbol, reason, &detail, json);
        }
    };
    let file_display = binding.canonical.display().to_string();
    let load_path = module_load_path(alias, &binding);
    let mut diags = Diagnostics::new();
    let module = cave_syntax::parse(&src, &mut diags);
    if diags
        .iter()
        .any(|d| d.severity == cave_diagnostics::Severity::Error)
    {
        return emit_inspect_unresolved(
            symbol,
            "module-parse-error",
            &format!("module `{alias}` (`{file_display}`) did not parse"),
            json,
        );
    }

    let fingerprint = format!("fnv1a64:{}", fnv1a64_hex(src.as_bytes()));

    // ADR 0241: as in the manifest, a public item whose type names a
    // constant as an array length is not described yet.
    let is_pub_item = module.functions.iter().any(|f| f.name == name && f.is_pub)
        || module.externs.iter().any(|e| e.name == name && e.is_pub)
        || module.structs.iter().any(|d| d.name == name && d.is_pub)
        || module.enums.iter().any(|d| d.name == name && d.is_pub);
    // ADR 0246: such an item is described with each length's checked
    // value (`[u8; 4096]`), never the name; one whose length did not check
    // is not described.
    let named = is_pub_item && item_has_named_len(&module, name);
    let lens = if named {
        checked_module_consts(load_path.as_deref(), &src, deps, dep_edges).1
    } else {
        std::collections::HashMap::new()
    };
    let mode = LenMode::Checked(&lens);
    if named {
        let (_, _, _, unsupported) = collect_public_api_mode(&src, &module, &mode);
        if unsupported.iter().any(|(n, _)| n == name) {
            return emit_inspect_unresolved(
                symbol,
                "unsupported-item",
                &format!(
                    "`{name}` in module `{alias}` has a type that uses a constant as an array length (ADR 0241) whose value did not check; `cave check` on that module reports why"
                ),
                json,
            );
        }
    }
    // Every type renders here: an item whose length did not check returned.
    let rt = |t: &cave_syntax::ast::TypeExpr| render_type(&src, t, &mode).unwrap_or_default();

    if let Some(f) = module.functions.iter().find(|f| f.name == name) {
        if !f.is_pub {
            return emit_inspect_unresolved(
                symbol,
                "not-public",
                &format!("`{name}` in module `{alias}` is defined but not `pub`"),
                json,
            );
        }
        let generics: Vec<String> = f.type_params.iter().map(|g| g.name.clone()).collect();
        let params: Vec<(String, String)> = f
            .params
            .iter()
            .map(|p| (p.name.clone(), rt(&p.ty)))
            .collect();
        let ret = f.ret.as_ref().map(rt);
        let sig = render_signature("fn", name, &generics, &params, ret.as_deref(), None);
        return emit_inspect_fn(
            symbol,
            alias,
            &file_display,
            &src,
            &fingerprint,
            f.name_span.start,
            "fn",
            &sig,
            &generics,
            &params,
            ret,
            json,
        );
    }
    if let Some(e) = module.externs.iter().find(|e| e.name == name) {
        if !e.is_pub {
            return emit_inspect_unresolved(
                symbol,
                "not-public",
                &format!("`{name}` in module `{alias}` is defined but not `pub`"),
                json,
            );
        }
        let params: Vec<(String, String)> = e
            .params
            .iter()
            .map(|p| (p.name.clone(), rt(&p.ty)))
            .collect();
        let ret = e.ret.as_ref().map(rt);
        let sig = render_signature("fn", name, &[], &params, ret.as_deref(), Some(&e.abi));
        return emit_inspect_fn(
            symbol,
            alias,
            &file_display,
            &src,
            &fingerprint,
            e.name_span.start,
            "extern-fn",
            &sig,
            &[],
            &params,
            ret,
            json,
        );
    }
    // Types, so `--inspect alias::Type` resolves a struct or enum too (an omitted
    // type in a context bundle points here).
    if let Some(s) = module.structs.iter().find(|s| s.name == name) {
        if !s.is_pub {
            return emit_inspect_unresolved(
                symbol,
                "not-public",
                &format!("`{name}` in module `{alias}` is defined but not `pub`"),
                json,
            );
        }
        let fields: Vec<(String, String)> = s
            .fields
            .iter()
            .map(|fd| (fd.name.clone(), rt(&fd.ty)))
            .collect();
        // A generic struct (ADR 0182) lists its type parameters, as an enum
        // does; a non-generic struct's result is unchanged.
        let type_params: Vec<String> = s.type_params.iter().map(|p| p.name.clone()).collect();
        let payload = if type_params.is_empty() {
            fields_json(&fields)
        } else {
            format!(
                "{},{}",
                type_params_json(&type_params),
                fields_json(&fields)
            )
        };
        return emit_inspect_type(
            symbol,
            alias,
            &file_display,
            &src,
            &fingerprint,
            s.name_span.start,
            "struct",
            &payload,
            json,
            &human_struct(
                &format!("{name}{}", human_type_params(&type_params)),
                &fields,
            ),
        );
    }
    if let Some(e) = module.enums.iter().find(|e| e.name == name) {
        if !e.is_pub {
            return emit_inspect_unresolved(
                symbol,
                "not-public",
                &format!("`{name}` in module `{alias}` is defined but not `pub`"),
                json,
            );
        }
        let variants: Vec<(String, Vec<String>)> = e
            .variants
            .iter()
            .map(|v| (v.name.clone(), v.fields.iter().map(rt).collect()))
            .collect();
        let type_params: Vec<String> = e.type_params.iter().map(|p| p.name.clone()).collect();
        return emit_inspect_type(
            symbol,
            alias,
            &file_display,
            &src,
            &fingerprint,
            e.name_span.start,
            "enum",
            &format!(
                "{},{}",
                type_params_json(&type_params),
                variants_json(&variants)
            ),
            json,
            &human_enum(name, &type_params, &variants),
        );
    }

    // A public constant (ADR 0234) is described by the checker's type and
    // computed value, never by its source text; one whose value did not
    // check has no value to report.
    if let Some(c) = module.consts.iter().find(|c| c.name == name) {
        return if c.is_pub {
            let (checked, _) = checked_module_consts(load_path.as_deref(), &src, deps, dep_edges);
            let repeated = module.consts.iter().filter(|k| k.name == name).count() > 1;
            match checked.iter().find(|k| k.name == name && !repeated) {
                Some(k) => {
                    let (line, col) = offset_line_col(&src, c.name_span.start);
                    let value = const_value_text(&k.value);
                    if json {
                        println!(
                            "{{\"schema_version\":{INSPECT_SCHEMA_VERSION},\"query\":\"{}\",\"resolved\":true,\"kind\":\"const\",\"module\":\"{}\",\"source_fingerprint\":\"{fingerprint}\",\"type\":\"{}\",\"value\":\"{}\",{},\"defined_at\":{{\"file\":\"{}\",\"line\":{line},\"col\":{col}}}}}",
                            json_escape(symbol),
                            json_escape(alias),
                            json_escape(&k.ty),
                            json_escape(&value),
                            doc_json(&src, line, col),
                            json_escape(&file_display),
                        );
                    } else {
                        println!("{symbol}  (public const)");
                        println!("  const {name}: {} = {value}", k.ty);
                        print_doc_human(&src, line, col);
                        println!("  defined at  {file_display}:{line}:{col}");
                    }
                    Ok(ExitCode::SUCCESS)
                }
                None => emit_inspect_unresolved(
                    symbol,
                    "not-checked",
                    &format!(
                        "`{name}` in module `{alias}` is a public constant whose value did not check; `cave check` on that module reports why"
                    ),
                    json,
                ),
            }
        } else {
            emit_inspect_unresolved(
                symbol,
                "not-public",
                &format!("`{name}` in module `{alias}` is defined but not `pub`"),
                json,
            )
        };
    }
    emit_inspect_unresolved(
        symbol,
        "not-found",
        &format!("no public item `{name}` in module `{alias}`"),
        json,
    )
}

/// `"fields":[{name,type}]` for a struct in a `--inspect` type result.
fn fields_json(fields: &[(String, String)]) -> String {
    let mut o = String::from("\"fields\":[");
    for (i, (n, t)) in fields.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "{{\"name\":\"{}\",\"type\":\"{}\"}}",
            json_escape(n),
            json_escape(t)
        ));
    }
    o.push(']');
    o
}

/// `"variants":[{name,fields:[type]}]` for an enum in a `--inspect` type result.
fn variants_json(variants: &[(String, Vec<String>)]) -> String {
    let mut o = String::from("\"variants\":[");
    for (i, (vn, vf)) in variants.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!("{{\"name\":\"{}\",\"fields\":[", json_escape(vn)));
        for (k, t) in vf.iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            o.push_str(&format!("\"{}\"", json_escape(t)));
        }
        o.push_str("]}");
    }
    o.push(']');
    o
}

fn human_struct(name: &str, fields: &[(String, String)]) -> String {
    let fs = fields
        .iter()
        .map(|(n, t)| format!("{n}: {t}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("struct {name} {{ {fs} }}")
}

fn type_params_json(params: &[String]) -> String {
    let values = params
        .iter()
        .map(|p| format!("\"{}\"", json_escape(p)))
        .collect::<Vec<_>>()
        .join(",");
    format!("\"type_params\":[{values}]")
}

fn human_type_params(params: &[String]) -> String {
    if params.is_empty() {
        String::new()
    } else {
        format!("<{}>", params.join(", "))
    }
}

fn human_enum(name: &str, type_params: &[String], variants: &[(String, Vec<String>)]) -> String {
    let vs = variants
        .iter()
        .map(|(n, f)| {
            if f.is_empty() {
                n.clone()
            } else {
                format!("{n}({})", f.join(", "))
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("enum {name}{} {{ {vs} }}", human_type_params(type_params))
}

/// Emit a `--inspect alias::Type` result for a struct or enum.
#[allow(clippy::too_many_arguments)]
fn emit_inspect_type(
    symbol: &str,
    alias: &str,
    file: &str,
    src: &str,
    fingerprint: &str,
    name_off: u32,
    kind: &str,
    body_json: &str,
    json: bool,
    human: &str,
) -> Result<ExitCode, String> {
    let (line, col) = offset_line_col(src, name_off);
    if json {
        println!(
            "{{\"schema_version\":{INSPECT_SCHEMA_VERSION},\"query\":\"{}\",\"resolved\":true,\"kind\":\"{}\",\"module\":\"{}\",\"source_fingerprint\":\"{fingerprint}\",{},{},\"defined_at\":{{\"file\":\"{}\",\"line\":{line},\"col\":{col}}}}}",
            json_escape(symbol),
            json_escape(kind),
            json_escape(alias),
            body_json,
            doc_json(src, line, col),
            json_escape(file),
        );
    } else {
        println!("{symbol}  (public {kind})");
        println!("  {human}");
        print_doc_human(src, line, col);
        println!("  defined at  {file}:{line}:{col}");
    }
    Ok(ExitCode::SUCCESS)
}

/// Compiler-embedded modules exposed to read-only queries, in inventory order.
const BUILTIN_MODULES: &[(&str, &str)] = &[
    (cave_sema::ARGS_MODULE, cave_sema::ARGS_SOURCE),
    (cave_sema::CRYPTO_MODULE, cave_sema::CRYPTO_SOURCE),
    (cave_sema::DIGEST_MODULE, cave_sema::DIGEST_SOURCE),
    (cave_sema::FS_MODULE, cave_sema::FS_SOURCE),
    (cave_sema::HTTP_MODULE, cave_sema::HTTP_SOURCE),
    (cave_sema::NET_MODULE, cave_sema::NET_SOURCE),
    (cave_sema::PASSWORD_MODULE, cave_sema::PASSWORD_SOURCE),
    (cave_sema::PROC_MODULE, cave_sema::PROC_SOURCE),
    (cave_sema::SQLITE_MODULE, cave_sema::SQLITE_SOURCE),
    (cave_sema::STD_MODULE, cave_sema::STD_SOURCE),
    (cave_sema::TERM_MODULE, cave_sema::TERM_SOURCE),
    (cave_sema::TLS_MODULE, cave_sema::TLS_SOURCE),
];

/// The built-in module names, comma-separated, for discovery in messages.
fn builtin_module_names() -> String {
    BUILTIN_MODULES
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The embedded source of a built-in module (always in scope), or `None`.
fn builtin_module_source(alias: &str) -> Option<&'static str> {
    BUILTIN_MODULES
        .iter()
        .find(|(name, _)| *name == alias)
        .map(|(_, source)| *source)
}

/// The trimmed source text a span covers.
fn span_src(src: &str, span: cave_diagnostics::Span) -> String {
    src.get(span.start as usize..span.end as usize)
        .unwrap_or("")
        .trim()
        .to_string()
}

/// 1-based (line, column in bytes) of a byte offset within `src`.
fn offset_line_col(src: &str, off: u32) -> (u32, u32) {
    let off = (off as usize).min(src.len());
    let before = &src[..off];
    let line = before.bytes().filter(|&b| b == b'\n').count() as u32 + 1;
    let line_start = before.rfind('\n').map(|p| p + 1).unwrap_or(0);
    let col = (off - line_start) as u32 + 1;
    (line, col)
}

/// The doc comment of the declaration whose name is at one-based `line`
/// and byte `col`: the contiguous `///` lines directly above that line, each
/// without `///` and one following space, joined with `\n`. It is `None`
/// unless the declaration starts on the name's line (the text before the
/// name begins with `pub`), so a header split across lines, or a name after
/// a `*/`, never borrows a nearby comment. Read from the source text.
fn doc_above(src: &str, line: u32, col: u32) -> Option<String> {
    doc_above_in(&LineIndex::new(src), line, col)
}

/// The line structure of one source text, built once so per-declaration
/// position and doc-comment lookups in a module listing are not each a scan
/// of the whole file. Lines are split on `\n` exactly as `offset_line_col`
/// and `doc_above` count them.
struct LineIndex<'a> {
    src: &'a str,
    /// Byte offset of the start of each line; `starts[0] == 0`.
    starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    fn new(src: &'a str) -> LineIndex<'a> {
        let mut starts = vec![0];
        starts.extend(src.match_indices('\n').map(|(i, _)| i + 1));
        LineIndex { src, starts }
    }

    /// The same one-based `(line, byte col)` as `offset_line_col`.
    fn line_col(&self, off: u32) -> (u32, u32) {
        let off = (off as usize).min(self.src.len());
        // The last line start at or before `off`.
        let i = self.starts.partition_point(|&s| s <= off) - 1;
        (i as u32 + 1, (off - self.starts[i]) as u32 + 1)
    }

    /// Zero-based line `i`, without its `\n`.
    fn line(&self, i: usize) -> Option<&'a str> {
        let start = *self.starts.get(i)?;
        let end = self
            .starts
            .get(i + 1)
            .map(|n| n - 1)
            .unwrap_or(self.src.len());
        self.src.get(start..end)
    }
}

/// `doc_above` over a prebuilt `LineIndex`.
fn doc_above_in(ix: &LineIndex, line: u32, col: u32) -> Option<String> {
    let mut i = (line as usize).checked_sub(1)?;
    let decl = ix.line(i)?;
    let before = decl.get(..(col as usize).checked_sub(1)?)?;
    if !before.trim_start().starts_with("pub") {
        return None;
    }
    let mut docs: Vec<&str> = Vec::new();
    while i > 0 {
        let above = ix.line(i - 1)?.trim_start();
        let Some(rest) = above.strip_prefix("///") else {
            break;
        };
        // `////` is an ordinary comment, not a doc comment.
        if rest.starts_with('/') {
            break;
        }
        let rest = rest.strip_suffix('\r').unwrap_or(rest);
        docs.push(rest.strip_prefix(' ').unwrap_or(rest));
        i -= 1;
    }
    if docs.is_empty() {
        return None;
    }
    docs.reverse();
    Some(docs.join("\n"))
}

/// `"doc":"…"`, or `"doc":null` when there is no doc comment.
fn doc_json(src: &str, line: u32, col: u32) -> String {
    doc_json_in(&LineIndex::new(src), line, col)
}

/// `doc_json` over a prebuilt `LineIndex`.
fn doc_json_in(ix: &LineIndex, line: u32, col: u32) -> String {
    match doc_above_in(ix, line, col) {
        Some(d) => format!("\"doc\":\"{}\"", json_escape(&d)),
        None => "\"doc\":null".to_string(),
    }
}

/// Print a doc comment under a human-readable declaration, escaped.
fn print_doc_human(src: &str, line: u32, col: u32) {
    if let Some(d) = doc_above(src, line, col) {
        for l in d.split('\n') {
            println!("  doc         {}", render_untrusted(l));
        }
    }
}

/// Reconstruct a one-line signature from resolved parts.
fn render_signature(
    kw: &str,
    name: &str,
    generics: &[String],
    params: &[(String, String)],
    ret: Option<&str>,
    extern_abi: Option<&str>,
) -> String {
    let mut s = String::new();
    if let Some(abi) = extern_abi {
        s.push_str(&format!("extern \"{abi}\" "));
    }
    s.push_str(kw);
    s.push(' ');
    s.push_str(name);
    if !generics.is_empty() {
        s.push('<');
        s.push_str(&generics.join(", "));
        s.push('>');
    }
    s.push('(');
    s.push_str(
        &params
            .iter()
            .map(|(n, t)| format!("{n}: {t}"))
            .collect::<Vec<_>>()
            .join(", "),
    );
    s.push(')');
    if let Some(r) = ret {
        s.push_str(&format!(" -> {r}"));
    }
    s
}

/// Escape a string for a JSON double-quoted value.
fn json_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

/// Render untrusted text for a single-line stderr diagnostic.
///
/// Diagnostic messages echo caller-supplied text — today an unknown command
/// name, and (when manifest verification resumes) paths and echoed manifest
/// fields. Left raw, such text could forge extra terminal lines, move the
/// cursor, or — through Unicode bidirectional controls — visually reorder the
/// surrounding message. Every character that could do so is replaced with a
/// visible ASCII escape (`\u{XXXX}`, lowercase hex) so one diagnostic stays one
/// honest line; ordinary printable Unicode is left legible. This is a display
/// boundary only — it does not validate or interpret the text.
///
/// Escaped: C0 controls (U+0000–U+001F), DEL (U+007F), C1 controls
/// (U+0080–U+009F), the line/paragraph separators U+2028/U+2029, and every
/// Unicode `Bidi_Control` character (see [`is_bidi_control`]).
fn render_untrusted(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        let cp = c as u32;
        let unsafe_char = cp < 0x20                 // C0 controls
            || cp == 0x7f                           // DEL
            || (0x80..=0x9f).contains(&cp)          // C1 controls
            || cp == 0x2028                         // LINE SEPARATOR
            || cp == 0x2029                         // PARAGRAPH SEPARATOR
            || is_bidi_control(cp); // bidirectional reordering
        if unsafe_char {
            o.push_str(&format!("\\u{{{cp:04x}}}"));
        } else {
            o.push(c);
        }
    }
    o
}

/// The Unicode `Bidi_Control` characters: U+061C (ARABIC LETTER MARK), U+200E/
/// U+200F (LEFT-TO-RIGHT / RIGHT-TO-LEFT MARK), U+202A–U+202E (the embedding and
/// override controls) and U+2066–U+2069 (the isolate controls). Echoed raw into a
/// diagnostic these can reorder its visible text, so they are escaped.
fn is_bidi_control(cp: u32) -> bool {
    matches!(cp, 0x061c | 0x200e | 0x200f | 0x202a..=0x202e | 0x2066..=0x2069)
}

#[allow(clippy::too_many_arguments)]
fn emit_inspect_fn(
    symbol: &str,
    alias: &str,
    file: &str,
    src: &str,
    fingerprint: &str,
    name_off: u32,
    kind: &str,
    sig: &str,
    type_params: &[String],
    params: &[(String, String)],
    ret: Option<String>,
    json: bool,
) -> Result<ExitCode, String> {
    let (line, col) = offset_line_col(src, name_off);
    if json {
        let mut o = String::new();
        o.push_str(&format!(
            "{{\"schema_version\":{INSPECT_SCHEMA_VERSION},\"query\":\"{}\",\"resolved\":true,\"kind\":\"{}\",\"module\":\"{}\",\"source_fingerprint\":\"{fingerprint}\",\"signature\":\"{}\",{},\"params\":[",
            json_escape(symbol),
            json_escape(kind),
            json_escape(alias),
            json_escape(sig),
            type_params_json(type_params),
        ));
        for (i, (n, t)) in params.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "{{\"name\":\"{}\",\"type\":\"{}\"}}",
                json_escape(n),
                json_escape(t)
            ));
        }
        o.push(']');
        match &ret {
            Some(r) => o.push_str(&format!(",\"ret\":\"{}\"", json_escape(r))),
            None => o.push_str(",\"ret\":null"),
        }
        o.push_str(&format!(
            ",{},\"defined_at\":{{\"file\":\"{}\",\"line\":{line},\"col\":{col}}}}}",
            doc_json(src, line, col),
            json_escape(file)
        ));
        println!("{o}");
    } else {
        println!("{symbol}  (public {kind})");
        println!("  signature   {sig}");
        print_doc_human(src, line, col);
        println!("  defined at  {file}:{line}:{col}");
    }
    Ok(ExitCode::SUCCESS)
}

/// The `--export` reason for a public constant (ADR 0234). `--inspect` of a
/// module replaces it with the checked constant.
const CONST_NOT_IN_MANIFEST: &str =
    "a public constant (ADR 0234) is not yet described by the API manifest";

/// A public constant as the checker computed it (ADR 0234): its bare name,
/// checked type (as Cave writes it) and value.
struct InspectConst {
    name: String,
    ty: String,
    value: cave_sema::ConstValue,
}

/// The path a build loads module `alias` from: its selected package root
/// and entry, not the canonical (symlink-resolved) file, so a symlinked
/// module keeps the importer-side directory and name its imports resolve
/// from. `None` for a built-in module, which has no file.
fn module_load_path(alias: &str, binding: &ModBinding) -> Option<PathBuf> {
    if builtin_module_source(alias).is_some() {
        return None;
    }
    Some(binding.root.join(&binding.entry))
}

/// The constants of the module loaded from `module_file` whose own check
/// succeeded, by bare name. The module is loaded as an entry with the
/// caller's bindings, so its imports resolve as a build resolves them (the
/// scoped `--dep-edge` keys are the importer's directory) and a constant
/// that uses another module's constant gets that constant's value. Errors
/// elsewhere in the module do not hide a constant that checked. A built-in
/// module (`None`) has none.
///
/// Also the checked value of each constant the module uses as an array
/// length (ADR 0241), by the start of the name's span in the module's
/// source: a constant of an integer type whose value is a valid length,
/// declared once, and the module's own or `pub` (a private import is
/// E0602, so its length is not described).
///
/// `expected_src` is the source the caller parsed: if the file changed
/// before it was loaded again, nothing is reported, so spans and values
/// always describe one snapshot.
fn checked_module_consts(
    module_file: Option<&Path>,
    expected_src: &str,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
) -> (Vec<InspectConst>, std::collections::HashMap<u32, u64>) {
    let mut lens = std::collections::HashMap::new();
    let Some(module_file) = module_file else {
        return (Vec::new(), lens);
    };
    let Ok(fe) = frontend_with(module_file, deps, dep_edges, None) else {
        return (Vec::new(), lens);
    };
    let Some(entry) = fe
        .workspace
        .modules
        .iter()
        .find(|m| m.resolved_by == "entry")
    else {
        return (Vec::new(), lens);
    };
    if entry.src != expected_src {
        return (Vec::new(), lens);
    }
    let own = format!("{}::", entry.qual);
    // The entry's spans start at 0; another module's start past its end.
    for (span, q) in &fe.const_refs {
        if span.end as usize > entry.src.len() {
            continue;
        }
        let mut decls = fe.const_decls.iter().filter(|(n, _)| n == q);
        let usable = match (decls.next(), decls.next()) {
            (Some((_, is_pub)), None) => *is_pub || q.starts_with(&own),
            _ => false,
        };
        if !usable {
            continue;
        }
        let value = fe
            .consts
            .iter()
            .find(|c| c.name == *q)
            .and_then(|c| match c.value {
                cave_sema::ConstValue::Int(n) if (1..=4_294_967_295).contains(&n) => Some(n as u64),
                _ => None,
            });
        if let Some(n) = value {
            lens.insert(span.start, n);
        }
    }
    let prefix = format!("{}::", entry.qual);
    let consts = fe
        .consts
        .iter()
        .filter_map(|c| {
            let name = c.name.strip_prefix(&prefix)?;
            if name.contains("::") {
                return None;
            }
            Some(InspectConst {
                name: name.to_string(),
                ty: c.ty.to_string(),
                value: c.value,
            })
        })
        .collect();
    (consts, lens)
}

/// A constant's value as `print` writes it: an integer in decimal, `true`
/// or `false`, an `f64` in its shortest round-trip form (ADR 0195).
fn const_value_text(v: &cave_sema::ConstValue) -> String {
    match *v {
        cave_sema::ConstValue::Int(n) => n.to_string(),
        cave_sema::ConstValue::Bool(b) => b.to_string(),
        cave_sema::ConstValue::Float(bits) => cave_ir::interp::fmt_f64(f64::from_bits(bits)),
    }
}

fn emit_inspect_unresolved(
    symbol: &str,
    reason: &str,
    detail: &str,
    json: bool,
) -> Result<ExitCode, String> {
    if json {
        println!(
            "{{\"schema_version\":{INSPECT_SCHEMA_VERSION},\"query\":\"{}\",\"resolved\":false,\"reason\":\"{}\",\"detail\":\"{}\"}}",
            json_escape(symbol),
            json_escape(reason),
            json_escape(detail),
        );
    } else {
        println!("{symbol}  not resolved ({reason})");
        println!("  {detail}");
    }
    Ok(ExitCode::SUCCESS)
}

/// One public function in a module listing.
struct ApiFn {
    name: String,
    kind: &'static str,
    sig: String,
    type_params: Vec<String>,
    params: Vec<(String, String)>,
    ret: Option<String>,
    line: u32,
    col: u32,
}
/// One public struct in a module listing.
struct ApiStruct {
    name: String,
    /// Type parameters of a generic struct (ADR 0182); empty otherwise.
    type_params: Vec<String>,
    fields: Vec<(String, String)>,
    line: u32,
    col: u32,
}
/// One public enum in a module listing (each variant: name + positional field types).
struct ApiEnum {
    name: String,
    type_params: Vec<String>,
    variants: Vec<(String, Vec<String>)>,
    line: u32,
    col: u32,
}

/// Inspect a whole module: list its public functions, structs, and enums in
/// deterministic order (functions/structs/enums each sorted by name; struct fields
/// and enum variants in declaration order). Private helpers are excluded; a
/// declaration whose type could not be rendered is reported in `unsupported`.
fn inspect_module(
    entry: &Path,
    alias: &str,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
    json: bool,
) -> Result<ExitCode, String> {
    let (src, binding) = match resolve_module(entry, alias, deps, dep_edges) {
        ModResolve::Found { src, binding } => (src, binding),
        ModResolve::Unresolved { reason, detail } => {
            return emit_inspect_unresolved(alias, reason, &detail, json);
        }
    };
    let file_display = binding.canonical.display().to_string();
    let load_path = module_load_path(alias, &binding);
    let mut diags = Diagnostics::new();
    let module = cave_syntax::parse(&src, &mut diags);
    if diags
        .iter()
        .any(|d| d.severity == cave_diagnostics::Severity::Error)
    {
        return emit_inspect_unresolved(
            alias,
            "module-parse-error",
            &format!("module `{alias}` (`{file_display}`) did not parse"),
            json,
        );
    }

    let fingerprint = format!("fnv1a64:{}", fnv1a64_hex(src.as_bytes()));
    // The module is checked only when it has a public constant or a public
    // item with a named array length (ADR 0246).
    let named = module
        .functions
        .iter()
        .filter(|f| f.is_pub)
        .map(|f| &f.name)
        .chain(module.externs.iter().filter(|e| e.is_pub).map(|e| &e.name))
        .chain(module.structs.iter().filter(|d| d.is_pub).map(|d| &d.name))
        .chain(module.enums.iter().filter(|d| d.is_pub).map(|d| &d.name))
        .any(|n| item_has_named_len(&module, n));
    let has_consts = module.consts.iter().any(|c| c.is_pub);
    let (checked, lens) = if named || has_consts {
        checked_module_consts(load_path.as_deref(), &src, deps, dep_edges)
    } else {
        (Vec::new(), std::collections::HashMap::new())
    };
    let (funcs, structs, enums, mut unsupported) =
        collect_public_api_mode(&src, &module, &LenMode::Checked(&lens));
    // Public constants (ADR 0234), by the checker's type and value; one
    // whose value did not check stays unsupported, with that reason.
    let mut consts: Vec<(InspectConst, u32, u32)> = Vec::new();
    if has_consts {
        unsupported.retain(|(_, r)| r != CONST_NOT_IN_MANIFEST);
        for c in module.consts.iter().filter(|c| c.is_pub) {
            // A repeated name is E0201: neither declaration is described.
            let repeated = module.consts.iter().filter(|k| k.name == c.name).count() > 1;
            match checked.iter().find(|k| k.name == c.name && !repeated) {
                Some(k) => {
                    let (line, col) = offset_line_col(&src, c.name_span.start);
                    consts.push((
                        InspectConst {
                            name: k.name.clone(),
                            ty: k.ty.clone(),
                            value: k.value,
                        },
                        line,
                        col,
                    ));
                }
                None => unsupported.push((
                    c.name.clone(),
                    "a public constant whose value did not check".into(),
                )),
            }
        }
        consts.sort_by(|a, b| a.0.name.cmp(&b.0.name).then(a.1.cmp(&b.1)));
        unsupported.sort();
    }
    emit_inspect_module(
        alias,
        &file_display,
        &src,
        &fingerprint,
        &funcs,
        &structs,
        &enums,
        &consts,
        &unsupported,
        json,
    );
    Ok(ExitCode::SUCCESS)
}

/// A module's collected public API: functions, structs, enums, and the names of any
/// declarations whose shape could not be rendered (with a reason).
type PublicApi = (
    Vec<ApiFn>,
    Vec<ApiStruct>,
    Vec<ApiEnum>,
    Vec<(String, String)>,
);

/// Whether a type names a constant as an array length (ADR 0241). Such a
/// type is rendered from source as `[u8; LEN]`, which hides the length (and
/// may name a private constant), so the item is not described yet.
fn named_len(t: &cave_syntax::ast::TypeExpr) -> bool {
    use cave_syntax::ast::TypeExprKind;
    match &t.kind {
        TypeExprKind::ArrayNamed(..) => true,
        TypeExprKind::Array(e, _) | TypeExprKind::Seq(e) => named_len(e),
        TypeExprKind::Ref { inner, .. } => named_len(inner),
        TypeExprKind::App { base, args } => named_len(base) || args.iter().any(named_len),
        TypeExprKind::Name(_) | TypeExprKind::Qualified { .. } => false,
    }
}

/// Whether public item `name` of `module` has a type with a named array
/// length (ADR 0241).
fn item_has_named_len(module: &cave_syntax::ast::Module, name: &str) -> bool {
    let sig = |params: &[cave_syntax::ast::Param], ret: &Option<cave_syntax::ast::TypeExpr>| {
        params.iter().any(|p| named_len(&p.ty)) || ret.as_ref().is_some_and(named_len)
    };
    module
        .functions
        .iter()
        .any(|f| f.name == name && sig(&f.params, &f.ret))
        || module
            .externs
            .iter()
            .any(|e| e.name == name && sig(&e.params, &e.ret))
        || module
            .structs
            .iter()
            .any(|d| d.name == name && d.fields.iter().any(|fd| named_len(&fd.ty)))
        || module
            .enums
            .iter()
            .any(|d| d.name == name && d.variants.iter().any(|v| v.fields.iter().any(named_len)))
}

/// Collect a module's public functions, structs, and enums from its parsed AST,
/// in deterministic order (each category sorted by name; fields/variants in
/// declaration order). Shared by `inspect alias` and the exported API manifest.
fn collect_public_api(src: &str, module: &cave_syntax::ast::Module) -> PublicApi {
    collect_public_api_mode(src, module, &LenMode::Unsupported)
}

/// How the API collector renders a type that names a constant as an array
/// length (ADR 0241).
enum LenMode<'a> {
    /// The item is listed as unsupported, so `api-diff` refuses instead of
    /// missing a changed length (the manifest).
    Unsupported,
    /// As written (`[u8; LEN]`): for reading (the context bundle, the
    /// workspace graph), never for a manifest that `api-diff` compares.
    AsWritten,
    /// With each length replaced by its checked value (`[u8; 4096]`), from
    /// the length's span start (`checked_lengths`); an item with a length
    /// not in the map is listed as unsupported (`--inspect`, ADR 0246).
    Checked(&'a std::collections::HashMap<u32, u64>),
}

/// A type, under `mode` for a named array length (ADR 0241): `None` when
/// the item cannot be described (see `LenMode`). A type with no named
/// length is as written; one with a named length is rendered from its
/// syntax with each length's checked value (`[u8; 4096]`), so no comment
/// or name from the source survives.
fn render_type(src: &str, t: &cave_syntax::ast::TypeExpr, mode: &LenMode) -> Option<String> {
    if !named_len(t) {
        return Some(span_src(src, t.span));
    }
    match mode {
        LenMode::Unsupported => None,
        LenMode::AsWritten => Some(span_src(src, t.span)),
        LenMode::Checked(lens) => checked_type_text(t, lens),
    }
}

/// `t` in canonical form, each named array length replaced by its checked
/// value from `lens` (by the name's span start); `None` if one is missing.
fn checked_type_text(
    t: &cave_syntax::ast::TypeExpr,
    lens: &std::collections::HashMap<u32, u64>,
) -> Option<String> {
    use cave_syntax::ast::TypeExprKind;
    Some(match &t.kind {
        TypeExprKind::Name(n) => n.clone(),
        TypeExprKind::Qualified { module, name } => format!("{module}::{name}"),
        TypeExprKind::App { base, args } => {
            let args: Option<Vec<String>> =
                args.iter().map(|a| checked_type_text(a, lens)).collect();
            format!("{}<{}>", checked_type_text(base, lens)?, args?.join(", "))
        }
        TypeExprKind::Array(e, n) => format!("[{}; {n}]", checked_type_text(e, lens)?),
        TypeExprKind::ArrayNamed(e, _, span) => {
            format!(
                "[{}; {}]",
                checked_type_text(e, lens)?,
                lens.get(&span.start)?
            )
        }
        TypeExprKind::Seq(e) => format!("[{}]", checked_type_text(e, lens)?),
        TypeExprKind::Ref { mutable, inner } => format!(
            "&{}{}",
            if *mutable { "mut " } else { "" },
            checked_type_text(inner, lens)?
        ),
    })
}

/// `collect_public_api` with an explicit `LenMode` for types that name a
/// constant as an array length (ADR 0241).
fn collect_public_api_mode(
    src: &str,
    module: &cave_syntax::ast::Module,
    mode: &LenMode,
) -> PublicApi {
    let named_len_reason = match mode {
        LenMode::Checked(_) => {
            "a type uses a constant as an array length (ADR 0241) whose value did not check"
        }
        _ => {
            "a type uses a constant as an array length (ADR 0241), not yet described by the API manifest"
        }
    };
    let ty = |t: &cave_syntax::ast::TypeExpr| render_type(src, t, mode);
    let ix = LineIndex::new(src);
    let mut funcs: Vec<ApiFn> = Vec::new();
    let mut structs: Vec<ApiStruct> = Vec::new();
    let mut enums: Vec<ApiEnum> = Vec::new();
    let mut unsupported: Vec<(String, String)> = Vec::new();

    for f in module.functions.iter().filter(|f| f.is_pub) {
        let params: Option<Vec<(String, String)>> = f
            .params
            .iter()
            .map(|p| Some((p.name.clone(), ty(&p.ty)?)))
            .collect();
        let ret = f.ret.as_ref().map(ty);
        let (Some(params), None | Some(Some(_))) = (params, &ret) else {
            unsupported.push((f.name.clone(), named_len_reason.into()));
            continue;
        };
        let ret = ret.flatten();
        if params.iter().any(|(_, t)| t.is_empty()) || ret.as_deref() == Some("") {
            unsupported.push((
                f.name.clone(),
                "a parameter or return type could not be rendered".into(),
            ));
            continue;
        }
        let generics: Vec<String> = f.type_params.iter().map(|g| g.name.clone()).collect();
        let sig = render_signature("fn", &f.name, &generics, &params, ret.as_deref(), None);
        let (line, col) = ix.line_col(f.name_span.start);
        funcs.push(ApiFn {
            name: f.name.clone(),
            kind: "fn",
            sig,
            type_params: generics,
            params,
            ret,
            line,
            col,
        });
    }
    for e in module.externs.iter().filter(|e| e.is_pub) {
        let params: Option<Vec<(String, String)>> = e
            .params
            .iter()
            .map(|p| Some((p.name.clone(), ty(&p.ty)?)))
            .collect();
        let ret = e.ret.as_ref().map(ty);
        let (Some(params), None | Some(Some(_))) = (params, &ret) else {
            unsupported.push((e.name.clone(), named_len_reason.into()));
            continue;
        };
        let ret = ret.flatten();
        let sig = render_signature("fn", &e.name, &[], &params, ret.as_deref(), Some(&e.abi));
        let (line, col) = ix.line_col(e.name_span.start);
        funcs.push(ApiFn {
            name: e.name.clone(),
            kind: "extern-fn",
            sig,
            type_params: Vec::new(),
            params,
            ret,
            line,
            col,
        });
    }
    for s in module.structs.iter().filter(|s| s.is_pub) {
        let fields: Option<Vec<(String, String)>> = s
            .fields
            .iter()
            .map(|fd| Some((fd.name.clone(), ty(&fd.ty)?)))
            .collect();
        let Some(fields) = fields else {
            unsupported.push((s.name.clone(), named_len_reason.into()));
            continue;
        };
        let (line, col) = ix.line_col(s.name_span.start);
        structs.push(ApiStruct {
            name: s.name.clone(),
            type_params: s.type_params.iter().map(|p| p.name.clone()).collect(),
            fields,
            line,
            col,
        });
    }
    for en in module.enums.iter().filter(|e| e.is_pub) {
        let variants: Option<Vec<(String, Vec<String>)>> = en
            .variants
            .iter()
            .map(|v| {
                Some((
                    v.name.clone(),
                    v.fields.iter().map(ty).collect::<Option<_>>()?,
                ))
            })
            .collect();
        let Some(variants) = variants else {
            unsupported.push((en.name.clone(), named_len_reason.into()));
            continue;
        };
        let (line, col) = ix.line_col(en.name_span.start);
        enums.push(ApiEnum {
            name: en.name.clone(),
            type_params: en.type_params.iter().map(|p| p.name.clone()).collect(),
            variants,
            line,
            col,
        });
    }
    // ADR 0234: public constants are not in the manifest schema yet. List
    // each as unsupported, so `--export` says so and `api-diff` (which needs
    // an empty `unsupported` array) refuses instead of missing a change.
    for c in module.consts.iter().filter(|c| c.is_pub) {
        unsupported.push((c.name.clone(), CONST_NOT_IN_MANIFEST.into()));
    }
    funcs.sort_by(|a, b| a.name.cmp(&b.name));
    structs.sort_by(|a, b| a.name.cmp(&b.name));
    enums.sort_by(|a, b| a.name.cmp(&b.name));
    (funcs, structs, enums, unsupported)
}

/// Schema version for the exported API manifest (A2, ADR 0088).
const MANIFEST_SCHEMA_VERSION: u32 = 1;

/// JSON object for one public function (`base` = the source file's basename). Shared
/// by the exported manifest and the context bundle so their shapes never diverge.
fn api_fn_json(base: &str, f: &ApiFn) -> String {
    let mut o = format!(
        "{{\"name\":\"{}\",\"kind\":\"{}\",\"signature\":\"{}\",{},\"params\":[",
        json_escape(&f.name),
        json_escape(f.kind),
        json_escape(&f.sig),
        type_params_json(&f.type_params),
    );
    for (j, (n, t)) in f.params.iter().enumerate() {
        if j > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "{{\"name\":\"{}\",\"type\":\"{}\"}}",
            json_escape(n),
            json_escape(t)
        ));
    }
    o.push(']');
    match &f.ret {
        Some(r) => o.push_str(&format!(",\"ret\":\"{}\"", json_escape(r))),
        None => o.push_str(",\"ret\":null"),
    }
    o.push_str(&format!(
        ",\"defined_at\":{{\"file\":\"{}\",\"line\":{},\"col\":{}}}}}",
        json_escape(base),
        f.line,
        f.col
    ));
    o
}

/// JSON object for one public struct.
fn api_struct_json(base: &str, s: &ApiStruct) -> String {
    let mut o = format!("{{\"name\":\"{}\",", json_escape(&s.name));
    if !s.type_params.is_empty() {
        o.push_str(&type_params_json(&s.type_params));
        o.push(',');
    }
    o.push_str("\"fields\":[");
    for (j, (n, t)) in s.fields.iter().enumerate() {
        if j > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "{{\"name\":\"{}\",\"type\":\"{}\"}}",
            json_escape(n),
            json_escape(t)
        ));
    }
    o.push_str(&format!(
        "],\"defined_at\":{{\"file\":\"{}\",\"line\":{},\"col\":{}}}}}",
        json_escape(base),
        s.line,
        s.col
    ));
    o
}

/// JSON object for one public enum.
fn api_enum_json(base: &str, e: &ApiEnum) -> String {
    let mut o = format!(
        "{{\"name\":\"{}\",{},\"variants\":[",
        json_escape(&e.name),
        type_params_json(&e.type_params)
    );
    for (j, (vn, vf)) in e.variants.iter().enumerate() {
        if j > 0 {
            o.push(',');
        }
        o.push_str(&format!("{{\"name\":\"{}\",\"fields\":[", json_escape(vn)));
        for (k, t) in vf.iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            o.push_str(&format!("\"{}\"", json_escape(t)));
        }
        o.push_str("]}");
    }
    o.push_str(&format!(
        "],\"defined_at\":{{\"file\":\"{}\",\"line\":{},\"col\":{}}}}}",
        json_escape(base),
        e.line,
        e.col
    ));
    o
}

/// Export a package module's public API as a deterministic, self-contained manifest
/// (A2): the same facts `--inspect alias` reports, but framed as a durable artifact —
/// stable relative source paths (the module file's basename, not a machine path), a
/// `source_fingerprint` (fnv1a64 of the module source) so an offline consumer knows
/// which snapshot it describes and can detect staleness, and byte-identical output on
/// regeneration from unchanged input.
fn export_manifest(
    entry: &Path,
    alias: &str,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
) -> Result<ExitCode, String> {
    let (src, file_display) = match resolve_module(entry, alias, deps, dep_edges) {
        ModResolve::Found { src, binding } => (src, binding.canonical.display().to_string()),
        ModResolve::Unresolved { reason, detail } => {
            // Emit a resolved:false manifest so an offline consumer gets a definitive,
            // machine-readable answer rather than nothing.
            println!(
                "{{\"schema_version\":{MANIFEST_SCHEMA_VERSION},\"kind\":\"api-manifest\",\"package\":\"{}\",\"resolved\":false,\"reason\":\"{}\",\"detail\":\"{}\"}}",
                json_escape(alias),
                json_escape(reason),
                json_escape(&detail),
            );
            return Ok(ExitCode::SUCCESS);
        }
    };
    let mut diags = Diagnostics::new();
    let module = cave_syntax::parse(&src, &mut diags);
    if diags
        .iter()
        .any(|d| d.severity == cave_diagnostics::Severity::Error)
    {
        return Err(format!("module `{alias}` (`{file_display}`) did not parse"));
    }
    let (funcs, structs, enums, unsupported) = collect_public_api(&src, &module);
    // Stable source location: the module file's basename, not the absolute path, so
    // the manifest's bytes do not depend on where it was generated.
    let base = std::path::Path::new(&file_display)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&file_display)
        .to_string();
    let fp = fnv1a64_hex(src.as_bytes());

    let mut o = String::new();
    o.push_str(&format!(
        "{{\"schema_version\":{MANIFEST_SCHEMA_VERSION},\"kind\":\"api-manifest\",\"package\":\"{}\",\"resolved\":true,\"source_file\":\"{}\",\"source_fingerprint\":\"fnv1a64:{fp}\",\"functions\":[",
        json_escape(alias),
        json_escape(&base),
    ));
    for (i, f) in funcs.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&api_fn_json(&base, f));
    }
    o.push_str("],\"structs\":[");
    for (i, s) in structs.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&api_struct_json(&base, s));
    }
    o.push_str("],\"enums\":[");
    for (i, e) in enums.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&api_enum_json(&base, e));
    }
    o.push_str("],\"unsupported\":[");
    for (i, (n, r)) in unsupported.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "{{\"name\":\"{}\",\"reason\":\"{}\"}}",
            json_escape(n),
            json_escape(r)
        ));
    }
    o.push_str("]}");
    println!("{o}");
    Ok(ExitCode::SUCCESS)
}

/// The file of the module whose workspace-graph `id` is given, from one load
/// of `entry` (A2, ADR 0106). A module-scoped query then resolves its alias
/// with that file as the caller, by the loader's own rules (ADR 0095): the
/// module's scoped `--dep-edge` bindings, the global `--dep`s, and its
/// siblings. The id must name a module this load reaches. A built-in module
/// has no package scope, so it cannot be a scope.
fn module_scope(
    entry: &Path,
    id: &str,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
) -> Result<PathBuf, String> {
    let fe = frontend_with(entry, deps, dep_edges, None)?;
    let Some(m) = fe.workspace.modules.iter().find(|m| m.qual == id) else {
        return Err(format!(
            "`--from {id}`: no module with that id in this load (see `--workspace`)"
        ));
    };
    if m.resolved_by == "built-in" {
        return Err(format!(
            "`--from {id}`: a built-in module has no package scope; query its alias from the entry"
        ));
    }
    Ok(PathBuf::from(&m.file))
}

/// Schema version for the workspace graph (A2, ADR 0096).
const WORKSPACE_SCHEMA_VERSION: u32 = 1;

/// The workspace graph (A2, ADR 0096): every module one load of `entry`
/// reaches, in load order, with how its alias was resolved, its file, source
/// fingerprint and public item names, plus every import binding. The facts come
/// from the build's own loader, so they cannot disagree with a build. The
/// graph is reported even when the program has errors (their count is
/// included); it builds nothing.
fn run_workspace(
    entry: &Path,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
) -> Result<ExitCode, String> {
    let fe = frontend_with(entry, deps, dep_edges, None)?;
    let names = |items: &mut dyn Iterator<Item = String>| {
        let quoted: Vec<String> = items.map(|n| format!("\"{}\"", json_escape(&n))).collect();
        format!("[{}]", quoted.join(","))
    };
    let mut o = format!(
        "{{\"schema_version\":{WORKSPACE_SCHEMA_VERSION},\"kind\":\"workspace-graph\",\"entry\":\"{}\",\"errors\":{},\"modules\":[",
        json_escape(&entry.display().to_string()),
        count_errors(&fe.diags),
    );
    for (i, m) in fe.workspace.modules.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let mut diags = Diagnostics::new();
        let ast = cave_syntax::parse(&m.src, &mut diags);
        let parsed = !diags
            .iter()
            .any(|d| d.severity == cave_diagnostics::Severity::Error);
        o.push_str(&format!(
            "{{\"id\":\"{}\",\"name\":\"{}\",\"resolved_by\":\"{}\",\"file\":\"{}\",\"source_fingerprint\":\"fnv1a64:{}\",\"parsed\":{parsed},",
            json_escape(&m.qual),
            json_escape(&m.name),
            m.resolved_by,
            json_escape(&m.file),
            fnv1a64_hex(m.src.as_bytes()),
        ));
        if parsed {
            // Every `pub fn` name, including one whose signature cannot be
            // rendered (`--export` lists it as unsupported): this is a name list.
            // A named array length (ADR 0241) is rendered from source here; a
            // public constant (ADR 0234), also unsupported, is not a function:
            // it is listed under `constants`.
            let (funcs, structs, enums, unsupported) =
                collect_public_api_mode(&m.src, &ast, &LenMode::AsWritten);
            let mut fn_names: Vec<String> = funcs
                .iter()
                .map(|f| f.name.clone())
                .chain(
                    unsupported
                        .into_iter()
                        .map(|(n, _)| n)
                        .filter(|n| !ast.consts.iter().any(|c| c.name == *n)),
                )
                .collect();
            fn_names.sort();
            // Public constants (ADR 0234), by name; a private one is not
            // listed (owner ruling at adoption, 2026-12-14).
            let mut const_names: Vec<String> = ast
                .consts
                .iter()
                .filter(|c| c.is_pub)
                .map(|c| c.name.clone())
                .collect();
            // Sorted, and (as the other lists) not de-duplicated: a repeated
            // name is E0201.
            const_names.sort();
            o.push_str(&format!(
                "\"public\":{{\"functions\":{},\"structs\":{},\"enums\":{},\"constants\":{}}}}}",
                names(&mut fn_names.into_iter()),
                names(&mut structs.iter().map(|s| s.name.clone())),
                names(&mut enums.iter().map(|e| e.name.clone())),
                names(&mut const_names.into_iter()),
            ));
        } else {
            o.push_str("\"public\":null}");
        }
    }
    o.push_str("],\"imports\":[");
    for (i, (from, alias, to)) in fe.workspace.imports.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "{{\"from\":\"{}\",\"alias\":\"{}\",\"to\":\"{}\"}}",
            json_escape(from),
            json_escape(alias),
            json_escape(to),
        ));
    }
    o.push_str("]}");
    println!("{o}");
    Ok(ExitCode::SUCCESS)
}

/// Schema version for the task-scoped context bundle (A2, ADR 0090).
const CONTEXT_SCHEMA_VERSION: u32 = 1;

/// Everything fixed about one resolved context response except the page length
/// and the echoed budget. A single `render` produces the payload and every size
/// decision is derived from it, so calculated and rendered bytes cannot diverge.
struct ContextShape<'a> {
    alias: &'a str,
    root: &'a str,
    base: &'a str,
    fp: &'a str,
    total: usize,
    offset: usize,
    /// Qualified type paths (`module::Type`) the module's public API uses,
    /// sorted. The same on every page, so page planning counts it exactly.
    external: &'a [String],
    /// Public items the bundle does not describe yet (a public constant,
    /// ADR 0234; a signature that cannot be rendered), with the reason, in
    /// the manifest's order. The same on every page; never paged.
    undescribed: &'a [(String, String)],
}

/// The qualified type paths (`a::B`, `a::b::C`) written in the given type
/// strings, deduplicated and sorted. A type in another module appears this
/// way in a signature, as written in the declaring module's scope, or as a
/// bare name the module imported (`use money::Amount`, then `Amount`), which
/// `imports` maps to its path.
fn qualified_type_paths<'a>(
    types: impl Iterator<Item = &'a str>,
    imports: &std::collections::HashMap<&str, String>,
) -> Vec<String> {
    let mut out = std::collections::BTreeSet::new();
    for t in types {
        let b = t.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i].is_ascii_alphabetic() || b[i] == b'_' {
                let start = i;
                while i < b.len()
                    && (b[i].is_ascii_alphanumeric()
                        || b[i] == b'_'
                        || (b[i] == b':' && b.get(i + 1) == Some(&b':')))
                {
                    i += if b[i] == b':' { 2 } else { 1 };
                }
                let path = t[start..i].trim_end_matches(':');
                if path.contains("::") {
                    out.insert(path.to_string());
                } else if let Some(full) = imports.get(path) {
                    out.insert(full.clone());
                }
            } else {
                i += 1;
            }
        }
    }
    out.into_iter().collect()
}

impl ContextShape<'_> {
    /// The exact JSON payload (without the trailing newline) for a page of
    /// `returned` declarations whose serialized fragments are `frags`.
    fn render(&self, budget: Option<usize>, frags: &[&str], returned: usize) -> String {
        let (alias, total, offset, fp) = (self.alias, self.total, self.offset, self.fp);
        let end = offset + returned;
        let complete = end >= total;
        let next_offset = if complete { None } else { Some(end) };
        let omitted_count = total - end;
        let mut o = format!(
            "{{\"schema_version\":{CONTEXT_SCHEMA_VERSION},\"kind\":\"context-bundle\",\"task_dep\":\"{}\",\"resolved\":true,\"binding\":{{\"alias\":\"{}\",\"root\":\"{}\",\"source_file\":\"{}\"}},\"source_fingerprint\":\"fnv1a64:{fp}\",",
            json_escape(alias),
            json_escape(alias),
            json_escape(self.root),
            json_escape(self.base),
        );
        match budget {
            Some(b) => o.push_str(&format!("\"budget_bytes\":{b},")),
            None => o.push_str("\"budget_bytes\":null,"),
        }
        o.push_str(&format!(
            "\"page\":{{\"offset\":{offset},\"returned\":{returned},\"total\":{total},\"next_offset\":{}}},\"complete\":{complete},\"omitted_count\":{omitted_count},\"declarations\":[",
            next_offset
                .map(|n| n.to_string())
                .unwrap_or_else(|| "null".to_string()),
        ));
        for (i, f) in frags.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(f);
        }
        o.push_str("],\"external_types\":[");
        for (i, t) in self.external.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!("\"{}\"", json_escape(t)));
        }
        o.push(']');
        if self.external.is_empty() {
            o.push_str(",\"external_how_to\":null");
        } else {
            o.push_str(",\"external_how_to\":\"types defined in other modules, as written in this module; `complete` does not cover them. Resolve one in this module's scope: `--from <this module's --workspace id> --inspect <type>`\"");
        }
        o.push_str(",\"undescribed\":[");
        for (i, (n, r)) in self.undescribed.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "{{\"name\":\"{}\",\"reason\":\"{}\"}}",
                json_escape(n),
                json_escape(r)
            ));
        }
        o.push(']');
        if complete {
            o.push_str(",\"how_to_request\":null");
        } else {
            o.push_str(&format!(
                ",\"how_to_request\":\"incomplete: showing {returned} of {total} ({omitted_count} more). Next page: re-run with `--skip {end}`; or one declaration: `--inspect {}::<name>`\"",
                json_escape(alias),
            ));
        }
        o.push('}');
        o
    }

    /// Exact stdout length (including the trailing newline) for `k` declarations given the cumulative serialized
    /// declaration bytes (with separators) `cum`: the declaration-free page
    /// metadata, rendered with the real counters and budget width, plus `cum`.
    fn len_for(&self, budget: usize, k: usize, cum: usize) -> usize {
        self.render(Some(budget), &[], k).len() + cum + 1
    }

    /// Calls `f(k, cum)` for every admissible page length `k` (at least one
    /// declaration whenever any remain, so the cursor advances).
    fn for_each_page(frag_lens: &[usize], mut f: impl FnMut(usize, usize)) {
        let mut cum = 0usize;
        for k in 0..=frag_lens.len() {
            if k > 0 {
                cum += frag_lens[k - 1] + usize::from(k > 1);
            }
            if k == 0 && !frag_lens.is_empty() {
                continue;
            }
            f(k, cum);
        }
    }

    /// Choose the page length. `Ok(k)`: the longest contiguous prefix whose exact
    /// payload fits `budget`; every candidate is considered, so a completed page
    /// that is smaller than a shorter incomplete one is found. `Err(min)`: no page
    /// fits; `min` is the smallest budget that succeeds, accounting for the
    /// decimal width of the echoed budget itself. Linear in the declarations.
    fn plan(&self, budget: Option<usize>, frag_lens: &[usize]) -> Result<usize, usize> {
        let Some(b) = budget else {
            return Ok(frag_lens.len());
        };
        let mut chosen = None;
        Self::for_each_page(frag_lens, |k, cum| {
            if self.len_for(b, k, cum) <= b {
                chosen = Some(k);
            }
        });
        if let Some(k) = chosen {
            return Ok(k);
        }
        // Smallest budget b with len(b's width) <= b: try each decimal width.
        for w in 1u32..=19 {
            let lo: u128 = if w == 1 { 0 } else { 10u128.pow(w - 1) };
            let hi: u128 = 10u128.pow(w) - 1;
            let mut need = usize::MAX;
            Self::for_each_page(frag_lens, |k, cum| {
                need = need.min(self.len_for(lo as usize, k, cum));
            });
            let cand = (need as u128).max(lo);
            if cand <= hi {
                return Err(cand as usize);
            }
        }
        Err(usize::MAX)
    }
}

/// Usage error for a payload that cannot fit `--budget`. Caller-controlled text is
/// escaped so it cannot alter how stderr renders.
fn context_budget_error(b: usize, alias: &str, min: usize) -> String {
    let a = render_untrusted(alias);
    format!(
        "`--budget` {b} is too small for a context bundle of `{a}`; the smallest budget that succeeds for this request is {min} bytes. Raise --budget, or use `--inspect {a}::<name>` for a single declaration."
    )
}

/// Display strings for the context binding, derived from the selected package
/// root and package-relative entry (native paths); converted only here, at the
/// output boundary.
fn context_binding_display(b: &ModBinding) -> (String, String) {
    (b.root.display().to_string(), b.entry.display().to_string())
}

/// Build a bounded, task-scoped context bundle for one declared dependency (A2):
/// the manifest binding (`alias` → resolved root), its public declarations with
/// source locations, and the source fingerprint — truncated to an explicit byte
/// `budget` in deterministic order, with an explicit `complete` flag, the names of
/// any `omitted` declarations, and how to request them. Read-only; builds nothing.
fn run_context(
    entry: &Path,
    alias: &str,
    budget: Option<usize>,
    skip: usize,
    deps: &[(String, PathBuf)],
    dep_edges: &[(PathBuf, String, PathBuf)],
) -> Result<ExitCode, String> {
    let (src, binding) = match resolve_module(entry, alias, deps, dep_edges) {
        ModResolve::Found { src, binding } => (src, binding),
        ModResolve::Unresolved { reason, detail } => {
            let payload = format!(
                "{{\"schema_version\":{CONTEXT_SCHEMA_VERSION},\"kind\":\"context-bundle\",\"task_dep\":\"{}\",\"resolved\":false,\"reason\":\"{}\",\"detail\":\"{}\"}}",
                json_escape(alias),
                json_escape(reason),
                json_escape(&detail),
            );
            // The unresolved shape does not echo the budget, so the exact payload
            // length is also the smallest budget that succeeds.
            if let Some(b) = budget {
                if payload.len() + 1 > b {
                    return Err(context_budget_error(b, alias, payload.len() + 1));
                }
            }
            println!("{payload}");
            return Ok(ExitCode::SUCCESS);
        }
    };
    let mut diags = Diagnostics::new();
    let module = cave_syntax::parse(&src, &mut diags);
    if diags
        .iter()
        .any(|d| d.severity == cave_diagnostics::Severity::Error)
    {
        return Err(format!(
            "module `{}` (`{}`) did not parse",
            render_untrusted(alias),
            render_untrusted(&binding.canonical.display().to_string())
        ));
    }
    // For reading: a named array length (ADR 0241) is shown as written, and
    // the item is also listed as undescribed, since the length's value is not
    // given (owner ruling at adoption, 2026-12-14: the tooling limit stays
    // explicit wherever an item is not described faithfully).
    let (funcs, structs, enums, mut undescribed) =
        collect_public_api_mode(&src, &module, &LenMode::AsWritten);
    {
        // Per item and kind: a struct and a function may share a name
        // (review of e72ba1f), and only public items are shown.
        let sig = |params: &[cave_syntax::ast::Param], ret: &Option<cave_syntax::ast::TypeExpr>| {
            params.iter().any(|p| named_len(&p.ty)) || ret.as_ref().is_some_and(named_len)
        };
        let fn_named = |n: &str| {
            module
                .functions
                .iter()
                .any(|f| f.is_pub && f.name == n && sig(&f.params, &f.ret))
                || module
                    .externs
                    .iter()
                    .any(|e| e.is_pub && e.name == n && sig(&e.params, &e.ret))
        };
        let struct_named = |n: &str| {
            module
                .structs
                .iter()
                .any(|d| d.is_pub && d.name == n && d.fields.iter().any(|fd| named_len(&fd.ty)))
        };
        let enum_named = |n: &str| {
            module.enums.iter().any(|d| {
                d.is_pub && d.name == n && d.variants.iter().any(|v| v.fields.iter().any(named_len))
            })
        };
        let mut shown: Vec<String> = funcs
            .iter()
            .map(|f| f.name.clone())
            .filter(|n| fn_named(n))
            .chain(
                structs
                    .iter()
                    .map(|s| s.name.clone())
                    .filter(|n| struct_named(n)),
            )
            .chain(
                enums
                    .iter()
                    .map(|e| e.name.clone())
                    .filter(|n| enum_named(n)),
            )
            .collect();
        shown.sort();
        shown.dedup();
        for n in shown {
            undescribed.push((
                n,
                "shown as written: a type uses a constant as an array length (ADR 0241), \
                 whose value is not described"
                    .into(),
            ));
        }
    }
    let (root, base) = context_binding_display(&binding);
    let fp = fnv1a64_hex(src.as_bytes());

    // One deterministic, task-relevant order: the callable functions first (the API
    // you invoke), then the types their signatures reference (structs, enums).
    let mut items: Vec<(&str, String, String)> = Vec::new();
    for f in &funcs {
        items.push((f.kind, f.name.clone(), api_fn_json(&base, f)));
    }
    for s in &structs {
        items.push(("struct", s.name.clone(), api_struct_json(&base, s)));
    }
    for e in &enums {
        items.push(("enum", e.name.clone(), api_enum_json(&base, e)));
    }

    let total = items.len();
    let offset = skip.min(total);
    // A path through this module's own name is not another module's type.
    let own = format!("{alias}::");
    // A bare name imported with `use m::T` is `m::T`: before, `use
    // money::Amount` then `charge(a: &Amount)` listed no external type
    // (found probing the A2 next action, 2026-12-09).
    let imports: std::collections::HashMap<&str, String> = module
        .uses
        .iter()
        .map(|u| (u.item.as_str(), format!("{}::{}", u.module, u.item)))
        .collect();
    let mut external = qualified_type_paths(
        funcs
            .iter()
            .flat_map(|f| {
                f.params
                    .iter()
                    .map(|(_, t)| t.as_str())
                    .chain(f.ret.as_deref())
            })
            .chain(
                structs
                    .iter()
                    .flat_map(|s| s.fields.iter().map(|(_, t)| t.as_str())),
            )
            .chain(enums.iter().flat_map(|e| {
                e.variants
                    .iter()
                    .flat_map(|(_, f)| f.iter().map(String::as_str))
            })),
        &imports,
    );
    external.retain(|t| !t.starts_with(&own));
    let shape = ContextShape {
        alias,
        root: &root,
        base: &base,
        fp: &fp,
        total,
        offset,
        external: &external,
        undescribed: &undescribed,
    };
    // `--budget` bounds the exact serialized response. Page selection and the
    // minimum-budget diagnostic share `plan`, so a reported minimum always succeeds.
    let frag_lens: Vec<usize> = items[offset..].iter().map(|i| i.2.len()).collect();
    let returned = match shape.plan(budget, &frag_lens) {
        Ok(k) => k,
        Err(min) => return Err(context_budget_error(budget.unwrap_or(0), alias, min)),
    };
    let included: Vec<&str> = items[offset..offset + returned]
        .iter()
        .map(|i| i.2.as_str())
        .collect();
    println!("{}", shape.render(budget, &included, returned));
    Ok(ExitCode::SUCCESS)
}

#[allow(clippy::too_many_arguments)]
fn emit_inspect_module(
    alias: &str,
    file: &str,
    src: &str,
    fingerprint: &str,
    funcs: &[ApiFn],
    structs: &[ApiStruct],
    enums: &[ApiEnum],
    consts: &[(InspectConst, u32, u32)],
    unsupported: &[(String, String)],
    json: bool,
) {
    if json {
        let ix = LineIndex::new(src);
        let mut o = String::new();
        o.push_str(&format!(
            "{{\"schema_version\":{INSPECT_SCHEMA_VERSION},\"query\":\"{}\",\"resolved\":true,\"kind\":\"module\",\"module\":\"{}\",\"file\":\"{}\",\"source_fingerprint\":\"{fingerprint}\",\"functions\":[",
            json_escape(alias),
            json_escape(alias),
            json_escape(file),
        ));
        for (i, f) in funcs.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "{{\"name\":\"{}\",\"kind\":\"{}\",\"signature\":\"{}\",{},\"params\":[",
                json_escape(&f.name),
                json_escape(f.kind),
                json_escape(&f.sig),
                type_params_json(&f.type_params),
            ));
            for (j, (n, t)) in f.params.iter().enumerate() {
                if j > 0 {
                    o.push(',');
                }
                o.push_str(&format!(
                    "{{\"name\":\"{}\",\"type\":\"{}\"}}",
                    json_escape(n),
                    json_escape(t)
                ));
            }
            o.push(']');
            match &f.ret {
                Some(r) => o.push_str(&format!(",\"ret\":\"{}\"", json_escape(r))),
                None => o.push_str(",\"ret\":null"),
            }
            o.push_str(&format!(
                ",{},\"defined_at\":{{\"line\":{},\"col\":{}}}}}",
                doc_json_in(&ix, f.line, f.col),
                f.line,
                f.col
            ));
        }
        o.push_str("],\"structs\":[");
        for (i, s) in structs.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!("{{\"name\":\"{}\",", json_escape(&s.name)));
            if !s.type_params.is_empty() {
                o.push_str(&type_params_json(&s.type_params));
                o.push(',');
            }
            o.push_str("\"fields\":[");
            for (j, (n, t)) in s.fields.iter().enumerate() {
                if j > 0 {
                    o.push(',');
                }
                o.push_str(&format!(
                    "{{\"name\":\"{}\",\"type\":\"{}\"}}",
                    json_escape(n),
                    json_escape(t)
                ));
            }
            o.push_str(&format!(
                "],{},\"defined_at\":{{\"line\":{},\"col\":{}}}}}",
                doc_json_in(&ix, s.line, s.col),
                s.line,
                s.col
            ));
        }
        o.push_str("],\"enums\":[");
        for (i, e) in enums.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "{{\"name\":\"{}\",{},\"variants\":[",
                json_escape(&e.name),
                type_params_json(&e.type_params)
            ));
            for (j, (vn, vf)) in e.variants.iter().enumerate() {
                if j > 0 {
                    o.push(',');
                }
                o.push_str(&format!("{{\"name\":\"{}\",\"fields\":[", json_escape(vn)));
                for (k, t) in vf.iter().enumerate() {
                    if k > 0 {
                        o.push(',');
                    }
                    o.push_str(&format!("\"{}\"", json_escape(t)));
                }
                o.push_str("]}");
            }
            o.push_str(&format!(
                "],{},\"defined_at\":{{\"line\":{},\"col\":{}}}}}",
                doc_json_in(&ix, e.line, e.col),
                e.line,
                e.col
            ));
        }
        o.push_str("],\"constants\":[");
        for (i, (c, line, col)) in consts.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "{{\"name\":\"{}\",\"type\":\"{}\",\"value\":\"{}\",{},\"defined_at\":{{\"line\":{line},\"col\":{col}}}}}",
                json_escape(&c.name),
                json_escape(&c.ty),
                json_escape(&const_value_text(&c.value)),
                doc_json_in(&ix, *line, *col),
            ));
        }
        o.push_str("],\"unsupported\":[");
        for (i, (n, r)) in unsupported.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "{{\"name\":\"{}\",\"reason\":\"{}\"}}",
                json_escape(n),
                json_escape(r)
            ));
        }
        o.push_str("]}");
        println!("{o}");
    } else {
        println!("module {alias}  ({file})");
        if !funcs.is_empty() {
            println!("  functions:");
            for f in funcs {
                println!("    {}  [{}:{}]", f.sig, f.line, f.col);
            }
        }
        if !structs.is_empty() {
            println!("  structs:");
            for s in structs {
                let fields = s
                    .fields
                    .iter()
                    .map(|(n, t)| format!("{n}: {t}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                println!(
                    "    {}{} {{ {} }}  [{}:{}]",
                    s.name,
                    human_type_params(&s.type_params),
                    fields,
                    s.line,
                    s.col
                );
            }
        }
        if !enums.is_empty() {
            println!("  enums:");
            for e in enums {
                let vs = e
                    .variants
                    .iter()
                    .map(|(n, f)| {
                        if f.is_empty() {
                            n.clone()
                        } else {
                            format!("{n}({})", f.join(", "))
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                println!(
                    "    {}{} {{ {} }}  [{}:{}]",
                    e.name,
                    human_type_params(&e.type_params),
                    vs,
                    e.line,
                    e.col
                );
            }
        }
        if !consts.is_empty() {
            println!("  constants:");
            for (c, line, col) in consts {
                println!(
                    "    const {}: {} = {}  [{line}:{col}]",
                    c.name,
                    c.ty,
                    const_value_text(&c.value)
                );
            }
        }
        if !unsupported.is_empty() {
            println!("  unsupported:");
            for (n, r) in unsupported {
                println!("    {n} — {r}");
            }
        }
    }
}

/// Schema version of the capabilities document itself.
const CAPABILITIES_SCHEMA_VERSION: u32 = 1;
const DIAGNOSTIC_EXPLANATION_SCHEMA_VERSION: u32 = 1;

/// `cave capabilities [--json]` (forwarded as `quarry capabilities`): a read-only
/// description of the agent-facing queries this compiler ships — their schema
/// versions, how to invoke them, and the current limits on repair candidates —
/// derived from the live schema constants and the parser's repair allowlist so it
/// stays accurate as they change.
fn cmd_capabilities(args: &[String]) -> Result<ExitCode, String> {
    let json = args.iter().any(|a| a == "--json" || a == "--format=json");
    // Derive the repair-candidate delimiter set from the parser's own allowlist.
    use cave_syntax::token::TokenKind;
    let delims: Vec<&'static str> = [
        TokenKind::RParen,
        TokenKind::RBracket,
        TokenKind::RBrace,
        TokenKind::Comma,
        TokenKind::Arrow,
        TokenKind::FatArrow,
    ]
    .iter()
    .filter_map(|t| t.repair_insertion())
    .collect();
    let ver = env!("CARGO_PKG_VERSION");
    let explain_schema = analyze::SCHEMA_VERSION;

    if json {
        let mut o = String::new();
        o.push_str(&format!(
            "{{\"schema_version\":{CAPABILITIES_SCHEMA_VERSION},\"tool\":\"cave\",\"version\":\"{ver}\",\"read_only\":true,\"queries\":["
        ));
        o.push_str(&format!(
            "{{\"name\":\"inspect\",\"schema_version\":{INSPECT_SCHEMA_VERSION},\"read_only\":true,\"summary\":\"Discover a declared package's public API.\",\"invoke\":\"quarry analyze --compiler <cave> --manifest <manifest> --inspect <alias[::name]> [--from <id>] [--json]\",\"forms\":[\"--inspect alias::name — one public symbol: signature + defining source span\",\"--inspect alias — a module's public functions, structs, and enums\"]}},"
        ));
        o.push_str(&format!(
            "{{\"name\":\"check\",\"schema_version\":{CHECK_SCHEMA_VERSION},\"read_only\":true,\"summary\":\"Type-check an entry over the resolved package graph; structured diagnostics with optional repair candidates.\",\"invoke\":\"quarry check --compiler <cave> --manifest <manifest> [--json]\",\"exit\":\"0 when clean, non-zero on errors\"}},"
        ));
        o.push_str(&format!(
            "{{\"name\":\"export\",\"schema_version\":{MANIFEST_SCHEMA_VERSION},\"read_only\":true,\"summary\":\"Export a declared package module's public API as a deterministic, fingerprinted manifest.\",\"invoke\":\"quarry analyze --compiler <cave> --manifest <manifest> --export <alias> [--from <id>]\",\"deterministic\":true}},"
        ));
        o.push_str(&format!(
            "{{\"name\":\"search\",\"schema_version\":{SEARCH_SCHEMA_VERSION},\"read_only\":true,\"offline\":true,\"summary\":\"Offline exact-name search over exported API manifests (by symbol and/or package).\",\"invoke\":\"quarry search --compiler <cave> [--symbol <name>] [--package <name>] <manifest.json>...\",\"index_schema_version\":{SEARCH_INDEX_SCHEMA_VERSION},\"forms\":[\"quarry search --compiler <cave> --build-index <manifest.json>... > index.json — validate exports and save one versioned api-search-index artifact\",\"quarry search --compiler <cave> --index <index.json> [--symbol <name>] [--package <name>] — query a saved index; same response schema as direct search\",\"quarry search --compiler <cave> --index <index.json> --symbol-prefix <prefix> [--package <name>] [--kind <kind>] [--limit <n>] [--offset <n>] — ranked (exact name first), paginated prefix search; response kind api-symbol-prefix-search\",\"quarry search --compiler <cave> --index <index.json> --symbol-contains <text> [--package <name>] [--kind <kind>] [--limit <n>] [--offset <n>] — literal substring search; response kind api-symbol-contains-search\",\"quarry search --compiler <cave> --list-packages <index.json> [--limit <n>] [--offset <n>] — list distinct package labels; response kind api-package-inventory\"],\"contains_search\":{{\"kind\":\"api-symbol-contains-search\",\"schema_version\":{PREFIX_SEARCH_SCHEMA_VERSION},\"default_limit\":{PREFIX_DEFAULT_LIMIT},\"max_limit\":{PREFIX_MAX_LIMIT},\"invoke\":\"quarry search --compiler <cave> --index <index.json> --symbol-contains <text> [--package <name>] [--kind <kind>] [--limit <n>] [--offset <n>]\",\"matching\":\"case-sensitive literal substring; package, name, kind, manifest order\",\"errors\":\"invalid arguments or index: exit 2, empty stdout\",\"limitations\":\"offline index only; no freshness or authenticity claim\"}},\"prefix_search\":{{\"kind\":\"api-symbol-prefix-search\",\"schema_version\":{PREFIX_SEARCH_SCHEMA_VERSION},\"default_limit\":{PREFIX_DEFAULT_LIMIT},\"max_limit\":{PREFIX_MAX_LIMIT}}}}},"
        ));
        o.push_str(&format!(
            "{{\"name\":\"context\",\"schema_version\":{CONTEXT_SCHEMA_VERSION},\"read_only\":true,\"summary\":\"A bounded, task-scoped context bundle for a declared dependency (binding + public declarations, truncated to a byte budget with an explicit omitted list).\",\"invoke\":\"quarry analyze --compiler <cave> --manifest <manifest> --context <alias> [--budget <bytes>] [--from <id>]\"}},"
        ));
        o.push_str(&format!(
            "{{\"name\":\"workspace\",\"schema_version\":{WORKSPACE_SCHEMA_VERSION},\"read_only\":true,\"summary\":\"The workspace graph of one load: every module the build reaches (how each was resolved, its file, source fingerprint and public names) and every import binding.\",\"invoke\":\"quarry analyze --compiler <cave> --manifest <manifest> --workspace\"}},"
        ));
        o.push_str("{\"name\":\"repair-preview\",\"read_only\":true,\"offline\":true,\"invoke\":\"cave repair-preview <report.json> <index> <source.cave>\",\"exit\":\"2 with empty stdout on error\",\"fingerprint\":\"non-cryptographic staleness aid, not authenticity proof\"},");
        o.push_str("{\"name\":\"api-diff\",\"schema_version\":1,\"read_only\":true,\"offline\":true,\"invoke\":\"cave api-diff <before.json> <after.json>\",\"forms\":[\"cave api-diff <before.json> <after.json>\",\"cave api-diff --structs <before.json> <after.json>\"]},");
        o.push_str(&format!("{{\"name\":\"transitive-callers\",\"schema_version\":{},\"read_only\":true,\"summary\":\"Checked transitive IR callers; Quarry does not forward this query.\",\"invoke\":\"cave analyze <entry.cave> --transitive-callers <exact-ir-function> [--json]\"}},", analyze::TRANSITIVE_CALLERS_SCHEMA_VERSION));
        o.push_str("{\"name\":\"callers\",\"schema_version\":1,\"read_only\":true,\"summary\":\"Checked direct IR callers. Quarry does not forward this query.\",\"invoke\":\"cave analyze <entry.cave> --callers <exact-ir-function> [--json]\"},");
        o.push_str(&format!("{{\"name\":\"calls\",\"schema_version\":{},\"read_only\":true,\"summary\":\"Checked direct IR call sites; byte columns, not runtime traces. Quarry does not forward this query.\",\"invoke\":\"cave analyze <entry.cave> --calls [--json]\"}},", analyze::CALLS_SCHEMA_VERSION));
        o.push_str(&format!(
            "{{\"name\":\"verify\",\"schema_version\":{VERIFY_SCHEMA_VERSION},\"read_only\":true,\"offline\":true,\"summary\":\"Offline freshness check: does an exported manifest's fingerprint match a local source file? Reports the recorded and computed fingerprints and whether they are equal. Equality only — not authenticity, dependency freshness, or build validity.\",\"invoke\":\"cave verify <manifest.json> <source.cave>\",\"exit\":\"0 with a result object on match or mismatch; 2 with empty stdout and a stderr diagnostic on a bad input\"}},"
        ));
        o.push_str(&format!(
            "{{\"name\":\"diagnostic-explain\",\"schema_version\":{DIAGNOSTIC_EXPLANATION_SCHEMA_VERSION},\"read_only\":true,\"summary\":\"Look up a diagnostic code explanation.\",\"invoke\":\"cave explain <CODE> --json\"}},"
        ));
        o.push_str(&format!(
            "{{\"name\":\"explain\",\"schema_version\":{explain_schema},\"read_only\":true,\"summary\":\"Explain a buffer's memory placement; compare strategies.\",\"invoke\":\"quarry analyze --compiler <cave> --manifest <manifest> --explain FILE:LINE [--compare <strategy>] [--json]\"}}"
        ));
        o.push_str("],\"repair_candidates\":{\"in\":\"check --json: each diagnostic's `fix` is null or {rationale, file, fingerprint, edits}\",\"condition\":\"a fix is kept only when the edited program has no errors, with that edit alone or with all offered edits together; so a program with an error that has no certified edit gets no edits at all; and no edit is offered inside a generic function or enum\",\"supported\":\"an unambiguous missing closing delimiter the parser expected, an E0202 local let-to-var replacement, a missing use std::Option or use std::Result import, a let mut-to-var replacement, binding a string literal passed where &str is expected (E0300/E0315) to a new name on the line before, joining an else on the line after the } closing its if block to that } (E0100) when only whitespace separates them, replacing the `=` after an if or while condition with `==` (E0100), or an E0405 reborrow (&mut *r or &*r) of a reference name passed on\",\"delimiters\":[");
        for (i, d) in delims.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!("\"{}\"", json_escape(d)));
        }
        o.push_str("],\"fingerprint\":\"fnv1a64:<hex> of the target file; apply only if the file still hashes the same, else the candidate is stale\",\"ambiguous\":\"a diagnostic without a certain fix (e.g. use-after-move E0500) carries fix:null — fix by hand\",\"auto_apply\":false}");
        o.push_str(",\"builtin_modules\":[");
        for (i, (name, _)) in BUILTIN_MODULES.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!("\"{}\"", json_escape(name)));
        }
        o.push_str("],\"builtin_modules_note\":\"Built-in names need no dep: entry.\",\"builtin_inspect_invoke\":\"quarry analyze --compiler <cave> --manifest <manifest> --inspect <module> [--json]\"");
        o.push_str(",\"docs\":\"docs/ai/INTERFACE.md\"}");
        println!("{o}");
    } else {
        println!("cave capabilities (read-only; agent-facing queries, via `quarry`)");
        println!("  tool version   {ver}");
        println!();
        println!("  inspect   (schema {INSPECT_SCHEMA_VERSION})");
        println!("    quarry analyze --compiler <cave> --manifest <m> --inspect <alias[::name]> [--json]");
        println!("    discover a declared package's public API: `alias::name` (one symbol:");
        println!("    signature + source span) or `alias` (a whole module's public items).");
        println!(
            "    built-in modules (no dep: entry required): {}",
            BUILTIN_MODULES
                .iter()
                .map(|(name, _)| *name)
                .collect::<Vec<_>>()
                .join(", ")
        );
        println!("    quarry analyze --compiler <cave> --manifest <manifest> --inspect <module> [--json]");
        println!("  check     (schema {CHECK_SCHEMA_VERSION})");
        println!("    quarry check --compiler <cave> --manifest <m> [--json]");
        println!("    type-check; structured diagnostics; exit 0 clean / non-zero on errors.");
        println!("  export    (schema {MANIFEST_SCHEMA_VERSION})");
        println!("    quarry analyze --compiler <cave> --manifest <m> --export <alias>");
        println!(
            "    export a package module's public API as a deterministic, fingerprinted manifest."
        );
        println!("  search    (schema {SEARCH_SCHEMA_VERSION}, offline)");
        println!(
            "    quarry search --compiler <cave> [--symbol <name>] [--package <name>] <manifest.json>..."
        );
        println!("    exact-name search over exported manifests; returns every match (so two");
        println!("    packages exporting the same name both come back), with fingerprints.");
        println!(
            "    quarry search --compiler <cave> --build-index <manifest.json>... > index.json"
        );
        println!(
            "    quarry search --compiler <cave> --index <index.json> [--symbol <n>] [--package <n>]"
        );
        println!("    save the exports once as one versioned index (schema {SEARCH_INDEX_SCHEMA_VERSION}), then query");
        println!("    it in a later session; same results as direct search.");
        println!(
            "    quarry search --compiler <cave> --index <index.json> --symbol-prefix <p> [--package <n>] [--kind <kind>] [--limit <n>] [--offset <n>]"
        );
        println!("    ranked (exact name first) paginated prefix search; default limit {PREFIX_DEFAULT_LIMIT}, max {PREFIX_MAX_LIMIT}.");
        println!("    quarry search --compiler <cave> --index <index.json> --symbol-contains <text> [--package <n>] [--kind <kind>] [--limit <n>] [--offset <n>]"
        );
        println!("    case-sensitive literal substring anywhere in names; ordered by package, name, kind, manifest.");
        println!("    Exact package and kind filters precede pagination; default limit {PREFIX_DEFAULT_LIMIT}, max {PREFIX_MAX_LIMIT}.");
        println!("    Nonnegative offset; use next_offset to page. Invalid arguments or index: exit 2, diagnostic on stderr, empty stdout.");
        println!("    Offline: reads only the supplied index; no freshness or authenticity claim.");
        println!("    quarry search --compiler <cave> --list-packages <index.json> [--limit <n>] [--offset <n>]");
        println!("    list distinct package labels in a saved index.");
        println!("  context   (schema {CONTEXT_SCHEMA_VERSION})");
        println!(
            "    quarry analyze --compiler <cave> --manifest <m> --context <alias> [--budget <bytes>]"
        );
        println!("    a bounded, task-scoped bundle for a declared dependency: binding + public");
        println!(
            "    declarations to a byte budget, with an explicit complete flag + omitted list."
        );
        println!("  workspace (schema {WORKSPACE_SCHEMA_VERSION})");
        println!("    quarry analyze --compiler <cave> --manifest <m> --workspace");
        println!("    every module one load reaches (resolution, file, fingerprint, public names)");
        println!("    and every import binding, from the same loader a build uses.");
        println!("  repair-preview  (offline, read-only)");
        println!("    cave repair-preview <report.json> <index> <source.cave>");
        println!("    Errors exit 2 with empty stdout; fingerprint is a non-cryptographic staleness aid, not authenticity proof.");
        println!("  api-diff  (schema 1, offline)");
        println!("    cave api-diff <before.json> <after.json>");
        println!("    cave api-diff --structs <before.json> <after.json>");
        println!(
            "  calls     (schema {}; Cave directly, not forwarded by Quarry)",
            analyze::CALLS_SCHEMA_VERSION
        );
        println!("    cave analyze <entry.cave> --calls [--json]");
        println!("    checked direct IR calls with byte columns, not runtime traces.");
        println!("  transitive-callers (schema {}): checked transitive IR callers; Quarry does not forward", analyze::TRANSITIVE_CALLERS_SCHEMA_VERSION);
        println!("    cave analyze <entry.cave> --transitive-callers <exact-ir-function> [--json]");
        println!("  callers (schema 1): checked direct IR callers; Quarry does not forward");
        println!("    cave analyze <entry.cave> --callers <exact-ir-function> [--json]");
        println!("  verify    (schema {VERIFY_SCHEMA_VERSION}, offline)");
        println!("    cave verify <manifest.json> <source.cave>");
        println!("    check an exported manifest's fingerprint against a local source file;");
        println!("    prints the recorded + computed fingerprints and `matches` (equality");
        println!("    only). Match and mismatch both exit 0 with that JSON object; a bad");
        println!("    input exits 2 with empty stdout and a stderr diagnostic.");
        println!("  diagnostic-explain (schema {DIAGNOSTIC_EXPLANATION_SCHEMA_VERSION})");
        println!("    cave explain <CODE> --json");
        println!("    look up a diagnostic code explanation.");
        println!("  explain   (schema {explain_schema})");
        println!("    quarry analyze --compiler <cave> --manifest <m> --explain FILE:LINE [--compare <s>] [--json]");
        println!("    explain a buffer's memory placement.");
        println!();
        println!("  repair candidates (in `check --json`): a `fix` is offered only for an",);
        println!(
            "    unambiguous missing closing delimiter ({}); it carries the edit, a",
            delims.join(" ")
        );
        println!("    local let-to-var replacement, missing use std::Option / use std::Result, a");
        println!("    let mut-to-var replacement, a string literal bound to a name on the line");
        println!("    before (E0300/E0315), or an E0405 reborrow (&mut *r or &*r).");
        println!(
            "    Each carries a rationale, source range, and fnv1a64 fingerprint of the target"
        );
        println!("    file (apply only if it still hashes the same). Ambiguous cases (e.g.");
        println!("    use-after-move E0500) carry fix:null. Candidates are never auto-applied.");
        println!();
        println!("  docs            docs/ai/INTERFACE.md");
    }
    Ok(ExitCode::SUCCESS)
}

/// Schema version for the offline manifest-search interface (A2, ADR 0089).
const SEARCH_SCHEMA_VERSION: u32 = 1;

/// One search hit.
struct SearchHit {
    package: String,
    kind: String,
    name: String,
    signature: Option<String>,
    file: String,
    line: u64,
    col: u64,
    fingerprint: String,
    manifest: String,
}

/// `cave search [--symbol <name>] [--package <name>] <manifest.json>...`: offline,
/// exact-name search over exported API manifests (ADR 0089). It reads ONLY the
/// manifest files given to it — no compiler, no source, no network — and returns
/// every match (package, kind, name, signature, defining location, source
/// fingerprint, which manifest) in deterministic order, so two packages that both
/// export `get` both come back. A fingerprint identifies the snapshot a manifest
/// describes; search does not judge freshness (it has no source to compare with).
/// No-match and unsupported manifest versions are explicit.
fn cmd_search(args: &[String]) -> Result<ExitCode, String> {
    let mut want_symbol: Option<String> = None;
    let mut want_package: Option<String> = None;
    let mut files: Vec<String> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--symbol" => want_symbol = Some(it.next().ok_or("`--symbol` needs a name")?.clone()),
            s if s.starts_with("--symbol=") => {
                want_symbol = Some(s.trim_start_matches("--symbol=").to_string())
            }
            "--package" => {
                want_package = Some(it.next().ok_or("`--package` needs a name")?.clone())
            }
            s if s.starts_with("--package=") => {
                want_package = Some(s.trim_start_matches("--package=").to_string())
            }
            "--json" => {} // JSON is the only output; the flag is accepted for consistency
            s if s.starts_with('-') => return Err(format!("unknown option `{s}`")),
            s => files.push(s.to_string()),
        }
    }
    if want_symbol.is_none() && want_package.is_none() {
        return Err("search needs `--symbol <name>` and/or `--package <name>`".into());
    }
    if files.is_empty() {
        return Err("search needs at least one exported manifest file".into());
    }

    let mut hits: Vec<SearchHit> = Vec::new();
    let mut unsupported: Vec<(String, String)> = Vec::new();

    for mf in &files {
        let text = match std::fs::read_to_string(mf) {
            Ok(t) => t,
            Err(_) => {
                unsupported.push((mf.clone(), "cannot read manifest file".into()));
                continue;
            }
        };
        let v = match json::parse_strict(&text) {
            Ok(v) => v,
            Err(e) => {
                unsupported.push((mf.clone(), format!("not valid JSON: {e}")));
                continue;
            }
        };
        if v.get("kind").and_then(|k| k.as_str()) != Some("api-manifest") {
            unsupported.push((mf.clone(), "not an api-manifest".into()));
            continue;
        }
        if let Err(reason) = idx_version(&v, MANIFEST_SCHEMA_VERSION, "manifest") {
            unsupported.push((mf.clone(), reason));
            continue;
        }
        // Validate every present coordinate before collecting any hit from this file.
        let mut invalid_coordinate = None;
        for group in ["functions", "structs", "enums"] {
            if let Some(decls) = v.get(group).and_then(|value| value.as_arr()) {
                for decl in decls {
                    if let Some(location) = decl.get("defined_at") {
                        for key in ["line", "col"] {
                            if let Some(value) = location.get(key) {
                                if !matches!(value.as_exact_u64(), Some(n) if n >= 1) {
                                    invalid_coordinate = Some(format!(
                                        "invalid defined_at.{key} (expected a one-based integer)"
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(reason) = invalid_coordinate {
            unsupported.push((mf.clone(), reason));
            continue;
        }
        let package = v
            .get("package")
            .and_then(|p| p.as_str())
            .unwrap_or("")
            .to_string();
        if let Some(wp) = &want_package {
            if &package != wp {
                continue;
            }
        }
        let fingerprint = v
            .get("source_fingerprint")
            .and_then(|p| p.as_str())
            .unwrap_or("")
            .to_string();

        // Gather candidate items: functions (with signatures), then struct/enum types.
        let mut consider =
            |kind: &str, name: &str, sig: Option<String>, da: Option<&json::Json>| {
                if let Some(ws) = &want_symbol {
                    if name != ws {
                        return;
                    }
                }
                let (file, line, col) = match da {
                    Some(d) => (
                        d.get("file")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        d.get("line").and_then(|x| x.as_exact_u64()).unwrap_or(0),
                        d.get("col").and_then(|x| x.as_exact_u64()).unwrap_or(0),
                    ),
                    None => (String::new(), 0, 0),
                };
                hits.push(SearchHit {
                    package: package.clone(),
                    kind: kind.to_string(),
                    name: name.to_string(),
                    signature: sig,
                    file,
                    line,
                    col,
                    fingerprint: fingerprint.clone(),
                    manifest: mf.clone(),
                });
            };
        if let Some(funcs) = v.get("functions").and_then(|f| f.as_arr()) {
            for f in funcs {
                let name = f.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let kind = f.get("kind").and_then(|k| k.as_str()).unwrap_or("fn");
                let sig = f
                    .get("signature")
                    .and_then(|s| s.as_str())
                    .map(String::from);
                consider(kind, name, sig, f.get("defined_at"));
            }
        }
        if let Some(ss) = v.get("structs").and_then(|f| f.as_arr()) {
            for s in ss {
                let name = s.get("name").and_then(|n| n.as_str()).unwrap_or("");
                consider("struct", name, None, s.get("defined_at"));
            }
        }
        if let Some(es) = v.get("enums").and_then(|f| f.as_arr()) {
            for e in es {
                let name = e.get("name").and_then(|n| n.as_str()).unwrap_or("");
                consider("enum", name, None, e.get("defined_at"));
            }
        }
    }

    sort_search_hits(&mut hits);
    println!(
        "{}",
        render_search_response(&want_symbol, &want_package, &hits, &unsupported)
    );
    Ok(ExitCode::SUCCESS)
}

/// Deterministic search-result order shared by direct and indexed search: by
/// package, then name, then kind, then manifest label (a stable sort, so equal keys
/// keep their input order).
fn sort_search_hits(hits: &mut [SearchHit]) {
    hits.sort_by(|a, b| {
        a.package
            .cmp(&b.package)
            .then(a.name.cmp(&b.name))
            .then(a.kind.cmp(&b.kind))
            .then(a.manifest.cmp(&b.manifest))
    });
}

/// One search hit object (shared by exact and prefix responses).
fn render_search_hit(o: &mut String, h: &SearchHit) {
    o.push_str(&format!(
        "{{\"package\":\"{}\",\"kind\":\"{}\",\"name\":\"{}\",",
        json_escape(&h.package),
        json_escape(&h.kind),
        json_escape(&h.name)
    ));
    match &h.signature {
        Some(s) => o.push_str(&format!("\"signature\":\"{}\",", json_escape(s))),
        None => o.push_str("\"signature\":null,"),
    }
    o.push_str(&format!(
        "\"defined_at\":{{\"file\":\"{}\",\"line\":{},\"col\":{}}},\"source_fingerprint\":\"{}\",\"manifest\":\"{}\"}}",
        json_escape(&h.file),
        h.line,
        h.col,
        json_escape(&h.fingerprint),
        json_escape(&h.manifest)
    ));
}

/// The schema-v1 search response (ADR 0089), shared by direct and indexed search so
/// the two can never diverge for the same facts.
fn render_search_response(
    want_symbol: &Option<String>,
    want_package: &Option<String>,
    hits: &[SearchHit],
    unsupported: &[(String, String)],
) -> String {
    let q = |o: &Option<String>| match o {
        Some(s) => format!("\"{}\"", json_escape(s)),
        None => "null".to_string(),
    };
    let mut o = String::new();
    o.push_str(&format!(
        "{{\"schema_version\":{SEARCH_SCHEMA_VERSION},\"query\":{{\"symbol\":{},\"package\":{}}},\"count\":{},\"results\":[",
        q(want_symbol),
        q(want_package),
        hits.len(),
    ));
    for (i, h) in hits.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        render_search_hit(&mut o, h);
    }
    o.push_str("],\"unsupported_manifests\":[");
    for (i, (f, r)) in unsupported.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "{{\"file\":\"{}\",\"reason\":\"{}\"}}",
            json_escape(f),
            json_escape(r)
        ));
    }
    o.push_str("]}");
    o
}

// ----- persistent search index (A2) --------------------------------------

/// Version of the `api-search-index` artifact written by `cave search --build-index`.
/// Independent of [`SEARCH_SCHEMA_VERSION`] (the query response) and of
/// [`MANIFEST_SCHEMA_VERSION`] (the inputs): each can evolve on its own.
const SEARCH_INDEX_SCHEMA_VERSION: u32 = 1;

/// Function kinds an exported manifest may carry (`collect_public_api`).
const INDEX_FN_KINDS: [&str; 2] = ["fn", "extern-fn"];

/// One searchable declaration of an indexed snapshot. Its defining file is always
/// the snapshot's `source_file` (validated on build and on load).
struct IndexDecl {
    kind: String,
    name: String,
    signature: Option<String>,
    fields: Option<Vec<(String, String)>>,
    line: u64,
    col: u64,
}

/// One input manifest as recorded in the index: the operand label it was built from,
/// its package, source label, recorded fingerprint, and public declarations in the
/// manifest's own order (functions, structs, enums).
struct IndexSnapshot {
    manifest: String,
    package: String,
    source_file: String,
    fingerprint: String,
    decls: Vec<IndexDecl>,
}

/// Convert the raw `search` operands to UTF-8, or fail with a controlled diagnostic
/// (operands become labels in machine output, so a lossy conversion would silently
/// change them).
fn search_args_utf8(args: &[OsString]) -> Result<Vec<String>, String> {
    let mut out = Vec::with_capacity(args.len());
    for (i, a) in args.iter().enumerate() {
        match a.to_str() {
            Some(s) => out.push(s.to_string()),
            None => {
                return Err(format!(
                    "search argument {} (`{}`) is not valid UTF-8; search operands and filter values must be UTF-8",
                    i + 1,
                    render_untrusted(&a.to_string_lossy())
                ))
            }
        }
    }
    Ok(out)
}

/// `cave search` mode selection: a LEADING `--build-index` or `--index` selects an
/// index mode; anything else is the unchanged direct (positional-manifest) search.
fn cmd_search_dispatch(args: &[String]) -> Result<ExitCode, String> {
    match args.first().map(String::as_str) {
        Some("--build-index") => cmd_search_build_index(&args[1..]),
        Some("--list-packages") => cmd_search_list_packages(&args[1..]),
        Some("--index") => cmd_search_query_index(&args[1..]),
        _ => cmd_search(args),
    }
}

/// An option `cave search` recognizes. In the index modes such a token is never
/// taken as the value of a spaced filter (`--symbol --package p` is a missing value,
/// not a search for the name `--package`); a literal option-like name is passed with
/// the equals form (`--symbol=--package`).
fn is_search_option(s: &str) -> bool {
    matches!(
        s,
        "--symbol" | "--package" | "--index" | "--build-index" | "--json"
    ) || s.starts_with("--symbol=")
        || s.starts_with("--package=")
}

/// Options that cannot be a spaced value (or the index operand) of a prefix-mode
/// query. Kept apart from `is_search_option` so exact indexed queries keep accepting
/// these tokens as literal selector values and index file names. `--compiler` is
/// reserved because `quarry search` consumes it wherever it appears, so accepting it
/// here would make direct and forwarded invocations disagree; a literal is passed
/// with the equals form (`--symbol-prefix=--compiler`).
fn is_prefix_option(s: &str) -> bool {
    is_search_option(s)
        || matches!(s, "--symbol-prefix" | "--limit" | "--offset" | "--compiler")
        || s.starts_with("--symbol-prefix=")
        || s.starts_with("--limit=")
        || s.starts_with("--offset=")
}

fn is_filtered_prefix_option(s: &str) -> bool {
    is_prefix_option(s)
        || s == "--kind"
        || s.starts_with("--kind=")
        || s == "--symbol-contains"
        || s.starts_with("--symbol-contains=")
}

/// Read one explicitly named local file as UTF-8 text (`what` names it in errors).
fn read_utf8_operand(path: &str, what: &str) -> Result<String, String> {
    let d = render_untrusted(path);
    let raw = std::fs::read(path).map_err(|e| format!("cannot read {what} `{d}`: {e}"))?;
    String::from_utf8(raw).map_err(|_| format!("{what} `{d}` is not valid UTF-8"))
}

/// A required, non-empty string field of `obj`.
fn idx_str<'a>(obj: &'a json::Json, key: &str, ctx: &str) -> Result<&'a str, String> {
    match obj.get(key).and_then(|v| v.as_str()) {
        Some(s) if !s.is_empty() => Ok(s),
        Some(_) => Err(format!("{ctx} has an empty `{key}`")),
        None => Err(format!("{ctx} is missing a string `{key}`")),
    }
}

/// A required array field of `obj`.
fn idx_arr<'a>(obj: &'a json::Json, key: &str, ctx: &str) -> Result<&'a [json::Json], String> {
    obj.get(key)
        .and_then(|v| v.as_arr())
        .ok_or_else(|| format!("{ctx} is missing an array `{key}`"))
}

/// Validate a strict-parsed `schema_version` as the exact integer `want`.
fn idx_version(v: &json::Json, want: u32, ctx: &str) -> Result<(), String> {
    let sv = v.get("schema_version");
    match sv.and_then(|j| j.integer_token()) {
        Some(tok) => {
            if sv.and_then(|j| j.as_exact_u64()) != Some(want as u64) {
                return Err(format!(
                    "{ctx} has unsupported schema_version {} (this tool reads version {want})",
                    render_untrusted(tok)
                ));
            }
            Ok(())
        }
        None => Err(format!(
            "{ctx} has a missing or non-integer `schema_version` (expected {want})"
        )),
    }
}

/// Validate a `defined_at` object: its `file` must equal the snapshot's source label
/// and `line`/`col` must be exact one-based integers. Returns `(line, col)`.
fn idx_defined_at(decl: &json::Json, source_file: &str, ctx: &str) -> Result<(u64, u64), String> {
    let da = decl
        .get("defined_at")
        .filter(|d| matches!(d, json::Json::Obj(_)))
        .ok_or_else(|| format!("{ctx} is missing an object `defined_at`"))?;
    let file = da
        .get("file")
        .and_then(|f| f.as_str())
        .ok_or_else(|| format!("{ctx} has no string `defined_at.file`"))?;
    if file != source_file {
        return Err(format!(
            "{ctx} has `defined_at.file` `{}`, which conflicts with the snapshot's source_file `{}`",
            render_untrusted(file),
            render_untrusted(source_file)
        ));
    }
    let coord = |k: &str| -> Result<u64, String> {
        match da.get(k).and_then(|x| x.as_exact_u64()) {
            Some(n) if n >= 1 => Ok(n),
            _ => Err(format!(
                "{ctx} has an invalid `defined_at.{k}` (expected a one-based integer)"
            )),
        }
    };
    Ok((coord("line")?, coord("col")?))
}

/// Validate that `items` is an array of `{name: string, type: string}` objects.
fn idx_name_type_list(obj: &json::Json, key: &str, ctx: &str) -> Result<(), String> {
    for (i, p) in idx_arr(obj, key, ctx)?.iter().enumerate() {
        let ok = matches!(p, json::Json::Obj(_))
            && p.get("name").and_then(|x| x.as_str()).is_some()
            && p.get("type").and_then(|x| x.as_str()).is_some();
        if !ok {
            return Err(format!(
                "{ctx} has a malformed `{key}[{i}]` (expected {{name: string, type: string}})"
            ));
        }
    }
    Ok(())
}

/// Read and fully validate one exported manifest operand for `--build-index`. Every
/// field the search renderer needs (and the declaration shape around it) is checked
/// with the strict reader; any defect is an error, so no partial index is emitted.
fn load_export_snapshot(path: &str) -> Result<IndexSnapshot, String> {
    load_export_snapshot_mode(path, false)
}

fn load_export_snapshot_mode(path: &str, diff: bool) -> Result<IndexSnapshot, String> {
    let d = render_untrusted(path);
    let text = read_utf8_operand(path, "manifest")?;
    let v = json::parse_strict(&text)
        .map_err(|e| format!("manifest `{d}` is not valid JSON: {}", render_untrusted(&e)))?;
    let ctx = format!("manifest `{d}`");
    if diff
        && !v
            .get("unsupported")
            .and_then(|x| x.as_arr())
            .is_some_and(|a| a.is_empty())
    {
        return Err(format!("{ctx} must have an empty `unsupported` array"));
    }
    match v.get("kind").and_then(|k| k.as_str()) {
        Some("api-manifest") => {}
        Some(other) => {
            return Err(format!(
                "{ctx} has kind `{}`, not `api-manifest` {}",
                render_untrusted(other),
                if diff {
                    "(expected an export)"
                } else {
                    "(build an index from `quarry analyze --export` output)"
                }
            ))
        }
        None => {
            return Err(format!(
                "{ctx} is missing a string `kind` (expected `api-manifest`)"
            ))
        }
    }
    idx_version(&v, MANIFEST_SCHEMA_VERSION, &ctx)?;
    match v.get("resolved").and_then(|r| r.as_bool()) {
        Some(true) => {}
        Some(false) => {
            return Err(format!(
                "{ctx} is unresolved (`resolved` is false); there is no API to {}",
                if diff { "compare" } else { "index" }
            ))
        }
        None => return Err(format!("{ctx} is missing a boolean `resolved`")),
    }
    let package = idx_str(&v, "package", &ctx)?.to_string();
    let source_file = idx_str(&v, "source_file", &ctx)?.to_string();
    let fingerprint = idx_str(&v, "source_fingerprint", &ctx)?.to_string();
    if !is_valid_fingerprint(&fingerprint) {
        return Err(format!(
            "{ctx} has an invalid `source_fingerprint` `{}` (expected `fnv1a64:` + 16 lowercase hex digits)",
            render_untrusted(&fingerprint)
        ));
    }
    let mut decls = Vec::new();
    for (i, f) in idx_arr(&v, "functions", &ctx)?.iter().enumerate() {
        let fctx = format!("{ctx} functions[{i}]");
        let name = idx_str(f, "name", &fctx)?;
        let kind = idx_str(f, "kind", &fctx)?;
        if !INDEX_FN_KINDS.contains(&kind) {
            return Err(format!(
                "{fctx} has unknown function kind `{}` (expected `fn` or `extern-fn`)",
                render_untrusted(kind)
            ));
        }
        let sig = f
            .get("signature")
            .and_then(|s| s.as_str())
            .ok_or_else(|| format!("{fctx} is missing a string `signature`"))?;
        if diff && sig.is_empty() {
            return Err(format!("{fctx} has an empty `signature`"));
        }
        idx_name_type_list(f, "params", &fctx)?;
        match f.get("ret") {
            Some(json::Json::Null) | Some(json::Json::Str(_)) => {}
            _ => return Err(format!("{fctx} has no `ret` (expected a string or null)")),
        }
        let (line, col) = idx_defined_at(f, &source_file, &fctx)?;
        decls.push(IndexDecl {
            kind: kind.to_string(),
            name: name.to_string(),
            signature: Some(sig.to_string()),
            fields: None,
            line,
            col,
        });
    }
    for (i, s) in idx_arr(&v, "structs", &ctx)?.iter().enumerate() {
        let sctx = format!("{ctx} structs[{i}]");
        let name = idx_str(s, "name", &sctx)?;
        idx_name_type_list(s, "fields", &sctx)?;
        let (line, col) = idx_defined_at(s, &source_file, &sctx)?;
        decls.push(IndexDecl {
            kind: "struct".into(),
            name: name.to_string(),
            signature: None,
            fields: Some(
                idx_arr(s, "fields", &sctx)?
                    .iter()
                    .map(|f| {
                        (
                            f.get("name").and_then(|x| x.as_str()).unwrap().to_string(),
                            f.get("type").and_then(|x| x.as_str()).unwrap().to_string(),
                        )
                    })
                    .collect(),
            ),
            line,
            col,
        });
    }
    for (i, e) in idx_arr(&v, "enums", &ctx)?.iter().enumerate() {
        let ectx = format!("{ctx} enums[{i}]");
        let name = idx_str(e, "name", &ectx)?;
        for (j, var) in idx_arr(e, "variants", &ectx)?.iter().enumerate() {
            let ok = matches!(var, json::Json::Obj(_))
                && var.get("name").and_then(|x| x.as_str()).is_some()
                && var
                    .get("fields")
                    .and_then(|x| x.as_arr())
                    .is_some_and(|fs| fs.iter().all(|t| t.as_str().is_some()));
            if !ok {
                return Err(format!(
                    "{ectx} has a malformed `variants[{j}]` (expected {{name: string, fields: [string]}})"
                ));
            }
        }
        let (line, col) = idx_defined_at(e, &source_file, &ectx)?;
        decls.push(IndexDecl {
            kind: "enum".into(),
            name: name.to_string(),
            signature: None,
            fields: None,
            line,
            col,
        });
    }
    Ok(IndexSnapshot {
        manifest: path.to_string(),
        package,
        source_file,
        fingerprint,
        decls,
    })
}

fn cmd_api_diff(args: &[OsString]) -> Result<ExitCode, String> {
    use std::collections::BTreeMap;
    let structs = args.len() == 3 && args[0] == "--structs";
    if args.len() != 2 && !structs {
        return Err("usage: cave api-diff [--structs] <before.json> <after.json>".into());
    }
    let args = if structs { &args[1..] } else { args };
    let load = |arg: &OsString| -> Result<IndexSnapshot, String> {
        let path = arg
            .to_str()
            .ok_or_else(|| "api-diff path is not valid UTF-8".to_string())?;
        load_export_snapshot_mode(path, true)
    };
    let before = load(&args[0])?;
    let after = load(&args[1])?;
    if structs {
        return api_diff_structs(&before, &after);
    }
    fn callables(s: &IndexSnapshot) -> Result<BTreeMap<&str, &IndexDecl>, String> {
        let mut map = BTreeMap::new();
        for d in &s.decls {
            if INDEX_FN_KINDS.contains(&d.kind.as_str()) && map.insert(d.name.as_str(), d).is_some()
            {
                return Err(format!(
                    "manifest `{}` has duplicate callable name `{}`",
                    render_untrusted(&s.manifest),
                    render_untrusted(&d.name)
                ));
            }
        }
        Ok(map)
    }
    let b = callables(&before)?;
    let a = callables(&after)?;
    if before.package != after.package {
        return Err(format!(
            "package labels differ: `{}` and `{}`",
            render_untrusted(&before.package),
            render_untrusted(&after.package)
        ));
    }
    let entry = |d: &IndexDecl| {
        format!(
            "{{\"name\":\"{}\",\"kind\":\"{}\",\"signature\":\"{}\"}}",
            json_escape(&d.name),
            json_escape(&d.kind),
            json_escape(d.signature.as_deref().unwrap_or(""))
        )
    };
    let added = a
        .iter()
        .filter(|(n, _)| !b.contains_key(*n))
        .map(|(_, d)| entry(d))
        .collect::<Vec<_>>()
        .join(",");
    let removed = b
        .iter()
        .filter(|(n, _)| !a.contains_key(*n))
        .map(|(_, d)| entry(d))
        .collect::<Vec<_>>()
        .join(",");
    let changed = b
        .iter()
        .filter_map(|(n, old)| {
            let new = a.get(n)?;
            if old.kind == new.kind && old.signature == new.signature {
                return None;
            }
            Some(format!(
                "{{\"name\":\"{}\",\"before\":{},\"after\":{}}}",
                json_escape(n),
                entry(old),
                entry(new)
            ))
        })
        .collect::<Vec<_>>()
        .join(",");
    println!("{{\"schema_version\":1,\"kind\":\"api-diff\",\"package\":\"{}\",\"before_fingerprint\":\"{}\",\"after_fingerprint\":\"{}\",\"scope\":\"callables\",\"added\":[{}],\"removed\":[{}],\"changed\":[{}]}}", json_escape(&before.package), json_escape(&before.fingerprint), json_escape(&after.fingerprint), added, removed, changed);
    Ok(ExitCode::SUCCESS)
}

fn api_diff_structs(before: &IndexSnapshot, after: &IndexSnapshot) -> Result<ExitCode, String> {
    use std::collections::{BTreeMap, BTreeSet};
    fn structs(s: &IndexSnapshot) -> Result<BTreeMap<&str, &IndexDecl>, String> {
        let mut map = BTreeMap::new();
        for d in s.decls.iter().filter(|d| d.kind == "struct") {
            if map.insert(d.name.as_str(), d).is_some() {
                return Err(format!(
                    "manifest `{}` has duplicate struct name `{}`",
                    render_untrusted(&s.manifest),
                    render_untrusted(&d.name)
                ));
            }
            let mut names = BTreeSet::new();
            for (name, _) in d.fields.as_ref().expect("export struct fields") {
                if !names.insert(name) {
                    return Err(format!(
                        "manifest `{}` struct `{}` has duplicate field name `{}`",
                        render_untrusted(&s.manifest),
                        render_untrusted(&d.name),
                        render_untrusted(name)
                    ));
                }
            }
        }
        Ok(map)
    }
    let b = structs(before)?;
    let a = structs(after)?;
    if before.package != after.package {
        return Err(format!(
            "package labels differ: `{}` and `{}`",
            render_untrusted(&before.package),
            render_untrusted(&after.package)
        ));
    }
    let fields = |d: &IndexDecl| {
        d.fields
            .as_ref()
            .expect("export struct fields")
            .iter()
            .map(|(name, ty)| {
                format!(
                    "{{\"name\":\"{}\",\"type\":\"{}\"}}",
                    json_escape(name),
                    json_escape(ty)
                )
            })
            .collect::<Vec<_>>()
            .join(",")
    };
    let entry = |d: &IndexDecl| {
        format!(
            "{{\"name\":\"{}\",\"fields\":[{}]}}",
            json_escape(&d.name),
            fields(d)
        )
    };
    let added = a
        .iter()
        .filter(|(n, _)| !b.contains_key(*n))
        .map(|(_, d)| entry(d))
        .collect::<Vec<_>>()
        .join(",");
    let removed = b
        .iter()
        .filter(|(n, _)| !a.contains_key(*n))
        .map(|(_, d)| entry(d))
        .collect::<Vec<_>>()
        .join(",");
    let changed = b
        .iter()
        .filter_map(|(n, old)| {
            let new = a.get(n)?;
            if old.fields == new.fields {
                return None;
            }
            Some(format!(
                "{{\"name\":\"{}\",\"before\":[{}],\"after\":[{}]}}",
                json_escape(n),
                fields(old),
                fields(new)
            ))
        })
        .collect::<Vec<_>>()
        .join(",");
    println!("{{\"schema_version\":1,\"kind\":\"api-diff\",\"package\":\"{}\",\"before_fingerprint\":\"{}\",\"after_fingerprint\":\"{}\",\"scope\":\"structs\",\"added\":[{}],\"removed\":[{}],\"changed\":[{}]}}", json_escape(&before.package), json_escape(&before.fingerprint), json_escape(&after.fingerprint), added, removed, changed);
    Ok(ExitCode::SUCCESS)
}

/// Canonical JSON for one indexed snapshot.
fn index_snapshot_json(s: &IndexSnapshot) -> String {
    let mut o = format!(
        "{{\"package\":\"{}\",\"manifest\":\"{}\",\"source_file\":\"{}\",\"source_fingerprint\":\"{}\",\"declarations\":[",
        json_escape(&s.package),
        json_escape(&s.manifest),
        json_escape(&s.source_file),
        json_escape(&s.fingerprint),
    );
    for (i, d) in s.decls.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "{{\"kind\":\"{}\",\"name\":\"{}\",",
            json_escape(&d.kind),
            json_escape(&d.name)
        ));
        match &d.signature {
            Some(sig) => o.push_str(&format!("\"signature\":\"{}\",", json_escape(sig))),
            None => o.push_str("\"signature\":null,"),
        }
        o.push_str(&format!(
            "\"defined_at\":{{\"file\":\"{}\",\"line\":{},\"col\":{}}}}}",
            json_escape(&s.source_file),
            d.line,
            d.col
        ));
    }
    o.push_str("]}");
    o
}

/// `cave search --build-index <manifest.json>...`: validate every explicitly named
/// exported manifest and print ONE versioned `api-search-index` artifact to stdout
/// (the caller saves it by redirection; nothing is written implicitly). It reads
/// only the operands — no compiler, no source, no network. All operands are
/// validated before anything is printed, so a bad input yields no partial artifact.
/// Snapshots are sorted canonically, so operand order does not change the bytes;
/// a repeated operand is recorded once per occurrence (preserving match multiplicity).
fn cmd_search_build_index(args: &[String]) -> Result<ExitCode, String> {
    let mut files: Vec<&str> = Vec::new();
    for a in args {
        match a.as_str() {
            "--build-index" => return Err("`--build-index` given more than once".into()),
            "--index" => {
                return Err(
                    "`--build-index` and `--index` are conflicting modes; build first, then query the saved index"
                        .into(),
                )
            }
            s if s.starts_with('-') => {
                return Err(format!(
                    "`--build-index` takes only manifest operands, found `{}` (filters belong to `--index` queries; a path beginning with `-` can be written `./{}`)",
                    render_untrusted(s),
                    render_untrusted(s)
                ))
            }
            s => files.push(s),
        }
    }
    if files.is_empty() {
        return Err(
            "usage: cave search --build-index <manifest.json>... (needs at least one exported manifest)"
                .into(),
        );
    }
    let mut snaps: Vec<(String, String, String)> = Vec::with_capacity(files.len());
    for f in files {
        let s = load_export_snapshot(f)?;
        snaps.push((
            s.package.clone(),
            s.manifest.clone(),
            index_snapshot_json(&s),
        ));
    }
    snaps.sort();
    let mut o = format!(
        "{{\"schema_version\":{SEARCH_INDEX_SCHEMA_VERSION},\"kind\":\"api-search-index\",\"manifest_schema_version\":{MANIFEST_SCHEMA_VERSION},\"snapshots\":["
    );
    for (i, (_, _, j)) in snaps.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(j);
    }
    o.push_str("]}");
    println!("{o}");
    Ok(ExitCode::SUCCESS)
}

/// Read and fully validate a saved `api-search-index` artifact.
fn load_search_index(path: &str) -> Result<Vec<IndexSnapshot>, String> {
    let d = render_untrusted(path);
    let text = read_utf8_operand(path, "index")?;
    let v = json::parse_strict(&text)
        .map_err(|e| format!("index `{d}` is not valid JSON: {}", render_untrusted(&e)))?;
    let ctx = format!("index `{d}`");
    match v.get("kind").and_then(|k| k.as_str()) {
        Some("api-search-index") => {}
        Some(other) => {
            return Err(format!(
                "{ctx} has kind `{}`, not `api-search-index` (regenerate it with `cave search --build-index`)",
                render_untrusted(other)
            ))
        }
        None => {
            return Err(format!(
                "{ctx} is missing a string `kind` (expected `api-search-index`)"
            ))
        }
    }
    idx_version(&v, SEARCH_INDEX_SCHEMA_VERSION, &ctx)?;
    match v
        .get("manifest_schema_version")
        .and_then(|j| j.as_exact_u64())
    {
        Some(n) if n == MANIFEST_SCHEMA_VERSION as u64 => {}
        _ => {
            return Err(format!(
                "{ctx} has a missing or unsupported `manifest_schema_version` (expected {MANIFEST_SCHEMA_VERSION})"
            ))
        }
    }
    let raw = idx_arr(&v, "snapshots", &ctx)?;
    if raw.is_empty() {
        return Err(format!(
            "{ctx} has an empty `snapshots` list (a built index records at least one manifest)"
        ));
    }
    let mut snaps = Vec::with_capacity(raw.len());
    for (i, s) in raw.iter().enumerate() {
        let sctx = format!("{ctx} snapshots[{i}]");
        if !matches!(s, json::Json::Obj(_)) {
            return Err(format!("{sctx} is not an object"));
        }
        let manifest = idx_str(s, "manifest", &sctx)?.to_string();
        let package = idx_str(s, "package", &sctx)?.to_string();
        let source_file = idx_str(s, "source_file", &sctx)?.to_string();
        let fingerprint = idx_str(s, "source_fingerprint", &sctx)?.to_string();
        if !is_valid_fingerprint(&fingerprint) {
            return Err(format!(
                "{sctx} has an invalid `source_fingerprint` `{}` (expected `fnv1a64:` + 16 lowercase hex digits)",
                render_untrusted(&fingerprint)
            ));
        }
        let mut decls = Vec::new();
        for (j, dj) in idx_arr(s, "declarations", &sctx)?.iter().enumerate() {
            let dctx = format!("{sctx} declarations[{j}]");
            let kind = idx_str(dj, "kind", &dctx)?;
            let is_fn = INDEX_FN_KINDS.contains(&kind);
            if !is_fn && kind != "struct" && kind != "enum" {
                return Err(format!(
                    "{dctx} has unknown declaration kind `{}` (expected fn, extern-fn, struct, or enum)",
                    render_untrusted(kind)
                ));
            }
            let name = idx_str(dj, "name", &dctx)?;
            let signature = match (is_fn, dj.get("signature")) {
                (true, Some(json::Json::Str(sig))) => Some(sig.clone()),
                (false, Some(json::Json::Null)) => None,
                (true, _) => {
                    return Err(format!(
                        "{dctx} is a `{}` without a string `signature`",
                        render_untrusted(kind)
                    ))
                }
                (false, _) => {
                    return Err(format!(
                        "{dctx} is a `{kind}`, whose `signature` must be null"
                    ))
                }
            };
            let (line, col) = idx_defined_at(dj, &source_file, &dctx)?;
            decls.push(IndexDecl {
                kind: kind.to_string(),
                name: name.to_string(),
                signature,
                fields: None,
                line,
                col,
            });
        }
        snaps.push(IndexSnapshot {
            manifest,
            package,
            source_file,
            fingerprint,
            decls,
        });
    }
    Ok(snaps)
}

/// Default and hard maximum page size of a `--symbol-prefix` query.
const PREFIX_DEFAULT_LIMIT: u64 = 50;
const PREFIX_MAX_LIMIT: u64 = 200;
/// Version of the `api-symbol-prefix-search` response.
const PREFIX_SEARCH_SCHEMA_VERSION: u32 = 1;

/// Parse a nonnegative decimal page argument (digits only; overflow is an error).
fn parse_page_arg(v: Option<&str>, flag: &str, default: u64) -> Result<u64, String> {
    match v {
        None => Ok(default),
        Some(t) if !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) => {
            t.parse::<u64>().map_err(|_| {
                format!(
                    "`{flag}` value `{}` is too large (expected a nonnegative integer that fits in 64 bits)",
                    render_untrusted(t)
                )
            })
        }
        Some(t) => Err(format!(
            "`{flag}` needs a nonnegative integer, got `{}`",
            render_untrusted(t)
        )),
    }
}

/// List distinct snapshot package labels from one fully validated index.
fn cmd_search_list_packages(args: &[String]) -> Result<ExitCode, String> {
    const USAGE: &str =
        "usage: cave search --list-packages <index.json> [--limit <n>] [--offset <n>]";
    let mut it = args.iter();
    let index = it
        .next()
        .ok_or_else(|| format!("`--list-packages` needs an index file; {USAGE}"))?;
    if is_prefix_option(index) || index == "--list-packages" {
        return Err(format!(
            "`--list-packages` is missing its index file; {USAGE}"
        ));
    }
    let mut limit = None;
    let mut offset = None;
    while let Some(arg) = it.next() {
        let (flag, value) = if arg == "--limit" || arg == "--offset" {
            let value = it
                .next()
                .filter(|v| !is_prefix_option(v) && v.as_str() != "--list-packages")
                .ok_or_else(|| format!("`{arg}` needs a value; {USAGE}"))?;
            (arg.as_str(), value.as_str())
        } else if let Some(value) = arg.strip_prefix("--limit=") {
            ("--limit", value)
        } else if let Some(value) = arg.strip_prefix("--offset=") {
            ("--offset", value)
        } else if arg == "--json" {
            continue;
        } else {
            return Err(format!(
                "unexpected argument `{}`; {USAGE}",
                render_untrusted(arg)
            ));
        };
        let slot = if flag == "--limit" {
            &mut limit
        } else {
            &mut offset
        };
        if slot.replace(value).is_some() {
            return Err(format!("`{flag}` given more than once"));
        }
    }
    let limit = parse_page_arg(limit, "--limit", PREFIX_DEFAULT_LIMIT)?;
    if limit == 0 || limit > PREFIX_MAX_LIMIT {
        return Err(format!("`--limit` must be between 1 and {PREFIX_MAX_LIMIT} (default {PREFIX_DEFAULT_LIMIT}), got {limit}"));
    }
    let offset = parse_page_arg(offset, "--offset", 0)?;
    let mut packages: Vec<String> = load_search_index(index)?
        .into_iter()
        .map(|s| s.package)
        .collect();
    packages.sort();
    packages.dedup();
    let total = packages.len() as u64;
    let start = offset.min(total) as usize;
    let end = offset.saturating_add(limit).min(total) as usize;
    let next = if (end as u64) < total {
        end.to_string()
    } else {
        "null".to_string()
    };
    let page = &packages[start..end];
    let mut out = format!("{{\"schema_version\":1,\"kind\":\"api-package-inventory\",\"total\":{total},\"offset\":{offset},\"limit\":{limit},\"count\":{},\"next_offset\":{next},\"packages\":[", page.len());
    for (i, package) in page.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(&json_escape(package));
        out.push('"');
    }
    out.push_str("]}");
    println!("{out}");
    Ok(ExitCode::SUCCESS)
}

/// `--index <index.json> --symbol-prefix <p> [--package <n>] [--limit n] [--offset n]`:
/// case-sensitive prefix search, exact name first, then the shared hit order, one
/// bounded page per call.
fn query_index_prefix(
    index: &str,
    prefix: &str,
    contains: bool,
    package: Option<&str>,
    kind: Option<&str>,
    limit: u64,
    offset: u64,
) -> Result<ExitCode, String> {
    let snaps = load_search_index(index)?;
    let mut hits: Vec<SearchHit> = Vec::new();
    for s in &snaps {
        if package.is_some_and(|p| p != s.package) {
            continue;
        }
        for d in s.decls.iter().filter(|d| {
            (if contains {
                d.name.contains(prefix)
            } else {
                d.name.starts_with(prefix)
            }) && kind.map_or(true, |k| k == d.kind)
        }) {
            hits.push(SearchHit {
                package: s.package.clone(),
                kind: d.kind.clone(),
                name: d.name.clone(),
                signature: d.signature.clone(),
                file: s.source_file.clone(),
                line: d.line,
                col: d.col,
                fingerprint: s.fingerprint.clone(),
                manifest: s.manifest.clone(),
            });
        }
    }
    // Rank false = exact name, true = longer prefix match; stable within a rank.
    let longer = |h: &SearchHit| h.name != prefix;
    hits.sort_by(|a, b| {
        (if contains { false } else { longer(a) })
            .cmp(&(if contains { false } else { longer(b) }))
            .then(a.package.cmp(&b.package))
            .then(a.name.cmp(&b.name))
            .then(a.kind.cmp(&b.kind))
            .then(a.manifest.cmp(&b.manifest))
    });
    let total = hits.len() as u64;
    let start = offset.min(total) as usize;
    let end = offset.saturating_add(limit).min(total) as usize;
    let page = &hits[start..end];
    let next = if (end as u64) < total {
        end.to_string()
    } else {
        "null".to_string()
    };
    let pkg = match package {
        Some(p) => format!("\"{}\"", json_escape(p)),
        None => "null".to_string(),
    };
    let (response_kind, query_key) = if contains {
        ("api-symbol-contains-search", "substring")
    } else {
        ("api-symbol-prefix-search", "prefix")
    };
    let mut o = format!(
        "{{\"schema_version\":{PREFIX_SEARCH_SCHEMA_VERSION},\"kind\":\"{response_kind}\",\"query\":{{\"{query_key}\":\"{}\",\"package\":{pkg}}},\"total\":{total},\"offset\":{offset},\"limit\":{limit},\"count\":{},\"next_offset\":{next},\"results\":[",
        json_escape(prefix),
        page.len()
    );
    for (i, h) in page.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        render_search_hit(&mut o, h);
    }
    o.push_str("]}");
    println!("{o}");
    Ok(ExitCode::SUCCESS)
}

/// `cave search --index <index.json> [--symbol <name>] [--package <name>]`: query a
/// saved index offline. Reads only the one index operand; the response is the same
/// schema-v1 object direct search prints (shared ordering and rendering), with each
/// hit carrying the manifest label, package, defining location, and fingerprint
/// recorded at build time. `unsupported_manifests` is always empty: an index only
/// ever contains validated manifests.
fn cmd_search_query_index(args: &[String]) -> Result<ExitCode, String> {
    const USAGE: &str =
        "usage: cave search --index <index.json> [--symbol <name>] [--package <name>] | --symbol-prefix <prefix> | --symbol-contains <text> [--package <name>] [--kind <kind>] [--limit <n>] [--offset <n>]";
    let mut it = args.iter();
    let index = match it.next() {
        None => return Err(format!("`--index` needs an index file; {USAGE}")),
        Some(s) if is_search_option(s) => {
            return Err(format!(
                "`--index` is missing its index file (found option `{}`); {USAGE}",
                render_untrusted(s)
            ))
        }
        Some(s) => s.clone(),
    };
    let mut want_symbol: Option<String> = None;
    let mut want_package: Option<String> = None;
    let mut want_prefix: Option<String> = None;
    let mut want_contains: Option<String> = None;
    let mut json_count = 0;
    let mut want_kind: Option<String> = None;
    let mut want_limit: Option<String> = None;
    let mut want_offset: Option<String> = None;
    // A spaced `--package` value is read before the mode is known; remember it so a
    // prefix query can reject one that is really a reserved prefix-mode option.
    let mut spaced_package: Option<String> = None;
    fn set(slot: &mut Option<String>, flag: &str, v: String) -> Result<(), String> {
        if slot.is_some() {
            return Err(format!("`{flag}` given more than once"));
        }
        *slot = Some(v);
        Ok(())
    }
    let spaced = |flag: &str, v: Option<&String>| -> Result<String, String> {
        let prefix_flag = matches!(
            flag,
            "--symbol-prefix" | "--symbol-contains" | "--kind" | "--limit" | "--offset"
        );
        match v {
            Some(v)
                if !(if prefix_flag {
                    is_filtered_prefix_option(v)
                } else {
                    is_search_option(v)
                }) =>
            {
                Ok(v.clone())
            }
            Some(v) => Err(format!(
                "`{flag}` is missing its value (found option `{}`); for a name that looks like an option, use `{flag}=<name>`",
                render_untrusted(v)
            )),
            None => Err(format!("`{flag}` needs a name")),
        }
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--symbol" => set(&mut want_symbol, "--symbol", spaced("--symbol", it.next())?)?,
            "--package" => {
                let v = spaced("--package", it.next())?;
                spaced_package = Some(v.clone());
                set(&mut want_package, "--package", v)?
            }
            "--symbol-prefix" => set(
                &mut want_prefix,
                "--symbol-prefix",
                spaced("--symbol-prefix", it.next())?,
            )?,
            "--symbol-contains" => set(&mut want_contains, "--symbol-contains", spaced("--symbol-contains", it.next())?)?,
            "--limit" => set(&mut want_limit, "--limit", spaced("--limit", it.next())?)?,
            "--kind" => set(&mut want_kind, "--kind", spaced("--kind", it.next())?)?,
            "--offset" => set(&mut want_offset, "--offset", spaced("--offset", it.next())?)?,
            "--json" => { json_count += 1; }
            "--index" => return Err("`--index` given more than once".into()),
            "--build-index" => {
                return Err(
                    "`--index` and `--build-index` are conflicting modes; build first, then query the saved index"
                        .into(),
                )
            }
            s => {
                // Equals form: strip the flag prefix exactly once, so
                // `--symbol=--symbol=x` searches for the literal `--symbol=x`.
                if let Some(v) = s.strip_prefix("--symbol=") {
                    set(&mut want_symbol, "--symbol", v.to_string())?;
                } else if let Some(v) = s.strip_prefix("--symbol-prefix=") {
                    set(&mut want_prefix, "--symbol-prefix", v.to_string())?;
                } else if let Some(v) = s.strip_prefix("--symbol-contains=") {
                    set(&mut want_contains, "--symbol-contains", v.to_string())?;
                } else if let Some(v) = s.strip_prefix("--limit=") {
                    set(&mut want_limit, "--limit", v.to_string())?;
                } else if let Some(v) = s.strip_prefix("--kind=") {
                    set(&mut want_kind, "--kind", v.to_string())?;
                } else if let Some(v) = s.strip_prefix("--offset=") {
                    set(&mut want_offset, "--offset", v.to_string())?;
                } else if let Some(v) = s.strip_prefix("--package=") {
                    set(&mut want_package, "--package", v.to_string())?;
                } else if s.starts_with('-') {
                    return Err(format!("unknown option `{}`; {USAGE}", render_untrusted(s)));
                } else {
                    return Err(format!(
                        "`--index` takes exactly one index operand, found extra operand `{}` (to search manifests directly: cave search [--symbol <name>] [--package <name>] <manifest.json>...)",
                        render_untrusted(s)
                    ));
                }
            }
        }
    }
    if want_prefix.is_some() && want_contains.is_some() {
        return Err(format!(
            "`--symbol-prefix` and `--symbol-contains` are conflicting selectors; {USAGE}"
        ));
    }
    let contains = want_contains.is_some();
    if contains && json_count > 1 {
        return Err("`--json` given more than once".into());
    }
    if let Some(prefix) = want_prefix.or(want_contains) {
        if contains && want_package.as_deref() == Some("") {
            return Err(format!("`--package` needs a nonempty name; {USAGE}"));
        }
        if is_filtered_prefix_option(&index) {
            return Err(format!(
                "`--index` is missing its index file (found option `{}`); {USAGE}",
                render_untrusted(&index)
            ));
        }
        if let Some(v) = spaced_package
            .as_deref()
            .filter(|v| is_filtered_prefix_option(v))
        {
            return Err(format!(
                "`--package` is missing its value (found option `{}`); for a name that looks like an option, use `--package=<name>`; {USAGE}",
                render_untrusted(v)
            ));
        }
        if want_symbol.is_some() {
            let selector = if contains {
                "--symbol-contains"
            } else {
                "--symbol-prefix"
            };
            return Err(format!(
                "`{selector}` cannot be combined with `--symbol` (use one selector); {USAGE}"
            ));
        }
        if contains && prefix.is_empty() {
            return Err(format!(
                "`--symbol-contains` needs a nonempty substring; {USAGE}"
            ));
        }
        if prefix.is_empty() {
            return Err(format!(
                "`--symbol-prefix` needs a nonempty prefix; {USAGE}"
            ));
        }
        if let Some(kind) = want_kind.as_deref() {
            if !matches!(kind, "fn" | "extern-fn" | "struct" | "enum") {
                return Err(format!(
                    "unknown declaration kind `{}` (expected fn, extern-fn, struct, or enum)",
                    render_untrusted(kind)
                ));
            }
        }
        let limit = parse_page_arg(want_limit.as_deref(), "--limit", PREFIX_DEFAULT_LIMIT)?;
        if limit == 0 || limit > PREFIX_MAX_LIMIT {
            return Err(format!(
                "`--limit` must be between 1 and {PREFIX_MAX_LIMIT} (default {PREFIX_DEFAULT_LIMIT}), got {limit}"
            ));
        }
        let offset = parse_page_arg(want_offset.as_deref(), "--offset", 0)?;
        return query_index_prefix(
            &index,
            &prefix,
            contains,
            want_package.as_deref(),
            want_kind.as_deref(),
            limit,
            offset,
        );
    }
    if want_kind.is_some() {
        return Err(format!(
            "`--kind` applies only to `--symbol-prefix` queries; {USAGE}"
        ));
    }
    if want_limit.is_some() || want_offset.is_some() {
        return Err(format!(
            "`--limit` and `--offset` apply only to `--symbol-prefix` queries; {USAGE}"
        ));
    }
    if want_symbol.is_none() && want_package.is_none() {
        return Err(format!(
            "an index query needs `--symbol <name>` and/or `--package <name>`; {USAGE}"
        ));
    }
    let snaps = load_search_index(&index)?;
    let mut hits: Vec<SearchHit> = Vec::new();
    for s in &snaps {
        if want_package.as_ref().is_some_and(|p| p != &s.package) {
            continue;
        }
        for d in &s.decls {
            if want_symbol.as_ref().is_some_and(|n| n != &d.name) {
                continue;
            }
            hits.push(SearchHit {
                package: s.package.clone(),
                kind: d.kind.clone(),
                name: d.name.clone(),
                signature: d.signature.clone(),
                file: s.source_file.clone(),
                line: d.line,
                col: d.col,
                fingerprint: s.fingerprint.clone(),
                manifest: s.manifest.clone(),
            });
        }
    }
    sort_search_hits(&mut hits);
    println!(
        "{}",
        render_search_response(&want_symbol, &want_package, &hits, &[])
    );
    Ok(ExitCode::SUCCESS)
}

fn cmd_repair_preview(args: &[OsString]) -> Result<ExitCode, String> {
    if args.len() != 3 {
        return Err(
            "usage: cave repair-preview <report.json> <index> <source.cave> (expected 3 operands)"
                .into(),
        );
    }
    let index = args[1]
        .to_str()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse::<usize>().ok())
        .ok_or("invalid diagnostic index")?;
    let report = std::fs::read(&args[0]).map_err(|e| format!("cannot read report: {e}"))?;
    let source = std::fs::read(&args[2]).map_err(|e| format!("cannot read source: {e}"))?;
    let text = std::str::from_utf8(&source).map_err(|_| "source is not valid UTF-8")?;
    let report = std::str::from_utf8(&report).map_err(|_| "report is not valid UTF-8")?;
    let value = json::parse_strict(report)
        .map_err(|e| format!("invalid report JSON: {}", render_untrusted(&e)))?;
    let version = value.get("schema_version");
    if version.and_then(|v| v.integer_token()).is_none()
        || version.and_then(|v| v.as_exact_u64()) != Some(2)
    {
        return Err("invalid report schema_version (expected 2)".into());
    }
    let diagnostics = value
        .get("diagnostics")
        .and_then(|v| v.as_arr())
        .ok_or("invalid report diagnostics array")?;
    let diagnostic = diagnostics
        .get(index)
        .ok_or("diagnostic index out of range")?;
    let fix = diagnostic
        .get("fix")
        .filter(|v| !matches!(v, json::Json::Null))
        .ok_or("selected diagnostic has no fix")?;
    let fingerprint = fix
        .get("fingerprint")
        .and_then(|v| v.as_str())
        .ok_or("invalid fix fingerprint")?;
    if !is_valid_fingerprint(fingerprint) {
        return Err("invalid fix fingerprint".into());
    }
    if fix.get("file").and_then(|v| v.as_str()).is_none() {
        return Err("invalid fix file label".into());
    }
    let edits = fix
        .get("edits")
        .and_then(|v| v.as_arr())
        .ok_or("invalid fix edits")?;
    if edits.len() != 1 {
        return Err("fix must contain exactly one edit".into());
    }
    let edit = &edits[0];
    let coordinate = |key: &str| -> Result<usize, String> {
        edit.get(key)
            .and_then(|v| v.as_exact_u64())
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n > 0)
            .ok_or_else(|| format!("invalid edit coordinate {key}"))
    };
    let line = coordinate("start_line")?;
    let col = coordinate("start_col")?;
    let end_line = coordinate("end_line")?;
    let end_col = coordinate("end_col")?;
    let replacement = edit
        .get("replacement")
        .and_then(|v| v.as_str())
        .ok_or("invalid edit replacement")?;
    use cave_syntax::token::TokenKind;
    let insertion = line == end_line
        && col == end_col
        && [TokenKind::RParen, TokenKind::RBracket, TokenKind::RBrace]
            .iter()
            .filter_map(|t| t.repair_insertion())
            .any(|s| s == replacement);
    let let_replacement =
        line == end_line && col.checked_add(3) == Some(end_col) && replacement == "var";
    if !insertion && !let_replacement {
        return Err("unsupported edit replacement".into());
    }
    if fingerprint != format!("fnv1a64:{}", fnv1a64_hex(&source)) {
        return Err("stale fix fingerprint does not match source".into());
    }
    let mut start = 0usize;
    for _ in 1..line {
        let next = source[start..]
            .iter()
            .position(|b| *b == b'\n')
            .ok_or("edit line past end of source")?;
        start = start
            .checked_add(next)
            .and_then(|n| n.checked_add(1))
            .ok_or("edit coordinate overflow")?;
    }
    let length = source[start..]
        .iter()
        .position(|b| *b == b'\n')
        .unwrap_or(source.len() - start);
    let offset = col
        .checked_sub(1)
        .and_then(|n| (n <= length).then_some(n))
        .and_then(|n| start.checked_add(n))
        .ok_or("edit column past end of line")?;
    if !text.is_char_boundary(offset) {
        return Err("edit column splits a UTF-8 character".into());
    }
    let end = if let_replacement {
        let end = offset.checked_add(3).ok_or("edit coordinate overflow")?;
        if end > start + length || source.get(offset..end) != Some(b"let") {
            return Err("replacement range must contain let".into());
        }
        end
    } else {
        offset
    };
    let mut preview = Vec::with_capacity(
        source
            .len()
            .checked_add(replacement.len())
            .ok_or("preview size overflow")?,
    );
    preview.extend_from_slice(&source[..offset]);
    preview.extend_from_slice(replacement.as_bytes());
    preview.extend_from_slice(&source[end..]);
    std::io::stdout()
        .lock()
        .write_all(&preview)
        .map_err(|e| format!("cannot write preview: {e}"))?;
    Ok(ExitCode::SUCCESS)
}

/// Schema version for the offline manifest fingerprint check (A2, ADR 0089 — the
/// freshness query search/export deliberately defer to a tool holding both inputs).
const VERIFY_SCHEMA_VERSION: u32 = 1;

/// A recorded `source_fingerprint` is well-formed iff it is `fnv1a64:` followed by
/// exactly 16 lowercase hexadecimal digits — the shape `export` writes. Anything else
/// (wrong prefix, wrong length, uppercase, non-hex) is rejected before comparison.
fn is_valid_fingerprint(s: &str) -> bool {
    match s.strip_prefix("fnv1a64:") {
        Some(hex) => {
            hex.len() == 16
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }
        None => false,
    }
}

/// `cave verify <manifest.json> <source.cave>`: an offline, read-only freshness check
/// for exactly one resolved export against one explicitly supplied local source file
/// (A2; ADR 0088 records the fingerprint, ADR 0089 leaves the comparison to a query
/// holding both inputs). It reads **only** the two operands — no compiler, no build,
/// no source execution, no network — and treats every path and manifest field as data.
///
/// On success it prints one deterministic JSON object
/// (`{schema_version, kind:"manifest-verification", recorded_fingerprint,
/// computed_fingerprint, matches}`) and exits 0; `matches` is exact string equality of
/// the two reported fingerprints. The result is **solely** equality of two
/// non-cryptographic FNV-1a fingerprints: it does not prove the manifest's API facts
/// describe the source (a manifest carrying an invented signature but the matching
/// fingerprint still reports `matches:true`), and makes no claim about authenticity,
/// dependency freshness, or build validity.
///
/// Every failure — wrong arity, an unreadable input, malformed or ambiguous JSON, a
/// manifest that is not a resolved `api-manifest` at the supported schema version, or a
/// missing/invalid fingerprint — returns `Err` (empty stdout, a specific stderr
/// diagnostic, exit 2). Diagnostics that echo a caller path or manifest content pass it
/// through `render_untrusted`, so one diagnostic stays one honest line.
fn cmd_verify(args: &[OsString]) -> Result<ExitCode, String> {
    // Exactly two positional operands. Paths are taken literally — a leading `-` is a
    // path, not a flag — so the surface stays tiny and hyphen-prefixed paths work.
    if args.len() != 2 {
        return Err(format!(
            "usage: cave verify <manifest.json> <source.cave> (expected 2 paths, got {})",
            args.len()
        ));
    }
    let manifest_path = Path::new(&args[0]);
    let source_path = Path::new(&args[1]);
    // Display forms for diagnostics, with control / line-separator / bidi characters
    // neutralized (a path need not be valid UTF-8, hence the lossy conversion first).
    let md = render_untrusted(&manifest_path.to_string_lossy());
    let sd = render_untrusted(&source_path.to_string_lossy());

    // Read the manifest (JSON text; must be UTF-8) and the source (raw bytes — the
    // fingerprint is computed over the exact bytes on disk, never a decoded form).
    let manifest_raw =
        std::fs::read(manifest_path).map_err(|e| format!("cannot read manifest `{md}`: {e}"))?;
    let manifest_text = String::from_utf8(manifest_raw)
        .map_err(|_| format!("manifest `{md}` is not valid UTF-8"))?;
    let source_bytes =
        std::fs::read(source_path).map_err(|e| format!("cannot read source `{sd}`: {e}"))?;

    // Parse strictly: rejects duplicate keys (on the decoded key), unescaped control
    // characters, leading-`+` numbers, malformed `\u`, and excessive nesting.
    let v = json::parse_strict(&manifest_text).map_err(|e| {
        format!(
            "manifest `{md}` is not valid JSON: {}",
            render_untrusted(&e)
        )
    })?;

    // It must be a resolved api-manifest at the supported schema version.
    match v.get("kind").and_then(|k| k.as_str()) {
        Some("api-manifest") => {}
        Some(other) => {
            return Err(format!(
                "manifest `{md}` has kind `{}`, not `api-manifest`",
                render_untrusted(other)
            ))
        }
        None => {
            return Err(format!(
                "manifest `{md}` is missing a string `kind` (expected `api-manifest`)"
            ))
        }
    }
    match v.get("resolved").and_then(|r| r.as_bool()) {
        Some(true) => {}
        Some(false) => {
            return Err(format!(
                "manifest `{md}` is unresolved (`resolved` is false); there is no API to verify"
            ))
        }
        None => {
            return Err(format!(
                "manifest `{md}` is missing a boolean `resolved` (expected true)"
            ))
        }
    }
    // Validate `schema_version` as an EXACT integer before any narrowing: a present
    // integer token that is not the supported version is reported by its exact text
    // (so `4294967297` / `-1` / an overflowing value are "unsupported", distinct from a
    // missing or fractional one). Never routes through `f64`.
    let sv = v.get("schema_version");
    match sv.and_then(|j| j.integer_token()) {
        Some(tok) => {
            if sv.and_then(|j| j.as_exact_u64()) != Some(MANIFEST_SCHEMA_VERSION as u64) {
                return Err(format!(
                    "manifest `{md}` has unsupported schema_version {} (this tool verifies version {MANIFEST_SCHEMA_VERSION})",
                    render_untrusted(tok)
                ));
            }
        }
        None => {
            return Err(format!(
                "manifest `{md}` has a missing or non-integer `schema_version` (expected {MANIFEST_SCHEMA_VERSION})"
            ))
        }
    }

    // The recorded fingerprint must be present, a string, and well-formed.
    let recorded = match v.get("source_fingerprint").and_then(|f| f.as_str()) {
        Some(s) => s.to_string(),
        None => {
            return Err(format!(
                "manifest `{md}` is missing a string `source_fingerprint`"
            ))
        }
    };
    if !is_valid_fingerprint(&recorded) {
        return Err(format!(
            "manifest `{md}` has an invalid `source_fingerprint` `{}` (expected `fnv1a64:` + 16 lowercase hex digits)",
            render_untrusted(&recorded)
        ));
    }

    // Compute the fingerprint over the source's raw bytes and compare for exact
    // equality of the two reported strings.
    let computed = format!("fnv1a64:{}", fnv1a64_hex(&source_bytes));
    let matches = recorded == computed;
    println!(
        "{{\"schema_version\":{VERIFY_SCHEMA_VERSION},\"kind\":\"manifest-verification\",\"recorded_fingerprint\":\"{}\",\"computed_fingerprint\":\"{}\",\"matches\":{matches}}}",
        json_escape(&recorded),
        json_escape(&computed),
    );
    Ok(ExitCode::SUCCESS)
}

const EXPLAIN_USAGE: &str = "usage: cave explain <CODE> [--json] | --list | --json";

const FMT_USAGE: &str = "usage: cave fmt [--check] [--] <file.cave>...";

/// `cave fmt` (ADR 0230): lay out each file canonically, changing only
/// whitespace. `--check` changes nothing: it lists each file that would
/// change on stdout and exits 1 if there is one. A file that cannot be
/// formatted (it does not parse, cannot be read or written, or is a link
/// or read-only) is left alone and reported on stderr, and the exit status
/// is 2, so CI can tell "would change" from "failed".
fn cmd_fmt(args: &[String]) -> Result<ExitCode, String> {
    let mut check = false;
    let mut files: Vec<&String> = Vec::new();
    let mut options_done = false;
    for a in args {
        if !options_done && a == "--" {
            options_done = true;
        } else if !options_done && a == "--check" {
            check = true;
        } else if !options_done && a.starts_with('-') {
            return Err(FMT_USAGE.into());
        } else {
            files.push(a);
        }
    }
    if files.is_empty() {
        return Err(FMT_USAGE.into());
    }
    let mut failed = false;
    let mut differs = false;
    for path in files {
        let shown = render_untrusted(path);
        match fmt_one(path, check) {
            Ok(false) => {}
            Ok(true) => {
                differs = true;
                if check {
                    println!("{shown}");
                }
            }
            Err(why) => {
                eprintln!("cave fmt: {shown}: {why}; left unchanged");
                failed = true;
            }
        }
    }
    Ok(if failed {
        ExitCode::from(2)
    } else if check && differs {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

/// Format one file; `Ok(true)` when it differs from its canonical layout
/// (and, without `check`, was rewritten).
fn fmt_one(path: &str, check: bool) -> Result<bool, String> {
    use cave_syntax::fmt::{format_source, FmtError};
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() {
        return Err("is a symbolic link (name the file it points to)".into());
    }
    if !meta.is_file() {
        return Err("not a regular file".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let src = String::from_utf8(bytes).map_err(|_| "not UTF-8".to_string())?;
    let out = match format_source(&src) {
        Ok(out) => out,
        Err(FmtError::Syntax(n)) => return Err(format!("{n} syntax error(s) (see `cave check`)")),
        Err(FmtError::CarriageReturn) => {
            return Err("has carriage returns; Cave source uses `\\n` line ends".into())
        }
        Err(FmtError::TokensChanged) => {
            return Err(
                "internal error: the layout would change the tokens (please report this file)"
                    .into(),
            )
        }
    };
    if out == src {
        return Ok(false);
    }
    if check {
        return Ok(true);
    }
    if meta.permissions().readonly() {
        return Err("is read-only".into());
    }
    // A write bit for someone else is not enough: the rename only needs the
    // directory, so ask whether this user may write the file itself (the
    // open neither truncates nor changes it).
    if std::fs::OpenOptions::new().write(true).open(path).is_err() {
        return Err("is not writable by you".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() > 1 {
            return Err("has other hard links, which a rewrite would separate".into());
        }
    }
    write_replacing(path, out.as_bytes(), &meta)?;
    Ok(true)
}

/// Write `bytes` to a new file beside `path`, created exclusively (an
/// existing file or link of that name is never opened) and readable only by
/// this user until it is complete, give it the original's mode through the
/// open file, then rename it over `path`, so an interrupted run never leaves
/// a half-written source file. A file owned by another user is refused,
/// since the new file would be this user's.
fn write_replacing(path: &str, bytes: &[u8], meta: &std::fs::Metadata) -> Result<(), String> {
    use std::io::Write;
    let target = std::path::Path::new(path);
    let dir = match target.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    let base = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    for attempt in 0..100u32 {
        let tmp = dir.join(format!(".{base}.cave-fmt-{}-{attempt}", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = match options.open(&tmp) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        };
        let fail = |e: String| {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            match file.metadata() {
                Ok(m) if m.uid() != meta.uid() => {
                    return fail(
                        "is owned by another user, and a rewrite would make it yours".into(),
                    )
                }
                Ok(_) => {}
                Err(e) => return fail(e.to_string()),
            }
        }
        let written = file
            .write_all(bytes)
            .and_then(|_| file.set_permissions(meta.permissions()))
            .and_then(|_| file.sync_all())
            .and_then(|_| std::fs::rename(&tmp, target));
        if let Err(e) = written {
            return fail(e.to_string());
        }
        return Ok(());
    }
    Err("could not create a temporary file beside it".into())
}

fn cmd_explain(args: &[String]) -> Result<ExitCode, String> {
    if args.len() == 2 && args.iter().filter(|a| a.as_str() == "--json").count() == 1 {
        let code = args.iter().find(|a| a.as_str() != "--json").unwrap();
        let bytes = code.as_bytes();
        if bytes.len() != 5
            || !matches!(bytes[0], b'E' | b'e')
            || !bytes[1..].iter().all(u8::is_ascii_digit)
        {
            return Err(EXPLAIN_USAGE.into());
        }
        let code = code.to_ascii_uppercase();
        let explanation = codes::explain(&code);
        let encoded = explanation
            .map(|s| format!("\"{}\"", json_escape(s)))
            .unwrap_or_else(|| "null".to_string());
        println!("{{\"schema_version\":{DIAGNOSTIC_EXPLANATION_SCHEMA_VERSION},\"kind\":\"diagnostic-explanation\",\"code\":\"{}\",\"resolved\":{},\"explanation\":{encoded}}}", json_escape(&code), explanation.is_some());
        return Ok(if explanation.is_some() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        });
    }
    if args.len() != 1 {
        return Err(EXPLAIN_USAGE.into());
    }
    // `cave explain --json` / `--list` dump the full, authoritative code table.
    if args.iter().any(|a| a == "--json") {
        let mut out = String::from("{\"schema_version\":1,\"codes\":[");
        for (i, (c, t)) in codes::all().iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"code\":\"{c}\",\"explanation\":{}}}",
                json_string(t)
            ));
        }
        out.push_str("]}");
        println!("{out}");
        return Ok(ExitCode::SUCCESS);
    }
    if args.iter().any(|a| a == "--list") {
        for (c, t) in codes::all() {
            println!("{c}  {t}");
        }
        return Ok(ExitCode::SUCCESS);
    }
    let Some(code) = args.first() else {
        return Err("usage: cave explain <CODE> | --list | --json".into());
    };
    if code.starts_with('-') {
        return Err(EXPLAIN_USAGE.into());
    }
    let normalized = code.to_uppercase();
    match codes::explain(&normalized) {
        Some(text) => {
            println!("{normalized}: {text}");
            Ok(ExitCode::SUCCESS)
        }
        None => {
            eprintln!("cave: unknown diagnostic code `{normalized}`");
            eprintln!("known codes:");
            for (c, t) in codes::all() {
                eprintln!("  {c}  {t}");
            }
            Ok(ExitCode::FAILURE)
        }
    }
}

// ----- helpers ------------------------------------------------------------

/// Minimal JSON string escaping for the explain table.
fn json_string(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn require_main(program: &cave_ir::Program) -> Result<(), ()> {
    if program.functions.iter().any(|f| f.is_main) {
        Ok(())
    } else {
        Err(())
    }
}

fn report_no_main(sm: &SourceMap) {
    eprintln!(
        "error[{}]: no `main` function found in `{}`",
        codes::NO_MAIN,
        sm.name()
    );
    eprintln!("  = note: a program needs `fn main() -> i32`");
}

fn default_stem(input: &Path) -> PathBuf {
    let stem = input.file_stem().unwrap_or(input.as_os_str());
    PathBuf::from(stem)
}

/// The link inputs for a build: the user's `--link` inputs, plus `-lcurl` when the
/// program uses the built-in `http` transport (ADR 0044) and `-lsqlite3` when it
/// uses the built-in `sqlite` binding (ADR 0048). Each external library is
/// appended only when its module is used, so an ordinary program links with
/// neither present.
fn link_inputs(
    links: &[PathBuf],
    requires_curl: bool,
    requires_sqlite: bool,
    requires_tls: bool,
    requires_libcrypto: bool,
) -> Vec<PathBuf> {
    let mut v = links.to_vec();
    if requires_curl {
        v.push(PathBuf::from("-lcurl"));
    }
    if requires_sqlite {
        v.push(PathBuf::from("-lsqlite3"));
    }
    if requires_tls {
        v.push(PathBuf::from("-lssl"));
        v.push(PathBuf::from("-lcrypto"));
    } else if requires_libcrypto {
        v.push(PathBuf::from("-lcrypto"));
    }
    v
}

/// Compile and link `c_path` to `out` with the C compiler, optimization and
/// extra flags chosen in `opts`. `c_kept` says whether `c_path` survives a
/// failure (`cave build --keep-c`), for the error message.
fn cc_compile(
    c_path: &Path,
    out: &Path,
    opts: &Options,
    links: &[PathBuf],
    has_externs: bool,
    c_kept: bool,
) -> Result<(), String> {
    let release = opts.release;
    let cc_override = opts.cc.as_deref();
    let copts = &opts.copts;
    // Compiler selection: `--cc` (most explicit, reproducible), else `$CC`, else
    // `cc`. Optimization: `-O2` with `--release`, else `-O0`; any `--copt` flags
    // are appended *after* the base `-O`, so `--copt -O3` / `--copt -march=...`
    // override it (the last `-O` on a gcc/clang command line wins).
    let cc = cc_override
        .map(|s| s.to_string())
        .or_else(|| std::env::var("CC").ok())
        .unwrap_or_else(|| "cc".to_string());
    let opt = if release { "-O2" } else { "-O0" };
    let mut cmd = Command::new(&cc);
    // `-ffp-contract=off`: `f64` arithmetic is never fused (ADR 0195).
    // `-fstack-clash-protection`: a large stack frame (a big fixed array)
    // is probed page by page, so it cannot jump over the stack's guard
    // page into other memory. Some distributions' compilers do this by
    // default and Debian's does not (ADR 0224).
    cmd.arg("-std=c11")
        .arg("-ffp-contract=off")
        .arg("-fstack-clash-protection")
        .arg(opt);
    for o in copts {
        cmd.arg(o);
    }
    cmd.arg(c_path);
    // Extra link inputs for the C FFI (ADR 0024): C sources, objects, archives
    // or `-l`/`-L` flags, appended so the host C toolchain links them in.
    for l in links {
        cmd.arg(l);
    }
    cmd.arg("-o").arg(out);
    let output = cmd
        .output()
        .map_err(|e| format!("failed to invoke C compiler `{cc}`: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // A missing native LIBRARY (a `--link -l<lib>` the linker cannot locate)
        // is a missing *system dependency*, not a problem with the generated code:
        // surface it as such so the user installs the library (or points at it
        // with `-L<dir>`), rather than inspecting the C output.
        if let Some(lib) = missing_library(&stderr) {
            return Err(format!(
                "linking failed: the native library `{lib}` was not found by the linker.\n\
                 It is a system dependency this build needs — install it (e.g. your \
                 distribution's `-dev`/`-devel` package), or pass its location with \
                 `--link -L<dir>`.\n\
                 Linker output:\n{}",
                stderr.trim_end()
            ));
        }
        // A link failure on a program with `extern "C"` declarations is almost
        // always an unresolved foreign symbol (ADR 0024): surface it clearly.
        if has_externs && mentions_undefined_symbol(&stderr) {
            return Err(format!(
                "linking failed: an `extern \"C\"` symbol was not found by the linker.\n\
                 Provide its definition with `--link <file.c|.o|.a>` (or a `-l<lib>` flag).\n\
                 Linker output:\n{}",
                stderr.trim_end()
            ));
        }
        let where_ = if c_kept {
            "kept for inspection"
        } else {
            "the file is removed after a failed build; `cave build --keep-c` keeps it beside the output"
        };
        return Err(format!(
            "C compiler `{cc}` failed on generated code `{}` ({where_}).\n{}",
            c_path.display(),
            stderr.trim_end()
        ));
    }
    Ok(())
}

/// Recognize a "missing library" link error across common linkers and return the
/// library name (the `-l<name>` the linker could not find), for an actionable
/// missing-system-dependency diagnostic. Forms handled:
///   GNU ld:  `cannot find -lcurl`
///   lld:     `unable to find library -lcurl`
///   macOS:   `library not found for -lcurl`
fn missing_library(stderr: &str) -> Option<String> {
    let lib_after = |s: &str, marker: &str| -> Option<String> {
        let i = s.find(marker)? + marker.len();
        let rest = &s[i..];
        // The library token is `-l<name>`; take up to the next whitespace/punct.
        let name: String = rest
            .chars()
            .take_while(|c| !c.is_whitespace() && *c != ':' && *c != ',' && *c != '\'')
            .collect();
        let name = name.trim_start_matches("-l");
        if name.is_empty() {
            None
        } else {
            Some(name.to_string())
        }
    };
    let s = stderr.to_ascii_lowercase();
    if s.contains("cannot find -l") {
        return lib_after(&s, "cannot find -l");
    }
    if s.contains("unable to find library -l") {
        return lib_after(&s, "unable to find library -l");
    }
    if s.contains("library not found for -l") {
        return lib_after(&s, "library not found for -l");
    }
    None
}

/// Heuristic recognition of an unresolved-symbol link error across common
/// linkers (GNU ld, lld, macOS ld), used only to improve the FFI diagnostic.
fn mentions_undefined_symbol(stderr: &str) -> bool {
    let s = stderr.to_ascii_lowercase();
    s.contains("undefined reference")
        || s.contains("undefined symbol")
        || s.contains("undefined symbols")
        || (s.contains("symbol") && s.contains("not defined"))
}

/// A best-effort unique temporary directory, removed on drop. Avoids a
/// third-party dependency for the single place M1 needs one.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Result<TempDir, String> {
        use std::time::{SystemTime, UNIX_EPOCH};
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("cave-{}-{}", std::process::id(), nanos));
        std::fs::create_dir_all(&path)
            .map_err(|e| format!("cannot create temp dir `{}`: {e}", path.display()))?;
        Ok(TempDir { path })
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

struct Options {
    input: PathBuf,
    /// The options given, by canonical name (`--link=x` is `--link`), in
    /// order, so a command can say which of them it does not use.
    given: Vec<String>,
    output: Option<PathBuf>,
    emit_c: bool,
    emit_ir: bool,
    release: bool,
    keep_c: bool,
    placement: cave_ir::Strategy,
    /// Explicit dependency roots `name=dir` (ADR 0017): `use name::Item`
    /// resolves module `name` under `dir`. Global (any module may use them).
    deps: Vec<(String, PathBuf)>,
    /// Package-scoped dependency edges (ADR 0032): `(importer source dir, alias,
    /// dependency source root)`. A module loaded from `importer dir` may import
    /// `alias` from `root`, and *only* modules whose package declared an alias
    /// may reference it. Supplied by Quarry after resolving the manifest graph.
    dep_edges: Vec<(PathBuf, String, PathBuf)>,
    /// Extra link inputs for the C FFI (ADR 0024), passed through to the C
    /// toolchain (`.c`/`.o`/`.a` files or `-l`/`-L` flags).
    links: Vec<PathBuf>,
    /// The C compiler to invoke for a native build (`--cc`). Overrides `$CC`;
    /// `None` falls back to `$CC`, then `cc`.
    cc: Option<String>,
    /// Extra arguments passed through to the C compiler (`--copt`, repeatable),
    /// appended after the base `-O` so they can override it (e.g. `-O3`,
    /// `-march=native`, `-flto`).
    copts: Vec<String>,
    /// Experimental: emit a structured C `while` for a canonical single-loop
    /// function instead of the default `goto` form (`--experimental-structured-loops`).
    structured_loops: bool,
    /// Inline single-use pure scalar values into their consumer instead of a
    /// named C temporary each. On by default; `--no-direct-locals` selects the
    /// previous emitter, and `--experimental-direct-locals` is a compatibility
    /// alias for the (now default) on state.
    direct_locals: bool,
}

impl Options {
    fn parse(args: &[String]) -> Result<Options, String> {
        let mut input: Option<PathBuf> = None;
        let mut output = None;
        let mut emit_c = false;
        let mut emit_ir = false;
        let mut release = false;
        let mut keep_c = false;
        let mut placement = cave_ir::Strategy::Heap;
        let mut deps: Vec<(String, PathBuf)> = Vec::new();
        let mut dep_edges: Vec<(PathBuf, String, PathBuf)> = Vec::new();
        let mut links: Vec<PathBuf> = Vec::new();
        let mut cc: Option<String> = None;
        let mut copts: Vec<String> = Vec::new();
        let mut structured_loops = false;
        // Direct-local value inlining is the default emitter; `--no-direct-locals`
        // selects the previous named-temporary emitter.
        let mut direct_locals = true;
        let mut given: Vec<String> = Vec::new();
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            // Values are taken by `it.next()` inside an arm, so a loop item
            // that starts with `-` is always an option.
            if arg.starts_with('-') {
                let name = arg.split_once('=').map_or(arg.as_str(), |(n, _)| n);
                if !given.iter().any(|g| g == name) {
                    given.push(name.to_string());
                }
            }
            match arg.as_str() {
                "-o" => {
                    let v = it
                        .next()
                        .ok_or_else(|| "`-o` requires a path argument".to_string())?;
                    output = Some(PathBuf::from(v));
                }
                "--emit-c" => emit_c = true,
                "--emit-ir" => emit_ir = true,
                "--release" => release = true,
                "--keep-c" => keep_c = true,
                "--experimental-placement" => {
                    let v = it.next().ok_or_else(|| {
                        "`--experimental-placement` requires `heap` or `data-stack`".to_string()
                    })?;
                    placement = parse_strategy(v)?;
                }
                other if other.starts_with("--experimental-placement=") => {
                    let v = other.trim_start_matches("--experimental-placement=");
                    placement = parse_strategy(v)?;
                }
                "--dep" => {
                    let v = it
                        .next()
                        .ok_or_else(|| "`--dep` requires `name=dir`".to_string())?;
                    deps.push(parse_dep(v)?);
                }
                other if other.starts_with("--dep=") => {
                    deps.push(parse_dep(other.trim_start_matches("--dep="))?);
                }
                "--dep-edge" => {
                    // Three following args: <importer source dir> <alias> <root>.
                    // Passed as separate args so paths may contain any character
                    // (spaces, `=`, `:`) without ambiguity.
                    let from = it.next().ok_or_else(|| {
                        "`--dep-edge` requires <importer-dir> <alias> <root>".to_string()
                    })?;
                    let alias = it.next().ok_or_else(|| {
                        "`--dep-edge` requires <importer-dir> <alias> <root>".to_string()
                    })?;
                    let root = it.next().ok_or_else(|| {
                        "`--dep-edge` requires <importer-dir> <alias> <root>".to_string()
                    })?;
                    if alias.is_empty() {
                        return Err("`--dep-edge` alias must not be empty".to_string());
                    }
                    dep_edges.push((PathBuf::from(from), alias.clone(), PathBuf::from(root)));
                }
                "--link" => {
                    let v = it
                        .next()
                        .ok_or_else(|| "`--link` requires a path or linker flag".to_string())?;
                    links.push(PathBuf::from(v));
                }
                other if other.starts_with("--link=") => {
                    links.push(PathBuf::from(other.trim_start_matches("--link=")));
                }
                "--cc" => {
                    let v = it
                        .next()
                        .ok_or_else(|| "`--cc` requires a C compiler program".to_string())?;
                    cc = Some(v.clone());
                }
                other if other.starts_with("--cc=") => {
                    cc = Some(other.trim_start_matches("--cc=").to_string());
                }
                "--copt" => {
                    let v = it
                        .next()
                        .ok_or_else(|| "`--copt` requires a C compiler argument".to_string())?;
                    copts.push(v.clone());
                }
                other if other.starts_with("--copt=") => {
                    copts.push(other.trim_start_matches("--copt=").to_string());
                }
                "--experimental-structured-loops" => structured_loops = true,
                // Default emitter; the flag remains a compatibility alias.
                "--experimental-direct-locals" => direct_locals = true,
                "--no-direct-locals" => direct_locals = false,
                other if other.starts_with('-') => {
                    return Err(format!("unknown option `{other}`"));
                }
                other => {
                    if input.is_some() {
                        return Err(format!(
                            "expected a single input file, but also got `{other}`"
                        ));
                    }
                    input = Some(PathBuf::from(other));
                }
            }
        }
        let input = input.ok_or_else(|| "expected an input file (a `.cave` path)".to_string())?;
        Ok(Options {
            input,
            given,
            output,
            emit_c,
            emit_ir,
            release,
            keep_c,
            placement,
            deps,
            dep_edges,
            links,
            cc,
            copts,
            structured_loops,
            direct_locals,
        })
    }
}

/// Warn (stderr) about each given option that `cmd` (`check` or `run`) does
/// not use: they share `build`'s option parser, so `cave run --emit-c` or
/// `cave check --release` is accepted but does nothing. A warning, not an
/// error, so existing invocations keep working.
fn warn_unused_options(opts: &Options, cmd: &str) {
    for name in &opts.given {
        let applies = match name.as_str() {
            "--dep" | "--dep-edge" => continue,
            "-o" | "--emit-c" | "--emit-ir" | "--keep-c" => "`build`",
            _ => "`build` and `run`",
        };
        if cmd == "check" || applies == "`build`" {
            eprintln!("cave: warning: `{name}` has no effect on `{cmd}`; it applies to {applies}");
        }
    }
}

fn parse_dep(v: &str) -> Result<(String, PathBuf), String> {
    match v.split_once('=') {
        Some((name, dir)) if !name.is_empty() && !dir.is_empty() => {
            Ok((name.to_string(), PathBuf::from(dir)))
        }
        _ => Err(format!("`--dep` expects `name=dir`, found `{v}`")),
    }
}

fn parse_strategy(v: &str) -> Result<cave_ir::Strategy, String> {
    match v {
        "heap" => Ok(cave_ir::Strategy::Heap),
        "data-stack" | "datastack" => Ok(cave_ir::Strategy::DataStack),
        "data-stack-all" => Ok(cave_ir::Strategy::DataStackAll),
        other => Err(format!(
            "unknown placement strategy `{other}` (expected `heap`, `data-stack`, or `data-stack-all`)"
        )),
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn fmt_temp_names_never_open_a_planted_link() {
        // Plant links at the first temporary names this process would use:
        // the rewrite must skip them (exclusive create), leave their target
        // alone, keep the mode, and leave the planted links in place.
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("cave-fmt-unit-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let outside = dir.join("outside.txt");
        std::fs::write(&outside, "keep\n").unwrap();
        let src = dir.join("p.cave");
        std::fs::write(&src, "old\n").unwrap();
        std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o640)).unwrap();
        let planted: Vec<_> = (0..3)
            .map(|n| dir.join(format!(".p.cave.cave-fmt-{}-{n}", std::process::id())))
            .collect();
        for p in &planted {
            std::os::unix::fs::symlink(&outside, p).unwrap();
        }
        let meta = std::fs::symlink_metadata(&src).unwrap();
        super::write_replacing(src.to_str().unwrap(), b"new\n", &meta).unwrap();
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep\n");
        assert_eq!(std::fs::read_to_string(&src).unwrap(), "new\n");
        assert_eq!(
            std::fs::metadata(&src).unwrap().permissions().mode() & 0o777,
            0o640
        );
        for p in &planted {
            assert!(std::fs::symlink_metadata(p)
                .unwrap()
                .file_type()
                .is_symlink());
            std::fs::remove_file(p).unwrap();
        }
        std::fs::remove_file(&outside).unwrap();
        std::fs::remove_file(&src).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    use super::{
        context_binding_display, context_budget_error, is_bidi_control, render_untrusted,
        resolve_module, ContextShape, ModResolve,
    };
    use super::{nearest_option_note, Options, BUILD_OPTIONS};
    use std::path::PathBuf;

    #[test]
    fn nearest_option_list_is_accepted() {
        // Every listed option parses (given an operand), so the note never
        // names an option the parser would reject.
        for opt in BUILD_OPTIONS {
            let args: Vec<String> = ["p.cave", opt, "heap", "x"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            let err = Options::parse(&args).err().unwrap_or_default();
            assert!(!err.contains("unknown option"), "{opt}: {err}");
        }
        let near = |bad: &str, extra: &[&str]| {
            nearest_option_note(&format!("unknown option `{bad}`"), extra)
        };
        assert_eq!(
            near("--relase", &[]).as_deref(),
            Some("note: the nearest compiler option is `--release`, one edit away")
        );
        assert!(near("--jsn", &["--json"]).unwrap().contains("`--json`"));
        assert!(near("--jsn", &[]).is_none());
        // Short or far: no note.
        assert!(near("-v", &[]).is_none());
        assert!(near("-O", &[]).is_none());
        assert!(near("--zzz", &[]).is_none());
        assert!(near("--link=x", &[]).is_none());
    }

    #[test]
    fn run_delimiter_matches_option_operands() {
        use super::{run_delimiter, Options};
        use std::ffi::OsString;
        let mut cases: Vec<Vec<&str>> = Vec::new();
        for option in [
            "-o",
            "--experimental-placement",
            "--dep",
            "--link",
            "--cc",
            "--copt",
        ] {
            cases.push(vec!["entry", option, "--", "--", "value"]);
            cases.push(vec!["entry", option]);
        }
        for position in 0..3 {
            let mut case = vec![
                "entry",
                "--dep-edge",
                "from",
                "alias",
                "root",
                "--",
                "value",
            ];
            case[2 + position] = "--";
            cases.push(case);
        }
        for option in [
            "--experimental-placement=heap",
            "--dep=x=y",
            "--link=x",
            "--cc=cc",
            "--copt=x",
        ] {
            cases.push(vec!["entry", option, "--", "value"]);
        }
        for case in cases {
            let os: Vec<OsString> = case.iter().map(OsString::from).collect();
            let split = run_delimiter(&os);
            let prefix: Vec<String> = case[..split].iter().map(|s| (*s).to_string()).collect();
            let mut with_delimiter = prefix.clone();
            with_delimiter.push("--".into());
            // A complete prefix makes the following `--` an unknown option;
            // invalid operands retain their earlier diagnostic.
            let before = Options::parse(&prefix).err();
            let after = Options::parse(&with_delimiter).err();
            if let Some(err) = before {
                if !err.contains("requires") {
                    assert_eq!(after.as_deref(), Some(err.as_str()));
                }
            } else {
                assert_eq!(after.as_deref(), Some("unknown option `--`"));
            }
            if split < case.len() {
                assert_eq!(case[split], "--");
                assert_eq!(case[split + 1], "value");
            }
        }
        assert_eq!(run_delimiter(&["--".into(), "entry".into()]), 0);
    }

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cave-ctxbind-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn repair_fingerprint_uses_parsed_entry_and_dependency_snapshots() {
        for dependency in [false, true] {
            for newline in [false, true] {
                for delete in [false, true] {
                    let tag = format!("snapshot-{dependency}-{newline}-{delete}");
                    let dir = scratch(&tag);
                    let entry = dir.join("main.cave");
                    let dep = dir.join("lib.cave");
                    let original = format!(
                        "{}{}",
                        if dependency {
                            "pub fn f() -> i32 { return 0"
                        } else {
                            "fn main() -> i32 { return 0"
                        },
                        if newline { "\n" } else { "" }
                    );
                    let entry_source = if dependency {
                        "use lib::f\nfn main() -> i32 { return f() }\n"
                    } else {
                        &original
                    };
                    std::fs::write(&entry, entry_source).unwrap();
                    if dependency {
                        std::fs::write(&dep, &original).unwrap();
                    }
                    let deps = if dependency {
                        vec![("lib".to_string(), dir.clone())]
                    } else {
                        vec![]
                    };
                    let fe = super::frontend(&entry, &deps, &[]).unwrap();
                    let target = if dependency { &dep } else { &entry };
                    let replacement = "replacement source";
                    if delete {
                        std::fs::remove_file(target).unwrap();
                    } else {
                        std::fs::write(target, replacement).unwrap();
                    }
                    let output = super::render_diagnostics_json(&fe.diags, &fe.sm);
                    let parsed = super::json::parse_strict(&output).unwrap();
                    let fixes: Vec<_> = parsed
                        .get("diagnostics")
                        .unwrap()
                        .as_arr()
                        .unwrap()
                        .iter()
                        .filter_map(|d| d.get("fix").filter(|f| f.get("fingerprint").is_some()))
                        .collect();
                    assert!(!fixes.is_empty(), "{tag}: {output}");
                    let fix = fixes[0];
                    assert_eq!(
                        fix.get("file").unwrap().as_str(),
                        Some(target.to_str().unwrap())
                    );
                    let fingerprint =
                        format!("fnv1a64:{}", super::fnv1a64_hex(original.as_bytes()));
                    assert_eq!(
                        fix.get("fingerprint").unwrap().as_str(),
                        Some(fingerprint.as_str())
                    );
                    assert_ne!(
                        fingerprint,
                        format!("fnv1a64:{}", super::fnv1a64_hex(replacement.as_bytes()))
                    );
                    if dependency {
                        assert_ne!(
                            fingerprint,
                            format!("fnv1a64:{}", super::fnv1a64_hex(entry_source.as_bytes()))
                        );
                    }
                    let edit = &fix.get("edits").unwrap().as_arr().unwrap()[0];
                    let line = if newline { 2 } else { 1 };
                    let col = if newline {
                        1
                    } else {
                        original.len() as u64 + 1
                    };
                    for (key, expected) in [
                        ("start_line", line),
                        ("end_line", line),
                        ("start_col", col),
                        ("end_col", col),
                    ] {
                        assert_eq!(
                            edit.get(key).unwrap().as_exact_u64(),
                            Some(expected),
                            "{tag}"
                        );
                    }
                    std::fs::remove_dir_all(dir).unwrap();
                }
            }
        }
    }

    #[test]
    fn repair_rejects_invalid_or_cross_segment_edits() {
        use cave_diagnostics::{Diagnostic, DiagnosticId, Diagnostics, Edit, Fix, SourceMap, Span};
        let mut sm = SourceMap::new("first", "abc");
        sm.add_file("second", 4, "xy");
        for spans in [
            vec![],
            vec![Span::new(2, 4)],
            vec![Span::new(3, 4)],
            vec![Span::point(7)],
            vec![Span::new(2, 1)],
            vec![Span::point(1), Span::point(4)],
        ] {
            let mut diags = Diagnostics::new();
            diags.push(
                Diagnostic::error(DiagnosticId("E0100"), Span::point(0), "test").with_fix(Fix {
                    rationale: "test".into(),
                    edits: spans
                        .into_iter()
                        .map(|span| Edit {
                            span,
                            replacement: "x".into(),
                        })
                        .collect(),
                }),
            );
            assert!(super::render_diagnostics_json(&diags, &sm).contains("\"fix\":null"));
        }
    }

    #[test]
    fn diagnostic_ranges_validate_each_span() {
        use cave_diagnostics::{Diagnostic, DiagnosticId, Diagnostics, SourceMap, Span};
        let mut sm = SourceMap::new("first", "abc");
        sm.add_file("second", 4, "xy");
        for (span, expected) in [
            (Span::point(0), Some((0, 0))),
            (Span::point(3), Some((3, 3))),
            (Span::point(4), Some((0, 0))),
            (Span::point(6), Some((2, 2))),
            (Span::new(2, 4), None),
            (Span::new(2, 1), None),
            (Span::point(7), None),
        ] {
            let mut diags = Diagnostics::new();
            diags.push(
                Diagnostic::error(DiagnosticId("E0100"), span, "test").with_label(span, "related"),
            );
            let output = super::render_diagnostics_json(&diags, &sm);
            let parsed = super::json::parse_strict(&output).unwrap();
            let diag = &parsed.get("diagnostics").unwrap().as_arr().unwrap()[0];
            for location in [
                diag.get("primary").unwrap(),
                &diag.get("related").unwrap().as_arr().unwrap()[0],
            ] {
                let range = location.get("byte_range").unwrap();
                if let Some((start, end)) = expected {
                    assert_eq!(range.get("start").unwrap().as_exact_u64(), Some(start));
                    assert_eq!(range.get("end").unwrap().as_exact_u64(), Some(end));
                } else {
                    assert!(matches!(range, super::json::Json::Null));
                }
            }
        }
        let sm = SourceMap::new("utf8", "é");
        let mut diags = Diagnostics::new();
        diags.push(Diagnostic::error(
            DiagnosticId("E0100"),
            Span::point(1),
            "test",
        ));
        let output = super::render_diagnostics_json(&diags, &sm);
        let parsed = super::json::parse_strict(&output).unwrap();
        let primary = parsed.get("diagnostics").unwrap().as_arr().unwrap()[0]
            .get("primary")
            .unwrap();
        assert!(matches!(
            primary.get("byte_range"),
            Some(super::json::Json::Null)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn context_binding_keeps_selected_root_and_entry_across_symlink() {
        let base = scratch("symlink");
        let pkg = base.join("pkg");
        let outside = base.join("outside");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(
            outside.join("target_other.cave"),
            "pub fn f() -> i32 { return 1 }\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(outside.join("target_other.cave"), pkg.join("dep.cave"))
            .unwrap();
        let entry = base.join("main.cave");
        let deps = vec![("dep".to_string(), pkg.clone())];
        let ModResolve::Found { binding, .. } = resolve_module(&entry, "dep", &deps, &[]) else {
            panic!("dep must resolve");
        };
        assert_eq!(binding.root, pkg);
        assert_eq!(binding.entry, PathBuf::from("dep.cave"));
        assert_eq!(
            binding.canonical,
            std::fs::canonicalize(outside.join("target_other.cave")).unwrap()
        );
        let (root, file) = context_binding_display(&binding);
        assert_eq!(file, "dep.cave");
        assert_eq!(root, pkg.display().to_string());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn context_binding_preserves_non_utf8_root() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let base = scratch("nonutf8");
        let pkg = base.join(OsStr::from_bytes(b"pk\xFFg"));
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::write(pkg.join("dep.cave"), "pub fn f() -> i32 { return 1 }\n").unwrap();
        let entry = base.join("main.cave");
        let deps = vec![("dep".to_string(), pkg.clone())];
        let ModResolve::Found { binding, .. } = resolve_module(&entry, "dep", &deps, &[]) else {
            panic!("dep must resolve");
        };
        assert_eq!(
            binding.root.as_os_str().as_bytes(),
            pkg.as_os_str().as_bytes()
        );
        assert!(std::fs::metadata(binding.root.join(&binding.entry)).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// `LineIndex` answers exactly as the whole-file scans it replaces, at
    /// every offset (including past the end) of awkward texts.
    #[test]
    fn line_index_matches_whole_file_scans() {
        let texts = [
            "",
            "\n",
            "\n\n",
            "a",
            "a\n",
            "pub fn f() {}\n",
            "/// doc\r\n/// two\r\npub fn f() {}\r\n",
            "/// é ü\n////not\n/// x\n  pub struct S {}\nfn g() {}",
            "x\n/// a\n\n/// b\npub enum E { A }\n",
        ];
        for t in texts {
            let ix = crate::LineIndex::new(t);
            // Spans always fall on char boundaries (the old scan slices there).
            for off in (0..=t.len() as u32 + 2)
                .filter(|&o| o as usize > t.len() || t.is_char_boundary(o as usize))
            {
                assert_eq!(
                    ix.line_col(off),
                    crate::offset_line_col(t, off),
                    "{t:?} @ {off}"
                );
            }
            let n = t.split('\n').count() as u32;
            for line in 0..=n + 1 {
                for col in 0..=t.len() as u32 + 2 {
                    let old = {
                        // The original whole-file implementation, kept here as
                        // the oracle.
                        let lines: Vec<&str> = t.split('\n').collect();
                        (|| {
                            let mut i = (line as usize).checked_sub(1)?;
                            let decl = lines.get(i)?;
                            let before = decl.get(..(col as usize).checked_sub(1)?)?;
                            if !before.trim_start().starts_with("pub") {
                                return None;
                            }
                            let mut docs: Vec<&str> = Vec::new();
                            while i > 0 {
                                let above = lines.get(i - 1)?.trim_start();
                                let Some(rest) = above.strip_prefix("///") else {
                                    break;
                                };
                                if rest.starts_with('/') {
                                    break;
                                }
                                let rest = rest.strip_suffix('\r').unwrap_or(rest);
                                docs.push(rest.strip_prefix(' ').unwrap_or(rest));
                                i -= 1;
                            }
                            if docs.is_empty() {
                                return None;
                            }
                            docs.reverse();
                            Some(docs.join("\n"))
                        })()
                    };
                    assert_eq!(
                        crate::doc_above_in(&ix, line, col),
                        old,
                        "{t:?} {line}:{col}"
                    );
                }
            }
        }
    }

    fn shape(total: usize, offset: usize) -> ContextShape<'static> {
        ContextShape {
            alias: "dep",
            root: "/r",
            base: "dep.cave",
            fp: "0123456789abcdef",
            total,
            offset,
            // Non-empty, so the budget properties cover the external field.
            external: Box::leak(vec!["m::T".to_string()].into_boxed_slice()),
            // Likewise the undescribed list.
            undescribed: Box::leak(
                vec![("K".to_string(), "a public constant".to_string())].into_boxed_slice(),
            ),
        }
    }

    /// Fragments of varying width, so the page metadata and cumulative sizes cross
    /// decimal-width boundaries (9->10, 99->100 declarations).
    fn frags(n: usize) -> Vec<String> {
        (0..n)
            .map(|i| format!("{{\"n\":\"{}\"}}", "x".repeat(1 + (i * 7) % 23)))
            .collect()
    }

    /// Rendered payload bytes for `k` declarations of `fr` from the shape's offset.
    fn rendered(s: &ContextShape, budget: Option<usize>, fr: &[String], k: usize) -> usize {
        let v: Vec<&str> = fr[s.offset..s.offset + k]
            .iter()
            .map(|x| x.as_str())
            .collect();
        s.render(budget, &v, k).len() + 1
    }

    #[test]
    fn calculated_sizes_equal_rendered_bytes_across_width_changes() {
        for total in [0usize, 1, 9, 10, 11, 99, 100, 101] {
            let fr = frags(total);
            for offset in [0usize, total / 2, total] {
                let s = shape(total, offset);
                let lens: Vec<usize> = fr[offset..].iter().map(|f| f.len()).collect();
                for budget in [9usize, 10, 99, 100, 999, 1000, 99_999, 100_000] {
                    let mut seen = 0;
                    ContextShape::for_each_page(&lens, |k, cum| {
                        seen += 1;
                        assert_eq!(
                            s.len_for(budget, k, cum),
                            rendered(&s, Some(budget), &fr, k),
                            "total={total} offset={offset} budget={budget} k={k}"
                        );
                    });
                    assert!(seen >= 1);
                }
            }
        }
    }

    #[test]
    fn plan_returns_longest_fitting_prefix_and_minimum_is_exact() {
        for total in [0usize, 1, 2, 9, 10, 11, 99, 100, 101] {
            let fr = frags(total);
            for offset in [0usize, total / 3, total] {
                let s = shape(total, offset);
                let lens: Vec<usize> = fr[offset..].iter().map(|f| f.len()).collect();
                let n = total - offset;
                let kmin = usize::from(n > 0);
                // Brute-force oracle over every admissible page.
                let fits = |b: usize| -> Option<usize> {
                    (kmin..=n)
                        .filter(|&k| rendered(&s, Some(b), &fr, k) <= b)
                        .max()
                };
                let min = match s.plan(Some(0), &lens) {
                    Err(m) => m,
                    Ok(_) => panic!("budget 0 cannot fit a payload"),
                };
                assert!(
                    fits(min).is_some(),
                    "minimum {min} succeeds (total={total})"
                );
                assert_eq!(s.plan(Some(min), &lens), Ok(fits(min).unwrap()));
                assert!(
                    fits(min - 1).is_none(),
                    "one byte less fails (total={total})"
                );
                assert!(s.plan(Some(min - 1), &lens).is_err());
                for b in [min, min + 1, min + 50, min + 400, min + 5000] {
                    assert_eq!(s.plan(Some(b), &lens).ok(), fits(b), "b={b} total={total}");
                    if n > 0 {
                        assert!(s.plan(Some(b), &lens).unwrap() >= 1, "cursor advances");
                    }
                }
                assert_eq!(s.plan(None, &lens), Ok(n));
            }
        }
    }

    #[test]
    fn complete_page_smaller_than_an_incomplete_candidate_is_chosen() {
        // The completed page drops `how_to_request`, so with one long final
        // declaration the complete page can be smaller than the incomplete k-1 page.
        let fr = vec!["{\"a\":1}".to_string(), "{\"b\":2}".to_string()];
        let s = shape(2, 0);
        let lens: Vec<usize> = fr.iter().map(|f| f.len()).collect();
        let complete = rendered(&s, Some(1000), &fr, 2);
        let incomplete = rendered(&s, Some(1000), &fr, 1);
        assert!(complete < incomplete, "{complete} < {incomplete}");
        // Budget between them: only the completed page fits.
        let b = complete.max(incomplete - 1);
        assert!(rendered(&s, Some(b), &fr, 2) <= b);
        assert_eq!(s.plan(Some(b), &lens), Ok(2));
    }

    #[test]
    fn empty_completed_page_at_or_past_the_end() {
        let fr = frags(3);
        let s = shape(3, 3);
        let lens: Vec<usize> = Vec::new();
        let min = s.plan(Some(0), &lens).unwrap_err();
        assert_eq!(
            min,
            rendered(&s, Some(min), &fr, 0),
            "minimum is the empty completed page, at the retry budget's own width"
        );
        assert_eq!(s.plan(Some(min), &lens), Ok(0));
        assert!(s.plan(Some(min - 1), &lens).is_err());
    }

    #[test]
    fn budget_error_escapes_caller_controlled_alias() {
        let e = context_budget_error(5, "a\u{1b}[31m\n\u{202e}b", 123);
        assert!(!e.chars().any(is_unsafe_display_char), "{e:?}");
        assert!(e.contains("\\u{001b}") && e.contains("123 bytes"));
    }

    /// Is `c` one of the classes `render_untrusted` must never leave raw?
    fn is_unsafe_display_char(c: char) -> bool {
        let cp = c as u32;
        cp < 0x20
            || cp == 0x7f
            || (0x80..=0x9f).contains(&cp)
            || cp == 0x2028
            || cp == 0x2029
            || is_bidi_control(cp)
    }

    #[test]
    fn escapes_c0_del_and_c1_controls() {
        assert_eq!(render_untrusted("\u{00}"), "\\u{0000}");
        assert_eq!(render_untrusted("\u{09}"), "\\u{0009}"); // TAB
        assert_eq!(render_untrusted("\u{0a}"), "\\u{000a}"); // LF
        assert_eq!(render_untrusted("\u{1b}"), "\\u{001b}"); // ESC
        assert_eq!(render_untrusted("\u{7f}"), "\\u{007f}"); // DEL
        assert_eq!(render_untrusted("\u{80}"), "\\u{0080}"); // first C1
        assert_eq!(render_untrusted("\u{85}"), "\\u{0085}"); // NEL
        assert_eq!(render_untrusted("\u{9f}"), "\\u{009f}"); // last C1
    }

    #[test]
    fn escapes_line_and_paragraph_separators() {
        assert_eq!(render_untrusted("\u{2028}"), "\\u{2028}");
        assert_eq!(render_untrusted("\u{2029}"), "\\u{2029}");
    }

    #[test]
    fn escapes_every_required_bidi_control() {
        // The exact set the acceptance criteria call out explicitly.
        for &cp in &[
            0x061cu32, 0x200e, 0x200f, 0x202a, 0x202b, 0x202c, 0x202d, 0x202e, 0x2066, 0x2067,
            0x2068, 0x2069,
        ] {
            assert!(is_bidi_control(cp), "U+{cp:04X} should be Bidi_Control");
            let c = char::from_u32(cp).unwrap();
            assert_eq!(render_untrusted(&c.to_string()), format!("\\u{{{cp:04x}}}"));
        }
    }

    #[test]
    fn leaves_ordinary_printable_unicode_legible() {
        for s in ["hello", "café", "日本語", "αβγ", "smile 🙂", "a_b-c.2"] {
            assert_eq!(render_untrusted(s), s);
        }
    }

    #[test]
    fn output_has_no_raw_controls_or_bidi() {
        // Ordinary text interleaved with one character from every escaped class.
        let input = "run\u{1b}[31m\u{202e}evil\u{2028}\u{7f}\u{9f}\u{061c}end";
        let out = render_untrusted(input);
        assert!(
            !out.chars().any(is_unsafe_display_char),
            "rendered output must contain no raw control, separator, or bidi characters: {out:?}"
        );
        // Legible text on either side of the escapes is preserved verbatim.
        assert!(out.starts_with("run"));
        assert!(out.contains("evil"));
        assert!(out.ends_with("end"));
    }
}
