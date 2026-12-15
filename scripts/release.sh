#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "Usage: $0 <version> [--no-push]" >&2
  echo "Example: $0 0.2.0" >&2
  echo "         $0 0.2.0 --no-push" >&2
}

VERSION=""
NO_PUSH=false

while [[ $# -gt 0 ]]; do
  case "$1" in
    --no-push)
      NO_PUSH=true
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    -*)
      echo "Error: unknown option '$1'" >&2
      usage
      exit 1
      ;;
    *)
      if [[ -n "$VERSION" ]]; then
        echo "Error: unexpected argument '$1'" >&2
        usage
        exit 1
      fi
      VERSION="$1"
      shift
      ;;
  esac
done

if [[ -z "$VERSION" || ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
  echo "Error: invalid or missing version '$VERSION' (expected semver like 0.2.0 or 0.2.0-beta.1)" >&2
  usage
  exit 1
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CARGO_BIN="$(command -v cargo || echo "$HOME/.cargo/bin/cargo")"
if [[ ! -x "$CARGO_BIN" ]]; then
  echo "Error: cargo binary not found in PATH or at $HOME/.cargo/bin/cargo" >&2
  exit 1
fi

if [[ -n "$(git -C "$ROOT" status --porcelain)" ]]; then
  echo "Error: working tree is not clean. Commit or stash your changes before releasing." >&2
  exit 1
fi

if git -C "$ROOT" rev-parse "v$VERSION" >/dev/null 2>&1; then
  echo "Error: git tag 'v$VERSION' already exists locally." >&2
  exit 1
fi

"$ROOT/scripts/bump-version.sh" "$VERSION"

npm --prefix "$ROOT" run check
npm --prefix "$ROOT" run build
"$CARGO_BIN" test --manifest-path "$ROOT/Cargo.toml" --workspace
node "$ROOT/scripts/generate-latest-json.mjs" --self-test

git -C "$ROOT" add \
  package.json \
  src-tauri/tauri.conf.json \
  src-tauri/Cargo.toml \
  crates/notes-core/Cargo.toml \
  crates/tauri-plugin-native/Cargo.toml \
  Cargo.lock

if ! git -C "$ROOT" diff --cached --quiet; then
  git -C "$ROOT" commit -m "chore(release): bump version to $VERSION"
else
  echo "Version files are already at $VERSION; skipping version-bump commit."
fi
git -C "$ROOT" tag -a "v$VERSION" -m "Notes P2P v$VERSION"

if [[ "$NO_PUSH" == false ]]; then
  git -C "$ROOT" push origin HEAD && git -C "$ROOT" push origin "v$VERSION"
  echo "Release v$VERSION pushed."
  echo "Actions:  https://github.com/mitiok2002/p2p-notes/actions"
  echo "Releases: https://github.com/mitiok2002/p2p-notes/releases"
else
  echo "Created commit and local tag v$VERSION (--no-push)."
  echo "When ready to publish, run:"
  echo "  git push origin HEAD && git push origin \"v$VERSION\""
fi
