# Delta X 1 — protocol reference

Rules for this file: every fact comes from the pages in section 1. "not stated" means the pages do not say it — nothing is filled in from other knowledge. `[...]` in a syntax line means optional, exactly as the page prints it. `>>>` on the source pages marks a line sent by the robot.

## 1. Source

| Page | Title | What it gave |
|---|---|---|
| https://docs.deltaxrobot.com/reference/gcodes/gc_x1/ | Delta X 1 — G-code reference (index: 22 commands) | Sections 6, 7 |
| https://docs.deltaxrobot.com/reference/specifications/sp_x1/ | Delta X 1 — Specifications | Section 2 (tables + 3 drawings, dimension labels read from the images) |
| https://docs.deltaxrobot.com/reference/gcodes/useful_commands/ | Useful G-code commands | Text commands whose "Model" tag lists Delta X 1 (full detail: `robot-useful-commands.md`) |

Read on 2026-12-02. All three pages were read completely.

## 2. Identity & specs

| Item | Value | Source |
|---|---|---|
| Model variants / kits | not stated (spec only says axes "3/4") | spec |
| Axes in G-code usage lines | X, Y, Z, W (W = "4-axis") | G-code page |
| U axis | Not in any usage line. Appears once in a G01 example (`U45`) and in the shared `Position` reply example (`... W50 U90`) | G-code page, useful commands |
| V axis | not stated | — |
| Working space (table) | D = 340 mm, H = 200 mm | spec |
| "Reach" drawing labels (mm, positions as drawn; the image has no captions) | 306 (top of robot down to the moving platform), 33 (platform down to the top edge of the workspace), 150 (straight-sided part of the workspace), 52 (curved bottom part), 340 (workspace width) | spec image |
| "Safe Working Area" drawing labels | Ø192, Ø427 (meaning of each circle not captioned) | spec image |
| Max payload | 500 g | spec |
| Max speed | 700 mm/s | spec |
| Max acceleration | not stated | — |
| Pose repeatability | ±0.1 mm | spec |
| Position accuracy | ±0.15 mm | spec |
| Power supply | 12 VDC, 5 A | spec |
| Weight | 4 kg | spec |
| Controller board | Arduino Mega 2560 + RAMPS 1.4 | spec |
| Communication | USB, UART, Bluetooth, Wi-Fi | spec |
| Inputs | 1 analog input (temperature sensor) | spec |
| Outputs | Stepper / Laser / Vacuum / Axis-4 / Gripper | spec |
| End effectors selectable (`M360`) | 0 Vacuum (default), 1 Gripper, 2 Pen, 3 Laser, 4 Printer, 5 Custom | G-code page |
| Materials | Upper arm, moving base, body cover: 3D-printed PLA; lower arm: carbon-fibre tube; base frame: aluminium profile | spec |
| Electrical levels of comm ports / connector pinout | not stated | — |
| Firmware version | not stated | — |

## 3. Transport & framing

| Item | Value | Source |
|---|---|---|
| Baud rate | 115200 | useful commands (IsDelta section) |
| Data bits / parity / stop bits / flow control | not stated for X1 (8-N-1, no flow control appears only in the Termite guide, which is written for Delta X 3 / X S) | — |
| Line terminator | not stated for X1 | — |
| Character set | Plain text commands; "ASCII" is not written anywhere | — |
| Case sensitivity | not stated. Pages always write G/M words in upper case and text commands in the exact mixed case shown (`IsDelta`, `HTs`, `IMEI`, `Infor`, …) | — |
| Command-number form | Both zero-padded and short forms are printed: `G00`/`G0`, `G01`, `G02`/`G2`, `G03`/`G3`, `G04`/`G4`, `G05`/`G5`, `G06`/`G6` | G-code page |
| Word format | Letter immediately followed by a number; negatives and decimals used (`Z-350`, `X90.6`, `P0.3`) | examples |
| Separator | One space between words in every example | examples |
| Comments | Examples carry `;` comments. Whether the firmware accepts or strips them on the wire is not stated | — |
| Line length limit | not stated | — |
| Commands that may be sent before waiting / buffer depth | not stated | — |
| Queueing | Linear moves are added to a queue and run after all earlier moves finish; arcs are added to "the planner"; `G04` pauses the command queue | G-code page |
| Wi-Fi | Joined with `SSID:<name>` / `PSWD:<password>`; robot reports `IP:<address>`. Port number and TCP/UDP: not stated. How to "switch to WiFi mode": not stated | useful commands |
| Bluetooth / UART details | not stated | — |

## 4. Handshake & identification

All from the Useful commands page; each row's "Model" tag includes Delta X 1.

| Send | Reply (example from the page) | Notes |
|---|---|---|
| `IsDelta` | `YesDelta` | Port-detection command. |
| `IMEI` | `0004-0000-0000-0012` | Bare value, no prefix (X1 / X2 / X S form). |
| `Infor` | Format for X1 not shown. The page only shows X S and X3 samples (4 lines: vendor line starting `@`, `Main_board_version: …`, `Firmware_version: …`, `Model: …`) | X1's model string is not stated. |
| `Position` | `X30.4 Y90 Z-800 W50 U90` | Letter-prefixed, space-separated. Example is shared by X1 / X2 / X S. |
| `PositionOffset` | `X0.5 Y1.2 Z-2.2` | |
| `Angle` | `X2.46 Y2.46 Z2.46` | Degrees, three upper arms. |
| `HTs` | `111` | Three home sensors; which digit means triggered is not stated. |

## 5. Completion & errors

| Item | Value |
|---|---|
| Success reply text for G/M commands | not stated on the X1 G-code page. The only acknowledgement shown for X1 anywhere is `Ok` after `SSID:` and `PSWD:` (useful commands, Wi-Fi example) |
| When the acknowledgement is sent (on receipt, on queueing, when motion ends) | not stated |
| Commands that answer with data | Text queries in section 4; `Temp` / `TempState` → `T:<value>` (see section 6.2). No G/M command on the X1 page shows a data reply |
| Error strings | none stated for X1 |
| Behaviour on unknown / malformed command | not stated |

## 6. Command reference

### 6.1 G-code page (every command, page order)

"Reply" is "not stated" for every row: the page gives no reply for any command. "Persisted?" refers to EEPROM; the page only says `M500` saves "all configurable settings" without listing them.

| Command | Syntax | Parameters (unit, range, default) | Reply | Persisted? | Notes / restrictions |
|---|---|---|---|---|---|
| G00, G01 — linear move | `G00 [F<rate>] [X<pos>] [Y<pos>] [Z<pos>] [W<angle>]`<br>`G01 [F<rate>] [X<pos>] [Y<pos>] [Z<pos>] [W<angle>]` | F: mm/s, max rate of the move, sticky (later moves that omit F reuse it). X, Y, Z: mm. W: 4th-axis coordinate (see notes). Ranges and defaults: not stated | not stated | not stated | Queued; runs after all earlier moves. No difference between G00 and G01 is described. W unit is printed as `(mm)` but the example comment treats it as degrees. |
| G02, G03 — arc / circle | `G2 [F<rate>] [I<offset>] [J<offset>] [X<pos>] [Y<pos>] [W<angle>]`<br>`G3 [F<rate>] [I<offset>] [J<offset>] [X<pos>] [Y<pos>] [W<angle>]` | F: mm/s, sticky. I: mm, offset from current X to arc centre. J: mm, offset from current Y to arc centre. X, Y: mm, end point. W: as above. Ranges: not stated | not stated | not stated | G2 = clockwise, G3 = counter-clockwise (viewing direction not stated). Starts at the current position. Text mentions an XYZ end point but the usage has no Z. No R form. |
| G04 — dwell | `G04 [P<time>]` | P: milliseconds. Behaviour without P: not stated | not stated | no | Pauses the command queue for the given time. |
| G05 — cubic spline | `G5 [F<rate>] I<pos> J<pos> P<pos> Q<pos> X<pos> Y<pos>` | F: mm/s, applies to all later moves. I, J: mm, offset from start X / Y to first control point. P, Q: mm, offset from end X / Y to second control point. X, Y: mm, destination | not stated | not stated | XY plane only. P and Q required. I and J required on the first G5 of a series; later ones give both or neither. Heading says Bézier, body says B-spline. |
| G06 — theta angle control | `G06 [X<angle>] [Y<angle>] [Z<angle>] [P<pos>]` | X, Y, Z: degrees = theta 1 / 2 / 3. P: mm, described only as distance travelled. The parameter table also lists F (mm/s) although the usage line has no F | not stated | not stated | Moves the arms by angle, no end-point coordinates. |
| G28 — homing | `G28` | none | not stated | no | Homes all axes toward their endstops until triggered. Resulting position: not stated. |
| G90 — absolute mode | `G90` | none | not stated | not stated | Page note: absolute is the default. |
| G91 — relative mode | `G91` | none | not stated | not stated | Coordinates become relative to the last position. |
| M03, M04 — output on | `M03 [S<value>]` | S depends on the tool: vacuum — no value; spindle speed 0–255; laser power 0–255; gripper angle 0–100; S omitted → gripper closes. Page note: bare `M03` equals `M03 S255` | not stated | not stated | Turns on vacuum pump / laser, closes gripper. No separate syntax or meaning is given for M04. |
| M05 — output off | `M05` | none | not stated | not stated | Vacuum off, laser off. Gripper: heading says open, description says close. |
| M84 — disable steppers | `M84` | none | not stated | no | How steppers are re-enabled: not stated. |
| M104 — set hotend temperature | `M104 [S<temp>]` | S: °C target. Range: not stated | not stated | not stated | Returns without waiting; firmware keeps regulating in the background. |
| M109 — wait for hotend temperature | `M109 [S<temp>]` | S: °C target, optional | not stated | not stated | Optionally sets the target, then waits until it is reached before continuing. |
| M203 — set max feedrate | `M203 S<value>` | S: mm/s. Range / default: not stated | not stated | not stated | |
| M204 — set acceleration | `M204 A<value>` | A: mm/s², end-effector acceleration. Range / default: not stated | not stated | not stated | |
| M206 — set Z offset | `M206 Z<value>` | Z: mm, Z home offset | not stated | not stated | Z only on this model. |
| M360 — select end effector | `M360 E<value>` | E: 0 Vacuum (default), 1 Gripper, 2 Pen, 3 Laser, 4 Printer, 5 Custom | not stated | not stated | |
| M361 — interpolated line length | `M361 P<len>` | P: mm, segment length for line interpolation. Default: not stated | not stated | not stated | |
| M362 — arc segment length | `M362 P<len>` | P: mm, segment length for arc interpolation. Default: not stated | not stated | not stated | |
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
M03                      ; vacuum on
M104 S295
M109 S180
M203 S500
M204 A5000
M206 Z30
M360 E2                  ; pen
M361 P0.3
M362 P0.4
```

### 6.2 Text commands tagged for Delta X 1 (Useful commands page, page order)

| Command | Syntax | Parameters | Reply | Persisted? | Notes |
|---|---|---|---|---|---|
| Identify | `IsDelta` | none | `YesDelta` | — | Baud 115200. |
| Disconnect | `Disconnect` | none | not stated | — | Sent when a control session ends. Effect on X1: not stated. |
| Position | `Position` | none | `X30.4 Y90 Z-800 W50 U90` | — | Which axes are present for a 3-axis robot: not stated. |
| Position offset | `PositionOffset` | none | `X0.5 Y1.2 Z-2.2` | — | Meaning "related to the working offset"; exact definition for X1: not stated. |
| Theta angles | `Angle` | none | `X2.46 Y2.46 Z2.46` | — | Degrees. |
| Endstop states | `HTs` | none | `111` | — | |
| IMEI | `IMEI` | none | `0004-0000-0000-0012` | — | |
| Robot information | `Infor` | none | X1 format not shown | — | |
| Temperature | `Temp` or `TempState` | none | `T:28.2` (`Temp`) / `T:27.3` (`TempState`) | — | The page's model tags in this section are ambiguous: one reading gives `Temp` to X1 and `TempState` to X2, the other the reverse. Verify on hardware. |
| Wi-Fi set-up | `SSID:<wifi_name>` then `PSWD:<wifi_password>` | text after the colon | `Ok` after each; then `IP:192.168.233.1` | not stated | Robot must be in Wi-Fi mode (how: not stated). The example SSID contains a space. |
| Query IP | `IP` | none | `IP:192.168.233.1` | — | |

Not tagged for X1 on that page: `DeltaState`, feedback-string command, `Emergency:<state>`.

## 7. Modal state & defaults

| Item | Value |
|---|---|
| Length unit | mm (no unit-switch command on the page) |
| Feedrate unit | mm/s |
| Acceleration unit | mm/s² |
| Angle unit | degrees (`G06`, W in examples) |
| Temperature unit | °C |
| Positioning mode default | Absolute (`G90`) |
| Feedrate | Sticky: set once with F, reused by later moves. Default value: not stated |
| Default acceleration, max feedrate, segment lengths, Z offset | not stated |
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

Delta X 1 compared with Delta X 2 (G-code pages and spec pages only).

| Topic | Delta X 1 | Delta X 2 |
|---|---|---|
| G-code index size | 22 | 27 |
| `G93` (get position) | absent | present |
| `M105` (report temperature) | absent | present |
| `M205` (begin/end velocity) | absent | present |
| `M206` | `M206 Z<value>` only | `M206 [X] [Y] [Z]` |
| `M331` (linked device on external UART) | absent | present |
| `M402` (Z max position) | absent | present |
| `M203` heading | "Set Max Feedrate" | "Set Feedrate" (parameter still described as max feedrate) |
| Controller | Arduino Mega 2560 + RAMPS 1.4 | Delta X 2 board, ARM Cortex-M3 |
| Working space | D 340 mm, H 200 mm | D 320 mm, H 200 mm |
| Max payload / speed | 500 g / 700 mm/s | 700 g / 800 mm/s |
| Max acceleration | not stated | 20000 mm/s² |
| Pose repeatability | ±0.1 mm | ±0.15 mm |
| `DeltaState`, `Emergency:<state>` (useful commands tags) | not tagged | tagged |

## 10. Not stated / unclear

Missing information a simulator author needs:

- Reply text for every G/M command, and when it is sent relative to motion.
- Any error string, and the behaviour for unknown commands, missing parameters or out-of-range targets.
- Line terminator, serial frame format (data bits / parity / stop bits), case sensitivity, maximum line length, receive-buffer depth, whether several commands may be sent ahead.
- Whether `;` comments, leading/trailing spaces or lowercase letters are accepted.
- Coordinate origin, home position after `G28`, Z range, XY limits enforced by firmware. Examples use Z from -300 to -400 while the `Position` example shows `Z-800` (that example is shared with other models).
- Numeric format of replies (decimal places), and which axes `Position` prints on a 3-axis robot.
- Default feedrate, acceleration, `M361`/`M362` values, `M206` value, and their valid ranges.
- Which settings `M500` stores.
- Behaviour of `G04` without P; `G02`/`G03` with missing I/J or with no X/Y; `G91` effect on I/J/P/Q.
- How M04 differs from M03.
- `Infor` output and model string for X1.
- Wi-Fi/Bluetooth transport details (port, protocol), and the meaning of `HTs` digits.
- Temperature query name for X1 (`Temp` vs `TempState`).

Inconsistencies on the source pages:

- W parameter unit is printed as `(mm)` in the G00/G01 and G02/G03 tables, but the example comment rotates the 4th axis to 90 degrees.
- G00/G01 example `G01 X100 Y50 Z-400 W90 U45 F200` uses U, which is not in the X1 usage line (spec says 3/4 axes).
- G02/G03 description speaks of an XYZ end point; the usage line has only X and Y.
- G05 is titled Bézier but described as a B-spline; the usage line prints I and J as mandatory while the text makes them optional after the first G5.
- G06 parameter table lists F, which the usage line omits; P is described only as distance travelled.
- M03/M04 share one heading but only `M03` syntax is given. The S description says the vacuum takes no value while the note says bare `M03` equals `M03 S255`.
- M05 heading says gripper open; its description says it closes the gripper.
- M204 example comment reads `;Set max feedrate` (copied from M203).
- Useful commands page, temperature section: three model tags (X2, X1, X2) surround two code blocks, so the model for `Temp` and `TempState` cannot be decided from the page.
- Spec "Output" cell ends with an unmatched `)`.
