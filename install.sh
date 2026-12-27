#!/bin/sh
# Vernis verified one-command installer for macOS (arm64) & Linux (x86_64)
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/bary-lab/vernis/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/bary-lab/vernis/main/install.sh | sh -s -- --lite
#   VERNIS_INSTALL_DIR=/usr/local/bin curl -fsSL https://raw.githubusercontent.com/bary-lab/vernis/main/install.sh | sh

set -eu

REPO="bary-lab/vernis"
TIER="gpu"
VERSION="${VERNIS_VERSION:-}"
INSTALL_DIR="${VERNIS_INSTALL_DIR:-$HOME/.local/bin}"

usage() {
  cat <<'EOF'
Vernis Installer (macOS arm64 / Linux x86_64)

OPTIONS:
  --lite              Install CPU-only vernis-lite (~1.2 MiB, zero GPU deps)
  --gpu               Install GPU-accelerated vernis (~2.2 MiB, default)
  --version <vX.Y.Z>  Install a specific release tag (default: latest)
  --dir <PATH>        Installation directory (default: $VERNIS_INSTALL_DIR or ~/.local/bin)
  -h, --help          Show this help message
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --lite)
      TIER="lite"
      ;;
    --gpu)
      TIER="gpu"
      ;;
    --version)
      shift
      if [ "$#" -eq 0 ]; then
        echo "error: --version requires a tag argument (e.g. v4.3.0)" >&2
        exit 1
      fi
      VERSION="$1"
      ;;
    --dir)
      shift
      if [ "$#" -eq 0 ]; then
        echo "error: --dir requires a directory path" >&2
        exit 1
      fi
      INSTALL_DIR="$1"
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown option '$1' (run with --help)" >&2
      exit 1
      ;;
  esac
  shift
done

need_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "error: required command '$1' not found in PATH" >&2
    exit 1
  fi
}

need_cmd curl
need_cmd tar
need_cmd uname
need_cmd mktemp

OS="$(uname -s)"
ARCH="$(uname -m)"

case "${OS}:${ARCH}" in
  Darwin:arm64|Darwin:aarch64)
    TARGET="macos-arm64"
    ;;
  Linux:x86_64|Linux:amd64)
    TARGET="linux-x86_64"
    ;;
  *)
    echo "error: no prebuilt binary for ${OS} (${ARCH})." >&2
    echo "Build from source with Rust 1.85+: cargo install --git https://github.com/${REPO}" >&2
    exit 1
    ;;
esac

if [ -z "$VERSION" ]; then
  EFFECTIVE_URL="$(curl -fsSLI --retry 3 --retry-delay 1 -o /dev/null -w '%{url_effective}' "https://github.com/${REPO}/releases/latest" || true)"
  CANDIDATE="${EFFECTIVE_URL##*/}"
  case "$CANDIDATE" in
    v*)
      VERSION="$CANDIDATE"
      ;;
    *)
      VERSION="$(curl -fsSL --retry 3 --retry-delay 1 "https://api.github.com/repos/${REPO}/releases/latest" \
        | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' \
        | head -n 1)"
      ;;
  esac
fi

if [ -z "$VERSION" ]; then
  echo "error: failed to resolve latest Vernis release tag from GitHub" >&2
  exit 1
fi

case "$VERSION" in
  v*) ;;
  *) VERSION="v${VERSION}" ;;
esac

if [ "$TIER" = "lite" ]; then
  PREFIX="vernis-lite"
  INNER_BIN="vernis-lite"
else
  PREFIX="vernis"
  INNER_BIN="vernis"
fi

ARCHIVE="${PREFIX}-${VERSION}-${TARGET}.tar.gz"
BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"

TMP_DIR="$(mktemp -d)"
cleanup() {
  rm -rf "$TMP_DIR"
}
trap cleanup EXIT INT TERM

echo "Downloading ${ARCHIVE} (${VERSION} · ${TARGET})..."
curl -fsSL --retry 3 --retry-delay 1 "${BASE_URL}/${ARCHIVE}" -o "${TMP_DIR}/${ARCHIVE}"
curl -fsSL --retry 3 --retry-delay 1 "${BASE_URL}/SHA256SUMS.txt" -o "${TMP_DIR}/SHA256SUMS.txt"

EXPECTED_SHA="$(awk -v file="$ARCHIVE" '$2 == file || $2 == "*" file { print $1; exit }' "${TMP_DIR}/SHA256SUMS.txt")"
if [ -z "$EXPECTED_SHA" ]; then
  echo "error: checksum entry for '${ARCHIVE}' not found in SHA256SUMS.txt" >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  ACTUAL_SHA="$(sha256sum "${TMP_DIR}/${ARCHIVE}" | awk '{ print $1 }')"
elif command -v shasum >/dev/null 2>&1; then
  ACTUAL_SHA="$(shasum -a 256 "${TMP_DIR}/${ARCHIVE}" | awk '{ print $1 }')"
else
  echo "error: neither sha256sum nor shasum found to verify archive integrity" >&2
  exit 1
fi

if [ "$EXPECTED_SHA" != "$ACTUAL_SHA" ]; then
  echo "error: SHA-256 mismatch for ${ARCHIVE}!" >&2
  echo "  expected: ${EXPECTED_SHA}" >&2
  echo "  actual:   ${ACTUAL_SHA}" >&2
  exit 1
fi
echo "SHA-256 verified (${ACTUAL_SHA})."

tar -xzf "${TMP_DIR}/${ARCHIVE}" -C "$TMP_DIR"
EXTRACTED_BIN="${TMP_DIR}/${PREFIX}-${VERSION}-${TARGET}/${INNER_BIN}"
if [ ! -f "$EXTRACTED_BIN" ]; then
  echo "error: expected binary '${INNER_BIN}' missing from archive" >&2
  exit 1
fi

mkdir -p "$INSTALL_DIR"
cp "$EXTRACTED_BIN" "${INSTALL_DIR}/vernis"
chmod 755 "${INSTALL_DIR}/vernis"

echo "Installed to ${INSTALL_DIR}/vernis"
"${INSTALL_DIR}/vernis" --version

case ":${PATH}:" in
  *":${INSTALL_DIR}:"*) ;;
  *)
    echo ""
    echo "Note: ${INSTALL_DIR} is not currently in your PATH. Add this to your shell profile:"
    echo "  export PATH=\"${INSTALL_DIR}:\$PATH\""
    ;;
esac
