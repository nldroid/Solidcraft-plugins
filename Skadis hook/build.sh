#!/usr/bin/env bash
# Build, check and test the SKÅDIS Hooks plugin, then zip it for Preferences > Plugins > Install.
# Usage: ./build.sh          (from Git Bash)
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
CLI="/c/Program Files/SolidCraft/solidcraft-cli.exe"

echo "== unit tests (fit)"
(cd skadis-hooks-src && cargo test --quiet)

echo "== build component"
(cd skadis-hooks-src && cargo build --release --target wasm32-unknown-unknown --quiet)
wasm-tools component new skadis-hooks-src/target/wasm32-unknown-unknown/release/skadis_hooks.wasm \
  -o skadis-hooks/skadis-hooks.wasm

echo "== plugin check"
"$CLI" plugin check skadis-hooks

echo "== plugin test"
"$CLI" plugin test skadis-hooks --require-cases --out test-out

echo "== package"
rm -f skadis-hooks.zip
(cd skadis-hooks && python -c "import zipfile; z=zipfile.ZipFile('../skadis-hooks.zip','w',zipfile.ZIP_DEFLATED); [z.write(f) for f in ['plugin.json','skadis-hooks.wasm','icons/skadis-hooks.svg']]; z.close()")
echo "built skadis-hooks.zip"
