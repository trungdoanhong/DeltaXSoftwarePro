#!/usr/bin/env python3
"""Turn the parts dumped by extract_step.py into the robot model the app draws (.glb).

Usage: python3 build_glb.py <model config .json> <work folder> <output .glb>

The work folder holds what the earlier steps wrote: <id>.raw.json (extract_step.py) and
<id>.hidden.json (cull.py). The config names the parts to leave out, how CAD axes map to the robot's
(X, Y, Z in mm, origin at the centre of the shoulder plane, Z up) and which parts move with
what. A config may name another in "extends" and change only what differs (the sizes of one
robot share one). The output holds one node per moving body, in the pose the CAD was drawn in, and in
the scene's extras the rig the app needs to pose it: the measured arm geometry, the arm
angles of the drawn pose, the ball joints of every rod and where every spring sits.

Positions are 16-bit and normals 8-bit (KHR_mesh_quantization), which three.js reads
without a decoder.
"""

import json
import math
import re
import struct
import sys
from pathlib import Path

import numpy as np

ARM_DIRECTIONS = [-90.0, 30.0, 150.0]  # degrees: arm 1 points to -Y, then 120° apart


def load(path):
    return json.loads(Path(path).read_text())


def load_config(path):
    """A model config, with the config it extends merged under it (one level of dicts deep)."""
    path = Path(path)
    cfg = load(path)
    base = cfg.pop("extends", None)
    if not base:
        return cfg
    merged = load_config(path.parent / base)
    for key, value in cfg.items():
        if isinstance(value, dict) and isinstance(merged.get(key), dict):
            merged[key] = {**merged[key], **value}
        else:
            merged[key] = value
    return merged


def moving_patterns(cfg):
    """The part patterns of everything that moves (cull.py never hides these)."""
    parts = cfg["parts"]
    keys = ["arm", "rod", "rodPart", "platform", "spring", "shaftUpper", "shaftLower"]
    return [p for k in keys for p in parts.get(k, [])]


def borrows(cfg):
    """The borrow specs of a config: "borrow" is one spec or a list of them."""
    spec = cfg.get("borrow") or []
    return spec if isinstance(spec, list) else [spec]


def borrow(cfg, work):
    """Add to <id>.raw.json the parts its CAD leaves out or gets wrong, taken from other files
    of the robot.

    cfg["borrow"] = one spec or a list of them: {"step": <STEP file name, next to the main
    one>, "parts": [patterns], "alignOn": [patterns], "turn": degrees}. build.sh dumps the
    file of spec i to <id>.borrow<i>.raw.json.

    Without "alignOn" both files must draw the robot in one frame: enough bodies must sit at
    the same place in both, or the build stops. With it, the other file may be another size
    of the robot: the parts that "alignOn" picks (the platform, the electrics box) must be the
    same in both, and the borrowed parts move with them: turned by "turn" degrees about the
    CAD's Z axis (when the other file has them a third of a turn round), then shifted so that
    the other file's aligned parts sit on this one's; most of those parts must then sit where
    this file has them, or the build stops. Runs before cull.py, so the borrowed parts hide
    what they cover. Running it again replaces what it added before.
    """
    specs = borrows(cfg)
    if not specs:
        return 0
    work = Path(work)
    raw_path = work / f"{cfg['id']}.raw.json"
    raw = load(raw_path)
    leaves = [leaf for leaf in raw["leaves"] if not leaf["name"].startswith("borrowed:")]
    ours = np.array([leaf["bb"] for leaf in leaves], dtype=float)
    added = 0

    def found(leaf, shift):
        bb = np.array(leaf["bb"], dtype=float) + np.concatenate([shift, shift])
        return np.abs(ours - bb).max(axis=1).min() < 0.6

    for index, spec in enumerate(specs):
        source = load(work / f"{cfg['id']}.borrow{index}.raw.json")["leaves"]
        turn = float(spec.get("turn", 0.0))
        if turn:
            source = [moved(leaf, np.zeros(3), turn) for leaf in source]
        shift = np.zeros(3)
        if spec.get("alignOn"):
            mine = [leaf for leaf in leaves if matches(spec["alignOn"], name_of(leaf))]
            theirs = [leaf for leaf in source if matches(spec["alignOn"], name_of(leaf))]
            if not mine or not theirs:
                raise SystemExit(f"borrow: alignOn picks {len(mine)} parts here and {len(theirs)} in {spec['step']}")

            def middle(group):
                bb = np.array([leaf["bb"] for leaf in group], dtype=float)
                return (bb[:, :3].min(axis=0) + bb[:, 3:].max(axis=0)) / 2

            shift = middle(mine) - middle(theirs)
            same = sum(found(leaf, shift) for leaf in theirs)
            if same < 0.8 * len(theirs):
                raise SystemExit(f"borrow: only {same} of the {len(theirs)} aligned parts of {spec['step']} match: not the same parts")
            print(f"    {spec['step']}: turned {turn:g}°, moved by {np.round(shift, 2).tolist()} mm; {same} of {len(theirs)} aligned parts match")
        else:
            shared = sum(found(leaf, shift) for leaf in source)
            if shared < 20:
                raise SystemExit(f"borrow: only {shared} bodies of {spec['step']} sit where the main file has them: not one frame")
        taken = [leaf for leaf in source if matches(spec["parts"], name_of(leaf))]
        if spec.get("alignOn"):
            taken = [moved(leaf, shift) for leaf in taken]
        leaves += [{**leaf, "name": f"borrowed:{leaf['name']}"} for leaf in taken]
        added += len(taken)
    raw["leaves"] = leaves
    raw_path.write_text(json.dumps(raw))
    return added


def moved(leaf, shift, turn=0.0):
    """A copy of a leaf turned by `turn` degrees about the CAD's Z axis, then moved by `shift`
    (CAD mm)."""
    a = math.radians(turn)
    cos, sin = math.cos(a), math.sin(a)

    def spin(points):
        points = np.array(points, dtype=float)
        if not turn:
            return points
        x, y = points[:, 0].copy(), points[:, 1].copy()
        points[:, 0], points[:, 1] = x * cos - y * sin, x * sin + y * cos
        return points

    def place(points):
        return (spin(points) + shift).round(3).tolist()

    faces = []
    for face in leaf["faces"]:
        out = {**face, "p": place(face["p"]) if face["p"] else face["p"]}
        if turn and face.get("n"):
            out["n"] = [spin([n])[0].round(4).tolist() if n is not None else None for n in face["n"]]
        faces.append(out)
    if turn:
        points = np.array([p for face in faces for p in face["p"]], dtype=float)
        bb = points.min(axis=0).tolist() + points.max(axis=0).tolist()
    else:
        bb = [v + shift[i % 3] for i, v in enumerate(leaf["bb"])]
    return {**leaf, "bb": bb, "faces": faces}


def name_of(leaf):
    return "/".join(leaf["path"][1:] + [leaf["label"]])


def matches(patterns, text):
    return any(re.search(p, text) for p in patterns)


def kept(cfg, leaves):
    """The parts the model is made of: those the config drops left out, and of a part the
    assembly holds twice in the same place, one copy. cull.py sees only these, so a part left
    out cannot hide one that stays."""
    drop = cfg["parts"].get("drop", [])
    out, seen = [], set()
    for leaf in leaves:
        key = (tuple(round(v, 1) for v in leaf["bb"]), sum(len(f["t"]) for f in leaf["faces"]))
        if key in seen or matches(drop, name_of(leaf)):
            continue
        seen.add(key)
        out.append(leaf)
    return out


class Frame:
    """CAD coordinates to robot coordinates."""

    def __init__(self, cfg):
        self.origin = np.array(cfg["origin"], dtype=float)
        # rows: robot X, Y, Z expressed in CAD axes
        self.rows = np.array(cfg["axes"], dtype=float)

    def point(self, p):
        return (np.asarray(p, dtype=float) - self.origin) @ self.rows.T

    def vector(self, v):
        return np.asarray(v, dtype=float) @ self.rows.T


def cluster(p, n, t, cell):
    """Merge the vertices in each `cell`-sized cube into one: far fewer triangles where a part
    has many small faces (threads, teeth), much the same shape where it has none."""
    keys = np.floor(p / cell).astype(np.int64)
    _, inverse = np.unique(keys, axis=0, return_inverse=True)
    inverse = inverse.reshape(-1)
    count = np.bincount(inverse)
    q = np.stack([np.bincount(inverse, weights=p[:, k]) / count for k in range(3)], axis=1)
    m = np.stack([np.bincount(inverse, weights=n[:, k]) for k in range(3)], axis=1)
    length = np.linalg.norm(m, axis=1, keepdims=True)
    length[length == 0] = 1.0
    t = inverse[t]
    t = t[(t[:, 0] != t[:, 1]) & (t[:, 1] != t[:, 2]) & (t[:, 0] != t[:, 2])]
    if len(t):
        t = t[np.unique(np.sort(t, axis=1), axis=0, return_index=True)[1]]
    return q, m / length, t


def leaf_mesh(leaf, frame, cell=None):
    """All faces of a leaf in the robot frame: list of (colour, positions, normals, triangles).
    With `cell` (mm), vertices closer than that are merged first (see cluster)."""
    out = []
    for face in leaf["faces"]:
        p = frame.point(np.array(face["p"], dtype=float))
        t = np.array(face["t"], dtype=np.int64)
        if len(t) == 0:
            continue
        # Geometric normals of the triangles, area weighted, as a fallback and a check.
        a, b, c = p[t[:, 0]], p[t[:, 1]], p[t[:, 2]]
        tri_n = np.cross(b - a, c - a)
        vert_geo = np.zeros_like(p)
        for k in range(3):
            np.add.at(vert_geo, t[:, k], tri_n)
        raw = face["n"]
        n = np.array([v if v is not None else [0.0, 0.0, 0.0] for v in raw], dtype=float)
        n = frame.vector(n)
        missing = np.linalg.norm(n, axis=1) < 0.5
        n[missing] = vert_geo[missing]
        # The surface normal may point inwards on a reversed face: follow the winding.
        if np.sum(np.einsum("ij,ij->i", n, vert_geo)) < 0:
            n = -n
        length = np.linalg.norm(n, axis=1, keepdims=True)
        length[length == 0] = 1.0
        n = n / length
        if cell:
            p, n, t = cluster(p, n, t, cell)
            if len(t) == 0:
                continue
        out.append((tuple(face["c"]), p, n, t))
    return out


def centre(leaf, frame):
    pts = [np.array(f["p"], dtype=float) for f in leaf["faces"] if f["p"]]
    if not pts:
        return np.zeros(3)
    allp = frame.point(np.concatenate(pts))
    return (allp.min(axis=0) + allp.max(axis=0)) / 2


def ball_centre(leaf, frame):
    """Centre of the ball of a ball stud: the spherical face that fits best, else the box centre."""
    best = None
    for face in leaf["faces"]:
        p = frame.point(np.array(face["p"], dtype=float))
        if len(p) < 12:
            continue
        # |x - c|^2 = r^2  ->  2 x.c + (r^2 - |c|^2) = |x|^2, least squares in c and the constant.
        a = np.hstack([2 * p, np.ones((len(p), 1))])
        sol = np.linalg.lstsq(a, (p * p).sum(axis=1), rcond=None)[0]
        c = sol[:3]
        r2 = sol[3] + c @ c
        if r2 <= 0:
            continue
        r = math.sqrt(r2)
        rms = float(np.sqrt(np.mean((np.linalg.norm(p - c, axis=1) - r) ** 2)))
        if 2 <= r <= 20 and rms < 0.02 * r and (best is None or len(p) > best[0]):
            best = (len(p), c)
    return best[1] if best is not None else centre(leaf, frame)


def arm_of(point):
    angle = math.degrees(math.atan2(point[1], point[0]))
    diffs = [abs((angle - d + 180) % 360 - 180) for d in ARM_DIRECTIONS]
    return int(np.argmin(diffs))


def material_for(colour, cfg, name=""):
    # By part name first ("partMaterials"): parts that share a CAD colour but not a look.
    for rule in cfg.get("partMaterials", []):
        if re.search(rule["match"], name):
            return next(m for m in cfg["materials"] if m["name"] == rule["use"])
    key = "%.3f,%.3f,%.3f" % colour
    for rule in cfg["materials"]:
        target = rule["match"]
        if all(abs(a - b) < 0.02 for a, b in zip(colour, target)):
            return rule
    return {"name": key, "colour": list(colour), "metal": 0.0, "rough": 0.55}


def main():
    np.seterr(all="ignore")  # numpy's matmul on macOS warns spuriously; results are checked below
    cfg_path, work, out = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
    cfg = load_config(cfg_path)
    raw = load(work / f"{cfg['id']}.raw.json")
    hidden = set()
    if (work / f"{cfg['id']}.hidden.json").exists():
        hidden = set(load(work / f"{cfg['id']}.hidden.json"))
    frame = Frame(cfg)
    leaves = kept(cfg, raw["leaves"])

    rules = cfg["parts"]
    elbow_balls, wrist_balls = [], []
    for leaf in leaves:
        name = name_of(leaf)
        at = ball_centre if cfg.get("ballFit") else centre
        if matches(rules["elbowBall"], name):
            elbow_balls.append(at(leaf, frame))
        if matches(rules["wristBall"], name):
            wrist_balls.append(at(leaf, frame))
    # Loose parts this close above the platform's joints, or lower, ride on the platform.
    below = None
    if "platformBelow" in cfg and wrist_balls:
        below = float(np.mean([b[2] for b in wrist_balls])) + cfg["platformBelow"]

    groups = {}  # node name -> list of leaves
    kinds = {}  # node name -> (kind, extra)
    dropped = len(raw["leaves"]) - len(leaves)
    loose = []  # parts that ride on the nearest rod (rod ends, pins)
    shaft_ends = {"top": [], "bottom": []}
    for leaf in leaves:
        name = name_of(leaf)
        c = centre(leaf, frame)
        if matches(rules.get("shaftTop", []), name):
            shaft_ends["top"].append(c)
        if matches(rules.get("shaftBottom", []), name):
            shaft_ends["bottom"].append(c)
        if matches(rules["platform"], name):
            node = "platform"
            kinds[node] = ("platform", None)
        elif matches(rules["arm"], name):
            node = f"arm:{arm_of(c)}"
            kinds.setdefault(node, ("arm", None))
        elif matches(rules["rod"], name):
            group = leaf["path"][-1] if len(leaf["path"]) > 1 else leaf["label"]
            node = f"rod:{group}"
            kinds.setdefault(node, ("rod", None))
        elif matches(rules.get("rodPart", []), name):
            loose.append(leaf)
            continue
        elif matches(rules["spring"], name):
            group = leaf["path"][-1] if len(leaf["path"]) > 1 else leaf["label"]
            node = f"spring:{group}"
            kinds.setdefault(node, ("spring", None))
        elif matches(rules.get("shaftUpper", []), name):
            node = "shaftUpper"
            kinds[node] = ("shaft", None)
        elif matches(rules.get("shaftLower", []), name):
            node = "shaftLower"
            kinds[node] = ("shaft", None)
        elif leaf["name"] in hidden:
            dropped += 1
            continue
        elif below is not None and c[2] < below:
            # A wrist hanging from the platform: its parts belong to an extra axis (axisU, axisV).
            axis = next((a for a in "vuw" if matches(rules.get(f"axis{a.upper()}", []), name)), None)
            node = f"axis-{axis}" if axis else "platform"
            kinds[node] = ("axisPart", axis) if axis else ("platform", None)
        else:
            node = "base"
            kinds[node] = ("base", None)
        groups.setdefault(node, []).append(leaf)

    # A rod end or pin rides on the rod whose axis passes nearest to it.
    rod_lines = {}
    for node, (kind, _) in kinds.items():
        if kind != "rod":
            continue
        p = np.concatenate([f[1] for l in groups[node] for f in leaf_mesh(l, frame)])
        c = p.mean(axis=0)
        d = np.linalg.svd(p - c)[2][0]
        rod_lines[node] = (c, d)
    for leaf in loose:
        c = centre(leaf, frame)

        def distance(node):
            o, d = rod_lines[node]
            v = c - o
            return float(np.linalg.norm(v - (v @ d) * d))

        groups[min(rod_lines, key=distance)].append(leaf)

    elbow_balls = np.array(elbow_balls)
    wrist_balls = np.array(wrist_balls)
    assert len(elbow_balls) == 6 and len(wrist_balls) == 6, (len(elbow_balls), len(wrist_balls))

    # ── measure the drawn pose ──
    shoulder_r = cfg["f"] * math.tan(math.radians(30)) / 2
    elbows = [[] for _ in range(3)]
    for b in elbow_balls:
        elbows[arm_of(b)].append(b)
    wrists = [[] for _ in range(3)]
    middle = wrist_balls.mean(axis=0)  # the platform may be drawn off the robot's axis
    for b in wrist_balls:
        wrists[arm_of(b - middle)].append(b)
    elbow_mid = [np.mean(e, axis=0) for e in elbows]
    wrist_mid = [np.mean(w, axis=0) for w in wrists]
    platform0 = np.mean(wrist_mid, axis=0)
    theta0, rf_measured = [], []
    for k in range(3):
        d = math.radians(ARM_DIRECTIONS[k])
        u = np.array([math.cos(d), math.sin(d), 0.0])
        horizontal = float(elbow_mid[k] @ u) - shoulder_r
        drop = -float(elbow_mid[k][2])
        theta0.append(math.degrees(math.atan2(drop, horizontal)))
        rf_measured.append(math.hypot(horizontal, drop))
    wrist_r = [float(np.linalg.norm((wrist_mid[k] - platform0)[:2])) for k in range(3)]
    e = float(np.mean(wrist_r)) * 2 / math.tan(math.radians(30))
    re_measured = []

    rods, springs, arms = [], [], []
    names = {}
    for node, (kind, _) in sorted(kinds.items()):
        if kind == "arm":
            c = np.mean([centre(l, frame) for l in groups[node]], axis=0)
            k = arm_of(c)
            names[node] = f"arm{k + 1}"
            arms.append({"node": names[node], "arm": k})
    for node, (kind, _) in sorted(kinds.items()):
        if kind == "rod":
            pts = np.concatenate([leaf_mesh(l, frame)[0][1] for l in groups[node]])
            c = (pts.min(axis=0) + pts.max(axis=0)) / 2
            top = min(elbow_balls, key=lambda b: np.linalg.norm(b - c) if b[2] > c[2] else 1e9)
            bottom = min(wrist_balls, key=lambda b: np.linalg.norm(b - c) if b[2] < c[2] else 1e9)
            k = arm_of(top)
            index = sum(1 for r in rods if r["arm"] == k)
            names[node] = f"rod{k + 1}{'ab'[index]}"
            re_measured.append(float(np.linalg.norm(top - bottom)))
            rods.append({"node": names[node], "arm": k, "top": top.round(3).tolist(), "bottom": bottom.round(3).tolist()})
        elif kind == "spring":
            c = np.mean([centre(l, frame) for l in groups[node]], axis=0)
            k = arm_of(c)
            line = wrist_mid[k] - elbow_mid[k]
            s = float((c - elbow_mid[k]) @ line / (line @ line))
            index = sum(1 for x in springs if x["arm"] == k)
            names[node] = f"spring{k + 1}{'abcdefgh'[index]}"
            springs.append({"node": names[node], "arm": k, "s": round(s, 4)})
    names["platform"] = "platform"
    names["base"] = "base"
    axis_parts = []
    for node, (kind, axis) in sorted(kinds.items()):
        if kind == "axisPart":
            names[node] = node
            axis_parts.append({"node": node, "axis": axis})
    shafts = []
    if "shaftUpper" in kinds:
        assert "shaftLower" in kinds and shaft_ends["top"] and shaft_ends["bottom"], "a shaft needs both halves and both joints"
        names["shaftUpper"], names["shaftLower"] = "shaft-upper", "shaft-lower"
        top = np.mean(shaft_ends["top"], axis=0)
        bottom = np.mean(shaft_ends["bottom"], axis=0)
        shafts.append({"upper": "shaft-upper", "lower": "shaft-lower", "top": top.round(3).tolist(), "bottom": bottom.round(3).tolist()})

    rig = {
        "geometry": {
            "f": cfg["f"],
            "e": round(e, 3),
            "rf": round(float(np.mean(rf_measured)), 3),
            "re": round(float(np.mean(re_measured)), 3),
        },
        "theta0": [round(t, 4) for t in theta0],
        "platform0": platform0.round(3).tolist(),
        "arms": arms,
        "rods": rods,
        "springs": springs,
    }
    if shafts:
        rig["shafts"] = shafts
    if axis_parts:
        rig["axisParts"] = axis_parts
    if "toolDrop" in cfg:
        rig["toolDrop"] = cfg["toolDrop"]

    # ── meshes: one per node, one primitive per material ──
    materials, mat_index = [], {}
    nodes_out = []
    total_tris = 0
    for node in ["base", "platform"] + sorted(k for k in kinds if k not in ("base", "platform")):
        if node not in groups:
            continue
        by_mat = {}
        for leaf in groups[node]:
            cell = next((r["cell"] for r in cfg.get("simplify", []) if re.search(r["match"], name_of(leaf))), None)
            for colour, p, n, t in leaf_mesh(leaf, frame, cell):
                mat = material_for(colour, cfg, name_of(leaf))
                if mat["name"] not in mat_index:
                    mat_index[mat["name"]] = len(materials)
                    materials.append(mat)
                by_mat.setdefault(mat["name"], []).append((p, n, t))
        prims = []
        for mname, parts in by_mat.items():
            offset = 0
            P, N, T = [], [], []
            for p, n, t in parts:
                P.append(p)
                N.append(n)
                T.append(t + offset)
                offset += len(p)
            P = np.concatenate(P)
            N = np.concatenate(N)
            T = np.concatenate(T)
            total_tris += len(T)
            prims.append((mat_index[mname], P, N, T))
        nodes_out.append((names[node], prims))

    for _, prims in nodes_out:
        for _, p, n, _ in prims:
            assert np.isfinite(p).all() and np.isfinite(n).all()
    write_glb(out, nodes_out, materials, rig)
    size = out.stat().st_size
    print(json.dumps(rig["geometry"]), "theta0", rig["theta0"], "platform0", rig["platform0"])
    print(f"rf per arm {np.round(rf_measured, 2)}, re per rod {np.round(re_measured, 2)}, wrist r {np.round(wrist_r, 2)}")
    print(f"{len(nodes_out)} nodes, {len(materials)} materials, {total_tris} triangles, {dropped} parts left out, {size / 1e6:.2f} MB")


def write_glb(path, nodes, materials, rig, key="deltaRig"):
    buf = bytearray()
    views, accessors, meshes, gl_nodes = [], [], [], []

    def add_view(data, target=None):
        while len(buf) % 4:
            buf.append(0)
        view = {"buffer": 0, "byteOffset": len(buf), "byteLength": len(data)}
        if target:
            view["target"] = target
        buf.extend(data)
        views.append(view)
        return len(views) - 1

    def add_accessor(view, ctype, count, atype, normalized=False, mn=None, mx=None):
        acc = {"bufferView": view, "componentType": ctype, "count": count, "type": atype}
        if normalized:
            acc["normalized"] = True
        if mn is not None:
            acc["min"], acc["max"] = mn, mx
        accessors.append(acc)
        return len(accessors) - 1

    scene_children = []
    for name, prims in nodes:
        # Quantise per node: one box for all its primitives, applied by a child node.
        allp = np.concatenate([p for _, p, _, _ in prims])
        lo, hi = allp.min(axis=0), allp.max(axis=0)
        scale = np.maximum(hi - lo, 1e-6) / 65535.0
        primitives = []
        for mat, p, n, t in prims:
            q = np.round((p - lo) / scale).clip(0, 65535).astype(np.uint16)
            q4 = np.zeros((len(q), 4), dtype=np.uint16)
            q4[:, :3] = q  # padded to 8 bytes: vertex attributes stay 4-byte aligned
            pv = add_view(q4.tobytes(), 34962)
            views[pv]["byteStride"] = 8
            pa = add_accessor(pv, 5123, len(q), "VEC3", mn=q.min(axis=0).tolist(), mx=q.max(axis=0).tolist())
            nq = np.round(n * 127).clip(-127, 127).astype(np.int8)
            n4 = np.zeros((len(nq), 4), dtype=np.int8)
            n4[:, :3] = nq
            nv = add_view(n4.tobytes(), 34962)
            views[nv]["byteStride"] = 4
            na = add_accessor(nv, 5120, len(nq), "VEC3", normalized=True)
            if len(p) < 65536:
                idx = t.astype(np.uint16).ravel()
                ia = add_accessor(add_view(idx.tobytes(), 34963), 5123, len(idx), "SCALAR")
            else:
                idx = t.astype(np.uint32).ravel()
                ia = add_accessor(add_view(idx.tobytes(), 34963), 5125, len(idx), "SCALAR")
            primitives.append({"attributes": {"POSITION": pa, "NORMAL": na}, "indices": ia, "material": mat})
        meshes.append({"name": name, "primitives": primitives})
        inner = {"name": f"{name}-mesh", "mesh": len(meshes) - 1, "translation": lo.tolist(), "scale": scale.tolist()}
        gl_nodes.append(inner)
        gl_nodes.append({"name": name, "children": [len(gl_nodes) - 1]})
        scene_children.append(len(gl_nodes) - 1)

    gl_materials = []
    for m in materials:
        r, g, b = m["colour"]
        gl_materials.append({
            "name": m["name"],
            "pbrMetallicRoughness": {
                "baseColorFactor": [r, g, b, 1.0],
                "metallicFactor": m.get("metal", 0.0),
                "roughnessFactor": m.get("rough", 0.55),
            },
        })

    gltf = {
        "asset": {"version": "2.0", "generator": "Delta X Software Pro build_glb.py"},
        "extensionsUsed": ["KHR_mesh_quantization"],
        "extensionsRequired": ["KHR_mesh_quantization"],
        "scene": 0,
        "scenes": [{"nodes": scene_children, "extras": {key: rig}}],
        "nodes": gl_nodes,
        "meshes": meshes,
        "materials": gl_materials,
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"byteLength": len(buf)}],
    }
    while len(buf) % 4:
        buf.append(0)
    gltf["buffers"][0]["byteLength"] = len(buf)
    js = json.dumps(gltf, separators=(",", ":")).encode()
    while len(js) % 4:
        js += b" "
    total = 12 + 8 + len(js) + 8 + len(buf)
    with open(path, "wb") as f:
        f.write(struct.pack("<III", 0x46546C67, 2, total))
        f.write(struct.pack("<II", len(js), 0x4E4F534A))
        f.write(js)
        f.write(struct.pack("<II", len(buf), 0x004E4942))
        f.write(buf)


if __name__ == "__main__":
    main()
