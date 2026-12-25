use crate::ast::{Atomic, Formula, FormulaArena, Var};
use crate::budget::{CoreError, ResourceBudget};
use crate::eval::ExecutionLimits;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ScopedVar(pub Var, pub usize);

/// Verified base-NF closed definable constants backed by closed stratified defining
/// predicates with unique existence (`∃! u. Δ_c(u)` via Stratified Comprehension +
/// Extensionality): `"V"` (`∀z. z ∈ u ↔ z = z`) and `"Empty"` (`∀z. ¬(z ∈ u)`).
pub const VERIFIED_CLOSED_CONSTANTS: &[&str] = &["V", "Empty"];

/// Configuration controlling verified closed definable constant desugaring and opt-in
/// Strongly Cantorian (`stCan`) domains in Quine's New Foundations (NF).
/// Mirrors `EvalConfig` in `nf-sketches/nf-validate/NfValidate.lean` 1-to-1:
/// - `EvalConfig::strict()`: Raw un-desugared 1937 Quine syntax (`V ∈ V` fails raw syntax).
/// - `EvalConfig::default()` (`pure-nf`): Pure 1937 Quine NF with occurrence-polymorphic
///   desugaring for verified closed definable constants (`["V", "Empty"]`); zero extra axioms.
/// - `EvalConfig::counting()` (`counting`): Pure NF + Rosser's Axiom of Counting (`"N"` as
///   a genuinely Strongly Cantorian domain enabling unstratified induction over `n ∈ N`).
/// `"V"` is provably non-Cantorian by Specker's theorem and is strictly forbidden in
/// `stcan_domains` and `stcan_vars`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EvalConfig {
    pub closed_constants: Vec<String>,
    pub stcan_domains: Vec<String>,
    pub stcan_vars: Vec<String>,
}

impl Default for EvalConfig {
    fn default() -> Self {
        Self {
            closed_constants: vec!["V".to_string(), "Empty".to_string()],
            stcan_domains: Vec::new(),
            stcan_vars: Vec::new(),
        }
    }
}

impl EvalConfig {
    pub fn strict() -> Self {
        Self {
            closed_constants: Vec::new(),
            stcan_domains: Vec::new(),
            stcan_vars: Vec::new(),
        }
    }

    pub fn counting() -> Self {
        Self {
            closed_constants: vec!["V".to_string(), "Empty".to_string()],
            stcan_domains: vec!["N".to_string()],
            stcan_vars: Vec::new(),
        }
    }

    pub fn is_valid(&self) -> bool {
        self.closed_constants
            .iter()
            .all(|c| VERIFIED_CLOSED_CONSTANTS.contains(&c.as_str()))
            && !self.stcan_domains.iter().any(|d| d == "V")
            && !self.stcan_vars.iter().any(|v| v == "V")
    }

    pub fn validate(&self) -> Result<(), CoreError> {
        if self.stcan_domains.iter().any(|d| d == "V") || self.stcan_vars.iter().any(|v| v == "V") {
            return Err(CoreError::InvalidConfig(
                "Specker's theorem: Universal Set V is provably non-Cantorian and cannot be registered as Strongly Cantorian."
                    .to_string(),
            ));
        }
        for c in &self.closed_constants {
            if !VERIFIED_CLOSED_CONSTANTS.contains(&c.as_str()) {
                return Err(CoreError::InvalidConfig(format!(
                    "Unverified closed constant '{}': closed_constants must belong to the verified base-NF registry (V, Empty) backed by unique existence.",
                    c
                )));
            }
        }
        Ok(())
    }

    pub fn new_checked<I1, S1, I2, S2, I3, S3>(
        closed_constants: I1,
        stcan_domains: I2,
        stcan_vars: I3,
    ) -> Result<Self, CoreError>
    where
        I1: IntoIterator<Item = S1>,
        S1: Into<String>,
        I2: IntoIterator<Item = S2>,
        S2: Into<String>,
        I3: IntoIterator<Item = S3>,
        S3: Into<String>,
    {
        let cfg = Self {
            closed_constants: closed_constants.into_iter().map(Into::into).collect(),
            stcan_domains: stcan_domains.into_iter().map(Into::into).collect(),
            stcan_vars: stcan_vars.into_iter().map(Into::into).collect(),
        };
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn eval_mode_label(&self) -> &'static str {
        if self.closed_constants.is_empty()
            && self.stcan_domains.is_empty()
            && self.stcan_vars.is_empty()
        {
            "strict"
        } else if !self.stcan_domains.is_empty() || !self.stcan_vars.is_empty() {
            "counting"
        } else {
            "pure-nf"
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Constraint {
    pub v1: ScopedVar,
    pub v2: ScopedVar,
    pub weight: i32,
    pub in_comp: bool,
    pub directed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Edge {
    pub source: ScopedVar,
    pub target: ScopedVar,
    pub weight: i32,
    pub in_comp: bool,
}

impl From<Constraint> for Edge {
    fn from(c: Constraint) -> Self {
        Edge {
            source: c.v1,
            target: c.v2,
            weight: c.weight,
            in_comp: c.in_comp,
        }
    }
}

/// Output of canonical, non-panicking constraint extraction.
#[derive(Debug, Clone)]
pub struct ExtractedGraph {
    pub vars: Vec<ScopedVar>,
    pub constraints: Vec<Constraint>,
    pub desugar_actions: Vec<String>,
}

pub fn var_name_plain(v: &Var) -> String {
    match v {
        Var::Free(s) => s.clone(),
        Var::Bound(idx) => format!("b{}", idx),
        Var::ConstOcc(c, i) => format!("{}#{}", c, i),
        Var::StCanFree(x, i) => format!("{}#{}", x, i),
        Var::StCanBound(k, i) => format!("b{}#{}", k, i),
    }
}

/// Formats an explicit stratification verdict distinguishing raw 1937 Quine NF,
/// conservative closed-constant desugaring, and opt-in Axiom of Counting `stCan` shifts.
pub fn format_verdict_label(desugar_actions: &[String]) -> &'static str {
    if desugar_actions.is_empty() {
        "STRATIFIED (Raw Quine NF)"
    } else if desugar_actions
        .iter()
        .any(|a| a.contains("Nominal stCan"))
    {
        "STRATIFIED (NF + Axiom of Counting — stCan nominal shift)"
    } else {
        "STRATIFIED (Pure NF — Closed-Constant Desugaring)"
    }
}

fn collect_positive_stcan_guards(
    arena: &FormulaArena,
    idx: usize,
    domains: &[String],
    depth: usize,
    budget: &ResourceBudget,
    out_free: &mut Vec<String>,
    out_bound: &mut Vec<usize>,
) -> Result<(), CoreError> {
    if domains.is_empty() {
        return Ok(());
    }
    if depth > budget.max_depth {
        return Err(CoreError::BudgetExceeded(format!(
            "Guard scan nesting limit ({}) exceeded",
            budget.max_depth
        )));
    }
    let formula = arena.get(idx).ok_or(CoreError::InvalidFormulaIndex(idx))?;
    match formula {
        Formula::Atom(Atomic::Mem(Var::Free(x), Var::Free(dom))) => {
            if domains.iter().any(|d| d == dom) {
                out_free.push(x.clone());
            }
        }
        Formula::Atom(Atomic::Mem(Var::Bound(k), Var::Free(dom))) => {
            if domains.iter().any(|d| d == dom) {
                out_bound.push(*k);
            }
        }
        Formula::Conj(l, r) => {
            collect_positive_stcan_guards(arena, *l, domains, depth + 1, budget, out_free, out_bound)?;
            collect_positive_stcan_guards(arena, *r, domains, depth + 1, budget, out_free, out_bound)?;
        }
        _ => {}
    }
    Ok(())
}

pub fn lookup_binder_scope(binder_scopes: &[usize], k: usize) -> Option<usize> {
    binder_scopes.get(k).copied()
}

/// Resolves a variable to its canonical defining-binder vertex `ScopedVar(Var, scope)`:
/// - Free, closed-constant, and free-`stCan` variables live at global scope `0` so
///   outer parameters share one stratum across nested quantifiers and comprehensions.
/// - Bound variables `Var::Bound(k)` / `Var::StCanBound(k, i)` resolve to the `k`-th
///   enclosing binder's unique `scope_id`, canonicalized at bound index `0` so outer
///   bound variables stay unified across nested binders while sibling binders stay isolated.
pub fn resolve_scoped_var(binder_scopes: &[usize], v: &Var) -> ScopedVar {
    match v {
        Var::Free(s) => ScopedVar(Var::Free(s.clone()), 0),
        Var::ConstOcc(c, i) => ScopedVar(Var::ConstOcc(c.clone(), *i), 0),
        Var::StCanFree(x, i) => ScopedVar(Var::StCanFree(x.clone(), *i), 0),
        Var::Bound(k) => match lookup_binder_scope(binder_scopes, *k) {
            Some(s) => ScopedVar(Var::Bound(0), s),
            None => ScopedVar(Var::Bound(k.saturating_sub(binder_scopes.len())), 0),
        },
        Var::StCanBound(k, i) => match lookup_binder_scope(binder_scopes, *k) {
            Some(s) => ScopedVar(Var::StCanBound(0, *i), s),
            None => ScopedVar(
                Var::StCanBound(k.saturating_sub(binder_scopes.len()), *i),
                0,
            ),
        },
    }
}

fn desugar_var(
    cfg: &EvalConfig,
    g_free: &[String],
    g_bound: &[usize],
    occ: &mut usize,
    v: &Var,
    binder_scopes: &[usize],
    actions: &mut Vec<String>,
) -> Var {
    match v {
        Var::Free(s) => {
            if cfg.closed_constants.iter().any(|c| c == s) {
                let id = *occ;
                *occ += 1;
                let nv = Var::ConstOcc(s.clone(), id);
                let sv = resolve_scoped_var(binder_scopes, &nv);
                actions.push(format!(
                    "Closed constant {} → {}#{} at scope {} (conservative pure NF)",
                    s, s, id, sv.1
                ));
                nv
            } else if cfg.stcan_vars.iter().any(|x| x == s) || g_free.iter().any(|x| x == s) {
                let id = *occ;
                *occ += 1;
                let nv = Var::StCanFree(s.clone(), id);
                let sv = resolve_scoped_var(binder_scopes, &nv);
                actions.push(format!(
                    "Nominal stCan variable {} → {}#{} at scope {}",
                    s, s, id, sv.1
                ));
                nv
            } else {
                Var::Free(s.clone())
            }
        }
        Var::Bound(k) => {
            if g_bound.contains(k) {
                let id = *occ;
                *occ += 1;
                let nv = Var::StCanBound(*k, id);
                let sv = resolve_scoped_var(binder_scopes, &nv);
                let idx_label = match sv.0 {
                    Var::StCanBound(rk, _) => rk,
                    _ => *k,
                };
                actions.push(format!(
                    "Nominal stCan bound b{} → b{}#{} at scope {}",
                    idx_label, idx_label, id, sv.1
                ));
                nv
            } else {
                Var::Bound(*k)
            }
        }
        other => other.clone(),
    }
}

fn desugar_atomic(
    cfg: &EvalConfig,
    g_free: &[String],
    g_bound: &[usize],
    occ: &mut usize,
    atomic: &Atomic,
    binder_scopes: &[usize],
    actions: &mut Vec<String>,
) -> Atomic {
    match atomic {
        Atomic::Lt(x, y) => Atomic::Lt(
            desugar_var(cfg, g_free, g_bound, occ, x, binder_scopes, actions),
            desugar_var(cfg, g_free, g_bound, occ, y, binder_scopes, actions),
        ),
        Atomic::Eq(x, y) => Atomic::Eq(
            desugar_var(cfg, g_free, g_bound, occ, x, binder_scopes, actions),
            desugar_var(cfg, g_free, g_bound, occ, y, binder_scopes, actions),
        ),
        Atomic::Mem(x, y) => Atomic::Mem(
            desugar_var(cfg, g_free, g_bound, occ, x, binder_scopes, actions),
            desugar_var(cfg, g_free, g_bound, occ, y, binder_scopes, actions),
        ),
        Atomic::QPair(p, x, y) => Atomic::QPair(
            desugar_var(cfg, g_free, g_bound, occ, p, binder_scopes, actions),
            desugar_var(cfg, g_free, g_bound, occ, x, binder_scopes, actions),
            desugar_var(cfg, g_free, g_bound, occ, y, binder_scopes, actions),
        ),
        Atomic::QProj1(z, p) => Atomic::QProj1(
            desugar_var(cfg, g_free, g_bound, occ, z, binder_scopes, actions),
            desugar_var(cfg, g_free, g_bound, occ, p, binder_scopes, actions),
        ),
        Atomic::QProj2(z, p) => Atomic::QProj2(
            desugar_var(cfg, g_free, g_bound, occ, z, binder_scopes, actions),
            desugar_var(cfg, g_free, g_bound, occ, p, binder_scopes, actions),
        ),
        Atomic::App(z, u, v) => Atomic::App(
            desugar_var(cfg, g_free, g_bound, occ, z, binder_scopes, actions),
            desugar_var(cfg, g_free, g_bound, occ, u, binder_scopes, actions),
            desugar_var(cfg, g_free, g_bound, occ, v, binder_scopes, actions),
        ),
        Atomic::Lam(z, x, t) => Atomic::Lam(
            desugar_var(cfg, g_free, g_bound, occ, z, binder_scopes, actions),
            desugar_var(cfg, g_free, g_bound, occ, x, binder_scopes, actions),
            desugar_var(cfg, g_free, g_bound, occ, t, binder_scopes, actions),
        ),
    }
}

pub fn extract_atom_constraints(
    atomic: &Atomic,
    binder_scopes: &[usize],
    in_comp: bool,
    budget: &ResourceBudget,
    vars: &mut Vec<ScopedVar>,
    vars_seen: &mut HashSet<ScopedVar>,
    constraints: &mut Vec<Constraint>,
    edge_count: &mut usize,
) -> Result<(), CoreError> {
    let mut record_var = |sv: ScopedVar| {
        if vars_seen.insert(sv.clone()) {
            vars.push(sv);
        }
    };

    let mut push_edge = |v1: ScopedVar, v2: ScopedVar, weight: i32, directed: bool| -> Result<(), CoreError> {
        *edge_count += 1;
        if *edge_count > budget.max_graph_edges {
            return Err(CoreError::BudgetExceeded(format!(
                "Graph edge limit ({}) exceeded",
                budget.max_graph_edges
            )));
        }
        constraints.push(Constraint {
            v1,
            v2,
            weight,
            in_comp,
            directed,
        });
        Ok(())
    };

    match atomic {
        Atomic::Eq(x, y) => {
            let sx = resolve_scoped_var(binder_scopes, x);
            let sy = resolve_scoped_var(binder_scopes, y);
            record_var(sx.clone());
            record_var(sy.clone());
            push_edge(sx.clone(), sy.clone(), 0, false)?;
            push_edge(sy, sx, 0, false)?;
        }
        Atomic::Mem(x, y) => {
            let sx = resolve_scoped_var(binder_scopes, x);
            let sy = resolve_scoped_var(binder_scopes, y);
            record_var(sx.clone());
            record_var(sy.clone());
            push_edge(sx.clone(), sy.clone(), 1, false)?;
            push_edge(sy, sx, -1, false)?;
        }
        Atomic::Lt(x, y) => {
            // x < y  =>  d[x] <= d[y] - 1  =>  directed edge y -> x (-1)
            let sx = resolve_scoped_var(binder_scopes, x);
            let sy = resolve_scoped_var(binder_scopes, y);
            record_var(sx.clone());
            record_var(sy.clone());
            push_edge(sy, sx, -1, true)?;
        }
        Atomic::QPair(p, x, y) => {
            let sp = resolve_scoped_var(binder_scopes, p);
            let sx = resolve_scoped_var(binder_scopes, x);
            let sy = resolve_scoped_var(binder_scopes, y);
            record_var(sp.clone());
            record_var(sx.clone());
            record_var(sy.clone());
            push_edge(sp.clone(), sx.clone(), 0, false)?;
            push_edge(sx, sp.clone(), 0, false)?;
            push_edge(sp.clone(), sy.clone(), 0, false)?;
            push_edge(sy, sp, 0, false)?;
        }
        Atomic::QProj1(z, p) => {
            let sz = resolve_scoped_var(binder_scopes, z);
            let sp = resolve_scoped_var(binder_scopes, p);
            record_var(sz.clone());
            record_var(sp.clone());
            push_edge(sz.clone(), sp.clone(), 0, false)?;
            push_edge(sp, sz, 0, false)?;
        }
        Atomic::QProj2(z, p) => {
            let sz = resolve_scoped_var(binder_scopes, z);
            let sp = resolve_scoped_var(binder_scopes, p);
            record_var(sz.clone());
            record_var(sp.clone());
            push_edge(sz.clone(), sp.clone(), 0, false)?;
            push_edge(sp, sz, 0, false)?;
        }
        Atomic::App(z, u, v) => {
            // z = u(v): d[z] = d[v] (bidirectional 0) and d[u] <= d[v] + 1 (directed v -> u (+1))
            let sz = resolve_scoped_var(binder_scopes, z);
            let su = resolve_scoped_var(binder_scopes, u);
            let sv = resolve_scoped_var(binder_scopes, v);
            record_var(sz.clone());
            record_var(su.clone());
            record_var(sv.clone());
            push_edge(sv.clone(), sz.clone(), 0, false)?;
            push_edge(sz, sv.clone(), 0, false)?;
            push_edge(sv, su, 1, true)?;
        }
        Atomic::Lam(z, x, t) => {
            // z = \x. t: d[t] = d[x] (bidirectional 0) and d[z] <= d[x] + 1 (directed x -> z (+1))
            let sz = resolve_scoped_var(binder_scopes, z);
            let sx = resolve_scoped_var(binder_scopes, x);
            let st = resolve_scoped_var(binder_scopes, t);
            record_var(sz.clone());
            record_var(sx.clone());
            record_var(st.clone());
            push_edge(sx.clone(), st.clone(), 0, false)?;
            push_edge(st, sx.clone(), 0, false)?;
            push_edge(sx, sz, 1, true)?;
        }
    }
    Ok(())
}

/// Canonical, non-panicking constraint extraction across all subformulas.
/// Runs deterministic `desugar_formula` (verified closed-constant occurrence splitting
/// + positive `conj`/`impl`-LHS stCan guarding) and extracts pure 1937 Quine weak
/// stratification constraints with zero edge deletion and defining-binder scoping.
pub fn extract_constraints_checked(
    arena: &FormulaArena,
    formula_idx: usize,
    _scope: usize,
    in_comp: bool,
    cfg: &EvalConfig,
    budget: &ResourceBudget,
) -> Result<ExtractedGraph, CoreError> {
    cfg.validate()?;

    let mut vars = Vec::new();
    let mut vars_seen = HashSet::new();
    let mut constraints = Vec::new();
    let mut desugar_actions = Vec::new();
    let mut edge_count = 0usize;
    let mut occ = 0usize;

    #[allow(clippy::too_many_arguments)]
    fn visit(
        arena: &FormulaArena,
        idx: usize,
        binder_scopes: &[usize],
        in_comp: bool,
        depth: usize,
        cfg: &EvalConfig,
        g_free: &[String],
        g_bound: &[usize],
        occ: &mut usize,
        budget: &ResourceBudget,
        vars: &mut Vec<ScopedVar>,
        vars_seen: &mut HashSet<ScopedVar>,
        constraints: &mut Vec<Constraint>,
        desugar_actions: &mut Vec<String>,
        edge_count: &mut usize,
    ) -> Result<(), CoreError> {
        if depth > budget.max_depth {
            return Err(CoreError::BudgetExceeded(format!(
                "Graph extraction nesting limit ({}) exceeded",
                budget.max_depth
            )));
        }

        let formula = arena
            .get(idx)
            .ok_or(CoreError::InvalidFormulaIndex(idx))?;

        match formula {
            Formula::Atom(atomic) => {
                let desugared = desugar_atomic(
                    cfg,
                    g_free,
                    g_bound,
                    occ,
                    atomic,
                    binder_scopes,
                    desugar_actions,
                );
                extract_atom_constraints(
                    &desugared,
                    binder_scopes,
                    in_comp,
                    budget,
                    vars,
                    vars_seen,
                    constraints,
                    edge_count,
                )
            }
            Formula::Neg(inner) => visit(
                arena,
                *inner,
                binder_scopes,
                in_comp,
                depth + 1,
                cfg,
                g_free,
                g_bound,
                occ,
                budget,
                vars,
                vars_seen,
                constraints,
                desugar_actions,
                edge_count,
            ),
            Formula::Conj(l, r) => {
                let mut gf = g_free.to_vec();
                let mut gb = g_bound.to_vec();
                collect_positive_stcan_guards(
                    arena,
                    *l,
                    &cfg.stcan_domains,
                    depth + 1,
                    budget,
                    &mut gf,
                    &mut gb,
                )?;
                collect_positive_stcan_guards(
                    arena,
                    *r,
                    &cfg.stcan_domains,
                    depth + 1,
                    budget,
                    &mut gf,
                    &mut gb,
                )?;
                visit(
                    arena,
                    *l,
                    binder_scopes,
                    in_comp,
                    depth + 1,
                    cfg,
                    &gf,
                    &gb,
                    occ,
                    budget,
                    vars,
                    vars_seen,
                    constraints,
                    desugar_actions,
                    edge_count,
                )?;
                visit(
                    arena,
                    *r,
                    binder_scopes,
                    in_comp,
                    depth + 1,
                    cfg,
                    &gf,
                    &gb,
                    occ,
                    budget,
                    vars,
                    vars_seen,
                    constraints,
                    desugar_actions,
                    edge_count,
                )
            }
            Formula::Disj(l, r) => {
                visit(
                    arena,
                    *l,
                    binder_scopes,
                    in_comp,
                    depth + 1,
                    cfg,
                    g_free,
                    g_bound,
                    occ,
                    budget,
                    vars,
                    vars_seen,
                    constraints,
                    desugar_actions,
                    edge_count,
                )?;
                visit(
                    arena,
                    *r,
                    binder_scopes,
                    in_comp,
                    depth + 1,
                    cfg,
                    g_free,
                    g_bound,
                    occ,
                    budget,
                    vars,
                    vars_seen,
                    constraints,
                    desugar_actions,
                    edge_count,
                )
            }
            Formula::Impl(l, r) => {
                visit(
                    arena,
                    *l,
                    binder_scopes,
                    in_comp,
                    depth + 1,
                    cfg,
                    g_free,
                    g_bound,
                    occ,
                    budget,
                    vars,
                    vars_seen,
                    constraints,
                    desugar_actions,
                    edge_count,
                )?;
                let mut gf = g_free.to_vec();
                let mut gb = g_bound.to_vec();
                collect_positive_stcan_guards(
                    arena,
                    *l,
                    &cfg.stcan_domains,
                    depth + 1,
                    budget,
                    &mut gf,
                    &mut gb,
                )?;
                visit(
                    arena,
                    *r,
                    binder_scopes,
                    in_comp,
                    depth + 1,
                    cfg,
                    &gf,
                    &gb,
                    occ,
                    budget,
                    vars,
                    vars_seen,
                    constraints,
                    desugar_actions,
                    edge_count,
                )
            }
            Formula::Univ(n, _, inner) | Formula::Exist(n, _, inner) => {
                let shifted_bound: Vec<usize> = g_bound.iter().map(|&k| k + 1).collect();
                let mut next_scopes = Vec::with_capacity(binder_scopes.len() + 1);
                next_scopes.push(*n);
                next_scopes.extend_from_slice(binder_scopes);
                visit(
                    arena,
                    *inner,
                    &next_scopes,
                    in_comp,
                    depth + 1,
                    cfg,
                    g_free,
                    &shifted_bound,
                    occ,
                    budget,
                    vars,
                    vars_seen,
                    constraints,
                    desugar_actions,
                    edge_count,
                )
            }
            Formula::Comp(n, _, inner) => {
                let shifted_bound: Vec<usize> = g_bound.iter().map(|&k| k + 1).collect();
                let mut next_scopes = Vec::with_capacity(binder_scopes.len() + 1);
                next_scopes.push(*n);
                next_scopes.extend_from_slice(binder_scopes);
                visit(
                    arena,
                    *inner,
                    &next_scopes,
                    true,
                    depth + 1,
                    cfg,
                    g_free,
                    &shifted_bound,
                    occ,
                    budget,
                    vars,
                    vars_seen,
                    constraints,
                    desugar_actions,
                    edge_count,
                )
            }
        }
    }

    visit(
        arena,
        formula_idx,
        &[],
        in_comp,
        0,
        cfg,
        &[],
        &[],
        &mut occ,
        budget,
        &mut vars,
        &mut vars_seen,
        &mut constraints,
        &mut desugar_actions,
        &mut edge_count,
    )?;

    Ok(ExtractedGraph {
        vars,
        constraints,
        desugar_actions,
    })
}

/// Backwards-compatible wrapper extracting all constraints under `EvalConfig::default()`.
/// Returns empty constraints on budget error only if called via legacy API; prefer
/// `extract_constraints_checked` for typed `Result` handling.
pub fn extract_constraints_aux(
    arena: &FormulaArena,
    formula_idx: usize,
    scope: usize,
    in_comp: bool,
    budget: &ResourceBudget,
    edge_count: &mut usize,
) -> Vec<Constraint> {
    match extract_constraints_checked(
        arena,
        formula_idx,
        scope,
        in_comp,
        &EvalConfig::default(),
        budget,
    ) {
        Ok(extracted) => {
            *edge_count += extracted.constraints.len();
            extracted.constraints
        }
        Err(_) => Vec::new(),
    }
}

enum BfsError {
    NegativeCycle(Vec<(usize, usize, i32)>),
    Overflow(String),
}

/// The GraphArena represents the CPU Geometry Layer in the hybrid pipeline.
/// Stores scoped variables, directed weighted difference constraints, and
/// deterministic closed-constant / stCan desugaring actions.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GraphArena {
    pub vars: Vec<ScopedVar>,
    pub var_to_idx: HashMap<ScopedVar, usize>,
    pub edges: Vec<(usize, usize, i32, bool)>,
    #[serde(default)]
    pub desugar_actions: Vec<String>,
    #[serde(default)]
    pub last_cycle_edges: Vec<(usize, usize, i32)>,
}

impl Default for GraphArena {
    fn default() -> Self {
        Self::new()
    }
}

impl GraphArena {
    pub fn new() -> Self {
        Self {
            vars: Vec::new(),
            var_to_idx: HashMap::new(),
            edges: Vec::new(),
            desugar_actions: Vec::new(),
            last_cycle_edges: Vec::new(),
        }
    }

    pub fn add_var(&mut self, var: ScopedVar) -> usize {
        if let Some(&idx) = self.var_to_idx.get(&var) {
            idx
        } else {
            let idx = self.vars.len();
            self.vars.push(var.clone());
            self.var_to_idx.insert(var, idx);
            idx
        }
    }

    pub fn from_extracted(extracted: &ExtractedGraph) -> Self {
        let mut arena = Self::new();
        for v in &extracted.vars {
            arena.add_var(v.clone());
        }
        for c in &extracted.constraints {
            let u = arena.add_var(c.v1.clone());
            let v = arena.add_var(c.v2.clone());
            arena.edges.push((u, v, c.weight, c.in_comp));
        }
        arena.desugar_actions = extracted.desugar_actions.clone();
        arena
    }

    pub fn from_constraints(constraints: &[Constraint]) -> Self {
        let mut arena = Self::new();
        for c in constraints {
            let u = arena.add_var(c.v1.clone());
            let v = arena.add_var(c.v2.clone());
            arena.edges.push((u, v, c.weight, c.in_comp));
        }
        arena
    }

    pub fn from_formula(
        arena: &FormulaArena,
        formula_idx: usize,
        cfg: &EvalConfig,
        budget: &ResourceBudget,
    ) -> Result<Self, CoreError> {
        let extracted = extract_constraints_checked(arena, formula_idx, 0, false, cfg, budget)?;
        Ok(Self::from_extracted(&extracted))
    }

    pub fn collapse_scc_0_weight(&mut self) {
        // SCC contraction is performed natively inside evaluate_topology.
    }

    /// Returns Strongly Connected Components for 0-weight edges using iterative Tarjan's algorithm.
    pub fn tarjan_scc(&self) -> Vec<Vec<usize>> {
        self.tarjan_scc_filtered(true)
    }

    /// Returns Strongly Connected Components across all directed edges using iterative Tarjan's algorithm.
    pub fn tarjan_scc_all_edges(&self) -> Vec<Vec<usize>> {
        self.tarjan_scc_filtered(false)
    }

    fn tarjan_scc_filtered(&self, zero_weight_only: bool) -> Vec<Vec<usize>> {
        let n = self.vars.len();
        if n == 0 {
            return Vec::new();
        }

        let mut adj = vec![Vec::new(); n];
        for &(u, v, w, _) in &self.edges {
            if !zero_weight_only || w == 0 {
                adj[u].push(v);
            }
        }

        let mut dfn = vec![0usize; n];
        let mut low = vec![0usize; n];
        let mut on_stack = vec![false; n];
        let mut tarjan_stack = Vec::new();
        let mut timer = 1usize;
        let mut sccs = Vec::new();

        for start in 0..n {
            if dfn[start] != 0 {
                continue;
            }
            let mut call_stack: Vec<(usize, usize)> = vec![(start, 0)];
            dfn[start] = timer;
            low[start] = timer;
            timer += 1;
            tarjan_stack.push(start);
            on_stack[start] = true;

            while let Some((u, ni)) = call_stack.last().copied() {
                if ni < adj[u].len() {
                    call_stack.last_mut().unwrap().1 = ni + 1;
                    let v = adj[u][ni];
                    if dfn[v] == 0 {
                        dfn[v] = timer;
                        low[v] = timer;
                        timer += 1;
                        tarjan_stack.push(v);
                        on_stack[v] = true;
                        call_stack.push((v, 0));
                    } else if on_stack[v] {
                        low[u] = low[u].min(dfn[v]);
                    }
                } else {
                    call_stack.pop();
                    if let Some(&(p, _)) = call_stack.last() {
                        low[p] = low[p].min(low[u]);
                    }
                    if low[u] == dfn[u] {
                        let mut scc = Vec::new();
                        while let Some(w) = tarjan_stack.pop() {
                            on_stack[w] = false;
                            scc.push(w);
                            if w == u {
                                break;
                            }
                        }
                        sccs.push(scc);
                    }
                }
            }
        }

        sccs
    }

    pub fn kosaraju_scc(&self) -> Vec<Vec<usize>> {
        self.tarjan_scc()
    }

    pub fn contract_graph(&self, sccs: &[Vec<usize>]) -> (Vec<usize>, Vec<(usize, usize, i32)>, Vec<usize>) {
        let n = self.vars.len();
        let mut rep = vec![0; n];
        for scc in sccs {
            let r = *scc.iter().min().unwrap_or(&0);
            for &u in scc {
                rep[u] = r;
            }
        }

        let mut c_vars = Vec::new();
        let mut c_vars_set = HashSet::new();
        for &r in &rep {
            if c_vars_set.insert(r) {
                c_vars.push(r);
            }
        }

        let mut c_edges_set = HashSet::new();
        let mut c_edges = Vec::new();
        for &(u, v, w, _) in &self.edges {
            let ru = rep[u];
            let rv = rep[v];
            if (ru != rv || w != 0) && c_edges_set.insert((ru, rv, w)) {
                c_edges.push((ru, rv, w));
            }
        }

        (c_vars, c_edges, rep)
    }

    fn var_name(&self, u: usize) -> String {
        let var = &self.vars[u];
        format!("{}_{}", var_name_plain(&var.0), var.1)
    }

    /// Unified subsystem classifier matching `nf-validate::classifySubsystems`.
    /// Checks NFP and NFI per scope relative to `base_var` (or max free variable weight).
    pub fn classify_subsystems(&self, d: &[i32]) -> (bool, bool) {
        self.classify_subsystems_with_base(d, None)
    }

    pub fn classify_subsystems_with_base(&self, d: &[i32], base_var: Option<&Var>) -> (bool, bool) {
        let mut by_scope: BTreeMap<usize, Vec<(usize, &Var)>> = BTreeMap::new();
        for (i, ScopedVar(v, scope)) in self.vars.iter().enumerate() {
            by_scope.entry(*scope).or_default().push((i, v));
        }

        let mut is_nfp = true;
        let mut is_nfi = true;

        for (_, entries) in by_scope {
            if entries.is_empty() {
                continue;
            }
            let base_weight: i32 = if let Some(bv) = base_var {
                entries
                    .iter()
                    .find(|(_, v)| *v == bv)
                    .map(|(i, _)| d[*i])
                    .unwrap_or(0)
            } else {
                let free_max = entries
                    .iter()
                    .filter_map(|(i, v)| match v {
                        Var::Bound(_) | Var::StCanBound(_, _) => None,
                        Var::Free(_) | Var::ConstOcc(_, _) | Var::StCanFree(_, _) => Some(d[*i]),
                    })
                    .max();
                free_max.unwrap_or_else(|| entries.iter().map(|(i, _)| d[*i]).max().unwrap_or(0))
            };

            for (i, v) in entries {
                let w = d[i];
                if w > base_weight.saturating_add(1) {
                    is_nfi = false;
                }
                match v {
                    Var::Bound(_) | Var::StCanBound(_, _) => {
                        if w > base_weight {
                            is_nfp = false;
                        }
                    }
                    Var::Free(_) | Var::ConstOcc(_, _) | Var::StCanFree(_, _) => {
                        if w > base_weight.saturating_add(1) {
                            is_nfp = false;
                        }
                    }
                }
            }
        }

        (is_nfp, is_nfi)
    }

    fn all_edges_bidirectional(&self) -> bool {
        let mut edge_set: HashSet<(usize, usize, i32)> = HashSet::with_capacity(self.edges.len());
        for &(u, v, w, _) in &self.edges {
            edge_set.insert((u, v, w));
        }
        for &(u, v, w, _) in &self.edges {
            if let Some(neg_w) = w.checked_neg() {
                if !edge_set.contains(&(v, u, neg_w)) {
                    return false;
                }
            } else {
                return false;
            }
        }
        true
    }

    /// Fast Path 1: O(V+E) BFS potential solver for pure equality-constraint graphs
    /// (all `Eq`, `Mem`, `QPair`, `QProj1`, `QProj2` formulas).
    fn solve_equality_bfs(&self) -> Result<Vec<i32>, BfsError> {
        let n = self.vars.len();
        let mut adj: Vec<Vec<(usize, i32)>> = vec![Vec::new(); n];
        for &(u, v, w, _) in &self.edges {
            if u == v && w < 0 {
                return Err(BfsError::NegativeCycle(vec![(u, v, w)]));
            }
            adj[u].push((v, w));
        }

        let mut visited = vec![false; n];
        let mut dist: Vec<i64> = vec![0; n];
        let mut depth: Vec<usize> = vec![0; n];
        let mut parent: Vec<Option<(usize, i32)>> = vec![None; n];

        for root in 0..n {
            if visited[root] {
                continue;
            }
            visited[root] = true;
            dist[root] = 0;
            depth[root] = 0;
            let mut queue = VecDeque::new();
            queue.push_back(root);

            while let Some(u) = queue.pop_front() {
                let du = dist[u];
                for &(v, w) in &adj[u] {
                    let expected = du.checked_add(w as i64).ok_or_else(|| {
                        BfsError::Overflow("Numeric overflow in equality BFS potential walk".to_string())
                    })?;
                    if !visited[v] {
                        visited[v] = true;
                        dist[v] = expected;
                        depth[v] = depth[u] + 1;
                        parent[v] = Some((u, w));
                        queue.push_back(v);
                    } else if dist[v] != expected {
                        // Extract exact simple negative cycle via BFS-tree LCA
                        let mut a = v;
                        let mut b = u;
                        let mut up_from_v: Vec<(usize, usize, i32)> = Vec::new();
                        let mut down_to_u: Vec<(usize, usize, i32)> = Vec::new();
                        let mut fuel = n + 2;
                        while a != b && fuel > 0 {
                            fuel -= 1;
                            if depth[a] >= depth[b] {
                                if let Some((pa, wa)) = parent[a] {
                                    let neg_wa = wa.checked_neg().ok_or_else(|| {
                                        BfsError::Overflow(
                                            "Numeric overflow negating BFS edge weight".to_string(),
                                        )
                                    })?;
                                    up_from_v.push((a, pa, neg_wa));
                                    a = pa;
                                } else {
                                    break;
                                }
                            } else if let Some((pb, wb)) = parent[b] {
                                down_to_u.push((pb, b, wb));
                                b = pb;
                            } else {
                                break;
                            }
                        }
                        down_to_u.reverse();
                        let mut raw_cycle = up_from_v;
                        raw_cycle.extend(down_to_u);
                        raw_cycle.push((u, v, w));

                        let total_w = raw_cycle
                            .iter()
                            .try_fold(0i64, |acc, (_, _, ew)| acc.checked_add(*ew as i64))
                            .ok_or_else(|| {
                                BfsError::Overflow("Numeric overflow summing BFS cycle weights".to_string())
                            })?;
                        let final_cycle = if total_w < 0 {
                            raw_cycle
                        } else {
                            let mut rev = Vec::with_capacity(raw_cycle.len());
                            for (eu, ev, ew) in raw_cycle.into_iter().rev() {
                                let neg_ew = ew.checked_neg().ok_or_else(|| {
                                    BfsError::Overflow(
                                        "Numeric overflow negating reversed BFS cycle edge".to_string(),
                                    )
                                })?;
                                rev.push((ev, eu, neg_ew));
                            }
                            rev
                        };
                        return Err(BfsError::NegativeCycle(final_cycle));
                    }
                }
            }
        }

        let mut out = Vec::with_capacity(n);
        for x in dist {
            out.push(i32::try_from(x).map_err(|_| {
                BfsError::Overflow("Numeric overflow converting BFS depth to i32".to_string())
            })?);
        }
        Ok(out)
    }

    /// Total O(E) witness verification matching Lean's `verifyWitness`.
    pub fn verify_witness(&self, d: &[i32]) -> bool {
        if d.len() != self.vars.len() {
            return false;
        }
        self.edges
            .iter()
            .all(|&(u, v, w, _)| (d[v] as i64) - (d[u] as i64) <= (w as i64))
    }

    /// Total negative cycle verifier matching Lean's `verifyNegativeCycle`.
    pub fn verify_negative_cycle(&self, cyc: &[(usize, usize, i32)]) -> bool {
        if cyc.is_empty() {
            return false;
        }
        let edge_set: HashSet<(usize, usize, i32)> =
            self.edges.iter().map(|&(u, v, w, _)| (u, v, w)).collect();
        let mut total: i64 = 0;
        for i in 0..cyc.len() {
            let (u, v, w) = cyc[i];
            if !edge_set.contains(&(u, v, w)) {
                return false;
            }
            let next_u = cyc[(i + 1) % cyc.len()].0;
            if v != next_u {
                return false;
            }
            total = match total.checked_add(w as i64) {
                Some(t) => t,
                None => return false,
            };
        }
        total < 0
    }

    fn format_collision(&self, cycle: &[(usize, usize, i32)]) -> String {
        let lambda_star = match ExecutionLimits::compute_for_graph(self) {
            Some(limits) => limits.mcm,
            None => {
                if !cycle.is_empty() {
                    let sum: i64 = cycle.iter().map(|(_, _, w)| *w as i64).sum();
                    sum as f64 / cycle.len() as f64
                } else {
                    f64::NEG_INFINITY
                }
            }
        };

        let mut result = String::new();
        result.push_str(&format!(
            "Extensionality Collision: Negative-weight cycle detected (μ* = {:.4})!\n",
            lambda_star
        ));
        result.push_str("Engine halted safely (K_ITERATION_HALT)\n");
        result.push_str("Topological Trace: ");

        let mut sum_str = Vec::new();
        let mut total_weight: i64 = 0;
        for &(u, v, w) in cycle {
            sum_str.push(format!("{} -> {} ({})", self.var_name(u), self.var_name(v), w));
            total_weight += w as i64;
        }

        result.push_str(&sum_str.join(" + "));
        result.push_str(&format!(" = {}", total_weight));
        result
    }

    /// Evaluates the topological structure using a per-scope 3-tier solver
    /// (matching Lean's `evaluateClausePartitioned`):
    /// 1. O(V+E) BFS potential solver for pure equality scopes (`Eq`/`Mem`/`QPair`/`QProj*`).
    /// 2. O(V+E) Tarjan 0-weight SCC contraction + Kahn DAG shortest path.
    /// 3. Checked i64 Bellman-Ford fallback with exact closed negative-cycle extraction.
    ///
    /// Partitioning by quantifier scope ensures a single directed edge (`<`, `App`, `Lam`)
    /// in one scope does not disable Fast Path 1 in unrelated scopes. Both positive witnesses
    /// and negative cycles are checked by total O(E) verifiers matching Lean's
    /// `verifyWitness` / `verifyNegativeCycle`.
    pub fn evaluate_topology(&mut self) -> Result<(Vec<i32>, Vec<String>, bool, bool), String> {
        self.last_cycle_edges.clear();
        let n = self.vars.len();
        if n == 0 {
            return Ok((Vec::new(), self.desugar_actions.clone(), true, true));
        }

        let all_intra_scope = self
            .edges
            .iter()
            .all(|&(u, v, _, _)| self.vars[u].1 == self.vars[v].1);

        if all_intra_scope {
            let mut scope_nodes: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for (i, sv) in self.vars.iter().enumerate() {
                scope_nodes.entry(sv.1).or_default().push(i);
            }

            if scope_nodes.len() > 1 {
                let mut scope_edges: BTreeMap<usize, Vec<(usize, usize, i32, bool)>> =
                    BTreeMap::new();
                for &(u, v, w, in_comp) in &self.edges {
                    scope_edges
                        .entry(self.vars[u].1)
                        .or_default()
                        .push((u, v, w, in_comp));
                }

                let mut combined_depths = vec![0i32; n];
                for (scope, global_nodes) in scope_nodes {
                    let mut sub = GraphArena::new();
                    let mut global_to_local: HashMap<usize, usize> =
                        HashMap::with_capacity(global_nodes.len());
                    for &g_idx in &global_nodes {
                        let l_idx = sub.add_var(self.vars[g_idx].clone());
                        global_to_local.insert(g_idx, l_idx);
                    }
                    if let Some(edges) = scope_edges.get(&scope) {
                        for &(u, v, w, in_comp) in edges {
                            let lu = global_to_local[&u];
                            let lv = global_to_local[&v];
                            sub.edges.push((lu, lv, w, in_comp));
                        }
                    }

                    match sub.evaluate_single_partition() {
                        Ok(local_d) => {
                            for (l_idx, &g_idx) in global_nodes.iter().enumerate() {
                                combined_depths[g_idx] = local_d[l_idx];
                            }
                        }
                        Err((err_msg, local_cycle)) => {
                            if !local_cycle.is_empty() {
                                let mapped: Vec<(usize, usize, i32)> = local_cycle
                                    .into_iter()
                                    .map(|(lu, lv, w)| (global_nodes[lu], global_nodes[lv], w))
                                    .collect();
                                if !self.verify_negative_cycle(&mapped) {
                                    return Err(
                                        "Internal solver error: partitioned negative cycle failed verification"
                                            .to_string(),
                                    );
                                }
                                self.last_cycle_edges = mapped.clone();
                                return Err(self.format_collision(&mapped));
                            }
                            return Err(err_msg);
                        }
                    }
                }

                if !self.verify_witness(&combined_depths) {
                    return Err(
                        "Internal solver error: partitioned witness failed verification"
                            .to_string(),
                    );
                }
                let (is_nfp, is_nfi) = self.classify_subsystems(&combined_depths);
                return Ok((combined_depths, self.desugar_actions.clone(), is_nfp, is_nfi));
            }
        }

        match self.evaluate_single_partition() {
            Ok(d) => {
                if !self.verify_witness(&d) {
                    return Err("Internal solver error: witness failed verification".to_string());
                }
                let (is_nfp, is_nfi) = self.classify_subsystems(&d);
                Ok((d, self.desugar_actions.clone(), is_nfp, is_nfi))
            }
            Err((err_msg, cycle)) => {
                if !cycle.is_empty() {
                    if !self.verify_negative_cycle(&cycle) {
                        return Err(
                            "Internal solver error: negative cycle failed verification".to_string(),
                        );
                    }
                    self.last_cycle_edges = cycle.clone();
                    Err(self.format_collision(&cycle))
                } else {
                    Err(err_msg)
                }
            }
        }
    }

    /// Evaluates a single scope partition using the 3-tier solver (BFS -> Tarjan+Kahn -> Bellman-Ford).
    fn evaluate_single_partition(&self) -> Result<Vec<i32>, (String, Vec<(usize, usize, i32)>)> {
        let n = self.vars.len();
        if n == 0 {
            return Ok(Vec::new());
        }

        // Fast Path 1: O(V+E) BFS potential walk when all constraints are bidirectional equalities
        if self.all_edges_bidirectional() {
            match self.solve_equality_bfs() {
                Ok(d) => {
                    if !self.verify_witness(&d) {
                        return Err((
                            "Internal solver error: BFS witness failed verification".to_string(),
                            Vec::new(),
                        ));
                    }
                    return Ok(d);
                }
                Err(BfsError::Overflow(msg)) => {
                    return Err((msg, Vec::new()));
                }
                Err(BfsError::NegativeCycle(cycle)) => {
                    if !self.verify_negative_cycle(&cycle) {
                        return Err((
                            "Internal solver error: BFS negative cycle failed verification"
                                .to_string(),
                            Vec::new(),
                        ));
                    }
                    return Err((String::new(), cycle));
                }
            }
        }

        // Fast Path 2: O(V+E) Tarjan SCC + Kahn DAG Shortest Path
        let sccs = self.tarjan_scc();
        let (c_vars, c_edges, reps) = self.contract_graph(&sccs);

        let mut in_degree: HashMap<usize, usize> = HashMap::new();
        for &u in &c_vars {
            in_degree.insert(u, 0);
        }
        let mut adj: HashMap<usize, Vec<(usize, i32)>> = HashMap::new();
        let mut has_self_neg = false;
        for &(u, v, w) in &c_edges {
            if u == v && w < 0 {
                has_self_neg = true;
            } else if u != v {
                adj.entry(u).or_default().push((v, w));
                *in_degree.entry(v).or_insert(0) += 1;
            }
        }

        if !has_self_neg {
            let mut queue = VecDeque::new();
            for &u in &c_vars {
                if in_degree.get(&u).copied().unwrap_or(0) == 0 {
                    queue.push_back(u);
                }
            }

            let mut order = Vec::with_capacity(c_vars.len());
            while let Some(u) = queue.pop_front() {
                order.push(u);
                if let Some(neighbors) = adj.get(&u) {
                    for &(v, _) in neighbors {
                        if let Some(deg) = in_degree.get_mut(&v) {
                            *deg -= 1;
                            if *deg == 0 {
                                queue.push_back(v);
                            }
                        }
                    }
                }
            }

            if order.len() == c_vars.len() {
                let mut c_d: HashMap<usize, i64> = HashMap::new();
                for &u in &c_vars {
                    c_d.insert(u, 0);
                }
                for &u in &order {
                    let du = *c_d.get(&u).unwrap_or(&0);
                    if let Some(neighbors) = adj.get(&u) {
                        for &(v, w) in neighbors {
                            let dv = *c_d.get(&v).unwrap_or(&0);
                            let cand = du.checked_add(w as i64).ok_or_else(|| {
                                ("Numeric overflow in DAG shortest path".to_string(), Vec::new())
                            })?;
                            if cand < dv {
                                c_d.insert(v, cand);
                            }
                        }
                    }
                }

                let mut d = vec![0i32; n];
                for i in 0..n {
                    let val = *c_d.get(&reps[i]).unwrap_or(&0);
                    d[i] = i32::try_from(val).map_err(|_| {
                        (
                            "Numeric overflow converting witness depth".to_string(),
                            Vec::new(),
                        )
                    })?;
                }

                if self.verify_witness(&d) {
                    return Ok(d);
                }
            }
        }

        // Fallback: O(V*E) Checked i64 Bellman-Ford
        let mut d = vec![0i64; n];
        let mut p: Vec<Option<(usize, i32)>> = vec![None; n];

        for _ in 0..n.saturating_sub(1) {
            let mut changed = false;
            for &(u, v, w, _) in &self.edges {
                let cand = d[u].checked_add(w as i64).ok_or_else(|| {
                    ("Numeric overflow in Bellman-Ford".to_string(), Vec::new())
                })?;
                if cand < d[v] {
                    d[v] = cand;
                    p[v] = Some((u, w));
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        let mut collision_vertex = None;
        for &(u, v, w, _) in &self.edges {
            let cand = d[u].checked_add(w as i64).ok_or_else(|| {
                (
                    "Numeric overflow in Bellman-Ford cycle check".to_string(),
                    Vec::new(),
                )
            })?;
            if cand < d[v] {
                d[v] = cand;
                p[v] = Some((u, w));
                collision_vertex = Some(v);
                break;
            }
        }

        if let Some(mut curr) = collision_vertex {
            for _ in 0..n {
                if let Some((prev, _)) = p[curr] {
                    curr = prev;
                } else {
                    break;
                }
            }

            let cycle_start = curr;
            let mut cycle = Vec::new();
            let mut fuel = n + 1;

            while fuel > 0 {
                fuel -= 1;
                if let Some((prev, w)) = p[curr] {
                    cycle.push((prev, curr, w));
                    curr = prev;
                    if curr == cycle_start {
                        break;
                    }
                } else {
                    break;
                }
            }

            cycle.reverse();
            if !self.verify_negative_cycle(&cycle) {
                return Err((
                    "Internal solver error: Bellman-Ford negative cycle failed verification"
                        .to_string(),
                    Vec::new(),
                ));
            }
            return Err((String::new(), cycle));
        }

        let mut d_i32 = Vec::with_capacity(n);
        for val in d {
            d_i32.push(i32::try_from(val).map_err(|_| {
                (
                    "Numeric overflow converting Bellman-Ford depth".to_string(),
                    Vec::new(),
                )
            })?);
        }
        if !self.verify_witness(&d_i32) {
            return Err((
                "Internal solver error: Bellman-Ford witness failed verification".to_string(),
                Vec::new(),
            ));
        }
        Ok(d_i32)
    }

    /// Extract Minimal Conflict Clauses for Vector Superposition (IDL Masking).
    pub fn extract_conflict_clauses(&mut self) -> Vec<Vec<usize>> {
        let n = self.vars.len();
        let mut d = vec![0i64; n];
        let mut p: Vec<Option<(usize, i32)>> = vec![None; n];

        for _ in 0..n.saturating_sub(1) {
            for &(u, v, w, _) in &self.edges {
                if let Some(cand) = d[u].checked_add(w as i64) {
                    if cand < d[v] {
                        d[v] = cand;
                        p[v] = Some((u, w));
                    }
                }
            }
        }

        let mut conflict_clauses = Vec::new();
        for &(u, v, w, _) in &self.edges {
            if let Some(cand) = d[u].checked_add(w as i64) {
                if cand < d[v] {
                    p[v] = Some((u, w));
                    let mut curr = v;
                    for _ in 0..n {
                        if let Some((prev, _)) = p[curr] {
                            curr = prev;
                        }
                    }

                    let cycle_start = curr;
                    let mut cycle = Vec::new();
                    let mut fuel = n + 1;
                    while fuel > 0 {
                        fuel -= 1;
                        if let Some((prev, _)) = p[curr] {
                            cycle.push(curr);
                            curr = prev;
                            if curr == cycle_start {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                    cycle.reverse();

                    let mut sorted_cycle = cycle.clone();
                    sorted_cycle.sort();

                    let is_duplicate = conflict_clauses.iter().any(|c: &Vec<usize>| {
                        let mut sc = c.clone();
                        sc.sort();
                        sc == sorted_cycle
                    });

                    if !is_duplicate && !cycle.is_empty() {
                        conflict_clauses.push(cycle);
                    }
                }
            }
        }

        conflict_clauses
    }

    /// Evaluates a formula under strict conjunctive weak stratification with `cfg`.
    pub fn evaluate_formula_with_config(
        arena: &FormulaArena,
        formula_idx: usize,
        cfg: &EvalConfig,
        budget: &ResourceBudget,
    ) -> Result<(Vec<i32>, Vec<String>, bool, bool), String> {
        let mut graph =
            GraphArena::from_formula(arena, formula_idx, cfg, budget).map_err(|e| e.to_string())?;
        graph.evaluate_topology()
    }

    /// Backwards-compatible entrypoint (now enforces strict conjunctive weak stratification
    /// across all atoms under `EvalConfig::default()`, removing the unsound DNF loophole).
    pub fn evaluate_dnf_formula(
        arena: &FormulaArena,
        formula_idx: usize,
        budget: &ResourceBudget,
    ) -> Result<(Vec<i32>, Vec<String>, bool, bool), String> {
        Self::evaluate_formula_with_config(arena, formula_idx, &EvalConfig::default(), budget)
    }

    pub fn topological_sort(&self) -> Option<Vec<usize>> {
        let n = self.vars.len();
        let mut in_degree = vec![0; n];
        let mut adj = vec![Vec::new(); n];

        for &(u, v, _, _) in &self.edges {
            adj[u].push(v);
            in_degree[v] += 1;
        }

        let mut queue = VecDeque::new();
        for i in 0..n {
            if in_degree[i] == 0 {
                queue.push_back(i);
            }
        }

        let mut order = Vec::new();
        while let Some(u) = queue.pop_front() {
            order.push(u);
            for &v in &adj[u] {
                in_degree[v] -= 1;
                if in_degree[v] == 0 {
                    queue.push_back(v);
                }
            }
        }

        if order.len() == n {
            Some(order)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod negative_control_tests {
    use super::*;

    #[test]
    fn test_bfs_i32_overflow_returns_err_not_clamp() {
        // Pure bidirectional equality graph where true potential exceeds i32::MAX:
        // d[v1] - d[v0] = i32::MAX, d[v2] - d[v1] = 1 => d[v2] = i32::MAX + 1 (overflow!)
        let mut g = GraphArena::new();
        let v0 = g.add_var(ScopedVar(Var::Free("v0".into()), 0));
        let v1 = g.add_var(ScopedVar(Var::Free("v1".into()), 0));
        let v2 = g.add_var(ScopedVar(Var::Free("v2".into()), 0));
        g.edges.push((v0, v1, i32::MAX, false));
        g.edges.push((v1, v0, -i32::MAX, false));
        g.edges.push((v1, v2, 1, false));
        g.edges.push((v2, v1, -1, false));

        let err = g
            .evaluate_topology()
            .expect_err("i32::MAX + 1 equality chain must error, not silently clamp");
        assert!(
            err.to_lowercase().contains("overflow"),
            "expected overflow error, got: {}",
            err
        );
        assert!(
            !err.contains("Extensionality Collision"),
            "overflow must not be misreported as Extensionality Collision"
        );
    }

    #[test]
    fn test_bellman_ford_near_zero_negative_cycle_is_verified() {
        // Directed 4-node cycle: 0 -> 1 (0), 1 -> 2 (0), 2 -> 3 (0), 3 -> 0 (-1)
        let mut g = GraphArena::new();
        let v0 = g.add_var(ScopedVar(Var::Free("a".into()), 0));
        let v1 = g.add_var(ScopedVar(Var::Free("b".into()), 0));
        let v2 = g.add_var(ScopedVar(Var::Free("c".into()), 0));
        let v3 = g.add_var(ScopedVar(Var::Free("d".into()), 0));
        g.edges.push((v0, v1, 0, false));
        g.edges.push((v1, v2, 0, false));
        g.edges.push((v2, v3, 0, false));
        g.edges.push((v3, v0, -1, false));

        let err = g.evaluate_topology().expect_err("negative cycle must fail");
        assert!(err.contains("Extensionality Collision"));
        assert!(g.verify_negative_cycle(&g.last_cycle_edges));
    }

    #[test]
    fn test_invariance_under_bijective_alpha_renaming() {
        use crate::ast::{Atomic, Formula, FormulaArena};

        let eval_chain = |a: &str, b: &str, c: &str, bound_name: &str| {
            let mut arena = FormulaArena::new();
            let ab = arena.add(Formula::Atom(Atomic::Mem(
                Var::Free(a.into()),
                Var::Free(b.into()),
            )));
            let bc = arena.add(Formula::Atom(Atomic::Mem(
                Var::Free(b.into()),
                Var::Free(c.into()),
            )));
            let b_eq = arena.add(Formula::Atom(Atomic::Eq(Var::Bound(0), Var::Bound(0))));
            let q = arena.add(Formula::Univ(1, bound_name.into(), b_eq));
            let c1 = arena.add(Formula::Conj(ab, bc));
            let root = arena.add(Formula::Conj(c1, q));
            let mut g = GraphArena::from_formula(
                &arena,
                root,
                &EvalConfig::strict(),
                &ResourceBudget::default(),
            )
            .unwrap();
            let (depths, _, _, _) = g.evaluate_topology().expect("chain must stratify");
            assert!(g.verify_witness(&depths));
            let idx_a = g.var_to_idx[&ScopedVar(Var::Free(a.into()), 0)];
            let idx_c = g.var_to_idx[&ScopedVar(Var::Free(c.into()), 0)];
            depths[idx_c] - depths[idx_a]
        };

        assert_eq!(
            eval_chain("x", "y", "z", "u"),
            eval_chain("alpha", "beta", "gamma", "theta")
        );
        assert_eq!(eval_chain("x", "y", "z", "u"), 2);
    }

    #[test]
    fn test_invariance_under_connective_operand_permutation() {
        use crate::ast::{Atomic, Formula, FormulaArena};

        let build_and_eval = |swap: bool, paradox: bool| -> bool {
            let mut arena = FormulaArena::new();
            let f1 = arena.add(Formula::Atom(Atomic::Mem(
                Var::Free("x".into()),
                Var::Free("y".into()),
            )));
            let f2 = if paradox {
                arena.add(Formula::Atom(Atomic::Mem(
                    Var::Free("y".into()),
                    Var::Free("x".into()),
                )))
            } else {
                arena.add(Formula::Atom(Atomic::Mem(
                    Var::Free("y".into()),
                    Var::Free("z".into()),
                )))
            };
            let root = if swap {
                arena.add(Formula::Conj(f2, f1))
            } else {
                arena.add(Formula::Conj(f1, f2))
            };
            let mut g = GraphArena::from_formula(
                &arena,
                root,
                &EvalConfig::strict(),
                &ResourceBudget::default(),
            )
            .unwrap();
            match g.evaluate_topology() {
                Ok((depths, _, _, _)) => {
                    assert!(g.verify_witness(&depths));
                    true
                }
                Err(_) => {
                    assert!(g.verify_negative_cycle(&g.last_cycle_edges));
                    false
                }
            }
        };

        assert_eq!(build_and_eval(false, false), build_and_eval(true, false));
        assert!(build_and_eval(false, false));
        assert_eq!(build_and_eval(false, true), build_and_eval(true, true));
        assert!(!build_and_eval(false, true));
    }

    #[test]
    fn test_strict_implies_pure_nf_monotonicity() {
        use crate::ast::{Atomic, Formula, FormulaArena};

        let cases: Vec<(Var, Var, bool)> = vec![
            (Var::Free("x".into()), Var::Free("y".into()), true),
            (Var::Free("V".into()), Var::Free("V".into()), false),
            (Var::Free("x".into()), Var::Free("x".into()), false),
        ];

        for (lhs, rhs, expected_strict_sat) in cases {
            let mut arena = FormulaArena::new();
            let root = arena.add(Formula::Atom(Atomic::Mem(lhs, rhs)));

            let mut g_strict = GraphArena::from_formula(
                &arena,
                root,
                &EvalConfig::strict(),
                &ResourceBudget::default(),
            )
            .unwrap();
            let strict_ok = g_strict.evaluate_topology().is_ok();
            assert_eq!(strict_ok, expected_strict_sat);

            let mut g_default = GraphArena::from_formula(
                &arena,
                root,
                &EvalConfig::default(),
                &ResourceBudget::default(),
            )
            .unwrap();
            let default_ok = g_default.evaluate_topology().is_ok();

            if strict_ok {
                assert!(
                    default_ok,
                    "Every strictly stratifiable formula must also stratify under SC bedrock"
                );
            }
        }
    }

    #[test]
    fn test_per_scope_partitioning_isolates_directed_edges_and_cycles() {
        // Scope 0: pure bidirectional equality/membership chain (uses Fast Path 1 BFS)
        // Scope 1: directed `<` constraint (non-bidirectional)
        let mut arena = FormulaArena::new();
        let xy = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("x".into()),
            Var::Free("y".into()),
        )));
        let yz = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("y".into()),
            Var::Free("z".into()),
        )));
        let scope0 = arena.add(Formula::Conj(xy, yz));

        let lt_ab = arena.add(Formula::Atom(Atomic::Lt(
            Var::Free("a".into()),
            Var::Free("b".into()),
        )));
        let scope1 = arena.add(Formula::Univ(1, "u".into(), lt_ab));

        let root = arena.add(Formula::Conj(scope0, scope1));
        let mut g = GraphArena::from_formula(
            &arena,
            root,
            &EvalConfig::strict(),
            &ResourceBudget::default(),
        )
        .unwrap();
        assert!(!g.all_edges_bidirectional(), "global graph contains directed edge");
        let (depths, _, _, _) = g.evaluate_topology().expect("mixed-scope graph must stratify");
        assert!(g.verify_witness(&depths));
        let ix = g.var_to_idx[&ScopedVar(Var::Free("x".into()), 0)];
        let iz = g.var_to_idx[&ScopedVar(Var::Free("z".into()), 0)];
        let ia = g.var_to_idx[&ScopedVar(Var::Free("a".into()), 0)];
        let ib = g.var_to_idx[&ScopedVar(Var::Free("b".into()), 0)];
        assert_eq!(depths[iz] - depths[ix], 2);
        assert!(depths[ia] <= depths[ib] - 1);

        // Now add a negative cycle exclusively inside scope 1 and verify global cycle mapping
        let lt_ba = arena.add(Formula::Atom(Atomic::Lt(
            Var::Free("b".into()),
            Var::Free("a".into()),
        )));
        let bad_scope1 = arena.add(Formula::Conj(lt_ab, lt_ba));
        let bad_univ = arena.add(Formula::Univ(1, "u".into(), bad_scope1));
        let bad_root = arena.add(Formula::Conj(scope0, bad_univ));
        let mut g_bad = GraphArena::from_formula(
            &arena,
            bad_root,
            &EvalConfig::strict(),
            &ResourceBudget::default(),
        )
        .unwrap();
        let err = g_bad.evaluate_topology().expect_err("scope 1 contradiction must fail");
        assert!(err.contains("Extensionality Collision"));
        assert!(g_bad.verify_negative_cycle(&g_bad.last_cycle_edges));
    }

    #[test]
    fn test_defining_binder_scoping_catches_cross_binder_contradictions() {
        let budget = ResourceBudget::default();

        // 1. Free variables across a quantifier: x ∈ y ∧ ∀z. (y ∈ x) MUST fail
        let mut arena = FormulaArena::new();
        let xy = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("x".into()),
            Var::Free("y".into()),
        )));
        let yx = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("y".into()),
            Var::Free("x".into()),
        )));
        let fz = arena.add(Formula::Univ(1, "z".into(), yx));
        let root1 = arena.add(Formula::Conj(xy, fz));
        let mut g1 = GraphArena::from_formula(&arena, root1, &EvalConfig::default(), &budget).unwrap();
        assert!(
            g1.evaluate_topology().is_err(),
            "Free variables must share strata across quantifiers"
        );

        // 2. Outer bound variable across nested quantifier: ∀x. (x ∈ y ∧ ∃z. (y ∈ x)) MUST fail
        let mut arena2 = FormulaArena::new();
        let b0_y = arena2.add(Formula::Atom(Atomic::Mem(
            Var::Bound(0),
            Var::Free("y".into()),
        )));
        let y_b1 = arena2.add(Formula::Atom(Atomic::Mem(
            Var::Free("y".into()),
            Var::Bound(1),
        )));
        let ez = arena2.add(Formula::Exist(2, "z".into(), y_b1));
        let inner = arena2.add(Formula::Conj(b0_y, ez));
        let root2 = arena2.add(Formula::Univ(1, "x".into(), inner));
        let mut g2 = GraphArena::from_formula(&arena2, root2, &EvalConfig::default(), &budget).unwrap();
        assert!(
            g2.evaluate_topology().is_err(),
            "Outer bound variables must share strata across nested binders"
        );

        // 3. Sibling binders remain independent: (∀x. x ∈ y) ∧ (∀x. y ∈ x) MUST stratify
        let mut arena3 = FormulaArena::new();
        let b0_y_l = arena3.add(Formula::Atom(Atomic::Mem(
            Var::Bound(0),
            Var::Free("y".into()),
        )));
        let y_b0_r = arena3.add(Formula::Atom(Atomic::Mem(
            Var::Free("y".into()),
            Var::Bound(0),
        )));
        let u1 = arena3.add(Formula::Univ(1, "x".into(), b0_y_l));
        let u2 = arena3.add(Formula::Univ(2, "x".into(), y_b0_r));
        let root3 = arena3.add(Formula::Conj(u1, u2));
        let mut g3 = GraphArena::from_formula(&arena3, root3, &EvalConfig::default(), &budget).unwrap();
        let (depths, _, _, _) = g3
            .evaluate_topology()
            .expect("Sibling quantifiers must remain independent");
        assert!(g3.verify_witness(&depths));
    }
}
