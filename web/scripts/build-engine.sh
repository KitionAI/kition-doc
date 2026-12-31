#!/bin/sh
# Builds the Doc engine (bindings/wasm) to WebAssembly into public/engine, where the
# editor loads it from its own package. Needs wasm-pack.
set -eu
web="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(cd "$web/.." && pwd)"
if toolchain="$(rustc --print sysroot 2>/dev/null)" && [ -d "$toolchain/lib" ]; then
  export DYLD_FALLBACK_LIBRARY_PATH="$toolchain/lib${DYLD_FALLBACK_LIBRARY_PATH:+:$DYLD_FALLBACK_LIBRARY_PATH}"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo/target}"
cd "$repo"
# The engine is compiled as one piece (Cargo.toml's release profile, which the headless programs share, is
# not): code that many crates use is then in it once, which makes it smaller for the same speed.
export CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
wasm-pack build bindings/wasm --target web --release --no-typescript --out-dir "$web/public/engine"
rm -f "$web/public/engine/.gitignore" "$web/public/engine/package.json"
# A page opens a document with the first of the engine's three packs, and reads the others after it.
node "${KITION_BASE_DIR:-$repo/../kition-base}/tools/engine-packs.mjs" split --engine "$web/public/engine" --module kition_doc_kit --list "$web/engine-packs.json"
# The files the kit brings that are not in the engine (kit.json `resources`), and their lock, where a
# page reads them that no host keeps them for. The engine has one font compiled in and knows what the
# others hold (crates/support/fonts/src/to_come.rs): the editor gives it the file a document's text
# needs.
node "${KITION_BASE_DIR:-$repo/../kition-base}/tools/resources.mjs" folder --kit "$repo" --out "$web/public"
