#!/usr/bin/env bash
# Build carcará and wrap it in a macOS application bundle:
#
#   target/release/carcara.app
#
# Run from anywhere:  scripts/make-macos-app.sh
# Then double-click carcara.app in Finder, or drag it to /Applications.
#
# Extra arguments go to cargo, e.g.  scripts/make-macos-app.sh --features bundled
set -euo pipefail

cd "$(dirname "$0")/.."

NAME="carcara"
DISPLAY_NAME="carcará"
BUNDLE_ID="io.github.danielrd6.carcara"
VERSION="$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n 1)"

cargo build --release "$@"

APP="target/release/${NAME}.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "target/release/${NAME}" "$APP/Contents/MacOS/${NAME}"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>${DISPLAY_NAME}</string>
    <key>CFBundleDisplayName</key>
    <string>${DISPLAY_NAME}</string>
    <key>CFBundleIdentifier</key>
    <string>${BUNDLE_ID}</string>
    <key>CFBundleExecutable</key>
    <string>${NAME}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>LSMinimumSystemVersion</key>
    <string>10.13</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
PLIST

# Ad-hoc signature: enough for the app to run on this Mac (Apple Silicon
# requires every executable to be signed). It is not a Developer ID
# signature, so on another Mac Gatekeeper will still ask for confirmation.
if command -v codesign >/dev/null 2>&1; then
    codesign --force --deep --sign - "$APP"
fi

echo "Created $APP (version $VERSION)"
