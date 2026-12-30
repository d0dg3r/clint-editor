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
cp third_party/whisper/LICENSE.txt "$out/WHISPER-LICENSE.txt"
whisper_archive=$(grep -o 'whisper.cpp-[0-9.]*\.tar\.gz' xtask/src/main.rs | head -n1)
whisper_version=$(grep -o 'WHISPER_VERSION: &str = "[0-9.]*"' xtask/src/main.rs | grep -o '[0-9.]*')
sed -e "s|@ARCHIVE@|$whisper_archive|" -e "s|@VERSION@|$whisper_version|" packaging/WHISPER.txt >"$out/WHISPER.txt"
python=python3
command -v python3 >/dev/null || python=python
"$python" packaging/third_party_licenses.py "$out/THIRD_PARTY_LICENSES.txt"
