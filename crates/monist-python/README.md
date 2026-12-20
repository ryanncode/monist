# `monist-python`

Python (PyO3) bindings for the Monist stratification, bounded execution (Karp MCM), and SMT-LIB v2 witness engine.

## Quick Start

```bash
PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1 maturin develop --manifest-path crates/monist-python/Cargo.toml
pytest crates/monist-python/tests/test_eval.py
```

## API

```python
from monist_python import Engine, evaluate_formula, evaluate_formula_strict

# Default SC-Bedrock mode (V pre-registered outside comprehensions)
res = evaluate_formula("V in V")
assert res.is_stratified

# Strict pure Quine NF mode
strict_res = evaluate_formula_strict("V in V")
assert not strict_res.is_stratified

# Configurable engine
engine = Engine(enable_sc_bedrock=True, sc_constants=["V", "Omega"])
q = engine.evaluate("Omega in Omega")
assert q.is_stratified
print(q.smt_witness)
```
