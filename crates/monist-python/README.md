# `monist-python`

Python (PyO3) bindings for the Monist stratification, bounded execution (Karp MCM), and SMT-LIB v2 witness engine.

## Quick Start

```bash
maturin develop --manifest-path crates/monist-python/Cargo.toml
pytest crates/monist-python/tests/test_eval.py
```

## API

```python
from monist_python import (
    Engine,
    evaluate_formula,
    evaluate_formula_strict,
    evaluate_formula_counting,
)

# Default Pure NF mode (verified closed constants V, Empty via conservative desugaring)
res = evaluate_formula("V in V")
assert res.is_stratified
print(res.verdict_label)  # STRATIFIED (Pure NF — Closed-Constant Desugaring)

# Raw strict syntactic mode (zero desugaring)
strict_res = evaluate_formula_strict("V in V")
assert not strict_res.is_stratified

# Opt-in Axiom of Counting mode (N as Strongly Cantorian domain)
ind = evaluate_formula_counting("{n | n in N /\\ n in A /\\ {n} in B /\\ A = B}")
assert ind.is_stratified

# Custom engine (registering "V" in stcan_domains raises ValueError per Specker's theorem)
engine = Engine(stcan_domains=["N"], stcan_vars=["Omega"])
q = engine.evaluate("Omega in Omega")
assert q.is_stratified
print(q.smt_witness)
```
