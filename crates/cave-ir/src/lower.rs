//! Lowering from the typed AST (TAST) to the CFG IR.
//!
//! Notable cases:
//!
//! * **Short-circuit `&&`/`||`** become explicit branches through a bool result
//!   slot.
//! * **Places** (`a.b[i]`) lower to an IR [`Place`]: index expressions are
//!   evaluated once into values, and a [`InstrKind::BoundsCheck`] is emitted for
//!   each index projection before the access. When control flow intervenes,
//!   indices are saved and checked again on the rebuilt place; a compound
//!   assignment reuses that place for its load and store.
//! * **Aggregates** build with `MakeStruct`/`MakeArray`/`MakeArrayRepeat`.
//! * **Dead code** after a terminator goes into a fresh unreachable block.
//! * **Storage lifetimes**: each binding emits `StorageLive` at its declaration
//!   and `StorageDead` at the end of its lexical block on the fall-through path.

use crate::ir::*;
use cave_diagnostics::Span;
use cave_sema::tast::{self, TExpr, TExprKind, TModule, TPlace, TPlaceRoot, TProj, TStmt};
use cave_sema::ty::{EnumTable, Ty};
use std::collections::HashMap;

/// Lower a checked module to the CFG IR.
pub fn lower_module(module: &TModule) -> Program {
    Program {
        structs: module.structs.clone(),
        enums: module.enums.clone(),
        functions: module
            .functions
            .iter()
            .map(|f| lower_function(f, &module.enums))
            .collect(),
        // Foreign functions have no Cave body to lower (ADR 0024); they travel
        // to the backend as declarations only.
        externs: module.externs.clone(),
    }
}

// Values are local to a basic block. Look through nested expressions and
// place projections because either can lower a logical operator or `?`.
fn place_creates_blocks(place: &TPlace) -> bool {
    matches!(&place.root, TPlaceRoot::Deref(e) if expr_creates_blocks(e))
        || place
            .proj
            .iter()
            .any(|p| matches!(p, TProj::Index { index, .. } if expr_creates_blocks(index)))
}

fn expr_creates_blocks(e: &TExpr) -> bool {
    match &e.kind {
        TExprKind::Try { .. } => true,
        TExprKind::Binary { op, lhs, rhs } => {
            op.is_logical() || expr_creates_blocks(lhs) || expr_creates_blocks(rhs)
        }
        // `b as T` on a `bool` lowers to a branch (ADR 0236).
        TExprKind::Cast { expr } if expr.ty == Ty::Bool => true,
        TExprKind::Unary { expr, .. }
        | TExprKind::Cast { expr }
        | TExprKind::ArrayRepeat { value: expr, .. }
        | TExprKind::SliceLen { slice: expr }
        | TExprKind::FileAdopt(expr)
        | TExprKind::TempRef(expr)
        | TExprKind::WholeSlice(expr) => expr_creates_blocks(expr),
        TExprKind::Call { args, .. }
        | TExprKind::ArrayLit(args)
        | TExprKind::MakeEnum { fields: args, .. } => args.iter().any(expr_creates_blocks),
        TExprKind::StructLit { fields, .. } => fields.iter().any(|(_, e)| expr_creates_blocks(e)),
        TExprKind::Place(p)
        | TExprKind::Move(p)
        | TExprKind::Ref { place: p, .. }
        | TExprKind::SeqLen { seq: p }
        | TExprKind::SeqPop { seq: p, .. }
        | TExprKind::Utf8Valid { bytes: p }
        | TExprKind::ToStr { value: p }
        | TExprKind::ToBytes { value: p }
        | TExprKind::FileRelease(p) => place_creates_blocks(p),
        TExprKind::SeqGet { seq, index, .. } | TExprKind::SeqElemRef { seq, index, .. } => {
            place_creates_blocks(seq) || expr_creates_blocks(index)
        }
        TExprKind::SeqPush { seq, value } => {
            place_creates_blocks(seq) || expr_creates_blocks(value)
        }
        TExprKind::SeqSet {
            seq, index, value, ..
        } => place_creates_blocks(seq) || expr_creates_blocks(index) || expr_creates_blocks(value),
        TExprKind::SeqSwap { seq, a, b } => {
            place_creates_blocks(seq) || expr_creates_blocks(a) || expr_creates_blocks(b)
        }
        TExprKind::Slice { base, start, end } => {
            place_creates_blocks(base) || expr_creates_blocks(start) || expr_creates_blocks(end)
        }
        TExprKind::SliceGet { slice, index } => {
            expr_creates_blocks(slice) || expr_creates_blocks(index)
        }
        TExprKind::Int(_)
        | TExprKind::Float(_)
        | TExprKind::Bool(_)
        | TExprKind::SeqNew
        | TExprKind::StrLit(_) => false,
    }
}

fn lower_function(func: &tast::TFunction, enums: &EnumTable) -> Function {
    let mut b = FnBuilder::new(func.name.clone(), func.is_main, func.ret.clone(), enums);

    let entry = b.new_block();
    b.current = entry;
    let mut params = Vec::new();
    for p in &func.params {
        let slot = b.new_slot(p.ty.clone(), Some(p.name.clone()), true);
        b.binding_to_slot.insert(p.id, slot);
        params.push(slot);
        // Parameters are live and initialized on entry (managed by the caller /
        // ABI), so they receive no StorageLive/StorageDead markers.
    }

    b.lower_block(&func.body);

    if !b.terminated() {
        if func.ret == Ty::Unit {
            b.set_term(TermKind::Return(None), Span::point(0));
        } else {
            b.set_term(TermKind::Unreachable, Span::point(0));
        }
    }

    b.finish(params, entry)
}

struct BlockData {
    instrs: Vec<Instr>,
    term: Option<Terminator>,
}

struct FnBuilder<'a> {
    name: String,
    is_main: bool,
    ret: Ty,
    slots: Vec<SlotInfo>,
    value_types: Vec<Ty>,
    blocks: Vec<BlockData>,
    current: BlockId,
    binding_to_slot: HashMap<u32, SlotId>,
    /// Enum definitions, to decide whether an enum subject/operand is move-only
    /// (consumed) or copyable when lowering `match`/`?` (ADR 0022).
    enums: &'a EnumTable,
    /// The slots declared in each open scope, innermost last: a block's
    /// `let`s and a match arm's binders. A `break` or `continue` ends the
    /// storage of every scope opened inside its loop (ADR 0171).
    scopes: Vec<Vec<SlotId>>,
    /// Per enclosing `while`, innermost last: its header (for `continue`),
    /// its exit (for `break`), and how many scopes were open outside it.
    loops: Vec<(BlockId, BlockId, usize)>,
}

impl<'a> FnBuilder<'a> {
    fn new(name: String, is_main: bool, ret: Ty, enums: &'a EnumTable) -> FnBuilder<'a> {
        FnBuilder {
            name,
            is_main,
            ret,
            slots: Vec::new(),
            value_types: Vec::new(),
            blocks: Vec::new(),
            current: BlockId(0),
            binding_to_slot: HashMap::new(),
            enums,
            scopes: Vec::new(),
            loops: Vec::new(),
        }
    }

    fn new_block(&mut self) -> BlockId {
        let id = BlockId(self.blocks.len() as u32);
        self.blocks.push(BlockData {
            instrs: Vec::new(),
            term: None,
        });
        id
    }

    fn new_value(&mut self, ty: Ty) -> ValueId {
        let id = ValueId(self.value_types.len() as u32);
        self.value_types.push(ty);
        id
    }

    fn new_slot(&mut self, ty: Ty, name: Option<String>, is_param: bool) -> SlotId {
        let id = SlotId(self.slots.len() as u32);
        self.slots.push(SlotInfo {
            ty,
            name,
            is_param,
            placement: Placement::Unresolved,
        });
        id
    }

    fn terminated(&self) -> bool {
        self.blocks[self.current.0 as usize].term.is_some()
    }

    fn ensure_open(&mut self) {
        if self.terminated() {
            let fresh = self.new_block();
            self.current = fresh;
        }
    }

    fn push(&mut self, kind: InstrKind, span: Span) {
        self.ensure_open();
        self.blocks[self.current.0 as usize]
            .instrs
            .push(Instr { kind, span });
    }

    fn set_term(&mut self, kind: TermKind, span: Span) {
        self.ensure_open();
        self.blocks[self.current.0 as usize].term = Some(Terminator { kind, span });
    }

    fn finish(self, params: Vec<SlotId>, entry: BlockId) -> Function {
        let blocks = self
            .blocks
            .into_iter()
            .map(|b| BasicBlock {
                instrs: b.instrs,
                term: b.term.unwrap_or(Terminator {
                    kind: TermKind::Unreachable,
                    span: Span::point(0),
                }),
            })
            .collect();
        Function {
            name: self.name,
            is_main: self.is_main,
            params,
            ret: self.ret,
            slots: self.slots,
            value_types: self.value_types,
            blocks,
            entry,
        }
    }

    // ----- statements ----------------------------------------------------

    fn lower_block(&mut self, block: &tast::TBlock) {
        self.scopes.push(Vec::new());
        for stmt in &block.stmts {
            self.lower_stmt(stmt);
        }
        let declared = self.scopes.pop().expect("scope pushed above");
        if !self.terminated() {
            let close = block.close_span();
            for &slot in declared.iter().rev() {
                self.push(InstrKind::StorageDead(slot), close);
            }
        }
    }

    fn lower_stmt(&mut self, stmt: &TStmt) {
        match stmt {
            TStmt::Let {
                id,
                name,
                ty,
                init,
                span,
            } => {
                let slot = self.new_slot(ty.clone(), Some(name.clone()), false);
                self.binding_to_slot.insert(*id, slot);
                self.scopes
                    .last_mut()
                    .expect("a statement is lowered inside a block")
                    .push(slot);
                self.push(InstrKind::StorageLive(slot), *span);
                let v = self.lower_expr(init);
                self.push(
                    InstrKind::Store {
                        place: Place::slot(slot),
                        src: v,
                    },
                    *span,
                );
            }
            TStmt::Assign { .. } => self.lower_assign(stmt),
            TStmt::Return(Some(e)) => {
                let v = self.lower_expr(e);
                self.set_term(TermKind::Return(Some(v)), e.span);
            }
            TStmt::Return(None) => {
                self.set_term(TermKind::Return(None), Span::point(0));
            }
            TStmt::Break(span) | TStmt::Continue(span) => {
                let is_break = matches!(stmt, TStmt::Break(_));
                self.lower_loop_exit(is_break, *span);
            }
            TStmt::If {
                cond,
                then_block,
                else_block,
            } => self.lower_if(cond, then_block, else_block.as_ref()),
            TStmt::While { cond, body } => self.lower_while(cond, body),
            TStmt::Match {
                subject,
                enum_name: _,
                arms,
            } => self.lower_match(subject, arms),
            TStmt::Expr(e) => {
                self.lower_expr_discard(e);
            }
            TStmt::Block(b) => self.lower_block(b),
        }
    }

    /// Out of line so that `lower_stmt`, on the recursion path of every nested
    /// block, keeps a small frame in unoptimized builds.
    #[inline(never)]
    fn lower_assign(&mut self, stmt: &TStmt) {
        let TStmt::Assign {
            place,
            op,
            value,
            span,
        } = stmt
        else {
            unreachable!("lower_assign called on another statement")
        };
        let mut scratch = Vec::new();
        let (irplace, values) = self.lower_place_operands(place, &[value], &mut scratch);
        let v = values[0];
        match op {
            None => {
                self.push(
                    InstrKind::Store {
                        place: irplace,
                        src: v,
                    },
                    *span,
                );
            }
            Some(binop) => {
                let cur = self.new_value(place.ty.clone());
                self.push(
                    InstrKind::Load {
                        dst: cur,
                        place: irplace.clone(),
                    },
                    *span,
                );
                let res = self.new_value(place.ty.clone());
                self.push(
                    InstrKind::Binary {
                        dst: res,
                        op: *binop,
                        lhs: cur,
                        rhs: v,
                    },
                    *span,
                );
                self.push(
                    InstrKind::Store {
                        place: irplace,
                        src: res,
                    },
                    *span,
                );
            }
        }
        self.end_call_scratch(scratch, *span);
    }

    fn lower_match(&mut self, subject: &TExpr, arms: &[tast::TMatchArm]) {
        // Route the subject through a slot: values are block-local, but the tag
        // test and each arm's field extraction live in different blocks.
        let subj_val = self.lower_expr(subject);
        let subj_slot = self.new_slot(subject.ty.clone(), None, false);
        self.push(InstrKind::StorageLive(subj_slot), subject.span);
        self.push(
            InstrKind::Store {
                place: Place::slot(subj_slot),
                src: subj_val,
            },
            subject.span,
        );
        // Compute the tag once into a slot.
        let s0 = self.new_value(subject.ty.clone());
        self.push(
            InstrKind::Load {
                dst: s0,
                place: Place::slot(subj_slot),
            },
            subject.span,
        );
        let tag_val = self.new_value(Ty::I32);
        self.push(
            InstrKind::EnumTag {
                dst: tag_val,
                src: s0,
            },
            subject.span,
        );
        let tag_slot = self.new_slot(Ty::I32, None, false);
        self.push(InstrKind::StorageLive(tag_slot), subject.span);
        self.push(
            InstrKind::Store {
                place: Place::slot(tag_slot),
                src: tag_val,
            },
            subject.span,
        );

        let join = self.new_block();
        let bodies: Vec<BlockId> = arms.iter().map(|_| self.new_block()).collect();
        // The temporaries are in scope for the arms, so a `break`,
        // `continue` or `return` in an arm ends them too (ADR 0187).
        self.scopes.push(vec![subj_slot, tag_slot]);

        // Chain of tag tests; exhaustiveness guarantees one matches, so the
        // final fall-through is Unreachable.
        let tests = arms.iter().enumerate().flat_map(|(k, arm)| {
            // ADR 0172: `_` is the last arm, reached when no tag test
            // matched. ADR 0232: `A | B` tests each of its variants.
            let variants = if arm.wildcard { &[][..] } else { &arm.also[..] };
            (!arm.wildcard)
                .then_some((k, arm.variant))
                .into_iter()
                .chain(variants.iter().map(move |&v| (k, v)))
        });
        for (k, variant) in tests.collect::<Vec<_>>() {
            let t = self.new_value(Ty::I32);
            self.push(
                InstrKind::Load {
                    dst: t,
                    place: Place::slot(tag_slot),
                },
                subject.span,
            );
            let kv = self.new_value(Ty::I32);
            self.push(
                InstrKind::Const {
                    dst: kv,
                    val: ConstVal::Int(variant as i128),
                },
                subject.span,
            );
            let eq = self.new_value(Ty::Bool);
            self.push(
                InstrKind::Binary {
                    dst: eq,
                    op: tast::BinaryOp::Eq,
                    lhs: t,
                    rhs: kv,
                },
                subject.span,
            );
            let next = self.new_block();
            self.set_term(
                TermKind::Branch {
                    cond: eq,
                    then_blk: bodies[k],
                    else_blk: next,
                },
                subject.span,
            );
            self.current = next;
        }
        match arms.iter().position(|a| a.wildcard) {
            Some(k) => self.set_term(TermKind::Jump(bodies[k]), subject.span),
            None => self.set_term(TermKind::Unreachable, subject.span),
        }

        // A move-only enum subject is *consumed* by the match (ADR 0022): each
        // arm moves the whole enum out of `subj_slot` into a value, so drop
        // elaboration no longer drops `subj_slot` (its active payload is
        // transferred to the binders). A copyable enum is loaded (copied).
        let move_only = self.enums.is_move_only(&subject.ty);
        for (k, arm) in arms.iter().enumerate() {
            self.current = bodies[k];
            if arm.wildcard || arm.binds_nothing {
                // ADR 0172: `_` binds nothing, nor does an arm with
                // alternatives (ADR 0232). A move-only subject is consumed
                // here too, by dropping it (its active payload) on entry, so
                // every arm leaves `subj_slot` unowned, as drop elaboration
                // requires at the join. A copyable one needs nothing.
                if move_only {
                    self.push(
                        InstrKind::Drop {
                            place: Place::slot(subj_slot),
                        },
                        subject.span,
                    );
                }
                self.lower_block(&arm.body);
                if !self.terminated() {
                    self.set_term(TermKind::Jump(join), Span::point(0));
                }
                continue;
            }
            let consumed = self.new_value(subject.ty.clone());
            let kind = if move_only {
                InstrKind::Move {
                    dst: consumed,
                    place: Place::slot(subj_slot),
                }
            } else {
                InstrKind::Load {
                    dst: consumed,
                    place: Place::slot(subj_slot),
                }
            };
            self.push(kind, subject.span);
            let mut binder_slots: Vec<SlotId> = Vec::with_capacity(arm.binders.len());
            for (j, (binder_id, bty)) in arm.binders.iter().enumerate() {
                // A `_` binder keeps no name, like other unnamed slots.
                let name = arm
                    .binder_names
                    .get(j)
                    .filter(|n| n.as_str() != "_")
                    .cloned();
                let slot = self.new_slot(bty.clone(), name, false);
                self.binding_to_slot.insert(*binder_id, slot);
                binder_slots.push(slot);
                self.push(InstrKind::StorageLive(slot), subject.span);
                let fv = self.new_value(bty.clone());
                self.push(
                    InstrKind::EnumField {
                        dst: fv,
                        src: consumed,
                        variant: arm.variant,
                        field: j as u32,
                    },
                    subject.span,
                );
                self.push(
                    InstrKind::Store {
                        place: Place::slot(slot),
                        src: fv,
                    },
                    subject.span,
                );
            }
            self.scopes.push(binder_slots.clone());
            self.lower_block(&arm.body);
            self.scopes.pop();
            // A binder's scope is its arm: end its storage on the fall-through
            // path so an owning (unmoved) binder is dropped here, not leaked to
            // the join where ownership would differ between arms (ADR 0022).
            if !self.terminated() {
                let close = arm.body.close_span();
                for &slot in binder_slots.iter().rev() {
                    self.push(InstrKind::StorageDead(slot), close);
                }
                self.set_term(TermKind::Jump(join), Span::point(0));
            }
        }
        self.scopes.pop();
        self.current = join;
        // The subject and tag temporaries end with the match (ADR 0187: a
        // subject holding a borrow must not keep it past the match). Every
        // arm has consumed a move-only subject, so nothing is dropped.
        self.push(InstrKind::StorageDead(tag_slot), subject.span);
        self.push(InstrKind::StorageDead(subj_slot), subject.span);
    }

    fn lower_if(
        &mut self,
        cond: &TExpr,
        then_block: &tast::TBlock,
        else_block: Option<&tast::TBlock>,
    ) {
        let c = self.lower_expr(cond);
        let then_bb = self.new_block();
        let join = self.new_block();
        let else_bb = if else_block.is_some() {
            self.new_block()
        } else {
            join
        };
        self.set_term(
            TermKind::Branch {
                cond: c,
                then_blk: then_bb,
                else_blk: else_bb,
            },
            cond.span,
        );

        self.current = then_bb;
        self.lower_block(then_block);
        if !self.terminated() {
            self.set_term(TermKind::Jump(join), Span::point(0));
        }

        if let Some(eb) = else_block {
            self.current = else_bb;
            self.lower_block(eb);
            if !self.terminated() {
                self.set_term(TermKind::Jump(join), Span::point(0));
            }
        }

        self.current = join;
    }

    fn lower_while(&mut self, cond: &TExpr, body: &tast::TBlock) {
        let header = self.new_block();
        let body_bb = self.new_block();
        let exit = self.new_block();

        self.set_term(TermKind::Jump(header), Span::point(0));

        self.current = header;
        let c = self.lower_expr(cond);
        self.set_term(
            TermKind::Branch {
                cond: c,
                then_blk: body_bb,
                else_blk: exit,
            },
            cond.span,
        );

        self.current = body_bb;
        self.loops.push((header, exit, self.scopes.len()));
        self.lower_block(body);
        self.loops.pop();
        if !self.terminated() {
            self.set_term(TermKind::Jump(header), Span::point(0));
        }

        self.current = exit;
    }

    /// `break` / `continue` (ADR 0171): end the storage of every slot declared
    /// inside the innermost loop, innermost scope first and each in reverse
    /// declaration order, exactly as falling off the end of those scopes
    /// would, so drop elaboration drops what they own; then jump to the
    /// loop's exit or header. Statements after it are unreachable.
    #[inline(never)]
    fn lower_loop_exit(&mut self, is_break: bool, span: Span) {
        let &(header, exit, depth) = self
            .loops
            .last()
            .expect("sema rejects `break`/`continue` outside a loop");
        let dead: Vec<SlotId> = self.scopes[depth..]
            .iter()
            .rev()
            .flat_map(|scope| scope.iter().rev().copied())
            .collect();
        for slot in dead {
            self.push(InstrKind::StorageDead(slot), span);
        }
        let target = if is_break { exit } else { header };
        self.set_term(TermKind::Jump(target), span);
    }

    // ----- places --------------------------------------------------------

    /// Lower a typed place to an IR place, evaluating index expressions once
    /// and emitting a bounds check for each index projection.
    fn lower_place_raw(&mut self, place: &TPlace) -> Place {
        let root = match &place.root {
            TPlaceRoot::Local(id) => PlaceRoot::Slot(self.binding_to_slot[id]),
            TPlaceRoot::Deref(reference) => {
                let v = self.lower_expr(reference);
                PlaceRoot::Deref(v)
            }
        };
        let mut proj = Vec::with_capacity(place.proj.len());
        for p in &place.proj {
            match p {
                TProj::Field(i) => proj.push(Proj::Field(*i)),
                TProj::Index { index, len } => {
                    let idx = self.lower_expr(index);
                    self.push(
                        InstrKind::BoundsCheck {
                            index: idx,
                            len: *len,
                        },
                        index.span,
                    );
                    proj.push(Proj::Index {
                        index: idx,
                        len: *len,
                    });
                }
            }
        }
        Place { root, proj }
    }

    // Save scalar indices and earlier operands across control-flow boundaries.
    // Rebuild the place only after the last operand so borrows keep their carrier.
    fn lower_place_operands(
        &mut self,
        place: &TPlace,
        operands: &[&TExpr],
        scratch: &mut Vec<SlotId>,
    ) -> (Place, Vec<ValueId>) {
        if !place_creates_blocks(place) && !operands.iter().any(|e| expr_creates_blocks(e)) {
            let p = self.lower_place_raw(place);
            let values = operands.iter().map(|e| self.lower_expr(e)).collect();
            return (p, values);
        }
        let mut indices = Vec::new();
        for projection in &place.proj {
            if let TProj::Index { index, len } = projection {
                let value = self.lower_expr(index);
                let slot = if matches!(index.kind, TExprKind::Int(_)) {
                    None
                } else {
                    let slot = self.new_slot(index.ty.clone(), None, false);
                    self.push(InstrKind::StorageLive(slot), index.span);
                    self.push(
                        InstrKind::Store {
                            place: Place::slot(slot),
                            src: value,
                        },
                        index.span,
                    );
                    scratch.push(slot);
                    Some(slot)
                };
                self.push(
                    InstrKind::BoundsCheck {
                        index: value,
                        len: *len,
                    },
                    index.span,
                );
                indices.push((index.as_ref(), slot));
            }
        }
        let mut saved = Vec::new();
        for operand in operands.iter().take(operands.len().saturating_sub(1)) {
            let value = self.lower_expr(operand);
            let slot = if matches!(operand.kind, TExprKind::Int(_)) {
                None
            } else {
                debug_assert!(operand.ty.is_scalar());
                let slot = self.new_slot(operand.ty.clone(), None, false);
                self.push(InstrKind::StorageLive(slot), operand.span);
                self.push(
                    InstrKind::Store {
                        place: Place::slot(slot),
                        src: value,
                    },
                    operand.span,
                );
                scratch.push(slot);
                Some(slot)
            };
            saved.push((*operand, slot));
        }
        let last = operands.last().map(|e| self.lower_expr(e));
        let root = match &place.root {
            TPlaceRoot::Local(id) => PlaceRoot::Slot(self.binding_to_slot[id]),
            TPlaceRoot::Deref(reference) => PlaceRoot::Deref(self.lower_expr(reference)),
        };
        let mut proj = Vec::with_capacity(place.proj.len());
        let mut indices = indices.into_iter();
        for projection in &place.proj {
            match projection {
                TProj::Field(i) => proj.push(Proj::Field(*i)),
                TProj::Index { len, .. } => {
                    let (index, slot) = indices.next().unwrap();
                    let value = match slot {
                        Some(slot) => self.consume_slot(slot, &index.ty, false, index.span),
                        None => self.lower_expr(index),
                    };
                    self.push(
                        InstrKind::BoundsCheck {
                            index: value,
                            len: *len,
                        },
                        index.span,
                    );
                    proj.push(Proj::Index {
                        index: value,
                        len: *len,
                    });
                }
            }
        }
        let mut values: Vec<_> = saved
            .into_iter()
            .map(|(operand, slot)| match slot {
                Some(slot) => self.consume_slot(slot, &operand.ty, false, operand.span),
                None => self.lower_expr(operand),
            })
            .collect();
        values.extend(last);
        (Place { root, proj }, values)
    }

    /// Lower a borrow `&place` / `&mut place` into a `Borrow` instruction,
    /// returning the reference value.
    fn lower_borrow(&mut self, mutable: bool, place: &TPlace, span: Span, ty: &Ty) -> ValueId {
        let mut scratch = Vec::new();
        let (irplace, _) = self.lower_place_operands(place, &[], &mut scratch);
        let dst = self.new_value(ty.clone());
        let kind = if mutable {
            BorrowKind::Mut
        } else {
            BorrowKind::Shared
        };
        self.push(
            InstrKind::Borrow {
                dst,
                kind,
                place: irplace,
            },
            span,
        );
        self.end_call_scratch(scratch, span);
        dst
    }

    /// Lower `&seq[index]` / `&mut seq[index]` into a `SeqElemRef`, returning the
    /// element reference value (ADR 0039).
    fn lower_seq_elem_ref(
        &mut self,
        seq: &TPlace,
        index: &TExpr,
        mutable: bool,
        span: Span,
        ty: &Ty,
    ) -> ValueId {
        let mut scratch = Vec::new();
        let (place, values) = self.lower_place_operands(seq, &[index], &mut scratch);
        let i = values[0];
        let dst = self.new_value(ty.clone());
        let kind = if mutable {
            BorrowKind::Mut
        } else {
            BorrowKind::Shared
        };
        self.push(
            InstrKind::SeqElemRef {
                dst,
                kind,
                seq: place,
                index: i,
            },
            span,
        );
        self.end_call_scratch(scratch, span);
        dst
    }

    /// Lower a call argument. A borrow argument is materialized into a
    /// synthetic reference slot scoped to the call, so every loan has a carrier
    /// slot and its region equals that slot's storage lifetime (ADR 0007).
    fn lower_call_arg(&mut self, arg: &TExpr, scratch: &mut Vec<SlotId>) -> ValueId {
        match self.lower_call_arg_carrier(arg, scratch) {
            Some(slot) => {
                let v = self.new_value(arg.ty.clone());
                self.push(
                    InstrKind::Load {
                        dst: v,
                        place: Place::slot(slot),
                    },
                    arg.span,
                );
                v
            }
            None => self.lower_expr(arg),
        }
    }

    /// For a borrow-shaped call argument (`&place`, `&mut place`, a byte slice,
    /// a sequence-element reference), materialize it into its synthetic carrier
    /// slot scoped to the call and return that slot WITHOUT loading it, so the
    /// caller can load it later (after later arguments that create blocks)
    /// without copying an exclusive reference into a second slot. Any other
    /// argument returns `None` and emits nothing.
    fn lower_call_arg_carrier(&mut self, arg: &TExpr, scratch: &mut Vec<SlotId>) -> Option<SlotId> {
        match &arg.kind {
            TExprKind::Ref { mutable, place } => {
                let slot = self.new_slot(arg.ty.clone(), None, false);
                self.push(InstrKind::StorageLive(slot), arg.span);
                let r = self.lower_borrow(*mutable, place, arg.span, &arg.ty);
                self.push(
                    InstrKind::Store {
                        place: Place::slot(slot),
                        src: r,
                    },
                    arg.span,
                );
                scratch.push(slot);
                Some(slot)
            }
            // The owner is recorded before its carrier so that the borrow
            // ends first. Drop elaboration also sees the owner on early returns.
            TExprKind::TempRef(value) => {
                let tmp = self.new_slot(value.ty.clone(), None, false);
                self.push(InstrKind::StorageLive(tmp), arg.span);
                let v = self.lower_expr(value);
                self.push(
                    InstrKind::Store {
                        place: Place::slot(tmp),
                        src: v,
                    },
                    arg.span,
                );
                scratch.push(tmp);
                let slot = self.new_slot(arg.ty.clone(), None, false);
                self.push(InstrKind::StorageLive(slot), arg.span);
                let r = self.new_value(arg.ty.clone());
                self.push(
                    InstrKind::Borrow {
                        dst: r,
                        kind: BorrowKind::Shared,
                        place: Place::slot(tmp),
                    },
                    arg.span,
                );
                self.push(
                    InstrKind::Store {
                        place: Place::slot(slot),
                        src: r,
                    },
                    arg.span,
                );
                scratch.push(slot);
                Some(slot)
            }
            // ADR 0191: the slice of a whole buffer, from a reference to it.
            // The reference is materialized (or read from its binding), and
            // `seq[0:len(seq)]` is taken through it into a carrier slot.
            TExprKind::WholeSlice(r) => {
                let rv = match self.lower_call_arg_carrier(r, scratch) {
                    Some(rs) => {
                        let v = self.new_value(r.ty.clone());
                        self.push(
                            InstrKind::Load {
                                dst: v,
                                place: Place::slot(rs),
                            },
                            arg.span,
                        );
                        v
                    }
                    None => self.lower_expr(r),
                };
                let seq = Place {
                    root: PlaceRoot::Deref(rv),
                    proj: Vec::new(),
                };
                let zero = self.new_value(Ty::I32);
                self.push(
                    InstrKind::Const {
                        dst: zero,
                        val: ConstVal::Int(0),
                    },
                    arg.span,
                );
                let n = self.new_value(Ty::I32);
                self.push(
                    InstrKind::SeqLen {
                        dst: n,
                        seq: seq.clone(),
                    },
                    arg.span,
                );
                let sv = self.new_value(Ty::ByteSlice);
                self.push(
                    InstrKind::SliceNew {
                        dst: sv,
                        seq,
                        start: zero,
                        end: n,
                    },
                    arg.span,
                );
                let slot = self.new_slot(Ty::ByteSlice, None, false);
                self.push(InstrKind::StorageLive(slot), arg.span);
                self.push(
                    InstrKind::Store {
                        place: Place::slot(slot),
                        src: sv,
                    },
                    arg.span,
                );
                scratch.push(slot);
                Some(slot)
            }
            // A byte-slice argument (ADR 0037) borrows its source buffer; like a
            // reference argument it is materialized into a synthetic slot scoped
            // to the call, so its shared loan ends exactly at the call.
            TExprKind::Slice { .. } => {
                let slot = self.new_slot(arg.ty.clone(), None, false);
                self.push(InstrKind::StorageLive(slot), arg.span);
                let s = self.lower_expr(arg);
                self.push(
                    InstrKind::Store {
                        place: Place::slot(slot),
                        src: s,
                    },
                    arg.span,
                );
                scratch.push(slot);
                Some(slot)
            }
            // A sequence-element reference argument (ADR 0039) borrows the whole
            // sequence; like a reference argument it is materialized into a
            // synthetic slot scoped to the call.
            TExprKind::SeqElemRef { .. } => {
                let slot = self.new_slot(arg.ty.clone(), None, false);
                self.push(InstrKind::StorageLive(slot), arg.span);
                let r = self.lower_expr(arg);
                self.push(
                    InstrKind::Store {
                        place: Place::slot(slot),
                        src: r,
                    },
                    arg.span,
                );
                scratch.push(slot);
                Some(slot)
            }
            _ => None,
        }
    }

    /// Close the storage of synthetic argument-reference slots after a call, so
    /// their loans end exactly at the call.
    fn end_call_scratch(&mut self, scratch: Vec<SlotId>, span: Span) {
        for slot in scratch.into_iter().rev() {
            self.push(InstrKind::StorageDead(slot), span);
        }
    }

    /// Lower operands left to right, each exactly once. When a later operand
    /// creates blocks (`&&`, `||`, `?`, ...), an earlier operand's value cannot
    /// cross into the later block, so it is kept in a slot and read back after
    /// all operands are evaluated: a `Move` for a move-only type, else a `Load`.
    /// A borrow-shaped call argument already has a carrier slot scoped to the
    /// call; its load is deferred instead, so an exclusive reference is never
    /// held by two slots. Without a later block-creating operand, lowering is
    /// unchanged.
    fn lower_operands(
        &mut self,
        operands: &[&TExpr],
        call: bool,
        scratch: &mut Vec<SlotId>,
    ) -> Vec<ValueId> {
        let mut later_blocks = false;
        let mut save = vec![false; operands.len()];
        for (i, operand) in operands.iter().enumerate().rev() {
            save[i] = later_blocks;
            later_blocks |= expr_creates_blocks(operand);
        }
        let mut values = Vec::with_capacity(operands.len());
        for (operand, save) in operands.iter().zip(save) {
            if save && call {
                if let Some(carrier) = self.lower_call_arg_carrier(operand, scratch) {
                    values.push((None, Some((carrier, false)), *operand));
                    continue;
                }
            }
            let value = if call {
                self.lower_call_arg(operand, scratch)
            } else {
                self.lower_expr(operand)
            };
            let slot = if save {
                let slot = self.new_slot(operand.ty.clone(), None, false);
                self.push(InstrKind::StorageLive(slot), operand.span);
                self.push(
                    InstrKind::Store {
                        place: Place::slot(slot),
                        src: value,
                    },
                    operand.span,
                );
                scratch.push(slot);
                Some((slot, self.enums.is_move_only(&operand.ty)))
            } else {
                None
            };
            values.push((Some(value), slot, *operand));
        }
        values
            .into_iter()
            .map(|(value, slot, operand)| match slot {
                Some((slot, move_only)) => {
                    self.consume_slot(slot, &operand.ty, move_only, operand.span)
                }
                None => value.expect("an unsaved operand has a value"),
            })
            .collect()
    }

    // ----- expressions ---------------------------------------------------

    /// Lower an expression statement, discarding any produced value. The
    /// unit-typed sequence mutations (`push`, element write) are effects.
    fn lower_expr_discard(&mut self, e: &TExpr) {
        match &e.kind {
            TExprKind::Call { target, args } if e.ty == Ty::Unit => {
                let mut scratch = Vec::new();
                let arg_vals =
                    self.lower_operands(&args.iter().collect::<Vec<_>>(), true, &mut scratch);
                self.push(
                    InstrKind::Call {
                        dst: None,
                        target: target.clone(),
                        args: arg_vals,
                    },
                    e.span,
                );
                self.end_call_scratch(scratch, e.span);
            }
            TExprKind::SeqPush { seq, value } => {
                let mut scratch = Vec::new();
                let (place, values) = self.lower_place_operands(seq, &[value], &mut scratch);
                let v = values[0];
                // Growth may relocate the backing (ADR 0013).
                self.push(
                    InstrKind::MayInvalidate {
                        place: place.clone(),
                    },
                    e.span,
                );
                self.push(
                    InstrKind::SeqPush {
                        seq: place,
                        value: v,
                    },
                    e.span,
                );
                self.end_call_scratch(scratch, e.span);
            }
            TExprKind::SeqSet {
                seq,
                index,
                fields,
                value,
            } => {
                // Evaluation order (ADR 0042, ADR 0219): the index, then the
                // value; the instruction then checks bounds and stores.
                let mut scratch = Vec::new();
                let (place, values) = self.lower_place_operands(seq, &[index, value], &mut scratch);
                let (i, v) = (values[0], values[1]);
                self.push(
                    InstrKind::SeqSet {
                        seq: place,
                        index: i,
                        fields: fields.clone(),
                        value: v,
                    },
                    e.span,
                );
                self.end_call_scratch(scratch, e.span);
            }
            TExprKind::SeqSwap { seq, a, b } => {
                let mut scratch = Vec::new();
                let (place, values) = self.lower_place_operands(seq, &[a, b], &mut scratch);
                self.push(
                    InstrKind::SeqSwap {
                        seq: place,
                        a: values[0],
                        b: values[1],
                    },
                    e.span,
                );
                self.end_call_scratch(scratch, e.span);
            }
            _ => {
                let _ = self.lower_expr(e);
            }
        }
    }

    /// Lower an expression, returning its value. Must not be called on a
    /// unit-typed expression (those are handled by `lower_expr_discard`).
    // Each compound arm is lowered out of line (`#[inline(never)]`): this
    // function recurses once per level of nesting, and in unoptimized builds
    // every arm's locals occupy its frame. Keeping the frame small keeps the
    // nesting depth checkable on a given stack.
    fn lower_expr(&mut self, e: &TExpr) -> ValueId {
        match &e.kind {
            TExprKind::Int(v) => {
                let dst = self.new_value(e.ty.clone());
                self.push(
                    InstrKind::Const {
                        dst,
                        val: ConstVal::Int(*v),
                    },
                    e.span,
                );
                dst
            }
            TExprKind::Float(bits) => {
                let dst = self.new_value(e.ty.clone());
                self.push(
                    InstrKind::Const {
                        dst,
                        val: ConstVal::Float(*bits),
                    },
                    e.span,
                );
                dst
            }
            TExprKind::Bool(b) => {
                let dst = self.new_value(e.ty.clone());
                self.push(
                    InstrKind::Const {
                        dst,
                        val: ConstVal::Bool(*b),
                    },
                    e.span,
                );
                dst
            }
            TExprKind::Place(..) => self.lower_place_expr(e),
            TExprKind::Unary { op, expr } => {
                let src = self.lower_expr(expr);
                let dst = self.new_value(e.ty.clone());
                self.push(InstrKind::Unary { dst, op: *op, src }, e.span);
                dst
            }
            TExprKind::Binary { op, lhs, rhs } if op.is_logical() => {
                self.lower_logical(*op, lhs, rhs, e.span)
            }
            TExprKind::Binary { .. } => self.lower_binary_expr(e),
            TExprKind::Call { .. } => self.lower_call_expr(e),
            TExprKind::TempRef(_) | TExprKind::WholeSlice(_) => {
                unreachable!("only a call argument")
            }
            TExprKind::Ref { mutable, place } => {
                // A borrow in `let`-initializer position; call-argument borrows
                // are handled by `lower_call_arg`.
                self.lower_borrow(*mutable, place, e.span, &e.ty)
            }
            TExprKind::SeqElemRef {
                seq,
                index,
                mutable,
            } => self.lower_seq_elem_ref(seq, index, *mutable, e.span, &e.ty),
            TExprKind::Cast { .. } => self.lower_cast_expr(e),
            TExprKind::StructLit { .. } => self.lower_struct_lit_expr(e),
            TExprKind::ArrayLit(..) => self.lower_array_lit_expr(e),
            TExprKind::ArrayRepeat { .. } => self.lower_array_repeat_expr(e),
            TExprKind::Move(..) => self.lower_move_expr(e),
            TExprKind::SeqNew => self.lower_seq_new_expr(e),
            TExprKind::SeqLen { .. } => self.lower_seq_len_expr(e),
            TExprKind::SeqGet { .. } => self.lower_seq_get_expr(e),
            TExprKind::SeqPop { .. } => self.lower_seq_pop_expr(e),
            TExprKind::Slice { .. } => self.lower_slice_expr(e),
            TExprKind::SliceLen { .. } => self.lower_slice_len_expr(e),
            TExprKind::SliceGet { .. } => self.lower_slice_get_expr(e),
            TExprKind::SeqPush { .. } | TExprKind::SeqSet { .. } | TExprKind::SeqSwap { .. } => {
                unreachable!("unit sequence mutations are lowered via lower_expr_discard")
            }
            TExprKind::StrLit(..) => self.lower_str_lit_expr(e),
            TExprKind::Utf8Valid { .. } => self.lower_utf8_valid_expr(e),
            TExprKind::ToStr { .. } => self.lower_to_str_expr(e),
            TExprKind::ToBytes { .. } => self.lower_to_bytes_expr(e),
            TExprKind::FileAdopt(..) => self.lower_file_adopt_expr(e),
            TExprKind::FileRelease(..) => self.lower_file_release_expr(e),
            TExprKind::MakeEnum { .. } => self.lower_make_enum_expr(e),
            TExprKind::Try {
                operand,
                ok_variant,
                early_variant,
                ret_enum,
                ret_early_variant,
                early_payload,
            } => self.lower_try(
                e,
                operand,
                *ok_variant,
                *early_variant,
                ret_enum,
                *ret_early_variant,
                early_payload.as_ref(),
            ),
        }
    }

    #[inline(never)]
    fn lower_place_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::Place(p) = &e.kind else {
            unreachable!("lower_place_expr called on another expression")
        };
        let mut scratch = Vec::new();
        let (place, _) = self.lower_place_operands(p, &[], &mut scratch);
        let dst = self.new_value(e.ty.clone());
        self.push(InstrKind::Load { dst, place }, e.span);
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_binary_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::Binary { op, lhs, rhs } = &e.kind else {
            unreachable!("lower_binary_expr called on another expression")
        };
        let mut scratch = Vec::new();
        let values = self.lower_operands(&[lhs, rhs], false, &mut scratch);
        let (l, r) = (values[0], values[1]);
        let dst = self.new_value(e.ty.clone());
        self.push(
            InstrKind::Binary {
                dst,
                op: *op,
                lhs: l,
                rhs: r,
            },
            e.span,
        );
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_call_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::Call { target, args } = &e.kind else {
            unreachable!("lower_call_expr called on another expression")
        };
        let mut scratch = Vec::new();
        let arg_vals = self.lower_operands(&args.iter().collect::<Vec<_>>(), true, &mut scratch);
        let dst = self.new_value(e.ty.clone());
        self.push(
            InstrKind::Call {
                dst: Some(dst),
                target: target.clone(),
                args: arg_vals,
            },
            e.span,
        );
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_cast_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::Cast { expr } = &e.kind else {
            unreachable!("lower_cast_expr called on another expression")
        };
        let from = expr.ty.clone();
        let src = self.lower_expr(expr);
        if from == Ty::Bool {
            return self.lower_bool_to_int(src, &e.ty, e.span);
        }
        let dst = self.new_value(e.ty.clone());
        self.push(
            InstrKind::Cast {
                dst,
                src,
                from,
                to: e.ty.clone(),
            },
            e.span,
        );
        dst
    }
    #[inline(never)]
    fn lower_struct_lit_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::StructLit { name, fields } = &e.kind else {
            unreachable!("lower_struct_lit_expr called on another expression")
        };
        // Slots keep earlier results live across control-flow-producing
        // initializers and give drop elaboration ownership on early return.
        let mut slots = Vec::with_capacity(fields.len());
        for (index, field) in fields {
            let value = self.lower_expr(field);
            let slot = self.new_slot(field.ty.clone(), None, false);
            self.push(InstrKind::StorageLive(slot), field.span);
            self.push(
                InstrKind::Store {
                    place: Place::slot(slot),
                    src: value,
                },
                field.span,
            );
            slots.push((*index, slot, field));
        }
        slots.sort_by_key(|(index, _, _)| *index);
        let field_vals: Vec<ValueId> = slots
            .iter()
            .map(|(_, slot, field)| {
                self.consume_slot(
                    *slot,
                    &field.ty,
                    self.enums.is_move_only(&field.ty),
                    field.span,
                )
            })
            .collect();
        let dst = self.new_value(e.ty.clone());
        self.push(
            InstrKind::MakeStruct {
                dst,
                struct_name: name.clone(),
                fields: field_vals,
            },
            e.span,
        );
        for (_, slot, field) in slots.into_iter().rev() {
            self.push(InstrKind::StorageDead(slot), field.span);
        }
        dst
    }
    #[inline(never)]
    fn lower_array_lit_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::ArrayLit(elems) = &e.kind else {
            unreachable!("lower_array_lit_expr called on another expression")
        };
        let mut scratch = Vec::new();
        let elem_vals = self.lower_operands(&elems.iter().collect::<Vec<_>>(), false, &mut scratch);
        let dst = self.new_value(e.ty.clone());
        self.push(
            InstrKind::MakeArray {
                dst,
                elems: elem_vals,
            },
            e.span,
        );
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_array_repeat_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::ArrayRepeat { value, len } = &e.kind else {
            unreachable!("lower_array_repeat_expr called on another expression")
        };
        let elem = self.lower_expr(value);
        let dst = self.new_value(e.ty.clone());
        self.push(
            InstrKind::MakeArrayRepeat {
                dst,
                elem,
                len: *len,
            },
            e.span,
        );
        dst
    }
    #[inline(never)]
    fn lower_move_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::Move(p) = &e.kind else {
            unreachable!("lower_move_expr called on another expression")
        };
        let mut scratch = Vec::new();
        let (place, _) = self.lower_place_operands(p, &[], &mut scratch);
        let dst = self.new_value(e.ty.clone());
        self.push(InstrKind::Move { dst, place }, e.span);
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_seq_new_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::SeqNew = &e.kind else {
            unreachable!("lower_seq_new_expr called on another expression")
        };
        let dst = self.new_value(e.ty.clone());
        self.push(InstrKind::SeqNew { dst }, e.span);
        dst
    }
    #[inline(never)]
    fn lower_seq_len_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::SeqLen { seq } = &e.kind else {
            unreachable!("lower_seq_len_expr called on another expression")
        };
        let mut scratch = Vec::new();
        let (place, _) = self.lower_place_operands(seq, &[], &mut scratch);
        let dst = self.new_value(e.ty.clone());
        self.push(InstrKind::SeqLen { dst, seq: place }, e.span);
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_seq_get_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::SeqGet { seq, index, fields } = &e.kind else {
            unreachable!("lower_seq_get_expr called on another expression")
        };
        let mut scratch = Vec::new();
        let (place, values) = self.lower_place_operands(seq, &[index], &mut scratch);
        let i = values[0];
        let dst = self.new_value(e.ty.clone());
        self.push(
            InstrKind::SeqGet {
                dst,
                seq: place,
                index: i,
                fields: fields.clone(),
            },
            e.span,
        );
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_seq_pop_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::SeqPop {
            seq,
            some_variant,
            none_variant,
        } = &e.kind
        else {
            unreachable!("lower_seq_pop_expr called on another expression")
        };
        let mut scratch = Vec::new();
        let (place, _) = self.lower_place_operands(seq, &[], &mut scratch);
        let dst = self.new_value(e.ty.clone());
        self.push(
            InstrKind::SeqPop {
                dst,
                seq: place,
                some_variant: *some_variant,
                none_variant: *none_variant,
            },
            e.span,
        );
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_slice_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::Slice { base, start, end } = &e.kind else {
            unreachable!("lower_slice_expr called on another expression")
        };
        let mut scratch = Vec::new();
        let (place, values) = self.lower_place_operands(base, &[start, end], &mut scratch);
        let (s, en) = (values[0], values[1]);
        let dst = self.new_value(e.ty.clone());
        if base.ty == Ty::ByteSlice {
            // Narrow a slice value (ADR 0194): read it, then take the range.
            let src = self.new_value(Ty::ByteSlice);
            self.push(InstrKind::Load { dst: src, place }, e.span);
            self.push(
                InstrKind::SliceSub {
                    dst,
                    src,
                    start: s,
                    end: en,
                },
                e.span,
            );
        } else {
            self.push(
                InstrKind::SliceNew {
                    dst,
                    seq: place,
                    start: s,
                    end: en,
                },
                e.span,
            );
        }
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_slice_len_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::SliceLen { slice } = &e.kind else {
            unreachable!("lower_slice_len_expr called on another expression")
        };
        let s = self.lower_expr(slice);
        let dst = self.new_value(e.ty.clone());
        self.push(InstrKind::SliceLen { dst, slice: s }, e.span);
        dst
    }
    #[inline(never)]
    fn lower_slice_get_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::SliceGet { slice, index } = &e.kind else {
            unreachable!("lower_slice_get_expr called on another expression")
        };
        let TExprKind::Place(place) = &slice.kind else {
            unreachable!("slice index base is a place")
        };
        let mut scratch = Vec::new();
        let (s, i) = if !place_creates_blocks(place) && !expr_creates_blocks(index) {
            (self.lower_expr(slice), self.lower_expr(index))
        } else {
            let (place, values) = self.lower_place_operands(place, &[index], &mut scratch);
            let s = self.new_value(slice.ty.clone());
            self.push(InstrKind::Load { dst: s, place }, slice.span);
            (s, values[0])
        };
        let dst = self.new_value(e.ty.clone());
        self.push(
            InstrKind::SliceGet {
                dst,
                slice: s,
                index: i,
            },
            e.span,
        );
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_str_lit_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::StrLit(bytes) = &e.kind else {
            unreachable!("lower_str_lit_expr called on another expression")
        };
        let dst = self.new_value(e.ty.clone());
        self.push(
            InstrKind::ConstStr {
                dst,
                bytes: bytes.clone(),
            },
            e.span,
        );
        dst
    }
    #[inline(never)]
    fn lower_utf8_valid_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::Utf8Valid { bytes } = &e.kind else {
            unreachable!("lower_utf8_valid_expr called on another expression")
        };
        let mut scratch = Vec::new();
        let (place, _) = self.lower_place_operands(bytes, &[], &mut scratch);
        let dst = self.new_value(e.ty.clone());
        self.push(InstrKind::Utf8Valid { dst, bytes: place }, e.span);
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_to_str_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::ToStr { value } = &e.kind else {
            unreachable!("lower_to_str_expr called on another expression")
        };
        // Validate-or-trap, then move the (identically-represented)
        // buffer into the `str` result — zero copy (ADR 0015).
        let mut scratch = Vec::new();
        let (place, _) = self.lower_place_operands(value, &[], &mut scratch);
        self.push(
            InstrKind::Utf8Check {
                bytes: place.clone(),
            },
            e.span,
        );
        let dst = self.new_value(e.ty.clone());
        self.push(InstrKind::Move { dst, place }, e.span);
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_to_bytes_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::ToBytes { value } = &e.kind else {
            unreachable!("lower_to_bytes_expr called on another expression")
        };
        let mut scratch = Vec::new();
        let (place, _) = self.lower_place_operands(value, &[], &mut scratch);
        let dst = self.new_value(e.ty.clone());
        self.push(InstrKind::Move { dst, place }, e.span);
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_file_adopt_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::FileAdopt(fd) = &e.kind else {
            unreachable!("lower_file_adopt_expr called on another expression")
        };
        let src = self.lower_expr(fd);
        let dst = self.new_value(e.ty.clone()); // File
        self.push(InstrKind::FileAdopt { dst, src }, e.span);
        dst
    }
    #[inline(never)]
    fn lower_file_release_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::FileRelease(place) = &e.kind else {
            unreachable!("lower_file_release_expr called on another expression")
        };
        // Consume the File by move (so drop elaboration does not close
        // it), then reinterpret the moved value as its descriptor.
        let mut scratch = Vec::new();
        let (irplace, _) = self.lower_place_operands(place, &[], &mut scratch);
        let moved = self.new_value(Ty::File);
        self.push(
            InstrKind::Move {
                dst: moved,
                place: irplace,
            },
            e.span,
        );
        let dst = self.new_value(e.ty.clone()); // i32
        self.push(InstrKind::FileIntoFd { dst, src: moved }, e.span);
        self.end_call_scratch(scratch, e.span);
        dst
    }
    #[inline(never)]
    fn lower_make_enum_expr(&mut self, e: &TExpr) -> ValueId {
        let TExprKind::MakeEnum {
            enum_name,
            variant,
            fields,
        } = &e.kind
        else {
            unreachable!("lower_make_enum_expr called on another expression")
        };
        let mut scratch = Vec::new();
        let field_vals =
            self.lower_operands(&fields.iter().collect::<Vec<_>>(), false, &mut scratch);
        let dst = self.new_value(e.ty.clone());
        self.push(
            InstrKind::MakeEnum {
                dst,
                enum_name: enum_name.clone(),
                variant: *variant,
                fields: field_vals,
            },
            e.span,
        );
        self.end_call_scratch(scratch, e.span);
        dst
    }

    /// Lower `operand?` (ADR 0020/0021): evaluate the operand once, then branch
    /// on its tag. The early arm builds the enclosing function's `Result::Err` /
    /// `Option::None` and returns it (drop elaboration drops live owning locals
    /// before that `Return`); the success arm yields the payload and continues.
    /// `early_payload` is `Some(E)` for `Result::Err` and `None` for the
    /// payload-free `Option::None`.
    #[allow(clippy::too_many_arguments)]
    fn lower_try(
        &mut self,
        e: &TExpr,
        operand: &TExpr,
        ok_variant: u32,
        early_variant: u32,
        ret_enum: &str,
        ret_early_variant: u32,
        early_payload: Option<&Ty>,
    ) -> ValueId {
        let span = e.span;
        // Evaluate the operand once, through a slot (its payload is read in two
        // successor blocks, and values are block-local).
        let v = self.lower_expr(operand);
        let slot = self.new_slot(operand.ty.clone(), None, false);
        self.push(InstrKind::StorageLive(slot), span);
        self.push(
            InstrKind::Store {
                place: Place::slot(slot),
                src: v,
            },
            span,
        );
        // A move-only operand is consumed on whichever branch is taken, so the
        // payload is extracted from a *moved* value (drop elaboration then does
        // not drop the operand slot); a copyable one is loaded (ADR 0022).
        let move_only = self.enums.is_move_only(&operand.ty);
        let s0 = self.new_value(operand.ty.clone());
        self.push(
            InstrKind::Load {
                dst: s0,
                place: Place::slot(slot),
            },
            span,
        );
        let tag = self.new_value(Ty::I32);
        self.push(InstrKind::EnumTag { dst: tag, src: s0 }, span);
        let kv = self.new_value(Ty::I32);
        self.push(
            InstrKind::Const {
                dst: kv,
                val: ConstVal::Int(early_variant as i128),
            },
            span,
        );
        let is_early = self.new_value(Ty::Bool);
        self.push(
            InstrKind::Binary {
                dst: is_early,
                op: tast::BinaryOp::Eq,
                lhs: tag,
                rhs: kv,
            },
            span,
        );
        let early_bb = self.new_block();
        let ok_bb = self.new_block();
        self.set_term(
            TermKind::Branch {
                cond: is_early,
                then_blk: early_bb,
                else_blk: ok_bb,
            },
            span,
        );

        // Early: build the function's own `Result::Err(e)` / `Option::None` and
        // return it. `Result::Err` carries the operand's error payload;
        // `Option::None` carries nothing, so no field is extracted.
        self.current = early_bb;
        let fields = match early_payload {
            Some(ety) => {
                let se = self.consume_slot(slot, &operand.ty, move_only, span);
                let err_val = self.new_value(ety.clone());
                self.push(
                    InstrKind::EnumField {
                        dst: err_val,
                        src: se,
                        variant: early_variant,
                        field: 0,
                    },
                    span,
                );
                vec![err_val]
            }
            // `Option::None` carries nothing, but a move-only operand must still
            // be consumed here so it is not dropped on the early return.
            None => {
                if move_only {
                    let _ = self.consume_slot(slot, &operand.ty, true, span);
                }
                Vec::new()
            }
        };
        let ret_val = self.new_value(Ty::Enum(ret_enum.to_string()));
        self.push(
            InstrKind::MakeEnum {
                dst: ret_val,
                enum_name: ret_enum.to_string(),
                variant: ret_early_variant,
                fields,
            },
            span,
        );
        self.set_term(TermKind::Return(Some(ret_val)), span);

        // Success: extract the payload as this expression's value and continue.
        self.current = ok_bb;
        let so = self.consume_slot(slot, &operand.ty, move_only, span);
        let ok_val = self.new_value(e.ty.clone());
        self.push(
            InstrKind::EnumField {
                dst: ok_val,
                src: so,
                variant: ok_variant,
                field: 0,
            },
            span,
        );
        ok_val
    }

    /// Read a whole enum out of `slot` for payload extraction: a `Move`
    /// (consuming) when it is move-only, else a `Load` (copying). Returns the
    /// value holding the enum.
    fn consume_slot(&mut self, slot: SlotId, ty: &Ty, move_only: bool, span: Span) -> ValueId {
        let dst = self.new_value(ty.clone());
        let kind = if move_only {
            InstrKind::Move {
                dst,
                place: Place::slot(slot),
            }
        } else {
            InstrKind::Load {
                dst,
                place: Place::slot(slot),
            }
        };
        self.push(kind, span);
        dst
    }

    /// `b as T` for a `bool` (ADR 0236): `1` when true, `0` when false, as
    /// a branch that stores into a slot, like `&&`. The IR `Cast` stays
    /// numeric-only.
    #[inline(never)]
    fn lower_bool_to_int(&mut self, cond: ValueId, to: &Ty, span: Span) -> ValueId {
        let result = self.new_slot(to.clone(), None, false);
        self.push(InstrKind::StorageLive(result), span);
        let one_bb = self.new_block();
        let zero_bb = self.new_block();
        let join = self.new_block();
        self.set_term(
            TermKind::Branch {
                cond,
                then_blk: one_bb,
                else_blk: zero_bb,
            },
            span,
        );
        for (bb, v) in [(one_bb, 1), (zero_bb, 0)] {
            self.current = bb;
            let c = self.new_value(to.clone());
            self.push(
                InstrKind::Const {
                    dst: c,
                    val: ConstVal::Int(v),
                },
                span,
            );
            self.push(
                InstrKind::Store {
                    place: Place::slot(result),
                    src: c,
                },
                span,
            );
            self.set_term(TermKind::Jump(join), span);
        }
        self.current = join;
        let dst = self.new_value(to.clone());
        self.push(
            InstrKind::Load {
                dst,
                place: Place::slot(result),
            },
            span,
        );
        dst
    }

    fn lower_logical(
        &mut self,
        op: tast::BinaryOp,
        lhs: &TExpr,
        rhs: &TExpr,
        span: Span,
    ) -> ValueId {
        use cave_sema::tast::BinaryOp;
        let va = self.lower_expr(lhs);
        let result = self.new_slot(Ty::Bool, None, false);
        self.push(InstrKind::StorageLive(result), span);

        let rhs_bb = self.new_block();
        let short_bb = self.new_block();
        let join = self.new_block();

        let (then_blk, else_blk) = match op {
            BinaryOp::And => (rhs_bb, short_bb),
            BinaryOp::Or => (short_bb, rhs_bb),
            _ => unreachable!("lower_logical called on non-logical op"),
        };
        self.set_term(
            TermKind::Branch {
                cond: va,
                then_blk,
                else_blk,
            },
            span,
        );

        self.current = rhs_bb;
        let vb = self.lower_expr(rhs);
        self.push(
            InstrKind::Store {
                place: Place::slot(result),
                src: vb,
            },
            rhs.span,
        );
        self.set_term(TermKind::Jump(join), span);

        self.current = short_bb;
        let short_val = matches!(op, BinaryOp::Or);
        let vc = self.new_value(Ty::Bool);
        self.push(
            InstrKind::Const {
                dst: vc,
                val: ConstVal::Bool(short_val),
            },
            span,
        );
        self.push(
            InstrKind::Store {
                place: Place::slot(result),
                src: vc,
            },
            span,
        );
        self.set_term(TermKind::Jump(join), span);

        self.current = join;
        let dst = self.new_value(Ty::Bool);
        self.push(
            InstrKind::Load {
                dst,
                place: Place::slot(result),
            },
            span,
        );
        dst
    }
}
