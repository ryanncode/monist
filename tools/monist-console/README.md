# Monist Console

Browser-based WebAssembly console for the Monist Engine, built with React, TypeScript, Vite, and ReactFlow on top of `monist-wasm`.

## Features

- **Automated Bounds Checker:** Evaluates NF formulas in a dedicated Web Worker with live ReactFlow constraint-graph visualization (highlighting negative-weight cycles in red), configurable SC-Bedrock vs. strict pure NF controls, certified SMT-LIB v2 output, and automatically verified Tactical Challenges.
- **Interactive Prover REPL:** Runs the shared 20-tactic `monist-seq` theorem prover with a live multi-goal Infoview, single-source WASM `help`, 1-click starter proofs, guided tutorials, automatic browser `localStorage` persistence, and JSON session Save/Load.

## Building

Build `monist-wasm`, bundle the console, and sync artifacts to `../first-synth/console/` in one command from the repository root:

```bash
bash scripts/build_console.sh
```

For frontend-only iteration after `crates/monist-wasm/pkg` is already built:

```bash
npm install
npm run dev
npm run build
```
