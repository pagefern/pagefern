#!/usr/bin/env bash
# Shared helpers for the packaging scripts. Source it, do not run it.

# Exports every KEY=value line of packaging/product.env.
load_product() {
  local file="${1:-$(dirname "${BASH_SOURCE[0]}")/../product.env}"
  local key value
  while IFS='=' read -r key value || [[ -n "$key" ]]; do
    [[ -z "$key" || "$key" == \#* ]] && continue
    value="${value%$'\r'}"
    export "$key=$value"
  done < "$file"
}

# Replaces @KEY@ placeholders in a template with exported variables.
render_template() {
  local src="$1" dst="$2"
  python3 - "$src" "$dst" <<'PY'
import os, re, sys
src, dst = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
def sub(m):
    key = m.group(1)
    if key not in os.environ:
        sys.exit(f"{src}: no value for @{key}@")
    return os.environ[key]
text = re.sub(r"@([A-Z][A-Z0-9_]*)@", sub, text)
open(dst, "w", encoding="utf-8").write(text)
PY
}

# Copies the licence files and Terms of Use of the project, and PDFium's licences, into $1.
copy_licences() {
  local dest="$1" repo="$2" pdfium="$3"
  mkdir -p "$dest/pdfium"
  for f in LICENSE LICENSE-MIT LICENSE-APACHE COPYING TERMS.md; do
    [[ -f "$repo/$f" ]] && cp "$repo/$f" "$dest/"
  done
  [[ -f "$pdfium/LICENSE" ]] && cp "$pdfium/LICENSE" "$dest/pdfium/"
  [[ -d "$pdfium/licenses" ]] && cp -R "$pdfium/licenses" "$dest/pdfium/"
  return 0
}
