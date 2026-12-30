#!/bin/sh
# Stands in for whisper-cli: writes two fixed stretches and needs language detection.
of=""
language=""
model=""
while [ $# -gt 0 ]; do
    case "$1" in
        -of|--output-file) of=$2; shift 2 ;;
        -l|--language) language=$2; shift 2 ;;
        -m|--model) model=$2; shift 2 ;;
        *) shift ;;
    esac
done
if [ "$language" != "auto" ]; then
    echo "spoken language was not detected" >&2
    exit 1
fi
case "$model" in
    *ggml-base.en.bin*) echo "English-only model" >&2; exit 1 ;;
    *ggml-base.bin) ;;
    *) echo "multilingual base model missing" >&2; exit 1 ;;
esac
if [ -z "$of" ]; then
    echo "no output file" >&2
    exit 1
fi
cat > "${of}.json" <<'EOF'
{
  "transcription": [
    { "offsets": { "from": 0, "to": 800 }, "text": " Hello" },
    { "offsets": { "from": 800, "to": 2000 }, "text": " there" }
  ]
}
EOF
