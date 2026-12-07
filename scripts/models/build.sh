#!/bin/sh
# Make the 3D model of a robot from its STEP file.
#
#   scripts/models/build.sh <config .json> <STEP file> [work folder]
#
# Needs FreeCAD (reads the STEP with its colours) and Blender (finds hidden parts) in
# /Applications, and python3 with numpy. Writes src/features/robot3d/models/<id>.glb.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
config=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
step=$2
work=${3:-${TMPDIR:-/tmp}/deltax-models}
mkdir -p "$work"
id=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["id"])' "$config")
freecad=${FREECAD:-/Applications/FreeCAD.app/Contents/MacOS/FreeCAD}
blender=${BLENDER:-$(ls -d /Applications/Blender*.app 2>/dev/null | sort | tail -1)/Contents/MacOS/Blender}

python3 - "$config" "$step" "$work/$id.raw.json" > "$work/$id.extract.json" <<'PY'
import json, sys
cfg = json.load(open(sys.argv[1]))
print(json.dumps({**cfg["extract"], "step": sys.argv[2], "out": sys.argv[3]}))
PY
echo "1/3 reading $step"
DX_CFG="$work/$id.extract.json" QT_QPA_PLATFORM=offscreen "$freecad" "$here/extract_step.py" > "$work/$id.freecad.log" 2>&1 || true
tail -1 "$work/$id.raw.json.log" | grep -q '^OK$' || { cat "$work/$id.raw.json.log"; exit 1; }

echo "2/3 finding hidden parts"
moving=$(python3 -c 'import json,sys; c=json.load(open(sys.argv[1]))["parts"]; print("\n".join(c["arm"]+c["rod"]+c.get("rodPart",[])+c["platform"]+c["spring"]))' "$config")
# shellcheck disable=SC2086
(IFS='
'; "$blender" -b --python "$here/cull.py" -- "$work/$id.raw.json" "$work/$id.hidden.json" $moving) | grep -E 'hidden$|parts hidden'

echo "3/3 building the model"
python3 "$here/build_glb.py" "$config" "$work" "$repo/src/features/robot3d/models/$id.glb"
