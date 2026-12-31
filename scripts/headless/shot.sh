#!/usr/bin/env bash
# Runs the built app on a private X server with a private D-Bus session and takes pictures
# of its window, without touching the real desktop and without sound. Linux only.
#
# Usage: scripts/headless/shot.sh <output-folder> [command ...]
#   Commands run in order:  click X Y  (inside the window) | key NAME | shot NAME
#                           menu X Y  (click with the right mouse button)
#                           down X Y, move X Y, up  (drag with the mouse held)
#                           add  (the button that adds files, top left)
#                           sleep N | scheme (flip light and dark)
#   PORTAL_FILES=/a:/b      what the file dialog returns, one entry per dialog in turn;
#                           /a,/b chooses several files in one dialog
#   PORTAL_SAVE=/a.clint    what the save dialog returns
#   DATA_HOME=/folder       where the app keeps its data (default: below the output folder,
#                           never the user's own); set it to continue an earlier run
#   PORTAL_SCHEME=1|2       dark (default) or light
#   APP_LANG=de_DE.UTF-8    system language of the app
#   APP_BIN=path            another build than target/debug/clint
#   APP_ARGS="--measure a"  arguments for the app
#   CLINT_SOUND=on          lets the app use the sound device; off otherwise
# Needs Xvfb, xdotool, ImageMagick, dbus-daemon, python-dbus and python-gobject.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
app=${APP_BIN:-$here/../../target/debug/clint}
out=$(mkdir -p "$1" && cd "$1" && pwd)
shift

# Private: X sockets aside, nothing of the real session is reachable from the app.
runtime=$(mktemp -d "$out/runtime.XXXX")
pids=()
cleanup() {
  for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
  wait 2>/dev/null || true
  rm -rf "$runtime"
}
trap cleanup EXIT

exec 3>"$runtime/display"
Xvfb -displayfd 3 -screen 0 1280x900x24 -nolisten tcp >"$out/xvfb.log" 2>&1 &
pids+=($!)
for _ in $(seq 50); do [ -s "$runtime/display" ] && break; sleep 0.1; done
display=":$(cat "$runtime/display")"

# --fork would hide the daemon's id from us, so run it as a child.
env -u DISPLAY -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$runtime" \
  dbus-daemon --config-file="$here/bus.conf" --nofork --print-address=4 4>"$runtime/bus" &
pids+=($!)
for _ in $(seq 50); do [ -s "$runtime/bus" ] && break; sleep 0.1; done
bus=$(head -n1 "$runtime/bus")

DBUS_SESSION_BUS_ADDRESS=$bus PORTAL_SCHEME=${PORTAL_SCHEME:-1} \
  python3 -I "$here/fake_portal.py" >"$out/portal.log" 2>&1 &
portal=$!
pids+=("$portal")
sleep 1

language=${APP_LANG:-de_DE.UTF-8}
env -u WAYLAND_DISPLAY DISPLAY="$display" XDG_RUNTIME_DIR="$runtime" \
  DBUS_SESSION_BUS_ADDRESS="$bus" XDG_DATA_HOME="${DATA_HOME:-$out/data}" LANG="$language" LC_ALL="$language" \
  CLINT_SOUND="${CLINT_SOUND:-off}" "$app" ${APP_ARGS:-} >"$out/app.log" 2>&1 &
application=$!
pids+=("$application")

export DISPLAY=$display
window=
for _ in $(seq 100); do
  window=$(xdotool search --onlyvisible --pid "$application" 2>/dev/null | head -n1) && [ -n "$window" ] && break
  sleep 0.1
done
[ -n "$window" ] || { echo "no window" >&2; cat "$out/app.log" >&2; exit 1; }
sleep 2
eval "$(xdotool getwindowgeometry --shell "$window")"
left=$X top=$Y

shot() { import -window "$window" "$out/$1.png"; }
click() { xdotool mousemove $((left + $1)) $((top + $2)) sleep 0.2 click 1; }
menu() { xdotool mousemove $((left + $1)) $((top + $2)) sleep 0.2 click 3; }
down() { xdotool mousemove $((left + $1)) $((top + $2)) sleep 0.2 mousedown 1; }
# Arrives in two steps, so that a drag sees the mouse move.
move() { xdotool mousemove $((left + $1 - 8)) $((top + $2)) sleep 0.1 mousemove $((left + $1)) $((top + $2)); }
up() { xdotool mouseup 1; }
add() { click 80 28; sleep 5; }
key() { xdotool windowfocus --sync "$window" key "$1"; }
scheme() { kill -USR1 "$portal"; }

for command in "$@"; do
  # shellcheck disable=SC2086 # the command is split into its words on purpose
  $command
  sleep 0.5
done
# The files of the libraries the app really loaded.
if [ -r "/proc/$application/maps" ]; then
  grep -oE '/[^ ]*/lib(av|sw)[^ ]*' "/proc/$application/maps" | sort -u >"$out/ffmpeg-loaded.txt" || true
fi
