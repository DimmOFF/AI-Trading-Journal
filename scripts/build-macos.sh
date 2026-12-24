#!/usr/bin/env bash
# Builds a universal (Apple Silicon + Intel) macOS app and a DMG:
#   dist/macos/TradingJournalX-<version>-macos-universal.dmg
#
# Needs: Xcode command line tools, Node.js/npm, Rust (rustup), and both
# darwin targets (the script installs them).
#
# The bundle is signed ad-hoc: there is no Apple Developer ID behind it, so
# macOS quarantines a copy that came from the internet and refuses the first
# launch. Right-click > Open once, or:
#   xattr -dr com.apple.quarantine "/Applications/Trading Journal X.app"
set -euo pipefail
cd "$(dirname "$0")/.."
CRATE="$(pwd)"
WEB="$CRATE/web"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"

if [ -f "$WEB/package-lock.json" ]; then
  (cd "$WEB" && npm ci)
else
  (cd "$WEB" && npm install)
fi
(cd "$WEB" && npm run build)

rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin

OUT="$CRATE/dist/macos"
APP="$OUT/Trading Journal X.app"
rm -rf "$OUT"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

lipo -create \
  "$CRATE/target/aarch64-apple-darwin/release/TradingJournalX" \
  "$CRATE/target/x86_64-apple-darwin/release/TradingJournalX" \
  -output "$APP/Contents/MacOS/TradingJournalX"
chmod +x "$APP/Contents/MacOS/TradingJournalX"
cp "$CRATE/assets/icon.icns" "$APP/Contents/Resources/icon.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Trading Journal X</string>
  <key>CFBundleDisplayName</key><string>Trading Journal X</string>
  <key>CFBundleIdentifier</key><string>local.tradingjournalx.desktop</string>
  <key>CFBundleExecutable</key><string>TradingJournalX</string>
  <key>CFBundleIconFile</key><string>icon.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppTransportSecurity</key>
  <dict><key>NSAllowsLocalNetworking</key><true/></dict>
</dict>
</plist>
PLIST

codesign --force --sign - "$APP"

STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname "Trading Journal X" -srcfolder "$STAGE" -ov -format UDZO \
  "$OUT/TradingJournalX-$VERSION-macos-universal.dmg"
rm -rf "$STAGE"

echo "Built $OUT/TradingJournalX-$VERSION-macos-universal.dmg"
echo
echo "Ad-hoc signed, not notarized: a downloaded copy is quarantined and macOS"
echo "refuses the first launch. Either right-click the app > Open once, or run:"
echo "  xattr -dr com.apple.quarantine \"/Applications/Trading Journal X.app\""
