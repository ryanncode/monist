use std::fmt;

#[derive(Debug, Clone, Copy)]
pub struct ResourceBudget {
    pub max_bytes: usize,
    pub max_tokens: usize,
    pub max_depth: usize,
    pub max_ast_nodes: usize,
    pub max_graph_edges: usize,
    pub max_mcm_vertices: usize,
}

impl Default for ResourceBudget {
    fn default() -> Self {
        Self {
            max_bytes: 50_000,
            max_tokens: 10_000,
            max_depth: 500,
            max_ast_nodes: 20_000,
            max_graph_edges: 50_000,
            max_mcm_vertices: 512,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    BudgetExceeded(String),
    NumericOverflow,
    InvalidFormulaIndex(usize),
    InvalidConfig(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::BudgetExceeded(msg) => write!(f, "Resource budget exceeded: {}", msg),
            CoreError::NumericOverflow => write!(f, "Numeric overflow during topological evaluation"),
            CoreError::InvalidFormulaIndex(idx) => write!(f, "Invalid formula arena index: {}", idx),
            CoreError::InvalidConfig(msg) => write!(f, "Invalid evaluation configuration: {}", msg),
        }
    }
}

impl std::error::Error for CoreError {}
