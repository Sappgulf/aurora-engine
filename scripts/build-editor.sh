#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
DIST="$ROOT/dist/aurora-editor"
TARGET="$(node -e 'console.log(require("node:path").resolve(process.env.CARGO_TARGET_DIR || "target"))')"
export CARGO_TARGET_DIR="$TARGET"

separator=$'\x1f'
remap_project="--remap-path-prefix=$ROOT=/aurora"
remap_user="--remap-path-prefix=$HOME=/build-user"
export CARGO_ENCODED_RUSTFLAGS="$remap_project$separator$remap_user"

(
  cd tools/aurora-editor/player
  env -u NO_COLOR trunk build index.html --release --locked --dist "$DIST/player" --public-url ./
)
cargo build --locked --release -p aurora-scene
executable="aurora-scene"
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) executable="aurora-scene.exe" ;;
esac
mkdir -p "$DIST/native"
cp "$TARGET/release/$executable" "$DIST/native/$executable"
npx --no-install vite build tools/aurora-editor/ui --outDir "$DIST/ui" --emptyOutDir
