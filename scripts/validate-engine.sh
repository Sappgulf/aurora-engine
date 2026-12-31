#!/usr/bin/env bash
# Engine-first release gate, using the same authored project for editor and exports.
# Requires Rust, wasm32, trunk, Node dependencies, and Playwright Chromium.
# Set AURORA_HARDWARE=1 for the optional real-GPU editor run on a supported host.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
cargo check --workspace --target wasm32-unknown-unknown --locked
cargo clippy --workspace --target wasm32-unknown-unknown --all-targets --locked -- -D warnings
node --test tools/aurora-editor/packaging.test.mjs tools/aurora-editor/agent.test.mjs
npm run editor:build
npm run test:editor

echo "Aurora engine and editor validation passed."
