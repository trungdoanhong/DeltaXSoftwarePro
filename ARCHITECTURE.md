# Architecture

Delta X Software Pro is a desktop app (Tauri 2) with a Rust core and a React/TypeScript UI.
It connects to Delta X robots, conveyors, encoders and sliders, lets the operator control
them, and runs GScript programs. An MCP server lets AI assistants see and (when allowed)
control the same core.

Read `docs/product-brief.md` (Vietnamese, to be translated) for who the app is for, the v1
scope and the "hard truths" the app must match. This file is how the code is organised.

For code paths and review roles see the [module map](docs/engineering/modules.md).
The [decision log](docs/engineering/decisions.md) explains the main tradeoffs.

## Principles

1. **The core does not know the UI.** Everything works headless: tests, the MCP stdio mode
   and the desktop shell call the same `Engine`.
2. **Contract first.** Shared types, errors, events and port traits live in
   `deltax-contract`; the UI mirrors them 1:1. Crates talk through traits, not each other.
3. **Simple first screen, depth on demand.** Detected device → Connect → control in two
   clicks. Everything else opens when asked for (panels, palette, settings).
4. **User data saves itself.** Projects are folders of plain text files, written on change.
5. **Safety rules are code, not conventions** (`docs/product-brief.md` §6.4): one command in
   flight per device, quarantine after a timeout, never resend motion, Stop always works,
   manual motion blocked while a program runs, faults reset only by the operator.
6. **Hardware truth comes from documents and recordings**, not from the legacy code's
   structure: `docs/reference/devices/` and `fixtures/`.

## Layout

```
Cargo.toml                    workspace version and license (Apache-2.0)
crates/
  deltax-contract/   ★ types.rs, error.rs, events.rs (Bus), ports.rs (traits, memory_link)
  deltax-link/         serial + TCP line links, port list, hot-plug watcher, Modbus (client
                       gateway, server, simulated module)
  deltax-protocol/     sans-IO device dialects: profiles (data) + families (code), kinematics
  deltax-device/       sessions, command broker, cell supervisor, device log, hold-to-jog
  deltax-gscript/      GScript analyzer, reference, multi-worker runtime
  deltax-project/      settings, autosaved project folder, variables
  deltax-sim/          device simulators (independent of deltax-protocol) + `dxsim` binary
  deltax-vision/       cameras, part finding, camera → robot calibration, practice scene
  deltax-core/       ★ Engine facade: the only API the shell and MCP call
  deltax-mcp/          MCP server (stdio + loopback HTTP) and its controller
  deltax-remote/       the remote door: HTTP server for paired browsers (pairing, calls, events)
src-tauri/             desktop shell: commands, event streaming, plugins, packaging
profiles/              device profiles (*.toml), embedded in deltax-protocol
fixtures/              conformance programs, recorded wire sessions
shared/                robot3d renderer and vision board spec
plugins/               SDK, development host, build tools and extensions
web/phone/             the page a phone opens to be tracked (published on GitHub Pages)
tools/elbot-pendant/   firmware of the Elbot touch pendant, a client of the remote door
scripts/               version, folder order and handover checks, 3D model builders
docs/                  engineering guides, product brief, device reference
src/                   React UI
  api/               ★ types.ts, commands.ts (Api), index.ts, errors.ts, mock/ (browser backend)
  store/             ★ app.ts (reactive snapshot), buffers.ts (log/output rings), ui.ts,
                       events.ts (fan-out), eventLoop.ts (bootstrap), vision.ts (the only
                       reader of the Vision set-up)
  i18n/              ★ index.ts, shared.ts + one dictionary per UI owner
  styles/            ★ tokens.css (design tokens, light/dark), base.css (utility classes)
  workspace/         ★ panels.ts (panel registry), actions.ts (palette actions)
  panels/            ★ index.ts registers panels; one folder per panel
  screens/, features/, components/
  testing/             readers of the Rust source for the contract tests
```

★ = shared contract. Coordinate changes with the lead and affected reviewers.

## Dependencies between crates

```
deltax-contract ◀── deltax-link
                ◀── deltax-protocol
                ◀── deltax-device
                ◀── deltax-gscript
                ◀── deltax-project
                ◀── deltax-sim
                ◀── deltax-vision
all of the above ◀── deltax-core ◀── deltax-mcp    ◀── src-tauri
                                 ◀── deltax-remote ◀──
```

Feature crates never depend on each other. They meet through the traits in
`deltax-contract` (`ports.rs`, `protocol.rs`):

| Trait | Implemented by | Used by |
|---|---|---|
| `LinkOpener` / `LineSink` / `OpenLink` | `deltax-link` (serial, TCP), `deltax-sim` (in-memory), engine wrapper | `deltax-device` |
| `Protocol` / `ProfileSource` | `deltax-protocol` (`ProfileRegistry`) | `deltax-device`, engine |
| `DeviceGateway` | `deltax-device` (`DeviceManager`) | `deltax-gscript`, engine, MCP |
| `CellGate` | `deltax-device` | `deltax-gscript` |
| `VarStore` | `deltax-project` (`ProjectStore`) | `deltax-gscript`, engine |
| `ScriptExtension` | engine (`vision_ext`: `detect`, `readDetection`, `waitForPart`; `tracking_ext`: `captureAndDetect`, `claimObject`…) | `deltax-gscript` |

`deltax-sim` must not use `deltax-protocol`: the simulator is written from the device
documents so that it cannot share a misunderstanding with the app's protocol code.

## Data flow

```
operator ─▶ React ─invoke─▶ src-tauri command ─▶ Engine ─▶ DeviceManager ─▶ session task ─▶ link ─▶ device
AI ─▶ MCP tool ───────────────────────────────▶ Engine        │  broker: FIFO, one in flight,
phone ─▶ browser ─HTTP─▶ deltax-remote ───────▶ Engine        │
script worker ─▶ DeviceGateway ───────────────────────────────┘  owner, timeout, quarantine
                                                                  ▼
UI stores ◀─ batched Channel ◀─ src-tauri ◀─ Bus (CoreEvent) ◀─ every module
```

- **Commands** are raw lines (`send_command`) or typed `DeviceAction`s (`device_action`).
  `deltax-protocol` turns an action into lines for the device's model, classifies every
  received line (ack / data / error / unsolicited) and keeps the device's `DeviceState`.
- **What a reply does not say, the app asks.** After a raw line completes, the protocol may
  name follow-up queries (`Protocol::follow_up`: the position after a program's own `G28`);
  the broker sends them next, ahead of the queue, as the app's own commands.
- **Events** carry whole snapshots (`DeviceInfo`, `WorkerInfo`, `CellState`…); the UI never
  merges partial updates. High-volume streams (`log`, `workerOutput`) go to ring buffers,
  not the reactive store.
- **A line may carry bytes** (`Outgoing::payload`, written right after it: the Elbot's
  joint buffer blocks), and **a command may need a beat while it runs**
  (`Protocol::keep_alive`: the session writes it between replies, outside the history; the
  Elbot turns the output of a path off when it stops).
- **An arm's tip path** (`deltax-protocol` `robot/ebuf.rs`, `robot/buffer.rs`): a program or
  console move that turns a tool, or that carries `OUT` (an output on along the path), is
  planned by the app at the tip, checked like any move, and uploaded to the Elbot's joint
  buffer (`EBUF`, played by `G120` or by the output watch `ARC:RUN`). Typed moves (Go to,
  jog clicks) stay the firmware's own G01.
- **Timing-critical paths** (hold-to-jog heartbeat, script waits, timeouts) run in Rust
  tasks. The UI sends intents and renders.

## The cell (safety supervisor)

`CellMode`: `ready` → `autoRunning` (a program holds it) → `ready`; any device timeout,
dropped link mid-command or runtime fault → `faulted`: all devices are stopped, all workers
end, the faulty device is **quarantined** (every command refused) until a new connection
session. `cellRecoverDevice` reconnects it. A person in the app or a paired
browser can request `cellResetFault(confirmSafe)` after checking the cell.
The engine rejects AI and plugin resets with `confirmRequired`. `stopAll`
works in every mode for every caller.

**Control permissions depend on the caller.** The engine checks `CommandOrigin`.
MCP control requires the local AI switch. Plugin control requires a grant for
that plugin. Which command each door lets through is one table,
`deltax-core/src/policy.rs`.
Lines a profile marks `operator_only` (stored settings, network setup) are
refused by the protocol for AI clients and programs alike. Follow the
[engine checks](crates/deltax-core/src/lib.rs) and the [table of rights](crates/deltax-core/src/policy.rs)
together when reviewing access changes.

**Updates never restart a working cell.** Installing an update restarts the app, so the
shell (`src-tauri/src/updater.rs`) refuses it (`busy`) while any device is connected or any
program runs. Only the operator's UI can ask: the updater plugin's own commands are not
allowed in the webview and the MCP server has no update tool. See
[docs/release.md](docs/release.md).

**After a stop, only Home.** `Emergency:Stop` latches in the robot's firmware: it queues or
refuses every later command and would run the queue when resumed. `RobotState.stopped`
mirrors that latch. While it is set the protocol admits only questions and `Emergency:…`
(anything else fails at once with `ErrorCode::Stopped`, without a timeout or a fault), and
only the typed Home action clears it, by sending `Emergency:Resume` as its first line.
Connecting sends questions only, so it never resumes a robot behind the operator's back;
absolute mode and the cautious motion setup are part of Home.

## The line connection

- **A PLC or I/O module is a device like any other** (kind `io`, profile `modbus-io`,
  protocol family `signals`). Its link is a *gateway* in `deltax-link/src/modbus`: it speaks
  Modbus to the device and the text lines of `deltax_contract::signal_lines` to the rest of
  the app (`DEF`, `POLL`, `Name=value`, `Name?`, `Ok`, `Error:`). So the broker, the log, the
  console, the cell's faults and the simulator work for it without special cases.
- **GScript has no functions for signals.** A program reads `#io0.Name`, `#device0.Text`,
  `#robot0.I0` (device fields, only while the device is connected) and writes with a device
  line, `io0 Name=value`, which waits for `Ok` like any command.
- **The PLC door** (`deltax-core/src/line.rs`, `deltax_core::plc` for the register map) is a
  Modbus TCP server. What a PLC writes becomes a `LineAsk` on a channel to one engine task,
  which calls the same engine commands as the operator screen (`run_cell`, `stop_cell`,
  `home_cell`) with `Door::Plc`. Buttons use the same path with `Door::Button`. The door is a
  setting of the computer (`Settings.line`, changed only by `set_line_settings`, never by
  `set_settings`); buttons and the emergency-stop signal are the project's (`line.json`).
- **The emergency-stop signal** locks the cell (`CellState.interlock`) while it reads pressed
  or cannot be read, while `line.json` is damaged, and while another project is being opened.
  One check in `deltax-device` (`CellInner::admit`, `begin_auto`, `reset_fault`) refuses
  everything but questions and STOP, from every door; no command checks it for itself. A press
  also raises a cell fault (`ErrorCode::EmergencyStop`), and so does losing the signal while
  anything moves. It is a software stop.
- **Files.** Every JSON file of a project or of the app is read and written through
  `deltax_contract::files`: written whole or not at all, and a damaged one is kept as
  `<name>.bad` before anything replaces it. `Engine::file_problems` lists what is damaged or
  cannot be saved, and `CoreEvent::Files` tells the UI. A damaged `line.json` locks the cell
  and a damaged `operator.json` refuses Run until someone saves that setup again.
- **Ids of products and Vision jobs** come from a counter saved with the project (`next_id`):
  the id of a deleted one is never given again.
- **Products and their Vision jobs** (`operator.json`, `deltax-core/src/operator.rs`): each
  `OperatorProduct` names a job for every role (`ProductJob`; every product names one for each
  role, checked on save). `VisionExtension::job_named` turns a role a program asks for
  (`detect`, the tracking commands) into the chosen product's job, so a program never names a
  product's job. `Engine::select_product` is the one way to change the product, for every
  door (operator, PLC register, the program command `selectProduct` by name, code or number):
  while the cell runs only to a product with the same programs, and then the journal ends the
  run as `RunEnd::Changeover` and starts the new product's (`ProductionStore::changeover`).
  `CoreEvent::Operator` tells the UI.
- Not done: the app does not stop the cell when the PLC disconnects (the PLC can watch the
  heartbeat register), and STOP does not change the outputs of an I/O module.

## Dry runs

`Engine::dry_run` (`deltax-core/src/dry_run.rs`, the MCP tool `dry_run`) plays a saved
program or a text on a **twin** of the cell and reports how it went; nothing of the app
changes, so it is a read tool and needs no "Allow AI control".

- The twin is a second `Engine` (`Engine::build` without the port watcher) on a thread of its
  own, on a current-thread tokio runtime whose clock is **paused**: the simulators, the
  program's waits and the practice cameras all use that clock, so a minute of program takes a
  moment and the simulated time is the cycle time. A minute of real time stops it (`tooSlow`).
- It opens a copy of the project folder in a scratch folder (hidden files left out: the
  production journal, failed-part pictures, the trash), removed afterwards. The project is
  flushed first.
- Its `LinkOpener` opens only simulators: every device whose profile a simulator plays (or
  the simulated I/O module) is re-linked to one; others stay disconnected and a note says so.
  A robot or slider the app has homed starts homed, a robot where the real one stands; the
  request can ask for all homed or none.
- `VisionService::keep_to_practice` refuses real cameras and external detectors in the twin;
  practice cameras, virtual ones and picture files work. The line's buttons and
  emergency-stop signal are cleared in the twin.
- The robots are read from their simulators every 10 ms: start, end, the box the tool stayed
  in, distance, time moving, an optional path; the X2/X3 simulators count tool switches
  themselves (`toolSwitchedOn`), so a switch shorter than a sample counts. Device lines and
  errors, the program's output and the changed variables come from the twin's bus and store.
- **A program's check** belongs to one program and its text: `deltax-gscript/src/check.rs` says
  whether a text asks for it (`assert(#Checked == 1 …)`), `programs/programs.json` keeps who was
  ticked (`check`: hash of the text, devices), `Engine::check_for_run` refuses a start on a real
  device without it, and the run itself reads `#Checked` from its own answer
  (`RunRequest::checked`), never from a variable. `VarStore::set_from` names the program that
  writes; `deltax_contract::vars` is the one rule for what a write does to a point. Only a person
  at the app can tick (`set_program_check`).
- **Collisions** are checked against what the project describes, nothing else: each robot's
  `DeviceOptions::table_z` and `keep_out` boxes (robot mm; dry runs only, never sent to the
  robot, refused by `check_cell` when they cannot be) and the bins of vision jobs whose camera
  is calibrated for that robot (or of every job, with one robot): walls with the tool's radius,
  the floor. The way between two samples is checked every millimetre; each obstacle (and a
  bin's wall and floor apart) is reported once, with the first line and point, the deepest and
  how often. A collision does not stop the run.
- A Delta X S has outputs, not one tool: its simulator counts outputs switched on
  (`outputsSwitchedOn`).
- The program editor's **Dry run** button sends the editor's text (saved or not) and shows the
  report in a third tab under the editor; the remote door allows it to the engineer.
- Not played: real cameras, the PLC door, devices without a simulator, obstacles the project
  does not describe. One dry run at a time (`busy`).

## The GScript reference

`Engine::gscript_reference` is the one description of the language: the editor's completion
and hover help, the *GScript reference* panel (`src/panels/reference/`), the MCP tool
`gscript_reference` and the plugin kit's `GSCRIPT.md` all read it. Each entry of the language
also carries `summary_vi`, from the table in `deltax-core/src/reference_vi.rs`; a test fails
when an entry has no Vietnamese or the table names one that is gone. Device commands come
from the profiles, in English only.

The panel's lessons (texts in the program dictionary, list in `guides.ts`) are saved under
`fixtures/gscript/guides/` by their UI test; `crates/deltax-core/tests/dry_run.rs` checks
every lesson with the analyzer, checks that what it points to is in the reference, and
dry-runs the ones that move a robot on a simulated Delta X 3.

## Roles and the remote door

- **Two roles**, `Role::{Operator, Engineer}`, decided by the core and mirrored by the UI
  (`useAccess`). The engineer password is the computer's, not a project's:
  `<data dir>/access.json` (`deltax-core/src/access.rs`: PBKDF2-HMAC-SHA256, a lock after
  wrong tries, re-read when another process changed the file). The app's window starts as
  engineer and becomes operator when the operator screen opens (`LocalRole` in `src-tauri`);
  the role of the window is a guard against a wrong tap, the role of a browser is enforced.
- **`deltax-remote`** is the remote door: an HTTP server (axum) on every interface, off by
  default (`Settings.remote`, changed only by `set_remote_settings`, never by `set_settings`).
  - `GET /` and the built interface's files; `GET /api/hello`; `POST /api/pair` (a six-digit
    code shown at the app, 5 minutes, 5 tries, then a cookie); `POST /api/call` with
    `{ name, args }`; `GET /api/events` (server-sent events); `POST /api/forget`.
  - `deltax-core/src/policy.rs` is the whole policy, for this door and for the window, the AI
    tools and plugin pages: every command of `src/api/commands.ts` has exactly one row —
    `Read` and `Operate` for a paired browser, `Engineer` after the engineer password (8
    hours, in memory), `Computer` never through the door (file dialogs, updates, the switches
    of the doors, allowing a detector's command). `deltax-core/tests/policy.rs` reads
    `commands.ts` and the methods of `Engine`, and fails when one has no row or does not take
    its caller. An operator's `device_action` is `home` only.
  - **Direct Operator access** is off by default. On a trusted network, configure
    `<data dir>/lan-operator.json` and restart the app. Remove the file and restart to disable.
    A headless installation accepts the server's private IPv4 address as a JSON string.
    A desktop installation requires Remote to be enabled and uses a separate format,
    for example `{"interface":"wlan0","network":"192.168.1.0","hostname":"deltax-pi5.local"}`.
    This pins the interface to that private IPv4 /24. Another network using that subnet
    on the same interface also matches.
    On Linux, `{"interface":"wlan0","network":"wifi","hostname":"deltax-pi5.local"}`
    follows the current Wi-Fi client's IPv4 subnet, including non-/24 and public ranges.
    The radio must report infrastructure client mode and carrier. Hotspot mode (including
    DeltaX-Setup), missing link information and unsupported platforms fail closed. A change
    of link generation, interface address or mask invalidates the previous LAN session.
    Use the interface's current IP or the specified local hostname and the Remote port.
    Browsers on the matching subnet can start a 12-hour in-memory session with
    `POST /api/lan-operator`. Everyone on that network (including wired clients and clients
    behind a local NAT) can Home and Run. Sessions are tied to the peer address and browser cookie.
    This checks the network prefix, not the browser's SSID. Enable only on trusted networks.
    Engineer still needs the password. Use `/?pair=1` for permanent pairing.
    `DELTAX_MAINTENANCE_NO_AUTO_CONNECT=1` suppresses automatic device connections
    during a maintenance restart without changing project settings.
  - **Extra rights** (`PairedDevice.grants`: `jog`, `outputs`, `motors`, `teach`, `link`,
    `programs`) let an Elbot pendant do more without the password. They are kept with the
    pairing in `remote.json`, given by an engineer in Settings → Access, and one device at a
    time has them. The `elbot-pendant*.id` files of earlier versions are taken over once.
  - Calls reach the same `Engine` methods as the window, with `CommandOrigin::Api`; runs are
    journalled with `Door::Remote`. A paired person may reset a fault; AI still cannot.
  - Remote Home calibration uses a separate engineer review tied to a session
    and an Elbot connection. It can write a reference. Vision Home Recovery
    is a local simulator review only. Its commands are classified as local.
  - Checked on every request: the cookie (only its hash is stored, `remote.json`), `Origin`
    equal to `Host`. Not there: TLS. The door is for a trusted network.
  - Events: each message carries the newest log sequence as its id; a browser that
    reconnects sends it back and first gets `Engine::resync_events`, the current state.
  - **A phone tracked in space** (stage 39) uses three more routes, open to anyone who has the
    one-time code of the link a plugin opened (`Engine::phone_link_open`; a new link ends the old code, 20
    wrong codes close it): `GET /phone` (the door's small page that a phone's page opens in a
    second window), `POST /api/phone/offer?code=` (the phone's WebRTC offer, `Origin` equal
    to `Host`) and `GET /api/phone/answer?code=&id=` (the window's answer); `GET
    /phone/sheet.svg?square=` is the sheet to print. The phone's page itself
    (`web/phone/index.html`) is public on GitHub Pages (`/phone/`, the `gh-pages` branch):
    a phone gives its camera only to an HTTPS page. After the hand-over the phone talks to
    the app's window alone over a WebRTC data channel (`src/features/phone/phoneLink.ts`):
    JPEG pictures (or its WebXR AR pose), the hold and Spray buttons in, what to show out.
    The window asks the core for each picture's pose (`phone_pose`,
    `crates/deltax-core/src/phone.rs`; the phone's camera taught once and kept in
    `<data dir>/phones.json`, else a usual phone lens). There is no Phone panel: a plugin
    with the `phone` permission opens the link and reads the phone
    (`src/features/phone/forPlugins.ts`), and with `devices.control` sets up the window's
    one drive (`src/features/phone/drive.ts`), which moves a robot through the same follow
    as the workspace view's mouse: only while the phone's button is held, the plugin's
    switch is on, the cell is ready for manual motion and the pose is fresh (300 ms).
    The core starts it as `CommandOrigin::Plugin` (`phone.follow`), journals it, and asks
    again at every target, so the switch ends a motion that goes on. The window asks before
    it opens the door for a plugin (`src/features/access/DoorConfirm.tsx`).
    Each plugin page owns its own requests. STOP (including Esc in the frame), lost focus,
    loss of tracking or control, Auto and page teardown disarm the drive and invalidate
    pending checks. A late reply cannot restart it or stop a new owner's drive.
    Delta X Paint's *By hand* page uses `phone.sheet` for the
    grid size and camera teaching. In *AR + sheet* a registration picture gets a pose back
    in its acknowledgement and never enters the drive. The phone registers its XR poses
    to the grid between holds. The window applies the selected work frame's axes to moves
    and turns, sends robot coordinates to follow and gives the plugin a local `drive.sample`
    for replay with `useFrame`.
- **Without a window**: `deltax-pro serve` (`src-tauri/src/headless.rs`) builds the same
  `Engine`, serves the embedded interface through the door (always open there) and never
  starts the webview. `deltax-pro remote pair | password` write the same files the running
  app watches.
- **Frontend**: `makeApi(transport)` in `src/api/commands.ts` builds the one `Api` from an
  `invoke`, an event subscription and the native dialogs. The Tauri and remote
  transports both use it. The browser mock implements the same interface,
  so a command added to `Api` exists at every door or is refused by name. The page served by
  the door carries `<meta name="deltax-door" content="remote">`. A paired operator gets only
  `<OperatorScreen/>`.

## Frontend contract

- `src/api/types.ts` mirrors `deltax-contract` (camelCase, tagged unions on `type`, events on
  `kind`). `src/api/commands.ts` declares `Api`: one method per Tauri command, the command
  name is the snake_case of the method name, arguments are passed by the names shown there.
- `src/api/index.ts` exports `api`: the Tauri implementation inside the app, the **mock
  backend** (`src/api/mock/`) in a plain browser (`npm run dev`). The mock combines feature slices
  over one in-memory `db` and must behave like the core closely enough to develop and
  screenshot every screen without hardware.
- Every rejected call rejects with `{ code, message }`. Show errors with `ui.toastError(e)`
  or inline using `t("error." + code)`; `message` is English detail for logs and AI.
- State: `useApp` (settings, project, profiles, devices, cell, programs, workers, vars,
  mcp), `useUi` + `ui.*` actions (view, selection, modals, toasts), `logBuffer` /
  `outputBuffer(program)` with `useRing`, `onCoreEvent(kind, cb)` for anything else.
- Text: `useT()` / `t(key, vars)`; English and Vietnamese for every key, in the owner's
  dictionary. No hard-coded user-facing strings. One word for each notion:
  `src/i18n/glossary.ts`, checked over every text. The core writes in English;
  `src/i18n/diagnosticsVi.ts` says the messages of the GScript checker in Vietnamese.
- Style: only tokens from `styles/tokens.css` and classes from `styles/base.css`; component
  CSS sits next to the component. Must look right in light and dark. Dialogs, menus,
  segmented buttons, number fields and error notes come from `src/components/` only
  (`kit.test.ts`).
- Panels declare layout companions, expansion and search aliases in `src/panels/index.ts`.
  Palette actions use `registerAction`. Plugin metadata supplies optional search keywords.
  Consumers read `src/features/plugins/catalog.ts` without importing the panel component.
- `src/api/motionReadiness.ts` interprets Home, STOP, faults and running programs for
  every screen, and `src/store/inUse.ts` says which device a screen means when nobody
  named one. The engine still checks commands. `src/api/programState.ts`
  defines active worker states and the ordered start list shared with the mock.
- `src/api/contract.test.ts` reads the core's Rust source and holds `types.ts`, the
  arguments and answers of every command, the remote door, the plugin rights and the PLC
  addresses against it. A serde form it does not know fails the test
  (`src/testing/rust.ts`).
- `npm run check:architecture` checks workspace crate dependencies, static runtime import
  cycles under `src`, Tauri imports outside `src/api`, imports of the plugin panel outside
  registration, and the order of the folders. From the top: `App.tsx` and
  `panels/index.ts`, `screens`, `panels`, `features`, then `workspace` `store`
  `components` `i18n` `styles`, `api`, `shared`. A file imports from its own layer or a
  lower one, types included, and two features do not import each other. What broke this
  before it was checked is in `scripts/architecture-exceptions.json`, which only shrinks.

## Ownership

These are review areas. Agree on shared changes with the relevant reviewers.
The [module map](docs/engineering/modules.md) groups them by expertise.

| Owner | Paths |
|---|---|
| **lead** | `crates/deltax-contract/**`, `crates/deltax-core/**`, root `Cargo.toml`, `package.json`, `ARCHITECTURE.md`, `docs/**`, `fixtures/**`, `src/api/{types,commands,index,errors,armPose,motionReadiness,programState}.ts`, `src/api/mock/{state,index}.ts`, `src/store/**`, `src/i18n/{index,shared}.ts`, `src/testing/**`, `scripts/**` (except `models`), `src/styles/**`, `src/workspace/**`, `src/panels/index.ts` |
| **core-link** | `crates/deltax-link/**` |
| **core-protocol** | `crates/deltax-protocol/**`, `profiles/**` |
| **core-device** | `crates/deltax-device/**` |
| **core-gscript** | `crates/deltax-gscript/**` |
| **core-project** | `crates/deltax-project/**` |
| **sim** | `crates/deltax-sim/**` |
| **vision** | `crates/deltax-vision/**`, `shared/vision/**` |
| **mcp** | `crates/deltax-mcp/**` |
| **remote** | `crates/deltax-remote/**`, `tools/elbot-pendant/**` |
| **shell** | `src-tauri/**` |
| **ui-core** | `src/main.tsx`, `src/App.tsx`, `src/App.css`, `src/screens/start/**`, `src/panels/control/**`, `src/panels/console/**`, `src/components/**`, `src/api/mock/devices.ts`, `src/i18n/core.ts` |
| **ui-program** | `src/panels/program/**`, `src/panels/variables/**`, `src/api/mock/programs.ts`, `src/api/mock/programs/**`, `src/i18n/program.ts` |
| **ui-workspace** | `src/screens/workbench/**`, `src/panels/workspace/**`, `src/features/**` (except `production`, `line`, `paths`, `cellmap`, `robot3d`, `access`, `templates`, `plugins`, `phone`, `dryview`, `touch`), `src/api/mock/project.ts`, `src/i18n/workspace.ts` |
| **ui-operator** | `src/screens/operator/**`, `src/api/mock/{operator,operatorProducts}.ts`, `src/i18n/operator.ts` |
| **ui-production** | `src/panels/production/**`, `src/features/production/**`, `src/api/mock/production.ts`, `src/i18n/production.ts` |
| **ui-line** | `src/features/line/**`, `src/api/mock/line.ts`, `src/api/mock/devices/ioSim.ts`, `src/i18n/line.ts` |
| **ui-access** | `src/features/access/**` (pairing screen, Settings → Access, leaving the operator screen, the connection banner), `src/api/remote.ts`, `src/api/mock/access.ts`, `src/i18n/access.ts` |
| **ui-paths** | `src/features/paths/**` (tray / pallet, drawing from SVG / DXF, the path layer of the workspace view: all in TypeScript, they write GScript and save through the existing `Api`), `src/i18n/paths.ts` |
| **ui-cellmap** | `src/features/cellmap/**` (the cell layer of the workspace view: the belt, what each camera sees, the parts of the last pictures, the pick window, the trays. It reads the vision jobs, the variables and the device state through the existing `Api` and store, and sends nothing to a device), `src/i18n/cellmap.ts` |
| **ui-robot3d** | `shared/robot3d/**`, `src/features/robot3d/**` (the robot drawn in 3D in the workspace view, posed from the tool position with the profile's arm geometry; three.js, loaded only when the view is opened; display only), `src/i18n/robot3d.ts`, `scripts/models/**` (makes the models from the robots' STEP files with FreeCAD and Blender) |
| **ui-academy** | `src/features/academy/**`, `src/i18n/{academy,guide,packing}.ts`. The workbench guide observes project snapshots and attempt-scoped panel results through `src/workspace/tasks.ts`. The course evaluates evidence separately from the next suggested control. TaskGuide and TaskCue in ui present progress and point to existing actions. Panels own their actions. The workspace renders temporary views and traces only for eligible simulated projects. The wizard owns project creation. The curriculum names each skill and its evidence. Replays reuse the standalone classroom reducer. Fault drills are local. Feeder batches require a matching final world inspection. Packing lessons share scoring, a D600 renderer and the project template geometry. Their bounded local run is independent of workbench telemetry. The exam uses the template's GScript sections. The template, editor and 3D scene share the saved Tray grid in `src/features/templates/feeder.ts`. |
| **ui-templates** | `src/features/templates/**` (packing.ts owns pouch presets and carton geometry, packingRun.ts the two-carton teaching simulation, the New project wizard and its cell templates: a plan of taught points, one GScript program and the operator screen, put into the new project through the existing `Api`; nothing a user could not make by hand; `CellGuide.tsx` shows the step-by-step guides in `guide/` as a panel, one source for the app and GitHub), `src/i18n/templates.ts`, `fixtures/templates/**` |
| **ui-vision** | `src/panels/vision/**`, `src/api/mock/vision.ts`, `src/api/mock/vision/**`, `src/i18n/vision.ts` |
| **ui-phone** | `src/features/phone/**`, `web/phone/**`, `tools/phone-trial/**` |
| **ui-preview** | `src/features/dryview/**`, `src/features/touch/**` |
| **ui-plugins** | `src/features/plugins/**` (the Plugins panel, the sealed frame a plugin page runs in and the window's side of its calls), `src/api/pluginTypes.ts`, `src/api/mock/plugins.ts`, `src/i18n/plugins.ts`, `plugins/**` (the starter kit with the plugin SDK, its stand-in app, the build and store scripts and the plugins made here: Delta X Art, Touch, Print, Learn, Pallet, Paint and Weld), `store/**` (the plugin store the app reads) |

## Coordination

Use the [team workflow](CONTRIBUTING.md) for changes spanning multiple areas.
Review API, shell, mock and access policy together. Run the focused tests
during development and the [full checks](docs/engineering/setup.md#full-local-checks)
before integration.

## Testing

- Unit tests next to the code; protocol and language tests are table-driven from
  `docs/reference/devices/` and `fixtures/`.
- Device behaviour without hardware: `deltax_contract::memory_link()` (scripted fake
  device), `deltax-sim` (full simulators, also over TCP and PTY), fault injection
  (`Fault::DropAcks`, `Disconnect`, …).
- End to end (lead, at integration): `Engine` + simulators — connect, home, jog, run the
  conformance programs, fault and recover; then the same through the MCP stdio server.
- UI: `npm run dev` in a browser with the mock backend, light and dark. Dev URLs:
  `?view=workbench` opens the workbench directly, `?panel=<id>` shows one registered panel
  full-window, `?demo=1` asks the mock to start with a connected simulated robot,
  `?door=remote` shows the interface as a browser at the remote door sees it (pairing code
  `123456`), with `&offline=1` as it is while the app cannot be reached.
- For the headless remote server, prepare an isolated scratch folder first
  with `settings.json` containing `{"safety":{"autoProbePorts":false}}`.
  Run `npm run build` then `cargo run --locked --offline -p deltax-pro -- serve --data-dir "<scratch folder>" --ui dist`
  using the prepared folder. Keep hardware disconnected.
- Real hardware is tested only by the project owner.

For delivered features and remaining validation see [roadmap status](docs/roadmap.md#status).

## Vision

`deltax-vision/src/service.rs` owns project state and lifetime. Its child modules
separate camera inventory, capture and triggers, jobs, training, external detectors,
detection and calibration. The public `VisionService` remains the entry point.

**Vision Home Recovery** is local to a connected simulated Elbot. In
`deltax-core/src/vision_home`, only `simulation/` owns the synthetic camera, offsets
and training set. Detection supplies pixel observations. The estimator accepts
a surveyed rig and samples independently of the image source. The engine checks
the device before reading a snapshot or exporting a board.

[Sheet geometry](shared/vision/charuco.json) supplies the Rust contract, print
picker and browser mock. Phone and Home sheets use the same marker drawing
and [vector writer](crates/deltax-vision/src/document.rs). The writer deals
only in millimetres and text. File selection and writes stay with the callers.

`deltax-vision` owns the cameras (`usb:<name>` through nokhwa, `gige:<serial>` and
`u3v:<serial>` industrial cameras through the pure-Rust GenICam library `viva-genicam`
(`industrial.rs`: a background search, one thread per open camera running free, exposure
and gain from `CameraSettings` set when they change; the library's blocking calls refuse
to run inside a tokio runtime, so they all run on threads of their own), `file:<path>`, and `sim`, a
drawn practice table; on macOS nokhwa uses a patched copy of `nokhwa-bindings-macos` in
`third_party/`, wired in with `[patch.crates-io]`, see its README), finds parts on a frame (colour or brightness mask → blobs → size and
shape), and fits the camera → robot mapping (2 points: turn and scale; 3: affine; 4 or
more: homography). It has no OpenCV dependency. Jobs and calibrations are stored in
`<project>/vision.json`; a calibration belongs to a camera and keeps pixels of the raw
picture. The engine exposes it as `vision_*` methods and as the `detect` / `readDetection`
GScript extension, which writes `VisionLists.<list>` and `VisionItems.<item>` through the
`VarStore`. The practice camera shows the tool of a connected simulated robot, so the whole
path — teach, calibrate, detect, pick — runs in tests without hardware
(`crates/deltax-vision/tests/accuracy.rs`, `crates/deltax-core/tests/vision.rs`).
Practice parts from 3D files (stage 33) are kept as `<project>/objects/<id>.glb` and listed
in `vision.json`: the window turns every format it reads into one GLB (metres, Y up), and the
core reads that GLB itself (`deltax-vision/src/model.rs`, no window needed) and draws it once
from above into colour, height and outline, which the practice cameras paint and the practice
world's grab rule uses.

**The practice world.** The practice table (`sim`) and belt (`sim:belt`) stand in a practice
hall whose coordinates are those of a robot at its origin, unturned. Where a practice camera
truly hangs is `CameraSettings::sim_place`; where a simulated robot truly stands is
`DeviceOptions::sim_place` (contract `SimPlace`). Calibrations only say where the app
believes they are, so a calibration that is off makes the robot miss, as on a real cell.
`deltax-vision/src/world.rs` keeps what was taken, what each robot holds and what was put
down (a part let go over the belt rides on); the practice cameras draw its parts and every
simulated robot's tool. A table or belt is in the hall only while a vision job uses its
camera. `deltax-core/src/practice_world.rs` reads every connected simulated robot through
its link's `SimulatedDevice` probe (the simulator's snapshot, contract `ports.rs`: a robot
reached over TCP has none), every 20 ms while one is connected: a vacuum switched on takes the
part under the tool when the tool is inside its shape and, with the robot's `table_z` set, no
more than 6 mm above the table; otherwise it is a miss. The practice belt runs on the encoder its job
names, else at `CameraSettings::sim_speed` (30 mm/s); the job's own velocity is only what the
app believes. The counts are the variables
`Practice.Taken`, `Practice.Missed` and `Practice.PutDown`, and `Practice.Offset` the tool's
mean distance from the centre of the parts taken (mm); `practice_world` reads the latest
tool switches, and the 3D view draws a played robot's grip from it (a red ring where it
missed). The world is laid out afresh when a project opens and by `practice_world_reset`.
The production journal hears the counts too (`ProductionStore::practice_changed`): each run
keeps what the world counted between its start and its end (`ProductionRun::practice`,
written with `RunEnded`), which the operator screen's practice card and the journal's runs
table show.

**Checks.** A part may carry `checks` (`PartCheck`, contract `vision.rs`); `inspect.rs`
measures them. Checks of a part found by its shape are drawn in pixels of its good sample:
each match's pose (`inspect::Pose`, the same transform as the pick point) maps them onto the
frame, where edges, circles, likeness and spots are measured on the frame's grey picture,
then turned into mm by the calibration (`calib::Mapping`). Width and length of a part found
by colour come from its blob. A found part then has `pass` and one `CheckResult` per check
switched on; `vision_ext` gives programs `Pass`, `Checked`, `Failed` and `Checks.<name>`.
`inspect::validate` refuses, on save, a check that cannot be measured.
A `learned` check keeps what good parts look like in the job (`LearnedLook`: the number of
parts, and a mean and a spread per sample pixel as grey PNGs); `VisionService::learn_check`
(`vision_learn_check`) lays the good parts found on the last picture onto the sample, matches
their light to what was learned (`inspect::Light`, a gain that changes evenly across the part
and an offset, fitted without the pixels far off) and adds them (Welford's mean and
variance). A pixel is a defect beyond `tolerance` spreads (the sensor's noise at least) plus
half the edge allowance. The practice camera
`sim:checks` (`scene.rs`, `Shape::Plate`) has good and bad plates for the tests
(`crates/deltax-vision/tests/checks.rs`).

Traceability: `logPart("P")` (`vision_ext`) writes a `ProductionPart` (pass, failed checks,
values with limits, code and text, position) to the production journal
(`production.rs`, `Entry::Part`), only when the calling program belongs to an active run
(`ProductionStore::run_of`). The report adds `ProductionQuality` (reasons, mean, spread and
Cpk per measurement) for the period; `production_find_parts` searches the parts kept in
memory (the newest 200 000). With `JobOutput.keep_failed`, the service keeps the last 24
pictures it handed out (`VisionService::given`) so a failed part's picture can be saved
after the program judged it: `save_part_picture` draws its box and writes a JPEG under
`<project>/.failed-parts/`, pruned to the newest 2000. `production_picture` reads one back
as a data URL and refuses any path outside that folder.

**Pictures on a trigger.** `Belt::pictures` (`PictureTrigger`) says when a belt job's camera
takes its pictures. `Travel` is the core's: `captureAndDetect` waits until the table's belt
travel since its newest picture reaches the distance (or a second). `Line` is the camera's:
`industrial.rs` arms the camera (TriggerSource, TriggerActivation, and a strobe line on
ExposureActive) and keeps the pictures it sends, numbered, in its thread;
`VisionService::sight_triggered` hands over those after a `TriggerCursor`, which the table
keeps, and on the practice belt makes them from a simulated sensor (`belt::crossings`). Each
picture enters the table with its own moment and belt travel
(`crates/deltax-core/tests/vision_trigger.rs`). A program's `detect` on such a job takes
`VisionService::sight_fired` instead of a new picture: the newest fired since the job's own
`TriggerCursor` (kept by `VisionExtension::fired`; the first one fired up to
`FIRED_LOOK_BACK` before), the extension waiting up to `FIRED_WAIT` on tokio's clock
(`crates/deltax-core/tests/vision_detect_fired.rs`). With `CameraSettings::hdr`, a camera
armed on its line takes two more exposures right after each fired picture
(`industrial::merged`: TriggerSource Software, TriggerSoftware at a quarter and four times,
then back to the line) and keeps them merged; the practice belt merges exposures of its own
pictures (`light::exposed`).

**Light.** `VisionJob::light` (`Light { glare, backlight }`) and `CameraSettings::hdr` are
`light.rs` in `deltax-vision`. `detect::prepared` deglares the frame before anything looks
at it (burnt-out spots of at most a quarter of the smallest part's area, filled from the
outside in); `find_part` fills the holes of the mask (`fill_holes`, a flood from the border)
when `backlight` is on. `fuse` merges exposures with well-exposedness weights; the service
takes them on an industrial camera (exposure × `HDR_EXPOSURES`, kept inside the camera's
range) or from the practice scenes (`Scene::render_exposed`, which adds the `glints` above
what the camera shows). The practice cameras `sim:shiny` (`Scene::glossy`) and `sim:clear`
(`Scene::clear`, `Shape::Clear`) are for the tests (`crates/deltax-vision/tests/shiny.rs`).

**Bins.** `VisionJob::bin` (`BinPick`: the bin, the tool, the depth lens, the touched
`DepthPoint`s and their `DepthFit`) turns a job into bin picking; its parts are
`Finder::Top`. `bin.rs` in `deltax-vision`: a `DepthMap` comes from the practice pile
(`Pile::render`), a 16-bit PNG (`depth:<path>`) or a 3D camera's program (`3d:<url>`,
`GET /depth`, `DepthMap::from_api`); the shot keeps it beside the picture. `fit` places the
camera on the robot from the touched points (Horn's quaternion method); `find` builds a
height grid in the bin's frame, floods it into surfaces, fits a plane to each top's depth
samples (`Plane`: seeded by the three-point plane most samples lie near, since the raised end
of a tilted part joins its top at a crease with no step, then refined by least squares on the
samples near it), measures the top laid flat (true size,
middle and turn seen from above), and marks `Unclear::Covered`, `Unclear::OutOfReach` (tool
radius plus clearance against the walls and higher cells) and `Unclear::Tilted` (steeper than
`BinPick::max_tilt`). Parts come back `PickOrder::Highest` with `FoundPart::z`, `tilt` and
`lean` (programs: `Z`, `Tilt`, `Lean`). `Pile::tilted` has boxes propped on others for the
tests (`crates/deltax-vision/tests/bin_tilt.rs`); `examples/depth/deltax_depth_bridge.py`
answers the 3D API for RealSense, Orbbec and depth files. The bin is
checked and fitted in `save_job`; `depth_point` answers the calibration step's clicks
(`crates/deltax-vision/tests/bin.rs`, `crates/deltax-core/tests/vision.rs`).

**Codes.** A part found by `Finder::Code { kinds }` reads printed codes instead of blobs:
`codes/` in `deltax-vision`, pure Rust. `locate.rs` finds busy patches of edges, thresholds
each, fits the smallest rectangle around its dark modules and samples a grid at each
candidate size, four ways round (1D codes are read along scan lines instead); `qr.rs`,
`dm.rs` and `linear.rs` decode, `rs.rs` corrects errors (Reed–Solomon over GF(256)). The
codes of a picture are read once for all code parts and each goes to the first part of its
kind. A found code carries `text`, `code` and its four `corners`; `vision_ext` gives programs
`Text` and `Code`. The practice camera `sim:codes` (`scene.rs`, `Shape::Label`) prints codes
made by the same modules (`crates/deltax-vision/tests/codes.rs`). QR runs to version 40 (its
block and alignment tables in `qr.rs`), Data Matrix to the six rectangular sizes too
(`dm::SIZES`); a candidate that is not square is sampled only at oblong sizes near its ratio.

**Printed text.** A part found by `Finder::Text { format, min_score }` reads lines of printed
characters (`ocr.rs`, pure Rust, no model file). Its `VisionPart.font` holds the characters
taught: each a 12 × 16 picture of darkness (up to three samples), learned from a box drawn
round one line and the text typed for it (`TeachBy::Text`, `TeachBox.text`, `TeachBox.part`
adds to a part). Reading divides each pixel by the lightest within 1.3 line heights in each of
the four directions, the least of the four (ink is ringed by paper, the table beside a label is
not), finds characters as blobs, gathers them into lines along their middles, levels each line
by its own ink, cuts it into characters on the column profile and matches each against the
characters the format allows at that place, both ways round; the line is kept when its worst
character is `min_score` alike. `print.rs` is the 5 × 7 dot font of the practice camera
`sim:text` (`Shape::Printed`, `crates/deltax-vision/tests/text.rs`). A text part's found line
carries `text`, no `code`, and its `corners`.

**Moving belts.** One clock ties camera and robot together: `DeviceManager::clock_s()`
(tokio `Instant` seconds since the manager started) is the `now_s` the robot tracking plans
on, and `clock_at(instant)` converts the moment a picture was taken. A job with
`belt: Some(Belt { velocity })` makes `detect` stamp every part with that moment (`Time`)
and the velocity (`Belt`), and remember per job and list what it listed, matched by type and
predicted position, so each part is listed once (`vision_ext.rs`, forgotten after 3 missed
pictures). `SYNC (v) AT t` anchors the tracked object frame at `t` instead of the moment the
line is accepted (`deltax-protocol/src/family/robot/tracking.rs`); `waitForPart` sleeps on
the same clock. The practice belt (`sim:belt`, `deltax-vision/src/belt.rs`) knows where every
part is at any moment, so `crates/deltax-core/tests/vision_belt.rs` runs the app's example
program on a simulator under paused tokio time and measures the tool against the parts every
millisecond. `Engine::with_links` lets such tests keep the simulators they open.

**Encoders on belts.** The broker stamps every fresh encoder report (`P0:<mm>`, the protocol
clears `encoder.updated_at` to mark it) with the device clock into an `EncoderTrack`
(`deltax-device/src/encoder.rs`: 3 s of reports, interpolated between them, carried up to 1 s
past them with the speed of the last 0.5 s). `DeviceManager::encoder_at(id, t)` and
`encoder_speed` answer for any clock moment. A `Belt` with `encoder: Some(id)` makes
vision_ext use a `BeltRide::Encoder` instead of `Steady`: a part's position is its position
in the picture plus the belt direction × (travel now − travel at the picture), travel being
the encoder position × `encoder_scale`. `detect` turns on 50 ms reports
(`DeviceAction::EncoderAutoReport`) and waits until the track has a speed. The practice belt
is driven by distance (`parts_after(run_mm)`), from the practice job's encoder when it has
one, so `vision_belt.rs` also runs a belt slower than the job says.

**Shared tracking tables.** The legacy tracking primitives (`captureAndDetect`,
`claimObject`, `completeObject`, `objectsInArea`…) are handled by the same extension
(`deltax-core/src/tracking_ext.rs`), on one table per vision job that every program shares
(`tracks.rs`, a pure table: no clock, no devices, unit-tested alone). A picture is matched
to the table by type and predicted position; a part is confirmed by two pictures in a row,
claimed by one owner at a time with a lease, and its position at any moment is its
position in its last picture plus the belt's travel since (the same `BeltRide` as above).
Claims and area queries give nothing unless the table is `READY` (a picture within 2 s,
and a live encoder when the job names one). `addObject` into a list no job publishes makes
a hand list with the same rules. The tracking id of a program is the job's place in the
Vision panel (a number) or its name; the table shows as the `#<list>` and `#Tracking.<n>`
variables. `crates/deltax-core/tests/tracking_belt.rs` runs two simulated robots on the
practice belt, and the legacy sorting, moving-pick and list examples with only the cell's
values replaced in a copy.

A track carries the whole `FoundPart`, so a claim says what `detect` says, and `Area::which`
leaves the parts that failed a check out unless the program asks for them. Jobs that watch one
belt keep a table each. Before every question the asked table is given what robots hold or
took off through the others (`taken_elsewhere`), carried to now and brought into its
coordinates, and leaves out a part lying in the same place. `readDetection(…, "own")` turns a
list's row with the plane the claims use.

**A belt's sensor and its cartons.** A belt job may name a sensor (`Belt::sensor`, a
`device.signal`). The device broker stamps each input's change as its line comes in
(`input_changes`, before any event about it goes out), and `Engine::watch_sensors` hands each
device event to `tracking_ext`, which keeps the moment of every switch (minus half the poll
for a polled PLC) with the belt's travel then, whether a program runs or not. `waitSensor`
takes the next one; `addCarton` puts a tray's places on the job's table as one carton placed
from that travel. The table (`tracks.rs`) ends a carton full, or short once none of its empty
places is held and each has gone past every robot's reach. On a moving belt a claim carries
the robot's reach (`Area::reach`: where the robot is, its feed, its workspace radius, the
belt's speed) and leaves out what would have run out of it before the pick ends.

**The cell's layout.** `cell_layout` (`deltax-core/src/cell_layout.rs`) lays the cell out in
one robot's coordinates: where the other robots stand, what each calibrated camera sees and
every belt's strip (two belts side by side kept apart, a belt's set width kept). It uses the
same planes through the cameras as the tracking (`plane_between`, `plane_through_cameras`),
so a drawing cannot disagree with what a program is given. The cell map and the 3D view draw
it and work none of it out; the mock's copy (`src/api/mock/vision/cellLayout.ts`) is tested
on the core's numbers. Lengths the app does not know (a hall's floor, a camera's height) stay
drawing choices of the 3D view; a belt's width and a tool's length are settings.

**The older `G01 … SYNC` form.** A program whose text has a move ending in the word `SYNC`
(`Program::marks_moves`) sends `SYNC (v) MARKED`: the robot then keeps moving as usual and
only a marked move is planned against the belt, as a *meeting*: one ordinary move, timed
with the robot's own acceleration and start/end speed, to where the object will be when the
move ends (`meeting_leg` in `deltax-protocol/src/family/robot/tracking.rs`, a bisection on
the move's duration). Where the app does not know the robot's acceleration (Delta X 2
cannot be asked) it sets the cautious one first, so the timing counts with a known value.
`G04 P… SYNC` is one move along the belt at its speed. The newer `SYNC (v)` … `SYNC OFF`
keeps the constant-speed follower.

**Belts the app drives.** A `Belt` with `conveyor: Some(id)` and no encoder rides on
`BeltRide::Commands`: the broker keeps a `BeltModel` per conveyor
(`deltax-device/src/belt_model.rs`) built from the speeds it sent (`M311`, ramped with the
`M315 A` acceleration, after each reply via `observe_belt`), and the travel is that model
integrated up to any clock moment. A belt slipping, or changed outside the app, is not seen.

**Belt-transfer calibration.** For a camera the robot cannot reach, a `CalibrationPoint`
carries `belt_image` (belt travel when it was clicked, `VisionFrame.belt`) and `belt_robot`
(when it was touched, `vision_belt_position`); `Calibration.again` is one mark touched again
further on. `calib::solved` takes the way `v` (robot mm per belt mm, `belt_way`) from that,
moves each touched point back to where it was pictured (`r − v·(belt_robot − belt_image)`)
and fits as usual; `CalibrationFit.belt = v`. `BeltRide::carried(v)` then replaces the typed
direction and scales the travel by |v|. Marks clicked but not touched wait outside the fit.

**Cameras on the arm and several cameras.** `Calibration::on_arm` is where the robot stood
for the calibration's picture: `VisionService::fit_now` shifts the mapping by the robot's
move since (`Mapping::shifted`, a translation before the fit), asking the engine where the
robot is through `RobotAt` (`vision_ext::robot_position`: the calibration's robot or the
only connected one, homed, still); a Z further than `ARM_Z_TOLERANCE` from the calibration's
is refused. `VisionJob::more_cameras` adds cameras to a job: `sighting` takes one shot of
each (`shot_from`), locates on each whole picture with its own fit, drops a part of the same
kind closer than half its short side to one already listed (`same_part`), and sorts them
together; the view is the box round all views. Belt and bin jobs keep one camera
(`check_more_cameras`). The practice cameras `sim:arm`, `sim:left` and `sim:right` look at
`Scene::wide` from where the robot is, or from fixed places (`crates/deltax-vision/tests/
wide.rs`, `crates/deltax-core/tests/vision_arm.rs`).

**Kinds.** `VisionPart.kinds` sorts the parts a finder finds alike into kinds learned in the
app (`crates/deltax-vision/src/kinds.rs`, pure Rust). `describe` measures a part in rings
round its middle (its box centre for a shape): per ring the mean brightness against the
part's own, the strength of waves 1–6 round the ring (so a turn changes nothing) and its
colour ratios. `train` keeps the examples, their middle and how far an example usually is
from its own kind, and the share each left out in turn would put in another kind;
`classify` votes the three nearest examples and calls a part known only within 2.5 times
that usual distance. `locate` sorts the clear parts before mapping them (`sort_kinds`):
unknown or below `min_agree` is `Unclear::Kind`. Examples are named on the last shot
(`add_kind_example`, the kinds stripped so every part is found), and any change of the
examples drops the trained model (`check_kinds`). Practice: `sim:kinds`, `Scene::kinds`
(`crates/deltax-vision/tests/kinds.rs`, `crates/deltax-core/tests/vision_kinds.rs`).

**One calibration per robot.** A camera keeps a calibration per robot (`Calibration.robot`;
one without a robot matches any). The first is the primary: the table is in its robot's
frame. `ScriptExtension::call_for` passes the program's default robot to the extension, and
`tracking_ext` fits a plane (an affine, `plane_between`) from the primary's frame to that
robot's, applying it to the area of `claimObject` / `objectsInArea` and to `X`, `Y`, `A` and
`Belt` of what they give.

**Simulated cells.** `crates/deltax-core/tests/cells.rs` runs whole cells under paused tokio
time: a `World` of parts on a table or belt drawn by a virtual pinhole camera (any pose, lens
bend), robot simulators whose tool grabs a part when the vacuum is on at its height, a
conveyor and encoder simulator coupled every millisecond. Each test calibrates through the
app's own API and judges every grab against the part's centre.

**Measuring a belt.** `VisionService::measure_belt` takes pictures for a few seconds (about
20 a second), and `deltax-vision/src/belt_speed.rs` follows the clear parts: the median step
between nearest parts of the same kind gives a rough velocity, then each part is followed
with that prediction and fitted by least squares; the answer is the mean weighted by how
long each was followed, with the spread between parts.

**Chessboard calibration.** `deltax-vision/src/board.rs` finds the inner corners (sub-pixel)
and fits, by Levenberg–Marquardt, a plane-to-plane matrix plus a radial lens model (k1, k2
about the picture centre; k1 only when the board spans > 35 % of the diagonal, k2 > 60 %).
`Calibration.board` keeps it; with a board, `calib::solved` fits only a similarity from board
mm to robot mm through the 2+ points (`FitKind::Board`, `board_scale` ≈ 1 when the square size
is right). Everything that maps pixels goes through `calib::Mapping` (matrix, lens, picture
size), which undistorts first; detection measures blobs in mm through its local Jacobian
when a part has `size_mm`. `deltax-vision/tests/board_calibration.rs` checks it against an
exact model of a tilted camera with a bent lens.

**Delta X ChArUco sheet.** `deltax-vision/src/charuco.rs` is tried before the plain chessboard
search: adaptive threshold, dark four-sided blobs, a 6 × 6 cell read of each (DICT_4X4_50,
any turn, 1 bit corrected), then each layout of Delta X Software 2 (4 × 4 squares and ≥ 5
codes, 8 × 8 and ≥ 12; codes on the squares where (x + y) % 2 is 0 or 1) is fitted and the
inner corners are predicted from the nearest codes and refined with `board::subpixel`. A
sheet sets the spec's corner count itself; `BoardCalibration.markers` says how many codes
were read (0 for a plain chessboard). Only a "no marker" result falls back to the plain search.

## Plugins

A plugin adds a tool to the app: one `.dxplugin` file (JSON: `format: "dxplugin/1"`, a
`manifest`, an optional `icon`, and one self-contained HTML `page`). The person at the
computer installs it from the Plugins panel after seeing what it may do; it is kept in
`<data_dir>/plugins/<id>/` (`plugin.json` with what was granted and the file's SHA-256,
`index.html`). Contract: `deltax-contract/src/plugins.rs`; store and calls:
`deltax-core/src/plugins.rs`.

**Sealed.** The page runs in an `<iframe sandbox="allow-scripts">` without
`allow-same-origin`, so it has an opaque origin: no access to the app's window, storage or
commands. The shell serves it from its own scheme (`dxplugin://localhost/<id>`, on Windows
`http://dxplugin.localhost/<id>`, `src-tauri/src/plugins.rs`) with a policy of its own: no
network (`connect-src 'none'`), no frames, no forms, inline script only. Tauri's IPC is not
there: its init scripts go to the main frame only and need the window's invoke key. The app's
policy allows only that scheme in frames (`frame-src`). The page reaches nothing but its
calls; what those may do comes in three steps (below).

**Calls.** The page posts `{ dx: "plugin/1", id, method, params }` to its parent; only
messages from that frame's own window are answered (`src/features/plugins/bridge.ts`). The
window answers `app.*` (context, STOP), `programs.open` and the path tools' helpers
(`paths.parse`, `paths.program`: the drawing program of "Draw from SVG / DXF", with pens
changed at a spot and a tilted surface) itself; those change nothing. The rest goes to the
core as `plugin_call`, which checks what the plugin was granted:

| Call | Needs | What |
|---|---|---|
| `project.info` | `project.read` | the project's name, robots (reach, position, state), taught points; no file paths |
| `points.save` | `points.write` | a taught point whose name begins with the plugin's namespace |
| `programs.save` | `programs.write` | a program whose first line marks it as the plugin's; it replaces only its own, never a running one |
| `programs.dryRun` | `programs.try` (+ `view.draw` with `show`) | a dry run of a text or of a program it made; the window plays it in the 3D view with `show` |
| `view.show` | `view.draw` | a planned path checked and given back; the window plays it on the robot in the 3D view |
| `storage.get` / `storage.set` | – | its own JSON in `<project>/plugins/<id>.json`, at most 1 MB |

**More rights** (`deltax-core/src/plugin_rights.rs`, `PluginLevel` in the contract), each
shown before install and again when an update asks for more (a new permission, a new
network address):

- *Data*: `programs.try` (`programs.dryRun`: a dry run of a text or of its own program), `view.draw` (`view.show`: a path played on the robot in the 3D view; nothing moves), `camera.read` (`vision.jobs`, `vision.picture`: the search area of a job, a JPEG;
  `journal.picture`), `journal.read` (`journal.report`), `devices.read` (`devices.list`,
  `devices.log`), `variables.read` / `variables.write` (not another plugin's namespace),
  `files` (`files.*` in `<project>/plugins/<id>/`, paths checked to stay inside, 12 MB a call,
  20 GB in all), `files.pick` (`files.open` / `files.save` / `files.export`: the window shows
  the system's dialog, then calls the core's `picked.*` with the path picked; a page cannot
  send `picked.*` itself), `network` (`net.fetch` with reqwest, only the manifest's origins,
  no redirects, no cookies or host header from the page).
- *Control*: `devices.control` (`control.state`, `control.act`, `control.run`,
  `control.stopProgram`). The plugin is a door of its own (`CommandOrigin::Plugin`,
  `Door::Plugin`): `ensure_control_allowed` lets it through only while
  `plugin_set_control` is on, which only `Manual` may call and which is kept in memory (off
  at every start, off when the plugin is turned off, withdrawn or removed); the cell gate
  treats it like Manual (refused in Auto); every command and its refusal goes to the
  production journal (`Entry::Plugin`, `ProductionReport::plugin_commands`). The top bar
  names a plugin whose switch is on.
- *Helper*: `helper`. The program's files come in the `.dxplugin` (`files`) and are written
  to `<data_dir>/plugins/<id>/helper/`; a second `deltax_vision::launch::Launcher` runs it
  (one synthetic job per plugin) with `DELTAX_PLUGIN_DATA` (`<data_dir>/plugin-data/<id>/`,
  kept across updates). From a file only in developer mode (`Settings::plugins`, changed
  only by `plugin_set_developer_mode`). A finder (`helper.finder`) is given to Vision
  (`set_plugin_finders`): a job's `ExternalDetector::plugin` is answered there, and parts
  beyond the widest robot reach become `IgnoredWhy::OutOfReach`. `npm run store` refuses a
  helper plugin whose file was not the one reviewed (`helperReviewed`).

Installed plugins are used only at the computer: the core refuses MCP, the remote door and programs
(`CommandOrigin` other than `Manual`), and the remote door has no plugin command. The window
tells the page the language, theme and colours (`event: "context"`) and that the project
changed (`event: "project"`: robots added, connected or homed, points taught). Esc in the
page is sent as `app.stop`, which is STOP.

**Remote previews.** Engineers can open the eight bundled examples in the Plugins panel.
Vite builds their pages with the starter kit policy. Each sandboxed frame has a separate
in-memory sample project (`remotePreview.ts`), with the browser mock's approximate dry run.
It has no connection to installed plugins, hardware, helpers, phone or project data. Esc
still reaches the host STOP. Closing the tab discards the sample.

**Shared rendering.** The workbench and Weld bundle the same Elbot model, arm
math, pose sampling, torch geometry and weld tracks from `shared/robot3d/`. Plugins
use its public entry point. React state, device checks and STOP stay in the host.
The SDK supplies controls through `plugins/starter/sdk/ui.ts`. The import tests in
`plugins/devhost/boundaries.test.ts` check that shipped plugins cannot depend on
app internals through relative imports or re-exports. Shared code depends on neither.

**Making one.** Authors start from the starter kit, `plugins/starter`, which needs no copy
of the app: the SDK a page imports (`sdk/index.ts`, `connect()`), an example plugin, the
`check` / `build` / `dev` scripts, a guide for AI assistants (`AGENTS.md`, `CLAUDE.md`) and
the GScript reference (`GSCRIPT.md`, written from `Engine::gscript_reference` by
`crates/deltax-core/tests/plugin_starter.rs`). `npm run dev` there is a stand-in for the app:
the page in the same sealed frame with the app's page policy, its calls answered by the
app's own code (`bridge.ts`, and `src/features/plugins/calls.ts`, the core's checks in
TypeScript, which the browser mock uses too) on a sample project, and the mock's GScript
check on every program it saves. Its script is `plugins/devhost/host.ts` built into
`plugins/starter/dev/host.js` by `npm run plugins`, which also packs each folder of
`plugins/` into `plugins/<name>/dist/<name>-<version>.dxplugin` with the kit's scripts
(`plugins/README.md`); `plugins/devhost/kit.test.ts` keeps the kit in step with the app. Delta X Art (`plugins/art`) is the first: patterns, photos and SVG on
paper placed or taught by three corners, one pen or several. `crates/deltax-core/tests/plugin_drawing.rs`
runs its two-pen program on the simulated robot. Delta X Touch (`plugins/touch`) is the
second: a touch pen on a phone's screen found by three taught spots, a script of touches
laid on a screenshot, ready-made tests, and a report from the phone's touch log (its
recorder page, `plugins/touch/recorder.html`, runs on the phone, not in the app).
`crates/deltax-core/tests/plugin_touch.rs` runs its fixture program on the simulated robot.
Delta X Print (`plugins/print`) is the third: a form (vessel, STL, drawing) sliced into a
spiral or level layers, written as GScript for the robot's own tool (an output, an output
level, an axis that turns with the path, or the user's lines) with hooks between layers;
the toolpath is neutral (`toolpath.ts`) and only `post.ts` and `machine.ts` know a robot's
commands. `crates/deltax-core/tests/plugin_print.rs` runs its three fixtures on the
simulated Delta X S, Delta X 3 and Delta X 2.
Delta X Learn (`plugins/learn`, data rights and a finder helper) collects camera pictures
with the parts Vision's finder saw (`vision.found`), has a person box them, trains a YOLO
model in its helper `learn.py`, tests it, and sets a vision job to it (`vision.useFinder`).
`tests/plugin_rights.rs` covers the rights and refusals; `tests/plugin_learn.rs` (ignored,
needs Ultralytics) trains on the practice belt and finds its parts.
For Pallet, Paint and Weld see the [plugin catalog](plugins/README.md).
The [Weld preview trace](docs/engineering/modules.md#a-weld-preview) connects
the design, simulated target and host checks.

**The store.** `store/` of this repository, read by the app from GitHub
(`raw.githubusercontent.com/…/main/store/`), is the plugin store: `index.json`
(`format: "dxstore/1"`), its signature `index.json.sig` and the files `plugins/*.dxplugin`.
It is changed by hand: `store.json` says which plugins are in and which are withdrawn,
`npm run store` writes `index.json` from it, and the owner signs that with the store's own
minisign key (`npx tauri signer sign`; not the update key). The app holds the public key
(`STORE_PUBLIC_KEY`, `deltax-core/src/plugin_market.rs`); without one the store says it is
not set up. A list is believed only if its signature checks and its `sequence` is not lower
than the last one read (the same number with other bytes is refused too), so an old list
cannot bring a withdrawn plugin back. A file is believed only if its SHA-256 and size are
the ones the list gives and its manifest is the one the list shows. The list is read when
the Store tab opens or Check again is pressed, and once a day at start; the last one is kept
in `<data_dir>/store/` (with the files downloaded, by hash) and applied when the core starts,
offline too. A withdrawn plugin (`PluginWithdrawal`: an id, versions or all, a reason) is
turned off, cannot be turned on, and its version cannot be installed again, from the store
or from a file; it can be removed. Installing from the store is like installing a file
(the permissions shown first, only at the computer) and marks the plugin `source: store`
with its tier (`official`, made by Delta X; `reviewed`). Every change to the plugins sends
`CoreEvent::Plugins`. Debug builds read `DELTAX_STORE_URL` / `DELTAX_STORE_KEY` to try a
store before it is published (`file://` works). `crates/deltax-core/tests/plugin_store.rs`
runs it on the two signed test stores of `fixtures/`.
