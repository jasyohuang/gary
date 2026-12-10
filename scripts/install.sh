#!/bin/sh
set -eu

REPO_URL="${GARY_REPO_URL:-https://github.com/jasyohuang/gary.git}"
TMP_DIR=""

cleanup() {
  if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
}
trap cleanup EXIT

if ! command -v cargo >/dev/null 2>&1; then
  echo "error: Rust/Cargo is required (install via https://rustup.rs)" >&2
  exit 1
fi

if ! command -v git >/dev/null 2>&1; then
  echo "error: git is required on PATH" >&2
  exit 1
fi

if [ -f "Cargo.toml" ] && grep -q 'name = "gary-helper"' Cargo.toml 2>/dev/null; then
  BUILD_DIR="$(pwd)"
else
  TMP_DIR="$(mktemp -d)"
  echo "Cloning G.A.R.Y. from $REPO_URL..."
  git clone --depth 1 "$REPO_URL" "$TMP_DIR/gary"
  BUILD_DIR="$TMP_DIR/gary"
fi

echo "Building release binary..."
(cd "$BUILD_DIR" && cargo build --release)

echo "Installing gary into ~/.local/bin..."
"$BUILD_DIR/target/release/gary" install --add-to-path "$@"
