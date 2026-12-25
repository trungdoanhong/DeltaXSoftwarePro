# Device reference

Wire protocols of the Delta X devices, extracted on 2026-12-02 from
<https://docs.deltaxrobot.com> (the project owner's designated source for G-code and device
configuration). One file per device; every file has the same sections (identity, transport,
handshake, completion and errors, command table, modal state, unsolicited messages,
differences, not stated).

| File | Device | In v1 |
|---|---|---|
| [robot-x2.md](robot-x2.md) | Delta X 2 | **yes** |
| [robot-x3.md](robot-x3.md) | Delta X 3, firmware < 2.0.0 | **yes** |
| [conveyor-encoder-x.md](conveyor-encoder-x.md) | X Conveyor / X Encoder board (firmware 2.1.1) **and** the older Desktop Conveyor (firmware 1.1.3) | **yes** (2.1.1 first) |
| [slider-x.md](slider-x.md) | Slider X | **yes** |
| [robot-useful-commands.md](robot-useful-commands.md) | Text commands shared by the robots (`IsDelta`, `Position`, `Infor`, `Emergency:…`) | **yes** |
| [robot-xs-v5.md](robot-xs-v5.md) | Delta X S V5, D400 / D600 / D800 | **yes** (not tried on hardware; assumptions in `profiles/README.md`) |
| [robot-elbot.md](robot-elbot.md) | Elbot six-axis arm (ELBOT-V1); read from its firmware and control software, no site page | **yes** (stage 34; not tried on hardware) |
| [robot-x1.md](robot-x1.md), [robot-x2-plus.md](robot-x2-plus.md), [robot-x3-v2.md](robot-x3-v2.md), [robot-xs-v4.md](robot-xs-v4.md) | Other robots | later (profiles are data) |
| [conveyor-industrial.md](conveyor-industrial.md), [conveyor-short.md](conveyor-short.md) | Other conveyors | later |
| [macro-programming.md](macro-programming.md) | The PC software's macro language as documented on the site | background for GScript |

## Which source wins

1. **A recorded wire session from a real device** (`fixtures/transcripts/`, captured with
   PortLab Monitor) — when one exists.
2. **These files** (docs.deltaxrobot.com).
3. **The firmware review** kept with the legacy app
   (`Delta-X-Software/docs/robot-firmware-delta-x-3.md`, `docs/delta-x2-motion-timing.md`) —
   use it where the site is silent; it was written from firmware source.
4. `docs/product-brief.md` §6.1–6.2 — a summary of what the legacy app believed; superseded
   by the above where they differ.

Elbot has no page on the site: for it, the behaviour of its firmware and the documents of its
own control software (AlphaX), both read on 2026-12-11, stand in for 2 and 3
([robot-elbot.md](robot-elbot.md)).

Where sources disagree and no recording exists, **code the cautious reading and make the
choice a profile setting**, never a constant buried in code, and list it under "Open
conflicts" below so the project owner can settle it with a recording.

## Decisions taken for v1

| Topic | Decision |
|---|---|
| Line terminator | The app sends `\n` and accepts `\n` or `\r\n` (every source accepts that; the site only documents CR-LF for X3/XS terminals). |
| Completion text | Robots let the user change it (`FEEDBACK:<text>`), so the acknowledgement text is a **profile/device setting** (default `Ok`), compared case-insensitively and trimmed. |
| Error lines | A line starting with `Unknown:` or `Error:` fails the command in flight. |
| `Position` reply | Parse **both** shapes: `x,y,z[,w[,u[,v]]]` (X3) and lettered `X.. Y.. Z.. [W..] [U..]` (X1/X2/XS). |
| Identity | Send `Infor` (multi-line: maker, main board, firmware, `Model: …`) on robots; fall back to nothing. `ROBOTMODEL` / `FirmwareVersion` on robots are legacy-only and optional. Conveyors/encoders: `FirmwareVersion`, `MainboardVersion`. |
| Conveyor variants | Both the X Conveyor board (2.1.1) and the Desktop Conveyor (1.1.3) answer `IsXConveyor`; tell them apart by `FirmwareVersion`. Mode 3 means *input control* on 2.1.1 and *potentiometer* on 1.1.3. |
| Slider probe | Do **not** use `M323` to detect a slider: it releases the motor. The slider has no documented handshake; it is added by hand (pick "Slider X" for a port). |
| Dangerous commands | Lines that rewrite what a device stores or how it is reached (`M500`/`M501`/`M502`, X3 `M43`/`M44`/`M50`–`M56`/`M60`–`M62`, X Conveyor `M389`–`M396`/`M399`, X2 `SSID:`/`PSWD:`, `FEEDBACK:`) are marked `operator_only` in the profiles. They never appear in typed actions; raw sends of them work only from the operator's console and show in the log. AI clients and programs get `confirmRequired`. |
| Stop | `Emergency:Stop` does not clear the firmware queue and `Emergency:Resume` may run what is left. The app's Stop therefore also cancels its own queue and never sends Resume on its own. |
| After a stop (the stop latch) | A stopped robot stays stopped: X3 queues every G/M code without answering, X2 answers `Delta:Stop`. The app remembers this (`RobotState.stopped`, also set when the robot reports `Delta:Stop`/`Delta:Pause` or `DeltaState` answers `Stop`) and, while it is set, sends the robot **only questions and `Emergency:…`**; everything else is refused at once with the error `stopped` — no timeout, no fault, nothing left in the robot's queue. "Questions" means the text queries (`Position`, `DeltaState`, `Infor`…): G/M-code queries such as `M220 I0` or `M105` would wait in the X3 queue or get `Delta:Stop` on X2, so they are refused too. Only the operator's **Home** clears it. On Delta X 3, Home is `Emergency:Resume`, `G28`, `G90`, the motion setup, `Position`. On Delta X 2, Home is `G28`, `G90`, `Position`, with `Emergency:Resume` in front only while the app holds the robot stopped; its motion values go out with the first move after Home. |
| A program's own `G28` | After a raw homing line completes, the app asks `Position` (as the Home button does) so the next line is checked against a known position. It does **not** send `G90` for the program: the coordinate mode stays the program's business, as in the legacy app. |
| Connecting | Connecting **only asks questions** (`IsDelta`, `Infor`, `DeltaState`, on X2 also `Position`). It never sends `G90`, motion parameters or `Emergency:Resume`: a robot that was stopped before the app connected stays stopped until the operator homes it. Absolute mode is set by Home. The cautious motion parameters are set by Home on Delta X 3 and by the first move after Home on Delta X 2. |

## Open conflicts (need a recording from real hardware)

| # | Topic | Site says | Legacy app / firmware review says | v1 behaviour |
|---|---|---|---|---|
| 1 | `M501` / `M502` on X1, X2, X2 Plus | `M501` = load saved settings, `M502` = factory reset | X2 firmware review: swapped (`M501` = factory reset) | Not used by the app; console only |
| 2 | `G2` / `G3` direction | X1/X2/X2 Plus: G2 clockwise. X3 and XS V4: G2 counter-clockwise. XS V5: G2 clockwise | X2 firmware review: G2 sweeps +X→+Y | Passed through untouched; simulator follows the site per model |
| 3 | When `Ok` arrives for a move | Not stated (implied: on completion) | X3: on completion. X2: about 50 ms early unless `M504 E0` | Treat as "motion finished"; X2 simulator sends it early |
| 4 | Replies without a trailing `Ok` (`Position`, `G93`, `M7`…) | Examples show the data line only | Legacy lists them as no-`Ok` | Per-command completion rule in the profile data |
| 5 | Robot error prefix | X3: `Error:…`; XS: `Unknown:…`; X1/X2: nothing | `Unknown:` | Accept both |
| 6 | X3 Ethernet default | Example `192.168.1.100:8844`; no default stated | `192.168.0.100:8844` | Port 8844 prefilled, IP typed by the user |
| 7 | Slider X replies | No reply documented for any command | Legacy expects `Ok` after `M323` | Expect `Ok` with a timeout; simulator answers `Ok` |
| 8 | X2 identity — **answered 2026-12-03** | `Infor` shown only for X3 / XS | `ROBOTMODEL` | A real Delta X 2 stays silent on `Infor`. The app waits 400 ms for it, then asks the user to pick the model; it never guesses X2 from `YesDelta` alone (X3 says the same). The simulator's X2 is silent too (`?infor=reply` for one that answers) |
| 9 | Line length / queue depth on robots | Not stated | 80 characters, 50 commands | Keep lines ≤ 79 characters, one command in flight |
| 10 | Delta X 2 home pose (what `Position` says right after `G28`) — **answered 2026-12-03** | The `Position` example reads `X0 Y0 Z-232.51 W0` (home angle −38.5° with the reviewed geometry) | X2 firmware review: home angle −33.472°, which is Z−238.00 | The firmware review is right: a real X2 answered `0.00,0.00,-238.00` right after `G28` (and before it). The app's lower arm limit is the home angle −33.472° (the firmware refuses anything below it), and the simulator homes at Z−238.00 |
| 11 | Delta X 3 `DeltaState` after a stop | Not stated | Simulator answers `Stop`; the `delta-x3-official` firmware branch answers only `Free/Running/Wait/Executed/Done` (so a stop latched before the app connected would go unnoticed) and does not answer at all while the E-stop button holds it (connecting would then fail with a timeout) | Trust what `DeltaState` says; a connect whose query times out fails and can be retried. Needs a recording: `DeltaState` after `Emergency:Stop`, and with the E-stop button pressed |
| 12 | Delta X 2 `Emergency:…` commands — **observed 2026-12-03** | Not listed for this robot | X2 firmware review (current firmware): `Emergency:Stop/Pause/Resume/Reset` answered with `Delta:…`; they were added to the firmware in February 2024 | A real Delta X 2 with older firmware said nothing to `Emergency:Resume`, so Home (which starts with it) failed after 5 s. On Delta X 2, Home sends `Emergency:Resume` only while the app holds the robot stopped (after STOP, or when the robot reported a stop), waits 500 ms for it and goes on without an answer. The robot is then marked `stop_ignored` and the control panel shows a small "STOP limited" chip: the app's STOP cannot halt a move already running, because that firmware has no software stop. The app learns this only at the first Home after a STOP. STOP lines are written without waiting for an answer, so a robot that ignores `Emergency:Stop` faults nothing either. Simulator: `delta-x-2?emergency=ignore` |

A capture checklist for the project owner is in `docs/product-brief.md` §7.

### Observed on real hardware

The record of every contact is the [hardware checklist](../../hardware-checklist.md). This table
keeps the exact replies that settled a conflict above.

| Date | Device | Link | What it showed |
|---|---|---|---|
| 2026-12-03 | Delta X 2 | USB, `/dev/cu.usbserial-…` at 115200 | `IsDelta` → `YesDelta`; `Infor` → no reply (conflict 8); `DeltaState` → `Free`; `Position` → `0.00,0.00,-238.00` before homing — comma form, not the site's lettered form, and the firmware-review home pose (conflict 10). Connect only: no Home, no motion. The simulator's X2 now answers the same (`?position=lettered` for the site's form) |
| 2026-12-03 | Delta X 2 (same robot) | same | Home: `Emergency:Resume` got no answer in 5 s, so the app held the robot before `G28` was sent (it did not move). Its firmware predates the `Emergency:` commands (conflict 12) |
| 2026-12-03 | Delta X 2 (same robot) | same | Home with the fix for conflict 12: `Emergency:Resume` unanswered, `G28` → `Ok` after about 1.8 s, `G90` and `M203`/`M204`/`M205` → `Ok`, `Position` → `0.00,0.00,-238.00` (conflict 10). No other motion |
