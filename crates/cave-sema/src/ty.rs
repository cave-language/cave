//! Types for Cave.
//!
//! M1 types were three scalars plus `unit`. M2.2 adds **aggregates**:
//!
//! * **Structs** are *nominal* — identified by name, so two structs with
//!   identical fields are still distinct types. A [`Ty::Struct`] carries the
//!   struct's name; field information lives in a [`StructTable`] threaded
//!   alongside the type.
//! * **Fixed arrays** `[T; N]` are *structural* — `[i32; 4]` equals `[i32; 4]`.
//!
//! `Ty` is `Clone` (no longer `Copy`) because array element types are boxed.
//! Equality is structural for arrays and by-name for structs; `Display` renders
//! a struct by its name and an array as `[elem; N]`, so no external context is
//! needed to print or compare a type.

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ty {
    I32,
    I64,
    /// Unsigned 8-bit integer; the element type of `bytes` (ADR 0015).
    U8,
    /// IEEE-754 binary64 (ADR 0195): copyable, no traps in arithmetic.
    F64,
    Bool,
    Unit,
    /// A named (nominal) struct type.
    Struct(String),
    /// A fixed-size array `[elem; len]`.
    Array(Box<Ty>, u32),
    /// A reference: `&T` (`mutable == false`) or `&mut T` (`mutable == true`).
    Ref {
        mutable: bool,
        inner: Box<Ty>,
    },
    /// An owning dynamic sequence `[T]` — growable, move-only, needs-drop.
    /// Placement-agnostic (ADR 0012/0013); backing chosen separately.
    Seq(Box<Ty>),
    /// An owning, UTF-8-validated string (ADR 0015). Same storage shape as
    /// `[u8]`/`bytes` (move-only, needs-drop, placement-agnostic) but a distinct
    /// type carrying the invariant "the bytes are valid UTF-8". Not growable
    /// (no `push`): arbitrary byte mutation could break the invariant.
    Str,
    /// A tagged union (enum) type, by qualified name (ADR 0018). Copyable in the
    /// first slice (payloads are copyable); identity includes the module.
    Enum(String),
    /// An owning file handle (ADR 0028): a move-only, needs-drop resource that
    /// owns one OS descriptor and closes it on drop. Its runtime representation
    /// is the `i32` descriptor; the operations live in the built-in `fs` module.
    File,
    /// A read-only byte slice (ADR 0037): a borrowed `(ptr, len)` view over a
    /// contiguous `u8` range of a `bytes`/`[u8]` buffer. Non-owning and copyable
    /// (like a shared reference); needs no drop. Produced by `base[start:end]`
    /// and consumed by `len`, indexing, and FFI read-buffer parameters.
    ByteSlice,
    /// Recovery-only: produced after an error, unifies with anything silently.
    /// Never present in a successfully checked program.
    Error,
}

impl Ty {
    pub fn is_int(&self) -> bool {
        matches!(self, Ty::I32 | Ty::I64 | Ty::U8)
    }

    pub fn is_scalar(&self) -> bool {
        matches!(self, Ty::I32 | Ty::I64 | Ty::U8 | Ty::F64 | Ty::Bool)
    }

    /// The floating-point type `f64` (ADR 0195).
    pub fn is_float(&self) -> bool {
        matches!(self, Ty::F64)
    }

    pub fn is_aggregate(&self) -> bool {
        matches!(self, Ty::Struct(_) | Ty::Array(_, _) | Ty::Enum(_))
    }

    pub fn is_enum(&self) -> bool {
        matches!(self, Ty::Enum(_))
    }

    pub fn is_ref(&self) -> bool {
        matches!(self, Ty::Ref { .. })
    }

    /// An exclusive `&mut` reference. These are not freely copyable.
    pub fn is_mut_ref(&self) -> bool {
        matches!(self, Ty::Ref { mutable: true, .. })
    }

    /// Whether reading this value transfers ownership (it may be used at most
    /// once) rather than copying it. In M2/M3.0 the only move-only type is
    /// `&mut T`; owning types (M3.2) will also be move-only (ADR 0011).
    pub fn is_move_only(&self) -> bool {
        !self.is_copyable()
    }

    /// An owning sequence `[T]`.
    pub fn is_seq(&self) -> bool {
        matches!(self, Ty::Seq(_))
    }

    /// The validated UTF-8 string type `str`.
    pub fn is_str(&self) -> bool {
        matches!(self, Ty::Str)
    }

    /// The element type of a "sequence-like" owning buffer: `Seq(T)` yields `T`,
    /// `str` yields `u8` (byte access). `None` for everything else. Used where
    /// `len`/indexing apply uniformly to `[T]`/`bytes`/`str`.
    pub fn seq_elem(&self) -> Option<Ty> {
        match self {
            Ty::Seq(e) => Some((**e).clone()),
            Ty::Str => Some(Ty::U8),
            _ => None,
        }
    }

    /// Whether a value of this type may be copied (bound/assigned/passed by
    /// value) more than once. Copyable: scalars, `&T`, and aggregates of
    /// copyable elements. Move-only: `&mut T` (unique borrow) and owning
    /// sequences `[T]` (owns backing). References and sequences are kept out of
    /// aggregates (see the checker), so aggregates stay copyable.
    pub fn is_copyable(&self) -> bool {
        match self {
            Ty::Ref { mutable: true, .. } | Ty::Seq(_) | Ty::Str | Ty::File => false,
            Ty::Array(elem, _) => elem.is_copyable(),
            _ => true,
        }
    }

    /// The owning file-handle type `File` (ADR 0028).
    pub fn is_file(&self) -> bool {
        matches!(self, Ty::File)
    }

    /// Whether a value of this type owns a resource whose destructor must run.
    /// In M3.2 only owning sequences need drop (freeing backing; element drop is
    /// a no-op while elements are copyable). Aggregates recurse (currently none
    /// contain sequences).
    pub fn needs_drop(&self) -> bool {
        match self {
            Ty::Seq(_) | Ty::Str | Ty::File => true,
            Ty::Array(elem, _) => elem.needs_drop(),
            _ => false,
        }
    }

    /// Inclusive maximum for an integer type (lower bound for literals is 0;
    /// negation is a separate operator). `None` for non-integers.
    pub fn int_max(&self) -> Option<i128> {
        match self {
            Ty::I32 => Some(i32::MAX as i128),
            Ty::I64 => Some(i64::MAX as i128),
            Ty::U8 => Some(u8::MAX as i128),
            _ => None,
        }
    }
}

/// Render an exactly encoded generic instance as a source-form name.
/// Invalid encodings (including excessive nesting) are left untouched.
pub fn display_name(name: &str) -> String {
    fn decode(name: &str, depth: usize) -> Option<String> {
        if depth > 64 {
            return None;
        }
        for (index, _) in name.match_indices("__G") {
            if let Some(decoded) = decode_at(name, index, depth) {
                return Some(decoded);
            }
        }
        None
    }
    fn decode_at(name: &str, index: usize, depth: usize) -> Option<String> {
        let base = name.get(..index)?;
        let mut rest = name.get(index + 3..)?;
        if base.is_empty() || rest.is_empty() {
            return None;
        }
        let mut args = Vec::new();
        while !rest.is_empty() {
            let (len, tail) = number(rest)?;
            rest = tail.strip_prefix('_')?;
            let frag = rest.get(..len)?;
            rest = rest.get(len..)?;
            let (ty, remaining) = fragment(frag, depth + 1)?;
            if !remaining.is_empty() || crate::check::mangle_ty(&ty) != frag {
                return None;
            }
            args.push(render(&ty, depth + 1)?);
        }
        Some(format!("{base}<{}>", args.join(", ")))
    }
    fn number(s: &str) -> Option<(usize, &str)> {
        let n = s.bytes().take_while(u8::is_ascii_digit).count();
        if n == 0 || (n > 1 && s.starts_with('0')) {
            return None;
        }
        Some((s.get(..n)?.parse().ok()?, s.get(n..)?))
    }
    fn fragment(s: &str, depth: usize) -> Option<(Ty, &str)> {
        if depth > 64 {
            return None;
        }
        for (prefix, ty) in [
            ("i32", Ty::I32),
            ("i64", Ty::I64),
            ("f64", Ty::F64),
            ("u8", Ty::U8),
            ("bool", Ty::Bool),
            ("unit", Ty::Unit),
            ("str", Ty::Str),
            ("file", Ty::File),
            ("slu8", Ty::ByteSlice),
            ("err", Ty::Error),
        ] {
            if let Some(rest) = s.strip_prefix(prefix) {
                return Some((ty, rest));
            }
        }
        if let Some(rest) = s.strip_prefix('A') {
            let (elem, rest) = fragment(rest, depth + 1)?;
            let (len, rest) = number(rest.strip_prefix('x')?)?;
            return Some((
                Ty::Array(Box::new(elem), len.try_into().ok()?),
                rest.strip_prefix('_')?,
            ));
        }
        if let Some(rest) = s.strip_prefix('Q') {
            let (elem, rest) = fragment(rest, depth + 1)?;
            return Some((Ty::Seq(Box::new(elem)), rest.strip_prefix('_')?));
        }
        if let Some(rest) = s.strip_prefix('R') {
            let (mutable, rest) = if let Some(r) = rest.strip_prefix('m') {
                (true, r)
            } else {
                (false, rest.strip_prefix('s')?)
            };
            let (inner, rest) = fragment(rest, depth + 1)?;
            return Some((
                Ty::Ref {
                    mutable,
                    inner: Box::new(inner),
                },
                rest.strip_prefix('_')?,
            ));
        }
        let (is_enum, mut rest) = if let Some(r) = s.strip_prefix('e') {
            (true, r)
        } else {
            (false, s.strip_prefix('s')?)
        };
        let mut segments = Vec::new();
        while rest.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
            let (len, tail) = number(rest)?;
            let tail = tail.strip_prefix('_')?;
            let segment = tail.get(..len)?;
            if segment.is_empty() {
                return None;
            }
            segments.push(segment);
            rest = tail.get(len..)?;
        }
        if segments.is_empty() {
            return None;
        }
        let name = segments.join("::");
        Some((
            if is_enum {
                Ty::Enum(name)
            } else {
                Ty::Struct(name)
            },
            rest,
        ))
    }
    fn render(ty: &Ty, depth: usize) -> Option<String> {
        if depth > 64 {
            return None;
        }
        Some(match ty {
            Ty::Struct(n) | Ty::Enum(n) => decode(n, depth + 1).unwrap_or_else(|| n.clone()),
            Ty::Array(t, n) => format!("[{}; {n}]", render(t, depth + 1)?),
            Ty::Seq(t) => format!("[{}]", render(t, depth + 1)?),
            Ty::Ref { mutable, inner } => format!(
                "&{}{}",
                if *mutable { "mut " } else { "" },
                render(inner, depth + 1)?
            ),
            _ => ty.to_string(),
        })
    }
    decode(name, 0).unwrap_or_else(|| name.to_owned())
}

impl std::fmt::Display for Ty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Ty::I32 => f.write_str("i32"),
            Ty::I64 => f.write_str("i64"),
            Ty::F64 => f.write_str("f64"),
            Ty::U8 => f.write_str("u8"),
            Ty::Bool => f.write_str("bool"),
            Ty::Unit => f.write_str("unit"),
            Ty::Struct(name) => f.write_str(&display_name(name)),
            Ty::Array(elem, len) => write!(f, "[{elem}; {len}]"),
            Ty::Ref {
                mutable: false,
                inner,
            } => write!(f, "&{inner}"),
            Ty::Ref {
                mutable: true,
                inner,
            } => write!(f, "&mut {inner}"),
            Ty::Seq(elem) => write!(f, "[{elem}]"),
            Ty::Str => f.write_str("str"),
            Ty::Enum(name) => f.write_str(&display_name(name)),
            Ty::File => f.write_str("File"),
            Ty::ByteSlice => f.write_str("&[u8]"),
            Ty::Error => f.write_str("<error>"),
        }
    }
}

/// A field of a struct, in declaration order.
#[derive(Clone, Debug)]
pub struct FieldDef {
    pub name: String,
    pub ty: Ty,
}

/// A struct definition: an ordered list of named, typed fields.
#[derive(Clone, Debug)]
pub struct StructDef {
    pub name: String,
    pub fields: Vec<FieldDef>,
}

impl StructDef {
    /// The index and type of a field by name.
    pub fn field(&self, name: &str) -> Option<(u32, &Ty)> {
        self.fields
            .iter()
            .enumerate()
            .find(|(_, fd)| fd.name == name)
            .map(|(i, fd)| (i as u32, &fd.ty))
    }
}

/// The registry of all struct definitions in a program. Threaded from the
/// checker into the IR and the backend so that aggregate layout and field
/// resolution are available wherever a `Ty::Struct` appears.
#[derive(Clone, Debug, Default)]
pub struct StructTable {
    defs: Vec<StructDef>,
    index: HashMap<String, usize>,
}

impl StructTable {
    pub fn new() -> StructTable {
        StructTable::default()
    }

    /// Insert a definition. Returns `false` if the name already exists.
    pub fn insert(&mut self, def: StructDef) -> bool {
        if self.index.contains_key(&def.name) {
            return false;
        }
        self.index.insert(def.name.clone(), self.defs.len());
        self.defs.push(def);
        true
    }

    pub fn get(&self, name: &str) -> Option<&StructDef> {
        self.index.get(name).map(|&i| &self.defs[i])
    }

    pub fn contains(&self, name: &str) -> bool {
        self.index.contains_key(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &StructDef> {
        self.defs.iter()
    }
}

/// One variant of an enum: a name and positional payload field types.
#[derive(Clone, Debug)]
pub struct VariantDef {
    pub name: String,
    pub fields: Vec<Ty>,
}

/// An enum (tagged union) definition (ADR 0018): an ordered list of variants.
#[derive(Clone, Debug)]
pub struct EnumDef {
    pub name: String,
    pub variants: Vec<VariantDef>,
}

impl EnumDef {
    /// The index and payload types of a variant by name.
    pub fn variant(&self, name: &str) -> Option<(u32, &[Ty])> {
        self.variants
            .iter()
            .enumerate()
            .find(|(_, v)| v.name == name)
            .map(|(i, v)| (i as u32, v.fields.as_slice()))
    }
}

/// The registry of all enum definitions, threaded like [`StructTable`].
#[derive(Clone, Debug, Default)]
pub struct EnumTable {
    defs: Vec<EnumDef>,
    index: HashMap<String, usize>,
    /// Struct field types (name -> field type list), so the copyable/needs-drop
    /// recursion can see through struct fields — a struct that owns a field
    /// (`[u8]`/`str`/`File` or a nested owning struct/enum) is move-only and
    /// needs drop (ADR 0038). Populated once both type tables are built.
    struct_fields: HashMap<String, Vec<Ty>>,
}

impl EnumTable {
    pub fn new() -> EnumTable {
        EnumTable::default()
    }

    /// Record every struct's field types for the move/drop recursion. Call after
    /// both the struct and enum tables are built (ADR 0038).
    pub fn set_struct_fields(&mut self, structs: &StructTable) {
        self.struct_fields = structs
            .iter()
            .map(|d| {
                (
                    d.name.clone(),
                    d.fields.iter().map(|f| f.ty.clone()).collect(),
                )
            })
            .collect();
    }

    pub fn insert(&mut self, def: EnumDef) -> bool {
        if self.index.contains_key(&def.name) {
            return false;
        }
        self.index.insert(def.name.clone(), self.defs.len());
        self.defs.push(def);
        true
    }

    pub fn get(&self, name: &str) -> Option<&EnumDef> {
        self.index.get(name).map(|&i| &self.defs[i])
    }

    pub fn contains(&self, name: &str) -> bool {
        self.index.contains_key(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &EnumDef> {
        self.defs.iter()
    }

    // ----- enum-aware type properties (ADR 0022) ------------------------
    //
    // A `Ty::Enum` carries only its name, so copyability and drop-need depend
    // on its variants' payloads, which live here. These consult the table and
    // recurse; a (should-be-impossible) cyclic enum is guarded so the walk
    // terminates. Prefer these over the structural `Ty::is_copyable` /
    // `Ty::needs_drop` wherever a type might be an enum.

    /// Whether a value of `ty` may be copied (bound/passed) more than once.
    /// An enum is copyable only if every variant's payload is copyable.
    pub fn is_copyable(&self, ty: &Ty) -> bool {
        self.copyable_rec(ty, &mut Vec::new())
    }

    /// Whether reading `ty` by value transfers ownership (the negation of
    /// [`EnumTable::is_copyable`]).
    pub fn is_move_only(&self, ty: &Ty) -> bool {
        !self.is_copyable(ty)
    }

    /// Whether a value of `ty` owns a resource whose destructor must run. An
    /// enum needs drop if any variant has a needs-drop payload (its *active*
    /// payload is dropped — see ADR 0022).
    pub fn needs_drop(&self, ty: &Ty) -> bool {
        self.needs_drop_rec(ty, &mut Vec::new())
    }

    fn copyable_rec(&self, ty: &Ty, stack: &mut Vec<String>) -> bool {
        match ty {
            Ty::Ref { mutable: true, .. } | Ty::Seq(_) | Ty::Str | Ty::File => false,
            Ty::Array(elem, _) => self.copyable_rec(elem, stack),
            // A struct is copyable only if every field is (ADR 0038).
            Ty::Struct(n) => {
                if stack.iter().any(|x| x == n) {
                    return true; // cycle guard (unreachable for finite structs)
                }
                match self.struct_fields.get(n) {
                    Some(fields) => {
                        stack.push(n.clone());
                        let fields = fields.clone();
                        let r = fields.iter().all(|f| self.copyable_rec(f, stack));
                        stack.pop();
                        r
                    }
                    None => true,
                }
            }
            Ty::Enum(n) => {
                if stack.iter().any(|x| x == n) {
                    return true; // cycle guard (unreachable for finite-size enums)
                }
                match self.get(n) {
                    Some(def) => {
                        stack.push(n.clone());
                        let def = def.clone();
                        let r = def
                            .variants
                            .iter()
                            .all(|v| v.fields.iter().all(|f| self.copyable_rec(f, stack)));
                        stack.pop();
                        r
                    }
                    None => true, // not yet built; treated structurally
                }
            }
            _ => true,
        }
    }

    fn needs_drop_rec(&self, ty: &Ty, stack: &mut Vec<String>) -> bool {
        match ty {
            Ty::Seq(_) | Ty::Str | Ty::File => true,
            Ty::Array(elem, _) => self.needs_drop_rec(elem, stack),
            // A struct needs drop if any field does (ADR 0038).
            Ty::Struct(n) => {
                if stack.iter().any(|x| x == n) {
                    return false; // cycle guard
                }
                match self.struct_fields.get(n) {
                    Some(fields) => {
                        stack.push(n.clone());
                        let fields = fields.clone();
                        let r = fields.iter().any(|f| self.needs_drop_rec(f, stack));
                        stack.pop();
                        r
                    }
                    None => false,
                }
            }
            Ty::Enum(n) => {
                if stack.iter().any(|x| x == n) {
                    return false; // cycle guard
                }
                match self.get(n) {
                    Some(def) => {
                        stack.push(n.clone());
                        let def = def.clone();
                        let r = def
                            .variants
                            .iter()
                            .any(|v| v.fields.iter().any(|f| self.needs_drop_rec(f, stack)));
                        stack.pop();
                        r
                    }
                    None => false,
                }
            }
            _ => false,
        }
    }
}
