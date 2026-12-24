#!/usr/bin/env bash
# Builds an Arch Linux package:
#   dist/arch/trading-journal-x-<version>-1-<arch>.pkg.tar.zst
#
# Run on Arch Linux with base-devel, rust, nodejs, npm and pkgconf installed.
set -euo pipefail
cd "$(dirname "$0")/.."
CRATE="$(pwd)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"

command -v makepkg >/dev/null 2>&1 || {
  echo "makepkg is required: run this on Arch Linux with base-devel installed." >&2
  exit 1
}

OUT="$CRATE/dist/arch"
BUILD="$OUT/build"
rm -rf "$OUT"
mkdir -p "$BUILD"

tar -czf "$BUILD/trading-journal-x-$VERSION.tar.gz" \
  --exclude='./.git' --exclude='./target' --exclude='./dist' \
  --exclude='./web/node_modules' --exclude='./web/dist' \
  --exclude='./MONETIZATION.md' --exclude='*.log' \
  -C "$CRATE" .

sed "s/^pkgver=.*/pkgver=$VERSION/" "$CRATE/packaging/arch/PKGBUILD" > "$BUILD/PKGBUILD"
(cd "$BUILD" && PKGDEST="$OUT" makepkg --force --cleanbuild --noconfirm)

echo "Built:"
ls "$OUT"/trading-journal-x-"$VERSION"-*.pkg.tar.*
