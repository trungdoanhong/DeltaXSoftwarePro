# Delta X 3 (firmware < 2.0.0) — protocol reference

Scope: Delta X 3 running firmware **< 2.0.0**. Firmware > 2.0.0 is covered by `robot-x3-v2.md` (its reference is not published yet).

Conventions used in this file:

- Only facts found on the source pages are written down. **"not stated"** means the pages read do not say; it does not mean "no".
- Source tags: **[G]** G-code page, **[C]** control guide, **[T]** Termite guide, **[U]** Useful Commands page.
- `<x>` = a value, `[ ]` = optional word. Reply text in `code` is the exact text shown on the page.

## 1. Source

Read on **2026-12-02**.

| Tag | URL | Page title | Note |
|---|---|---|---|
| [G] | https://docs.deltaxrobot.com/reference/gcodes/gc_x3/ | Delta X 3 — G-code reference · Firmware < 2.0.0 | Read completely (41 command sections). |
| [C] | https://docs.deltaxrobot.com/tutorials/control_guides/control_delta_x3/ | Delta X 3 — Control guide | Short stub; it only links to [T] and to the two firmware references. |
| [T] | https://docs.deltaxrobot.com/tutorials/control_guides/termite/ | Control Delta X 3 and Delta X S with Termite | Linked from [C]; holds the actual connection steps. Read completely. |
| [U] | https://docs.deltaxrobot.com/reference/gcodes/useful_commands/ | Useful G-code commands | Linked from [T]; holds the text commands (`IsDelta`, `Infor`, `Position`, …). Read completely. |

There is **no Delta X 3 specifications page** in the site navigation (checked the nav links on 2026-12-02; only X1, X2, X2 Plus, XS V4, XS V5 have one).

## 2. Identity & specs

| Item | Value | Source |
|---|---|---|
| Model string | `DELTA_X_3` (last line of the `Infor` reply) | [U] |
| Vendor line | `@Delta X Robotics` (first line of the `Infor` reply) | [U] |
| Firmware version in example | `1.08` | [U] |
| Main board version in example | `V1.02` | [U] |
| Variants | none stated | — |
| Controller / MCU | not stated | — |
| Workspace / envelope | not stated. Only data points: all three joint angles 0° → about X0 Y0 Z-360.46; all three 10° → about X0 Y0 Z-382.37 (base coordinates, "standard X3 geometry"). Examples work at Z-360; the `M207` example uses Z-420. | [G] |
| Payload, max speed, max acceleration, repeatability, weight, power | not stated | — |
| End effectors | Vacuum (default), gripper, pen — selected with `M360` | [G] |

Axes:

| Axis | Exists | Unit | Range | Source |
|---|---|---|---|---|
| X, Y, Z | yes | mm | not stated (lower Z limit is user-set with `M207`) | [G] |
| W | yes (servo, pulse-width driven) | degrees | limits set by `M60`: 0 ≤ Q < P ≤ 360 | [G] |
| U | yes (servo, pulse-width driven) | degrees | limits set by `M61`: 0 ≤ Q < P ≤ 360 | [G] |
| V | not mentioned | — | — | — |
| Theta 1/2/3 (joint angles, `G6`) | yes | degrees | not stated | [G] |

I/O (derived from the parameter ranges of the commands; there is no spec table):

| Kind | Indices | Value range | Source |
|---|---|---|---|
| Digital outputs | D0–D3 (external) | on/off | [G] |
| End-effector output | D4 (acts on the end effector selected by `M360`) | on/off | [G] |
| PWM outputs | P0, P1 | 0–255 (`M03`) or 0–65535 (`M04`) | [G] |
| Digital inputs | I0–I3 | 0 or 1 | [G] |
| Analog inputs | A0, A1 | 0–1023 | [G] |
| Home sensors | 3 (read with `HTs`) | 3 digits, e.g. `111` | [U] |

Communication ports:

| Port | Details | Source |
|---|---|---|
| USB serial | 115200 baud. A screenshot in the guide shows a "USB-SERIAL CH340" device, but the guide covers both X3 and XS and does not say which robot the screenshot is from. | [T] |
| UART2 / Serial2 | Enabled and configured with `M43`; 1200–3000000 baud | [G] |
| UART3 / Serial3 | Enabled and configured with `M44`; 1200–3000000 baud | [G] |
| Ethernet (RJ45) | TCP server. Enabled with `M50 A1`. Example configuration used on the page: IP 192.168.1.100, DNS and gateway 192.168.1.1, mask 255.255.255.0, TCP port 8844. **Factory defaults are not stated.** | [G] |
| Electrical levels (I/O voltage, UART level) | not stated | — |

## 3. Transport & framing

| Item | Value | Source |
|---|---|---|
| USB serial format | 115200 baud, 8 data bits, 1 stop bit, no parity, no flow control | [T] |
| Terminator sent by the host | CR-LF (terminal set to "Append CR-LF"). Whether LF alone or CR alone is accepted: not stated. | [T] |
| Terminator on replies | not stated | — |
| Character set | not stated (the feedback string is limited to printable ASCII) | [U] |
| Case | G/M words are shown in upper case. Text commands are mixed case and must be written "exactly as shown". Whether the parser is case-insensitive: not stated. | [T] |
| Separators | One space between words in every example; a letter is followed directly by its value. No space after the colon in `Emergency:…` and `FEEDBACK:…`. | [G][T][U] |
| Leading zeros | The page uses `G0`/`G00`, `G1`/`G01`, `G2`/`G02`, `G3`/`G03`, `G4`/`G04` interchangeably. M-codes are written `M03 M04 M05 M07 M08` but `M9`. Whether `M3`, `M5`, `M7`, `M8`, `M09` are accepted: not stated. | [G] |
| Comments | Examples show `;comment` after a command. Whether the firmware strips comments: not stated. | [G] |
| Maximum line length | not stated | — |
| Several items on one line | `M07` accepts several input words (`M07 I0 I3`). `M03` must not mix D and P on one line. Otherwise not stated. | [G] |
| How many commands before waiting | Guide: send one line, wait for `Ok`, then send the next. | [T] |
| Queueing | `G0`/`G1` add a move to a queue that runs after earlier moves. The guide acknowledges that several moves can be sent ahead and that pending commands may still run after `Emergency:Resume`. Queue depth: not stated. | [G][T] |
| TCP | Server port set with `M51` (1–65535); the server restarts with the new port. Number of simultaneous clients, banner, keep-alive: not stated. | [G] |
| Which port a reply is sent to | not stated | — |
| Safe way to change port settings | Send `M43`/`M44` over USB so that disabling a UART does not cut the control link. | [G] |

## 4. Handshake & identification

| Command | Exact reply | Notes | Source |
|---|---|---|---|
| `IsDelta` | `YesDelta` | Detection. With local echo on, the echoed command alone is not a reply. | [T][U] |
| `Infor` | 4 lines: `@Delta X Robotics` / `Main_board_version: V1.02` / `Firmware_version: 1.08` / `Model: DELTA_X_3` | Values are examples. Used to pick the firmware reference. | [U][C] |
| `IMEI` | `IMEI:0002-0000-0001` | X3 includes the `IMEI:` prefix. | [U] |
| `Position` | `31.00,43.00,-291.00` (X,Y,Z in mm, two decimals) | Base frame, ignores the `M206` origin. No W/U. Same value as `G93`. Needs `G28` first. | [U] |
| `PositionOffset` | `0.00,0.00,0.00` (X,Y,Z in mm, two decimals) | Position relative to the `M206` working origin; equals `Position` when no origin is set. Needs `G28` first. | [U] |
| `Angle` | `2.46,2.46,2.46` (Theta1,Theta2,Theta3 in degrees, two decimals) | Needs `G28` first. | [U] |
| `HTs` | `111` | States of the three home sensors. Meaning of 0/1: not stated. | [U] |
| `DeltaState` | one word: `Free`, `Running`, `Wait`, `Executed`, `Done`, `Stop` or `SendConfirm` | Meaning of each state: not stated. | [U] |
| `ROBOTMODEL`, `FirmwareVersion` | not on any page read | — | — |

## 5. Completion & errors

| Topic | What the pages say | Source |
|---|---|---|
| Success reply | `Ok` (capital O, lower-case k). It is the "configured completion reply, normally Ok" — the text can be changed with `FEEDBACK:<string>`. | [G][T][U] |
| When `Ok` is sent for `G28` | After homing finishes. | [T] |
| When `Ok` is sent for moves | Not stated outright. The guide says to send `Emergency:Stop` without waiting "for the current movement's Ok reply", which implies `Ok` arrives when the move completes. | [T] |
| `Ok` shown explicitly for | `M50`, `M51`, `M52`, `M53`, `M54`, `M55`, `M56`, `M500`; `G90` and `G01` in the guide. | [G][T] |
| Planner notice | `Replace F<value> A<value> J<value> S<value> E<value>` (three decimals each), sent **before** `Ok` when the planner lowered the motion parameters for that move. Stored settings do not change. | [G] |
| Commands that reply with data | `G93`, `M07`, `M57`, `M58`, `M220`, and the text queries in section 4. The examples show only the data line; whether `Ok` follows is not stated. | [G][U] |
| Error: not homed | `Error:XYZ position is unknown; home with G28` — for `G93`, `Position`, `PositionOffset`, `Angle`. | [G][U] |
| Other errors (unknown command, bad parameter, out of workspace, move while not homed, below Z-safe) | text not stated | — |
| Emergency replies | `Emergency:Stop` → `Delta:Stop`; `Emergency:Pause` → `Delta:Pause`; `Emergency:Reset` → `Delta:Reset` then the controller restarts; `Emergency:Resume` → the completion reply (normally `Ok`). | [T] |

## 6. Command reference

### 6.1 G/M commands (page order) [G]

| Command | Syntax | Parameters (unit, range, default) | Reply | Persisted? | Notes / restrictions |
|---|---|---|---|---|---|
| G0, G1 | `G1 [X<pos>] [Y<pos>] [Z<pos>] [W<angle>] [U<angle>] [F<val>] [A<val>] [J<val>] [S<val>] [E<val>]` | X, Y, Z: mm. W, U: degrees, within `M60`/`M61` limits. F: mm/s, integer 1–20000. A: mm/s², integer 1–50000. J: mm/s³, integer 1–10000000. S: start velocity mm/s, integer 0–20000. E: end velocity mm/s, integer 0–20000. Defaults not stated. | `Ok`, optionally preceded by the `Replace …` line | F/A/J/S/E are modal (kept until changed); `M500` saves "motion parameters" | Linear move, added to the queue. S and E are limited to max(F − 2, 0). Needs `G28` before the first XYZ move after start-up, after `M84`, and after `M501`/`M502`. Lines that only set parameters or move W/U do not need homing. No difference between G0 and G1 is stated. |
| G2, G3 | `G02 I<offset> J<offset> [X<pos>] [Y<pos>] [W<angle>] [U<angle>] [F<val>] [A<val>] [S<val>] [E<val>]` | I, J: mm, **both required** (even when zero), offsets from the arc start to the centre. X, Y: end point, mm. W, U: degrees. F, A, S, E: same ranges as G1. | not stated | F/A/S/E modal | **G2 = counter-clockwise, G3 = clockwise**, seen from +Z looking at the XY plane. Z does not change. J here is the centre's Y offset, not jerk (jerk keeps its previous value). End point follows G90/G91; I/J are always relative to the start. Needs `G28`. |
| G4 | `G4 P<value>` | P: required, milliseconds, integer 0–4294967295 | not stated | n/a | Dwell. |
| G6 | `G6 [X<angle>] [Y<angle>] [Z<angle>] [F<val>] [A<val>] [J<val>] [S<val>] [E<val>]` | X, Y, Z: Theta 1, 2, 3 in degrees (range not stated). F/A/J/S/E: same ranges as G1, in Cartesian units. | not stated | F/A/J/S/E modal | Joint-angle move. G90 = absolute angles, G91 = relative. Needs `G28`. |
| G28 | `G28` | none | `Ok` after homing finishes [T] | n/a | Homes the three XYZ motors on their home sensors; W and U servos go to their configured home angles (no end-stop search). Establishes the XYZ reference. |
| G90 | `G90` | none | `Ok` [T] | not stated | Absolute mode. Does not move the robot. |
| G91 | `G91` | none | not stated | not stated | Relative mode: coordinates are relative to the last position. |
| G93 | `G93` | none | `<x>,<y>,<z>` in mm, two decimals, e.g. `0.00,0.00,-360.00` | n/a | Position computed from emitted motor steps, in base coordinates (ignores `M206`). Unhomed → `Error:XYZ position is unknown; home with G28`. |
| M03, M04 (digital) | `M03 D<x>` (also `M04 D<x>`) | x = 0, 1, 2, 3: external digital outputs. x = 4: the end effector selected by `M360` (vacuum on in vacuum mode). | not stated | not stated | Turns the output on. Do not put D and P on the same line. |
| M03 (PWM, 8-bit) | `M03 P<x> W<y>` | x = 0 or 1. y: required, integer 0–255. | not stated | not stated | W is only used with P. |
| M04 (PWM, 16-bit) | `M04 P<x> W<y>` | x = 0 or 1. y: required, integer 0–65535. | not stated | not stated | — |
| M03, M04 (end effector) | `M03 S<value>` (also `M04 S<value>`) | value: integer 0–100 | not stated | not stated | Vacuum mode: turns the vacuum on. Gripper mode: positions the gripper inside the `M62` range, S0 = fully open, S100 = fully closed. Pen mode: not stated. |
| M05 | `M05` · `M05 D<x>` · `M05 P<x>` | D x = 0–3 (digital off) or 4 (end effector). P x = 0 or 1 (PWM to zero). | not stated | not stated | Bare `M05` = `M05 D4`: turns off the selected end effector (vacuum off; gripper opens). |
| M07 | `M07 I<x>` · `M07 A<x>` | I x = 0–3. A x = 0 or 1. | One line per input: `I<x> V<val>` with val 0 or 1; `A<x> V<val>` with val 0–1023 | n/a | Several inputs may be given on one line (`M07 I0 I3`). |
| M08 | `M08 I<x> B<y>` · `M08 A<x> C<y>` | I x = 0–3; B required: 1 = start, 0 = stop reporting changes. A x = 0 or 1; C required, non-negative integer: y > 50 enables reports every floor(y / 10) ms, y ≤ 50 disables. | Acknowledgement not stated. Reports: `I<x> V<val>`, `A<x> V<val>` | not stated | Digital inputs report on change; analog inputs report on a timer. `C200` = 20 ms, `C5000` = 500 ms. |
| M9 | `M9 A<n>` | n = 0 or 1 | not stated | not stated | Stops analog auto reports for that input. |
| M43 | `M43 A<x> B<y>` | A: 1 = enable, 0 = disable UART2/Serial2. B: baud, integer 1200–3000000. **Both required**, also when disabling. | not stated | EEPROM, at once | Applied after the reply. Send over USB. |
| M44 | `M44 A<x> B<y>` | Same as M43, for UART3/Serial3. | not stated | EEPROM, at once | Applied after the reply. Send over USB. |
| M50 | `M50 A<x>` | 1 = enable RJ45, 0 = disable | `Ok` | EEPROM, at once | Applied automatically. |
| M51 | `M51 B<x>` | Port, integer 1–65535 | `Ok` | EEPROM, at once | The Ethernet server restarts on the new port. |
| M52 | `M52 A<x> B<y> C<z> D<t> E<u> F<v>` | Six MAC bytes in **decimal**, 0–255 each, all required | `Ok` | EEPROM, at once | Applied automatically. |
| M53 | `M53 A<x> B<y> C<z> D<t>` | Four IP octets, decimal 0–255, all required | `Ok` | EEPROM, at once | Applied automatically. |
| M54 | `M54 A<x> B<y> C<z> D<t>` | DNS address, four octets, all required | `Ok` | EEPROM, at once | Applied automatically. |
| M55 | `M55 A<x> B<y> C<z> D<t>` | Gateway address, four octets, all required | `Ok` | EEPROM, at once | Applied automatically. |
| M56 | `M56 A<x> B<y> C<z> D<t>` | Subnet mask, four octets, all required | `Ok` | EEPROM, at once | Applied automatically. |
| M57 | `M57` | none | `IP:192.168.1.100` | n/a | Returns the configured IP. Ethernet must be enabled (`M50 A1`). Reply when disabled: not stated. |
| M58 | `M58` | none | `Ethernet:On;Ip:192.168.1.100;Port:8844;Mac:2-23-34-45-56-67;Dns:192.168.1.1;Gateway:192.168.1.1;Subnet:255.255.255.0` | n/a | One line, `;`-separated. MAC bytes in decimal joined with `-`. Only the enabled form (`Ethernet:On`) is shown; the text for the disabled state is not stated. |
| M60 | `M60 [P<x>] [Q<y>] [H<z>] [A<t>] [B<u>]` | Axis W. P: max angle (deg). Q: min angle (deg), 0 ≤ Q < P ≤ 360. H: home angle, Q ≤ H ≤ P. A: min pulse width, integer 36–1056 µs. B: max pulse width, integer 1892–2912 µs. | not stated | EEPROM, at once | Applied automatically. |
| M61 | `M61 [P<x>] [Q<y>] [H<z>] [A<t>] [B<u>]` | Axis U, same fields and ranges as M60. | not stated | EEPROM, at once | Applied automatically. |
| M62 | `M62 [P<x>] [Q<y>] [H<z>]` | Gripper. P: max angle, Q: min angle (0 ≤ Q < P ≤ 360), H: home angle (Q ≤ H ≤ P). | not stated | EEPROM, at once | Defines the range used by `M03 S0`…`M03 S100` in gripper mode. |
| M84 | `M84` | none | not stated | n/a | Motors off. Clears the XYZ reference; `G28` needed before the next XYZ move. |
| M85 | `M85` | none | not stated | n/a | Motors on. After `M84`, still needs `G28`. |
| M203 | `M203 S<value>` | Jerk, mm/s³, required, integer 1–10000000 | not stated | modal; `M500` saves "motion parameters" | Jerk for later moves. |
| M204 | `M204 A<value>` | Acceleration, mm/s², required, integer 1–50000 | not stated | modal; `M500` | Acceleration for later moves. |
| M205 | `M205 S<value>` | Start and end velocity, mm/s, required, integer 0–20000 | not stated | modal; `M500` | Sets both. Planner limits them to max(F − 2, 0). |
| M206 | `M206 [X<value>] [Y<value>] [Z<value>]` | Working origin in base coordinates, mm | not stated | **Not saved** by `M500`; cleared by `M501`/`M502` | Later absolute XYZ targets are relative to this origin. `M206 X0 Y0 Z0` returns to base coordinates. Read back with `PositionOffset`. |
| M207 | `M207 Z<value>` | Lowest permitted Z in base coordinates, mm | not stated | not stated | "Z safe". Behaviour of a move below the limit: not stated. |
| M210 | `M210 [F<val>] [A<val>] [J<val>] [S<val>] [E<val>]` | Same units and ranges as G1 | not stated | modal; `M500` | S and E limited to max(F − 2, 0). |
| M220 | `M220 [I<n>]` | n = 0 (default): motion. 1: axis W. 2: axis U. 3: gripper. | I0: `F:1500 A:15000 J:550000 S:50 E:50` · I1: `WP:180.00 WQ:0.00 WH:90.00 WA:500 WB:2500` · I2: `UP:180.00 UQ:0.00 UH:90.00 UA:500 UB:2500` · I3: `GP:100.00 GQ:0.00 GH:50.00` | n/a | Angles with two decimals; motion values and pulse widths as integers. |
| M360 | `M360 E<value>` | 0 = vacuum (default), 1 = gripper, 2 = pen | not stated | not stated | Selects what `M03 S`, `M03 D4`, `M05` act on. |
| M361 | `M361 P<len>` | Minimum movement distance, mm, 0.1–1000000; default 0.1 | not stated | not stated | Effect on shorter moves: not stated. |
| M500 | `M500` | none | `Ok` | — | Saves to EEPROM: motion parameters, axis/gripper calibration, robot geometry, communication settings. Does not save the `M206` origin. |
| M501 | `M501` | none | not stated | — | **Resets settings to defaults and saves those defaults to EEPROM.** Also clears the working origin and the XYZ reference; `G28` needed. |
| M502 | `M502` | none | not stated | — | **Loads the saved settings from EEPROM.** Also clears the working origin and the XYZ reference; `G28` needed. |

### 6.2 Text commands [U][T]

| Command | Syntax | Parameters | Reply | Persisted? | Notes / restrictions |
|---|---|---|---|---|---|
| IsDelta | `IsDelta` | none | `YesDelta` | n/a | Port detection at 115200 baud. |
| Disconnect | `Disconnect` | none | not stated | n/a | End of a control session. On X3 it updates the connection state and indicator; the host still has to close the port. |
| Position | `Position` | none | `<x>,<y>,<z>` (mm, two decimals) | n/a | See section 4. |
| PositionOffset | `PositionOffset` | none | `<x>,<y>,<z>` (mm, two decimals) | n/a | See section 4. |
| Angle | `Angle` | none | `<t1>,<t2>,<t3>` (degrees, two decimals) | n/a | See section 4. |
| HTs | `HTs` | none | three digits, e.g. `111` | n/a | Home sensor states. |
| IMEI | `IMEI` | none | `IMEI:0002-0000-0001` | n/a | — |
| Infor | `Infor` | none | four lines, see section 4 | n/a | — |
| DeltaState | `DeltaState` | none | `Free` / `Running` / `Wait` / `Executed` / `Done` / `Stop` / `SendConfirm` | n/a | — |
| FEEDBACK: | `FEEDBACK:<string>` | 1 to 24 printable ASCII characters, directly after the colon; upper-case keyword | the new string (e.g. `done`) | EEPROM, at once | Changes the completion reply. Send only while the robot is idle. |
| Emergency:Stop | `Emergency:Stop` | none | `Delta:Stop` | n/a | Interrupts the current move. Send at once, without waiting for the pending `Ok`. Does **not** guarantee the queue is cleared. |
| Emergency:Pause | `Emergency:Pause` | none | `Delta:Pause` | n/a | Also interrupts the active path; it is not pause-and-continue. |
| Emergency:Resume | `Emergency:Resume` | none | completion reply, normally `Ok` | n/a | Clears the software stop/pause state. Does not continue the interrupted path; queued commands may run. Does not release a physical e-stop. |
| Emergency:Reset | `Emergency:Reset` | none | `Delta:Reset`, then restart | n/a | Controller restart; USB may drop. Afterwards: reconnect, `IsDelta`, `G28`, `G90`, re-enter unsaved settings. |

`Robot:QueueClear` is **not available** on X3 [T].

### 6.3 Examples (only where they clarify syntax) [G]

```
G01 F1500 A15000 J550000 S50 E50     ; parameters only, no motion
G01 X0 Y0 Z-360
G01 W90 U45                          ; servo axes only
G02 X0 Y50 I-50 J0                   ; from X50 Y0: 90 deg counter-clockwise around X0 Y0
G03 X50 Y0 I0 J-50                   ; 90 deg clockwise back
G04 P500
G6 X10 Y10 Z10
M03 D0            / M05 D0           ; digital output 0 on / off
M03 P0 W128       / M05 P0           ; PWM 128/255, then zero
M04 P1 W32768                        ; PWM 32768/65535
M360 E0  then  M03 D4  then  M05     ; vacuum on, off
M360 E1  then  M03 S50 then  M05     ; gripper to 50 %, then open
M07 I0 I3    ->  I0 V1 / I3 V0
M07 A1       ->  A1 V512
M08 I3 B1    ; report changes of I3        M08 I3 B0   ; stop
M08 A1 C5000 ; report A1 every 500 ms      M08 A1 C0  or  M9 A1   ; stop
M43 A1 B115200    / M43 A0 B115200
M51 B8844
M52 A2 B23 C34 D45 E56 F67
M53 A192 B168 C1 D100
M56 A255 B255 C255 D0
M60 P180 Q0 H90 A500 B2500
M62 P100 Q0 H50
M206 X20 Y-10 Z-360                  ; this base point becomes X0 Y0 Z0
M207 Z-420
M210 F1500 A15000 J550000 S50 E50
M361 P0.1
```

Minimal session from the guide [T]:

```
IsDelta            -> YesDelta
Infor              -> (4 lines)
G28                -> Ok          (after homing)
Position           -> x,y,z
G90                -> Ok
G01 X0 Y0 Z-360 F100 A1000 J10000 S0 E0   -> Ok
G01 X10            -> Ok
G01 X0             -> Ok
```

## 7. Modal state & defaults

| Item | Value | Source |
|---|---|---|
| Units | mm, degrees, mm/s, mm/s², mm/s³; dwell in ms | [G] |
| Absolute/relative at power-up | not stated (every example sends `G90` first) | — |
| Default F / A / J / S / E | not stated. Example values: F1500 A15000 J550000 S50 E50 [G]; first-move test: F100 A1000 J10000 S0 E0 [T] | — |
| Motion parameters | Modal: set by `G0/G1/G2/G3/G6` words or by `M203/M204/M205/M210`; kept until changed | [G] |
| End effector at default | vacuum (`M360 E0`) | [G] |
| Minimum movement | 0.1 mm (`M361` default and minimum) | [G] |
| Completion text | `Ok` unless changed with `FEEDBACK:` | [U][T] |
| XYZ reference | Unknown at start-up, after `M84`, after `M501`, after `M502` (and, per the guide, re-home after `Emergency:Reset`) | [G][T] |
| Working origin (`M206`) | Not saved; cleared by `M501` and `M502`. State at power-up: not stated. | [G] |
| Saved to EEPROM at once | `M43`, `M44`, `M50`–`M56`, `M60`, `M61`, `M62`, `FEEDBACK:` | [G][U] |
| Saved by `M500` | motion parameters, axis/gripper calibration, robot geometry, communication settings | [G] |
| Persistence of `M207`, `M360`, `M361`, `G90/G91`, `M08` reports | not stated | — |
| `M500` | Save current settings to EEPROM | [G] |
| `M501` | Reset to defaults **and write the defaults to EEPROM**; clears working origin and XYZ reference | [G] |
| `M502` | Reload the saved settings from EEPROM; clears working origin and XYZ reference | [G] |

Note: `M501`/`M502` are the other way round compared with Marlin (where M501 loads and M502 resets).

## 8. Unsolicited messages

| Message | Format | Trigger | Source |
|---|---|---|---|
| Digital input change | `I<x> V<val>` (val 0 or 1) | After `M08 I<x> B1`, on each change of that input | [G] |
| Analog input sample | `A<x> V<val>` (val 0–1023) | After `M08 A<x> C<y>` with y > 50, every floor(y / 10) ms | [G] |
| Planner notice | `Replace F<v> A<v> J<v> S<v> E<v>` (three decimals) | Before the `Ok` of a move whose parameters were reduced | [G] |
| Boot text, e-stop notice, error broadcasts | not stated | — | — |
| Port on which auto reports are sent | not stated | — | — |

## 9. Differences

X3 v2 (firmware > 2.0.0) vs X3 (firmware < 2.0.0):

| Topic | X3 fw < 2.0.0 | X3 fw > 2.0.0 |
|---|---|---|
| Published command reference | 41 command sections | "Coming soon" — nothing published |
| Guidance | Use this file | Use "the commands provided with that firmware" until the reference exists [T] |
| Every command, reply and range | as above | not stated |

XS (V4/V5) vs X3, where the pages make it obvious:

| Topic | X3 | XS |
|---|---|---|
| Extra axes | W, U: servo angles (`M60`/`M61` = angle limits + pulse widths) | W, U, V: configurable axes 4/5/6 (`M60`/`M61`/`M62` = enable, end stop, steps/unit, limits, max speed…) |
| `M62` | gripper angle range | axis 6 parameters |
| Jerk command | `M203 S<jerk>` | `M203 J<jerk>` |
| Digital output on/off | `M03 D<n>` on, `M05 D<n>` off (no W) | `M03 D<n> W<1 or 0>` (W always required), `M05 D<n>` off |
| End-effector commands | `M360`, `M03 S<0–100>`, bare `M05`, D4 | none |
| Analog input scale | 0–1023 | 0–4095 |
| `M08` analog interval | `C<y>`, tenths of a millisecond, y ≤ 50 disables | `C<period_us>`, microseconds |
| `M08` / reports destination port | no port word | `P<port>` word |
| Only on X3 | `M9`, `M43`, `M44`, `M58`, `M85`, `M360`, `M361`, `DeltaState` | — |
| Only on XS | — | `M40`, `M41`, `M42`, `M49`, `M100`, `M211`–`M213`, `M600`, `M601` |
| `M220` groups 1–3 | axis/gripper configuration (`WP: WQ: WH: WA: WB:` …) | movement parameters (`WF: WA: WJ: WS: WE:` …) |
| `Position` reply | `x,y,z` | `X.. Y.. Z.. W.. U..` (as listed for X1/X2/XS on [U]) |
| `IMEI` reply | with `IMEI:` prefix | bare number groups |
| `Infor` first line | `@Delta X Robotics` | `@IMWI Technology` |
| `Emergency:Resume` reply | completion reply (`Ok`) | `Delta:Resume` |
| Feedback string command | `FEEDBACK:<string>` | `Feedback: done` |
| Error prefix seen on the pages | `Error:` | `Unknown:` |
| Parameter ranges for F/A/J/S/E | stated | not stated |
| Arc direction | G2 = CCW | XS V4: G2 = CCW; XS V5: G2 = CW |
| Homing requirement before XYZ moves | stated | not stated |
| Example Ethernet port | 8844 | 8080 |

## 10. Not stated / unclear

Things a simulator author needs that the pages do not give:

1. Factory-default IP address, port, MAC, DNS, gateway, mask, and whether Ethernet is enabled by default. The page only says "The Ethernet examples use robot IP 192.168.1.100 … and TCP port 8844".
2. Line terminator accepted on input (LF only? CR ignored?) and the terminator on replies.
3. Case sensitivity; whether `M3`/`M5`/`M7`/`M8` without the leading zero are accepted; whether `;` comments are stripped; maximum line length.
4. Whether `Ok` is sent when a move is accepted or when it finishes (only implied: when it finishes), and the queue depth.
5. Whether data replies (`G93`, `M07`, `M57`, `M58`, `M220`, `Position`, `Angle`, `IMEI`, `Infor`, `DeltaState`, `HTs`) are followed by `Ok`. The examples show only the data line.
6. Reply to most set commands (`M03`, `M05`, `M08`, `M9`, `M43`, `M44`, `M60`–`M62`, `M84`, `M85`, `M203`–`M207`, `M210`, `M360`, `M361`, `M501`, `M502`, `G4`, `G91`, `G2/G3`, `G6`). Only `Ok` for `M50`–`M56`, `M500`, `G28`, `G90`, `G01` is shown.
7. Error text for: unknown command, missing required word, value out of range, target outside the workspace, XYZ move while not homed, move below the `M207` limit. `Unknown:`-style errors do not appear on the X3 page.
8. Workspace limits, kinematic dimensions, payload, speed and acceleration limits of the mechanism, repeatability — no specification page exists.
9. Default F/A/J/S/E, default `M207` value, absolute/relative mode at power-up.
10. Reply to `Disconnect`; meaning of each `DeltaState` word; meaning of `HTs` digits (triggered = 1 or 0).
11. Pen mode (`M360 E2`): what `M03 S`, `M03 D4`, `M05` do. Gripper mode: what `M03 D4` does.
12. `M57`/`M58` output when Ethernet is disabled (only `Ethernet:On` is shown; do not assume the wording of the disabled form).
13. Whether `M207`, `M360`, `M361` survive a power cycle or need `M500`.
14. Boot banner and any text sent at power-up or after `Emergency:Reset` beyond `Delta:Reset`.
15. On which port auto reports (`M08`) are sent when several ports are open.
16. Serial format (data bits/parity) of UART2/UART3; TCP details (number of clients, time-outs).
17. How Cartesian motion values (mm/s …) are applied to a joint move (`G6`): the page only says "Motion settings use Cartesian units".
18. Whether G0 differs from G1.

Small inconsistencies on the pages:

- `M03`/`M04` usage block lists `M03 D<x>` and `M03 S<value>` only, while the parameter list says "M03 D[x] or M04 D[x]" and "M03 S[value] or M04 S[value]".
- Headings write `M03 … M08` with a leading zero but "M9 - Stop Analog Input Auto Feedback" without one.
- `M500` says it saves "communication settings", while `M43`, `M44`, `M50`–`M56` each say they are "saved to EEPROM" on their own — so it is unclear which communication settings still need `M500`.
- The firmware labels are "Firmware < 2.0.0" and "Firmware > 2.0.0"; firmware exactly 2.0.0 belongs to neither label.
- [U] lists `DeltaState` for "Delta X 2, Delta X 3" only, and [U] does not separate X3 firmware versions at all.
