# Where the work stands (hand-over, 2026-12-14)

Written when the work moved from Claude Code to Codex. The rules are in
[AGENTS.md](../AGENTS.md); what each stage is and what was checked is in the Status table of
[roadmap.md](roadmap.md). This page is what those do not say. Update it, or delete what is no
longer true, when the state changes.

## The repository

- `main` includes stages 39(c) and 38(a), **67 commits ahead of `origin/main` (`23fb905`), not pushed**: stages
  29, 32 (b)–(d), 33 to 37, 38(a) and 39 (Elbot, its 3D and poses, practice world, 3D parts, Pallet
  and Paint plugins, the phone). Push only when the owner says so.
- **Before any push of the Elbot work**, the owner must settle the licence of the ELBOT-S5
  meshes used for its 3D model (`src/features/robot3d/models/elbot.glb`, built by
  `scripts/models/build_urdf.py`). It is the owner's question, not yours.
- `.claude/launch.json` has local changes that are not committed on purpose (a second mock
  port). Leave it.
- An old worktree, `.claude/worktrees/musing-cerf-0d457b` (branch `claude/plugin-rights`), was
  merged long ago (`7ff5936`). Never commit `.claude/worktrees/`.
- `gh-pages` holds only public pages: `/phone/` (a copy of `web/phone/index.html`, last
  `f0ed599`) and `/phone-trial/` (a copy of `tools/phone-trial/index.html`). When either file
  changes, it must be copied there again, and that push needs the owner's word each time.

## The stage in progress: 39, paint taught by hand with a phone

Built (all local): the phone's page with AR (WebXR) or the printed sheet, and a **Spray**
button; plugin permission `phone` and SDK 3; one drive for the phone in the window
(`src/features/phone/drive.ts`, `forPlugins.ts`); Delta X Paint's **By hand** page
(`plugins/paint/src/hand.ts`, `main.ts`): link, follow, record, and a program of one
`PATH … END` per stroke at the hand's speed. The app's own Phone panel was removed.

**39(b) is built locally.** In Control, teach the grid's lower left, lower right and upper
left corners as a work frame. Choose it on *By hand*. The sheet size and camera teaching
are there too. Recordings now store poses in the selected frame. Older recordings were
in robot space even if a frame was named, so they now replay in robot coordinates.

**39(c) updated locally.** The window owns the drive. Each plugin page has its own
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

- Stage 38(a) built on 2026-12-14, simulation only. See the
  [setup and example](../plugins/README.md#delta-x-weld). The packaged plugin is in
  `bundles/delta-x-weld-0.1.0.dxplugin`. The Dev app was rebuilt from `c818b48` on
  2026-12-14. Verified the ad hoc signature, embedded frontend and simulator profile.
  Installed Weld 0.1.0 in a scratch session with automatic probing off. Preview pass
  finished the 200 mm example on the simulated Elbot with Weld Simulator in 9.44 s
  of simulated time, arc off. Copied only the installed plugin to the owner's plugin
  folder and verified its package hash, page and enabled state. The owner's projects
  were left alone. The mock UI covered English/light and Vietnamese/dark, a narrow panel, editing,
  reopening, fault and workspace checks. `plugin_weld` runs the same GScript fixture
  against the core's Elbot and source simulators. No physical robot or source tested.
  Next on the owner's go-ahead: 38(b), teaching, torch orientation and entry/exit paths.

## What is owed on hardware (the owner runs it, never you)

Nothing from stage 29 on was tried on a machine. Owed: a session on the real Elbot (stages
34, 35, 37, 39: EBUF, firmware ARC, PATH with the gun, the follow), the phone on a real
Android (WebXR drift, the overlay) and a real iPhone (the sheet), two machines on one
network. Each roadmap stage ends with that session; write down what was not tried.

## The owner's machine

- The owner's app: `bundles/Delta X Software Pro Dev.app` (release build of `c818b48`, signed
  ad hoc). Older copies sit beside it as `… (date, before …).app`; the owner deletes them.
- `bundles/delta-x-paint-0.1.0.dxplugin`: the Paint plugin with sheet frames, for the owner to
  install from file (it replaces the installed 0.1.0).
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
- **Real core**: `target/debug/deltax-pro serve --data-dir <scratch> --port 8899 --ui dist`
  with `settings.json` `{ "safety": { "autoProbePorts": false } }`; pair with
  `deltax-pro remote pair --data-dir <scratch>`. The remote door refuses every plugin command
  ("only at the computer"), so plugins are checked in the mock or the stand-in. Check 3D, jog
  and arm-pose changes on the real core with the simulated robot, not only the mock: the
  mock hid two bugs before. Arm math lives in `src/api/armPose.ts`.
- **A throwaway real app window** needs the owner's app closed (one instance per Tauri id);
  the GUI ignores `--data-dir`: run it with `HOME=<scratch>/apphome` and the settings above.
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
