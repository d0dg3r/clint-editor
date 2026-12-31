#!/usr/bin/env bash
# Installs a Flatpak for the current user, exports a short film, opens the window once and
# removes the Flatpak again. Needs xvfb-run.
#   packaging/linux/test-flatpak.sh dist/clint-….flatpak
# FLATPAK_USER_DIR=some/folder keeps it away from the Flatpaks you use.
set -euxo pipefail
file=$1
cd "$(dirname "$0")/../.."
# shellcheck source=packaging/app.env
. packaging/app.env
# With a Wayland desktop around, --socket=fallback-x11 would keep the app off Xvfb.
unset WAYLAND_DISPLAY

flatpak install --user -y --noninteractive --reinstall "$file"
# In the home folder, because the app does not see the /tmp of the system.
work=$(mktemp -d "$HOME/clint-flatpak-test.XXXX")
trap 'rm -r "$work"' EXIT
root=$(flatpak info --user --show-location "$APP_ID")
test -x "$root/files/lib/$PACKAGE/whisper-cli"
# Without these two, the speech model cannot be downloaded.
flatpak info --user --show-permissions "$APP_ID" | grep -q '^shared=.*network'
flatpak run --user --command=curl "$APP_ID" --version >/dev/null
"$root/files/lib/$PACKAGE/whisper-cli" -h >/dev/null 2>&1
if find "$root/files" -name 'ggml*.bin' | grep -q .; then exit 1; fi
grep -q 'Copyright (c) 2023-2026 The ggml authors' "$root/files/share/doc/$PACKAGE/WHISPER-LICENSE.txt"
ffmpeg=(flatpak run --user "--command=/app/lib/$PACKAGE/ffmpeg" "$APP_ID")
"${ffmpeg[@]}" -v error -f lavfi -i testsrc2=size=1280x720:rate=30 -f lavfi -i sine -t 2 \
  -c:v mpeg4 -q:v 4 -pix_fmt yuv420p -c:a aac "$work/clip.mp4"
flatpak run --user "$APP_ID" --export "$work/film.mp4" "$work/clip.mp4"
"${ffmpeg[@]}" -hide_banner -i "$work/film.mp4" -f null - 2>&1 | tee "$work/report"
grep -q 'Video: h264.*1920x1080' "$work/report"
grep -q 'Audio: aac' "$work/report"
timeout 120 xvfb-run -a flatpak run --user --nodevice=dri --env=CLINT_SOUND=off "$APP_ID" --measure "$work/clip.mp4"
flatpak uninstall --user -y --noninteractive "$APP_ID"
test -s "$work/film.mp4"
echo "PACKAGE OK: $(basename "$file")"
