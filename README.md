# <div align="center">The Monist Engine</div>

_A Rust, WebGPU, WebAssembly, and Python logic engine for Quine's New Foundations (NF) weak stratification, certified SMT-LIB v2 witnessing, interactive theorem proving, and interaction net reduction — synchronized 1-to-1 with Lean 4 ([NF Sketches](https://github.com/ryanncode/nf-sketches))._

<div align="center">
  <br>
  <a href="https://ryanncode.github.io/monist/"><strong>Read the Docs</strong></a>
  &nbsp;&nbsp;&nbsp;&nbsp; | &nbsp;&nbsp;&nbsp;&nbsp;
  <a href="https://firstsynth.dev/"><strong>First Synth</strong></a>
  &nbsp;&nbsp;&nbsp;&nbsp; | &nbsp;&nbsp;&nbsp;&nbsp;
  <a href="https://firstsynth.dev/console/"><strong>Web Console</strong></a>
  <br><br>
</div>

---

## Architecture & Syntactic Monism

The Monist Engine evaluates first-order set-theoretic formulas under **Quine's New Foundations (NF) weak stratification**:

* **Strict Conjunctive Weak Stratification**: All atomic constraints within a quantifier scope stratify together (no DNF partial-branch loophole). Constraints compile into weighted difference graphs solved via a 3-tier pipeline:
  1. $O(V+E)$ BFS potential solver + LCA negative-cycle extraction for pure equality/membership/Quine-pair graphs,
  2. Iterative Tarjan 0-weight SCC contraction + Kahn DAG shortest-path solver,
  3. Checked `i64` Bellman-Ford fallback + Karp Minimum Cycle Mean (MCM) bounds.
* **Hybrid Universal Set (`V ∈ V`) & SC Bedrock**:
  * **Default Mode (`EvalConfig::default()`)**: Pre-registers the Universal Set constant `V` in the Strongly Cantorian (SC) bedrock strictly **outside comprehensions** (`V in V` stratifies, while undeclared `x in x` and all comprehension interiors `{x | ...}` / `{V | V in V}` remain strictly stratified and reject self-membership).
  * **Strict Pure NF Mode (`--strict` / `EvalConfig::strict()`)**: Disables SC neutralization so all self-membership (including `V in V`) is rejected.
* **Dual-Verification Pipeline**: `monist-core::smt` exports strict S-expression SMT-LIB v2 witnesses (`:status sat|unsat`, `:stratification-witness`, `:negative-cycle`). Lean 4 (`nf-sketches/parse-strat --ingest-smt`) parses those witnesses and independently certifies both Rust's and Lean's outputs against total kernel-verified checkers (`verifyWitness` / `verifyNegativeCycle`) backed by soundness and completeness theorems in `StratificationSoundness.lean`.

> **Advisory Notice (P1.3):** Standalone Rust evaluation output is advisory unless independently certified via `parse-strat --ingest-smt` (automated in `scripts/run_differential_tests.sh`).

---

## Setup and Building

### Quick Build & Test

```bash
# Build all workspace crates, CLI binaries, and examples
cargo build --workspace --exclude monist-python

# Execute unit and integration tests across the workspace
cargo test --workspace --exclude monist-python

# Run full cross-repo certified SMT-LIB v2 + 24-formula + 11-transcript ITP parity suite
bash scripts/run_differential_tests.sh
```

### Hello World: CLI Evaluation & SMT Export

```bash
# 1. Stratified identity (exit 0)
cargo run -p monist-cli -- eval "forall x . x = x"

# 2. Universal Set V in V: succeeds under default SC-Bedrock, rejected under --strict
cargo run -p monist-cli -- eval "V in V"
cargo run -p monist-cli -- eval --strict "V in V"

# 3. Russell's Paradox triggers an Extensionality Collision (exit 1)
cargo run -p monist-cli -- eval "{x | ~(x in x)} in {x | ~(x in x)}"

# 4. Export a strict SMT-LIB v2 witness
cargo run -p monist-cli -- export-smt "x in y /\ y in z"
```

### The Interactive Theorem Prover (REPL)

```bash
cargo run -p monist-cli -- repl
```

Supports 1-to-1 operational parity with `nf-sketches/parse-strat` across all 20 tactics (`intro`, `exact`, `apply`, `split`, `left`, `right`, `destruct`, `rw`/`rewrite`, `refl`, `simp`, `have`, `cut`, `focus_hyp`, `defer`, `stratify`, `elevate`, `collapse_loop`, `sc_cut`, `schonfinkel`, `step`) plus `theorem`, `assume`, `deff`, `eval`, `eval_strict`, `check_strat`, `show_goal`, `qed`, `abort`, `save_session`, and `load_session`. See [CLI User Guide](docs/02-cli-guide.qmd).

### Python Bindings (`monist-python`)

```bash
PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1 maturin develop --manifest-path crates/monist-python/Cargo.toml
pytest crates/monist-python/tests/test_eval.py
```

```python
from monist_python import Engine, evaluate_formula, evaluate_formula_strict

# Evaluate Russell's Paradox (Extensionality Collision)
res = evaluate_formula("{x | ~(x in x)} in {x | ~(x in x)}")
assert not res.is_stratified
assert res.mcm == -1.0
assert ":status unsat" in res.smt_witness

# Configurable Strongly Cantorian Engine
oracle = Engine(enable_sc_bedrock=True, sc_constants=["V", "Omega"])
assert oracle.evaluate("Omega in Omega").is_stratified
assert not evaluate_formula_strict("V in V").is_stratified
```

### Web Console (`monist-wasm` & `tools/monist-console`)

```bash
wasm-pack build crates/monist-wasm --target web --out-dir pkg
cd tools/monist-console && npm ci && npm run build
```

---

## Workspace Crates

### Verified Core Crates
1. **`monist-core`**: Non-panicking constraint extractor, `EvalConfig` (default SC-Bedrock + strict NF), 3-tier $O(V+E)$ / Tarjan-DAG / checked Bellman-Ford solver, Karp MCM bounds (`ExecutionLimits`), and strict S-expression SMT-LIB v2 witness exporter (`smt.rs`).
2. **`monist-parser`**: Unified ASCII + Unicode NF formula lexer/parser (`Result<usize, ParseError>`, strict EOF/delimiter validation, De Bruijn binding + scope IDs, comprehension terms, finite set literals, Quine pairs, macro expansion) matching `parse-strat/ParseStrat/Parser.lean` 1-to-1.
3. **`monist-seq`**: Sound 20-tactic ITP `ReplSession` engine (sound `refl`/`collapse_loop` over positive context equalities, admissibility-only `stratify`, topologically-gated `cut`, `sc_cut`, `qed` theorem registration).
4. **`monist-comb`**: SKI/B/C/T combinator compiler (`Compiler`), CPU bounded β-reducer, 32-bit interaction net (`GNet`: 3-bit tag + 29-bit address), and WGPU compute backend (`reduce.wgsl`, portable `atomicExchange` across Metal/Vulkan/DX12, plus automatic deterministic CPU fallback when headless).
5. **`monist-cli`**: Command-line evaluator (`eval`, `verify`, `export-smt`, `--strict`) and interactive/piped ITP REPL.
6. **`monist-wasm` & `tools/monist-console`**: WebAssembly bridge and React + live ReactFlow topology visualizer / ITP Infoview console.
7. **`monist-python`**: PyO3 bindings exposing `Engine`, `evaluate_formula`, `evaluate_formula_strict`, and `PyEvaluationResult`.

### Experimental / Quarantined Prototype Crates
The following crates and modules are exploratory prototypes clearly separated from the verified core (see `prd-monist.md` §1.4 for roadmap):
- **`monist-verify`**: Safe `StabilizedArena<T: Zeroable + Copy>` and `IntrinsicTracker` memory-model logging prototypes.
- **`monist-psg`**, **`monist-macros`**, **`monist-category`**: Early interface sketches for Program Hypergraphs, proc-macro staging, and Stratified Pseudo Elephant category encodings.
- **`benches/monist-bench-gpu`**: Default target benchmarks `WgpuExecutor`; legacy OpenCL benchmarks are quarantined behind `--features experimental-ocl`.
- **`tools/monist-cli/src/demos.rs`** & prototype examples (`experimental_database_playbook`, `holographic_burali_forti_repl`, `collider_simulation`): Illustrative terminal simulations.

---

## Supply-Chain & Artifact Integrity (P2)

Generate a SHA-256 integrity manifest and lockfile inventory:

```bash
bash scripts/generate_integrity_manifest.sh
```

---

## Documentation

Detailed guides and mathematical notes are available in [`docs/`](docs/):

* [System Architecture & Compilation Pipeline](docs/01-architecture.qmd)
* [CLI User Guide & Tactic Cheatsheet](docs/02-cli-guide.qmd)
* [Building Primitives & Canonical Examples](docs/03-examples-and-primitives.qmd)
* [Interaction Nets & GPU Compute Engine](docs/04-interaction-net.qmd)
* [Holographic Co-Processor & Continuous VSA](docs/05-holographic.qmd)
* [Performance Benchmarks Matrix](docs/06-benchmarks.qmd)
* [Lean 4 Formal Verification Integration](docs/07-proofs.qmd)
* [Advanced Synthetic Applications & Frontiers](docs/08-advanced-synthetic-applications.qmd)
* [Theoretical Foundations](docs/09-theoretical-foundations.qmd)
* [Mathematical Philosophy](docs/10-mathematical-philosophy.qmd)

---

## License

This project is licensed under the GNU Affero General Public License v3 (AGPLv3) - see the [LICENSE](LICENSE) file for details.
