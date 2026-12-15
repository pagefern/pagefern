#!/usr/bin/env bash
# Downloads one named PDFium package from bblanchon/pdfium-binaries.
# Unlike scripts/fetch-pdfium.sh it does not guess the platform, so a release
# job can fetch the library for another architecture than the runner's.
# Usage: packaging/scripts/fetch-pdfium.sh <package> <dest-dir> [version]
#   package: pdfium-linux-x64, pdfium-linux-arm64, pdfium-mac-x64,
#            pdfium-mac-arm64, pdfium-win-x64, pdfium-win-arm64, ...
set -euo pipefail
PKG="$1"
DEST="$2"
VERSION="${3:-${PDFIUM_VERSION:-8206}}"
URL="https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F${VERSION}/${PKG}.tgz"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
echo "Downloading $URL"
curl -fsSL --retry 3 -o "$TMP/pdfium.tgz" "$URL"
rm -rf "$DEST"
mkdir -p "$DEST"
tar -xzf "$TMP/pdfium.tgz" -C "$DEST"
echo "PDFium $VERSION ($PKG) in $DEST"
ls "$DEST" "$DEST/lib" "$DEST/bin" 2>/dev/null || true
