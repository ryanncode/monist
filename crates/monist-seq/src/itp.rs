use monist_core::ast::{Formula, FormulaArena, Atomic, Var};
use monist_core::graph::{extract_constraints_aux, GraphArena, ScopedVar};
use monist_core::budget::ResourceBudget;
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
    pub theorems: Vec<(String, usize)>,
    pub macros: std::collections::HashMap<String, (Vec<String>, usize)>,
}

impl ReplSession {
    pub fn new() -> Self {
        Self {
            arena: FormulaArena::new(),
            active_state: None,
            theorems: Vec::new(),
            macros: std::collections::HashMap::new(),
        }
    }

    pub fn define_macro(&mut self, name: String, params: Vec<String>, formula_str: &str) -> Result<(), String> {
        let mut parser = monist_parser::parser::Parser::with_macros(
            formula_str,
            &mut self.arena,
            Some(&self.macros),
            monist_core::budget::ResourceBudget::default(),
        );
        let root_idx = parser.parse_formula().map_err(|e| e.to_string())?;
        self.macros.insert(name, (params, root_idx));
        Ok(())
    }

    pub fn start_proof(&mut self, _name: String, target: usize) {
        let goal = Goal {
            ctx: self.theorems.clone(),
            target,
        };
        self.active_state = Some(ProofState { goals: vec![goal] });
    }

    fn subst_bound_var(arena: &mut FormulaArena, root: usize, target_bound: usize, replacement: &Var) -> usize {
        let formula = match arena.get(root) {
            Some(f) => f.clone(),
            None => return root,
        };

        let map_var = |v: &Var| -> Var {
            match v {
                Var::Bound(idx) if *idx == target_bound => replacement.clone(),
                _ => v.clone(),
            }
        };

        match formula {
            Formula::Atom(mut atomic) => {
                match &mut atomic {
                    Atomic::Eq(v1, v2) | Atomic::Mem(v1, v2) | Atomic::Lt(v1, v2) | Atomic::QProj1(v1, v2) | Atomic::QProj2(v1, v2) => {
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

    pub fn tactic_intro(&mut self, name: String) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let mut current_goal = state.goals.remove(0);
        let target_formula = self.arena.get(current_goal.target)
            .ok_or("Target formula not found in arena")?.clone();

        match target_formula {
            Formula::Impl(p, q) => {
                current_goal.ctx.push((name, p));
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

    fn structural_eq(arena: &FormulaArena, idx1: usize, idx2: usize) -> bool {
        if idx1 == idx2 { return true; }
        let f1 = match arena.get(idx1) { Some(f) => f, None => return false };
        let f2 = match arena.get(idx2) { Some(f) => f, None => return false };
        
        match (f1, f2) {
            (Formula::Atom(a1), Formula::Atom(a2)) => a1 == a2,
            (Formula::Neg(i1), Formula::Neg(i2)) => Self::structural_eq(arena, *i1, *i2),
            (Formula::Conj(l1, r1), Formula::Conj(l2, r2)) => 
                Self::structural_eq(arena, *l1, *l2) && Self::structural_eq(arena, *r1, *r2),
            (Formula::Disj(l1, r1), Formula::Disj(l2, r2)) => 
                Self::structural_eq(arena, *l1, *l2) && Self::structural_eq(arena, *r1, *r2),
            (Formula::Impl(l1, r1), Formula::Impl(l2, r2)) => 
                Self::structural_eq(arena, *l1, *l2) && Self::structural_eq(arena, *r1, *r2),
            (Formula::Univ(d1, n1, i1), Formula::Univ(d2, n2, i2)) =>
                d1 == d2 && n1 == n2 && Self::structural_eq(arena, *i1, *i2),
            (Formula::Comp(d1, n1, i1), Formula::Comp(d2, n2, i2)) =>
                d1 == d2 && n1 == n2 && Self::structural_eq(arena, *i1, *i2),
            _ => false,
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
            if Self::structural_eq(&self.arena, *hyp_idx, current_goal.target) {
                state.goals.remove(0);
                Ok(())
            } else {
                Err(format!("exact: hypothesis {} does not match goal exactly.", name))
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
            let hyp_formula = self.arena.get(hyp_idx).unwrap().clone();
            if let Formula::Impl(p, q) = hyp_formula {
                if Self::structural_eq(&self.arena, q, current_goal.target) {
                    current_goal.target = p;
                    state.goals.insert(0, current_goal);
                    return Ok(());
                } else {
                    state.goals.insert(0, current_goal);
                    return Err(format!("apply: conclusion of {} does not match goal.", name));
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
        let target_formula = self.arena.get(current_goal.target).unwrap().clone();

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
        let target_formula = self.arena.get(current_goal.target).unwrap().clone();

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
        let target_formula = self.arena.get(current_goal.target).unwrap().clone();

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

        let mut current_goal = state.goals.remove(0);
        let hyp_idx_opt = current_goal.ctx.iter().position(|(n, _)| n == name);

        if let Some(hyp_pos) = hyp_idx_opt {
            let hyp_idx = current_goal.ctx[hyp_pos].1;
            let hyp_formula = self.arena.get(hyp_idx).unwrap().clone();

            match hyp_formula {
                Formula::Conj(p, q) => {
                    current_goal.ctx.remove(hyp_pos);
                    if !n1.is_empty() { current_goal.ctx.push((n1, p)); }
                    if !n2.is_empty() { current_goal.ctx.push((n2, q)); }
                    state.goals.insert(0, current_goal);
                    Ok(())
                }
                Formula::Disj(p, q) => {
                    current_goal.ctx.remove(hyp_pos);
                    let mut g1 = current_goal.clone();
                    let mut g2 = current_goal.clone();
                    if !n1.is_empty() { g1.ctx.push((n1, p)); }
                    if !n2.is_empty() { g2.ctx.push((n2, q)); }
                    state.goals.insert(0, g2);
                    state.goals.insert(0, g1);
                    Ok(())
                }
                _ => {
                    state.goals.insert(0, current_goal);
                    Err(format!("destruct: hypothesis {} is not a conjunction or disjunction.", name))
                }
            }
        } else {
            state.goals.insert(0, current_goal);
            Err(format!("destruct: hypothesis {} not found.", name))
        }
    }

    pub fn tactic_cut(&mut self, formula_str: &str) -> Result<(), String> {
        self.tactic_have("H", formula_str)
    }

    pub fn tactic_stratify(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let current_goal = &state.goals[0];
        let mut constraints = Vec::new();
        let mut edge_count = 0;
        let budget = ResourceBudget::default();

        for (_, hyp_idx) in &current_goal.ctx {
            constraints.extend(extract_constraints_aux(
                &self.arena, *hyp_idx, 0, false, &budget, &mut edge_count
            ));
        }
        constraints.extend(extract_constraints_aux(
            &self.arena, current_goal.target, 0, false, &budget, &mut edge_count
        ));

        let mut graph = GraphArena::from_constraints(&constraints);

        match graph.evaluate_topology() {
            Ok(_) => {
                state.goals.remove(0);
                Ok(())
            }
            Err(e) => Err(format!("stratify failed: {}", e)),
        }
    }

    pub fn tactic_refl(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }

        let current_goal = &state.goals[0];
        let target_formula = self.arena.get(current_goal.target).unwrap().clone();

        let (x, y) = match target_formula {
            monist_core::ast::Formula::Atom(monist_core::ast::Atomic::Eq(a, b)) => (a, b),
            _ => return Err("refl: target is not an equality.".to_string()),
        };

        if x == y {
            state.goals.remove(0);
            return Ok(());
        }

        let mut constraints = Vec::new();
        let mut edge_count = 0;
        let budget = ResourceBudget::default();
        for (_, hyp_idx) in &current_goal.ctx {
            constraints.extend(extract_constraints_aux(
                &self.arena, *hyp_idx, 0, false, &budget, &mut edge_count
            ));
        }

        let graph = GraphArena::from_constraints(&constraints);
        let sccs = graph.kosaraju_scc();

        let sx = ScopedVar(x, 0);
        let sy = ScopedVar(y, 0);

        let ix = graph.var_to_idx.get(&sx);
        let iy = graph.var_to_idx.get(&sy);

        if let (Some(&i), Some(&j)) = (ix, iy) {
            let mut rep_i = i;
            let mut rep_j = j;
            for scc in &sccs {
                if scc.contains(&i) { rep_i = *scc.iter().min().unwrap(); }
                if scc.contains(&j) { rep_j = *scc.iter().min().unwrap(); }
            }
            if rep_i == rep_j {
                state.goals.remove(0);
                return Ok(());
            }
        }

        Err("refl: equality not provable by topology.".to_string())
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
        new_goal2.ctx.push((name.to_string(), parsed_idx));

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
                    Atomic::Eq(v1, v2) | Atomic::Mem(v1, v2) | Atomic::Lt(v1, v2) | Atomic::QProj1(v1, v2) | Atomic::QProj2(v1, v2) => {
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

    pub fn tactic_collapse_loop(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        let current_goal = &mut state.goals[0];
        let budget = ResourceBudget::default();
        let mut edge_count = 0;
        let constraints = extract_constraints_aux(
            &self.arena, current_goal.target, 0, false, &budget, &mut edge_count
        );
        let graph = GraphArena::from_constraints(&constraints);
        let sccs = graph.kosaraju_scc();

        for scc in &sccs {
            if scc.len() > 1 {
                let rep_idx = *scc.iter().min().unwrap();
                let rep_var = graph.vars[rep_idx].0.clone();
                for &v_idx in scc {
                    if v_idx != rep_idx {
                        let old_var = graph.vars[v_idx].0.clone();
                        current_goal.target = Self::subst_var(&mut self.arena, current_goal.target, &old_var, &rep_var);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn tactic_schonfinkel(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        let current_goal = &state.goals[0];
        let mut compiler = monist_comb::compile::Compiler::new(&self.arena);
        let comb = compiler.compile(current_goal.target);
        if let monist_comb::ir::Comb::Limit(max_k, _, _) = &comb {
            if *max_k == 0 {
                return Err("schonfinkel: target contains an unstratifiable Extensionality Collision".to_string());
            }
        }
        Ok(())
    }

    pub fn tactic_step(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        let current_goal = &state.goals[0];
        let budget = ResourceBudget::default();
        let mut edge_count = 0;
        let constraints = extract_constraints_aux(
            &self.arena, current_goal.target, 0, false, &budget, &mut edge_count
        );
        let mut graph = GraphArena::from_constraints(&constraints);
        graph.collapse_scc_0_weight();
        match graph.evaluate_topology() {
            Ok(_) => Ok(()),
            Err(e) => Err(format!("step: negative-weight cycle detected: {}", e)),
        }
    }

    fn push_neg(arena: &mut FormulaArena, idx: usize) -> usize {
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
                    Formula::Neg(p) => Self::push_neg(arena, p),
                    Formula::Conj(p, q) => {
                        let np = arena.add(Formula::Neg(p));
                        let nq = arena.add(Formula::Neg(q));
                        let snp = Self::push_neg(arena, np);
                        let snq = Self::push_neg(arena, nq);
                        arena.add(Formula::Disj(snp, snq))
                    }
                    Formula::Disj(p, q) => {
                        let np = arena.add(Formula::Neg(p));
                        let nq = arena.add(Formula::Neg(q));
                        let snp = Self::push_neg(arena, np);
                        let snq = Self::push_neg(arena, nq);
                        arena.add(Formula::Conj(snp, snq))
                    }
                    Formula::Impl(p, q) => {
                        let nq = arena.add(Formula::Neg(q));
                        let sp = Self::push_neg(arena, p);
                        let snq = Self::push_neg(arena, nq);
                        arena.add(Formula::Conj(sp, snq))
                    }
                    _ => idx,
                }
            }
            Formula::Conj(p, q) => {
                let sp = Self::push_neg(arena, p);
                let sq = Self::push_neg(arena, q);
                arena.add(Formula::Conj(sp, sq))
            }
            Formula::Disj(p, q) => {
                let sp = Self::push_neg(arena, p);
                let sq = Self::push_neg(arena, q);
                arena.add(Formula::Disj(sp, sq))
            }
            Formula::Impl(p, q) => {
                let np = arena.add(Formula::Neg(p));
                let snp = Self::push_neg(arena, np);
                let sq = Self::push_neg(arena, q);
                arena.add(Formula::Disj(snp, sq))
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
        current_goal.target = Self::push_neg(&mut self.arena, current_goal.target);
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
            let hyp_formula = self.arena.get(hyp_idx).unwrap().clone();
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
            Err("Invalid hypothesis name.".to_string())
        }
    }

    pub fn tactic_defer(&mut self) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        let goal = state.goals.remove(0);
        state.goals.push(goal);
        Ok(())
    }

    fn elevate_var(v: &Var) -> Var {
        match v {
            Var::Free(s) => Var::Free(format!("{}_iota", s)),
            Var::Bound(n) => Var::Bound(*n),
        }
    }

    fn elevate_formula(arena: &mut FormulaArena, idx: usize) -> usize {
        let f = match arena.get(idx) {
            Some(f) => f.clone(),
            None => return idx,
        };
        match f {
            Formula::Atom(mut a) => {
                match &mut a {
                    Atomic::Eq(v1, v2) | Atomic::Mem(v1, v2) | Atomic::Lt(v1, v2) | Atomic::QProj1(v1, v2) | Atomic::QProj2(v1, v2) => {
                        *v1 = Self::elevate_var(v1);
                        *v2 = Self::elevate_var(v2);
                    }
                    Atomic::QPair(v1, v2, v3) | Atomic::App(v1, v2, v3) | Atomic::Lam(v1, v2, v3) => {
                        *v1 = Self::elevate_var(v1);
                        *v2 = Self::elevate_var(v2);
                        *v3 = Self::elevate_var(v3);
                    }
                }
                arena.add(Formula::Atom(a))
            }
            Formula::Neg(i) => {
                let ni = Self::elevate_formula(arena, i);
                arena.add(Formula::Neg(ni))
            }
            Formula::Conj(l, r) => {
                let nl = Self::elevate_formula(arena, l);
                let nr = Self::elevate_formula(arena, r);
                arena.add(Formula::Conj(nl, nr))
            }
            Formula::Disj(l, r) => {
                let nl = Self::elevate_formula(arena, l);
                let nr = Self::elevate_formula(arena, r);
                arena.add(Formula::Disj(nl, nr))
            }
            Formula::Impl(l, r) => {
                let nl = Self::elevate_formula(arena, l);
                let nr = Self::elevate_formula(arena, r);
                arena.add(Formula::Impl(nl, nr))
            }
            Formula::Univ(d, n, inner) => {
                let ninner = Self::elevate_formula(arena, inner);
                arena.add(Formula::Univ(d, n, ninner))
            }
            Formula::Exist(d, n, inner) => {
                let ninner = Self::elevate_formula(arena, inner);
                arena.add(Formula::Exist(d, n, ninner))
            }
            Formula::Comp(d, n, inner) => {
                let ninner = Self::elevate_formula(arena, inner);
                arena.add(Formula::Comp(d, n, ninner))
            }
        }
    }

    pub fn tactic_elevate(&mut self, _name: &str) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        let current_goal = &mut state.goals[0];
        current_goal.target = Self::elevate_formula(&mut self.arena, current_goal.target);
        Ok(())
    }

    pub fn tactic_sc_cut(&mut self, var_name: &str) -> Result<(), String> {
        let state = self.active_state.as_mut().ok_or("No active goals.")?;
        if state.goals.is_empty() {
            return Err("No active goals.".to_string());
        }
        let current_goal = &mut state.goals[0];
        let v = Var::Free(var_name.to_string());
        let sc_bedrock = self.arena.add(Formula::Atom(Atomic::Eq(v.clone(), v.clone())));
        current_goal.ctx.push((format!("SC_BEDROCK_{}", var_name), sc_bedrock));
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
                "{} = Q({}, {})",
                Self::format_var(v1, show_tags),
                Self::format_var(v2, show_tags),
                Self::format_var(v3, show_tags)
            ),
            Formula::Atom(Atomic::QProj1(v1, v2)) => format!(
                "{} = π₁({})",
                Self::format_var(v1, show_tags),
                Self::format_var(v2, show_tags)
            ),
            Formula::Atom(Atomic::QProj2(v1, v2)) => format!(
                "{} = π₂({})",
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
        }
    }
}
