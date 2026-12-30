#!/bin/sh
# Build a self-contained Raspberry Pi installer, using only the local npm cache.
set -eu
cd "$(dirname "$0")"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
npm install --prefix "$stage" --offline --ignore-scripts --no-save --no-audit --no-fund \
    libsodium@0.7.16 libsodium-wrappers@0.7.16 >&2
out="$stage/deltax-wifi"
mkdir "$out"
cp index.html portal.js portal.css guard.nft dnsmasq.conf portal.py manager.py deltax-wifi.service install.sh test_setup.py "$out/"
cp "$stage/node_modules/libsodium/dist/modules/libsodium.js" "$out/sodium.js"
cp "$stage/node_modules/libsodium-wrappers/dist/modules/libsodium-wrappers.js" "$out/sodium-wrappers.js"
cp "$stage/node_modules/libsodium/LICENSE" "$out/libsodium.LICENSE"
cp "$stage/node_modules/libsodium-wrappers/LICENSE" "$out/wrappers.LICENSE"
(cd "$out" && shasum -a 256 ./* > SHA256SUMS)
COPYFILE_DISABLE=1 tar -C "$stage" -czf - deltax-wifi
