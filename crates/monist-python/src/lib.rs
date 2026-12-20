#![allow(unsafe_op_in_unsafe_fn)]

use monist_core::ast::FormulaArena;
use monist_core::budget::ResourceBudget;
use monist_core::eval::ExecutionLimits;
use monist_core::graph::{EvalConfig, GraphArena};
use monist_core::smt::export_smt_lib;
use monist_parser::parser::Parser;
use pyo3::prelude::*;

#[pyclass]
#[derive(Clone)]
pub struct PyEvaluationResult {
    #[pyo3(get)]
    pub is_stratified: bool,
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
    pub sc_actions: Vec<String>,
    #[pyo3(get)]
    pub collision_trace: Option<String>,
}

fn evaluate_with_config(input: &str, cfg: &EvalConfig) -> PyResult<PyEvaluationResult> {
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

    let (collision_trace, sc_actions, success_depths, is_nfp, is_nfi) = match &eval_res {
        Ok((depths, actions, nfp, nfi)) => {
            (None, actions.clone(), Some(depths.clone()), *nfp, *nfi)
        }
        Err(trace) => (Some(trace.clone()), graph.sc_actions.clone(), None, false, false),
    };

    let smt_witness = export_smt_lib(
        &graph,
        input,
        collision_trace.as_deref(),
        &sc_actions,
        success_depths.as_deref(),
    );

    Ok(PyEvaluationResult {
        is_stratified,
        max_k_iterations,
        mcm,
        is_nfp,
        is_nfi,
        smt_witness,
        sc_actions,
        collision_trace,
    })
}

/// Configurable Monist stratification & SMT witness engine.
#[pyclass]
pub struct Engine {
    cfg: EvalConfig,
}

#[pymethods]
impl Engine {
    #[new]
    #[pyo3(signature = (enable_sc_bedrock=true, sc_constants=None))]
    pub fn new(enable_sc_bedrock: bool, sc_constants: Option<Vec<String>>) -> Self {
        let cfg = if !enable_sc_bedrock {
            EvalConfig::strict()
        } else if let Some(consts) = sc_constants {
            EvalConfig::with_sc_constants(consts)
        } else {
            EvalConfig::default()
        };
        Self { cfg }
    }

    pub fn evaluate(&self, formula: &str) -> PyResult<PyEvaluationResult> {
        evaluate_with_config(formula, &self.cfg)
    }
}

#[pyfunction]
fn evaluate_formula(input: &str) -> PyResult<PyEvaluationResult> {
    evaluate_with_config(input, &EvalConfig::default())
}

#[pyfunction]
fn evaluate_formula_strict(input: &str) -> PyResult<PyEvaluationResult> {
    evaluate_with_config(input, &EvalConfig::strict())
}

#[pymodule]
fn monist_python(_py: Python, m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(evaluate_formula, m)?)?;
    m.add_function(wrap_pyfunction!(evaluate_formula_strict, m)?)?;
    m.add_class::<PyEvaluationResult>()?;
    m.add_class::<Engine>()?;
    Ok(())
}
