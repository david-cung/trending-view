#!/usr/bin/env bash
# Download the official yt-dlp release binary for this platform into ./binaries/
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/binaries"
mkdir -p "$OUT"
VERSION="${YTDLP_VERSION:-2026.11.23}"
BASE="https://github.com/yt-dlp/yt-dlp/releases/download/${VERSION}"

os="$(uname -s)"
arch="$(uname -m)"
case "$os-$arch" in
  Darwin-*) asset="yt-dlp_macos"; dest="yt-dlp" ;;
  Linux-aarch64|Linux-arm64) asset="yt-dlp_linux_aarch64"; dest="yt-dlp" ;;
  Linux-x86_64) asset="yt-dlp_linux"; dest="yt-dlp" ;;
  MINGW*|MSYS*|CYGWIN*|Windows*) asset="yt-dlp.exe"; dest="yt-dlp.exe" ;;
  *)
    echo "Unsupported platform: $os $arch" >&2
    exit 1
    ;;
esac

url="$BASE/$asset"
echo "Fetching $url"
curl -fsSL -o "$OUT/$dest" "$url"
chmod +x "$OUT/$dest"
shasum -a 256 "$OUT/$dest" | tee "$OUT/$dest.sha256"
"$OUT/$dest" --version
echo "Installed: $OUT/$dest"
echo "Set Settings → Extractor path to this file, or export YNH_YTDLP_PATH=$OUT/$dest"
