#!/usr/bin/env bash
# Builds a portable Linux x86_64 tarball:
#   dist/linux/TradingJournal-<version>-linux-x86_64.tar.gz
#
# Build deps (Debian/Ubuntu): libwebkit2gtk-4.1-dev libgtk-3-dev pkg-config
# plus Node.js/npm and the Rust toolchain.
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

cargo build --release

OUT="$CRATE/dist/linux"
PKG="$OUT/TradingJournal"
rm -rf "$OUT"
mkdir -p "$PKG"
cp "$CRATE/target/release/tj" "$PKG/TradingJournal"
cp "$CRATE/assets/icon-256.png" "$PKG/trading-journal.png"

cat > "$PKG/trading-journal.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Trading Journal
Comment=MT5 trading journal and AI coach
Exec=TradingJournal
Icon=trading-journal
Terminal=false
Categories=Office;Finance;
DESKTOP

cat > "$PKG/README.txt" <<'README'
Trading Journal

Run the desktop window:  ./TradingJournal
Web UI only:             ./TradingJournal serve     (http://127.0.0.1:8000)

Needs a desktop session with WebKitGTK 4.1 and GTK 3
(Debian/Ubuntu: libwebkit2gtk-4.1-0 libgtk-3-0).

Data lives in ~/.local/share/trading-journal (override with TJ_DATA_DIR).
MT5 sync reads $TJ_MT5_DIR (default: %APPDATA%\MetaQuotes\... which does not
exist on Linux), so set TJ_MT5_DIR to the folder the EA exports into.

Desktop entry: copy trading-journal.desktop to ~/.local/share/applications/
and trading-journal.png to ~/.local/share/icons/hicolor/256x256/apps/.
README

tar -czf "$OUT/TradingJournal-$VERSION-linux-x86_64.tar.gz" -C "$OUT" TradingJournal
echo "Built $OUT/TradingJournal-$VERSION-linux-x86_64.tar.gz"
