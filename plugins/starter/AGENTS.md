# Making a plugin for Delta X Software Pro

This folder is a plugin for **Delta X Software Pro**, the app that runs Delta X robots,
conveyors and cameras. It starts as an example, *Square path*: change it into the plugin
the user asks for. This file is for the AI assistant doing that (and for people); read it
all before changing anything.

## What a plugin is

A plugin adds a tool to the app: **one web page** with its own controls, shown in a tab of
the app. It runs in a **sealed frame**: it cannot reach the network, the app's window, files
or devices by itself. It talks to the app only through the calls of `sdk/index.ts`, each
behind a permission the user agrees to when installing it.

**Most plugins never move a machine.** They read the project (robots, their reach and
position, taught points) and write **taught points** and **GScript programs**. The user
reads a program in the app's editor and runs it themself. A wrong program can still hurt
someone or break something when it runs: write programs the way this file says.

A plugin may ask for more ([More rights](#more-rights)): camera pictures, the journal,
devices, variables, its own files, named network addresses; control of the cell (only while
the user turns on its switch); a helper program outside the frame. Each makes the user trust
it more and is shown with a warning: ask only when the plugin cannot work without it.

## Rules

1. **Nothing from the network by the page itself.** No `fetch`, `XMLHttpRequest`,
   `WebSocket`, no `<script src>`, `<link href>`, `<img src>` or CSS `url()` pointing to a
   server, no CDN, no web fonts. The app blocks them all. Everything goes into the page:
   libraries are npm packages bundled by the build; pictures are inline SVG or `data:` URLs;
   a file the user brings comes from an `<input type="file">` (or `app.files.open()`). A
   plugin that must talk to a server uses `app.fetch()` with the address in `plugin.json`.
2. **No browser storage, dialogs or windows.** No `localStorage`, `sessionStorage`,
   `indexedDB` or cookies (the sealed page has none): keep settings with `app.save()` and
   read them with `app.load()`. No `alert`, `confirm`, `prompt`: show messages in the page.
   No `window.open`, no `<form>` submit, nothing that reaches `parent` or `top`.
3. **Ask for the fewest permissions.** In `plugin.json`, list only what the code uses:
   `project.read` for `app.project()`, `points.write` for `app.savePoint()`,
   `programs.write` for `app.saveProgram()`, and those of [More rights](#more-rights).
   `npm run check` compares them with the code.
4. **Your points begin with your namespace.** `namespace` in `plugin.json` (a capital
   letter, then 1 to 15 letters or digits) begins the name of every point the plugin saves:
   namespace `Square` → `SquareCentre`. Pick a short, specific namespace.
5. **Your programs replace only your programs.** The app marks a saved program as the
   plugin's by putting a comment line of its own above your first line. Saving a name the
   user already uses for their own program is refused with `conflict`: show it and let the
   user choose another name.
6. **Esc is STOP.** The SDK passes Esc on to the app, which stops everything. Never stop
   Esc from reaching the window (`stopPropagation`, `preventDefault` on keydown for Escape)
   and never use Esc to close something of your own.
7. **English and Vietnamese.** Every word the page shows and every comment in a program it
   writes exists in English (`en`) and Vietnamese (`vi`), with the same keys
   (`src/text.ts`). Follow `app.context().language` and `app.onContext()`. `plugin.json`
   gives `name` and `description` in both.
8. **The app's look.** Use the CSS variables the app sets (`--dx-bg`, `--dx-text`,
   `--dx-accent`, … see the top of `index.html`) so the page fits light and dark. The page
   fills a tab that may be narrow: lay it out for 600 px wide and up.
9. **Logic apart from the page.** Put what computes (paths, programs, geometry) in plain
   modules like `src/square.ts` and test them (`src/square.test.ts`). `src/main.ts` only
   draws the page and makes calls.
10. **Leave the kit's own files alone**: `sdk/`, `scripts/`, `dev/host.html`,
    `dev/host.js`, `GSCRIPT.md`. They come from the app; a newer kit replaces them.
    Change `dev/project.json` freely: it is the sample project of the stand-in.

## Files

| File | What |
|---|---|
| `plugin.json` | The manifest: `id` (`com.yourname.tool`, lowercase words with dots), `version` (`1.0.0`), `sdk` (1), `name` and `description` in `en` and `vi`, `author`, optional `homepage` (`https://…`) and `license`, `namespace`, `permissions`. |
| `index.html` | The page: its styles, and a `<!-- SCRIPT -->` line where the build puts the code. |
| `src/main.ts` | The code of the page; the build starts here. |
| `src/*.ts` | Your modules and their tests (`*.test.ts`, run with `npm test`). |
| `icon.svg` | The plugin's icon in the app (at most 256 KB). |
| `sdk/index.ts` | The calls to the app, typed. Import with `from "../sdk"`. |
| `dev/project.json` | The sample project the stand-in app gives the page. |
| `GSCRIPT.md` | The GScript reference: the language of the programs. |

## How to work

```bash
npm install          # once
npm run dev          # the stand-in app: http://localhost:5199
npm test             # the tests of src/*.test.ts
npm run typecheck
npm run check        # what the app would refuse, before building
npm run build        # dist/<name>-<version>.dxplugin
```

1. Set `plugin.json` first: a new `id`, `name`, `description`, `author`, `namespace` and
   the permissions the plugin needs.
2. Write the logic in modules with tests, then the page in `src/main.ts`.
3. **Try it in the stand-in app** (`npm run dev`, then open `http://localhost:5199` in a
   browser; with browser tools, use them). It runs the page in the app's sealed frame with
   the app's policy, answers its calls with the app's own code on `dev/project.json`, and
   builds the page again when a file changes (wait a second or two after saving). Its side
   panel shows the robots (tick *connected*, *homed*, *simulated*, change where the tool
   is), the programs the page saved with the app's GScript check, every call with its
   answer or refusal, and what the page keeps (`app.save`). The header switches English /
   Vietnamese and light / dark, and shows the result of `npm run check`. A page that did
   not build shows why. Esc in the page lights *STOP*.
4. From a script or browser tools, `window.dxDev` on the stand-in page tells what happened
   and changes the project:

   ```js
   dxDev.programs        // [{ id, name, device, source, problems }] saved by the page
   dxDev.calls           // [{ method, params, result | error }]
   dxDev.project         // robots and points now
   dxDev.storage         // what the page saved with app.save()
   dxDev.plugin          // the manifest and the check's errors and warnings
   dxDev.stops           // how many times STOP was asked
   dxDev.setRobot("robot0", { connected: false, homed: false, position: null })
   dxDev.setLanguage("vi"); dxDev.setTheme("dark")
   await dxDev.setStorage({ ...dxDev.storage, robot: "robot1" })  // then the page loads again
   await dxDev.reload(); await dxDev.reset()
   ```

   The page is in a sealed frame of another origin: browser tools that read the page's text
   or find its elements do not see inside it. Click and type in it by position, from a
   screenshot. A `<select>`'s list may not show in screenshots: to pick a robot or an
   option, have the page keep the choice with `app.save()` and set it with
   `dxDev.setStorage()`. Changing `dev/project.json` starts the stand-in again from the new
   sample: programs, points and kept data are forgotten. Another port: `PORT=5300 npm run dev`.

   Check every state the user can meet: no robot, a robot not connected or not homed, a robot without reach limits
   (`workspace: null`), English and Vietnamese, light and dark, a narrow window, a refused
   call.
5. `npm test`, `npm run typecheck`, `npm run check` (no errors; read the warnings) and
   `npm run build`. Tell the user what you tried and how, and what you could not.
6. The user installs `dist/*.dxplugin` in the app: **Plugins → Install from file…**. They
   try it first on a **simulated robot** (the app's simulator), then on their machine.

## The calls (`sdk/index.ts`)

```ts
import { AppError, connect } from "../sdk";
const app = connect();   // once, at the start of main.ts
```

| Call | Needs | What |
|---|---|---|
| `app.project()` | `project.read` | `{ name, robots, points }`. A robot: `id`, `name`, `model`, `modelName`, `connected`, `simulated`, `homed`, `workspace` (`{ radius, zMin, zMax }` in mm, or `null`), `position` (`{ x, y, z }` of the tool, or `null` when not known); on a six-joint arm (`arm: true`, the Elbot) also `tools` and `toolName` (its named tools, `useTool`) and `frames` and `frameName` (its work frames, each `{ name, origin, xPoint, planePoint }`, `useFrame`). Points: `{ name, x, y, z }`. |
| `app.onProjectChange(fn)` | – | A robot was added, connected or homed, a point taught: call `app.project()` again. Positions change all the time and are not announced: read them when you need them (the moment the user presses *Teach here*), or call `app.project()` about twice a second only while the page shows where the tool is. |
| `app.savePoint({ name, x, y, z })` | `points.write` | A taught point; the name begins with the namespace (letters, digits, `_`, at most 40). |
| `app.saveProgram({ name, source, device? })` | `programs.write` | Creates the program (1 to 80 characters of name), or replaces the one this plugin made under that name. `device`: the robot's `id` it runs on. Returns `{ id, name }`. |
| `app.dryRun({ source? \| program?, device?, homed?, path?, show?, name?, scene? })` | `programs.try` (+ `view.draw` with `show`) | Tries the program on the robots' simulated twins: nothing moves. Returns the report: `verdict`, `error`, `collisions` with the table and keep-out boxes, each robot's travel and time, its path with `path`. `program` only one this plugin saved. `show` plays it on the robot in the Workspace panel's 3D view. With `show`, `scene` (`TryScene`) draws boxes around the robot (a pallet's boards, a machine) and the parts its tool carries: a part lies at the tip each time the tool comes on, rides with it and stays where the tool goes off. Drawn only, not checked. Try every program you write before offering to run it. |
| `app.showPath({ device, name?, points })` | `view.draw` | Shows a path at the tool's tip (robot mm, 2 to 3000 points, `tool` on or off) on the robot in the 3D view, played at 100 mm/s. On a six-axis arm the line is drawn but the arm is not posed along it. Nothing moves and nothing is checked: dry-run the program (with `show`) for that. |
| `app.openProgram(id)` | – | Shows the program in the app's editor. |
| `app.load<T>()` / `app.save(value)` | – | The plugin's own JSON for the open project, at most 1 MB. |
| `app.readDrawing(fileName, text, width, detail?)` | – | An SVG or DXF text as strokes in mm (`[x, y][][]`), `width` wide, centred on 0, Y up. |
| `app.drawingProgram(request)` | – | The app's own drawing program for strokes (one group per pen): heights, speeds, pen changes, a tilted surface; returns `{ source, strokes, stats, seconds, reach }`. Use it for anything drawn with a pen or a tool along lines. |
| `app.context()`, `app.onContext(fn)` | – | `{ language: "en" \| "vi", theme: "light" \| "dark", colors }`. |
| `app.stop()` | – | STOP everything, as the app's STOP button. |

Every call returns a promise. A refusal is an `AppError` with a `code` (`permissionDenied`,
`invalidArgument`, `conflict`, `notFound`, `busy`, `unsupported`) and a `message` in
English: catch it and show it in the page. For the codes the user can meet (`conflict`,
`busy`), show your own words in the user's language, as the example does.

## More rights

`"sdk": 2` in `plugin.json`. The calls, each with its permission:

| Call | Needs | What |
|---|---|---|
| `app.visionJobs()`, `app.picture(job)` | `camera.read` | The vision jobs; a fresh picture of a job's search area (`{ width, height, jpeg }`, JPEG base64). |
| `app.visionFound(job)` | `camera.read` | `picture(job)` and the parts the job's own finder saw on it: `parts: [{ part, name, cx, cy, length, width, angle, unclear }]`, pixels of that picture, angle counter-clockwise on screen (`null` when round). For proposing boxes. |
| `app.journalPicture(path)` | `camera.read` | The picture of a failed part the journal kept. |
| `app.journal(from?, to?)` | `journal.read` | The production report of a period. |
| `app.devices()`, `app.deviceLog(options)` | `devices.read` | Devices with state, position, inputs; the command log. |
| `app.variables.list/get` · `.set(name, { type, value })` | `variables.read` · `variables.write` | Not names that begin with another plugin's namespace. |
| `app.files.list/read/write/delete` | `files` | Its own folder in the project; paths like `a/b.txt`; 12 MB a call (`append` for more). |
| `app.files.open(ext)`, `app.files.save(name, body)` | `files.pick` | The user picks in the system's dialog; `null` when they cancel. `files.export(folder)` also needs `files`. |
| `app.fetch(url, options)` | `network` | Only the origins listed in `"network": ["https://my.server"]`. No redirects. `file` sends a file of its folder, `saveTo` writes the answer there. |
| `app.controlState()`, `app.act(device, action)`, `app.run(program)`, `app.stopProgram(program)` | `devices.control` | Refused (`controlDisabled`) until the user turns on *Allow this plugin to control* in the Plugins panel (off each time the app starts), and while a program runs (`cellAuto`). Every command goes through the engine's checks and is written in the journal with the plugin's name. Show the switch's state in the page; never retry a refused move by yourself. |
| `app.helperState()`, `app.helper(path, options)` | `helper` | A program in `helper/`, run by the app (`"helper": { "command", "args", "finder" }`); `{port}` in `args` is its port. With `"finder": true` it answers Vision (the Delta X Detector API). Installed from a file only in developer mode. |
| `app.useFinder(job, classes, minConfidence?)` | `helper` (a finder) | The job finds its parts with this plugin's finder: one part per class name, a class gone turns its part off. Refused (`cellAuto`) while a program runs. |

With `"sdk": 3`, a phone (needs an app of SDK 3 or newer):

| Call | Needs | What |
|---|---|---|
| `app.phone.open({ openDoor? })`, `.close()`, `.state()`, `.zero()` | `phone` | Link a phone: `link.links[].qrSvg` is the QR code to show (an SVG text), the phone scans it. Then `pose` (mm, the camera's axes), `seen`, `hold`, `spray`. `openDoor: true` asks the person at the computer to turn on the app's remote door, which the phone reaches; `cancelled` when they say no. |
| `app.phone.onChange(fn)` | `phone` | The phone moved or a button changed: up to about 30 times a second, after the first phone call. |
| `app.phone.drive({ device, on, scale?, turn?, feed?, turnTool?, spray? })`, `.stopDrive()` | `phone`, `devices.control` | The app's own drive: while `on`, the plugin's switch is on and the phone's *Hold to move* is held, the robot's tip follows the phone (scaled, within 150 mm, at most `feed` mm/s). `drive.target` in the state is where the tip is sent. It stops on release, a lost phone, Esc, the window losing focus, the switch, and when the page closes. `spray: true` shows a *Spray* button on the phone (`spray` in the state). |

`"panel": { "place": "right" }` lists the plugin under **+ Add panel** of the workbench.

The stand-in app plays these calls: a drawn camera picture, files and variables in memory,
the robots of `dev/project.json` moved only while its *Allow this plugin to control* box is
ticked, and `fetch` from the browser (the server must allow it). Its phone is a pretend one:
after the page calls `app.phone.open()`, `dxDev.phone({ connected: true })` joins it (tracked in
AR), then `dxDev.phone({ hold, spray, at: [x, y, z], turn: [w, u, v] })` holds its buttons and
moves it (mm and degrees from where the button went down); the drive moves the sample robot
after it, and `dxDev.phoneState` is what the page is told. It runs no helper program: run
yours by hand and open the stand-in with `?helper=http://127.0.0.1:<port>`; the helper must
allow the stand-in's origin (CORS).

## Programs

A program is GScript text (`GSCRIPT.md`): G-code commands for the robot, plus variables,
`IF`, `WHILE`, `FOR` and functions. Every program a plugin writes that moves a robot:

```gscript
; <What it does, in the user's language>
; <Check the heights and speeds on your machine, then tick Checked next to Run.>

#Square_WorkZ = -400   ; <height of the work>
#Square_SafeZ = -350   ; <height between moves>
#Square_Speed = 100    ; mm/s

assert(#Checked == 1 OR #robot0.Simulated == 1, "<Check … first, then tick Checked next to Run>")

G28                    ; <home first>
G01 X-30 Y-30 Z[#Square_SafeZ] F[#Square_Speed]
G01 Z[#Square_WorkZ]
...
G01 Z[#Square_SafeZ]
```

- **It waits until checked.** Because of the `assert` the app does not start it on a real robot
  until a person ticked *Checked* next to Run (needs `"sdk": 4`). The tick belongs to that
  program and its text; never write `#Checked = …` yourself. On a simulated robot
  (`#<robot id>.Simulated == 1`) it runs as it is, so it can be tried at once. Put the
  `OR #<id>.Simulated == 1` only for the robot it is saved for, and only when that id is a
  plain name (letters, digits, `_`).
- **Its variables carry its name.** Variables belong to the whole project: two programs that
  both write `#Speed` change each other. Write the text with short names and finish with
  `own("Square", text)` of the SDK, which turns `#Speed` into `#Square_Speed`. Names it only
  reads (a taught point, a list) stay as they are.
- **The right tool lines for the robot.** Selecting and switching a vacuum cup, a gripper or
  a pen differ from one robot to another: take them from *End effectors* in `GSCRIPT.md`
  for the robot's `model` (Delta X 3 vacuum: `M360 E0`, then `M03 D4` on and `M05` off;
  Delta X 2: `M03` on). Give the tool time to grip and let go (`G04 P<ms>`), as a variable.
- **Heights and speeds are variables at the top**, with a comment each, so the user changes
  them in one place.
- **Home first** (`G28`), move between places at the safe height, go down only where the
  work is, come back up at the end.
- **Check the reach before writing it.** Every X, Y must be within `workspace.radius` of 0,
  every Z between `workspace.zMin` and `workspace.zMax` (Z is negative, below the robot). If
  a point is outside, say so in the page and do not create the program. When `workspace` is
  `null`, say that the reach was not checked.
- **Numbers**: millimetres and mm/s, at most 2 decimals, no `-0`.
- **Waiting for the user** inside a program: set a variable to 0, show a message with
  `logMessage("…")`, then `WHILE #Ready == 0` / `delay(200)` / `ENDWHILE`; the user sets
  `#Ready = 1` in the app's Variables panel.
- Point at `#Name` values the user taught (`G01 X[#Pick.X] Y[#Pick.Y] Z[#Pick.Z]`) rather
  than copying numbers, when the plugin builds on taught points.

Operators (`AND`, `OR`, comparisons, arithmetic) are under *Expressions* in `GSCRIPT.md`.

The stand-in app runs the browser version of the app's GScript check on every saved
program and shows its problems. That check knows the language (blocks, expressions, labels,
calls) and the commands' names; it does **not** know values: a variable or taught point
that does not exist, a command parameter out of range, a point out of the robot's reach.
"No problems" is not "safe": the plugin checks the reach and values itself (above), and
the `assert` lines stop a program whose values are wrong. The app checks again in its
editor; a program is only run by the user.

## Before you say it is done

- [ ] `plugin.json` has the user's own `id`, `name`, `description` (en and vi), `author`,
      `namespace` and only the permissions used; `package.json` has its `name` and the
      same `version`. The example's files you no longer use are gone.
- [ ] `npm run check` has no errors; `npm test`, `npm run typecheck` and `npm run build` pass.
- [ ] Tried in the stand-in app: the main task end to end, no robot, a robot not connected,
      English and Vietnamese, light and dark, a narrow window; the programs it writes have
      no problems in the GScript check and follow *Programs* above.
- [ ] Told the user how to install `dist/*.dxplugin` and to try it on a simulated robot
      first, and what was not tried (a real robot: only the user runs one).
