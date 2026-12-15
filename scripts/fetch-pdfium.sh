#!/usr/bin/env bash
# Downloads a prebuilt PDFium library (bblanchon/pdfium-binaries) into ./pdfium
# Usage: scripts/fetch-pdfium.sh [chromium-build-number]   (default: 8206)
set -euo pipefail
VERSION="${1:-8206}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="$ROOT/pdfium"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)   PKG=pdfium-linux-x64 ;;
  Linux-aarch64)  PKG=pdfium-linux-arm64 ;;
  Darwin-arm64)   PKG=pdfium-mac-arm64 ;;
  Darwin-x86_64)  PKG=pdfium-mac-x64 ;;
  *) echo "Unsupported platform $(uname -s)-$(uname -m). Download a build from https://github.com/bblanchon/pdfium-binaries/releases and set PDFIUM_LIB_PATH." >&2; exit 1 ;;
esac

URL="https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F${VERSION}/${PKG}.tgz"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
echo "Downloading $URL"
curl -fL --retry 3 -o "$TMP/pdfium.tgz" "$URL"
rm -rf "$DEST"
mkdir -p "$DEST"
tar -xzf "$TMP/pdfium.tgz" -C "$DEST"
echo "PDFium installed in $DEST:"
ls "$DEST/lib"
