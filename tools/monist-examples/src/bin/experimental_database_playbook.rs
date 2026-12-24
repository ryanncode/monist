use monist_core::ast::FormulaArena;
use monist_core::budget::ResourceBudget;
use monist_core::eval::ExecutionLimits;
use monist_core::graph::{EvalConfig, GraphArena};
use monist_core::smt::{export_smt_lib_with_spec, SmtSpecMetadata};
use monist_parser::parser::Parser;

fn main() {
    println!("============================================================");
    println!("     MONIST ENGINE - CYCLIC SCHEMA STRATIFICATION PLAYBOOK  ");
    println!("============================================================\n");

    let formula = "EntityA = EntityB /\\ EntityB = EntityA";
    println!(">> Evaluating Cyclic Equivalence Schema: {}", formula);

    let budget = ResourceBudget::default();
    let cfg = EvalConfig::strict();
    let mut arena = FormulaArena::new();
    let mut parser = Parser::new(formula, &mut arena, budget);
    let root = parser.parse_formula().expect("schema formula must parse");

    let mut graph = GraphArena::from_formula(&arena, root, &cfg, &budget)
        .expect("graph extraction must succeed");
    let sccs = graph.tarjan_scc();
    let limits = ExecutionLimits::compute_for_graph(&graph);

    let (trace, sc_actions, depths) = match graph.evaluate_topology() {
        Ok((d, actions, is_nfp, is_nfi)) => {
            println!(
                "   [OK] Stratified: {} nodes, {} edges, {} 0-weight SCC(s), NFP={}, NFI={}",
                graph.vars.len(),
                graph.edges.len(),
                sccs.len(),
                is_nfp,
                is_nfi
            );
            (None, actions, Some(d))
        }
        Err(e) => {
            println!("   [COLLISION] {}", e);
            (Some(e), Vec::new(), None)
        }
    };

    if let Some(lim) = limits {
        println!(
            "   Execution Limits: MCM = {:.4}, Max K-Iterations = {}\n",
            lim.mcm, lim.max_k_iterations
        );
    }

    let smt = export_smt_lib_with_spec(
        &graph,
        "cyclic_schema_playbook",
        SmtSpecMetadata {
            formula_source: formula,
            eval_mode: "strict",
        },
        trace.as_deref(),
        &sc_actions,
        depths.as_deref(),
    );
    println!(">> SMT-LIB v2 WITNESS OUTPUT:\n{}", smt);
}
