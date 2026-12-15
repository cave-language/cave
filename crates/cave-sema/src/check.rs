//! Name resolution, type checking, and lowering to the typed AST.
//!
//! Passes: (0) collect struct names, (1) resolve struct fields and reject
//! recursive (infinite-size) structs, (2) collect function signatures,
//! (3) check `main`, (4) check each function body.
//!
//! ## Integer literal typing
//!
//! Integer literals are typed bidirectionally from context (annotation,
//! parameter, return type, struct field type, array element type, or the other
//! operand), defaulting to `i32`. There is no implicit `i32`/`i64` conversion.
//!
//! ## Places
//!
//! An lvalue (`a.b[i].c`) is checked by [`Checker::check_place`], which walks
//! projections, resolves field indices against the struct table, checks array
//! index types, and tracks mutability from the root binding. Reading a place
//! copies it (all M2.2 aggregates are copyable).

use std::collections::{HashMap, HashSet};

use crate::tast::*;
use crate::ty::{
    display_name, EnumDef, EnumTable, FieldDef, StructDef, StructTable, Ty, VariantDef,
};
use cave_diagnostics::{codes, Diagnostic, DiagnosticId, Diagnostics, Span};
use cave_syntax::ast::*;

/// The canonical standard-library `Result`/`Option` types' qualified base names
/// (ADR 0020/0021). `?` recognizes instances of exactly these generic enums.
const STD_RESULT: &str = "std::Result";
const STD_OPTION: &str = "std::Option";

/// Check a whole module. Returns a typed module only when there were no errors.
pub fn check_module(module: &Module, diags: &mut Diagnostics) -> Option<TModule> {
    check_module_with_consts(module, diags).0
}

/// `check_module`, also returning every constant whose own check succeeded
/// (ADR 0234), sorted by qualified name: its checked type and computed value.
/// A constant is listed even when the rest of the program has errors; one
/// that failed (a bad value, a cycle, a repeated name) is not.
pub fn check_module_with_consts(
    module: &Module,
    diags: &mut Diagnostics,
) -> (Option<TModule>, Vec<CheckedConst>) {
    let mut checker = Checker::new(diags);
    checker.failed_items = module.failed_items.iter().map(|f| f.name.clone()).collect();
    checker.bare_fn_values = module.bare_fn_values.clone();
    checker.const_refs = module
        .const_refs
        .iter()
        .map(|(sp, q)| ((sp.start, sp.end), q.clone()))
        .collect();
    // Constants are known before any type is resolved: a struct field may
    // be `[u8; N]` (ADR 0241). Their values are computed on first use.
    checker.register_consts(module);
    checker.collect_struct_names(module);
    checker.collect_enum_names(module);
    checker.build_struct_table(module);
    checker.build_enum_table(module);
    for s in &module.structs {
        checker.type_decl_spans.insert(s.name.clone(), s.name_span);
    }
    for e in &module.enums {
        checker.type_decl_spans.insert(e.name.clone(), e.name_span);
    }
    checker.check_types_acyclic();
    // Give the move/drop oracle the struct field types so an owning struct field
    // (ADR 0038) makes its struct move-only and needs-drop.
    checker.enums.set_struct_fields(&checker.structs);
    checker.check_owning_array_fields();
    checker.collect_signatures(module);
    checker.collect_externs(module);
    checker.check_failed_duplicates(module);
    checker.check_main();
    checker.check_consts(module);
    let consts = checker.checked_consts();

    let mut functions = Vec::new();
    for func in &module.functions {
        if checker.sigs.contains_key(&func.name) {
            if let Some(tf) = checker.check_function(func) {
                functions.push(tf);
            }
        }
    }

    // Drain the monomorphization worklist (ADR 0019): each generic function
    // instance is checked/lowered once; checking a body may request more.
    const MAX_INSTANCES: usize = 10_000;
    let mut instantiated = 0usize;
    while let Some(inst) = checker.fn_queue.pop() {
        let name = mono_name(&inst.base, &inst.args);
        if !checker.fn_done.insert(name.clone()) {
            continue;
        }
        if let Some(sig) = checker
            .sigs
            .get(&name)
            .filter(|_| !checker.foreign.contains_key(&name))
        {
            checker.diags.push(
                Diagnostic::error(
                    codes::DUPLICATE_DEF,
                    inst.span,
                    format!("generic instance name `{name}` collides with an existing function; rename the function"),
                )
                .with_label(sig.name_span, "colliding function declared here")
                .with_label(checker.generic_fns[&inst.base].name_span, "generic function declared here"),
            );
        }
        instantiated += 1;
        if instantiated > MAX_INSTANCES {
            checker.diags.push(Diagnostic::error(
                codes::TYPE_ARG_COUNT,
                Span::point(0),
                "generic instantiation did not terminate (too many instances); \
                 a generic function may be instantiated at ever-growing types",
            ));
            break;
        }
        if let Some(tf) = checker.check_fn_instance(&inst.base, &inst.args) {
            functions.push(tf);
        }
    }

    for d in std::mem::take(&mut checker.trap_warnings) {
        checker.diags.push(d);
    }

    let module = if checker.diags.has_errors() {
        None
    } else {
        Some(TModule {
            structs: checker.structs,
            enums: checker.enums,
            functions,
            externs: checker.externs_out,
        })
    };
    (module, consts)
}

#[derive(Clone)]
struct Binding {
    id: u32,
    ty: Ty,
    mutable: bool,
    name_span: Span,
    let_keyword: Option<Span>,
    /// For a `let`/`var` with no type annotation: the initializer's span,
    /// and whether it is built only from integer literals (ADR 0134).
    inferred_init: Option<(Span, bool)>,
}

struct Sig {
    params: Vec<Ty>,
    ret: Ty,
    name_span: Span,
}

/// How a field chain over an index, `base[index].a.b`, resolves (ADR 0219).
enum ElemField {
    /// `base` is a sequence: a bounds-checked access to fields of one
    /// element, lowered to `SeqGet`/`SeqSet` with a field path.
    Seq {
        info: PlaceInfo,
        index: Box<TExpr>,
        fields: Vec<u32>,
        ty: Ty,
        /// The field path as written, `a.b`, for diagnostics.
        last: String,
    },
    /// Anything else (a fixed array): the ordinary place, checked as before.
    Place(PlaceInfo),
    /// An error was reported.
    Failed,
}

/// `base[index].a.b`: the indexed base, the index, the index expression's
/// span, and the fields from the element outward with each field's span and
/// the span of the expression it projects from. `None` unless `expr` is a
/// field chain (at least one field) directly over an index.
#[allow(clippy::type_complexity)]
fn elem_field_chain(expr: &Expr) -> Option<(&Expr, &Expr, Span, Vec<(&str, Span, Span)>)> {
    let mut fields = Vec::new();
    let mut cur = expr;
    while let ExprKind::Field {
        base,
        field,
        field_span,
    } = &cur.kind
    {
        fields.push((field.as_str(), *field_span, base.span));
        cur = base;
    }
    if fields.is_empty() {
        return None;
    }
    fields.reverse();
    match &cur.kind {
        ExprKind::Index { base, index } => Some((base, index, cur.span, fields)),
        _ => None,
    }
}

/// Outcome of resolving a place expression.
struct PlaceInfo {
    place: TPlace,
    mutable: bool,
    /// Span of the root binding's declaration, for "declared here" labels.
    root_decl: Span,
    root_name: String,
    let_keyword: Option<Span>,
}

/// A generic `enum` template (ADR 0019): its qualified name, type parameters,
/// and raw (un-substituted) variant payload type expressions.
struct GenericEnum {
    params: Vec<String>,
    variants: Vec<(String, Vec<TypeExpr>)>,
}

/// A generic `struct` template (ADR 0182): its type parameters and raw
/// (un-substituted) field declarations.
struct GenericStruct {
    params: Vec<String>,
    fields: Vec<(String, TypeExpr)>,
}

/// A pending monomorphization request for a generic function.
struct FnInstance {
    base: String,
    args: Vec<Ty>,
    span: Span,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BorrowPosition {
    Binding,
    CaveArgument,
    GenericArgument,
    ForeignArgument,
}

struct Checker<'a> {
    diags: &'a mut Diagnostics,
    /// E0208 warnings (ADR 0243), added to `diags` when checking ends: many
    /// checks compare `diags.len()` before and after to detect an error, and
    /// a warning pushed meanwhile would look like one (review of the merge).
    trap_warnings: Vec<Diagnostic>,
    struct_names: HashSet<String>,
    structs: StructTable,
    enum_names: HashSet<String>,
    enums: EnumTable,
    sigs: HashMap<String, Sig>,
    /// Public functions of every loaded module by their last segment
    /// (`close` -> `fs::close`), for the E0200 note on an unqualified call.
    pub_fns_by_bare: HashMap<String, Vec<String>>,
    scopes: Vec<HashMap<String, Binding>>,
    next_id: u32,
    cur_ret: Ty,
    /// The qualified name of the function currently being checked, used to gate
    /// module-private intrinsics (the `File` intrinsics are callable only from
    /// the built-in `fs` module, ADR 0028).
    cur_fn: String,
    // ----- generics (ADR 0019) -----
    /// Generic enum templates, keyed by qualified base name.
    generic_enums: HashMap<String, GenericEnum>,
    /// Each declared struct's and enum's name span, for E0313.
    type_decl_spans: HashMap<String, Span>,
    /// Generic struct templates and their instances (ADR 0182): the
    /// instance's type arguments and template, as for enums.
    generic_structs: HashMap<String, GenericStruct>,
    struct_args: HashMap<String, Vec<Ty>>,
    struct_base: HashMap<String, String>,
    /// Nesting of struct and enum instantiations in progress, to stop a
    /// runaway (`struct N<T> { kids: [N<[T]>] }`).
    struct_inst_depth: usize,
    /// Set when the depth limit is hit, so the instances being unwound
    /// become error types quietly instead of each reporting a follow-on.
    inst_runaway: bool,
    struct_bad: HashSet<String>,
    /// Generic templates whose signature was rejected at its declaration;
    /// calls to them report nothing more.
    generic_bad_sig: HashSet<String>,
    /// Generic function templates, keyed by qualified base name.
    generic_fns: HashMap<String, Function>,
    /// Active type-parameter substitution while an instance is being checked.
    type_subst: HashMap<String, Ty>,
    /// The `*b` of `a * *b` being checked (for the `**` power note).
    mul_rhs_derefs: HashSet<Span>,
    /// The span of the expression being checked as a `return` operand (for
    /// the ADR 0122 note on `return Ok(...)`).
    return_operand: Option<Span>,
    /// Checking an argument of a generic call: a borrow written in the call
    /// is rejected there, so the borrow note differs (ADR 0127 review).
    in_generic_args: bool,
    /// How many `while` bodies enclose the statement being checked, so a
    /// `break` or `continue` outside a loop is reported (ADR 0171).
    loop_depth: u32,
    /// Declaration spans of `for` loop variables (ADR 0178), for E0202.
    for_vars: Vec<Span>,
    /// The subset of `for_vars` that name an element (ADR 0186).
    each_vars: Vec<Span>,
    /// Declaration spans of function parameters, which are immutable (ADR
    /// 0136), so "declare it with `var`" does not apply to them. Spans, not
    /// binding ids: ids restart in each function.
    param_decls: HashSet<Span>,
    /// Name spans of match-arm payload bindings (`Err(msg) =>`): immutable,
    /// and not declarable `var` (eval-cfg, 2026-12-14).
    pattern_decls: HashSet<Span>,
    /// Set when a `match` subject in the current function body failed to
    /// check: its arms were skipped, so "may finish without returning"
    /// (E0306) would be a cascade, not a finding (ADR 0133).
    match_subject_failed: bool,
    /// Concrete enum instances already built (mangled names).
    enum_done: HashSet<String>,
    /// The concrete type arguments behind each enum instance, for recovering a
    /// `T` from an expected instance type during inference.
    enum_args: HashMap<String, Vec<Ty>>,
    /// The generic base name behind each enum instance (e.g.
    /// `std::Result__G...` -> `std::Result`), so `?` can recognize `std::Result`.
    enum_base: HashMap<String, String>,
    /// Function instances already emitted (mangled names), and the work queue.
    fn_done: HashSet<String>,
    fn_queue: Vec<FnInstance>,
    /// Foreign functions (ADR 0024): qualified Cave name -> raw C link symbol.
    foreign: HashMap<String, String>,
    /// Items whose declaration failed to parse (already reported): a use of
    /// one is not also reported as undefined.
    failed_items: HashSet<String>,
    /// `Module::bare_fn_values`.
    bare_fn_values: Vec<(Span, String)>,
    /// `Module::const_refs`, by the name's span (ADR 0234).
    const_refs: HashMap<(u32, u32), String>,
    /// Each constant by its linked name, with its evaluation state.
    consts: HashMap<String, (ConstDecl, ConstState)>,
    /// Source names of constants dropped as repeats of another item (E0201
    /// reported); an array length naming one adds nothing (ADR 0241).
    repeated_consts: HashSet<String>,
    /// Constants already reported as unusable array lengths (ADR 0241): a
    /// later use adds nothing.
    bad_len_consts: HashSet<String>,
    /// The constants being computed, innermost last (cycle reporting).
    const_stack: Vec<String>,
    /// Checked foreign declarations, carried through to the TAST/IR.
    externs_out: Vec<TForeign>,
}

impl<'a> Checker<'a> {
    /// The program's own type names and the type parameters in scope, as
    /// bare names (ADR 0221's E0311 note never names one of them).
    fn own_type_names(&self) -> HashSet<&str> {
        own_bare_names(
            self.struct_names
                .iter()
                .chain(self.enum_names.iter())
                .chain(self.generic_structs.keys())
                .chain(self.generic_enums.keys())
                .chain(self.type_subst.keys()),
        )
    }

    fn new(diags: &'a mut Diagnostics) -> Checker<'a> {
        Checker {
            trap_warnings: Vec::new(),
            diags,
            struct_names: HashSet::new(),
            failed_items: HashSet::new(),
            bare_fn_values: Vec::new(),
            const_refs: HashMap::new(),
            consts: HashMap::new(),
            repeated_consts: HashSet::new(),
            bad_len_consts: HashSet::new(),
            const_stack: Vec::new(),
            structs: StructTable::new(),
            enum_names: HashSet::new(),
            enums: EnumTable::new(),
            sigs: HashMap::new(),
            pub_fns_by_bare: HashMap::new(),
            scopes: Vec::new(),
            next_id: 0,
            cur_ret: Ty::Unit,
            cur_fn: String::new(),
            generic_enums: HashMap::new(),
            type_decl_spans: HashMap::new(),
            generic_structs: HashMap::new(),
            struct_args: HashMap::new(),
            struct_base: HashMap::new(),
            struct_inst_depth: 0,
            inst_runaway: false,
            struct_bad: HashSet::new(),
            generic_bad_sig: HashSet::new(),
            generic_fns: HashMap::new(),
            type_subst: HashMap::new(),
            mul_rhs_derefs: HashSet::new(),
            return_operand: None,
            in_generic_args: false,
            loop_depth: 0,
            for_vars: Vec::new(),
            each_vars: Vec::new(),
            param_decls: HashSet::new(),
            pattern_decls: HashSet::new(),
            match_subject_failed: false,
            enum_done: HashSet::new(),
            enum_args: HashMap::new(),
            enum_base: HashMap::new(),
            fn_done: HashSet::new(),
            fn_queue: Vec::new(),
            foreign: HashMap::new(),
            externs_out: Vec::new(),
        }
    }

    fn fresh_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    // ----- structs -------------------------------------------------------

    fn collect_struct_names(&mut self, module: &Module) {
        for s in &module.structs {
            if is_primitive_name(&s.name) {
                self.diags.push(Diagnostic::error(
                    codes::RESERVED_NAME,
                    s.name_span,
                    format!(
                        "`{}` is a built-in type name and cannot be a struct",
                        s.name
                    ),
                ));
                continue;
            }
            if self.struct_names.contains(&s.name) || self.generic_structs.contains_key(&s.name) {
                self.diags.push(Diagnostic::error(
                    codes::DUPLICATE_DEF,
                    s.name_span,
                    format!("struct `{}` is already defined", s.name),
                ));
                continue;
            }
            if s.type_params.is_empty() {
                self.struct_names.insert(s.name.clone());
                continue;
            }
            // A generic struct is a template (ADR 0182), instantiated on
            // demand; it does not enter the concrete struct-name set.
            self.check_type_params(&s.type_params);
            let mut seen = HashSet::new();
            let mut fields = Vec::new();
            for f in &s.fields {
                if !seen.insert(f.name.clone()) {
                    self.diags.push(Diagnostic::error(
                        codes::DUP_FIELD,
                        f.name_span,
                        format!(
                            "field `{}` is declared more than once in `{}`",
                            f.name, s.name
                        ),
                    ));
                    continue;
                }
                fields.push((f.name.clone(), f.ty.clone()));
            }
            self.generic_structs.insert(
                s.name.clone(),
                GenericStruct {
                    params: s.type_params.iter().map(|p| p.name.clone()).collect(),
                    fields,
                },
            );
        }
    }

    /// E0201 for a declaration that failed to parse but whose name is
    /// already used by another declaration of the same namespace in the
    /// module (functions and externs; structs and enums). Its parse error
    /// alone would hide the duplicate until the next attempt. The later of
    /// the two names is reported, as for two valid declarations.
    fn check_failed_duplicates(&mut self, module: &Module) {
        let is_fn = |k: FailedKind| matches!(k, FailedKind::Func);
        let mut names: Vec<(&str, bool, Span)> = Vec::new();
        names.extend(
            module
                .functions
                .iter()
                .map(|f| (f.name.as_str(), true, f.name_span)),
        );
        names.extend(
            module
                .externs
                .iter()
                .map(|e| (e.name.as_str(), true, e.name_span)),
        );
        names.extend(
            module
                .structs
                .iter()
                .map(|s| (s.name.as_str(), false, s.name_span)),
        );
        names.extend(
            module
                .enums
                .iter()
                .map(|e| (e.name.as_str(), false, e.name_span)),
        );
        let failed: Vec<&FailedItem> = module
            .failed_items
            .iter()
            .filter(|f| f.decl_failed)
            .collect();
        for (i, f) in failed.iter().enumerate() {
            let same = |n: &str, func: bool| n == f.name && func == is_fn(f.kind);
            // Another declaration of the same name: a parsed one, or an
            // earlier failed one.
            let other = names
                .iter()
                .filter(|(n, func, _)| same(n, *func))
                .map(|(_, _, sp)| *sp)
                .chain(
                    failed[..i]
                        .iter()
                        .filter(|g| same(&g.name, is_fn(g.kind)))
                        .map(|g| g.name_span),
                )
                .min_by_key(|sp| sp.start);
            let Some(other) = other else { continue };
            let (later, earlier) = if other.start < f.name_span.start {
                (f.name_span, other)
            } else {
                (other, f.name_span)
            };
            let what = if is_fn(f.kind) { "function" } else { "type" };
            self.diags.push(
                Diagnostic::error(
                    codes::DUPLICATE_DEF,
                    later,
                    format!("{what} `{}` is already defined", f.name),
                )
                .with_label(earlier, "previous definition here"),
            );
        }
    }

    fn build_struct_table(&mut self, module: &Module) {
        for s in &module.structs {
            if !self.struct_names.contains(&s.name) || self.structs.contains(&s.name) {
                // Skipped name (reserved) or an earlier duplicate.
                continue;
            }
            let mut fields = Vec::new();
            let mut seen = HashSet::new();
            for f in &s.fields {
                if !seen.insert(f.name.clone()) {
                    self.diags.push(Diagnostic::error(
                        codes::DUP_FIELD,
                        f.name_span,
                        format!(
                            "field `{}` is declared more than once in `{}`",
                            f.name, s.name
                        ),
                    ));
                    continue;
                }
                let ty = self.resolve_type(&f.ty, TyCtx::Field);
                fields.push(FieldDef {
                    name: f.name.clone(),
                    ty,
                });
            }
            self.structs.insert(StructDef {
                name: s.name.clone(),
                fields,
            });
        }
    }

    // ----- enums (ADR 0018) ----------------------------------------------

    fn collect_enum_names(&mut self, module: &Module) {
        for e in &module.enums {
            if is_primitive_name(&e.name) {
                self.diags.push(Diagnostic::error(
                    codes::RESERVED_NAME,
                    e.name_span,
                    format!("`{}` is a built-in type name and cannot be an enum", e.name),
                ));
                continue;
            }
            let taken = self.struct_names.contains(&e.name)
                || self.generic_structs.contains_key(&e.name)
                || self.enum_names.contains(&e.name)
                || self.generic_enums.contains_key(&e.name);
            if taken {
                self.diags.push(Diagnostic::error(
                    codes::DUPLICATE_DEF,
                    e.name_span,
                    format!("type `{}` is already defined", e.name),
                ));
                continue;
            }
            if e.type_params.is_empty() {
                self.enum_names.insert(e.name.clone());
            } else {
                // A generic enum is a template (ADR 0019); it is instantiated on
                // demand and does not enter the concrete enum-name set.
                self.check_type_params(&e.type_params);
                let mut seen = HashSet::new();
                let mut variants = Vec::new();
                for v in &e.variants {
                    if !seen.insert(&v.name) {
                        self.diags.push(Diagnostic::error(
                            codes::DUP_FIELD,
                            v.name_span,
                            format!(
                                "variant `{}` is declared more than once in `{}`",
                                v.name, e.name
                            ),
                        ));
                        continue;
                    }
                    variants.push((v.name.clone(), v.fields.clone()));
                }
                self.generic_enums.insert(
                    e.name.clone(),
                    GenericEnum {
                        params: e.type_params.iter().map(|p| p.name.clone()).collect(),
                        variants,
                    },
                );
            }
        }
    }

    /// Reject duplicate or primitive-shadowing type parameter names.
    fn check_type_params(&mut self, params: &[cave_syntax::ast::GenericParam]) {
        let mut seen = HashSet::new();
        for p in params {
            if is_primitive_name(&p.name) {
                self.diags.push(Diagnostic::error(
                    codes::RESERVED_NAME,
                    p.span,
                    format!(
                        "`{}` is a built-in type name and cannot be a type parameter",
                        p.name
                    ),
                ));
            } else if !seen.insert(p.name.clone()) {
                self.diags.push(Diagnostic::error(
                    codes::DUPLICATE_DEF,
                    p.span,
                    format!("type parameter `{}` is declared more than once", p.name),
                ));
            }
        }
    }

    fn build_enum_table(&mut self, module: &Module) {
        for e in &module.enums {
            if !self.enum_names.contains(&e.name) || self.enums.contains(&e.name) {
                continue;
            }
            let mut variants = Vec::new();
            let mut seen = HashSet::new();
            for v in &e.variants {
                if !seen.insert(v.name.clone()) {
                    self.diags.push(Diagnostic::error(
                        codes::DUP_FIELD,
                        v.name_span,
                        format!(
                            "variant `{}` is declared more than once in `{}`",
                            v.name, e.name
                        ),
                    ));
                    continue;
                }
                let mut fields = Vec::new();
                for fty in &v.fields {
                    // Payloads may be owning (move-only) now (ADR 0022): the
                    // EnumPayload context allows `str`/`[T]`/nested enums and
                    // rejects references.
                    let ty = self.resolve_type(fty, TyCtx::EnumPayload);
                    fields.push(ty);
                }
                variants.push(VariantDef {
                    name: v.name.clone(),
                    fields,
                });
            }
            self.enums.insert(EnumDef {
                name: e.name.clone(),
                variants,
            });
        }
    }

    /// Reject a struct or enum that contains itself (E0313). By value
    /// (directly, or through other structs, enum payloads or arrays) it
    /// would need infinite size. Through a sequence `[T]` it has a finite
    /// size and is allowed (ADR 0183).
    fn check_types_acyclic(&mut self) {
        let mut names: Vec<String> = self.structs.iter().map(|d| d.name.clone()).collect();
        names.extend(self.enums.iter().map(|d| d.name.clone()));
        for n in names {
            self.report_type_cycle(&n, None);
        }
    }

    /// An array has no element destructors, so its element cannot own data
    /// (ADR 0022). A struct field or enum payload is resolved before it is
    /// known which structs own data, so `struct A { xs: [B; 2] }` with an
    /// owning `B` passed `check` and the C build failed (review of ADR
    /// 0183; it predates it). Checked here, once every struct is known.
    fn check_owning_array_fields(&mut self) {
        fn owning_elem(t: &Ty, enums: &crate::check::EnumTable) -> Option<Ty> {
            match t {
                Ty::Array(e, _) if enums.is_move_only(e) => Some((**e).clone()),
                Ty::Array(e, _) | Ty::Seq(e) => owning_elem(e, enums),
                _ => None,
            }
        }
        let mut found: Vec<(String, String, Ty)> = Vec::new();
        for d in self.structs.iter() {
            for f in &d.fields {
                if let Some(e) = owning_elem(&f.ty, &self.enums) {
                    found.push((d.name.clone(), format!("field `{}`", f.name), e));
                }
            }
        }
        for d in self.enums.iter() {
            for v in &d.variants {
                for t in &v.fields {
                    if let Some(e) = owning_elem(t, &self.enums) {
                        found.push((d.name.clone(), format!("variant `{}`", v.name), e));
                    }
                }
            }
        }
        for (owner, what, e) in found {
            let span = self
                .type_decl_spans
                .get(&owner)
                .copied()
                .unwrap_or(Span::point(0));
            self.diags.push(
                Diagnostic::error(
                    codes::SEQ_IN_AGGREGATE,
                    span,
                    format!(
                        "{what} of `{}` is an array of the owning type `{e}`; an array element cannot own data",
                        display_name(&owner)
                    ),
                )
                .with_note(
                    "an array has no element destructors; hold owning values in a sequence \
                     (`[T]`, built with `seq_new()` and `push`)",
                ),
            );
        }
    }

    /// Report E0313 if type `name` (a struct or enum) contains itself by
    /// value, at its declaration (or `at`, for a generic instance). Returns
    /// whether it does. Through a sequence a type has a finite size, so a
    /// tree (`struct Node { kids: [Node] }`) is fine (ADR 0183).
    fn report_type_cycle(&mut self, name: &str, at: Option<Span>) -> bool {
        if !self.type_contains_itself(name) {
            return false;
        }
        let span = at
            .or_else(|| self.type_decl_spans.get(name).copied())
            .unwrap_or(Span::point(0));
        let kind = if self.structs.contains(name) {
            "struct"
        } else {
            "enum"
        };
        let shown = display_name(name);
        self.diags.push(
            Diagnostic::error(
                codes::RECURSIVE_TYPE,
                span,
                format!("{kind} `{shown}` is recursive; a value cannot contain itself"),
            )
            .with_note(
                "a value of it would need infinite size; hold the inner values in a \
                 sequence (`kids: [Node]`), which has a fixed size",
            ),
        );
        true
    }

    /// Whether type `start` reaches itself by value through its fields or
    /// payloads (a sequence breaks the chain).
    fn type_contains_itself(&self, start: &str) -> bool {
        let mut seen: HashSet<String> = HashSet::new();
        let mut stack: Vec<String> = vec![start.to_string()];
        while let Some(n) = stack.pop() {
            let mut tys: Vec<Ty> = Vec::new();
            if let Some(d) = self.structs.get(&n) {
                tys.extend(d.fields.iter().map(|f| f.ty.clone()));
            } else if let Some(d) = self.enums.get(&n) {
                for v in &d.variants {
                    tys.extend(v.fields.iter().cloned());
                }
            }
            let mut refs = Vec::new();
            for t in &tys {
                collect_type_refs(t, false, &mut refs);
            }
            for (r, via_seq) in refs {
                if via_seq {
                    continue;
                }
                if r == start {
                    return true;
                }
                if seen.insert(r.clone()) {
                    stack.push(r);
                }
            }
        }
        false
    }

    fn resolve_type(&mut self, te: &TypeExpr, ctx: TyCtx) -> Ty {
        match &te.kind {
            // Module linking rewrites `Qualified` into a qualified `Name`; a
            // remaining `Qualified` here is an internal error, reported safely.
            TypeExprKind::Qualified { module, name } => {
                self.diags.push(Diagnostic::error(
                    codes::UNKNOWN_TYPE,
                    te.span,
                    format!("unresolved qualified type `{module}::{name}`"),
                ));
                Ty::Error
            }
            TypeExprKind::Name(n) => match n.as_str() {
                // A type parameter in scope (while an instance is being checked)
                // substitutes to its concrete argument (ADR 0019).
                _ if self.type_subst.contains_key(n) => self.type_subst[n].clone(),
                "i32" => Ty::I32,
                "i64" => Ty::I64,
                // `f64` (ADR 0195) arrived after programs could name their
                // own type `f64`: such a type keeps its meaning.
                "f64"
                    if !self.struct_names.contains(n)
                        && !self.enum_names.contains(n)
                        && !self.generic_enums.contains_key(n)
                        && !self.generic_structs.contains_key(n)
                        && !self.failed_items.contains(n) =>
                {
                    Ty::F64
                }
                "u8" => Ty::U8,
                "bool" => Ty::Bool,
                "str" => {
                    if matches!(ctx, TyCtx::ArrayElem) {
                        self.diags.push(Diagnostic::error(
                            codes::SEQ_IN_AGGREGATE,
                            te.span,
                            "owning strings (`str`) are not allowed inside arrays (an owning array element is deferred)",
                        ));
                        Ty::Error
                    } else {
                        Ty::Str
                    }
                }
                // `bytes` is an alias for the owning byte sequence `[u8]`
                // (ADR 0015); it carries the same aggregate restriction.
                "bytes" => {
                    if matches!(ctx, TyCtx::ArrayElem) {
                        self.diags.push(Diagnostic::error(
                            codes::SEQ_IN_AGGREGATE,
                            te.span,
                            "owning sequences (`bytes`/`[u8]`) are not allowed inside arrays (an owning array element is deferred)",
                        ));
                        Ty::Error
                    } else {
                        Ty::Seq(Box::new(Ty::U8))
                    }
                }
                // `File` is the built-in owning file handle (ADR 0028):
                // move-only, needs-drop, so (like `str`/`bytes`) it may not sit
                // inside a struct or array.
                "File" => {
                    if matches!(ctx, TyCtx::ArrayElem | TyCtx::SeqElem) {
                        self.diags.push(Diagnostic::error(
                            codes::SEQ_IN_AGGREGATE,
                            te.span,
                            "owning file handles (`File`) are not allowed inside an array or sequence yet (deferred)",
                        ));
                        Ty::Error
                    } else {
                        Ty::File
                    }
                }
                _ => {
                    if self.struct_names.contains(n) {
                        Ty::Struct(n.clone())
                    } else if self.enum_names.contains(n) {
                        let ty = Ty::Enum(n.clone());
                        self.reject_owning_enum_in_aggregate(&ty, ctx, te.span);
                        ty
                    } else if let Some(count) = self
                        .generic_enums
                        .get(n)
                        .map(|g| g.params.len())
                        .or_else(|| self.generic_structs.get(n).map(|g| g.params.len()))
                    {
                        self.diags.push(Diagnostic::error(
                            codes::TYPE_ARG_COUNT,
                            te.span,
                            format!(
                                "generic type `{}` needs {count} type argument(s); write `{}<...>`",
                                display_name(n),
                                display_name(n)
                            ),
                        ));
                        Ty::Error
                    } else {
                        if !self.failed_items.contains(n) {
                            let mut d = Diagnostic::error(
                                codes::UNKNOWN_TYPE,
                                te.span,
                                format!("unknown type `{n}`"),
                            );
                            if let Some(note) =
                                nearest_builtin_or_std_type_note(n, &self.own_type_names())
                            {
                                d = d.with_note(note);
                            }
                            self.diags.push(d);
                        }
                        Ty::Error
                    }
                }
            },
            TypeExprKind::App { base, args } => {
                // An applied generic type `Base<Arg, ...>` (ADR 0019). After
                // linking, `base` is a (qualified) `Name`.
                let TypeExprKind::Name(base_name) = &base.kind else {
                    self.diags.push(Diagnostic::error(
                        codes::UNKNOWN_TYPE,
                        base.span,
                        "the base of a generic type must be a type name",
                    ));
                    return Ty::Error;
                };
                // Type arguments fill payload positions (ADR 0022), so they are
                // resolved in the enum-payload context: owning types like `str`
                // and `[i32]` are allowed, references are not.
                let arg_tys: Vec<Ty> = args
                    .iter()
                    .map(|a| self.resolve_type(a, TyCtx::EnumPayload))
                    .collect();
                if arg_tys.contains(&Ty::Error) {
                    return Ty::Error;
                }
                if self.generic_structs.contains_key(base_name) {
                    return self.instantiate_struct(base_name, &arg_tys, te.span);
                }
                if !self.generic_enums.contains_key(base_name)
                    && !self.struct_names.contains(base_name)
                    && !self.enum_names.contains(base_name)
                    && !self.type_subst.contains_key(base_name)
                    && !matches!(
                        base_name.as_str(),
                        "i32" | "i64" | "u8" | "bool" | "str" | "bytes" | "File"
                    )
                {
                    let mut d = Diagnostic::error(
                        codes::UNKNOWN_TYPE,
                        base.span,
                        format!("unknown type `{base_name}`"),
                    );
                    if let Some(note) =
                        nearest_builtin_or_std_type_note(base_name, &self.own_type_names())
                    {
                        d = d.with_note(note);
                    }
                    self.diags.push(d);
                    return Ty::Error;
                }
                let ty = self.instantiate_enum(base_name, &arg_tys, te.span);
                self.reject_owning_enum_in_aggregate(&ty, ctx, te.span);
                ty
            }
            TypeExprKind::ArrayNamed(elem, name, name_span) => {
                // ADR 0241: the constant's value, then exactly `[elem; value]`.
                match self.const_array_len(name, *name_span) {
                    Some(n) => self.resolve_type(
                        &TypeExpr {
                            kind: TypeExprKind::Array(elem.clone(), n),
                            span: te.span,
                        },
                        ctx,
                    ),
                    None => {
                        let _ = self.resolve_type(elem, TyCtx::ArrayElem);
                        Ty::Error
                    }
                }
            }
            TypeExprKind::Array(elem, len) => {
                let e = self.resolve_type(elem, TyCtx::ArrayElem);
                // Arrays stay value-copy with no element destructors, so an
                // owning element (a move-only enum; `[T]`/`str` are already
                // rejected above) is not allowed (ADR 0022).
                if e != Ty::Error && self.enums.is_move_only(&e) {
                    self.diags.push(Diagnostic::error(
                        codes::SEQ_IN_AGGREGATE,
                        te.span,
                        format!("a move-only type `{e}` is not allowed as an array element"),
                    ));
                    return Ty::Error;
                }
                if *len == 0 || *len > u32::MAX as u64 {
                    self.diags.push(Diagnostic::error(
                        codes::BAD_ARRAY_LEN,
                        te.span,
                        format!(
                            "invalid array length {len}; must be between 1 and {}",
                            u32::MAX
                        ),
                    ));
                    Ty::Error
                } else {
                    Ty::Array(Box::new(e), *len as u32)
                }
            }
            TypeExprKind::Ref { mutable, inner } => {
                // References may not escape: no reference return types, none
                // inside aggregates, and no references to references (ADR 0007).
                let bad = match ctx {
                    // A generic template's reference return is reported once,
                    // at its declaration; its instances are not re-reported.
                    TyCtx::Return if !self.type_subst.is_empty() => {
                        return Ty::Error;
                    }
                    TyCtx::Return => Some((
                        codes::REF_RETURN,
                        "reference return types are not allowed (a reference could outlive its referent)",
                    )),
                    TyCtx::Field | TyCtx::ArrayElem | TyCtx::SeqElem => Some((
                        codes::REF_IN_AGGREGATE,
                        "reference types are not allowed inside structs, arrays, or sequences",
                    )),
                    TyCtx::EnumPayload => Some((
                        codes::REF_IN_AGGREGATE,
                        "reference types are not allowed as enum payloads (they could escape)",
                    )),
                    TyCtx::RefInner => Some((
                        codes::BORROW_OF_REFERENCE,
                        "references to references are not supported",
                    )),
                    TyCtx::Value | TyCtx::Param => None,
                };
                if let Some((code, msg)) = bad {
                    self.diags.push(Diagnostic::error(code, te.span, msg));
                    return Ty::Error;
                }
                // A shared `&[u8]` is a read-only byte slice (ADR 0037): a
                // borrowed `(ptr, len)` view, distinct from the whole-buffer
                // reference `&bytes`. The same escape rules apply (the `bad`
                // checks above forbid it in a return type or an aggregate), so a
                // slice parameter's borrow stays call-scoped. `&mut [u8]` remains
                // the whole-buffer mutable reference (mutable slices are deferred).
                if !*mutable {
                    if let TypeExprKind::Seq(elem) = &inner.kind {
                        if matches!(&elem.kind, TypeExprKind::Name(n) if n == "u8") {
                            return Ty::ByteSlice;
                        }
                    }
                }
                let inner_ty = self.resolve_type(inner, TyCtx::RefInner);
                Ty::Ref {
                    mutable: *mutable,
                    inner: Box::new(inner_ty),
                }
            }
            TypeExprKind::Seq(elem) => {
                // Sequences may be bound, passed, returned, borrowed, and (ADR
                // 0038) owned by a struct field, but not nested in an array (an
                // owning array element is deferred). The element type must be
                // copyable in the first slice (ADR 0013).
                if matches!(ctx, TyCtx::ArrayElem) {
                    self.diags.push(Diagnostic::error(
                        codes::SEQ_IN_AGGREGATE,
                        te.span,
                        "owning sequences are not allowed inside arrays (an owning array element is deferred)",
                    ));
                    return Ty::Error;
                }
                // The element may be an **owning** type: an owning struct (ADR
                // 0038/0039) and, now, an owning buffer — `str`, `bytes`, or a
                // nested sequence `[T]` (ADR 0041). The sequence's destructor
                // drops every element (freeing each inner buffer), growth moves
                // each element's header (preserving its ownership), and `push`
                // moves the element in. The `SeqElem` context still rejects a
                // reference element and a `File` element (both deferred).
                let elem_ty = self.resolve_type(elem, TyCtx::SeqElem);
                Ty::Seq(Box::new(elem_ty))
            }
        }
    }

    /// Keep owning (move-only) enums out of structs and arrays (ADR 0022): those
    /// aggregates are value-copy with no element destructors, so an owning enum
    /// field/element would never be dropped. Owning enums are fine as locals,
    /// parameters, returns, `match`/`?` operands, and other enums' payloads.
    fn reject_owning_enum_in_aggregate(&mut self, ty: &Ty, ctx: TyCtx, span: Span) {
        if matches!(ctx, TyCtx::Field | TyCtx::ArrayElem | TyCtx::SeqElem)
            && self.enums.is_move_only(ty)
        {
            self.diags.push(Diagnostic::error(
                codes::SEQ_IN_AGGREGATE,
                span,
                format!(
                    "a move-only enum `{ty}` is not allowed inside a struct, array, or sequence"
                ),
            ));
        }
    }

    // ----- signatures ----------------------------------------------------

    fn collect_signatures(&mut self, module: &Module) {
        let public = module
            .functions
            .iter()
            .filter(|f| f.is_pub)
            .map(|f| &f.name)
            .chain(module.externs.iter().filter(|e| e.is_pub).map(|e| &e.name));
        for name in public {
            if let Some((_, bare)) = name.rsplit_once("::") {
                self.pub_fns_by_bare
                    .entry(bare.to_string())
                    .or_default()
                    .push(name.clone());
            }
        }
        for func in &module.functions {
            // `func.name` is module-qualified (`main::print`): compare its
            // last segment, or the check never fires (review, 2026-12).
            let bare = func.name.rsplit("::").next().unwrap_or(&func.name);
            if is_builtin_name(bare) {
                self.diags.push(Diagnostic::error(
                    codes::RESERVED_NAME,
                    func.name_span,
                    format!("`{bare}` is a reserved builtin and cannot be defined"),
                ));
                continue;
            }
            if self.sigs.contains_key(&func.name) || self.generic_fns.contains_key(&func.name) {
                let prev_span = self
                    .sigs
                    .get(&func.name)
                    .map(|s| s.name_span)
                    .or_else(|| self.generic_fns.get(&func.name).map(|f| f.name_span))
                    .unwrap_or(func.name_span);
                self.diags.push(
                    Diagnostic::error(
                        codes::DUPLICATE_DEF,
                        func.name_span,
                        format!("function `{}` is already defined", func.name),
                    )
                    .with_label(prev_span, "previous definition here"),
                );
                continue;
            }
            // A generic function is a template (ADR 0019): set aside, checked and
            // lowered per concrete instantiation rather than once here.
            if !func.type_params.is_empty() {
                self.check_type_params(&func.type_params);
                // A reference where the signature cannot hold one is invalid
                // whatever the type arguments, and an uncalled template is
                // never instantiated: report it at the declaration (it was
                // accepted), and keep calls to it quiet (review of 3ad5699).
                let mut bad = false;
                if let Some(ret) = &func.ret {
                    if let TypeExprKind::Ref { .. } = ret.kind {
                        self.diags.push(Diagnostic::error(
                            codes::REF_RETURN,
                            ret.span,
                            "reference return types are not allowed (a reference could outlive its referent)",
                        ));
                        bad = true;
                    } else if let Some(at) = nested_ref_span(ret) {
                        self.diags.push(Diagnostic::error(
                            codes::REF_IN_AGGREGATE,
                            at,
                            "reference types are not allowed inside a returned type (a reference could outlive its referent)",
                        ));
                        bad = true;
                    }
                }
                for p in &func.params {
                    let inner = match &p.ty.kind {
                        TypeExprKind::Ref { inner, .. } => {
                            if let TypeExprKind::Ref { .. } = inner.kind {
                                Some(inner.span)
                            } else {
                                nested_ref_span(inner)
                            }
                        }
                        _ => nested_ref_span(&p.ty),
                    };
                    if let Some(at) = inner {
                        self.diags.push(Diagnostic::error(
                            codes::REF_IN_AGGREGATE,
                            at,
                            "reference types are not allowed inside a parameter's type, except at its top (`&T`)",
                        ));
                        bad = true;
                    }
                }
                if bad {
                    self.generic_bad_sig.insert(func.name.clone());
                }
                self.generic_fns.insert(func.name.clone(), func.clone());
                continue;
            }
            let params = func
                .params
                .iter()
                .map(|p| self.resolve_type(&p.ty, TyCtx::Param))
                .collect();
            let ret = func
                .ret
                .as_ref()
                .map(|t| self.resolve_type(t, TyCtx::Return))
                .unwrap_or(Ty::Unit);
            self.sigs.insert(
                func.name.clone(),
                Sig {
                    params,
                    ret,
                    name_span: func.name_span,
                },
            );
        }
    }

    /// Collect `extern "C"` declarations (ADR 0024): validate the ABI and the
    /// (FFI-supported) parameter/return types, register the signature so calls
    /// resolve, and record the Cave-name -> C-symbol mapping and a `TForeign`.
    fn collect_externs(&mut self, module: &Module) {
        for ext in &module.externs {
            if ext.abi != "C" {
                self.diags.push(Diagnostic::error(
                    codes::FFI_BAD_ABI,
                    ext.abi_span,
                    format!(
                        "unsupported ABI `\"{}\"`; only `extern \"C\"` is supported",
                        ext.abi
                    ),
                ));
                continue;
            }
            let bare = ext.name.rsplit("::").next().unwrap_or(&ext.name);
            if is_builtin_name(bare) {
                self.diags.push(Diagnostic::error(
                    codes::RESERVED_NAME,
                    ext.name_span,
                    format!("`{bare}` is a reserved builtin and cannot be declared"),
                ));
                continue;
            }
            if self.sigs.contains_key(&ext.name) || self.generic_fns.contains_key(&ext.name) {
                self.diags.push(Diagnostic::error(
                    codes::DUPLICATE_DEF,
                    ext.name_span,
                    format!("`{}` is already defined", ext.name),
                ));
                continue;
            }
            let params: Vec<Ty> = ext
                .params
                .iter()
                .map(|p| self.check_ffi_type(&p.ty, TyCtx::Param))
                .collect();
            let ret = match &ext.ret {
                Some(t) => self.check_ffi_type(t, TyCtx::Return),
                None => Ty::Unit,
            };
            self.sigs.insert(
                ext.name.clone(),
                Sig {
                    params: params.clone(),
                    ret: ret.clone(),
                    name_span: ext.name_span,
                },
            );
            self.foreign.insert(ext.name.clone(), ext.symbol.clone());
            self.externs_out.push(TForeign {
                name: ext.name.clone(),
                symbol: ext.symbol.clone(),
                params,
                ret,
            });
        }
    }

    /// Resolve and validate a type used across the C FFI boundary.
    ///
    /// The fixed-width integers `i32`, `i64`, `u8` cross as themselves (ADR
    /// 0024). A **parameter** may additionally be a borrowed byte buffer (ADR
    /// 0025): `&bytes`/`&str` (read-only) or `&mut bytes` (writable), each
    /// passed as a `(pointer, size_t length)` pair by the C backend. `&mut str`
    /// is rejected (a foreign write could break the UTF-8 invariant), as are
    /// non-`u8` buffers, references to aggregates, and bare pointers. A buffer
    /// may be borrowed but not returned (a returned buffer would be
    /// foreign-owned — a later slice), so buffer references are a parameter-only
    /// type. Foreign ownership and open-by-path remain deferred.
    fn check_ffi_type(&mut self, te: &TypeExpr, ctx: TyCtx) -> Ty {
        let ty = self.resolve_type(te, ctx);
        match &ty {
            // `f64` crosses as C `double` (ADR 0200): IEEE binary64 on every
            // target Cave builds for, passed by value like the integers.
            Ty::I32 | Ty::I64 | Ty::U8 | Ty::F64 => ty,
            Ty::Error => Ty::Error,
            // A borrowed byte buffer is a valid *parameter* (ADR 0025).
            Ty::Ref { mutable, inner }
                if matches!(ctx, TyCtx::Param) && is_ffi_buffer_referent(inner, *mutable) =>
            {
                ty
            }
            // A shared `&File` parameter (ADR 0028) crosses as a pointer to the
            // descriptor, so the `fs` shim's `read_file`/`write_file` can read it
            // without exposing the raw descriptor to Cave. Internal to `fs`.
            Ty::Ref {
                mutable: false,
                inner,
            } if matches!(ctx, TyCtx::Param) && **inner == Ty::File => ty,
            other => {
                self.diags.push(Diagnostic::error(
                    codes::FFI_UNSUPPORTED_TYPE,
                    te.span,
                    format!(
                        "type `{other}` is not supported across the C FFI boundary; \
                         use a fixed-width integer (`i32`, `i64`, `u8`), `f64`, or, as a \
                         parameter, a borrowed byte buffer (`&bytes`, `&str`, `&mut bytes`)"
                    ),
                ));
                Ty::Error
            }
        }
    }

    fn check_main(&mut self) {
        if let Some(sig) = self.sigs.get("main") {
            if !sig.params.is_empty() || sig.ret != Ty::I32 {
                self.diags.push(Diagnostic::error(
                    codes::BAD_MAIN,
                    sig.name_span,
                    "`main` must have the signature `fn main() -> i32`",
                ));
            }
        }
    }

    // ----- scopes --------------------------------------------------------

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn declare(&mut self, name: &str, ty: Ty, mutable: bool, name_span: Span) -> u32 {
        let id = self.fresh_id();
        self.scopes
            .last_mut()
            .expect("a scope must be active")
            .insert(
                name.to_string(),
                Binding {
                    id,
                    ty,
                    mutable,
                    name_span,
                    let_keyword: None,
                    inferred_init: None,
                },
            );
        id
    }

    fn lookup(&self, name: &str) -> Option<Binding> {
        for scope in self.scopes.iter().rev() {
            if let Some(b) = scope.get(name) {
                return Some(b.clone());
            }
        }
        None
    }

    // ----- function bodies ----------------------------------------------

    fn check_function(&mut self, func: &Function) -> Option<TFunction> {
        let name = func.name.clone();
        self.check_function_inst(func, &name, HashMap::new())
    }

    /// Check a function body, optionally as a generic instance named `inst_name`
    /// with type parameters bound by `subst` (ADR 0019). A non-generic function
    /// passes its own name and an empty substitution.
    fn check_function_inst(
        &mut self,
        func: &Function,
        inst_name: &str,
        subst: HashMap<String, Ty>,
    ) -> Option<TFunction> {
        let saved_subst = std::mem::replace(&mut self.type_subst, subst);
        // A concrete function's return type is already resolved in its
        // signature; an instance resolves it fresh under the substitution.
        let sig_ret = match self.sigs.get(inst_name) {
            Some(sig) => sig.ret.clone(),
            None => func
                .ret
                .as_ref()
                .map(|t| self.resolve_type(t, TyCtx::Return))
                .unwrap_or(Ty::Unit),
        };
        self.cur_ret = sig_ret.clone();
        self.cur_fn = inst_name.to_string();
        self.scopes.clear();
        self.next_id = 0;
        self.push_scope();

        let mut params = Vec::with_capacity(func.params.len());
        let sig_params = self.sigs.get(inst_name).map(|sig| sig.params.clone());
        for (index, p) in func.params.iter().enumerate() {
            let ty = sig_params
                .as_ref()
                .and_then(|types| types.get(index))
                .cloned()
                .unwrap_or_else(|| self.resolve_type(&p.ty, TyCtx::Param));
            if self.scopes.last().unwrap().contains_key(&p.name) {
                self.diags.push(Diagnostic::error(
                    codes::DUPLICATE_DEF,
                    p.name_span,
                    format!("parameter `{}` is declared more than once", p.name),
                ));
            }
            let id = self.declare(&p.name, ty.clone(), false, p.name_span);
            self.param_decls.insert(p.name_span);
            params.push(TParam {
                id,
                name: p.name.clone(),
                ty,
            });
        }

        // Saved and restored: a generic instance may be checked while
        // another body is in progress.
        let saved_failed = std::mem::replace(&mut self.match_subject_failed, false);
        let body = self.check_block(&func.body);
        self.pop_scope();
        let subject_failed = std::mem::replace(&mut self.match_subject_failed, saved_failed);

        if sig_ret != Ty::Unit && !block_always_returns(&body) && !subject_failed {
            let d = Diagnostic::error(
                codes::MISSING_RETURN,
                func.name_span,
                format!(
                    "function `{inst_name}` may finish without returning a value of type `{sig_ret}`"
                ),
            );
            // Not in a generic function: the tail may have the return type
            // in one instantiation only (review of 93c8f75).
            let d = if func.type_params.is_empty() {
                tail_value_note(d, &func.body, &body, &sig_ret)
            } else {
                d
            };
            self.diags.push(d);
        }

        self.type_subst = saved_subst;
        Some(TFunction {
            name: inst_name.to_string(),
            is_main: inst_name == "main",
            params,
            ret: sig_ret,
            body,
        })
    }

    fn check_block(&mut self, block: &Block) -> TBlock {
        self.push_scope();
        let mut stmts = Vec::with_capacity(block.stmts.len());
        for stmt in &block.stmts {
            stmts.push(self.check_stmt(stmt));
        }
        self.pop_scope();
        TBlock {
            stmts,
            span: block.span,
        }
    }

    /// `for i in start..end { body }` (ADR 0178), checked and desugared to
    ///
    /// ```text
    /// { var i' = start; let end' = end
    ///   while i' < end' { let i = i'; i' = i' + 1; { body } } }
    /// ```
    ///
    /// with hidden bindings `end'` and `i'`. Both bounds are evaluated once,
    /// `start` first. The counter advances before the body, so `continue`
    /// moves to the next value; `i' + 1` cannot overflow, since `i' < end'`.
    ///
    /// `start..=end` (ADR 0233) adds a flag, `more' = i' <= end'`, as the
    /// loop condition, set to `i' < end'` before the increment. On the last
    /// pass (`i' == end'`) the increment may wrap past the maximum, which is
    /// defined, and the wrapped value is never read.
    #[inline(never)]
    fn check_for(&mut self, stmt: &Stmt) -> TStmt {
        let StmtKind::For {
            name,
            name_span,
            start,
            end,
            body,
            each,
            inclusive,
        } = &stmt.kind
        else {
            unreachable!("check_for called on another statement")
        };
        if *each {
            return self.check_for_each(name, *name_span, start, body, stmt.span);
        }
        let (ts, te, ty) = match end {
            Some(end) => {
                let (ts, te, common) = self.check_operand_pair(start, end, None);
                let ty = match common {
                    Some(t) if t.is_int() => t,
                    _ if ts.ty == Ty::Error || te.ty == Ty::Error => Ty::Error,
                    _ => {
                        self.diags.push(Diagnostic::error(
                            codes::TYPE_MISMATCH,
                            start.span.to(end.span),
                            format!(
                                "a `for` range needs integer bounds of one type, found `{}` and `{}`",
                                ts.ty, te.ty
                            ),
                        ));
                        Ty::Error
                    }
                };
                (ts, te, ty)
            }
            None => {
                // The header was already reported; check the body only.
                let _ = self.check_expr(start, None);
                (
                    self.err_expr(start.span),
                    self.err_expr(start.span),
                    Ty::Error,
                )
            }
        };
        let local = |id: u32, ty: &Ty| TPlace {
            root: TPlaceRoot::Local(id),
            proj: Vec::new(),
            ty: ty.clone(),
        };
        let read = |id: u32, ty: &Ty, span: Span| TExpr {
            kind: TExprKind::Place(local(id, ty)),
            ty: ty.clone(),
            span,
        };
        let range = start.span.to(end.as_ref().map_or(start.span, |e| e.span));
        let end_id = self.fresh_id();
        let ctr_id = self.fresh_id();
        self.push_scope();
        self.loop_depth += 1;
        let var_id = self.declare(name, ty.clone(), false, *name_span);
        self.for_vars.push(*name_span);
        let tbody = self.check_block(body);
        self.loop_depth -= 1;
        self.pop_scope();
        let one = TExpr {
            kind: TExprKind::Int(1),
            ty: ty.clone(),
            span: range,
        };
        let compare = |op: BinaryOp| TExpr {
            kind: TExprKind::Binary {
                op,
                lhs: Box::new(read(ctr_id, &ty, range)),
                rhs: Box::new(read(end_id, &ty, range)),
            },
            ty: Ty::Bool,
            span: range,
        };
        // `a..=b` (ADR 0233) keeps a flag, `more`, so the counter never has
        // to pass `b`: `b` may be the type's maximum. Before the body, `more`
        // becomes whether this value is below `b`; the increment past the
        // maximum then wraps (defined), and the loop ends on the flag.
        let more_id = if *inclusive { self.fresh_id() } else { 0 };
        let bool_place = TPlace {
            root: TPlaceRoot::Local(more_id),
            proj: Vec::new(),
            ty: Ty::Bool,
        };
        let mut head = vec![TStmt::Let {
            id: var_id,
            name: name.clone(),
            ty: ty.clone(),
            init: read(ctr_id, &ty, *name_span),
            span: *name_span,
        }];
        if *inclusive {
            head.push(TStmt::Assign {
                place: bool_place.clone(),
                op: None,
                value: compare(BinaryOp::Lt),
                span: range,
            });
        }
        head.push(TStmt::Assign {
            place: local(ctr_id, &ty),
            op: Some(BinaryOp::Add),
            value: one,
            span: range,
        });
        head.push(TStmt::Block(tbody));
        let loop_body = TBlock {
            stmts: head,
            span: body.span,
        };
        let mut stmts = vec![
            TStmt::Let {
                id: ctr_id,
                name: format!("{name}.next"),
                ty: ty.clone(),
                init: ts,
                span: range,
            },
            TStmt::Let {
                id: end_id,
                name: format!("{name}.end"),
                ty: ty.clone(),
                init: te,
                span: range,
            },
        ];
        let cond = if *inclusive {
            stmts.push(TStmt::Let {
                id: more_id,
                name: format!("{name}.more"),
                ty: Ty::Bool,
                init: compare(BinaryOp::Le),
                span: range,
            });
            TExpr {
                kind: TExprKind::Place(bool_place),
                ty: Ty::Bool,
                span: range,
            }
        } else {
            compare(BinaryOp::Lt)
        };
        stmts.push(TStmt::While {
            cond,
            body: loop_body,
        });
        TStmt::Block(TBlock {
            stmts,
            span: stmt.span,
        })
    }

    /// `for x in xs`, `for x in &xs`, `for x in &mut xs` (ADR 0186): rewritten
    /// to the loop people write by hand, with names a program cannot write,
    /// and checked as that:
    ///
    /// ```text
    /// {
    ///     let x.seq = &xs            // or `&mut xs`; `xs` itself if it is a
    ///                                // reference or a slice
    ///     for x.i in 0..len(x.seq) {
    ///         let x = x.seq[x.i]     // `&x.seq[x.i]`, `&mut x.seq[x.i]`
    ///         BODY
    ///     }
    /// }
    /// ```
    ///
    /// The sequence is borrowed for the whole loop, so the body cannot grow
    /// or replace it (E0402), and `len` is read once per step of a sequence
    /// that cannot change. A by-value loop copies each element, so it needs
    /// copyable elements.
    #[inline(never)]
    fn check_for_each(
        &mut self,
        name: &str,
        name_span: Span,
        seq: &Expr,
        body: &Block,
        span: Span,
    ) -> TStmt {
        let (mode, base) = match &seq.kind {
            ExprKind::Ref { mutable, place } => (Some(*mutable), &**place),
            _ => (None, seq),
        };
        // The base's type, from a trial check. Its findings are reported by
        // the rewritten loop's check, or, when there is no rewrite, here.
        let before = self.diags.len();
        let bt = self.check_expr(base, None).ty;
        let mut trial = self.diags.split_off(before);
        // `for i in range(n)` (Python): with no function `range`, the one
        // error says what to write.
        if let ExprKind::Call {
            module: None,
            name: callee,
            name_span: callee_span,
            ..
        } = &base.kind
        {
            if callee == "range" && mode.is_none() {
                for d in trial.iter_mut() {
                    if d.id == codes::UNDEFINED_NAME && d.primary == *callee_span {
                        *d = Diagnostic::error(
                            codes::UNDEFINED_NAME,
                            *callee_span,
                            "Cave has no `range`; count with a range: `for i in 0..n`",
                        );
                    }
                }
            }
        }
        let at = |kind: ExprKind| Expr {
            kind,
            span: seq.span,
        };
        let name_of = |n: String| at(ExprKind::Name(n));
        let seq_name = format!("{name}.seq");
        let idx_name = format!("{name}.i");
        let (inner, already_ref) = match &bt {
            Ty::Ref { inner, .. } => ((**inner).clone(), true),
            Ty::ByteSlice => (Ty::Seq(Box::new(Ty::U8)), true),
            t => (t.clone(), false),
        };
        let elem = match &inner {
            Ty::Seq(e) => Some((**e).clone()),
            Ty::Str => Some(Ty::U8),
            Ty::Array(e, _) => Some((**e).clone()),
            _ => None,
        };
        let Some(elem) = elem else {
            self.diags.restore(trial);
            if !self.has_error(&bt) {
                self.diags.push(
                    Diagnostic::error(
                        codes::TYPE_MISMATCH,
                        seq.span,
                        format!("a `for` loop visits a sequence, an array, a `str` or a byte slice, found `{bt}`"),
                    )
                    .with_note("to count, write a range: `for i in 0..n`"),
                );
            }
            return self.check_for_each_body_only(name, name_span, body, span);
        };
        // `for c in &s` over a `str` would borrow each byte, which E0315
        // forbids (ADR 0015). Without the `&` the loop reads each byte by
        // value and leaves `s` usable, so say that (journey 12, 2026-12).
        // Only for a base whose loop without `&` is certain to work: a name or
        // a field path (`for c in p.name`), or `*r`, where the loop is over
        // `r` itself (review AC). A call or a literal keeps the bind note.
        let fixed_base = if mode == Some(false) && inner == Ty::Str {
            match &base.kind {
                ExprKind::Deref(r) => place_path(r),
                _ => place_path(base),
            }
        } else {
            None
        };
        if let Some(fixed) = fixed_base {
            self.diags.restore(std::mem::take(&mut trial));
            let shown = match &base.kind {
                ExprKind::Deref(_) => format!("*{fixed}"),
                _ => fixed.clone(),
            };
            self.diags.push(
                Diagnostic::error(
                    codes::NOT_A_PLACE,
                    seq.span,
                    format!(
                        "`for {name} in &{shown}` would borrow each byte of a `str`, and a `str` \
                         byte cannot be borrowed (it would break the UTF-8 invariant)"
                    ),
                )
                .with_note(if matches!(base.kind, ExprKind::Deref(_)) {
                    format!(
                        "to read each byte as a `u8`, loop over the reference itself: \
                         `for {name} in {fixed}`"
                    )
                } else {
                    format!(
                        "to read each byte as a `u8`, drop the `&`: `for {name} in {fixed}` \
                         (this does not consume the `str`)"
                    )
                }),
            );
            return self.check_for_each_body_only(name, name_span, body, span);
        }
        if mode.is_none() && self.enums.is_move_only(&elem) {
            self.diags.restore(std::mem::take(&mut trial));
            self.diags.push(
                Diagnostic::error(
                    codes::NOT_A_PLACE,
                    seq.span,
                    format!(
                        "`for {name} in ...` copies each element, but `{elem}` owns data and \
                         cannot be copied"
                    ),
                )
                .with_note(format!(
                    "borrow each element instead: `for {name} in &...` (or `&mut ...` to change them)"
                )),
            );
            return self.check_for_each_body_only(name, name_span, body, span);
        }
        // `x.seq`: a borrow of the base, or the base itself when it already
        // is one (a `&mut` one is reborrowed, keeping the caller's binding).
        let mutable = mode == Some(true);
        let seq_init = if already_ref && matches!(bt, Ty::ByteSlice) {
            base.clone()
        } else if already_ref {
            at(ExprKind::Ref {
                mutable,
                place: Box::new(at(ExprKind::Deref(Box::new(base.clone())))),
            })
        } else {
            at(ExprKind::Ref {
                mutable,
                place: Box::new(base.clone()),
            })
        };
        let elem_read = at(ExprKind::Index {
            base: Box::new(name_of(seq_name.clone())),
            index: Box::new(name_of(idx_name.clone())),
        });
        let elem_init = match mode {
            None => elem_read,
            Some(m) => at(ExprKind::Ref {
                mutable: m,
                place: Box::new(elem_read),
            }),
        };
        let mut inner_stmts = vec![Stmt {
            kind: StmtKind::Let {
                name: name.to_string(),
                name_span,
                mutable: false,
                ty: None,
                init: elem_init,
            },
            span: name_span,
        }];
        inner_stmts.push(Stmt {
            kind: StmtKind::Block(body.clone()),
            span: body.span,
        });
        let len_call = match &inner {
            Ty::Array(_, n) => at(ExprKind::Int(*n as i128)),
            _ => at(ExprKind::Call {
                module: None,
                name: "len".to_string(),
                name_span: seq.span,
                type_args: Vec::new(),
                args: vec![name_of(seq_name.clone())],
            }),
        };
        let rewritten = Block {
            stmts: vec![
                Stmt {
                    kind: StmtKind::Let {
                        name: seq_name,
                        name_span: seq.span,
                        mutable: false,
                        ty: None,
                        init: seq_init,
                    },
                    span: seq.span,
                },
                Stmt {
                    kind: StmtKind::For {
                        name: idx_name,
                        name_span: seq.span,
                        start: at(ExprKind::Int(0)),
                        end: Some(Box::new(len_call)),
                        body: Block {
                            stmts: inner_stmts,
                            span: body.span,
                        },
                        each: false,
                        inclusive: false,
                    },
                    span,
                },
            ],
            span,
        };
        self.for_vars.push(name_span);
        self.each_vars.push(name_span);
        TStmt::Block(self.check_block(&rewritten))
    }

    /// E0410 on `*e` where `e` is not a reference, with its notes. Out of
    /// line: `check_place` is on the recursive path of nested places.
    #[inline(never)]
    fn deref_non_ref(&mut self, other: &Ty, inner: &Expr, span: Span) {
        let d = Diagnostic::error(
            codes::DEREF_NON_REF,
            inner.span,
            format!("cannot dereference non-reference type `{other}`"),
        );
        let mut d = self.each_var_deref_note(d, inner);
        // `x ** 2` (Python's power) is `x * (*2)`; true of `x * *2` too
        // (review of 6bef177).
        if self.mul_rhs_derefs.contains(&span) {
            d = d.with_note(
                "this `*` dereferences the right operand of a `*`: `a ** b` and `a * *b` \
                 both multiply by `*b`. Cave has no power operator; multiply (`x * x`), or \
                 multiply in a loop",
            );
        }
        self.diags.push(d);
    }

    /// Notes for an undefined name that is another language's value: `null`
    /// and its spellings, and Python's `True`/`False` (an undefined name here,
    /// so no binding or variant of that name exists). Out of line, as
    /// `deref_non_ref`.
    #[inline(never)]
    fn foreign_value_notes(&self, name: &str, own_variant: bool, d: &mut Diagnostic) {
        if matches!(name, "null" | "nil" | "NULL" | "nullptr" | "undefined") {
            d.notes.push(format!(
                "Cave has no `{name}`: a value that may be absent has type `std::Option<T>`, \
                 and its empty value is `Option::None` (after `use std::Option`)"
            ));
        }
        let lower = match name {
            // A type of that name (struct, enum, generic parameter): a value of
            // it may have been meant (review of ea6b03d). Item names are
            // module-qualified (`main::True`).
            _ if own_variant
                || self.type_subst.contains_key(name)
                || self
                    .structs
                    .iter()
                    .map(|d| d.name.as_str())
                    .chain(self.enums.iter().map(|e| e.name.as_str()))
                    .chain(self.generic_structs.keys().map(String::as_str))
                    .chain(self.generic_enums.keys().map(String::as_str))
                    .any(|n| n.rsplit("::").next() == Some(name)) =>
            {
                return
            }
            "True" | "TRUE" => "true",
            "False" | "FALSE" => "false",
            _ => return,
        };
        d.notes.push(format!(
            "Cave's `bool` values are `true` and `false`: write `{lower}`"
        ));
    }

    /// `*x` where `x` is the element of a by-value `for x in xs` (ADR 0186):
    /// `x` already is the element, so the note says to drop the `*`; a `&` or
    /// `&mut` loop makes `x` a reference, which never reaches this error. It
    /// does not suggest `&mut xs`: that fails for a `str` (E0315) and for a
    /// shared slice (review of 9eb6702).
    #[inline(never)]
    fn each_var_deref_note(&self, d: Diagnostic, inner: &Expr) -> Diagnostic {
        let ExprKind::Name(n) = &inner.kind else {
            return d;
        };
        match self.lookup(n) {
            Some(b) if self.each_vars.contains(&b.name_span) => d.with_note(format!(
                "a `for` loop over a sequence without `&` gives each element by value, \
                 so `{n}` already is the element: write `{n}`"
            )),
            _ => d,
        }
    }

    /// After a header error: check the body with the loop variable declared
    /// as an error, so its uses add nothing.
    fn check_for_each_body_only(
        &mut self,
        name: &str,
        name_span: Span,
        body: &Block,
        span: Span,
    ) -> TStmt {
        self.push_scope();
        self.loop_depth += 1;
        let _ = self.declare(name, Ty::Error, false, name_span);
        let _ = self.check_block(body);
        self.loop_depth -= 1;
        self.pop_scope();
        TStmt::Block(TBlock {
            stmts: Vec::new(),
            span,
        })
    }

    /// `break` / `continue` (ADR 0171): `E0324` outside a `while` body.
    #[inline(never)]
    fn check_loop_exit(&mut self, stmt: &Stmt) -> TStmt {
        let is_break = matches!(stmt.kind, StmtKind::Break);
        if self.loop_depth == 0 {
            let word = if is_break { "break" } else { "continue" };
            self.diags.push(
                Diagnostic::error(
                    codes::LOOP_CONTROL_OUTSIDE_LOOP,
                    stmt.span,
                    format!("`{word}` outside a loop"),
                )
                .with_note(format!(
                    "`{word}` must be inside the body of a `while` loop; it applies to the innermost one"
                )),
            );
        }
        if is_break {
            TStmt::Break(stmt.span)
        } else {
            TStmt::Continue(stmt.span)
        }
    }

    // The larger statement forms are checked out of line (`#[inline(never)]`):
    // this function recurses once per nested block, and in unoptimized builds
    // every arm's locals occupy its frame.
    fn check_stmt(&mut self, stmt: &Stmt) -> TStmt {
        match &stmt.kind {
            StmtKind::Let { .. } => self.check_let_stmt(stmt),

            StmtKind::Assign { target, op, value } => {
                self.check_assign(target, *op, value, stmt.span)
            }

            StmtKind::Return { .. } => self.check_return_stmt(stmt),

            StmtKind::Break | StmtKind::Continue => self.check_loop_exit(stmt),

            StmtKind::If {
                cond,
                then_block,
                else_block,
            } => {
                let tcond = self.check_cond(cond);
                let tthen = self.check_block(then_block);
                let telse = else_block.as_ref().map(|b| self.check_block(b));
                TStmt::If {
                    cond: tcond,
                    then_block: tthen,
                    else_block: telse,
                }
            }

            StmtKind::While { cond, body } => {
                let tcond = self.check_cond(cond);
                self.loop_depth += 1;
                let tbody = self.check_block(body);
                self.loop_depth -= 1;
                TStmt::While {
                    cond: tcond,
                    body: tbody,
                }
            }

            StmtKind::Match {
                subject,
                arms,
                span,
            } => self.check_match(subject, arms, *span),

            StmtKind::For { .. } => self.check_for(stmt),

            StmtKind::Expr(..) => self.check_expr_stmt(stmt),

            StmtKind::Block(b) => TStmt::Block(self.check_block(b)),
        }
    }

    #[inline(never)]
    fn check_let_stmt(&mut self, stmt: &Stmt) -> TStmt {
        let StmtKind::Let {
            name,
            name_span,
            mutable,
            ty,
            init,
        } = &stmt.kind
        else {
            unreachable!("check_let_stmt called on another statement")
        };
        let annot = ty.as_ref().map(|t| self.resolve_type(t, TyCtx::Value));
        // `let` initializers are an allowed borrow position.
        let init_t = self.check_borrowable(init, annot.clone(), BorrowPosition::Binding);
        let binding_ty = match annot {
            Some(want) => {
                self.expect_ty(
                    &init_t,
                    &want,
                    init.span,
                    codes::TYPE_MISMATCH,
                    "this binding",
                );
                want
            }
            None => match &init_t.ty {
                Ty::Unit => {
                    self.diags.push(Diagnostic::error(
                        codes::UNIT_AS_VALUE,
                        init.span,
                        "cannot bind a unit value; this expression produces no value",
                    ));
                    Ty::Error
                }
                other => other.clone(),
            },
        };
        // Reseatable (`var`) references are not supported in M2.3.
        if *mutable && binding_ty.is_ref() {
            self.diags.push(Diagnostic::error(
                codes::VAR_REFERENCE,
                *name_span,
                "reference bindings must be `let`; `var` references are not supported",
            ));
        }
        let id = self.declare(name, binding_ty.clone(), *mutable, *name_span);
        if ty.is_none() {
            self.scopes
                .last_mut()
                .unwrap()
                .get_mut(name)
                .unwrap()
                .inferred_init = Some((init.span, is_literal_arith(init)));
        }
        // A reference binding cannot become `var` (E0413), so it gets no
        // `let` keyword edit.
        if !mutable && !binding_ty.is_ref() {
            self.scopes
                .last_mut()
                .unwrap()
                .get_mut(name)
                .unwrap()
                .let_keyword = Some(Span::new(stmt.span.start, stmt.span.start + 3));
        }
        TStmt::Let {
            id,
            name: name.clone(),
            ty: binding_ty,
            init: init_t,
            span: stmt.span,
        }
    }

    #[inline(never)]
    fn check_return_stmt(&mut self, stmt: &Stmt) -> TStmt {
        let StmtKind::Return { value } = &stmt.kind else {
            unreachable!("check_return_stmt called on another statement")
        };
        let ret = self.cur_ret.clone();
        match value {
            Some(v) => {
                // `-> Vec<u8>` already failed (E0311): `return seq_new()` then
                // takes the failed type as its hint, so it adds no E0508.
                let failed_seq_new = ret == Ty::Error
                    && matches!(&v.kind, ExprKind::Call { module: None, name, .. } if name == "seq_new");
                let hint = if ret.is_int()
                    || ret == Ty::Bool
                    || ret.is_aggregate()
                    || ret.is_seq()
                    || failed_seq_new
                {
                    Some(ret.clone())
                } else {
                    None
                };
                // Returning a move-only value moves it to the caller.
                let saved_operand = self.return_operand.replace(v.span);
                let tv = self.check_expr(v, hint);
                self.return_operand = saved_operand;
                let tv = self.as_value(tv);
                // A parser recovery (`ExprKind::Error`) was already reported.
                if ret == Ty::Unit && !matches!(v.kind, ExprKind::Error) {
                    self.diags.push(Diagnostic::error(
                        codes::RETURN_MISMATCH,
                        v.span,
                        "this function has no return type, so `return` cannot take a value",
                    ));
                } else if !self.inferred_int_mismatch(
                    v,
                    &tv.ty,
                    &ret,
                    v.span,
                    codes::RETURN_MISMATCH,
                    "the return value",
                ) {
                    self.expect_ty(
                        &tv,
                        &ret,
                        v.span,
                        codes::RETURN_MISMATCH,
                        "the return value",
                    );
                }
                TStmt::Return(Some(tv))
            }
            None => {
                if ret != Ty::Unit {
                    self.diags.push(Diagnostic::error(
                        codes::RETURN_MISMATCH,
                        stmt.span,
                        format!("this function must return a value of type `{ret}`"),
                    ));
                }
                TStmt::Return(None)
            }
        }
    }

    #[inline(never)]
    fn check_expr_stmt(&mut self, stmt: &Stmt) -> TStmt {
        let StmtKind::Expr(e) = &stmt.kind else {
            unreachable!("check_expr_stmt called on another statement")
        };
        let te = self.check_expr(e, None);
        // ADR 0225: a value computed without any call and then dropped is
        // almost always a mistake, often `n` meant as Rust's implicit return.
        if is_pure_value(e) && !matches!(te.ty, Ty::Error) {
            let mut d = Diagnostic::warning(
                codes::VALUE_UNUSED,
                e.span,
                "the value of this expression is not used",
            )
            .only_without_errors();
            // A note only where it fits: the return hint when the value has
            // the function's return type, the assignment hint for `==`.
            if matches!(
                &e.kind,
                ExprKind::Binary {
                    op: BinaryOp::Eq,
                    ..
                }
            ) {
                d = d.with_note("`==` compares; to assign, write `=`");
            } else if let ExprKind::Unary {
                op: UnaryOp::Neg, ..
            } = &leftmost_operand(e).kind
            {
                // `- b` and `- b + c` (which parses as `(-b) + c`): the line
                // starts with `-` either way (review BU).
                d = d.with_note(
                    "if this line continues the one before, the line break ended that \
                     statement: an expression continues only when the line ends with the \
                     operator, so move `-` to the end of the previous line",
                );
            } else if te.ty == self.cur_ret
                && te.ty != Ty::Unit
                && self.loop_depth == 0
                && matches!(
                    &e.kind,
                    ExprKind::Name(_)
                        | ExprKind::Field { .. }
                        | ExprKind::Index { .. }
                        | ExprKind::Int(_)
                        | ExprKind::Float(_)
                        | ExprKind::Bool(_)
                )
            {
                // Not for an operator: `- b` on its own line is more often
                // the second half of a broken `a\n - b` (review BT). Not in
                // a loop, where `return` would end the loop.
                d = d.with_note(
                    "Cave has no implicit return: a block does not yield its last expression; \
                     to return this value, write `return` before it",
                );
            }
            self.diags.push(d);
        }
        // An owning value produced and immediately discarded would leak
        // (temporaries are not yet drop-elaborated); require it be bound.
        if self.enums.is_move_only(&te.ty) {
            self.diags.push(Diagnostic::error(
                codes::OWNING_VALUE_DISCARDED,
                e.span,
                format!(
                    "the owning value of type `{}` produced here is discarded; \
                     bind it to a `let`/`var` so its destructor runs",
                    te.ty
                ),
            ));
        } else if let Ty::Enum(n) = &te.ty {
            // ADR 0190: an ignored error is a silent failure. `let _ = e`
            // says it is deliberate.
            if self.enum_base.get(n).map(String::as_str) == Some(STD_RESULT) {
                self.diags.push(
                    Diagnostic::warning(
                        codes::RESULT_DISCARDED,
                        e.span,
                        format!("this `{}` is discarded, so its error is ignored", te.ty),
                    )
                    .with_note(
                        "handle it with `match` or `?`; to ignore it on purpose, write `let _ = ...`",
                    ),
                );
            }
        }
        TStmt::Expr(te)
    }

    fn check_cond(&mut self, cond: &Expr) -> TExpr {
        let t = self.check_expr(cond, None);
        self.expect_ty(
            &t,
            &Ty::Bool,
            cond.span,
            codes::COND_NOT_BOOL,
            "this condition",
        );
        t
    }

    /// `s[i].a.b = v` on a sequence element (ADR 0219): a bounds-checked
    /// store of one copyable field. The index is already checked; the value
    /// is checked after it, matching the evaluation order (index, value,
    /// bounds check, store).
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn check_elem_field_assign(
        &mut self,
        target: &Expr,
        op: AssignOp,
        value: &Expr,
        stmt_span: Span,
        info: PlaceInfo,
        index: Box<TExpr>,
        fields: Vec<u32>,
        ty: Ty,
        last: &str,
    ) -> TStmt {
        if self.enums.is_move_only(&ty) {
            self.owning_elem_field(target.span, last, &ty);
            let _ = self.check_expr(value, Some(ty.clone()));
            return TStmt::Expr(self.err_expr(target.span));
        }
        if op != AssignOp::Assign {
            self.diags.push(Diagnostic::error(
                codes::BAD_OPERAND,
                target.span,
                format!(
                    "compound assignment to a field of a sequence element is not supported; \
                     use `s[i].{last} = s[i].{last} <op> v`"
                ),
            ));
        }
        if !info.mutable {
            let msg = if let Some((shared, excl)) = through_shared_ref(&info.place) {
                format!(
                    "cannot write to an element through a shared reference `{shared}`; a `{excl}` reference is required"
                )
            } else if self.param_decls.contains(&info.root_decl) {
                PARAM_SEQ_MESSAGE.replace("{head}", "cannot write to an element of a parameter")
            } else {
                "cannot write to an element of an immutable sequence (declare it `var`)".to_string()
            };
            self.diags
                .push(Diagnostic::error(codes::ASSIGN_TO_LET, target.span, msg));
        }
        let tv = self.check_expr(value, Some(ty.clone()));
        self.expect_ty(
            &tv,
            &ty,
            value.span,
            codes::TYPE_MISMATCH,
            "the assigned field",
        );
        let tv = self.as_value(tv);
        TStmt::Expr(TExpr {
            kind: TExprKind::SeqSet {
                seq: info.place,
                index,
                fields: field_path(fields),
                value: Box::new(tv),
            },
            ty: Ty::Unit,
            span: stmt_span,
        })
    }

    fn check_assign(
        &mut self,
        target: &Expr,
        op: AssignOp,
        value: &Expr,
        stmt_span: Span,
    ) -> TStmt {
        // `s[i].a.b = v` (ADR 0219): a field of a sequence element. Over a
        // fixed array it is an ordinary place, assigned below.
        let mut resolved: Option<Option<PlaceInfo>> = None;
        if elem_field_chain(target).is_some() {
            match self.resolve_elem_field(target) {
                ElemField::Seq {
                    info,
                    index,
                    fields,
                    ty,
                    last,
                } => {
                    return self.check_elem_field_assign(
                        target, op, value, stmt_span, info, index, fields, ty, &last,
                    );
                }
                ElemField::Place(info) => resolved = Some(Some(info)),
                ElemField::Failed => resolved = Some(None),
            }
        }
        // `seq[i] = v` is a bounds-checked sequence element write (not a place).
        if let ExprKind::Index { base, index } = &target.kind {
            // A base that is not a place reports once here; checking the
            // whole target below would report it again (review of 791c64f).
            let before = self.diags.len();
            let placed = self.check_place(base);
            if placed.is_none() && self.diags.len() > before {
                let _ = self.check_expr(index, None);
                let _ = self.check_expr(value, None);
                return TStmt::Expr(self.err_expr(target.span));
            }
            if let Some(binfo) = placed {
                let binfo = self.auto_deref(binfo, base.span);
                if let Ty::Seq(elem) = binfo.place.ty.clone() {
                    // Replacing an **owning** element (ADR 0042) drops the old
                    // element and moves the new one in (drop-and-replace, like
                    // ADR 0011's owning assignment). Every slot stays initialized,
                    // so — unlike an indexed *move* out — there is no hole. The old
                    // element is dropped only once the replacement is ready to
                    // store (evaluation order below: index, then RHS, then store).
                    if op != AssignOp::Assign {
                        self.diags.push(Diagnostic::error(
                            codes::BAD_OPERAND,
                            target.span,
                            "compound assignment to a sequence element is not supported; use `s[i] = s[i] <op> v`",
                        ));
                    }
                    if !binfo.mutable {
                        let msg = if let Some((shared, excl)) = through_shared_ref(&binfo.place) {
                            // ADR 0136: a parameter cannot be declared `var`.
                            format!("cannot write to an element through a shared reference `{shared}`; a `{excl}` reference is required")
                        } else {
                            self.immutable_seq_message("write to an element of", base)
                        };
                        self.diags
                            .push(Diagnostic::error(codes::ASSIGN_TO_LET, target.span, msg));
                    }
                    let tindex = self.check_expr(index, None);
                    if !tindex.ty.is_int() && tindex.ty != Ty::Error {
                        self.diags.push(Diagnostic::error(
                            codes::INDEX_NOT_INT,
                            index.span,
                            format!("index must be an integer, found `{}`", tindex.ty),
                        ));
                    }
                    let tv = self.check_expr(value, Some((*elem).clone()));
                    self.expect_ty(
                        &tv,
                        &elem,
                        value.span,
                        codes::TYPE_MISMATCH,
                        "the assigned element",
                    );
                    // An owning RHS is MOVED into the slot (reuse is `E0500`); a
                    // copyable RHS is copied (`as_value` is a no-op there).
                    let tv = self.as_value(tv);
                    return TStmt::Expr(TExpr {
                        kind: TExprKind::SeqSet {
                            seq: binfo.place,
                            index: Box::new(tindex),
                            fields: None,
                            value: Box::new(tv),
                        },
                        ty: Ty::Unit,
                        span: stmt_span,
                    });
                }
            }
        }
        let placed = match resolved {
            Some(placed) => placed,
            None => self.check_place(target),
        };
        let Some(info) = placed else {
            let _ = self.check_expr(value, None);
            return TStmt::Expr(self.err_expr(target.span));
        };
        if !info.mutable {
            if matches!(info.place.root, TPlaceRoot::Deref(_)) {
                // Writing through a shared `&T` reference.
                self.diags.push(Diagnostic::error(
                    codes::MUTATE_SHARED_REF,
                    target.span,
                    "cannot assign through a shared reference `&_`; a `&mut` reference is required",
                ));
            } else if self.for_vars.contains(&info.root_decl) {
                self.diags.push(
                    Diagnostic::error(
                        codes::ASSIGN_TO_LET,
                        target.span,
                        format!(
                            "cannot assign to `{}`: a `for` loop variable is immutable",
                            info.root_name
                        ),
                    )
                    .with_label(info.root_decl, "the loop variable")
                    .with_note(if self.each_vars.contains(&info.root_decl) {
                        "it is a copy of the element; to change the elements, loop over \
                         `&mut xs` and assign through the reference (`*x = v`, `x.f = v`)"
                    } else {
                        "the loop sets it at each step; to change a value, copy it first \
                         (`var j = i`), or use a `while` loop with a `var` counter"
                    }),
                );
            } else if self.pattern_decls.contains(&info.root_decl) {
                self.diags.push(
                    Diagnostic::error(
                        codes::ASSIGN_TO_LET,
                        target.span,
                        format!(
                            "cannot assign to `{}`: a match binding is immutable",
                            info.root_name
                        ),
                    )
                    .with_label(info.root_decl, "bound by this pattern")
                    .with_note(format!(
                        "copy it into a `var` local to change it (`var {n}2 = {n}`)",
                        n = info.root_name
                    )),
                );
            } else if self.param_decls.contains(&info.root_decl) {
                self.diags.push(
                    Diagnostic::error(
                        codes::ASSIGN_TO_LET,
                        target.span,
                        format!(
                            "cannot assign to `{}`: a parameter is immutable",
                            info.root_name
                        ),
                    )
                    .with_label(info.root_decl, "the parameter")
                    .with_note(
                        if matches!(info.place.ty, Ty::Ref { mutable: true, .. })
                            && info.place.proj.is_empty()
                        {
                            // `r = &mut z` on `r: &mut i32` (review of 529791d):
                            // a reference cannot be copied into a `var`.
                            format!(
                                "a reference parameter cannot be rebound; to change what it \
                                 refers to, assign through it: `*{} = v`",
                                info.root_name
                            )
                        } else if matches!(info.place.ty, Ty::Ref { .. })
                            && info.place.proj.is_empty()
                        {
                            "a reference parameter cannot be rebound".to_string()
                        } else {
                            format!(
                                "copy it into a local to change it (`var {n}2 = {n}`); to \
                                 change the caller's value, take a `&mut` parameter and assign \
                                 through it",
                                n = info.root_name
                            )
                        },
                    ),
                );
            } else {
                let mut diagnostic = Diagnostic::error(
                    codes::ASSIGN_TO_LET,
                    target.span,
                    format!(
                        "cannot assign to `{}`: it is an immutable `let` binding",
                        info.root_name
                    ),
                )
                .with_label(info.root_decl, "declared immutable here")
                .with_note("declare it with `var` instead of `let` to allow assignment");
                if let Some(span) = info.let_keyword {
                    diagnostic = diagnostic.with_fix(cave_diagnostics::Fix {
                        rationale: "declare the local binding with `var` to allow assignment"
                            .into(),
                        edits: vec![cave_diagnostics::Edit {
                            span,
                            replacement: "var".into(),
                        }],
                    });
                }
                self.diags.push(diagnostic);
            }
        }
        let place = info.place;
        let target_ty = place.ty.clone();

        if op == AssignOp::Assign {
            let tv = self.check_expr(value, Some(target_ty.clone()));
            if !self.inferred_int_mismatch(
                target,
                &target_ty,
                &tv.ty,
                value.span,
                codes::TYPE_MISMATCH,
                "the assigned value",
            ) {
                self.expect_ty(
                    &tv,
                    &target_ty,
                    value.span,
                    codes::TYPE_MISMATCH,
                    "the assigned value",
                );
            }
            // A move-only right-hand side is *moved* into the destination (like a
            // `let` initializer or a `return`), so the source is marked moved and
            // never copied — otherwise both would own the same resource and both
            // be dropped (ADR 0011). The old destination is dropped before the
            // store by drop elaboration.
            let tv = self.as_value(tv);
            TStmt::Assign {
                place,
                op: None,
                value: tv,
                span: stmt_span,
            }
        } else {
            // `f64` places take `+= -= *= /=` (ADR 0195), like the binary
            // operators; `%=` and the bitwise forms stay integer-only.
            let float_ok = target_ty.is_float()
                && matches!(
                    op,
                    AssignOp::Add | AssignOp::Sub | AssignOp::Mul | AssignOp::Div
                );
            let numeric = target_ty.is_int() || float_ok;
            if target_ty.is_float() && !float_ok {
                self.diags.push(Diagnostic::error(
                    codes::BAD_OPERAND,
                    target.span,
                    format!(
                        "`{}=` is not defined for `f64`: it takes `+=`, `-=`, `*=` and `/=`",
                        compound_binop(op).symbol()
                    ),
                ));
            } else if !numeric && target_ty != Ty::Error {
                let mut d = Diagnostic::error(
                    codes::BAD_OPERAND,
                    target.span,
                    format!("compound assignment requires an integer or `f64` place, found `{target_ty}`"),
                );
                if op == AssignOp::Add && is_text(&target_ty) {
                    d = d.with_note(TEXT_CONCAT_NOTE);
                }
                self.diags.push(d);
            }
            let hint = if numeric {
                Some(target_ty.clone())
            } else {
                None
            };
            let tv = self.check_expr(value, hint);
            if numeric {
                self.expect_ty(
                    &tv,
                    &target_ty,
                    value.span,
                    codes::TYPE_MISMATCH,
                    "the right-hand side",
                );
            }
            TStmt::Assign {
                place,
                op: Some(compound_binop(op)),
                value: tv,
                span: stmt_span,
            }
        }
    }

    // ----- places --------------------------------------------------------

    /// If `info` names a reference-typed place, implicitly dereference it once
    /// so that `r.field` and `r[i]` mean `(*r).field` and `(*r)[i]`. (At most
    /// one level: there are no references to references.)
    fn auto_deref(&self, info: PlaceInfo, span: Span) -> PlaceInfo {
        if let Ty::Ref { mutable, inner } = info.place.ty.clone() {
            let ref_read = TExpr {
                kind: TExprKind::Place(info.place),
                ty: Ty::Ref {
                    mutable,
                    inner: inner.clone(),
                },
                span,
            };
            PlaceInfo {
                place: TPlace {
                    root: TPlaceRoot::Deref(Box::new(ref_read)),
                    proj: Vec::new(),
                    ty: (*inner).clone(),
                },
                // Mutability through the dereference follows the reference kind.
                mutable,
                root_decl: info.root_decl,
                root_name: info.root_name,
                let_keyword: info.let_keyword,
            }
        } else {
            info
        }
    }

    /// Resolve an lvalue expression into a [`TPlace`]. Emits a diagnostic and
    /// returns `None` if the expression is not a place.
    /// Resolve `base[index].a.b` (ADR 0219), checking `base` once. When it is
    /// a sequence, the fields are looked up through the element type and the
    /// index is checked, for a `SeqGet`/`SeqSet` with a field path; otherwise
    /// the place is projected exactly as `check_place` would.
    // Out of line: keeps `check_expr`'s recursive frame small (the 8 MiB
    // nesting test).
    #[inline(never)]
    fn resolve_elem_field(&mut self, expr: &Expr) -> ElemField {
        let Some((base, index, index_span, chain)) = elem_field_chain(expr) else {
            return match self.check_place(expr) {
                Some(info) => ElemField::Place(info),
                None => ElemField::Failed,
            };
        };
        let Some(info) = self.check_place(base) else {
            return ElemField::Failed;
        };
        let info = self.auto_deref(info, base.span);
        if let Ty::Seq(elem) = info.place.ty.clone() {
            let mut ty = (*elem).clone();
            let mut fields = Vec::new();
            for (name, field_span, _) in &chain {
                let next = match &ty {
                    Ty::Struct(sname) => match self.structs.get(sname) {
                        Some(def) => match def.field(name) {
                            Some((i, fty)) => {
                                fields.push(i);
                                fty.clone()
                            }
                            None => {
                                self.diags.push(Diagnostic::error(
                                    codes::NO_SUCH_FIELD,
                                    *field_span,
                                    format!(
                                        "struct `{}` has no field `{name}`",
                                        display_name(sname)
                                    ),
                                ));
                                let _ = self.check_expr(index, None);
                                return ElemField::Failed;
                            }
                        },
                        None => return ElemField::Failed,
                    },
                    Ty::Error => return ElemField::Failed,
                    other => {
                        self.diags.push(Diagnostic::error(
                            codes::FIELD_ON_NON_STRUCT,
                            *field_span,
                            format!("cannot access field `{name}` of non-struct type `{other}`"),
                        ));
                        let _ = self.check_expr(index, None);
                        return ElemField::Failed;
                    }
                };
                ty = next;
            }
            let tindex = self.check_expr(index, None);
            if !tindex.ty.is_int() && tindex.ty != Ty::Error {
                self.diags.push(Diagnostic::error(
                    codes::INDEX_NOT_INT,
                    index.span,
                    format!("index must be an integer, found `{}`", tindex.ty),
                ));
            }
            let last = chain.iter().map(|c| c.0).collect::<Vec<_>>().join(".");
            return ElemField::Seq {
                info,
                index: Box::new(tindex),
                fields,
                ty,
                last,
            };
        }
        let Some(mut cur) = self.project_index(info, base.span, index, index_span) else {
            return ElemField::Failed;
        };
        for (name, field_span, from_span) in &chain {
            match self.project_field(cur, *from_span, name, *field_span) {
                Some(next) => cur = next,
                None => return ElemField::Failed,
            }
        }
        ElemField::Place(cur)
    }

    /// E0315 for reading or assigning an owning field of a sequence element
    /// in place (ADR 0219 allows only copyable fields).
    // Out of line: keeps `check_expr`'s recursive frame small (the 8 MiB
    // nesting test).
    #[inline(never)]
    fn owning_elem_field(&mut self, span: Span, last: &str, ty: &Ty) {
        self.diags.push(
            Diagnostic::error(
                codes::NOT_A_PLACE,
                span,
                format!(
                    "`{last}` is an owning field (`{ty}`), so it cannot be read or \
                     assigned in place in a sequence element"
                ),
            )
            .with_note(format!(
                "borrow the element first: `let r = &s[i]` then `r.{last}`, or \
                 `let w = &mut s[i]` then `w.{last} = v`; copyable fields (numbers, \
                 `bool`, and structs of them) can be used in place"
            )),
        );
    }

    /// A field chain directly over an index, `base[i].a.b`, as a value. Over a
    /// sequence it is a bounds-checked copy of a copyable field (ADR 0219);
    /// over a fixed array, the ordinary place.
    // Out of line: keeps `check_expr`'s recursive frame small (the 8 MiB
    // nesting test).
    #[inline(never)]
    fn check_field_expr(&mut self, expr: &Expr) -> TExpr {
        match self.resolve_elem_field(expr) {
            ElemField::Seq {
                info,
                index,
                fields,
                ty,
                last,
            } => {
                if self.enums.is_move_only(&ty) {
                    self.owning_elem_field(expr.span, &last, &ty);
                    return self.err_expr(expr.span);
                }
                TExpr {
                    kind: TExprKind::SeqGet {
                        seq: info.place,
                        index,
                        fields: field_path(fields),
                    },
                    ty,
                    span: expr.span,
                }
            }
            ElemField::Place(info) => {
                let ty = info.place.ty.clone();
                TExpr {
                    kind: TExprKind::Place(info.place),
                    ty,
                    span: expr.span,
                }
            }
            ElemField::Failed => self.err_expr(expr.span),
        }
    }

    /// Project a field out of an already-checked place `info` (whose
    /// expression is at `base_span`): `base.field`.
    // Out of line: keeps `check_expr`'s recursive frame small (the 8 MiB
    // nesting test).
    #[inline(never)]
    fn project_field(
        &mut self,
        info: PlaceInfo,
        base_span: Span,
        field: &str,
        field_span: Span,
    ) -> Option<PlaceInfo> {
        let mut info = self.auto_deref(info, base_span);
        match &info.place.ty {
            Ty::Struct(sname) => {
                if let Some(def) = self.structs.get(sname) {
                    if let Some((idx, fty)) = def.field(field) {
                        info.place.proj.push(TProj::Field(idx));
                        info.place.ty = fty.clone();
                        Some(info)
                    } else {
                        self.diags.push(Diagnostic::error(
                            codes::NO_SUCH_FIELD,
                            field_span,
                            format!("struct `{}` has no field `{field}`", display_name(sname)),
                        ));
                        None
                    }
                } else {
                    None
                }
            }
            Ty::Error => None,
            other => {
                let d = Diagnostic::error(
                    codes::FIELD_ON_NON_STRUCT,
                    field_span,
                    format!("cannot access field `{field}` of non-struct type `{other}`"),
                );
                self.diags.push(length_property_note(d, field, other));
                None
            }
        }
    }

    /// Index an already-checked place `info` (whose expression is at
    /// `base_span`): `base[index]`, spanning `span`.
    // Out of line: keeps `check_expr`'s recursive frame small (the 8 MiB
    // nesting test).
    #[inline(never)]
    fn project_index(
        &mut self,
        info: PlaceInfo,
        base_span: Span,
        index: &Expr,
        span: Span,
    ) -> Option<PlaceInfo> {
        let mut info = self.auto_deref(info, base_span);
        let (elem, len) = match &info.place.ty {
            Ty::Array(elem, len) => ((**elem).clone(), *len),
            Ty::Seq(elem) => {
                // The element itself can be borrowed (`&s[i]`, ADR 0039,
                // handled before this place check), and a copyable field
                // can be read or assigned (`s[i].f`, ADR 0219, handled by
                // `resolve_elem_field` before this place check). Borrowing
                // into it (`&s[i].f`), indexing inside it (`s[i][j]`,
                // `s[i].a[j]`) and `len(s[i])` for an owning element are
                // not allowed in this version. For an owning element
                // `s[i]` cannot be read either (ADR 0039), so do not
                // suggest it (A2 evaluation).
                let msg = if self.enums.is_move_only(elem) {
                    "an owning sequence element cannot be projected or used in place; \
                     bind a borrow of the owning element first (`let r = &s[i]`), or \
                     write it with `s[i] = v`; a copyable field can be read or assigned \
                     directly (`s[i].f`, `s[i].f = v`)"
                } else {
                    "borrowing into a sequence element or indexing inside it in place is not \
                     supported (`&s[i].f`, `s[i][j]`, `s[i].a[j]`); borrow it first with \
                     `let r = &s[i]`, or use `s[i]` to read or `s[i] = v` to write the \
                     whole element; a copyable field can be read or assigned directly \
                     (`s[i].f`, `s[i].f = v`)"
                };
                let mut d = Diagnostic::error(codes::NOT_A_PLACE, span, msg);
                // `rows[i].field`: reading an owning element by value
                // would be an indexed move, so name the element
                // reference (ADR 0039) for struct elements (A2
                // evaluation, 2026-12).
                if matches!(**elem, Ty::Struct(_)) {
                    d = d.with_note(
                        "to borrow a field of a struct element or index inside it, borrow \
                         the element first: `let r = &s[i]` then `&r.field`, or \
                         `let w = &mut s[i]` then `w.field[j] = v`",
                    );
                }
                self.diags.push(d);
                return None;
            }
            Ty::Str => {
                // A `str` byte is read-only through indexing: writing it
                // could break the UTF-8 invariant (ADR 0015).
                self.diags.push(Diagnostic::error(
                    codes::NOT_A_PLACE,
                    span,
                    "a `str` byte cannot be borrowed or assigned (it would break the UTF-8 invariant); read it with `s[i]`, or convert via `to_bytes`",
                ));
                return None;
            }
            Ty::Error => return None,
            other => {
                self.diags.push(Diagnostic::error(
                    codes::NOT_INDEXABLE,
                    span,
                    format!("cannot index non-array type `{other}`"),
                ));
                return None;
            }
        };
        let tindex = self.check_expr(index, None);
        if !tindex.ty.is_int() && tindex.ty != Ty::Error {
            self.diags.push(Diagnostic::error(
                codes::INDEX_NOT_INT,
                index.span,
                format!("array index must be an integer, found `{}`", tindex.ty),
            ));
        }
        let array_ty = info.place.ty.clone();
        self.always_out_of_bounds(index, len, &array_ty);
        info.place.proj.push(TProj::Index {
            index: Box::new(tindex),
            len,
        });
        info.place.ty = elem;
        Some(info)
    }

    /// Whether E0208 was already reported here: a generic function's body
    /// is checked once per type argument (review of 4efaa03).
    fn warned_at(&self, span: Span) -> bool {
        self.trap_warnings.iter().any(|d| d.primary == span)
    }

    /// E0208 (ADR 0243): a literal index outside a fixed array's bounds
    /// always traps. A warning: the code may never run.
    #[inline(never)]
    fn always_out_of_bounds(&mut self, index: &Expr, len: u32, array: &Ty) {
        let Some(v) = literal_int(index) else {
            return;
        };
        // In bounds; or outside `i32`, already E0302 (review of 4efaa03).
        if (v >= 0 && (v as u128) < u128::from(len)) || i32::try_from(v).is_err() {
            return;
        }
        if self.warned_at(index.span) {
            return;
        }
        self.trap_warnings.push(
            Diagnostic::warning(
                codes::ALWAYS_TRAPS,
                index.span,
                format!(
                    "index `{v}` is always out of bounds for `{array}`: it traps if this code runs"
                ),
            )
            .with_note(if len == 0 {
                "the array has no elements".to_string()
            } else {
                format!("the valid indices are 0 to {}", len - 1)
            }),
        );
    }

    /// E0208 (ADR 0243): an integer division or remainder by a literal `0`.
    #[inline(never)]
    fn always_traps_division(&mut self, op: BinaryOp, common: Option<&Ty>, rhs: &Expr) {
        if !matches!(op, BinaryOp::Div | BinaryOp::Rem)
            || !common.is_some_and(Ty::is_int)
            || literal_int(rhs) != Some(0)
        {
            return;
        }
        let span = rhs.span;
        let sym = if op == BinaryOp::Div { "/" } else { "%" };
        if self.warned_at(span) {
            return;
        }
        self.trap_warnings.push(
            Diagnostic::warning(
                codes::ALWAYS_TRAPS,
                span,
                format!("integer `{sym}` by `0` traps if this code runs"),
            )
            .with_note("test the divisor before dividing, or divide by a value that cannot be 0"),
        );
    }

    fn check_place(&mut self, expr: &Expr) -> Option<PlaceInfo> {
        match &expr.kind {
            ExprKind::Error => None,
            ExprKind::Name(name) => {
                if self.const_as_place(expr) {
                    return None;
                }
                if let Some(b) = self.lookup(name) {
                    Some(PlaceInfo {
                        place: TPlace {
                            root: TPlaceRoot::Local(b.id),
                            proj: Vec::new(),
                            ty: b.ty,
                        },
                        mutable: b.mutable,
                        root_decl: b.name_span,
                        root_name: name.clone(),
                        let_keyword: b.let_keyword,
                    })
                } else if self.bare_fn_values.iter().any(|(sp, _)| *sp == expr.span)
                    || self.sigs.contains_key(name)
                {
                    self.diags.push(
                        Diagnostic::error(
                            codes::NOT_A_PLACE,
                            expr.span,
                            format!(
                                "`{name}` is a function and cannot be used as a value or place"
                            ),
                        )
                        .with_note(format!(
                            "Cave has no function values; call it with its arguments: `{name}(...)`"
                        )),
                    );
                    None
                } else {
                    let mut d = Diagnostic::error(
                        codes::UNDEFINED_NAME,
                        expr.span,
                        format!("undefined name `{name}`"),
                    );
                    // `return None` (repair evaluation): the payload-free
                    // variant, as `Some(...)` has its note. Not when the
                    // program has its own `None` variant.
                    let own_variant = self.enums.iter().any(|e| {
                        !e.name.starts_with("std::") && e.variants.iter().any(|v| v.name == *name)
                    });
                    self.foreign_value_notes(name, own_variant, &mut d);
                    if name == "None" && !own_variant {
                        d = d.with_note(
                            "`None` is a variant of `std::Option`, not a name: with \
                             `use std::Option`, write `Option::None`",
                        );
                    }
                    self.diags.push(d);
                    None
                }
            }
            ExprKind::Field {
                base,
                field,
                field_span,
            } => {
                let info = self.check_place(base)?;
                self.project_field(info, base.span, field, *field_span)
            }
            ExprKind::Index { base, index } => {
                let info = self.check_place(base)?;
                self.project_index(info, base.span, index, expr.span)
            }
            ExprKind::Deref(inner) => {
                // `*reference` is a place. Reading the reference value to
                // dereference it is permitted even for `&mut` (it is not a copy).
                let tref = self.check_expr(inner, None);
                match &tref.ty {
                    Ty::Ref {
                        mutable,
                        inner: referent,
                    } => {
                        let referent = (**referent).clone();
                        Some(PlaceInfo {
                            place: TPlace {
                                root: TPlaceRoot::Deref(Box::new(tref.clone())),
                                proj: Vec::new(),
                                ty: referent,
                            },
                            // Mutability of a deref place is the reference's.
                            mutable: *mutable,
                            root_decl: inner.span,
                            root_name: "<dereference>".to_string(),
                            let_keyword: None,
                        })
                    }
                    Ty::Error => None,
                    other => {
                        let other = other.clone();
                        self.deref_non_ref(&other, inner, expr.span);
                        None
                    }
                }
            }
            _ => {
                // `is_utf8(zz[0:2])`, `&x[0:1]`: check a slice as a value first,
                // so an undefined or unsliceable base reports its own error
                // instead of only "not a place" (review of 6cadbb8).
                if matches!(expr.kind, ExprKind::Slice { .. }) {
                    let before = self.diags.len();
                    let _ = self.check_expr(expr, None);
                    if self.diags.len() != before {
                        return None;
                    }
                }
                let mut d = Diagnostic::error(
                    codes::NOT_A_PLACE,
                    expr.span,
                    "this expression is not a place; only variables, fields, elements, and \
                     dereferences can be assigned or projected",
                );
                // `to_bytes(f())`, `&f()`: a call's result is a temporary
                // (A2 evaluation, 2026-12).
                if matches!(expr.kind, ExprKind::Call { .. }) {
                    d = d.with_note(
                        "a function call's result is a temporary value, not a place; to \
                         borrow, project, or convert it, bind it first, e.g. \
                         `let v = f(...)`, then use `v`",
                    );
                }
                self.diags.push(d);
                None
            }
        }
    }

    // ----- expressions ---------------------------------------------------

    /// Check an expression in a position where a borrow is allowed (a `let`
    /// initializer or a call argument). A fresh borrow is handled specially;
    /// any other expression yielding an exclusive `&mut` value is rejected,
    /// since exclusive references may not be copied or moved (ADR 0007).
    /// ADR 0180: the argument `r`, a local of type `&mut T`, where a call to a
    /// non-generic function expects `&mut T` or `&T`, is read as the reborrow
    /// `&mut *r` or `&*r` (ADR 0036, 0137). The reborrow is a loan on `r` that
    /// ends with the call, so `r` is usable again afterwards; everything else
    /// is checked exactly as if the reborrow had been written. Only a bare name
    /// can hold a reference (no reference-bearing aggregates), and a generic
    /// function cannot take `&mut` at all (ADR 0127), so it is not reached.
    fn implicit_reborrow(&self, arg: &Expr, want: &Option<Ty>) -> Option<Expr> {
        let ExprKind::Name(name) = &arg.kind else {
            return None;
        };
        let binding = self.lookup(name)?;
        let Ty::Ref {
            mutable: true,
            inner,
        } = &binding.ty
        else {
            return None;
        };
        // ADR 0191: a `&mut bytes` passed where a slice `&[u8]` is expected
        // is reborrowed shared (`&*r`), then sliced whole.
        let (want_mut, want_inner) = match want {
            Some(Ty::Ref { mutable, inner }) => (*mutable, &**inner),
            Some(Ty::ByteSlice) if **inner == Ty::Seq(Box::new(Ty::U8)) => (false, &**inner),
            _ => return None,
        };
        if want_inner != &**inner {
            return None;
        }
        Some(Expr {
            kind: ExprKind::Ref {
                mutable: want_mut,
                place: Box::new(Expr {
                    kind: ExprKind::Deref(Box::new(arg.clone())),
                    span: arg.span,
                }),
            },
            span: arg.span,
        })
    }

    /// As `implicit_reborrow`, for type inference at a generic call: the
    /// parameter's declared type is only known to be a reference.
    fn implicit_reborrow_to(&self, arg: &Expr, decl: &TypeExpr) -> Option<Expr> {
        let TypeExprKind::Ref { mutable, .. } = &decl.kind else {
            return None;
        };
        let ExprKind::Name(name) = &arg.kind else {
            return None;
        };
        if !self.lookup(name)?.ty.is_mut_ref() {
            return None;
        }
        Some(Expr {
            kind: ExprKind::Ref {
                mutable: *mutable,
                place: Box::new(Expr {
                    kind: ExprKind::Deref(Box::new(arg.clone())),
                    span: arg.span,
                }),
            },
            span: arg.span,
        })
    }

    fn check_borrowable(
        &mut self,
        expr: &Expr,
        expected: Option<Ty>,
        position: BorrowPosition,
    ) -> TExpr {
        if let ExprKind::Ref { mutable, place } = &expr.kind {
            if position != BorrowPosition::Binding && !mutable && is_call_result(place) {
                return self.check_call_temp_ref(place, expected.as_ref(), expr.span);
            }
            let lit_arg_str = matches!(
                position,
                BorrowPosition::CaveArgument | BorrowPosition::GenericArgument
            ) && wants_shared_str(expected.as_ref());
            // Where a bare `x[a:b]` fits (reviews of b0d625f, 0e4dfc4): a
            // `&[u8]` slot, or a binding without a type annotation.
            let slice_fits = matches!(expected, Some(Ty::ByteSlice))
                || (position == BorrowPosition::Binding && expected.is_none());
            return self.check_borrow(expr, lit_arg_str, slice_fits);
        }
        let wants_mut_ref = expected.as_ref().is_some_and(|t| t.is_mut_ref());
        // A shared reference `&T` expected: an exclusive `&mut T` is still
        // rejected (no implicit coercion); the fix is the shared reborrow
        // `&*r` (ADR 0137, inverted-index evaluation).
        let wants_shared_ref_inner = match &expected {
            Some(Ty::Ref {
                mutable: false,
                inner,
            }) => Some((**inner).clone()),
            _ => None,
        };
        let t = self.check_expr(expr, expected);
        if t.ty.is_mut_ref() {
            let mut d = Diagnostic::error(
                codes::MOVE_EXCLUSIVE_REF,
                expr.span,
                "an exclusive reference `&mut _` cannot be copied or moved; dereference it with `*`",
            );
            // ADR 0137: where a `&mut` reference is expected (a `&mut`
            // parameter or annotation), the fix is a reborrow, not a bare `*`
            // (which yields the value and fails as E0300).
            // At a generic call this argument meets a bare type parameter
            // (a `&mut ...` parameter is reborrowed, ADR 0182), and a type
            // parameter cannot stand for a reference (review AM1).
            if position == BorrowPosition::GenericArgument {
                d = d.with_note(
                    "a type parameter cannot stand for a reference; to take an exclusive \
                     reference, declare the parameter as `&mut T` (a `&mut` argument \
                     there is reborrowed, ADR 0182)",
                );
            } else if let (Some(inner), Ty::Ref { inner: got, .. }) =
                (&wants_shared_ref_inner, &t.ty)
            {
                if **got == *inner {
                    let shown = match &expr.kind {
                        ExprKind::Name(name) => format!("&*{name}"),
                        _ => "&*r".to_string(),
                    };
                    d = d.with_note(format!(
                        "to pass it where a shared `&` reference is expected, reborrow it shared: write `{shown}`"
                    ));
                    if let ExprKind::Name(_) = &expr.kind {
                        // Offered as an edit; the CLI keeps it only if the
                        // edited program then checks clean (ADR 0086).
                        d = d.with_fix(cave_diagnostics::Fix {
                            rationale: "reborrow the reference shared".into(),
                            edits: vec![cave_diagnostics::Edit {
                                span: expr.span,
                                replacement: shown,
                            }],
                        });
                    }
                }
            } else if wants_mut_ref {
                let shown = match &expr.kind {
                    ExprKind::Name(name) => format!("&mut *{name}"),
                    _ => "&mut *r".to_string(),
                };
                d = d.with_note(format!(
                    "to pass it on where a `&mut` reference is expected, reborrow it: write `{shown}`; the reborrow ends when the call or binding does"
                ));
                if let ExprKind::Name(_) = &expr.kind {
                    // Offered as an edit; the CLI keeps it only if the edited
                    // program then checks clean (ADR 0086; suppression-list
                    // evaluation).
                    d = d.with_fix(cave_diagnostics::Fix {
                        rationale: "reborrow the exclusive reference".into(),
                        edits: vec![cave_diagnostics::Edit {
                            span: expr.span,
                            replacement: shown,
                        }],
                    });
                }
            }
            self.diags.push(d);
            return t;
        }
        self.as_value(t)
    }

    /// Check an argument of a failed call to a *function* (unknown callee,
    /// wrong argument count) only for its own errors. A function parameter
    /// may be a reference, so a `&x` argument is in a valid borrow position
    /// and must not be reported as E0409 (A2 evaluation, 2026-12). Used only
    /// by `check_call` and `check_generic_call`: built-ins and variant
    /// constructors never take references, so there `&x` stays E0409.
    fn check_arg_for_recovery(&mut self, a: &Expr) {
        if matches!(a.kind, ExprKind::Ref { .. }) {
            let _ = self.check_borrowable(a, None, BorrowPosition::CaveArgument);
        } else {
            let _ = self.check_expr(a, None);
        }
    }

    /// Consume a value by value: reading a move-only place (an owning sequence
    /// or an owning enum, ADR 0022) into an ownership-taking position is a
    /// **move** (ADR 0011). Copyable values are unchanged. Enum-aware.
    fn as_value(&mut self, t: TExpr) -> TExpr {
        let TExpr { kind, ty, span } = t;
        match kind {
            TExprKind::Place(p) if self.enums.is_move_only(&ty) => {
                if matches!(p.root, TPlaceRoot::Deref(_)) {
                    // ADR 0148: the referent belongs to its owner; a move
                    // through `*r` would leave it owned twice. Before this,
                    // `check` passed and lowering hit an IR verifier ICE.
                    self.diags.push(
                        Diagnostic::error(
                            codes::MOVE_OUT_OF_REFERENCE,
                            span,
                            format!("cannot move `{ty}` out through a reference"),
                        )
                        .with_note(
                            "the value still belongs to its owner; pass the reference on, borrow \
                             what you need, or move the owner itself",
                        ),
                    );
                    return TExpr {
                        kind: TExprKind::Place(p),
                        ty: Ty::Error,
                        span,
                    };
                }
                if p.proj.iter().any(|proj| matches!(proj, TProj::Field(_))) {
                    self.diags.push(Diagnostic::error(
                        codes::PARTIAL_MOVE,
                        span,
                        "cannot move an owning field out of a struct; move the whole struct instead",
                    ));
                } else if p
                    .proj
                    .iter()
                    .any(|proj| matches!(proj, TProj::Index { .. }))
                {
                    // `let x = names[0]` with `names = ["a", "b"]`: lowering
                    // stopped with an IR-verifier ICE (review of e7f3a7e).
                    self.diags.push(Diagnostic::error(
                        codes::PARTIAL_MOVE,
                        span,
                        format!(
                            "cannot move an owning `{ty}` element out of an array; borrow it with `&a[i]`"
                        ),
                    ));
                }
                TExpr {
                    kind: TExprKind::Move(p),
                    ty,
                    span,
                }
            }
            kind => TExpr { kind, ty, span },
        }
    }

    /// `&x[a:b]` / `&mut x[a:b]`: E0315, noting that a slice is already a
    /// read-only borrow (ADR 0037), when the slice itself checks.
    #[inline(never)]
    fn borrowed_slice(&mut self, slice: &Expr, mutable: bool, fits: bool, span: Span) -> TExpr {
        let before = self.diags.len();
        let _ = self.check_expr(slice, None);
        if !self.diags.has_errors_since(before) {
            // The advice only where a bare slice is accepted: a binding or a
            // `&[u8]` parameter (review of b0d625f).
            let note = match (mutable, fits) {
                (true, true) => {
                    "a slice `x[a:b]` is a read-only borrow (Cave has no mutable slices): \
                     write it without `&mut`"
                }
                (true, false) => {
                    "a slice `x[a:b]` is a read-only borrow, and Cave has no mutable slices"
                }
                (false, true) => {
                    "a slice `x[a:b]` is already a read-only borrow of `x`: write it without `&`"
                }
                (false, false) => "a slice `x[a:b]` is already a read-only borrow (`&[u8]`)",
            };
            self.diags.push(
                Diagnostic::error(
                    codes::NOT_A_PLACE,
                    slice.span,
                    "this expression is not a place; only variables, fields, elements, and \
                     dereferences can be assigned or projected",
                )
                .with_note(note),
            );
        }
        self.err_expr(span)
    }

    /// `&seq[index]` / `&mut seq[index]` — a reference to a sequence element
    /// (ADR 0039). `&mut` requires a mutable sequence; the result is `&elem` /
    /// `&mut elem`, and the borrow loans the whole sequence.
    fn check_seq_elem_ref(
        &mut self,
        seq: TPlace,
        elem: Ty,
        seq_mutable: bool,
        index: &Expr,
        mutable: bool,
        span: Span,
    ) -> TExpr {
        let tindex = self.check_expr(index, None);
        if !tindex.ty.is_int() && tindex.ty != Ty::Error {
            self.diags.push(Diagnostic::error(
                codes::INDEX_NOT_INT,
                index.span,
                format!("index must be an integer, found `{}`", tindex.ty),
            ));
        }
        if mutable && !seq_mutable {
            self.diags.push(
                Diagnostic::error(
                    codes::BORROW_OF_NON_MUT,
                    span,
                    "cannot take `&mut` of an element of an immutable sequence",
                )
                // Through a shared reference (`s: &[P]`), `var` cannot help:
                // the reference must be exclusive (ADR 0136), as `pop` says.
                .with_note(match through_shared_ref(&seq) {
                    Some((shared, excl)) => format!(
                        "the sequence is reached through a shared reference `{shared}`; a \
                         `{excl}` reference is required"
                    ),
                    None if self.place_is_param(&seq) => "a parameter is immutable; to change \
                        the caller's sequence, take a `&mut` parameter, or copy it into a `var` \
                        local"
                        .to_string(),
                    None if self.place_in(&seq, &self.pattern_decls) => {
                        "a match binding is immutable; copy it into a `var` local first".to_string()
                    }
                    None => "declare the sequence with `var` to allow `&mut`".to_string(),
                }),
            );
        }
        let ty = Ty::Ref {
            mutable,
            inner: Box::new(elem),
        };
        TExpr {
            kind: TExprKind::SeqElemRef {
                seq,
                index: Box::new(tindex),
                mutable,
            },
            ty,
            span,
        }
    }

    /// The note for `len(s[i])` or `len(&s[i])` where `s[i]` is an owning
    /// sequence (`bytes`, `str`, `[T]`): borrow it first, then take `len`.
    /// Only for a plain path base and a name or integer index, so the note's
    /// code is exactly what to write.
    fn owning_elem_len_note(&mut self, arg: &Expr) -> Option<String> {
        let (inner, lead) = match &arg.kind {
            ExprKind::Ref {
                mutable: false,
                place,
            } => (&**place, "`len` does not take a borrow written in the call"),
            _ => (arg, "an owning element cannot be used in place"),
        };
        let ExprKind::Index { base, index } = &inner.kind else {
            return None;
        };
        let b = place_path(base)?;
        let i = match &index.kind {
            ExprKind::Name(n) => n.clone(),
            ExprKind::Int(v) => v.to_string(),
            _ => return None,
        };
        // Trial checks of the base and the index; their findings are dropped,
        // and an index that is not a clean integer gets no note, since the
        // suggested borrow would fail on it too (review AF).
        let before = self.diags.len();
        let bt = self.check_expr(base, None).ty;
        let after_base = self.diags.len();
        let it = self.check_expr(index, None).ty;
        let index_clean = self.diags.len() == after_base && it.is_int();
        let _ = self.diags.split_off(before);
        if !index_clean {
            return None;
        }
        let bt = match bt {
            Ty::Ref { inner, .. } => *inner,
            t => t,
        };
        let elem = bt.seq_elem()?;
        elem.seq_elem()?;
        Some(format!(
            "{lead}; to take the element's `len`, borrow it first: \
             `let r = &{b}[{i}]`, then `len(r)`"
        ))
    }

    /// ADR 0217: the result occupies an ordinary owner slot until the call ends.
    fn check_call_temp_ref(&mut self, result: &Expr, expected: Option<&Ty>, span: Span) -> TExpr {
        let hint = match expected {
            Some(Ty::Ref { inner, .. }) => Some((**inner).clone()),
            Some(Ty::ByteSlice) => Some(Ty::Seq(Box::new(Ty::U8))),
            _ => None,
        };
        let value = self.check_expr(result, hint);
        match value.ty {
            Ty::Error => return self.err_expr(span),
            Ty::Unit => {
                self.diags.push(Diagnostic::error(
                    codes::UNIT_AS_VALUE,
                    result.span,
                    "cannot borrow this call's result because it produces no value",
                ));
                return self.err_expr(span);
            }
            Ty::Ref { .. } | Ty::ByteSlice => {
                self.diags.push(Diagnostic::error(
                    codes::BORROW_OF_REFERENCE,
                    span,
                    "a reference cannot itself be borrowed",
                ));
                return self.err_expr(span);
            }
            _ => {}
        }
        TExpr {
            ty: Ty::Ref {
                mutable: false,
                inner: Box::new(value.ty.clone()),
            },
            kind: TExprKind::TempRef(Box::new(value)),
            span,
        }
    }

    fn check_borrow(&mut self, expr: &Expr, lit_arg_str: bool, slice_fits: bool) -> TExpr {
        let ExprKind::Ref { mutable, place } = &expr.kind else {
            unreachable!("check_borrow called on a non-borrow");
        };
        // `&s[i]` / `&mut s[i]` on a **sequence** is a reference to an element
        // (ADR 0039) — the generic place path rejects it (elements are not
        // borrowable places, since growth could relocate them). The element
        // reference borrows the whole sequence, so the borrow checker forbids
        // growth/mutation while it is live.
        if let ExprKind::Index { base, index } = &place.kind {
            // As for an indexed write: report a bad base once.
            let before = self.diags.len();
            let placed = self.check_place(base);
            if placed.is_none() && self.diags.len() > before {
                let _ = self.check_expr(index, None);
                return self.err_expr(expr.span);
            }
            if let Some(binfo) = placed {
                let binfo = self.auto_deref(binfo, base.span);
                if let Ty::Seq(elem) = binfo.place.ty.clone() {
                    return self.check_seq_elem_ref(
                        binfo.place,
                        (*elem).clone(),
                        binfo.mutable,
                        index,
                        *mutable,
                        expr.span,
                    );
                }
            }
        }
        // `&"text"` / `&mut "text"`: the same E0315 as any non-place, with the
        // bind-then-borrow idiom, only when the literal is the borrow's direct
        // operand (a literal under an index or an assignment gets no note).
        if matches!(place.kind, ExprKind::Str(_)) {
            let note = if *mutable {
                STR_LITERAL_MUT_NOTE
            } else if lit_arg_str {
                STR_LITERAL_ARG_NOTE
            } else {
                STR_LITERAL_NOTE
            };
            self.diags.push(
                Diagnostic::error(
                    codes::NOT_A_PLACE,
                    place.span,
                    "this expression is not a place; only variables, fields, elements, and \
                     dereferences can be assigned or projected",
                )
                .with_note(note),
            );
            return self.err_expr(expr.span);
        }
        // `&x[a:b]` (header evaluation, 2026-12-14): a slice is already a
        // borrow. Only when the slice itself checks.
        if matches!(place.kind, ExprKind::Slice { .. }) {
            return self.borrowed_slice(place, *mutable, slice_fits, expr.span);
        }
        let Some(info) = self.check_place(place) else {
            return self.err_expr(expr.span);
        };
        // No references to references.
        if info.place.ty.is_ref() {
            self.diags.push(Diagnostic::error(
                codes::BORROW_OF_REFERENCE,
                expr.span,
                "a reference cannot itself be borrowed",
            ));
            return self.err_expr(expr.span);
        }
        // Reborrowing (borrowing through a dereference, `&mut *r` / `&*r`) is
        // allowed: it creates a fresh, shorter loan on the underlying reference.
        // `&mut *r` through a shared `&_` is still rejected by the mutability
        // check below (a deref place carries the reference's own mutability), and
        // the borrow checker treats the reborrow as a loan on the reference slot,
        // so the original cannot be used while the reborrow is live and becomes
        // usable again once it ends (ADR 0007).
        if *mutable && !info.mutable {
            self.diags.push(
                Diagnostic::error(
                    codes::BORROW_OF_NON_MUT,
                    place.span,
                    format!(
                        "cannot borrow `{}` as `&mut`: it is not mutable",
                        info.root_name
                    ),
                )
                .with_label(
                    info.root_decl,
                    if self.param_decls.contains(&info.root_decl) {
                        "this parameter is immutable"
                    } else if self.pattern_decls.contains(&info.root_decl) {
                        "this match binding is immutable"
                    } else {
                        "this binding is immutable (`let`)"
                    },
                )
                .with_note(if self.param_decls.contains(&info.root_decl) {
                    "a parameter is immutable; to change the caller's value, take a `&mut` \
                     parameter, or copy it into a `var` local"
                        .to_string()
                } else if self.pattern_decls.contains(&info.root_decl) {
                    format!(
                        "a match binding cannot be declared `var`: copy it into a `var` local \
                         first (`var m = {}`), and borrow the copy",
                        info.root_name
                    )
                } else {
                    "declare the root binding with `var` to allow `&mut`".to_string()
                }),
            );
        }
        let ty = Ty::Ref {
            mutable: *mutable,
            inner: Box::new(info.place.ty.clone()),
        };
        TExpr {
            kind: TExprKind::Ref {
                mutable: *mutable,
                place: info.place,
            },
            ty,
            span: expr.span,
        }
    }

    /// A name that refers to a constant here (ADR 0234; `const_ref` is
    /// `Some`), as its value. A constant whose own check failed is an error
    /// value, reported once at its declaration.
    #[inline(never)]
    fn const_use(&mut self, expr: &Expr) -> TExpr {
        let q = self.const_ref(expr).cloned().unwrap_or_default();
        match self.const_value(&q, expr.span) {
            Some((kind, ty)) => TExpr {
                kind,
                ty,
                span: expr.span,
            },
            None => self.err_expr(expr.span),
        }
    }

    /// The constant a bare name refers to (as the linker recorded it), when
    /// no local hides it. Returns a borrow, so the caller on the recursive
    /// path (`check_place_expr`) holds no `TExpr` of its own.
    #[inline(never)]
    fn const_ref(&self, expr: &Expr) -> Option<&String> {
        let ExprKind::Name(name) = &expr.kind else {
            return None;
        };
        if self.lookup(name).is_some() {
            return None;
        }
        self.const_refs.get(&(expr.span.start, expr.span.end))
    }

    /// A constant written where a place is needed (assigned or borrowed,
    /// ADR 0234): reported, and `true`. Out of line, off the recursive
    /// checking path's frames.
    #[inline(never)]
    fn const_as_place(&mut self, expr: &Expr) -> bool {
        let ExprKind::Name(name) = &expr.kind else {
            return false;
        };
        if self.lookup(name).is_some() {
            return false;
        }
        let Some(q) = self.const_refs.get(&(expr.span.start, expr.span.end)) else {
            return false;
        };
        // A constant whose declaration was rejected is reported there.
        if matches!(self.consts.get(q), Some((_, ConstState::Failed)) | None) {
            return true;
        }
        let msg = format!(
            "`{}` is a constant, a value with no place in memory",
            source_name(q)
        );
        self.diags.push(
            Diagnostic::error(codes::NOT_A_PLACE, expr.span, msg).with_note(format!(
                "a constant cannot be assigned or borrowed, and has no fields or elements; \
                 to change or borrow a copy, write `var v = {name}` and use `v`"
            )),
        );
        true
    }

    /// `N(...)` where `N` is a constant (ADR 0234): reported, and `true`.
    #[inline(never)]
    fn const_called(&mut self, name: &str, span: Span) -> bool {
        if !self.consts.contains_key(name) {
            return false;
        }
        self.diags.push(Diagnostic::error(
            codes::UNDEFINED_NAME,
            span,
            format!("`{}` is a constant, not a function", source_name(name)),
        ));
        true
    }

    /// Every constant computed successfully so far (after `check_consts`,
    /// all of them), sorted by qualified name.
    fn checked_consts(&self) -> Vec<CheckedConst> {
        let mut out: Vec<CheckedConst> = self
            .consts
            .iter()
            .filter_map(|(name, (_, state))| {
                let ConstState::Done(kind, ty) = state else {
                    return None;
                };
                let value = match kind {
                    TExprKind::Int(v) => ConstValue::Int(*v),
                    TExprKind::Float(bits) => ConstValue::Float(*bits),
                    TExprKind::Bool(b) => ConstValue::Bool(*b),
                    // A negative `f64` folds to `-` applied to a literal
                    // (`fold_const`): the same value with its sign set.
                    TExprKind::Unary {
                        op: UnaryOp::Neg,
                        expr,
                    } => match expr.kind {
                        TExprKind::Float(bits) => ConstValue::Float(bits ^ (1 << 63)),
                        _ => return None,
                    },
                    _ => return None,
                };
                Some(CheckedConst {
                    name: name.clone(),
                    ty: ty.clone(),
                    value,
                })
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// Enter every constant as pending, the first of a repeated name only
    /// (`check_consts` reports repeats). A constant that repeats a function, struct, enum or extern name is
    /// not entered (`check_consts` reports it), and an array length naming
    /// it adds nothing.
    fn register_consts(&mut self, module: &Module) {
        for c in &module.consts {
            let other_item = module.functions.iter().any(|f| f.name == c.name)
                || module.structs.iter().any(|d| d.name == c.name)
                || module.enums.iter().any(|d| d.name == c.name)
                || module.externs.iter().any(|d| d.name == c.name);
            if other_item {
                self.repeated_consts
                    .insert(source_name(&c.name).to_string());
                continue;
            }
            self.consts
                .entry(c.name.clone())
                .or_insert_with(|| (c.clone(), ConstState::Pending));
        }
    }

    /// Check every constant once, in source order (ADR 0234), so each error
    /// is reported at its declaration, used or not.
    fn check_consts(&mut self, module: &Module) {
        let mut seen: HashMap<String, Span> = HashMap::new();
        for c in &module.consts {
            // One namespace for items: a function, extern, struct or enum of
            // the same name is a repeat (as `use m::E` beside `const E` is).
            let earlier = seen.get(&c.name).copied().or_else(|| {
                self.sigs
                    .get(&c.name)
                    .map(|f| f.name_span)
                    .or_else(|| self.generic_fns.get(&c.name).map(|f| f.name_span))
                    .or_else(|| {
                        let item = |n: &String| *n == c.name;
                        module
                            .structs
                            .iter()
                            .find(|d| item(&d.name))
                            .map(|d| d.name_span)
                            .or_else(|| {
                                module
                                    .enums
                                    .iter()
                                    .find(|d| item(&d.name))
                                    .map(|d| d.name_span)
                            })
                            .or_else(|| {
                                module
                                    .externs
                                    .iter()
                                    .find(|d| item(&d.name))
                                    .map(|d| d.name_span)
                            })
                    })
            });
            if let Some(prev) = earlier {
                // A constant beside a function, struct, enum or extern of
                // its name is not a constant (as before ADR 0241); the first
                // of two constants stays.
                if !seen.contains_key(&c.name) {
                    self.consts.remove(&c.name);
                    self.repeated_consts
                        .insert(source_name(&c.name).to_string());
                }
                self.diags.push(
                    Diagnostic::error(
                        codes::DUPLICATE_DEF,
                        c.name_span,
                        format!("`{}` is already defined", source_name(&c.name)),
                    )
                    .with_label(prev, "previous definition here"),
                );
                continue;
            }
            seen.insert(c.name.clone(), c.name_span);
        }
        let names: Vec<String> = module
            .consts
            .iter()
            .map(|c| c.name.clone())
            .filter(|n| self.consts.contains_key(n))
            .collect();
        for n in names {
            let span = self.consts[&n].0.name_span;
            let _ = self.const_value(&n, span);
        }
    }

    /// The length named by `name` in `[T; name]` or `[v; name]` (ADR 0241):
    /// a constant of an integer type, read as `u64`. `None` after one error;
    /// a value of 0 or less is reported as `E0313` here, with the constant
    /// named.
    #[inline(never)]
    fn const_array_len(&mut self, name: &str, span: Span) -> Option<u64> {
        if let Some(q) = self.const_refs.get(&(span.start, span.end)).cloned() {
            if self.lookup(name).is_some() {
                self.diags.push(
                    Diagnostic::error(
                        codes::TYPE_MISMATCH,
                        span,
                        format!(
                            "`{name}` is a local variable here, which hides the constant `{}`; an array length is an integer literal or a constant",
                            source_name(&q)
                        ),
                    )
                    .with_note("rename the local to use the constant as a length"),
                );
                return None;
            }
            if self.bad_len_consts.contains(&q) {
                return None;
            }
            let (kind, ty) = self.const_value(&q, span)?;
            let v = match (&kind, &ty) {
                (TExprKind::Int(v), Ty::I32 | Ty::I64 | Ty::U8) => *v,
                (
                    TExprKind::Unary {
                        op: UnaryOp::Neg,
                        expr,
                    },
                    Ty::I32 | Ty::I64,
                ) => match expr.kind {
                    TExprKind::Int(v) => -v,
                    _ => 0,
                },
                _ => {
                    self.diags.push(Diagnostic::error(
                        codes::TYPE_MISMATCH,
                        span,
                        format!(
                            "an array length is an integer, but constant `{}` has type `{ty}`",
                            source_name(&q)
                        ),
                    ));
                    self.bad_len_consts.insert(q);
                    return None;
                }
            };
            if v < 1 || v > i128::from(u32::MAX) {
                self.bad_len_consts.insert(q.clone());
                self.diags.push(Diagnostic::error(
                    codes::BAD_ARRAY_LEN,
                    span,
                    format!(
                        "invalid array length {v} (constant `{}`); must be between 1 and {}",
                        source_name(&q),
                        u32::MAX
                    ),
                ));
                return None;
            }
            return Some(v as u64);
        }
        if self.repeated_consts.contains(name) {
            return None;
        }
        let mut d = Diagnostic::error(
            codes::UNDEFINED_NAME,
            span,
            format!(
                "`{name}` is not a constant; an array length is an integer literal or a constant"
            ),
        );
        if self.lookup(name).is_some() {
            d = d.with_note("an array's length is fixed when the program is compiled; for a length known only at run time, use a sequence `[T]`");
        }
        self.diags.push(d);
        None
    }

    /// The value of constant `q`, computing it on first use. `None` after
    /// an error (reported once).
    fn const_value(&mut self, q: &str, use_span: Span) -> Option<(TExprKind, Ty)> {
        let (decl, state) = self.consts.get(q)?.clone();
        match state {
            ConstState::Done(kind, ty) => return Some((kind, ty)),
            ConstState::Failed => return None,
            ConstState::Running => {
                // A cycle through constants of two modules is also a module
                // import cycle, reported once as E0604.
                let module = |n: &str| n.rsplit_once("::").map(|(m, _)| m.to_string());
                let pos = self.const_stack.iter().position(|n| n == q).unwrap_or(0);
                let cross = self.const_stack[pos..]
                    .iter()
                    .any(|n| module(n) != module(q));
                if cross {
                    return None;
                }
                self.diags.push(
                    Diagnostic::error(
                        codes::CONST_CYCLE,
                        use_span,
                        format!("constant `{}` depends on its own value", source_name(q)),
                    )
                    .with_label(decl.name_span, "declared here"),
                );
                // The constant itself is marked failed by its own frame.
                return None;
            }
            ConstState::Pending => {}
        }
        if let Some(entry) = self.consts.get_mut(q) {
            entry.1 = ConstState::Running;
        }
        self.const_stack.push(q.to_string());
        // A constant is computed while checking: the evaluator reports a
        // division by zero it actually performs, and one in a branch not
        // taken (`false && 1 / 0 == 0`) never runs, so no E0208 here.
        let mark = self.trap_warnings.len();
        let result = self.eval_const(&decl);
        self.trap_warnings.truncate(mark);
        self.const_stack.pop();
        if let Some(entry) = self.consts.get_mut(q) {
            entry.1 = match &result {
                Some((k, t)) => ConstState::Done(k.clone(), t.clone()),
                None => ConstState::Failed,
            };
        }
        result
    }

    #[inline(never)]
    fn eval_const(&mut self, decl: &ConstDecl) -> Option<(TExprKind, Ty)> {
        let start = self.diags.len();
        let ty = self.resolve_type(&decl.ty, TyCtx::Value);
        match ty {
            Ty::I32 | Ty::I64 | Ty::U8 | Ty::Bool | Ty::F64 => {}
            Ty::Error => return None,
            ref other => {
                self.diags.push(
                    Diagnostic::error(
                        codes::CONST_TYPE,
                        decl.ty.span,
                        format!(
                            "a constant's type is `i32`, `i64`, `u8`, `bool` or `f64`, found `{other}`"
                        ),
                    )
                    .with_note("for other values, write a function that returns one"),
                );
                return None;
            }
        }
        // A call, cast, index, field or other form is rejected before it is
        // checked, so a broken function it calls adds nothing.
        if let Some(span) = const_shape(&decl.value) {
            self.const_not_computable(
                decl,
                span,
                "uses something other than literals, constants and operators",
            );
            return None;
        }
        // The value is checked with no local in scope: a name in it is a
        // constant or an error, whatever the use site has.
        let saved = std::mem::take(&mut self.scopes);
        self.push_scope();
        let value = self.check_expr(&decl.value, Some(ty.clone()));
        self.scopes = saved;
        if self.diags.len() > start || value.ty == Ty::Error {
            return None;
        }
        self.expect_ty(
            &value,
            &ty,
            decl.value.span,
            codes::TYPE_MISMATCH,
            "this constant",
        );
        if self.diags.len() > start {
            return None;
        }
        match fold_const(&value) {
            Ok(kind) => Some((kind, ty)),
            Err((span, why)) => {
                self.const_not_computable(decl, span, why);
                None
            }
        }
    }

    fn const_not_computable(&mut self, decl: &ConstDecl, span: Span, why: &str) {
        self.diags.push(
            Diagnostic::error(
                codes::CONST_NOT_COMPUTABLE,
                span,
                format!("the value of constant `{}` {why}", source_name(&decl.name)),
            )
            .with_note(
                "a constant may use literals, other constants and operators; \
                 for anything else, write a function that returns the value",
            ),
        );
    }

    /// A place read as a value. Out of line: `check_expr` recurses once per
    /// level of nesting, and in unoptimized builds this arm's locals would
    /// otherwise occupy every one of its frames.
    #[inline(never)]
    fn check_place_expr(&mut self, expr: &Expr) -> TExpr {
        if elem_field_chain(expr).is_some() {
            return self.check_field_expr(expr);
        }
        if self.const_ref(expr).is_some() {
            return self.const_use(expr);
        }
        match self.check_place(expr) {
            Some(info) => {
                let ty = info.place.ty.clone();
                TExpr {
                    kind: TExprKind::Place(info.place),
                    ty,
                    span: expr.span,
                }
            }
            None => self.err_expr(expr.span),
        }
    }

    /// `[v; N]` with a constant length (ADR 0241), out of line so that
    /// `check_expr`, which recursion goes through, keeps its frame. A failed
    /// length has been reported; the value is still checked, and the array
    /// takes no length.
    #[inline(never)]
    fn check_array_repeat_named(&mut self, expr: &Expr, expected: Option<Ty>) -> TExpr {
        let ExprKind::ArrayRepeat {
            value,
            len,
            len_span,
            len_name,
        } = &expr.kind
        else {
            return self.err_expr(expr.span);
        };
        let span = expr.span;
        let len = match len_name {
            Some(n) => match self.const_array_len(n, *len_span) {
                Some(v) => v,
                None => {
                    let _ = self.check_expr(value, None);
                    return self.err_expr(span);
                }
            },
            None => *len,
        };
        self.check_array_repeat(value, len, span, expected)
    }

    fn check_expr(&mut self, expr: &Expr, expected: Option<Ty>) -> TExpr {
        match &expr.kind {
            ExprKind::Error => self.err_expr(expr.span),
            ExprKind::Int(v) => self.check_int_literal(*v, expr.span, expected),
            ExprKind::Float(bits) => TExpr {
                kind: TExprKind::Float(*bits),
                ty: Ty::F64,
                span: expr.span,
            },

            ExprKind::Bool(b) => TExpr {
                kind: TExprKind::Bool(*b),
                ty: Ty::Bool,
                span: expr.span,
            },

            // A string literal is valid UTF-8 (checked by the lexer) and
            // evaluates to a fresh owning `str` (ADR 0015).
            ExprKind::Str(bytes) => TExpr {
                kind: TExprKind::StrLit(bytes.clone()),
                ty: Ty::Str,
                span: expr.span,
            },

            ExprKind::Index { base, index } => self.check_index(base, index, expr.span),

            ExprKind::Slice { base, start, end } => self.check_slice(base, start, end, expr.span),

            // One arm, so `check_expr`'s recursive frame does not grow: a field
            // chain over a sequence index (ADR 0219) is handled inside
            // `check_place_expr` (the 8 MiB nesting test).
            ExprKind::Name(_) | ExprKind::Field { .. } | ExprKind::Deref(_) => {
                self.check_place_expr(expr)
            }

            ExprKind::Ref { .. } => {
                // Borrows are only valid in a `let` initializer or a call
                // argument, which are checked via `check_borrowable` before
                // reaching here.
                self.diags.push(Diagnostic::error(
                    codes::BORROW_POSITION,
                    expr.span,
                    "a reference may only be created in a `let` binding or as a function argument",
                ));
                self.err_expr(expr.span)
            }

            ExprKind::Unary { op, expr: inner } => {
                self.check_unary(*op, inner, expr.span, expected)
            }

            ExprKind::Binary { op, lhs, rhs } => {
                self.check_binary(*op, lhs, rhs, expr.span, expected)
            }

            ExprKind::Cast { expr: inner, ty } => self.check_cast(inner, ty, expr.span),

            // After module linking (ADR 0017) `module` is `None` and `name` is
            // qualified; a lingering qualifier would be an internal error.
            ExprKind::Call {
                name,
                name_span,
                type_args,
                args,
                ..
            } => self.check_call(name, *name_span, type_args, args, expr.span, expected),

            ExprKind::StructLit {
                name,
                name_span,
                fields,
                ..
            } => {
                if self.generic_structs.contains_key(name.as_str()) {
                    self.check_generic_struct_lit(name, *name_span, fields, expr.span, expected)
                } else {
                    self.check_struct_lit(name, *name_span, fields, expr.span)
                }
            }

            ExprKind::ArrayLit(elems) => self.check_array_lit(elems, expr.span, expected),

            ExprKind::ArrayRepeat { .. } => self.check_array_repeat_named(expr, expected),

            ExprKind::VariantNew {
                enum_name,
                variant,
                variant_span,
                args,
            } => {
                self.check_variant_new(enum_name, variant, *variant_span, args, expr.span, expected)
            }

            ExprKind::Try {
                expr: inner,
                question_span,
            } => self.check_try(inner, *question_span, expr.span),

            // The linker resolves `Path` to a variant or reports it; a remaining
            // one is an already-reported error.
            ExprKind::Path { .. } => self.err_expr(expr.span),
            // Reported by the linker (ADR 0132); still check the payload.
            ExprKind::LongPath { args, .. } => {
                for a in args.iter().flatten() {
                    self.check_expr(a, None);
                }
                self.err_expr(expr.span)
            }
        }
    }

    /// Check `operand?` (ADR 0020/0021). The operand must be a canonical
    /// `std::Result<T, E>` or `std::Option<T>`; the enclosing function must
    /// return the *same kind* (a `Result` with the same `E`, or an `Option`).
    /// The expression's value is the operand's success payload `T`.
    fn check_try(&mut self, inner: &Expr, question_span: Span, span: Span) -> TExpr {
        let operand = self.check_expr(inner, None);
        // `?` consumes its operand by value: a move-only `Result`/`Option` is
        // moved in (its payload then moves out to the result or early return),
        // a copyable one is copied (ADR 0022).
        let operand = self.as_value(operand);
        if operand.ty == Ty::Error {
            return self.err_expr(span);
        }
        // The operand must be an instance of canonical `std::Result`/`std::Option`.
        let op_base = match &operand.ty {
            Ty::Enum(n) => self.enum_base.get(n).map(String::as_str),
            _ => None,
        };
        match op_base {
            Some(STD_RESULT) => self.check_try_result(operand, question_span, span),
            Some(STD_OPTION) => self.check_try_option(operand, question_span, span),
            _ => {
                self.diags.push(Diagnostic::error(
                    codes::TRY_NOT_RESULT,
                    question_span,
                    format!(
                        "`?` applies only to a canonical `std::Result` or `std::Option`, \
                         found `{}`",
                        operand.ty
                    ),
                ));
                self.err_expr(span)
            }
        }
    }

    /// `result?`: unwrap `Ok`, else return `Err` early (same error type `E`).
    fn check_try_result(&mut self, operand: TExpr, question_span: Span, span: Span) -> TExpr {
        let Ty::Enum(op_inst) = operand.ty.clone() else {
            return self.err_expr(span);
        };
        let ret = self.cur_ret.clone();
        let ret_inst = match &ret {
            Ty::Enum(n) if self.enum_base.get(n).map(String::as_str) == Some(STD_RESULT) => {
                n.clone()
            }
            _ => {
                self.diags.push(
                    Diagnostic::error(
                        codes::TRY_OUTSIDE_RESULT,
                        question_span,
                        format!(
                            "`?` on a `std::Result` can only be used in a function returning \
                             `std::Result<_, _>`, but this function returns `{ret}`"
                        ),
                    )
                    .with_note(
                        "`?` returns the `Err` early, so the function must return a `Result`",
                    ),
                );
                return self.err_expr(span);
            }
        };

        let op_def = self.enums.get(&op_inst).cloned().expect("result instance");
        let ret_def = self.enums.get(&ret_inst).cloned().expect("result instance");
        let (ok_variant, ok_fields) = op_def.variant("Ok").expect("Result::Ok");
        let (err_variant, err_fields) = op_def.variant("Err").expect("Result::Err");
        let (ret_err_variant, ret_err_fields) = ret_def.variant("Err").expect("Result::Err");
        let ok_ty = ok_fields.first().cloned().unwrap_or(Ty::Unit);
        let err_ty = err_fields.first().cloned().unwrap_or(Ty::Unit);
        let ret_err_ty = ret_err_fields.first().cloned().unwrap_or(Ty::Unit);

        if err_ty != ret_err_ty {
            self.diags.push(Diagnostic::error(
                codes::TRY_ERROR_MISMATCH,
                question_span,
                format!(
                    "the `?` operand's error type `{err_ty}` does not match this function's \
                     error type `{ret_err_ty}`"
                ),
            ));
            return self.err_expr(span);
        }

        TExpr {
            kind: TExprKind::Try {
                operand: Box::new(operand),
                ok_variant,
                early_variant: err_variant,
                ret_enum: ret_inst,
                ret_early_variant: ret_err_variant,
                early_payload: Some(err_ty),
            },
            ty: ok_ty,
            span,
        }
    }

    /// `option?`: unwrap `Some`, else return `None` early. There is no error
    /// type to match; the enclosing function's return `Option<U>` determines
    /// `U`, so the operand payload `T` and `U` may differ (ADR 0021).
    fn check_try_option(&mut self, operand: TExpr, question_span: Span, span: Span) -> TExpr {
        let Ty::Enum(op_inst) = operand.ty.clone() else {
            return self.err_expr(span);
        };
        let ret = self.cur_ret.clone();
        let ret_inst = match &ret {
            Ty::Enum(n) if self.enum_base.get(n).map(String::as_str) == Some(STD_OPTION) => {
                n.clone()
            }
            _ => {
                self.diags.push(
                    Diagnostic::error(
                        codes::TRY_OUTSIDE_OPTION,
                        question_span,
                        format!(
                            "`?` on a `std::Option` can only be used in a function returning \
                             `std::Option<_>`, but this function returns `{ret}`"
                        ),
                    )
                    .with_note("`?` returns `None` early, so the function must return an `Option`"),
                );
                return self.err_expr(span);
            }
        };

        let op_def = self.enums.get(&op_inst).cloned().expect("option instance");
        let ret_def = self.enums.get(&ret_inst).cloned().expect("option instance");
        let (some_variant, some_fields) = op_def.variant("Some").expect("Option::Some");
        let (none_variant, _) = op_def.variant("None").expect("Option::None");
        let (ret_none_variant, _) = ret_def.variant("None").expect("Option::None");
        let some_ty = some_fields.first().cloned().unwrap_or(Ty::Unit);

        TExpr {
            kind: TExprKind::Try {
                operand: Box::new(operand),
                ok_variant: some_variant,
                early_variant: none_variant,
                ret_enum: ret_inst,
                ret_early_variant: ret_none_variant,
                // `None` carries no payload, so nothing is extracted/re-wrapped.
                early_payload: None,
            },
            ty: some_ty,
            span,
        }
    }

    /// An enum arm written `A | B(_) | C =>` (ADR 0232). Each alternative
    /// is checked as its own arm would be (an unknown variant, a variant
    /// already covered, the wrong number of `_`s); the body is checked
    /// once, with nothing bound, and runs for every variant that remains.
    #[inline(never)]
    fn check_enum_alternatives_arm(
        &mut self,
        arm: &cave_syntax::ast::MatchArm,
        enum_name: &str,
        def: &crate::ty::EnumDef,
        covered: &mut [bool],
        first_arm: &mut [Option<cave_diagnostics::Span>],
        hide_missing: &mut bool,
    ) -> Option<crate::tast::TMatchArm> {
        let mut idxs: Vec<u32> = Vec::new();
        let mut rejected = false;
        for p in arm_patterns(arm) {
            if p.variant == "_" && p.literal.is_none() {
                // Reported by the parser; it was meant to cover the rest.
                rejected = true;
                continue;
            }
            if p.literal.is_some() {
                if !p.recovered {
                    self.diags.push(Diagnostic::error(
                        codes::TYPE_MISMATCH,
                        p.span,
                        format!(
                            "expected a variant of enum `{}`, found the literal `{}`",
                            display_name(enum_name),
                            p.variant
                        ),
                    ));
                }
                rejected = true;
                continue;
            }
            let Some((idx, field_tys)) = def.variant(p.variant) else {
                self.diags.push(Diagnostic::error(
                    codes::UNKNOWN_VARIANT,
                    p.span,
                    format!(
                        "enum `{}` has no variant `{}`",
                        display_name(enum_name),
                        p.variant
                    ),
                ));
                rejected = true;
                continue;
            };
            if p.binders != field_tys.len() {
                self.diags.push(
                    Diagnostic::error(
                        codes::VARIANT_ARITY,
                        p.span,
                        format!(
                            "variant `{}` has {} payload field(s), but the pattern binds {}",
                            p.variant,
                            field_tys.len(),
                            p.binders
                        ),
                    )
                    .with_note("in an arm with alternatives, write `_` for each payload field"),
                );
            }
            if covered[idx as usize] {
                let mut d = Diagnostic::error(
                    codes::DUPLICATE_MATCH_ARM,
                    p.span,
                    format!("variant `{}` is already covered", p.variant),
                );
                if let Some(prev) = first_arm[idx as usize] {
                    d = d.with_label(prev, "first arm covering this variant");
                }
                self.diags.push(d);
                continue;
            }
            first_arm[idx as usize] = Some(p.span);
            covered[idx as usize] = true;
            idxs.push(idx);
        }
        if rejected {
            // The arm meant to cover a variant it could not name; listing
            // the variants still missing would describe that mistake again.
            *hide_missing = true;
        }
        self.push_scope();
        let body = self.check_block(&arm.body);
        self.pop_scope();
        let (&variant, also) = idxs.split_first()?;
        Some(crate::tast::TMatchArm {
            variant,
            wildcard: false,
            binders: Vec::new(),
            binder_names: Vec::new(),
            body,
            also: also.to_vec(),
            binds_nothing: true,
        })
    }

    /// A `_ =>` arm (ADR 0172): it covers every variant not yet covered and
    /// binds nothing. A `_` that covers no variant is `E0703`, like an arm
    /// repeating a variant; `_(...)` with binders is `E0704`.
    #[inline(never)]
    fn check_wildcard_arm(
        &mut self,
        arm: &cave_syntax::ast::MatchArm,
        covered: &mut [bool],
        first_arm: &[Option<cave_diagnostics::Span>],
    ) -> Option<crate::tast::TMatchArm> {
        if !arm.binders.is_empty() {
            self.diags.push(
                Diagnostic::error(
                    codes::VARIANT_ARITY,
                    arm.variant_span,
                    "a `_` arm matches any variant and binds nothing; it takes no `(...)`",
                )
                .with_note("to use a payload, write an arm for that variant: `Some(v) => { ... }`"),
            );
        }
        if covered.iter().all(|&c| c) {
            let mut d = Diagnostic::error(
                codes::DUPLICATE_MATCH_ARM,
                arm.variant_span,
                "the `_` arm covers no variant: every variant is already covered",
            )
            .with_note("remove the `_` arm");
            if let Some(Some(last)) = first_arm.iter().rev().find(|s| s.is_some()) {
                d = d.with_label(*last, "the variants are covered by the arms above");
            }
            self.diags.push(d);
        }
        covered.iter_mut().for_each(|c| *c = true);
        self.push_scope();
        let body = self.check_block(&arm.body);
        self.pop_scope();
        Some(crate::tast::TMatchArm {
            variant: 0,
            wildcard: true,
            binders: Vec::new(),
            binder_names: Vec::new(),
            body,
            also: Vec::new(),
            binds_nothing: false,
        })
    }

    fn check_match(
        &mut self,
        subject: &Expr,
        arms: &[cave_syntax::ast::MatchArm],
        span: Span,
    ) -> TStmt {
        // A `match` consumes its subject by value (ADR 0018/0022): a move-only
        // enum subject is moved in (and its active payload moves to the arm
        // binders); a copyable enum is copied. `as_value` makes that choice.
        let tsubj = self.check_expr(subject, None);
        // `"HELO" =>` was reported by the parser with what to write instead.
        // On a text subject (`str`, `bytes`, a reference to one) E0700 would
        // describe the same mistake; another subject (a struct, `f64`) is a
        // second mistake and keeps its error (review of 944892e).
        if string_pattern_in(arms) && text_ty(&tsubj.ty) {
            self.match_subject_failed = true;
            return TStmt::Expr(self.err_expr(span));
        }
        let shown = match &subject.kind {
            ExprKind::Name(name) => name.clone(),
            ExprKind::Deref(inner) => match &inner.kind {
                ExprKind::Name(name) => name.clone(),
                _ => "r".to_string(),
            },
            _ => "r".to_string(),
        };
        // ADR 0148: `match *r` on an owning enum would move it out of its
        // owner. Say so in `match` terms rather than as a bare move.
        if let TExprKind::Place(p) = &tsubj.kind {
            if matches!(p.root, TPlaceRoot::Deref(_)) && self.enums.is_move_only(&tsubj.ty) {
                self.diags.push(
                    Diagnostic::error(
                        codes::MOVE_OUT_OF_REFERENCE,
                        subject.span,
                        format!(
                            "cannot match `{}` through a reference: it owns data",
                            tsubj.ty
                        ),
                    )
                    .with_note(
                        "a `match` takes its subject by value, which would move the enum \
                         out of its owner; match it in the function that owns it, and pass on \
                         what the arms compute (a copyable kind, a length, a reference to a \
                         payload you keep there)",
                    ),
                );
                self.match_subject_failed = true;
                return TStmt::Expr(self.err_expr(span));
            }
        }
        let tsubj = self.as_value(tsubj);
        // ADR 0227: an integer or `bool` subject is matched against literals.
        if tsubj.ty.is_int() || tsubj.ty == Ty::Bool {
            return self.check_literal_match(tsubj, arms, span);
        }
        let enum_name = match &tsubj.ty {
            Ty::Enum(n) => n.clone(),
            Ty::Error => {
                self.match_subject_failed = true;
                return TStmt::Expr(self.err_expr(span));
            }
            other => {
                let mut d = Diagnostic::error(
                    codes::NOT_AN_ENUM,
                    subject.span,
                    format!("`match` requires an enum, an integer or `bool`, found `{other}`"),
                );
                if text_ty(other) {
                    d = d.with_note(text_match_note(other, &subject.kind));
                }
                if let Ty::Ref { inner, .. } = other {
                    if inner.is_int() || **inner == Ty::Bool {
                        d = d.with_note(format!(
                            "`{shown}` is a reference: match the value behind it with `match *{shown}`"
                        ));
                    }
                    if matches!(**inner, Ty::Enum(_)) {
                        d = d.with_note(if self.enums.is_move_only(inner) {
                            format!(
                                "`{shown}` is a reference to an enum that owns data, and a `match` \
                                 takes its subject by value: match it in the function that owns \
                                 it, and pass on what the arms compute"
                            )
                        } else {
                            format!(
                                "`{shown}` is a reference to a copyable enum: match the value \
                                 behind it with `match *{shown}`"
                            )
                        });
                    }
                }
                self.diags.push(d);
                self.match_subject_failed = true;
                return TStmt::Expr(self.err_expr(span));
            }
        };
        let def = self.enums.get(&enum_name).cloned().expect("enum def");
        let mut covered = vec![false; def.variants.len()];
        // Span of the first arm covering each variant, for E0703's related label.
        let mut first_arm: Vec<Option<cave_diagnostics::Span>> = vec![None; def.variants.len()];
        // An arm the parser recovered from a nested pattern has an emptied
        // body; "may finish without returning" would describe that, not the
        // program (as for a failed subject, ADR 0133).
        if arms.iter().any(|a| a.recovered) {
            self.match_subject_failed = true;
        }
        let mut tarms = Vec::new();
        // The `_` arm, once seen (ADR 0172): every later arm is unreachable.
        let mut wildcard: Option<cave_diagnostics::Span> = None;
        let mut hide_missing = false;
        let mut unknown_arm = false;
        for arm in arms {
            if let Some(w) = wildcard {
                self.diags.push(
                    Diagnostic::error(
                        codes::DUPLICATE_MATCH_ARM,
                        arm.variant_span,
                        "this arm is unreachable: the `_` arm above already covers every remaining variant",
                    )
                    .with_label(w, "the `_` arm")
                    .with_note("a `_` arm must be the last arm of a `match`"),
                );
                continue;
            }
            if !arm.alternatives.is_empty() && arm.variant == "_" {
                // `_ | A =>`: reported by the parser. Not a catch-all, so the
                // arms after it are not "unreachable"; coverage is hidden.
                hide_missing = true;
                self.push_scope();
                let _ = self.check_block(&arm.body);
                self.pop_scope();
                continue;
            }
            if !arm.alternatives.is_empty() {
                if let Some(t) = self.check_enum_alternatives_arm(
                    arm,
                    &enum_name,
                    &def,
                    &mut covered,
                    &mut first_arm,
                    &mut hide_missing,
                ) {
                    tarms.push(t);
                }
                continue;
            }
            if arm.literal.is_some() {
                // A literal the lexer already rejected (E0003) is not quoted
                // again as the value it recovered to. A string pattern was
                // reported by the parser; the variant it was meant to cover is
                // unknown, so coverage is not reported either.
                if arm.recovered {
                    if string_pattern_in(std::slice::from_ref(arm)) {
                        hide_missing = true;
                    }
                    self.push_scope();
                    let _ = self.check_block(&arm.body);
                    self.pop_scope();
                    continue;
                }
                self.diags.push(Diagnostic::error(
                    codes::TYPE_MISMATCH,
                    arm.variant_span,
                    format!(
                        "expected a variant of enum `{}`, found the literal `{}`",
                        display_name(&enum_name),
                        arm.variant
                    ),
                ));
                self.push_scope();
                let _ = self.check_block(&arm.body);
                self.pop_scope();
                continue;
            }
            if arm.variant == "_" {
                if let Some(t) = self.check_wildcard_arm(arm, &mut covered, &first_arm) {
                    tarms.push(t);
                }
                wildcard = Some(arm.variant_span);
                continue;
            }
            let Some((idx, field_tys)) = def.variant(&arm.variant) else {
                let names: Vec<&str> = def.variants.iter().map(|v| v.name.as_str()).collect();
                let d = Diagnostic::error(
                    codes::UNKNOWN_VARIANT,
                    arm.variant_span,
                    format!(
                        "enum `{}` has no variant `{}`",
                        display_name(&enum_name),
                        arm.variant
                    ),
                );
                // A generic enum's instance (`Option__G3_i32`) shows its base.
                let shown = self.enum_base.get(&enum_name).unwrap_or(&enum_name);
                let d = unknown_variant_notes(d, shown, &arm.variant, &names, false);
                self.diags.push(d);
                unknown_arm = true;
                continue;
            };
            let field_tys: Vec<Ty> = field_tys.to_vec();
            if covered[idx as usize] {
                let mut d = Diagnostic::error(
                    codes::DUPLICATE_MATCH_ARM,
                    arm.variant_span,
                    format!("variant `{}` is already covered", arm.variant),
                );
                if let Some(prev) = first_arm[idx as usize] {
                    d = d.with_label(prev, "first arm covering this variant");
                }
                self.diags.push(d);
            } else {
                first_arm[idx as usize] = Some(arm.variant_span);
            }
            covered[idx as usize] = true;
            if arm.binders.len() != field_tys.len() {
                self.diags.push(Diagnostic::error(
                    codes::VARIANT_ARITY,
                    arm.variant_span,
                    format!(
                        "variant `{}` has {} payload field(s), but the pattern binds {}",
                        arm.variant,
                        field_tys.len(),
                        arm.binders.len()
                    ),
                ));
            }
            // Bind payload fields positionally in the arm's scope, then check
            // the body (which opens a nested scope).
            self.push_scope();
            let mut binders = Vec::new();
            let mut binder_names = Vec::new();
            for (i, (bname, bspan)) in arm.binders.iter().enumerate() {
                let bty = field_tys.get(i).cloned().unwrap_or(Ty::Error);
                let id = self.declare(bname, bty.clone(), false, *bspan);
                self.pattern_decls.insert(*bspan);
                binders.push((id, bty));
                binder_names.push(bname.clone());
            }
            let body = self.check_block(&arm.body);
            self.pop_scope();
            tarms.push(crate::tast::TMatchArm {
                variant: idx,
                wildcard: false,
                binders,
                binder_names,
                body,
                also: Vec::new(),
                binds_nothing: false,
            });
        }
        let missing: Vec<String> = def
            .variants
            .iter()
            .enumerate()
            .filter(|(i, _)| !covered[*i])
            .map(|(_, v)| v.name.clone())
            .collect();
        // An arm written `A | B =>` or with a guard was reported by the
        // parser; the variants it meant to cover are not listed again.
        // An arm naming no variant was reported with the list of variants;
        // it is most likely a misspelling of a missing one, so no second
        // error for the same arm.
        if !missing.is_empty()
            && !hide_missing
            && !arms.iter().any(|a| a.unsupported_tail)
            && !unknown_arm
        {
            // Show the arm(s) to add, with `_` for each payload value. A note,
            // not a fix: what each arm should do is the author's decision
            // (A2 evaluation, 2026-12).
            let arms: Vec<String> = def
                .variants
                .iter()
                .enumerate()
                .filter(|(i, _)| !covered[*i])
                .map(|(_, v)| {
                    if v.fields.is_empty() {
                        format!("`{} => {{ ... }}`", v.name)
                    } else {
                        let blanks = vec!["_"; v.fields.len()].join(", ");
                        format!("`{}({blanks}) => {{ ... }}`", v.name)
                    }
                })
                .collect();
            self.diags.push(
                Diagnostic::error(
                    codes::MATCH_NOT_EXHAUSTIVE,
                    span,
                    format!(
                        "non-exhaustive `match` on `{}`: missing variant(s) {}",
                        display_name(&enum_name),
                        missing.join(", ")
                    ),
                )
                .with_note(format!(
                    "add an arm for each missing variant: {}",
                    arms.join(", ")
                )),
            );
        }
        TStmt::Match {
            subject: tsubj,
            enum_name,
            arms: tarms,
        }
    }

    /// `match` on an integer or `bool` (ADR 0227). Each arm is a literal of
    /// the subject's type or the final `_`. Lowered to a hidden binding that
    /// holds the subject, evaluated once, and an `if`/`else if` chain that
    /// compares it with each literal in order; the `_` arm, or the last arm
    /// when the literals cover every value, is the final `else`.
    ///
    /// The arm bodies recurse through this frame, so everything that builds
    /// a diagnostic or the chain lives in helpers that are not inlined.
    #[inline(never)]
    fn check_literal_match(
        &mut self,
        tsubj: TExpr,
        arms: &[cave_syntax::ast::MatchArm],
        span: Span,
    ) -> TStmt {
        let ty = tsubj.ty.clone();
        self.push_scope();
        // A name no source can spell, so the arms cannot refer to it.
        let id = self.declare("match subject", ty.clone(), false, tsubj.span);
        let mut seen: Vec<(PatLiteral, Span)> = Vec::new();
        let mut wildcard: Option<Span> = None;
        let mut tests: Vec<(Vec<PatLiteral>, TBlock)> = Vec::new();
        let mut otherwise: Option<TBlock> = None;
        // An arm whose pattern was rejected and might have covered values:
        // coverage and the missing-return check would only describe that
        // error again. A redundant arm (a repeat, after `_`) covers nothing
        // and does not count.
        let mut failed = arms.iter().any(|a| a.recovered);
        for arm in arms {
            let pats = arm_patterns(arm);
            let mut lits: Vec<PatLiteral> = Vec::new();
            let mut is_wildcard = false;
            if wildcard.is_some() || arm.recovered {
                // After `_` the whole arm is unreachable: one error, for
                // its first pattern.
                if let ArmPattern::Rejected =
                    self.literal_arm_pattern(&pats[0], arm.recovered, &ty, &seen, wildcard)
                {
                    failed = true;
                }
            } else {
                for p in &pats {
                    match self.literal_arm_pattern(p, false, &ty, &seen, wildcard) {
                        ArmPattern::Literal(lit) => {
                            // Seen at once, so a repeat within the arm
                            // (`1 | 1`) is reported like one across arms.
                            seen.push((lit, p.span));
                            lits.push(lit);
                        }
                        ArmPattern::Wildcard => is_wildcard = true,
                        ArmPattern::Rejected => failed = true,
                        ArmPattern::Redundant => {}
                    }
                }
            }
            self.push_scope();
            // A rejected pattern's names (`n =>`, `1 | n =>`, `S(a, b) =>`,
            // `_(z) =>`) are bound, so the arm's uses add nothing to its
            // one error.
            // A constant's name (ADR 0238) is not bound: in the body it is
            // still the constant.
            for p in pats.iter().filter(|_| !is_wildcard) {
                if p.literal.is_none()
                    && p.variant != "_"
                    && p.binders == 0
                    && !self.const_refs.contains_key(&(p.span.start, p.span.end))
                {
                    self.declare(p.variant, ty.clone(), false, p.span);
                }
            }
            if lits.is_empty() {
                for (b, bs) in &arm.binders {
                    self.declare(b, Ty::Error, false, *bs);
                }
            }
            let body = self.check_block(&arm.body);
            self.pop_scope();
            if is_wildcard {
                wildcard = Some(arm.variant_span);
                otherwise = Some(body);
            } else if !lits.is_empty() {
                tests.push((lits, body));
            }
        }
        if failed {
            self.match_subject_failed = true;
        } else if otherwise.is_none() && !literal_values_covered(&ty, &seen) {
            self.report_literal_match_not_exhaustive(&ty, &seen, span);
        }
        self.pop_scope();
        literal_match_chain(id, tsubj, tests, otherwise, span)
    }

    /// A constant's name as a pattern on a literal `match` (ADR 0238): its
    /// value, `Err` after reporting a mismatch, `None` when the name is not
    /// a constant here.
    #[inline(never)]
    fn const_pattern(&mut self, arm: &PatView<'_>, ty: &Ty) -> Option<Result<PatLiteral, ()>> {
        if arm.binders != 0 || arm.variant == "_" {
            return None;
        }
        let q = self
            .const_refs
            .get(&(arm.span.start, arm.span.end))?
            .clone();
        // A local of the same name hides the constant, as in an expression;
        // a local is never a pattern.
        if self.lookup(arm.variant).is_some() {
            self.diags.push(
                Diagnostic::error(
                    codes::TYPE_MISMATCH,
                    arm.span,
                    format!(
                        "`{}` is a local variable here, which hides the constant `{}`; a pattern is a literal, a constant or `_`",
                        arm.variant,
                        source_name(&q)
                    ),
                )
                .with_note("rename the local to use the constant as a pattern"),
            );
            return Some(Err(()));
        }
        let Some((kind, cty)) = self.const_value(&q, arm.span) else {
            // Reported at the constant's declaration.
            return Some(Err(()));
        };
        let lit = match kind {
            TExprKind::Int(v) if cty == *ty => PatLiteral::Int(v),
            TExprKind::Bool(b) if cty == *ty => PatLiteral::Bool(b),
            _ => {
                let mut d = Diagnostic::error(
                    codes::TYPE_MISMATCH,
                    arm.span,
                    format!(
                        "constant `{}` has type `{cty}`, but this `match` is on `{ty}`",
                        source_name(&q)
                    ),
                );
                if cty == Ty::F64 {
                    d = d.with_note("an `f64` is not a pattern; compare with `==` in an `if`");
                }
                self.diags.push(d);
                return Some(Err(()));
            }
        };
        Some(Ok(lit))
    }

    /// Classify one arm of a literal `match` and report what is wrong with
    /// its pattern (ADR 0227).
    #[inline(never)]
    fn literal_arm_pattern(
        &mut self,
        arm: &PatView<'_>,
        recovered: bool,
        ty: &Ty,
        seen: &[(PatLiteral, Span)],
        wildcard: Option<Span>,
    ) -> ArmPattern {
        if recovered || arm.recovered {
            // Already reported by the lexer or parser.
            return ArmPattern::Rejected;
        }
        if let Some(w) = wildcard {
            self.diags.push(
                Diagnostic::error(
                    codes::DUPLICATE_MATCH_ARM,
                    arm.span,
                    "this arm is unreachable: the `_` arm above already covers every remaining value",
                )
                .with_label(w, "the `_` arm")
                .with_note("a `_` arm must be the last arm of a `match`"),
            );
            return ArmPattern::Redundant;
        }
        let const_lit = match arm.literal {
            Some(_) => None,
            None => self.const_pattern(arm, ty),
        };
        if let Some(Err(())) = const_lit {
            return ArmPattern::Rejected;
        }
        let Some(lit) = arm.literal.or(const_lit.and_then(Result::ok)) else {
            if arm.variant == "_" {
                if arm.binders != 0 {
                    self.diags.push(Diagnostic::error(
                        codes::VARIANT_ARITY,
                        arm.span,
                        "a `_` arm matches any value and binds nothing; it takes no `(...)`",
                    ));
                    // Still a catch-all for coverage.
                    return ArmPattern::Wildcard;
                }
                if literal_values_covered(ty, seen) {
                    let mut d = Diagnostic::error(
                        codes::DUPLICATE_MATCH_ARM,
                        arm.span,
                        format!(
                            "the `_` arm covers no value: every `{ty}` value is already covered"
                        ),
                    )
                    .with_note("remove the `_` arm");
                    if let Some((_, last)) = seen.last() {
                        d = d.with_label(*last, "the values are covered by the arms above");
                    }
                    self.diags.push(d);
                    return ArmPattern::Redundant;
                }
                return ArmPattern::Wildcard;
            }
            // `m::NAME =>` was reported by the parser (a pattern names the
            // variant alone); one error.
            if self.diags.iter().any(|d| {
                d.id == codes::UNEXPECTED_TOKEN
                    && d.primary.start <= arm.span.start
                    && arm.span.end <= d.primary.end
            }) {
                return ArmPattern::Rejected;
            }
            self.diags.push(
                Diagnostic::error(
                    codes::TYPE_MISMATCH,
                    arm.span,
                    format!("a pattern on `{ty}` is a literal or `_`, found `{}`", arm.variant),
                )
                .with_note(
                    "write `_ =>` to match every other value; the arm can use the `match` subject itself",
                ),
            );
            return ArmPattern::Rejected;
        };
        match (lit, ty) {
            (PatLiteral::Bool(_), Ty::Bool) => {}
            (PatLiteral::Int(v), t) if t.is_int() => {
                let (min, max) = int_range(t);
                if v < min || v > max {
                    self.diags.push(
                        Diagnostic::error(
                            codes::INT_OUT_OF_RANGE,
                            arm.span,
                            format!(
                                "integer literal `{}` is out of range for type `{t}`",
                                arm.variant
                            ),
                        )
                        .with_note(format!("a `{t}` is between {min} and {max}")),
                    );
                    return ArmPattern::Rejected;
                }
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    codes::TYPE_MISMATCH,
                    arm.span,
                    if *ty == Ty::Bool {
                        format!("expected `true` or `false`, found `{}`", arm.variant)
                    } else {
                        format!(
                            "expected an integer pattern of type `{ty}`, found `{}`",
                            arm.variant
                        )
                    },
                ));
                return ArmPattern::Rejected;
            }
        }
        if let Some((_, prev)) = seen.iter().find(|(l, _)| *l == lit) {
            self.diags.push(
                Diagnostic::error(
                    codes::DUPLICATE_MATCH_ARM,
                    arm.span,
                    format!("value `{}` is already covered", arm.variant),
                )
                .with_label(*prev, "first arm covering this value"),
            );
            return ArmPattern::Redundant;
        }
        ArmPattern::Literal(lit)
    }

    #[inline(never)]
    fn report_literal_match_not_exhaustive(
        &mut self,
        ty: &Ty,
        seen: &[(PatLiteral, Span)],
        span: Span,
    ) {
        let msg = if *ty == Ty::Bool {
            let has = |b| seen.iter().any(|(l, _)| *l == PatLiteral::Bool(b));
            let missing = match (has(true), has(false)) {
                (true, _) => "false",
                (_, true) => "true",
                _ => "true, false",
            };
            format!("non-exhaustive `match` on `bool`: missing {missing}")
        } else {
            format!("non-exhaustive `match` on `{ty}`: not every value has an arm")
        };
        self.diags.push(
            Diagnostic::error(codes::MATCH_NOT_EXHAUSTIVE, span, msg)
                .with_note("add a final `_ => { ... }` arm for the remaining values"),
        );
    }

    fn check_variant_new(
        &mut self,
        enum_name: &str,
        variant: &str,
        variant_span: Span,
        args: &[Expr],
        span: Span,
        expected: Option<Ty>,
    ) -> TExpr {
        // A generic enum (ADR 0019) is instantiated from the payload arguments
        // or the expected type before the concrete variant is constructed.
        if self.generic_enums.contains_key(enum_name) {
            let start = self.diags.len();
            let e = self.check_generic_variant_new(
                enum_name,
                variant,
                variant_span,
                args,
                span,
                expected,
            );
            // Inference checks each argument, and the concrete check checks
            // it again: report each finding once.
            self.diags.drop_repeats_since(start);
            return e;
        }
        let Some(def) = self.enums.get(enum_name).cloned() else {
            if !self.failed_items.contains(enum_name) {
                self.diags.push(Diagnostic::error(
                    codes::UNKNOWN_TYPE,
                    variant_span,
                    format!("unknown enum `{}`", display_name(enum_name)),
                ));
            }
            for a in args {
                let _ = self.check_expr(a, None);
            }
            return self.err_expr(span);
        };
        let Some((idx, field_tys)) = def.variant(variant) else {
            let names: Vec<&str> = def.variants.iter().map(|v| v.name.as_str()).collect();
            let d = Diagnostic::error(
                codes::UNKNOWN_VARIANT,
                variant_span,
                format!(
                    "enum `{}` has no variant `{variant}`",
                    display_name(enum_name)
                ),
            );
            let d = unknown_variant_notes(d, enum_name, variant, &names, true);
            self.diags.push(d);
            for a in args {
                let _ = self.check_expr(a, None);
            }
            return self.err_expr(span);
        };
        let field_tys: Vec<Ty> = field_tys.to_vec();
        if args.len() != field_tys.len() {
            self.diags.push(Diagnostic::error(
                codes::VARIANT_ARITY,
                variant_span,
                format!(
                    "variant `{}::{variant}` takes {} payload field(s), but {} were given",
                    display_name(enum_name),
                    field_tys.len(),
                    args.len()
                ),
            ));
        }
        let mut fields = Vec::new();
        for (i, a) in args.iter().enumerate() {
            let want = field_tys.get(i).cloned();
            let ta = self.check_expr(a, want.clone());
            // Construction moves an owning payload into the enum (ADR 0022).
            let ta = self.as_value(ta);
            if let Some(w) = want {
                self.expect_ty(&ta, &w, a.span, codes::TYPE_MISMATCH, "this payload field");
            }
            fields.push(ta);
        }
        TExpr {
            kind: TExprKind::MakeEnum {
                enum_name: enum_name.to_string(),
                variant: idx,
                fields,
            },
            ty: Ty::Enum(enum_name.to_string()),
            span,
        }
    }

    // ----- generics (ADR 0019) ------------------------------------------

    /// Build (once) and return the concrete enum instance `base<args...>`.
    fn instantiate_enum(&mut self, base: &str, args: &[Ty], span: Span) -> Ty {
        let Some(tmpl) = self.generic_enums.get(base) else {
            self.diags.push(Diagnostic::error(
                codes::TYPE_ARG_COUNT,
                span,
                format!("type `{base}` is not generic and takes no type arguments"),
            ));
            return Ty::Error;
        };
        let params = tmpl.params.clone();
        let variants_raw = tmpl.variants.clone();
        if args.len() != params.len() {
            self.diags.push(Diagnostic::error(
                codes::TYPE_ARG_COUNT,
                span,
                format!(
                    "generic type `{base}` takes {} type argument(s), but {} were given",
                    params.len(),
                    args.len()
                ),
            ));
            return Ty::Error;
        }
        // Enum type arguments may be owning (move-only) now (ADR 0022), but a
        // reference cannot be stored in an enum payload (it could escape).
        for a in args {
            self.reject_reference_type_arg(a, span);
        }
        // An array of owning elements has no drop glue, so as a payload the
        // enum's destructor called one that was never emitted: `check` said
        // ok and the C compiler failed (review of 233c28d).
        for a in args {
            if let Ty::Array(..) = a {
                if self.enums.is_move_only(a) {
                    self.diags.push(
                        Diagnostic::error(
                            codes::SEQ_IN_AGGREGATE,
                            span,
                            format!(
                                "an array of owning elements `{a}` cannot be the payload of enum `{base}`"
                            ),
                        )
                        .with_note(
                            "an array has no element destructors; hold owning values in a \
                             sequence (`seq_new()` and `push`)",
                        ),
                    );
                    return Ty::Error;
                }
            }
        }
        let inst = mono_name(base, args);
        if self.enum_done.contains(&inst) {
            return Ty::Enum(inst);
        }
        // Polymorphic recursion (`enum Grow<T> { More(Grow<[T]>), Done(T) }`)
        // would instantiate forever and overflow the compiler's stack
        // (review of 1ab8e73); the depth limit is shared with structs.
        if self.struct_inst_depth >= 32 {
            self.diags.push(Diagnostic::error(
                codes::TYPE_ARG_COUNT,
                span,
                format!(
                    "generic enum `{}` is instantiated at ever-deeper types; its payloads \
                     must not use it at a larger type argument",
                    display_name(base)
                ),
            ));
            self.inst_runaway = true;
            return Ty::Error;
        }
        self.enum_done.insert(inst.clone());
        self.enum_args.insert(inst.clone(), args.to_vec());
        self.enum_base.insert(inst.clone(), base.to_string());
        self.type_decl_spans.entry(inst.clone()).or_insert(span);

        let mut subst = HashMap::new();
        for (p, a) in params.iter().zip(args) {
            subst.insert(p.clone(), a.clone());
        }
        let saved = std::mem::replace(&mut self.type_subst, subst);
        self.struct_inst_depth += 1;
        let mut variants = Vec::new();
        for (vname, ftys) in &variants_raw {
            let mut fields = Vec::new();
            for fty in ftys {
                // Payloads may be owning (ADR 0022); EnumPayload allows
                // `str`/`[T]`/nested enums and rejects references.
                let ty = self.resolve_type(fty, TyCtx::EnumPayload);
                fields.push(ty);
            }
            variants.push(VariantDef {
                name: vname.clone(),
                fields,
            });
        }
        self.struct_inst_depth -= 1;
        self.type_subst = saved;

        let inserted = self.enums.insert(EnumDef {
            name: inst.clone(),
            variants,
        });
        if self.inst_runaway {
            // Already reported at the depth limit; unwind quietly.
            if self.struct_inst_depth == 0 {
                self.inst_runaway = false;
            }
            return Ty::Error;
        }
        if inserted && self.report_type_cycle(&inst, Some(span)) {
            return Ty::Error;
        }
        if !inserted {
            self.diags.push(Diagnostic::error(
                codes::DUPLICATE_DEF,
                span,
                format!(
                    "generic instance name `{}` collides with an existing type",
                    display_name(&inst)
                ),
            ));
        }
        Ty::Enum(inst)
    }

    /// Build (once) and return the concrete struct instance `base<args...>`
    /// (ADR 0182). The instance is an ordinary struct named like an enum
    /// instance (`lib::Pair__Gi32`), so the IR and backends are unchanged.
    fn instantiate_struct(&mut self, base: &str, args: &[Ty], span: Span) -> Ty {
        let params = self.generic_structs[base].params.clone();
        let fields_raw = self.generic_structs[base].fields.clone();
        if args.len() != params.len() {
            self.diags.push(Diagnostic::error(
                codes::TYPE_ARG_COUNT,
                span,
                format!(
                    "generic type `{}` takes {} type argument(s), but {} were given",
                    display_name(base),
                    params.len(),
                    args.len()
                ),
            ));
            return Ty::Error;
        }
        // A struct cannot hold a reference (ADR 0007), and an array of owning
        // elements has no element destructors (as for enum payloads).
        for a in args {
            if ty_contains_ref(a) {
                self.diags.push(Diagnostic::error(
                    codes::REF_IN_AGGREGATE,
                    span,
                    format!(
                        "a reference or slice type argument `{a}` cannot be stored in a struct field"
                    ),
                ));
                return Ty::Error;
            }
            if let Ty::Array(..) = a {
                if self.enums.is_move_only(a) {
                    self.diags.push(Diagnostic::error(
                        codes::SEQ_IN_AGGREGATE,
                        span,
                        format!(
                            "an array of owning elements `{a}` cannot be a field of struct `{}`",
                            display_name(base)
                        ),
                    ));
                    return Ty::Error;
                }
            }
        }
        let inst = mono_name(base, args);
        if self.struct_args.contains_key(&inst) {
            // An instance already rejected (recursive, or a name collision)
            // stays an error, without a second report.
            if self.struct_bad.contains(&inst) {
                return Ty::Error;
            }
            return Ty::Struct(inst);
        }
        if self.struct_inst_depth >= 32 {
            self.diags.push(Diagnostic::error(
                codes::TYPE_ARG_COUNT,
                span,
                format!(
                    "generic struct `{}` is instantiated at ever-deeper types; its fields \
                     must not use it at a larger type argument",
                    display_name(base)
                ),
            ));
            self.inst_runaway = true;
            return Ty::Error;
        }
        self.struct_args.insert(inst.clone(), args.to_vec());
        self.struct_base.insert(inst.clone(), base.to_string());
        // Where an instance is first used is where its E0313 points.
        self.type_decl_spans.entry(inst.clone()).or_insert(span);
        let mut subst = HashMap::new();
        for (p, a) in params.iter().zip(args) {
            subst.insert(p.clone(), a.clone());
        }
        let saved = std::mem::replace(&mut self.type_subst, subst);
        self.struct_inst_depth += 1;
        let mut fields = Vec::new();
        for (name, fty) in &fields_raw {
            let ty = self.resolve_type(fty, TyCtx::Field);
            fields.push(FieldDef {
                name: name.clone(),
                ty,
            });
        }
        self.struct_inst_depth -= 1;
        self.type_subst = saved;
        if self.inst_runaway && self.struct_inst_depth == 0 {
            self.inst_runaway = false;
        }
        if self.structs.contains(&inst) || self.struct_names.contains(&inst) {
            self.struct_bad.insert(inst.clone());
            self.diags.push(Diagnostic::error(
                codes::DUPLICATE_DEF,
                span,
                format!(
                    "generic instance name `{}` collides with an existing type",
                    display_name(&inst)
                ),
            ));
            return Ty::Error;
        }
        self.structs.insert(StructDef {
            name: inst.clone(),
            fields,
        });
        // A value cannot contain itself (E0313), checked for each instance
        // as `check_types_acyclic` does for declared types.
        if self.report_type_cycle(&inst, Some(span)) {
            self.struct_bad.insert(inst.clone());
            return Ty::Error;
        }
        // The move/drop oracle needs the instance's fields (ADR 0038).
        self.enums.set_struct_fields(&self.structs);
        Ty::Struct(inst)
    }

    /// Reject a *reference* type argument to a generic enum (ADR 0022): owning
    /// payloads are allowed, but a reference could outlive the enum.
    fn reject_reference_type_arg(&mut self, ty: &Ty, span: Span) {
        if ty.is_ref() {
            self.diags.push(Diagnostic::error(
                codes::REF_IN_AGGREGATE,
                span,
                format!("a reference type argument `{ty}` cannot be stored in an enum payload"),
            ));
        }
    }

    /// Like `contains_error`, but also looks inside a generic enum
    /// instance's type arguments (`Option<<error>>`; review AA1).
    fn has_error(&self, t: &Ty) -> bool {
        match t {
            Ty::Error => true,
            Ty::Ref { inner, .. } => self.has_error(inner),
            Ty::Array(e, _) | Ty::Seq(e) => self.has_error(e),
            Ty::Enum(inst) => self
                .enum_args
                .get(inst)
                .is_some_and(|args| args.iter().any(|a| self.has_error(a))),
            Ty::Struct(inst) => self
                .struct_args
                .get(inst)
                .is_some_and(|args| args.iter().any(|a| self.has_error(a))),
            _ => false,
        }
    }

    /// Match a declared (parameterized) type against a concrete type, binding
    /// each parameter in `params` the first time it is seen.
    fn unify_texpr(
        &mut self,
        decl: &TypeExpr,
        actual: &Ty,
        params: &[String],
        subst: &mut HashMap<String, Ty>,
        span: Span,
    ) {
        match &decl.kind {
            TypeExprKind::Name(n) if params.iter().any(|p| p == n) => match subst.get(n) {
                // An argument that failed to type (already reported) bound
                // `n` to an error type: take this argument's type instead of
                // reporting `<error>` as a conflict.
                Some(prev) if self.has_error(prev) && !self.has_error(actual) => {
                    subst.insert(n.clone(), actual.clone());
                }
                Some(prev) if prev != actual && !self.has_error(actual) => {
                    self.diags
                        .push(Diagnostic::error(codes::CONFLICTING_TYPE_ARG, span, {
                            let (p, a) = distinct_ty_names(prev, actual);
                            format!("type parameter `{n}` is used as both {p} and {a}")
                        }));
                }
                None => {
                    subst.insert(n.clone(), actual.clone());
                }
                _ => {}
            },
            TypeExprKind::Name(_) | TypeExprKind::Qualified { .. } => {}
            TypeExprKind::App { args, .. } => {
                let actual_args = match actual {
                    Ty::Enum(inst) => self.enum_args.get(inst).cloned(),
                    Ty::Struct(inst) => self.struct_args.get(inst).cloned(),
                    _ => None,
                };
                if let Some(eargs) = actual_args {
                    for (da, aa) in args.iter().zip(&eargs) {
                        self.unify_texpr(da, aa, params, subst, span);
                    }
                }
            }
            TypeExprKind::Seq(e) => {
                if let Ty::Seq(inner) = actual {
                    self.unify_texpr(e, inner, params, subst, span);
                }
            }
            TypeExprKind::Array(e, _) | TypeExprKind::ArrayNamed(e, ..) => {
                if let Ty::Array(inner, _) = actual {
                    self.unify_texpr(e, inner, params, subst, span);
                }
            }
            TypeExprKind::Ref { inner, .. } => {
                if let Ty::Ref { inner: ai, .. } = actual {
                    self.unify_texpr(inner, ai, params, subst, span);
                }
            }
        }
    }

    fn check_generic_variant_new(
        &mut self,
        base: &str,
        variant: &str,
        variant_span: Span,
        args: &[Expr],
        span: Span,
        expected: Option<Ty>,
    ) -> TExpr {
        let tmpl_params = self.generic_enums[base].params.clone();
        let Some((_, payload)) = self.generic_enums[base]
            .variants
            .iter()
            .find(|(n, _)| n == variant)
            .map(|(_, f)| (variant, f.clone()))
        else {
            let names: Vec<String> = self.generic_enums[base]
                .variants
                .iter()
                .map(|(n, _)| n.clone())
                .collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let d = Diagnostic::error(
                codes::UNKNOWN_VARIANT,
                variant_span,
                format!("enum `{base}` has no variant `{variant}`"),
            );
            let d = unknown_variant_notes(d, base, variant, &names, true);
            self.diags.push(d);
            for a in args {
                let _ = self.check_expr(a, None);
            }
            return self.err_expr(span);
        };

        // Infer the type arguments: prefer the expected type when it is an
        // instance of this base; otherwise infer from the payload arguments.
        let mut subst: HashMap<String, Ty> = HashMap::new();
        let from_expected = match &expected {
            Some(Ty::Enum(inst)) => match self.enum_args.get(inst).cloned() {
                Some(eargs) if mono_name(base, &eargs) == *inst => {
                    for (p, a) in tmpl_params.iter().zip(&eargs) {
                        subst.insert(p.clone(), a.clone());
                    }
                    true
                }
                _ => false,
            },
            _ => false,
        };
        if !from_expected {
            for (i, a) in args.iter().enumerate() {
                let ta = self.check_expr(a, None);
                if let Some(decl) = payload.get(i) {
                    self.unify_texpr(decl, &ta.ty, &tmpl_params, &mut subst, a.span);
                }
            }
        }

        let mut type_args = Vec::new();
        for p in &tmpl_params {
            match subst.get(p) {
                Some(t) => type_args.push(t.clone()),
                None => {
                    self.diags.push(Diagnostic::error(
                        codes::AMBIGUOUS_TYPE_ARG,
                        variant_span,
                        format!(
                            "cannot infer type parameter `{p}` of `{base}::{variant}`; \
                             annotate the binding's type (e.g. `{base}<...>`)"
                        ),
                    ));
                    for a in args {
                        let _ = self.check_expr(a, None);
                    }
                    return self.err_expr(span);
                }
            }
        }

        let inst_ty = self.instantiate_enum(base, &type_args, span);
        let Ty::Enum(inst) = inst_ty else {
            return self.err_expr(span);
        };
        let def = self.enums.get(&inst).cloned().expect("instance built");
        let (idx, field_tys) = def.variant(variant).expect("variant exists");
        let field_tys: Vec<Ty> = field_tys.to_vec();
        if args.len() != field_tys.len() {
            self.diags.push(Diagnostic::error(
                codes::VARIANT_ARITY,
                variant_span,
                format!(
                    "variant `{}::{variant}` takes {} payload field(s), but {} were given",
                    display_name(&inst),
                    field_tys.len(),
                    args.len()
                ),
            ));
        }
        let mut fields = Vec::new();
        for (i, a) in args.iter().enumerate() {
            let want = field_tys.get(i).cloned();
            let ta = self.check_expr(a, want.clone());
            // Construction moves an owning payload into the enum (ADR 0022).
            let ta = self.as_value(ta);
            if let Some(w) = want {
                self.expect_ty(&ta, &w, a.span, codes::TYPE_MISMATCH, "this payload field");
            }
            fields.push(ta);
        }
        TExpr {
            kind: TExprKind::MakeEnum {
                enum_name: inst.clone(),
                variant: idx,
                fields,
            },
            ty: Ty::Enum(inst),
            span,
        }
    }

    fn check_generic_call(
        &mut self,
        name: &str,
        name_span: Span,
        type_args: &[TypeExpr],
        args: &[Expr],
        span: Span,
        expected: Option<Ty>,
    ) -> TExpr {
        let tmpl = self.generic_fns[name].clone();
        let params: Vec<String> = tmpl.type_params.iter().map(|p| p.name.clone()).collect();

        let mut subst: HashMap<String, Ty> = HashMap::new();
        let turbofish = !type_args.is_empty();
        if turbofish {
            if type_args.len() != params.len() {
                self.diags.push(Diagnostic::error(
                    codes::TYPE_ARG_COUNT,
                    name_span,
                    format!(
                        "function `{name}` takes {} type argument(s), but {} were given",
                        params.len(),
                        type_args.len()
                    ),
                ));
                for a in args {
                    self.check_arg_for_recovery(a);
                }
                return self.err_expr(span);
            }
            for (p, te) in params.iter().zip(type_args) {
                // A move-only type argument (e.g. `str`, `Option<str>`) is
                // allowed (ADR 0023): after monomorphization the instance body
                // is checked with the concrete type, so Cave's ordinary copy /
                // move / drop rules apply to it directly.
                let ty = self.resolve_type(te, TyCtx::Value);
                // A reference or slice is never a type argument (ADR 0007/
                // 0019): `id::<&i32>(&s[0])` returned the borrow past the
                // call (review of ADR 0182; it predates it).
                if ty_contains_ref(&ty) {
                    self.diags.push(Diagnostic::error(
                        codes::REF_IN_AGGREGATE,
                        te.span,
                        format!("type argument `{ty}` is a reference; a type parameter cannot stand for one"),
                    ).with_note(format!(
                        "declare the parameter as a reference (`&{p}`) and pass `{p}` the referent type"
                    )));
                    for a in args {
                        self.check_arg_for_recovery(a);
                    }
                    return self.err_expr(span);
                }
                subst.insert(p.clone(), ty);
            }
        }

        if args.len() != tmpl.params.len() {
            self.diags.push(Diagnostic::error(
                codes::ARG_COUNT,
                span,
                format!(
                    "function `{name}` expects {} argument(s), but {} were supplied",
                    tmpl.params.len(),
                    args.len()
                ),
            ));
        }

        // ADR 0184: an integer literal passed to a bare type parameter takes
        // its type from the other arguments (or the expected type) when they
        // bind it to an integer type, as a literal operand does:
        // `map_put(&mut m, &k, 1)` with `m: Map<i64>` was E0706 (`i64` and
        // `i32`). If they bind it to anything else, inference is redone in
        // source order, as before, so the conflict reads as it did.
        let start = self.diags.len();
        let subst_in = subst.clone();
        let mut defer_literals = true;
        loop {
            let mut deferred: Vec<usize> = Vec::new();
            if !turbofish {
                // Infer from argument types (ADR 0019); the expected type fills
                // only parameters they leave unbound (ADR 0184, below). An
                // argument is a borrow position (`f(&x)`), as when it is checked
                // against the instance below (ADR 0182).
                for (i, a) in args.iter().enumerate() {
                    if defer_literals
                        && is_int_literal(a)
                        && tmpl.params.get(i).is_some_and(
                            |p| matches!(&p.ty.kind, TypeExprKind::Name(n) if params.contains(n)),
                        )
                    {
                        deferred.push(i);
                        continue;
                    }
                    // ADR 0180 at a generic call: a bare `&mut` name where the
                    // parameter is written as a reference type is reborrowed.
                    let reborrow = tmpl
                        .params
                        .get(i)
                        .and_then(|p| self.implicit_reborrow_to(a, &p.ty));
                    let a = reborrow.as_ref().unwrap_or(a);
                    let ta = self.check_borrowable(a, None, BorrowPosition::GenericArgument);
                    if let Some(p) = tmpl.params.get(i) {
                        let before: HashSet<String> = subst.keys().cloned().collect();
                        self.unify_texpr(&p.ty, &ta.ty, &params, &mut subst, a.span);
                        // A type parameter never stands for a reference (ADR
                        // 0007/0019): `id<T>(x: T) -> T` given `&s[0]` would
                        // return the borrow past the call, unseen by the borrow
                        // checker (review of ADR 0182). Arguments are checked in
                        // borrow position for `&T` parameters, so a reference
                        // binding is rejected here.
                        if let Some((n, t)) = subst
                            .iter()
                            .find(|(n, t)| !before.contains(*n) && ty_contains_ref(t))
                        {
                            self.diags.push(
                                Diagnostic::error(
                                    codes::REF_IN_AGGREGATE,
                                    a.span,
                                    format!(
                                    "type parameter `{n}` of `{name}` cannot stand for a reference \
                                     (it would be `{t}`)"
                                ),
                                )
                                .with_note(format!(
                                "a reference passed to a generic function must meet a parameter \
                                 written as a reference: declare it `&{n}` (or `&mut {n}`)"
                            )),
                            );
                            for b in args.iter().skip(i + 1) {
                                self.check_arg_for_recovery(b);
                            }
                            return self.err_expr(span);
                        }
                    }
                }
            }

            // ADR 0184: a parameter the arguments leave unbound (`map_new<V>()`)
            // is taken from the expected type, matching the declared return type
            // against it, as a payload-free variant takes its instance (ADR
            // 0019). Only unbound parameters are filled: a disagreement with a
            // bound one is reported later as an ordinary mismatch.
            if !turbofish && params.iter().any(|p| !subst.contains_key(p)) {
                if let (Some(ret), Some(want)) = (&tmpl.ret, &expected) {
                    if !self.has_error(want) {
                        let mut trial = subst.clone();
                        let before = self.diags.len();
                        self.unify_texpr(ret, want, &params, &mut trial, name_span);
                        let _ = self.diags.split_off(before);
                        for (p, t) in trial {
                            if !subst.contains_key(&p) && !ty_contains_ref(&t) {
                                subst.insert(p, t);
                            }
                        }
                    }
                }
            }

            if !turbofish {
                for &i in &deferred {
                    if let (Some(p), Some(a)) = (tmpl.params.get(i), args.get(i)) {
                        if let TypeExprKind::Name(n) = &p.ty.kind {
                            if !subst.contains_key(n) {
                                let ta = self.check_expr(a, None);
                                self.unify_texpr(&p.ty, &ta.ty, &params, &mut subst, a.span);
                            }
                        }
                    }
                }
            }
            let clash = deferred.iter().any(|&i| {
            matches!(
                tmpl.params.get(i).map(|p| &p.ty.kind),
                Some(TypeExprKind::Name(n)) if subst.get(n).is_some_and(|t| !t.is_int() && !self.has_error(t))
            )
        });
            if !(clash && defer_literals) {
                break;
            }
            let _ = self.diags.split_off(start);
            subst = subst_in.clone();
            defer_literals = false;
        }
        let mut type_arg_tys = Vec::new();
        for p in &params {
            match subst.get(p) {
                Some(t) => type_arg_tys.push(t.clone()),
                None => {
                    self.diags.push(Diagnostic::error(
                        codes::AMBIGUOUS_TYPE_ARG,
                        name_span,
                        format!(
                            "cannot infer type parameter `{p}` of `{name}`; \
                             give an explicit type argument (e.g. `{name}::<...>`) or annotate the \
                             binding's type"
                        ),
                    ));
                    for a in args {
                        self.check_arg_for_recovery(a);
                    }
                    return self.err_expr(span);
                }
            }
        }

        // An array of owning elements has no drop
        // glue, so no container inside the generic may hold it: `check` said
        // ok and the C build failed when `inseq<T>` pushed one into a `[T]`
        // (review of c35212f). Rejected once, here at the call, where every
        // generic's type parameters are bound.
        if let Some((p, t)) = params
            .iter()
            .zip(&type_arg_tys)
            .find(|(_, t)| matches!(t, Ty::Array(..)) && self.enums.is_move_only(t))
        {
            self.diags.push(
                Diagnostic::error(
                    codes::SEQ_IN_AGGREGATE,
                    name_span,
                    format!(
                        "an array of owning elements `{t}` cannot be the type argument `{p}` of `{name}`"
                    ),
                )
                .with_note(
                    "an array has no element destructors; hold owning values in a sequence \
                     (`seq_new()` and `push`)",
                ),
            );
            for a in args {
                self.check_arg_for_recovery(a);
            }
            return self.err_expr(span);
        }

        // Resolve the concrete signature under the substitution.
        let inst_subst: HashMap<String, Ty> = params
            .iter()
            .cloned()
            .zip(type_arg_tys.iter().cloned())
            .collect();
        let saved = std::mem::replace(&mut self.type_subst, inst_subst);
        let param_tys: Vec<Ty> = tmpl
            .params
            .iter()
            .map(|p| self.resolve_type(&p.ty, TyCtx::Param))
            .collect();
        let ret = tmpl
            .ret
            .as_ref()
            .map(|t| self.resolve_type(t, TyCtx::Return))
            .unwrap_or(Ty::Unit);
        self.type_subst = saved;

        let mut targs = Vec::with_capacity(args.len());
        for (i, a) in args.iter().enumerate() {
            let want = param_tys.get(i).cloned();
            // ADR 0180: the instance's parameter is concrete here.
            let reborrow = self.implicit_reborrow(a, &want);
            let a = reborrow.as_ref().unwrap_or(a);
            let ta = self.check_borrowable(a, want.clone(), BorrowPosition::GenericArgument);
            let ta = whole_slice(lit_ref(ta, want.as_ref()), want.as_ref());
            if let Some(w) = want {
                self.in_generic_args = true;
                self.expect_ty(&ta, &w, a.span, codes::TYPE_MISMATCH, "this argument");
                self.in_generic_args = false;
            }
            targs.push(ta);
        }

        let inst = mono_name(name, &type_arg_tys);
        if !self.fn_done.contains(&inst)
            && !self
                .fn_queue
                .iter()
                .any(|q| mono_name(&q.base, &q.args) == inst)
        {
            self.fn_queue.push(FnInstance {
                base: name.to_string(),
                args: type_arg_tys,
                span: name_span,
            });
        }
        TExpr {
            kind: TExprKind::Call {
                target: CallTarget::Func(inst),
                args: targs,
            },
            ty: ret,
            span,
        }
    }

    /// Check and lower one generic function instance.
    fn check_fn_instance(&mut self, base: &str, args: &[Ty]) -> Option<TFunction> {
        let func = self.generic_fns.get(base)?.clone();
        let params: Vec<String> = func.type_params.iter().map(|p| p.name.clone()).collect();
        let inst = mono_name(base, args);
        let subst: HashMap<String, Ty> = params.into_iter().zip(args.iter().cloned()).collect();
        self.check_function_inst(&func, &inst, subst)
    }

    fn check_int_literal(&mut self, v: i128, span: Span, expected: Option<Ty>) -> TExpr {
        // The lexer lets `9223372036854775808` through for ADR 0229's
        // `-9223372036854775808`; anywhere else the parser has already
        // reported it as `E0003` (it sees every body, including ones this
        // checker never visits), so only recover here.
        if v > i128::from(i64::MAX) {
            return self.err_expr(span);
        }
        let ty = match expected {
            Some(Ty::I32) => Ty::I32,
            Some(Ty::I64) => Ty::I64,
            Some(Ty::U8) => Ty::U8,
            Some(t) if t.is_int() => t,
            Some(t) if t != Ty::Error => {
                let mut d = Diagnostic::error(
                    codes::TYPE_MISMATCH,
                    span,
                    format!("expected `{t}`, found an integer literal"),
                );
                if t == Ty::F64 && plain_decimal_literal(v, span) {
                    d = d.with_note(format!(
                        "an integer literal is never an `f64` (ADR 0195): write `{v}.0`"
                    ));
                }
                self.diags.push(d);
                return self.err_expr(span);
            }
            _ => Ty::I32,
        };
        if let Some(max) = ty.int_max() {
            if v > max {
                self.diags.push(
                    Diagnostic::error(
                        codes::INT_OUT_OF_RANGE,
                        span,
                        format!("integer literal `{v}` is out of range for type `{ty}`"),
                    )
                    .with_note(format!("the maximum value of `{ty}` is {max}")),
                );
                return self.err_expr(span);
            }
        }
        TExpr {
            kind: TExprKind::Int(v),
            ty,
            span,
        }
    }

    fn check_unary(
        &mut self,
        op: UnaryOp,
        inner: &Expr,
        span: Span,
        expected: Option<Ty>,
    ) -> TExpr {
        // ADR 0229: `-2147483648` and `-9223372036854775808` name a type's
        // minimum directly. Only a literal one past the type's maximum is
        // folded with its minus sign: that is the one negated literal that
        // was an error, so every other expression keeps its typed form.
        if op == UnaryOp::Neg {
            if let ExprKind::Int(v) = inner.kind {
                let target = match &expected {
                    None => Some(Ty::I32),
                    Some(t) if *t == Ty::I32 || *t == Ty::I64 => Some(t.clone()),
                    Some(_) => None,
                };
                if let Some(t) = target {
                    if t.int_max().is_some_and(|max| v == max + 1) {
                        return TExpr {
                            kind: TExprKind::Int(-v),
                            ty: t,
                            span,
                        };
                    }
                    if t == Ty::I32 && v == i128::from(i64::MAX) + 1 {
                        // The `i64` minimum where an `i32` is meant: it fits
                        // `i64`, so "too large for `i64`" would be wrong.
                        self.diags.push(
                            Diagnostic::error(
                                codes::INT_OUT_OF_RANGE,
                                span,
                                "integer literal `-9223372036854775808` is out of range for type `i32`",
                            )
                            .with_note("the minimum value of `i32` is -2147483648; for the `i64` minimum, give the value the type `i64` (`let x: i64 = -9223372036854775808`)"),
                        );
                        return self.err_expr(span);
                    }
                }
                if v > i128::from(i64::MAX) {
                    // Not folded (another type is expected): the magnitude
                    // fits no type here. The parser left this one to the
                    // checker because it is negated.
                    self.diags.push(Diagnostic::error(
                        codes::INT_LITERAL_TOO_LARGE,
                        inner.span,
                        "integer literal is too large for the widest integer type `i64`",
                    ));
                    return self.err_expr(span);
                }
            }
        }
        match op {
            UnaryOp::Neg | UnaryOp::BitNot => {
                let hint = expected.filter(|t| t.is_int() || (op == UnaryOp::Neg && t.is_float()));
                let t = self.check_expr(inner, hint);
                let float_neg = op == UnaryOp::Neg && t.ty.is_float();
                if !t.ty.is_int() && !float_neg && t.ty != Ty::Error {
                    let sym = if op == UnaryOp::Neg { "-" } else { "~" };
                    let mut d = Diagnostic::error(
                        codes::BAD_OPERAND,
                        span,
                        format!(
                            "unary `{sym}` requires an integer operand, found `{}`",
                            t.ty
                        ),
                    );
                    if op == UnaryOp::BitNot && t.ty == Ty::Bool {
                        d = d.with_note(
                            "`~` complements the bits of an integer; for a `bool`, write `!b`",
                        );
                    }
                    self.diags.push(d);
                    return self.err_expr(span);
                }
                let ty = t.ty.clone();
                TExpr {
                    kind: TExprKind::Unary {
                        op,
                        expr: Box::new(t),
                    },
                    ty,
                    span,
                }
            }
            UnaryOp::Not => {
                let t = self.check_expr(inner, Some(Ty::Bool));
                self.expect_ty(
                    &t,
                    &Ty::Bool,
                    inner.span,
                    codes::BAD_OPERAND,
                    "the operand of `!`",
                );
                TExpr {
                    kind: TExprKind::Unary {
                        op,
                        expr: Box::new(t),
                    },
                    ty: Ty::Bool,
                    span,
                }
            }
        }
    }

    fn check_binary(
        &mut self,
        op: BinaryOp,
        lhs: &Expr,
        rhs: &Expr,
        span: Span,
        expected: Option<Ty>,
    ) -> TExpr {
        if op == BinaryOp::Mul && matches!(rhs.kind, ExprKind::Deref(_)) {
            self.mul_rhs_derefs.insert(rhs.span);
        }
        if op.is_logical() {
            let tl = self.check_expr(lhs, Some(Ty::Bool));
            self.expect_ty(
                &tl,
                &Ty::Bool,
                lhs.span,
                codes::BAD_OPERAND,
                "the left operand",
            );
            let tr = self.check_expr(rhs, Some(Ty::Bool));
            self.expect_ty(
                &tr,
                &Ty::Bool,
                rhs.span,
                codes::BAD_OPERAND,
                "the right operand",
            );
            return TExpr {
                kind: TExprKind::Binary {
                    op,
                    lhs: Box::new(tl),
                    rhs: Box::new(tr),
                },
                ty: Ty::Bool,
                span,
            };
        }

        let float_op = matches!(
            op,
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div
        );
        let hint = if op.is_arithmetic() {
            expected.filter(|t| t.is_int() || (float_op && t.is_float()))
        } else {
            None
        };
        let (tl, tr, common) = self.check_operand_pair(lhs, rhs, hint);
        self.always_traps_division(op, common.as_ref(), rhs);

        if op.is_arithmetic() {
            let ty = match &common {
                Some(t) if t.is_int() => t.clone(),
                Some(Ty::F64) if float_op => Ty::F64,
                Some(Ty::F64) => {
                    let sym = match op {
                        BinaryOp::Rem => "%",
                        BinaryOp::BitAnd => "&",
                        BinaryOp::BitOr => "|",
                        BinaryOp::BitXor => "^",
                        BinaryOp::Shl => "<<",
                        _ => ">>",
                    };
                    self.diags.push(Diagnostic::error(
                        codes::BAD_OPERAND,
                        span,
                        format!("`{sym}` requires integer operands, found `f64` (an `f64` has `+ - * /` and comparisons, ADR 0195)"),
                    ));
                    Ty::Error
                }
                _ if tl.ty == Ty::Error || tr.ty == Ty::Error => Ty::Error,
                _ => {
                    self.report_operand_mismatch(op, (lhs, rhs), &tl, &tr, span);
                    Ty::Error
                }
            };
            TExpr {
                kind: TExprKind::Binary {
                    op,
                    lhs: Box::new(tl),
                    rhs: Box::new(tr),
                },
                ty,
                span,
            }
        } else {
            let ok = match &common {
                Some(Ty::Error) => true,
                Some(t) if op.is_ordering() => t.is_int() || t.is_float(),
                Some(t) if op.is_equality() => t.is_int() || t.is_float() || *t == Ty::Bool,
                _ => false,
            };
            if !ok && tl.ty != Ty::Error && tr.ty != Ty::Error {
                self.report_compare_mismatch(op, lhs, rhs, &tl.ty, &tr.ty, span);
            }
            TExpr {
                kind: TExprKind::Binary {
                    op,
                    lhs: Box::new(tl),
                    rhs: Box::new(tr),
                },
                ty: Ty::Bool,
                span,
            }
        }
    }

    /// `expr as T` — an explicit integer conversion (ADR 0029). Only `u8`, `i32`,
    /// and `i64` participate (operand and target alike); the run-time conversion
    /// is value-preserving or traps (checked in the IR/backend, not here). The
    /// operand is checked with no expected-type hint, so `as` converts the
    /// operand's own type rather than reaching back into literal typing.
    fn check_cast(&mut self, inner: &Expr, ty: &TypeExpr, span: Span) -> TExpr {
        let to = self.resolve_type(ty, TyCtx::Value);
        let operand = self.check_expr(inner, None);

        // Propagate an already-reported error without piling on.
        if to == Ty::Error || operand.ty == Ty::Error {
            return self.err_expr(span);
        }

        // Integers and `f64` (ADR 0195). `f64` to an integer truncates
        // toward zero and traps on NaN or a value out of range. A `bool`
        // converts to an integer, `1` or `0` (ADR 0236).
        if !to.is_int() && !to.is_float() {
            self.bad_cast_target(&operand.ty, &to, ty.span, inner);
            return self.err_expr(span);
        }
        if operand.ty == Ty::Bool && to.is_int() {
            return TExpr {
                kind: TExprKind::Cast {
                    expr: Box::new(operand),
                },
                ty: to,
                span,
            };
        }
        if operand.ty == Ty::Bool {
            self.diags.push(
                Diagnostic::error(
                    codes::BAD_CAST,
                    inner.span,
                    "`as` converts a `bool` to an integer type (`u8`/`i32`/`i64`) only, not to `f64`",
                )
                .with_note(format!(
                    "convert through an integer: `({} as i32) as f64`",
                    operand_text(inner, "b")
                )),
            );
            return self.err_expr(span);
        }
        if !operand.ty.is_int() && !operand.ty.is_float() {
            self.diags.push(Diagnostic::error(
                codes::BAD_CAST,
                inner.span,
                format!(
                    "`as` can only convert an integer (`u8`/`i32`/`i64`) or an `f64`, not `{}`",
                    operand.ty
                ),
            ));
            return self.err_expr(span);
        }

        TExpr {
            kind: TExprKind::Cast {
                expr: Box::new(operand),
            },
            ty: to,
            span,
        }
    }

    /// E0714 for `as T` with a target that is not a number. To `bool`, the
    /// comparison that means "non-zero" is the certain fix (ADR 0236).
    #[inline(never)]
    fn bad_cast_target(&mut self, from: &Ty, to: &Ty, span: Span, operand: &Expr) {
        let mut d = Diagnostic::error(
            codes::BAD_CAST,
            span,
            format!(
                "`as` can only convert to an integer type (`u8`/`i32`/`i64`) or `f64`, not `{to}`"
            ),
        );
        if *to == Ty::Bool && from.is_int() {
            d = d.with_note(format!(
                "for \"not zero\", compare instead: `{} != 0`",
                operand_text(operand, "n")
            ));
        } else if *to == Ty::Bool && from.is_float() {
            d = d.with_note(format!(
                "for \"not zero\", compare instead: `{} != 0.0`",
                operand_text(operand, "x")
            ));
        }
        self.diags.push(d);
    }

    fn check_operand_pair(
        &mut self,
        l: &Expr,
        r: &Expr,
        hint: Option<Ty>,
    ) -> (TExpr, TExpr, Option<Ty>) {
        // A literal operand takes the other operand's integer type. Check
        // the non-literal side first, so a literal that fits that type but
        // not the default `i32` (`d - 9223372036854775807` with `d: i64`) is
        // range-checked against the right type (A2 evaluation, 2026-12).
        // Only the order of checking changes, never evaluation order.
        let (mut tl, mut tr);
        if is_int_literal(l) && !is_int_literal(r) {
            tr = self.check_expr(r, hint.clone());
            let want = if literal_adopts(l, &tr.ty) {
                Some(tr.ty.clone())
            } else {
                hint
            };
            tl = self.check_expr(l, want);
        } else if is_int_literal(r) && !is_int_literal(l) {
            tl = self.check_expr(l, hint.clone());
            let want = if literal_adopts(r, &tl.ty) {
                Some(tl.ty.clone())
            } else {
                hint
            };
            tr = self.check_expr(r, want);
        } else {
            tl = self.check_expr(l, hint.clone());
            tr = self.check_expr(r, hint);
        }
        if tl.ty == tr.ty {
            let common = tl.ty.clone();
            return (tl, tr, Some(common));
        }
        if tl.ty == Ty::Error || tr.ty == Ty::Error {
            return (tl, tr, Some(Ty::Error));
        }
        if literal_adopts(l, &tr.ty) {
            let common = tr.ty.clone();
            tl = self.check_expr(l, Some(common.clone()));
            return (tl, tr, Some(common));
        }
        if literal_adopts(r, &tl.ty) {
            let common = tl.ty.clone();
            tr = self.check_expr(r, Some(common.clone()));
            return (tl, tr, Some(common));
        }
        (tl, tr, None)
    }

    /// E0309. Out of line: `check_binary` recurses once per nesting
    /// level, so its frame stays small (nesting-depth test).
    #[inline(never)]
    fn report_compare_mismatch(
        &mut self,
        op: BinaryOp,
        lhs: &Expr,
        rhs: &Expr,
        lt: &Ty,
        rt: &Ty,
        span: Span,
    ) {
        let mut d = Diagnostic::error(
            codes::CMP_MISMATCH,
            span,
            format!("cannot compare `{lt}` with `{rt}` using `{}`", op.symbol()),
        );
        // `a == b` on two `bytes` (suppression-list evaluation). Not in a
        // generic instantiation: the advice would break the others (review
        // of aab7bbc).
        let note = if self.type_subst.is_empty() {
            bytes_compare_note(op, lhs, rhs, lt, rt)
        } else {
            None
        };
        if let Some(note) = note {
            d = d.with_note(note);
        }
        if let Some(note) = self.literal_arith_note(lhs, rhs, lt, rt) {
            d = d.with_note(note);
        }
        if let Some(note) = float_mix_note(lhs, rhs, lt, rt) {
            d = d.with_note(note);
        }
        self.diags.push(d);
    }

    /// The note for an operand that is arithmetic on integer literals (typed
    /// `i32`) beside a different integer type: E0309 (`n == 0 - 2`) and E0300
    /// (`n + (0 - 2)`), both with `n: i64`.
    fn literal_arith_note(&self, lhs: &Expr, rhs: &Expr, lt: &Ty, rt: &Ty) -> Option<String> {
        // `n == 0 - 2` with `n: i64`: a single literal takes the other side's
        // type, but arithmetic on literals is typed `i32` (STARTTLS
        // evaluation, 2026-12-09: both agents wrote `0 - 2`, as the reference's
        // examples did).
        if !(lt.is_int() && rt.is_int()) {
            return None;
        }
        let side = if *rt == Ty::I32 && is_literal_arith(rhs) && !is_int_literal(rhs) {
            Some(("right", lt))
        } else if *lt == Ty::I32 && is_literal_arith(lhs) && !is_int_literal(lhs) {
            Some(("left", rt))
        } else {
            None
        };
        let (which, other) = side?;
        // A negated literal adopts only a signed type (`literal_adopts`).
        let example = if *other == Ty::U8 { "7" } else { "-2" };
        // `(...) as i64` widens the `i32` result exactly, but the
        // arithmetic inside still runs in `i32`, so it is offered only
        // when every intermediate value fits (`2147483647 + 1` would
        // wrap). For `u8` it can trap at run time (`(0 - 2) as u8`),
        // and inside a generic instantiation it would break the other
        // instances, so there the note offers only the single literal.
        let lit = if which == "right" { rhs } else { lhs };
        let convert = if *other == Ty::I64
            && self.type_subst.is_empty()
            && literal_arith_in_i32(lit).is_some()
        {
            format!(", or convert it in parentheses, `(...) as {other}`")
        } else {
            String::new()
        };
        Some(format!(
            "the {which} side is arithmetic on integer literals, which is typed `i32`; \
                     only a single literal (such as `{example}`) takes the other side's type \
                     `{other}`: write the value as one literal{convert}"
        ))
    }

    fn report_operand_mismatch(
        &mut self,
        op: BinaryOp,
        (lhs, rhs): (&Expr, &Expr),
        tl: &TExpr,
        tr: &TExpr,
        span: Span,
    ) {
        if tl.ty == Ty::Error || tr.ty == Ty::Error {
            return;
        }
        // `1.5 % 2`: `%`, bitwise and shifts are integer-only, so a "write
        // `2.0`" note would lead to E0303; report that directly (review P).
        let int_only = matches!(
            op,
            BinaryOp::Rem
                | BinaryOp::BitAnd
                | BinaryOp::BitOr
                | BinaryOp::BitXor
                | BinaryOp::Shl
                | BinaryOp::Shr
        );
        let mixed = (tl.ty.is_float() && tr.ty.is_int()) || (tl.ty.is_int() && tr.ty.is_float());
        if mixed && !int_only {
            let mut d = Diagnostic::error(
                codes::TYPE_MISMATCH,
                span,
                format!("no implicit conversion between `{}` and `{}`", tl.ty, tr.ty),
            );
            if let Some(note) = float_mix_note(lhs, rhs, &tl.ty, &tr.ty) {
                d = d.with_note(note);
            }
            self.diags.push(d);
            return;
        }
        if !tl.ty.is_int() || !tr.ty.is_int() {
            let kind = match op {
                BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor => "bitwise operator",
                BinaryOp::Shl | BinaryOp::Shr => "shift operator",
                _ => "arithmetic operator",
            };
            let mut d = Diagnostic::error(
                codes::BAD_OPERAND,
                span,
                format!(
                    "{kind} `{}` requires integer operands, found `{}` and `{}`",
                    op.symbol(),
                    tl.ty,
                    tr.ty
                ),
            );
            if op == BinaryOp::Add && (is_text(&tl.ty) || is_text(&tr.ty)) {
                d = d.with_note(TEXT_CONCAT_NOTE);
            }
            // C and Java habits: `|`/`&`/`^` on conditions (review of
            // f4b0fd8). The logical forms short-circuit; `!=` is xor.
            if tl.ty == Ty::Bool && tr.ty == Ty::Bool {
                let instead = match op {
                    BinaryOp::BitAnd => Some("`&&`"),
                    BinaryOp::BitOr => Some("`||`"),
                    BinaryOp::BitXor => Some("`!=`"),
                    _ => None,
                };
                if let Some(instead) = instead {
                    d = d.with_note(format!("for `bool` operands, write {instead}"));
                }
            }
            self.diags.push(d);
        } else {
            let mut d = Diagnostic::error(
                codes::TYPE_MISMATCH,
                span,
                format!("no implicit conversion between `{}` and `{}`", tl.ty, tr.ty),
            )
            .with_note("Cave never narrows or widens integers implicitly; convert explicitly");
            if let Some(note) = self.literal_arith_note(lhs, rhs, &tl.ty, &tr.ty) {
                d = d.with_note(note);
            }
            self.diags.push(d);
        }
    }

    fn check_call(
        &mut self,
        name: &str,
        name_span: Span,
        type_args: &[TypeExpr],
        args: &[Expr],
        span: Span,
        expected: Option<Ty>,
    ) -> TExpr {
        // A builtin takes no type arguments. They used to be dropped, so
        // `let s: [i32] = seq_new::<bool>()` built an `[i32]` (review of
        // 957b881, the same class as `Option::Some::<bool>(1)`).
        if !type_args.is_empty()
            && matches!(
                name,
                "print"
                    | "seq_new"
                    | "push"
                    | "pop"
                    | "swap"
                    | "len"
                    | "is_utf8"
                    | "to_str"
                    | "to_bytes"
                    | "file_adopt"
                    | "file_release"
            )
        {
            let mut d = Diagnostic::error(
                codes::TYPE_ARG_COUNT,
                name_span,
                format!("builtin `{name}` is not generic and takes no type arguments"),
            );
            if name == "seq_new" {
                d = d.with_note(
                    "to choose the element type, annotate the binding: `let s: [T] = seq_new()`",
                );
            }
            self.diags.push(d);
        }
        // `std`-internal `f64` text intrinsics (ADR 0196): visible only to the
        // built-in `std` module, so no user name is reserved.
        if self.cur_fn.starts_with("std::")
            && matches!(
                name,
                "f64_text"
                    | "f64_parse_text"
                    | "f64_fixed_text"
                    | "std::f64_text"
                    | "std::f64_parse_text"
                    | "std::f64_fixed_text"
                    | "f64_sqrt"
                    | "std::f64_sqrt"
            )
        {
            return self.check_f64_text_intrinsic(name, args, span);
        }
        match name {
            "print" => return self.check_print(args, span),
            "seq_new" => return self.check_seq_new(args, span, expected),
            "push" => return self.check_seq_push(args, span),
            "pop" => return self.check_seq_pop(args, span),
            "swap" => return self.check_seq_swap(args, span),
            "len" => return self.check_seq_len(args, span),
            "is_utf8" => return self.check_is_utf8(args, span),
            "to_str" => return self.check_to_str(args, span),
            "to_bytes" => return self.check_to_bytes(args, span),
            "file_adopt" => return self.check_file_adopt(args, name_span, span),
            "file_release" => return self.check_file_release(args, name_span, span),
            _ => {}
        }
        // `main` is the entry point (its C form is the process's `main`, with
        // a different signature): a call passed `check` and the C build
        // failed (review of ADR 0179).
        if name == "main" && self.sigs.contains_key("main") && self.lookup("main").is_none() {
            self.diags.push(
                Diagnostic::error(
                    codes::CALL_MAIN,
                    name_span,
                    "`main` is the program's entry point and cannot be called",
                )
                .with_note(
                    "move its body into another function and call that from `main` and here",
                ),
            );
            for a in args {
                self.check_arg_for_recovery(a);
            }
            return self.err_expr(span);
        }
        if self.generic_bad_sig.contains(name) {
            for a in args {
                self.check_arg_for_recovery(a);
            }
            return self.err_expr(span);
        }
        if self.generic_fns.contains_key(name) {
            // Inference checks each argument, and the concrete check checks
            // it again: report each finding once.
            let start = self.diags.len();
            let e = self.check_generic_call(name, name_span, type_args, args, span, expected);
            self.diags.drop_repeats_since(start);
            return e;
        }
        if !type_args.is_empty() {
            self.diags.push(Diagnostic::error(
                codes::TYPE_ARG_COUNT,
                name_span,
                format!("function `{name}` is not generic and takes no type arguments"),
            ));
        }
        let (params, ret) = match self.sigs.get(name) {
            Some(sig) => (sig.params.clone(), sig.ret.clone()),
            None => {
                // Linking already reported a failed qualified path at this call.
                // Keep checking arguments, but do not repeat that failure here.
                // A function whose declaration failed to parse was reported
                // there; its calls are not also "undefined".
                if !self.const_called(name, name_span)
                    && !self.failed_items.contains(name)
                    && !self.diags.iter().any(|d| {
                        d.primary == name_span
                            && (d.id == codes::UNKNOWN_MODULE || d.id == codes::NOT_PUBLIC)
                    })
                {
                    let mut d = Diagnostic::error(
                        codes::UNDEFINED_NAME,
                        name_span,
                        format!("call to undefined function `{name}`"),
                    );
                    // `Ok(1)` / `Err(e)` / `Some(v)` written as in Rust: the
                    // constructors are enum paths (A2 evaluation, 2026-12).
                    // A program enum with that variant would make the
                    // `std` advice wrong for this program: no note then.
                    let own_variant = self.enums.iter().any(|e| {
                        !e.name.starts_with("std::") && e.variants.iter().any(|v| v.name == name)
                    });
                    let std_enum = match name {
                        "Ok" | "Err" if !own_variant => Some("Result"),
                        "Some" if !own_variant => Some("Option"),
                        _ => None,
                    };
                    // `close(f)` for `fs::close` (A2 evaluation, 2026-12): the
                    // function exists, public, in a loaded module; only for a
                    // bare name with exactly one such function. A built-in
                    // module resolves from every module, so the advice to call
                    // it is certain. Another module may be loaded only as a
                    // dependency of a dependency, unreachable from here
                    // (review of e80235b): then only state the fact.
                    // `std` functions have their own note below.
                    if !name.contains("::") && std_enum.is_none() && !std_has_pub_fn(name) {
                        let found: Vec<&String> = self
                            .pub_fns_by_bare
                            .get(name)
                            .map(|v| v.iter().filter(|q| !q.starts_with("std::")).collect())
                            .unwrap_or_default();
                        if let [q] = found.as_slice() {
                            let module = q.rsplit_once("::").map_or("", |(m, _)| m);
                            d = d.with_note(if crate::BUILTIN_MODULE_NAMES.contains(&module) {
                                format!(
                                    "`{q}` is a public function of built-in module `{module}`: \
                                     call it as `{q}(...)`, or add `use {q}`"
                                )
                            } else {
                                format!(
                                    "a public function `{q}` exists in loaded module `{module}`; \
                                     if this module can reach `{module}` (the same source root, \
                                     or a declared dependency), call it as `{q}(...)` or add \
                                     `use {q}`"
                                )
                            });
                        }
                    }
                    if let Some(e) = std_enum {
                        d = d.with_note(format!(
                            "`{name}` is a variant of `std::{e}`, not a function: \
                             with `use std::{e}`, write `{e}::{name}(...)`"
                        ));
                        // `return Ok(0)` in `fn main() -> i32`: the advice
                        // above would only trade this error for a type
                        // mismatch (A1 evaluation, 2026-12). Only for the
                        // whole operand of a `return`, in a non-generic
                        // function that returns a value (review of ADR 0122).
                        let returns_it = match &self.cur_ret {
                            Ty::Enum(n) => {
                                self.enum_base.get(n).map(String::as_str)
                                    == Some(format!("std::{e}").as_str())
                            }
                            _ => false,
                        };
                        if !returns_it
                            && !matches!(self.cur_ret, Ty::Error | Ty::Unit)
                            && self.type_subst.is_empty()
                            && self.return_operand == Some(span)
                        {
                            d = d.with_note(format!(
                                "this function returns `{}`, not a `std::{e}`: to return a \
                                 plain value, write `return <value>` without `{name}(...)`",
                                self.cur_ret
                            ));
                        }
                    } else if std_has_pub_fn(name) {
                        // A `std` function called without importing it (A2
                        // evaluation, 2026-12): name both ways to reach it.
                        d = d.with_note(format!(
                            "`{name}` is a function in module `std`: add `use std::{name}`, \
                             or call it as `std::{name}(...)`"
                        ));
                    }
                    foreign_builtin_note(name, args.len(), &mut d);
                    // A misspelled builtin or `std` function (ADR 0221). Both
                    // are reachable from every module, so the note is a fact
                    // wherever the call is. Only when nothing above applied.
                    if d.notes.is_empty() && !name.contains("::") {
                        let own = own_bare_names(self.sigs.keys().chain(self.generic_fns.keys()));
                        if let Some(note) = nearest_builtin_or_std_note(name, &own) {
                            d = d.with_note(note);
                        }
                    }
                    self.diags.push(d);
                }
                for a in args {
                    self.check_arg_for_recovery(a);
                }
                return self.err_expr(span);
            }
        };
        if args.len() != params.len() {
            // The parameter types, so the call can be fixed without looking
            // the signature up (quick-reference drafting, 2026-12-11). Not
            // when a type failed to resolve: the note would show `<error>`
            // (review BR).
            let certain = !params.iter().any(|t| self.has_error(t)) && !self.has_error(&ret);
            let list = params.iter().map(|t| format!("`{t}`")).collect::<Vec<_>>();
            let takes = if list.is_empty() {
                "no arguments".to_string()
            } else {
                list.join(", ")
            };
            let returns = if ret == Ty::Unit {
                "returns nothing".to_string()
            } else {
                format!("returns `{ret}`")
            };
            let mut d = Diagnostic::error(
                codes::ARG_COUNT,
                span,
                format!(
                    "function `{name}` expects {} argument(s), but {} were supplied",
                    params.len(),
                    args.len()
                ),
            );
            if certain {
                d = d.with_note(format!("`{name}` takes {takes} and {returns}"));
            }
            self.diags.push(d);
        }
        let is_foreign = self.foreign.contains_key(name);
        let mut targs = Vec::with_capacity(args.len());
        for (i, a) in args.iter().enumerate() {
            let want = params.get(i).cloned();
            // ADR 0180: a bare `&mut` binding passed where a reference is
            // expected is reborrowed (`&mut *r` / `&*r`), as written out.
            let reborrow = self.implicit_reborrow(a, &want);
            let a = reborrow.as_ref().unwrap_or(a);
            // Call arguments are an allowed borrow position.
            let position = if is_foreign {
                BorrowPosition::ForeignArgument
            } else {
                BorrowPosition::CaveArgument
            };
            let ta = self.check_borrowable(a, want.clone(), position);
            let ta = if is_foreign {
                ta
            } else {
                whole_slice(lit_ref(ta, want.as_ref()), want.as_ref())
            };
            if let Some(want) = want {
                // A read-only byte slice (ADR 0037) is accepted where an
                // `extern "C"` function expects a **read `&bytes`** buffer: both
                // lower to the same `(ptr, len)` ABI (ADR 0025). It is **not**
                // accepted for `&str` — a slice carries no UTF-8 guarantee and may
                // split a multibyte character — nor for `&mut bytes` (read-only)
                // or an ordinary Cave `&bytes` parameter (a header pointer).
                let slice_to_ffi_read = is_foreign
                    && ta.ty == Ty::ByteSlice
                    && matches!(&want, Ty::Ref { mutable: false, inner }
                        if matches!(&**inner, Ty::Seq(e) if **e == Ty::U8));
                if !slice_to_ffi_read {
                    self.expect_ty(&ta, &want, a.span, codes::TYPE_MISMATCH, "this argument");
                }
            }
            targs.push(ta);
        }
        // A call to a foreign `extern "C"` function targets its raw C symbol
        // (ADR 0024); an ordinary call targets the mangled Cave name.
        let target = match self.foreign.get(name) {
            Some(symbol) => CallTarget::Foreign(symbol.clone()),
            None => CallTarget::Func(name.to_string()),
        };
        TExpr {
            kind: TExprKind::Call {
                target,
                args: targs,
            },
            ty: ret,
            span,
        }
    }

    fn check_print(&mut self, args: &[Expr], span: Span) -> TExpr {
        if args.len() != 1 {
            let mut d = Diagnostic::error(
                codes::ARG_COUNT,
                span,
                format!(
                    "`print` expects exactly 1 argument, but {} were supplied",
                    args.len()
                ),
            );
            // `print("x = {}", x)`, `print("%d", x)`: a format string.
            let format_string = matches!(
                args.first().map(|a| &a.kind),
                Some(ExprKind::Str(text))
                    if text.contains(&b'{') || text.contains(&b'%')
            );
            if args.len() > 1 && format_string {
                d = d.with_note(
                    "`print` has no format string: it prints one value and a line break. \
                         Print each value with its own `print`, or build the line in a `bytes` \
                         with `std::append_str` and `std::append_i64_decimal` (which takes an \
                         `i64`: pass an `i32` as `x as i64`)",
                );
            } else if args.len() > 1 && args.iter().any(|a| matches!(a.kind, ExprKind::Str(_))) {
                // `print("x =", x)` (Python, Go's Println): a text label among
                // the values (`print(x, x)` gets no note, as before).
                d = d.with_note(
                    "`print` prints one value and a newline; for several values on one line, \
                     build the text in a `bytes` buffer with `std::append_str` and \
                     `std::append_i64_decimal` (an integer converted `as i64`), then \
                     `print(&buf)`",
                );
            }
            self.diags.push(d);
            for a in args {
                let _ = self.check_expr(a, None);
            }
            return TExpr {
                kind: TExprKind::Call {
                    target: CallTarget::PrintI32,
                    args: Vec::new(),
                },
                ty: Ty::Unit,
                span,
            };
        }
        // A call argument: `print(&s)` borrows (ADR 0177). A bare `&mut`
        // binding is reborrowed shared, as at any call (ADR 0180): it was
        // E0405, whose advice (`*m`) then failed as E0510.
        let reborrow = match &args[0].kind {
            ExprKind::Name(n)
                if self.lookup(n).is_some_and(|b| {
                    matches!(&b.ty, Ty::Ref { mutable: true, inner }
                        if matches!(&**inner, Ty::Str)
                            || matches!(&**inner, Ty::Seq(e) if **e == Ty::U8)
                            // A `&mut` scalar is then one E0303 whose note
                            // says `print(*x)`, not E0405 as well.
                            || matches!(&**inner, Ty::I32 | Ty::I64 | Ty::U8 | Ty::F64 | Ty::Bool))
                }) =>
            {
                Some(Expr {
                    kind: ExprKind::Ref {
                        mutable: false,
                        place: Box::new(Expr {
                            kind: ExprKind::Deref(Box::new(args[0].clone())),
                            span: args[0].span,
                        }),
                    },
                    span: args[0].span,
                })
            }
            _ => None,
        };
        let ta = self.check_borrowable(
            reborrow.as_ref().unwrap_or(&args[0]),
            None,
            BorrowPosition::CaveArgument,
        );
        let is_text_ref = |t: &Ty| match t {
            Ty::Ref { inner, .. } => {
                matches!(&**inner, Ty::Str) || matches!(&**inner, Ty::Seq(e) if **e == Ty::U8)
            }
            Ty::ByteSlice => true,
            _ => false,
        };
        let target = match ta.ty {
            Ty::I32 => CallTarget::PrintI32,
            Ty::I64 => CallTarget::PrintI64,
            Ty::U8 => CallTarget::PrintU8,
            Ty::F64 => CallTarget::PrintF64,
            Ty::Bool => CallTarget::PrintBool,
            // `&e` of an earlier error is already reported.
            ref t if self.has_error(t) => CallTarget::PrintI32,
            // ADR 0177: text. A literal is a fresh temporary, so consuming it
            // moves nothing the program can see; any other owning buffer must
            // be borrowed, so `print(s)` never silently moves `s`.
            Ty::Str if matches!(ta.kind, TExprKind::StrLit(_)) => CallTarget::PrintText,
            ref t if is_text_ref(t) => CallTarget::PrintText,
            ref other => {
                let mut d = Diagnostic::error(
                    codes::BAD_OPERAND,
                    args[0].span,
                    format!("`print` expects an integer, `f64`, `bool` or text argument, found `{other}`"),
                );
                if matches!(other, Ty::Str) || matches!(other, Ty::Seq(e) if **e == Ty::U8) {
                    // A call result can be borrowed directly for this call (ADR 0217).
                    d = d.with_note(match &args[0].kind {
                        ExprKind::Name(n) => format!(
                            "to print text, pass a borrow: `print(&{n})` (passing `{n}` itself \
                             would move it)"
                        ),
                        _ if is_call_result(&args[0]) => {
                            "borrow the result for this call: put `&` before the call that produces the text".to_string()
                        }
                        _ => "to print a computed text value, bind it first: `let t = ...`, \
                              then `print(&t)`"
                            .to_string(),
                    });
                }
                // A reference to a printable value (`for x in &xs`, ADR
                // 0186): print what it refers to.
                if let (Ty::Ref { inner, .. }, ExprKind::Name(n)) = (other, &args[0].kind) {
                    if matches!(**inner, Ty::I32 | Ty::I64 | Ty::U8 | Ty::F64 | Ty::Bool) {
                        d = d.with_note(format!(
                            "`{n}` is a reference; print the value it refers to: `print(*{n})`"
                        ));
                    }
                }
                self.diags.push(d);
                CallTarget::PrintI32
            }
        };
        TExpr {
            kind: TExprKind::Call {
                target,
                args: vec![ta],
            },
            ty: Ty::Unit,
            span,
        }
    }

    /// Check an index expression `base[index]` used as a value: a sequence
    /// element read (`SeqGet`, copy) or a fixed-array element place read.
    fn check_index(&mut self, base: &Expr, index: &Expr, span: Span) -> TExpr {
        let Some(info) = self.check_place(base) else {
            let _ = self.check_expr(index, None);
            return self.err_expr(span);
        };
        let info = self.auto_deref(info, base.span);
        let tindex = self.check_expr(index, None);
        if !tindex.ty.is_int() && tindex.ty != Ty::Error {
            self.diags.push(Diagnostic::error(
                codes::INDEX_NOT_INT,
                index.span,
                format!("index must be an integer, found `{}`", tindex.ty),
            ));
        }
        match info.place.ty.clone() {
            // `[T]`/`bytes`/`str` all index by element (byte for `str`), O(1),
            // bounds-checked, copying the element (never a place/borrow).
            Ty::Seq(_) | Ty::Str => {
                let elem = info.place.ty.seq_elem().expect("seq-like");
                // Reading an **owning** element by value would remove it from the
                // sequence; that (and the drop of the vacated slot) is deferred
                // (ADR 0039). Borrow it instead: `&s[i]`.
                if self.enums.is_move_only(&elem) {
                    self.diags.push(
                        Diagnostic::error(
                            codes::NOT_A_PLACE,
                            span,
                            format!(
                                "cannot read an owning element `{elem}` out of a sequence by value (removal by value is deferred); borrow it with `&s[i]`"
                            ),
                        )
                        // Sorting/reordering (A2 evaluation, 2026-12).
                        .with_note(
                            "to move owning elements to other positions (to sort, say), exchange \
                             them in place with `swap(s, i, j)`; to take one out, `pop` it from the \
                             end. There is no indexed removal yet",
                        ),
                    );
                    return self.err_expr(span);
                }
                TExpr {
                    kind: TExprKind::SeqGet {
                        seq: info.place,
                        index: Box::new(tindex),
                        fields: None,
                    },
                    ty: elem,
                    span,
                }
            }
            // A read-only byte slice indexes to a `u8` (ADR 0037), bounds-checked.
            // The slice value is read from its place (a slice is copyable).
            Ty::ByteSlice => TExpr {
                kind: TExprKind::SliceGet {
                    slice: Box::new(TExpr {
                        ty: Ty::ByteSlice,
                        span: base.span,
                        kind: TExprKind::Place(info.place),
                    }),
                    index: Box::new(tindex),
                },
                ty: Ty::U8,
                span,
            },
            Ty::Array(elem, len) => {
                self.always_out_of_bounds(index, len, &info.place.ty);
                let mut place = info.place;
                place.proj.push(TProj::Index {
                    index: Box::new(tindex),
                    len,
                });
                place.ty = (*elem).clone();
                TExpr {
                    kind: TExprKind::Place(place),
                    ty: (*elem).clone(),
                    span,
                }
            }
            Ty::Error => self.err_expr(span),
            other => {
                self.diags.push(Diagnostic::error(
                    codes::NOT_INDEXABLE,
                    span,
                    format!("cannot index non-array type `{other}`"),
                ));
                self.err_expr(span)
            }
        }
    }

    /// `base[start:end]` — a read-only byte slice over the half-open range
    /// `[start, end)` (ADR 0037). `base` must be `bytes`/`[u8]` (str slicing and
    /// non-`u8` sequences are deferred); `start`/`end` are integers. Forming the
    /// slice borrows `base` shared (enforced by the IR borrow checker).
    fn check_slice(&mut self, base: &Expr, start: &Expr, end: &Expr, span: Span) -> TExpr {
        let Some(info) = self.check_place(base) else {
            let _ = self.check_expr(start, None);
            let _ = self.check_expr(end, None);
            return self.err_expr(span);
        };
        let info = self.auto_deref(info, base.span);
        // A byte slice can be narrowed too (ADR 0194).
        let is_bytes =
            matches!(&info.place.ty, Ty::Seq(e) if **e == Ty::U8) || info.place.ty == Ty::ByteSlice;
        if !is_bytes {
            if info.place.ty != Ty::Error {
                self.diags.push(Diagnostic::error(
                    codes::TYPE_MISMATCH,
                    base.span,
                    format!(
                        "cannot slice `{}`: only `bytes`/`[u8]` and byte slices support read-only slices (ADR 0037, 0194)",
                        info.place.ty
                    ),
                ));
            }
            let _ = self.check_expr(start, None);
            let _ = self.check_expr(end, None);
            return self.err_expr(span);
        }
        let tstart = self.check_expr(start, None);
        let tend = self.check_expr(end, None);
        for (t, e) in [(&tstart, start), (&tend, end)] {
            if !t.ty.is_int() && t.ty != Ty::Error {
                self.diags.push(Diagnostic::error(
                    codes::INDEX_NOT_INT,
                    e.span,
                    format!("a slice bound must be an integer, found `{}`", t.ty),
                ));
            }
        }
        TExpr {
            kind: TExprKind::Slice {
                base: info.place,
                start: Box::new(tstart),
                end: Box::new(tend),
            },
            ty: Ty::ByteSlice,
            span,
        }
    }

    // ----- sequence builtins (ADR 0013) ---------------------------------

    /// Whether a place's root is a local bound to a function parameter (found
    /// by binding id in the current function's scopes).
    fn place_is_param(&self, place: &TPlace) -> bool {
        self.place_in(place, &self.param_decls)
    }

    /// Whether a place's root local was declared at one of `decls`.
    fn place_in(&self, place: &TPlace, decls: &HashSet<Span>) -> bool {
        let TPlaceRoot::Local(id) = place.root else {
            return false;
        };
        self.scopes
            .iter()
            .flat_map(|s| s.values())
            .any(|b| b.id == id && decls.contains(&b.name_span))
    }

    /// Whether an expression's root is a name bound to a function parameter
    /// (`v`, `v.f`, `v[i]`; not through a dereference).
    fn is_param_root(&self, expr: &Expr) -> bool {
        self.root_decl_in(expr, &self.param_decls)
    }

    /// Whether an expression's root is a name declared at one of `decls`.
    fn root_decl_in(&self, expr: &Expr, decls: &HashSet<Span>) -> bool {
        let mut e = expr;
        loop {
            match &e.kind {
                ExprKind::Name(n) => {
                    return self.lookup(n).is_some_and(|b| decls.contains(&b.name_span))
                }
                ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => e = base,
                _ => return false,
            }
        }
    }

    /// E0402 for `push`/`pop`/`swap` (or an element write) on an immutable
    /// sequence: a parameter cannot be declared `var` (ADR 0136).
    fn immutable_seq_message(&self, what: &str, arg: &Expr) -> String {
        let write = what.starts_with("write");
        if self.is_param_root(arg) {
            let head = if write {
                "cannot write to an element of a parameter".to_string()
            } else {
                format!("`{what}` cannot change a parameter")
            };
            // `push(s.items, x)` on a struct parameter needs `&mut S`, not
            // `&mut [T]` (review of 529791d).
            if matches!(arg.kind, ExprKind::Name(_)) {
                PARAM_SEQ_MESSAGE.replace("{head}", &head)
            } else {
                format!(
                    "{head}: a parameter is immutable; to change the caller's value, take a \
                     `&mut` parameter, or copy it into a `var` local"
                )
            }
        } else if self.root_decl_in(arg, &self.pattern_decls) {
            // `push(msg, x)` in `Err(msg) =>`: a pattern cannot be `var`.
            let head = if write {
                "cannot write to an element of a match binding".to_string()
            } else {
                format!("`{what}` cannot change a match binding")
            };
            match &arg.kind {
                ExprKind::Name(n) => format!(
                    "{head}: it is immutable; copy it into a `var` local first (`var m = {n}`), \
                     then change the copy"
                ),
                _ => format!("{head}: it is immutable; copy it into a `var` local first"),
            }
        } else if write {
            "cannot write to an element of an immutable sequence (declare it `var`)".to_string()
        } else {
            format!("`{what}` requires a mutable sequence (declare it with `var`)")
        }
    }

    /// Resolve an argument expected to be an owning-sequence place; returns the
    /// place, its element type, and whether it is mutable.
    fn check_seq_arg(&mut self, arg: &Expr, builtin: &str) -> Option<(TPlace, Ty, bool)> {
        // `push(&mut buf, x)` (journey 18): the sequence is passed as it is,
        // and so is a reference variable to one; delete the `&mut`.
        if let ExprKind::Ref { mutable, place } = &arg.kind {
            let mut seq_mutable = false;
            // The sequence's type already failed (`var v: Vec<u8>`): the `&`
            // is still a mistake of its own, but mutability is unknown.
            let mut seq_failed = false;
            let seq_path = place_path(place).filter(|_| {
                let mark = self.diags.len();
                let seq = self.check_place(place).map(|i| {
                    let i = self.auto_deref(i, place.span);
                    (i.place.ty, i.mutable)
                });
                let _ = self.diags.split_off(mark);
                match seq {
                    Some((Ty::Seq(_), m)) => {
                        seq_mutable = m;
                        true
                    }
                    Some((Ty::Error, _)) => {
                        seq_failed = true;
                        true
                    }
                    _ => false,
                }
            });
            if let Some(p) = seq_path {
                let amp = if *mutable { "&mut" } else { "&" };
                self.diags.push(
                    Diagnostic::error(
                        codes::NOT_A_PLACE,
                        arg.span,
                        format!("`{builtin}` takes the sequence itself, not a reference to it"),
                    )
                    .with_note({
                        let rest = if builtin == "pop" { "" } else { ", ..." };
                        format!(
                            "write `{builtin}({p}{rest})`: a sequence variable is passed as it is, \
                             and so is a reference variable to one (`fn f(out: &mut bytes)` can \
                             call `{builtin}(out{rest})`){}",
                            if seq_mutable || seq_failed {
                                ""
                            } else {
                                "; it must also be mutable: a `var` sequence, or a `&mut` reference"
                            }
                        )
                    })
                    .with_fix(cave_diagnostics::Fix {
                        rationale: format!(
                            "delete the `{amp}`: `{builtin}` takes the sequence itself"
                        ),
                        edits: vec![cave_diagnostics::Edit {
                            span: Span {
                                start: arg.span.start,
                                end: place.span.start,
                            },
                            replacement: String::new(),
                        }],
                    }),
                );
                return None;
            }
        }
        let info = self.check_place(arg)?;
        // A `&[T]`/`&mut [T]` argument is auto-dereferenced to the sequence it
        // refers to, so `len(r)`/`push(r, x)` work on a borrowed sequence.
        let info = self.auto_deref(info, arg.span);
        match &info.place.ty {
            Ty::Seq(elem) => {
                let elem = (**elem).clone();
                Some((info.place, elem, info.mutable))
            }
            Ty::Error => None,
            other => {
                self.diags.push(Diagnostic::error(
                    codes::TYPE_MISMATCH,
                    arg.span,
                    format!("expected an owning sequence, found `{other}`"),
                ));
                None
            }
        }
    }

    fn check_seq_new(&mut self, args: &[Expr], span: Span, expected: Option<Ty>) -> TExpr {
        if !args.is_empty() {
            self.diags.push(Diagnostic::error(
                codes::ARG_COUNT,
                span,
                "`seq_new` takes no arguments",
            ));
        }
        match expected {
            Some(ty @ Ty::Seq(_)) => TExpr {
                kind: TExprKind::SeqNew,
                ty,
                span,
            },
            // The annotation was already reported (an unknown type, say).
            Some(Ty::Error) => self.err_expr(span),
            _ => {
                self.diags.push(Diagnostic::error(
                    codes::SEQ_TYPE_UNINFERRED,
                    span,
                    "cannot infer the element type of `seq_new()`; add a type annotation, e.g. `let a: [i32] = seq_new()`",
                ));
                self.err_expr(span)
            }
        }
    }

    fn check_seq_push(&mut self, args: &[Expr], span: Span) -> TExpr {
        if args.len() != 2 {
            self.diags.push(Diagnostic::error(
                codes::ARG_COUNT,
                span,
                format!(
                    "`push` expects 2 arguments, but {} were supplied",
                    args.len()
                ),
            ));
            for a in args {
                let _ = self.check_expr(a, None);
            }
            return self.err_expr(span);
        }
        let Some((place, elem, mutable)) = self.check_seq_arg(&args[0], "push") else {
            let _ = self.check_expr(&args[1], None);
            return self.err_expr(span);
        };
        if !mutable {
            self.diags.push(Diagnostic::error(
                codes::ASSIGN_WHILE_BORROWED,
                args[0].span,
                if let Some((shared, excl)) = through_shared_ref(&place) {
                    // ADR 0136: a parameter cannot be declared `var`.
                    format!("`push` requires a mutable sequence, but this is reached through a shared reference `{shared}`; a `{excl}` reference is required")
                } else {
                    self.immutable_seq_message("push", &args[0])
                },
            ));
        }
        let value = self.check_expr(&args[1], Some(elem.clone()));
        self.expect_ty(
            &value,
            &elem,
            args[1].span,
            codes::TYPE_MISMATCH,
            "the pushed value",
        );
        // An owning element value is MOVED into the sequence (ADR 0039), so its
        // source is consumed (reusing it is `E0500`).
        let value = self.as_value(value);
        TExpr {
            kind: TExprKind::SeqPush {
                seq: place,
                value: Box::new(value),
            },
            ty: Ty::Unit,
            span,
        }
    }

    /// `pop(seq)` — remove and move out the LAST element of an owning sequence,
    /// yielding `std::Option<T>` (`Some(last)` or `None` if empty) (ADR 0040). The
    /// popped element is moved to the caller; the remaining elements stay owned by
    /// the sequence. Rejected while an element of the sequence is borrowed (the
    /// element reference loans the whole sequence, ADR 0039).
    fn check_seq_pop(&mut self, args: &[Expr], span: Span) -> TExpr {
        if args.len() != 1 {
            self.diags.push(Diagnostic::error(
                codes::ARG_COUNT,
                span,
                format!("`pop` expects 1 argument, but {} were supplied", args.len()),
            ));
            for a in args {
                let _ = self.check_expr(a, None);
            }
            return self.err_expr(span);
        }
        let Some((place, elem, mutable)) = self.check_seq_arg(&args[0], "pop") else {
            return self.err_expr(span);
        };
        if !mutable {
            self.diags.push(Diagnostic::error(
                codes::ASSIGN_WHILE_BORROWED,
                args[0].span,
                if let Some((shared, excl)) = through_shared_ref(&place) {
                    // ADR 0136: a parameter cannot be declared `var`.
                    format!("`pop` requires a mutable sequence, but this is reached through a shared reference `{shared}`; a `{excl}` reference is required")
                } else {
                    self.immutable_seq_message("pop", &args[0])
                },
            ));
        }
        // `pop` yields `std::Option<T>`, so that type must be in scope (`use
        // std::Option`). Guard before instantiating so the diagnostic is clear
        // rather than "`std::Option` is not generic".
        if !self.generic_enums.contains_key(STD_OPTION) {
            self.diags.push(
                Diagnostic::error(
                    codes::UNDEFINED_NAME,
                    span,
                    "`pop` yields a `std::Option` value, which is not in scope",
                )
                .with_note("bring it into scope with `use std::Option`"),
            );
            return self.err_expr(span);
        }
        // `pop` yields `Option<T>` for the element type T (ADR 0040); instantiate
        // the enum (registering it for codegen) and read its variant indices.
        let opt_ty = self.instantiate_enum(STD_OPTION, std::slice::from_ref(&elem), span);
        let Ty::Enum(inst) = opt_ty.clone() else {
            return self.err_expr(span);
        };
        let def = self.enums.get(&inst).cloned().expect("Option instance");
        let (some_variant, _) = def.variant("Some").expect("Option::Some");
        let (none_variant, _) = def.variant("None").expect("Option::None");
        TExpr {
            kind: TExprKind::SeqPop {
                seq: place,
                some_variant,
                none_variant,
            },
            ty: opt_ty,
            span,
        }
    }

    /// `swap(seq, a, b)` (ADR 0176): exchange elements `a` and `b` of a mutable
    /// sequence in place. Like `push` and `pop` it is a write to the sequence,
    /// so no element borrow may be live across it. A `str` is not accepted:
    /// exchanging its bytes could break UTF-8. Like `pop`, `swap` is not
    /// reserved: a program's own `fn swap` is called instead.
    fn check_seq_swap(&mut self, args: &[Expr], span: Span) -> TExpr {
        if args.len() != 3 {
            self.diags.push(Diagnostic::error(
                codes::ARG_COUNT,
                span,
                format!(
                    "`swap` expects 3 arguments (a sequence and two indices), but {} were supplied",
                    args.len()
                ),
            ));
            for a in args {
                let _ = self.check_expr(a, None);
            }
            return self.err_expr(span);
        }
        let Some((place, _elem, mutable)) = self.check_seq_arg(&args[0], "swap") else {
            let _ = self.check_expr(&args[1], None);
            let _ = self.check_expr(&args[2], None);
            return self.err_expr(span);
        };
        if !mutable {
            self.diags.push(Diagnostic::error(
                codes::ASSIGN_WHILE_BORROWED,
                args[0].span,
                if let Some((shared, excl)) = through_shared_ref(&place) {
                    format!("`swap` requires a mutable sequence, but this is reached through a shared reference `{shared}`; a `{excl}` reference is required")
                } else {
                    self.immutable_seq_message("swap", &args[0])
                },
            ));
        }
        let mut idx = Vec::new();
        for a in &args[1..] {
            let t = self.check_expr(a, None);
            if !t.ty.is_int() && t.ty != Ty::Error {
                self.diags.push(Diagnostic::error(
                    codes::INDEX_NOT_INT,
                    a.span,
                    format!("index must be an integer, found `{}`", t.ty),
                ));
            }
            idx.push(t);
        }
        let b = idx.pop().expect("two indices");
        let a = idx.pop().expect("two indices");
        TExpr {
            kind: TExprKind::SeqSwap {
                seq: place,
                a: Box::new(a),
                b: Box::new(b),
            },
            ty: Ty::Unit,
            span,
        }
    }

    /// Resolve an argument expected to be a "sequence-like" owning buffer
    /// (`[T]`, `bytes`, or `str`), auto-dereferencing a reference. Returns the
    /// place, its element type, and whether it is mutable. Used for `len` and
    /// indexing, which apply uniformly and never mutate the buffer's length.
    fn check_seqlike_arg(&mut self, arg: &Expr) -> Option<(TPlace, Ty, bool)> {
        let info = self.check_place(arg)?;
        let info = self.auto_deref(info, arg.span);
        match info.place.ty.seq_elem() {
            Some(elem) => Some((info.place, elem, info.mutable)),
            None if info.place.ty == Ty::Error => None,
            None => {
                self.diags.push(Diagnostic::error(
                    codes::TYPE_MISMATCH,
                    arg.span,
                    format!(
                        "expected a sequence, `bytes`, or `str`, found `{}`",
                        info.place.ty
                    ),
                ));
                None
            }
        }
    }

    fn check_seq_len(&mut self, args: &[Expr], span: Span) -> TExpr {
        if args.len() != 1 {
            self.diags.push(Diagnostic::error(
                codes::ARG_COUNT,
                span,
                format!("`len` expects 1 argument, but {} were supplied", args.len()),
            ));
            for a in args {
                let _ = self.check_expr(a, None);
            }
            return self.err_expr(span);
        }
        // `len(&xs)` / `len(&s.v)`: `len` takes the value itself. Only when a
        // trial `len` of the bare place is clean, so deleting the `&` fixes
        // this E0315 (review AM). A move or borrow conflict on the place is
        // found later and still applies; the CLI then drops the edit
        // (review AO).
        if let ExprKind::Ref { mutable, place } = &args[0].kind {
            if let Some(p) = place_path(place) {
                let mark = self.diags.len();
                let _ = self.check_seq_len(std::slice::from_ref(&**place), span);
                let clean = self.diags.len() == mark;
                let _ = self.diags.split_off(mark);
                if clean {
                    let amp = if *mutable { "&mut" } else { "&" };
                    self.diags.push(
                        Diagnostic::error(
                            codes::NOT_A_PLACE,
                            args[0].span,
                            "`len` takes the value itself, not a reference to it",
                        )
                        .with_note(format!(
                            "write `len({p})`: a value is passed to `len` as it is, and so is a \
                             reference variable (`fn f(r: &[i32])` can call `len(r)`)"
                        ))
                        .with_fix(cave_diagnostics::Fix {
                            rationale: format!("delete the `{amp}`: `len` takes the value itself"),
                            edits: vec![cave_diagnostics::Edit {
                                span: Span {
                                    start: args[0].span.start,
                                    end: place.span.start,
                                },
                                replacement: String::new(),
                            }],
                        }),
                    );
                    return self.err_expr(span);
                }
            }
        }
        // `len(b[i:j])`: a slice expression is not a place. Check it as a
        // value first, as `let s = b[i:j]` would, so an undefined or
        // unsliceable base reports its own error. Only a valid byte slice
        // gets the note, since only then does binding it fix the call
        // (review of 74c3191).
        if matches!(args[0].kind, ExprKind::Slice { .. }) {
            let before = self.diags.len();
            let t = self.check_expr(&args[0], None);
            if self.diags.len() == before {
                let mut d = Diagnostic::error(
                    codes::NOT_A_PLACE,
                    args[0].span,
                    "this expression is not a place; only variables, fields, elements, and \
                     dereferences can be assigned or projected",
                );
                if matches!(t.ty, Ty::ByteSlice) {
                    d = d.with_note(
                        "a slice expression is a temporary view, not a place; to take its \
                         `len`, bind it first, e.g. `let s = b[i:j]`, then `len(s)`",
                    );
                }
                self.diags.push(d);
            }
            return self.err_expr(span);
        }
        // `len(names[i])` / `len(&names[i])` on an owning element: the loop
        // that works borrows it first (journey 13). Worked out before the
        // place check, from a trial check of the base whose findings are
        // dropped (the place check reports them).
        let elem_note = self.owning_elem_len_note(&args[0]);
        // A read-only byte slice has its own length op (ADR 0037); resolve the
        // place once and branch before the seq-like handling.
        let before = self.diags.len();
        let placed = self.check_place(&args[0]);
        // `len("abc")`: the operand must be a place, and a bound one works
        // (queue evaluation). Only for `len`: for `to_str`, a bound literal
        // would still have the wrong type.
        let note = match args[0].kind {
            ExprKind::Str(_) => Some(
                "a string literal is a temporary `str` value, not a place; to take its \
                 `len`, bind it first, e.g. `let s = \"...\"`, then `len(s)`"
                    .to_string(),
            ),
            _ => elem_note,
        };
        if let (None, Some(note)) = (&placed, note) {
            for i in before..self.diags.len() {
                if let Some(d) = self.diags.get_mut(i) {
                    if d.id == codes::NOT_A_PLACE && d.primary == args[0].span {
                        d.notes.push(note.clone());
                    }
                }
            }
        }
        if let Some(info) = placed {
            let info = self.auto_deref(info, args[0].span);
            if matches!(info.place.ty, Ty::ByteSlice) {
                return TExpr {
                    kind: TExprKind::SliceLen {
                        slice: Box::new(TExpr {
                            ty: Ty::ByteSlice,
                            span: args[0].span,
                            kind: TExprKind::Place(info.place),
                        }),
                    },
                    ty: Ty::I32,
                    span,
                };
            }
            match info.place.ty.seq_elem() {
                Some(_) => {
                    return TExpr {
                        kind: TExprKind::SeqLen { seq: info.place },
                        ty: Ty::I32,
                        span,
                    };
                }
                None if info.place.ty == Ty::Error => return self.err_expr(span),
                None => {
                    self.diags.push(Diagnostic::error(
                        codes::TYPE_MISMATCH,
                        args[0].span,
                        format!(
                            "expected a sequence, `bytes`, `str`, or byte slice, found `{}`",
                            info.place.ty
                        ),
                    ));
                    return self.err_expr(span);
                }
            }
        }
        self.err_expr(span)
    }

    /// `is_utf8(bytes) -> bool` — non-trapping validation (reads, no consume).
    fn check_f64_text_intrinsic(&mut self, name: &str, args: &[Expr], span: Span) -> TExpr {
        if name.ends_with("f64_fixed_text") {
            if args.len() != 2 {
                self.diags.push(Diagnostic::error(
                    codes::ARG_COUNT,
                    span,
                    format!("`{name}` expects 2 arguments"),
                ));
                return self.err_expr(span);
            }
            let x = self.check_expr(&args[0], Some(Ty::F64));
            let d = self.check_expr(&args[1], Some(Ty::I32));
            if x.ty != Ty::F64 || d.ty != Ty::I32 {
                self.diags.push(Diagnostic::error(
                    codes::TYPE_MISMATCH,
                    span,
                    format!("`{name}` expects `f64` and `i32`"),
                ));
                return self.err_expr(span);
            }
            return TExpr {
                kind: TExprKind::Call {
                    target: CallTarget::F64FixedText,
                    args: vec![x, d],
                },
                ty: Ty::Array(Box::new(Ty::U8), 336),
                span,
            };
        }
        let parse = name.ends_with("f64_parse_text");
        let (want, target, ty) = if parse {
            (Ty::ByteSlice, CallTarget::F64ParseText, Ty::F64)
        } else if name.ends_with("f64_sqrt") {
            (Ty::F64, CallTarget::F64Sqrt, Ty::F64)
        } else {
            (
                Ty::F64,
                CallTarget::F64Text,
                Ty::Array(Box::new(Ty::U8), 32),
            )
        };
        if args.len() != 1 {
            self.diags.push(Diagnostic::error(
                codes::ARG_COUNT,
                span,
                format!("`{name}` expects 1 argument"),
            ));
            return self.err_expr(span);
        }
        let a = self.check_expr(&args[0], Some(want.clone()));
        if a.ty != want {
            self.diags.push(Diagnostic::error(
                codes::TYPE_MISMATCH,
                args[0].span,
                format!("`{name}` expects `{want}`, found `{}`", a.ty),
            ));
            return self.err_expr(span);
        }
        TExpr {
            kind: TExprKind::Call {
                target,
                args: vec![a],
            },
            ty,
            span,
        }
    }

    fn check_is_utf8(&mut self, args: &[Expr], span: Span) -> TExpr {
        if args.len() != 1 {
            self.diags.push(Diagnostic::error(
                codes::ARG_COUNT,
                span,
                "`is_utf8` expects 1 argument (a `bytes`)",
            ));
            for a in args {
                let _ = self.check_expr(a, None);
            }
            return self.err_expr(span);
        }
        let Some((place, elem, _mut)) = self.check_seqlike_arg(&args[0]) else {
            return self.err_expr(span);
        };
        if elem != Ty::U8 {
            self.diags.push(Diagnostic::error(
                codes::TYPE_MISMATCH,
                args[0].span,
                "`is_utf8` expects a `bytes` (`[u8]`) argument",
            ));
            return self.err_expr(span);
        }
        TExpr {
            kind: TExprKind::Utf8Valid { bytes: place },
            ty: Ty::Bool,
            span,
        }
    }

    /// `to_str(bytes) -> str` — validate-or-trap, moving the buffer.
    fn check_to_str(&mut self, args: &[Expr], span: Span) -> TExpr {
        let Some(place) =
            self.check_move_buffer_arg(args, span, "to_str", Ty::Seq(Box::new(Ty::U8)))
        else {
            return self.err_expr(span);
        };
        TExpr {
            kind: TExprKind::ToStr { value: place },
            ty: Ty::Str,
            span,
        }
    }

    /// `to_bytes(str) -> bytes` — move a string to its bytes (always valid).
    fn check_to_bytes(&mut self, args: &[Expr], span: Span) -> TExpr {
        let Some(place) = self.check_move_buffer_arg(args, span, "to_bytes", Ty::Str) else {
            return self.err_expr(span);
        };
        TExpr {
            kind: TExprKind::ToBytes { value: place },
            ty: Ty::Seq(Box::new(Ty::U8)),
            span,
        }
    }

    /// `file_adopt(fd: i32) -> File` — wrap a descriptor into an owning `File`
    /// (ADR 0028). The low-level constructor the `fs` module uses after a
    /// successful open; ownership of closing the descriptor passes to the File.
    fn check_file_adopt(&mut self, args: &[Expr], name_span: Span, span: Span) -> TExpr {
        if !self.in_fs_module(name_span, "file_adopt") {
            for a in args {
                let _ = self.check_expr(a, None);
            }
            return self.err_expr(span);
        }
        if args.len() != 1 {
            self.diags.push(Diagnostic::error(
                codes::ARG_COUNT,
                span,
                format!(
                    "`file_adopt` expects 1 argument, but {} were supplied",
                    args.len()
                ),
            ));
            for a in args {
                let _ = self.check_expr(a, None);
            }
            return self.err_expr(span);
        }
        let a = self.check_expr(&args[0], Some(Ty::I32));
        self.expect_ty(
            &a,
            &Ty::I32,
            args[0].span,
            codes::TYPE_MISMATCH,
            "this descriptor",
        );
        TExpr {
            kind: TExprKind::FileAdopt(Box::new(a)),
            ty: Ty::File,
            span,
        }
    }

    /// `file_release(f: File) -> i32` — **consume** a handle and yield its raw
    /// descriptor *without closing it* (ADR 0028): the caller takes back the
    /// responsibility to close. Used by `fs::close` (to close and report) and
    /// `fs::into_fd` (explicit ownership transfer); because the File is moved,
    /// it is not also dropped.
    fn check_file_release(&mut self, args: &[Expr], name_span: Span, span: Span) -> TExpr {
        if !self.in_fs_module(name_span, "file_release") {
            for a in args {
                let _ = self.check_expr(a, None);
            }
            return self.err_expr(span);
        }
        let Some(place) = self.check_move_buffer_arg(args, span, "file_release", Ty::File) else {
            return self.err_expr(span);
        };
        TExpr {
            kind: TExprKind::FileRelease(place),
            ty: Ty::I32,
            span,
        }
    }

    /// The `File` intrinsics (`file_adopt`/`file_release`) are the unsafe
    /// primitive layer of the owning-handle type (ADR 0028): `file_adopt` would
    /// let any `i32` masquerade as an owned descriptor, and `file_release` hands
    /// a live handle's descriptor out without closing it. They are callable only
    /// from the built-in `fs` module, which wraps them safely. Ordinary callers
    /// use `fs::open_file`/`create_file`/`read_file`/`write_file`/`close`/
    /// `into_fd`.
    fn in_fs_module(&mut self, span: Span, name: &str) -> bool {
        if self.cur_fn.starts_with("fs::") {
            return true;
        }
        self.diags.push(Diagnostic::error(
            codes::UNDEFINED_NAME,
            span,
            format!(
                "`{name}` is an internal `fs` intrinsic and cannot be called directly; \
                 use the `fs` file-handle operations (e.g. `fs::open_file`, `fs::read_file`, \
                 `fs::into_fd`)"
            ),
        ));
        false
    }

    /// Resolve a single argument that must be a **whole local binding** of
    /// `want` type, to be consumed by move (the conversion transfers ownership
    /// of the buffer; same storage, zero copy).
    fn check_move_buffer_arg(
        &mut self,
        args: &[Expr],
        span: Span,
        name: &str,
        want: Ty,
    ) -> Option<TPlace> {
        if args.len() != 1 {
            self.diags.push(Diagnostic::error(
                codes::ARG_COUNT,
                span,
                format!("`{name}` expects 1 argument"),
            ));
            for a in args {
                let _ = self.check_expr(a, None);
            }
            return None;
        }
        // `to_bytes("text")`: the conversion moves a binding, so a literal
        // must be bound first (A2 evaluation, 2026-12).
        // Only where a `str` is wanted (`to_bytes`): for `to_str` or
        // `file_release` a bound literal would still have the wrong type.
        if want == Ty::Str && matches!(args[0].kind, ExprKind::Str(_)) {
            self.diags.push(
                Diagnostic::error(
                    codes::NOT_A_PLACE,
                    args[0].span,
                    // The generic "not a place … assigned or projected" text
                    // does not fit a call argument (STARTTLS evaluation,
                    // Sonnet, 2026-12-09).
                    format!("`{name}` needs a binding to move from, not a string literal"),
                )
                .with_note(format!(
                    "`{name}` converts a binding by moving it, and a string literal is a \
                     temporary value: bind it first, e.g. `let s = \"...\"`, then `{name}(s)`{}",
                    if name == "to_bytes" {
                        ", or copy the literal with `std::bytes_from_str(\"...\")`"
                    } else {
                        ""
                    }
                )),
            );
            return None;
        }
        let info = self.check_place(&args[0])?;
        if info.place.ty != want {
            let mut d = Diagnostic::error(
                codes::TYPE_MISMATCH,
                args[0].span,
                format!(
                    "`{name}` expects a `{want}` argument, found `{}`",
                    info.place.ty
                ),
            );
            // `to_bytes(t)` with `t: &str` (journey 7, Sonnet, 2026-12-11):
            // the same copy as for `to_bytes(*t)` below.
            if let (Ty::Str, Ty::Ref { mutable, inner }, ExprKind::Name(r)) =
                (&want, &info.place.ty, &args[0].kind)
            {
                if **inner == Ty::Str {
                    let arg = if *mutable {
                        format!("&*{r}")
                    } else {
                        r.clone()
                    };
                    d = d.with_note(format!(
                        "`{r}` is borrowed text, which `{name}` cannot take; to copy it into a \
                         new buffer, write `var b: bytes = seq_new()`, then \
                         `std::append_str(&mut b, {arg})`"
                    ));
                }
            }
            self.diags.push(d);
            return None;
        }
        // Moving requires a whole binding (partial moves are unsupported).
        if !matches!(info.place.root, TPlaceRoot::Local(_)) || !info.place.proj.is_empty() {
            let mut d = Diagnostic::error(
                if info
                    .place
                    .proj
                    .iter()
                    .any(|proj| matches!(proj, TProj::Field(_)))
                {
                    codes::PARTIAL_MOVE
                } else {
                    codes::MOVE_EXCLUSIVE_REF
                },
                args[0].span,
                format!("`{name}` must be given a whole variable to move"),
            );
            // `to_bytes(*text)` with `text: &str`: borrowed text cannot be
            // moved, but it can be copied (ADR 0140, repair evaluation).
            if want == Ty::Str
                && info.place.proj.is_empty()
                && matches!(info.place.root, TPlaceRoot::Deref(_))
            {
                let r = match &args[0].kind {
                    ExprKind::Deref(inner) => match &inner.kind {
                        ExprKind::Name(n) => n.clone(),
                        _ => "r".to_string(),
                    },
                    _ => "r".to_string(),
                };
                // `append_str` takes `&str`: a shared reference passes as it
                // is, an exclusive one is reborrowed shared, `&*r` (review AO1).
                let exclusive = matches!(
                    &info.place.root,
                    TPlaceRoot::Deref(e) if matches!(e.ty, Ty::Ref { mutable: true, .. })
                );
                let arg = if exclusive {
                    format!("&*{r}")
                } else {
                    r.clone()
                };
                d = d.with_note(format!(
                    "`*{r}` is borrowed text, which `{name}` cannot take; to copy it into a new \
                     buffer, write `var b: bytes = seq_new()`, then `std::append_str(&mut b, {arg})`"
                ));
            }
            self.diags.push(d);
            return None;
        }
        Some(info.place)
    }

    /// A literal of a generic struct (ADR 0182): the type arguments come from
    /// the expected type when it is an instance of this struct, else from the
    /// field values (as for a generic enum variant). The literal is then
    /// checked as a literal of the instance.
    #[inline(never)]
    fn check_generic_struct_lit(
        &mut self,
        base: &str,
        name_span: Span,
        fields: &[FieldInit],
        span: Span,
        expected: Option<Ty>,
    ) -> TExpr {
        let params = self.generic_structs[base].params.clone();
        let decls = self.generic_structs[base].fields.clone();
        let mut subst: HashMap<String, Ty> = HashMap::new();
        let from_expected = match &expected {
            Some(Ty::Struct(inst))
                if self.struct_base.get(inst).map(String::as_str) == Some(base) =>
            {
                let args = self.struct_args[inst].clone();
                for (p, a) in params.iter().zip(&args) {
                    subst.insert(p.clone(), a.clone());
                }
                true
            }
            _ => false,
        };
        let mut trial = Vec::new();
        if !from_expected {
            // A literal defers only to an integer binding (ADR 0184); else
            // inference is redone in source order, as before.
            let start = self.diags.len();
            let mut defer_literals = true;
            loop {
                // Infer from the values. This is a trial check: its findings are
                // set aside, because the literal is checked again against the
                // instance (with each field's type expected, so `seq_new()`
                // resolves there). A conflict between two fields is kept.
                for (fname, decl) in &decls {
                    let Some(fi) = fields.iter().find(|f| f.name == *fname) else {
                        continue;
                    };
                    // A field whose type names no parameter cannot bind one.
                    if !texpr_mentions(decl, &params) {
                        continue;
                    }
                    // An integer literal for a bare parameter takes the type the
                    // other fields give it (ADR 0184), else `i32` below.
                    if defer_literals
                        && is_int_literal(&fi.value)
                        && matches!(&decl.kind, TypeExprKind::Name(n) if params.contains(n))
                    {
                        continue;
                    }
                    let before = self.diags.len();
                    let tv = self.check_expr(&fi.value, None);
                    trial.extend(self.diags.split_off(before));
                    if !self.has_error(&tv.ty) {
                        self.unify_texpr(decl, &tv.ty, &params, &mut subst, fi.value.span);
                    }
                }
                for (fname, decl) in &decls {
                    let Some(fi) = fields.iter().find(|f| f.name == *fname) else {
                        continue;
                    };
                    if let TypeExprKind::Name(n) = &decl.kind {
                        if is_int_literal(&fi.value) && params.contains(n) && !subst.contains_key(n)
                        {
                            let before = self.diags.len();
                            let tv = self.check_expr(&fi.value, None);
                            trial.extend(self.diags.split_off(before));
                            self.unify_texpr(decl, &tv.ty, &params, &mut subst, fi.value.span);
                        }
                    }
                }
                let clash = decls.iter().any(|(fname, decl)| {
                    matches!(&decl.kind, TypeExprKind::Name(n)
                    if fields.iter().any(|f| f.name == *fname && is_int_literal(&f.value))
                        && subst.get(n).is_some_and(|t| !t.is_int() && !self.has_error(t)))
                });
                if !(clash && defer_literals) {
                    break;
                }
                let _ = self.diags.split_off(start);
                trial.clear();
                subst.clear();
                defer_literals = false;
            }
        }
        // The trial's findings are kept, except the ones that arise only
        // because it has no expected type (`seq_new()`'s element, an
        // uninferrable variant): the recheck below settles those. Others
        // may be made once only (an instance's E0313 or depth limit is
        // memoized), so dropping them could leave an invalid literal with no
        // error (review of ADR 0182); repeats are removed.
        let start = self.diags.len();
        let out = self.finish_generic_struct_lit(base, name_span, fields, span, &params, &subst);
        trial.retain(|d| d.id != codes::SEQ_TYPE_UNINFERRED && d.id != codes::AMBIGUOUS_TYPE_ARG);
        self.diags.restore(trial);
        self.diags.drop_repeats_since(start);
        out
    }

    fn finish_generic_struct_lit(
        &mut self,
        base: &str,
        name_span: Span,
        fields: &[FieldInit],
        span: Span,
        params: &[String],
        subst: &HashMap<String, Ty>,
    ) -> TExpr {
        let mut args = Vec::new();
        for p in params {
            match subst.get(p) {
                Some(t) => args.push(t.clone()),
                None => {
                    self.diags.push(Diagnostic::error(
                        codes::AMBIGUOUS_TYPE_ARG,
                        name_span,
                        format!(
                            "cannot infer type parameter `{p}` of `{}`; annotate the \
                             binding's type (e.g. `{}<...>`)",
                            display_name(base),
                            display_name(base)
                        ),
                    ));
                    // Report the fields' own errors once (an undefined name
                    // leaves its parameter unbound).
                    for fi in fields {
                        let _ = self.check_expr(&fi.value, None);
                    }
                    return self.err_expr(span);
                }
            }
        }
        let Ty::Struct(inst) = self.instantiate_struct(base, &args, name_span) else {
            return self.err_expr(span);
        };
        self.check_struct_lit(&inst, name_span, fields, span)
    }

    fn check_struct_lit(
        &mut self,
        name: &str,
        name_span: Span,
        fields: &[FieldInit],
        span: Span,
    ) -> TExpr {
        let Some(def) = self.structs.get(name).cloned() else {
            if !self.failed_items.contains(name) {
                self.diags.push(Diagnostic::error(
                    codes::UNKNOWN_STRUCT,
                    name_span,
                    format!("unknown struct `{}`", display_name(name)),
                ));
            }
            for f in fields {
                let _ = self.check_expr(&f.value, None);
            }
            return self.err_expr(span);
        };

        // Check each supplied field, tracking which declared fields are set.
        let mut set = vec![false; def.fields.len()];
        let mut ordered = Vec::with_capacity(fields.len());
        let mut seen: HashSet<String> = HashSet::new();
        for fi in fields {
            match def.field(&fi.name) {
                Some((idx, fty)) => {
                    if !seen.insert(fi.name.clone()) {
                        self.diags.push(Diagnostic::error(
                            codes::STRUCT_LIT,
                            fi.name_span,
                            format!("field `{}` is set more than once", fi.name),
                        ));
                    }
                    let fty = fty.clone();
                    let tv = self.check_expr(&fi.value, Some(fty.clone()));
                    self.expect_ty(&tv, &fty, fi.value.span, codes::TYPE_MISMATCH, "this field");
                    // An owning field value is MOVED into the struct (ADR 0038),
                    // so its source is consumed, not copied-and-double-freed.
                    let tv = self.as_value(tv);
                    set[idx as usize] = true;
                    ordered.push((idx, tv));
                }
                None => {
                    self.diags.push(Diagnostic::error(
                        codes::STRUCT_LIT,
                        fi.name_span,
                        format!("struct `{}` has no field `{}`", display_name(name), fi.name),
                    ));
                    let _ = self.check_expr(&fi.value, None);
                }
            }
        }

        // Every field must be set exactly once (no uninitialized memory).
        let missing: Vec<&str> = def
            .fields
            .iter()
            .zip(set.iter())
            .filter(|(_, v)| !**v)
            .map(|(f, _)| f.name.as_str())
            .collect();
        if !missing.is_empty() {
            self.diags.push(Diagnostic::error(
                codes::STRUCT_LIT,
                name_span,
                format!(
                    "missing field(s) in `{}` literal: {}",
                    display_name(name),
                    missing.join(", ")
                ),
            ));
            return self.err_expr(span);
        }

        TExpr {
            kind: TExprKind::StructLit {
                name: name.to_string(),
                fields: ordered,
            },
            ty: Ty::Struct(name.to_string()),
            span,
        }
    }

    fn check_array_lit(&mut self, elems: &[Expr], span: Span, expected: Option<Ty>) -> TExpr {
        // Determine an element-type hint from the expected array type.
        let (elem_hint, expected_len) = match &expected {
            Some(Ty::Array(e, n)) => (Some((**e).clone()), Some(*n)),
            _ => (None, None),
        };

        let mut telems = Vec::with_capacity(elems.len());
        let mut elem_ty: Option<Ty> = elem_hint.clone();
        for (i, e) in elems.iter().enumerate() {
            let hint = elem_ty.clone();
            let te = self.check_expr(e, hint);
            if i == 0 && elem_ty.is_none() {
                elem_ty = Some(te.ty.clone());
            } else if let Some(expected_elem) = &elem_ty {
                if te.ty != *expected_elem && te.ty != Ty::Error && *expected_elem != Ty::Error {
                    self.diags.push(Diagnostic::error(
                        codes::ELEM_TYPE_MISMATCH,
                        e.span,
                        format!(
                            "array element has type `{}`, expected `{}`",
                            te.ty, expected_elem
                        ),
                    ));
                }
            }
            telems.push(te);
        }
        let elem_ty = elem_ty.unwrap_or(Ty::Error);
        // Only when nothing was expected: an expected type was resolved (and
        // its element checked) already. A rejected literal has an error
        // type, so an enclosing literal does not report it again.
        let rejected = expected.is_none() && self.reject_owning_array_elem(&elem_ty, span);
        let len = elems.len() as u32;
        if let Some(n) = expected_len {
            if n != len {
                self.diags.push(Diagnostic::error(
                    codes::ARRAY_LEN_MISMATCH,
                    span,
                    format!("array literal has {len} element(s) but type expects {n}"),
                ));
            }
        }
        TExpr {
            kind: TExprKind::ArrayLit(telems),
            // A rejected literal is an error value, so a later use of its
            // binding does not report `[<error>; N]` (review of e7f3a7e).
            ty: if rejected {
                Ty::Error
            } else {
                Ty::Array(Box::new(elem_ty), len)
            },
            span,
        }
    }

    /// E0506 for an array literal whose element type was inferred from its
    /// elements and is move-only: the same rule an annotated `[T; N]` gets
    /// (ADR 0022). Arrays have no element destructors and an array literal
    /// copies its elements, so an owned value placed in one stayed owned by
    /// its binding too: for a `str` or `bytes` that was a use-after-free once
    /// the binding was consumed (review of e7f3a7e), and for other owning
    /// types a leak or two owners. Returns whether it reported.
    /// String literals also own their buffers, even when there is no other
    /// owner. A sequence drops them at scope exit (beta decision L4).
    fn reject_owning_array_elem(&mut self, elem: &Ty, span: Span) -> bool {
        if *elem != Ty::Error && self.enums.is_move_only(elem) {
            self.diags.push(
                Diagnostic::error(
                    codes::SEQ_IN_AGGREGATE,
                    span,
                    format!("a move-only type `{elem}` is not allowed as an array element"),
                )
                .with_note(
                    "an array has no element destructors, so it cannot own values; \
                     use a sequence (`seq_new()` and `push`) to hold owning values",
                ),
            );
            return true;
        }
        false
    }

    fn check_array_repeat(
        &mut self,
        value: &Expr,
        len: u64,
        span: Span,
        expected: Option<Ty>,
    ) -> TExpr {
        let elem_hint = match &expected {
            Some(Ty::Array(e, _)) => Some((**e).clone()),
            _ => None,
        };
        let tv = self.check_expr(value, elem_hint);
        let rejected = expected.is_none() && self.reject_owning_array_elem(&tv.ty, span);
        let len32 = if len == 0 || len > u32::MAX as u64 {
            self.diags.push(Diagnostic::error(
                codes::BAD_ARRAY_LEN,
                span,
                format!(
                    "invalid array length {len}; must be between 1 and {}",
                    u32::MAX
                ),
            ));
            0
        } else {
            len as u32
        };
        if let Some(Ty::Array(_, n)) = &expected {
            if *n != len32 {
                self.diags.push(Diagnostic::error(
                    codes::ARRAY_LEN_MISMATCH,
                    span,
                    format!("array literal has length {len32} but type expects {n}"),
                ));
            }
        }
        let ty = if rejected {
            Ty::Error
        } else {
            Ty::Array(Box::new(tv.ty.clone()), len32)
        };
        TExpr {
            kind: TExprKind::ArrayRepeat {
                value: Box::new(tv),
                len: len32,
            },
            ty,
            span,
        }
    }

    // ----- helpers -------------------------------------------------------

    /// An integer mismatch involving a plain local declared without a type
    /// (`var total = 0 - 1`, later `total = column_int(..)` or `return total`
    /// in an `i64` function): report it with a label on the initializer that
    /// fixed the local's type, and a note (ADR 0134, A2 evaluation 2026-12).
    /// `local` is the expression naming the local; `local_ty` is its type and
    /// `other` the type it met. The expected/found order follows the context:
    /// for an assignment the local is expected, for a return it is found.
    /// Returns whether it reported.
    fn inferred_int_mismatch(
        &mut self,
        local: &Expr,
        local_ty: &Ty,
        other: &Ty,
        span: Span,
        code: DiagnosticId,
        context: &str,
    ) -> bool {
        let ExprKind::Name(name) = &local.kind else {
            return false;
        };
        let Some(b) = self.lookup(name) else {
            return false;
        };
        let Some((init_span, literal)) = b.inferred_init else {
            return false;
        };
        if !(local_ty.is_int() && other.is_int()) || local_ty == other || b.ty != *local_ty {
            return false;
        }
        let (want, found) = if context == "the assigned value" {
            (local_ty, other)
        } else {
            (other, local_ty)
        };
        // An assignment needs a `var` anyway (a `let` target is also E0202),
        // so the combined fix there is `var` (review nit).
        let kw = if b.mutable || context == "the assigned value" {
            "var"
        } else {
            "let"
        };
        // Only widening to `i64` is certain: every literal that typed as
        // `i32` or `u8` fits it; `u8`/`i32` might not hold the literal.
        let note = if literal && *other == Ty::I64 {
            format!(
                "`{name}` has no type annotation, so it took `{local_ty}` from its \
                 initializer; to hold `{other}`, declare it with the type: \
                 `{kw} {name}: {other} = ...`"
            )
        } else {
            format!(
                "`{name}` has no type annotation, so it took `{local_ty}` from its \
                 initializer; convert explicitly with `as {want}`, or declare `{name}` \
                 with the type you need and convert the initializer"
            )
        };
        self.diags.push(
            Diagnostic::error(
                code,
                span,
                format!("expected `{want}` for {context}, found `{found}`"),
            )
            .with_label(init_span, format!("`{name}` got type `{local_ty}` here"))
            .with_note(note),
        );
        true
    }

    fn expect_ty(&mut self, got: &TExpr, want: &Ty, span: Span, code: DiagnosticId, context: &str) {
        // A type that merely wraps an error (`&<error>`) follows an error
        // already reported; a second mismatch would only be noise.
        if got.ty == *want || contains_error(&got.ty) || contains_error(want) {
            return;
        }
        // A byte slice and a reference to a whole `bytes` buffer both print as
        // `&[u8]`, so the plain message would read "expected `&[u8]`, found
        // `&[u8]`". Name them apart, with the conversion that works (ADR 0138).
        let slice_pair = match (&got.ty, want) {
            (Ty::ByteSlice, w) if whole_bytes_ref(w) == Some(false) => Some((
                format!("expected a reference to a whole `bytes` buffer (`&bytes`) for {context}, found a byte slice (`&[u8]`, from `buf[a:b]`)"),
                "a slice cannot be turned into a whole-buffer reference: copy the range into its own `bytes` with `std::append_byte_slice`; or, if you meant the whole buffer, pass `&buf`",
            )),
            (Ty::ByteSlice, w) if whole_bytes_ref(w) == Some(true) => Some((
                format!("expected an exclusive reference to a whole `bytes` buffer (`&mut bytes`) for {context}, found a read-only byte slice (`&[u8]`, from `buf[a:b]`)"),
                "a slice is read-only and cannot be made mutable; pass the buffer itself: `&mut buf`",
            )),
            (g, Ty::ByteSlice) if whole_bytes_ref(g) == Some(false) => Some((
                format!("expected a byte slice (`&[u8]`) for {context}, found a reference to a whole `bytes` buffer (`&bytes`)"),
                "pass the whole buffer as a slice: `buf[0:len(buf)]`",
            )),
            (g, Ty::ByteSlice) if whole_bytes_ref(g) == Some(true) => Some((
                format!("expected a byte slice (`&[u8]`) for {context}, found an exclusive reference to a whole `bytes` buffer (`&mut bytes`)"),
                "pass the whole buffer as a slice: `buf[0:len(buf)]`",
            )),
            _ => None,
        };
        if let Some((msg, note)) = slice_pair {
            self.diags
                .push(Diagnostic::error(code, span, msg).with_note(note));
            return;
        }
        let mut d = Diagnostic::error(
            code,
            span,
            format!("expected `{want}` for {context}, found `{}`", got.ty),
        );
        // An annotated binding whose initializer has another integer type
        // (`let total: i64 = len(xs)`): say where the type came from and the
        // two ways out (ADR 0140, repair evaluation). Only for `let x: T = e`;
        // an unannotated binding takes the initializer's type (ADR 0134).
        if context == "this binding" && got.ty.is_int() && want.is_int() {
            let narrowing = int_bits(want) < int_bits(&got.ty);
            // `as` binds tighter than `+`, so `a + b as i64` converts `b` only.
            let conv = if matches!(got.kind, TExprKind::Binary { .. }) {
                format!("wrap it in parentheses and convert it: `(…) as {want}`")
            } else {
                format!("convert it with `as {want}`")
            };
            d = d.with_note(format!(
                "the initializer has type `{g}`: {conv}{trap}, or declare the binding as `{g}`",
                g = got.ty,
                trap = if narrowing {
                    " (it traps at run time if the value does not fit)"
                } else {
                    ""
                },
            ));
        }
        // A string literal where `&str` is wanted: the most common first error
        // for newcomers (A2 evaluation, 2026-12). A note, not a fix: the
        // repair adds a statement, and the binding's name is the author's.
        if matches!(got.kind, TExprKind::StrLit(_))
            && matches!(want, Ty::Ref { mutable: false, inner } if **inner == Ty::Str)
        {
            d = d.with_note(STR_LITERAL_NOTE);
        }
        // A variable (or field/element) of type `T` where `&T`/`&mut T` is
        // wanted: borrow it (A2 evaluation, 2026-12). Only for an argument or
        // a binding: elsewhere (an assignment to a `var` reference) the borrow
        // is rejected anyway (ADR 0127 review).
        if let (TExprKind::Place(_) | TExprKind::Move(_), Ty::Ref { mutable, inner }, true) = (
            &got.kind,
            want,
            matches!(context, "this argument" | "this binding"),
        ) {
            if **inner == got.ty {
                let note = match (self.in_generic_args, *mutable) {
                    // A borrow written in a generic call is E0409, and a
                    // generic function cannot take `&mut` (language reference).
                    (true, false) => "this expects a reference, but a generic function does not \
                         accept a borrow written in the call: bind it first \
                         (`let r = &x`), then pass `r`"
                        .to_string(),
                    (true, true) => "this expects an exclusive reference `&mut`, which a generic \
                         function cannot take; make it a non-generic function (no type parameters)"
                        .to_string(),
                    (false, m) => format!(
                        "this expects a reference: borrow the value by writing `{}` before it",
                        if m { "&mut" } else { "&" }
                    ),
                };
                d = d.with_note(note);
            }
        }
        // A call's result of type `T` passed where `&T` is wanted: ADR 0217
        // lets the argument borrow it directly (shared only, not in a
        // generic call). Held-out evaluation 2026-12-13: the model bound
        // each result first, not knowing this.
        // A `bytes` result where a byte slice `&[u8]` is wanted works the
        // same way: `&buf` becomes the whole slice (ADR 0037).
        let bytes_to_slice = *want == Ty::ByteSlice && got.ty == Ty::Seq(Box::new(Ty::U8));
        // `f()?` too: `&f()?` borrows the unwrapped result the same way.
        let call_result = match &got.kind {
            TExprKind::Call { .. } => true,
            TExprKind::Try { operand, .. } => matches!(operand.kind, TExprKind::Call { .. }),
            _ => false,
        };
        if let (true, "this argument", false) = (call_result, context, self.in_generic_args) {
            let borrowable = bytes_to_slice
                || matches!(want, Ty::Ref { mutable: false, inner } if **inner == got.ty);
            if borrowable {
                d = d.with_note(
                    "this expects a reference: borrow the call's result by writing `&` before \
                     the call; it lives until this call returns",
                );
            }
        }
        // Text where bytes are wanted, or bytes where text is wanted: the
        // most frequent E0300 in beta journeys 14 to 17. No conversion is
        // implicit; name the text and byte forms of the two common writers.
        if matches!(context, "this argument" | "this binding") {
            let is_str_ref =
                |t: &Ty| matches!(t, Ty::Ref { mutable: false, inner } if **inner == Ty::Str);
            let is_bytes_read = |t: &Ty| *t == Ty::ByteSlice || whole_bytes_ref(t) == Some(false);
            // A string literal (`fs::write_all(2, "x")`) is text too (review AL).
            let is_text = is_str_ref(&got.ty)
                || (got.ty == Ty::Str && matches!(got.kind, TExprKind::StrLit(_)));
            if is_text && is_bytes_read(want) {
                d = d.with_note(STR_FOR_BYTES_NOTE);
            } else if is_bytes_read(&got.ty) && is_str_ref(want) {
                d = d.with_note(BYTES_FOR_STR_NOTE);
            }
        }
        self.diags.push(d);
    }

    fn err_expr(&self, span: Span) -> TExpr {
        TExpr {
            kind: TExprKind::Int(0),
            ty: Ty::Error,
            span,
        }
    }
}

/// E0300 note: a `&str` passed or bound where `&[u8]`/`&bytes` is wanted.
const STR_FOR_BYTES_NOTE: &str = "text (`str`) is not converted to bytes implicitly. \
     Many functions have a text form named with `_str`: `fs::write_str` for `fs::write_all`, \
     `std::append_str` for `std::append_bytes`, `std::map_put_str` for `std::map_put`. \
     Otherwise turn text you own into bytes with `to_bytes(s)`, which moves it, or copy it \
     with `std::bytes_from_str(&s)` (or `std::bytes_from_str(s)` when `s` is already a \
     `&str`), which only borrows it, and pass that buffer";

/// E0300 note: a `&bytes` or byte slice passed or bound where `&str` is wanted.
const BYTES_FOR_STR_NOTE: &str = "bytes are not converted to text (`str`) implicitly. \
     Many functions have a byte form: `fs::write_all` for `fs::write_str`, \
     `std::append_bytes` for `std::append_str`, and `_bytes` forms such as \
     `fs::create_or_truncate_bytes` for `fs::create_or_truncate`. Otherwise make text from a \
     buffer you own with `std::try_to_str(b)`, which moves it and checks that it is UTF-8; \
     copy a borrowed buffer or a slice into a new one first";

/// A call, optionally followed by error propagation, as in `consume(&make()?)`.
fn is_call_result(expr: &Expr) -> bool {
    matches!(expr.kind, ExprKind::Call { .. })
        || matches!(&expr.kind, ExprKind::Try { expr, .. } if matches!(expr.kind, ExprKind::Call { .. }))
}

/// ADR 0189: a string literal where a Cave function expects `&str` is
/// passed by reference to a temporary that lives for the call.
fn lit_ref(ta: TExpr, want: Option<&Ty>) -> TExpr {
    match want {
        Some(
            w @ Ty::Ref {
                mutable: false,
                inner,
            },
        ) if **inner == Ty::Str && matches!(ta.kind, TExprKind::StrLit(_)) => TExpr {
            span: ta.span,
            ty: w.clone(),
            kind: TExprKind::TempRef(Box::new(ta)),
        },
        _ => ta,
    }
}

/// ADR 0191: a reference to a whole `bytes` buffer where a Cave function
/// expects a slice `&[u8]` is the slice of all of it.
fn whole_slice(ta: TExpr, want: Option<&Ty>) -> TExpr {
    match (want, &ta.ty) {
        (
            Some(Ty::ByteSlice),
            Ty::Ref {
                mutable: false,
                inner,
            },
        ) if **inner == Ty::Seq(Box::new(Ty::U8)) => TExpr {
            span: ta.span,
            ty: Ty::ByteSlice,
            kind: TExprKind::WholeSlice(Box::new(ta)),
        },
        _ => ta,
    }
}

/// A name or a field path (`a`, `a.b.c`) as source text, or `None`.
fn place_path(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(n) => Some(n.clone()),
        ExprKind::Field { base, field, .. } => place_path(base).map(|b| format!("{b}.{field}")),
        _ => None,
    }
}

/// Whether a parameter type is `&str`, where a Cave call accepts a bare
/// string literal (ADR 0189).
fn wants_shared_str(want: Option<&Ty>) -> bool {
    matches!(want, Some(Ty::Ref { mutable: false, inner }) if **inner == Ty::Str)
}

/// The note on `&"text"` as an argument where a Cave function expects `&str`.
const STR_LITERAL_ARG_NOTE: &str = "a string literal is passed to a `&str` parameter as it \
     is: drop the `&`, writing `\"...\"` instead of `&\"...\"`";

const STR_LITERAL_NOTE: &str = "a string literal is an owning `str` value, not a reference \
     or a place: bind it first, e.g. `let s = \"...\"`, then pass `&s`";

/// An expression built only from literals, names, unary and binary
/// operators, fields, indexing and slicing (ADR 0225). Its only possible effect is a
/// trap (a bounds check, division by zero), so as a statement its value is
/// the point, and dropping it is a mistake.
fn is_pure_value(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Bool(_)
        | ExprKind::Str(_)
        | ExprKind::Name(_) => true,
        ExprKind::Unary { expr, .. } => is_pure_value(expr),
        ExprKind::Binary { lhs, rhs, .. } => is_pure_value(lhs) && is_pure_value(rhs),
        ExprKind::Field { base, .. } => is_pure_value(base),
        ExprKind::Index { base, index } => is_pure_value(base) && is_pure_value(index),
        ExprKind::Slice { base, start, end } => {
            is_pure_value(base) && is_pure_value(start) && is_pure_value(end)
        }
        _ => false,
    }
}

/// The operand a binary expression starts with, following left operands:
/// for `-b + c` (parsed as `(-b) + c`) it is `-b`.
fn leftmost_operand(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::Binary { lhs, .. } => leftmost_operand(lhs),
        _ => e,
    }
}

/// Whether a type is, or is built from, the error type.
fn contains_error(t: &Ty) -> bool {
    match t {
        Ty::Error => true,
        Ty::Ref { inner, .. } => contains_error(inner),
        Ty::Array(e, _) | Ty::Seq(e) => contains_error(e),
        _ => false,
    }
}

/// The `std` call for `==`/`!=`/ordering on two `bytes` names, `==`/`!=`
/// between `bytes` and `str` names, or any comparison of two `str`/`&str`
/// operands that are names or plain ASCII literals (`str_operand`, ADR
/// 0239) (E0309). Only for operands written again exactly, so `&a` is
/// certain to borrow `a`. The note translates the comparison; another error
/// in the program (a moved `a`) stays an error.
#[inline(never)]
fn bytes_compare_note(op: BinaryOp, lhs: &Expr, rhs: &Expr, lt: &Ty, rt: &Ty) -> Option<String> {
    let sym = op.symbol();
    let neg = if sym == "!=" { "!" } else { "" };
    // Two `str` (ADR 0239): each side a plain name (`&s`) or a string
    // literal written out again, which `&str` accepts as it is.
    // A `&str` name (a parameter) is passed as it is.
    let is_text = |t: &Ty| match t {
        Ty::Str => Some(false),
        Ty::Ref { inner, .. } if **inner == Ty::Str => Some(true),
        _ => None,
    };
    if let (Some(lr), Some(rr)) = (is_text(lt), is_text(rt)) {
        let a = str_operand(lhs, lr)?;
        let b = str_operand(rhs, rr)?;
        let call = if op.is_ordering() {
            format!("`std::str_cmp({a}, {b}) {sym} 0`")
        } else {
            format!("`{neg}std::str_eq({a}, {b})`")
        };
        let operands = if op.is_ordering() {
            "integers"
        } else {
            "integers and `bool`"
        };
        return Some(format!(
            "`{sym}` compares only {operands}; to compare text by content, write {call}"
        ));
    }
    let (ExprKind::Name(a), ExprKind::Name(b)) = (&lhs.kind, &rhs.kind) else {
        return None;
    };
    let bytes = Ty::Seq(Box::new(Ty::U8));
    let call = if *lt == bytes && *rt == bytes {
        if op.is_ordering() {
            format!("`std::bytes_cmp(&{a}, &{b}) {sym} 0`")
        } else {
            format!("`{neg}std::bytes_eq(&{a}, &{b})`")
        }
    } else if op.is_equality() && *lt == bytes && *rt == Ty::Str {
        format!("`{neg}std::bytes_eq_str(&{a}, &{b})`")
    } else if op.is_equality() && *lt == Ty::Str && *rt == bytes {
        format!("`{neg}std::bytes_eq_str(&{b}, &{a})`")
    } else {
        return None;
    };
    let operands = if op.is_ordering() {
        "integers"
    } else {
        "integers and `bool`"
    };
    Some(format!(
        "`{sym}` compares only {operands}; to compare bytes by content, write {call}"
    ))
}

/// A `str` operand as a `&str` argument: `&name` (`name` when it is
/// already a `&str`), or a string literal
/// written again when it is printable ASCII with nothing to escape.
fn str_operand(e: &Expr, is_ref: bool) -> Option<String> {
    match &e.kind {
        ExprKind::Name(n) if is_ref => Some(n.to_string()),
        ExprKind::Name(n) => Some(format!("&{n}")),
        ExprKind::Str(b)
            if b.iter()
                .all(|&c| (0x20..0x7f).contains(&c) && c != b'"' && c != b'\\') =>
        {
            Some(format!("\"{}\"", String::from_utf8_lossy(b)))
        }
        _ => None,
    }
}

/// The note on `&mut "text"`: an exclusive borrow needs a `var` binding.
const STR_LITERAL_MUT_NOTE: &str = "a string literal is an owning `str` value, not a place: \
     bind it to a mutable variable first, e.g. `var s = \"...\"`, then pass `&mut s`";

/// Where a type appears, which governs whether a reference type is allowed
/// (references may not escape via returns or aggregates; see ADR 0007).
#[derive(Clone, Copy, PartialEq, Eq)]
enum TyCtx {
    Value,
    Param,
    Return,
    Field,
    ArrayElem,
    /// A dynamic sequence's element (`[T]`). Unlike a fixed array, a sequence has
    /// a destructor that drops every element, so an **owning** element — an
    /// owning struct (ADR 0038/0039) and now an owning buffer `str`/`bytes`/`[T]`
    /// (ADR 0041) — is allowed here. References and `File` are not (deferred).
    SeqElem,
    /// An enum variant's payload (ADR 0022): owning types (`str`, `[T]`, nested
    /// enums) are allowed here; references are not.
    EnumPayload,
    RefInner,
}

/// An `f64` operand beside an integer one (ADR 0195): the fix is certain.
/// An integer literal is written with `.0`; any other integer converts with
/// `as f64`.
/// Is the integer literal `v` at `span` written as exactly its decimal
/// digits (not `'a'`, `1_000`, or a value recovered after E0003)? A radix
/// literal (ADR 0235) as long as its decimal form (`0xFFFFF`, 1048575)
/// passes too; the note's `1048575.0` is still the same value.
fn plain_decimal_literal(v: i128, span: Span) -> bool {
    v >= 0 && (span.end - span.start) as usize == v.to_string().len()
}

fn float_mix_note(lhs: &Expr, rhs: &Expr, lt: &Ty, rt: &Ty) -> Option<String> {
    let int_side = if lt.is_float() && rt.is_int() {
        rhs
    } else if rt.is_float() && lt.is_int() {
        lhs
    } else {
        return None;
    };
    Some(match &int_side.kind {
        // Only a literal spelled as plain decimal digits: a char literal, a
        // hex or underscored one, or one recovered after an error has a
        // value whose `.0` form is not what was written (review P).
        ExprKind::Int(v) if plain_decimal_literal(*v, int_side.span) => {
            format!("an integer literal is never an `f64`: write `{v}.0`")
        }
        ExprKind::Int(_) => return None,
        _ => "Cave never converts between integers and `f64` implicitly: convert the integer with `as f64`".to_string(),
    })
}

fn is_primitive_name(n: &str) -> bool {
    matches!(n, "i32" | "i64" | "u8" | "bool" | "bytes" | "str" | "File")
}

fn is_builtin_name(n: &str) -> bool {
    matches!(
        n,
        "print"
            | "seq_new"
            | "push"
            | "len"
            | "is_utf8"
            | "to_str"
            | "to_bytes"
            | "file_adopt"
            | "file_release"
    )
}

/// Is the referent of an FFI buffer-reference parameter a byte buffer this
/// slice supports (ADR 0025)? `&bytes`/`&str` (shared) may borrow either a
/// `bytes` (`[u8]`) buffer or a `str`; `&mut bytes` (exclusive) may borrow only
/// a `bytes` buffer — a foreign write to a `str` could break its UTF-8
/// invariant, so `&mut str` is excluded.
fn is_ffi_buffer_referent(inner: &Ty, mutable: bool) -> bool {
    match inner {
        Ty::Seq(elem) => matches!(**elem, Ty::U8),
        Ty::Str => !mutable,
        _ => false,
    }
}

/// The monomorphized name of a generic instance (ADR 0019): the template's
/// (qualified) base name with a length-prefixed, identifier-safe type-argument
/// suffix. Deterministic and injective: `lib::Option` at `[i32]` ->
/// `lib::Option__G3_i32`. The `::` of the base survives for the injective C
/// symbol encoder (ADR 0017); the suffix uses only `[A-Za-z0-9_]`.
fn mono_name(base: &str, args: &[Ty]) -> String {
    let mut s = format!("{base}__G");
    for a in args {
        let frag = mangle_ty(a);
        s.push_str(&format!("{}_{frag}", frag.len()));
    }
    s
}

/// An identifier-safe, injective fragment naming a type, for instance names.
pub(crate) fn mangle_ty(ty: &Ty) -> String {
    match ty {
        Ty::I32 => "i32".into(),
        Ty::I64 => "i64".into(),
        Ty::F64 => "f64".into(),
        Ty::U8 => "u8".into(),
        Ty::Bool => "bool".into(),
        Ty::Unit => "unit".into(),
        Ty::Str => "str".into(),
        Ty::File => "file".into(),
        Ty::Struct(n) => format!("s{}", mangle_qname(n)),
        Ty::Enum(n) => format!("e{}", mangle_qname(n)),
        Ty::Array(e, k) => format!("A{}x{k}_", mangle_ty(e)),
        Ty::Seq(e) => format!("Q{}_", mangle_ty(e)),
        Ty::Ref { mutable, inner } => {
            format!("R{}{}_", if *mutable { "m" } else { "s" }, mangle_ty(inner))
        }
        Ty::ByteSlice => "slu8".into(),
        Ty::Error => "err".into(),
    }
}

/// Length-prefix each `::`-separated segment of a (possibly qualified) name, so
/// the result is an identifier-safe, injective encoding (same idea as the C
/// backend's `sanitize`).
fn mangle_qname(n: &str) -> String {
    let mut out = String::new();
    for seg in n.split("::") {
        out.push_str(&format!("{}_{seg}", seg.len()));
    }
    out
}

/// The structs and enums a field or payload type holds, each with whether it
/// is held through a sequence.
/// The span of a reference written inside type expression `te` (not `te`
/// itself): in a type argument, a sequence or array element, or behind
/// another reference.
fn nested_ref_span(te: &TypeExpr) -> Option<Span> {
    let inner: Vec<&TypeExpr> = match &te.kind {
        TypeExprKind::App { args, .. } => args.iter().collect(),
        TypeExprKind::Seq(e) | TypeExprKind::Array(e, _) | TypeExprKind::ArrayNamed(e, ..) => {
            vec![&**e]
        }
        TypeExprKind::Ref { inner, .. } => vec![&**inner],
        TypeExprKind::Name(_) | TypeExprKind::Qualified { .. } => Vec::new(),
    };
    for t in inner {
        if let TypeExprKind::Ref { .. } = t.kind {
            return Some(t.span);
        }
        if let Some(s) = nested_ref_span(t) {
            return Some(s);
        }
    }
    None
}

/// Whether type expression `te` names any of `params`.
fn texpr_mentions(te: &TypeExpr, params: &[String]) -> bool {
    match &te.kind {
        TypeExprKind::Name(n) => params.iter().any(|p| p == n),
        TypeExprKind::Qualified { .. } => false,
        TypeExprKind::App { args, .. } => args.iter().any(|a| texpr_mentions(a, params)),
        TypeExprKind::Ref { inner, .. } => texpr_mentions(inner, params),
        TypeExprKind::Seq(e) | TypeExprKind::Array(e, _) | TypeExprKind::ArrayNamed(e, ..) => {
            texpr_mentions(e, params)
        }
    }
}

/// Whether `ty` is or holds a reference or a byte slice, a borrowed view
/// (through sequences and arrays; structs never hold one). Review of ADR
/// 0182: a slice bound to `T` lost its loan.
fn ty_contains_ref(ty: &Ty) -> bool {
    match ty {
        Ty::Ref { .. } | Ty::ByteSlice => true,
        Ty::Seq(e) | Ty::Array(e, _) => ty_contains_ref(e),
        _ => false,
    }
}

fn collect_type_refs(ty: &Ty, via_seq: bool, out: &mut Vec<(String, bool)>) {
    match ty {
        Ty::Struct(n) | Ty::Enum(n) => out.push((n.clone(), via_seq)),
        Ty::Array(e, _) => collect_type_refs(e, via_seq, out),
        Ty::Seq(e) => collect_type_refs(e, true, out),
        _ => {}
    }
}

/// An expression built only from integer literals and arithmetic (`0`,
/// `-1`, `0 - 1`, `2 * 3`): annotating a binding initialized by it with
/// `i64` keeps it valid, so the ADR 0134 note may suggest that.
fn is_literal_arith(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(_) => true,
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr,
        } => is_literal_arith(expr),
        ExprKind::Binary { op, lhs, rhs } => {
            op.is_arithmetic() && is_literal_arith(lhs) && is_literal_arith(rhs)
        }
        _ => false,
    }
}

/// The value of literal arithmetic when it and every intermediate result fit
/// in `i32` and no division is by zero; otherwise `None`. Division and
/// remainder truncate toward zero, as in Cave.
fn literal_arith_in_i32(e: &Expr) -> Option<i128> {
    let fit = |v: i128| (i128::from(i32::MIN)..=i128::from(i32::MAX)).contains(&v);
    let v = match &e.kind {
        ExprKind::Int(v) => *v,
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr,
        } => -literal_arith_in_i32(expr)?,
        ExprKind::Binary { op, lhs, rhs } => {
            let (a, b) = (literal_arith_in_i32(lhs)?, literal_arith_in_i32(rhs)?);
            match op {
                BinaryOp::Add => a + b,
                BinaryOp::Sub => a - b,
                BinaryOp::Mul => a * b,
                BinaryOp::Div if b != 0 => a / b,
                BinaryOp::Rem if b != 0 => a % b,
                _ => return None,
            }
        }
        _ => return None,
    };
    if fit(v) {
        Some(v)
    } else {
        None
    }
}

/// An integer literal, possibly negated (`5`, `-5`, `--5`): an operand
/// that takes its type from the other operand (A2 evaluation, 2026-12).
fn is_int_literal(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(_) => true,
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr,
        } => is_int_literal(expr),
        _ => false,
    }
}

/// Whether literal operand `e` takes the other operand's type `ty`: a plain
/// literal adopts any integer type; a negated one only a signed type, so
/// `b + -1` with `b: u8` stays a type error rather than becoming `b + 255`.
fn literal_adopts(e: &Expr, ty: &Ty) -> bool {
    match &e.kind {
        ExprKind::Int(_) => ty.is_int(),
        _ => is_int_literal(e) && matches!(ty, Ty::I32 | Ty::I64),
    }
}

fn compound_binop(op: AssignOp) -> BinaryOp {
    match op {
        AssignOp::Add => BinaryOp::Add,
        AssignOp::Sub => BinaryOp::Sub,
        AssignOp::Mul => BinaryOp::Mul,
        AssignOp::Div => BinaryOp::Div,
        AssignOp::Rem => BinaryOp::Rem,
        AssignOp::BitAnd => BinaryOp::BitAnd,
        AssignOp::BitOr => BinaryOp::BitOr,
        AssignOp::BitXor => BinaryOp::BitXor,
        AssignOp::Shl => BinaryOp::Shl,
        AssignOp::Shr => BinaryOp::Shr,
        AssignOp::Assign => unreachable!("plain assignment is handled separately"),
    }
}

/// One pattern of an arm: the first, or an alternative after `|` (ADR
/// 0232).
struct PatView<'a> {
    variant: &'a str,
    span: Span,
    /// How many payload binders it has (each `_` in an arm with
    /// alternatives).
    binders: usize,
    literal: Option<PatLiteral>,
    recovered: bool,
}

/// Every pattern of an arm, in source order.
fn arm_patterns(arm: &cave_syntax::ast::MatchArm) -> Vec<PatView<'_>> {
    std::iter::once(PatView {
        variant: &arm.variant,
        span: arm.variant_span,
        binders: arm.binders.len(),
        literal: arm.literal,
        recovered: arm.first_recovered,
    })
    .chain(arm.alternatives.iter().map(|a| PatView {
        variant: &a.variant,
        span: a.variant_span,
        binders: a.binders.len(),
        literal: a.literal,
        recovered: a.recovered,
    }))
    .collect()
}

/// How one arm of a literal `match` reads (ADR 0227).
enum ArmPattern {
    Literal(PatLiteral),
    Wildcard,
    /// A pattern error; the arm might have been meant to cover values.
    Rejected,
    /// Repeats coverage the arms above have (a repeated value, an arm
    /// after `_`, a `_` that covers nothing): reported, and it changes
    /// neither coverage nor the return check.
    Redundant,
}

/// The least and greatest value of an integer type.
fn int_range(t: &Ty) -> (i128, i128) {
    match t {
        Ty::U8 => (0, 255),
        Ty::I32 => (i128::from(i32::MIN), i128::from(i32::MAX)),
        _ => (i128::from(i64::MIN), i128::from(i64::MAX)),
    }
}

/// The lowering of a literal `match` (ADR 0227): `{ let s = subject; if s ==
/// l1 { .. } else if s == l2 { .. } else { otherwise } }`. Without `_` the
/// literals cover every value, so the last arm needs no test.
#[inline(never)]
fn literal_match_chain(
    id: u32,
    tsubj: TExpr,
    mut tests: Vec<(Vec<PatLiteral>, TBlock)>,
    mut otherwise: Option<TBlock>,
    span: Span,
) -> TStmt {
    let ty = tsubj.ty.clone();
    let subject_span = tsubj.span;
    if otherwise.is_none() {
        otherwise = tests.pop().map(|(_, b)| b);
    }
    let mut chain = otherwise;
    for (lits, body) in tests.into_iter().rev() {
        // `s == l1 || s == l2 || ...` for an arm with alternatives (ADR
        // 0232); a comparison has no effect, so short-circuiting is safe.
        let eq = |lit: PatLiteral| {
            let rhs = match lit {
                PatLiteral::Bool(b) => TExprKind::Bool(b),
                PatLiteral::Int(v) => TExprKind::Int(v),
            };
            TExpr {
                kind: TExprKind::Binary {
                    op: BinaryOp::Eq,
                    lhs: Box::new(TExpr {
                        kind: TExprKind::Place(TPlace {
                            root: TPlaceRoot::Local(id),
                            proj: Vec::new(),
                            ty: ty.clone(),
                        }),
                        ty: ty.clone(),
                        span: subject_span,
                    }),
                    rhs: Box::new(TExpr {
                        kind: rhs,
                        ty: ty.clone(),
                        span: body.span,
                    }),
                },
                ty: Ty::Bool,
                span: subject_span,
            }
        };
        let mut lits = lits.into_iter();
        let first = eq(lits.next().expect("an arm with a test has a literal"));
        let cond = lits.fold(first, |acc, lit| TExpr {
            kind: TExprKind::Binary {
                op: BinaryOp::Or,
                lhs: Box::new(acc),
                rhs: Box::new(eq(lit)),
            },
            ty: Ty::Bool,
            span: subject_span,
        });
        let block_span = body.span;
        chain = Some(TBlock {
            stmts: vec![TStmt::If {
                cond,
                then_block: body,
                else_block: chain,
            }],
            span: block_span,
        });
    }
    let mut stmts = vec![TStmt::Let {
        id,
        name: "match subject".to_string(),
        ty,
        init: tsubj,
        span: subject_span,
    }];
    if let Some(b) = chain {
        // The chain's head, not a block around it: one level less for the
        // recursive passes over nested matches.
        stmts.extend(b.stmts);
    }
    TStmt::Block(TBlock { stmts, span })
}

/// Whether literal patterns cover every value of `ty` (ADR 0227): both
/// `bool` values, or all 256 `u8` values. A wider integer needs `_`.
fn literal_values_covered(ty: &Ty, seen: &[(PatLiteral, Span)]) -> bool {
    match ty {
        Ty::Bool => {
            seen.iter().any(|(l, _)| *l == PatLiteral::Bool(true))
                && seen.iter().any(|(l, _)| *l == PatLiteral::Bool(false))
        }
        Ty::U8 => seen.len() >= 256,
        _ => false,
    }
}

/// Conservative definite-return analysis: does this block return on every path?
fn block_always_returns(block: &TBlock) -> bool {
    block.stmts.iter().any(stmt_always_returns)
}

fn stmt_always_returns(stmt: &TStmt) -> bool {
    match stmt {
        TStmt::Return(_) => true,
        TStmt::If {
            then_block,
            else_block: Some(else_block),
            ..
        } => block_always_returns(then_block) && block_always_returns(else_block),
        TStmt::If {
            else_block: None, ..
        } => false,
        TStmt::Block(b) => block_always_returns(b),
        TStmt::While { .. } => false,
        // An exhaustive match returns if every arm's body returns (ADR 0018).
        // The checker guarantees exhaustiveness, so no wildcard case is needed.
        TStmt::Match { arms, .. } => {
            !arms.is_empty() && arms.iter().all(|a| block_always_returns(&a.body))
        }
        _ => false,
    }
}

/// The builtin functions a program can call, for ADR 0221's note.
const CALLABLE_BUILTINS: [&str; 9] = [
    "print", "swap", "seq_new", "push", "pop", "len", "is_utf8", "to_str", "to_bytes",
];

/// The names of `std`'s public functions.
fn std_pub_fn_names() -> impl Iterator<Item = &'static str> {
    crate::STD_SOURCE.lines().filter_map(|l| {
        let r = l.strip_prefix("pub fn ")?;
        let end = r.find(['(', '<'])?;
        Some(&r[..end])
    })
}

/// Other languages' names for a built-in (`append(a, x)`, Go): only the
/// names and argument counts that cannot be an ordinary function the
/// program forgot to define (review of 06cf971: `add(1, 2)` is not an
/// append), and only when `d` has no note yet. Out of line: `check_call` is
/// on the recursive path of nested calls.
#[inline(never)]
fn foreign_builtin_note(name: &str, nargs: usize, d: &mut Diagnostic) {
    let note = match (name, nargs) {
        ("append" | "push_back", 2) => "a sequence appends with the built-in `push(v, x)`",
        ("strlen", 1) => "the length is the built-in `len(x)`, an `i32`",
        _ => return,
    };
    if d.notes.is_empty() {
        d.notes.push(note.to_string());
    }
}

/// The bare names of the program's own items among `names` (qualified or
/// not): everything outside `std`.
fn own_bare_names<'a>(names: impl Iterator<Item = &'a String>) -> HashSet<&'a str> {
    names
        .filter(|q| !q.starts_with("std::"))
        .map(|q| q.rsplit_once("::").map_or(q.as_str(), |(_, n)| n))
        .collect()
}

/// For E0200 on a bare call: the one builtin or `std` function within two
/// edits of `name` (ADR 0221), as a note. The program's own function names
/// (`own`) are candidates too, so a nearer or equally near own function, or
/// one that shadows the builtin or would collide with a `use`, gives no
/// note.
fn nearest_builtin_or_std_note(name: &str, own: &HashSet<&str>) -> Option<String> {
    let mut candidates: Vec<&str> = CALLABLE_BUILTINS.to_vec();
    for n in std_pub_fn_names() {
        candidates.push(n);
    }
    candidates.extend(own.iter().copied());
    let (d, near) = cave_diagnostics::nearest_name(name, candidates)?;
    if own.contains(near) {
        return None;
    }
    let edits = cave_diagnostics::edits_phrase(d);
    Some(if CALLABLE_BUILTINS.contains(&near) {
        format!("`{near}` is a builtin function, {edits} from `{name}`")
    } else {
        format!(
            "module `std` has a public function `{near}`, {edits} from `{name}`: call it as \
             `std::{near}(...)`, or as `{near}(...)` after `use std::{near}`"
        )
    })
}

/// The built-in type names, in scope in every module.
const BUILTIN_TYPES: [&str; 8] = ["i32", "i64", "u8", "f64", "bool", "str", "bytes", "File"];

/// The names of `std`'s public structs and enums.
fn std_pub_type_names() -> impl Iterator<Item = &'static str> {
    crate::STD_SOURCE.lines().filter_map(|l| {
        let r = l
            .strip_prefix("pub struct ")
            .or_else(|| l.strip_prefix("pub enum "))?;
        let end = r.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))?;
        Some(&r[..end])
    })
}

/// Another language's name for a kind of type Cave has: the note lists what
/// Cave spells instead, without choosing a width or a type for the program
/// (a different range could change its meaning; review BO).
fn foreign_type_note(name: &str) -> Option<String> {
    const INTS: [&str; 16] = [
        "int", "uint", "long", "short", "i8", "i16", "i128", "u16", "u32", "u64", "u128", "usize",
        "isize", "size_t", "int32", "int64",
    ];
    Some(match name {
        n if INTS.contains(&n) => format!(
            "Cave has no `{n}`; its integer types are `u8`, `i32` and `i64`: choose one whose \
             range holds every value (an index or length is `i32`)"
        ),
        "f32" | "f16" | "float" | "double" | "float64" => {
            format!("Cave has no `{name}`; its floating-point type is `f64`")
        }
        "char" | "rune" => format!(
            "Cave has no `{name}`; text is bytes (UTF-8): a byte is `u8`, and a character \
             literal such as `'a'` is an integer"
        ),
        "String" | "string" | "Str" => format!(
            "Cave has no `{name}`; owned UTF-8 text is `str`, and a growable byte buffer is \
             `bytes`"
        ),
        "Vec" | "List" | "ArrayList" | "vector" => format!(
            "Cave has no `{name}`; a growable sequence of `T` is written `[T]` (for example \
             `var v: [i32] = seq_new()`), and a fixed array is `[T; N]`"
        ),
        "slice" => "Cave has no `slice`; a read-only view of bytes is `&[u8]`, and a \
             borrowed sequence is `&[T]`"
            .to_string(),
        "boolean" | "Bool" => format!("Cave has no `{name}`; the type is `bool`"),
        _ => return None,
    })
}

/// For E0311 on a bare type name: the one built-in or `std` type within
/// two edits of `name` (ADR 0221), as a note. Both are reachable from every
/// module. The program's own types and type parameters (`own`) count as
/// candidates but are never named, as for functions.
fn nearest_builtin_or_std_type_note(name: &str, own: &HashSet<&str>) -> Option<String> {
    // A qualified name, or another language's type that Cave lacks: naming
    // the nearest Cave type (`i32` for `f32`, `i32` for `u32`) would point
    // at a different kind of number (review BO).
    const FOREIGN: [&str; 13] = [
        "f32", "f16", "i8", "i16", "i128", "u16", "u32", "u64", "u128", "usize", "isize", "char",
        "String",
    ];
    if name.contains("::") {
        return None;
    }
    if let Some(note) = foreign_type_note(name) {
        return (!own.contains(name)).then_some(note);
    }
    if FOREIGN.contains(&name) {
        return None;
    }
    let mut candidates: Vec<&str> = BUILTIN_TYPES.to_vec();
    for n in std_pub_type_names() {
        candidates.push(n);
    }
    candidates.extend(own.iter().copied());
    let (d, near) = cave_diagnostics::nearest_name(name, candidates)?;
    if own.contains(near) {
        return None;
    }
    let edits = cave_diagnostics::edits_phrase(d);
    Some(if BUILTIN_TYPES.contains(&near) {
        format!("`{near}` is a built-in type, {edits} from `{name}`")
    } else {
        format!(
            "module `std` has a public type `{near}`, {edits} from `{name}`: write \
             `std::{near}`, or `{near}` after `use std::{near}`"
        )
    })
}

/// E0306 when the body ends with an expression of the return type (`x * 2`,
/// Rust's implicit return): Cave returns only with `return`, so writing it
/// before that last line is certainly the fix. ADR 0225's note on the same
/// line is a warning shown only without errors, so it says it here. Not for
/// a line that starts with `-`, which may be a broken continuation (review
/// BT).
fn tail_value_note(d: Diagnostic, src: &Block, body: &TBlock, ret: &Ty) -> Diagnostic {
    let (Some(last), Some(TStmt::Expr(te))) = (src.stmts.last(), body.stmts.last()) else {
        return d;
    };
    let StmtKind::Expr(e) = &last.kind else {
        return d;
    };
    if te.ty != *ret
        || matches!(
            &leftmost_operand(e).kind,
            ExprKind::Unary {
                op: UnaryOp::Neg,
                ..
            }
        )
    {
        return d;
    }
    d.with_label(e.span, "this value is computed, then dropped")
        .with_note(
            "Cave has no implicit return: a block does not yield its last expression; \
             write `return` before it",
        )
        .with_fix(cave_diagnostics::Fix {
            rationale: "return the last expression's value".to_string(),
            edits: vec![cave_diagnostics::Edit {
                span: Span {
                    start: e.span.start,
                    end: e.span.start,
                },
                replacement: "return ".to_string(),
            }],
        })
}

/// `xs.len` (a property in other languages) on a value with a length: say how
/// Cave spells it. A sequence, `bytes`, `str` or byte slice (or a reference to
/// one) has the built-in `len(xs)`; a fixed array's length is in its type.
fn length_property_note(d: Diagnostic, field: &str, ty: &Ty) -> Diagnostic {
    if !matches!(field, "len" | "length" | "size" | "count") {
        return d;
    }
    let inner: &Ty = match ty {
        Ty::Ref { inner, .. } => inner,
        t => t,
    };
    match inner {
        Ty::Seq(_) | Ty::Str | Ty::ByteSlice => d.with_note(
            "Cave has no properties or methods: the length is the built-in function `len`, \
             called with the value (`len(xs)`), and it is an `i32`",
        ),
        Ty::Array(_, n) => d.with_note(format!(
            "a fixed array's length is part of its type: `{ty}` has {n} elements"
        )),
        _ => d,
    }
}

/// The value of an integer literal, or a negated one (`-1`).
fn literal_int(e: &Expr) -> Option<i128> {
    match &e.kind {
        ExprKind::Int(v) => Some(*v),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr,
        } => match &expr.kind {
            ExprKind::Int(v) => Some(-*v),
            _ => None,
        },
        _ => None,
    }
}

/// Notes for `E::x(...)` naming no variant of `E`: its variants, and for a
/// lowercase name (Rust's `E::from(1)`, `E::new()`), that Cave has no
/// associated functions.
fn unknown_variant_notes(
    mut d: Diagnostic,
    enum_name: &str,
    variant: &str,
    names: &[&str],
    call: bool,
) -> Diagnostic {
    let short = enum_name.rsplit("::").next().unwrap_or(enum_name);
    // Only when every variant is capitalized: with lowercase variants, a
    // lowercase name is as likely a misspelled variant (review of 314e6c4).
    if call
        && variant.starts_with(|c: char| c.is_ascii_lowercase())
        && names
            .iter()
            .all(|n| n.starts_with(|c: char| c.is_ascii_uppercase()))
    {
        d = d.with_note(format!(
            "Cave has no associated functions: `{short}::{variant}` can only name a variant; \
             to compute one from other values, declare a top-level function that returns \
             `{short}`"
        ));
    }
    if !names.is_empty() && names.len() <= 12 {
        let list: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
        d = d.with_note(format!("the variants of `{short}` are {}", list.join(", ")));
    }
    d
}

/// `"x is " + x` or `s += "d"` (most languages join text with `+`).
const TEXT_CONCAT_NOTE: &str = "Cave has no `+` on text: build it in a `bytes` buffer \
     (`var b: bytes = seq_new()`, then `std::append_str(&mut b, \"x is \")` and \
     `std::append_i64_decimal(&mut b, x as i64)`), and convert with `to_str(b)` if a `str` \
     is needed";

/// `str`, `bytes`, a byte slice, or a reference to one.
fn is_text(t: &Ty) -> bool {
    let inner = match t {
        Ty::Ref { inner, .. } => &**inner,
        t => t,
    };
    matches!(inner, Ty::Str | Ty::ByteSlice) || matches!(inner, Ty::Seq(e) if **e == Ty::U8)
}

/// A by-value sequence parameter changed in place (ADR 0136: a parameter
/// cannot be declared `var`); `{head}` is the operation.
const PARAM_SEQ_MESSAGE: &str = "{head}: a parameter is immutable; to change the caller's \
     sequence, take `&mut [T]` (and pass `&mut xs`), or copy it into a `var` local";

/// Whether the built-in `std` module declares `pub fn name` (for the E0200
/// note on an unimported `std` function).
fn std_has_pub_fn(name: &str) -> bool {
    crate::STD_SOURCE.lines().any(|l| {
        l.strip_prefix("pub fn ")
            .and_then(|r| r.strip_prefix(name))
            .is_some_and(|r| r.starts_with('(') || r.starts_with('<'))
    })
}

/// The width in bits of an integer type, for deciding whether an `as` narrows.
/// `u8` is treated as narrower than `i32` (its values all fit in `i32`).
fn int_bits(t: &Ty) -> u32 {
    match t {
        Ty::U8 => 8,
        Ty::I32 => 32,
        Ty::I64 => 64,
        _ => 0,
    }
}

/// For a reference to a whole `bytes` buffer, its mutability; otherwise `None`.
/// Such a reference prints as `&[u8]`/`&mut [u8]`, like a byte slice (ADR 0138).
fn whole_bytes_ref(t: &Ty) -> Option<bool> {
    match t {
        Ty::Ref { mutable, inner } if **inner == Ty::Seq(Box::new(Ty::U8)) => Some(*mutable),
        _ => None,
    }
}

/// Two types for one message, each in backticks. When they print the same (a
/// byte slice and a whole `&bytes` both print as `&[u8]`), name them apart
/// (ADR 0138).
fn distinct_ty_names(a: &Ty, b: &Ty) -> (String, String) {
    let plain = |t: &Ty| format!("`{t}`");
    if a.to_string() != b.to_string() {
        return (plain(a), plain(b));
    }
    let named = |t: &Ty| match (t, whole_bytes_ref(t)) {
        (Ty::ByteSlice, _) => "a byte slice `&[u8]`".to_string(),
        (_, Some(false)) => "a whole-buffer reference `&bytes`".to_string(),
        (_, Some(true)) => "a whole-buffer reference `&mut bytes`".to_string(),
        _ => plain(t),
    };
    (named(a), named(b))
}

/// If a sequence place is reached through a shared reference (auto-dereferenced
/// or written `*r`, possibly then projected, e.g. `p.items` with `p: &S`), the
/// reference's type and its `&mut` form, as written in a message: writing needs
/// that `&mut` reference, not a `var` declaration (ADR 0136).
fn through_shared_ref(place: &TPlace) -> Option<(String, String)> {
    match &place.root {
        TPlaceRoot::Deref(r) => match &r.ty {
            Ty::Ref {
                mutable: false,
                inner,
            } => Some((
                r.ty.to_string(),
                Ty::Ref {
                    mutable: true,
                    inner: inner.clone(),
                }
                .to_string(),
            )),
            _ => None,
        },
        _ => None,
    }
}

/// A cast operand's own name for a note (ADR 0236 review), or `fallback`
/// when it is not a plain name.
fn operand_text<'a>(e: &'a Expr, fallback: &'a str) -> &'a str {
    match &e.kind {
        ExprKind::Name(n) => n,
        _ => fallback,
    }
}

#[cfg(test)]
mod mono_display_tests {
    use super::*;

    #[test]
    fn round_trip_mono_type_arguments() {
        let types = vec![
            Ty::I32,
            Ty::I64,
            Ty::U8,
            Ty::Bool,
            Ty::Unit,
            Ty::Str,
            Ty::File,
            Ty::ByteSlice,
            Ty::Struct("main::P".into()),
            Ty::Enum("main::E".into()),
            Ty::Enum(mono_name("std::Option", &[Ty::I32])),
            Ty::Array(Box::new(Ty::I32), 2),
            Ty::Seq(Box::new(Ty::I32)),
            Ty::Ref {
                mutable: false,
                inner: Box::new(Ty::I32),
            },
            Ty::Ref {
                mutable: true,
                inner: Box::new(Ty::I32),
            },
            Ty::Error,
        ];
        for ty in types {
            let encoded = mono_name("main::Box", std::slice::from_ref(&ty));
            assert_eq!(display_name(&encoded), format!("main::Box<{ty}>"));
        }
        assert_eq!(
            display_name(&mono_name(
                "std::Option",
                &[Ty::Enum(mono_name("std::Option", &[Ty::I32]))]
            )),
            "std::Option<std::Option<i32>>"
        );
        for invalid in [
            "plain",
            "X__G",
            "X__G03_i32",
            "X__G3_i32junk",
            "X__G9999999999999999999999_i32",
            "X__G1_é",
            "X__G2_Rs",
        ] {
            assert_eq!(display_name(invalid), invalid);
        }
    }
}

/// Where a constant's evaluation stands (ADR 0234).
#[derive(Clone)]
enum ConstState {
    Pending,
    /// Being computed: a use now is a cycle (E0327).
    Running,
    Done(TExprKind, Ty),
    Failed,
}

/// Compute a checked constant initializer (ADR 0234) with the run-time
/// semantics of `docs/spec/semantics.md`: integer `+ - *` and unary `-`
/// wrap, `MIN / -1` is `MIN` and `MIN % -1` is `0`; a division by zero or a
/// shift count outside the type's width, which stop a program, are errors
/// here. `f64` allows literals, other constants and unary `-` only.
fn fold_const(e: &TExpr) -> Result<TExprKind, (Span, &'static str)> {
    match &e.kind {
        TExprKind::Int(_) | TExprKind::Bool(_) | TExprKind::Float(_) => Ok(e.kind.clone()),
        TExprKind::Unary { op, expr } => {
            let v = fold_const(expr)?;
            Ok(match (op, v) {
                (UnaryOp::Neg, TExprKind::Int(x)) => TExprKind::Int(wrap_int(&e.ty, -x)),
                // An `f64` literal is never negative in the typed tree: a
                // negative value is `-` applied to one, and `--x` is `x`.
                (UnaryOp::Neg, TExprKind::Float(bits)) => TExprKind::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(TExpr {
                        kind: TExprKind::Float(bits),
                        ty: Ty::F64,
                        span: e.span,
                    }),
                },
                (
                    UnaryOp::Neg,
                    TExprKind::Unary {
                        op: UnaryOp::Neg,
                        expr,
                    },
                ) => expr.kind,
                (UnaryOp::BitNot, TExprKind::Int(x)) => TExprKind::Int(wrap_int(&e.ty, !x)),
                (UnaryOp::Not, TExprKind::Bool(b)) => TExprKind::Bool(!b),
                _ => return Err((e.span, "is not computable here")),
            })
        }
        TExprKind::Binary { op, lhs, rhs } => {
            let a = fold_const(lhs)?;
            // `&&` and `||` short-circuit, as at run time.
            match (op, &a) {
                (BinaryOp::And, TExprKind::Bool(false)) => return Ok(TExprKind::Bool(false)),
                (BinaryOp::Or, TExprKind::Bool(true)) => return Ok(TExprKind::Bool(true)),
                _ => {}
            }
            let b = fold_const(rhs)?;
            fold_binary(*op, &lhs.ty, a, b).map_err(|why| (e.span, why))
        }
        _ => Err((
            e.span,
            "uses something other than literals, constants and operators",
        )),
    }
}

/// Wrap an exact result to the integer type `t` (two's complement).
fn wrap_int(t: &Ty, v: i128) -> i128 {
    match t {
        Ty::U8 => i128::from(v as u8),
        Ty::I32 => i128::from(v as i32),
        _ => i128::from(v as i64),
    }
}

fn fold_binary(
    op: BinaryOp,
    t: &Ty,
    a: TExprKind,
    b: TExprKind,
) -> Result<TExprKind, &'static str> {
    use BinaryOp::*;
    match (a, b) {
        (TExprKind::Int(x), TExprKind::Int(y)) => {
            let bits: i128 = match t {
                Ty::U8 => 8,
                Ty::I32 => 32,
                _ => 64,
            };
            let (min, _) = int_range(t);
            Ok(match op {
                Add => TExprKind::Int(wrap_int(t, x + y)),
                Sub => TExprKind::Int(wrap_int(t, x - y)),
                Mul => TExprKind::Int(wrap_int(t, x.wrapping_mul(y))),
                Div | Rem if y == 0 => return Err("divides by zero"),
                Div if x == min && y == -1 => TExprKind::Int(min),
                Rem if x == min && y == -1 => TExprKind::Int(0),
                Div => TExprKind::Int(x / y),
                Rem => TExprKind::Int(x % y),
                BitAnd => TExprKind::Int(wrap_int(t, x & y)),
                BitOr => TExprKind::Int(wrap_int(t, x | y)),
                BitXor => TExprKind::Int(wrap_int(t, x ^ y)),
                Shl | Shr if y < 0 || y >= bits => {
                    return Err("shifts by a count outside the type's width")
                }
                Shl => TExprKind::Int(wrap_int(t, x << y)),
                // Arithmetic for signed types, logical for `u8` (which is
                // never negative here), as at run time.
                Shr => TExprKind::Int(x >> y),
                Eq => TExprKind::Bool(x == y),
                Ne => TExprKind::Bool(x != y),
                Lt => TExprKind::Bool(x < y),
                Le => TExprKind::Bool(x <= y),
                Gt => TExprKind::Bool(x > y),
                Ge => TExprKind::Bool(x >= y),
                And | Or => return Err("is not computable here"),
            })
        }
        (TExprKind::Bool(x), TExprKind::Bool(y)) => Ok(match op {
            Eq => TExprKind::Bool(x == y),
            Ne => TExprKind::Bool(x != y),
            And => TExprKind::Bool(x && y),
            Or => TExprKind::Bool(x || y),
            _ => return Err("is not computable here"),
        }),
        // `f64` comparisons are exact IEEE results (NaN cannot occur: no
        // arithmetic is folded); arithmetic is not computed.
        (a, b) => match (const_f64(&a), const_f64(&b)) {
            (Some(x), Some(y)) => Ok(TExprKind::Bool(match op {
                Eq => x == y,
                Ne => x != y,
                Lt => x < y,
                Le => x <= y,
                Gt => x > y,
                Ge => x >= y,
                _ => return Err("uses `f64` arithmetic, which is not computed when checking"),
            })),
            _ => Err("is not computable here"),
        },
    }
}

/// The name a constant was declared with, without its module (ADR 0234).
fn source_name(q: &str) -> &str {
    q.rsplit("::").next().unwrap_or(q)
}

/// The first part of a constant's value that is not a literal, a name or an
/// operator (ADR 0234), before any checking.
fn const_shape(e: &Expr) -> Option<Span> {
    match &e.kind {
        ExprKind::Error
        | ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Bool(_)
        | ExprKind::Str(_)
        | ExprKind::Name(_)
        | ExprKind::Path { .. }
        | ExprKind::LongPath { .. }
        | ExprKind::VariantNew { .. } => None,
        ExprKind::Unary { expr, .. } => const_shape(expr),
        ExprKind::Binary { lhs, rhs, .. } => const_shape(lhs).or_else(|| const_shape(rhs)),
        _ => Some(e.span),
    }
}

/// A folded `f64` constant's value: a literal, or `-` applied to one.
fn const_f64(k: &TExprKind) -> Option<f64> {
    match k {
        TExprKind::Float(bits) => Some(f64::from_bits(*bits)),
        TExprKind::Unary {
            op: UnaryOp::Neg,
            expr,
        } => match expr.kind {
            TExprKind::Float(bits) => Some(-f64::from_bits(bits)),
            _ => None,
        },
        _ => None,
    }
}

/// Whether an arm of `arms` is a string literal pattern, which the parser
/// reports (`"HELO" =>`); its recovered pattern's name starts with `"`.
fn string_pattern_in(arms: &[cave_syntax::ast::MatchArm]) -> bool {
    arms.iter().any(|a| {
        a.variant.starts_with('"') || a.alternatives.iter().any(|p| p.variant.starts_with('"'))
    })
}

/// A `str`, `bytes` or byte slice, or a reference to one: a subject that is
/// compared as text rather than matched.
fn text_ty(t: &Ty) -> bool {
    let text = |t: &Ty| matches!(t, Ty::Str | Ty::ByteSlice) || *t == Ty::Seq(Box::new(Ty::U8));
    match t {
        Ty::Ref { inner, .. } => text(inner),
        t => text(t),
    }
}

/// The E0700 note for a text subject: the comparison to write, with the
/// subject's own name when it is one (borrowed with `&` unless it already is
/// a reference; review of 944892e), else in general terms.
fn text_match_note(t: &Ty, subject: &ExprKind) -> String {
    let inner: &Ty = match t {
        Ty::Ref { inner, .. } => inner,
        t => t,
    };
    let func = if *inner == Ty::Str {
        "str_eq"
    } else {
        "bytes_eq_str"
    };
    let is_ref = matches!(t, Ty::Ref { .. } | Ty::ByteSlice);
    match subject {
        ExprKind::Name(n) => format!(
            "to choose by text, compare in an `if` chain: `if std::{func}({}{n}, \"HELO\") {{ }} \
             else if ...`",
            if is_ref { "" } else { "&" }
        ),
        _ => format!("to choose by text, compare in an `if` chain with `std::{func}`"),
    }
}
