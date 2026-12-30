<div align="center">

# Delta X Software Pro

**Connect, control and program Delta X robots — plug in, press Connect, and the deeper tools are there when you need them.**

macOS · Windows · Linux &nbsp;|&nbsp; [Tiếng Việt](README.vi.md) · **English**

</div>

> **Beta software.** Delta X Software Pro uses Tauri 2, Rust and React.
> See the [hardware checklist](docs/hardware-checklist.md) for recorded trials.
> Treat unverified motion as untested and keep the power switch within reach.
>
> [User guide](docs/user-guide.md) · [Developer onboarding](CONTRIBUTING.md)

## What it does

**Works in two clicks**
- The start screen lists what is plugged in and what it is (Delta X robot, conveyor, encoder);
  pick one and press **Connect**. No device at hand? **Try the simulator**.
- Home, jog (step or hold), go to a position, switch the tool, read and set I/O, from one
  control panel that is built from the device's profile.
- Teach points: save where the robot is under a name and add a move to it to a program in
  one click. A workspace view shows the tool and the points from above and from the side.
- A one-time safety checklist before the first real robot, and an optional speed limit
  (off by default) that caps every move, manual, program or AI.
- Plain-language errors with what to do next.

**Programs**
- A GScript / G-code editor with checking as you type, autocomplete from the device's own
  command reference, a Problems list, Run / Stop, live output and a variables table.
- Several programs can run at once (one per robot); existing Delta X Software scripts are the
  conformance set (`fixtures/gscript/legacy-examples`).

**Vision**
- A **Vision** panel sets a camera job up in five steps: Image, Calibration, Parts, Output,
  Run. Cameras: USB or built-in, a picture file, and a practice camera that needs no hardware.
- Parts are taught by dragging a box around one sample and found by colour or brightness and
  size. Calibration by touching points with the robot, or with a printed chessboard or the
  Delta X calibration sheet (tilted camera, wide lens).
- Or a program outside the app finds the parts (a YOLO model, OpenCV, C#…): a small web
  server that gets each picture and answers with boxes (the Delta X Detector API, two HTTP
  requests). The app can write a detector to start from, start it itself once the operator
  allows the command on that computer, or use one on another computer. A Python helper and
  samples in [`examples/detectors`](examples/detectors).
- Programs read the parts in robot coordinates: `detect("job", "list")`,
  `readDetection("list", index, "P")`.

**Moving conveyors**
- `SYNC (vx, vy, vz)` … `SYNC OFF` makes the robot follow the belt while it glues, draws or
  picks; the moves are written as if the part stood still.
- A vision job on a belt lists each part once, with the moment of its picture;
  `waitForPart` and `SYNC … AT` then pick it as it rides by. The belt is followed at a steady
  known speed or by an encoder, and the camera can measure the belt velocity.
- Several robots share the parts of one belt: one table of parts per vision job, and a robot
  claims a part before it goes for it (`captureAndDetect`, `claimObject`, `completeObject`,
  `objectsInArea`…). Programs of Delta X Software 2 that use these commands and the
  `G01 … SYNC` form run; see the user guide for what to check when bringing one over.

**Safety rules are code**
- One command in flight per device; a motion command is never sent twice.
- A lost reply holds the device ("quarantine") and faults the cell: everything stops, and
  only the operator can reset the fault after confirming it is safe.
- **STOP** (button or `Esc`) always works. After a stop the robot takes nothing but questions
  until the operator presses **Home**.
- Manual control is blocked while a program runs.

**Your work saves itself**
- A project is a folder of plain text files (devices, programs, variables, layout), written
  as you change things.

**AI control (MCP)**
- An optional built-in MCP server lets AI assistants see devices, programs and logs.
  They are read-only until you turn on *Allow AI control*, they can never reset a fault or
  change their own access, and every call is shown in the app.

**Languages**: English and Vietnamese.

### Devices in this version

| Device | Notes |
|---|---|
| Delta X 2 | serial |
| Elbot | six-axis arm, built-in simulator and serial profile |
| Modbus I/O | see [module profile](profiles/modbus-io.toml) |
| Weld source simulator | optional fault testing in Weld, simulation only |
| Delta X 3 (firmware below 2.0) | serial or Ethernet |
| Delta X S V5 (D400, D600, D800) | serial; several details are assumed (see [`profiles/README.md`](profiles/README.md)) |
| X Conveyor / X Encoder board (firmware 2.1.1), Desktop Conveyor (1.1.3) | serial |
| Slider X | serial, added by hand (it has no handshake) |
| Anything else that talks in text lines | "Generic device": console only |
| USB or built-in camera | vision input. Phone tracking uses a separate workflow |
| Industrial camera, GigE Vision or USB3 Vision (Hikrobot, Basler …) | for vision, without the maker's software |

Each model is a data file in [`profiles/`](profiles/), written from
<https://docs.deltaxrobot.com>; the extracted reference and the open questions that need a
recording from real hardware are in [`docs/reference/devices/`](docs/reference/devices/README.md).
What was tried on real machines is in the [hardware checklist](docs/hardware-checklist.md) (Vietnamese).

### What is included

- Elbot simulation, 3D playback and phone teaching. [Weld, Paint and Print](plugins/README.md) install separately.
  Weld runs in simulation only. The drawing tools support SVG and DXF.
- The [Vision Home Recovery experiment](docs/vision-home-recovery/README.md)
  only reviews a simulated Elbot.

## Install

Download the installer for your system from
[Releases](https://github.com/trungdoanhong/DeltaXSoftwarePro/releases):

| System | File | First start |
|---|---|---|
| Windows 10 / 11 (64-bit) | `…_x64-setup.exe` | Installs for the current user, no administrator needed. The installer is not code-signed yet, so SmartScreen warns: **More info → Run anyway**. |
| macOS 10.15 or newer (Apple Silicon and Intel) | `….dmg` | Drag the app to Applications. It is not notarized yet: the first time, **System Settings → Privacy & Security → Open Anyway**. |
| Linux x64 | `….AppImage`, `.deb` or `.rpm` | Look for `amd64` or `x86_64`. |
| Linux ARM64 | `….AppImage`, `.deb` or `.rpm` | Use the `arm64.deb` package on a Pi running 64-bit Raspberry Pi OS or Debian. |

A Delta X robot on USB shows up as a serial port. If Windows lists it under *Other devices*
without a COM port, install the driver of its USB-serial chip (usually CH340), then plug it in
again.

Installed apps check for a newer version a few seconds after they start, and from
**Settings → About → Updates**. A new version is offered, never installed on its own, and
installing is refused while a device is connected or a program runs. The updater reads
GitHub's latest published release. A beta published as Latest can be offered.

## Try it without hardware

- In the app: **Try the simulator** on the start screen lets you pick a model. Choose **Elbot** and press **Start**.
- From a terminal, serve a simulated device on TCP or a virtual serial port and connect to it
  like a real one:

```bash
cargo run -p deltax-sim --bin dxsim -- --list
```

```bash
cargo run -p deltax-sim --bin dxsim -- --model delta-x-3 --tcp 127.0.0.1:8844
```

The simulators are written from the device documents independently of the app's protocol code
(their assumptions are listed in [`crates/deltax-sim/ASSUMPTIONS.md`](crates/deltax-sim/ASSUMPTIONS.md)).

## Build from source

Follow the [setup guide](docs/engineering/setup.md) for Node 22.12+, stable Rust,
Tauri prerequisites and the locked dependency install. Then run the Elbot checks.

```bash
npm run handover
```

To work on the UI alone, `npm run dev` opens it in a browser against a mock backend
(`http://localhost:1420`; add `?demo=1` to start with a connected simulated robot). A debug
build of the app loads its UI from that same dev server, so `cargo run -p deltax-pro` alone
shows an empty window; use `npm run tauri dev`, which starts both.

### Releases

Version tags start draft builds for three platforms. See the
[release runbook](docs/release.md) and [changelog](CHANGELOG.md).

### Tests

Run the [full local checks](docs/engineering/setup.md#full-local-checks)
before submitting changes.

`crates/deltax-core/tests/e2e.rs` drives the real engine against the simulators over loopback
TCP: connect, home, move, run programs, stop, faults and recovery, restart.

## AI control

Turn it on in **Settings → AI control** (off by default). The server listens on this computer
only and needs a token; AI assistants can look until you also turn on *Allow AI control*, and
STOP is always allowed. The settings page shows the configuration to paste. With Claude Code
(macOS path shown; use the app's executable on Windows and Linux):

```bash
claude mcp add delta-x -- "/Applications/Delta X Software Pro.app/Contents/MacOS/deltax-pro" mcp
```

`deltax-pro mcp` forwards to the running app; it never starts a second copy of the engine.
While the app is closed or its AI control server is off, every tool answers with what to turn
on, and the AI client does not need a restart once you do.

## How it is organised

A Rust core (`crates/`) that does not know the UI, a thin Tauri shell (`src-tauri/`) and a
React UI (`src/`). [ARCHITECTURE.md](ARCHITECTURE.md) explains the crates, the contract
between core and UI, the safety supervisor and the rules for contributing;
[docs/product-brief.md](docs/product-brief.md) (Vietnamese) is who the app is for and what
it must get exactly right.

## License

[Apache-2.0](LICENSE).
