use colored::*;
use monist_comb::ast::{GNet, Port, TAG_CON, TAG_NUM, TAG_OPR};
use monist_comb::backend::WgpuExecutor;
use monist_comb::realizability::{evaluate_gpu_in_pole, CounterNet, PoleConfig};
use monist_core::ast::FormulaArena;
use monist_core::budget::ResourceBudget;
use monist_core::eval::ExecutionLimits;
use monist_core::graph::{EvalConfig, GraphArena};
use monist_parser::parser::Parser;
use std::time::Instant;

pub fn run_holographic_demo() {
    println!(
        "{}",
        "\n========================================================".cyan()
    );
    println!(
        "{}",
        "  TOPOLOGICAL EXCLUSION DEMO: LIVE STRATIFICATION SIEVE "
            .cyan()
            .bold()
    );
    println!(
        "{}",
        "========================================================\n".cyan()
    );

    let budget = ResourceBudget::default();
    let cfg = EvalConfig::strict();
    let total_queries: usize = 500;
    let mut stratified_count: usize = 0;
    let mut collision_count: usize = 0;
    let mut total_nodes: usize = 0;
    let mut total_edges: usize = 0;

    let start = Instant::now();
    for i in 0..total_queries {
        let formula = if i % 10 == 0 {
            format!("x_{i} in y_{i} /\\ y_{i} in x_{i}")
        } else {
            format!("x_{i} in y_{i} /\\ y_{i} in z_{i}")
        };
        let mut arena = FormulaArena::new();
        let mut parser = Parser::new(&formula, &mut arena, budget);
        let root = parser.parse_formula().expect("demo formula must parse");
        let mut graph = GraphArena::from_formula(&arena, root, &cfg, &budget)
            .expect("demo graph extraction must succeed");
        total_nodes += graph.vars.len();
        total_edges += graph.edges.len();
        match graph.evaluate_topology() {
            Ok((witness, _, _, _)) => {
                debug_assert!(graph.verify_witness(&witness));
                stratified_count += 1;
            }
            Err(_) => {
                debug_assert!(graph.verify_negative_cycle(&graph.last_cycle_edges));
                collision_count += 1;
            }
        }
    }
    let elapsed = start.elapsed();

    println!(
        "{}",
        "================ LIVE METRICS ================".cyan().bold()
    );
    println!("Formulas Evaluated:           {}", total_queries.to_string().yellow());
    println!("Verified Stratified:          {}", stratified_count.to_string().green());
    println!("Certified Collisions Blocked: {}", collision_count.to_string().red());
    println!("Total Graph Nodes / Edges:    {} / {}", total_nodes, total_edges);
    println!("Measured Wall-Clock Time:     {:.2?}", elapsed);
    println!(
        "{}\n",
        "==============================================".cyan().bold()
    );
}

pub fn run_agentic_demo() {
    println!(
        "{}",
        "\n========================================================".cyan()
    );
    println!(
        "{}",
        "   AGENTIC REFLECTION: LIVE TOPOLOGICAL & POLE ROUTING  "
            .cyan()
            .bold()
    );
    println!(
        "{}",
        "========================================================\n".cyan()
    );

    let budget = ResourceBudget::default();
    let cfg = EvalConfig::strict();
    let candidates = [
        ("Well-Founded Plan", "a in b /\\ b in c"),
        ("Self-Referential Paradox", "a in b /\\ b in a"),
    ];

    let executor = WgpuExecutor::new();
    let mut selected: Option<(&str, f64, usize)> = None;

    for (label, formula) in candidates {
        let mut arena = FormulaArena::new();
        let mut parser = Parser::new(formula, &mut arena, budget);
        let root = parser.parse_formula().expect("candidate formula must parse");
        let mut graph = GraphArena::from_formula(&arena, root, &cfg, &budget)
            .expect("graph extraction must succeed");
        let limits = ExecutionLimits::compute_for_graph(&graph);
        let (mcm, max_k) = limits
            .as_ref()
            .map(|l| (l.mcm, l.max_k_iterations))
            .unwrap_or((0.0, 0));
        let topo_res = graph.evaluate_topology();

        // Build a concrete interaction net and evaluate it under the graph's PoleConfig
        let mut net = GNet::new(64);
        let opr = net.alloc_node(Port::new(TAG_NUM, 5), Port::new(TAG_NUM, 0));
        let _wire = net.alloc_node(Port::new(TAG_OPR, opr), Port::new(TAG_NUM, 10));
        let pole = PoleConfig::from_graph(&graph, 0);
        let (_, gpu_state, pole_outcome) =
            evaluate_gpu_in_pole(&executor, &net, &CounterNet::InspectOnly, pole);

        println!("Candidate: {}", label.bold());
        println!("  Formula:         {}", formula);
        println!("  Topology:        {}", if topo_res.is_ok() { "STRATIFIED".green() } else { "COLLISION".red() });
        println!("  Exact MCM (μ*):  {:.4}", mcm);
        println!("  Max K-Limit:     {}", max_k);
        println!("  Pole Outcome:    {:?} (interactions={})", pole_outcome, gpu_state.interactions);

        if topo_res.is_ok() && pole_outcome.in_pole() {
            selected = Some((label, mcm, max_k));
        }
    }

    println!(
        "\n{}",
        "================ ROUTING DECISION ================".cyan().bold()
    );
    match selected {
        Some((label, mcm, max_k)) => {
            println!("Selected Plan:  {} (μ* = {:.4}, K-limit = {})", label.green().bold(), mcm, max_k);
            println!("Backend:        {}", if executor.is_gpu_accelerated() { "WGPU Hardware GPU" } else { "Deterministic CPU Mirror" });
        }
        None => println!("{}", "No safe stratified candidate found.".red()),
    }
    let _ = TAG_CON;
    println!(
        "{}\n",
        "==================================================".cyan().bold()
    );
}
