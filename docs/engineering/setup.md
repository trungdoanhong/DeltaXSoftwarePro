# Set up a development checkout

[Team workflow](../../CONTRIBUTING.md) · [Module map](modules.md) · [Elbot lab](elbot-lab.md)

The first milestone is a passing simulator test on your own checkout. Leave
physical devices disconnected. Keep automatic probing and AI control off.
The browser mock and automated tests below do not need the desktop window,
access to customer projects, signing keys, camera permissions or a GitHub token.

## 1. Establish the baseline

Ask for the approved commit ID. Local changes on another machine do not arrive
with a clone. Use the team's repository or a local clone supplied by the owner.
From the parent directory, for a published revision, use

```sh
git clone https://github.com/trungdoanhong/DeltaXSoftwarePro.git
cd DeltaXSoftwarePro
git status -sb
git rev-parse HEAD
```

If the ID is missing, ask the maintainer for that revision before diagnosing
a missing feature. A local handoff can use `git clone --no-hardlinks /path/to/source new-checkout`
from a separate parent directory. This copies committed files only. Check
`git remote -v` privately. The clone's origin now points at the supplied folder.

## 2. Install the toolchain

Use Git, Node 22.12 or newer in the 22.x series with npm, and stable Rust
through rustup with rustfmt and Clippy. Use the matching
[Tauri 2 prerequisites](https://tauri.app/start/prerequisites/) for your OS.
The [CI workflow](../../.github/workflows/ci.yml) is the reference for build jobs.

| Platform | Native prerequisites and check |
| --- | --- |
| macOS | Xcode Command Line Tools. Verify with `xcode-select -p`. A universal installer needs both Rust targets. A development build uses the host target. |
| Windows x64 | Visual Studio Build Tools with Desktop development with C++, Windows SDK, WebView2 and the MSVC Rust toolchain. Check the host in `rustc -vV`. |
| Ubuntu 22.04 | Install the Linux dependencies listed in CI, including WebKitGTK 4.1, libudev, OpenSSL and libclang. Check `pkg-config --modversion webkit2gtk-4.1 libudev`. |

Run each command separately from the repository root. Use PowerShell on Windows.

```sh
git --version
node --version
npm --version
rustc -vV
cargo --version
rustup component list --installed
```

## 3. Prepare dependencies

Use the two committed lockfiles. Follow [AGENTS.md](../../AGENTS.md) for
download approval. In a preloaded environment use

```sh
npm ci --offline --no-audit --no-fund
cargo fetch --locked --offline --target aarch64-apple-darwin
```

Replace the target above with the **host** from `rustc -vV`. Fetching for every
target can require packages unrelated to your machine. A checkout with an
existing `node_modules` directory is not proof of a populated npm cache.
`npm ci` replaces that directory. Use a fresh clone for this check.

On a new machine, after approval to download dependencies, use the following
instead, again substituting the host. Run only the step that needs the network.

```sh
npm ci --prefer-offline --no-audit --no-fund
cargo fetch --locked --target aarch64-apple-darwin
```

Do not regenerate lockfiles to get past a cache miss. The Rust graph includes
a pinned Git dependency. Check both registry and Git caches for offline use.

## 4. Reach your first green run

```sh
npm run handover
```

This checks tracked Markdown links and architecture boundaries, typechecks the UI
and runs focused frontend and Rust tests for Elbot. It uses the real engine and isolated simulators
with in-memory and loopback connections. No Tauri installation or plugin
installation is needed. The loopback tests need permission to bind local TCP.
Look for passing `elbot`, `plugin_weld` and `vision_home_recovery` suites.
Then do the [practical exercise](elbot-lab.md).

For documentation changes, stage new files before running `npm run check:handover`.
It checks local inline links and simple heading anchors in project guides against
Git paths, including exact case. External URLs and generated or third-party
documentation are outside its scope.

To inspect the UI, run `npm run dev -- --port 1420 --strictPort`. Open
[localhost](http://localhost:1420) in a browser and select **Elbot** under
**Try the simulator**. The browser uses the mock backend. Stop Vite with Ctrl+C.
Keep the desktop closed for this exercise.

## Full local checks

One command runs every local check in dependency order and stops at the first
failure. Windows and Linux CI run this command directly.

```sh
npm run check
```

It checks the version numbers, the links and headings of the guides, the order of
the folders and crates, the interface (types, tests, build) and the Rust
workspace (format, Clippy, tests). The interface comes first because the desktop
shell embeds `dist/`. Each part also runs alone: `check:version`,
`check:handover`, `check:architecture`, `check:ui`, `check:rust`, `check:clippy`.

macOS CI runs the same checks across three runners. Each builds the UI. The
first runs the repository checks, UI tests, Rust formatting, Clippy and doc
tests. Nextest distributes the Rust unit and integration tests across all
three. The final job compares the JUnit reports with Cargo and nextest
discovery and fails on missing or duplicate tests. Nextest is only needed in CI.

Clippy uses the version CI names, once installed with
`rustup toolchain install 1.100.0 --component clippy`. It keeps its own folder,
`target/clippy`; delete it when the disk is full.

`cargo build --locked --offline -p deltax-pro` builds an unsigned development
binary without launching it. For changes to a plugin, also run
`npm run plugins` and inspect the tracked SDK host diff. Use
[plugin instructions](../../plugins/README.md) for packaging.

For desktop development on an isolated machine use `npm run tauri dev` after
closing the browser dev server. The GUI loads the current user's settings.
Use a separate OS test account with no hardware attached. The headless
`--data-dir` flag does not isolate a GUI session. For headless work create an
empty settings folder with `settings.json` containing
`{"safety":{"autoProbePorts":false}}` before starting a separate instance.
See [handoff notes](../handoff.md#how-things-were-checked-and-the-traps).

## Common failures

| Symptom | Next check |
| --- | --- |
| npm reports `ENOTCACHED` | Record the missing package and request permission for a locked install. |
| Cargo cannot find a revision offline | Check the host, locked Git revision and local Cargo cache. Use approved dependency preparation. |
| Tauri cannot find assets or a debug window is blank | Verify `dist/index.html` for builds. For the development window use the combined dev command. |
| Port 1420 in use | Identify the existing server. Use another local port for the browser mock only. Leave the owner's app running. |
| A simulator test times out | Save the failure, rerun the named test alone and report both results. Avoid simultaneous builds into one Cargo target directory. |
| Browser shows a replay limitation | Use the default or A4 pair in the mock. Run the Rust tests for custom sizes. |
| Disk pressure | Use a dedicated `CARGO_TARGET_DIR`. Remove only build outputs created for this test after all jobs finish. |

Report OS, host, tool versions, full commit, exact commands, first failing
diagnostic, rerun outcome and remaining gaps. Redact tokens and personal paths.
