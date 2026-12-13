#!/usr/bin/env bash
# The whole check list of web-audio-kit, in order. Stops at the first failure.
# NO_BROWSER=1 leaves out the Playwright runs; otherwise they run in Chromium and Firefox.
# Python (jsonschema, ek, ruff) comes from the workspace venv when it is there.
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}" PYTHONIOENCODING=utf-8
VENV="${VENV:-../.venv/Scripts}"
step() { echo; echo "== $*"; "$@"; }
step cargo fmt --all --check
step cargo clippy --all-targets -- -D warnings
step cargo test --all-targets
step cargo test --doc
step cargo run -q --example describe
(cd bindings/wasm && step cargo fmt --check)
(cd bindings/wasm && step cargo clippy --all-targets -- -D warnings)
(cd bindings/wasm && step cargo clippy --release --target wasm32-unknown-unknown -- -D warnings)
(cd bindings/wasm && step cargo test)
(cd bindings/wasm && step node tools/build.mjs --answers)
(cd bindings/wasm && step npx tsc -p jsconfig.json)
(cd bindings/wasm && step npm test)
for f in bindings/wasm/js/*.js bindings/wasm/demo/demo.js bindings/wasm/tools/*.mjs bindings/wasm/tests/*.mjs bindings/wasm/tests/browser/run.mjs bindings/wasm/tests/browser/tap-worker.js bindings/wasm/tests/fixtures/*.mjs; do step node --check "$f"; done
step "$VENV/python" bindings/wasm/tools/check_schemas.py
step "$VENV/ek" validate claims.yaml
step "$VENV/ek" readme-table claims.yaml README.md --check
step "$VENV/ruff" check .
step "$VENV/ruff" format --check .
if [ -z "${NO_BROWSER:-}" ]; then (cd bindings/wasm && step node tests/browser/run.mjs chromium firefox); fi
echo; echo "== all checks passed"
