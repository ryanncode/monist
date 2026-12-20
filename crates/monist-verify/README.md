# `monist-verify` (Experimental / Memory-Model Prototype)

> **Status:** Experimental prototype for bounded memory stabilization and operation logging.
>
> **Note:** Production SMT-LIB v2 stratification witness export lives in [`monist-core::smt`](../monist-core/src/smt.rs), and cross-language certified differential verification against Lean 4 (`parse-strat --ingest-smt`) is driven by [`scripts/run_differential_tests.sh`](../../scripts/run_differential_tests.sh).

## What This Crate Contains

- `memory::StabilizedArena<T: bytemuck::Zeroable + Copy>`: Safe, deterministically zero-initialized arena preventing `undef` reads for bounded model-checking experiments (zero `unsafe`).
- `trace::IntrinsicTracker`: Safe prototype logger tracking 64-bit word-aligned memory copy and constant-propagation operations (`MemoryOp::MemCpyOpt`, `MemoryOp::IpSccp`).

## Future Work

Full cross-boundary CPU↔GPU RustMC concurrency/memory verification is tracked in `prd-monist.md` §1.4.
