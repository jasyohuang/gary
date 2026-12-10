#!/bin/sh
set -eu

REPO="jasyohuang/gary"
VERSION="${GARY_VERSION:-latest}"
TMP_DIR=""

cleanup() {
  if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
}
trap cleanup EXIT

OS_RAW="$(uname -s)"
case "$OS_RAW" in
  Darwin) OS="darwin" ;;
  Linux)  OS="linux" ;;
  *)
    echo "error: unsupported OS '$OS_RAW' (supported: macOS, Linux)" >&2
    exit 1
    ;;
esac

ARCH_RAW="$(uname -m)"
case "$ARCH_RAW" in
  arm64|aarch64) ARCH="arm64" ;;
  x86_64|amd64)  ARCH="x86_64" ;;
  *)
    echo "error: unsupported architecture '$ARCH_RAW' (supported: arm64, x86_64)" >&2
    exit 1
    ;;
esac

if ! command -v tar >/dev/null 2>&1; then
  echo "error: 'tar' is required on PATH" >&2
  exit 1
fi

ASSET="gary-${OS}-${ARCH}.tar.gz"
if [ "$VERSION" = "latest" ]; then
  URL="https://github.com/${REPO}/releases/latest/download/${ASSET}"
else
  URL="https://github.com/${REPO}/releases/download/${VERSION}/${ASSET}"
fi

TMP_DIR="$(mktemp -d)"
ARCHIVE="${TMP_DIR}/${ASSET}"

echo "Downloading ${ASSET} (${VERSION})..."
if command -v curl >/dev/null 2>&1; then
  if ! curl -fsSL "$URL" -o "$ARCHIVE"; then
    echo "error: failed to download ${URL}" >&2
    echo "Check available releases at: https://github.com/${REPO}/releases" >&2
    exit 1
  fi
elif command -v wget >/dev/null 2>&1; then
  if ! wget -qO "$ARCHIVE" "$URL"; then
    echo "error: failed to download ${URL}" >&2
    echo "Check available releases at: https://github.com/${REPO}/releases" >&2
    exit 1
  fi
else
  echo "error: 'curl' or 'wget' is required on PATH" >&2
  exit 1
fi

tar -xzf "$ARCHIVE" -C "$TMP_DIR"

if [ ! -f "${TMP_DIR}/gary" ]; then
  echo "error: release archive did not contain 'gary' binary" >&2
  exit 1
fi

chmod +x "${TMP_DIR}/gary"
"${TMP_DIR}/gary" install --add-to-path "$@"
