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
    fn test_hybrid_sc_bedrock_v_in_v_vs_x_in_x() {
        let mut arena = FormulaArena::new();
        let v_in_v = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("V".to_string()),
            Var::Free("V".to_string()),
        )));
        let x_in_x = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("x".to_string()),
            Var::Free("x".to_string()),
        )));
        let comp_v = arena.add(Formula::Comp(1, "V".to_string(), v_in_v));

        // Default mode (V pre-registered outside comprehensions): V in V passes
        let res_v_default = GraphArena::evaluate_formula_with_config(
            &arena,
            v_in_v,
            &EvalConfig::default(),
            &ResourceBudget::default(),
        );
        assert!(res_v_default.is_ok(), "V in V must pass under default SC config");
        assert!(!res_v_default.unwrap().1.is_empty(), "Expected SC action log");

        // Strict mode: V in V fails
        let res_v_strict = GraphArena::evaluate_formula_with_config(
            &arena,
            v_in_v,
            &EvalConfig::strict(),
            &ResourceBudget::default(),
        );
        assert!(res_v_strict.is_err(), "V in V must fail under strict NF mode");

        // Arbitrary x in x fails even in default mode
        let res_x_default = GraphArena::evaluate_formula_with_config(
            &arena,
            x_in_x,
            &EvalConfig::default(),
            &ResourceBudget::default(),
        );
        assert!(res_x_default.is_err(), "Undeclared x in x must fail even in default mode");

        // Inside comprehension: {V | V in V} must still fail
        let res_comp_v = GraphArena::evaluate_formula_with_config(
            &arena,
            comp_v,
            &EvalConfig::default(),
            &ResourceBudget::default(),
        );
        assert!(res_comp_v.is_err(), "Comprehension interior must never be SC-neutralized");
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
