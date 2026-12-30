#!/usr/bin/env bash
# Builds the Linux packages for this computer's architecture into dist/.
#
#   packaging/linux/package.sh [--skip-build] [deb] [rpm] [arch] [flatpak]
#
# Without a format it builds all four. CLINT_VERSION overrides the version of Cargo.toml.
# Needs cmake and a C++ compiler for the Whisper program, patchelf, nfpm for deb, rpm and
# arch, flatpak-builder for flatpak.
# A package runs on systems whose glibc is at least as new as the one it was built with, so
# releases are built on an old Ubuntu (see .github/workflows/build.yml).
#
# Layout: /usr/lib/clint holds the app, its FFmpeg (LGPL, ADR 0003) and the Whisper program
# (MIT, ADR 0005), /usr/bin/clint points there. The ffmpeg program for the export comes from
# the system on Debian and Arch, where it has x264. Fedora's lacks H.264 and a Flatpak cannot
# reach the system's, so those two bring the LGPL one, which the app finds beside itself.
# Every package ships Whisper beside the app; the model is downloaded on first need.
# The structure follows the packaging scripts of Rusty Teams (MIT, (c) 2026 Daniel Däschle).
# shellcheck disable=SC2034 # fill() reads the variables by name
set -euo pipefail
umask 022
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
cd "$repo"
# shellcheck source=packaging/app.env
. packaging/app.env

build=1
formats=()
for argument in "$@"; do
  case $argument in
    --skip-build) build=0 ;;
    deb | rpm | arch | flatpak) formats+=("$argument") ;;
    *) sed -n '2,8p' "$0"; exit 2 ;;
  esac
done
[ ${#formats[@]} -gt 0 ] || formats=(deb rpm arch flatpak)

VERSION=$(packaging/version.sh)
DATE=$(date -u +%Y-%m-%d)
arch=$(uname -m)
case $arch in
  x86_64) NFPM_ARCH=amd64 ;;
  aarch64) NFPM_ARCH=arm64 ;;
  *) echo "unsupported architecture: $arch" >&2; exit 2 ;;
esac
target=${CARGO_TARGET_DIR:-$repo/target}
ffmpeg=$repo/third_party/ffmpeg
whisper=$repo/third_party/whisper/whisper-cli
work=$target/package
dist=$repo/dist
name=$PACKAGE-$VERSION-linux-$arch

if [ $build = 1 ]; then
  cargo xtask fetch-ffmpeg
  cargo xtask fetch-whisper
  cargo build --locked --release --package clint
fi
binary=$target/release/clint
[ -x "$binary" ] || { echo "$binary is missing" >&2; exit 1; }
[ -x "$whisper" ] || { echo "$whisper is missing: cargo xtask fetch-whisper" >&2; exit 1; }

# Fills in the @NAMES@ of a template.
fill() {
  local variable arguments=()
  for variable in APP_NAME PACKAGE APP_ID SUMMARY SUMMARY_DE PUBLISHER MAINTAINER HOMEPAGE \
    VERSION DATE NFPM_ARCH GLIBC ROOT; do
    arguments+=(-e "s|@$variable@|${!variable:-}|g")
  done
  sed "${arguments[@]}" "$1"
}

rm -rf "$work"
mkdir -p "$work" "$dist"
root=$work/root
lib=$root/usr/lib/$PACKAGE
share=$root/usr/share

# Copies FFmpeg libraries under the name the program asks for.
libraries() {
  local folder=$1 library
  shift
  for library in "$@"; do
    install -m755 "$(readlink -f "$ffmpeg/lib/lib$library.so")" \
      "$folder/$(readelf -d "$ffmpeg/lib/lib$library.so" | sed -n 's/.*(SONAME).*\[\(.*\)\]/\1/p')"
  done
}

install -Dm755 "$binary" "$lib/$PACKAGE"
strip "$lib/$PACKAGE"
# RPATH, not RUNPATH: it also applies to what the FFmpeg libraries load themselves.
patchelf --force-rpath --set-rpath "\$ORIGIN" "$lib/$PACKAGE"
libraries "$lib" avcodec avfilter avformat avutil swresample swscale
install -m755 "$whisper" "$lib/whisper-cli"
strip "$lib/whisper-cli"
mkdir -p "$root/usr/bin"
ln -s "../lib/$PACKAGE/$PACKAGE" "$root/usr/bin/$PACKAGE"

mkdir -p "$share/applications" "$share/metainfo" "$share/icons" "$share/mime/packages"
install -m644 assets/icons/clint.desktop "$share/applications/$PACKAGE.desktop"
cp -r assets/icons/hicolor "$share/icons/"
# Named after the app id, or Flatpak would not pass it on to the system.
install -m644 "$here/mime.xml" "$share/mime/packages/$APP_ID.xml"
fill "$here/metainfo.xml.in" >"$share/metainfo/$APP_ID.metainfo.xml"
packaging/notices.sh "$share/doc/$PACKAGE"
if command -v desktop-file-validate >/dev/null; then desktop-file-validate "$share/applications/$PACKAGE.desktop"; fi
if command -v appstreamcli >/dev/null; then appstreamcli validate --no-net "$share/metainfo/$APP_ID.metainfo.xml"; fi

GLIBC=$(objdump -T "$lib"/* | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -n1)
echo "$APP_NAME $VERSION for $arch needs glibc $GLIBC or newer"

# The same files plus the ffmpeg program.
full=$work/with-program/root
mkdir -p "$work/with-program"
cp -a "$root" "$full"
install -m755 "$ffmpeg/bin/ffmpeg" "$full/usr/lib/$PACKAGE/ffmpeg"
patchelf --force-rpath --set-rpath "\$ORIGIN" "$full/usr/lib/$PACKAGE/ffmpeg"
libraries "$full/usr/lib/$PACKAGE" avdevice

for format in "${formats[@]}"; do
  case $format in
    deb) ROOT=$root packager=deb file=$name.deb ;;
    rpm) ROOT=$full packager=rpm file=$name.rpm ;;
    arch) ROOT=$root packager=archlinux file=$name.pkg.tar.zst ;;
    flatpak)
      fill "$here/flatpak.yml.in" >"$work/with-program/$APP_ID.yml"
      flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
      flatpak-builder --user --install-deps-from=flathub --disable-rofiles-fuse --force-clean \
        --default-branch=stable --repo="$work/repo" --state-dir="$work/state" "$work/flatpak" "$work/with-program/$APP_ID.yml"
      flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
        "$work/repo" "$dist/$name.flatpak" "$APP_ID" stable
      continue
      ;;
  esac
  fill "$here/nfpm.yaml.in" >"$work/nfpm-$format.yaml"
  nfpm package --config "$work/nfpm-$format.yaml" --packager "$packager" --target "$dist/$file"
done
ls -lh "$dist"
