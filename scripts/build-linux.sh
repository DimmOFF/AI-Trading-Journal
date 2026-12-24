#!/usr/bin/env bash
# Builds a portable Linux x86_64 tarball:
#   dist/linux/TradingJournalX-<version>-linux-x86_64.tar.gz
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
PKG="$OUT/TradingJournalX"
rm -rf "$OUT"
mkdir -p "$PKG"
cp "$CRATE/target/release/TradingJournalX" "$PKG/TradingJournalX"
cp "$CRATE/assets/icon-256.png" "$PKG/trading-journal-x.png"

cat > "$PKG/trading-journal-x.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Trading Journal X
Comment=MT5 trading journal and AI coach
Exec=TradingJournalX
Icon=trading-journal-x
Terminal=false
Categories=Office;Finance;
DESKTOP

cat > "$PKG/README.txt" <<'README'
Trading Journal X

Run the desktop window:  ./TradingJournalX
Web UI only:             ./TradingJournalX serve     (http://127.0.0.1:8000)

Needs a desktop session with WebKitGTK 4.1 and GTK 3
(Debian/Ubuntu: libwebkit2gtk-4.1-0 libgtk-3-0).

Data lives in ~/.local/share/trading-journal-x (override with TJ_DATA_DIR).
MT5 sync (EA only) finds Wine prefixes automatically (~/.wine, ~/.mt5,
~/.wine_mt5, Bottles, Steam Proton, Lutris, CrossOver); set TJ_MT5_DIR to the
folder the EA exports into to override the search.

Desktop entry: copy trading-journal-x.desktop to ~/.local/share/applications/
and trading-journal-x.png to ~/.local/share/icons/hicolor/256x256/apps/.
README

tar -czf "$OUT/TradingJournalX-$VERSION-linux-x86_64.tar.gz" -C "$OUT" TradingJournalX
echo "Built $OUT/TradingJournalX-$VERSION-linux-x86_64.tar.gz"
