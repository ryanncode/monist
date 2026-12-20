#![allow(unsafe_op_in_unsafe_fn)]

use pyo3::prelude::*;
use monist_parser::parser::Parser;
use monist_core::ast::FormulaArena;
use monist_core::graph::GraphArena;
use monist_core::eval::ExecutionLimits;

#[pyclass]
pub struct PyEvaluationResult {
    #[pyo3(get)]
    pub is_stratified: bool,
    #[pyo3(get)]
    pub max_k_iterations: usize,
    #[pyo3(get)]
    pub mcm: f64,
}

#[pyfunction]
fn evaluate_formula(input: &str) -> PyResult<PyEvaluationResult> {
    let mut arena = FormulaArena::new();
    
    let mut parser = Parser::new(input, &mut arena, monist_core::budget::ResourceBudget::default());
    let id = parser
        .parse_formula()
        .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;

    let mut graph = GraphArena::from_formula(
        &arena,
        id,
        &monist_core::graph::EvalConfig::default(),
        &monist_core::budget::ResourceBudget::default(),
    )
    .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;

    let eval_ok = graph.evaluate_topology().is_ok();
    let limits = ExecutionLimits::compute_for_graph(&graph);
    let (max_k_iterations, mcm) = match limits {
        Some(l) => (l.max_k_iterations, l.mcm),
        None => (0, if eval_ok { 0.0 } else { -1.0 }),
    };

    Ok(PyEvaluationResult {
        is_stratified: eval_ok,
        max_k_iterations,
        mcm,
    })
}

#[pymodule]
fn monist_python(_py: Python, m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(evaluate_formula, m)?)?;
    m.add_class::<PyEvaluationResult>()?;
    Ok(())
}
