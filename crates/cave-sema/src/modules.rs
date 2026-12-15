//! Module linking (ADR 0017): combine several parsed modules into one AST whose
//! top-level declarations and references carry globally-unique, module-qualified
//! names (`qualifier::name`). The existing single-module checker then runs on the
//! combined AST, treating a qualified name as an opaque identifier.
//!
//! Package-scoped module identity (ADR 0034): a module's `name` is its
//! package-scoped *qualifier*, assigned by the loader from the module's canonical
//! source file — NOT the alias an importer wrote. An import alias belongs to the
//! importer; the loader records how each importer's alias resolves in
//! `import_map[(importer qualifier, alias)] = target qualifier`, and the linker
//! qualifies every cross-module reference through that map. So the same package
//! reached under two aliases (or a symlink) is one qualifier and one nominal
//! type, while two packages with a same-named module get distinct qualifiers.
//! Diagnostics keep the source-level alias the importer wrote.
//!
//! Resolution rules: a declaration is private unless `pub`; `use m::item` brings
//! an exported name into scope; a direct `m::item` reference works without a
//! `use`; import/local name collisions are errors; a struct's identity is its
//! defining module plus name. Local variables (`ExprKind::Name`) are *not*
//! module-scoped and are left untouched — only function, struct, and type
//! references are qualified.

use cave_diagnostics::{codes, Diagnostic, Diagnostics, Span};
use cave_syntax::ast::*;
use std::collections::HashMap;

/// Compiler builtins are not module-scoped and are never qualified. Must match
/// `check::is_builtin_name`.
fn is_builtin(name: &str) -> bool {
    matches!(
        name,
        "print" | "seq_new" | "push" | "len" | "is_utf8" | "to_str" | "to_bytes"
    )
}

/// Modules named by this module's `use` declarations. A `use`'s first segment
/// is unambiguously a module (never an enum type), so the loader can require
/// these files to exist (E0600), unlike bare `Enum::Variant` qualifiers.
pub fn use_modules(m: &Module) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for u in &m.uses {
        if !found.contains(&u.module) {
            found.push(u.module.clone());
        }
    }
    found
}

/// Module names referenced by a parsed module — via `use` declarations and via
/// qualified references (`m::f`, `m::T`) — so the loader knows what to load
/// next (ADR 0017). Deduplicated, order-stable.
pub fn referenced_modules(m: &Module) -> Vec<String> {
    let mut modules: Vec<String> = Vec::new();
    let Refs { all, typed, .. } = references(m);
    for (module, item) in all {
        // In an expression, `S::V` with this module's own `enum S` (and no
        // `use S`) resolves to the enum, as the linker does (`enum_qualifier`),
        // whether or not `V` is one of its variants (a missing one is E0702):
        // it is not a module reference, so no module `S` is loaded for it. A
        // qualified type (`&S::V`) or struct literal (`S::V { … }`) always names
        // a module item.
        let own_variant = !m.uses.iter().any(|u| u.module == module)
            && !typed.iter().any(|(tm, ti)| *tm == module && *ti == item)
            && m.enums.iter().any(|e| e.name == module);
        if own_variant {
            continue;
        }
        if !modules.contains(&module) {
            modules.push(module);
        }
    }
    modules
}

/// Whether a module names the built-in `File` type anywhere (a signature, an
/// annotation, a cast, a type argument). `File`'s destructor calls the `fs`
/// module's `cave_fs_close`, so the loader loads `fs` for such a module even
/// when it makes no `fs::` call (ADR 0135).
///
/// A module declaring its own `struct File` or `enum File`, or importing one
/// with `use m::File`, shadows the built-in there, so its `File` names that
/// type and it gets no edge. (`use fs::File` is E0602: `fs` has no item
/// `File`, so such a `use` never names the built-in.)
pub fn mentions_file_type(m: &Module) -> bool {
    let own_file = m.structs.iter().any(|s| s.name == "File")
        || m.enums.iter().any(|e| e.name == "File")
        || m.uses.iter().any(|u| u.item == "File" && u.module != "fs");
    !own_file && references(m).file_type
}

/// Every `(module, item)` pair a module names: its `use` declarations and each
/// qualified reference in signatures, bodies and type expressions, in source
/// order. A qualifier may also be an enum type (`Shape::Circle`).
pub fn module_references(m: &Module) -> Vec<(String, String)> {
    references(m).all
}

/// The `(module, item)` references that cannot name an enum variant: qualified
/// types and qualified struct literals.
pub fn non_variant_references(m: &Module) -> Vec<(String, String)> {
    references(m).typed
}

/// Qualified references, and separately those that cannot name an enum
/// variant (types and struct literals).
#[derive(Default)]
struct Refs {
    all: Vec<(String, String)>,
    typed: Vec<(String, String)>,
    /// Whether any type expression names the built-in `File` (ADR 0135).
    file_type: bool,
}

fn references(m: &Module) -> Refs {
    let mut found = Refs::default();
    for u in &m.uses {
        push_mod(&mut found, &u.module, &u.item);
    }
    for f in &m.functions {
        collect_block_modules(&f.body, &mut found);
        for p in &f.params {
            collect_type_modules(&p.ty, &mut found);
        }
        if let Some(r) = &f.ret {
            collect_type_modules(r, &mut found);
        }
    }
    for s in &m.structs {
        for fd in &s.fields {
            collect_type_modules(&fd.ty, &mut found);
        }
    }
    for e in &m.enums {
        for v in &e.variants {
            for fty in &v.fields {
                collect_type_modules(fty, &mut found);
            }
        }
    }
    for e in &m.externs {
        for p in &e.params {
            collect_type_modules(&p.ty, &mut found);
        }
        if let Some(r) = &e.ret {
            collect_type_modules(r, &mut found);
        }
    }
    for c in &m.consts {
        collect_type_modules(&c.ty, &mut found);
        collect_expr_modules(&c.value, &mut found);
    }
    found
}

fn push_mod(found: &mut Refs, module: &str, item: &str) {
    if !found.all.iter().any(|(m, i)| m == module && i == item) {
        found.all.push((module.to_string(), item.to_string()));
    }
}

fn collect_block_modules(b: &Block, found: &mut Refs) {
    for s in &b.stmts {
        collect_stmt_modules(s, found);
    }
}

fn collect_stmt_modules(s: &Stmt, found: &mut Refs) {
    match &s.kind {
        StmtKind::Let { ty, init, .. } => {
            if let Some(t) = ty {
                collect_type_modules(t, found);
            }
            collect_expr_modules(init, found);
        }
        StmtKind::Assign { target, value, .. } => {
            collect_expr_modules(target, found);
            collect_expr_modules(value, found);
        }
        StmtKind::Return { value } => {
            if let Some(v) = value {
                collect_expr_modules(v, found);
            }
        }
        StmtKind::Break | StmtKind::Continue => {}
        StmtKind::If {
            cond,
            then_block,
            else_block,
        } => {
            collect_expr_modules(cond, found);
            collect_block_modules(then_block, found);
            if let Some(eb) = else_block {
                collect_block_modules(eb, found);
            }
        }
        StmtKind::While { cond, body } => {
            collect_expr_modules(cond, found);
            collect_block_modules(body, found);
        }
        StmtKind::For {
            start, end, body, ..
        } => {
            collect_expr_modules(start, found);
            if let Some(e) = end {
                collect_expr_modules(e, found);
            }
            collect_block_modules(body, found);
        }
        StmtKind::Match { subject, arms, .. } => {
            collect_expr_modules(subject, found);
            for a in arms {
                collect_block_modules(&a.body, found);
            }
        }
        StmtKind::Expr(e) => collect_expr_modules(e, found),
        StmtKind::Block(b) => collect_block_modules(b, found),
    }
}

fn collect_expr_modules(e: &Expr, found: &mut Refs) {
    match &e.kind {
        ExprKind::Error
        | ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Bool(_)
        | ExprKind::Str(_)
        | ExprKind::Name(_) => {}
        ExprKind::Unary { expr, .. } => collect_expr_modules(expr, found),
        ExprKind::Binary { lhs, rhs, .. } => {
            collect_expr_modules(lhs, found);
            collect_expr_modules(rhs, found);
        }
        ExprKind::Call {
            module,
            name,
            type_args,
            args,
            ..
        } => {
            if let Some(m) = module {
                push_mod(found, m, name);
            }
            for t in type_args {
                collect_type_modules(t, found);
            }
            for a in args {
                collect_expr_modules(a, found);
            }
        }
        ExprKind::StructLit {
            module,
            name,
            fields,
            ..
        } => {
            if let Some(m) = module {
                push_mod(found, m, name);
                // `m::S { … }` is a struct literal, never a variant.
                found.typed.push((m.clone(), name.clone()));
            }
            for f in fields {
                collect_expr_modules(&f.value, found);
            }
        }
        ExprKind::Field { base, .. } => collect_expr_modules(base, found),
        ExprKind::Index { base, index } => {
            collect_expr_modules(base, found);
            collect_expr_modules(index, found);
        }
        ExprKind::Slice { base, start, end } => {
            collect_expr_modules(base, found);
            collect_expr_modules(start, found);
            collect_expr_modules(end, found);
        }
        ExprKind::ArrayLit(elems) => {
            for el in elems {
                collect_expr_modules(el, found);
            }
        }
        ExprKind::ArrayRepeat { value, .. } => collect_expr_modules(value, found),
        ExprKind::Ref { place, .. } => collect_expr_modules(place, found),
        ExprKind::Deref(inner) => collect_expr_modules(inner, found),
        ExprKind::Cast { expr, ty } => {
            collect_expr_modules(expr, found);
            collect_type_modules(ty, found);
        }
        ExprKind::Try { expr, .. } => collect_expr_modules(expr, found),
        ExprKind::Path {
            qualifier, name, ..
        } => push_mod(found, qualifier, name),
        // Not a module reference: an unknown first segment adds no error of
        // its own, and the note is then simply not offered (ADR 0132).
        ExprKind::LongPath { args, .. } => {
            for a in args.iter().flatten() {
                collect_expr_modules(a, found);
            }
        }
        ExprKind::VariantNew { args, .. } => {
            for a in args {
                collect_expr_modules(a, found);
            }
        }
    }
}

fn collect_type_modules(t: &TypeExpr, found: &mut Refs) {
    match &t.kind {
        TypeExprKind::Qualified { module, name } => {
            push_mod(found, module, name);
            found.typed.push((module.clone(), name.clone()));
        }
        TypeExprKind::App { base, args } => {
            collect_type_modules(base, found);
            for a in args {
                collect_type_modules(a, found);
            }
        }
        TypeExprKind::Array(e, _) | TypeExprKind::ArrayNamed(e, ..) | TypeExprKind::Seq(e) => {
            collect_type_modules(e, found)
        }
        TypeExprKind::Ref { inner, .. } => collect_type_modules(inner, found),
        TypeExprKind::Name(n) => {
            if n == "File" {
                found.file_type = true;
            }
        }
    }
}

/// Qualify a declaration name with its module: `geometry` + `Point` ->
/// `geometry::Point`. `main` is kept unqualified so it remains the entry point.
fn qualify(module: &str, name: &str) -> String {
    if name == "main" {
        name.to_string()
    } else {
        format!("{module}::{name}")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Func,
    Struct,
    Enum,
    /// A `const` (ADR 0234).
    Const,
}

struct Decl {
    is_pub: bool,
    kind: Kind,
    /// An enum's variant names (empty for other kinds), for the ADR 0132 note.
    variants: Vec<String>,
}

/// Link modules into one combined `Module`. Each input module must have its
/// `name` set to its package-scoped qualifier (by the loader). `import_map`
/// resolves each module's import aliases: `(importer qualifier, alias) -> target
/// qualifier` (ADR 0034).
pub fn link(
    modules: Vec<Module>,
    import_map: &HashMap<(String, String), String>,
    diags: &mut Diagnostics,
) -> Module {
    link_reporting(modules, import_map, diags).0
}

/// `link`, also reporting the qualifiers of modules whose own source name
/// resolved to themselves through `SELF_ALIAS` for at least one reference (a
/// renamed entry's `tls::ready` bound to `tls__2`). This is the linker's actual
/// decision, so callers need not re-derive its precedence rules (ADR 0096).
pub fn link_reporting(
    modules: Vec<Module>,
    import_map: &HashMap<(String, String), String>,
    diags: &mut Diagnostics,
) -> (Module, Vec<String>) {
    let mut self_bound: Vec<String> = Vec::new();
    // Global declaration table: (module, name) -> visibility + kind.
    let mut table: HashMap<(String, String), Decl> = HashMap::new();
    for m in &modules {
        for f in &m.functions {
            table.insert(
                (m.name.clone(), f.name.clone()),
                Decl {
                    is_pub: f.is_pub,
                    kind: Kind::Func,
                    variants: Vec::new(),
                },
            );
        }
        // An `extern "C" fn` is resolved like a function (ADR 0024); only its
        // C link symbol stays unqualified.
        for e in &m.externs {
            table.insert(
                (m.name.clone(), e.name.clone()),
                Decl {
                    is_pub: e.is_pub,
                    kind: Kind::Func,
                    variants: Vec::new(),
                },
            );
        }
        for s in &m.structs {
            table.insert(
                (m.name.clone(), s.name.clone()),
                Decl {
                    is_pub: s.is_pub,
                    kind: Kind::Struct,
                    variants: Vec::new(),
                },
            );
        }
        for e in &m.enums {
            table.insert(
                (m.name.clone(), e.name.clone()),
                Decl {
                    is_pub: e.is_pub,
                    kind: Kind::Enum,
                    variants: e.variants.iter().map(|v| v.name.clone()).collect(),
                },
            );
        }
        // A constant does not replace a function, struct or enum of the same
        // name here; the checker reports a constant that repeats a
        // function's name (ADR 0234).
        for c in &m.consts {
            table
                .entry((m.name.clone(), c.name.clone()))
                .or_insert(Decl {
                    is_pub: c.is_pub,
                    kind: Kind::Const,
                    variants: Vec::new(),
                });
        }
    }
    // An item whose declaration failed to parse is declared all the same (a
    // valid item of the same name wins): its parse error is already reported,
    // so its uses resolve to it instead of each being reported as undefined,
    // while visibility and import collisions are still checked as usual.
    for m in &modules {
        for f in &m.failed_items {
            table
                .entry((m.name.clone(), f.name.clone()))
                .or_insert(Decl {
                    is_pub: f.is_pub,
                    kind: match f.kind {
                        FailedKind::Func => Kind::Func,
                        FailedKind::Struct => Kind::Struct,
                        FailedKind::Enum => Kind::Enum,
                        FailedKind::Const => Kind::Const,
                    },
                    variants: Vec::new(),
                });
        }
    }
    let mut out = Module::default();
    let mut edges = vec![Vec::new(); modules.len()];
    for (index, m) in modules.iter().enumerate() {
        for u in &m.uses {
            if let Some(target) = import_map.get(&(m.name.clone(), u.module.clone())) {
                edges[index].push((target.clone(), u.module.clone(), u.span));
            }
        }
        let mut lk = Linker {
            module: m.name.clone(),
            table: &table,
            import_map,
            imports: HashMap::new(),
            edges: &mut edges[index],
            diags,
            self_bound: std::cell::Cell::new(false),
            fn_values: Vec::new(),
            const_refs: Vec::new(),
            type_params: Vec::new(),
        };
        lk.build_imports(&m.uses, m);
        let mut m2 = m.clone();
        for f in &mut m2.functions {
            f.name = qualify(&m.name, &f.name);
            lk.enter_type_params(&f.type_params, "function", &f.name);
            lk.rewrite_block(&mut f.body);
            for p in &mut f.params {
                lk.rewrite_type(&mut p.ty);
            }
            if let Some(r) = &mut f.ret {
                lk.rewrite_type(r);
            }
            lk.type_params.clear();
        }
        for s in &mut m2.structs {
            s.name = qualify(&m.name, &s.name);
            lk.enter_type_params(&s.type_params, "struct", &s.name);
            for fd in &mut s.fields {
                lk.rewrite_type(&mut fd.ty);
            }
            lk.type_params.clear();
        }
        for e in &mut m2.enums {
            e.name = qualify(&m.name, &e.name);
            lk.enter_type_params(&e.type_params, "enum", &e.name);
            for v in &mut e.variants {
                for fty in &mut v.fields {
                    lk.rewrite_type(fty);
                }
            }
            lk.type_params.clear();
        }
        for c in &mut m2.consts {
            c.name = qualify(&m.name, &c.name);
            lk.rewrite_type(&mut c.ty);
            lk.rewrite_expr(&mut c.value);
        }
        for e in &mut m2.externs {
            // Qualify the Cave-visible name; `symbol` (the C link name) stays.
            e.name = qualify(&m.name, &e.name);
            for p in &mut e.params {
                lk.rewrite_type(&mut p.ty);
            }
            if let Some(r) = &mut e.ret {
                lk.rewrite_type(r);
            }
        }
        if lk.self_bound.get() {
            self_bound.push(m.name.clone());
        }
        out.bare_fn_values.append(&mut lk.fn_values);
        out.const_refs.append(&mut lk.const_refs);
        out.consts.extend(m2.consts);
        out.functions.extend(m2.functions);
        out.structs.extend(m2.structs);
        out.enums.extend(m2.enums);
        out.externs.extend(m2.externs);
        out.failed_items
            .extend(m.failed_items.iter().map(|f| FailedItem {
                name: qualify(&m.name, &f.name),
                ..f.clone()
            }));
    }
    for (outgoing, module) in edges.iter_mut().zip(&modules) {
        let mut seen = std::collections::HashSet::new();
        // A module qualifying its own items (`a::f()` inside `a`) depends on no
        // other module, so it is not an import edge (ADR 0017 loads *other*
        // modules named by `use` or a qualified reference, with cycle detection).
        outgoing.retain(|(target, _, _)| *target != module.name && seen.insert(target.clone()));
    }
    report_cycles(&modules, &edges, diags);
    (out, self_bound)
}

// Traverse resolved edges in module and source traversal order. Each stack edge
// retains the alias actually written by its importer.
fn report_cycles(
    modules: &[Module],
    edges: &[Vec<(String, String, Span)>],
    diags: &mut Diagnostics,
) {
    let indices: HashMap<&str, usize> = modules
        .iter()
        .enumerate()
        .map(|(i, m)| (m.name.as_str(), i))
        .collect();
    let mut marks = vec![0u8; modules.len()];
    let mut stack: Vec<(usize, usize, Option<&str>)> = Vec::new();
    for root in 0..modules.len() {
        if marks[root] != 0 {
            continue;
        }
        marks[root] = 1;
        stack.push((root, 0, None));
        while let Some(&(node, next, _)) = stack.last() {
            if next == edges[node].len() {
                marks[node] = 2;
                stack.pop();
                continue;
            }
            stack.last_mut().unwrap().1 += 1;
            let (target, alias, span) = &edges[node][next];
            let Some(&target) = indices.get(target.as_str()) else {
                continue;
            };
            if marks[target] == 0 {
                marks[target] = 1;
                stack.push((target, 0, Some(alias)));
            } else if marks[target] == 1 {
                let start = stack.iter().position(|&(n, _, _)| n == target).unwrap();
                let mut chain = vec![if start == 0 {
                    modules[target].name.as_str()
                } else {
                    stack[start].2.unwrap()
                }];
                chain.extend(stack[start + 1..].iter().map(|entry| entry.2.unwrap()));
                chain.push(alias);
                diags.push(Diagnostic::error(
                    codes::MODULE_CYCLE,
                    *span,
                    format!("module import cycle: {}", chain.join(" -> ")),
                ));
            }
        }
    }
}

/// Import-map alias under which the loader records a module's own source name
/// when its qualifier was disambiguated away from it. Not a valid identifier.
pub const SELF_ALIAS: &str = "<self>";

struct Linker<'a> {
    /// This module's package-scoped qualifier (ADR 0034).
    module: String,
    table: &'a HashMap<(String, String), Decl>,
    /// (importer qualifier, alias) -> target qualifier.
    import_map: &'a HashMap<(String, String), String>,
    /// Imported bare name -> (qualified target, kind, import span).
    imports: HashMap<String, (String, Kind, Span)>,
    edges: &'a mut Vec<(String, String, Span)>,
    diags: &'a mut Diagnostics,
    /// Set when this module's own name resolved to itself through SELF_ALIAS.
    self_bound: std::cell::Cell<bool>,
    /// See `Module::bare_fn_values`.
    fn_values: Vec<(Span, String)>,
    /// See `Module::const_refs`.
    const_refs: Vec<(Span, String)>,
    /// The type parameters of the generic function or enum being rewritten.
    /// Inside it a bare name that matches one means the parameter, even when
    /// a struct or enum of that name is in scope (ADR 0170).
    type_params: Vec<String>,
}

impl Linker<'_> {
    /// For E0602 on an item that does not exist: the one public item of
    /// module `tq` within two edits of `name` (ADR 0221), as a note. With
    /// `position`, only items that fit it count: `Func` for a call,
    /// `Struct` for a struct literal (a struct only), `Enum` for a type
    /// (a struct or an enum); a `use` passes `None` and takes any kind.
    fn nearest_item_note(
        &self,
        tq: &str,
        module: &str,
        name: &str,
        position: Option<Kind>,
    ) -> Option<String> {
        let fits = |k: Kind| match position {
            None => true,
            Some(Kind::Func) => k == Kind::Func,
            Some(Kind::Struct) => k == Kind::Struct,
            Some(Kind::Enum) => matches!(k, Kind::Struct | Kind::Enum),
            Some(Kind::Const) => k == Kind::Const,
        };
        let visible = self
            .table
            .iter()
            .filter(|((m, _), d)| m == tq && d.is_pub && fits(d.kind))
            .map(|((_, n), _)| n.as_str());
        cave_diagnostics::nearest_name(name, visible).map(|(d, near)| {
            format!(
                "module `{module}` has a public item `{near}`, {} from `{name}`",
                cave_diagnostics::edits_phrase(d)
            )
        })
    }

    /// The qualifier the importer's `alias` resolves to, if the loader bound it.
    fn target_qual(&self, alias: &str, item: &str) -> Option<String> {
        // An entry file named like an embedded module (`args.cave`) gets a
        // disambiguated qualifier so it can still import that module. Its own
        // `args::count` keeps resolving to the entry when the entry declares
        // `count`, as it did before; other items reach the embedded module.
        let own = self
            .import_map
            .get(&(self.module.clone(), SELF_ALIAS.to_string()));
        if own.is_some_and(|own| own == alias)
            && self
                .table
                .contains_key(&(self.module.clone(), item.to_string()))
        {
            self.self_bound.set(true);
            return Some(self.module.clone());
        }
        self.import_map
            .get(&(self.module.clone(), alias.to_string()))
            .cloned()
    }

    fn build_imports(&mut self, uses: &[UseDecl], m: &Module) {
        for u in uses {
            let Some(tq) = self.target_qual(&u.module, &u.item) else {
                // The alias did not resolve for this package. A missing `use` is
                // reported by the loader (E0600, with the declared-dependency
                // hint under scoping); stay silent here to avoid a duplicate.
                continue;
            };
            match self.table.get(&(tq.clone(), u.item.clone())) {
                Some(d) if d.is_pub => {
                    let kind = d.kind;
                    // Collision with a local declaration?
                    let local = m.functions.iter().any(|f| f.name == u.item)
                        || m.structs.iter().any(|s| s.name == u.item)
                        || m.enums.iter().any(|e| e.name == u.item)
                        || m.externs.iter().any(|e| e.name == u.item)
                        || m.consts.iter().any(|c| c.name == u.item);
                    if local || self.imports.contains_key(&u.item) {
                        let prior = self.imports.get(&u.item).map(|(_, _, sp)| *sp);
                        let mut d = Diagnostic::error(
                            codes::IMPORT_COLLISION,
                            u.span,
                            format!(
                                "`{}` is already {} in this module",
                                u.item,
                                if local { "declared" } else { "imported" }
                            ),
                        );
                        if let Some(sp) = prior {
                            d = d.with_label(sp, "previously imported here");
                        }
                        self.diags.push(d);
                        continue;
                    }
                    self.imports
                        .insert(u.item.clone(), (qualify(&tq, &u.item), kind, u.span));
                }
                found => {
                    let mut d = Diagnostic::error(
                        codes::NOT_PUBLIC,
                        u.span,
                        format!("module `{}` has no public item `{}`", u.module, u.item),
                    );
                    if found.is_some() && tq == self.module {
                        d = d.with_note(format!(
                            "`{}` is this module's own item: it is in scope without a `use`",
                            u.item
                        ));
                    } else if found.is_some() {
                        d = d.with_note(private_item_note(&u.module, &u.item));
                    } else if is_builtin_module_name(&u.item) {
                        // `use std::fs` (2026-12-11): a module is not an item.
                        d = d.with_note(format!(
                            "`{0}` is a built-in module, not an item: import one of its items \
                             with `use {0}::name`, or call it qualified without a `use`: \
                             `{0}::name(...)`",
                            u.item
                        ));
                    } else if is_builtin_type_name(&u.item) {
                        // `use fs::File` (A2 evaluation, 2026-12): the type is
                        // built in, not a module item.
                        d = d.with_note(format!(
                            "`{}` is a built-in type: it is in scope everywhere without a `use`; \
                             remove this `use`",
                            u.item
                        ));
                    } else if let Some(note) = (tq != self.module)
                        .then(|| self.nearest_item_note(&tq, &u.module, &u.item, None))
                        .flatten()
                    {
                        d = d.with_note(note);
                    }
                    // Error recovery for a function or a constant: it exists, and the rejection
                    // is already reported, so bind the name anyway. Its calls then
                    // resolve and check normally instead of each adding an E0200.
                    // The program stays invalid (E0602). Types and enums are not
                    // bound: binding them would change how `X::Y` paths resolve.
                    // A constant (ADR 0234) likewise: its uses read its value.
                    if let Some(kind) = found
                        .map(|d| d.kind)
                        .filter(|k| matches!(k, Kind::Func | Kind::Const))
                    {
                        let local = m.functions.iter().any(|f| f.name == u.item)
                            || m.structs.iter().any(|s| s.name == u.item)
                            || m.enums.iter().any(|e| e.name == u.item)
                            || m.externs.iter().any(|e| e.name == u.item)
                            || m.consts.iter().any(|c| c.name == u.item);
                        // Another `use` of the same name (before or after)
                        // wins: recovery must not make it a collision.
                        let other_use =
                            uses.iter().any(|o| !std::ptr::eq(o, u) && o.item == u.item);
                        if !local && !other_use && !self.imports.contains_key(&u.item) {
                            self.imports
                                .insert(u.item.clone(), (qualify(&tq, &u.item), kind, u.span));
                        }
                    }
                    self.diags.push(d);
                }
            }
        }
    }

    /// Resolve a function reference to its qualified name.
    fn resolve_fn(&mut self, module: &Option<String>, name: &str, span: Span) -> String {
        match module {
            Some(x) => {
                self.check_qualified(x, name, Kind::Func, span);
                match self.target_qual(x, name) {
                    Some(tq) => qualify(&tq, name),
                    None => name.to_string(),
                }
            }
            None => {
                if is_builtin(name) {
                    name.to_string()
                } else if self
                    .table
                    .contains_key(&(self.module.clone(), name.to_string()))
                {
                    qualify(&self.module, name)
                } else if let Some((target, _, _)) = self.imports.get(name) {
                    target.clone()
                } else {
                    // Unresolved: leave bare; the checker reports "undefined".
                    name.to_string()
                }
            }
        }
    }

    /// `position` is `Kind::Struct` for a struct literal and `Kind::Enum`
    /// for a type, which may be a struct or an enum (ADR 0221's note).
    fn resolve_struct(
        &mut self,
        module: &Option<String>,
        name: &str,
        span: Span,
        position: Kind,
    ) -> String {
        match module {
            Some(x) => {
                self.check_qualified(x, name, position, span);
                match self.target_qual(x, name) {
                    Some(tq) => qualify(&tq, name),
                    // The module did not resolve (reported): keep the path
                    // written, so later checks do not treat it as a bare,
                    // possibly built-in or `std`, name (review BO).
                    None => format!("{x}::{name}"),
                }
            }
            // Only a type item names a type: a function `fn i64()` in the
            // module (or imported) must not turn the field type `i64` into
            // `m::i64` (review of f7d6b83).
            // A type parameter of the enclosing generic item wins (ADR 0170).
            None if self.type_params.iter().any(|p| p == name) => name.to_string(),
            None => {
                let local = self.table.get(&(self.module.clone(), name.to_string()));
                if local.is_some_and(|d| matches!(d.kind, Kind::Struct | Kind::Enum)) {
                    qualify(&self.module, name)
                } else if let Some((target, kind, _)) = self.imports.get(name) {
                    if matches!(kind, Kind::Func | Kind::Const) {
                        name.to_string()
                    } else {
                        target.clone()
                    }
                } else {
                    name.to_string()
                }
            }
        }
    }

    /// The struct or enum a bare type name would name here, ignoring type
    /// parameters: `(qualified name, "struct" | "enum")`.
    fn type_item(&self, name: &str) -> Option<(String, &'static str)> {
        let word = |k: &Kind| match k {
            Kind::Struct => Some("struct"),
            Kind::Enum => Some("enum"),
            Kind::Func | Kind::Const => None,
        };
        if let Some(d) = self.table.get(&(self.module.clone(), name.to_string())) {
            if let Some(w) = word(&d.kind) {
                return Some((qualify(&self.module, name), w));
            }
        }
        let (target, kind, _) = self.imports.get(name)?;
        word(kind).map(|w| (target.clone(), w))
    }

    /// Bring a generic item's type parameters into scope (ADR 0170), with a
    /// warning for each one that hides a struct or enum of the same name.
    fn enter_type_params(&mut self, params: &[GenericParam], what: &str, item: &str) {
        self.type_params = params.iter().map(|p| p.name.clone()).collect();
        for p in params {
            if let Some((ty, word)) = self.type_item(&p.name) {
                self.diags.push(
                    Diagnostic::warning(
                        codes::TYPE_PARAM_HIDES_TYPE,
                        p.span,
                        format!("type parameter `{}` hides the {word} `{ty}`", p.name),
                    )
                    .with_note(format!(
                        "inside {what} `{item}`, `{}` means this type parameter, not the {word}; \
                         rename the parameter to use both",
                        p.name
                    )),
                );
            }
        }
    }

    fn check_qualified(&mut self, module: &str, name: &str, kind: Kind, span: Span) {
        let Some(tq) = self.target_qual(module, name) else {
            // The alias did not resolve for this package (undeclared dependency,
            // or an unknown module). A `use` of it is reported by the loader; a
            // bare qualified reference is reported here.
            // `P::new(1)` with `P` a struct or enum of this module (Rust's
            // associated functions): say what `P` is instead of looking for a
            // module file.
            // Only for a call (a type path `P::Inner` is not one), and not
            // when `P` is a type parameter here (review of 401f006).
            let type_item = (matches!(kind, Kind::Func)
                && !self.type_params.iter().any(|p| p == module))
            .then(|| self.type_item(module))
            .flatten();
            if let Some((_, word)) = type_item {
                self.diags.push(
                    Diagnostic::error(
                        codes::UNKNOWN_MODULE,
                        span,
                        format!(
                            "`{module}` is a {word}, not a module: Cave has no associated \
                             functions, so `{module}::{name}` names nothing"
                        ),
                    )
                    .with_note(format!(
                        "declare a top-level function and call it by its own name, e.g. \
                         `fn {}(...) -> {module}`",
                        snake(&format!("{module}_{name}"))
                    )),
                );
                return;
            }
            self.diags.push(Diagnostic::error(
                codes::UNKNOWN_MODULE,
                span,
                format!("module `{module}` is not available"),
            ));
            return;
        };
        // The reference depends on the module whether or not the item exists,
        // so a missing item cannot hide an import cycle (ADR 0017).
        self.edges.push((tq.clone(), module.to_string(), span));
        match self.table.get(&(tq.clone(), name.to_string())) {
            // An item is always visible to its own module, also by qualified name.
            Some(d) if d.is_pub || tq == self.module => {}
            found => {
                let mut d = Diagnostic::error(
                    codes::NOT_PUBLIC,
                    span,
                    format!("module `{module}` has no public item `{name}`"),
                );
                if found.is_some() {
                    d = d.with_note(private_item_note(module, name));
                } else if is_builtin_type_name(name) {
                    // `fs::File` in a type (ADR 0131 review).
                    d = d.with_note(format!(
                        "`{name}` is a built-in type, not an item of `{module}`: write `{name}` alone"
                    ));
                } else if let Some(note) = self.nearest_item_note(&tq, module, name, Some(kind)) {
                    d = d.with_note(note);
                }
                self.diags.push(d);
            }
        }
    }

    // ----- AST rewriting -------------------------------------------------

    fn rewrite_block(&mut self, b: &mut Block) {
        for s in &mut b.stmts {
            self.rewrite_stmt(s);
        }
    }

    /// Record each bare pattern name of `a` that names a constant here (ADR
    /// 0238); the checker uses it only on a literal `match`. Out of line:
    /// `rewrite_stmt` is on the recursive path for nested statements.
    #[inline(never)]
    fn record_pattern_consts(&mut self, a: &cave_syntax::ast::MatchArm) {
        let first =
            (a.literal.is_none() && a.binders.is_empty()).then_some((&a.variant, a.variant_span));
        let alts = a
            .alternatives
            .iter()
            .filter(|p| p.literal.is_none() && p.binders.is_empty())
            .map(|p| (&p.variant, p.variant_span));
        let found: Vec<(Span, String)> = first
            .into_iter()
            .chain(alts)
            .filter_map(|(n, sp)| self.bare_const(n).map(|q| (sp, q)))
            .collect();
        self.const_refs.extend(found);
    }

    fn rewrite_stmt(&mut self, s: &mut Stmt) {
        match &mut s.kind {
            StmtKind::Let { ty, init, .. } => {
                if let Some(t) = ty {
                    self.rewrite_type(t);
                }
                self.rewrite_expr(init);
            }
            StmtKind::Assign { target, value, .. } => {
                self.rewrite_expr(target);
                self.rewrite_expr(value);
            }
            StmtKind::Return { value } => {
                if let Some(v) = value {
                    self.rewrite_expr(v);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
            StmtKind::If {
                cond,
                then_block,
                else_block,
            } => {
                self.rewrite_expr(cond);
                self.rewrite_block(then_block);
                if let Some(eb) = else_block {
                    self.rewrite_block(eb);
                }
            }
            StmtKind::While { cond, body } => {
                self.rewrite_expr(cond);
                self.rewrite_block(body);
            }
            StmtKind::For {
                start, end, body, ..
            } => {
                self.rewrite_expr(start);
                if let Some(e) = end {
                    self.rewrite_expr(e);
                }
                self.rewrite_block(body);
            }
            StmtKind::Match { subject, arms, .. } => {
                self.rewrite_expr(subject);
                for a in arms {
                    self.record_pattern_consts(a);
                    self.rewrite_block(&mut a.body);
                }
            }
            StmtKind::Expr(e) => self.rewrite_expr(e),
            StmtKind::Block(b) => self.rewrite_block(b),
        }
    }

    /// `T::V` where `T` is a type parameter of the enclosing generic item that
    /// hides an enum `T`: the parameter wins (ADR 0170), and a type parameter
    /// has no variants, so this is an error, not the enum's variant.
    fn hidden_enum_variant(&mut self, x: &str, variant: &str, span: Span) -> bool {
        if !self.type_params.iter().any(|p| p == x) {
            return false;
        }
        let Some(enum_name) = self.enum_qualifier_ignoring_params(x) else {
            return false;
        };
        self.diags.push(
            Diagnostic::error(
                codes::UNKNOWN_VARIANT,
                span,
                format!(
                    "`{x}::{variant}`: `{x}` is a type parameter here, and a type parameter has no variants"
                ),
            )
            .with_note(format!(
                "the type parameter `{x}` hides the enum `{enum_name}` (warning E0205); \
                 rename the parameter to use the enum's variants"
            )),
        );
        true
    }

    /// If `x` names an enum type in scope (a local enum or an imported enum),
    /// return its qualified name — so `x::Variant` is a variant construction,
    /// not a module-qualified reference.
    /// A type parameter of the enclosing generic item never names an enum
    /// (ADR 0170).
    fn enum_qualifier(&self, x: &str) -> Option<String> {
        // A type parameter of the enclosing generic item wins (ADR 0170).
        if self.type_params.iter().any(|p| p == x) {
            return None;
        }
        self.enum_qualifier_ignoring_params(x)
    }

    /// `enum_qualifier` without the type-parameter rule, to name the enum a
    /// parameter hides.
    fn enum_qualifier_ignoring_params(&self, x: &str) -> Option<String> {
        if self
            .table
            .get(&(self.module.clone(), x.to_string()))
            .map(|d| d.kind)
            == Some(Kind::Enum)
        {
            return Some(qualify(&self.module, x));
        }
        match self.imports.get(x) {
            Some((target, Kind::Enum, _)) => Some(target.clone()),
            _ => None,
        }
    }

    /// The linked name of the function a bare `n` names in this module: its
    /// own function, or one imported with `use m::n`.
    fn bare_fn(&self, n: &str) -> Option<String> {
        if self
            .table
            .get(&(self.module.clone(), n.to_string()))
            .is_some_and(|d| matches!(d.kind, Kind::Func))
        {
            return Some(qualify(&self.module, n));
        }
        match self.imports.get(n) {
            Some((target, Kind::Func, _)) => Some(target.clone()),
            _ => None,
        }
    }

    /// The constant a bare name would name here (ADR 0234).
    fn bare_const(&self, n: &str) -> Option<String> {
        if self
            .table
            .get(&(self.module.clone(), n.to_string()))
            .is_some_and(|d| matches!(d.kind, Kind::Const))
        {
            return Some(qualify(&self.module, n));
        }
        match self.imports.get(n) {
            Some((target, Kind::Const, _)) => Some(target.clone()),
            _ => None,
        }
    }

    /// `m::N` naming a constant of module `m` (ADR 0234): its linked name,
    /// after the visibility check. `None` when `m` is not a module bound
    /// here or has no constant `N`.
    fn qualified_const(&mut self, module: &str, name: &str, span: Span) -> Option<String> {
        let tq = self.target_qual(module, name)?;
        let d = self.table.get(&(tq.clone(), name.to_string()))?;
        if !matches!(d.kind, Kind::Const) {
            return None;
        }
        self.check_qualified(module, name, Kind::Const, span);
        Some(qualify(&tq, name))
    }

    /// Bare `qualifier::name` (`rewrite_expr`'s `Path` arm), out of line:
    /// `rewrite_expr` is on the recursive path of nested expressions.
    #[inline(never)]
    fn rewrite_path(&mut self, e: &mut Expr) {
        let span = e.span;
        if let ExprKind::Path {
            qualifier,
            name,
            name_span,
        } = &mut e.kind
        {
            // Bare `qualifier::name`: a no-payload enum variant, else an
            // error (a bare module reference is not a value).
            if self.hidden_enum_variant(&qualifier.clone(), &name.clone(), *name_span) {
                e.kind = ExprKind::Error;
            } else if let Some(enum_name) = self.enum_qualifier(qualifier) {
                e.kind = ExprKind::VariantNew {
                    enum_name,
                    variant: name.clone(),
                    variant_span: *name_span,
                    args: Vec::new(),
                };
            } else if let Some(q) = self.qualified_const(qualifier, name, *name_span) {
                // `m::N` (ADR 0234): the linked name cannot be a local.
                self.const_refs.push((span, q.clone()));
                e.kind = ExprKind::Name(q);
            } else if let Some(tq) = self
                .target_qual(qualifier, name)
                .filter(|tq| !self.table.contains_key(&(tq.clone(), name.clone())))
            {
                // `m::NOPE` where `m` is a module: say so, as for a call
                // (E0602 with the nearest public item), not "unknown enum".
                let _ = tq;
                self.check_qualified(&qualifier.clone(), &name.clone(), Kind::Const, *name_span);
                e.kind = ExprKind::Error;
            } else {
                self.diags.push(Diagnostic::error(
                    codes::UNKNOWN_MODULE,
                    *name_span,
                    format!("`{qualifier}::{name}` is not a value (unknown enum `{qualifier}`)"),
                ));
            }
        }
    }

    /// A bare name (not rewritten: it may be a local). Record a function it
    /// would name, for the checker's E0315 when no local has that name, or
    /// the constant it names (ADR 0234).
    #[inline(never)]
    fn record_bare_name(&mut self, n: &str, span: Span) {
        if let Some(q) = self.bare_fn(n) {
            self.fn_values.push((span, q));
        } else if let Some(q) = self.bare_const(n) {
            self.const_refs.push((span, q));
        }
    }

    /// `[v; N]` with a constant length (ADR 0241).
    #[inline(never)]
    fn record_len_const(&mut self, len_name: Option<&str>, len_span: Span) {
        if let Some(q) = len_name.and_then(|n| self.bare_const(n)) {
            self.const_refs.push((len_span, q));
        }
    }

    fn rewrite_expr(&mut self, e: &mut Expr) {
        let span = e.span;
        match &mut e.kind {
            ExprKind::Error
            | ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Bool(_)
            | ExprKind::Str(_) => {}
            // Not rewritten: it may be a local. Record a function it would
            // name, for the checker's E0315 when no local has that name.
            ExprKind::Name(n) => self.record_bare_name(n, span),
            ExprKind::Unary { expr, .. } => self.rewrite_expr(expr),
            ExprKind::Binary { lhs, rhs, .. } => {
                self.rewrite_expr(lhs);
                self.rewrite_expr(rhs);
            }
            ExprKind::Call {
                module,
                name,
                name_span,
                type_args,
                args,
            } => {
                // `Enum::Variant(args)` is a variant construction; otherwise a
                // (possibly module-qualified) function call.
                if module
                    .clone()
                    .is_some_and(|x| self.hidden_enum_variant(&x, name, *name_span))
                {
                    for a in args.iter_mut() {
                        self.rewrite_expr(a);
                    }
                    e.kind = ExprKind::Error;
                    return;
                }
                if let Some(enum_name) = module.as_deref().and_then(|x| self.enum_qualifier(x)) {
                    for a in args.iter_mut() {
                        self.rewrite_expr(a);
                    }
                    // `E::V::<T>(x)`: a variant takes no type arguments. They
                    // used to be dropped silently, so `Option::Some::<bool>(1)`
                    // built an `Option<i32>` (conformance fix, 2026-12-10).
                    if let (Some(first), Some(last)) = (type_args.first(), type_args.last()) {
                        let en = module.as_deref().unwrap_or_default();
                        self.diags.push(
                            Diagnostic::error(
                                codes::UNEXPECTED_TOKEN,
                                Span::new(first.span.start, last.span.end),
                                format!(
                                    "type arguments `::<...>` are only allowed on a function call, not on the variant `{en}::{name}`"
                                ),
                            )
                            .with_note(format!(
                                "to choose the enum's type arguments, annotate the binding: `let v: {en}<...> = {en}::{name}(...)`"
                            )),
                        );
                    }
                    e.kind = ExprKind::VariantNew {
                        enum_name,
                        variant: name.clone(),
                        variant_span: *name_span,
                        args: std::mem::take(args),
                    };
                    return;
                }
                *name = self.resolve_fn(module, name, *name_span);
                *module = None;
                for t in type_args.iter_mut() {
                    self.rewrite_type(t);
                }
                for a in args {
                    self.rewrite_expr(a);
                }
            }
            ExprKind::StructLit {
                module,
                name,
                name_span,
                fields,
            } => {
                *name = self.resolve_struct(module, name, *name_span, Kind::Struct);
                *module = None;
                for f in fields {
                    self.rewrite_expr(&mut f.value);
                }
            }
            ExprKind::Field { base, .. } => self.rewrite_expr(base),
            ExprKind::Index { base, index } => {
                self.rewrite_expr(base);
                self.rewrite_expr(index);
            }
            ExprKind::Slice { base, start, end } => {
                self.rewrite_expr(base);
                self.rewrite_expr(start);
                self.rewrite_expr(end);
            }
            ExprKind::ArrayLit(elems) => {
                for el in elems {
                    self.rewrite_expr(el);
                }
            }
            ExprKind::ArrayRepeat {
                value,
                len_name,
                len_span,
                ..
            } => {
                if len_name.is_some() {
                    self.record_len_const(len_name.as_deref(), *len_span);
                }
                self.rewrite_expr(value)
            }
            ExprKind::Ref { place, .. } => self.rewrite_expr(place),
            ExprKind::Deref(inner) => self.rewrite_expr(inner),
            ExprKind::Cast { expr, ty } => {
                self.rewrite_expr(expr);
                self.rewrite_type(ty);
            }
            ExprKind::Try { expr, .. } => self.rewrite_expr(expr),
            ExprKind::Path { .. } => self.rewrite_path(e),
            ExprKind::VariantNew { args, .. } => {
                for a in args {
                    self.rewrite_expr(a);
                }
            }
            ExprKind::LongPath { segs, args } => {
                for a in args.iter_mut().flatten() {
                    self.rewrite_expr(a);
                }
                let path = segs.join("::");
                let mut d = Diagnostic::error(
                    codes::UNEXPECTED_TOKEN,
                    e.span,
                    format!(
                        "a path has at most two parts (`module::item` or `Enum::Variant`), found `{path}`"
                    ),
                );
                if let Some((m, en, v)) = self.long_path_variant(segs) {
                    d = d.with_note(format!(
                        "`{m}::{en}` is an enum with a variant `{v}`: import the enum \
                         (`use {m}::{en}`), then write `{en}::{v}`"
                    ));
                }
                self.diags.push(d);
            }
        }
    }

    /// For `m::E::V`: `Some` only when `m` resolves to a module whose `E` is an
    /// enum visible here with a variant `V`, so the ADR 0132 note is certain.
    fn long_path_variant<'s>(&self, segs: &'s [String]) -> Option<(&'s str, &'s str, &'s str)> {
        let [m, en, v] = segs else { return None };
        // The note would advise `E::V`, which a type parameter `E` of the
        // enclosing generic item hides (ADR 0170): no certain advice.
        if self.type_params.iter().any(|p| p == en) {
            return None;
        }
        let tq = self.target_qual(m, en)?;
        let d = self.table.get(&(tq.clone(), en.clone()))?;
        (d.kind == Kind::Enum && (d.is_pub || tq == self.module) && d.variants.contains(v))
            .then_some((m.as_str(), en.as_str(), v.as_str()))
    }

    fn rewrite_type(&mut self, t: &mut TypeExpr) {
        match &mut t.kind {
            TypeExprKind::Name(n) => {
                let resolved = self.resolve_struct(&None, n, t.span, Kind::Enum);
                *n = resolved;
            }
            TypeExprKind::Qualified { module, name } => {
                let resolved = self.resolve_struct(&Some(module.clone()), name, t.span, Kind::Enum);
                t.kind = TypeExprKind::Name(resolved);
            }
            TypeExprKind::App { base, args } => {
                self.rewrite_type(base);
                for a in args {
                    self.rewrite_type(a);
                }
            }
            TypeExprKind::Array(elem, _) | TypeExprKind::Seq(elem) => self.rewrite_type(elem),
            // ADR 0241: the length names a constant, recorded by its span.
            TypeExprKind::ArrayNamed(elem, name, name_span) => {
                if let Some(q) = self.bare_const(name) {
                    self.const_refs.push((*name_span, q));
                }
                self.rewrite_type(elem);
            }
            TypeExprKind::Ref { inner, .. } => self.rewrite_type(inner),
        }
    }
}

/// E0602 for an item that exists but is not `pub` (A2 evaluation, 2026-12):
/// say so, so it is not mistaken for a missing or misspelled item.
fn private_item_note(module: &str, item: &str) -> String {
    format!(
        "`{item}` is defined in module `{module}` but is not declared `pub`; only `pub` \
         items can be used from another module"
    )
}

/// Whether `name` is a compiler-embedded module (`fs`, `sqlite`, ...).
fn is_builtin_module_name(name: &str) -> bool {
    crate::BUILTIN_MODULE_NAMES.contains(&name)
}

/// A built-in type name (`File`, `str`, ...): never an item of a module, so a
/// `use` or a qualified path naming one gets a note (ADR 0131).
fn is_builtin_type_name(name: &str) -> bool {
    matches!(
        name,
        "i32" | "i64" | "u8" | "bool" | "bytes" | "str" | "File"
    )
}

/// `HttpClient_new` -> `http_client_new`, for a suggested function name.
fn snake(s: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in s.chars() {
        if c.is_ascii_uppercase() {
            if prev_lower {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
            prev_lower = false;
        } else {
            prev_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
            out.push(c);
        }
    }
    out
}
