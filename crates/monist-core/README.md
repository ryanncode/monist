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

## Evaluation Modes (`EvalConfig`)

- `EvalConfig::strict()` (`pure-nf` raw syntax): Raw syntactic weak stratification with no desugaring or nominal shifts (`V ∈ V` fails).
- `EvalConfig::default()` (`pure-nf`, conservative over 1937 Quine NF): Desugars free occurrences of verified closed definable constants (`V`, `Empty`) into fresh `Var::ConstOcc` vertices (`V#0 ∈ V#1`), keeping every membership edge intact while rejecting bound self-membership (`{V | V ∈ V}`), Russell's Paradox, and the global singleton map on `V`.
- `EvalConfig::counting()` (`counting`, opt-in NF + Rosser's Axiom of Counting): Adds genuinely Strongly Cantorian domains (`stcan_domains = ["N"]`) so variables positively guarded by `n ∈ N` split into nominal occurrences across strata. Registering `"V"` in `stcan_domains` or `stcan_vars` is rejected by `EvalConfig::new_checked` per Specker's theorem.

## Navigation
- ⬅️ **Previous:** [`monist-parser`](../monist-parser/README.md)
- ➡️ **Next:** [`monist-seq`](../monist-seq/README.md) | [`monist-comb`](../monist-comb/README.md)
- 🏠 **Workspace Root:** [Return to `monist` root](../../README.md)
