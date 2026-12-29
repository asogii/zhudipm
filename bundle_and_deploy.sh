#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname -- "${BASH_SOURCE[0]}")"

echo "==> Building & bundling CLAP / VST3..."
cargo xtask bundle zhudipm-clap --release

echo "==> Building LV2..."
cargo build --release -p zhudipm-lv2

CLAP_DIR="$HOME/.clap"
VST3_DIR="$HOME/.vst3"
LV2_DIR="$HOME/.lv2/zhudipm.lv2"

mkdir -p "$CLAP_DIR" "$VST3_DIR"

echo "==> Deploying CLAP..."
cp -af target/bundled/zhudipm-clap.clap "$CLAP_DIR/"

echo "==> Deploying VST3..."
rm -rf "$VST3_DIR/zhudipm-clap.vst3"
cp -a target/bundled/zhudipm-clap.vst3 "$VST3_DIR/"

echo "==> Deploying LV2..."
rm -rf "$LV2_DIR"
mkdir -p "$LV2_DIR"
cp -a target/release/libzhudipm_lv2.so zhudipm-lv2/lv2/*.ttl "$LV2_DIR/"

echo "==> Done:"
echo "  CLAP: $CLAP_DIR/zhudipm-clap.clap"
echo "  VST3: $VST3_DIR/zhudipm-clap.vst3"
echo "  LV2:  $LV2_DIR"
