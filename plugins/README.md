# Plugins for Delta X Software Pro

A plugin adds a tool to the app: a page with its own controls that reads the project and
writes taught points and programs, which the user then reads and runs. It never moves a
device. **Delta X Art** (`art/`) is the first one, **Delta X Touch** (`touch/`,
[below](#delta-x-touch)) the second and **Delta X Print** (`print/`,
[below](#delta-x-print)) the third. Plugins reach users as a file or through the plugin
store ([The store](#the-store)).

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
anywhere. The whole file is at most 20 MB.

The manifest:

| Field | |
|---|---|
| `id` | Lowercase words with dots, like `com.example.engrave`; at most 64 characters. Installing a file with the same id replaces the plugin. |
| `version` | `1.2.3`. |
| `sdk` | `1`. An app older than the SDK a plugin needs refuses it. |
| `name`, `description` | By language: `{ "en": "…", "vi": "…" }`. `en` is required. |
| `author` | Who made it. |
| `homepage`, `license` | Optional. A homepage is an `https://` address. |
| `namespace` | A capital letter, then 1 to 15 letters or digits, like `Art`. The plugin's taught points begin with it. |
| `permissions` | What it may do, from the list below. The app shows it before installing. |

## What a page may ask

The page runs in a sealed frame: no network, no access to the app's window, files or
devices. It talks to the app with messages; `sdk/index.ts` wraps them.

| Call (SDK) | Needs | |
|---|---|---|
| `project()` | `project.read` | The project's name; its robots with model, reach (`workspace`), whether connected, simulated and homed, and where the tool is; the taught points. |
| `savePoint({ name, x, y, z })` | `points.write` | A taught point; its name must begin with the namespace. |
| `saveProgram({ name, source, device? })` | `programs.write` | Creates the program, or replaces the one this plugin made with that name. The app puts a first line that marks it as the plugin's: a program without it, or one that is running, is never replaced. |
| `openProgram(id)` | – | Shows a program in the editor. |
| `load()`, `save(value)` | – | The plugin's own settings for the open project, at most 1 MB of JSON. |
| `readDrawing(fileName, text, width)` | – | An SVG or DXF text as strokes in mm, centred on 0. |
| `drawingProgram(request)` | – | The app's drawing program for groups of strokes (one per pen): heights, speeds, a pen change between groups, a tilted surface, and how long it takes. It writes; it saves nothing. |
| `stop()` | – | STOP everything, as the app's button. The SDK sends it for Esc. |
| `context()`, `onContext(fn)` | – | The app's language, light or dark, and its colours (also set as CSS variables `--dx-bg`, `--dx-text`, `--dx-accent`…). |
| `onProjectChange(fn)` | – | The project changed: a robot added, connected or homed, a point taught. Call `project()` again. |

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
corners as variables, so a taught screen can be corrected in the program. It stops at
`#Checked` until the heights are checked, pushes at most 1 mm into the screen and travels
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

The program is plain GScript the user reads: the settings as variables at the top (`#BedZ`,
`#Speed`, `#Flow`, `#SpeedScale`…, which a hook may change between layers), `#Checked`,
`G28`, then each layer with its moves. With an axis, `W` is `#E0 + e * #Flow` along each
layer, so the flow can be changed while printing; steps too short for the robot or its axis
are merged. A recipe (everything but the robot and the place) is copied out as text and read
back in. `crates/deltax-core/tests/plugin_print.rs` runs three fixtures written by the
plugin's tests on the simulated robots: a clay vase spiralling on a Delta X S with the auger
on W, a cream star through a valve on a Delta X 3, a plastic box from the Delta X 2's
printer head.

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
3. A reviewer reads the page's code and checks:
   - it asks only for the permissions it uses, and its namespace and program names are its own;
   - the programs it writes are readable GScript, start safe (the simulator check of the
     templates, no motion before the user's own points) and stay inside the robot's reach;
   - it does what its description says, in English and Vietnamese if it has both;
   - it loads nothing from anywhere (the frame would refuse it anyway) and hides no code
     (no packed or encoded scripts the reviewer cannot read).
4. The reviewer runs `npm run store`, signs the list and merges.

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
