import pytest
from monist_python import Engine, evaluate_formula, evaluate_formula_strict


def test_russells_paradox():
    """Tests Extensionality Collision (Russell's Paradox)."""
    result = evaluate_formula("{x | ~(x in x)} in {x | ~(x in x)}")
    assert not result.is_stratified
    assert result.max_k_iterations == 0
    assert result.mcm == -1.0
    assert ":status unsat" in result.smt_witness
    assert result.collision_trace is not None


def test_stratified_identity():
    """Tests basic Stratified Identity: forall x . x = x."""
    result = evaluate_formula("forall x . x = x")
    assert result.is_stratified
    assert result.max_k_iterations > 0
    assert result.mcm >= 0.0
    assert ":status sat" in result.smt_witness
    assert result.collision_trace is None


def test_universal_set_sc_bedrock_vs_strict():
    """Default SC-Bedrock allows V in V outside comprehensions; strict mode rejects it."""
    default_res = evaluate_formula("V in V")
    assert default_res.is_stratified
    assert len(default_res.sc_actions) == 1

    strict_res = evaluate_formula_strict("V in V")
    assert not strict_res.is_stratified
    assert strict_res.mcm == -1.0

    # Comprehensions remain strictly stratified even under default SC-Bedrock
    comp_res = evaluate_formula("{V | V in V}")
    assert not comp_res.is_stratified


def test_configurable_engine():
    """Tests Engine with custom SC constants and strict mode."""
    strict_engine = Engine(enable_sc_bedrock=False)
    assert not strict_engine.evaluate("V in V").is_stratified

    quine_engine = Engine(enable_sc_bedrock=True, sc_constants=["V", "Omega"])
    assert quine_engine.evaluate("Omega in Omega").is_stratified
    assert not quine_engine.evaluate("x in x").is_stratified
    assert not quine_engine.evaluate("{Omega | Omega in Omega}").is_stratified


def test_parse_error():
    """Tests that invalid syntax raises ValueError cleanly."""
    with pytest.raises(ValueError):
        evaluate_formula("in in in = = = = x x x x =")
