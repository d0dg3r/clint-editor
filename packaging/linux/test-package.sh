#!/usr/bin/env bash
# Installs a package in a throwaway container, exports a short film, opens the window once
# and removes the package again. Run it as root in debian, ubuntu, fedora or archlinux:
#   podman run --rm -v "$PWD:/clint:ro" debian:13 /clint/packaging/linux/test-package.sh /clint/dist/clint-….deb
set -euxo pipefail
file=$1
# Ubuntu and Arch containers leave /usr/share/doc out. The licences have to be installed.
case $file in
  *.deb)
    export DEBIAN_FRONTEND=noninteractive
    if [ -f /etc/dpkg/dpkg.cfg.d/excludes ]; then
      sed -i '\|^path-exclude=/usr/share/doc/\*$|d' /etc/dpkg/dpkg.cfg.d/excludes
    fi
    apt-get update -q
    apt-get install -qy --no-install-recommends "$file" mesa-vulkan-drivers xvfb xauth >/dev/null
    remove() { apt-get purge -qy clint; }
    ;;
  *.rpm)
    dnf install -qy --setopt=install_weak_deps=False "$file" mesa-vulkan-drivers xorg-x11-server-Xvfb xorg-x11-xauth
    remove() { dnf remove -qy clint; }
    ;;
  *.pkg.tar.zst)
    sed -i 's| usr/share/doc/\*||' /etc/pacman.conf
    pacman -Syu --noconfirm --noprogressbar vulkan-swrast xorg-server-xvfb xorg-xauth >/dev/null
    pacman -U --noconfirm --noprogressbar "$file"
    remove() { pacman -R --noconfirm clint; }
    ;;
  *) exit 2 ;;
esac

# No library may be missing, and FFmpeg has to be the one of the package.
ldd /usr/lib/clint/clint
if ldd /usr/lib/clint/clint | grep 'not found'; then exit 1; fi
if ldd /usr/lib/clint/clint | grep -E 'lib(av|sw)' | grep -v /usr/lib/clint/; then exit 1; fi

# Every package ships the Whisper program beside the app; the model is not in the package.
test -x /usr/lib/clint/whisper-cli
/usr/lib/clint/whisper-cli -h >/dev/null 2>&1
if find /usr/lib/clint /usr/share/doc/clint -name 'ggml*.bin' | grep -q .; then exit 1; fi
test -s /usr/share/doc/clint/WHISPER-LICENSE.txt
grep -q 'Copyright (c) 2023-2026 The ggml authors' /usr/share/doc/clint/WHISPER-LICENSE.txt

program=/usr/lib/clint/ffmpeg
[ -x $program ] || program=ffmpeg
work=$(mktemp -d)
$program -v error -f lavfi -i testsrc2=size=1280x720:rate=30 -f lavfi -i sine -t 2 \
  -c:v mpeg4 -q:v 4 -pix_fmt yuv420p -c:a aac "$work/clip.mp4"
clint --export "$work/film.mp4" "$work/clip.mp4"
$program -hide_banner -i "$work/film.mp4" -f null - 2>&1 | tee "$work/report"
grep -q 'Video: h264.*1920x1080' "$work/report"
grep -q 'Audio: aac' "$work/report"

CLINT_SOUND=off timeout 120 xvfb-run -a clint --measure "$work/clip.mp4"

remove
test ! -e /usr/lib/clint
test ! -e /usr/bin/clint
test -s "$work/film.mp4"
echo "PACKAGE OK: $(basename "$file")"
