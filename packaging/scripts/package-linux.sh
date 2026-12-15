#!/usr/bin/env bash
# Builds the Linux release files from already compiled binaries:
#   <pkg>-<version>-linux-<arch>.tar.gz   portable folder
#   <pkg>_<version>-1_<debarch>.deb        Debian, Ubuntu, Mint, Pop!_OS
#   <pkg>-<version>-1.<rpmarch>.rpm        Fedora, RHEL, Rocky, openSUSE
#   <pkg>-<version>-1-<arch>.pkg.tar.zst   Arch, Manjaro, EndeavourOS
#   <Name>-<version>-<arch>.AppImage       any distribution, no install
#
# Usage: package-linux.sh <version> <x86_64|aarch64> <bin-dir> <pdfium-dir> <out-dir>
# Needs nfpm on PATH. Set APPIMAGETOOL to an appimagetool binary to also
# build the AppImage.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
# shellcheck source=packaging/scripts/lib.sh
source "$HERE/lib.sh"
load_product "$ROOT/packaging/product.env"

VERSION="$1" ARCH="$2" BIN_DIR="$3" PDFIUM="$4" OUT="$5"
case "$ARCH" in
  x86_64)  NFPM_ARCH=amd64 ;;
  aarch64) NFPM_ARCH=arm64 ;;
  *) echo "unknown arch $ARCH" >&2; exit 1 ;;
esac
export VERSION NFPM_ARCH
export RELEASE_DATE="${RELEASE_DATE:-$(date -u +%Y-%m-%d)}"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

ICON_SVG="$ROOT/packaging/icons/app.svg"
ICON_PNG="$ROOT/docs/icon-512.png"

# ---- staged system tree, shared by .deb, .rpm and Arch -------------------
STAGE="$WORK/stage"
LIBDIR="$STAGE/usr/lib/$PKG_NAME"
mkdir -p "$LIBDIR" "$STAGE/usr/share/applications" "$STAGE/usr/share/metainfo" \
  "$STAGE/usr/share/icons/hicolor/scalable/apps" "$STAGE/usr/share/doc/$PKG_NAME"
install -m 755 "$BIN_DIR/$APP_BIN" "$LIBDIR/$APP_BIN"
install -m 755 "$BIN_DIR/$CLI_BIN" "$LIBDIR/$CLI_BIN"
install -m 644 "$PDFIUM/lib/libpdfium.so" "$LIBDIR/libpdfium.so"
EXEC="$PKG_NAME" render_template "$ROOT/packaging/linux/app.desktop.in" \
  "$STAGE/usr/share/applications/$APP_ID.desktop"
render_template "$ROOT/packaging/linux/metainfo.xml.in" \
  "$STAGE/usr/share/metainfo/$APP_ID.metainfo.xml"
cp "$ICON_SVG" "$STAGE/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"
if [[ -f "$ICON_PNG" ]]; then
  mkdir -p "$STAGE/usr/share/icons/hicolor/512x512/apps"
  cp "$ICON_PNG" "$STAGE/usr/share/icons/hicolor/512x512/apps/$APP_ID.png"
fi
copy_licences "$STAGE/usr/share/doc/$PKG_NAME" "$ROOT" "$PDFIUM"
[[ -f "$ROOT/README.md" ]] && cp "$ROOT/README.md" "$STAGE/usr/share/doc/$PKG_NAME/"

export STAGE
render_template "$ROOT/packaging/linux/nfpm.yaml.in" "$WORK/nfpm.yaml"
for packager in deb rpm archlinux; do
  nfpm package --config "$WORK/nfpm.yaml" --packager "$packager" --target "$OUT/"
done

# ---- portable tar.gz ------------------------------------------------------
TARDIR="$WORK/$PKG_NAME-$VERSION-linux-$ARCH"
mkdir -p "$TARDIR"
cp "$LIBDIR"/* "$TARDIR/"
cp "$STAGE/usr/share/applications/$APP_ID.desktop" "$TARDIR/"
sed -i "s|^Exec=.*|Exec=$APP_BIN %f|" "$TARDIR/$APP_ID.desktop"
cp "$ICON_SVG" "$TARDIR/$APP_ID.svg"
copy_licences "$TARDIR/licences" "$ROOT" "$PDFIUM"
cat > "$TARDIR/README.txt" <<TXT
$PRODUCT_NAME $VERSION for Linux ($ARCH)

Run ./$APP_BIN to start the app, or ./$APP_BIN file.pdf to open a file.
./$CLI_BIN is the command-line companion (info, render, text, search, edit).
libpdfium.so must stay in the same folder as the programs.

Website: $PRODUCT_HOMEPAGE
Source:  $PRODUCT_REPO
TXT
tar -C "$WORK" -czf "$OUT/$PKG_NAME-$VERSION-linux-$ARCH.tar.gz" "$(basename "$TARDIR")"

# ---- AppImage ---------------------------------------------------------------
if [[ -n "${APPIMAGETOOL:-}" ]]; then
  APPDIR="$WORK/AppDir"
  mkdir -p "$APPDIR/usr/bin"
  cp "$LIBDIR"/* "$APPDIR/usr/bin/"
  EXEC="$APP_BIN" render_template "$ROOT/packaging/linux/app.desktop.in" "$APPDIR/$APP_ID.desktop"
  mkdir -p "$APPDIR/usr/share/metainfo"
  # appimagetool checks the metainfo against the desktop file name
  cp "$STAGE/usr/share/metainfo/$APP_ID.metainfo.xml" "$APPDIR/usr/share/metainfo/$APP_ID.appdata.xml"
  if [[ -f "$ICON_PNG" ]]; then
    cp "$ICON_PNG" "$APPDIR/$APP_ID.png"
    cp "$ICON_PNG" "$APPDIR/.DirIcon"
  else
    cp "$ICON_SVG" "$APPDIR/$APP_ID.svg"
  fi
  cat > "$APPDIR/AppRun" <<SH
#!/bin/sh
HERE="\$(dirname "\$(readlink -f "\$0")")"
exec "\$HERE/usr/bin/$APP_BIN" "\$@"
SH
  chmod 755 "$APPDIR/AppRun"
  APPIMAGE_NAME="${PRODUCT_NAME// /_}-$VERSION-$ARCH.AppImage"
  ARCH="$ARCH" "$APPIMAGETOOL" --no-appstream "$APPDIR" "$OUT/$APPIMAGE_NAME"
fi

echo "Linux packages for $ARCH:"
ls -l "$OUT"
