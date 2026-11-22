#!/bin/sh
set -eu
cd "$(dirname "$0")/.."

cargo build --release --target wasm32-unknown-unknown --features wasm

if [ -x target/tools/bin/wasm-bindgen ]; then
  bindgen=target/tools/bin/wasm-bindgen
else
  bindgen=wasm-bindgen
fi

rm -rf demo/pkg
"$bindgen" --target web --no-typescript --out-dir demo/pkg \
  target/wasm32-unknown-unknown/release/nodelinkviz.wasm

# wasm-bindgen names the module nodelinkviz_bg.wasm. Ship it as nodelinkviz.wasm,
# beside nodelinkviz.js, and point the loader's default URL at the new name.
mv demo/pkg/nodelinkviz_bg.wasm demo/pkg/nodelinkviz.wasm
before="new URL('nodelinkviz_bg.wasm', import.meta.url)"
after="new URL('nodelinkviz.wasm', import.meta.url)"
grep -qF "$before" demo/pkg/nodelinkviz.js || {
  echo "demo/pkg/nodelinkviz.js no longer loads nodelinkviz_bg.wasm by URL" >&2
  exit 1
}
sed "s|$before|$after|" demo/pkg/nodelinkviz.js > demo/pkg/nodelinkviz.js.tmp
mv demo/pkg/nodelinkviz.js.tmp demo/pkg/nodelinkviz.js

echo "Open demo/index.html from a local server, for example:"
echo "  python3 -m http.server -d demo 8731"
