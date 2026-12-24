#!/bin/sh
# Stands in for a machine without a graphics card that encodes: the encoders of graphics
# cards are listed, as always, but do not run. Everything else goes to the pinned program.
case "$*" in
*_nvenc* | *_qsv* | *_amf* | *_vaapi*) exit 1 ;;
esac
export LD_LIBRARY_PATH="$FFMPEG_DIR/lib"
exec "$FFMPEG_DIR/bin/ffmpeg" "$@"
