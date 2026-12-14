#!/bin/sh
set -eu

# SDK 0.2.2 supports native anchors only. Until the next release, run the
# host suite against a pinned build of KitionAI/kition-sdk#8. Respect links
# to local builds, even when their package.json still says 0.2.2.
sdk=$(pnpm list @kition/sdk --json |
  node -p 'JSON.parse(require("node:fs").readFileSync(0))[0].dependencies["@kition/sdk"].version')
if [ "$sdk" = 0.2.2 ]; then
  revision=75cee4988c3167dc512c4304546f7f8bcd4ebb8f
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  mkdir -p "$tmp/kition-tessera" "$tmp/kit/web"
  ln -s "$PWD/node_modules/@kition/tessera" "$tmp/kition-tessera/packages"
  git init -q "$tmp/kition-sdk"
  (
    cd "$tmp/kition-sdk"
    for delay in 0 2 5; do
      sleep "$delay"
      git fetch -q --depth=1 --no-tags https://github.com/KitionAI/kition-sdk.git "$revision" && break
    done
    git checkout -q --detach "$revision"
    pnpm install --frozen-lockfile
    pnpm --filter @kition/sdk build
  )

  # The linked install rewrites its lockfile. Keep it and Vite's cache isolated.
  cp ../kit.json "$tmp/kit/"
  cp -R .pnpmfile.cjs package.json pnpm-lock.yaml tsconfig.json vite.config.ts *.html public src tests "$tmp/kit/web/"
  cd "$tmp/kit/web"
  unset KITION_SDK KITION_TESSERA
  KITION_LINK=1 pnpm install --prefer-offline --no-frozen-lockfile
  pnpm run typecheck
fi

test_file=$1
shift
node "$test_file" chromium "$@"
node "$test_file" webkit "$@"
