use crate::ast::Var;
use crate::graph::{GraphArena, ScopedVar};
use std::fmt;

/// Strict SMT-LIB v2 S-expression AST.
/// Prevents raw string concatenation injection and ensures standard negative
/// numeral formatting (`(- k)`) accepted by Z3, cvc5, and Lean's `SmtIngest`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SExpr {
    Symbol(String),
    Keyword(String),
    Int(i64),
    Str(String),
    List(Vec<SExpr>),
}

impl SExpr {
    pub fn sym(s: impl Into<String>) -> Self {
        SExpr::Symbol(sanitize_symbol(&s.into()))
    }

    pub fn kw(s: impl Into<String>) -> Self {
        let raw = s.into();
        let clean = raw.trim_start_matches(':');
        SExpr::Keyword(format!(":{}", sanitize_symbol(clean)))
    }

    pub fn int(n: i64) -> Self {
        SExpr::Int(n)
    }

    pub fn str(s: impl Into<String>) -> Self {
        SExpr::Str(s.into())
    }

    pub fn list(items: Vec<SExpr>) -> Self {
        SExpr::List(items)
    }
}

impl fmt::Display for SExpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SExpr::Symbol(s) => write!(f, "{}", s),
            SExpr::Keyword(k) => write!(f, "{}", k),
            SExpr::Int(n) => {
                if *n < 0 {
                    write!(f, "(- {})", n.unsigned_abs())
                } else {
                    write!(f, "{}", n)
                }
            }
            SExpr::Str(s) => write!(f, "\"{}\"", escape_smt_string(s)),
            SExpr::List(items) => {
                write!(f, "(")?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, " ")?;
                    }
                    write!(f, "{}", item)?;
                }
                write!(f, ")")
            }
        }
    }
}

fn sanitize_symbol(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '=' | '<' | '>' | '.' | '!' | '@' | '$' | '%' | '^' | '&' | '*' | '~' | '/' | '?') {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "_empty".to_string()
    } else {
        out
    }
}

/// Escapes an SMT-LIB v2 string literal (`"` -> `""`) and collapses control
/// characters / newlines to keep metadata single-line and injection-safe.
pub fn escape_smt_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\"\""),
            '\r' | '\n' => out.push(' '),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Sanitizes text embedded inside an SMT-LIB `; ...` line comment so newlines
/// can never break out into raw SMT commands.
pub fn sanitize_smt_comment(s: &str) -> String {
    s.chars()
        .map(|c| if c == '\r' || c == '\n' || c.is_control() { ' ' } else { c })
        .collect()
}

/// Optional originating formula specification metadata attached to exported
/// SMT-LIB v2 blocks so Lean's `SmtIngest` can independently re-parse the formula
/// and verify exact QF_LIA edge-set parity before certifying witnesses or cycles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmtSpecMetadata<'a> {
    pub formula_source: &'a str,
    pub eval_mode: &'a str,
}

/// Exports a `GraphArena` stratification result in strict SMT-LIB v2 (`QF_LIA`) format.
///
/// Edge `(u, v, w)` encodes `d[v] - d[u] <= w`:
/// `(assert (<= (- v{v} v{u}) <w>))`
///
/// Negative weights are formatted strictly as `(- k)`. `(get-model)` is emitted
/// only for SAT witnesses. Both structured `:stratification-witness` (SAT) and
/// `:negative-cycle` (UNSAT) S-expressions are included so Lean 4's `SmtIngest`
/// can independently certify the witness or refutation via kernel-verified checkers.
pub fn export_smt_lib(
    arena: &GraphArena,
    formula_name: &str,
    collision_trace: Option<&str>,
    desugar_actions: &[String],
    success_depths: Option<&[i32]>,
) -> String {
    export_smt_lib_inner(arena, formula_name, None, collision_trace, desugar_actions, success_depths)
}

/// Exports an SMT-LIB v2 block with originating formula-source, evaluation-mode,
/// and structured `:var-map` metadata for end-to-end spec-parity verification.
pub fn export_smt_lib_with_spec(
    arena: &GraphArena,
    formula_name: &str,
    spec: SmtSpecMetadata<'_>,
    collision_trace: Option<&str>,
    desugar_actions: &[String],
    success_depths: Option<&[i32]>,
) -> String {
    export_smt_lib_inner(
        arena,
        formula_name,
        Some(spec),
        collision_trace,
        desugar_actions,
        success_depths,
    )
}

fn export_smt_lib_inner(
    arena: &GraphArena,
    formula_name: &str,
    spec: Option<SmtSpecMetadata<'_>>,
    collision_trace: Option<&str>,
    desugar_actions: &[String],
    success_depths: Option<&[i32]>,
) -> String {
    let mut lines: Vec<String> = Vec::new();
    let is_sat = success_depths.is_some() && collision_trace.is_none();

    lines.push("; === BEGIN STRATIFICATION WITNESS ===".to_string());
    lines.push(
        SExpr::list(vec![
            SExpr::sym("set-info"),
            SExpr::kw("formula-name"),
            SExpr::str(formula_name),
        ])
        .to_string(),
    );
    if let Some(meta) = spec {
        lines.push(
            SExpr::list(vec![
                SExpr::sym("set-info"),
                SExpr::kw("formula-source"),
                SExpr::str(meta.formula_source),
            ])
            .to_string(),
        );
        lines.push(
            SExpr::list(vec![
                SExpr::sym("set-info"),
                SExpr::kw("eval-mode"),
                SExpr::str(meta.eval_mode),
            ])
            .to_string(),
        );
        let var_map_entries: Vec<SExpr> = arena
            .vars
            .iter()
            .enumerate()
            .map(|(i, ScopedVar(v, scope))| match v {
                Var::Free(name) => SExpr::list(vec![
                    SExpr::sym(format!("v{}", i)),
                    SExpr::sym("free"),
                    SExpr::str(name),
                    SExpr::int(*scope as i64),
                ]),
                Var::Bound(idx) => SExpr::list(vec![
                    SExpr::sym(format!("v{}", i)),
                    SExpr::sym("bound"),
                    SExpr::int(*idx as i64),
                    SExpr::int(*scope as i64),
                ]),
                Var::ConstOcc(name, occ) => SExpr::list(vec![
                    SExpr::sym(format!("v{}", i)),
                    SExpr::sym("const-occ"),
                    SExpr::str(name),
                    SExpr::int(*occ as i64),
                    SExpr::int(*scope as i64),
                ]),
                Var::StCanFree(name, occ) => SExpr::list(vec![
                    SExpr::sym(format!("v{}", i)),
                    SExpr::sym("stcan-free"),
                    SExpr::str(name),
                    SExpr::int(*occ as i64),
                    SExpr::int(*scope as i64),
                ]),
                Var::StCanBound(idx, occ) => SExpr::list(vec![
                    SExpr::sym(format!("v{}", i)),
                    SExpr::sym("stcan-bound"),
                    SExpr::int(*idx as i64),
                    SExpr::int(*occ as i64),
                    SExpr::int(*scope as i64),
                ]),
            })
            .collect();
        lines.push(
            SExpr::list(vec![
                SExpr::sym("set-info"),
                SExpr::kw("var-map"),
                SExpr::list(var_map_entries),
            ])
            .to_string(),
        );
    }
    lines.push(
        SExpr::list(vec![
            SExpr::sym("set-info"),
            SExpr::kw("status"),
            SExpr::sym(if is_sat { "sat" } else { "unsat" }),
        ])
        .to_string(),
    );

    if let Some(trace) = collision_trace {
        lines.push(
            SExpr::list(vec![
                SExpr::sym("set-info"),
                SExpr::kw("extensionality-collision-trace"),
                SExpr::str(trace),
            ])
            .to_string(),
        );
    }

    if !is_sat && !arena.last_cycle_edges.is_empty() {
        let cycle_exprs: Vec<SExpr> = arena
            .last_cycle_edges
            .iter()
            .map(|&(u, v, w)| {
                SExpr::list(vec![
                    SExpr::sym(format!("v{}", u)),
                    SExpr::sym(format!("v{}", v)),
                    SExpr::int(w as i64),
                ])
            })
            .collect();
        lines.push(
            SExpr::list(vec![
                SExpr::sym("set-info"),
                SExpr::kw("negative-cycle"),
                SExpr::list(cycle_exprs),
            ])
            .to_string(),
        );
    }

    if !desugar_actions.is_empty() {
        let joined = desugar_actions.join("; ");
        lines.push(
            SExpr::list(vec![
                SExpr::sym("set-info"),
                SExpr::kw("desugar-actions"),
                SExpr::str(joined),
            ])
            .to_string(),
        );
    }

    if let Some(depths) = success_depths {
        let witness_pairs: Vec<SExpr> = depths
            .iter()
            .enumerate()
            .map(|(i, &d)| SExpr::list(vec![SExpr::sym(format!("v{}", i)), SExpr::int(d as i64)]))
            .collect();
        lines.push(
            SExpr::list(vec![
                SExpr::sym("set-info"),
                SExpr::kw("stratification-witness"),
                SExpr::list(witness_pairs),
            ])
            .to_string(),
        );

        let depth_summary: Vec<String> = depths
            .iter()
            .enumerate()
            .map(|(i, d)| format!("v{} -> {}", i, d))
            .collect();
        lines.push(
            SExpr::list(vec![
                SExpr::sym("set-info"),
                SExpr::kw("stratification-success-depths"),
                SExpr::str(depth_summary.join("; ")),
            ])
            .to_string(),
        );
    }

    lines.push(SExpr::list(vec![SExpr::sym("set-logic"), SExpr::sym("QF_LIA")]).to_string());
    lines.push(String::new());

    // Declare variables
    for (i, var) in arena.vars.iter().enumerate() {
        let name = format!("v{}", i);
        let ScopedVar(v, scope) = var;
        let orig_name = crate::graph::var_name_plain(v);
        lines.push(format!(
            "; original variable: {} scope: {}",
            sanitize_smt_comment(&orig_name),
            scope
        ));
        lines.push(
            SExpr::list(vec![
                SExpr::sym("declare-fun"),
                SExpr::sym(name),
                SExpr::list(vec![]),
                SExpr::sym("Int"),
            ])
            .to_string(),
        );
    }
    lines.push(String::new());

    // Assert constraints: edge (u, v, w) means d[v] - d[u] <= w
    for &(u, v, w, _) in &arena.edges {
        let expr = SExpr::list(vec![
            SExpr::sym("assert"),
            SExpr::list(vec![
                SExpr::sym("<="),
                SExpr::list(vec![
                    SExpr::sym("-"),
                    SExpr::sym(format!("v{}", v)),
                    SExpr::sym(format!("v{}", u)),
                ]),
                SExpr::int(w as i64),
            ]),
        ]);
        lines.push(expr.to_string());
    }

    lines.push(String::new());
    lines.push(SExpr::list(vec![SExpr::sym("check-sat")]).to_string());
    if is_sat {
        lines.push(SExpr::list(vec![SExpr::sym("get-model")]).to_string());
    }
    lines.push("; === END STRATIFICATION WITNESS ===".to_string());
    lines.push(String::new());

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_negative_numerals_use_smtlib2_syntax() {
        let mut graph = GraphArena::new();
        let i0 = graph.add_var(ScopedVar(Var::Free("x".to_string()), 0));
        let i1 = graph.add_var(ScopedVar(Var::Free("y".to_string()), 0));
        graph.edges.push((i0, i1, 1, false));
        graph.edges.push((i1, i0, -1, false));

        let smt = export_smt_lib(&graph, "mem_xy", None, &[], Some(&[0, 1]));
        assert!(smt.contains("(assert (<= (- v1 v0) 1))"));
        assert!(smt.contains("(assert (<= (- v0 v1) (- 1)))"));
        assert!(!smt.contains(" -1)"));
        assert!(smt.contains("(set-info :status sat)"));
        assert!(smt.contains("(set-info :stratification-witness ((v0 0) (v1 1)))"));
        assert!(smt.contains("(get-model)"));
    }

    #[test]
    fn test_unsat_omits_get_model_and_exports_cycle() {
        let mut graph = GraphArena::new();
        let i0 = graph.add_var(ScopedVar(Var::Free("x".to_string()), 0));
        graph.edges.push((i0, i0, 1, true));
        graph.edges.push((i0, i0, -1, true));
        let err = graph.evaluate_topology().unwrap_err();

        let smt = export_smt_lib(&graph, "russell", Some(&err), &[], None);
        assert!(smt.contains("(set-info :status unsat)"));
        assert!(smt.contains("(set-info :negative-cycle ((v0 v0 (- 1))))"));
        assert!(!smt.contains("(get-model)"));
    }

    #[test]
    fn test_comment_and_string_injection_sanitized() {
        let mut graph = GraphArena::new();
        let evil_var = ScopedVar(Var::Free("x\n(assert false)\"".to_string()), 0);
        let i0 = graph.add_var(evil_var);
        graph.edges.push((i0, i0, 0, false));

        let smt = export_smt_lib(&graph, "bad\"\n(assert false)", None, &[], Some(&[0]));
        assert!(!smt.contains("\n(assert false)"));
        assert!(smt.contains("(set-info :formula-name \"bad\"\" (assert false)\")"));
    }

    #[test]
    fn test_export_with_spec_emits_formula_source_eval_mode_and_var_map() {
        let mut graph = GraphArena::new();
        let i0 = graph.add_var(ScopedVar(Var::Free("x".to_string()), 0));
        let i1 = graph.add_var(ScopedVar(Var::Bound(0), 1));
        graph.edges.push((i0, i1, 1, false));
        let smt = export_smt_lib_with_spec(
            &graph,
            "spec_test",
            SmtSpecMetadata {
                formula_source: "forall y. x in y",
                eval_mode: "strict",
            },
            None,
            &[],
            Some(&[0, 1]),
        );
        assert!(smt.contains("(set-info :formula-source \"forall y. x in y\")"));
        assert!(smt.contains("(set-info :eval-mode \"strict\")"));
        assert!(smt.contains("(set-info :var-map ((v0 free \"x\" 0) (v1 bound 0 1)))"));
    }
}
