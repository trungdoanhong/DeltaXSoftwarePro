#!/bin/sh
# Make the 3D model of a robot from its STEP file.
#
#   scripts/models/build.sh <config .json> <STEP file> [work folder]
#
# Needs FreeCAD (reads the STEP with its colours) and Blender (finds hidden parts) in
# /Applications, and python3 with numpy. Writes src/features/robot3d/models/<id>.glb.
set -eu
export PYTHONDONTWRITEBYTECODE=1  # no __pycache__ next to the scripts
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
config=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
step=$2
work=${3:-${TMPDIR:-/tmp}/deltax-models}
mkdir -p "$work"
id=$(python3 -c 'import sys; sys.path.insert(0, sys.argv[1]); from build_glb import load_config; print(load_config(sys.argv[2])["id"])' "$here" "$config")
freecad=${FREECAD:-/Applications/FreeCAD.app/Contents/MacOS/FreeCAD}
blender=${BLENDER:-$(ls -d /Applications/Blender*.app 2>/dev/null | sort | tail -1)/Contents/MacOS/Blender}

python3 - "$here" "$config" "$step" "$work/$id.raw.json" > "$work/$id.extract.json" <<'PY'
import json, sys
sys.path.insert(0, sys.argv[1])
from build_glb import load_config
cfg = load_config(sys.argv[2])
print(json.dumps({**cfg["extract"], "step": sys.argv[3], "out": sys.argv[4]}))
PY
echo "1/3 reading $step"
DX_CFG="$work/$id.extract.json" QT_QPA_PLATFORM=offscreen "$freecad" "$here/extract_step.py" > "$work/$id.freecad.log" 2>&1 || true
tail -1 "$work/$id.raw.json.log" | grep -q '^OK$' || { cat "$work/$id.raw.json.log"; exit 1; }
# parts the CAD leaves out or gets wrong, taken from other files of the robot next to the main one
i=0
python3 -c 'import sys; sys.path.insert(0, sys.argv[1]); from build_glb import load_config, borrows; print("\n".join(spec["step"] for spec in borrows(load_config(sys.argv[2]))))' "$here" "$config" |
while IFS= read -r other; do
  [ -n "$other" ] || continue
  echo "    reading $other"
  python3 -c 'import json, sys; print(json.dumps({**json.load(open(sys.argv[1])), "step": sys.argv[2], "out": sys.argv[3]}))' \
    "$work/$id.extract.json" "$(dirname "$step")/$other" "$work/$id.borrow$i.raw.json" > "$work/$id.borrow$i.extract.json"
  DX_CFG="$work/$id.borrow$i.extract.json" QT_QPA_PLATFORM=offscreen "$freecad" "$here/extract_step.py" > "$work/$id.borrow$i.freecad.log" 2>&1 < /dev/null || true
  tail -1 "$work/$id.borrow$i.raw.json.log" | grep -q '^OK$' || { cat "$work/$id.borrow$i.raw.json.log"; exit 1; }
  i=$((i + 1))
done
python3 -c 'import sys; sys.path.insert(0, sys.argv[1]); from build_glb import load_config, borrow; n = borrow(load_config(sys.argv[2]), sys.argv[3]); n and print(f"    {n} parts borrowed")' "$here" "$config" "$work"
rm -rf "$here/__pycache__"  # FreeCAD's Python writes one next to extract_step.py all the same

echo "2/3 finding hidden parts"
# only the parts the model keeps: one the config drops must not hide one that stays
python3 -c 'import json, sys; sys.path.insert(0, sys.argv[1]); from build_glb import load_config, kept; raw = json.load(open(sys.argv[3])); print(json.dumps({**raw, "leaves": kept(load_config(sys.argv[2]), raw["leaves"])}))' \
  "$here" "$config" "$work/$id.raw.json" > "$work/$id.kept.raw.json"
moving=$(python3 -c 'import sys; sys.path.insert(0, sys.argv[1]); from build_glb import load_config, moving_patterns; print("\n".join(moving_patterns(load_config(sys.argv[2]))))' "$here" "$config")
# shellcheck disable=SC2086
(IFS='
'; "$blender" -b --python "$here/cull.py" -- "$work/$id.kept.raw.json" "$work/$id.hidden.json" $moving) | grep -E 'hidden$|parts hidden'

echo "3/3 building the model"
python3 "$here/build_glb.py" "$config" "$work" "$repo/src/features/robot3d/models/$id.glb"
