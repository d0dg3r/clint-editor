#!/bin/sh
# Stands in for whisper-cli. Keeps the recording it was given as heard.wav beside the model
# and writes says.json from there, or two short stretches.
of=""
model=""
file=""
args="$*"
while [ $# -gt 0 ]; do
    case "$1" in
        -of|--output-file) of=$2; shift 2 ;;
        -m|--model) model=$2; shift 2 ;;
        -f|--file) file=$2; shift 2 ;;
        *) shift ;;
    esac
done
here=$(dirname "$model")
echo "$args" > "$here/args"
cp "$file" "$here/heard.wav" || exit 1
if [ -f "$here/says.json" ]; then
    cp "$here/says.json" "${of}.json"
    exit 0
fi
cat > "${of}.json" <<'JSON'
{
  "transcription": [
    { "offsets": { "from": 0, "to": 800 }, "text": " Hello" },
    { "offsets": { "from": 800, "to": 2000 }, "text": " there" }
  ]
}
JSON
