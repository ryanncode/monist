use monist_core::ast::{Atomic, Formula, FormulaArena, Var};
use monist_core::budget::ResourceBudget;
use monist_core::graph::{Constraint, EvalConfig, GraphArena, ScopedVar};
use monist_parser::parser::Parser;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Goal {
    pub ctx: Vec<(String, usize)>,
    pub target: usize,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProofState {
    pub goals: Vec<Goal>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct ReplSession {
    pub arena: FormulaArena,
    pub active_state: Option<ProofState>,
    #[serde(default)]
    pub active_theorem_name: Option<String>,
    #[serde(default)]
    pub active_theorem_target: Option<usize>,
    pub theorems: Vec<(String, usize)>,
    pub macros: std::collections::HashMap<String, (Vec<String>, usize)>,
    #[serde(default)]
    pub eval_config: EvalConfig,
}

impl Default for ReplSession {
    fn default() -> Self {
        Self::new()
    }
}

impl ReplSession {
    pub fn new() -> Self {
        Self {
            arena: FormulaArena::new(),
            active_state: None,
            active_theorem_name: None,
            active_theorem_target: None,
            theorems: Vec::new(),
            macros: std::collections::HashMap::new(),
            eval_config: EvalConfig::default(),
        }
    }

    pub fn define_macro(&mut self, name: String, params: Vec<String>, formula_str: &str) -> Result<(), String> {
        let budget = ResourceBudget::default();
        let mut parser = Parser::with_macros(formula_str, &mut self.arena, Some(&self.macros), budget);
        let root_idx = parser.parse_formula().map_err(|e| e.to_string())?;
        // Verify macro body is stratifiable (parity with parse-strat `deff`)
        GraphArena::evaluate_formula_with_config(&self.arena, root_idx, &self.eval_config, &budget)
            .map_err(|e| format!("Failed to stratify macro '{}': {}", name, e))?;
        self.macros.insert(name, (params, root_idx));
        Ok(())
    }

    pub fn start_proof(&mut self, name: String, target: usize) {
        let goal = Goal {
            ctx: self.theorems.clone(),
            target,
        };
        self.active_theorem_name = Some(name);
        self.active_theorem_target = Some(target);
        self.active_state = Some(ProofState { goals: vec![goal] });
    }

    /// Completes the active proof, registers the theorem in `self.theorems`, and clears active state.
    pub fn finish_proof(&mut self) -> Result<String, String> {
        let state = self.active_state.as_ref().ok_or("No active proof to finish.")?;
        if !state.goals.is_empty() {
            return Err(format!(
                "Cannot finish proof: {} goal(s) remaining.",
                state.goals.len()
            ));
        }
        let name = self
            .active_theorem_name
            .take()
            .unwrap_or_else(|| "unnamed_theorem".to_string());
        if let Some(root) = self.active_theorem_target.take() {
            self.theorems.push((name.clone(), root));
        }
        self.active_state = None;
        Ok(name)
    }

    pub fn abort_proof(&mut self) {
        self.active_state = None;
        self.active_theorem_name = None;
        self.active_theorem_target = None;
    }

    /// Canonical single-source REPL help text shared across `monist-cli`, `monist-wasm`,
    /// and the web console (synced 1-to-1 with `nf-sketches/parse-strat`).
    pub fn help_lines() -> Vec<String> {
        [
            "Logical Operators Syntax:",
            "  -> | →                        Implication",
            "  <-> | ↔                       IFF (If and only if)",
            "  forall | ∀                    Universal Quantifier (. or ,)",
            "  exists | ∃                    Existential Quantifier (. or ,)",
            "  /\\ | & | ∧                    Conjunction (AND)",
            "  \\/ | ∨                        Disjunction (OR)",
            "  ~ | ¬                         Negation (NOT)",
            "  e | in | ∈                    Set Membership (e.g., x in y)",
            "  subset | ⊆                    Set Inclusion (e.g., A subset B)",
            "  = / <                         Equality / Strict Stratum Order",
            "  {x | P} / {a, b}              Comprehension / Finite Set Literal",
            "  QPair(p, x, y), QProj1/2      Quine Flat Ordered Pair",
            "",
            "Session & Proof Management:",
            "  help                          Show this help message",
            "  save_session [file]           Save current session to JSON",
            "  load_session [file]           Load a saved session from JSON",
            "  theorem <name> <formula>      Start a new proof goal",
            "  assume <name> <formula>       Add a named axiom",
            "  deff <name>(<args>) := <form> Define a verified stratifiable macro",
            "  show_goal                     Show the current goal state",
            "  qed                           Complete and register verified proof",
            "  abort                         Abort current proof",
            "  eval <formula>                Evaluate under pure NF closed-constant desugaring (V, Empty)",
            "  eval_strict <formula>         Evaluate under raw un-desugared Quine NF syntax",
            "  eval_counting <formula>       Evaluate under NF + Axiom of Counting (N stCan)",
            "  check_strat <formula>         Certify weak stratification",
            "  exit | quit                   Exit CLI REPL",
            "",
            "Deduction & Topological Tactics (20):",
            "  intro [name]                  Introduce implication premise or universal var",
            "  exact <name>                  Close matching goal (alpha-eq)",
            "  apply <name>                  Backward chaining on implication",
            "  split                         Split conjunction into subgoals",
            "  left / right                  Select disjunction branch",
            "  destruct <name> [n1] [n2]     Deconstruct conjunction or disjunction",
            "  rw | rewrite <name>           Equality rewrite substitution",
            "  refl                          Sound congruence closure on positive ctx equalities",
            "  simp                          Normalize negations in target & context",
            "  have <name> <formula>         Assert intermediate lemma",
            "  cut <formula>                 Topologically-gated cut (intercepts collisions)",
            "  focus_hyp <name>              Move hypothesis to top of context",
            "  defer                         Rotate active goal to end of queue",
            "  stratify                      Certify weak stratification (closes admissibility goals)",
            "  elevate [var]                 Apply Forster T-functor shift (x ↦ x_iota)",
            "  collapse_loop                 Soundly contract positive ctx equality SCCs",
            "  sc_cut <name>                 Register Strongly Cantorian domain/atom (rejects V per Specker)",
            "  schonfinkel                   Compile target to SKI combinator term",
            "  step [formula]                Execute geometric check on active target or formula",
        ]
        .into_iter()
        .map(String::from)
        .collect()
    }

    /// Validates that every arena formula reference stored in theorems, macros, and active
    /// proof goals points to a valid index in `self.arena`.
    pub fn validate_arena_indices(&self) -> Result<(), String> {
        let check = |idx: usize, label: &str| -> Result<(), String> {
            if self.arena.get(idx).is_none() {
                Err(format!("Invalid formula index {} in {}", idx, label))
            } else {
                Ok(())
            }
        };
        for (name, idx) in &self.theorems {
            check(*idx, &format!("theorem '{}'", name))?;
        }
        for (name, (_, idx)) in &self.macros {
            check(*idx, &format!("macro '{}'", name))?;
        }
        if let Some(target_idx) = self.active_theorem_target {
            check(target_idx, "active_theorem_target")?;
        }
        if let Some(state) = &self.active_state {
            for (gi, goal) in state.goals.iter().enumerate() {
                check(goal.target, &format!("goal[{}].target", gi))?;
                for (hname, hidx) in &goal.ctx {
                    check(*hidx, &format!("goal[{}].ctx['{}']", gi, hname))?;
                }
            }
        }
        Ok(())
    }

    pub fn to_json_string(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| format!("Failed to serialize session: {}", e))
    }

    pub fn from_json_str(json: &str) -> Result<Self, String> {
        let session: Self =
            serde_json::from_str(json).map_err(|e| format!("Failed to deserialize session: {}", e))?;
        session.validate_arena_indices()?;
        Ok(session)
    }

    fn subst_bound_var(arena: &mut FormulaArena, root: usize, target_bound: usize, replacement: &Var) -> usize {
        let formula = match arena.get(root) {
            Some(f) => f.clone(),
            None => return root,
        };

        let map_var = |v: &Var| -> Var {
            match v {
                Var::Bound(idx) if *idx == target_bound => replacement.clone(),
                Var::Bound(idx) if *idx > target_bound => Var::Bound(*idx - 1),
                _ => v.clone(),
            }
        };

        match formula {
            Formula::Atom(mut atomic) => {
                match &mut atomic {
                    Atomic::Eq(v1, v2)
                    | Atomic::Mem(v1, v2)
                    | Atomic::Lt(v1, v2)
                    | Atomic::QProj1(v1, v2)
                    | Atomic::QProj2(v1, v2) => {
                        *v1 = map_var(v1);
                        *v2 = map_var(v2);
                    }
                    Atomic::QPair(v1, v2, v3) | Atomic::App(v1, v2, v3) | Atomic::Lam(v1, v2, v3) => {
                        *v1 = map_var(v1);
                        *v2 = map_var(v2);
                        *v3 = map_var(v3);
                    }
                }
                arena.add(Formula::Atom(atomic))
            }
            Formula::Neg(i) => {
                let ni = Self::subst_bound_var(arena, i, target_bound, replacement);
                arena.add(Formula::Neg(ni))
            }
            Formula::Conj(l, r) => {
                let nl = Self::subst_bound_var(arena, l, target_bound, replacement);
                let nr = Self::subst_bound_var(arena, r, target_bound, replacement);
                arena.add(Formula::Conj(nl, nr))
            }
            Formula::Disj(l, r) => {
                let nl = Self::subst_bound_var(arena, l, target_bound, replacement);
                let nr = Self::subst_bound_var(arena, r, target_bound, replacement);
                arena.add(Formula::Disj(nl, nr))
            }
            Formula::Impl(l, r) => {
                let nl = Self::subst_bound_var(arena, l, target_bound, replacement);
                let nr = Self::subst_bound_var(arena, r, target_bound, replacement);
                arena.add(Formula::Impl(nl, nr))
            }
            Formula::Univ(d, n, inner) => {
                let ninner = Self::subst_bound_var(arena, inner, target_bound + 1, replacement);
                arena.add(Formula::Univ(d, n, ninner))
            }
            Formula::Exist(d, n, inner) => {
                let ninner = Self::subst_bound_var(arena, inner, target_bound + 1, replacement);
                arena.add(Formula::Exist(d, n, ninner))
            }
            Formula::Comp(d, n, inner) => {
                let ninner = Self::subst_bound_var(arena, inner, target_bound + 1, replacement);
                arena.add(Formula::Comp(d, n, ninner))
            }
        }
    }

    /// Structural alpha-equivalence across all Formula variants (including `Exist`),
    /// ignoring binder display names and internal scope IDs.
    pub fn alpha_eq(arena: &FormulaArena, idx1: usize, idx2: usize) -> bool {
        if idx1 == idx2 {
            return true;
        }
        let f1 = match arena.get(idx1) {
            Some(f) => f,
            None => return false,
        };
        let f2 = match arena.get(idx2) {
            Some(f) => f,
            None => return false,
        };

        match (f1, f2) {
            (Formula::Atom(a1), Formula::Atom(a2)) => a1 == a2,
            (Formula::Neg(i1), Formula::Neg(i2)) => Self::alpha_eq(arena, *i1, *i2),
            (Formula::Conj(l1, r1), Formula::Conj(l2, r2)) => {
                Self::alpha_eq(arena, *l1, *l2) && Self::alpha_eq(arena, *r1, *r2)
            }
            (Formula::Disj(l1, r1), Formula::Disj(l2, r2)) => {
                Self::alpha_eq(arena, *l1, *l2) && Self::alpha_eq(arena, *r1, *r2)
            }
            (Formula::Impl(l1, r1), Formula::Impl(l2, r2)) => {
                Self::alpha_eq(arena, *l1, *l2) && Self::alpha_eq(arena, *r1, *r2)
            }
            (Formula::Univ(_, _, i1), Formula::Univ(_, _, i2)) => Self::alpha_eq(arena, *i1, *i2),
            (Formula::Exist(_, _, i1), Formula::Exist(_, _, i2)) => Self::alpha_eq(arena, *i1, *i2),
            (Formula::Comp(_, _, i1), Formula::Comp(_, _, i2)) => Self::alpha_eq(arena, *i1, *i2),
            _ => false,
        }
    }

    /// Extracts ONLY top-level positive equality hypotheses (`a = b` and positive conjunctions).
    /// Never extracts equalities from negations, disjunctions, implications, or membership atoms.
    fn collect_positive_eqs(arena: &FormulaArena, idx: usize, out: &mut Vec<(Var, Var)>) {
        if let Some(f) = arena.get(idx) {
            match f {
                Formula::Atom(Atomic::Eq(a, b)) => out.push((a.clone(), b.clone())),
                Formula::Conj(l, r) => {
                    Self::collect_positive_eqs(arena, *l, out);
                    Self::collect_positive_eqs(arena, *r, out);
                }
                _ => {}
            }
        }
    }

    fn positive_eq_graph(arena: &FormulaArena, ctx: &[(String, usize)]) -> GraphArena {
        let mut eq_pairs = Vec::new();
        for (_, hyp_idx) in ctx {
            Self::collect_positive_eqs(arena, *hyp_idx, &mut eq_pairs);
        }
        let mut constraints = Vec::with_capacity(eq_pairs.len() * 2);
        for (a, b) in eq_pairs {
            let sa = ScopedVar(a, 0);
            let sb = ScopedVar(b, 0);
            constraints.push(Constraint {
                v1: sa.clone(),
                v2: sb.clone(),
                weight: 0,
                in_comp: false,
                directed: false,
            });
            constraints.push(Constraint {
                v1: sb,
                v2: sa,
                weight: 0,
                in_comp: false,
                directed: false,
            });
        }
        GraphArena::from_constraints(&constraints)
    }

    pub fn tactic_intro(&mut self, name: String) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let mut current_goal = state.goals.remove(0);
        let target_formula = self
            .arena
            .get(current_goal.target)
            .ok_or("Target formula not found in arena")?
            .clone();

        match target_formula {
            Formula::Impl(p, q) => {
                current_goal.ctx.insert(0, (name, p));
                current_goal.target = q;
                state.goals.insert(0, current_goal);
                Ok(())
            }
            Formula::Univ(_, _, p) => {
                let instantiated = Self::subst_bound_var(&mut self.arena, p, 0, &Var::Free(name));
                current_goal.target = instantiated;
                state.goals.insert(0, current_goal);
                Ok(())
            }
            _ => {
                state.goals.insert(0, current_goal);
                Err("intro: goal is not an implication or universal quantifier.".to_string())
            }
        }
    }

    pub fn tactic_exact(&mut self, name: &str) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let current_goal = &state.goals[0];
        let hyp = current_goal.ctx.iter().find(|(n, _)| n == name);

        if let Some((_, hyp_idx)) = hyp {
            if Self::alpha_eq(&self.arena, *hyp_idx, current_goal.target) {
                state.goals.remove(0);
                Ok(())
            } else {
                Err(format!("exact: hypothesis {} does not match goal.", name))
            }
        } else {
            Err(format!("exact: hypothesis {} not found.", name))
        }
    }

    pub fn tactic_apply(&mut self, name: &str) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let mut current_goal = state.goals.remove(0);
        let hyp = current_goal.ctx.iter().find(|(n, _)| n == name).map(|(_, i)| *i);

        if let Some(hyp_idx) = hyp {
            let hyp_formula = self.arena.get(hyp_idx).ok_or("Invalid hypothesis node")?.clone();
            if let Formula::Impl(p, q) = hyp_formula {
                if Self::alpha_eq(&self.arena, q, current_goal.target) {
                    current_goal.target = p;
                    state.goals.insert(0, current_goal);
                    Ok(())
                } else {
                    state.goals.insert(0, current_goal);
                    Err(format!("apply: conclusion of {} does not match goal.", name))
                }
            } else {
                state.goals.insert(0, current_goal);
                Err(format!("apply: hypothesis {} is not an implication.", name))
            }
        } else {
            state.goals.insert(0, current_goal);
            Err(format!("apply: hypothesis {} not found.", name))
        }
    }

    pub fn tactic_split(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let current_goal = state.goals.remove(0);
        let target_formula = self.arena.get(current_goal.target).ok_or("Invalid target node")?.clone();

        if let Formula::Conj(p, q) = target_formula {
            let mut g1 = current_goal.clone();
            let mut g2 = current_goal;
            g1.target = p;
            g2.target = q;
            state.goals.insert(0, g2);
            state.goals.insert(0, g1);
            Ok(())
        } else {
            state.goals.insert(0, current_goal);
            Err("split: goal is not a conjunction.".to_string())
        }
    }

    pub fn tactic_left(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let mut current_goal = state.goals.remove(0);
        let target_formula = self.arena.get(current_goal.target).ok_or("Invalid target node")?.clone();

        if let Formula::Disj(p, _) = target_formula {
            current_goal.target = p;
            state.goals.insert(0, current_goal);
            Ok(())
        } else {
            state.goals.insert(0, current_goal);
            Err("left: goal is not a disjunction.".to_string())
        }
    }

    pub fn tactic_right(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let mut current_goal = state.goals.remove(0);
        let target_formula = self.arena.get(current_goal.target).ok_or("Invalid target node")?.clone();

        if let Formula::Disj(_, q) = target_formula {
            current_goal.target = q;
            state.goals.insert(0, current_goal);
            Ok(())
        } else {
            state.goals.insert(0, current_goal);
            Err("right: goal is not a disjunction.".to_string())
        }
    }

    pub fn tactic_destruct(&mut self, name: &str, n1: String, n2: String) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let name1 = if n1.is_empty() { format!("{}_1", name) } else { n1 };
        let name2 = if n2.is_empty() { format!("{}_2", name) } else { n2 };

        let mut current_goal = state.goals.remove(0);
        let hyp_idx_opt = current_goal.ctx.iter().position(|(n, _)| n == name);

        if let Some(hyp_pos) = hyp_idx_opt {
            let hyp_idx = current_goal.ctx[hyp_pos].1;
            let hyp_formula = self.arena.get(hyp_idx).ok_or("Invalid hypothesis node")?.clone();

            match hyp_formula {
                Formula::Conj(p, q) => {
                    current_goal.ctx.remove(hyp_pos);
                    current_goal.ctx.insert(0, (name2, q));
                    current_goal.ctx.insert(0, (name1, p));
                    state.goals.insert(0, current_goal);
                    Ok(())
                }
                Formula::Disj(p, q) => {
                    current_goal.ctx.remove(hyp_pos);
                    let mut g1 = current_goal.clone();
                    let mut g2 = current_goal;
                    g1.ctx.insert(0, (name1, p));
                    g2.ctx.insert(0, (name2, q));
                    state.goals.insert(0, g2);
                    state.goals.insert(0, g1);
                    Ok(())
                }
                _ => {
                    state.goals.insert(0, current_goal);
                    Err(format!(
                        "destruct: hypothesis {} is not a conjunction or disjunction.",
                        name
                    ))
                }
            }
        } else {
            state.goals.insert(0, current_goal);
            Err(format!("destruct: hypothesis {} not found.", name))
        }
    }

    /// Topologically-gated cut tactic (1-to-1 parity with `parse-strat::cutTacticWithConfig`):
    /// Verifies stratification of `formula_str` first (intercepting Extensionality Collisions),
    /// then introduces `"Cut" : f` for the current goal first, followed by subgoal `⊢ f`.
    pub fn tactic_cut(&mut self, formula_str: &str) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let budget = ResourceBudget::default();
        let mut parser = Parser::with_macros(formula_str, &mut self.arena, Some(&self.macros), budget);
        let parsed_idx = parser.parse_formula().map_err(|e| e.to_string())?;

        // Topologically gate the cut formula before splitting goals
        GraphArena::evaluate_formula_with_config(&self.arena, parsed_idx, &self.eval_config, &budget)
            .map_err(|e| format!("Extensionality Collision! {}", e))?;

        let current_goal = state.goals.remove(0);

        let mut g1 = current_goal.clone();
        g1.target = parsed_idx;

        let mut g2 = current_goal;
        g2.ctx.insert(0, ("Cut".to_string(), parsed_idx));

        // g2 (using Cut) first, then g1 (proving Cut) — matching parse-strat
        state.goals.insert(0, g1);
        state.goals.insert(0, g2);

        Ok(())
    }

    fn is_admissibility_goal(&self, idx: usize) -> bool {
        match self.arena.get(idx) {
            Some(Formula::Comp(_, _, _)) => true,
            Some(Formula::Atom(Atomic::Eq(a, b))) => a == b,
            Some(Formula::Atom(Atomic::Mem(Var::Free(x), Var::Free(y)))) => {
                (self.eval_config.closed_constants.iter().any(|c| c == x)
                    && self.eval_config.closed_constants.iter().any(|c| c == y))
                    || self.eval_config.stcan_vars.iter().any(|v| v == x)
                    || self.eval_config.stcan_vars.iter().any(|v| v == y)
            }
            _ => false,
        }
    }

    /// Sound stratification oracle tactic (1-to-1 parity with `parse-strat::stratifyTacticWithConfig`):
    /// Certifies weak stratification of `ctx ∧ target` under `self.eval_config`.
    /// Closes the goal ONLY for admissibility goals (`{x | P}`, `x = x`, declared SC `V ∈ V`);
    /// leaves general logical propositions open so false formulas cannot be proved via `stratify`.
    pub fn tactic_stratify(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let current_goal = state.goals[0].clone();
        let budget = ResourceBudget::default();

        // Build conjunctive formula (ctx ∧ target) to evaluate holistically
        let mut full_idx = current_goal.target;
        for (_, hyp_idx) in &current_goal.ctx {
            full_idx = self.arena.add(Formula::Conj(*hyp_idx, full_idx));
        }

        let mut graph = GraphArena::from_formula(&self.arena, full_idx, &self.eval_config, &budget)
            .map_err(|e| e.to_string())?;

        match graph.evaluate_topology() {
            Ok(_) => {
                if self.is_admissibility_goal(current_goal.target) {
                    if let Some(st) = self.active_state.as_mut() {
                        st.goals.remove(0);
                    }
                }
                Ok(())
            }
            Err(e) => Err(format!("stratify failed: {}", e)),
        }
    }

    /// Sound equality congruence closure via 0-weight Tarjan SCCs strictly over
    /// positive equality hypotheses in `current_goal.ctx`.
    pub fn tactic_refl(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let current_goal = &state.goals[0];
        let target_formula = self.arena.get(current_goal.target).ok_or("Invalid target node")?.clone();

        let (x, y) = match target_formula {
            Formula::Atom(Atomic::Eq(a, b)) => (a, b),
            _ => return Err("refl: target is not an equality.".to_string()),
        };

        if x == y {
            state.goals.remove(0);
            return Ok(());
        }

        let graph = Self::positive_eq_graph(&self.arena, &current_goal.ctx);
        let sccs = graph.tarjan_scc();

        let sx = ScopedVar(x, 0);
        let sy = ScopedVar(y, 0);

        if let (Some(&i), Some(&j)) = (graph.var_to_idx.get(&sx), graph.var_to_idx.get(&sy)) {
            if sccs.iter().any(|scc| scc.contains(&i) && scc.contains(&j)) {
                state.goals.remove(0);
                return Ok(());
            }
        }

        Err("refl: equality not provable from positive context equalities.".to_string())
    }

    pub fn tactic_have(&mut self, name: &str, formula_str: &str) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let mut parser = Parser::with_macros(
            formula_str,
            &mut self.arena,
            Some(&self.macros),
            ResourceBudget::default(),
        );
        let parsed_idx = parser.parse_formula().map_err(|e| e.to_string())?;

        let current_goal = state.goals.remove(0);

        let mut new_goal1 = current_goal.clone();
        new_goal1.target = parsed_idx;

        let mut new_goal2 = current_goal;
        new_goal2.ctx.insert(0, (name.to_string(), parsed_idx));

        state.goals.insert(0, new_goal2);
        state.goals.insert(0, new_goal1);

        Ok(())
    }

    fn map_var_free(v: &Var, target: &Var, replacement: &Var) -> Var {
        if v == target {
            replacement.clone()
        } else {
            v.clone()
        }
    }

    pub fn subst_var(arena: &mut FormulaArena, root: usize, target: &Var, replacement: &Var) -> usize {
        let formula = match arena.get(root) {
            Some(f) => f.clone(),
            None => return root,
        };

        match formula {
            Formula::Atom(mut atomic) => {
                match &mut atomic {
                    Atomic::Eq(v1, v2)
                    | Atomic::Mem(v1, v2)
                    | Atomic::Lt(v1, v2)
                    | Atomic::QProj1(v1, v2)
                    | Atomic::QProj2(v1, v2) => {
                        *v1 = Self::map_var_free(v1, target, replacement);
                        *v2 = Self::map_var_free(v2, target, replacement);
                    }
                    Atomic::QPair(v1, v2, v3) | Atomic::App(v1, v2, v3) | Atomic::Lam(v1, v2, v3) => {
                        *v1 = Self::map_var_free(v1, target, replacement);
                        *v2 = Self::map_var_free(v2, target, replacement);
                        *v3 = Self::map_var_free(v3, target, replacement);
                    }
                }
                arena.add(Formula::Atom(atomic))
            }
            Formula::Neg(i) => {
                let ni = Self::subst_var(arena, i, target, replacement);
                arena.add(Formula::Neg(ni))
            }
            Formula::Conj(l, r) => {
                let nl = Self::subst_var(arena, l, target, replacement);
                let nr = Self::subst_var(arena, r, target, replacement);
                arena.add(Formula::Conj(nl, nr))
            }
            Formula::Disj(l, r) => {
                let nl = Self::subst_var(arena, l, target, replacement);
                let nr = Self::subst_var(arena, r, target, replacement);
                arena.add(Formula::Disj(nl, nr))
            }
            Formula::Impl(l, r) => {
                let nl = Self::subst_var(arena, l, target, replacement);
                let nr = Self::subst_var(arena, r, target, replacement);
                arena.add(Formula::Impl(nl, nr))
            }
            Formula::Univ(d, n, inner) => {
                let ninner = Self::subst_var(arena, inner, target, replacement);
                arena.add(Formula::Univ(d, n, ninner))
            }
            Formula::Exist(d, n, inner) => {
                let ninner = Self::subst_var(arena, inner, target, replacement);
                arena.add(Formula::Exist(d, n, ninner))
            }
            Formula::Comp(d, n, inner) => {
                let ninner = Self::subst_var(arena, inner, target, replacement);
                arena.add(Formula::Comp(d, n, ninner))
            }
        }
    }

    /// Sound 0-weight SCC contraction using ONLY positive context equalities
    /// (never contracts unproved equalities from `current_goal.target`).
    pub fn tactic_collapse_loop(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        let current_goal = &mut state.goals[0];
        let graph = Self::positive_eq_graph(&self.arena, &current_goal.ctx);
        let sccs = graph.tarjan_scc();

        for scc in &sccs {
            if scc.len() > 1 {
                let rep_idx = *scc.iter().min().unwrap();
                let rep_var = graph.vars[rep_idx].0.clone();
                for &v_idx in scc {
                    if v_idx != rep_idx {
                        let old_var = graph.vars[v_idx].0.clone();
                        current_goal.target =
                            Self::subst_var(&mut self.arena, current_goal.target, &old_var, &rep_var);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn tactic_schonfinkel(&mut self) -> Result<String, String> {
        let state = self.active_state.as_ref().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        let current_goal = &state.goals[0];
        let budget = ResourceBudget::default();
        GraphArena::evaluate_formula_with_config(&self.arena, current_goal.target, &self.eval_config, &budget)
            .map_err(|_| "schonfinkel: target contains an unstratifiable Extensionality Collision.".to_string())?;
        let mut compiler = monist_comb::compile::Compiler::new(&self.arena);
        let comb = compiler.compile(current_goal.target);
        Ok(format!("{:?}", comb))
    }

    pub fn tactic_step(&mut self) -> Result<(), String> {
        let state = self.active_state.as_ref().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        let current_goal = &state.goals[0];
        let budget = ResourceBudget::default();
        let mut graph = GraphArena::from_formula(&self.arena, current_goal.target, &self.eval_config, &budget)
            .map_err(|e| e.to_string())?;
        match graph.evaluate_topology() {
            Ok(_) => Ok(()),
            Err(e) => Err(format!("step: negative-weight cycle detected: {}", e)),
        }
    }

    fn simp_formula(arena: &mut FormulaArena, idx: usize) -> usize {
        let f = match arena.get(idx) {
            Some(f) => f.clone(),
            None => return idx,
        };
        match f {
            Formula::Neg(inner) => {
                let inner_f = match arena.get(inner) {
                    Some(f) => f.clone(),
                    None => return idx,
                };
                match inner_f {
                    Formula::Neg(p) => Self::simp_formula(arena, p),
                    Formula::Conj(p, q) => {
                        let np = arena.add(Formula::Neg(p));
                        let nq = arena.add(Formula::Neg(q));
                        let snp = Self::simp_formula(arena, np);
                        let snq = Self::simp_formula(arena, nq);
                        arena.add(Formula::Disj(snp, snq))
                    }
                    Formula::Disj(p, q) => {
                        let np = arena.add(Formula::Neg(p));
                        let nq = arena.add(Formula::Neg(q));
                        let snp = Self::simp_formula(arena, np);
                        let snq = Self::simp_formula(arena, nq);
                        arena.add(Formula::Conj(snp, snq))
                    }
                    Formula::Impl(p, q) => {
                        let nq = arena.add(Formula::Neg(q));
                        let sp = Self::simp_formula(arena, p);
                        let snq = Self::simp_formula(arena, nq);
                        arena.add(Formula::Conj(sp, snq))
                    }
                    Formula::Univ(s, name, p) => {
                        let np = arena.add(Formula::Neg(p));
                        let snp = Self::simp_formula(arena, np);
                        arena.add(Formula::Exist(s, name, snp))
                    }
                    Formula::Exist(s, name, p) => {
                        let np = arena.add(Formula::Neg(p));
                        let snp = Self::simp_formula(arena, np);
                        arena.add(Formula::Univ(s, name, snp))
                    }
                    _ => {
                        let si = Self::simp_formula(arena, inner);
                        arena.add(Formula::Neg(si))
                    }
                }
            }
            Formula::Conj(p, q) => {
                let sp = Self::simp_formula(arena, p);
                let sq = Self::simp_formula(arena, q);
                arena.add(Formula::Conj(sp, sq))
            }
            Formula::Disj(p, q) => {
                let sp = Self::simp_formula(arena, p);
                let sq = Self::simp_formula(arena, q);
                arena.add(Formula::Disj(sp, sq))
            }
            Formula::Impl(p, q) => {
                let sp = Self::simp_formula(arena, p);
                let sq = Self::simp_formula(arena, q);
                arena.add(Formula::Impl(sp, sq))
            }
            Formula::Univ(s, name, p) => {
                let sp = Self::simp_formula(arena, p);
                arena.add(Formula::Univ(s, name, sp))
            }
            Formula::Exist(s, name, p) => {
                let sp = Self::simp_formula(arena, p);
                arena.add(Formula::Exist(s, name, sp))
            }
            Formula::Comp(s, name, p) => {
                let sp = Self::simp_formula(arena, p);
                arena.add(Formula::Comp(s, name, sp))
            }
            _ => idx,
        }
    }

    pub fn tactic_simp(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        let current_goal = &mut state.goals[0];
        for (_, hyp_idx) in &mut current_goal.ctx {
            *hyp_idx = Self::simp_formula(&mut self.arena, *hyp_idx);
        }
        current_goal.target = Self::simp_formula(&mut self.arena, current_goal.target);
        Ok(())
    }

    pub fn tactic_rw(&mut self, name: &str) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        let current_goal = &mut state.goals[0];
        let hyp = current_goal.ctx.iter().find(|(n, _)| n == name).map(|(_, i)| *i);
        if let Some(hyp_idx) = hyp {
            let hyp_formula = self.arena.get(hyp_idx).ok_or("Invalid hypothesis node")?.clone();
            if let Formula::Atom(Atomic::Eq(x, y)) = hyp_formula {
                current_goal.target = Self::subst_var(&mut self.arena, current_goal.target, &x, &y);
                Ok(())
            } else {
                Err(format!("rewrite: hypothesis {} is not an equality.", name))
            }
        } else {
            Err(format!("rewrite: hypothesis {} not found.", name))
        }
    }

    pub fn tactic_focus_hyp(&mut self, name: &str) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        let mut current_goal = state.goals.remove(0);
        if let Some(idx) = current_goal.ctx.iter().position(|(n, _)| n == name) {
            let hyp = current_goal.ctx.remove(idx);
            current_goal.ctx.insert(0, hyp);
            state.goals.insert(0, current_goal);
            Ok(())
        } else {
            state.goals.insert(0, current_goal);
            Err(format!("focus_hyp: hypothesis {} not found.", name))
        }
    }

    pub fn tactic_defer(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        if state.goals.len() == 1 {
            return Err("Only one active goal.".to_string());
        }
        let goal = state.goals.remove(0);
        state.goals.push(goal);
        Ok(())
    }

    /// Focuses goal at `idx` by moving it to the front of `goals`.
    pub fn focus_goal(&mut self, idx: usize) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if idx >= state.goals.len() {
            return Err(format!("Goal index {} out of range.", idx));
        }
        if idx > 0 {
            let g = state.goals.remove(idx);
            state.goals.insert(0, g);
        }
        Ok(())
    }

    fn elevate_var(v: &Var, target_name: &str) -> Var {
        match v {
            Var::Free(s) => {
                if target_name.is_empty() || s == target_name {
                    Var::Free(format!("{}_iota", s))
                } else {
                    Var::Free(s.clone())
                }
            }
            Var::Bound(n) => Var::Bound(*n),
            Var::ConstOcc(c, i) => Var::ConstOcc(c.clone(), *i),
            Var::StCanFree(s, i) => Var::StCanFree(s.clone(), *i),
            Var::StCanBound(k, i) => Var::StCanBound(*k, *i),
        }
    }

    fn elevate_formula(arena: &mut FormulaArena, idx: usize, target_name: &str) -> usize {
        let f = match arena.get(idx) {
            Some(f) => f.clone(),
            None => return idx,
        };
        match f {
            Formula::Atom(mut a) => {
                match &mut a {
                    Atomic::Eq(v1, v2)
                    | Atomic::Mem(v1, v2)
                    | Atomic::Lt(v1, v2)
                    | Atomic::QProj1(v1, v2)
                    | Atomic::QProj2(v1, v2) => {
                        *v1 = Self::elevate_var(v1, target_name);
                        *v2 = Self::elevate_var(v2, target_name);
                    }
                    Atomic::QPair(v1, v2, v3) | Atomic::App(v1, v2, v3) | Atomic::Lam(v1, v2, v3) => {
                        *v1 = Self::elevate_var(v1, target_name);
                        *v2 = Self::elevate_var(v2, target_name);
                        *v3 = Self::elevate_var(v3, target_name);
                    }
                }
                arena.add(Formula::Atom(a))
            }
            Formula::Neg(i) => {
                let ni = Self::elevate_formula(arena, i, target_name);
                arena.add(Formula::Neg(ni))
            }
            Formula::Conj(l, r) => {
                let nl = Self::elevate_formula(arena, l, target_name);
                let nr = Self::elevate_formula(arena, r, target_name);
                arena.add(Formula::Conj(nl, nr))
            }
            Formula::Disj(l, r) => {
                let nl = Self::elevate_formula(arena, l, target_name);
                let nr = Self::elevate_formula(arena, r, target_name);
                arena.add(Formula::Disj(nl, nr))
            }
            Formula::Impl(l, r) => {
                let nl = Self::elevate_formula(arena, l, target_name);
                let nr = Self::elevate_formula(arena, r, target_name);
                arena.add(Formula::Impl(nl, nr))
            }
            Formula::Univ(d, n, inner) => {
                let ninner = Self::elevate_formula(arena, inner, target_name);
                arena.add(Formula::Univ(d, n, ninner))
            }
            Formula::Exist(d, n, inner) => {
                let ninner = Self::elevate_formula(arena, inner, target_name);
                arena.add(Formula::Exist(d, n, ninner))
            }
            Formula::Comp(d, n, inner) => {
                let ninner = Self::elevate_formula(arena, inner, target_name);
                arena.add(Formula::Comp(d, n, ninner))
            }
        }
    }

    pub fn tactic_elevate(&mut self, name: &str) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        let current_goal = &mut state.goals[0];
        current_goal.target = Self::elevate_formula(&mut self.arena, current_goal.target, name);
        Ok(())
    }

    /// Strongly Cantorian domain/atom cut: registers a genuinely Strongly Cantorian domain
    /// or nominal atom (e.g. `N` under Rosser's Axiom of Counting, or singleton-fixed atom `Omega`).
    /// Explicitly rejects `"V"` per Specker's theorem (`|V| > |P_1(V)|`).
    pub fn tactic_sc_cut(&mut self, var_name: &str) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        if var_name == "V" {
            return Err(
                "Specker's theorem: Universal Set V is provably non-Cantorian and cannot be registered via sc_cut."
                    .to_string(),
            );
        }
        if !self.eval_config.stcan_domains.iter().any(|d| d == var_name) {
            self.eval_config.stcan_domains.push(var_name.to_string());
        }
        if !self.eval_config.stcan_vars.iter().any(|v| v == var_name) {
            self.eval_config.stcan_vars.push(var_name.to_string());
        }
        let current_goal = &mut state.goals[0];
        let hyp_name = format!("STCAN_{}", var_name);
        if !current_goal.ctx.iter().any(|(n, _)| n == &hyp_name) {
            let v = Var::Free(var_name.to_string());
            let stcan_marker = self.arena.add(Formula::Atom(Atomic::Eq(v.clone(), v)));
            current_goal.ctx.insert(0, (hyp_name, stcan_marker));
        }
        Ok(())
    }

    pub fn format_formula(&self, idx: usize) -> String {
        Self::format_formula_aux(&self.arena, idx, false)
    }

    pub fn format_formula_aux(arena: &FormulaArena, idx: usize, show_tags: bool) -> String {
        let formula = match arena.get(idx) {
            Some(f) => f,
            None => return format!("<?{}>", idx),
        };
        match formula {
            Formula::Atom(Atomic::Eq(v1, v2)) => format!(
                "{} = {}",
                Self::format_var(v1, show_tags),
                Self::format_var(v2, show_tags)
            ),
            Formula::Atom(Atomic::Mem(v1, v2)) => format!(
                "{} ∈ {}",
                Self::format_var(v1, show_tags),
                Self::format_var(v2, show_tags)
            ),
            Formula::Atom(Atomic::Lt(v1, v2)) => format!(
                "{} < {}",
                Self::format_var(v1, show_tags),
                Self::format_var(v2, show_tags)
            ),
            Formula::Atom(Atomic::QPair(v1, v2, v3)) => format!(
                "QPair({}, {}, {})",
                Self::format_var(v1, show_tags),
                Self::format_var(v2, show_tags),
                Self::format_var(v3, show_tags)
            ),
            Formula::Atom(Atomic::QProj1(v1, v2)) => format!(
                "QProj1({}, {})",
                Self::format_var(v1, show_tags),
                Self::format_var(v2, show_tags)
            ),
            Formula::Atom(Atomic::QProj2(v1, v2)) => format!(
                "QProj2({}, {})",
                Self::format_var(v1, show_tags),
                Self::format_var(v2, show_tags)
            ),
            Formula::Atom(Atomic::App(v1, v2, v3)) => format!(
                "{} = {}({})",
                Self::format_var(v1, show_tags),
                Self::format_var(v2, show_tags),
                Self::format_var(v3, show_tags)
            ),
            Formula::Atom(Atomic::Lam(v1, v2, v3)) => format!(
                "{} = (λ{}. {})",
                Self::format_var(v1, show_tags),
                Self::format_var(v2, show_tags),
                Self::format_var(v3, show_tags)
            ),
            Formula::Neg(i) => format!("¬{}", Self::format_formula_aux(arena, *i, show_tags)),
            Formula::Conj(l, r) => format!(
                "({} ∧ {})",
                Self::format_formula_aux(arena, *l, show_tags),
                Self::format_formula_aux(arena, *r, show_tags)
            ),
            Formula::Disj(l, r) => format!(
                "({} ∨ {})",
                Self::format_formula_aux(arena, *l, show_tags),
                Self::format_formula_aux(arena, *r, show_tags)
            ),
            Formula::Impl(l, r) => format!(
                "({} → {})",
                Self::format_formula_aux(arena, *l, show_tags),
                Self::format_formula_aux(arena, *r, show_tags)
            ),
            Formula::Univ(_, var, inner) => format!(
                "∀ {}. {}",
                var,
                Self::format_formula_aux(arena, *inner, show_tags)
            ),
            Formula::Exist(_, var, inner) => format!(
                "∃ {}. {}",
                var,
                Self::format_formula_aux(arena, *inner, show_tags)
            ),
            Formula::Comp(_, var, inner) => format!(
                "{{ {} | {} }}",
                var,
                Self::format_formula_aux(arena, *inner, show_tags)
            ),
        }
    }

    fn format_var(v: &Var, show_tags: bool) -> String {
        match v {
            Var::Free(name) => {
                if !show_tags && name.contains('@') {
                    name.split('@').next().unwrap_or(name).to_string()
                } else {
                    name.clone()
                }
            }
            Var::Bound(idx) => {
                if show_tags {
                    format!("^{}", idx)
                } else {
                    format!("v{}", idx)
                }
            }
            Var::ConstOcc(name, occ) => format!("{}#{}", name, occ),
            Var::StCanFree(name, occ) => format!("{}#{}", name, occ),
            Var::StCanBound(idx, occ) => format!("v{}#{}", idx, occ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(session: &mut ReplSession, s: &str) -> usize {
        let mut p = Parser::with_macros(s, &mut session.arena, Some(&session.macros), ResourceBudget::default());
        p.parse_formula().unwrap()
    }

    #[test]
    fn test_refl_soundness_rejects_unproved_and_negated_equalities() {
        let mut s = ReplSession::new();
        // Empty context: a = b must FAIL
        let t = parse(&mut s, "a = b");
        s.start_proof("BadEq".into(), t);
        assert!(s.tactic_refl().is_err());

        // Negated hypothesis: ~(a = b) |- a = b must FAIL
        let t2 = parse(&mut s, "~(a = b) -> (a = b)");
        s.start_proof("NegEq".into(), t2);
        s.tactic_intro("H".into()).unwrap();
        assert!(s.tactic_refl().is_err());

        // Positive transitive equality: (a = b /\ b = c) -> c = a must SUCCEED
        let t3 = parse(&mut s, "(a = b /\\ b = c) -> c = a");
        s.start_proof("TransEq".into(), t3);
        s.tactic_intro("H".into()).unwrap();
        assert!(s.tactic_refl().is_ok());
        assert!(s.finish_proof().is_ok());
    }

    #[test]
    fn test_collapse_loop_cannot_forge_equality() {
        let mut s = ReplSession::new();
        let t = parse(&mut s, "x = y");
        s.start_proof("NoForge".into(), t);
        s.tactic_collapse_loop().unwrap();
        assert!(s.tactic_refl().is_err(), "collapse_loop must not turn unproved x = y into x = x");
    }

    #[test]
    fn test_stratify_does_not_prove_false_propositions() {
        let mut s = ReplSession::new();
        let t = parse(&mut s, "forall x y . x = y");
        s.start_proof("FalseAllEq".into(), t);
        s.tactic_stratify().unwrap();
        assert!(s.finish_proof().is_err(), "stratify must NOT close arbitrary non-admissibility goals");

        // Comprehension admissibility goal closes cleanly
        let comp = parse(&mut s, "{x | x = x}");
        s.start_proof("UnivComp".into(), comp);
        s.tactic_stratify().unwrap();
        assert!(s.finish_proof().is_ok());
    }

    #[test]
    fn test_cut_intercepts_extensionality_collision() {
        let mut s = ReplSession::new();
        let t = parse(&mut s, "forall A . A = A");
        s.start_proof("Id".into(), t);
        s.tactic_intro("A".into()).unwrap();
        assert!(s.tactic_cut("x in x").is_err(), "cut must intercept unstratifiable x in x");
    }

    #[test]
    fn test_exist_alpha_eq_and_sc_cut() {
        let mut s = ReplSession::new();
        let t = parse(&mut s, "(exists x . x = y) -> (exists z . z = y)");
        s.start_proof("ExistAlpha".into(), t);
        s.tactic_intro("H".into()).unwrap();
        assert!(s.tactic_exact("H").is_ok());
        assert!(s.finish_proof().is_ok());

        let t2 = parse(&mut s, "Omega in Omega");
        s.start_proof("QuineSC".into(), t2);
        assert!(s.tactic_stratify().is_err(), "Omega in Omega fails before sc_cut");
        assert!(
            s.tactic_sc_cut("V").is_err(),
            "Specker's theorem: sc_cut V must be rejected"
        );
        s.tactic_sc_cut("Omega").unwrap();
        assert!(s.tactic_stratify().is_ok(), "Omega in Omega succeeds after sc_cut Omega");
        assert!(s.finish_proof().is_ok());
    }

    #[test]
    fn test_duplicate_hypothesis_shadowing_newest_first_parity() {
        // Matches Lean `parse-strat` newest-first context shadowing:
        // `intro H; intro H; exact H` resolves the inner (most recent) `H : y = z`.
        let mut s = ReplSession::new();
        let t = parse(&mut s, "(x = y) -> (y = z) -> (y = z)");
        s.start_proof("ShadowParity".into(), t);
        s.tactic_intro("H".into()).unwrap();
        s.tactic_intro("H".into()).unwrap();
        assert!(s.tactic_exact("H").is_ok());
        assert!(s.finish_proof().is_ok());
    }

    #[test]
    fn test_help_lines_and_validated_json_session_persistence() {
        let help = ReplSession::help_lines();
        assert!(help.iter().any(|l| l.contains("save_session")));
        assert!(help.iter().any(|l| l.contains("sc_cut")));
        assert!(help.iter().any(|l| l.contains("schonfinkel")));

        let mut s = ReplSession::new();
        s.define_macro("Sub".into(), vec!["A".into(), "B".into()], "forall z . z in A -> z in B")
            .unwrap();
        let t = parse(&mut s, "(x = y) -> (x = y)");
        s.start_proof("Id".into(), t);
        s.tactic_intro("H".into()).unwrap();

        let json = s.to_json_string().unwrap();
        let mut restored = ReplSession::from_json_str(&json).unwrap();
        assert!(restored.macros.contains_key("Sub"));
        assert!(restored.tactic_exact("H").is_ok());
        assert_eq!(restored.finish_proof().unwrap(), "Id");

        // Corrupted out-of-bounds arena index must be rejected cleanly
        let bad_json = r#"{"arena":{"formulas":[]},"active_state":null,"theorems":[["Bad",99]],"macros":{}}"#;
        assert!(ReplSession::from_json_str(bad_json).is_err());
    }
}
