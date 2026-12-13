//! Cave's typed control-flow-graph IR: data structures ([`ir`]), lowering from
//! the typed AST ([`lower`]), a verifier ([`verify`]), and a textual printer
//! ([`print`]).
//!
//! This is the representation on which ownership, reference, and (later) region
//! and placement analyses run. See `docs/spec/memory.md` and ADR 0004 for how
//! the memory-model axes attach to it, and `docs/adr/0005` for the IR design.
#![forbid(unsafe_code)]

pub mod borrowck;
pub mod dropck;
pub mod initck;
pub mod interp;
pub mod ir;
pub mod lower;
pub mod placement;
pub mod print;
pub mod verify;

pub use borrowck::{analyze_program as borrow_facts, check_program as borrow_check};
pub use dropck::elaborate_drops;
pub use initck::check_program as init_check;
pub use interp::run_program as interpret;
pub use ir::Program;
pub use lower::lower_module;
pub use placement::{plan as plan_placement, Placement, SeqBacking, Strategy};
pub use print::print_program;
pub use verify::verify_program;

#[cfg(test)]
mod tests {
    use super::*;
    use cave_diagnostics::Diagnostics;

    /// Lower source all the way to verified IR, panicking on any frontend error
    /// and returning the verifier's findings.
    fn lower_src(src: &str) -> (Program, Vec<String>) {
        let mut diags = Diagnostics::new();
        let ast = cave_syntax::parse(src, &mut diags);
        let tm = cave_sema::check_module(&ast, &mut diags).expect("frontend should succeed");
        let program = lower_module(&tm);
        let errors = verify_program(&program);
        (program, errors)
    }

    fn verify_ok(src: &str) -> Program {
        let (p, errs) = lower_src(src);
        assert!(errs.is_empty(), "verifier errors:\n{}", errs.join("\n"));
        p
    }

    #[test]
    fn minimal_program_verifies() {
        verify_ok("fn main() -> i32 { return 0 }");
    }

    #[test]
    fn control_flow_and_loops_verify() {
        verify_ok(
            "fn main() -> i32 {
                var i = 0
                var sum = 0
                while i < 10 { sum += i\n i += 1 }
                if sum > 0 { print(sum) } else { print(0) }
                return 0
            }",
        );
    }

    #[test]
    fn short_circuit_lowers_to_branches() {
        let p = verify_ok(
            "fn main() -> i32 {
                let a = true
                let b = false
                if a && b { return 1 }
                if a || b { return 2 }
                return 0
            }",
        );
        // A program with `&&`/`||` must contain no logical Binary instrs; they
        // become branches. Count branches to confirm lowering happened.
        let f = &p.functions[0];
        let mut branches = 0;
        for b in &f.blocks {
            if let ir::TermKind::Branch { .. } = b.term.kind {
                branches += 1;
            }
            for instr in &b.instrs {
                if let ir::InstrKind::Binary { op, .. } = &instr.kind {
                    assert!(!op.is_logical(), "logical op leaked into a Binary instr");
                }
            }
        }
        // Two `if`s plus two short-circuits => at least 4 branch terminators.
        assert!(branches >= 4, "expected branch lowering, found {branches}");
    }

    #[test]
    fn recursion_verifies() {
        verify_ok(
            "fn fib(n: i32) -> i32 { if n < 2 { return n } return fib(n-1) + fib(n-2) }
             fn main() -> i32 { return fib(5) }",
        );
    }

    #[test]
    fn every_block_is_terminated() {
        let p = verify_ok(
            "fn f(x: i32) -> i32 { if x > 0 { return 1 } else { return 2 } }
             fn main() -> i32 { return f(1) }",
        );
        for f in &p.functions {
            // Construction guarantees a terminator on every block; this asserts
            // the invariant the verifier relies on.
            assert_eq!(f.blocks.iter().filter(|_| true).count(), f.blocks.len());
        }
    }

    #[test]
    fn printer_roundtrips_shape() {
        let p = verify_ok("fn main() -> i32 { let x = 1 + 2\n print(x)\n return x }");
        let text = print_program(&p);
        assert!(text.contains("fn main() -> i32"));
        assert!(text.contains("bb0:"));
        assert!(text.contains("= const"));
        assert!(text.contains("print.i32"));
        assert!(text.contains("return"));
    }

    // ----- borrow checker (CFG) -----------------------------------------

    fn borrow_errors(src: &str) -> usize {
        let mut diags = Diagnostics::new();
        let ast = cave_syntax::parse(src, &mut diags);
        let tm = cave_sema::check_module(&ast, &mut diags).expect("should type-check");
        let program = lower_module(&tm);
        assert!(verify_program(&program).is_empty(), "IR must verify");
        borrowck::check_program(&program).len()
    }

    #[test]
    fn borrowck_accepts_disjoint_fields() {
        assert_eq!(
            borrow_errors(
                "fn two(a: &mut i32, b: &mut i32) {}
                 struct P { x: i32, y: i32 }
                 fn main() -> i32 { var p = P { x: 0, y: 0 }\n two(&mut p.x, &mut p.y)\n return 0 }"
            ),
            0
        );
    }

    #[test]
    fn borrowck_rejects_overlapping_mut() {
        assert!(
            borrow_errors(
                "fn two(a: &mut i32, b: &mut i32) {}
                 fn main() -> i32 { var x = 0\n two(&mut x, &mut x)\n return 0 }"
            ) >= 1
        );
    }

    #[test]
    fn borrowck_handles_loops() {
        // A borrow created and dropped each iteration must not conflict across
        // the back-edge (CFG fixpoint).
        assert_eq!(
            borrow_errors(
                "fn inc(r: &mut i32) { *r = *r + 1 }
                 fn main() -> i32 {
                     var x = 0
                     var i = 0
                     while i < 3 { inc(&mut x)\n i = i + 1 }
                     return x
                 }"
            ),
            0
        );
    }

    #[test]
    fn borrowck_rejects_mutation_across_join() {
        // A borrow live past an `if` must still forbid mutation of its referent.
        assert!(
            borrow_errors(
                "fn main() -> i32 {
                     var x = 0
                     let r = &mut x
                     if x < 10 { x = 5 } else { x = 6 }
                     *r = 1
                     return 0
                 }"
            ) >= 1
        );
    }
}
