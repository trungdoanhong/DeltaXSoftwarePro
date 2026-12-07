"""Dump every solid of a STEP assembly with its colours, as triangles in the CAD's frame.

Runs inside FreeCAD's GUI without a window (the colours of a STEP file are read only there):

    DX_CFG=<config .json> QT_QPA_PLATFORM=offscreen /Applications/FreeCAD.app/Contents/MacOS/FreeCAD extract_step.py

The config gives "step" (input), "out" (raw dump .json), the default "linear" (mm) and
"angular" (radians) deflection of the triangles, and "rules": a list of {"match": regex on
"<assembly path>/<part label>", "linear", "angular"} for parts that may be coarser (springs,
pulley teeth, small hardware). Writes "<out>.log" with the triangles of each part.
"""
import FreeCAD, FreeCADGui, ImportGui, MeshPart, Part, os, re, sys, json, traceback
cfg = json.load(open(os.environ["DX_CFG"]))
out_path = cfg["out"]
log = open(out_path + ".log", "w")
try:
    doc = FreeCAD.newDocument("m")
    ImportGui.insert(cfg["step"], "m")
    leaves = []
    for o in doc.Objects:
        if o.TypeId != "Part::Feature": continue
        s = o.Shape
        if s.isNull() or not s.Faces: continue
        path = []
        p = o
        while True:
            parents = [q for q in p.InList if q.TypeId == "App::Part"]
            if not parents: break
            p = parents[0]; path.insert(0, p.Label)
        g = o.getGlobalPlacement()
        shape = s.copy(); shape.Placement = g
        try:
            app = o.ViewObject.ShapeAppearance
            cols = [tuple(m.DiffuseColor[:3]) for m in app]
        except Exception:
            cols = [(0.7,0.7,0.7)]
        faces = []
        lin, ang = cfg["linear"], cfg["angular"]
        full = "/".join(path + [o.Label])
        for rule in cfg.get("rules", []):
            if re.search(rule["match"], full):
                lin, ang = rule["linear"], rule["angular"]
                break
        for i, f in enumerate(shape.Faces):
            c = cols[i] if len(cols) == len(shape.Faces) else cols[0]
            try:
                m = MeshPart.meshFromShape(Shape=f, LinearDeflection=lin, AngularDeflection=ang, Relative=False)
            except Exception as e:
                log.write(f"mesh fail {o.Label} face {i}: {e}\n"); continue
            pts, tris = m.Topology
            if not tris: continue
            # vertex normals from the surface, so curved faces shade smooth and edges stay crisp
            nrm = []
            for pnt in pts:
                try:
                    u, v = f.Surface.parameter(pnt)
                    n = f.normalAt(u, v)
                except Exception:
                    n = None
                nrm.append(n)
            faces.append({"c": [round(x,4) for x in c],
                          "p": [[round(q.x,3), round(q.y,3), round(q.z,3)] for q in pts],
                          "n": [[round(n.x,4), round(n.y,4), round(n.z,4)] if n is not None else None for n in nrm],
                          "t": [list(t) for t in tris]})
        bb = shape.BoundBox
        leaves.append({"label": o.Label, "name": o.Name, "path": path,
                       "bb": [bb.XMin,bb.YMin,bb.ZMin,bb.XMax,bb.YMax,bb.ZMax],
                       "faces": faces})
        log.write(f"{'/'.join(path+[o.Label])}: {sum(len(f['t']) for f in faces)} tris\n"); log.flush()
    json.dump({"leaves": leaves}, open(out_path, "w"))
    log.write("OK\n")
except Exception:
    log.write(traceback.format_exc())
log.close()
os._exit(0)
