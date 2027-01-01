#!/bin/sh
# Only for this branch's runs on GitHub, and gone before it lands on main: the editor and the engine
# are built with the commit of Kition Base below, which has the packs, and not with the published one.
set -eu
[ -n "${GITHUB_ACTIONS:-}" ] || exit 0
commit=82c0c55fbb12a6eb7f116116a1d644427b480b9b
web="$(cd "$(dirname "$0")/.." && pwd)"
base="$(cd "$web/../../kition-base" && pwd)"
git config --global --add safe.directory "$base"
git -C "$base" fetch --quiet --depth 1 origin "$commit"
git -C "$base" checkout --quiet --detach "$commit"
(cd "$base/../kition-tessera" && pnpm install --frozen-lockfile)
(cd "$base" && pnpm install --frozen-lockfile && node tools/build-sdk.mjs base)
installed="$(cd "$web/node_modules/@kition/base" && pwd -P)"
rm -r "$installed/dist"
cp -R "$base/packages/base/dist" "$installed/dist"
echo "Kition Base at $commit"
