import pytest
from monist_python import (
    Engine,
    evaluate_formula,
    evaluate_formula_counting,
    evaluate_formula_strict,
)


def test_russells_paradox():
    """Tests Extensionality Collision (Russell's Paradox)."""
    result = evaluate_formula("{x | ~(x in x)} in {x | ~(x in x)}")
    assert not result.is_stratified
    assert result.max_k_iterations == 0
    assert result.mcm == -1.0
    assert ":status unsat" in result.smt_witness
    assert ":formula-source" in result.smt_witness
    assert result.collision_trace is not None


def test_stratified_identity():
    """Tests basic Stratified Identity: forall x . x = x."""
    result = evaluate_formula("forall x . x = x")
    assert result.is_stratified
    assert "Raw Quine NF" in result.verdict_label
    assert result.max_k_iterations > 0
    assert result.mcm >= 0.0
    assert ":status sat" in result.smt_witness
    assert result.collision_trace is None


def test_closed_constants_pure_nf_vs_strict():
    """Pure NF closed-constant desugaring allows V in V and {x | x in V /\\ V in V} while rejecting bound/Russell/Specker violations."""
    default_res = evaluate_formula("V in V")
    assert default_res.is_stratified
    assert "Closed-Constant Desugaring" in default_res.verdict_label
    assert len(default_res.desugar_actions) == 2
    assert ':eval-mode "pure-nf"' in default_res.smt_witness

    strict_res = evaluate_formula_strict("V in V")
    assert not strict_res.is_stratified
    assert strict_res.mcm == -1.0
    assert ':eval-mode "strict"' in strict_res.smt_witness

    # Free closed constant V inside comprehension IS valid in pure 1937 NF
    comp_free_v = evaluate_formula("{x | x in V /\\ V in V}")
    assert comp_free_v.is_stratified

    # Bound comprehension shadowing {V | V in V} MUST FAIL
    assert not evaluate_formula("{V | V in V}").is_stratified
    # Russell inside V MUST FAIL
    assert not evaluate_formula("{x | x in V /\\ ~(x in x)}").is_stratified
    # Singleton map on V MUST FAIL (Specker's theorem)
    assert not evaluate_formula("QPair(p, x, s) /\\ x in s /\\ x in V").is_stratified


def test_axiom_of_counting_and_specker_rejection():
    """Axiom of Counting enables unstratified induction over N while forbidding V as Strongly Cantorian."""
    ind_formula = "{n | n in N /\\ n in A /\\ {n} in B /\\ A = B}"
    assert not evaluate_formula(ind_formula).is_stratified
    cnt_res = evaluate_formula_counting(ind_formula)
    assert cnt_res.is_stratified
    assert "Axiom of Counting" in cnt_res.verdict_label
    assert ':eval-mode "counting"' in cnt_res.smt_witness

    # Disjunction must not propagate stCan guards
    assert not evaluate_formula_counting("n in N \\/ n in n").is_stratified

    # Specker's theorem: V is strictly forbidden in stcan_domains / stcan_vars
    with pytest.raises(ValueError, match="Specker"):
        Engine(stcan_domains=["V"])
    with pytest.raises(ValueError, match="Specker"):
        Engine(stcan_vars=["V"])

    # Unverified closed constant lacking unique existence must be rejected
    with pytest.raises(ValueError, match="Unverified closed constant"):
        Engine(closed_constants=["x"])


def test_configurable_engine_quine_atom_and_strict():
    """Tests Engine with raw strict mode and singleton-fixed Quine atom extension."""
    strict_engine = Engine(closed_constants=[])
    assert not strict_engine.evaluate("V in V").is_stratified

    quine_engine = Engine(closed_constants=["V", "Empty"], stcan_vars=["Omega"])
    assert quine_engine.evaluate("Omega in Omega").is_stratified
    assert not quine_engine.evaluate("x in x").is_stratified
    assert not quine_engine.evaluate("{Omega | Omega in Omega}").is_stratified


def test_parse_error():
    """Tests that invalid syntax raises ValueError cleanly."""
    with pytest.raises(ValueError):
        evaluate_formula("in in in = = = = x x x x =")
