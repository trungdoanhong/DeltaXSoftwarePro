# Delta X 2 — protocol reference

Rules for this file: every fact comes from the pages in section 1. "not stated" means the pages do not say it — nothing is filled in from other knowledge. `[...]` in a syntax line means optional, exactly as the page prints it. `>>>` on the source pages marks a line sent by the robot.

## 1. Source

| Page | Title | What it gave |
|---|---|---|
| https://docs.deltaxrobot.com/reference/gcodes/gc_x2/ | Delta X 2 — G-code reference (index: 27 commands) | Sections 6, 7 |
| https://docs.deltaxrobot.com/reference/specifications/sp_x2/ | Delta X 2 — Specifications | Section 2 (tables + 6 images; labels read from the images) |
| https://docs.deltaxrobot.com/reference/gcodes/useful_commands/ | Useful G-code commands | Text commands whose "Model" tag lists Delta X 2 (full detail: `robot-useful-commands.md`) |
| https://docs.deltaxrobot.com/tutorials/control_guides/control_delta_x2_by_arduino/ | Control Delta X 2 with Arduino | UART wiring and a real command sequence (full detail: `robot-useful-commands.md`) |

Read on 2026-12-02. All pages were read completely.

## 2. Identity & specs

| Item | Value | Source |
|---|---|---|
| Model variants / kits | Spec: axes "3/4". The Arduino tutorial names a "Delta X 2 Robot Kit". No other variants stated | spec, tutorial |
| Axes in G-code usage lines | X, Y, Z, W (W = "4-axis") | G-code page |
| U axis | Not in any usage line. Appears once in a G01 example (`U45`) and in the shared `Position` reply example (`... W50 U90`) | G-code page, useful commands |
| V axis | not stated | — |
| Working space (table) | D = 320 mm, H = 200 mm | spec |
| "Working Space" drawing labels (mm, positions as drawn; no captions) | 302 (top of robot down to the moving platform), 37 (platform down to the top edge of the workspace), 114 (straight-sided part of the workspace), 210 (platform down to the lowest point of the workspace), 320 (workspace width) | spec image |
| "Safe Working Area" drawing labels | Ø160, Ø425 (meaning of each circle not captioned) | spec image |
| Moving-base drawing labels | 3 × Ø3 holes, R19, R16, R1, R2, 20, 12, thickness 3 | spec image |
| Max payload | 700 g | spec |
| Max speed | 800 mm/s | spec |
| Max acceleration | 20000 mm/s² | spec |
| Pose repeatability | ±0.15 mm | spec |
| Position accuracy | ±0.15 mm | spec |
| Power supply | 12 VDC, at least 5 A | spec |
| Weight | 4 kg | spec |
| Controller board | Delta X 2 board, ARM Cortex-M3 | spec |
| Communication | USB, UART, Bluetooth, Wi-Fi | spec |
| Communication connectors (photo) | `USB` (type B), `UART` (4-pin header), `12VDC` (barrel jack) | spec image |
| Role of each port | USB-B: programming and debugging. UART: communication with other devices | spec |
| UART pins (tutorial diagram) | RX, TX, GND, VCC. The port sits beside the main USB port | Arduino tutorial |
| Inputs | 1 analog input (temperature sensor) | spec |
| Outputs | Stepper / Laser / Vacuum / Axis-4 / Gripper | spec |
| End-effector ports (text) | 1 Laser/Vacuum/Heating, 1 Gripper, Axis 4, 1 Stepper motor (3D printing), 1 Thermistor, 12 VDC supply, 1 Custom | spec |
| Port pin labels (photo) | CUSTOM: `DIR PWM` · Stepper Motor: `A1 A2 B1 B2` · T0: `A GND` · DC: `GND 12V` · Axis-4: `D 5V GND` · Gripper: `D 5V GND` · Laser/Vacuum/Heater: `12V D_GND DIR GND` | spec image |
| Electrical levels | 5 V on Axis-4 and Gripper connectors, 12 V on DC and Laser/Vacuum/Heater connectors (labels). UART logic level: not stated; the tutorial diagram ties robot VCC to the USB-TTL adapter's 5V pin and the Arduino Pro Mini VCC pin | spec image, tutorial image |
| End effectors selectable (`M360`) | 0 Vacuum (default), 1 Gripper, 2 Pen, 3 Laser, 4 Printer, 5 Custom | G-code page |
| Materials | Upper arm: aluminium plate; lower arm: carbon-fibre tube; base frame: aluminium profile; moving base and motor mount: aluminium; body cover: 3D-printed PLA | spec |
| Firmware version | not stated | — |

## 3. Transport & framing

| Item | Value | Source |
|---|---|---|
| Baud rate | 115200 | useful commands (IsDelta section) |
| Baud rate of the UART header specifically | not stated (the Arduino tutorial page does not show the serial set-up code) | — |
| Data bits / parity / stop bits / flow control | not stated for X2 (8-N-1, no flow control appears only in the Termite guide, which is written for Delta X 3 / X S) | — |
| Line terminator | not stated for X2 | — |
| Character set | Plain text commands; "ASCII" is not written anywhere | — |
| Case sensitivity | not stated. Pages always write G/M words in upper case and text commands in the exact mixed case shown | — |
| Command-number form | Both zero-padded and short forms are printed: `G00`/`G0`, `G01`, `G02`/`G2`, `G03`/`G3`, `G04`/`G4`, `G05`/`G5`, `G06`/`G6` | G-code page |
| Word format | Letter immediately followed by a number; negatives and decimals used (`Z-350`, `X90.6`, `P0.3`) | examples |
| Separator | One space between words in every example | examples |
| Comments | Examples carry `;` comments. Whether the firmware accepts or strips them on the wire is not stated | — |
| Line length limit | not stated | — |
| Commands that may be sent before waiting / buffer depth | not stated. The Arduino tutorial builds a list of G-code strings and sends it from a function whose body is not shown | — |
| Queueing | Linear moves are added to a queue and run after all earlier moves finish; arcs are added to "the planner"; `G04` pauses the command queue | G-code page |
| External UART as device link | `M331` assigns the external UART port to a conveyor or sliding rail so that device is driven through the robot. Whether the same header can then still carry host commands: not stated | G-code page |
| Wi-Fi | Joined with `SSID:<name>` / `PSWD:<password>`; robot reports `IP:<address>`. Port number and TCP/UDP: not stated. How to "switch to WiFi mode": not stated | useful commands |
| Bluetooth details | not stated | — |

## 4. Handshake & identification

All from the Useful commands page; each row's "Model" tag includes Delta X 2.

| Send | Reply (example from the page) | Notes |
|---|---|---|
| `IsDelta` | `YesDelta` | Port-detection command. |
| `IMEI` | `0004-0000-0000-0012` | Bare value, no prefix (X1 / X2 / X S form). |
| `Infor` | Format for X2 not shown. The page only shows X S and X3 samples (4 lines: vendor line starting `@`, `Main_board_version: …`, `Firmware_version: …`, `Model: …`) | X2's model string is not stated. |
| `Position` | `X30.4 Y90 Z-800 W50 U90` | Letter-prefixed, space-separated. Example is shared by X1 / X2 / X S. |
| `PositionOffset` | `X0.5 Y1.2 Z-2.2` | |
| `Angle` | `X2.46 Y2.46 Z2.46` | Degrees, three upper arms. |
| `HTs` | `111` | Three home sensors; which digit means triggered is not stated. |
| `DeltaState` | `Free` | X2 values: `Free`, `Running`, `Wait`, `Almostdone`, `Done`. No definitions given. |
| `G93` | `31, 43, -270` | See section 5. |

## 5. Completion & errors

| Item | Value |
|---|---|
| Success reply text for G/M commands | not stated on the X2 G-code page. The only acknowledgement shown for X2 anywhere is `Ok` after `SSID:` and `PSWD:` (useful commands, Wi-Fi example) |
| Configurable completion text | The useful commands page says the X2 form of the feedback-string command is `FEEDBACK:<custom_string>`. Default string, length limit, persistence and reply for X2: not stated |
| When the acknowledgement is sent (on receipt, on queueing, when motion ends) | not stated. `DeltaState` exposes `Running`, `Almostdone` and `Done` without saying how they relate to the acknowledgement |
| `G93` reply | Format line: `<xpos>,<ypos>,<zpos>`; example: `31, 43, -270` (with spaces). X, Y, Z only. Decimal places: not stated. Whether an acknowledgement follows: not stated |
| `M105` reply | `T:195` (example). Whether an acknowledgement follows: not stated |
| Other data replies | Text queries in section 4; `TempState` / `Temp` → `T:<value>` |
| Error strings | none stated for X2 |
| Behaviour on unknown / malformed command | not stated |
| `Emergency:<state>` replies on X2 | not stated (the `Delta:Stop` / `Delta:Pause` / `Delta:Reset` / `Delta:Resume` replies are documented only in the Termite guide for X3 / X S) |

## 6. Command reference

### 6.1 G-code page (every command, page order)

"Reply" is "not stated" unless the page shows one. "Persisted?" refers to EEPROM; the page only says `M500` saves "all configurable settings" without listing them.

| Command | Syntax | Parameters (unit, range, default) | Reply | Persisted? | Notes / restrictions |
|---|---|---|---|---|---|
| G00, G01 — linear move | `G00 [F<rate>] [X<pos>] [Y<pos>] [Z<pos>] [W<angle>]`<br>`G01 [F<rate>] [X<pos>] [Y<pos>] [Z<pos>] [W<angle>]` | F: mm/s, max rate of the move, sticky (later moves that omit F reuse it). X, Y, Z: mm. W: 4th-axis coordinate (see notes). Ranges and defaults: not stated | not stated | not stated | Queued; runs after all earlier moves. F is the only motion-tuning word in the usage line (no acceleration, jerk or start/end velocity words). No difference between G00 and G01 is described. W unit is printed as `(mm)` but the example comment treats it as degrees. |
| G02, G03 — arc / circle | `G2 [F<rate>] [I<offset>] [J<offset>] [X<pos>] [Y<pos>] [W<angle>]`<br>`G3 [F<rate>] [I<offset>] [J<offset>] [X<pos>] [Y<pos>] [W<angle>]` | F: mm/s, sticky. I: mm, offset from current X to arc centre. J: mm, offset from current Y to arc centre. X, Y: mm, end point. W: as above. Ranges: not stated | not stated | not stated | G2 = clockwise, G3 = counter-clockwise (viewing direction not stated). Starts at the current position. Text mentions an XYZ end point but the usage has no Z. No R form. |
| G04 — dwell | `G04 [P<time>]` | P: milliseconds. Behaviour without P: not stated | not stated | no | Pauses the command queue for the given time. |
| G05 — cubic spline | `G5 [F<rate>] I<pos> J<pos> P<pos> Q<pos> X<pos> Y<pos>` | F: mm/s, applies to all later moves. I, J: mm, offset from start X / Y to first control point. P, Q: mm, offset from end X / Y to second control point. X, Y: mm, destination | not stated | not stated | XY plane only. P and Q required. I and J required on the first G5 of a series; later ones give both or neither. Heading says Bézier, body says B-spline. |
| G06 — theta angle control | `G06 [X<angle>] [Y<angle>] [Z<angle>] [P<pos>]` | X, Y, Z: degrees = theta 1 / 2 / 3. P: mm, described only as distance travelled. The parameter table also lists F (mm/s) although the usage line has no F | not stated | not stated | Moves the arms by angle, no end-point coordinates. |
| G28 — homing | `G28` | none | not stated | no | Homes all axes toward their endstops until triggered. Resulting position: not stated. |
| G90 — absolute mode | `G90` | none | not stated | not stated | Page note: absolute is the default. |
| G91 — relative mode | `G91` | none | not stated | not stated | Coordinates become relative to the last position. |
| G93 — get current position | `G93` | none | `<xpos>,<ypos>,<zpos>` — example `31, 43, -270` | — | End-effector position, X Y Z only. |
| M03, M04 — output on | `M03 [S<value>]` | S depends on the tool: vacuum — no value; spindle speed 0–255; laser power 0–255; gripper angle 0–100; S omitted → gripper closes. Page note: bare `M03` equals `M03 S255` | not stated | not stated | Turns on vacuum pump / laser, closes gripper. No separate syntax or meaning is given for M04. |
| M05 — output off | `M05` | none | not stated | not stated | Vacuum off, laser off. Gripper: heading says open, description says close. |
| M84 — disable steppers | `M84` | none | not stated | no | How steppers are re-enabled: not stated. |
| M104 — set hotend temperature | `M104 [S<temp>]` | S: °C target. Range: not stated | not stated | not stated | Returns without waiting; firmware keeps regulating in the background. |
| M105 — report temperature | `M105` | none | `T:195` (example) | — | Report is sent "as soon as possible". |
| M109 — wait for hotend temperature | `M109 [S<temp>]` | S: °C target, optional | not stated | not stated | Optionally sets the target, then waits until it is reached before continuing. |
| M203 — set feedrate | `M203 S<value>` | S: mm/s. Heading says feedrate, parameter text says max feedrate. Range / default: not stated | not stated | not stated | The Arduino tutorial uses it to set the working feedrate before moves. **Firmware check (2026-12-03): the X2 firmware answers it and does nothing** (its handler, `SetMaxVelocity`, is empty). Only F on a move sets the speed; the app uses `G01 F<mm/s>`, as Delta X Software 2 does. |
| M204 — set acceleration | `M204 A<value>` | A: mm/s², end-effector acceleration. Range / default: not stated (spec max accel 20000 mm/s²) | not stated | not stated | |
| M205 — set begin/end velocity | `M205 S<value>` | S: segment begin/end velocity. Unit printed as `(mm/s2)`; example comment says mm/s. Range / default: not stated | not stated | not stated | One value for both begin and end. |
| M206 — set axis offset | `M206 [X<value>] [Y<value>] [Z<value>]` | X, Y, Z: mm, home offset per axis; any subset | not stated | not stated | |
| M331 — select linked device | `M331 R<value>` | R: 0 None (port disabled), 1 Conveyor, 2 Sliding rail. Default: not stated | not stated | not stated | Configures what is attached to the external UART port; the device is then controlled through the robot. The commands used to drive that device are not on this page. |
| M360 — select end effector | `M360 E<value>` | E: 0 Vacuum (default), 1 Gripper, 2 Pen, 3 Laser, 4 Printer, 5 Custom | not stated | not stated | |
| M361 — interpolated line length | `M361 P<len>` | P: mm, segment length for line interpolation. Default: not stated | not stated | not stated | |
| M362 — arc segment length | `M362 P<len>` | P: mm, segment length for arc interpolation. Default: not stated | not stated | not stated | |
| M402 — set Z max position | `M402 Z<pos>` | Z: mm, highest Z the end effector may reach. Default: not stated | not stated | not stated | After `M402 Z-245` the tool cannot go above Z = -245 mm. Behaviour of a move that asks for a higher Z: not stated. |
| M500 — save settings | `M500` | none | not stated | — | Saves all configurable settings to EEPROM. |
| M501 — restore settings | `M501` | none | not stated | — | Loads all saved settings from EEPROM. |
| M502 — reset settings | `M502` | none | not stated | — | Resets all configurable settings to factory defaults. Whether EEPROM is rewritten: not stated. |

Examples (only where they clarify syntax):

```gcode
G01 F200                 ; feedrate only, 200 mm/s
G01 X90.6 Y13.8          ; decimals allowed
G01 X0 Y0 Z-350          ; negative Z
G01 W90                  ; 4th axis to 90 degrees
G28
G01 Z-350
G01 X50
G02 X-50 Y0 I-50 J0      ; arc centre = current X - 50, current Y + 0
G03 X50 Y0 I50 J0        ; arc centre = current X + 50, current Y + 0
G4 P500                  ; dwell 500 ms
G5 I0 J3 P0 Q-3 X1 Y1
G6 X0 Y0 Z0              ; all three theta angles to 0 deg
G93                      ; -> 31, 43, -270
M03                      ; vacuum on
M104 S195
M105                     ; -> T:195
M109 S180
M203 S500
M204 A5000
M205 S40
M206 X20 Y-10 Z30
M331 R1                  ; conveyor on the external UART port
M360 E2                  ; pen
M361 P0.3
M362 P0.4
M402 Z-245
```

### 6.2 Text commands tagged for Delta X 2 (Useful commands page, page order)

| Command | Syntax | Parameters | Reply | Persisted? | Notes |
|---|---|---|---|---|---|
| Identify | `IsDelta` | none | `YesDelta` | — | Baud 115200. |
| Disconnect | `Disconnect` | none | not stated | — | Sent when a control session ends. Effect on X2: not stated. |
| Position | `Position` | none | `X30.4 Y90 Z-800 W50 U90` | — | Differs from the `G93` format. Which axes are printed on a 3-axis robot: not stated. |
| Position offset | `PositionOffset` | none | `X0.5 Y1.2 Z-2.2` | — | Exact definition for X2: not stated. |
| Theta angles | `Angle` | none | `X2.46 Y2.46 Z2.46` | — | Degrees. |
| Endstop states | `HTs` | none | `111` | — | |
| IMEI | `IMEI` | none | `0004-0000-0000-0012` | — | |
| Robot information | `Infor` | none | X2 format not shown | — | |
| Active status | `DeltaState` | none | one of `Free`, `Running`, `Wait`, `Almostdone`, `Done` | — | |
| Feedback string | `FEEDBACK:<custom_string>` | text after the colon | not stated for X2 | not stated for X2 | Customises the message sent after a command executes. |
| Emergency | `Emergency:<state>` | state: `Reset`, `Stop`, `Pause`, `Resume` | not stated for X2 | — | Reset / stop / pause / resume the robot. Detailed semantics on the page are written for X3 and X S only. |
| Temperature | `TempState` or `Temp` | none | `T:27.3` (`TempState`) / `T:28.2` (`Temp`) | — | The page's model tags in this section are ambiguous: one reading gives `TempState` to X2 and `Temp` to X1, the other the reverse. Verify on hardware. |
| Wi-Fi set-up | `SSID:<wifi_name>` then `PSWD:<wifi_password>` | text after the colon | `Ok` after each; then `IP:192.168.233.1` | not stated | Robot must be in Wi-Fi mode (how: not stated). The example SSID contains a space. |
| Query IP | `IP` | none | `IP:192.168.233.1` | — | |

### 6.3 Command sequence used by the Arduino tutorial (over the UART header)

```gcode
G28
M203 S<feedrate>
M204 A<accel>
M205 S<begin_vel>
M360 E0
G01 X0 Y0 Z<z_safe>
M03
G01 X<start_radius> Y0 Z<z_exe>
G02 X<x> Y0 I<i> J0      ; repeated, alternating sign, growing radius (spiral of half-turn arcs)
M05
G01 X0 Y0 Z<z_safe>
```

The numeric values, the line ending and any wait-for-reply logic are not shown on the tutorial page.

## 7. Modal state & defaults

| Item | Value |
|---|---|
| Length unit | mm (no unit-switch command on the page) |
| Feedrate unit | mm/s |
| Acceleration unit | mm/s² |
| Angle unit | degrees (`G06`, W in examples) |
| Temperature unit | °C |
| Positioning mode default | Absolute (`G90`) |
| Feedrate | Sticky: set once with F, reused by later moves. Default value: not stated. `M203 S` sets neither (it is ignored, see 6.1). Firmware default 600 mm/s, upper limit 900 mm/s (`config.h`) |
| Acceleration | Set by `M204 A`; no acceleration word on the move line. Default: not stated |
| Begin/end velocity | Set by `M205 S`. Default: not stated |
| Default segment lengths, offsets, Z max, linked device | not stated |
| Default end effector | `M360 E0` (Vacuum) |
| `M03` without S | Same as `M03 S255` |
| `M500` | Writes all configurable settings to EEPROM (list of settings not given) |
| `M501` | Loads the saved settings from EEPROM |
| `M502` | Returns all configurable settings to factory defaults |
| What survives a power cycle | Only what `M500` saved, by implication; the page does not list which settings count as configurable, nor whether G90/G91, F or `M360` are included |

## 8. Unsolicited messages

| Message | When | Source |
|---|---|---|
| `IP:<address>` | Described as returned after a successful Wi-Fi join following `SSID:` / `PSWD:`. The page's syntax block also lists an `IP` query as a third line, so it is unclear whether this line is pushed or only sent in answer to `IP` | useful commands |
| Boot banner, periodic reports, temperature auto-report | not stated | — |

## 9. Differences from the other models read

Delta X 2 compared with Delta X 1.

| Topic | Delta X 2 | Delta X 1 |
|---|---|---|
| G-code index size | 27 | 22 |
| `G93` (get position) | present | absent |
| `M105` (report temperature) | present | absent |
| `M205` (begin/end velocity) | present | absent |
| `M206` | `M206 [X] [Y] [Z]` | `M206 Z<value>` only |
| `M331` (linked device on external UART) | present | absent |
| `M402` (Z max position) | present | absent |
| `M203` heading | "Set Feedrate" (parameter still described as max feedrate) | "Set Max Feedrate" |
| `DeltaState`, `Emergency:<state>`, `FEEDBACK:` (useful commands tags) | listed for X2 | not listed for X1 |
| Controller | Delta X 2 board, ARM Cortex-M3 | Arduino Mega 2560 + RAMPS 1.4 |
| Working space | D 320 mm, H 200 mm | D 340 mm, H 200 mm |
| Max payload / speed | 700 g / 800 mm/s | 500 g / 700 mm/s |
| Max acceleration | 20000 mm/s² | not stated |
| Pose repeatability | ±0.15 mm | ±0.1 mm |
| Same syntax and description on both pages | G00–G06, G28, G90, G91, M03/M04, M05, M84, M104, M109, M204, M360, M361, M362, M500, M501, M502 | same |

## 10. Not stated / unclear

Missing information a simulator author needs:

- Reply text for every G/M command, and when it is sent relative to motion (before, during or after the move).
- Whether `G93`, `M105` and the text queries are followed by an acknowledgement line.
- Any error string, and the behaviour for unknown commands, missing parameters or targets outside the workspace / above `M402`.
- Line terminator, serial frame format (data bits / parity / stop bits), case sensitivity, maximum line length, receive-buffer depth, whether several commands may be sent ahead.
- Whether `;` comments, leading/trailing spaces or lowercase letters are accepted.
- Coordinate origin, home position after `G28`, Z range, XY limits enforced by firmware. Examples use Z from -245 to -400; the `Position` example shows `Z-800` (shared with other models).
- Numeric format of replies (decimal places); whether `Position` prints W/U on a 3-axis robot.
- Default and valid ranges for feedrate, acceleration, begin/end velocity, `M361`/`M362`, `M206`, `M402`, `M331`.
- Which settings `M500` stores.
- Behaviour of `G04` without P; `G02`/`G03` with missing I/J or with no X/Y; `G91` effect on I/J/P/Q; arc direction reference (which side the circle is viewed from).
- How M04 differs from M03.
- Meaning of each `DeltaState` value and the transitions between them.
- X2 details of `FEEDBACK:` (default text, limits, persistence, reply) and of `Emergency:` (replies, whether the queue is cleared, what `Resume` does).
- `Infor` output and model string for X2.
- Commands for the device selected by `M331` (conveyor, sliding rail) and how its replies are relayed.
- UART header: baud, logic level, whether it mirrors USB. Wi-Fi/Bluetooth: port and protocol.
- Temperature query name for X2 (`TempState` vs `Temp`).

Inconsistencies on the source pages:

- W parameter unit is printed as `(mm)` in the G00/G01 and G02/G03 tables, but the example comment rotates the 4th axis to 90 degrees.
- G00/G01 example `G01 X100 Y50 Z-400 W90 U45 F200` uses U, which is not in the X2 usage line (spec says 3/4 axes).
- G02/G03 description speaks of an XYZ end point; the usage line has only X and Y.
- G05 is titled Bézier but described as a B-spline; the usage line prints I and J as mandatory while the text makes them optional after the first G5.
- G06 parameter table lists F, which the usage line omits; P is described only as distance travelled.
- G93 format line has no spaces (`<xpos>,<ypos>,<zpos>`); the example reply has a space after each comma (`31, 43, -270`).
- M03/M04 share one heading but only `M03` syntax is given. The S description says the vacuum takes no value while the note says bare `M03` equals `M03 S255`.
- M05 heading says gripper open; its description says it closes the gripper.
- M105 example comment reads `;set hotend at 95 degC` although the command only reports, and the reply shown is `T:195`.
- M203 is titled "Set Feedrate" but its parameter and example comment call it max feedrate.
- M205 unit is printed as `(mm/s2)` while the example comment gives 40 mm/s.
- Spec table: workspace H = 200 mm, but the drawing's vertical labels are 37 / 114 / 210. Controller cell has an unclosed bracket.
- Useful commands page, temperature section: three model tags (X2, X1, X2) surround two code blocks, so the model for `TempState` and `Temp` cannot be decided from the page.
- Useful commands page: the feedback-string section is tagged X3 / X S, with X2 mentioned only in a trailing note; no X2 example.

Points where the pages disagree with notes from the legacy app (verify on real hardware before coding either way):

- `M501` / `M502`: the page gives `M501` = load from EEPROM and `M502` = factory reset. Legacy notes say the reverse on X2.
- `G2` direction: the page says G2 is clockwise and G3 counter-clockwise. Legacy notes say G2 sweeps counter-clockwise (+X toward +Y).
- `Position` reply: the page shows letter-prefixed words (`X30.4 Y90 Z-800 W50 U90`). Legacy notes expect comma-separated numbers; on the pages that form belongs to `G93` and to Delta X 3.
- `M7`: not on the X2 page at all (it exists on the X2 Plus page as `M07`).
