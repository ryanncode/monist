/// Represents a variable in the logical formula.
/// Raw parsed formulas produce only `Free` and `Bound`; the pure zero-axiom
/// desugaring pass (`desugar_formula`) splits verified closed definable constants
/// into `ConstOcc` and stCan-guarded nominal variables into `StCanFree` / `StCanBound`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Var {
    /// A free variable represented by its name.
    Free(String),
    /// A bound variable represented by its De Bruijn index.
    Bound(usize),
    /// Occurrence `occ` of a verified closed definable constant (e.g. `V#0`, `V#1`).
    ConstOcc(String, usize),
    /// Occurrence `occ` of a Strongly Cantorian guarded free variable (e.g. `n#0`).
    StCanFree(String, usize),
    /// Occurrence `occ` of a Strongly Cantorian guarded bound variable (e.g. `b0#0`).
    StCanBound(usize, usize),
}

/// Represents atomic propositions in the logic system.
/// This includes fundamental set-theoretic and topological relations.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Atomic {
    /// Equality between two variables (`v1 = v2`).
    Eq(Var, Var),
    /// Set membership between two variables (`v1 ∈ v2`).
    Mem(Var, Var),
    /// Less-than relation, used for stratifications (`v1 < v2`).
    Lt(Var, Var),
    /// Quine pair constructor: `p = <v1, v2>_Q`.
    QPair(Var, Var, Var),
    /// Quine pair first projection: `v1 = π_1(p)`.
    QProj1(Var, Var),
    /// Quine pair second projection: `v2 = π_2(p)`.
    QProj2(Var, Var),
    /// Application for interaction nets: `z = u(v)`.
    App(Var, Var, Var),
    /// Lambda abstraction for interaction nets: `z = λx. t`.
    Lam(Var, Var, Var),
}

/// Represents a recursive logical formula in the Abstract Syntax Tree (AST).
/// 
/// The structure forms a directed acyclic graph when mapped to `FormulaArena`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Formula {
    /// An atomic proposition.
    Atom(Atomic),
    /// Logical negation of an inner formula.
    Neg(usize),
    /// Logical conjunction (AND) of two formulas.
    Conj(usize, usize),
    /// Logical disjunction (OR) of two formulas.
    Disj(usize, usize),
    /// Logical implication (=>) between two formulas.
    Impl(usize, usize),
    /// Universal quantification (∀) over a variable name in an inner formula.
    Univ(usize, String, usize),
    /// Existential quantification (∃) over a variable name in an inner formula.
    Exist(usize, String, usize),
    /// Set comprehension ({x | P(x)}), defining a new set based on a predicate.
    Comp(usize, String, usize),
}

/// An arena-based allocator for managing the `Formula` abstract syntax tree.
/// 
/// By storing `Formula` nodes in a flat vector and referencing them by `usize` indices, 
/// the system builds a Graph Reduction representation of the AST suitable for the 
/// CPU Geometry Layer. This approach ensures locality and prevents deeply recursive structures.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct FormulaArena {
    nodes: Vec<Formula>,
}

impl FormulaArena {
    /// Creates a new, empty `FormulaArena`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a new `Formula` node to the arena and returns its index.
    /// 
    /// This index acts as a pointer to the formula and can be used in parent nodes.
    pub fn add(&mut self, formula: Formula) -> usize {
        let index = self.nodes.len();
        self.nodes.push(formula);
        index
    }

    /// Retrieves a reference to a `Formula` by its index in the arena.
    /// Returns `None` if the index is out of bounds.
    pub fn get(&self, index: usize) -> Option<&Formula> {
        self.nodes.get(index)
    }
}
