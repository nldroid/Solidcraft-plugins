#!/usr/bin/env bash
# Build, check and test the Snap Fit Pins plugin, then zip it for Preferences > Plugins > Install.
# Usage: ./build.sh          (from Git Bash)
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
CLI="/c/Program Files/SolidCraft/solidcraft-cli.exe"

echo "== unit tests (sizing)"
(cd snap-fit-pins-src && cargo test --quiet)

echo "== build component"
(cd snap-fit-pins-src && cargo build --release --target wasm32-unknown-unknown --quiet)
wasm-tools component new snap-fit-pins-src/target/wasm32-unknown-unknown/release/snap_fit_pins.wasm \
  -o snap-fit-pins/snap-fit-pins.wasm

echo "== plugin check"
"$CLI" plugin check snap-fit-pins

echo "== plugin test"
"$CLI" plugin test snap-fit-pins --require-cases --out test-out

echo "== package"
rm -f snap-fit-pins.zip
(cd snap-fit-pins && python -c "import zipfile; z=zipfile.ZipFile('../snap-fit-pins.zip','w',zipfile.ZIP_DEFLATED); [z.write(f) for f in ['plugin.json','snap-fit-pins.wasm','icons/snap-pin.svg']]; z.close()")
echo "built snap-fit-pins.zip"
