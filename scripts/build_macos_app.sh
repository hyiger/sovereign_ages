#!/usr/bin/env bash
# Build a native Apple Silicon "Sovereign Ages.app" bundle into ./dist.
#
# Requirements (one-time):
#   xcode-select --install                       # Apple command line tools (linker, sips, iconutil, codesign)
#   curl https://sh.rustup.rs -sSf | sh          # Rust toolchain
#
# Usage:
#   scripts/build_macos_app.sh            # optimized for the Mac you build on (e.g. M4 Max)
#   PORTABLE=1 scripts/build_macos_app.sh # generic Apple Silicon build (runs on any M-series Mac)
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "This script must run on macOS." >&2
  exit 1
fi

TARGET=aarch64-apple-darwin
rustup target add "$TARGET" >/dev/null 2>&1 || true

if [[ "${PORTABLE:-0}" == "1" ]]; then
  export RUSTFLAGS="${RUSTFLAGS:-}"
else
  # Tune code generation for this machine's CPU (M4 Max cores when built there).
  export RUSTFLAGS="${RUSTFLAGS:-} -C target-cpu=native"
fi
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-13.0}"

echo "==> Building release binary for $TARGET"
cargo build --release --target "$TARGET" -p sovereign-app

APP="dist/Sovereign Ages.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "target/$TARGET/release/sovereign-ages" "$APP/Contents/MacOS/sovereign-ages"

echo "==> Generating icon"
ICONSET="$(mktemp -d)/AppIcon.iconset"
mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/icon_1024.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z $d $d assets/icon_1024.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"

VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"(.*)".*/\1/')"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Sovereign Ages</string>
  <key>CFBundleDisplayName</key><string>Sovereign Ages</string>
  <key>CFBundleIdentifier</key><string>local.sovereignages.game</string>
  <key>CFBundleExecutable</key><string>sovereign-ages</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>${MACOSX_DEPLOYMENT_TARGET}</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.strategy-games</string>
  <key>LSSupportsGameMode</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>LSArchitecturePriority</key><array><string>arm64</string></array>
</dict>
</plist>
PLIST

echo "==> Ad-hoc signing"
codesign --force --deep --sign - "$APP"

echo "==> Done: $APP"
echo "    Run it with: open \"$APP\""
