#!/usr/bin/env bash
# Writes the licences that every package has to contain into a folder.
# Usage: packaging/notices.sh FOLDER
set -euo pipefail
out=$(mkdir -p "$1" && cd "$1" && pwd)
cd "$(dirname "$0")/.."
cp LICENSE "$out/LICENSE.txt"
cp third_party/ffmpeg/LICENSE.txt "$out/FFMPEG-LICENSE.txt"
archive=$(cat third_party/ffmpeg/.archive)
release=$(grep -o 'autobuild-[0-9-]*' xtask/src/main.rs | head -n1)
sed -e "s|@ARCHIVE@|$archive|" -e "s|@RELEASE@|$release|" packaging/FFMPEG.txt >"$out/FFMPEG.txt"
python=python3
command -v python3 >/dev/null || python=python
"$python" packaging/third_party_licenses.py "$out/THIRD_PARTY_LICENSES.txt"
