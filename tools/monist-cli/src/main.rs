use clap::{Parser as ClapParser, Subcommand};
use colored::*;
use monist_core::ast::FormulaArena;
use monist_core::budget::ResourceBudget;
use monist_core::graph::{EvalConfig, GraphArena};
use monist_core::smt::{export_smt_lib_with_spec, SmtSpecMetadata};
use monist_parser::parser::Parser;
use monist_seq::itp::ReplSession;
use rustyline::error::ReadlineError;
use rustyline::{DefaultEditor, Result as RlResult};
use std::io::{BufRead, IsTerminal};

mod demos;

#[derive(ClapParser)]
#[command(name = "monist-cli")]
#[command(about = "Monist Engine CLI", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Start an interactive REPL session
    Repl,
    /// Evaluate a single formula
    Eval {
        /// The formula to evaluate
        formula: String,
        /// Export to SMT-LIB format
        #[arg(long)]
        export_smt: bool,
        /// Disable SC bedrock neutralization (strict pure Quine NF)
        #[arg(long)]
        strict: bool,
    },
    /// Verify a single formula without entering REPL
    Verify {
        formula: String,
        /// Disable SC bedrock neutralization (strict pure Quine NF)
        #[arg(long)]
        strict: bool,
    },
    /// Export a StratificationWitness in SMT-LIB format
    ExportSmt {
        formula: String,
        /// Disable SC bedrock neutralization (strict pure Quine NF)
        #[arg(long)]
        strict: bool,
    },
    /// Run visual demonstrations
    Demo {
        #[command(subcommand)]
        action: DemoAction,
    },
}

#[derive(Subcommand)]
enum DemoAction {
    /// Holographic Sieve Visualizer
    Holographic,
    /// Agentic Reflection Topology Visualizer
    Agentic,
}


fn main() -> RlResult<()> {
    let cli = Cli::parse();

    match &cli.command {
        Some(Commands::Repl) | None => run_repl(),
        Some(Commands::Verify { formula, strict }) => {
            let mut arena = FormulaArena::new();
            let mut parser = Parser::with_macros(formula, &mut arena, None, monist_core::budget::ResourceBudget::default());
            let root_idx = match parser.parse_formula() {
                Ok(idx) => idx,
                Err(e) => {
                    eprintln!("{}: {}", "Error".red(), e);
                    std::process::exit(2);
                }
            };

            let cfg = if *strict {
                monist_core::graph::EvalConfig::strict()
            } else {
                monist_core::graph::EvalConfig::default()
            };
            let mut graph = match GraphArena::from_formula(
                &arena,
                root_idx,
                &cfg,
                &monist_core::budget::ResourceBudget::default(),
            ) {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("{}: {}", "Error".red(), e);
                    std::process::exit(2);
                }
            };

            match graph.evaluate_topology() {
                Ok((_, actions, _, _)) => {
                    eprintln!("{}", "Stratification successful.".green());
                    for action in actions {
                        eprintln!("{}", action.cyan());
                    }
                }
                Err(e) => {
                    eprintln!("{}: {}", "Error".red(), e);
                    std::process::exit(1);
                }
            }
            Ok(())
        }
        Some(Commands::ExportSmt { formula, strict }) => {
            let mut arena = FormulaArena::new();
            let mut parser = Parser::with_macros(formula, &mut arena, None, monist_core::budget::ResourceBudget::default());
            let root_idx = match parser.parse_formula() {
                Ok(idx) => idx,
                Err(e) => {
                    eprintln!("{}: {}", "Error".red(), e);
                    std::process::exit(2);
                }
            };

            let cfg = if *strict {
                monist_core::graph::EvalConfig::strict()
            } else {
                monist_core::graph::EvalConfig::default()
            };
            let mut graph = match GraphArena::from_formula(
                &arena,
                root_idx,
                &cfg,
                &monist_core::budget::ResourceBudget::default(),
            ) {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("{}: {}", "Error".red(), e);
                    std::process::exit(2);
                }
            };

            let (trace, sc_actions, success_depths) = match graph.evaluate_topology() {
                Ok((depths, actions, _, _)) => (None, actions, Some(depths)),
                Err(e) => (Some(e), Vec::new(), None),
            };

            let smt_output = export_smt_lib_with_spec(
                &graph,
                "cli_input",
                SmtSpecMetadata {
                    formula_source: formula,
                    eval_mode: if *strict { "strict" } else { "sc-bedrock" },
                },
                trace.as_deref(),
                &sc_actions,
                success_depths.as_deref(),
            );
            println!("{}", smt_output);
            Ok(())
        }
        Some(Commands::Eval {
            formula,
            export_smt,
            strict,
        }) => {
            let mut arena = FormulaArena::new();
            let mut parser = Parser::with_macros(formula, &mut arena, None, monist_core::budget::ResourceBudget::default());
            let root_idx = match parser.parse_formula() {
                Ok(idx) => idx,
                Err(e) => {
                    eprintln!("{}: {}", "Error".red(), e);
                    std::process::exit(2);
                }
            };

            let cfg = if *strict {
                monist_core::graph::EvalConfig::strict()
            } else {
                monist_core::graph::EvalConfig::default()
            };
            let mut graph = match GraphArena::from_formula(
                &arena,
                root_idx,
                &cfg,
                &monist_core::budget::ResourceBudget::default(),
            ) {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("{}: {}", "Error".red(), e);
                    std::process::exit(2);
                }
            };

            if *export_smt {
                let (trace, sc_actions, success_depths) = match graph.evaluate_topology() {
                    Ok((depths, actions, _, _)) => (None, actions, Some(depths)),
                    Err(e) => (Some(e), Vec::new(), None),
                };

                let smt_output = export_smt_lib_with_spec(
                    &graph,
                    "cli_input",
                    SmtSpecMetadata {
                        formula_source: formula,
                        eval_mode: if *strict { "strict" } else { "sc-bedrock" },
                    },
                    trace.as_deref(),
                    &sc_actions,
                    success_depths.as_deref(),
                );
                println!("{}", smt_output);
            } else {
                match graph.evaluate_topology() {
                    Ok((_, actions, _, _)) => {
                        eprintln!("{}", "Stratification successful.".green());
                        for action in actions {
                            eprintln!("{}", action.cyan());
                        }
                    }
                    Err(e) => {
                        eprintln!("{}: {}", "Error".red(), e);
                        std::process::exit(1);
                    }
                }
            }
            Ok(())
        }
        Some(Commands::Demo { action }) => {
            match action {
                DemoAction::Holographic => demos::run_holographic_demo(),
                DemoAction::Agentic => demos::run_agentic_demo(),
            }
            Ok(())
        }
    }
}

fn run_repl() -> RlResult<()> {
    let mut session = ReplSession::new();

    if !std::io::stdin().is_terminal() {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(l) => {
                    if process_repl_command(&l, &mut session) {
                        break;
                    }
                }
                Err(err) => {
                    eprintln!("Error: {:?}", err);
                    break;
                }
            }
        }
        return Ok(());
    }

    println!("{}", "Welcome to Monist Engine REPL.".cyan().bold());
    println!("Type 'help' for a list of commands, or 'exit' to quit.");

    let mut rl = DefaultEditor::new()?;
    let _ = rl.load_history("history.txt");

    loop {
        let prompt = if session.active_state.is_some() {
            "ITP> "
        } else {
            "monist> "
        };
        let readline = rl.readline(prompt);
        match readline {
            Ok(line) => {
                let _ = rl.add_history_entry(line.as_str());
                if process_repl_command(&line, &mut session) {
                    break;
                }
            }
            Err(ReadlineError::Interrupted) => {
                println!("CTRL-C");
                break;
            }
            Err(ReadlineError::Eof) => {
                println!("CTRL-D");
                break;
            }
            Err(err) => {
                eprintln!("Error: {:?}", err);
                break;
            }
        }
    }

    let _ = rl.save_history("history.txt");
    Ok(())
}

/// Returns `true` if the REPL should exit.
fn process_repl_command(input: &str, session: &mut ReplSession) -> bool {
    let parts: Vec<&str> = input.trim().split_whitespace().collect();
    if parts.is_empty() {
        return false;
    }

    match parts[0] {
        "help" => {
            println!("{}", "Logical Operators Syntax:".green().bold());
            println!("  -> | →                        - Implication");
            println!("  <-> | ↔                       - IFF (If and only if)");
            println!("  forall | ∀                    - Universal Quantifier (. or ,)");
            println!("  exists | ∃                    - Existential Quantifier (. or ,)");
            println!("  /\\ | & | ∧                    - Conjunction (AND)");
            println!("  \\/ | ∨                        - Disjunction (OR)");
            println!("  ~ | ¬                         - Negation (NOT)");
            println!("  e | in | ∈                    - Set Membership (e.g., x in y)");
            println!("  subset | ⊆                    - Set Inclusion (e.g., A subset B)");
            println!("  <                             - Typestate Inequality (e.g., x < y)");
            println!("  {{x | P}} / {{a, b}}             - Comprehension / Finite Set Literal");
            println!("  QPair(p, x, y), QProj1/2      - Quine Flat Ordered Pair");

            println!("\n{}", "Session & Proof Management:".green().bold());
            println!("  help                          - Show this help message");
            println!("  exit | quit                   - Exit the REPL");
            println!("  save_session <file>           - Save current session to a JSON file");
            println!("  load_session <file>           - Load a session from a JSON file");
            println!("  theorem <name> <formula>      - Set a new goal to prove");
            println!("  show_goal                     - Show the current goal state");
            println!("  qed                           - Finish proof and register theorem");
            println!("  abort                         - Abort current proof");

            println!("\n{}", "Global Commands:".green().bold());
            println!("  eval <formula>                - Evaluate formula topology (default SC config)");
            println!("  eval_strict <formula>         - Evaluate under strict pure Quine NF");
            println!("  check_strat <formula>         - Run certified stratification check");
            println!("  assume <name> <formula>       - Add a named axiom");
            println!("  deff <name>(<args>) := <form> - Define a verified stratifiable macro");

            println!("\n{}", "Proof Tactics (20):".green().bold());
            println!("  intro [name]                  - Introduce implication premise or universal var");
            println!("  exact <name>                  - Close goal if it matches hypothesis (alpha-eq)");
            println!("  apply <name>                  - Backward chaining on implication");
            println!("  split                         - Split conjunction goal into subgoals");
            println!("  left / right                  - Prove left/right branch of disjunction");
            println!("  destruct <name> [n1] [n2]     - Deconstruct conjunction/disjunction hypothesis");
            println!("  rw | rewrite <name>           - Rewrite target using equality hypothesis");
            println!("  refl                          - Sound congruence closure on positive ctx equalities");
            println!("  simp                          - Normalize negations in target and context");
            println!("  have <name> <formula>         - Assert intermediate lemma");
            println!("  cut <formula>                 - Topologically-gated cut (intercepts collisions)");
            println!("  focus_hyp <name>              - Pull hypothesis to top of context");
            println!("  defer                         - Rotate current goal to back of queue");
            println!("  stratify                      - Verify weak stratification (closes admissibility goals)");
            println!("  elevate [var]                 - Apply Forster T-functor shift (x ↦ x_iota)");
            println!("  collapse_loop                 - Soundly contract positive ctx equality SCCs");
            println!("  sc_cut <var>                  - Register Strongly Cantorian constant in bedrock");
            println!("  schonfinkel                   - Compile target to SKI combinator term");
            println!("  step [formula]                - Execute geometric trace on target or formula");
        }
        "theorem" => {
            if parts.len() < 3 {
                println!("{}", "Usage: theorem <name> <formula>".red());
                return false;
            }
            let name = parts[1].to_string();
            let formula = parts[2..].join(" ");
            let mut parser = Parser::with_macros(
                &formula,
                &mut session.arena,
                Some(&session.macros),
                ResourceBudget::default(),
            );
            let root_idx = match parser.parse_formula() {
                Ok(idx) => idx,
                Err(e) => {
                    println!("{}: {}", "Error".red(), e);
                    return false;
                }
            };
            session.start_proof(name.clone(), root_idx);
            println!("Starting proof of {}", name);
            show_goal(session);
        }
        "show_goal" => {
            show_goal(session);
        }
        "qed" => match session.finish_proof() {
            Ok(name) => println!("Proof accepted. Theorem '{}' registered.", name),
            Err(e) => println!("{}: {}", "Error".red(), e),
        },
        "abort" => {
            session.abort_proof();
            println!("Proof aborted.");
        }
        "quit" | "exit" => {
            return true;
        }
        "save_session" => {
            if parts.len() < 2 {
                println!("{}", "Usage: save_session <file>".red());
                return false;
            }
            let filename = parts[1];
            match serde_json::to_string_pretty(session) {
                Ok(json) => {
                    if let Err(e) = std::fs::write(filename, json) {
                        println!("{}: {}", "Failed to save session".red(), e);
                    } else {
                        println!("Session saved to {}", filename.green());
                    }
                }
                Err(e) => println!("{}: {}", "Failed to serialize session".red(), e),
            }
        }
        "load_session" => {
            if parts.len() < 2 {
                println!("{}", "Usage: load_session <file>".red());
                return false;
            }
            let filename = parts[1];
            match std::fs::read_to_string(filename) {
                Ok(json) => match serde_json::from_str(&json) {
                    Ok(loaded_session) => {
                        *session = loaded_session;
                        println!("Session loaded from {}", filename.green());
                        if session.active_state.is_some() {
                            show_goal(session);
                        }
                    }
                    Err(e) => println!("{}: {}", "Failed to deserialize session".red(), e),
                },
                Err(e) => println!("{}: {}", "Failed to load session".red(), e),
            }
        }
        "assume" => {
            if parts.len() < 3 {
                println!("{}", "Usage: assume <name> <formula>".red());
                return false;
            }
            let name = parts[1].to_string();
            let formula = parts[2..].join(" ");
            let mut parser = Parser::with_macros(
                &formula,
                &mut session.arena,
                Some(&session.macros),
                ResourceBudget::default(),
            );
            let root_idx = match parser.parse_formula() {
                Ok(idx) => idx,
                Err(e) => {
                    println!("{}: {}", "Error".red(), e);
                    return false;
                }
            };
            session.theorems.push((name.clone(), root_idx));
            println!("Axiom {} added.", name.cyan());
        }
        "eval" | "eval_strict" => {
            if parts.len() < 2 {
                println!("Usage: {} <formula>", parts[0]);
                return false;
            }
            let formula = parts[1..].join(" ");
            let cfg = if parts[0] == "eval_strict" {
                EvalConfig::strict()
            } else {
                session.eval_config.clone()
            };
            let mut parser = Parser::with_macros(
                &formula,
                &mut session.arena,
                Some(&session.macros),
                ResourceBudget::default(),
            );
            let root_idx = match parser.parse_formula() {
                Ok(idx) => idx,
                Err(e) => {
                    println!("{}: {}", "Error".red(), e);
                    return false;
                }
            };
            let mut graph = match GraphArena::from_formula(
                &session.arena,
                root_idx,
                &cfg,
                &ResourceBudget::default(),
            ) {
                Ok(g) => g,
                Err(e) => {
                    println!("{}: {}", "Error".red(), e);
                    return false;
                }
            };
            match graph.evaluate_topology() {
                Ok((_, _, _, _)) => println!("{}", "Stratification successful.".green()),
                Err(e) => println!("{}: {}", "Error".red(), e),
            }
        }
        "step" => {
            if parts.len() == 1 {
                if let Err(e) = session.tactic_step() {
                    println!("{}: {}", "Error".red(), e);
                } else {
                    show_goal(session);
                }
            } else {
                let formula = parts[1..].join(" ");
                let mut parser = Parser::with_macros(
                    &formula,
                    &mut session.arena,
                    Some(&session.macros),
                    ResourceBudget::default(),
                );
                let root_idx = match parser.parse_formula() {
                    Ok(idx) => idx,
                    Err(e) => {
                        println!("{}: {}", "Error".red(), e);
                        return false;
                    }
                };
                let mut graph = match GraphArena::from_formula(
                    &session.arena,
                    root_idx,
                    &session.eval_config,
                    &ResourceBudget::default(),
                ) {
                    Ok(g) => g,
                    Err(e) => {
                        println!("{}: {}", "Error".red(), e);
                        return false;
                    }
                };
                println!("{}", "--- Graph Nodes ---".yellow());
                for (i, sv) in graph.vars.iter().enumerate() {
                    println!("Node {}: {:?}", i, sv);
                }
                println!("{}", "--- Graph Edges ---".yellow());
                for e in &graph.edges {
                    if e.2 < 0 {
                        println!("Edge {} -> {} weight {}", e.0, e.1, e.2.to_string().red());
                    } else {
                        println!("Edge {} -> {} weight {}", e.0, e.1, e.2);
                    }
                }
                println!("{}", "--- Running Certified Solver ---".yellow());
                graph.collapse_scc_0_weight();
                match graph.evaluate_topology() {
                    Ok((_, _, _, _)) => println!("{}", "Stratification successful.".green()),
                    Err(e) => println!("{}: {}", "Error".red(), e),
                }
            }
        }
        "intro" => {
            let name = parts.get(1).cloned().unwrap_or("H").to_string();
            if let Err(e) = session.tactic_intro(name) {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "exact" => {
            let name = parts.get(1).cloned().unwrap_or("");
            if let Err(e) = session.tactic_exact(name) {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "apply" => {
            let name = parts.get(1).cloned().unwrap_or("");
            if let Err(e) = session.tactic_apply(name) {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "split" => {
            if let Err(e) = session.tactic_split() {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "left" => {
            if let Err(e) = session.tactic_left() {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "right" => {
            if let Err(e) = session.tactic_right() {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "destruct" => {
            let name = parts.get(1).cloned().unwrap_or("");
            let n1 = parts.get(2).cloned().unwrap_or("").to_string();
            let n2 = parts.get(3).cloned().unwrap_or("").to_string();
            if let Err(e) = session.tactic_destruct(name, n1, n2) {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "cut" => {
            let formula = parts[1..].join(" ");
            if let Err(e) = session.tactic_cut(&formula) {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "stratify" => {
            if let Err(e) = session.tactic_stratify() {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "refl" => {
            if let Err(e) = session.tactic_refl() {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "have" => {
            if parts.len() < 3 {
                println!("{}", "Usage: have <name> <formula>".red());
                return false;
            }
            let name = parts[1];
            let formula = parts[2..].join(" ");
            if let Err(e) = session.tactic_have(name, &formula) {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "schonfinkel" => match session.tactic_schonfinkel() {
            Ok(comb) => {
                println!("SKI Combinator: {}", comb);
                show_goal(session);
            }
            Err(e) => println!("{}: {}", "Error".red(), e),
        },
        "simp" => {
            if let Err(e) = session.tactic_simp() {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "rw" | "rewrite" => {
            let name = parts.get(1).cloned().unwrap_or("");
            if let Err(e) = session.tactic_rw(name) {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "focus_hyp" => {
            let name = parts.get(1).cloned().unwrap_or("");
            if let Err(e) = session.tactic_focus_hyp(name) {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "defer" => {
            if let Err(e) = session.tactic_defer() {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "elevate" => {
            let name = parts.get(1).cloned().unwrap_or("");
            if let Err(e) = session.tactic_elevate(name) {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "collapse_loop" => {
            if let Err(e) = session.tactic_collapse_loop() {
                println!("{}: {}", "Error".red(), e);
            } else {
                show_goal(session);
            }
        }
        "sc_cut" => {
            let var_name = parts.get(1).cloned().unwrap_or("x");
            if let Err(e) = session.tactic_sc_cut(var_name) {
                println!("{}: {}", "Error".red(), e);
            } else {
                println!("SC bedrock constant '{}' registered.", var_name);
                show_goal(session);
            }
        }
        "deff" => {
            let eq_idx = match parts.iter().position(|&x| x == ":=") {
                Some(i) if i >= 2 && i + 1 < parts.len() => i,
                _ => {
                    println!("{}", "Usage: deff <name>(<args>) := <formula>".red());
                    return false;
                }
            };
            let raw_sig = parts[1..eq_idx].join(" ");
            let formula_str = parts[eq_idx + 1..].join(" ");
            let name;
            let mut params = Vec::new();
            let sig_str = raw_sig.replace(' ', "");
            if let (Some(op), Some(cp)) = (sig_str.find('('), sig_str.find(')')) {
                if op < cp {
                    name = sig_str[..op].to_string();
                    let params_str = &sig_str[op + 1..cp];
                    if !params_str.is_empty() {
                        params = params_str.split(',').map(|s| s.to_string()).collect();
                    }
                } else {
                    println!("{}", "Error: malformed macro signature parentheses.".red());
                    return false;
                }
            } else {
                let tokens: Vec<&str> = parts[1..eq_idx]
                    .iter()
                    .cloned()
                    .filter(|s| !s.is_empty())
                    .collect();
                if tokens.is_empty() {
                    println!("{}", "Usage: deff <name>(<args>) := <formula>".red());
                    return false;
                }
                name = tokens[0].to_string();
                params = tokens[1..].iter().map(|s| s.to_string()).collect();
            }
            if name.is_empty() {
                println!("{}", "Usage: deff <name>(<args>) := <formula>".red());
                return false;
            }
            if let Err(e) = session.define_macro(name.clone(), params, &formula_str) {
                println!("{}: {}", "Error".red(), e);
            } else {
                println!("Macro {} defined (stratification verified).", name.cyan());
            }
        }
        "check_strat" => {
            if parts.len() < 2 {
                println!("{}", "Usage: check_strat <formula>".red());
                return false;
            }
            let formula = parts[1..].join(" ");
            let mut parser = Parser::with_macros(
                &formula,
                &mut session.arena,
                Some(&session.macros),
                ResourceBudget::default(),
            );
            let root_idx = match parser.parse_formula() {
                Ok(idx) => idx,
                Err(e) => {
                    println!("{}: {}", "Error".red(), e);
                    return false;
                }
            };
            let mut graph = match GraphArena::from_formula(
                &session.arena,
                root_idx,
                &session.eval_config,
                &ResourceBudget::default(),
            ) {
                Ok(g) => g,
                Err(e) => {
                    println!("{}: {}", "Error".red(), e);
                    return false;
                }
            };
            match graph.evaluate_topology() {
                Ok((_, _, _, _)) => {
                    println!("{}", "Stratification successful. Topologically sound.".green())
                }
                Err(e) => println!("{}: {}", "Error: Negative-weight cycle detected".red(), e),
            }
        }
        _ => {
            println!("{}: Unknown command '{}'", "Error".red(), parts[0]);
        }
    }
    false
}

fn show_goal(session: &ReplSession) {
    if let Some(state) = &session.active_state {
        if let Some(goal) = state.goals.first() {
            println!("{}", "--- Context ---".yellow());
            for hyp in goal.ctx.iter() {
                println!("{}: {}", hyp.0, session.format_formula(hyp.1));
            }
            println!("{}", "--- Target ---".yellow());
            println!("{}", session.format_formula(goal.target).cyan().bold());
        } else {
            println!("No more goals. Proof complete! Type 'qed' to finish.");
        }
    } else {
        println!("No active proof.");
    }
}
