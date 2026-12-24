#!/bin/sh
# Stands in for a graphics card that passes the trial of one picture and then cannot open its
# encoder, for example because its memory filled up meanwhile. Everything else goes to the
# pinned program.
case "$*" in
*-encoders*) echo ' V..... h264_nvenc'; echo ' V..... libopenh264'; exit 0 ;;
*lavfi*_nvenc*) exit 0 ;;
*_nvenc*) echo 'No capable devices found' >&2; exit 1 ;;
esac
export LD_LIBRARY_PATH="$FFMPEG_DIR/lib"
exec "$FFMPEG_DIR/bin/ffmpeg" "$@"
