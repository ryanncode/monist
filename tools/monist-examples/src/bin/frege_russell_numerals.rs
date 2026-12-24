use monist_comb::ast::GNet;
use monist_comb::comblib::frege_russell::{frege_succ, frege_zero};
use monist_core::ast::{Atomic, Formula, FormulaArena, Var};
use monist_core::budget::ResourceBudget;
use monist_core::graph::{EvalConfig, GraphArena};
use monist_core::smt::{export_smt_lib_with_spec, SmtSpecMetadata};

fn eval_and_export(formula_str: &str, arena: &FormulaArena, root: usize, test_name: &str) {
    let budget = ResourceBudget::default();
    let cfg = EvalConfig::strict();
    let mut graph = GraphArena::from_formula(arena, root, &cfg, &budget)
        .expect("formula graph extraction must succeed");

    let (trace, sc_actions, success_depths) = match graph.evaluate_topology() {
        Ok((depths, actions, _, _)) => {
            println!(
                "[OK] {} topology stratified ({} nodes, {} edges).",
                test_name,
                graph.vars.len(),
                graph.edges.len()
            );
            (None, actions, Some(depths))
        }
        Err(e) => {
            println!("[COLLISION] {} paradox detected: {}", test_name, e);
            (Some(e), Vec::new(), None)
        }
    };

    let smt_lib = export_smt_lib_with_spec(
        &graph,
        test_name,
        SmtSpecMetadata {
            formula_source: formula_str,
            eval_mode: "strict",
        },
        trace.as_deref(),
        &sc_actions,
        success_depths.as_deref(),
    );
    println!(
        "\n=== SMT-LIB Differential Export ({}) ===\n{}",
        test_name, smt_lib
    );
}

fn main() {
    println!("=== Frege-Russell Numerals Combinator & Stratification Diagnostics ===");

    // 1. Compile, normalize, and lower Frege-Russell combinator terms into interaction nets
    let c_num0 = frege_zero();
    let c_succ = frege_succ();
    let norm0 = c_num0.clone().normalize(128);
    let norm1 = c_succ.clone().app(c_num0).normalize(128);
    let net0 = GNet::from_comb(&norm0, 64);
    let net1 = GNet::from_comb(&norm1, 128);
    println!(
        "frege_zero normalized (closed={}, net={})",
        !norm0.contains_var("y"),
        net0.to_comb_string()
    );
    println!(
        "frege_succ(frege_zero) normalized (closed={}, net={})",
        !norm1.contains_var("n"),
        net1.to_comb_string()
    );

    // 2. Stratification check 1: Self-membership Num0 ∈ Num0 (strictly unstratifiable)
    let mut arena0 = FormulaArena::new();
    let n0 = Var::Free("Num0".to_string());
    let f0 = arena0.add(Formula::Atom(Atomic::Mem(n0.clone(), n0)));
    eval_and_export("Num0 in Num0", &arena0, f0, "Num0_Self_Loop");

    // 3. Stratification check 2: Strictly ordered membership Num0 ∈ Num1 (stratifiable)
    let mut arena1 = FormulaArena::new();
    let f1 = arena1.add(Formula::Atom(Atomic::Mem(
        Var::Free("Num0".to_string()),
        Var::Free("Num1".to_string()),
    )));
    eval_and_export("Num0 in Num1", &arena1, f1, "Num0_in_Num1");
}
