#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FIRST_SYNTH_REPO="${REPO_ROOT}/../first-synth"
FIRST_SYNTH_CONSOLE="${FIRST_SYNTH_REPO}/console"

echo "==> 1. Building monist-wasm package (--target web)..."
wasm-pack build --target web --out-dir pkg "${REPO_ROOT}/crates/monist-wasm"

echo "==> 2. Bundling monist-console React app..."
(cd "${REPO_ROOT}/tools/monist-console" && npm run build)

if [ -d "${FIRST_SYNTH_REPO}" ]; then
  echo "==> 3. Syncing build artifacts to ${FIRST_SYNTH_CONSOLE}/..."
  rm -rf "${FIRST_SYNTH_CONSOLE}"
  mkdir -p "${FIRST_SYNTH_CONSOLE}"
  cp -r "${REPO_ROOT}/tools/monist-console/dist/"* "${FIRST_SYNTH_CONSOLE}/"
  echo "==> Done! Console build synced to first-synth/console/."
else
  echo "==> first-synth repo not found at ${FIRST_SYNTH_REPO}, skipped sync."
fi
