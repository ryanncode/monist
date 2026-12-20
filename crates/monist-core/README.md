# `monist-core`

**The Constraint Geometry & SMT Witness Layer**

`monist-core` translates first-order New Foundations (NF) formulas into scoped difference-constraint graphs and checks weak stratification under a deterministic 3-tier solver:

1. **$O(V+E)$ Equality-Graph BFS Potential Walk:** For pure NF formulas (`=`, `∈`, `QPair`, `QProj1`, `QProj2`), checks satisfiability and extracts exact closed negative-weight cycles via BFS-tree LCA in linear time.
2. **$O(V+E)$ Tarjan 0-Weight SCC + Kahn DAG Shortest Path:** Contracts 0-weight equivalence rings when directional inequality constraints (`<`, `App`, `Lam`) are present.
3. **Checked `i64` Bellman-Ford Fallback:** Detects negative-weight cycles safely without integer overflow or panics, bounded by `ResourceBudget`.

Every positive witness and negative cycle is checked by total $O(E)$ verifiers (`verify_witness`, `verify_negative_cycle`) and exported via [`src/smt.rs`](src/smt.rs) in strict SMT-LIB v2 (`QF_LIA`) format.

> [!IMPORTANT]
> **Advisory Verification Notice (P1.3)**
> Graph extractions and stratification results produced directly by `monist-core` (Rust) are **advisory unless independently certified** by Lean 4's kernel-verified `verifyWitness` / `verifyNegativeCycle` checkers via `nf-sketches/parse-strat --ingest-smt` (automated in [`scripts/run_differential_tests.sh`](../../scripts/run_differential_tests.sh)).

## SC Bedrock Policy (`EvalConfig`)

- `EvalConfig::strict()`: Pure Quine weak stratification (no SC exemptions; `V ∈ V` fails).
- `EvalConfig::default()`: Pre-registers the Universal Set constant `"V"` strictly outside set comprehensions (`in_comp == false`), allowing `V ∈ V` while still rejecting arbitrary undeclared `x ∈ x` and all comprehension self-membership (`{x | x ∈ x}`, `{x | ~(x ∈ x)}`).

## Navigation
- ⬅️ **Previous:** [`monist-parser`](../monist-parser/README.md)
- ➡️ **Next:** [`monist-seq`](../monist-seq/README.md) | [`monist-comb`](../monist-comb/README.md)
- 🏠 **Workspace Root:** [Return to `monist` root](../../README.md)
