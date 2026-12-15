//! Human-readable textual rendering of the IR, for `cave ir` / `--emit-ir`.
//!
//! For humans and tests, not a stable interchange format. Values print `%N`,
//! slots `_N`, blocks `bbN`. Places print as `_base` with `.fIDX` for field
//! projections and `[%v]` for index projections.

use crate::ir::*;
use cave_sema::tast::{CallTarget, UnaryOp};

pub fn print_program(program: &Program) -> String {
    let mut out = String::new();
    for (i, f) in program.functions.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        print_function(&mut out, f);
    }
    out
}

fn print_function(out: &mut String, f: &Function) {
    let params = f
        .params
        .iter()
        .map(|s| format!("_{}: {}", s.0, f.slot(*s).ty))
        .collect::<Vec<_>>()
        .join(", ");
    out.push_str(&format!("fn {}({}) -> {} {{\n", f.name, params, f.ret));

    out.push_str("  slots:\n");
    for (i, slot) in f.slots.iter().enumerate() {
        let name = slot
            .name
            .as_ref()
            .map(|n| format!("  // {n}"))
            .unwrap_or_default();
        let kind = if slot.is_param { " [param]" } else { "" };
        out.push_str(&format!("    _{i}: {}{kind}{name}\n", slot.ty));
    }

    for (bi, block) in f.blocks.iter().enumerate() {
        let entry = if BlockId(bi as u32) == f.entry {
            "  // entry"
        } else {
            ""
        };
        out.push_str(&format!("  bb{bi}:{entry}\n"));
        for instr in &block.instrs {
            out.push_str("    ");
            print_instr(out, f, &instr.kind);
            out.push('\n');
        }
        out.push_str("    ");
        print_term(out, &block.term.kind);
        out.push('\n');
    }

    out.push_str("}\n");
}

fn render_place(place: &Place) -> String {
    let mut s = match &place.root {
        PlaceRoot::Slot(sl) => format!("_{}", sl.0),
        PlaceRoot::Deref(v) => format!("(*%{})", v.0),
    };
    for p in &place.proj {
        match p {
            Proj::Field(i) => s.push_str(&format!(".f{i}")),
            Proj::Index { index, .. } => s.push_str(&format!("[%{}]", index.0)),
        }
    }
    s
}

fn print_instr(out: &mut String, f: &Function, kind: &InstrKind) {
    match kind {
        InstrKind::StorageLive(s) => out.push_str(&format!("storage_live _{}", s.0)),
        InstrKind::StorageDead(s) => out.push_str(&format!("storage_dead _{}", s.0)),
        InstrKind::Const { dst, val } => {
            let v = match val {
                ConstVal::Int(n) => n.to_string(),
                ConstVal::Float(bits) => format!("{:?}", f64::from_bits(*bits)),
                ConstVal::Bool(b) => b.to_string(),
            };
            out.push_str(&format!("%{} = const {v}: {}", dst.0, f.value_ty(*dst)));
        }
        InstrKind::Load { dst, place } => {
            out.push_str(&format!(
                "%{} = load {}: {}",
                dst.0,
                render_place(place),
                f.value_ty(*dst)
            ));
        }
        InstrKind::Store { place, src } => {
            out.push_str(&format!("store {}, %{}", render_place(place), src.0));
        }
        InstrKind::Unary { dst, op, src } => {
            out.push_str(&format!(
                "%{} = {} %{}: {}",
                dst.0,
                unary_sym(*op),
                src.0,
                f.value_ty(*dst)
            ));
        }
        InstrKind::Binary { dst, op, lhs, rhs } => {
            out.push_str(&format!(
                "%{} = %{} {} %{}: {}",
                dst.0,
                lhs.0,
                op.symbol(),
                rhs.0,
                f.value_ty(*dst)
            ));
        }
        InstrKind::Call { dst, target, args } => {
            let args_s = args
                .iter()
                .map(|a| format!("%{}", a.0))
                .collect::<Vec<_>>()
                .join(", ");
            let callee = match target {
                CallTarget::Func(n) => n.clone(),
                CallTarget::Foreign(sym) => format!("extern.{sym}"),
                CallTarget::PrintI32 => "print.i32".to_string(),
                CallTarget::PrintI64 => "print.i64".to_string(),
                CallTarget::PrintF64 => "print.f64".to_string(),
                CallTarget::F64Text => "std.f64_text".to_string(),
                CallTarget::F64ParseText => "std.f64_parse_text".to_string(),
                CallTarget::F64Sqrt => "std.f64_sqrt".to_string(),
                CallTarget::F64FixedText => "std.f64_fixed_text".to_string(),
                CallTarget::PrintU8 => "print.u8".to_string(),
                CallTarget::PrintBool => "print.bool".to_string(),
                CallTarget::PrintText => "print.text".to_string(),
            };
            match dst {
                Some(d) => out.push_str(&format!(
                    "%{} = call {callee}({args_s}): {}",
                    d.0,
                    f.value_ty(*d)
                )),
                None => out.push_str(&format!("call {callee}({args_s})")),
            }
        }
        InstrKind::MakeStruct {
            dst,
            struct_name,
            fields,
        } => {
            let fs = fields
                .iter()
                .map(|a| format!("%{}", a.0))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!(
                "%{} = make {struct_name} {{{fs}}}: {}",
                dst.0,
                f.value_ty(*dst)
            ));
        }
        InstrKind::MakeArray { dst, elems } => {
            let es = elems
                .iter()
                .map(|a| format!("%{}", a.0))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!("%{} = make [{es}]: {}", dst.0, f.value_ty(*dst)));
        }
        InstrKind::MakeArrayRepeat { dst, elem, len } => {
            out.push_str(&format!(
                "%{} = make [%{}; {len}]: {}",
                dst.0,
                elem.0,
                f.value_ty(*dst)
            ));
        }
        InstrKind::BoundsCheck { index, len } => {
            out.push_str(&format!("bounds_check %{} < {len}", index.0));
        }
        InstrKind::Borrow { dst, kind, place } => {
            let amp = match kind {
                BorrowKind::Shared => "&",
                BorrowKind::Mut => "&mut ",
            };
            out.push_str(&format!(
                "%{} = borrow {amp}{}: {}",
                dst.0,
                render_place(place),
                f.value_ty(*dst)
            ));
        }
        InstrKind::Move { dst, place } => {
            out.push_str(&format!(
                "%{} = move {}: {}",
                dst.0,
                render_place(place),
                f.value_ty(*dst)
            ));
        }
        InstrKind::Drop { place } => {
            out.push_str(&format!("drop {}", render_place(place)));
        }
        InstrKind::DropIf { place, flag } => {
            out.push_str(&format!("drop {} if _{}", render_place(place), flag.0));
        }
        InstrKind::MayInvalidate { place } => {
            out.push_str(&format!("may_invalidate {}", render_place(place)));
        }
        InstrKind::Utf8Valid { dst, bytes } => {
            out.push_str(&format!("%{} = is_utf8 {}", dst.0, render_place(bytes)));
        }
        InstrKind::Utf8Check { bytes } => {
            out.push_str(&format!("utf8_check {}", render_place(bytes)));
        }
        InstrKind::ConstStr { dst, bytes } => {
            out.push_str(&format!("%{} = const_str <{} bytes>", dst.0, bytes.len()));
        }
        InstrKind::MakeEnum {
            dst,
            enum_name,
            variant,
            fields,
        } => {
            let fs = fields
                .iter()
                .map(|a| format!("%{}", a.0))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!("%{} = make {enum_name}#{variant}({fs})", dst.0));
        }
        InstrKind::EnumTag { dst, src } => {
            out.push_str(&format!("%{} = enum_tag %{}", dst.0, src.0));
        }
        InstrKind::EnumField {
            dst,
            src,
            variant,
            field,
        } => {
            out.push_str(&format!(
                "%{} = enum_field %{}#{variant}.{field}",
                dst.0, src.0
            ));
        }
        InstrKind::SeqNew { dst } => {
            out.push_str(&format!("%{} = seq_new: {}", dst.0, f.value_ty(*dst)));
        }
        InstrKind::SeqPush { seq, value } => {
            out.push_str(&format!("seq_push {}, %{}", render_place(seq), value.0));
        }
        InstrKind::SeqLen { dst, seq } => {
            out.push_str(&format!("%{} = seq_len {}", dst.0, render_place(seq)));
        }
        InstrKind::SeqGet {
            dst,
            seq,
            index,
            fields,
        } => {
            out.push_str(&format!(
                "%{} = seq_get {}[%{}]{}: {}",
                dst.0,
                render_place(seq),
                index.0,
                render_fields(fields),
                f.value_ty(*dst)
            ));
        }
        InstrKind::SeqSet {
            seq,
            index,
            fields,
            value,
        } => {
            out.push_str(&format!(
                "seq_set {}[%{}]{}, %{}",
                render_place(seq),
                index.0,
                render_fields(fields),
                value.0
            ));
        }
        InstrKind::SeqSwap { seq, a, b } => {
            out.push_str(&format!(
                "seq_swap {}[%{}], {}[%{}]",
                render_place(seq),
                a.0,
                render_place(seq),
                b.0
            ));
        }
        InstrKind::SeqPop {
            dst,
            seq,
            some_variant,
            none_variant,
        } => {
            out.push_str(&format!(
                "%{} = seq_pop {}: {} (Some=v{some_variant}, None=v{none_variant})",
                dst.0,
                render_place(seq),
                f.value_ty(*dst)
            ));
        }
        InstrKind::SliceNew {
            dst,
            seq,
            start,
            end,
        } => {
            out.push_str(&format!(
                "%{} = slice {}[%{}:%{}]",
                dst.0,
                render_place(seq),
                start.0,
                end.0
            ));
        }
        InstrKind::SliceLen { dst, slice } => {
            out.push_str(&format!("%{} = slice_len %{}", dst.0, slice.0));
        }
        InstrKind::SliceSub {
            dst,
            src,
            start,
            end,
        } => {
            out.push_str(&format!(
                "%{} = slice_sub %{}[%{}:%{}]",
                dst.0, src.0, start.0, end.0
            ));
        }
        InstrKind::SliceGet { dst, slice, index } => {
            out.push_str(&format!(
                "%{} = slice_get %{}[%{}]",
                dst.0, slice.0, index.0
            ));
        }
        InstrKind::SeqElemRef {
            dst,
            kind,
            seq,
            index,
        } => {
            let amp = match kind {
                BorrowKind::Mut => "&mut",
                BorrowKind::Shared => "&",
            };
            out.push_str(&format!(
                "%{} = {amp} {}[%{}]",
                dst.0,
                render_place(seq),
                index.0
            ));
        }
        InstrKind::Cast { dst, src, from, to } => {
            out.push_str(&format!("%{} = %{}: {} as {}", dst.0, src.0, from, to));
        }
        InstrKind::FileAdopt { dst, src } => {
            out.push_str(&format!("%{} = file_adopt %{}", dst.0, src.0));
        }
        InstrKind::FileIntoFd { dst, src } => {
            out.push_str(&format!("%{} = file_into_fd %{}", dst.0, src.0));
        }
    }
}

fn print_term(out: &mut String, kind: &TermKind) {
    match kind {
        TermKind::Jump(b) => out.push_str(&format!("jump bb{}", b.0)),
        TermKind::Branch {
            cond,
            then_blk,
            else_blk,
        } => out.push_str(&format!(
            "branch %{} -> bb{}, bb{}",
            cond.0, then_blk.0, else_blk.0
        )),
        TermKind::Return(Some(v)) => out.push_str(&format!("return %{}", v.0)),
        TermKind::Return(None) => out.push_str("return"),
        TermKind::Unreachable => out.push_str("unreachable"),
    }
}

fn unary_sym(op: UnaryOp) -> &'static str {
    match op {
        UnaryOp::Neg => "neg",
        UnaryOp::Not => "not",
        UnaryOp::BitNot => "bitnot",
    }
}

/// A sequence element's field path (ADR 0219), as `.f0.f2`; empty for the
/// whole element.
fn render_fields(fields: &cave_sema::tast::FieldPath) -> String {
    cave_sema::tast::field_slice(fields)
        .iter()
        .map(|i| format!(".f{i}"))
        .collect()
}
