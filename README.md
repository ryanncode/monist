# <div align="center">The Monist Engine</div>

_A Rust, WebGPU, WebAssembly, and Python logic engine for Quine's New Foundations (NF) weak stratification, interactive theorem proving, and interaction net reduction._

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

The Monist Engine is a deterministic logic evaluator and hardware compilation pipeline designed for non-well-founded set theories, specifically Quine's New Foundations (NF).

Mainstream type systems and formal proof assistants (ZFC, Homotopy Type Theory, Coq, Lean) enforce logical consistency through infinite hierarchical universe towers (`U0 : U1 : U2 ...`) and acyclic data dependencies. Those invariants forbid self-membership, rejecting self-referential structures and cyclic feedback graphs at the type boundary.

Monist implements **Syntactic Monism**, shifting consistency enforcement from ontological hierarchies onto graph topology:

* **Topological Stratification**: First-order formulas compile into weighted difference-constraint graphs under strict conjunctive weak stratification. Fast `O(V+E)` equality and DAG solvers handle the common case, backed by a checked Bellman-Ford solver and Karp's Minimum Cycle Mean (MCM) to isolate paradoxes as negative-weight cycles.
* **Closed Definable Constants & Strongly Cantorian Domains**: Pure Quine NF evaluates the Universal Set (`V ∈ V`) and `Empty` conservatively via occurrence-polymorphic desugaring (`V#0 ∈ V#1`), keeping every membership edge intact while strictly forbidding bound self-membership (`{V | V ∈ V}`) and Russell's Paradox. An explicit `--strict` mode enforces raw syntactic stratification with no desugaring, and an opt-in `--counting` mode enables genuinely Strongly Cantorian domains (such as `N` under Rosser's Axiom of Counting) while rejecting `V` per Specker's theorem.
* **GPU Interaction Combinators**: Validated formulas compile into combinator graphs and 32-bit 2-Symmetric Interaction Combinator (2-SIC) nets that reduce in parallel on WebGPU compute shaders (Metal, Vulkan, DX12) with an automatic CPU fallback.

**The Dual-Verification Pipeline:** Monist pairs fast Rust execution with formal verification in its companion zero-Mathlib Lean 4 repository ([NF Sketches](https://github.com/ryanncode/nf-sketches)). The solver exports standard SMT-LIB v2 witnesses carrying both difference constraints and originating formula metadata, which Lean 4 independently re-parses and checks against zero-axiom checkers and machine-checked soundness and completeness theorems. Standalone Rust outputs should be treated as advisory until certified through the Lean 4 differential pipeline.

---

## Setup and Building

This repository is organized as a Cargo workspace containing the core logic crates, WebGPU shaders, WebAssembly console, Python bindings, and CLI tools.

### Quick Build & Test

```bash
# Build all Rust crates, CLI binaries, and examples
cargo build --workspace --exclude monist-python

# Run unit and integration tests
cargo test --workspace --exclude monist-python

# Run cross-repo Lean 4 SMT-LIB v2 certification and parity checks
bash scripts/run_differential_tests.sh
```

### The Interactive REPL

Launch the tactical theorem-proving environment:

```bash
cargo run -p monist-cli -- repl
```

Inside the REPL, you can declare axioms (`assume`), set goals (`theorem`), define macros (`deff`), and use 20 interactive tactics (`intro`, `exact`, `apply`, `split`, `destruct`, `rw`, `simp`, `cut`, `stratify`, `elevate`, `collapse_loop`, `sc_cut`, `schonfinkel`, and more) with session save/load support. See the [CLI User Guide](docs/02-cli-guide.qmd) for full command syntax.

### Hello World: Your First Evaluation

Evaluate stratified formulas, the Universal Set, and set-theoretic paradoxes from the command line:

```bash
# 1. Stratified identity passes
cargo run -p monist-cli -- eval "forall x . x = x"

# 2. Universal Set V ∈ V passes conservatively in Pure NF, fails under raw syntax (--strict)
cargo run -p monist-cli -- eval "V in V"
cargo run -p monist-cli -- eval --strict "V in V"

# 3. Unstratified induction over N requires opt-in Axiom of Counting (--counting)
cargo run -p monist-cli -- eval --counting "{n | n in N /\ n in A /\ {n} in B /\ A = B}"

# 4. Russell's Paradox triggers an Extensionality Collision and halts safely
cargo run -p monist-cli -- eval "{x | ~(x in x)} in {x | ~(x in x)}"
```

### Python Bridge (`monist-python`)

Python workflows (PyTorch, JAX, neuro-symbolic agent loops) can call the Monist stratification engine and retrieve certified SMT-LIB v2 witnesses through PyO3 bindings:

```python
from monist_python import Engine, evaluate_formula, evaluate_formula_strict, evaluate_formula_counting

# Evaluate Russell's Paradox (Extensionality Collision)
res = evaluate_formula("{x | ~(x in x)} in {x | ~(x in x)}")
print(res.is_stratified)  # False
print(res.mcm)            # -1.0

# Pure NF closed constants vs. raw strict syntax vs. Axiom of Counting (N stCan)
print(evaluate_formula("V in V").verdict_label)          # STRATIFIED (Pure NF — Closed-Constant Desugaring)
print(evaluate_formula_strict("V in V").is_stratified)   # False
print(evaluate_formula_counting("{n | n in N /\\ n in A /\\ {n} in B /\\ A = B}").is_stratified)  # True

# Configurable engine (rejects "V" in stcan_domains per Specker's theorem)
oracle = Engine(stcan_domains=["N"], stcan_vars=["Omega"])
print(oracle.evaluate("Omega in Omega").is_stratified)   # True
```

Build the Python extension locally with `maturin develop --manifest-path crates/monist-python/Cargo.toml`.

---

## Core Crates

The workspace separates parsing, constraint geometry, theorem proving, GPU interaction nets, and language bindings into focused crates.

### 1. `monist-core` & `monist-parser`: The Oracle Layer
Parses ASCII and Unicode NF formulas into a De Bruijn-indexed AST with resource budgets and macro expansion, extracts difference constraints, and solves stratification per quantifier scope through a three-stage equality BFS, Tarjan SCC + Kahn DAG, and checked Bellman-Ford + SCC-scoped exact Karp MCM pipeline (with a vertex-cap memory guard). Every witness and negative cycle is verified at runtime, checked for representation invariance under renaming and operand permutation, and exported as standard SMT-LIB v2 with optional originating formula spec-parity metadata.

### 2. `monist-comb`: The Interaction Net Backend
Compiles validated formulas into SKI/B/C/T combinators with `T`-operator elevation, `Susp` thunk wrapping, and a law-bearing `InteractionMonoid` / `SCLattice` stability layer, and lowers nets into 32-bit 2-SIC interaction graphs executed across portable WebGPU compute shaders (`reduce.wgsl`) with a matching CPU fallback. Supports multi-node disconnected cycle garbage collection, `OPR`/`SWI` numeric operations, and a bounded-pole interactive realizability module (`realizability.rs`) mirrored in Lean's `UntypedComb.Realizability` to verify open-net convergence against Karp MCM step budgets across both CPU and GPU backends.

### 3. `monist-seq`: Sequent Calculus & ITP Engine
Implements the interactive theorem prover shared across the terminal CLI and WebAssembly console, providing 20 sound tactics, single-source REPL help, goal management, validated JSON proof-session persistence synchronized with Lean 4's `parse-strat`, and genuine bounded-pole convergence telemetry.

### 4. `monist-wasm` & `tools/monist-console`: WebAssembly & Interactive Console
Compiles the solver and interactive prover to WebAssembly, powering the browser-based Infoview console with live ReactFlow constraint-graph visualization, toggles for Pure NF closed constants, raw strict stratification, and the Axiom of Counting (`N` stCan), browser session persistence with JSON save/load, guided NF tutorials, and automatically verified Tactical Challenges.

### 5. `monist-python`: Python Bindings
Exposes `Engine`, `evaluate_formula`, `evaluate_formula_strict`, and `evaluate_formula_counting` to Python via PyO3, returning stratification verdicts, human-readable verdict labels, Karp MCM bounds, desugaring traces, collision traces, and spec-parity SMT-LIB v2 witnesses.

### 6. `monist-cli` & `monist-examples`: CLI & Mathematical Diagnostics
Hosts the command-line evaluator, SMT-LIB v2 exporter, and REPL alongside runnable diagnostics exploring canonical NF constructions (Russell's Paradox, Specker's Refutation, Hailperin's axioms, Knaster-Tarski fixpoints, and GPU VSA demos).

### Experimental Crates
A few crates and optional targets are early prototypes kept clearly separate from the verified core: `monist-verify` (arena memory-model and trace prototypes), `monist-psg` (program hypergraph sketches), `monist-macros` (staging proc-macros), `monist-category` (categorical NF sketches), and legacy OpenCL benchmarks gated behind `--features experimental-ocl`.

---

## Documentation & Formal Theory

Detailed technical guides, benchmarks, and mathematical foundations are available in [`docs/`](docs/):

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
