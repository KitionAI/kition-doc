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
wasm-pack build bindings/wasm --target web --release --no-typescript --out-dir "$web/public/engine"
rm -f "$web/public/engine/.gitignore" "$web/public/engine/package.json"
# The engine has one font compiled in and knows what the others hold
# (crates/support/fonts/src/to_come.rs): the editor gives it the file a document's text needs. The
# kit's own fonts come from the repository, the others from the kition-fonts checkout next to it, or
# KITION_FONTS_DIR; each with its licence.
rm -rf "$web/public/resources/fonts"
mkdir -p "$web/public/resources/fonts"
cp "$repo"/assets/fonts/*.ttf "$repo"/assets/fonts/OFL-*.txt "$web/public/resources/fonts/"
rm "$web/public/resources/fonts/SourceSans3-Regular.ttf"
shared="${KITION_FONTS_DIR:-$repo/../kition-fonts}/fonts"
# $1: a font in the checkout; $2: its licence there; $3: the licence's name here; $4: what is lost without it.
copy() {
  if [ -f "$shared/$1" ]; then
    cp "$shared/$1" "$web/public/resources/fonts/"
    cp "$shared/$2" "$web/public/resources/fonts/$3"
  else
    echo "warning: no $1 in the kition-fonts checkout at $shared; $4" >&2
  fi
}
copy droid-sans-fallback/DroidSansFallbackFull.ttf droid-sans-fallback/NOTICE DroidSansFallback-NOTICE.txt "Chinese text will show as boxes"
# Korean: Droid Sans Fallback has almost no Hangul.
copy nanum-gothic/NanumGothic-Regular.ttf nanum-gothic/OFL.txt nanum-gothic-OFL.txt "Korean text will show as boxes"
# Open, metric-compatible stand-ins for Calibri, Cambria, Arial, Times New Roman and Courier New
# (open decision F1): text set in those fonts breaks into the lines Word breaks it into.
for f in carlito/Carlito-Regular carlito/Carlito-Bold carlito/Carlito-Italic carlito/Carlito-BoldItalic \
  caladea/Caladea-Regular caladea/Caladea-Bold caladea/Caladea-Italic caladea/Caladea-BoldItalic \
  arimo/Arimo-Variable arimo/Arimo-Italic-Variable tinos/Tinos-Regular tinos/Tinos-Bold \
  tinos/Tinos-Italic cousine/Cousine-Regular; do
  copy "$f.ttf" "${f%%/*}/OFL.txt" "${f%%/*}-OFL.txt" "its documents' text will reflow"
done
