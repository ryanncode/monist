use monist_core::ast::FormulaArena;
use monist_core::budget::ResourceBudget;
use monist_core::eval::ExecutionLimits;
use monist_core::graph::{EvalConfig, GraphArena};
use monist_core::smt::{export_smt_lib_with_spec, SmtSpecMetadata};
use monist_parser::parser::Parser;

fn main() {
    println!("============================================================");
    println!("   Burali-Forti Resolution: T-Functor Validation Engine     ");
    println!("============================================================\n");

    let formula = "T_Omega < Omega";
    println!(">> Evaluating Burali-Forti Stratum Shift: {}", formula);

    let budget = ResourceBudget::default();
    let cfg = EvalConfig::strict();
    let mut arena = FormulaArena::new();
    let mut parser = Parser::new(formula, &mut arena, budget);
    let root = parser.parse_formula().expect("Burali-Forti formula must parse");

    let mut graph = GraphArena::from_formula(&arena, root, &cfg, &budget)
        .expect("graph extraction must succeed");

    if let Some(limits) = ExecutionLimits::compute_for_graph(&graph) {
        println!(
            "Execution Limits Computed: MCM = {:.4}, Max K-Iterations = {}",
            limits.mcm, limits.max_k_iterations
        );
    }

    let (trace, sc_actions, success_depths) = match graph.evaluate_topology() {
        Ok((dist, actions, is_nfp, is_nfi)) => {
            println!(
                "[SUCCESS] Resolved typestates for Burali-Forti T-shift (NFP={}, NFI={}): {:?}",
                is_nfp, is_nfi, dist
            );
            (None, actions, Some(dist))
        }
        Err(e) => {
            println!("[COLLISION] {}", e);
            (Some(e), Vec::new(), None)
        }
    };

    let smt_lib = export_smt_lib_with_spec(
        &graph,
        "burali_forti_t_functor",
        SmtSpecMetadata {
            formula_source: formula,
            eval_mode: "strict",
        },
        trace.as_deref(),
        &sc_actions,
        success_depths.as_deref(),
    );
    println!("\n=== Stratification Witness (SMT-LIB v2) ===\n{}", smt_lib);
}
