# Robot models for the 3D view

The 3D view of the Workspace panel draws each robot from a model made from its CAD. These
scripts turn a STEP file into `src/features/robot3d/models/<profile id>.glb`:

```bash
scripts/models/build.sh scripts/models/delta-x-2.json "<path>/Delta X 2 robot.STEP"
scripts/models/build.sh scripts/models/delta-x-3.json "<path>/Delta X 3 Preview (3).STEP"
```

They need FreeCAD and Blender in `/Applications` and `python3` with numpy. Nothing is
downloaded.

1. `extract_step.py` (FreeCAD, without a window) reads every solid of the assembly with its
   colours and cuts it into triangles: finer on large curved parts, coarser on springs,
   pulley teeth and small hardware (the `extract` rules of the config).
2. `cull.py` (Blender) casts rays from 200 directions and leaves out the parts that no ray
   reaches (nuts inside a plate, pulleys inside the gearbox). Parts that move are kept.
3. `build_glb.py` puts the parts in the robot's frame (mm, Z up, origin at the centre of the
   shoulder plane, arm 1 towards −Y), groups them into the bodies that move (base, three
   arms, six rods, springs, platform), measures the arm geometry and the arm angles of the
   drawn pose, and writes a `.glb` with 16-bit positions and 8-bit normals. The rig goes in
   the scene's extras; `src/features/robot3d/rig.ts` reads it.

Each config says how CAD axes map to the robot's (`origin`, `axes`), the base size `f`, the
material of each CAD colour, and which parts are which (`parts`, regular expressions on
`<sub-assembly>/<part>`; the Delta X 3 file has no part names, so its parts are picked by
number). The build prints the measured geometry: check that `rf`, `re` and `e` match the
profile, then run `npm test` (`rig.test.ts` checks that the rods stay joined in every pose).

Known differences: the Delta X 3 file puts the shoulders 89.5 mm from the centre (`f` 310),
the profile 83.7 mm (`f` 290); the Delta X 2 file has a platform of `e` 105, the profile
106.7. The model is posed with its own geometry; the platform is placed where the profile
puts it. Which side of the robot faces −Y was taken from the CAD (Delta X 2) or chosen
(Delta X 3) and has not been compared with a real robot.
