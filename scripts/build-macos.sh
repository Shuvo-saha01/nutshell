#!/usr/bin/env bash
# Build the macOS app and disk image:  release/Nutshell-<version>-macos-universal.dmg
#
#   scripts/build-macos.sh [VERSION]
#
# Runs on macOS (GitHub Actions: .github/workflows/installers.yml). Builds
# nutshell for Apple silicon and Intel, joins them with lipo into one
# universal binary, wraps it in Nutshell.app and packs that into a .dmg with
# a link to /Applications.
#
# Environment:
#   CARGO_FLAGS        extra flags for `cargo build` (e.g. --locked)
#   NUTSHELL_OUT_DIR   output directory, relative to the repository root (default: release)
#
# The app is not code-signed or notarized: on first launch macOS asks the
# user to confirm (right-click → Open, or System Settings → Privacy & Security).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
[ "$(uname -s)" = Darwin ] || { echo "build-macos.sh runs on macOS" >&2; exit 1; }

CARGO_VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version = "\(.*\)"/\1/p;}' Cargo.toml)"
VERSION="${1:-$CARGO_VERSION}"
VERSION="${VERSION#v}"
[ "$VERSION" = "$CARGO_VERSION" ] || { echo "version $VERSION doesn't match Cargo.toml ($CARGO_VERSION)" >&2; exit 1; }
OUT="$ROOT/${NUTSHELL_OUT_DIR:-release}"
TARGETS=(aarch64-apple-darwin x86_64-apple-darwin)
APP_ID="io.github.raunaksahahere.Nutshell"
export MACOSX_DEPLOYMENT_TARGET=11.0

for t in "${TARGETS[@]}"; do
  echo "==> cargo build ($t)"
  # shellcheck disable=SC2086
  cargo build --release -p nutshell --target "$t" ${CARGO_FLAGS:-}
done

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
APP="$STAGE/Nutshell.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

echo "==> universal binary"
lipo -create -output "$APP/Contents/MacOS/nutshell" \
  "target/aarch64-apple-darwin/release/nutshell" "target/x86_64-apple-darwin/release/nutshell"
lipo -info "$APP/Contents/MacOS/nutshell"

cp assets/icons/icon.icns "$APP/Contents/Resources/Nutshell.icns"
cp LICENSE "$APP/Contents/Resources/LICENSE.txt"
cp NOTICE "$APP/Contents/Resources/NOTICE.txt"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>Nutshell</string>
  <key>CFBundleExecutable</key><string>nutshell</string>
  <key>CFBundleIconFile</key><string>Nutshell</string>
  <key>CFBundleIdentifier</key><string>$APP_ID</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>Nutshell</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSHumanReadableCopyright</key><string>Copyright 2026 raunaksahahere. Apache License 2.0.</string>
</dict>
</plist>
EOF
plutil -lint "$APP/Contents/Info.plist"

# Ad-hoc signature: required for arm64 binaries to launch at all; it is not
# a Developer ID signature, so Gatekeeper still asks on first launch.
codesign --force --deep --sign - "$APP"

echo "==> disk image"
mkdir -p "$OUT"
DMG="$OUT/Nutshell-$VERSION-macos-universal.dmg"
ln -s /Applications "$STAGE/Applications"
cp LICENSE "$STAGE/LICENSE.txt"
rm -f "$DMG"
hdiutil create -volname "Nutshell $VERSION" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG"
echo "==> $DMG"
ls -l "$DMG"
