#!/bin/bash
set -euo pipefail

# Generates a deterministic SHA-256 integrity manifest and lockfile inventory
# for Monist build artifacts and supply-chain lockfiles (PRD P2 hardening).

DIR="$( cd "$( dirname "${BASH_SOURCE[0]}" )" && pwd )"
MONIST_ROOT="$DIR/.."
OUT_FILE="${1:-$MONIST_ROOT/INTEGRITY_MANIFEST.sha256}"

sha_cmd() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$@"
    else
        sha256sum "$@"
    fi
}

targets=(
    "$MONIST_ROOT/Cargo.toml"
    "$MONIST_ROOT/Cargo.lock"
    "$MONIST_ROOT/tools/monist-console/package.json"
    "$MONIST_ROOT/tools/monist-console/package-lock.json"
    "$MONIST_ROOT/tools/monist-console/index.html"
    "$MONIST_ROOT/crates/monist-core/src/smt.rs"
    "$MONIST_ROOT/crates/monist-comb/src/reduce.wgsl"
)

optional_artifacts=(
    "$MONIST_ROOT/target/debug/monist-cli"
    "$MONIST_ROOT/target/release/monist-cli"
    "$MONIST_ROOT/crates/monist-wasm/pkg/monist_wasm_bg.wasm"
    "$MONIST_ROOT/crates/monist-wasm/pkg/monist_wasm.js"
)

{
    echo "# Monist Integrity Manifest (SHA-256)"
    echo "# Generated: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    for f in "${targets[@]}"; do
        if [ -f "$f" ]; then
            (cd "$MONIST_ROOT" && sha_cmd "${f#$MONIST_ROOT/}")
        fi
    done
    for f in "${optional_artifacts[@]}"; do
        if [ -f "$f" ]; then
            (cd "$MONIST_ROOT" && sha_cmd "${f#$MONIST_ROOT/}")
        fi
    done
} > "$OUT_FILE"

echo "Integrity manifest written to $OUT_FILE ($(grep -vc '^#' "$OUT_FILE") entries)."
