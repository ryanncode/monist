pub mod ast;
pub mod budget;
pub mod eval;
pub mod graph;
pub mod smt;

#[cfg(test)]
mod tests {
    use super::*;
    use ast::{Atomic, Formula, FormulaArena, Var};
    use budget::{CoreError, ResourceBudget};
    use graph::{extract_constraints_checked, EvalConfig, GraphArena, ScopedVar};

    #[test]
    fn test_tarjan_scc_0_weight() {
        let mut graph = GraphArena::new();
        let v0 = ScopedVar(Var::Free("x".to_string()), 0);
        let v1 = ScopedVar(Var::Free("y".to_string()), 0);
        let v2 = ScopedVar(Var::Free("z".to_string()), 0);

        let i0 = graph.add_var(v0);
        let i1 = graph.add_var(v1);
        let i2 = graph.add_var(v2);

        graph.edges.push((i0, i1, 0, false));
        graph.edges.push((i1, i0, 0, false));
        graph.edges.push((i0, i2, 1, false));

        let sccs = graph.tarjan_scc();
        let scc_0_1 = sccs.iter().find(|scc| scc.contains(&i0) && scc.contains(&i1));
        assert!(scc_0_1.is_some(), "Expected i0 and i1 in the same SCC");

        let (c_vars, _, reps) = graph.contract_graph(&sccs);
        assert_eq!(reps[i0], reps[i1], "i0 and i1 must share representatives");
        assert_eq!(c_vars.len(), 2, "Expected 2 contracted vertices");
    }

    #[test]
    fn test_strict_conjunctive_disjunction_rejects_unstratified_branch() {
        // Strict Quine weak stratification (1A): (x in x) \/ (x in y) MUST FAIL
        let mut arena = FormulaArena::new();
        let x_in_x = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("x".to_string()),
            Var::Free("x".to_string()),
        )));
        let x_in_y = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("x".to_string()),
            Var::Free("y".to_string()),
        )));
        let disj = arena.add(Formula::Disj(x_in_x, x_in_y));

        let res = GraphArena::evaluate_formula_with_config(
            &arena,
            disj,
            &EvalConfig::default(),
            &ResourceBudget::default(),
        );
        assert!(
            res.is_err(),
            "Disjunction containing unstratified branch x in x must fail"
        );
    }

    #[test]
    fn test_closed_constants_specker_and_axiom_of_counting() {
        let mut arena = FormulaArena::new();
        let v_in_v = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("V".to_string()),
            Var::Free("V".to_string()),
        )));
        let x_in_x = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("x".to_string()),
            Var::Free("x".to_string()),
        )));
        // {V | V in V}: comprehension binds V -> Var::Bound(0), NOT closed constant V
        let b0_in_b0 = arena.add(Formula::Atom(Atomic::Mem(Var::Bound(0), Var::Bound(0))));
        let comp_shadowed_v = arena.add(Formula::Comp(1, "V".to_string(), b0_in_b0));

        // {x | x in V /\ V in V}: free closed constant V inside comprehension is valid in pure NF!
        let b0_in_v = arena.add(Formula::Atom(Atomic::Mem(
            Var::Bound(0),
            Var::Free("V".to_string()),
        )));
        let body_free_v = arena.add(Formula::Conj(b0_in_v, v_in_v));
        let comp_free_v = arena.add(Formula::Comp(1, "x".to_string(), body_free_v));

        // Singleton map on V: QPair(p, x, s) /\ x in s /\ x in V -> MUST FAIL (Specker)
        let qpair = arena.add(Formula::Atom(Atomic::QPair(
            Var::Free("p".into()),
            Var::Free("x".into()),
            Var::Free("s".into()),
        )));
        let x_in_s = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("x".into()),
            Var::Free("s".into()),
        )));
        let x_in_v = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("x".into()),
            Var::Free("V".into()),
        )));
        let rhs_s = arena.add(Formula::Conj(x_in_s, x_in_v));
        let singleton_map_v = arena.add(Formula::Conj(qpair, rhs_s));

        // Default pure-NF mode (closedConstants = ["V", "Empty"]): V in V passes via V#0:0, V#1:1
        let res_v_default = GraphArena::evaluate_formula_with_config(
            &arena,
            v_in_v,
            &EvalConfig::default(),
            &ResourceBudget::default(),
        );
        assert!(res_v_default.is_ok(), "V in V must pass via closed-constant desugaring");
        assert_eq!(res_v_default.unwrap().1.len(), 2, "Expected two closed-constant split actions");

        // Strict raw syntax: V in V fails
        let res_v_strict = GraphArena::evaluate_formula_with_config(
            &arena,
            v_in_v,
            &EvalConfig::strict(),
            &ResourceBudget::default(),
        );
        assert!(res_v_strict.is_err(), "V in V must fail under raw strict syntax");

        // Arbitrary x in x fails even in default mode
        assert!(GraphArena::evaluate_formula_with_config(
            &arena,
            x_in_x,
            &EvalConfig::default(),
            &ResourceBudget::default(),
        )
        .is_err());

        // {x | x in V /\ V in V} passes in pure NF!
        assert!(
            GraphArena::evaluate_formula_with_config(
                &arena,
                comp_free_v,
                &EvalConfig::default(),
                &ResourceBudget::default(),
            )
            .is_ok(),
            "{{x | x in V /\\ V in V}} must pass under pure NF closed-constant desugaring"
        );

        // Shadowed {V | V in V} (b0 in b0) MUST FAIL
        assert!(
            GraphArena::evaluate_formula_with_config(
                &arena,
                comp_shadowed_v,
                &EvalConfig::default(),
                &ResourceBudget::default(),
            )
            .is_err(),
            "Bound comprehension variable {{V | V in V}} must still fail"
        );

        // Singleton map on V MUST FAIL (Specker's theorem)
        assert!(
            GraphArena::evaluate_formula_with_config(
                &arena,
                singleton_map_v,
                &EvalConfig::default(),
                &ResourceBudget::default(),
            )
            .is_err(),
            "Singleton map on V must fail (Specker's theorem)"
        );

        // EvalConfig::new_checked rejects V in stcan_domains/stcan_vars and unverified closed constants
        assert!(EvalConfig::new_checked(["V"], ["V"], Vec::<&str>::new()).is_err());
        assert!(EvalConfig::new_checked(["V"], Vec::<&str>::new(), ["V"]).is_err());
        assert!(EvalConfig::new_checked(["x"], Vec::<&str>::new(), Vec::<&str>::new()).is_err());

        // Axiom of Counting: {n | n in N /\ n in A /\ {n} in B /\ A = B}
        let b0_in_n = arena.add(Formula::Atom(Atomic::Mem(Var::Bound(0), Var::Free("N".into()))));
        let b0_in_a = arena.add(Formula::Atom(Atomic::Mem(Var::Bound(0), Var::Free("A".into()))));
        let b0_in_set = arena.add(Formula::Atom(Atomic::Mem(
            Var::Bound(0),
            Var::Free("__set_0".into()),
        )));
        let set_in_b = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("__set_0".into()),
            Var::Free("B".into()),
        )));
        let sing_in_b = arena.add(Formula::Conj(b0_in_set, set_in_b));
        let a_eq_b = arena.add(Formula::Atom(Atomic::Eq(
            Var::Free("A".into()),
            Var::Free("B".into()),
        )));
        let c3 = arena.add(Formula::Conj(sing_in_b, a_eq_b));
        let c2 = arena.add(Formula::Conj(b0_in_a, c3));
        let c1 = arena.add(Formula::Conj(b0_in_n, c2));
        let comp_ind = arena.add(Formula::Comp(1, "n".into(), c1));

        assert!(
            GraphArena::evaluate_formula_with_config(
                &arena,
                comp_ind,
                &EvalConfig::default(),
                &ResourceBudget::default(),
            )
            .is_err(),
            "Unstratified induction over N fails without Axiom of Counting"
        );
        assert!(
            GraphArena::evaluate_formula_with_config(
                &arena,
                comp_ind,
                &EvalConfig::counting(),
                &ResourceBudget::default(),
            )
            .is_ok(),
            "Unstratified induction over N passes under Axiom of Counting"
        );

        // Disjunction n in N \/ n in n MUST FAIL even under Axiom of Counting
        let n_in_n_dom = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("n".into()),
            Var::Free("N".into()),
        )));
        let n_in_n_self = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("n".into()),
            Var::Free("n".into()),
        )));
        let disj_n = arena.add(Formula::Disj(n_in_n_dom, n_in_n_self));
        assert!(
            GraphArena::evaluate_formula_with_config(
                &arena,
                disj_n,
                &EvalConfig::counting(),
                &ResourceBudget::default(),
            )
            .is_err(),
            "Disjunction must never propagate stCan guards"
        );
    }

    #[test]
    fn test_lt_ordering_and_cycle() {
        let mut arena = FormulaArena::new();
        let x_lt_y = arena.add(Formula::Atom(Atomic::Lt(
            Var::Free("x".to_string()),
            Var::Free("y".to_string()),
        )));
        let y_lt_x = arena.add(Formula::Atom(Atomic::Lt(
            Var::Free("y".to_string()),
            Var::Free("x".to_string()),
        )));
        let cycle = arena.add(Formula::Conj(x_lt_y, y_lt_x));

        let mut g_ok = GraphArena::from_formula(
            &arena,
            x_lt_y,
            &EvalConfig::strict(),
            &ResourceBudget::default(),
        )
        .unwrap();
        let (depths, _, _, _) = g_ok.evaluate_topology().expect("x < y should stratify");
        let ix = g_ok.var_to_idx[&ScopedVar(Var::Free("x".to_string()), 0)];
        let iy = g_ok.var_to_idx[&ScopedVar(Var::Free("y".to_string()), 0)];
        assert!(depths[ix] <= depths[iy] - 1, "Expected d[x] <= d[y] - 1");

        let res_cyc = GraphArena::evaluate_formula_with_config(
            &arena,
            cycle,
            &EvalConfig::strict(),
            &ResourceBudget::default(),
        );
        assert!(res_cyc.is_err(), "x < y /\\ y < x must fail");
    }

    #[test]
    fn test_edge_budget_returns_err_instead_of_panic() {
        let mut arena = FormulaArena::new();
        let a = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("x".to_string()),
            Var::Free("y".to_string()),
        )));
        let b = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("y".to_string()),
            Var::Free("z".to_string()),
        )));
        let conj = arena.add(Formula::Conj(a, b));
        let tiny_budget = ResourceBudget {
            max_graph_edges: 2,
            ..ResourceBudget::default()
        };
        let res = extract_constraints_checked(
            &arena,
            conj,
            0,
            false,
            &EvalConfig::strict(),
            &tiny_budget,
        );
        assert!(matches!(res, Err(CoreError::BudgetExceeded(_))));
    }

    #[test]
    fn test_extensionality_collision_negative_cycle() {
        let mut arena = FormulaArena::new();
        let x_in_x = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("x".to_string()),
            Var::Free("x".to_string()),
        )));
        let x_notin_x = arena.add(Formula::Neg(x_in_x));
        let comp = arena.add(Formula::Comp(1, "x".to_string(), x_notin_x));

        let res = GraphArena::evaluate_dnf_formula(&arena, comp, &ResourceBudget::default());
        assert!(
            res.is_err(),
            "Russell comprehension must fail with Extensionality Collision"
        );
    }

    #[test]
    fn test_smt_export_validity() {
        let mut graph = GraphArena::new();
        let v0 = ScopedVar(Var::Free("a".to_string()), 0);
        let v1 = ScopedVar(Var::Free("b".to_string()), 0);
        let i0 = graph.add_var(v0);
        let i1 = graph.add_var(v1);
        graph.edges.push((i0, i1, 1, false));

        let smt = smt::export_smt_lib(&graph, "test_formula", None, &[], Some(&[0, 1]));
        assert!(smt.contains("(set-logic QF_LIA)"));
        assert!(smt.contains("(declare-fun v0 () Int)"));
        assert!(smt.contains("(declare-fun v1 () Int)"));
        assert!(smt.contains("(check-sat)"));
    }
}
