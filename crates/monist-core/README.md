# `monist-core`

**The Constraint Geometry & SMT Witness Layer**

`monist-core` translates first-order New Foundations (NF) formulas into scoped difference-constraint graphs and evaluates weak stratification per quantifier scope through a deterministic three-stage solver:

1. **$O(V+E)$ Equality-Graph BFS Potential Walk:** Resolves pure bidirectional NF constraints (`=`, `∈`, `QPair`, `QProj1`, `QProj2`) in linear time with checked integer arithmetic and exact closed negative-cycle extraction via BFS-tree lowest common ancestors.
2. **$O(V+E)$ Tarjan Zero-Weight SCC + Kahn DAG Shortest Path:** Contracts zero-weight equivalence cycles when directional inequalities (`<`, `App`, `Lam`) are present and evaluates acyclic components in topological order.
3. **Checked `i64` Bellman-Ford & SCC-Scoped Exact `i128` Karp MCM Fallback:** Detects negative-weight cycles without integer overflow or panics, bounded by `ResourceBudget`, and decomposes exact Karp Minimum Cycle Mean bounds across directed SCCs with a vertex cap (`max_mcm_vertices = 512`) to prevent quadratic memory blowup.

Every positive witness and negative cycle is checked unconditionally at runtime (`verify_witness`, `verify_negative_cycle`), tested for representation invariance under variable renaming and operand permutation, and exported via [`src/smt.rs`](src/smt.rs) in strict SMT-LIB v2 (`QF_LIA`) format—including optional originating formula metadata (`:formula-source`, `:eval-mode`, `:var-map`) so Lean 4 can confirm exact formula-to-graph spec parity.

> [!IMPORTANT]
> **Advisory Verification Notice**
> Graph extractions and stratification results produced directly by `monist-core` (Rust) are **advisory unless independently certified** by Lean 4's zero-axiom `verifyWitness` and `verifyNegativeCycle` checkers via `nf-sketches/parse-strat --ingest-smt` (automated in [`scripts/run_differential_tests.sh`](../../scripts/run_differential_tests.sh)).

## SC Bedrock Policy (`EvalConfig`)

- `EvalConfig::strict()`: Pure Quine weak stratification with no Strongly Cantorian exemptions (`V ∈ V` fails).
- `EvalConfig::default()`: Pre-registers the Universal Set constant `"V"` strictly outside set comprehensions (`in_comp == false`), allowing `V ∈ V` while still rejecting arbitrary undeclared `x ∈ x` and all comprehension self-membership (`{x | x ∈ x}`, `{x | ~(x ∈ x)}`).

## Navigation
- ⬅️ **Previous:** [`monist-parser`](../monist-parser/README.md)
- ➡️ **Next:** [`monist-seq`](../monist-seq/README.md) | [`monist-comb`](../monist-comb/README.md)
- 🏠 **Workspace Root:** [Return to `monist` root](../../README.md)
