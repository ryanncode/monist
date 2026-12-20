use monist_seq::itp::ReplSession;
use monist_parser::parser::Parser;
use monist_core::budget::ResourceBudget;

fn main() {
    println!("=== Example: The Strategic Cut ===");
    let mut repl = ReplSession::new();
    let budget = ResourceBudget::default();

    // Proving x in A -> x in A \/ x in B
    let formula = "forall x . forall A . forall B . ( x in A ) -> ( ( x in A ) \\/ ( x in B ) )";
    println!("Theorem: {}", formula);

    let mut parser = Parser::new(formula, &mut repl.arena, budget);
    let target = parser.parse_formula().unwrap();

    repl.start_proof("Strategic_Cut".to_string(), target);

    assert!(repl.tactic_intro("x".to_string()).is_ok());
    assert!(repl.tactic_intro("A".to_string()).is_ok());
    assert!(repl.tactic_intro("B".to_string()).is_ok());
    assert!(repl.tactic_intro("H_A".to_string()).is_ok()); // H_A: x in A

    // Cut formula: (x in A) \/ (x in B)
    println!("Applying 'cut' tactic...");
    assert!(repl.tactic_cut("( x in A ) \\/ ( x in B )").is_ok());

    // Goal 1 (g2): prove original target using hypothesis Cut : (x in A \/ x in B)
    println!("Using cut hypothesis to prove target...");
    assert!(repl.tactic_exact("Cut").is_ok());

    // Goal 2 (g1): prove cut formula (x in A \/ x in B) from context H_A : x in A
    println!("Proving cut formula from context...");
    assert!(repl.tactic_left().is_ok());
    assert!(repl.tactic_exact("H_A").is_ok());

    let thm = repl.finish_proof().expect("Strategic_Cut proof should complete cleanly");
    println!("Proof complete! Theorem '{}' registered. QED.", thm);
}
