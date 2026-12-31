#!/usr/bin/env bash
# Builds "dist/Aurora Editor.app", a self-contained editor with its own Node
# runtime and MCP server. Pass --install to replace /Applications/Aurora Editor.app.
# Run `npm run editor:build` first.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="$ROOT/dist/Aurora Editor.app"
EDITOR="$ROOT/dist/aurora-editor"
SOURCE="$ROOT/tools/macos/editor"

for part in ui/index.html player/index.html native/aurora-scene; do
  [[ -f "$EDITOR/$part" ]] || { echo "Missing $part. Run: npm run editor:build" >&2; exit 1; }
done
NODE="$(node -p 'process.execPath')"
if otool -L "$NODE" | tail -n +2 | grep -qvE '^[[:space:]]+(/usr/lib|/System)/'; then
  echo "$NODE depends on other libraries and cannot be bundled. Use an official Node build." >&2
  exit 1
fi

rm -rf "$APP"
RESOURCES="$APP/Contents/Resources"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Helpers" "$RESOURCES/editor/tools/aurora-editor" "$RESOURCES/editor/dist"
cp "$SOURCE/Info.plist" "$APP/Contents/Info.plist"
swiftc -O -swift-version 5 -target "$(uname -m)-apple-macos26.0" -o "$APP/Contents/MacOS/Aurora Editor" "$SOURCE/main.swift" "$SOURCE/PendingDownload.swift"
cp "$NODE" "$APP/Contents/Helpers/node"
cp "$ROOT"/tools/aurora-editor/{server,packaging,page,agent,agent-scene,mcp}.mjs "$RESOURCES/editor/tools/aurora-editor/"
cp -R "$EDITOR" "$RESOURCES/editor/dist/aurora-editor"

ICONS="$(mktemp -d)"
trap 'rm -rf "$ICONS"' EXIT
mkdir "$ICONS/AppIcon.iconset"
swiftc -swift-version 5 -o "$ICONS/icon" "$SOURCE/icon.swift"
"$ICONS/icon" "$ICONS/AppIcon.iconset"
iconutil -c icns -o "$RESOURCES/AppIcon.icns" "$ICONS/AppIcon.iconset"

# Ad-hoc signature for this Mac. The bundled Node keeps its publisher's own.
codesign --force --sign - "$APP"
codesign --verify --strict "$APP"
echo "Packaged: $APP"

if [[ "${1:-}" == "--install" ]]; then
  TARGET="/Applications/Aurora Editor.app"
  if pgrep -f "$TARGET/Contents/MacOS/" >/dev/null; then
    echo "Quit Aurora Editor, then run this again." >&2
    exit 1
  fi
  rm -rf "$TARGET"
  ditto "$APP" "$TARGET"
  echo "Installed: $TARGET"
fi
