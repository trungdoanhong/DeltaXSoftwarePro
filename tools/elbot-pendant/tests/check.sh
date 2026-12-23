#!/bin/sh
set -eu
cd "$(dirname "$0")/../../.."
tmp=$(mktemp -d)
trap 'rm -f "$tmp/controller" "$tmp/keypad" "$tmp/touch"; rmdir "$tmp"' EXIT
dir=tools/elbot-pendant
cc -Wall -Werror -I"$dir/main" "$dir/main/touch.c" "$dir/tests/touch.c" -o "$tmp/touch"
"$tmp/touch"
cc -Wall -Werror -I"$dir/main" "$dir/main/keypad.c" "$dir/tests/keypad.c" -o "$tmp/keypad"
"$tmp/keypad"
json="${IDF_PATH:?Set IDF_PATH}/components/json/cJSON"
cc -Wall -Werror -I"$json" -I"$dir/main" "$json/cJSON.c" "$dir/main/control.c" "$dir/tests/controller.c" -lm -o "$tmp/controller"
DX_TEST_PENDANT="$tmp/controller" cargo test --offline --locked -p deltax-remote --test door pendant_controller -- --ignored --nocapture
