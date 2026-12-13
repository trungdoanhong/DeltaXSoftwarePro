# Working on Delta X Software Pro

For any AI assistant (Codex, Claude Code, …) and for people. Where the work stands now, what
is owed and how things were checked: [docs/handoff.md](docs/handoff.md).

Delta X Software Pro is a rewrite of Delta X Software (C++/Qt) on Tauri 2 + Rust + React. It
controls real Delta X robots, conveyors, encoders, sliders and PLCs: a wrong move can hurt
someone or break something.

Read before changing anything:

- [ARCHITECTURE.md](ARCHITECTURE.md): data flow, the frontend contract, who owns which paths.
- [docs/product-brief.md](docs/product-brief.md): what the product is for (approved by the owner).
- [docs/roadmap.md](docs/roadmap.md): the stages, their consistency rules and the status of
  each. Do not re-plan: work stage by stage, and start a stage only when the owner says so.
  Update its Status table when a stage is built.
- [docs/release.md](docs/release.md) before any release.

## Working with the owner

- Reply in **Vietnamese**. Keep proposals short, with one recommendation.
- Say plainly what was verified and how (unit tests, simulator, mock UI, real core, real
  hardware) and what was not. Every roadmap stage ends with a session on real hardware; what
  was not tried there is written down as not tried.
- **Ask before** creating a GitHub repository, pushing, tagging or publishing a release.
  Commit locally otherwise.
- Do not write planning or analysis documents unless asked. Do not fan out parallel agents
  unless asked.

## Real hardware

- **Never run the real robot yourself.** Hardware tests are the owner's; they press the
  buttons. Use the simulator (`deltax-sim`, the Simulator tab, `start_demo`) or the mock UI.
- Do not open, probe or handshake real serial ports. A scratch instance of the app gets its
  own `--data-dir` with `settings.json` = `{ "safety": { "autoProbePorts": false } }`.
- With a real robot connected, do not drive the app's UI unless the owner asks for that
  exact step. Then: one action per call, a fresh screenshot before every click or key, never
  a blind Return or drag. Input once landed on the Control panel after a tab switch and homed
  the robot.
- The `delta-x` MCP tools (the app's own MCP server, `deltax-pro mcp`) talk to the owner's
  running app: read with them, do not run things.
- Never turn on "Allow AI control" and never answer macOS permission prompts for the owner.
- Esc is STOP, everywhere. Keep it so.

## Secrets

Never read, type, copy or upload the update signing key (`~/.tauri/deltax-pro.key`), its
password or any other password. The owner types them. Test credentials for a local scratch
instance are fine; do not echo them in chat.

## Code and text

- Code, comments, identifiers and docs in English. UI strings in English **and** Vietnamese,
  in the per-owner dictionaries under `src/i18n/`, with the same keys in the same order.
- Robot command references and manuals are for end users: describe behaviour (commands,
  parameters, replies, limits). No firmware internals (source files, commits, MCU pins,
  variable names).
- Helpers produce GScript the user can see; one place for each thing (see the roadmap rules).
- Never run prettier on the repository. Never commit `.claude/worktrees/`.
- Commits: a conventional prefix (`feat(scope):`, `fix(scope):`, `release:`), a body that says
  why, and a `Co-Authored-By` line naming the assistant that wrote it.

## The legacy app and the firmware

- `../Delta-X-Software` (the Qt app) is **read-only**: read it for product knowledge and hard
  truths (protocols, kinematics, calibration math, safety rules, file formats, GScript). Do
  not modify any file there, and do not copy its architecture, classes or naming.
- Robot firmware (`../Delta_Firmware`, other repositories) is reference only.
- Device truth is docs.deltaxrobot.com; extracted copies and the source precedence are in
  `docs/reference/devices/`.

## Build and test

Build offline with the crates already in the cache; do not download without asking.

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
npm run typecheck && npm test && npm run build
node scripts/bump-version.mjs --check
```

- CI uses a newer clippy than the local default: before pushing, also run
  `cargo +1.100.0 clippy --workspace --all-targets -- -D warnings` with its own target dir.
- Template fixtures: `UPDATE_FIXTURES=1 npx vitest run src/features/templates/plan.test.ts`.
- Look at the UI with the mock backend: `npx vite --port 1420 --strictPort` in the
  background, then open `http://localhost:1420` in a browser you can drive. Check English and
  Vietnamese, light and dark, and a narrow width. An edit reloads the page and resets the mock.
- A release app for the owner's Mac: `CARGO_NET_OFFLINE=true npx tauri build --bundles app`,
  copy it into the git-ignored `bundles/`, then `codesign --force --deep -s -`. Ask the owner
  to quit the running app first; do not kill it. Back up their projects before writing them.
- The disk is nearly full: after big builds delete `dist`, `target/debug/incremental`,
  `target/release/bundle` and any extra target dirs.

## Releases

Tags `v*` build a **draft** release on GitHub for macOS, Windows and Linux. Installed copies
read `releases/latest/download/latest.json`, and GitHub's "latest" skips pre-releases: while
every version is a beta, publish it with *Set as a pre-release* unticked and *Set as the
latest release* ticked, or no installed copy is offered the update. Version bumps go through
`node scripts/bump-version.mjs <version>`; move the `[Unreleased]` notes of `CHANGELOG.md`
under the new version.
