#!/usr/bin/env bash
# Build, check and test the SVG Coaster plugin, then zip it for Preferences > Plugins > Install.
# Usage: ./build.sh          (from Git Bash)
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
CLI="/c/Program Files/SolidCraft/solidcraft-cli.exe"

echo "== unit tests (svg coaster)"
(cd svg-coaster-src && cargo test --quiet)

echo "== build component"
(cd svg-coaster-src && cargo build --release --target wasm32-unknown-unknown --quiet)
wasm-tools component new svg-coaster-src/target/wasm32-unknown-unknown/release/svg_coaster.wasm \
  -o svg-coaster/svg-coaster.wasm

echo "== plugin check"
"$CLI" plugin check svg-coaster

echo "== plugin test"
"$CLI" plugin test svg-coaster --require-cases --out test-out

echo "== package"
rm -f svg-coaster.zip
(cd svg-coaster && python -c "import zipfile; z=zipfile.ZipFile('../svg-coaster.zip','w',zipfile.ZIP_DEFLATED); [z.write(f) for f in ['plugin.json','svg-coaster.wasm','icons/svg-coaster.svg']]; z.close()")
echo "built svg-coaster.zip"
