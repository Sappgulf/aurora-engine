#!/usr/bin/env bash
# Build all Aurora engine demos under one static preview.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/dist/engine-preview"
mkdir -p "$DIST"

build() (
  cd "$ROOT/$1"
  env -u NO_COLOR trunk build "$2" --release --locked --html-output index.html --dist "$DIST/$3" --public-url "/$3/"
)

build demos/platformer index.html platformer
build demos/platformer physics-lab.html physics
build demos/mesh index.html studio
build games/last-light index.html last-light
cp "$ROOT/web/engine-preview.html" "$DIST/index.html"
