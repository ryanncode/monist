use monist_core::ast::FormulaArena;
use monist_core::budget::ResourceBudget;
use monist_core::eval::ExecutionLimits;
use monist_core::graph::{EvalConfig, GraphArena};
use monist_core::smt::{export_smt_lib_with_spec, SmtSpecMetadata};
use monist_parser::parser::Parser;

fn eval_graph(formula: &str, test_name: &str) {
    let budget = ResourceBudget::default();
    let cfg = EvalConfig::strict();
    let mut arena = FormulaArena::new();
    let mut parser = Parser::new(formula, &mut arena, budget);
    let root_idx = parser.parse_formula().expect("formula must parse");

    let mut graph = GraphArena::from_formula(&arena, root_idx, &cfg, &budget)
        .expect("graph extraction must succeed");
    let bf_result = graph.evaluate_topology();
    let conflict_cycles = graph.extract_conflict_clauses();

    println!(
        "\n=== Stratification Witness (SMT-LIB v2) for {} ===",
        test_name
    );
    match &bf_result {
        Ok((depths, sc_actions, is_nfp, is_nfi)) => {
            println!("Status: STRATIFIED (NFP={}, NFI={})", is_nfp, is_nfi);
            println!(
                "{}",
                export_smt_lib_with_spec(
                    &graph,
                    test_name,
                    SmtSpecMetadata {
                        formula_source: formula,
                        eval_mode: "strict",
                    },
                    None,
                    sc_actions,
                    Some(depths),
                )
            );
        }
        Err(trace) => {
            println!(
                "Status: EXTENSIONALITY COLLISION ({} conflict cycle(s) extracted)",
                conflict_cycles.len()
            );
            println!(
                "{}",
                export_smt_lib_with_spec(
                    &graph,
                    test_name,
                    SmtSpecMetadata {
                        formula_source: formula,
                        eval_mode: "strict",
                    },
                    Some(trace),
                    &[],
                    None,
                )
            );
        }
    }

    if let Some(limits) = ExecutionLimits::compute_for_graph(&graph) {
        println!(
            "Execution Limits: MCM = {:.4}, Max K-Iterations = {}, Nodes = {}\n",
            limits.mcm,
            limits.max_k_iterations,
            graph.vars.len()
        );
    }
}

fn main() {
    println!("============================================================");
    println!("   Burali-Forti Topological Cycle Extraction Diagnostics    ");
    println!("============================================================");

    eval_graph("Omega < Omega", "BuraliForti_DirectCycle");
    eval_graph("T_Omega < Omega", "BuraliForti_TShifted");
}
