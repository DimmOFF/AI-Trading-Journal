#!/usr/bin/env bash
# Builds a Flatpak bundle:
#   dist/flatpak/TradingJournalX-<version>-<arch>.flatpak
#
# Needs flatpak, flatpak-builder, the same host tools as scripts/build-linux.sh,
# and the GNOME 51 runtime and SDK:
#   flatpak remote-add --if-not-exists --user flathub https://flathub.org/repo/flathub.flatpakrepo
#   flatpak install --user -y flathub org.gnome.Platform//51 org.gnome.Sdk//51
#
# The web UI and release binary are built on the host first, then packaged.
set -euo pipefail
cd "$(dirname "$0")/.."
CRATE="$(pwd)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
APP_ID="io.github.dimmoff.TradingJournalX"
ARCH="$(uname -m)"

for tool in flatpak flatpak-builder npm cargo; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "$tool is required to build the Flatpak bundle." >&2
    exit 1
  }
done
for ref in org.gnome.Platform//51 org.gnome.Sdk//51; do
  if ! flatpak info "$ref" >/dev/null 2>&1 \
    && ! flatpak info --user "$ref" >/dev/null 2>&1 \
    && ! flatpak info --system "$ref" >/dev/null 2>&1; then
    echo "Missing Flatpak ref $ref. Install it first:" >&2
    echo "  flatpak remote-add --if-not-exists --user flathub https://flathub.org/repo/flathub.flatpakrepo" >&2
    echo "  flatpak install --user -y flathub org.gnome.Platform//51 org.gnome.Sdk//51" >&2
    exit 1
  fi
done

if [ -f "$CRATE/web/package-lock.json" ]; then
  (cd "$CRATE/web" && npm ci)
else
  (cd "$CRATE/web" && npm install)
fi
(cd "$CRATE/web" && npm run build)
(cd "$CRATE" && cargo build --release)

OUT="$CRATE/dist/flatpak"
STAGE="$OUT/stage"
BUILD="$OUT/build"
REPO="$OUT/repo"
STATE="$OUT/state"
rm -rf "$STAGE" "$BUILD" "$REPO" "$STATE"
mkdir -p "$STAGE"

cp "$CRATE/target/release/TradingJournalX" "$STAGE/TradingJournalX"
cp "$CRATE/assets/icon-256.png" "$STAGE/icon-256.png"
cp "$CRATE/LICENSE" "$STAGE/LICENSE"
cp "$CRATE/packaging/flatpak/$APP_ID.desktop" "$STAGE/$APP_ID.desktop"
cp "$CRATE/packaging/flatpak/$APP_ID.yml" "$STAGE/$APP_ID.yml"
sed "s|<release version=\"[^\"]*\" date=\"[^\"]*\"/>|<release version=\"$VERSION\" date=\"$(date +%F)\"/>|" \
  "$CRATE/packaging/flatpak/$APP_ID.metainfo.xml" > "$STAGE/$APP_ID.metainfo.xml"

flatpak-builder --force-clean --default-branch=stable \
  --state-dir="$STATE" --repo="$REPO" "$BUILD" "$STAGE/$APP_ID.yml"

BUNDLE="$OUT/TradingJournalX-$VERSION-$ARCH.flatpak"
rm -f "$BUNDLE"
flatpak build-bundle --arch="$ARCH" \
  --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo \
  "$REPO" "$BUNDLE" "$APP_ID" stable

echo "Built $BUNDLE"
echo "Install: flatpak install --user $BUNDLE"
