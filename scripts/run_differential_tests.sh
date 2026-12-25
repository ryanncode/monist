#!/bin/bash
set -euo pipefail

DIR="$( cd "$( dirname "${BASH_SOURCE[0]}" )" && pwd )"
MONIST_ROOT="$DIR/.."

# Locate nf-sketches/parse-strat
LEAN_DIR="${NF_SKETCHES_DIR:-}"
if [ -n "$LEAN_DIR" ] && [ -d "$LEAN_DIR/parse-strat" ]; then
    LEAN_DIR="$LEAN_DIR/parse-strat"
elif [ -d "$MONIST_ROOT/../nf-sketches/parse-strat" ]; then
    LEAN_DIR="$MONIST_ROOT/../nf-sketches/parse-strat"
elif [ -d "$MONIST_ROOT/../../nf-sketches/parse-strat" ]; then
    LEAN_DIR="$MONIST_ROOT/../../nf-sketches/parse-strat"
fi

if [ -z "$LEAN_DIR" ] || [ ! -d "$LEAN_DIR" ]; then
    echo "Error: nf-sketches/parse-strat repository not found."
    echo "Please set NF_SKETCHES_DIR or clone nf-sketches as a sibling directory."
    exit 1
fi

LEAN_BIN="$LEAN_DIR/.lake/build/bin/parse-strat"
NF_VALIDATE_DIR="$LEAN_DIR/../nf-validate"

echo "================================================================================"
echo "  0. Lean 4 Frozen Contract & PrintAxioms Audit Gate (nf-validate)"
echo "================================================================================"
if [ -d "$NF_VALIDATE_DIR" ]; then
    printf "[RUN ] %-50s ... " "NfValidate.Statements + NfValidate.PrintAxioms"
    if (cd "$NF_VALIDATE_DIR" && lake build NfValidate.Statements NfValidate.PrintAxioms >/dev/null 2>&1); then
        printf "\033[32mPASS (Zero forbidden axioms)\033[0m\n"
    else
        printf "\033[31mFAIL (Axiom audit gate failed!)\033[0m\n"
        exit 1
    fi
fi

if [ ! -x "$LEAN_BIN" ]; then
    echo "Building Lean parse-strat binary..."
    (cd "$LEAN_DIR" && lake build)
fi

echo "Building monist-cli and monist-examples..."
cargo build --offline --manifest-path "$MONIST_ROOT/Cargo.toml" -p monist-cli -p monist-examples >/dev/null
CLI_BIN="$MONIST_ROOT/target/debug/monist-cli"

tests=(
    "strongly_cantorian"
    "incomparable_cardinals"
    "sc_daemon_proof"
    "ai_alignment_playbook"
    "smt_k_iteration"
    "extensionality_collision"
    "specker_refutation"
    "russell"
    "test_specker"
    "burali_forti"
    "transfinite"
    "frege_russell_numerals"
    "hailperin_finite_axioms"
    "lawvere_pseudo_elephant"
    "logit_space_sic_filter"
)

echo "================================================================================"
echo "  1. Monist -> Lean 4 Multi-Block Certified SMT-LIB Differential Suite"
echo "================================================================================"

block_pass=0
block_total=0
failures=0

for test_name in "${tests[@]}"; do
    bin_path="$MONIST_ROOT/target/debug/$test_name"
    err_file=$(mktemp)
    output=$("$bin_path" 2>"$err_file" || true)

    # Extract EVERY SMT witness block emitted by this binary into separate temp files
    tmp_dir=$(mktemp -d)
    echo "$output" | awk -v dir="$tmp_dir" '
        /; === BEGIN STRATIFICATION WITNESS ===/ { count++; file = sprintf("%s/block_%03d.smt2", dir, count); flag=1 }
        flag { print > file }
        /; === END STRATIFICATION WITNESS ===/ { close(file); flag=0 }
    '

    shopt -s nullglob
    blocks=("$tmp_dir"/block_*.smt2)
    shopt -u nullglob

    if [ ${#blocks[@]} -eq 0 ]; then
        if grep -q "Failed to find WGPU adapter" "$err_file"; then
            printf "[SKIP] %-30s ... \033[33mNO GPU ADAPTER IN ENVIRONMENT\033[0m\n" "$test_name"
        else
            printf "[FAIL] %-30s ... \033[31mNO SMT WITNESS BLOCKS FOUND\033[0m\n" "$test_name"
            failures=$((failures + 1))
        fi
        rm -rf "$tmp_dir" "$err_file"
        continue
    fi
    rm -f "$err_file"

    for blk in "${blocks[@]}"; do
        block_total=$((block_total + 1))
        blk_name=$(basename "$blk" .smt2)
        printf "[RUN ] %-30s (%s) ... " "$test_name" "$blk_name"
        if lean_result=$("$LEAN_BIN" --ingest-smt < "$blk" 2>&1); then
            if echo "$lean_result" | grep -q "agree on SUCCESS"; then
                printf "\033[32mPASS (Certified SUCCESS)\033[0m\n"
            else
                printf "\033[32mPASS (Certified FAILURE)\033[0m\n"
            fi
            block_pass=$((block_pass + 1))
        else
            printf "\033[31mFAIL\033[0m\n"
            echo "  Lean output: $lean_result"
            failures=$((failures + 1))
        fi
    done
    rm -rf "$tmp_dir"
done

echo ""
echo "================================================================================"
echo "  2. Negative Tamper Tests (Corrupted Witnesses MUST Be Rejected)"
echo "================================================================================"

tamper_sat='
; === BEGIN STRATIFICATION WITNESS ===
(set-info :formula-name "tampered_witness")
(set-info :status sat)
(set-info :stratification-witness ((v0 0) (v1 0)))
(set-logic QF_LIA)
(declare-fun v0 () Int)
(declare-fun v1 () Int)
(assert (<= (- v1 v0) 1))
(assert (<= (- v0 v1) (- 1)))
(check-sat)
; === END STRATIFICATION WITNESS ===
'

printf "[RUN ] %-38s ... " "Tampered SAT witness rejected"
if echo "$tamper_sat" | "$LEAN_BIN" --ingest-smt >/dev/null 2>&1; then
    printf "\033[31mFAIL (Tampered witness accepted!)\033[0m\n"
    failures=$((failures + 1))
else
    printf "\033[32mPASS (Rejected with non-zero exit)\033[0m\n"
fi

tamper_cycle='
; === BEGIN STRATIFICATION WITNESS ===
(set-info :formula-name "tampered_cycle")
(set-info :status unsat)
(set-info :negative-cycle ((v0 v0 1)))
(set-logic QF_LIA)
(declare-fun v0 () Int)
(assert (<= (- v0 v0) (- 1)))
(check-sat)
; === END STRATIFICATION WITNESS ===
'

printf "[RUN ] %-38s ... " "Tampered UNSAT cycle rejected"
if echo "$tamper_cycle" | "$LEAN_BIN" --ingest-smt >/dev/null 2>&1; then
    printf "\033[31mFAIL (Tampered cycle accepted!)\033[0m\n"
    failures=$((failures + 1))
else
    printf "\033[32mPASS (Rejected with non-zero exit)\033[0m\n"
fi

tamper_spec='
; === BEGIN STRATIFICATION WITNESS ===
(set-info :formula-name "tampered_spec_mismatch")
(set-info :formula-source "x in x")
(set-info :eval-mode "strict")
(set-info :var-map ((v0 free "x" 0) (v1 free "y" 0)))
(set-info :status sat)
(set-info :stratification-witness ((v0 0) (v1 1)))
(set-logic QF_LIA)
(declare-fun v0 () Int)
(declare-fun v1 () Int)
(assert (<= (- v1 v0) 1))
(assert (<= (- v0 v1) (- 1)))
(check-sat)
; === END STRATIFICATION WITNESS ===
'

printf "[RUN ] %-38s ... " "Tampered formula-source rejected"
if echo "$tamper_spec" | "$LEAN_BIN" --ingest-smt >/dev/null 2>&1; then
    printf "\033[31mFAIL (Formula/edge mismatch accepted!)\033[0m\n"
    failures=$((failures + 1))
else
    printf "\033[32mPASS (Rejected with non-zero exit)\033[0m\n"
fi

echo ""
echo "================================================================================"
echo "  3. Cross-Repo Formula Parity Corpus (Rust monist-cli vs Lean parse-strat)"
echo "================================================================================"

# Format: "mode|expected_exit|formula"  (exit 0=SAT, 1=UNSAT, 2=PARSE_ERR)
corpus=(
    "default|0|forall x . x = x"
    "default|0|forall x , x = x"
    "default|0|x in y /\\ y in z"
    "default|0|V in V"
    "strict|1|V in V"
    "default|0|{x | x in V /\\ V in V}"
    "strict|1|{x | x in V /\\ V in V}"
    "default|1|{x | x in V /\\ ~(x in x)}"
    "default|1|QPair(p, x, s) /\\ x in s /\\ x in V"
    "default|1|{n | n in N /\\ n in A /\\ {n} in B /\\ A = B}"
    "counting|0|{n | n in N /\\ n in A /\\ {n} in B /\\ A = B}"
    "counting|1|n in N \\/ n in n"
    "counting|0|n in N -> (n in A /\\ {n} in B /\\ A = B)"
    "default|1|{x | x = y} = y"
    "default|1|y in {x | y in x}"
    "default|1|x in y /\\ (forall z . y in x)"
    "default|1|forall x . (x in y /\\ exists z . y in x)"
    "default|1|{x | x = {y | y = x}}"
    "default|0|{x | x in {y | y = x}}"
    "default|0|(forall x . x in y) /\\ (forall x . y in x)"
    "strict|0|{x | x in V} = V"
    "default|0|{x | x in V} in V"
    "strict|1|{x | x in V} in V"
    "default|1|x in x"
    "strict|1|x in x"
    "default|1|{x | ~(x in x)} in {x | ~(x in x)}"
    "default|1|{V | V in V}"
    "default|1|(x in y /\\ y in z) \\/ (x in x)"
    "default|1|(a = a) -> (x in x)"
    "default|0|{{x}, {x, y}} = {{a}, {a, b}}"
    "default|1|Omega = {Omega}"
    "default|0|x < y"
    "default|1|x < y /\\ y < x"
    "default|0|((A subset B) /\\ (B subset C)) -> (A subset C)"
    "default|0|(A ⊆ B ∧ B ⊆ C) ↔ (A ⊆ C)"
    "default|0|QPair(p, x, y) /\\ QProj1(x, p) /\\ QProj2(y, p)"
    "default|1|QPair(p, x, y) /\\ x in y"
    "default|0|exists x . forall y . x in y"
    "default|0|exists alpha . forall beta . alpha in beta"
    "default|0|(y in z) /\\ (x in y)"
    "default|1|(x in x) \\/ (x in y /\\ y in z)"
    "default|2|x = y trailing_garbage"
    "default|2|(x = y"
    "default|2|x <- y"
    "default|2|x = y [z]"
)

corpus_pass=0
corpus_total=${#corpus[@]}

for entry in "${corpus[@]}"; do
    IFS='|' read -r mode expected formula <<< "$entry"

    set +e
    if [ "$mode" = "strict" ]; then
        "$CLI_BIN" eval --strict "$formula" >/dev/null 2>&1
        rc_rust=$?
        "$LEAN_BIN" --eval-strict "$formula" >/dev/null 2>&1
        rc_lean=$?
    elif [ "$mode" = "counting" ]; then
        "$CLI_BIN" eval --counting "$formula" >/dev/null 2>&1
        rc_rust=$?
        "$LEAN_BIN" --eval-counting "$formula" >/dev/null 2>&1
        rc_lean=$?
    else
        "$CLI_BIN" eval "$formula" >/dev/null 2>&1
        rc_rust=$?
        "$LEAN_BIN" --eval "$formula" >/dev/null 2>&1
        rc_lean=$?
    fi
    set -e

    if [ "$rc_rust" -eq "$expected" ] && [ "$rc_lean" -eq "$expected" ]; then
        # Also verify SMT-LIB round-trip + spec-parity (+ optional external QF_LIA cross-check)
        if [ "$expected" -ne 2 ]; then
            if [ "$mode" = "strict" ]; then
                smt_out=$("$CLI_BIN" export-smt --strict "$formula" 2>/dev/null)
            elif [ "$mode" = "counting" ]; then
                smt_out=$("$CLI_BIN" export-smt --counting "$formula" 2>/dev/null)
            else
                smt_out=$("$CLI_BIN" export-smt "$formula" 2>/dev/null)
            fi
            if echo "$smt_out" | "$LEAN_BIN" --ingest-smt >/dev/null 2>&1; then
                ext_ok=1
                if command -v z3 >/dev/null 2>&1; then
                    z3_verdict=$(echo "$smt_out" | z3 -in 2>/dev/null | head -n 1 || true)
                    if [ "$expected" -eq 0 ] && [ "$z3_verdict" != "sat" ]; then
                        ext_ok=0
                    elif [ "$expected" -eq 1 ] && [ "$z3_verdict" != "unsat" ]; then
                        ext_ok=0
                    fi
                elif command -v cvc5 >/dev/null 2>&1; then
                    cvc5_verdict=$(echo "$smt_out" | cvc5 --lang smt2 2>/dev/null | head -n 1 || true)
                    if [ "$expected" -eq 0 ] && [ "$cvc5_verdict" != "sat" ]; then
                        ext_ok=0
                    elif [ "$expected" -eq 1 ] && [ "$cvc5_verdict" != "unsat" ]; then
                        ext_ok=0
                    fi
                fi
                if [ "$ext_ok" -eq 1 ]; then
                    printf "[PASS] [%-8s] exit=%d  %s\n" "$mode" "$expected" "$formula"
                    corpus_pass=$((corpus_pass + 1))
                else
                    printf "[FAIL] [%-8s] External QF_LIA solver disagreed for: %s\n" "$mode" "$formula"
                    failures=$((failures + 1))
                fi
            else
                printf "[FAIL] [%-8s] SMT spec-parity round-trip failed for: %s\n" "$mode" "$formula"
                failures=$((failures + 1))
            fi
        else
            printf "[PASS] [%-8s] exit=%d  %s\n" "$mode" "$expected" "$formula"
            corpus_pass=$((corpus_pass + 1))
        fi
    else
        printf "[FAIL] [%-8s] expected=%d rust=%d lean=%d  %s\n" "$mode" "$expected" "$rc_rust" "$rc_lean" "$formula"
        failures=$((failures + 1))
    fi
done

echo ""
echo "================================================================================"
echo "  4. Cross-Repo ITP Transcript Parity (Rust monist-cli repl vs Lean parse-strat)"
echo "================================================================================"

itp_tests=(
    "test_burali_forti.txt|Proof accepted. Theorem 'Burali_Forti_Paradox_Lt' registered."
    "test_cut_collision.txt|Extensionality Collision!"
    "test_cut_focus_defer.txt|Stratification successful."
    "test_distributivity_lr.txt|Proof accepted. Theorem 'Distributivity_LR' registered."
    "test_kuratowski_bounds.txt|Stratification successful."
    "test_q_injective.txt|Stratification successful."
    "test_sc_stability.txt|Stratification successful."
    "test_strategic_cut.txt|Proof accepted. Theorem 'Union_Addition' registered."
    "test_strict_subset_asym.txt|Proof accepted. Theorem 'Strict_Sub_Asym' registered."
    "test_subset_transitivity.txt|Proof accepted. Theorem 'Subset_Trans' registered."
    "test_tactic_mockups.txt|Proof accepted. Theorem 'Test_Have' registered."
    "test_shadowing_parity.txt|Proof accepted. Theorem 'Shadow_Parity' registered."
    "test_sc_cut_specker.txt|Specker's theorem: Universal Set V is provably non-Cantorian and cannot be registered via sc_cut."
    "test_sc_cut_specker.txt|Stratification successful."
)

itp_pass=0
itp_total=${#itp_tests[@]}

for entry in "${itp_tests[@]}"; do
    IFS='|' read -r fname expected_str <<< "$entry"
    fpath="$LEAN_DIR/Tests/$fname"
    rust_out=$("$CLI_BIN" repl < "$fpath" 2>&1 || true)
    lean_out=$("$LEAN_BIN" < "$fpath" 2>&1 || true)
    if echo "$rust_out" | grep -Fq "$expected_str" && echo "$lean_out" | grep -Fq "$expected_str"; then
        printf "[PASS] %-34s (Rust + Lean parity)\n" "$fname"
        itp_pass=$((itp_pass + 1))
    else
        printf "[FAIL] %-34s (missing '%s')\n" "$fname" "$expected_str"
        failures=$((failures + 1))
    fi
done

echo "================================================================================"
printf "SMT Blocks Certified:   %d/%d\n" "$block_pass" "$block_total"
printf "Parity Corpus Verified: %d/%d\n" "$corpus_pass" "$corpus_total"
printf "ITP Transcripts Paired: %d/%d\n" "$itp_pass" "$itp_total"
echo "================================================================================"

if [ "$failures" -ne 0 ]; then
    echo "Differential verification FAILED with $failures error(s)."
    exit 1
fi
echo "All differential equivalence, tamper, and ITP parity checks PASSED."
