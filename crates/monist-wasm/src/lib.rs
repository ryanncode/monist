use monist_core::ast::{Formula, FormulaArena, Var};
use monist_core::budget::ResourceBudget;
use monist_core::eval::ExecutionLimits;
use monist_core::graph::{format_verdict_label, var_name_plain, EvalConfig, GraphArena};
use monist_core::smt::{export_smt_lib_with_spec, SmtSpecMetadata};
use monist_parser::parser::Parser;
use std::collections::HashSet;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn init_panic_hook() {
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
pub struct EvaluationResult {
    pub is_stratified: bool,
    pub max_k_iterations: usize,
    pub mcm: f64,
    smt_witness: String,
}

#[wasm_bindgen]
impl EvaluationResult {
    #[wasm_bindgen(getter)]
    pub fn smt_witness(&self) -> String {
        self.smt_witness.clone()
    }
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct GraphNodeDto {
    pub id: usize,
    pub label: String,
    pub scope: usize,
    pub depth: Option<i32>,
    pub scc: usize,
    pub in_cycle: bool,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct GraphEdgeDto {
    pub id: String,
    pub source: usize,
    pub target: usize,
    pub weight: i32,
    pub in_comp: bool,
    pub in_cycle: bool,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct DetailedEvaluationResult {
    pub is_stratified: bool,
    pub verdict_label: String,
    pub max_k_iterations: usize,
    pub mcm: f64,
    pub is_nfp: bool,
    pub is_nfi: bool,
    pub smt_witness: String,
    pub desugar_actions: Vec<String>,
    pub collision_trace: Option<String>,
    pub nodes: Vec<GraphNodeDto>,
    pub edges: Vec<GraphEdgeDto>,
}

fn format_scoped_var_label(v: &Var, scope: usize) -> String {
    let base = var_name_plain(v);
    if scope == 0 {
        base
    } else {
        format!("{}@{}", base, scope)
    }
}

fn build_eval_config(
    enable_closed_constants: bool,
    enable_counting: bool,
    stcan_domains_csv: &str,
) -> Result<EvalConfig, String> {
    let closed_constants: Vec<String> = if enable_closed_constants {
        vec!["V".to_string(), "Empty".to_string()]
    } else {
        Vec::new()
    };

    let mut stcan_domains: Vec<String> = Vec::new();
    if enable_counting {
        let parsed: Vec<String> = stcan_domains_csv
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if parsed.is_empty() {
            stcan_domains.push("N".to_string());
        } else {
            stcan_domains = parsed;
        }
    }

    EvalConfig::new_checked(closed_constants, stcan_domains, Vec::<String>::new())
        .map_err(|e| e.to_string())
}

fn run_detailed_evaluation(
    input: &str,
    cfg: &EvalConfig,
    trace_topology: bool,
) -> Result<DetailedEvaluationResult, String> {
    let budget = ResourceBudget::default();
    let mut arena = FormulaArena::new();
    let mut parser = Parser::new(input, &mut arena, budget);
    let formula_idx = parser.parse_formula().map_err(|e| e.to_string())?;

    let mut graph = GraphArena::from_formula(&arena, formula_idx, cfg, &budget)
        .map_err(|e| e.to_string())?;

    let sccs = graph.tarjan_scc();
    let mut node_scc = vec![0usize; graph.vars.len()];
    for (scc_id, comp) in sccs.iter().enumerate() {
        for &node_idx in comp {
            if node_idx < node_scc.len() {
                node_scc[node_idx] = scc_id;
            }
        }
    }

    let eval_res = graph.evaluate_topology();
    let is_stratified = eval_res.is_ok();
    let limits = ExecutionLimits::compute_for_graph(&graph);
    let (max_k_iterations, mcm) = match limits {
        Some(l) => (l.max_k_iterations, l.mcm),
        None => (0, if is_stratified { 0.0 } else { -1.0 }),
    };

    let (collision_trace, desugar_actions, success_depths, is_nfp, is_nfi) = match &eval_res {
        Ok((depths, actions, nfp, nfi)) => (None, actions.clone(), Some(depths.clone()), *nfp, *nfi),
        Err(trace) => (
            Some(trace.clone()),
            graph.desugar_actions.clone(),
            None,
            false,
            false,
        ),
    };

    let verdict_label = if is_stratified {
        format_verdict_label(&desugar_actions).to_string()
    } else {
        "EXTENSIONALITY COLLISION".to_string()
    };

    let mut smt_witness = export_smt_lib_with_spec(
        &graph,
        input,
        SmtSpecMetadata {
            formula_source: input,
            eval_mode: cfg.eval_mode_label(),
        },
        collision_trace.as_deref(),
        &desugar_actions,
        success_depths.as_deref(),
    );

    if trace_topology {
        let mut trace_lines = Vec::new();
        trace_lines.push(format!(
            "; [TARJAN/KARP TRACE] Nodes: {}, Edges: {}, 0-Weight SCCs: {}, MCM: {:.4}, Max-K: {}",
            graph.vars.len(),
            graph.edges.len(),
            sccs.len(),
            mcm,
            max_k_iterations
        ));
        trace_lines.push(format!(
            "; [SUBSYSTEMS] NFP: {}, NFI: {}, ClosedConstants: {:?}, stCanDomains: {:?}",
            is_nfp, is_nfi, cfg.closed_constants, cfg.stcan_domains
        ));
        for action in &desugar_actions {
            trace_lines.push(format!("; [DESUGAR] {}", action));
        }
        if let Some(depths) = &success_depths {
            let assignments: Vec<String> = graph
                .vars
                .iter()
                .enumerate()
                .map(|(i, sv)| format!("{}={}", format_scoped_var_label(&sv.0, sv.1), depths[i]))
                .collect();
            trace_lines.push(format!("; [STRATA] {}", assignments.join(", ")));
        }
        if !graph.last_cycle_edges.is_empty() {
            let cyc: Vec<String> = graph
                .last_cycle_edges
                .iter()
                .map(|(u, v, w)| {
                    format!(
                        "{} -> {} ({})",
                        format_scoped_var_label(&graph.vars[*u].0, graph.vars[*u].1),
                        format_scoped_var_label(&graph.vars[*v].0, graph.vars[*v].1),
                        w
                    )
                })
                .collect();
            trace_lines.push(format!("; [NEGATIVE-CYCLE] {}", cyc.join(" -> ")));
        }
        smt_witness = format!("{}\n\n{}", trace_lines.join("\n"), smt_witness);
    }

    let cycle_edge_set: HashSet<(usize, usize, i32)> = graph.last_cycle_edges.iter().copied().collect();
    let mut cycle_node_set: HashSet<usize> = HashSet::new();
    for &(u, v, _) in &graph.last_cycle_edges {
        cycle_node_set.insert(u);
        cycle_node_set.insert(v);
    }

    let nodes: Vec<GraphNodeDto> = graph
        .vars
        .iter()
        .enumerate()
        .map(|(id, sv)| GraphNodeDto {
            id,
            label: format_scoped_var_label(&sv.0, sv.1),
            scope: sv.1,
            depth: success_depths.as_ref().and_then(|d| d.get(id).copied()),
            scc: node_scc[id],
            in_cycle: cycle_node_set.contains(&id),
        })
        .collect();

    let edges: Vec<GraphEdgeDto> = graph
        .edges
        .iter()
        .enumerate()
        .map(|(idx, &(u, v, w, in_comp))| GraphEdgeDto {
            id: format!("e-{}-{}-{}-{}", idx, u, v, w),
            source: u,
            target: v,
            weight: w,
            in_comp,
            in_cycle: cycle_edge_set.contains(&(u, v, w)),
        })
        .collect();

    Ok(DetailedEvaluationResult {
        is_stratified,
        verdict_label,
        max_k_iterations,
        mcm,
        is_nfp,
        is_nfi,
        smt_witness,
        desugar_actions,
        collision_trace,
        nodes,
        edges,
    })
}

#[wasm_bindgen]
pub fn evaluate_formula(input: &str) -> Result<EvaluationResult, JsValue> {
    let cfg = EvalConfig::default();
    let res = run_detailed_evaluation(input, &cfg, false)
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(EvaluationResult {
        is_stratified: res.is_stratified,
        max_k_iterations: res.max_k_iterations,
        mcm: res.mcm,
        smt_witness: res.smt_witness,
    })
}

#[wasm_bindgen]
pub fn evaluate_formula_with_options(
    input: &str,
    enable_closed_constants: bool,
    enable_counting: bool,
    trace_topology: bool,
    stcan_domains_csv: &str,
) -> Result<JsValue, JsValue> {
    let cfg = build_eval_config(enable_closed_constants, enable_counting, stcan_domains_csv)
        .map_err(|e| JsValue::from_str(&e))?;
    let res = run_detailed_evaluation(input, &cfg, trace_topology)
        .map_err(|e| JsValue::from_str(&e))?;
    serde_wasm_bindgen::to_value(&res).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct FormattedHypothesis {
    pub name: String,
    pub formula: String,
    pub raw_node: usize,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct FormattedGoal {
    pub ctx: Vec<FormattedHypothesis>,
    pub target: String,
    pub raw_target_node: usize,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct FormattedProofState {
    pub goals: Vec<FormattedGoal>,
    pub is_stratified: bool,
    pub mcm: f64,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct ReplResponse {
    pub success: bool,
    pub output_lines: Vec<String>,
    pub state: Option<FormattedProofState>,
    pub error: Option<String>,
}

#[wasm_bindgen]
pub struct ReplWasmSession {
    inner: monist_seq::itp::ReplSession,
}

impl ReplWasmSession {
    /// Computes stratification of the active goal holistically (`ctx ∧ target`)
    /// honoring `self.inner.eval_config` (including default `V` and any `sc_cut` constants).
    fn compute_goal_stratification(&self, goal: &monist_seq::itp::Goal) -> (bool, f64) {
        let budget = ResourceBudget::default();
        let mut temp_arena = self.inner.arena.clone();
        let mut full_idx = goal.target;
        for (_, hyp_idx) in &goal.ctx {
            full_idx = temp_arena.add(Formula::Conj(*hyp_idx, full_idx));
        }

        let mut graph = match GraphArena::from_formula(
            &temp_arena,
            full_idx,
            &self.inner.eval_config,
            &budget,
        ) {
            Ok(g) => g,
            Err(_) => return (false, -1.0),
        };

        let eval_ok = graph.evaluate_topology().is_ok();
        if let Some(limits) = ExecutionLimits::compute_for_graph(&graph) {
            (eval_ok, limits.mcm)
        } else {
            (eval_ok, if eval_ok { 0.0 } else { -1.0 })
        }
    }

    fn get_formatted_state(&self) -> Option<FormattedProofState> {
        let state = self.inner.active_state.as_ref()?;
        let (is_stratified, mcm) = if let Some(first_goal) = state.goals.first() {
            self.compute_goal_stratification(first_goal)
        } else {
            (true, 0.0)
        };

        let goals = state
            .goals
            .iter()
            .map(|g| {
                let ctx = g
                    .ctx
                    .iter()
                    .map(|(name, idx)| FormattedHypothesis {
                        name: name.clone(),
                        formula: self.inner.format_formula(*idx),
                        raw_node: *idx,
                    })
                    .collect();
                let target = self.inner.format_formula(g.target);
                FormattedGoal {
                    ctx,
                    target,
                    raw_target_node: g.target,
                }
            })
            .collect();

        Some(FormattedProofState {
            goals,
            is_stratified,
            mcm,
        })
    }
}

#[wasm_bindgen]
impl ReplWasmSession {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            inner: monist_seq::itp::ReplSession::new(),
        }
    }

    pub fn focus_goal(&mut self, idx: usize) -> Result<JsValue, JsValue> {
        let mut output_lines = Vec::new();
        let mut error_msg = None;
        let mut success = true;
        match self.inner.focus_goal(idx) {
            Ok(()) => output_lines.push(format!("Focused goal {}.", idx + 1)),
            Err(e) => {
                error_msg = Some(e);
                success = false;
            }
        }
        let resp = ReplResponse {
            success,
            output_lines,
            state: self.get_formatted_state(),
            error: error_msg,
        };
        serde_wasm_bindgen::to_value(&resp).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn process_repl_line(&mut self, input: &str) -> Result<JsValue, JsValue> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            let resp = ReplResponse {
                success: true,
                output_lines: vec![],
                state: self.get_formatted_state(),
                error: None,
            };
            return serde_wasm_bindgen::to_value(&resp)
                .map_err(|e| JsValue::from_str(&e.to_string()));
        }

        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        let cmd = parts[0];
        let mut output_lines = Vec::new();
        let mut error_msg = None;
        let mut success = true;

        match cmd {
            "help" => {
                output_lines.extend(monist_seq::itp::ReplSession::help_lines());
            }
            "theorem" => {
                if parts.len() < 3 {
                    error_msg = Some("Usage: theorem <name> <formula>".to_string());
                    success = false;
                } else {
                    let name = parts[1].to_string();
                    let target_str = parts[2..].join(" ");
                    let budget = ResourceBudget::default();
                    let mut parser = Parser::with_macros(
                        &target_str,
                        &mut self.inner.arena,
                        Some(&self.inner.macros),
                        budget,
                    );
                    match parser.parse_formula() {
                        Ok(target_idx) => {
                            self.inner.start_proof(name.clone(), target_idx);
                            output_lines.push(format!("Starting proof of {}", name));
                        }
                        Err(e) => {
                            error_msg = Some(e.to_string());
                            success = false;
                        }
                    }
                }
            }
            "assume" => {
                if parts.len() < 3 {
                    error_msg = Some("Usage: assume <name> <formula>".to_string());
                    success = false;
                } else {
                    let name = parts[1].to_string();
                    let formula_str = parts[2..].join(" ");
                    let budget = ResourceBudget::default();
                    let mut parser = Parser::with_macros(
                        &formula_str,
                        &mut self.inner.arena,
                        Some(&self.inner.macros),
                        budget,
                    );
                    match parser.parse_formula() {
                        Ok(root_idx) => {
                            self.inner.theorems.push((name.clone(), root_idx));
                            output_lines.push(format!("Axiom {} added.", name));
                        }
                        Err(e) => {
                            error_msg = Some(e.to_string());
                            success = false;
                        }
                    }
                }
            }
            "deff" => {
                let eq_idx = match parts.iter().position(|&x| x == ":=") {
                    Some(i) if i >= 2 && i + 1 < parts.len() => Some(i),
                    _ => None,
                };
                if let Some(eq_idx) = eq_idx {
                    let raw_sig = parts[1..eq_idx].join(" ");
                    let formula_str = parts[eq_idx + 1..].join(" ");
                    let sig_str = raw_sig.replace(' ', "");
                    let parsed_sig = if let (Some(op), Some(cp)) = (sig_str.find('('), sig_str.find(')')) {
                        if op < cp {
                            let name = sig_str[..op].to_string();
                            let params_str = &sig_str[op + 1..cp];
                            let params = if params_str.is_empty() {
                                Vec::new()
                            } else {
                                params_str.split(',').map(|s| s.to_string()).collect()
                            };
                            Ok((name, params))
                        } else {
                            Err("Malformed macro signature parentheses.".to_string())
                        }
                    } else {
                        let tokens: Vec<&str> = parts[1..eq_idx]
                            .iter()
                            .cloned()
                            .filter(|s| !s.is_empty())
                            .collect();
                        if tokens.is_empty() {
                            Err("Usage: deff <name>(<args>) := <formula>".to_string())
                        } else {
                            Ok((
                                tokens[0].to_string(),
                                tokens[1..].iter().map(|s| s.to_string()).collect(),
                            ))
                        }
                    };
                    match parsed_sig {
                        Ok((name, params)) if !name.is_empty() => {
                            match self.inner.define_macro(name.clone(), params, &formula_str) {
                                Ok(()) => output_lines
                                    .push(format!("Macro {} defined (stratification verified).", name)),
                                Err(e) => {
                                    error_msg = Some(e);
                                    success = false;
                                }
                            }
                        }
                        Ok(_) => {
                            error_msg = Some("Usage: deff <name>(<args>) := <formula>".to_string());
                            success = false;
                        }
                        Err(e) => {
                            error_msg = Some(e);
                            success = false;
                        }
                    }
                } else {
                    error_msg = Some("Usage: deff <name>(<args>) := <formula>".to_string());
                    success = false;
                }
            }
            "qed" => match self.inner.finish_proof() {
                Ok(name) => output_lines.push(format!("Proof accepted. Theorem '{}' registered.", name)),
                Err(e) => {
                    error_msg = Some(e);
                    success = false;
                }
            },
            "abort" => {
                self.inner.abort_proof();
                output_lines.push("Proof aborted.".to_string());
            }
            "show_goal" => {
                if let Some(state) = &self.inner.active_state {
                    if let Some(goal) = state.goals.first() {
                        output_lines.push("--- Context ---".to_string());
                        for (name, idx) in &goal.ctx {
                            output_lines.push(format!(
                                "  {} : {}",
                                name,
                                self.inner.format_formula(*idx)
                            ));
                        }
                        output_lines.push("----------------------".to_string());
                        output_lines.push(format!("  {}", self.inner.format_formula(goal.target)));
                    } else {
                        output_lines.push(
                            "No more goals. Proof complete! Type 'qed' to finish.".to_string(),
                        );
                    }
                } else {
                    output_lines.push("No active proof.".to_string());
                }
            }
            "eval" | "eval_strict" | "eval_counting" | "check_strat" => {
                if parts.len() < 2 {
                    error_msg = Some(format!("Usage: {} <formula>", cmd));
                    success = false;
                } else {
                    let formula_str = parts[1..].join(" ");
                    let cfg = match cmd {
                        "eval_strict" => EvalConfig::strict(),
                        "eval_counting" => EvalConfig::counting(),
                        _ => self.inner.eval_config.clone(),
                    };
                    let budget = ResourceBudget::default();
                    let mut parser = Parser::with_macros(
                        &formula_str,
                        &mut self.inner.arena,
                        Some(&self.inner.macros),
                        budget,
                    );
                    match parser.parse_formula() {
                        Ok(root_idx) => match GraphArena::from_formula(
                            &self.inner.arena,
                            root_idx,
                            &cfg,
                            &budget,
                        ) {
                            Ok(mut graph) => {
                                let eval_res = graph.evaluate_topology();
                                let limits = ExecutionLimits::compute_for_graph(&graph);
                                let (max_k, mcm) = match limits {
                                    Some(l) => (l.max_k_iterations, l.mcm),
                                    None => (0, if eval_res.is_ok() { 0.0 } else { -1.0 }),
                                };
                                match eval_res {
                                    Ok((_, actions, _, _)) => output_lines.push(format!(
                                        "Stratification successful. [{}] MCM = {:.2}, Max K-Iterations = {}",
                                        format_verdict_label(&actions),
                                        mcm,
                                        max_k
                                    )),
                                    Err(e) => output_lines.push(format!(
                                        "Extensionality Collision! {}",
                                        e
                                    )),
                                }
                            }
                            Err(e) => {
                                error_msg = Some(e.to_string());
                                success = false;
                            }
                        },
                        Err(e) => {
                            error_msg = Some(e.to_string());
                            success = false;
                        }
                    }
                }
            }
            "schonfinkel" => match self.inner.tactic_schonfinkel() {
                Ok(comb) => output_lines.push(format!("SKI Combinator: {}", comb)),
                Err(e) => {
                    error_msg = Some(e);
                    success = false;
                }
            },
            "sc_cut" => {
                let name = parts.get(1).copied().unwrap_or("x");
                match self.inner.tactic_sc_cut(name) {
                    Ok(()) => output_lines.push(format!(
                        "Strongly Cantorian domain/atom '{}' registered.",
                        name
                    )),
                    Err(e) => {
                        error_msg = Some(e);
                        success = false;
                    }
                }
            }
            // Standard deduction & topological tactics
            _ => {
                let args: Vec<String> = parts[1..].iter().map(|s| s.to_string()).collect();
                let res = match cmd {
                    "intro" => {
                        let name = args.first().cloned().unwrap_or_else(|| "H".to_string());
                        self.inner.tactic_intro(name)
                    }
                    "exact" => {
                        let name = args.first().cloned().unwrap_or_default();
                        self.inner.tactic_exact(&name)
                    }
                    "apply" => {
                        let name = args.first().cloned().unwrap_or_default();
                        self.inner.tactic_apply(&name)
                    }
                    "split" => self.inner.tactic_split(),
                    "left" => self.inner.tactic_left(),
                    "right" => self.inner.tactic_right(),
                    "destruct" => {
                        let name = args.first().cloned().unwrap_or_default();
                        let n1 = args.get(1).cloned().unwrap_or_default();
                        let n2 = args.get(2).cloned().unwrap_or_default();
                        self.inner.tactic_destruct(&name, n1, n2)
                    }
                    "cut" => {
                        let formula_str = args.join(" ");
                        self.inner.tactic_cut(&formula_str)
                    }
                    "stratify" => self.inner.tactic_stratify(),
                    "refl" => self.inner.tactic_refl(),
                    "have" => {
                        let name = args.first().cloned().unwrap_or_else(|| "H".to_string());
                        let formula_str = args.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
                        self.inner.tactic_have(&name, &formula_str)
                    }
                    "collapse_loop" => self.inner.tactic_collapse_loop(),
                    "step" => self.inner.tactic_step(),
                    "simp" => self.inner.tactic_simp(),
                    "rw" | "rewrite" => {
                        let name = args.first().cloned().unwrap_or_default();
                        self.inner.tactic_rw(&name)
                    }
                    "focus_hyp" => {
                        let name = args.first().cloned().unwrap_or_default();
                        self.inner.tactic_focus_hyp(&name)
                    }
                    "defer" => self.inner.tactic_defer(),
                    "elevate" => {
                        let name = args.first().cloned().unwrap_or_default();
                        self.inner.tactic_elevate(&name)
                    }
                    _ => Err(format!("Unknown command or tactic '{}'", cmd)),
                };

                match res {
                    Ok(()) => {
                        if let Some(state) = &self.inner.active_state {
                            if state.goals.is_empty() {
                                output_lines.push(
                                    "No more goals. Proof complete! Type 'qed' to finish."
                                        .to_string(),
                                );
                            }
                        }
                    }
                    Err(e) => {
                        error_msg = Some(e);
                        success = false;
                    }
                }
            }
        }

        let resp = ReplResponse {
            success,
            output_lines,
            state: self.get_formatted_state(),
            error: error_msg,
        };

        serde_wasm_bindgen::to_value(&resp).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn start_proof(&mut self, name: String, target_str: String) -> Result<(), JsValue> {
        let budget = ResourceBudget::default();
        let mut parser = Parser::with_macros(
            &target_str,
            &mut self.inner.arena,
            Some(&self.inner.macros),
            budget,
        );
        let target_idx = parser
            .parse_formula()
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.inner.start_proof(name, target_idx);
        Ok(())
    }

    pub fn define_macro(
        &mut self,
        name: String,
        params: Vec<String>,
        formula_str: String,
    ) -> Result<(), JsValue> {
        self.inner
            .define_macro(name, params, &formula_str)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn get_state_json(&self) -> Result<JsValue, JsValue> {
        let formatted = self.get_formatted_state();
        serde_wasm_bindgen::to_value(&formatted).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Exports the full `ReplSession` (theorems, macros, eval_config, and active proof state)
    /// as a pretty-printed JSON string matching `monist-cli` and `parse-strat`.
    pub fn export_session_json(&self) -> Result<String, JsValue> {
        self.inner
            .to_json_string()
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Restores a previously exported `ReplSession` JSON payload with full arena validation
    /// and returns a `ReplResponse` carrying the restored formatted proof state.
    pub fn import_session_json(&mut self, json: &str) -> Result<JsValue, JsValue> {
        let mut output_lines = Vec::new();
        let mut error_msg = None;
        let mut success = true;

        match monist_seq::itp::ReplSession::from_json_str(json) {
            Ok(loaded) => {
                let thm_count = loaded.theorems.len();
                let macro_count = loaded.macros.len();
                self.inner = loaded;
                output_lines.push(format!(
                    "Session loaded ({} theorem(s), {} macro(s)).",
                    thm_count, macro_count
                ));
            }
            Err(e) => {
                error_msg = Some(e);
                success = false;
            }
        }

        let resp = ReplResponse {
            success,
            output_lines,
            state: self.get_formatted_state(),
            error: error_msg,
        };
        serde_wasm_bindgen::to_value(&resp).map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tactical_challenges_1_through_5_exact_solutions() {
        // Level 1: V in V (Pure NF closed-constant desugaring V#0:0 -> V#1:1 vs raw strict collision)
        let l1_pure = run_detailed_evaluation("V in V", &EvalConfig::default(), false).unwrap();
        assert!(l1_pure.is_stratified);
        assert!(l1_pure.verdict_label.contains("Closed-Constant Desugaring"));
        assert_eq!(l1_pure.nodes.len(), 2);
        assert_eq!(l1_pure.desugar_actions.len(), 2);

        let l1_strict = run_detailed_evaluation("V in V", &EvalConfig::strict(), false).unwrap();
        assert!(!l1_strict.is_stratified);
        assert_eq!(l1_strict.max_k_iterations, 0);

        // Level 2: Russell's Extensionality Trap
        let l2 = run_detailed_evaluation(
            "{x | ~(x in x)} in {x | ~(x in x)}",
            &EvalConfig::default(),
            false,
        )
        .unwrap();
        assert!(!l2.is_stratified);
        assert_eq!(l2.max_k_iterations, 0);
        assert!(l2.nodes.iter().any(|n| n.in_cycle));

        // Level 3: Closed Constant V Inside Comprehension vs Bound Shadowing / Specker
        let l3_valid =
            run_detailed_evaluation("{x | x in V /\\ V in V}", &EvalConfig::default(), false)
                .unwrap();
        assert!(l3_valid.is_stratified);
        let l3_shadowed =
            run_detailed_evaluation("{V | V in V}", &EvalConfig::default(), false).unwrap();
        assert!(!l3_shadowed.is_stratified);
        let l3_specker = run_detailed_evaluation(
            "QPair(p, x, s) /\\ x in s /\\ x in V",
            &EvalConfig::default(),
            false,
        )
        .unwrap();
        assert!(!l3_specker.is_stratified);

        // Axiom of Counting: unstratified induction over n in N (and Specker rejects V in stCan)
        let ind = "{n | n in N /\\ n in A /\\ {n} in B /\\ A = B}";
        assert!(!run_detailed_evaluation(ind, &EvalConfig::default(), false)
            .unwrap()
            .is_stratified);
        assert!(run_detailed_evaluation(ind, &EvalConfig::counting(), false)
            .unwrap()
            .is_stratified);
        assert!(build_eval_config(true, true, "V").is_err());

        // Level 4: Quine Type-Level Ordered Pairs (flat equal depths vs Kuratowski)
        let l4_quine = run_detailed_evaluation(
            "QPair(p, x, y) /\\ QProj1(x, p) /\\ QProj2(y, p)",
            &EvalConfig::default(),
            false,
        )
        .unwrap();
        assert!(l4_quine.is_stratified);
        let depths: Vec<i32> = l4_quine.nodes.iter().filter_map(|n| n.depth).collect();
        assert!(!depths.is_empty());
        assert!(depths.iter().all(|&d| d == depths[0]));

        let l4_kura = run_detailed_evaluation(
            "{{x}, {x, y}} = {{a}, {a, b}}",
            &EvalConfig::default(),
            false,
        )
        .unwrap();
        assert!(l4_kura.is_stratified);

        // Level 5: Strict Stratum Contradiction (x < y /\ y < x)
        let l5 = run_detailed_evaluation("x < y /\\ y < x", &EvalConfig::default(), false).unwrap();
        assert!(!l5.is_stratified);
        assert!(l5.smt_witness.contains(":status unsat"));
        assert!(l5.smt_witness.contains(":negative-cycle"));
    }

    #[test]
    fn test_wasm_session_json_roundtrip_and_single_source_help() {
        let mut s = monist_seq::itp::ReplSession::new();
        let budget = ResourceBudget::default();
        let mut p = Parser::new("(a = b) -> (a = b)", &mut s.arena, budget);
        let idx = p.parse_formula().unwrap();
        s.start_proof("WasmRoundTrip".into(), idx);
        s.tactic_intro("H".into()).unwrap();

        let exported = s.to_json_string().unwrap();
        let mut imported = monist_seq::itp::ReplSession::from_json_str(&exported).unwrap();
        assert!(imported.tactic_exact("H").is_ok());
        assert_eq!(imported.finish_proof().unwrap(), "WasmRoundTrip");
        assert!(!monist_seq::itp::ReplSession::help_lines().is_empty());
    }
}
