#!/usr/bin/env bash
set -euo pipefail

IN_DIR="reference/tests"
OUT_DIR="reference/tests/out"
SR=44100
BIN="target/release/examples/render_midi"

mkdir -p "$OUT_DIR"

echo "==> Building render_midi (release)..."
cargo build --release -p zhudipm-dsp --example render_midi

shopt -s nullglob
files=("$IN_DIR"/*.mid "$IN_DIR"/*.midi)

if [ ${#files[@]} -eq 0 ]; then
    echo "No MIDI files found in $IN_DIR"
    exit 1
fi

for mid in "${files[@]}"; do
    base="$(basename "$mid")"
    stem="${base%.*}"
    out_wav="$OUT_DIR/${stem}.wav"
    echo "==> Rendering: $mid -> $out_wav"
    "$BIN" "$mid" "$out_wav" --sr "$SR"
done

echo "==> Done! Rendered ${#files[@]} file(s) to $OUT_DIR"
