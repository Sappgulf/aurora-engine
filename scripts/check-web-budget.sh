#!/usr/bin/env bash
# Enforce a deliberate shipping budget for the embedded Last Light web build.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/games/last-light/dist"
MAX_WASM_BYTES=$((18 * 1024 * 1024))
# The authored Last Light catalog now includes full reaction atlases, campaign
# plates, portraits, and terrain/detail sheets. Keep a real ceiling while
# leaving room for another small art pass without rejecting the shipped set.
MAX_SOURCE_ASSET_BYTES=$((20 * 1024 * 1024))

WASM="$(find "$DIST" -maxdepth 1 -name '*.wasm' -type f | head -n 1)"
if [[ -z "$WASM" ]]; then
  echo "No Last Light WASM artifact found. Run ./scripts/build-web.sh first." >&2
  exit 1
fi

wasm_bytes="$(stat -f '%z' "$WASM")"
# Count tracked PNG and WebP files in the runtime asset directory. Authoring
# masters live under tools/asset-sources and are outside the runtime payload.
asset_bytes=0
while IFS= read -r -d '' asset; do
  [[ "$asset" == *.png || "$asset" == *.webp ]] || continue
  asset_bytes=$((asset_bytes + $(stat -f '%z' "$ROOT/$asset")))
done < <(git -C "$ROOT" ls-files -z -- 'games/last-light/assets')

echo "Last Light WASM: $wasm_bytes bytes (budget $MAX_WASM_BYTES)"
echo "Last Light runtime art: $asset_bytes bytes (budget $MAX_SOURCE_ASSET_BYTES)"

[[ "$wasm_bytes" -le "$MAX_WASM_BYTES" ]]
[[ "$asset_bytes" -le "$MAX_SOURCE_ASSET_BYTES" ]]
