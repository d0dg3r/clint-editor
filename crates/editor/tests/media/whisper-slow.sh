#!/bin/sh
# Stands in for a whisper-cli that says how far it is and then takes very long.
for argument in "$@"; do
    [ "$argument" = "-h" ] && exit 0
done
echo "whisper_print_progress_callback: progress =  40%" >&2
exec sleep 60
