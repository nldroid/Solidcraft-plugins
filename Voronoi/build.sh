#!/usr/bin/env bash
# Build, check and test the Voronoi Holes plugin, then zip it for Preferences > Plugins > Install.
# Usage: ./build.sh          (from Git Bash)
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
CLI="/c/Program Files/SolidCraft/solidcraft-cli.exe"

echo "== unit tests (voronoi)"
(cd voronoi-holes-src && cargo test --quiet)

echo "== build component"
(cd voronoi-holes-src && cargo build --release --target wasm32-unknown-unknown --quiet)
wasm-tools component new voronoi-holes-src/target/wasm32-unknown-unknown/release/voronoi_holes.wasm \
  -o voronoi-holes/voronoi-holes.wasm

echo "== plugin check"
"$CLI" plugin check voronoi-holes

echo "== plugin test"
"$CLI" plugin test voronoi-holes --require-cases --out test-out

echo "== package"
rm -f voronoi-holes.zip
(cd voronoi-holes && python -c "import zipfile; z=zipfile.ZipFile('../voronoi-holes.zip','w',zipfile.ZIP_DEFLATED); [z.write(f) for f in ['plugin.json','voronoi-holes.wasm','icons/voronoi-holes.svg']]; z.close()")
echo "built voronoi-holes.zip"
