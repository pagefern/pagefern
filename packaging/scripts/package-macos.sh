#!/usr/bin/env bash
# Builds the macOS release files from binaries compiled for both architectures:
#   <Name>-<version>-macos-arm64.dmg / .zip       Apple silicon
#   <Name>-<version>-macos-x86_64.dmg / .zip      Intel
#   <Name>-<version>-macos-universal.dmg / .zip   both, one download
#
# Usage: package-macos.sh <version> <arm64-bin-dir> <x86_64-bin-dir> \
#                         <pdfium-arm64-dir> <pdfium-x64-dir> <out-dir>
#
# Signing: when MACOS_SIGN_IDENTITY is set (a "Developer ID Application: ..."
# identity already in the keychain), the app is signed with the hardened
# runtime; when APPLE_ID, APPLE_TEAM_ID and APPLE_APP_PASSWORD are also set,
# each .dmg is notarised and stapled. Without them the app gets an ad-hoc
# signature, which Apple silicon needs to run at all.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
# shellcheck source=packaging/scripts/lib.sh
source "$HERE/lib.sh"
load_product "$ROOT/packaging/product.env"

VERSION="$1" ARM_BIN="$2" X64_BIN="$3" ARM_PDFIUM="$4" X64_PDFIUM="$5" OUT="$6"
export VERSION
# CFBundleShortVersionString must be numbers and dots only
export SHORT_VERSION="${VERSION%%-*}"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
NAME_FILE="${PRODUCT_NAME// /}"

sign() {
  local target="$1"
  if [[ -n "${MACOS_SIGN_IDENTITY:-}" ]]; then
    codesign --force --timestamp --options runtime \
      --entitlements "$ROOT/packaging/macos/entitlements.plist" \
      --sign "$MACOS_SIGN_IDENTITY" "$target"
  else
    codesign --force --sign - "$target"
  fi
}

build_variant() {
  local variant="$1"
  local stage="$WORK/$variant"
  local app="$stage/$PRODUCT_NAME.app"
  local macos="$app/Contents/MacOS"
  mkdir -p "$macos" "$app/Contents/Resources"

  for bin in "$APP_BIN" "$CLI_BIN"; do
    case "$variant" in
      arm64)     cp "$ARM_BIN/$bin" "$macos/$bin" ;;
      x86_64)    cp "$X64_BIN/$bin" "$macos/$bin" ;;
      universal) lipo -create "$ARM_BIN/$bin" "$X64_BIN/$bin" -output "$macos/$bin" ;;
    esac
    chmod 755 "$macos/$bin"
  done
  case "$variant" in
    arm64)     cp "$ARM_PDFIUM/lib/libpdfium.dylib" "$macos/" ;;
    x86_64)    cp "$X64_PDFIUM/lib/libpdfium.dylib" "$macos/" ;;
    universal) lipo -create "$ARM_PDFIUM/lib/libpdfium.dylib" "$X64_PDFIUM/lib/libpdfium.dylib" \
                 -output "$macos/libpdfium.dylib" ;;
  esac

  render_template "$ROOT/packaging/macos/Info.plist.in" "$app/Contents/Info.plist"
  printf 'APPL????' > "$app/Contents/PkgInfo"
  cp "$ROOT/packaging/icons/AppIcon.icns" "$app/Contents/Resources/AppIcon.icns"
  copy_licences "$app/Contents/Resources/licences" "$ROOT" "$ARM_PDFIUM"
  plutil -lint "$app/Contents/Info.plist"

  # Sign from the inside out: library, helper tool, then the bundle.
  sign "$macos/libpdfium.dylib"
  sign "$macos/$CLI_BIN"
  sign "$macos/$APP_BIN"
  sign "$app"
  codesign --verify --deep --strict --verbose=2 "$app"
  lipo -info "$macos/$APP_BIN"

  local base="$NAME_FILE-$VERSION-macos-$variant"
  ditto -c -k --sequesterRsrc --keepParent "$app" "$OUT/$base.zip"

  ln -s /Applications "$stage/Applications"
  hdiutil create -volname "$PRODUCT_NAME $VERSION" -srcfolder "$stage" \
    -fs HFS+ -format UDZO -ov "$OUT/$base.dmg"
  if [[ -n "${MACOS_SIGN_IDENTITY:-}" ]]; then
    codesign --force --timestamp --sign "$MACOS_SIGN_IDENTITY" "$OUT/$base.dmg"
    if [[ -n "${APPLE_ID:-}" && -n "${APPLE_TEAM_ID:-}" && -n "${APPLE_APP_PASSWORD:-}" ]]; then
      xcrun notarytool submit "$OUT/$base.dmg" --apple-id "$APPLE_ID" \
        --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD" --wait
      xcrun stapler staple "$OUT/$base.dmg"
    fi
  fi
}

for variant in arm64 x86_64 universal; do
  build_variant "$variant"
done
echo "macOS packages:"
ls -l "$OUT"
