# `monist-seq`

**Interactive Theorem Prover & Convergence Telemetry**

`monist-seq` implements the shared 20-tactic Interactive Theorem Prover (`ReplSession`) used identically by both `monist-cli` and the browser-based WebAssembly console (`monist-wasm`), synchronized 1-to-1 with Lean 4's `parse-strat`. It manages natural-deduction proof states, newest-first hypothesis shadowing, macro expansion, single-source canonical help (`help_lines()`), validated JSON session persistence (`to_json_string` / `from_json_str`), and topologically gated tactics such as `cut`, `sc_cut`, `stratify`, `elevate`, and `collapse_loop`.

It also provides `telemetry.rs`, which pairs post-execution `GNet` inspection with `monist-comb`'s bounded-pole realizability classifier to report genuine convergence outcomes, remaining active pairs, and halt reasons rather than assuming unconditional execution success.

## Architecture Pipeline

1. [`monist-parser`](../monist-parser/README.md): Parses ASCII and Unicode NF syntax into an arena AST.
2. [`monist-core`](../monist-core/README.md): Validates weak stratification and computes exact Karp MCM bounds.
3. **`monist-seq`** 📍 *You are here (Shared ITP Backend & Convergence Telemetry)*

## Navigation
- ⬅️ **Previous:** [`monist-core`](../monist-core/README.md)
- ➡️ **Next:** [`monist-comb`](../monist-comb/README.md)
- 🏠 **Workspace Root:** [Return to `monist` root](../../README.md)
