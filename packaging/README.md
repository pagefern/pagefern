# Packaging and releases

Everything that turns the Cargo workspace into downloadable apps lives here,
and `.github/workflows/release.yml` runs it on GitHub's machines.

## Making a release

1. Set `version` under `[workspace.package]` in `Cargo.toml` (for example `0.2.0`) and commit.
2. Tag that commit with the same version and push the tag:

       git tag v0.2.0
       git push origin v0.2.0

   The workflow stops if the tag and `Cargo.toml` disagree. A tag with a
   hyphen, such as `v0.2.0-beta.1`, publishes a pre-release.
3. The Release workflow builds every package, smoke-tests the command-line
   tool against the bundled PDFium, and publishes a GitHub release with
   generated notes and `SHA256SUMS.txt`. Pushing the same tag again replaces
   the files on that release.

To build every package without publishing, open Actions > Release > Run
workflow. The files are kept as workflow artifacts for a few days.

## What each release contains

| Platform | Machines | Files |
|---|---|---|
| Windows | x86_64, ARM64 | `-setup.exe` installer (per-user, or for all users), `-portable.zip` |
| macOS 11+ | Apple silicon, Intel, universal | `.dmg`, `.zip` |
| Linux | x86_64, aarch64 | `.AppImage`, `.deb` (Debian, Ubuntu), `.rpm` (Fedora, RHEL, openSUSE), `.pkg.tar.zst` (Arch), portable `.tar.gz` |

Linux builds run on Ubuntu 22.04, so they need glibc 2.35 or newer.
Every package ships PDFium (bblanchon/pdfium-binaries, version in
`product.env`) next to the binaries, together with its licence.

## Files

- `product.env`: the product's name, package name, app id, descriptions,
  homepage and PDFium version. Every script and template reads it.
- `scripts/lib.sh`: shared shell helpers (load `product.env`, fill `@KEY@`
  templates, copy licences).
- `scripts/fetch-pdfium.sh`: downloads PDFium for one platform.
- `scripts/package-linux.sh`: builds the deb, rpm, Arch package and tar.gz
  with nfpm, and the AppImage when `APPIMAGETOOL` is set.
- `scripts/package-macos.sh`: builds the .app bundles, the universal binary,
  the dmg and zip; signs ad hoc, or with Developer ID and notarises when the
  secrets are set.
- `scripts/package-windows.ps1`: builds the portable zip and the Inno Setup
  installer; signs with signtool when a certificate is set.
- `linux/`: nfpm config, desktop entry and AppStream metainfo templates.
- `macos/`: Info.plist template and entitlements.
- `windows/installer.iss`: Inno Setup script. Its AppId is derived from
  `INSTALL_ID` in `product.env`, which never changes, so upgrades replace the
  earlier install.
- `icons/`: app icon sources. `make-assets.py` (needs Pillow) redraws the
  icon, the website's favicons and the social preview image in `docs/`.

## Building packages on your own machine

Linux (needs nfpm, and appimagetool for the AppImage):

    cargo build --release --locked -p pe-app -p pe-cli
    packaging/scripts/fetch-pdfium.sh pdfium-linux-x64 target/pdfium
    packaging/scripts/package-linux.sh 0.2.0 x86_64 target/release target/pdfium dist

macOS: build `aarch64-apple-darwin` and `x86_64-apple-darwin`, fetch
`pdfium-mac-arm64` and `pdfium-mac-x64`, then run `package-macos.sh` as the
workflow does. Windows: run `package-windows.ps1` from PowerShell after a
release build.

## Signing (optional)

With no secrets set, everything is built unsigned and macOS apps get an ad-hoc
signature. The download page tells people how to open unsigned apps. To sign,
add these under Settings > Secrets and variables > Actions:

| Secret | What it is |
|---|---|
| `MACOS_CERTIFICATE_P12_BASE64` | Developer ID Application certificate as a base64 .p12 |
| `MACOS_CERTIFICATE_PASSWORD` | its password |
| `MACOS_SIGN_IDENTITY` | for example `Developer ID Application: Name (TEAMID)` |
| `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD` | for notarisation (app-specific password) |
| `WINDOWS_CERTIFICATE_PFX_BASE64` | code-signing certificate as a base64 .pfx |
| `WINDOWS_CERTIFICATE_PASSWORD` | its password |

## Renaming the product

The product is called Pagefern. If it ever has to change:

1. Edit `PRODUCT_NAME`, `PKG_NAME` and the texts in `product.env`.
2. Edit `product_name` and `title` in `docs/_config.yml`.
3. Search `docs/` for the old name (page copy and FAQ) and replace it.
4. Change the copyright line in `LICENSE-MIT`.
5. Run `python3 packaging/icons/make-assets.py` so the social image shows the
   new name.

Keep the name clear of other companies' marks: no "Acrobat", "Adobe" or
lookalikes in the name, logo or domain.
