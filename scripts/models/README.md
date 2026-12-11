# Robot models for the 3D view

The 3D view of the Workspace panel draws each robot from a model made from its CAD. These
scripts turn a STEP file into `src/features/robot3d/models/<profile id>.glb`:

```bash
scripts/models/build.sh scripts/models/delta-x-2.json "<path>/Delta X 2 robot.STEP"
scripts/models/build.sh scripts/models/delta-x-3.json "<path>/Delta X 3 Preview (3).STEP"
scripts/models/build.sh scripts/models/delta-x-s-d400.json "<path>/Delta X S V5 D400 v19 2026-08-10 172334.step"
scripts/models/build.sh scripts/models/delta-x-s-d600.json "<path>/Delta X S V5 D600 v1 2026-09-10 144926.step"
scripts/models/build.sh scripts/models/delta-x-s-d800.json "<path>/Delta X S V5 D800 v5 2026-08-10 172036.step"
```

The Delta X S files are the company's assemblies on Google Drive (folder "Delta X S"). The
three sizes are one robot with longer or shorter arms and base: they share
`delta-x-s.json`, and each size's config (`"extends"`) gives only its id, its base size and
where its file puts the robot. The D800 file has no gearbox covers and no shell on its
electrics box: `borrow` takes them from the older "Delta X S V5 D800 v1 2026-05-15 161236.step",
which must sit next to the main file. That file draws the robot in the same frame but has no
part names, so the config picks its bodies by their numbers; the build stops if the two files
do not share a frame. It runs before `cull.py`, so the borrowed parts hide what they cover.

They need FreeCAD and Blender in `/Applications` and `python3` with numpy. Nothing is
downloaded.

1. `extract_step.py` (FreeCAD, without a window) reads every solid of the assembly with its
   colours and cuts it into triangles: finer on large curved parts, coarser on springs,
   pulley teeth and small hardware (the `extract` rules of the config).
2. `cull.py` (Blender) casts rays from 200 directions and leaves out the parts that no ray
   reaches (nuts inside a plate, pulleys inside the gearbox). Parts that move are kept. It
   sees only the parts the model keeps (`parts.drop` and exact doubles left out), so a
   dropped copy cannot hide the part it overlaps.
3. `build_glb.py` puts the parts in the robot's frame (mm, Z up, origin at the centre of the
   shoulder plane, arm 1 towards −Y), groups them into the bodies that move (base, three
   arms, six rods, springs, platform), measures the arm geometry and the arm angles of the
   drawn pose, and writes a `.glb` with 16-bit positions and 8-bit normals. The rig goes in
   the scene's extras; `src/features/robot3d/rig.ts` reads it.

Each config says how CAD axes map to the robot's (`origin`, `axes`), the base size `f`, the
material of each CAD colour (or of a part, `partMaterials`, when parts share a colour but
not a look), how far below the platform's joints the reported point lies (`toolDrop`;
missing means the profile's Z offset is a tool), and which parts are which (`parts`,
regular expressions on `<sub-assembly>/<part>`; the Delta X 3 file has no part names, so
its parts are picked by number). Loose parts within `platformBelow` mm above the platform's joints, or lower, ride
on the platform. The Delta X S also has `shaftUpper` and `shaftLower`, the two halves of
the telescopic shaft of its fourth axis, and `shaftTop` / `shaftBottom`, its universal
joints. `axisU` and `axisV` pick, among the parts below the platform, the wrist of the
fifth and sixth axes (on the D800 file, whose `Truc5_6` assembly is kept and whose loose
second copy of the wrist is dropped): they become their own bodies, which move with the
platform and are drawn only when the robot's **Axes** count includes them (the shaft goes
with W). The D400 and D600 files have no wrist (the D600 only a lone stepper, dropped): they
borrow the D800's `Truc5_6` from the D800 v5 file with `"alignOn"`, which moves it by the
shift that puts the D800's platform (the same part in every size) on theirs and stops the
build unless most of the platform's parts then line up. That file must sit next to theirs.
The D600 file uses the electrics box's open side wall (the openings for the Radxa's ports)
twice, where the robot has one open wall and one closed: its config drops the second copy and
borrows the closed wall from the D400 file, whose box is the same but a third of a turn round
(`"turn": 120`, aligned on the box's parts). `borrow` may be a list; each file it names must
sit next to the main one. The build prints the measured geometry: check that `rf`, `re` and `e` match the
profile, then run `npm test` (`rig.test.ts` checks that the rods stay joined in every pose).

Known differences: the Delta X 3 file puts the shoulders 89.5 mm from the centre (`f` 310),
the profile 83.7 mm (`f` 290); the Delta X 2 file has a platform of `e` 105, the profile
106.7. The model is posed with its own geometry; the platform is placed where the profile
puts it. Which side of the robot faces −Y was taken from the CAD (Delta X 2) or chosen
(Delta X 3) and has not been compared with a real robot. The Delta X S files match the
firmware's arm lengths within 0.6 mm and put the shoulders 192.5 mm below the top of the
robot (the firmware says 193.5).

## Six-joint arms (Elbot)

The Elbot is drawn from its URDF description package (`elbot_s5_description`, from the
ELBOT-S5 model files), not from a STEP file:

```bash
python3 scripts/models/build_urdf.py scripts/models/elbot.json "<path>/elbot_s5_description"
```

`build_urdf.py` reads `urdf/*.urdf` and the binary STL meshes it names, moves each link's
meshes to where its joint is (the URDF draws every link in its own frame), turns the CAD's
frame into the robot's (`turn`), merges the corners closer than `simplify` mm and smooths the
normals where faces meet at less than `crease` degrees. It writes one node per link, and in
the scene's extras an `armRig`: for each joint the point and axis it turns about in the drawn
pose and the angle the firmware gives it there (`src/features/robot3d/armRig.ts` reads it).

The URDF's zero pose is its CAD's, not the robot's. The config gives each joint's turning
direction (`signs`) and a first guess of its angle in the drawn pose (`zero`); the build finds
the angles by putting the URDF's tool point where the firmware's kinematics (`dh`, from the
device page) put it over many poses, finds the last joint's from the tool's turn, and stops
when the two disagree by more than `tolerance` mm. It printed 0.65 mm rms, 1.15 mm at most.
A wrist turned half a turn about the forearm with joint 5 the other way puts the tool in the
same pose; the config takes the reading where the forearm's roll is 0° in both (the arm at
home shows its logo upright). That has not been compared with a real Elbot.
