# Plugins for Delta X Software Pro

A plugin adds a tool to the app: a page with its own controls. Most read the project and
write taught points and programs, which the user then reads and runs. A plugin may also be
given more, in three steps the user sees before installing ([Trust](#trust)): data (camera
pictures, the journal, devices, variables, files, the network), control of the cell (only
while the person at the computer turns on its switch), and a helper program outside the
frame. **Delta X Art** (`art/`), **Delta X Touch** (`touch/`, [below](#delta-x-touch)),
**Delta X Print** (`print/`, [below](#delta-x-print)), **Delta X Learn** (`learn/`,
[below](#delta-x-learn)), **Delta X Pallet** (`pallet/`, [below](#delta-x-pallet)),
**Delta X Paint** (`paint/`, [below](#delta-x-paint)) and **Delta X Weld** ([below](#delta-x-weld)) are made here. Plugins reach users as a file
or through the plugin store ([The store](#the-store)).

## The file

A plugin is one `.dxplugin` file, JSON:

```json
{
  "format": "dxplugin/1",
  "manifest": { … },
  "icon": "<svg …>…</svg>",
  "page": "<!doctype html>…"
}
```

`icon` is optional: an SVG text or a `data:image/png;base64,…` URL, at most 256 KB. `page`
is one HTML document with everything inside it: the page cannot load anything from
anywhere. `files` (path → base64) are the files of a helper program, and only a plugin with
one carries them (at most 500). The whole file is at most 20 MB, or 256 MB with a helper.

The manifest:

| Field | |
|---|---|
| `id` | Lowercase words with dots, like `com.example.engrave`; at most 64 characters. Installing a file with the same id replaces the plugin. |
| `version` | `1.2.3`. |
| `sdk` | `1` to `4`: the newest calls the plugin makes (see `starter/sdk/index.ts`). An app older than the SDK a plugin needs refuses it. |
| `name`, `description` | By language: `{ "en": "…", "vi": "…" }`. `en` is required. |
| `author` | Who made it. |
| `homepage`, `license` | Optional. A homepage is an `https://` address. |
| `namespace` | A capital letter, then 1 to 15 letters or digits, like `Art`. The plugin's taught points begin with it. |
| `permissions` | What it may do, from the list below. The app shows it before installing. |
| `network` | With `network`: the addresses it may reach, as origins (`https://host`, `http://192.168.1.20:8000`, no path), at most 20. Shown at install; an update that adds one says so. |
| `keywords` | Optional list of up to 24 search terms in any language, each 1–64 printable characters. For example, `["weld", "hàn"]` lets Commands find the plugin with or without Vietnamese accents. Search opens its panel and grants no permissions. |
| `panel` | Optional `{ "place": "center" \| "right" \| "bottom" }`: it is listed under **+ Add panel** and opens there. |
| `helper` | With `helper`: `{ "command", "args", "finder" }`, the program the app runs ([Helper programs](#helper-programs)). |

## Trust

What a plugin may do comes in three steps, each shown and warned about before it is
installed, and again when an update asks for more:

1. **Data**: `programs.try`, `view.draw`, `camera.read`, `journal.read`, `devices.read`,
   `variables.read`, `variables.write`, `files`, `files.pick`, `network`. Reads and keeps
   data, tries programs on simulated twins and draws in the 3D view; moves nothing.
   A plugin that asks for `camera.read` and `network` gets a warning: pictures of the parts
   can leave the computer.
2. **Control**: `devices.control`. Runs programs, homes, jogs, moves, sets outputs and belts,
   always through the engine and its checks (homed, reach, Auto, faults). Each plugin has a
   switch *Allow this plugin to control* in the Plugins panel that only someone at the
   computer turns on, and it is off each time the app starts. It works only while the cell is
   in Manual, never through the remote door, AI clients or programs; the top bar names the
   plugin while its switch is on, and the production journal names it with every command (and
   every refusal). Esc and Stop win as everywhere. No call resets a fault or changes safety,
   AI control, passwords or the updater.
3. **Helper**: `helper`. A program the app runs outside the frame, with the computer's full
   rights. From a file only in **developer mode** (Plugins panel, off by default), behind a
   warning; the store lists one only after a review of that exact file.

## What a page may ask

The page runs in a sealed frame: no network, no access to the app's window, files or
devices. It talks to the app with messages; `sdk/index.ts` wraps them.

| Call (SDK) | Needs | |
|---|---|---|
| `project()` | `project.read` | The project's name; its robots with model, reach (`workspace`), whether connected, simulated and homed, and where the tool is (an arm also its named tools and work frames); the taught points. |
| `savePoint({ name, x, y, z })` | `points.write` | A taught point; its name must begin with the namespace. |
| `saveProgram({ name, source, device? })` | `programs.write` | Creates the program, or replaces the one this plugin made with that name. The app puts a first line that marks it as the plugin's: a program without it, or one that is running, is never replaced. |
| `dryRun({ source? / program?, device?, homed?, path?, show?, name? })` | `programs.try` | Tries a text, or a program the plugin saved, on the robots' simulated twins and returns the dry run's report (verdict, collisions, reach, time, the path with `path`). Nothing moves. With `show` (and `view.draw`) it is played in the 3D view. |
| `showPath({ device, name?, points })` | `view.draw` | Shows a planned path at the tool's tip on the robot in the Workspace panel's 3D view (on a six-axis arm the line only: the arm is not posed along it). Nothing moves. |
| `openProgram(id)` | – | Shows a program in the editor. |
| `load()`, `save(value)` | – | The plugin's own settings for the open project, at most 1 MB of JSON. |
| `readDrawing(fileName, text, width)` | – | An SVG or DXF text as strokes in mm, centred on 0. |
| `drawingProgram(request)` | – | The app's drawing program for groups of strokes (one per pen): heights, speeds, a pen change between groups, a tilted surface, and how long it takes. It writes; it saves nothing. |
| `stop()` | – | STOP everything, as the app's button. The SDK sends it for Esc. |
| `context()`, `onContext(fn)` | – | The app's language, light or dark, and its colours (also set as CSS variables `--dx-bg`, `--dx-text`, `--dx-accent`…). |
| `onProjectChange(fn)` | – | The project changed: a robot added, connected or homed, a point taught. Call `project()` again. |

### Data, control and helper calls (SDK 2)

| Call (SDK) | Needs | |
|---|---|---|
| `visionJobs()` | `camera.read` | The vision jobs: id, name, camera, how they find parts. |
| `picture(job)` | `camera.read` | A fresh picture of a job's search area: JPEG (base64), its size. |
| `journalPicture(path)` | `camera.read` | The picture the journal kept of a failed part. |
| `journal(from?, to?)` | `journal.read` | The production report of a period (default the last 24 h). |
| `devices()`, `deviceLog({ afterSeq, device, limit })` | `devices.read` | The devices with their state, position and inputs; what was sent and received. |
| `variables.list(prefix?)`, `variables.get(name)` | `variables.read` | |
| `variables.set(name, value, persistent?)` | `variables.write` | `value` as the app writes it: `{ "type": "number", "value": 3 }`. Not a name that begins with another plugin's namespace. |
| `files.list/read/write/delete(path)` | `files` | Its own folder of the project, `<project>/plugins/<id>/`: paths like `a/b.txt` (no `..`, no leading `/` or `.`). At most 12 MB a call (`append` for more), 20 GB in all. |
| `files.open(ext)`, `files.save(name, body)` | `files.pick` | The system's dialog: the user picks; the page never names a path. |
| `files.export(from?)` | `files.pick`, `files` | Copies a folder of its own to a folder the user picks. |
| `fetch(url, options)` | `network` | Only the manifest's addresses, compared as origins. No redirects followed, no cookies. `file` sends a file of its folder, `saveTo` writes the answer there (up to 2 GB); otherwise at most 12 MB. |
| `controlState()` | `devices.control` | Whether its switch is on, and the cell's mode. |
| `act(device, action)`, `run(program)`, `stopProgram(program)` | `devices.control` | One action of a device (as the app's buttons), a program of the project. Refused (`controlDisabled`) while the switch is off, `cellAuto` while a program runs. |
| `helperState()`, `helper(path, options)` | `helper` | How its helper runs; an HTTP call to it. |

Every call returns a promise; a refusal is an `AppError` with a `code` (`permissionDenied`,
`invalidArgument`, `conflict`…) and a message. Plugins are used only by the person at the
computer: AI clients and the remote door cannot install or call them.

## Making one

**Authors start from the starter kit, [`starter/`](starter/)**: the example plugin *Square
path*, the SDK, a stand-in for the app that runs the page in a browser and answers its calls
as the app does, a check, a build, and a guide written for AI assistants
([`starter/AGENTS.md`](starter/AGENTS.md)). It needs no copy of the app:

```bash
npx degit trungdoanhong/DeltaXSoftwarePro/plugins/starter my-plugin
```

Here, a plugin folder holds `plugin.json` (the manifest), `index.html` (the page, with a
`<!-- SCRIPT -->` mark where the code goes), `src/main.ts` and an optional `icon.svg`.

```bash
npm run plugins
```

checks and bundles each folder into `<folder>/dist/<name>-<version>.dxplugin` with the
kit's own scripts (`starter/scripts`), and builds the kit's stand-in app
(`devhost/host.ts` → `starter/dev/host.js`, committed: authors get it with the kit).
`npm run plugins -- art` builds one plugin. Install a file from the app's Plugins panel. In
the browser preview of the app (`npx vite`), **Install from file** offers the files built
here. Tests next to the code (`*.test.ts`) run with the app's: `npm test`.

**The kit stays in step with the app** (`devhost/kit.test.ts`): its check knows the app's
rules (`src/features/plugins/calls.ts`), its stand-in serves the app's page policy and is
the build of `devhost/` as it is now, and its example writes programs the app's GScript
check accepts. Its `GSCRIPT.md` is the app's reference
(`UPDATE_FIXTURES=1 cargo test -p deltax-core --test plugin_starter` writes it again).
Change the SDK in `starter/sdk/index.ts`; `sdk/index.ts` here re-exports it.

### Optional app typography and unit fields

Import `usePluginStyles` and `numberField` from the SDK. Call `usePluginStyles()`
once after `connect()` to use the app's fonts and right-aligned numeric inputs.
Use `--dx-body`, `--dx-small`, `--dx-caption`, `--dx-title` and `--dx-control`
for text sizes and control height. They follow touch mode on updated hosts
and default to desktop sizes on earlier ones. Use `dx-value` for numeric readouts.

```ts
const row = numberField({
  label: text.speed, unit: "mm/s", value: 40, min: 1, max: 200, step: 1,
  data: { field: "speed" },
});
```

Insert the returned label markup into the panel. Read the input's `valueAsNumber`
after native validation. The suffix is separate from the value. No extra
permissions are needed.

## Helper programs

A plugin with `helper` carries its program's files (`helper/` of its folder; the kit packs
them). The app writes them to its own folder, runs `command` with `args` in that folder
(`{port}` becomes a free port, also given as `DELTAX_DETECTOR_PORT`), restarts it a few
times if it ends, and stops it when the plugin is turned off or removed, when developer
mode is turned off (for one from a file) and when the app ends. `DELTAX_PLUGIN_DATA` names a
folder kept when the plugin is updated and removed with it. With `"finder": true` it is a
finder for Vision: it speaks the Delta X Detector API (`GET /info`, `POST /detect`, see
`examples/detectors`), a vision job chooses it in its Parts step, and the app drops answers
that come too late and parts that no robot of the project reaches.

## Delta X Learn

`learn/` (camera.read, files, files.pick, helper with `"finder": true`): teach Vision your
parts with a YOLO model, in one page with five tabs, Collect, Label, Train, Test and Use.

- **The page** keeps everything in the plugin's folder of the project: `labels.json` (format
  `deltax-learn/1`: classes, pictures, boxes as centre, sides and an angle clockwise on
  screen), `images/`, `models.json` and `models/v1.pt`, `v2.pt`… The pure parts are tested in
  `src/learn.test.ts`: the box geometry and turned-box overlap (`labels.ts`), the dataset and
  the pictures kept apart, one in five by a hash of the name (`dataset.ts`), near-duplicate
  pictures (`similar.ts`), the test against the drawn boxes (`evaluate.ts`) and the versions
  (`models.ts`).
- **Proposals.** `vision.found` gives a picture of the job's search area with the parts its
  own finder saw (taken as boxes with a click, or A); a trained version proposes too.
- **The helper** `helper/learn.py` trains and finds: it answers the Delta X Detector API for
  Vision (`/info`, `/detect`, with the version in use) and the page's own calls (`/state`,
  `/dataset/*`, `/train`, `/predict`, `/model`, `/review`, `/setup/install`). Training runs
  in a thread with Ultralytics, on CUDA, MPS or the CPU; the first training downloads the
  starting model (`yolo26n.pt`, `yolo26n-obb.pt` for turned boxes) unless
  `DELTAX_YOLO_BASE` / `DELTAX_YOLO_BASE_OBB` name one. After training it measures the confidence with the best
  balance (F1) on the pictures kept apart and keeps it with the version: a young model is
  right well below 0.5, and a job at 0.5 would leave its parts out. `/detect` gives Vision
  every object from 0.05; the job keeps those above its own confidence. Pictures Vision was not sure about
  (a part between 15 % and 50 %) are kept in `review/` for the page. It needs a Python with
  Ultralytics: it runs again with `DELTAX_YOLO_PYTHON` or `~/.deltax/yolo/bin/python`; with
  none it still answers, and the page offers to make `~/.deltax/yolo` (after asking: about
  1–2 GB). `--dev-origin http://localhost:5199` lets the stand-in reach it
  (`?helper=http://127.0.0.1:<port>`).
- **One detector library.** `helper/deltax_detector.py` is copied from
  `examples/detectors/` when the plugin is built (`build.mjs`, `SHARED`); it is not kept in
  `learn/`.
- **Use.** `vision.useFinder` sets a job to the plugin's finder with one part per class (a
  class gone turns its part off) and the confidence chosen in Test.
- **Training on another computer** (`pack.ts`, tested). A `.dxlearn` is a zip with its
  entries stored as they are: `package.json` (format `deltax-learn-package/1`: the time, the
  labels' fingerprint, counts and the training settings), `labels.json` and `images/`. The
  page writes it itself in pieces of 6 MB (no helper needed) and hands it out with
  `app.files.export("out")`. Opening reads the picked file through the page's own file input
  in slices, so neither file has the 12 MB limit of `files.open`. A `.dxmodel` holds
  `model.json` (format `deltax-learn-model/1`: the version's facts and the fingerprint of
  the labels it learnt from, which the helper keeps with the training) and `model.pt`; the
  helper packs it (`POST /pack/model`), since the page reads at most 12 MB of a file.
  Bringing it in compares the fingerprint with the labels here.

`crates/deltax-core/tests/plugin_learn.rs` (ignored by default; it trains) goes the whole way
through the plugin's calls on the practice belt: pictures with Vision's parts, the dataset
and training in the helper, v1 kept and loaded, a job set to the finder, and Vision finding
the parts about as its colour finder does.

## Delta X Touch

`touch/`: a robot with a touch pen (a stylus with a spring tip) becomes a finger for testing
phones and touch screens.

- **Screen**: the pen is taken to three spots of the screen and taught at each; with the
  pixel of each spot the page knows where every pixel is on the robot, tilt included.
  Several devices in a jig are a tray: teach the same spot on the next device.
- **Script**: taps, double taps, long presses, swipes and drags are laid on a screenshot by
  clicking it; waits, typed text (a QWERTY keyboard found from its q, p and space keys),
  repeated blocks and camera checks (a vision job that must find something, pass, or read a
  text) are added as steps.
- **Tests**: an accuracy grid, lines for linearity, and an endurance run on one spot.
- **Report**: the phone's touch log of an accuracy or a line test (a file or pasted text)
  is measured against the plan: the error of each touch in mm, touches not felt, touches
  felt without a touch, pass or fail.

The program keeps the steps in the screen's pixels (`Tap(540, 1200)`) and the screen's
corners as variables, so a taught screen can be corrected in the program. It waits
until someone ticks Checked next to Run, pushes at most 1 mm into the screen and travels
above every device. `crates/deltax-core/tests/plugin_touch.rs` runs
`fixtures/plugins/touch-script.gscript` (written by the plugin's tests) on the simulated
robot.

**The phone's side.** `touch/recorder.html` is a page of its own for the device under
test: it shows the size of its screen and the X and Y of each touch (the pixels to teach
the screen with), records every touch and saves the log as CSV (`type,x,y,t`). The plugin
carries it as text (Report tab → *The recorder page for the phone*) for the user to copy
into a file and open on the phone. The report also reads any CSV with `x` and `y` columns
and the text of `adb shell getevent -lt` (with the scale from its units to pixels).

## Delta X Print

`print/`: any Delta X robot prints with a paste, a bead at a time: clay, porcelain, cream,
chocolate, mortar, plastic (and, as an experiment, welding wire). It is built in parts the
user combines, so that a new material or machine is a new recipe, not a new plugin:

- **Form**: a vessel made from numbers (height, radii, belly, round, polygon, star or square
  section, twist), an STL file (scale, turn), or a drawing (SVG, DXF) stacked into walls. A
  material that shrinks is printed larger.
- **Path**: a *spiral*, one stroke that rises without stopping (vases, clay, cream, mortar),
  after solid bottom layers; or *level layers* with walls (centred on the outline or inside
  it) and a zig-zag bottom. Where each layer starts, and how it turns, is set. Modifiers:
  a texture (waves, zig-zag or ribs, turning and swelling up the wall) and rounded corners.
- **Material**: the bead (nozzle, width, layer height, a thicker first layer), speeds, the
  lift to travel, the wait after the flow starts, stopping the flow before a stroke ends,
  the shortest time a layer may take, the hot end and the shrinkage. Presets for each
  material are a start, to be tuned on the machine.
- **Tool**: what lays the material: an output that opens the flow (valve, pump, trigger), an
  output level that sets it (pressure, pump speed, by PWM), an axis that turns with the path
  (an auger or extruder on W: the Delta X S's synced axis, the Delta X 2's printer head), or
  the user's own lines for prepare, start, stop and finish. Each robot's own commands are
  used (`M03 D` with `W1` on the Delta X S, `M03 S` on the Delta X 2), and the outputs a robot
  does not have are refused.
- **Machine**: where the part stands (centre, bed Z, taken from where the tool is), checked
  against the robot's reach.
- **Process**: hooks at the start, before or after every few layers, and at the end, with
  steps: wait, wait for an input, set a variable, a message, wait for the operator
  (`#Ready`), lift the robot on a slider (the bed is then that much lower), or GScript.

The program is plain GScript the user reads: the settings as variables at the top (`#Print_BedZ`,
`#Print_Speed`, `#Print_Flow`, `#Print_SpeedScale`…; a hook writes `#Speed` and means the
same one), the check,
`G28`, then each layer with its moves. With an axis, `W` is `#E0 + e * #Flow` along each
layer, so the flow can be changed while printing; steps too short for the robot or its axis
are merged. A recipe (everything but the robot and the place) is copied out as text and read
back in. `crates/deltax-core/tests/plugin_print.rs` runs three fixtures written by the
plugin's tests on the simulated robots: a clay vase spiralling on a Delta X S with the auger
on W, a cream star through a valve on a Delta X 3, a plastic box from the Delta X 2's
printer head.

## Delta X Pallet

`pallet/`: palletizing and machine tending, for the Elbot first (boxes into a tray work on a
Delta X robot too). Two pages:

- **Palletizing**. *Pallet*: a preset or the pallet's own sizes and overhang; the box
  (sizes, mass); the layer pattern (column, interlocked, pinwheel, or the first layer laid by
  hand: drag a box, it snaps to its neighbours; turn, remove or add one), how every other
  layer differs (the same, turned half a turn, mirrored), the gap, the layers (or *Fill to*
  a height) and the corner each layer starts from. *Placement*: a work frame of the robot
  (`useFrame`), or a corner, a height and a turn in the robot's coordinates. *Pick*: a taught
  point or a Vision job, a part-ready signal (the robot's input, a PLC input or a variable),
  the turns at the pick and on the pallet. *Moves*: approach, clear height over the stack (or
  over the full stack, worked out), speeds, grip and release times; the tool's lines come
  from the robot's family (`M03 D0 W1` on an arm). *When full*: a signal to set, then wait for
  a new pallet (the count reset or a signal) or end. *Run*: create the program, try it.
- **Machine tending**: a tray of raw parts (columns, rows, pitch), the chuck's point and its
  approach, the machine's signals (ready, door open and opened, chuck close and closed, start
  of the cycle). A cycle unloads the finished part back to its slot (or to an out point),
  loads the next raw part, closes the chuck and the door and starts the machine.

The picture is the pallet from above (numbered in the order the boxes go down, the start
corner, the frame's axes, where the robot stands) or in 3D (drag to turn, a slider for the
layers shown, the next box from the count). The program is plain GScript: the settings at
the top, the check, `G28`, the Ready pose on an arm, then a loop that works out the box's
layer and place from the count, with a `SWITCH` table of each layer's places; on an arm the
tool swings round the robot's base between the pick and the pallet (a straight line across
it leaves the arm's reach). The count (`Pallet<key>_Done`) is a project variable: a program
stopped half way and started again goes on at the next box, and the page shows and resets
it. *Try* plays the whole pallet (each box once) on the robot's simulated twin in the 3D
view and reports the time per box. The try is played with the pallet's boards and the boxes
(or the tray of raw parts): a box lies at the pick, rides with the tool and stays where the
tool let it go, so the stack grows as the twin built it. `crates/deltax-core/tests/plugin_pallet.rs` runs three
fixtures the plugin's tests write on the simulated Elbot over TCP: an 18-box interlocked
pallet in a work frame (every release where the box belongs), the real program going on from
a count of 15, and a lathe fed from a 3-slot tray.

## Delta X Paint

`paint/`: glue and paint with a six-joint arm (the Elbot). Three pages:

- **Glue**: a DXF or SVG drawing (read by the app's own reader, `app.readDrawing`), its
  width, its centre and turn on a work frame of the jig (or the robot's own coordinates), the
  part's top, the nozzle's gap, the lift between strokes and the speeds. Each stroke is laid
  as one path with the gun on (`PATH BEGIN F[#Speed] OUT D0 S50 E0` … `PATH END`): the arm
  goes round its points without stopping, slowing only where a corner is sharp. Strokes go
  nearest first (one may be laid backwards); a stroke longer than one joint buffer plays
  (about 50 s, or 5000 points) is laid in pieces, the gun off and on where they meet, and the
  page says so.
- **Paint**: a face of a work frame (taught on the face: its origin a corner, X along a side,
  the face in its XY plane; it may lean any way), its length and width, the spray's width and
  overlap (the passes are as many as that needs, evenly spaced, the first and last on the
  edges), the gun's stand-off, how far each pass goes past the edges, passes along X or Y,
  coats (every other one across, if asked), the speed and acceleration along a pass. Each pass
  is one move with the gun on (`G01 … F[#Speed] A1000 OUT D0 S50 E0`), the gun square to the
  face (`W180 U0 V0` in the frame); the gun goes on before the arm starts and off after it
  stops, both past the edges, and the page says how far the gun goes before it is at its
  speed (the run-up) and warns when that is longer than the distance past the edge.
- **By hand**. Link a phone and choose *Printed sheet*, *AR + sheet* or *AR only*.
  For a sheet, enter the measured side of one square in mm. In *Printed sheet* mode,
  *Teach camera* takes 15 different views of the complete grid. In Control, teach a work
  frame with the tool tip at the lower left, lower right and upper left corners of the
  grid, in that order, with the printed caption below. Select that frame in Paint.
  In *AR + sheet*, hold still from the last picture until AR starts. On devices with
  camera access in AR, show the sheet between holds to correct drift.
  *Follow the phone* requires the plugin's control switch. The tool follows relative to
  each press. *Record* keeps the targets in the chosen frame. *Spray* marks a stroke
  for playback and leaves the physical output off during teaching. Release to stop.
  A stale stream or an edit to the selected frame turns following off.

The gun is an output of the arm (D0, the tool output, by default; or one on the tool flange),
switched by the arm's output watch (stage 35 (d)) with its delays before and after. The
picture is the drawing or the face seen in its frame: the strokes in order, numbered, the
moves between them dashed; the face, what each pass covers, the passes and the turns. The
program is plain GScript: the settings at the top, the check, the tool by `useTool`, the
Ready pose, the frame by `useFrame`. *Try* plays it on the robot's simulated twin in the 3D
view, the trail drawn where the gun was on. `crates/deltax-core/tests/plugin_paint.rs` tries
the fixtures written by the plugin tests on the simulated Elbot, including hand recordings
in robot and sheet coordinates, a 300 × 200 face of a frame
leaning 30° (seven passes, every sprayed point at the stand-off on its pass, the gun square
to the face within 1°, on and off past the edges, at its speed over the face) and beads
along `fixtures/paths/plate.dxf` on a jig frame (every glued point at the nozzle's height on
the plate).

## Delta X Weld

Build with `npm run plugins -- weld`. Install `weld/dist/delta-x-weld-0.4.4.dxplugin`
from file with the matching host. Earlier designs get a reference plate fitted
around the existing seams. The previous host still opens playback in Workspace.
Without WebGL, the plugin offers the original projected editor.

1. Add **Elbot** from the simulator list. Open Delta X Weld.
   Click **Run simulation** for the 200 mm example. For a curved path, choose
   **Seams → Add woven arc**, then **Run simulation**. The left panel has five
   tabs. Use Left, Right, Home or End while a tab has focus. A red dot flags
   a tab with an invalid numeric input. The bottom actions stay in view.
   The twin gets a temporary 150 mm torch. The project tool stays unchanged.
   Playback starts at contact in the editor. Use **Elbot** for the whole arm,
   **3D** for a close-up, ↺ to replay, or scrub backwards for approach and pre-flow.
   The arm needs recorded joint angles. A tip-only trace is labelled as such.
   Cyan shows the path and gold shows the deposited bead. Select **Follow tip**
   for a close-up with a whole-arm inset. Jump to a layer on the timeline.
   Bead height and width affect the display only. **Edit** returns to the design.
   **Simulation → Preview GScript → Path only** opens a single stroke in Workspace.
   Maximize the Weld tab for a larger view. In narrow panels the preview sits
   below the settings.
   **Design length** measures the selected seam. **Planned** sums contact
   paths in the preview range, including weave, layers and repeated passes.
2. Open **Workpiece** to choose a plate, butt, lap, T or L joint, box or pipe.
   Set dimensions and position in robot mm. Drag the axes to move the part or
   the ring to rotate about Z. **Move seams with part** links translation and
   rotation. Resizing keeps seam lengths. Toggle **Snap · 5 mm / 5°** for fine
   adjustments. Use **Pick edge** on a blue edge or gold joint to create a seam
   with a suggested work angle. Review both angles with **Torch angle**.
   For a custom path, choose **Top**, pick **Line**, **Arc** or **Spline**, then
   **Mark seam**. Click two points for a line, three for an arc or 3–22 followed
   by **Finish** for a spline. Drag the background to orbit, drag a point to
   adjust its position or use the numeric fields for exact XYZ.
   Under **Seams → Teach a point**, choose the destination and read a project point or the
   reported position of a homed simulated Elbot. Check the active tool offset.
   **Torch** uses work and travel tilt from vertical across and along the
   local XY heading. Approach and withdrawal follow the torch axis.
3. **Process** saves one project preset for speed, current, dwell times
   and weave. Gas and crater times are delays, current is a display value.
   Under **Pattern & layers**, set coverage, passes, layers and linked copies.
   Alternate copies can be mirrored. Z steps index each successive copy around
   the XY pivot before translation. Set both translation steps to zero for rotation alone.
   These are static part placements. No positioner is driven.
4. Click **Check** and select a marked location to inspect the finding. Red
   conflicts block simulation of affected seams. Review amber warnings. Green
   means the geometry samples passed. **Simulation → Check poses** pauses the simulated run
   for inspection with the time slider. The plugin approximates the torch and
   links against the selected workpiece and can miss contact. Arm checks need
   a joint trace. The core checks simulated motion separately.
   Preview the selection, the whole job or the remaining seams after reviewing the
   restart point and approach. Limits are 50 design seams, 120 contact runs and
   2400 contact samples per preview. Inspect **Preview GScript** and the latest
   100 simulation records. CSV rows give planned seam quantities, the overall
   job verdict and total job time. They do not record production or certify a weld.
5. Under **Teach a point**, choose axes for drafts. With a phone already connected,
   align the sheet axes, set an anchor, select another point and capture the displacement.
   **Compare again** measures disagreement, not absolute accuracy. Verify independently.
   Alternatively choose an ASCII DXF (mm or assumed mm if unitless, first 500 model
   LINE / ARC edges in default extrusion) and place an edge start at the selected point.
   Phone and file access are user-initiated. Weld never opens a phone link or follows it.
6. **Measured offsets** accepts an offline CSV with header `percent,dx,dy,dz`.
   Use a single row starting at 0 for a measured translation, or 2–128 rows
   increasing from 0 to 100 for a scan. Offsets in robot mm (±100 per axis)
   interpolate by nominal seam length before copying. Recheck after any edit.
7. Esc closes the weld replay and sends the normal application STOP.
   To test a simulated power source, add **Weld Simulator** in Devices and
   enable **Simulation → Test welding source**. This option starts off each time
   you open Weld. With it on, disconnecting the selected source or turning on
   `TestFault` in Control stops playback and blocks a new run. Restore the source,
   select another ready simulator or turn off the test to preview Elbot alone.
   `ArcOn` is read-only and always off.

No control permission or welding outputs. No live source, sensor, laser, coordinated
external axis or physical interlock has been commissioned.

## The store

The app's Plugins panel has a **Store** tab: the plugins Delta X reviewed, kept in
[`store/`](../store) of this repository. The app reads the store's list (`index.json`), checks
its signature (`index.json.sig`) against the store's key built into the app, and installs a
plugin only if its file is the one the list names (SHA-256 and size). Plugins from the store
are marked **Official** (made by Delta X) or **Reviewed** (made by someone else and reviewed);
a file installed by hand stays "not reviewed".

The app reads the list when the user opens the Store tab or presses Check again, and once a day
when it starts. It never installs a new version by itself: the store shows **Update to …** and
the user installs it, seeing any new permission first.

### Getting a plugin into the store

1. Build the file (`npm run plugins`) and try it from a file in the app.
2. Open a pull request that adds it as `store/plugins/<id>-<version>.dxplugin` and adds its id
   to `store/store.json` with `"tier": "reviewed"`. Say what it does and how you tried it.
3. A reviewer reads the page's code (and a helper program's, all of it) and checks:
   - it asks only for the permissions it uses, and its namespace and program names are its own;
   - the programs it writes are readable GScript, start safe (the simulator check of the
     templates, no motion before the user's own points) and stay inside the robot's reach;
   - it does what its description says, in English and Vietnamese if it has both;
   - it loads nothing from anywhere (the frame would refuse it anyway) and hides no code
     (no packed or encoded scripts the reviewer cannot read).
   - a plugin that asks for the network names who runs those addresses and what is sent; one
     with control says what it moves and when;
   - a helper program does only what the page says, and its files hide nothing.
4. For a plugin with a helper program, the reviewer writes the file's SHA-256 in
   `store/store.json` as `"helperReviewed"`: `npm run store` refuses a helper whose file
   was not the one reviewed. Then `npm run store`, sign the list and merge.

A new version is the same: add the new file (keep the old one), run `npm run store`, sign.

### Withdrawing a plugin

Add it to `withdrawn` in `store/store.json`, with the versions (none means every version) and
why, in English and if possible Vietnamese:

```json
"withdrawn": [
  { "id": "com.example.tracer", "versions": ["1.0.0"], "reason": { "en": "It overwrites programs it did not make.", "vi": "…" } }
]
```

Remove it from `plugins` if no version is left, run `npm run store`, sign and push. Each app
turns it off the next time it reads the list (at the latest a day later, at its start): the
plugin cannot be turned on again or installed again in that version, from the store or from a
file. Every list has a larger `sequence` than the one before, and the app refuses a list older
than the one it has, so an old signed list cannot bring a withdrawn plugin back.

### Signing the list

The store's key is `~/.tauri/deltax-store.key` on the computer of whoever publishes the store,
made once with `npx tauri signer generate -w ~/.tauri/deltax-store.key`. Its public half (the
`.pub` file) is `STORE_PUBLIC_KEY` in `crates/deltax-core/src/plugin_market.rs`; it is not the
key that signs the app's updates. After `npm run store`:

```bash
npx tauri signer sign -f ~/.tauri/deltax-store.key store/index.json
```

writes `store/index.json.sig`. Commit both. `npm run store -- --check` fails if the list is not
the one the files make.

### Trying a store before publishing it

A debug build of the app reads another store when it is started with `DELTAX_STORE_URL` (a
`file:///…/` folder or an `https://` address) and `DELTAX_STORE_KEY` (the `.pub` text of the
key that signed it). `fixtures/store` is a test store signed with the test key next to it
(`npm run store -- --dir fixtures/store --sign-test-key fixtures/store/test-only.key`). A
release build always reads the app's own store.
