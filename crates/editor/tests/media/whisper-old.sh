#!/bin/sh
# Stands in for a whisper-cli from before `-dtw`: an unknown argument gets the usage on
# stderr and exit 0, and nothing is written.
for argument in "$@"; do
    if [ "$argument" = "-dtw" ]; then
        echo "error: unknown argument: -dtw" >&2
        echo "usage: whisper-cli [options] file0 file1 ..." >&2
        exit 0
    fi
done
exec "$(dirname "$0")/whisper-heard.sh" "$@"
