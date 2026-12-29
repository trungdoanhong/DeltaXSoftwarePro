# Working on Delta X Software Pro

Delta X Software Pro is a rewrite of Delta X Software (C++/Qt) on Tauri 2 + Rust + React. It
controls real Delta X robots, conveyors, encoders, sliders and PLCs: a wrong move can hurt
someone or break something.

## Read by scope

Every agent follows this file in full. Before editing, check `git status --short`.
Read only the sections of linked documents that apply to the task. Search by heading
or path and reuse unchanged context.

- For code changes, read [architecture principles](ARCHITECTURE.md#principles), the
  [five consistency rules](docs/roadmap.md#five-rules-that-keep-the-app-consistent), the
  affected [ownership rows](ARCHITECTURE.md#ownership) and the relevant data flow or
  contract. For UI work, include the [frontend contract](ARCHITECTURE.md#frontend-contract).
- For product behaviour, check the approved [product brief](docs/product-brief.md).
  For ongoing work, check the matching [handoff](docs/handoff.md) and
  [roadmap status](docs/roadmap.md#status) entries.
- For anything that could affect motion, device access or safety, always read §6.4 of
  the product brief and [the cell supervisor](ARCHITECTURE.md#the-cell-safety-supervisor).
  Include the relevant device references and control paths, even for UI changes.
- Read [docs/release.md](docs/release.md) before any release.

Do not re-plan. Work stage by stage, and start a stage only when the owner says so.
Read its acceptance criteria before starting and update the Status table when built.

## Working with the owner

- Reply in **Vietnamese**. Keep proposals short, with one recommendation.
- Say plainly what was verified and how (unit tests, simulator, mock UI, real core, real
  hardware) and what was not. Every roadmap stage ends with a session on real hardware; what
  was not tried there is written down as not tried.
- **Ask before** creating a GitHub repository, pushing, tagging or publishing a release.
  Commit locally otherwise.
- Do not write planning or analysis documents unless asked.

## Parallel work

- Use parallel agents without asking when independent tasks will finish faster that way.
  Keep small or tightly coupled changes with one agent.
- Agree on shared interfaces first. Give each agent a distinct task, files it may edit
  and focused checks. Assign one writer per file, including shared types and fixtures.
- All agents follow the same hardware, secrets and approval rules. The main agent alone
  handles any explicitly requested interaction with the owner's running app.
- Agents report changes, checks and gaps. The main agent reviews the combined diff,
  verifies integration and commits only the task's changes. Preserve unrelated work,
  including staged changes.

## Choosing agents

The project default is GPT-6.3 Astra at medium effort. For each independent subtask,
choose the most focused role in [the project agents](.codex/agents/) that covers its risk.
If named roles are unavailable, pass the model and effort below explicitly when spawning
with a fresh context. Include the task, file boundaries, acceptance checks and a reminder
to read this file first.

| Role | Work | Model | Effort |
|---|---|---|---|
| `dx_scan` | Read-only code search and documentation lookup | `gpt-6-luna` | `high` |
| `dx_polish` | Local CSS, copy and translations | `gpt-6.2-sol` | `low` |
| `dx_ui` | React and TypeScript features | `gpt-6.2-sol` | `medium` |
| `dx_tests` | Routine unit and regression tests | `gpt-6.2-sol` | `medium` |
| `dx_core` | Rust, complex logic and debugging | `gpt-6.3-astra` | `high` |
| `dx_review` | Read-only review of the integrated diff | `gpt-6.3-astra` | `high` |
| `dx_safety` | Motion, kinematics, device control, safety and critical architecture | `gpt-6.3-astra` | `xhigh` |

Risk takes priority over file type. Use `dx_safety` for safety-sensitive implementation,
tests and review, including UI controls. If a task proves harder than expected, pass
the findings to a higher-effort role. Keep all safety checks regardless of effort.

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

Build offline with cached dependencies. Do not download without asking. Reuse build
caches and run independent checks concurrently when resources allow. Avoid duplicate
checks and concurrent writes to the same build directory or fixtures.

- **During development**, test the affected paths first. For example, use
  `cargo test --locked --offline -p deltax-core --test dry_run` or
  `npm test -- src/features/templates/plan.test.ts`. Expand coverage to affected callers.
- **For small, isolated changes**, finish with the relevant tests and formatting or
  type checks. For docs alone, review the diff and run `git diff --check` and
  `npm run check:handover`.
- **For safety-related changes**, always run the affected safety tests with simulators
  or mocks. Cover refusal, STOP, failure and recovery where applicable.
- **For major tasks, shared contracts, cross-module or safety changes**, run
  [the full checks](docs/engineering/setup.md#full-local-checks) once on the combined
  result with `npm run check`. Also require a passing full run before integration,
  push or release. Reuse a passing run only while its inputs are unchanged.
  This script builds the UI before the shell embeds `dist/` and runs CI's Clippy
  (1.100.0) in `target/clippy`.

## Fixtures, UI and local builds

- Regenerate template fixtures only for intentional changes with
  `UPDATE_FIXTURES=1 npx vitest run src/features/templates/plan.test.ts`. Review the diff.
- For UI changes, start the mock backend with `npx vite --port 1420 --strictPort` in the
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
