use monist_core::ast::FormulaArena;
use monist_core::budget::ResourceBudget;
use monist_core::eval::ExecutionLimits;
use monist_core::graph::{format_verdict_label, EvalConfig, GraphArena};
use monist_core::smt::{export_smt_lib_with_spec, SmtSpecMetadata};
use monist_parser::parser::Parser;
use pyo3::prelude::*;

#[pyclass]
#[derive(Clone)]
pub struct PyEvaluationResult {
    #[pyo3(get)]
    pub is_stratified: bool,
    #[pyo3(get)]
    pub verdict_label: String,
    #[pyo3(get)]
    pub max_k_iterations: usize,
    #[pyo3(get)]
    pub mcm: f64,
    #[pyo3(get)]
    pub is_nfp: bool,
    #[pyo3(get)]
    pub is_nfi: bool,
    #[pyo3(get)]
    pub smt_witness: String,
    #[pyo3(get)]
    pub desugar_actions: Vec<String>,
    #[pyo3(get)]
    pub collision_trace: Option<String>,
}

fn evaluate_with_config(input: &str, cfg: &EvalConfig) -> PyResult<PyEvaluationResult> {
    cfg.validate()
        .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;

    let budget = ResourceBudget::default();
    let mut arena = FormulaArena::new();

    let mut parser = Parser::new(input, &mut arena, budget);
    let id = parser
        .parse_formula()
        .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;

    let mut graph = GraphArena::from_formula(&arena, id, cfg, &budget)
        .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;

    let eval_res = graph.evaluate_topology();
    let is_stratified = eval_res.is_ok();
    let limits = ExecutionLimits::compute_for_graph(&graph);
    let (max_k_iterations, mcm) = match limits {
        Some(l) => (l.max_k_iterations, l.mcm),
        None => (0, if is_stratified { 0.0 } else { -1.0 }),
    };

    let (collision_trace, desugar_actions, success_depths, is_nfp, is_nfi) = match &eval_res {
        Ok((depths, actions, nfp, nfi)) => {
            (None, actions.clone(), Some(depths.clone()), *nfp, *nfi)
        }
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

    let smt_witness = export_smt_lib_with_spec(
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

    Ok(PyEvaluationResult {
        is_stratified,
        verdict_label,
        max_k_iterations,
        mcm,
        is_nfp,
        is_nfi,
        smt_witness,
        desugar_actions,
        collision_trace,
    })
}

/// Configurable Monist stratification & SMT-LIB v2 witness engine.
#[pyclass]
pub struct Engine {
    cfg: EvalConfig,
}

#[pymethods]
impl Engine {
    #[new]
    #[pyo3(signature = (closed_constants=None, stcan_domains=None, stcan_vars=None))]
    pub fn new(
        closed_constants: Option<Vec<String>>,
        stcan_domains: Option<Vec<String>>,
        stcan_vars: Option<Vec<String>>,
    ) -> PyResult<Self> {
        let cc = closed_constants
            .unwrap_or_else(|| vec!["V".to_string(), "Empty".to_string()]);
        let sd = stcan_domains.unwrap_or_default();
        let sv = stcan_vars.unwrap_or_default();
        let cfg = EvalConfig::new_checked(cc, sd, sv)
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;
        Ok(Self { cfg })
    }

    pub fn evaluate(&self, formula: &str) -> PyResult<PyEvaluationResult> {
        evaluate_with_config(formula, &self.cfg)
    }
}

/// Evaluates a formula under default Pure 1937 Quine NF (verified closed constants `V`, `Empty`).
#[pyfunction]
fn evaluate_formula(input: &str) -> PyResult<PyEvaluationResult> {
    evaluate_with_config(input, &EvalConfig::default())
}

/// Evaluates a formula under raw un-desugared syntactic stratification (`strict`).
#[pyfunction]
fn evaluate_formula_strict(input: &str) -> PyResult<PyEvaluationResult> {
    evaluate_with_config(input, &EvalConfig::strict())
}

/// Evaluates a formula under Pure NF + Rosser's Axiom of Counting (`N` Strongly Cantorian).
#[pyfunction]
fn evaluate_formula_counting(input: &str) -> PyResult<PyEvaluationResult> {
    evaluate_with_config(input, &EvalConfig::counting())
}

#[pymodule]
fn monist_python(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(evaluate_formula, m)?)?;
    m.add_function(wrap_pyfunction!(evaluate_formula_strict, m)?)?;
    m.add_function(wrap_pyfunction!(evaluate_formula_counting, m)?)?;
    m.add_class::<PyEvaluationResult>()?;
    m.add_class::<Engine>()?;
    Ok(())
}
