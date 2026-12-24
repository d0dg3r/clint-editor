#!/bin/sh
# Stands in for a program that gives up, as with a full drive:
# lists an encoder and passes the trial, then fails while encoding.
case "$*" in
*-encoders*) echo ' V..... libx264' ;;
*lavfi*) ;;
*) echo 'No space left on device' >&2; exit 1 ;;
esac
