# Engineering handoff · 2026-12-29

## Start here

Read the [project rules](../AGENTS.md) and [contributor guide](../CONTRIBUTING.md).
Use the [module map](engineering/modules.md) to find the owner of a change,
the [roadmap](roadmap.md#status) for scope and the [changelog](../CHANGELOG.md)
for release notes. The owner chooses the next task. Keep new commits local
unless the owner explicitly authorizes a push.

| Snapshot at handoff | What it contains |
| --- | --- |
| Published [1.0.0-beta.8](https://github.com/trungdoanhong/DeltaXSoftwarePro/releases/tag/v1.0.0-beta.8) | GitHub Latest on 2026-12-23. Tag `v1.0.0-beta.8` and remote `main` both resolved to `8a4f761` at handoff. |
| Local application code | `main` at `fb7057d` plus this handoff update; `origin/main` is at `649ed7a`. The 16 commits from `e2658ef` to `fb7057d` are local only: Elbot teaching and dry-run fixes, the phone and tablet work, and the 3D drawing of small cells below. All still report beta.8. |
| Local Dev bundle | `bundles/Delta X Software Pro Dev.app`, rebuilt offline from `fb7057d` on 2026-12-29; reports beta.8. Verified the ad hoc signature and that it starts and keeps running; nobody has checked its window. The copy it replaced (built from `b5fc2e3`) is beside it, marked `2026-12-29 09h36, before X2 frame and belt drawing`. The owner's projects and app settings were backed up to `bundles/backup-2026-12-29-093636-before-fb7057d`. |
| Plugin source | Weld 0.4.5, Paint 0.1.2 and Print 0.1.2 in their manifests. Installed copies and store versions need separate verification. |

The local Delta X S compatibility fix after `8312445` is source-only. The Dev bundle
above predates it. Run `cargo test --offline -p deltax-core --test xs_firmware` for
Home, jog and failure handling on simulated D400/D600/D800. See the
[simulator options](../crates/deltax-sim/ASSUMPTIONS.md) and [profile notes](../profiles/README.md).
The owner still needs to verify the affected controller's `Infor`, port, queue-clear
acknowledgement and `Position` reply on hardware. A successful simulation does not
identify the firmware on that unit. Existing saved programs can still contain `G93`.

Continue in the existing checkout to retain local work. Run `git status -sb`,
`git log --oneline v1.0.0-beta.8..HEAD` and `git diff --stat origin/main..HEAD`
to refresh the comparison. Keep the local launch configuration, untracked media,
app data, plugin installations and backups intact. The dated checks below record
individual sessions. This snapshot supersedes their branch and release status.

## Small cells in 3D, 2026-12-28

The [changelog](../CHANGELOG.md) lists it under *3D view*. Local only; the Dev bundle has it.

- **Delta X 2 frame** (`a5ce711`): [robotFrame.ts](../src/features/robot3d/robotFrame.ts). Other
  robots keep the plain stand until their frames are added.
- **Tilted camera and slim belt** (`0ba7ab1`): [cameraPose.ts](../src/features/robot3d/cameraPose.ts)
  and [benchCell.ts](../src/features/robot3d/benchCell.ts). The camera's place comes from the
  calibration; its post is a guess.
- **Belt where the real one lies** (`fb7057d`): an offset, a start and an end in Vision, step
  Output, or dragged in 3D. Only the drawing reads them, not the tracking or the picking.
- **Checked** with unit tests and the mock UI; the belt also on the core with simulators.
- **Not checked:** the installed app's window, and beside a real cell.

## Exhibition demo, paused on 2026-12-27

The owner is building a demo and filming it for tutorials: a real Delta X 2, a webcam that looks
at the belt at a slant, and a belt switched on and off **by hand**, with no encoder and an unknown
speed. Coloured parts pass the camera, then the robot picks and sorts them. The owner presses
everything that moves the robot and places the parts. Name the menu or button used at each step,
because the steps go into the video.

State read from the owner's project "Default" on 2026-12-29, without changing it:

- **Done:** Vision job "Job 1" on the webcam; calibration made on 2026-12-27 with the chessboard
  and the two-tip tool, shown as Good, and the owner chose to keep it. The camera sees the belt
  before the robot does: the parts run along +Y. Parts taught: 1 Green, 2 White, 3 Blue, 4 Orange.
  Use only these four: lime was read as White, purple as Blue, and black was not found.
- **Old value:** the belt speed in the job (98 mm/s) is from an earlier day. Measure it again.
- **Not set:** Belt width (about 165 mm in the picture; measure it) and the robot's table height,
  so the belt is drawn too low.
- **Programs:** `1-Chup-bang-tai.gscript` takes the pictures and runs first;
  `2-Gap-bang-tai.gscript` picks. They are in the git-ignored `bundles/Trien-lam-bang-tai` and not
  yet imported (Program panel, Import from file). The two belt programs in the project are older.

Next, in this order:

1. The owner starts the belt at show speed with no parts on it. In Vision, step Output, press
   **Measure with the camera**, let about 10 parts pass 2 to 3 s apart, stop and use that speed.
2. Import both programs. The owner lowers the tool to the top of a part on the belt: that Z goes
   into `#PartZ` (now -297, a guess) and into the table height.
3. The owner checks the pick area and the four drop places, then sets `#Checked = 1`.
4. Dry run with `#Vacuum = 0`: program 1, then 2. The tool follows 5 mm above the parts. If it
   arrives late or early along the belt, change Picture delay; a fixed error goes into
   `#OffsetX` and `#OffsetY`.
5. Then `#Vacuum = 1`.

The app cannot tell that the belt has stopped: stop the program before switching the belt off.

## Proposed, not decided: an AI chat in the app

The owner asked on 2026-12-27 whether to add one. The answer given was yes, in steps: first a
chat with the customer's own API key that only reads and lights up the control to press; then
drafts of settings and programs the user applies after a dry run; then guided camera calibration;
last a small server that issues limited keys to the owner's customers. The AI never moves a real
robot, and no key of the owner's ships in the app. The owner has not approved it and it is not in
the roadmap: do not start it without a go-ahead.

## Phones and tablets, 2026-12-27

The owner asked for a first-time user's review of stacking boxes with an Elbot from a phone or a
tablet, then to fix what it found. The [changelog](../CHANGELOG.md) lists it under *Phones and
tablets*, [decision 15](engineering/decisions.md) says why the bundled pages now work on the
project. Local only; the Dev bundle has it.

- **Where it is:** [remoteProject.ts](../src/features/plugins/remoteProject.ts) and `live` in
  [remotePreview.ts](../src/features/plugins/remotePreview.ts); the narrow top bar at the end of
  [workbench.css](../src/screens/workbench/workbench.css); STOP in dialogs through
  [stopAction.ts](../src/store/stopAction.ts); the Pallet page in `plugins/pallet/`. After a
  change there run `npm run plugins`.
- **The top bar keeps its height** whatever the state says, because a bar that grows moves the jog
  buttons under a finger. Measure it again after adding something to it.
- **Checked** on the real core without a window, with a simulated Elbot, in a browser at 320 to
  1440 px, with parts of it in both languages and in light and dark: teach, create, try, open and
  run a pallet program, STOP while it runs, reload.
- **Not checked:** a real phone or tablet, Safari, any real robot, the installed app's window.
- **Tray / pallet makes way for the jog buttons:** while its corners are taught it is a row
  above the panels ([TaskStrip.tsx](../src/components/TaskStrip.tsx),
  [corners.ts](../src/features/paths/corners.ts)), not a dialog, so Esc is STOP there. Checked the
  same way: three corners taught by jogging the simulated Elbot, the program saved, Esc.
- **An arm's "I cannot get there" is `outOfWorkspace`:** `Protocol::refusal` gives a refusal its
  code from the robot's own words, so a step reads like a hold. `refusedMove` in
  [armControl.ts](../src/panels/control/armControl.ts) names Ready pose when joint 5 is within
  10° of straight. The simulator refuses X and V at Home, and V up to 6°; the real arm's limits
  are not known.
- **A phone pairs by scanning:** `PairingCode.links` has a QR code for each address
  (`pairing_links` in the remote door's server). The code is after the `#`, so it is in no request;
  the page takes it out of the address before it uses it.
- **Left as it is:** installed plugins do not run in a browser.

## Vision panel, 2026-12-26

The owner asked for a review of the Vision panel on the Dev app, then to fix everything it
named. The [changelog](../CHANGELOG.md) lists it under *Vision panel*. On `origin/main`; the
Dev bundle above has it.

- **In the core:** `FrameOptions.camera` takes the picture of any camera of a job and refuses
  one the job does not use; `TeachProposal.like` gives the parts like a sample. Reading a part
  that was not found names `Found` in the error.
- **In the panel:** every deletion goes through `DeleteButton` in
  [fields.tsx](../src/panels/vision/fields.tsx). Practice cameras and jobs get their
  Vietnamese names from [names.ts](../src/panels/vision/names.ts); a job keeps its English
  name, because programs and the Academy call it by that name.
- **Left as it is:** parts on a moving belt are not numbered on the picture, since they have
  moved on by the next one.
- **Checked** on the mock (both languages, light and dark, wide and 390 px) and on the real
  core without a window, with practice cameras: two cameras and the list of both, checks,
  teaching, a picture file taken away, and programs on a part that was not there, one of them
  with a simulated Delta X 3.
- **Not checked:** the installed app's own window, a real camera, any real machine.

## Consolidation, 2026-12-26

The owner asked whether the design holds together, then to fix what the answer named.
`git log 5de798a..HEAD` has one commit for each group, with its reason. The
[changelog](../CHANGELOG.md) says what users notice and the
[decisions](engineering/decisions.md) 07 to 14 say why. Pushed to `origin/main`.

- **One place for each rule.** Who may do what:
  [policy.rs](../crates/deltax-core/src/policy.rs). Whether anything may move:
  [motionReadiness.ts](../src/api/motionReadiness.ts) and the core's gate. The Vision
  set-up: [vision.ts](../src/store/vision.ts). Settings:
  [settingsStore.ts](../src/features/settings/settingsStore.ts). Words:
  [glossary.ts](../src/i18n/glossary.ts). Shared controls: [components](../src/components/).
- **Tests hold them.** `npm run check` runs everything CI runs. The contract test reads the
  Rust source, the preview's routing, reach, commands and AI tools are compared with the
  core, and [layers.mjs](../scripts/layers.mjs) fixes the order of the folders.
- **Saved projects behave differently in four ways.** An emergency-stop signal that is not
  read stops all motion. Each program has a check of its own. `claimObject` gives good
  parts only. A program whose loop is named like a taught point does not start.
- **Checked** on this Mac: 1,307 interface tests and the Rust workspace (105 test programs;
  one test expected no remark about a second robot, was corrected and passed alone), Clippy
  1.100.0, the interface build, documentation and architecture checks, and the pendant's host
  test. On the real core without a window, with simulated Delta X 3, Delta X 2, Elbot and
  X Conveyor: pairing, Home, reach at Home, a joint step in relative mode, the question
  before M208, a point's robot, and the belt stopped by a program that ended early. On the
  mock: two robots and one point, the M208 question, the safety checklist, in both languages.
- **Not checked:** any real machine, the installed app's own window, Windows and Linux. Plugin
  packages and the pendant's firmware were not published or flashed.
- **Left as it is:** 30 old folder-order exceptions; a calibration does not remember its robot;
  dialogs do not list where a device or job is used; two programs that each call `detect` on
  one belt still both get a part; run-time errors of a program are told in English.

## Local changes after beta.8

- **Elbot pendant, `c050e5f`.** [Menu → Programs](../tools/elbot-pendant/README.md)
  adds saved-program Dry run, Run and Stop after this command. The Operator path
  requires a live pairing with matching Jog and program grants. See
  [Remote policy](../crates/deltax-remote/src/dispatch.rs) and the
  [pendant handlers](../crates/deltax-remote/src/server/pendant.rs).
  Run and Dry run check the active project, selected Elbot and saved revision.
  Run starts from line one. A saved program can affect other devices. Wi-Fi loss or
  removing a grant leaves a running program active. Graceful finish targets
  the running program even after edits and can leave the gripper energized.
  It is distinct from STOP. Pendant firmware is distributed separately.
- **Remote Console, `14e0b65`.** A remote Engineer reviewing an Elbot drive
  fault with M208 gets a responsive dialog with Cancel focused and a visible
  STOP action. The review is single-use. M209 saves a Home reference and
  keeps its separate review. Follow [Console](../src/panels/console/ConsolePanel.tsx)
  → [ElbotReview](../src/features/elbot/ElbotReview.tsx) →
  [Dialog](../src/components/Dialog.tsx). For a layout retest, use an isolated
  Remote session with a simulated fault, a short dock and a narrow viewport.
  Check focus, cancellation, STOP, stale reviews and single confirmation.

- **Pack into cartons wizard.** Asked by the owner for a D800 four-axis cell that
  puts plain rectangular pouches into cartons on a PLC-indexed belt. `pouchAngle`
  turns by the edges (180°), next to `logoReference` (360°).
  [carton.ts](../src/features/templates/carton.ts) holds depth, layers and
  thickness. Every program now crosses at `#TravelZ`, above the rim and the belt.
  Over a deep carton it waits low between BeltFrom and BeltTo, because a claim
  only promises 0.5 s in reach (`PICK_S` in
  [tracks.rs](../crates/deltax-core/src/tracks.rs)). `travelTop` limits that
  height by the arms, not by the workspace's `zMax`: a D800 reaches the top
  everywhere, a D600 loses 22 mm and a Delta X 3 or 2 about 40 mm. With
  Continuous cartons the tool is inside a moving carton for longer the deeper it
  is: that limit is told in the wizard, not checked. Layers need Indexing. Grip
  detection and larger grids were left out. Not tried on hardware.
- **Cell guide.** The step-by-step guide for that cell, in
  [English](../src/features/templates/guide/packing-cartons.md) and [Vietnamese](../src/features/templates/guide/packing-cartons.vi.md),
  is one source for GitHub and for the **Cell guide** panel
  ([CellGuide.tsx](../src/features/templates/CellGuide.tsx)). In the guide, bold is
  kept for on-screen names: `guide.test.ts` fails when one of them changes, when
  the languages differ in structure, or when the wizard's names no longer match. A
  panel with `staysBeside` is not covered by Vision, which otherwise takes the
  whole dock. The guide says that the cycle was tested on simulators only: change
  that line after the hardware session. The Structured Text example was not run on
  a PLC. The local Dev bundle above contains the guide.

### Reproduce the checks

Use the [offline setup](engineering/setup.md) and [Elbot lab](engineering/elbot-lab.md).
From the repository root, `npm run handover` covers links, architecture,
type checking and selected Elbot tests. It excludes the dedicated Remote and
pendant checks below. The last command needs an existing ESP-IDF 5.5.2
`IDF_PATH` with cJSON. It builds a host test and uses loopback simulation.
It does not flash a board.

```sh
npm test -- src/features/elbot/confirmation.test.ts src/panels/console/logView.test.ts src/api/mock/devices.test.ts
cargo test --locked --offline -p deltax-remote --test door
sh tools/elbot-pendant/tests/check.sh
```

On 2026-12-25 at `14e0b65`, 55 frontend tests and 12 Remote tests passed
on macOS, including single-use drive reset and Home reviews. The host script
passed the touch and keypad checks and ran the one normally ignored pendant
controller test successfully against the simulated Elbot. TypeScript,
architecture, version and documentation checks passed. This targeted run
did not verify the dialog visually, rerun the full release suite, flash an
ESP32 or exercise physical equipment.

## Beta.8 release and distribution

- For the conveyor and logo options create a **new** Pack into cartons project.
  Existing Pro projects keep their scripts. The old Delta X Software 2 project
  importer and startup scan were removed. Individual program files still open.
  See [packing](#vision-conveyor-packing), [Elbot](#elbot-control-workspace)
  and [Academy](#delta-x-academy-and-shared-workspaces) below.
- At the release revision, 1,189 frontend tests and 1,283 Rust tests passed
  locally. Four Rust tests were ignored by default, including the pendant test
  which passed separately. [CI](https://github.com/trungdoanhong/DeltaXSoftwarePro/actions/runs/51297421204)
  and [packaging](https://github.com/trungdoanhong/DeltaXSoftwarePro/actions/runs/51307938626)
  passed on macOS, Windows and Linux. These runs predate the two local changes.
- **Unresolved timing issue.** The first macOS CI run of
  `a_packing_cell_puts_good_parts_into_cartons_on_a_second_belt` in
  [cells.rs](../crates/deltax-core/tests/cells.rs) measured 4.91 mm error on
  both placements in one moving carton. Three local repeats and the macOS CI
  rerun passed unchanged. The cause is unconfirmed. Preserve the 1.5 mm
  limit. If it recurs, compare PLC sample times, simulated travel and the
  sensor edge before changing tracking. The nine D800 simulator tests passed.
  Reproduce those with `cargo test --locked --offline -p deltax-core --test templates d800_`.
- Checked 12 release assets, five updater signatures, public download links,
  the [update feed](https://github.com/trungdoanhong/DeltaXSoftwarePro/releases/latest/download/latest.json)
  and the universal Mac binary's version, architectures and ad hoc signature.
  Windows had no publisher certificate. A full installed update and restart,
  Windows/Linux GUI installation and physical acceptance remain unverified.

### Customer download page

The [Download page](https://www.deltaxrobot.com/p/download.html#dx-software-pro)
is managed in **Blogger → Delta X → Pages → Download → HTML view**. Its
script lives in Blogger, separate from this repository and the phone pages
on `gh-pages`. The desktop updater reads the signed package information in
`latest.json`. The website independently queries the public
[Latest release API](https://api.github.com/repos/trungdoanhong/DeltaXSoftwarePro/releases/latest)
on page load. Follow the [release procedure](release.md) so both see the
same public Latest release with the pre-release flag cleared.

The Pro section fills the version, release notes and three download buttons.
For `v<version>` the uploaded filenames start with `Delta.X.Software.Pro_<version>_`
and end in `x64-setup.exe`, `universal.dmg` or `amd64.AppImage`. Only matching
GitHub asset URLs are used. While loading or on API failure the links open
GitHub Latest. A missing installer keeps that fallback for its button.
After a release, compare the public page with GitHub Assets and check the
feed separately. Revisit Blogger if the repository or filenames change.
The live page matched beta.8. Browser preview covered desktop and phone
widths. A future version, missing files and API failures used simulated data.

## Elbot Academy

- Start → Delta X Academy → Elbot → Guided creates a separate, single-arm
  simulated project. Lessons 1–6 cover diagnostics, reference, jog, TCP, I/O
  and six-coordinate teaching. Lessons 7–10 cover a fixed transfer, a
  2 × 4 row-major tray, two 25 mm layers and a staged restart with three
  occupied cells. The latter requires a stopped M463 reading, manual Home
  and explicit reconciliation. No automatic Home, retry or hardware run.
- The wizard seeds missing prerequisites for direct entry. Practice uses
  the normal control panels, tray editor and visible GScript. Grades are
  local per project. Transfers require the same reviewed source, correct
  grip/release positions, a completed run and the expected count.
- Tests in `src/features/academy/elbot` compare examples with
  `fixtures/templates/elbot.json`. To refresh after a deliberate change,
  run `UPDATE_FIXTURES=1 npx vitest run src/features/academy/elbot/course.test.ts`
  then `UPDATE_FIXTURES=1 cargo test --offline -p deltax-core --test dry_run elbot_academy`
  and rerun both without the environment flag. The latter records the
  offline replays from the Elbot simulator. The browser mock approximates
  travel and timing. Neither simulator senses actual pickup, pallet occupancy
  or clearance in a physical cell. No hardware testing.

## Elbot Control Workspace

- Desktop Console → Diagnostics sends a single read on demand. The Elbot
  profile separates bare reads (especially M216) from writes. The core
  Elbot fault test covers reads during drive fault, refusal of writes,
  manual recovery and settings readback. Verify replies and timing on the
  owner's X S firmware before relying on them. Hardware remains untested.

- Six-joint profiles expand Control through the dock's panel registration.
  The arm view uses the same jog leases, position, cell editor, project points,
  I/O actions, 3D renderer and dry-run timeline as the other panels.
- Home the simulated Elbot and select Ready pose. Try Jog in Cartesian
  and Joint modes. Tool & frames sets the TCP and three-point work frames.
  Work-frame jog is one step on release. It preserves the program frame
  and restores relative mode when a step started in G91.
- Teach stores six-axis points in project variables. Add points in travel
  order, preview, then create a program from the displayed base coordinates.
  The program is a snapshot. It does not run automatically. A changed pose,
  path, feed or tool invalidates the preview. A reported collision blocks
  program creation here. Dry runs cannot certify a physical cell.
- Pin labels live in device options. Diagnostics reads M463 on request.
  Missing or busy samples show as unknown. Home status cannot verify
  mechanical alignment after power loss. No automatic reset or home write.
- Control → Diagnostics → Set Home (M209) shares the Console confirmation.
  An engineer reviews the target and confirms once within 30 seconds.
  The broker rechecks the connection, origin, last reported pose, intervening
  commands and stop state. It cannot detect a physical change the controller
  has not reported. Read angles is a separate query. The 3D view is illustrative
  while the reference is unknown. No homing, drive enable or retry is implicit.
- Verified M209 with the Tauri IPC test shell and a simulated Elbot. The
  loopback test changes J1 from a second simulator client, reads Angle, rejects
  the stale review and checks that a new confirmation sets all six zeros.
  The browser mock covered consent, cancellation, Escape and untrusted readings.
- Checked on simulated Elbot over loopback, including a rotated frame,
  servo samples and a dry run with joint samples that left the connected
  robot stationary. Browser mock checks covered EN/light, VI/dark, 640 px,
  Escape and D600 Control. Browser dry runs only approximate XYZ.
  Native desktop UI and physical hardware remain unverified.

## Elbot X S I/O

- Control → I/O reads I0–I9, A0–A3 and flange TI0–TI1.
  The two T1 outputs are separate from D0–D7. Only controller D0 is
  mapped to vacuum by default. Output indicators reflect acknowledged
  commands. No physical feedback is inferred.
- [P0 and P1](reference/devices/robot-elbot.md#inputs-and-outputs-fw) set
  12-bit analog levels. The control accepts 8-bit or 16-bit integer commands.
  Zero uses M05 P to avoid affecting the digital output at the same index.
- Checked both ranges, bank isolation and STOP with a simulated Elbot over
  loopback in the core Elbot suite. Checked English/light and Vietnamese/dark
  including 640 px in the browser mock. The installed firmware, wiring and
  electrical levels still need verification by the owner.

## Vision Conveyor Packing

- **Indexing (2026-12-23).** In New project → Pack into cartons choose
  Carton conveyor mode → Indexing. Continuous remains the default.
  Select Delta X S → 800 mm, simulation and logo alignment for the
  four-axis practice run. The virtual photoeye follows the travel of
  a simulated X Conveyor. The first carton arrives after 250 mm.
  Belt 1 keeps moving during changes, so some pouches can pass by.
- The Line program captures belt 1. The packing program owns belt 2,
  requires a clear sensor and a new arrival, then fills the stationary
  `#Box` list. `#Filled` counts places in the current carton, `#Full`
  counts completed cartons and `#Made` counts releases after lift.
  Rebuild Box in Tray / pallet after teaching the stopped carton.
  The site program reads named inputs directly. It needs no Cartons
  tracking job. Start with the station empty and both interlocks and
  feedback checked. Reconcile the carton and tool manually after a stop.
- Site inputs are active-high carton presence and independent stopped
  feedback. The latter must drop during advance and return after arrival.
  Set the timeout per belt transition. For direct drive, configure the
  X Conveyor in velocity mode with site acceleration before use. For PLC,
  a 100 ms pulse requests one locally interlocked index. The PLC must ignore
  a held request, enforce its own timeout and handle loss of communication.
  The template checks signals at program steps. It cannot replace continuous
  hardware interlocks or verify grip on a physical pouch.
- `fixtures/templates/indexedD800.json` covers practice and both site
  scripts in `deltax-core/tests/templates.rs`. D800, X Conveyor and
  Modbus I/O were simulated. No customer controller or hardware tested.

- New project → Pack into cartons → Delta X S → 800 mm or 600 mm →
  Rotate W to align the logo. The switch is off by default. Practice sets
  up four axes, a marked pouch, two belts and the simulated carton sensor.
  The white mark faces robot +X at release. Existing projects keep their scripts.
- With simulation off, teach an asymmetric Shape including the logo in
  Belt, calibrate it, and check that a half turn changes the angle by 180°.
  Set #LogoReference to the robot-frame reading for a correctly oriented
  pouch (−180° to 180°). The same detector and calibration must be used
  for all picks. Recheck the reference after reteaching or recalibrating.
  The template assumes a centred vacuum cup, rotary W in degrees with the
  same positive direction as the measured angle, clearance for the turn
  and a fixed carton heading. Confirm all of these on site before checking
  the taught points. A 360° model alone cannot prove a good visual match.
- The generated GScript checks the reported W, requires #P.Directed and
  wraps the difference between #P.A and #LogoReference to ±180°. Both
  turns and their position checks happen outside SYNC. The D800 fixture
  exercises the practice and site programs with the simulator. No physical
  robot or customer camera tested.

- [20 lessons and a practical exam](d600-feeder/academy.md#vision-conveyor-packing)
  use a local two-carton timeline. Grading is independent of the desktop
  run. Score and last lesson use a separate course key on this computer.
- The wizard creates a D600 four-axis simulator with the practice belt,
  simulated Modbus input, carton job and two readable programs. Use
  UPDATE_FIXTURES=1 with the template plan test to regenerate pouches.json.
  The browser mock previews these jobs. GScript tracking runs in the core.
- Vision accepts one white end patch on an elongated colour blob. Tracked
  Directed requires a measured angle with period 360°. The wrist turns
  outside SYNC at clearance. The input belt uses the job speed on the
  marked preset unless an encoder supplies travel.
- The core integration test reads the wrist at both vacuum edges and
  checks placement against moving pocket centres and the original print
  direction. The practice pieces are rigid. This test covers neither arbitrary
  logo recognition nor physical conveyor commissioning.
- Completed the 20 lessons in the Vietnamese browser mock. Also checked
  the small English layout and the New project path with an undersized
  carton. The browser preview cannot execute the tracking primitives.

## Delta X Academy and shared workspaces

- [Academy 2.0](d600-feeder/academy.md) groups 15 D600 lessons into five
  chapters. curriculum.ts owns the skill, panels, scene and evidence list.
  Guided and independent attempts share the workbench. Old marks load
  alongside local scores. Independent passes are tracked separately.
  Isolated 3D replays share the classroom reducer. Scale, tolerance and
  seven recovery exercises use local examples. No physical mode.
- Exam projects start with a simulated D600, Practice camera and variables.
  The learner composes the template's six GScript sections. A run must
  start after detection, tray setup, assembly and dry run. Final inspection
  reads the simulated world per run and tray. Only a previous pass persists
  across attempts. Retry resets the simulated world explicitly.
- The workbench uses TaskGuide, TaskSteps and TaskCue. The latter follows
  existing controls and never invokes one. Course checks and hints live in
  course.ts and coaching.ts. Practise again starts a new observation attempt
  and retains earned marks, saved points and any sample created in that
  lesson. A retained project count cannot pass a new run check. The guided
  camera changes framing on entry and on batch completion. Its temporary
  tool trace does not change the manual trail setting.
- The new D600 template stores Tray as an ordinary list of points. The
  Variables editor, program and 3D scene use that same list. Standard
  grids can have one or two rows of up to four pockets. Old Slot-based
  projects are left untouched. Create a new project for this guide.
  Use UPDATE_FIXTURES=1 with the template and academy course Vitest files
  to refresh the GScript examples run in the Rust template suite.
- The shared SDK provides the inspector layout for Weld 0.4.5, Paint 0.1.2
  and Print 0.1.2. Built and viewed all three in the kit host. Weld replay
  needs the app's preview service. The browser mock showed the torch and
  arc only. The core test checked the joint track with and without a virtual
  source. No plugin permissions changed.
- Checked the workbench lessons across multiple browser mock sessions
  including English/light, Vietnamese/dark, a narrow layout, Escape in the
  tray editor, taught points, Vision, dry run and an operator run with
  three pickups, no misses and three releases. Rechecked the wrist pointers,
  wrong answers, retry, model discard, operator handoff and a 2 × 3 batch
  with six pickups and six releases in the browser mock. Five Rust D600 template tests
  cover both sample programs, baseline picks, reopening and running a 2 × 3
  tray, dry run isolation and TCP refusal. The reopened tray test checks
  each bar position and angle. In the browser mock checked the 3D replay,
  calibration and classification mistakes, an independent pass, all seven
  incidents and a six-part practical exam (100/100). This exercise did not
  cover physical tests or desktop installation.

## D600 feeder exercise

- [Tutorial](d600-feeder/README.md) and New project → Vibratory feeder · D600.
  The simulated link uses `delta-x-s-d600?axes=4`, one extra axis and table Z −705 mm.
  `practiceFeed()` only refills the built-in Practice table in this isolated cell.
  It alternates two settled layouts. The optional `"keep"` argument retains
  placed bars during a refill. The browser uses known geometry and the
  core detects bars in synthetic images. Neither models the vibration motor.
- The generated plan in `fixtures/templates/feeder.json` runs in the core template
  tests. Two batches put down six bars with no misses. Dry run leaves the table
  alone. A loopback TCP link fails the guard even with `Checked` set.
  Browser checks used the operator screen and workbench. No physical hardware,
  desktop webview, deployment or real camera calibration was tested.

## Architecture verification

- Reproduced two incorrect operator states before the fix. A latched STOP still
  requires Home with `requireHome=false`. During Home the operator waits for
  a fresh snapshot. The workbench hint covers all connected devices while the
  operator checks the robots selected by the product.
- Playwright on the Vite mock with Elbot, English/light and Vietnamese/dark.
  With initial Home optional, Escape in the tray template speed field stopped
  the run. Run returned after Home. Checked point navigation, ChArUco, Weld
  search before and after mock installation, and desktop splits after a
  390 px viewport. No installed app, paired browser or physical device tested.
- Local macOS checks passed. Frontend 1,127 passed, Rust workspace 1,290 passed
  and 3 ignored. The Elbot lab subset passed 18 frontend and 21 Rust checks.
  Vite still warns about large chunks and Cargo reports future incompatibility
  in `block` 0.1.6. No new packages or release.
- `npm run check:architecture` checked 12 crates and 298 frontend modules.
  A temporary fixture with a forbidden sibling dependency, an import cycle and
  a direct Tauri core import outside the API failed on all three as expected.

## Workbench UX verification

- Escape requests STOP during key capture in the app, including the operator screen.
  Use the close button to dismiss a dialog without sending STOP. The plugin frame
  still relies on its SDK forwarding the key. A sent request does not confirm a
  physical halt. These changes shipped in beta.8.
- Playwright on the Vite mock with simulated Elbot, English/light and Vietnamese/dark.
  Checked Control and 3D, Program and Variables, Vision, plugin search and Weld
  replay at desktop sizes, then compact navigation at 390 and 768 px with touch
  mode enabled. Returning to desktop restored the tested divider positions.
  Escape worked in the command palette, a settings input, a taught-point input,
  Vision Home Recovery and the Weld frame. In the tray template it stopped a run
  from the operator speed field without a worker failure and showed the need to home.
- Local macOS checks passed for the frontend, Rust workspace and Elbot lab.
  The mock Weld replay showed the torch and seam without joint clearance data.
  The Rust simulator tests exercise the core separately. No installed app, paired
  remote browser, physical touchscreen or hardware was exercised in this pass.

## Engineering handover verification

- Clean local clones on macOS arm64, Node 22.12.0, npm 10.9.0 and Rust 1.96.
  Source baseline `8d6441c`. The initial npm cache was incomplete. An approved
  install used the lockfile. Subsequent `npm ci --offline` succeeded.
  Cargo used the existing dependency cache and an isolated build directory.
- Full checks on the unchanged application sources passed. Rust workspace
  1,285 passed, 3 ignored (published store, YOLO training, diagnostic image).
  Frontend 1,099 passed. Formatting, Clippy with warnings denied, version check,
  typecheck, frontend build and unsigned desktop debug build passed.
- [Elbot lab](engineering/elbot-lab.md) baseline had 18 frontend and 20 Rust
  checks. A disposable branch reproduced the missing helper failure, then passed
  with one additional frontend case. The solution stays outside the main tree.
  A deliberately broken link failed the handover check as expected.
- Browser mock checked English at desktop width and Vietnamese in dark mode
  at 375 px. The A4 pair showed two 184 mm grids. A size change cleared the
  review. Both blocked views refused confirmation and Esc triggered STOP.
- The original onboarding exercise was local. It did not cover a clean OS
  installation, Windows, Linux, hosted CI, the packaged installer, a live
  camera or a physical robot.
  The next team member should repeat the [setup](engineering/setup.md) on
  their own machine and send the maintainer a local review using the template.

## The repository

- Beta.6 included work on stages 29, 32 (b)–(d), 33 to 37, 38 and 39.
  Weld remains simulation-only.
- On 2026-12-15 the owner confirmed the right to distribute the ELBOT-S5
  model used in the app and Weld (`shared/robot3d/models/elbot.glb`, built
  by `scripts/models/build_urdf.py`).
- `.claude/launch.json` has local changes that are not committed on purpose (a second mock
  port). Leave it.
- An old worktree, `.claude/worktrees/musing-cerf-0d457b` (branch `claude/plugin-rights`), was
  merged long ago (`7ff5936`). Never commit `.claude/worktrees/`.
- `gh-pages` holds only public pages: `/phone/` (a copy of `web/phone/index.html`, last
  `f0ed599`) and `/phone-trial/` (a copy of `tools/phone-trial/index.html`). When either file
  changes, it must be copied there again, and that push needs the owner's word each time.

## Maintenance

All five sections of the [maintenance plan](design/maintenance-plan.md) are in beta.6.

1. `909e88e` captured Elbot selection, legacy designs and replay behaviour before
   refactoring. Both Weld GScript fixtures and plugin permissions are unchanged.
2. `db227a5`, `94d2e89` and `1a6a73d` separated device reads and selection,
   preview requests and results, and edits, undo and queued saves.
3. `213f3a1` and `78157e7` shared offline rendering and added import checks.
   The host independently checks project changes and simulated source readiness.
   `5e9a17a` keeps the fallback target fixed while Workspace opens a report.
4. `65d4ecb` shared SDK controls across Weld, Paint and Print. `b668d0b` kept
   STOP visible at narrow widths. Checked English/light and Vietnamese/dark,
   keyboard navigation, touch, 365 px panels, signed decimals and invalid inputs
   in the browser mock. Checked STOP placement at 18 widths in both modes.
5. `8a32e9b`, `1c46226` and `19ce37b` isolated practice cameras and jobs,
   arm joint tracking and reach checks, and the core Vision API. `0f08165` and
   `d1c0695` separated Workspace replay and the 3D renderer lifetime. In the
   mock, switching to Delta X 3 and back and reopening Workspace left one
   canvas and label layer. Closing removed both. Esc stopped the replay.

Offline workspace tests passed (1,275 passed and 3 ignored by default, for
the published store, YOLO training and a diagnostic image). Formatting,
Clippy 1.96 and 1.100 with warnings denied, type checks, 1,079 frontend tests,
the UI build, version check and Weld, Paint, Print and starter packages passed.
Cargo still reports third-party macOS warnings and a manifest warning about
`tracing` in `deltax-gscript`. Vite reports chunk size and mock import warnings.
The packages at that check were Weld 0.4.4, Paint 0.1.1 and Print 0.1.1.
The Dev build and all three plugins were installed locally on 2026-12-14.
No store publication or hardware trial.

## Local Vision Home Recovery work after beta.6

The simulator review and print picker shipped in beta.7. The estimator receives a
surveyed rig. Its independent test uses different optics and mounts. Core tests
read the PDF and SVG grid geometry on every run. For a separate raster check,
`VISION_HOME_PRINTS` writes pages to an existing folder and `VISION_HOME_RASTERS`
reads the corresponding `<filename>.png` images on the next run.

The same test compares the default and two-board A4 replays in
`src/api/mock/vision/home/` on every run; `UPDATE_FIXTURES=1` records them again. The browser uses the straight pose for Live.
Custom sizes require the desktop simulator. No physical camera or robot was
tested. See [Vision](../ARCHITECTURE.md#vision) for module boundaries.

## Stage 39 history and open phone checks

Included in beta.6: the phone's page with AR (WebXR) or the printed sheet, and a **Spray**
button; plugin permission `phone` and SDK 3; one drive for the phone in the window
(`src/features/phone/drive.ts`, `forPlugins.ts`); Delta X Paint's **By hand** page
(`plugins/paint/src/hand.ts`, `main.ts`): link, follow, record, and a program of one
`PATH … END` per stroke at the hand's speed. The app's own Phone panel was removed.

**39(b) work frames.** In Control, teach the grid's lower left, lower right and upper
left corners as a work frame. Choose it on *By hand*. The sheet size and camera teaching
are there too. Recordings now store poses in the selected frame. Older recordings were
in robot space even if a frame was named, so they now replay in robot coordinates.

**39(c) drive ownership.** The window owns the drive. Each plugin page has its own
identity. STOP (including Esc in Paint), focus loss, Auto, a stale pose stream, a lost link,
a revoked switch or closing the page also cancel pending requests. After a stop, release
the button and enable following again at the computer. Checked with unit tests and the
mock app over WebRTC.

**Phone heartbeat follow-up.** An iPhone tracked the sheet at 5–8 poses/s with a
simulated Elbot. The log showed a late heartbeat after 12 segments. The window now
sends each fresh phone pose directly, independent of painting the window. Only the
mouse repeats a stationary target on a timer. The 300 ms tracking and 450 ms core
timeouts are unchanged. Retest the rebuilt Dev app with the iPhone. A stalled UI
was reproduced in a test, but the cause of the original delay is unconfirmed.

**Previous Dev build (2026-12-13).** The Dev app in `bundles/` was rebuilt from
`855028e` for 39(c). The ad hoc signature, version and embedded frontend were verified.
The Paint package from `c36023f` is unchanged. If the sheet-frame version is already
installed, keep it. The phone HTML still matches `gh-pages` at `f0ed599`. No push was
needed for this build.

Check camera orientation, drift, AR startup with the phone held still, and re-registration
between holds on hardware. The browser tests used a stand-in camera, WebXR and pose finder.

- Optional in (d), not built: switching the real gun with Spray while teaching (off by
  default).

## Delta X Weld

- The [shared workspace checks](#delta-x-academy-and-shared-workspaces) cover
  0.4.5. The following results belong to earlier builds.

- 2026-12-14, 0.4.4. Installed the packaged plugin in an isolated Rust core
  with automatic port probing off. The 200 mm example on simulated Elbot
  alone completed in 8.15 simulated seconds with 489 samples and no outputs.
  Replayed the matching program, device and 150 mm tool report in the browser
  mock. Checked the editor and Workspace at 6.07 s, STOP and Esc, optional
  source loss and TestFault. With WebGL disabled in the plugin frame, a
  delayed result after Esc or a change to the project's devices did not open
  Workspace. A fresh request opened the correct robot there.

- 2026-12-14, 0.4.3. Open Weld with a simulated Elbot and run the example.
  **Simulation → Test welding source** opts into Weld Simulator checks for this
  session. No host or permission changes. Packaged locally as
  `bundles/delta-x-weld-0.4.3.dxplugin`. Skipped native installation of 0.4.3.
  The offline Rust integration test covered both modes. An isolated core with
  automatic probing off ran the packaged plugin's 200 mm example on Elbot alone
  (8.15 s, 489 samples, no outputs). Replayed the matching report in the browser
  mock. Checked EN/VI, light/dark, a narrow panel, Esc, missing and disconnected
  sources and TestFault during replay. No native installation or hardware test.

- 2026-12-14, 0.4.2. See the [editor and checks](../plugins/README.md#delta-x-weld).
  Packaged as `bundles/delta-x-weld-0.4.2.dxplugin`. One left panel holds five
  tabs, with the same label placement and preview layout as Paint and Print.
  The isolated native 0.4.0 demo replayed a 17.33 s woven arc.
- Checked 0.4.2 in the browser mock with English and Vietnamese, light and dark,
  touch mode, keyboard tabs, a 365 px frame, linked translation and rotation,
  invalid inputs, a deliberate torch conflict, Esc and replay. At 1264 × 832
  the preview column matches Print at 864 px. Used the isolated core with
  automatic probing off, Elbot and Weld Simulator for a T joint (10.99 s)
  and a two-layer woven arc (32.25 s, 884 joint samples). Replayed matching
  reports in the browser. No native 0.4.2 installation or hardware trial.
- Checked 0.4.1 in the browser mock with both languages, light and dark themes,
  touch sizes, invalid and signed decimal inputs, a 365 px frame and Esc.
  Replayed the isolated core's result for the same two-layer woven arc script
  on simulated Elbot and Weld Simulator (32.25 s, 884 joint samples, automatic
  port probing off). No native 0.4.1 installation or physical test.
- 0.4.0 used an isolated core harness with simulated Elbot and Weld Simulator and
  automatic probing off. A two-layer pipe rim ran for 27.64 simulated seconds
  with 1,230 joint samples. A T joint took 10.99 seconds. Replayed core reports
  for matching scripts and tools in the browser mock. Checked linked translation
  and Z rotation, edge picking, two deliberate torch conflicts, pose scrubbing,
  follow view, Esc, TestFault, tab sizing, Vietnamese dark and narrow English light.
  Clearance checks sample approximate geometry and can miss contact.
- 2026-12-14, 0.2.0. See the [setup and example](../plugins/README.md#delta-x-weld).
  Use the matching Dev build and `bundles/delta-x-weld-0.2.0.dxplugin`. Adds
  `phone` for user-initiated pose reads and `files.pick` for DXF and CSV. No control
  permission. The previous straight seam format remains readable.
- Checked the 200 mm seam and the multi-run fixture (woven arc, three stitches,
  tilted tool, dwell and retraction) on the real core with simulated Elbot and
  Weld Simulator, automatic port probing off. The latter took 23.88 simulated
  seconds in the plugin-call harness. No collision reported or output activated.
  Mock checks included both languages, narrow layout, Esc, TestFault during replay
  and restart review. The workpiece is illustrative, excluded from collision checks.
- Open hardware gates in roadmap 38 and decisions 3–4. The phone comparison and
  measured CSV corrections are drafts. No physical phone precision test, power
  source, gas, arc, sensor, positioner or robot tested. The owner runs hardware.

## What is owed on hardware (the owner runs it, never you)

Use the [hardware checklist](hardware-checklist.md). The owner still needs to
verify Elbot X S drive replies, I/O levels, Home reference behaviour and
pendant controls at the machine. The D600 feeder and D800 packing scenarios
used simulated equipment. Camera calibration, print direction, vacuum,
carton detection, stop feedback and PLC interlocks need site validation.

Pending validation includes a session on the real Elbot (stages
34, 35, 37, 39: EBUF, firmware ARC, PATH with the gun, the follow), the phone on a real
Android (WebXR drift, the overlay) and a real iPhone (the sheet), two machines on one
network. Each roadmap stage ends with that session; write down what was not tried.

## Local installation snapshot from 2026-12-14

Historical observations only. Recheck the installed build before relying on it.

- `bundles/Delta X Software Pro Dev.app` was rebuilt offline from `ad5f9aa`
  on 2026-12-14. Verified the ad hoc signature, version 1.0.0-beta.5 and embedded
  frontend assets. The owner's GUI was left closed.
- Weld 0.4.4, Paint 0.1.1 and Print 0.1.1 are installed from local files, enabled
  with device control off. The permission sets are unchanged. Print was previously
  from the store. Verified installed pages and package hashes and loaded copies
  with the release core in an isolated profile with automatic probing off.
- The previous app and the three previous plugin folders are in `bundles/`,
  marked `2026-12-14 18h06, before maintenance`. Leave backups for the owner.
- Build it again only after the owner has quit the app; never kill it.

## How things were checked, and the traps

- **Mock UI** (`npx vite --port 1420 --strictPort`): a reload resets the mock. To reach the
  app's own modules from a script, import them with the exact URL the page loaded,
  `?t=…` included, or you get a second copy of the module (fetch the importing module's
  source to see the URL it uses). Plugins install there with
  `api.pluginInstall('/mock/Downloads/<file>.dxplugin')` (the mock lists
  `plugins/*/dist/*.dxplugin` at load) and `api.pluginSetControl(id, true)`.
- **Plugin stand-in**: `PORT=5194 node plugins/starter/scripts/dev.mjs plugins/paint`;
  `window.dxDev` (see `plugins/starter/AGENTS.md`), now with a pretend phone
  (`dxDev.phone({ connected: true })`, then `hold`, `spray`, `at`, `turn`). Changing
  `plugins/devhost/` needs `npm run plugins`, which rebuilds `plugins/starter/dev/host.js`
  (a test compares them).
- **Headless core.** Use a fresh directory on an isolated test system with no
  hardware attached. Before launching, write `{"safety":{"autoProbePorts":false}}`
  to `<scratch>/settings.json`. The server listens on the network. Use
  `target/debug/deltax-pro serve --data-dir <scratch> --port 8899 --ui dist`
  and pair only with `target/debug/deltax-pro remote pair --data-dir <scratch>`.
  The remote door refuses every plugin command
  ("only at the computer"), so plugins are checked in the mock or the stand-in. Check 3D, jog
  and arm-pose changes on the real core with the simulated robot, not only the mock: the
  mock hid two bugs before. Arm math lives in `shared/robot3d/armPose.ts`, re-exported by `src/api/armPose.ts`.
- **Native desktop.** The GUI ignores `--data-dir`. Both Mac builds share
  one Tauri identifier. Wait for the owner to quit the running app. Use a
  [separate test account](engineering/setup.md) without hardware and disable
  automatic probing in its app settings file before launch.
- Plugin fixtures: `UPDATE_FIXTURES=1 npx vitest run plugins/<name>` writes
  `fixtures/plugins/*.gscript`; the core's tests (`crates/deltax-core/tests/plugin_*.rs`) try
  them on the simulated robots.
- A flaky test: `packing_puts_each_part_into_a_place_of_a_carton_the_sensor_saw`
  (`crates/deltax-core/tests/templates.rs`) can fail on timing when the machine is loaded; it
  passes alone.
- With a robot connected, one UI action at a time and a fresh screenshot before each: a
  batch of clicks once homed the robot.
- Look at 3D at full size for collisions, floating or missing parts before calling it right.
- The disk is nearly full: after a release build delete `target/release/bundle`, `dist` and
  `target/debug/incremental`.
