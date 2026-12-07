"""Find the parts nobody can see: inside a box, behind a plate, under a cover.

Run with Blender, which has a fast ray caster:

    Blender -b --python cull.py -- <raw dump .json> <output .json> [parts that move ...]

Rays come from 200 directions around the whole robot towards points of each part; a part
that no ray reaches first is listed as hidden. Parts whose name matches one of the given
patterns (the ones that move) are never listed: they show in other poses.
"""

import json
import math
import random
import re
import sys

from mathutils import Vector
from mathutils.bvhtree import BVHTree

args = sys.argv[sys.argv.index("--") + 1:]
raw_path, out_path, moving = args[0], args[1], args[2:]
leaves = json.load(open(raw_path))["leaves"]

verts, polys, owner = [], [], []
samples = []
for i, leaf in enumerate(leaves):
    points = []
    for face in leaf["faces"]:
        base = len(verts)
        verts.extend(face["p"])
        for t in face["t"]:
            polys.append((base + t[0], base + t[1], base + t[2]))
            owner.append(i)
        # sample the middles of triangles: vertices sit on edges shared with hidden faces
        for t in face["t"]:
            a, b, c = (Vector(face["p"][k]) for k in t)
            points.append((a + b + c) / 3)
    random.seed(i)
    samples.append(random.sample(points, min(len(points), 120)))

tree = BVHTree.FromPolygons([Vector(v) for v in verts], polys)

lo = Vector([min(v[k] for v in verts) for k in range(3)])
hi = Vector([max(v[k] for v in verts) for k in range(3)])
reach = (hi - lo).length * 2

directions = []
n = 200
for k in range(n):
    z = 1 - 2 * (k + 0.5) / n
    r = math.sqrt(1 - z * z)
    phi = k * math.pi * (3 - math.sqrt(5))
    directions.append(Vector((r * math.cos(phi), r * math.sin(phi), z)))

hidden = []
for i, leaf in enumerate(leaves):
    name = "/".join(leaf["path"][1:] + [leaf["label"]])
    if any(re.search(p, name) for p in moving):
        continue
    seen = False
    for point in samples[i]:
        for d in directions:
            hit = tree.ray_cast(point + d * reach, -d, reach * 1.01)
            if hit[2] is not None and owner[hit[2]] == i:
                seen = True
                break
        if seen:
            break
    if not seen:
        hidden.append(leaf["name"])
        print("hidden:", name)

json.dump(hidden, open(out_path, "w"))
print(f"{len(hidden)} of {len(leaves)} parts hidden")
