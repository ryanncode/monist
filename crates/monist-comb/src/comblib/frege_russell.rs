use crate::compile::Compiler;
use crate::ir::Comb;
use monist_core::ast::{Atomic, Formula, FormulaArena, Var};

/// Compiles a static AST formula into a Combinator representation.
fn compile_formula(arena: &FormulaArena, root: usize) -> Comb {
    let mut compiler = Compiler::new(arena);
    compiler.compile(root)
}

/// A Frege-Russell numeral `zero` is the set of all empty sets:
/// `{ y | forall x . ~(x in y) }` using proper De Bruijn bound indices (`x = Bound(0)`, `y = Bound(1)`).
pub fn frege_zero() -> Comb {
    let mut arena = FormulaArena::new();

    let x_in_y = arena.add(Formula::Atom(Atomic::Mem(Var::Bound(0), Var::Bound(1))));
    let x_notin_y = arena.add(Formula::Neg(x_in_y));
    let y_is_empty = arena.add(Formula::Univ(1, "x".to_string(), x_notin_y));
    let zero_comp = arena.add(Formula::Comp(0, "y".to_string(), y_is_empty));

    compile_formula(&arena, zero_comp)
}

/// Successor function: `succ(n) = { x | exists u (u in n /\ exists c (~(c in u) /\ forall z (z in x <-> z in u \/ z = c))) }`
/// using scoped De Bruijn indices (`x = Bound(3)`, `u = Bound(2)`, `c = Bound(1)`, `z = Bound(0)` inside `forall z`)
/// and abstracting the free cardinal parameter `n` cleanly inside any `Comb::Limit` wrapper.
pub fn frege_succ() -> Comb {
    let mut arena = FormulaArena::new();

    // Inside `forall z`: z=Bound(0), c=Bound(1), u=Bound(2), x=Bound(3)
    let z_eq_c = arena.add(Formula::Atom(Atomic::Eq(Var::Bound(0), Var::Bound(1))));
    let z_in_u = arena.add(Formula::Atom(Atomic::Mem(Var::Bound(0), Var::Bound(2))));
    let z_in_u_or_c = arena.add(Formula::Disj(z_in_u, z_eq_c));
    let z_in_x = arena.add(Formula::Atom(Atomic::Mem(Var::Bound(0), Var::Bound(3))));

    let a_to_b = arena.add(Formula::Impl(z_in_x, z_in_u_or_c));
    let b_to_a = arena.add(Formula::Impl(z_in_u_or_c, z_in_x));
    let iff = arena.add(Formula::Conj(a_to_b, b_to_a));
    let forall_z = arena.add(Formula::Univ(3, "z".to_string(), iff));

    // Inside `exists c`: c=Bound(0), u=Bound(1), x=Bound(2)
    let c_in_u = arena.add(Formula::Atom(Atomic::Mem(Var::Bound(0), Var::Bound(1))));
    let c_notin_u = arena.add(Formula::Neg(c_in_u));
    let c_cond = arena.add(Formula::Conj(c_notin_u, forall_z));
    let exists_c = arena.add(Formula::Exist(2, "c".to_string(), c_cond));

    // Inside `exists u`: u=Bound(0), x=Bound(1), n=Free("n")
    let u_in_n = arena.add(Formula::Atom(Atomic::Mem(
        Var::Bound(0),
        Var::Free("n".to_string()),
    )));
    let u_cond = arena.add(Formula::Conj(u_in_n, exists_c));
    let exists_u = arena.add(Formula::Exist(1, "u".to_string(), u_cond));

    let succ_comp = arena.add(Formula::Comp(0, "x".to_string(), exists_u));
    let compiled = compile_formula(&arena, succ_comp);

    compiled.abstract_var("n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_frege_zero_and_succ_closed_without_leaked_binders() {
        let c0 = frege_zero();
        let dbg0 = format!("{:?}", c0);
        assert!(!dbg0.contains("__b_"), "leaked binder in frege_zero: {}", dbg0);
        assert!(!c0.contains_var("x") && !c0.contains_var("y"));

        let c_succ = frege_succ();
        let dbg_s = format!("{:?}", c_succ);
        assert!(!dbg_s.contains("__b_"), "leaked binder in frege_succ: {}", dbg_s);
        assert!(!c_succ.contains_var("n"), "free parameter n was not abstracted");

        // Applying frege_succ to frege_zero normalizes cleanly under a bounded K-iteration limit
        let c1 = c_succ.app(c0).normalize(64);
        assert!(!c1.contains_var("n"));
    }
}
