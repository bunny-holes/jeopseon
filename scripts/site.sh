#!/usr/bin/env bash
# Adapted from bunny-holes/saseon, scripts/site.sh. With deploy, send the checked pages to jeopseon.xiyo.dev.
set -euo pipefail
cd "$(dirname "$0")/.."

pnpm --dir site install --frozen-lockfile
pnpm --dir site check
pnpm --dir site build

rm -rf target/site
mkdir -p target/site
cp -R site/build/. target/site/
for font in @fontsource/chakra-petch @fontsource-variable/inter-tight @fontsource-variable/jetbrains-mono; do
  cp "site/node_modules/$font/LICENSE" "target/site/${font##*/}-LICENSE.txt"
done

if [ "${1-}" = deploy ]; then
  vpx wrangler@4 deploy
fi
