#!/usr/bin/env bash
# Bump the workspace version, commit, tag and push a release.
#
#   scripts/release.sh patch|minor|major   next version from Cargo.toml
#   scripts/release.sh 0.5.0               a version you name
#   scripts/release.sh 0.4.0 --retag       redo a tag whose release failed
#
# Run it from a clean checkout of main. The tag push starts the release workflow.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

arg="${1:-}"
retag="no"
[ "${2:-}" = "--retag" ] && retag="yes"

if [ -z "$arg" ]; then
  sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//'
  exit 1
fi

# Only tracked files count; untracked ones (like a downloaded PDFium) never go in the release commit.
dirty="$(git status --porcelain --untracked-files=no)"
if [ -n "$dirty" ]; then
  echo "Error: these files have uncommitted changes. Commit or stash them first:" >&2
  echo "$dirty" >&2
  exit 1
fi

branch="$(git rev-parse --abbrev-ref HEAD)"
if [ "$branch" != "main" ]; then
  echo "Error: releases are made from main, and you are on $branch." >&2
  exit 1
fi

# The version line under [workspace.package] in Cargo.toml.
current="$(awk '/^\[workspace\.package\]/{w=1;next} /^\[/{w=0} w && /^version *=/{gsub(/[" ]/,"",$0); sub(/version=/,"",$0); print; exit}' Cargo.toml)"
if [ -z "$current" ]; then
  echo "Error: no version found under [workspace.package] in Cargo.toml." >&2
  exit 1
fi

IFS=. read -r major minor patch <<<"$current"
case "$arg" in
  patch) new="$major.$minor.$((patch + 1))" ;;
  minor) new="$major.$((minor + 1)).0" ;;
  major) new="$((major + 1)).0.0" ;;
  *)
    if ! [[ "$arg" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
      echo "Error: give patch, minor, major or a version like 0.5.0." >&2
      exit 1
    fi
    new="$arg"
    ;;
esac
tag="v$new"

if [ "$new" = "$current" ] && [ "$retag" = "no" ]; then
  echo "Error: Cargo.toml is already at $new. Add --retag to redo $tag." >&2
  exit 1
fi

if git rev-parse -q --verify "refs/tags/$tag" >/dev/null || git ls-remote --exit-code --tags origin "$tag" >/dev/null 2>&1; then
  if [ "$retag" = "no" ]; then
    echo "Error: tag $tag already exists. Add --retag to replace it." >&2
    exit 1
  fi
  echo "Removing the old $tag tag"
  git tag -d "$tag" >/dev/null 2>&1 || true
  git push origin ":refs/tags/$tag" >/dev/null 2>&1 || true
fi

if [ "$new" != "$current" ]; then
  echo "Version $current -> $new"
  # Cargo.toml: only the version line inside [workspace.package].
  perl -0pi -e 's/(\[workspace\.package\][^\[]*?\nversion\s*=\s*")[^"]+(")/${1}'"$new"'${2}/s' Cargo.toml
  # Cargo.lock: the workspace crates (pe-*), so --locked builds still pass.
  perl -0pi -e 's/(name = "pe-[a-z0-9-]+"\nversion = ")\Q'"$current"'\E(")/${1}'"$new"'${2}/g' Cargo.lock
  if command -v cargo >/dev/null 2>&1 && ! cargo metadata --locked --format-version 1 >/dev/null 2>&1; then
    echo "Warning: cargo could not check Cargo.lock, so the release build may still ask to update it." >&2
  fi
  git add Cargo.toml Cargo.lock
  git commit -m "Release $tag"
fi

git tag -a "$tag" -m "Pagefern $new"
git push origin main
git push origin "$tag"
echo "Pushed $tag. The release workflow is building it now."
