use monist_core::ast::FormulaArena;
use monist_core::graph::{format_verdict_label, EvalConfig, GraphArena};
use monist_core::smt::export_smt_lib;
use monist_parser::parser::Parser;

struct Session {
    graph: GraphArena,
    arena: FormulaArena,
}

impl Session {
    fn new() -> Self {
        Self {
            graph: GraphArena::new(),
            arena: FormulaArena::new(),
        }
    }

    fn eval_organic(
        &mut self,
        formula: &str,
        test_name: &str,
        cfg: &EvalConfig,
    ) -> Result<(Vec<i32>, Vec<String>, bool, bool), String> {
        let budget = monist_core::budget::ResourceBudget::default();
        let mut parser = Parser::new(formula, &mut self.arena, budget);
        let root_idx = parser.parse_formula().unwrap();

        self.graph = GraphArena::from_formula(&self.arena, root_idx, cfg, &budget)
            .map_err(|e| e.to_string())?;
        self.graph.collapse_scc_0_weight();

        let bf_result = self.graph.evaluate_topology();

        println!(
            "=== Stratification Witness (SMT-LIB format) for {} ===",
            test_name
        );
        match &bf_result {
            Ok((success_depths, desugar_actions, _, _)) => {
                println!(
                    "{}",
                    export_smt_lib(
                        &self.graph,
                        test_name,
                        None,
                        desugar_actions,
                        Some(success_depths)
                    )
                );
            }
            Err(collision_trace) => {
                println!(
                    "{}",
                    export_smt_lib(&self.graph, test_name, Some(collision_trace), &[], None)
                );
            }
        }
        println!("===============================================\n");

        bf_result
    }
}

fn main() {
    println!("============================================================");
    println!("   Strongly Cantorian Nominal Splitting & Pure NF Witness   ");
    println!("============================================================\n");

    println!(">> Step 1: Baseline Unstratified 2-Cycle (Pure NF)");
    println!("Evaluating 'S in y /\\ y in S' without declaring S Strongly Cantorian.");
    println!("Bellman-Ford must detect the negative-weight cycle.\n");

    let mut session_baseline = Session::new();
    let baseline_formula = "(S in y /\\ y in S)";

    match session_baseline.eval_organic(
        baseline_formula,
        "Baseline_Paradox",
        &EvalConfig::default(),
    ) {
        Ok((_, _, _, _)) => {
            panic!("[FAIL] The engine incorrectly allowed an unguarded 2-cycle!")
        }
        Err(e) => {
            println!("[SUCCESS] Baseline intercepted the paradox!");
            println!("Error: {}\n", e);
        }
    }

    println!(">> Step 2: Specker's Theorem Guardrail on V");
    println!("Attempting to register V as a Strongly Cantorian domain must fail:\n");
    match EvalConfig::new_checked(["V", "Empty"], ["V"], Vec::<&str>::new()) {
        Ok(_) => panic!("[FAIL] V was allowed in stcan_domains, violating Specker's theorem!"),
        Err(e) => println!("[SUCCESS] Guardrail blocked V in stcan_domains: {}\n", e),
    }

    println!(">> Step 3: Pure NF Closed-Constant Desugaring on 'V in V'");
    println!("In pure 1937 NF, free occurrences of the closed definable constant V");
    println!("desugar conservatively to V#0 in V#1 (every membership edge preserved).\n");
    let mut session_v = Session::new();
    match session_v.eval_organic("V in V", "Pure_NF_V_in_V", &EvalConfig::default()) {
        Ok((_, actions, _, _)) => {
            println!("[SUCCESS] {}", format_verdict_label(&actions));
            for a in &actions {
                println!("  -> {}", a);
            }
            println!();
        }
        Err(e) => panic!("[FAIL] Pure NF closed-constant desugaring failed: {}", e),
    }

    println!(">> Step 4: Opt-In Strongly Cantorian Nominal Splitting on 'S'");
    println!("Declaring S as a genuinely Strongly Cantorian nominal atom splits its");
    println!("occurrences across strata (S#sc0, S#sc1, ...) while preserving all ∈ edges.\n");

    let mut session_sc = Session::new();
    let sc_formula = "((S in y /\\ y in S) /\\ S in S)";

    let sc_cfg = EvalConfig::new_checked(["V", "Empty"], ["S"], ["S"])
        .expect("S is a valid opt-in stCan domain/atom");
    match session_sc.eval_organic(sc_formula, "StCan_Nominal_Isolation", &sc_cfg) {
        Ok((_, actions, _, _)) => {
            println!("[SUCCESS] {}", format_verdict_label(&actions));
            println!("Every membership edge remained intact; nominal occurrence splitting stratified S.");
        }
        Err(e) => {
            println!("[FAIL] Nominal splitting failed for stCan atom S: {}", e);
            panic!("StCan nominal isolation failed.");
        }
    }

    println!("\n============================================================");
    println!("[VERIFIED] Closed-constant desugaring + opt-in stCan guardrails operational.");
    println!("============================================================");
}
