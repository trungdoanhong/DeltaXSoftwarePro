"""Make the 3D model of a six-joint arm from its URDF description (Elbot).

    python3 scripts/models/build_urdf.py scripts/models/elbot.json <description folder>

The folder is the robot's description package (`elbot_s5_description`): `urdf/<name>.urdf`
and the binary STL meshes it names under `meshes/visual/`. Writes
`src/features/robot3d/models/<id>.glb`: one node per link, each drawn where the URDF's zero
pose puts it, in the robot's frame (mm, Z up). The rig in the scene's extras (`armRig`)
gives, for every joint, the point and axis it turns about in that pose and the angle the
firmware gives it there, so `src/features/robot3d/armRig.ts` can pose the model from the
robot's joint angles.

The URDF's zero pose is the CAD's, not the robot's: which way each joint turns and its angle
in the drawn pose are found by matching the URDF's tool point to the firmware's kinematics
(the config's Denavit-Hartenberg table) over many poses; the config gives the turn of the CAD
frame and the signs, the build finds the angles and stops when the two disagree by more
than `tolerance` mm.

Needs python3 with numpy. Nothing is downloaded.
"""

import json
import math
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_glb import write_glb  # noqa: E402


def rot(axis, angle):
    axis = np.asarray(axis, dtype=float)
    axis = axis / np.linalg.norm(axis)
    x, y, z = axis
    c, s = math.cos(angle), math.sin(angle)
    t = 1 - c
    return np.array([
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ])


def read_urdf(path):
    root = ET.parse(path).getroot()
    links = {}
    for link in root.findall("link"):
        visuals = []
        for visual in link.findall("visual"):
            mesh = visual.find("geometry/mesh")
            colour = visual.find("material/color")
            if mesh is None:
                continue
            if visual.find("origin") is not None:
                raise SystemExit(f"{link.get('name')}: visual origins are not supported")
            rgba = [float(v) for v in colour.get("rgba").split()] if colour is not None else [0.7, 0.7, 0.7, 1]
            visuals.append((mesh.get("filename"), tuple(rgba[:3])))
        links[link.get("name")] = visuals
    joints = []
    for joint in root.findall("joint"):
        origin = joint.find("origin")
        xyz = [float(v) for v in origin.get("xyz").split()]
        rpy = [float(v) for v in (origin.get("rpy") or "0 0 0").split()]
        if any(abs(v) > 1e-9 for v in rpy):
            raise SystemExit(f"{joint.get('name')}: rotated joint frames are not supported")
        axis = joint.find("axis")
        joints.append({
            "name": joint.get("name"),
            "type": joint.get("type"),
            "parent": joint.find("parent").get("link"),
            "child": joint.find("child").get("link"),
            "xyz": np.array(xyz) * 1000.0,
            "axis": np.array([float(v) for v in axis.get("xyz").split()]) if axis is not None else None,
        })
    return links, joints


def chain(joints):
    """The joints from the base to the tool, in order."""
    by_parent = {j["parent"]: j for j in joints}
    children = {j["child"] for j in joints}
    base = next(j["parent"] for j in joints if j["parent"] not in children)
    out, link = [], base
    while link in by_parent:
        j = by_parent[link]
        out.append(j)
        link = j["child"]
    return base, out


def read_stl(path):
    data = path.read_bytes()
    count = int.from_bytes(data[80:84], "little")
    if len(data) != 84 + 50 * count:
        raise SystemExit(f"{path}: not a binary STL")
    rec = np.frombuffer(data, dtype=np.dtype([("n", "<f4", 3), ("v", "<f4", (3, 3)), ("a", "<u2")]), count=count, offset=84)
    return rec["v"].astype(float) * 1000.0


def simplify(tris, cell):
    """Snap every corner to the middle of the corners in its `cell`-sized cube and leave out
    the triangles that fold to a line: far fewer triangles where the CAD has many small faces
    (threads, fillets, lettering), much the same shape elsewhere."""
    corners = tris.reshape(-1, 3)
    keys = np.floor(corners / cell).astype(np.int64)
    _, inverse = np.unique(keys, axis=0, return_inverse=True)
    inverse = inverse.reshape(-1)
    count = np.bincount(inverse)
    middle = np.stack([np.bincount(inverse, weights=corners[:, k]) / count for k in range(3)], axis=1)
    ids = inverse.reshape(-1, 3)
    keep = (ids[:, 0] != ids[:, 1]) & (ids[:, 1] != ids[:, 2]) & (ids[:, 0] != ids[:, 2])
    ids = ids[keep]
    ids = ids[np.unique(np.sort(ids, axis=1), axis=0, return_index=True)[1]]
    return middle[ids]


def smooth_mesh(tris, crease_deg, cell):
    """Indexed positions, normals and triangles of a triangle soup: corners at one point
    share a normal where their faces meet at less than `crease_deg`."""
    a, b, c = tris[:, 0], tris[:, 1], tris[:, 2]
    face_n = np.cross(b - a, c - a)
    area = np.linalg.norm(face_n, axis=1)
    keep = area > 1e-9
    tris, face_n, area = tris[keep], face_n[keep], area[keep]
    unit = face_n / area[:, None]
    corners = tris.reshape(-1, 3)
    keys = np.round(corners / cell).astype(np.int64)
    _, pid = np.unique(keys, axis=0, return_inverse=True)
    pid = pid.reshape(-1)
    face_of = np.repeat(np.arange(len(tris)), 3)
    summed = np.zeros((pid.max() + 1, 3))
    np.add.at(summed, pid, face_n[face_of])
    s = summed[pid]
    s_len = np.linalg.norm(s, axis=1)
    s_len[s_len == 0] = 1.0
    s = s / s_len[:, None]
    own = unit[face_of]
    sharp = np.einsum("ij,ij->i", s, own) < math.cos(math.radians(crease_deg))
    normal = np.where(sharp[:, None], own, s)
    # One vertex per point and (rounded) normal.
    nkey = np.round(normal * 64).astype(np.int64)
    vkey = np.concatenate([pid[:, None], nkey], axis=1)
    _, first, vid = np.unique(vkey, axis=0, return_index=True, return_inverse=True)
    vid = vid.reshape(-1)
    positions = corners[first]
    normals = normal[first]
    normals /= np.maximum(np.linalg.norm(normals, axis=1, keepdims=True), 1e-12)
    return positions, normals, vid.reshape(-1, 3)


def material(colour, cfg):
    for rule in cfg["materials"]:
        if all(abs(a - b) < 0.02 for a, b in zip(colour, rule["match"])):
            return rule
    return {"name": "%.3f,%.3f,%.3f" % colour, "colour": list(colour), "metal": 0.0, "rough": 0.5}


def main():
    np.seterr(all="ignore")
    cfg_path, folder = Path(sys.argv[1]), Path(sys.argv[2])
    cfg = json.loads(cfg_path.read_text())
    repo = Path(__file__).resolve().parents[2]
    out = repo / "src/features/robot3d/models" / f"{cfg['id']}.glb"
    urdf = next(folder.glob("urdf/*.urdf"))
    links, joints = read_urdf(urdf)
    base, moving = chain(joints)
    turn = rot([0, 0, 1], math.radians(cfg["turn"]))

    # ── where each joint turns in the drawn pose, in the robot's frame ──
    revolute = [j for j in moving if j["type"] == "revolute"]
    if len(revolute) != 6:
        raise SystemExit(f"expected six revolute joints, found {len(revolute)}")
    point = np.zeros(3)
    pivots, axes = [], []
    tool = None
    for j in moving:
        point = point + j["xyz"]
        if j["type"] == "revolute":
            pivots.append(turn @ point)
            axes.append(turn @ (j["axis"] / np.linalg.norm(j["axis"])))
    tool = turn @ point
    signs = cfg["signs"]

    def urdf_tool(q_fw, zero):
        """Tool point of the drawn model posed at firmware angles `q_fw` (degrees)."""
        m = np.eye(3)
        o = np.zeros(3)
        for k in range(6):
            # About the joint's pivot and axis as the joints before it moved them.
            p = m @ pivots[k] + o
            m_new = rot(m @ axes[k], math.radians(signs[k] * (q_fw[k] - zero[k]))) @ m
            o = p - m_new @ pivots[k]
            m = m_new
        return m @ tool + o, m

    dh = cfg["dh"]

    def firmware_tool(q):
        r = rot([0, 0, 1], math.radians(dh["baseTurn"]))
        p = np.zeros(3)
        for i in range(6):
            th = math.radians(dh["direction"][i] * q[i] + dh["offset"][i])
            al = math.radians(dh["alpha"][i])
            ct, st, ca, sa = math.cos(th), math.sin(th), math.cos(al), math.sin(al)
            p = p + r @ np.array([dh["a"][i] * ct, dh["a"][i] * st, dh["d"][i]])
            r = r @ np.array([[ct, -st * ca, st * sa], [st, ct * ca, -ct * sa], [0, sa, ca]])
        return p, r @ np.array(dh["tool"])

    rng = np.random.default_rng(1)
    samples = [rng.uniform(-60, 60, 6) for _ in range(40)]
    zero = np.array(cfg["zero"], dtype=float)

    def residual(z):
        return np.concatenate([firmware_tool(q)[0] - urdf_tool(q, z)[0] for q in samples])

    for _ in range(30):
        r = residual(zero)
        jac = np.zeros((len(r), 6))
        for k in range(6):
            d = np.zeros(6)
            d[k] = 1e-4
            jac[:, k] = (residual(zero + d) - r) / 1e-4
        step = np.linalg.lstsq(jac, -r, rcond=None)[0]
        zero = zero + np.clip(step, -10, 10)
        if np.abs(step).max() < 1e-7:
            break
    # The last joint turns the tool about its own axis: its point says nothing of it, so its
    # angle is found from the tool's turn.
    errors = []
    spins = []
    for q in samples:
        p_fw, r_fw = firmware_tool(q)
        p_ur, m = urdf_tool(q, zero)
        errors.append(np.linalg.norm(p_fw - p_ur))
        spins.append((m @ np.array(cfg["toolTurn"])).T @ r_fw)
    if min(s[2, 2] for s in spins) < 0.999:
        raise SystemExit("the tool's axis in the model is not the firmware's: check toolTurn")
    spin = np.mean([math.degrees(math.atan2(s[1, 0], s[0, 0])) for s in spins])
    zero[5] -= signs[5] * spin
    # Checked again with the last joint's angle found.
    for q in samples:
        _, m = urdf_tool(q, zero)
        left = (m @ np.array(cfg["toolTurn"])).T @ firmware_tool(q)[1]
        if abs(math.degrees(math.atan2(left[1, 0], left[0, 0]))) > 0.5:
            raise SystemExit("the tool's turn in the model is not the firmware's")
    worst = max(errors)
    rms = math.sqrt(np.mean(np.square(errors)))
    print(f"joint angles of the drawn pose {np.round(zero, 3).tolist()}, tool point off by {rms:.2f} mm rms, {worst:.2f} mm at most, tool turn {spin:.2f}°")
    if worst > cfg["tolerance"]:
        raise SystemExit(f"the model and the firmware disagree by {worst:.2f} mm")
    rig = {
        "joints": [
            {
                "node": cfg["nodes"][k + 1],
                "pivot": np.round(pivots[k], 3).tolist(),
                "axis": np.round(signs[k] * axes[k], 6).tolist(),
                "zero": round(float(zero[k]), 3),
            }
            for k in range(6)
        ],
        "tool": np.round(tool, 3).tolist(),
    }

    # ── meshes: one node per link, one primitive per material ──
    order = [base] + [j["child"] for j in moving if j["type"] == "revolute"]
    # Each link's meshes are drawn in its own frame, which starts where its joint is (the
    # URDF's joint frames are not turned): moved there, they show the drawn pose.
    at = {base: np.zeros(3)}
    for j in moving:
        at[j["child"]] = at[j["parent"]] + j["xyz"]
    materials, mat_index, nodes = [], {}, []
    total = 0
    for k, link in enumerate(order):
        by_mat = {}
        for filename, colour in links[link]:
            path = folder / re.sub(r"^package://[^/]+/", "", filename)
            tris = (read_stl(path) + at[link]) @ turn.T
            mat = material(colour, cfg)
            by_mat.setdefault(mat["name"], (mat, []))[1].append(tris)
        prims = []
        for name, (mat, parts) in by_mat.items():
            if name not in mat_index:
                mat_index[name] = len(materials)
                materials.append(mat)
            soup = np.concatenate(parts)
            if cfg.get("simplify"):
                soup = simplify(soup, cfg["simplify"])
            p, n, t = smooth_mesh(soup, cfg["crease"], cfg["weld"])
            total += len(t)
            prims.append((mat_index[name], p, n, t))
        nodes.append((cfg["nodes"][k], prims))
    write_glb(out, nodes, materials, rig, key="armRig")
    print(f"{len(nodes)} nodes, {len(materials)} materials, {total} triangles, {out.stat().st_size / 1e6:.2f} MB")


if __name__ == "__main__":
    main()
