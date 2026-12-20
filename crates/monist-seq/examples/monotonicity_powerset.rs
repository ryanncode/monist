use monist_core::budget::ResourceBudget;
use monist_parser::parser::Parser;
use monist_seq::itp::ReplSession;

fn main() {
    println!("=== Example: Monotonicity of the Powerset (Tactics Demo) ===");
    let mut repl = ReplSession::new();
    let budget = ResourceBudget::default();

    // Stratified monotonicity implication chain:
    // forall x A B PA PB. ((x in A -> x in B) /\ ((x in PA -> x in A) /\ (x in B -> x in PB))) -> (x in PA -> x in PB)
    let formula = "forall x A B PA PB . ((x in A -> x in B) /\\ ((x in PA -> x in A) /\\ (x in B -> x in PB))) -> (x in PA -> x in PB)";
    println!("Theorem: {}", formula);

    let mut parser = Parser::new(formula, &mut repl.arena, budget);
    let target = parser.parse_formula().unwrap();

    repl.start_proof("Pow_Mono".to_string(), target);

    for v in ["x", "A", "B", "PA", "PB", "H"] {
        assert!(repl.tactic_intro(v.to_string()).is_ok());
    }

    // Verify topological stratification of the proof state (does not shortcut logical deduction)
    println!("Checking weak stratification of proof state with stratify...");
    assert!(repl.tactic_stratify().is_ok());
    assert_eq!(repl.active_state.as_ref().unwrap().goals.len(), 1);

    // Destruct hypotheses and complete the logical proof
    assert!(repl.tactic_destruct("H", "HAB".to_string(), "Hrest".to_string()).is_ok());
    assert!(repl.tactic_destruct("Hrest", "HPA".to_string(), "HPB".to_string()).is_ok());
    assert!(repl.tactic_intro("Hx".to_string()).is_ok());
    assert!(repl.tactic_apply("HPB").is_ok());
    assert!(repl.tactic_apply("HAB").is_ok());
    assert!(repl.tactic_apply("HPA").is_ok());
    assert!(repl.tactic_exact("Hx").is_ok());

    let thm = repl.finish_proof().expect("Pow_Mono should complete cleanly");
    println!("Proof complete! Theorem '{}' registered. QED.", thm);
}
