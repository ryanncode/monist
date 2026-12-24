# `monist-comb`

**The Combinatory Compiler & WebGPU Interaction Net Backend**

`monist-comb` lowers stratified formulas from `monist-core` into variable-free combinatory logic (`S`, `K`, `I`, `B`, `C`, `T`) with scoped `T`-operator elevation, `Susp` thunk lowering, and law-bearing `InteractionMonoid` / `SCLattice` stability checks, and compiles them into flat 32-bit 2-Symmetric Interaction Combinator (2-SIC) nets (`GNet`) for parallel reduction.

## Execution Model

* **32-Bit Tagged Ports & Portable Atomics:** Each interaction port packs a 3-bit tag and 29-bit payload into a single 32-bit word. The WGSL compute shader (`reduce.wgsl`) uses portable `atomicExchange`, signed free-list accounting, and explicit wire-vs-node slot classification (`slot_kind`) so annihilation, auxiliary-wire-preserving commutation, erasure propagation, binary/unary `OPR` arithmetic, `SWI` branching, and multi-node disconnected cycle garbage collection run identically across Apple Metal, Vulkan, DX12, WebGPU, and the deterministic CPU fallback.
* **Bounded-Pole Interactive Realizability (`realizability.rs`):** Open interaction nets are tested behaviorally by coupling them with counter-net environments and evaluating convergence inside a Karp-MCM-bounded pole (`PoleConfig`, `PoleOutcome`), matching Lean 4's `UntypedComb.Realizability` and asserting CPU-vs-GPU invariance.

## Architecture Pipeline

1. [`monist-core`](../monist-core/README.md): Extracts stratification bounds and exact Karp MCM execution limits.
2. **`monist-comb`** 📍 *You are here (Combinator Compilation & GPU Execution)*

## Navigation
- ⬅️ **Previous:** [`monist-core`](../monist-core/README.md)
- 🏠 **Workspace Root:** [Return to `monist` root](../../README.md)
