#!/bin/sh
# Copies the prototype to another Linux machine: ./notebook.sh <host>
# Start it there with: cd rust-movie-maker-prototype && MEDIA_DIR=media ./playback-prototype
cd "$(dirname "$0")" && cargo build --release &&
rsync -a --mkpath target/release/playback-prototype media "$1:rust-movie-maker-prototype/"
