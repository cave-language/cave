//! Adversarial verifier tests: construct malformed IR *directly* (not via the
//! frontend) and confirm the verifier rejects it. The verifier does not trust
//! that IR originates from the compiler frontend.
//!
//! Each test exercises one defect class. The valid baseline (`valid_fn`) is
//! verified clean so that each failure is attributable to the mutation.

use cave_diagnostics::{Diagnostic, Span};
use cave_ir::ir::*;
use cave_ir::verify_program;
use cave_sema::tast::BinaryOp;
use cave_sema::ty::{FieldDef, StructDef, StructTable, Ty};

fn sp() -> Span {
    Span::point(0)
}
fn ins(kind: InstrKind) -> Instr {
    Instr { kind, span: sp() }
}
fn term(kind: TermKind) -> Terminator {
    Terminator { kind, span: sp() }
}
fn slot(ty: Ty, is_param: bool) -> SlotInfo {
    SlotInfo {
        ty,
        name: None,
        is_param,
        placement: Placement::NativeStack,
    }
}

fn program(f: Function) -> Program {
    Program {
        structs: StructTable::new(),
        enums: cave_sema::ty::EnumTable::new(),
        functions: vec![f],
        externs: Vec::new(),
    }
}

fn program_with(structs: StructTable, fns: Vec<Function>) -> Program {
    Program {
        structs,
        enums: cave_sema::ty::EnumTable::new(),
        functions: fns,
        externs: Vec::new(),
    }
}

/// A minimal valid function: `fn f() -> i32 { var s0 = 0; return s0 }`.
fn valid_fn() -> Function {
    Function {
        name: "f".into(),
        is_main: false,
        params: vec![],
        ret: Ty::I32,
        slots: vec![slot(Ty::I32, false)],
        value_types: vec![Ty::I32, Ty::I32],
        blocks: vec![BasicBlock {
            instrs: vec![
                ins(InstrKind::StorageLive(SlotId(0))),
                ins(InstrKind::Const {
                    dst: ValueId(0),
                    val: ConstVal::Int(0),
                }),
                ins(InstrKind::Store {
                    place: Place::slot(SlotId(0)),
                    src: ValueId(0),
                }),
                ins(InstrKind::Load {
                    dst: ValueId(1),
                    place: Place::slot(SlotId(0)),
                }),
            ],
            term: term(TermKind::Return(Some(ValueId(1)))),
        }],
        entry: BlockId(0),
    }
}

fn rejects(f: Function) -> Vec<String> {
    let errs = verify_program(&program(f));
    assert!(!errs.is_empty(), "expected the verifier to reject this IR");
    errs
}

// ----- baseline -----------------------------------------------------------

#[test]
fn baseline_is_valid() {
    assert!(verify_program(&program(valid_fn())).is_empty());
}

// ----- structural ---------------------------------------------------------

#[test]
fn rejects_no_blocks() {
    let mut f = valid_fn();
    f.blocks.clear();
    rejects(f);
}

#[test]
fn rejects_entry_out_of_range() {
    let mut f = valid_fn();
    f.entry = BlockId(99);
    rejects(f);
}

#[test]
fn rejects_jump_to_nonexistent_block() {
    let mut f = valid_fn();
    f.blocks[0].term = term(TermKind::Jump(BlockId(42)));
    rejects(f);
}

#[test]
fn rejects_branch_to_nonexistent_block() {
    let mut f = valid_fn();
    // cond is a bool value we add.
    f.value_types.push(Ty::Bool); // v2
    f.blocks[0].instrs.push(ins(InstrKind::Const {
        dst: ValueId(2),
        val: ConstVal::Bool(true),
    }));
    f.blocks[0].term = term(TermKind::Branch {
        cond: ValueId(2),
        then_blk: BlockId(0),
        else_blk: BlockId(7),
    });
    rejects(f);
}

#[test]
fn rejects_duplicate_value_assignment() {
    let mut f = valid_fn();
    // Assign %0 twice.
    f.blocks[0].instrs.insert(
        2,
        ins(InstrKind::Const {
            dst: ValueId(0),
            val: ConstVal::Int(1),
        }),
    );
    rejects(f);
}

#[test]
fn rejects_use_before_definition_in_block() {
    let mut f = valid_fn();
    // Return a value never defined (but in range of value_types).
    f.value_types.push(Ty::I32); // v2, undefined
    f.blocks[0].term = term(TermKind::Return(Some(ValueId(2))));
    rejects(f);
}

#[test]
fn rejects_cross_block_value_use() {
    // A value defined in bb0 used in bb1 (values are block-local).
    let mut f = valid_fn();
    f.blocks[0].term = term(TermKind::Jump(BlockId(1)));
    f.blocks.push(BasicBlock {
        instrs: vec![],
        // %1 was defined in bb0; using it here is illegal.
        term: term(TermKind::Return(Some(ValueId(1)))),
    });
    rejects(f);
}

#[test]
fn rejects_invalid_slot_index() {
    let mut f = valid_fn();
    f.blocks[0].instrs.push(ins(InstrKind::Load {
        dst: ValueId(1),
        place: Place::slot(SlotId(99)),
    }));
    rejects(f);
}

// ----- type validity ------------------------------------------------------

#[test]
fn rejects_type_mismatched_arithmetic() {
    let mut f = valid_fn();
    f.value_types = vec![Ty::Bool, Ty::Bool, Ty::I32]; // v0,v1 bool; v2 = v0 + v1
    f.blocks[0].instrs = vec![
        ins(InstrKind::Const {
            dst: ValueId(0),
            val: ConstVal::Bool(true),
        }),
        ins(InstrKind::Const {
            dst: ValueId(1),
            val: ConstVal::Bool(false),
        }),
        ins(InstrKind::Binary {
            dst: ValueId(2),
            op: BinaryOp::Add,
            lhs: ValueId(0),
            rhs: ValueId(1),
        }),
    ];
    f.blocks[0].term = term(TermKind::Return(Some(ValueId(2))));
    rejects(f);
}

#[test]
fn rejects_cast_result_type_mismatch() {
    // A `Cast` whose `to` disagrees with the destination value's type (ADR 0029).
    let mut f = valid_fn();
    f.value_types = vec![Ty::I32, Ty::I32]; // v1 is i32, but `to` claims u8
    f.blocks[0].instrs = vec![
        ins(InstrKind::Const {
            dst: ValueId(0),
            val: ConstVal::Int(5),
        }),
        ins(InstrKind::Cast {
            dst: ValueId(1),
            src: ValueId(0),
            from: Ty::I32,
            to: Ty::U8,
        }),
    ];
    f.blocks[0].term = term(TermKind::Return(Some(ValueId(1))));
    rejects(f);
}

#[test]
fn rejects_cast_non_integer_operand() {
    // A `Cast` on a non-integer value is rejected (ADR 0029).
    let mut f = valid_fn();
    f.value_types = vec![Ty::Bool, Ty::I32];
    f.blocks[0].instrs = vec![
        ins(InstrKind::Const {
            dst: ValueId(0),
            val: ConstVal::Bool(true),
        }),
        ins(InstrKind::Cast {
            dst: ValueId(1),
            src: ValueId(0),
            from: Ty::Bool,
            to: Ty::I32,
        }),
    ];
    f.blocks[0].term = term(TermKind::Return(Some(ValueId(1))));
    rejects(f);
}

#[test]
fn rejects_return_type_mismatch() {
    let mut f = valid_fn();
    f.value_types = vec![Ty::Bool];
    f.blocks[0].instrs = vec![ins(InstrKind::Const {
        dst: ValueId(0),
        val: ConstVal::Bool(true),
    })];
    f.blocks[0].term = term(TermKind::Return(Some(ValueId(0)))); // bool, fn returns i32
    rejects(f);
}

#[test]
fn rejects_return_none_in_value_function() {
    let mut f = valid_fn();
    f.blocks[0].instrs.clear();
    f.blocks[0].term = term(TermKind::Return(None)); // i32 function must return a value
    rejects(f);
}

#[test]
fn rejects_field_projection_on_non_struct() {
    let mut f = valid_fn();
    f.blocks[0].instrs.push(ins(InstrKind::Load {
        dst: ValueId(1),
        place: Place {
            root: PlaceRoot::Slot(SlotId(0)), // i32, not a struct
            proj: vec![Proj::Field(0)],
        },
    }));
    rejects(f);
}

#[test]
fn rejects_bad_struct_construction() {
    // A struct P { x: i32 } but MakeStruct gives a bool field.
    let mut structs = StructTable::new();
    structs.insert(StructDef {
        name: "P".into(),
        fields: vec![FieldDef {
            name: "x".into(),
            ty: Ty::I32,
        }],
    });
    let f = Function {
        name: "g".into(),
        is_main: false,
        params: vec![],
        ret: Ty::I32,
        slots: vec![],
        value_types: vec![Ty::Bool, Ty::Struct("P".into()), Ty::I32],
        blocks: vec![BasicBlock {
            instrs: vec![
                ins(InstrKind::Const {
                    dst: ValueId(0),
                    val: ConstVal::Bool(true),
                }),
                ins(InstrKind::MakeStruct {
                    dst: ValueId(1),
                    struct_name: "P".into(),
                    fields: vec![ValueId(0)], // bool into i32 field
                }),
                ins(InstrKind::Const {
                    dst: ValueId(2),
                    val: ConstVal::Int(0),
                }),
            ],
            term: term(TermKind::Return(Some(ValueId(2)))),
        }],
        entry: BlockId(0),
    };
    let errs = verify_program(&program_with(structs, vec![f]));
    assert!(!errs.is_empty());
}

#[test]
fn rejects_wrong_call_signature() {
    // callee g(i32) -> i32; caller calls g() with no args.
    let g = Function {
        name: "g".into(),
        is_main: false,
        params: vec![SlotId(0)],
        ret: Ty::I32,
        slots: vec![slot(Ty::I32, true)],
        value_types: vec![Ty::I32],
        blocks: vec![BasicBlock {
            instrs: vec![ins(InstrKind::Load {
                dst: ValueId(0),
                place: Place::slot(SlotId(0)),
            })],
            term: term(TermKind::Return(Some(ValueId(0)))),
        }],
        entry: BlockId(0),
    };
    let caller = Function {
        name: "f".into(),
        is_main: false,
        params: vec![],
        ret: Ty::I32,
        slots: vec![],
        value_types: vec![Ty::I32],
        blocks: vec![BasicBlock {
            instrs: vec![ins(InstrKind::Call {
                dst: Some(ValueId(0)),
                target: cave_sema::tast::CallTarget::Func("g".into()),
                args: vec![], // wrong arity
            })],
            term: term(TermKind::Return(Some(ValueId(0)))),
        }],
        entry: BlockId(0),
    };
    let errs = verify_program(&program_with(StructTable::new(), vec![g, caller]));
    assert!(!errs.is_empty());
}

// ----- storage & provenance ----------------------------------------------

#[test]
fn rejects_use_after_storage_dead() {
    let mut f = valid_fn();
    // Insert StorageDead(_0) before the Load of _0.
    f.blocks[0]
        .instrs
        .insert(3, ins(InstrKind::StorageDead(SlotId(0))));
    rejects(f);
}

#[test]
fn rejects_use_before_storage_live() {
    let mut f = valid_fn();
    // Remove the StorageLive so _0 is accessed while dead.
    f.blocks[0].instrs.remove(0);
    rejects(f);
}

#[test]
fn accepts_reborrow_through_ref_slot_in_ir() {
    // A reborrow `&mut *v0` where `v0` is a load of a bare reference slot is the
    // sanctioned form (ADR 0007): the verifier allows it so the borrow checker
    // can attribute the loan to that slot.
    let f = Function {
        name: "f".into(),
        is_main: false,
        params: vec![SlotId(0)], // param: &mut i32
        ret: Ty::I32,
        slots: vec![slot(
            Ty::Ref {
                mutable: true,
                inner: Box::new(Ty::I32),
            },
            true,
        )],
        value_types: vec![
            Ty::Ref {
                mutable: true,
                inner: Box::new(Ty::I32),
            }, // v0 = load param
            Ty::Ref {
                mutable: true,
                inner: Box::new(Ty::I32),
            }, // v1 = reborrow &mut *v0
            Ty::I32, // v2
        ],
        blocks: vec![BasicBlock {
            instrs: vec![
                ins(InstrKind::Load {
                    dst: ValueId(0),
                    place: Place::slot(SlotId(0)),
                }),
                ins(InstrKind::Borrow {
                    dst: ValueId(1),
                    kind: BorrowKind::Mut,
                    place: Place {
                        root: PlaceRoot::Deref(ValueId(0)), // reborrow through a ref slot
                        proj: vec![],
                    },
                }),
                ins(InstrKind::Const {
                    dst: ValueId(2),
                    val: ConstVal::Int(0),
                }),
            ],
            term: term(TermKind::Return(Some(ValueId(2)))),
        }],
        entry: BlockId(0),
    };
    let errs = verify_program(&program(f));
    assert!(
        !errs.iter().any(|e| e.contains("reference slot")),
        "a sanctioned reborrow must not be a provenance error, got: {errs:?}"
    );
}

#[test]
fn rejects_borrow_of_non_ref_deref_in_ir() {
    // A Borrow of a deref-rooted place whose value is NOT a load of a reference
    // slot (here a Const) is not an attributable reborrow and must be rejected.
    let f = Function {
        name: "f".into(),
        is_main: false,
        params: vec![],
        ret: Ty::I32,
        slots: vec![],
        value_types: vec![
            Ty::Ref {
                mutable: true,
                inner: Box::new(Ty::I32),
            }, // v0 (bogus: a const treated as a reference)
            Ty::Ref {
                mutable: true,
                inner: Box::new(Ty::I32),
            }, // v1
            Ty::I32, // v2
        ],
        blocks: vec![BasicBlock {
            instrs: vec![
                ins(InstrKind::Const {
                    dst: ValueId(0),
                    val: ConstVal::Int(0),
                }),
                ins(InstrKind::Borrow {
                    dst: ValueId(1),
                    kind: BorrowKind::Mut,
                    place: Place {
                        root: PlaceRoot::Deref(ValueId(0)), // not a reborrow source
                        proj: vec![],
                    },
                }),
                ins(InstrKind::Const {
                    dst: ValueId(2),
                    val: ConstVal::Int(0),
                }),
            ],
            term: term(TermKind::Return(Some(ValueId(2)))),
        }],
        entry: BlockId(0),
    };
    let errs = verify_program(&program(f));
    assert!(
        errs.iter().any(|e| e.contains("reference slot")),
        "expected a reborrow-provenance error, got: {errs:?}"
    );
}

#[test]
fn rejects_reseated_reference_slot() {
    // A non-parameter reference slot written twice (reseating).
    let refty = Ty::Ref {
        mutable: false,
        inner: Box::new(Ty::I32),
    };
    let f = Function {
        name: "f".into(),
        is_main: false,
        params: vec![],
        ret: Ty::I32,
        // _0: i32 (referent), _1: &i32 (ref slot)
        slots: vec![slot(Ty::I32, false), slot(refty.clone(), false)],
        value_types: vec![Ty::I32, refty.clone(), refty.clone(), Ty::I32],
        blocks: vec![BasicBlock {
            instrs: vec![
                ins(InstrKind::StorageLive(SlotId(0))),
                ins(InstrKind::Const {
                    dst: ValueId(0),
                    val: ConstVal::Int(0),
                }),
                ins(InstrKind::Store {
                    place: Place::slot(SlotId(0)),
                    src: ValueId(0),
                }),
                ins(InstrKind::StorageLive(SlotId(1))),
                ins(InstrKind::Borrow {
                    dst: ValueId(1),
                    kind: BorrowKind::Shared,
                    place: Place::slot(SlotId(0)),
                }),
                ins(InstrKind::Store {
                    place: Place::slot(SlotId(1)),
                    src: ValueId(1),
                }),
                ins(InstrKind::Borrow {
                    dst: ValueId(2),
                    kind: BorrowKind::Shared,
                    place: Place::slot(SlotId(0)),
                }),
                // Second store into the same reference slot (reseat).
                ins(InstrKind::Store {
                    place: Place::slot(SlotId(1)),
                    src: ValueId(2),
                }),
                ins(InstrKind::Const {
                    dst: ValueId(3),
                    val: ConstVal::Int(0),
                }),
            ],
            term: term(TermKind::Return(Some(ValueId(3)))),
        }],
        entry: BlockId(0),
    };
    let errs = verify_program(&program(f));
    assert!(
        errs.iter().any(|e| e.contains("reseated")),
        "expected a reseat provenance error, got: {errs:?}"
    );
}

// ----- unreachable blocks -------------------------------------------------

#[test]
fn rejects_malformed_unreachable_block() {
    // An unreachable block with a type error is still rejected (structural and
    // type checks run on every block, reachable or not).
    let mut f = valid_fn();
    f.value_types.push(Ty::Bool); // v2
    f.blocks.push(BasicBlock {
        instrs: vec![
            ins(InstrKind::Const {
                dst: ValueId(2),
                val: ConstVal::Bool(true),
            }),
            // Return a bool from an i32 function, in an unreachable block.
        ],
        term: term(TermKind::Return(Some(ValueId(2)))),
    });
    // bb1 has no predecessor (unreachable), but its type error is still caught.
    rejects(f);
}

// ----- M3.0 moves / initialization (verifier + init checker) --------------

fn mutref() -> Ty {
    Ty::Ref {
        mutable: true,
        inner: Box::new(Ty::I32),
    }
}

/// `fn f(r: &mut i32) -> i32 { <instrs>; return 0 }` with one `&mut` param.
fn mutref_fn(instrs: Vec<Instr>, value_types: Vec<Ty>) -> Function {
    Function {
        name: "f".into(),
        is_main: false,
        params: vec![SlotId(0)],
        ret: Ty::I32,
        slots: vec![slot(mutref(), true)],
        value_types,
        blocks: vec![BasicBlock {
            instrs,
            term: term(TermKind::Return(Some(ValueId(0)))),
        }],
        entry: BlockId(0),
    }
}

fn init_rejects(f: &Function) {
    assert!(
        verify_program(&program(f.clone())).is_empty(),
        "IR should verify"
    );
    let errs = cave_ir::init_check(&program(f.clone()));
    assert!(!errs.is_empty(), "init checker should reject this IR");
}

#[test]
fn use_after_move_rejected() {
    // move r out, then load r -> use after move.
    let f = mutref_fn(
        vec![
            ins(InstrKind::Move {
                dst: ValueId(1),
                place: Place::slot(SlotId(0)),
            }),
            ins(InstrKind::Load {
                dst: ValueId(2),
                place: Place::slot(SlotId(0)),
            }),
            ins(InstrKind::Const {
                dst: ValueId(0),
                val: ConstVal::Int(0),
            }),
        ],
        vec![Ty::I32, mutref(), mutref()],
    );
    init_rejects(&f);
}

#[test]
fn use_after_move_reports_once_with_move_site() {
    // A single source operation can lower to several init-requiring uses of the
    // same slot at one span (e.g. `push(x, v)` lowers to `MayInvalidate` then
    // `SeqPush`). The checker must emit exactly ONE `E0500` for that mistake, and
    // point a secondary label at the move site (a different span).
    let move_span = Span::new(10, 14);
    let use_span = Span::new(20, 33);
    let f = mutref_fn(
        vec![
            Instr {
                kind: InstrKind::Move {
                    dst: ValueId(1),
                    place: Place::slot(SlotId(0)),
                },
                span: move_span,
            },
            // Two uses of the moved slot at the SAME span, as a lowered op would.
            Instr {
                kind: InstrKind::Load {
                    dst: ValueId(2),
                    place: Place::slot(SlotId(0)),
                },
                span: use_span,
            },
            Instr {
                kind: InstrKind::Load {
                    dst: ValueId(3),
                    place: Place::slot(SlotId(0)),
                },
                span: use_span,
            },
            ins(InstrKind::Const {
                dst: ValueId(0),
                val: ConstVal::Int(0),
            }),
        ],
        vec![Ty::I32, mutref(), mutref(), mutref()],
    );
    assert!(
        verify_program(&program(f.clone())).is_empty(),
        "IR should verify"
    );
    let errs = cave_ir::init_check(&program(f.clone()));
    assert_eq!(
        errs.len(),
        1,
        "one mistake at one span should yield one diagnostic"
    );
    let e = &errs[0];
    assert_eq!(e.id.0, "E0500");
    assert_eq!(
        e.primary.start, use_span.start,
        "the primary span points at the use"
    );
    assert_eq!(e.labels.len(), 1, "a move-site label is attached");
    assert_eq!(
        e.labels[0].span.start, move_span.start,
        "the label points at the move site"
    );
}

/// A diamond CFG: B0 branches to B1/B2, both jump to the join B3. `mover1` moves
/// the owning slot in B1; `mover2`, if given, moves it (at a different span) in B2.
/// B3 uses the slot after the join. Returns the init-checker diagnostics.
fn diamond_use_after_move(mover1: Span, mover2: Option<Span>, use_span: Span) -> Vec<Diagnostic> {
    let mut b2 = Vec::new();
    if let Some(sp2) = mover2 {
        b2.push(Instr {
            kind: InstrKind::Move {
                dst: ValueId(3),
                place: Place::slot(SlotId(0)),
            },
            span: sp2,
        });
    }
    let f = Function {
        name: "f".into(),
        is_main: false,
        params: vec![SlotId(0)],
        ret: Ty::I32,
        slots: vec![slot(mutref(), true)],
        value_types: vec![Ty::I32, Ty::Bool, mutref(), mutref(), mutref()],
        blocks: vec![
            // B0: cond, then branch to B1/B2.
            BasicBlock {
                instrs: vec![ins(InstrKind::Const {
                    dst: ValueId(1),
                    val: ConstVal::Bool(true),
                })],
                term: term(TermKind::Branch {
                    cond: ValueId(1),
                    then_blk: BlockId(1),
                    else_blk: BlockId(2),
                }),
            },
            // B1 (then): move the slot.
            BasicBlock {
                instrs: vec![Instr {
                    kind: InstrKind::Move {
                        dst: ValueId(2),
                        place: Place::slot(SlotId(0)),
                    },
                    span: mover1,
                }],
                term: term(TermKind::Jump(BlockId(3))),
            },
            // B2 (else): move the slot too, or nothing.
            BasicBlock {
                instrs: b2,
                term: term(TermKind::Jump(BlockId(3))),
            },
            // B3 (join): use the slot, then return.
            BasicBlock {
                instrs: vec![
                    Instr {
                        kind: InstrKind::Load {
                            dst: ValueId(4),
                            place: Place::slot(SlotId(0)),
                        },
                        span: use_span,
                    },
                    ins(InstrKind::Const {
                        dst: ValueId(0),
                        val: ConstVal::Int(0),
                    }),
                ],
                term: term(TermKind::Return(Some(ValueId(0)))),
            },
        ],
        entry: BlockId(0),
    };
    assert!(
        verify_program(&program(f.clone())).is_empty(),
        "IR should verify"
    );
    cave_ir::init_check(&program(f))
}

#[test]
fn move_on_one_branch_labels_the_single_site() {
    // Moved only in the then-branch, used after the join: the move is confidently
    // attributable to that one branch, so a single "moved here" label.
    let mover = Span::new(100, 104);
    let use_span = Span::new(300, 313);
    let errs = diamond_use_after_move(mover, None, use_span);
    let e500: Vec<_> = errs.iter().filter(|d| d.id.0 == "E0500").collect();
    assert_eq!(e500.len(), 1, "one use-after-move at the join");
    let e = e500[0];
    assert_eq!(e.labels.len(), 1, "one confidently attributed move site");
    assert_eq!(e.labels[0].span.start, mover.start);
    assert!(
        e.labels[0].message.contains("moved here") && !e.labels[0].message.contains("may have"),
        "confident wording, got {:?}",
        e.labels[0].message
    );
}

#[test]
fn move_on_both_branches_labels_each_site_conditionally() {
    // Moved at different sites on both branches: the compiler cannot attribute one
    // move, so it lists every candidate (sorted, so the output is stable) with
    // conditional wording rather than asserting a single site.
    let mover_a = Span::new(100, 104);
    let mover_b = Span::new(200, 204);
    let use_span = Span::new(300, 313);
    let errs = diamond_use_after_move(mover_a, Some(mover_b), use_span);
    let e500: Vec<_> = errs.iter().filter(|d| d.id.0 == "E0500").collect();
    assert_eq!(e500.len(), 1, "one use-after-move at the join");
    let e = e500[0];
    assert_eq!(e.labels.len(), 2, "both possible move sites listed");
    assert_eq!(
        e.labels[0].span.start, mover_a.start,
        "labels sorted by span"
    );
    assert_eq!(e.labels[1].span.start, mover_b.start);
    assert!(
        e.labels
            .iter()
            .all(|l| l.message.contains("may have been moved here")),
        "conditional wording when several sites are possible"
    );
}

#[test]
fn double_move_rejected() {
    let f = mutref_fn(
        vec![
            ins(InstrKind::Move {
                dst: ValueId(1),
                place: Place::slot(SlotId(0)),
            }),
            ins(InstrKind::Move {
                dst: ValueId(2),
                place: Place::slot(SlotId(0)),
            }),
            ins(InstrKind::Const {
                dst: ValueId(0),
                val: ConstVal::Int(0),
            }),
        ],
        vec![Ty::I32, mutref(), mutref()],
    );
    init_rejects(&f);
}

#[test]
fn drop_of_uninitialized_rejected() {
    // A fresh local slot, dropped before being initialized.
    let f = Function {
        name: "f".into(),
        is_main: false,
        params: vec![],
        ret: Ty::I32,
        slots: vec![slot(mutref(), false)],
        value_types: vec![Ty::I32],
        blocks: vec![BasicBlock {
            instrs: vec![
                ins(InstrKind::StorageLive(SlotId(0))),
                ins(InstrKind::Drop {
                    place: Place::slot(SlotId(0)),
                }),
                ins(InstrKind::Const {
                    dst: ValueId(0),
                    val: ConstVal::Int(0),
                }),
            ],
            term: term(TermKind::Return(Some(ValueId(0)))),
        }],
        entry: BlockId(0),
    };
    init_rejects(&f);
}

#[test]
fn valid_move_then_use_destination_accepted() {
    // move r into %1 and use %1 (not the moved-from source) -> clean.
    let f = mutref_fn(
        vec![
            ins(InstrKind::Move {
                dst: ValueId(1),
                place: Place::slot(SlotId(0)),
            }),
            // use the destination through a deref store: *%1 = 0
            ins(InstrKind::Const {
                dst: ValueId(2),
                val: ConstVal::Int(0),
            }),
            ins(InstrKind::Store {
                place: Place {
                    root: PlaceRoot::Deref(ValueId(1)),
                    proj: vec![],
                },
                src: ValueId(2),
            }),
            ins(InstrKind::Const {
                dst: ValueId(0),
                val: ConstVal::Int(0),
            }),
        ],
        vec![Ty::I32, mutref(), Ty::I32],
    );
    assert!(verify_program(&program(f.clone())).is_empty());
    assert!(
        cave_ir::init_check(&program(f)).is_empty(),
        "a valid move + use-of-destination should be accepted"
    );
}

#[test]
fn verifier_rejects_move_of_copyable() {
    // Move of an i32 (copyable) is ill-formed; Load is the copy.
    let f = Function {
        name: "f".into(),
        is_main: false,
        params: vec![SlotId(0)],
        ret: Ty::I32,
        slots: vec![slot(Ty::I32, true)],
        value_types: vec![Ty::I32],
        blocks: vec![BasicBlock {
            instrs: vec![ins(InstrKind::Move {
                dst: ValueId(0),
                place: Place::slot(SlotId(0)),
            })],
            term: term(TermKind::Return(Some(ValueId(0)))),
        }],
        entry: BlockId(0),
    };
    let errs = verify_program(&program(f));
    assert!(errs.iter().any(|e| e.contains("copyable")), "{errs:?}");
}

#[test]
fn verifier_rejects_partial_move() {
    // Move with a projection is a partial move (unsupported).
    let f = mutref_fn(
        vec![ins(InstrKind::Move {
            dst: ValueId(1),
            place: Place {
                root: PlaceRoot::Slot(SlotId(0)),
                proj: vec![Proj::Field(0)],
            },
        })],
        vec![Ty::I32, mutref()],
    );
    let errs = verify_program(&program(f));
    assert!(errs.iter().any(|e| e.contains("whole slot")), "{errs:?}");
}

// ----- M3.2 owning sequences ----------------------------------------------

/// A valid function exercising every sequence instruction:
/// `var s0: [i32] = seq_new(); push(s0, 5); return len(s0)`.
fn seq_fn(extra: Vec<Instr>, value_types: Vec<Ty>) -> Function {
    let mut instrs = vec![
        ins(InstrKind::StorageLive(SlotId(0))),
        ins(InstrKind::SeqNew { dst: ValueId(0) }),
        ins(InstrKind::Store {
            place: Place::slot(SlotId(0)),
            src: ValueId(0),
        }),
        ins(InstrKind::Const {
            dst: ValueId(1),
            val: ConstVal::Int(5),
        }),
    ];
    instrs.extend(extra);
    Function {
        name: "f".into(),
        is_main: false,
        params: vec![],
        ret: Ty::I32,
        slots: vec![slot(Ty::Seq(Box::new(Ty::I32)), false)],
        value_types,
        blocks: vec![BasicBlock {
            instrs,
            term: term(TermKind::Return(Some(ValueId(2)))),
        }],
        entry: BlockId(0),
    }
}

#[test]
fn seq_baseline_is_valid() {
    let f = seq_fn(
        vec![
            ins(InstrKind::SeqPush {
                seq: Place::slot(SlotId(0)),
                value: ValueId(1),
            }),
            ins(InstrKind::SeqLen {
                dst: ValueId(2),
                seq: Place::slot(SlotId(0)),
            }),
        ],
        vec![Ty::Seq(Box::new(Ty::I32)), Ty::I32, Ty::I32],
    );
    assert!(verify_program(&program(f)).is_empty());
}

#[test]
fn rejects_seq_new_non_sequence_dst() {
    // SeqNew whose destination value is not a sequence type.
    let f = seq_fn(
        vec![ins(InstrKind::SeqLen {
            dst: ValueId(2),
            seq: Place::slot(SlotId(0)),
        })],
        vec![Ty::I32, Ty::I32, Ty::I32], // v0 declared i32, not [i32]
    );
    rejects(f);
}

#[test]
fn rejects_seq_push_wrong_element_type() {
    // Push an i64 value into an [i32] sequence.
    let f = seq_fn(
        vec![
            ins(InstrKind::SeqPush {
                seq: Place::slot(SlotId(0)),
                value: ValueId(1),
            }),
            ins(InstrKind::SeqLen {
                dst: ValueId(2),
                seq: Place::slot(SlotId(0)),
            }),
        ],
        vec![Ty::Seq(Box::new(Ty::I32)), Ty::I64, Ty::I32], // v1 is i64
    );
    rejects(f);
}

#[test]
fn rejects_seq_len_non_i32_result() {
    let f = seq_fn(
        vec![ins(InstrKind::SeqLen {
            dst: ValueId(2),
            seq: Place::slot(SlotId(0)),
        })],
        vec![Ty::Seq(Box::new(Ty::I32)), Ty::I32, Ty::I64], // v2 is i64, must be i32
    );
    let errs = rejects(f);
    assert!(errs.iter().any(|e| e.contains("SeqLen")), "{errs:?}");
}

#[test]
fn rejects_seq_get_result_type_mismatch() {
    // dst of a get from [i32] typed as i64.
    let f = seq_fn(
        vec![ins(InstrKind::SeqGet {
            dst: ValueId(2),
            seq: Place::slot(SlotId(0)),
            index: ValueId(1),
            fields: None,
        })],
        vec![Ty::Seq(Box::new(Ty::I32)), Ty::I32, Ty::I64], // v2 (result) is i64
    );
    let errs = rejects(f);
    assert!(errs.iter().any(|e| e.contains("SeqGet")), "{errs:?}");
}

#[test]
fn rejects_seq_push_on_non_sequence_place() {
    // A function whose slot is a plain i32, with a SeqPush against it.
    let f = Function {
        name: "f".into(),
        is_main: false,
        params: vec![],
        ret: Ty::I32,
        slots: vec![slot(Ty::I32, false)],
        value_types: vec![Ty::I32, Ty::I32],
        blocks: vec![BasicBlock {
            instrs: vec![
                ins(InstrKind::StorageLive(SlotId(0))),
                ins(InstrKind::Const {
                    dst: ValueId(0),
                    val: ConstVal::Int(1),
                }),
                ins(InstrKind::Store {
                    place: Place::slot(SlotId(0)),
                    src: ValueId(0),
                }),
                ins(InstrKind::SeqPush {
                    seq: Place::slot(SlotId(0)),
                    value: ValueId(0),
                }),
            ],
            term: term(TermKind::Return(Some(ValueId(1)))),
        }],
        entry: BlockId(0),
    };
    let errs = rejects(f);
    assert!(errs.iter().any(|e| e.contains("non-sequence")), "{errs:?}");
}

/// ADR 0176: a well-formed `SeqSwap` verifies; one with a non-integer index
/// or on a non-sequence place, or a use of a dead sequence, is rejected.
#[test]
fn seq_swap_is_verified() {
    let swap = |a: u32, b: u32| {
        ins(InstrKind::SeqSwap {
            seq: Place::slot(SlotId(0)),
            a: ValueId(a),
            b: ValueId(b),
        })
    };
    let push = ins(InstrKind::SeqPush {
        seq: Place::slot(SlotId(0)),
        value: ValueId(1),
    });
    let len = ins(InstrKind::SeqLen {
        dst: ValueId(2),
        seq: Place::slot(SlotId(0)),
    });
    let ok = seq_fn(
        vec![push.clone(), swap(1, 1), len.clone()],
        vec![Ty::Seq(Box::new(Ty::I32)), Ty::I32, Ty::I32],
    );
    assert!(verify_program(&program(ok)).is_empty());
    // Index v0 is the sequence value itself, not an integer.
    let errs = rejects(seq_fn(
        vec![push.clone(), swap(1, 0), len.clone()],
        vec![Ty::Seq(Box::new(Ty::I32)), Ty::I32, Ty::I32],
    ));
    assert!(errs.iter().any(|e| e.contains("SeqSwap index")), "{errs:?}");
    // After `StorageDead`, the slot may not be swapped.
    let errs = rejects(seq_fn(
        vec![
            push,
            ins(InstrKind::SeqLen {
                dst: ValueId(2),
                seq: Place::slot(SlotId(0)),
            }),
            ins(InstrKind::StorageDead(SlotId(0))),
            swap(1, 1),
        ],
        vec![Ty::Seq(Box::new(Ty::I32)), Ty::I32, Ty::I32],
    ));
    assert!(!errs.is_empty());
    // On a plain i32 slot.
    let f = Function {
        name: "f".into(),
        is_main: false,
        params: vec![],
        ret: Ty::I32,
        slots: vec![slot(Ty::I32, false)],
        value_types: vec![Ty::I32, Ty::I32],
        blocks: vec![BasicBlock {
            instrs: vec![
                ins(InstrKind::StorageLive(SlotId(0))),
                ins(InstrKind::Const {
                    dst: ValueId(0),
                    val: ConstVal::Int(0),
                }),
                ins(InstrKind::Store {
                    place: Place::slot(SlotId(0)),
                    src: ValueId(0),
                }),
                ins(InstrKind::SeqSwap {
                    seq: Place::slot(SlotId(0)),
                    a: ValueId(0),
                    b: ValueId(0),
                }),
            ],
            term: term(TermKind::Return(Some(ValueId(1)))),
        }],
        entry: BlockId(0),
    };
    let errs = rejects(f);
    assert!(
        errs.iter().any(|e| e.contains("SeqSwap on non-sequence")),
        "{errs:?}"
    );
}

// ----- M3.3 UTF-8 ops ------------------------------------------------------

#[test]
fn rejects_utf8_valid_on_non_byte_buffer() {
    // is_utf8 against an [i32] sequence is not a byte buffer.
    let f = seq_fn(
        vec![ins(InstrKind::Utf8Valid {
            dst: ValueId(2),
            bytes: Place::slot(SlotId(0)),
        })],
        vec![Ty::Seq(Box::new(Ty::I32)), Ty::I32, Ty::Bool],
    );
    let errs = rejects(f);
    assert!(
        errs.iter().any(|e| e.contains("non-byte-buffer")),
        "{errs:?}"
    );
}

#[test]
fn rejects_utf8_valid_non_bool_result() {
    let f = seq_fn(
        vec![ins(InstrKind::Utf8Valid {
            dst: ValueId(2),
            bytes: Place::slot(SlotId(0)),
        })],
        // byte buffer is fine, but the result value is i32, not bool.
        vec![Ty::Seq(Box::new(Ty::U8)), Ty::I32, Ty::I32],
    );
    let errs = rejects(f);
    assert!(
        errs.iter().any(|e| e.contains("Utf8Valid result")),
        "{errs:?}"
    );
}

// ----- M3.3/M3.5 str & conversions -----------------------------------------

#[test]
fn rejects_const_str_non_str_result() {
    // ConstStr must produce a `str`-typed value.
    let f = Function {
        name: "f".into(),
        is_main: false,
        params: vec![],
        ret: Ty::I32,
        slots: vec![],
        value_types: vec![Ty::I32, Ty::I32],
        blocks: vec![BasicBlock {
            instrs: vec![
                ins(InstrKind::ConstStr {
                    dst: ValueId(0),
                    bytes: vec![72, 105],
                }),
                ins(InstrKind::Const {
                    dst: ValueId(1),
                    val: ConstVal::Int(0),
                }),
            ],
            term: term(TermKind::Return(Some(ValueId(1)))),
        }],
        entry: BlockId(0),
    };
    let errs = rejects(f);
    assert!(errs.iter().any(|e| e.contains("ConstStr")), "{errs:?}");
}

#[test]
fn rejects_move_between_unrelated_types() {
    // A move from a `[i32]` slot into an i32-typed result is not a valid
    // representation-preserving move (only bytes<->str reinterpret is allowed).
    let f = seq_fn(
        vec![ins(InstrKind::Move {
            dst: ValueId(2),
            place: Place::slot(SlotId(0)),
        })],
        vec![Ty::Seq(Box::new(Ty::I32)), Ty::I32, Ty::I32],
    );
    let errs = rejects(f);
    assert!(
        errs.iter().any(|e| e.contains("does not match")),
        "{errs:?}"
    );
}

/// ADR 0144: one `load` of a `&mut P` parameter feeds both a shared borrow of
/// `(*v0).x` (stored in a carrier slot) and a later store to `(*v0).<field>`,
/// with no second load. The write through the reference must be checked
/// against the loan on the reference slot itself, not only via the load:
/// writing the borrowed field is rejected, a disjoint field is accepted.
#[test]
fn write_through_reused_ref_load_is_checked_against_its_loans() {
    let mut structs = StructTable::new();
    structs.insert(StructDef {
        name: "P".into(),
        fields: vec![
            FieldDef {
                name: "x".into(),
                ty: Ty::I32,
            },
            FieldDef {
                name: "y".into(),
                ty: Ty::I32,
            },
        ],
    });
    let make = |written: u32| Function {
        name: "f".into(),
        is_main: false,
        params: vec![SlotId(0)],
        ret: Ty::I32,
        slots: vec![
            slot(
                Ty::Ref {
                    mutable: true,
                    inner: Box::new(Ty::Struct("P".into())),
                },
                true,
            ),
            slot(
                Ty::Ref {
                    mutable: false,
                    inner: Box::new(Ty::I32),
                },
                false,
            ),
        ],
        value_types: vec![
            Ty::Ref {
                mutable: true,
                inner: Box::new(Ty::Struct("P".into())),
            },
            Ty::Ref {
                mutable: false,
                inner: Box::new(Ty::I32),
            },
            Ty::I32,
            Ty::I32,
        ],
        blocks: vec![BasicBlock {
            instrs: vec![
                ins(InstrKind::StorageLive(SlotId(1))),
                ins(InstrKind::Load {
                    dst: ValueId(0),
                    place: Place::slot(SlotId(0)),
                }),
                ins(InstrKind::Borrow {
                    dst: ValueId(1),
                    kind: BorrowKind::Shared,
                    place: Place {
                        root: PlaceRoot::Deref(ValueId(0)),
                        proj: vec![Proj::Field(0)],
                    },
                }),
                ins(InstrKind::Store {
                    place: Place::slot(SlotId(1)),
                    src: ValueId(1),
                }),
                ins(InstrKind::Const {
                    dst: ValueId(2),
                    val: ConstVal::Int(5),
                }),
                // The same v0, not a fresh load of the parameter.
                ins(InstrKind::Store {
                    place: Place {
                        root: PlaceRoot::Deref(ValueId(0)),
                        proj: vec![Proj::Field(written)],
                    },
                    src: ValueId(2),
                }),
                ins(InstrKind::Const {
                    dst: ValueId(3),
                    val: ConstVal::Int(0),
                }),
            ],
            term: term(TermKind::Return(Some(ValueId(3)))),
        }],
        entry: BlockId(0),
    };
    let same = program_with(structs.clone(), vec![make(0)]);
    assert!(
        verify_program(&same).is_empty(),
        "{:?}",
        verify_program(&same)
    );
    let errs = cave_ir::borrow_check(&same);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].id, cave_diagnostics::codes::ASSIGN_WHILE_BORROWED);
    let disjoint = program_with(structs, vec![make(1)]);
    assert!(verify_program(&disjoint).is_empty());
    assert!(cave_ir::borrow_check(&disjoint).is_empty());
}

/// The read form of the ADR 0144 open item: `%v = load r`, then
/// `&mut (*%v).x`, then a read of `(*%v).x` through the same `%v`. Lowering
/// loads `r` afresh for each use, so only malformed or future IR has this
/// shape; the checker must still see the read against the exclusive loan.
#[test]
fn read_through_reused_ref_load_is_checked_against_its_loans() {
    let mut structs = StructTable::new();
    structs.insert(StructDef {
        name: "P".into(),
        fields: vec![
            FieldDef {
                name: "x".into(),
                ty: Ty::I32,
            },
            FieldDef {
                name: "y".into(),
                ty: Ty::I32,
            },
        ],
    });
    let pref = Ty::Ref {
        mutable: true,
        inner: Box::new(Ty::Struct("P".into())),
    };
    let iref = Ty::Ref {
        mutable: true,
        inner: Box::new(Ty::I32),
    };
    let make = |read: u32| Function {
        name: "f".into(),
        is_main: false,
        params: vec![SlotId(0)],
        ret: Ty::I32,
        slots: vec![slot(pref.clone(), true), slot(iref.clone(), false)],
        value_types: vec![pref.clone(), iref.clone(), Ty::I32],
        blocks: vec![BasicBlock {
            instrs: vec![
                ins(InstrKind::StorageLive(SlotId(1))),
                ins(InstrKind::Load {
                    dst: ValueId(0),
                    place: Place::slot(SlotId(0)),
                }),
                ins(InstrKind::Borrow {
                    dst: ValueId(1),
                    kind: BorrowKind::Mut,
                    place: Place {
                        root: PlaceRoot::Deref(ValueId(0)),
                        proj: vec![Proj::Field(0)],
                    },
                }),
                ins(InstrKind::Store {
                    place: Place::slot(SlotId(1)),
                    src: ValueId(1),
                }),
                // The same v0, not a fresh load of the parameter.
                ins(InstrKind::Load {
                    dst: ValueId(2),
                    place: Place {
                        root: PlaceRoot::Deref(ValueId(0)),
                        proj: vec![Proj::Field(read)],
                    },
                }),
            ],
            term: term(TermKind::Return(Some(ValueId(2)))),
        }],
        entry: BlockId(0),
    };
    let same = program_with(structs.clone(), vec![make(0)]);
    assert!(
        verify_program(&same).is_empty(),
        "{:?}",
        verify_program(&same)
    );
    let errs = cave_ir::borrow_check(&same);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].id, cave_diagnostics::codes::USE_WHILE_MUT_BORROWED);
    let disjoint = program_with(structs, vec![make(1)]);
    assert!(verify_program(&disjoint).is_empty());
    assert!(cave_ir::borrow_check(&disjoint).is_empty());
}

/// ADR 0181: a `DropIf` needs a `bool` flag slot whose storage is live, and
/// a whole-slot place. A well-formed one verifies.
#[test]
fn drop_if_flag_and_place_are_verified() {
    let seq = Ty::Seq(Box::new(Ty::I32));
    let build = |flag_ty: Ty, live_flag: bool, place: Place| {
        let mut instrs = vec![
            ins(InstrKind::StorageLive(SlotId(0))),
            ins(InstrKind::SeqNew { dst: ValueId(0) }),
            ins(InstrKind::Store {
                place: Place::slot(SlotId(0)),
                src: ValueId(0),
            }),
        ];
        if live_flag {
            instrs.push(ins(InstrKind::StorageLive(SlotId(1))));
        }
        instrs.push(ins(InstrKind::DropIf {
            place,
            flag: SlotId(1),
        }));
        instrs.push(ins(InstrKind::Const {
            dst: ValueId(1),
            val: ConstVal::Int(0),
        }));
        Function {
            name: "f".into(),
            is_main: false,
            params: vec![],
            ret: Ty::I32,
            slots: vec![slot(seq.clone(), false), slot(flag_ty, false)],
            value_types: vec![seq.clone(), Ty::I32],
            blocks: vec![BasicBlock {
                instrs,
                term: term(TermKind::Return(Some(ValueId(1)))),
            }],
            entry: BlockId(0),
        }
    };
    assert!(verify_program(&program(build(Ty::Bool, true, Place::slot(SlotId(0))))).is_empty());
    let errs = rejects(build(Ty::I32, true, Place::slot(SlotId(0))));
    assert!(
        errs.iter()
            .any(|e| e.contains("DropIf flag is not a `bool` slot")),
        "{errs:?}"
    );
    let errs = rejects(build(Ty::Bool, false, Place::slot(SlotId(0))));
    assert!(
        errs.iter()
            .any(|e| e.contains("slot _1 is accessed while its storage is not live")),
        "{errs:?}"
    );
    let errs = rejects(build(Ty::Bool, true, Place::slot(SlotId(7))));
    assert!(!errs.is_empty());
}

// ----- slices of slices (ADR 0194, review M) ---------------------------------

/// `v3 = v0[v1:v2]` where `v0` loads a parameter of type `src`, the bounds
/// are constants of type `bound`, and `v3` has type `result`; it returns
/// the `i32` constant `v4`, so no fault also breaks the return (review S).
/// With `(ByteSlice, I32, ByteSlice)` it is well formed (the positive
/// control), and each rejection below changes exactly one of the three
/// (review O2: the negatives were not single-fault mutations).
fn slice_sub_fn(src: Ty, bound: Ty, result: Ty) -> Function {
    let mut f = valid_fn();
    f.params = vec![SlotId(0)];
    f.slots = vec![slot(src.clone(), true)];
    let konst = |dst: u32, n: i128| {
        ins(InstrKind::Const {
            dst: ValueId(dst),
            val: if bound == Ty::Bool {
                ConstVal::Bool(true)
            } else {
                ConstVal::Int(n)
            },
        })
    };
    f.value_types = vec![src, bound.clone(), bound.clone(), result, Ty::I32];
    f.blocks[0].instrs = vec![
        ins(InstrKind::Load {
            dst: ValueId(0),
            place: Place::slot(SlotId(0)),
        }),
        konst(1, 0),
        konst(2, 1),
        ins(InstrKind::SliceSub {
            dst: ValueId(3),
            src: ValueId(0),
            start: ValueId(1),
            end: ValueId(2),
        }),
        ins(InstrKind::Const {
            dst: ValueId(4),
            val: ConstVal::Int(0),
        }),
    ];
    f.blocks[0].term = term(TermKind::Return(Some(ValueId(4))));
    f
}

/// All of the verifier's complaints: each rejection is a single fault, so
/// it must produce exactly one.
fn slice_sub_errors(f: Function) -> Vec<String> {
    rejects(f)
}

#[test]
fn rejects_slice_sub_of_a_non_slice() {
    let errs = slice_sub_errors(slice_sub_fn(Ty::I32, Ty::I32, Ty::ByteSlice));
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(errs[0].contains("SliceSub of a non-slice"), "{errs:?}");
}

#[test]
fn rejects_slice_sub_with_non_integer_bounds() {
    let errs = slice_sub_errors(slice_sub_fn(Ty::ByteSlice, Ty::Bool, Ty::ByteSlice));
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].contains("SliceSub bounds are not integers"),
        "{errs:?}"
    );
}

#[test]
fn rejects_slice_sub_with_a_non_slice_result() {
    let errs = slice_sub_errors(slice_sub_fn(Ty::ByteSlice, Ty::I32, Ty::I32));
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].contains("SliceSub result must be a byte slice"),
        "{errs:?}"
    );
}

/// Positive control (review N): the same function with no fault verifies
/// clean, so the rejections above are not over-rejection.
#[test]
fn accepts_a_well_formed_slice_sub() {
    let f = slice_sub_fn(Ty::ByteSlice, Ty::I32, Ty::ByteSlice);
    let errs = verify_program(&program(f));
    assert!(errs.is_empty(), "{errs:?}");
}

// ----- sequence element fields in place (ADR 0219) -------------------------

/// `struct P { x: i32, name: str }`, for element field paths.
fn elem_structs() -> StructTable {
    let mut structs = StructTable::new();
    structs.insert(StructDef {
        name: "P".into(),
        fields: vec![
            FieldDef {
                name: "x".into(),
                ty: Ty::I32,
            },
            FieldDef {
                name: "name".into(),
                ty: Ty::Str,
            },
        ],
    });
    structs
}

/// `fn g(s0: [elem]) -> i32`: `v0 = 0`, then `instr` (which may use `v0` as
/// its index and defines or reads `v1`), then `return v2`.
fn elem_access_fn(elem: Ty, v1: Ty, instr: InstrKind, v1_const: bool) -> Function {
    let mut instrs = vec![ins(InstrKind::Const {
        dst: ValueId(0),
        val: ConstVal::Int(0),
    })];
    if v1_const {
        instrs.push(ins(InstrKind::Const {
            dst: ValueId(1),
            val: ConstVal::Int(5),
        }));
    }
    instrs.push(ins(instr));
    instrs.push(ins(InstrKind::Const {
        dst: ValueId(2),
        val: ConstVal::Int(0),
    }));
    Function {
        name: "g".into(),
        is_main: false,
        params: vec![SlotId(0)],
        ret: Ty::I32,
        slots: vec![slot(Ty::Seq(Box::new(elem)), true)],
        value_types: vec![Ty::I32, v1, Ty::I32],
        blocks: vec![BasicBlock {
            instrs,
            term: term(TermKind::Return(Some(ValueId(2)))),
        }],
        entry: BlockId(0),
    }
}

fn seq_get(fields: Vec<u32>) -> InstrKind {
    InstrKind::SeqGet {
        dst: ValueId(1),
        seq: Place::slot(SlotId(0)),
        index: ValueId(0),
        fields: cave_sema::tast::field_path(fields),
    }
}

fn verify_elem(f: Function) -> Vec<String> {
    verify_program(&program_with(elem_structs(), vec![f]))
        .into_iter()
        .map(|d| d.to_string())
        .collect()
}

#[test]
fn elem_field_read_baseline_is_valid() {
    let p = Ty::Struct("P".into());
    let errs = verify_elem(elem_access_fn(p, Ty::I32, seq_get(vec![0]), false));
    assert!(errs.is_empty(), "{errs:?}");
    let errs = verify_elem(elem_access_fn(
        Ty::Struct("P".into()),
        Ty::I32,
        InstrKind::SeqSet {
            seq: Place::slot(SlotId(0)),
            index: ValueId(0),
            fields: cave_sema::tast::field_path(vec![0]),
            value: ValueId(1),
        },
        true,
    ));
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn rejects_elem_field_index_out_of_range() {
    let p = Ty::Struct("P".into());
    let errs = verify_elem(elem_access_fn(p, Ty::I32, seq_get(vec![5]), false));
    assert!(
        errs.iter()
            .any(|e| e.contains("field index 5 out of range")),
        "{errs:?}"
    );
}

#[test]
fn rejects_elem_field_result_of_wrong_type() {
    let p = Ty::Struct("P".into());
    let errs = verify_elem(elem_access_fn(p, Ty::Bool, seq_get(vec![0]), false));
    assert!(errs.iter().any(|e| e.contains("SeqGet result")), "{errs:?}");
}

#[test]
fn rejects_an_owning_elem_field_in_place() {
    // `s[0].name` would copy a `str` out of the element: a double free.
    let p = Ty::Struct("P".into());
    let errs = verify_elem(elem_access_fn(p, Ty::Str, seq_get(vec![1]), false));
    assert!(errs.iter().any(|e| e.contains("not copyable")), "{errs:?}");
}

#[test]
fn rejects_elem_field_of_non_struct_element() {
    let errs = verify_elem(elem_access_fn(Ty::I32, Ty::I32, seq_get(vec![0]), false));
    assert!(
        errs.iter().any(|e| e.contains("field of non-struct")),
        "{errs:?}"
    );
}

#[test]
fn rejects_elem_field_store_of_wrong_type() {
    // `s[0].x = v1` with `v1: i64` into an `i32` field.
    let errs = verify_elem(elem_access_fn(
        Ty::Struct("P".into()),
        Ty::I64,
        InstrKind::SeqSet {
            seq: Place::slot(SlotId(0)),
            index: ValueId(0),
            fields: cave_sema::tast::field_path(vec![0]),
            value: ValueId(1),
        },
        true,
    ));
    assert!(errs.iter().any(|e| e.contains("SeqSet of")), "{errs:?}");
}
