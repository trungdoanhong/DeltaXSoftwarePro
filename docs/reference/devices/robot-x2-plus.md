# Delta X 2 Plus — protocol reference

Rules for this file: every fact comes from the pages in section 1. "not stated" means the pages do not say it — nothing is filled in from other knowledge. `[...]` in a syntax line means optional, exactly as the page prints it. `>>>` on the source pages marks a line sent by the robot.

## 1. Source

| Page | Title | What it gave |
|---|---|---|
| https://docs.deltaxrobot.com/reference/gcodes/gc_x2_plus/ | Delta X 2 Plus — G-code reference (index: 36 commands) | Sections 5–8 |
| https://docs.deltaxrobot.com/reference/specifications/sp_x2_plus/ | Delta X 2 Plus — Specifications | Section 2 (tables + 6 images; the images are the Delta X 2 ones, see section 10) |
| https://docs.deltaxrobot.com/reference/gcodes/useful_commands/ | Useful G-code commands | Checked for X2 Plus: no "Model" tag on that page names Delta X 2 Plus |

Read on 2026-12-02. All pages were read completely.

## 2. Identity & specs

| Item | Value | Source |
|---|---|---|
| Model variants / kits | Axes "3/4/5". No named variants | spec |
| Axes in G-code usage lines | X, Y, Z, W ("4-axis"), U ("5-axis") | G-code page |
| V axis | not stated | — |
| Working space (table) | D = 320 mm, H = 200 mm | spec |
| Drawings | Same image files as the Delta X 2 spec page (workspace labels 302 / 37 / 114 / 210 / 320 mm; safe-area circles Ø160 and Ø425; moving base 3 × Ø3, R19, R16, R1, R2, 20, 12, thickness 3) | spec images |
| Max payload | 1 kg | spec |
| Max speed | 2000 mm/s | spec |
| Max acceleration | 20000 mm/s² | spec |
| Pose repeatability | ±0.15 mm | spec |
| Position accuracy | ±0.15 mm | spec |
| Power supply | 12–24 VDC, at least 5 A | spec |
| Weight | 4 kg | spec |
| Controller board | "Delta X 2 Board", ARM Cortex-M7 | spec |
| Communication | USB, UART, Ethernet | spec table |
| Port description (text) | USB-B (programming and debugging) and a UART port. Ethernet is not mentioned in this paragraph | spec |
| Inputs | 2 analog, 4 digital | spec |
| Analog reading range | 0–4095 (`M07` / `M08` reply). Input voltage range: not stated | G-code page |
| Outputs | 4 digital outputs, NPN; PWM 0–255 via `M04` | spec, G-code page |
| Ports (text) | 1 Vacuum, 1 Gripper, 1 Axis 4, 1 Axis 5, 2 analog in, 4 digital in, 4 digital out, 12 VDC supply | spec |
| End effectors selectable (`M360`) | 0 Vacuum (default), 1 Gripper, 2 Pen, 3 Laser, 4 Printer, 5 Custom | G-code page |
| Electrical levels of I/O and UART, connector pinout for X2 Plus | not stated (the pinout photo on the page shows the Delta X 2 connectors) | — |
| Materials | Upper arm: aluminium plate; lower arm: carbon-fibre tube; base frame: aluminium profile; moving base and motor mount: aluminium; body cover: 3D-printed PLA | spec |
| Firmware version | not stated | — |

## 3. Transport & framing

| Item | Value | Source |
|---|---|---|
| Serial baud rate, data bits, parity, stop bits | not stated for X2 Plus | — |
| Line terminator | not stated | — |
| Character set | Plain text commands; "ASCII" is not written anywhere | — |
| Case sensitivity | not stated. The page always writes G/M words in upper case | — |
| Command-number form | Both zero-padded and short forms are printed: `G00`/`G0`, `G01`, `G02`/`G2`, `G03`/`G3`, `G04`/`G4`, `G05`/`G5`, `G06`/`G6`; M codes always two or three digits (`M03` … `M09`, `M50` …) | G-code page |
| Word format | Letter immediately followed by a number; negatives and decimals used (`Z-350`, `X90.6`, `P0.1`) | examples |
| Separator | One space between words in every example | examples |
| Repeated words | `M07 I0 I3` repeats the same letter to query two pins in one line | example |
| Comments | Examples carry `;` comments. Whether the firmware accepts or strips them on the wire is not stated | — |
| Line length limit | not stated | — |
| Commands that may be sent before waiting / buffer depth | not stated | — |
| Queueing | Linear moves are added to a queue and run after all earlier moves finish; arcs are added to "the planner"; `G04` pauses the command queue | G-code page |
| Ethernet | RJ45 enabled with `M50 A1`, disabled with `M50 A0`. Port number set with `M51 B<port>` (example 8080). MAC, IP, DNS, gateway, subnet set with `M52`–`M56`; `M57` returns the IP | G-code page |
| Ethernet protocol (TCP/UDP), server vs client role, default IP/port, DHCP, whether a restart or `M500` is needed | not stated | — |
| Framing over Ethernet | not stated | — |

## 4. Handshake & identification

| Item | Value |
|---|---|
| Detection command for X2 Plus | not stated. `IsDelta` → `YesDelta` (115200 baud) is documented on the Useful commands page with the tag "Delta X 1, Delta X 2, Delta X 3, Delta X S"; Delta X 2 Plus is never named there |
| Text queries (`Position`, `PositionOffset`, `Angle`, `HTs`, `IMEI`, `Infor`, `DeltaState`) | not stated for X2 Plus. If the "Delta X 2" tag is meant to include the Plus, the formats in `robot-x2.md` section 4 would apply — unverified |
| `G93` | Returns the end-effector position: example `31, 43, -270` |
| `M57` | Returns the robot IP: example `192.168.2.2` (no prefix) |

## 5. Completion & errors

| Item | Value |
|---|---|
| Success reply text | not stated anywhere on the X2 Plus page |
| When the acknowledgement is sent (on receipt, on queueing, when motion ends) | not stated |
| `G93` reply | Format line: `<xpos>, <ypos>, <zpos>`; example `31, 43, -270`. X, Y, Z only (no W/U). Decimal places: not stated |
| `M07` reply | One line per requested pin: `I<pin> V<value>` with value 0 or 1; `A<pin> V<value>` with value 0–4095. Example: `I0 V1`, `I3 V0`, `A1 V3946` |
| `M08` reply | Same line formats as `M07`, sent automatically (see section 8) |
| `M52` example output | `MAC add: 12-23-34-45-56-67` |
| `M53` example output | `IP: 192.168.1.1` |
| `M54` example output | `DNS IP: 192.168.1.3` |
| `M57` reply | `192.168.2.2` |
| Whether an acknowledgement line follows any data reply | not stated |
| Error strings | none stated |
| Behaviour on unknown / malformed command, bad pin index, out-of-range value | not stated |

## 6. Command reference

Every command on the G-code page, in page order. "Reply" is "not stated" unless the page shows one. "Persisted?" refers to EEPROM; the page only says `M500` saves "all configurable settings" without listing them.

| Command | Syntax | Parameters (unit, range, default) | Reply | Persisted? | Notes / restrictions |
|---|---|---|---|---|---|
| G00, G01 — linear move | `G00 [F<rate>] [X<pos>] [Y<pos>] [Z<pos>] [W<angle>] [U<angle>]`<br>`G01 [F<rate>] [A<rate>] [J<rate>] [S<rate>] [E<rate>] [X<pos>] [Y<pos>] [Z<pos>] [W<angle>] [U<angle>]` | F: mm/s, max rate. A: mm/s², max acceleration. J: mm/s³, jerk. S: mm/s, start velocity. E: mm/s, end velocity. X, Y, Z: mm. W: 4th-axis coordinate; U: 5th-axis coordinate (see notes). Ranges and defaults: not stated | not stated | not stated | Queued; runs after all earlier moves. F, A, J, S, E are sticky: set once, reused until changed. The G00 usage line lists only F as a motion word. W and U units are printed as `(mm)`; the example comments treat them as degrees. |
| G02, G03 — arc / circle | `G2 [F<rate>] [I<offset>] [J<offset>] [X<pos>] [Y<pos>] [W<angle>] [U<angle>]`<br>`G3 [F<rate>] [I<offset>] [J<offset>] [X<pos>] [Y<pos>] [W<angle>] [U<angle>]` | F: mm/s, sticky. I: mm, offset from current X to arc centre. J: mm, offset from current Y to arc centre. X, Y: mm, end point. W, U: as above | not stated | not stated | G2 = clockwise, G3 = counter-clockwise (viewing direction not stated). Here J is a centre offset, not jerk. Text mentions an XYZ end point but the usage has no Z. No A/S/E words listed. |
| G04 — dwell | `G04 [P<time>]` | P: milliseconds. Behaviour without P: not stated | not stated | no | Pauses the command queue for the given time. |
| G05 — cubic spline | `G5 [F<rate>] I<pos> J<pos> P<pos> Q<pos> X<pos> Y<pos>` | F: mm/s, applies to all later moves. I, J: mm, offset from start X / Y to first control point. P, Q: mm, offset from end X / Y to second control point. X, Y: mm, destination | not stated | not stated | XY plane only. P and Q required. I and J required on the first G5 of a series; later ones give both or neither. |
| G06 — theta angle control | `G06 [X<angle>] [Y<angle>] [Z<angle>]` | X, Y, Z: degrees = theta 1 / 2 / 3 | not stated | not stated | Moves the arms by angle. No F or P word on this model. |
| G28 — homing | `G28` | none | not stated | no | Homes all axes toward their endstops until triggered. Resulting position: not stated. |
| G90 — absolute mode | `G90` | none | not stated | not stated | Page note: absolute is the default. |
| G91 — relative mode | `G91` | none | not stated | not stated | Coordinates become relative to the last position. |
| G93 — get current position | `G93` | none | `<xpos>, <ypos>, <zpos>` — example `31, 43, -270` | — | X, Y, Z only. |
| M03 — vacuum on / gripper close | `M03` | none | not stated | not stated | No S word on this model. |
| M04 — digital output on | `M04 [D<pin>] [P<value>]` | D: output index 0–3. P: PWM value 0–255. Behaviour when P is omitted: not stated | not stated | not stated | Turns on output D0–D3 and sets its PWM. `P128` is described as 50 %. |
| M05 — vacuum off / gripper open | `M05` | none | not stated | not stated | Heading says gripper open; description says close. |
| M06 — digital output off | `M06 [D<pin>]` | D: output index 0–3. Behaviour without D: not stated | not stated | not stated | |
| M07 — read input signals | `M07 [I<pin>] [A<pin>]` | I: digital input index 0–3. A: analog input index 0–1. Several pins may be listed | `I<pin> V<0 or 1>` and/or `A<pin> V<0..4095>`, one line per pin | — | Behaviour with no pin word: not stated. |
| M08 — read inputs automatically | `M08 [I<pin>]`<br>`M08 [A<pin>] [P<time>]` | I: digital input index 0–3. A: analog input index 0–1. P: ms, analog read period. Default period: not stated | `I<pin> V<value>` / `A<pin> V<value>` (unsolicited, repeated) | not stated | Digital: trigger not defined (on change or periodic). Analog: every P ms. |
| M09 — stop automatic analog reading | `M09 [A<pin>]` | A: analog input index 0–1 | not stated | not stated | No command is given to stop automatic digital reading. |
| M50 — enable RJ45 | `M50 A<x>` | A: 1 enable, 0 disable. Default: not stated | not stated | not stated | |
| M51 — set Ethernet port | `M51 B<x>` | B: port number. Default: not stated | not stated | not stated | |
| M52 — set MAC | `M52 A<x> B<y> C<z> D<t> E<u> F<v>` | Six numbers, one per address byte. Radix (decimal or hex) not stated | example shows `MAC add: 12-23-34-45-56-67` | not stated | |
| M53 — set Ethernet IP | `M53 A<x> B<y> C<z> D<t>` | Four numbers = the four octets | example shows `IP: 192.168.1.1` | not stated | |
| M54 — set Ethernet DNS | `M54 A<x> B<y> C<z> D<t>` | Four octets | example shows `DNS IP: 192.168.1.3` | not stated | The page's example line is written with `M53` instead of `M54`. |
| M55 — set Ethernet gateway | `M55 A<x> B<y> C<z> D<t>` | Four octets | not stated | not stated | |
| M56 — set Ethernet subnet | `M56 A<x> B<y> C<z> D<t>` | Four octets | not stated | not stated | Description text repeats the gateway wording. |
| M57 — get robot IP | `M57` | none | `192.168.2.2` (example) | — | |
| M84 — disable steppers | `M84` | none | not stated | no | How steppers are re-enabled: not stated. |
| M203 — set feedrate | `M203 S<value>` | S: mm/s. Heading says feedrate, parameter text says max feedrate. Range / default: not stated (spec max speed 2000 mm/s) | not stated | not stated | |
| M204 — set acceleration | `M204 A<value>` | A: mm/s², end-effector acceleration. Range / default: not stated (spec max accel 20000 mm/s²) | not stated | not stated | |
| M205 — set begin/end velocity | `M205 S<value>` | S: segment begin/end velocity. Unit printed as `(mm/s2)`; example comment says mm/s | not stated | not stated | One value for both. Relation to G01's S and E words: not stated. |
| M206 — set axis offset | `M206 [X<value>] [Y<value>] [Z<value>]` | X, Y, Z: mm, home offset per axis; any subset | not stated | not stated | |
| M207 — set Z safe | `M207 [Z<value>]` | Z: mm, lowest Z level the robot may not go below. Default: not stated | not stated | not stated | Behaviour of a move below the limit, and of `M207` without Z: not stated. |
| M210 — theta movement parameters | `M210 [F<value>] [A<value>] [J<value>] [S<value>] [E<value>]` | F: unit/s speed. A: unit/s² acceleration. J: unit/s³ jerk. S: unit/s start velocity. E: unit/s end velocity. "unit" is not defined | not stated | not stated | What counts as "theta movement" (G06 arm-angle moves, W/U rotary axes, or both): not stated. |
| M360 — select end effector | `M360 E<value>` | E: 0 Vacuum (default), 1 Gripper, 2 Pen, 3 Laser, 4 Printer, 5 Custom | not stated | not stated | |
| M361 — minimum moving distance | `M361 P<len>` | P: mm. Default: not stated | not stated | not stated | Same code as X2's line-segment length, different meaning. |
| M500 — save settings | `M500` | none | not stated | — | Saves all configurable settings to EEPROM. |
| M501 — restore settings | `M501` | none | not stated | — | Loads all saved settings from EEPROM. |
| M502 — reset settings | `M502` | none | not stated | — | Resets all configurable settings to factory defaults. Whether EEPROM is rewritten: not stated. |

Examples (only where they clarify syntax):

```gcode
G01 X100 Y50 Z-400 W90 U45 F200   ; five axes plus feedrate on one line
G02 X-50 Y0 I-50 J0               ; J here = centre offset
G4 P500
G5 I0 J3 P0 Q-3 X1 Y1
G6 X0 Y0 Z0
G93                               ; -> 31, 43, -270
M04 D1 P128                       ; output D1 at 50 % PWM
M06 D1
M07 I0 I3                         ; -> I0 V1 / I3 V0 (two lines)
M07 A1                            ; -> A1 V3946
M08 I0
M08 A1 P1000                      ; report A1 every 1000 ms
M09 A1
M50 A1
M51 B8080
M52 A12 B23 C34 D45 E56 F67       ; -> MAC add: 12-23-34-45-56-67
M53 A192 B168 C1 D1               ; -> IP: 192.168.1.1
M55 A192 B168 C3 D1
M56 A192 B168 C3 D1
M57                               ; -> 192.168.2.2
M203 S500
M204 A5000
M205 S40
M206 X20 Y-10 Z30
M207 Z-870
M210 F2000 A4000 J800000 S30 E30
M360 E2
M361 P0.1
```

## 7. Modal state & defaults

| Item | Value |
|---|---|
| Length unit | mm (no unit-switch command on the page) |
| Feedrate / velocity unit | mm/s |
| Acceleration / jerk unit | mm/s² / mm/s³ |
| Angle unit | degrees (`G06`; W and U in example comments) |
| Positioning mode default | Absolute (`G90`) |
| Sticky motion words | F, A, J, S, E: set once on a move, kept until changed. Default values: not stated |
| Relation between G01 words and `M203` / `M204` / `M205` | not stated (whether they write the same variables or act as limits) |
| Default end effector | `M360 E0` (Vacuum) |
| Default Ethernet state, IP, port; default `M206`, `M207`, `M210`, `M361` values | not stated |
| `M500` | Writes all configurable settings to EEPROM (list of settings not given) |
| `M501` | Loads the saved settings from EEPROM |
| `M502` | Returns all configurable settings to factory defaults |
| What survives a power cycle | Only what `M500` saved, by implication; the page does not say whether Ethernet settings, `M08` auto-reads, output states, G90/G91 or motion words are included |

## 8. Unsolicited messages

| Message | Format | When |
|---|---|---|
| Digital input report | `I<pin> V<0 or 1>` | After `M08 I<pin>`, "automatically"; exact trigger not stated; no stop command given |
| Analog input report | `A<pin> V<0..4095>` | After `M08 A<pin> P<ms>`, every P ms, until `M09 A<pin>` |
| Boot banner, state reports, position reports | not stated | — |

## 9. Differences from Delta X 2

| Topic | Delta X 2 Plus | Delta X 2 |
|---|---|---|
| G-code index size | 36 | 27 |
| Axes in usage lines | X Y Z W U | X Y Z W |
| G01 motion words | F, A, J, S, E | F only |
| G06 | X Y Z only | X Y Z plus P (and F in the table) |
| G93 format line | `<xpos>, <ypos>, <zpos>` | `<xpos>,<ypos>,<zpos>` (same example reply) |
| M03 | Vacuum on / gripper close, no parameter | Shared with M04; `M03 [S<value>]` for vacuum, laser, spindle, gripper |
| M04 | Digital output on with PWM: `M04 [D<pin>] [P<value>]` | Listed with M03 as output-on |
| M05 | Vacuum off / gripper open | Output off incl. laser |
| M06, M07, M08, M09 (digital out off, input read, auto-read, stop auto-read) | present | absent |
| M50–M57 (Ethernet) | present | absent |
| M104, M105, M109 (hotend) | absent | present |
| M207 (lowest Z) | present | absent |
| M210 (theta movement parameters) | present | absent |
| M331 (linked device on external UART) | absent | present |
| M361 | Minimum moving distance (example 0.1 mm) | Line-interpolation segment length (example 0.3 mm) |
| M362 (arc segment length) | absent | present |
| M402 (highest Z) | absent | present |
| G00, G02/G03 | Usage adds `[U<angle>]` | No U word |
| G04, G05, G28, G90, G91, M84, M203, M204, M205, M206, M360, M500, M501, M502 | same syntax and description | same |
| Useful-commands text commands | X2 Plus never named | X2 named for most |
| Controller | ARM Cortex-M7 | ARM Cortex-M3 |
| Communication | USB, UART, Ethernet | USB, UART, Bluetooth, Wi-Fi |
| I/O | 2 analog in, 4 digital in, 4 digital out (NPN) | 1 analog in (temperature) |
| Max payload / speed | 1 kg / 2000 mm/s | 700 g / 800 mm/s |
| Power | 12–24 VDC | 12 VDC |
| Axes (spec) | 3/4/5 | 3/4 |

## 10. Not stated / unclear

Missing information a simulator author needs:

- Reply text for every command, and when it is sent relative to motion.
- Whether a data reply (`G93`, `M07`, `M57`, the `M52`–`M54` outputs) is followed by an acknowledgement line.
- Any error string; behaviour for unknown commands, bad pin indexes, values out of range, moves beyond `M207` or the workspace.
- Detection / identification commands for X2 Plus (`IsDelta`, `Infor`, `Position`, `DeltaState`, `Emergency:` are documented only for other models).
- Serial settings (baud, frame), line terminator, case sensitivity, maximum line length, buffer depth, how many commands may be sent ahead.
- Ethernet: TCP or UDP, listening port default, whether settings need `M500` and/or a restart, default addresses, behaviour of serial and Ethernet used together.
- Coordinate origin, home position after `G28`, Z range, XY limits. Examples use Z from -270 to -400; the `M207` example uses -870.
- Numeric format of `G93` (decimal places) and whether W/U can be read back at all.
- Defaults and valid ranges for F, A, J, S, E, `M203`–`M207`, `M210`, `M361`.
- Whether G00 honours A/J/S/E, and whether G02/G03/G05 use the sticky A/S/E values.
- `M04` without P, `M06` without D, `M07` with no pin, `M08 I` trigger and how to stop it, `M08 A` without P, output state after reset.
- Whether `M03`/`M05` act on one of the D0–D3 outputs or on a separate vacuum/gripper port.
- Which settings `M500` stores.
- Behaviour of `G04` without P; arc direction reference; `G91` effect on I/J/P/Q.

Inconsistencies on the source pages:

- W and U units are printed as `(mm)` in the move tables; the example comments use degrees.
- G00 usage line carries only F while the introduction says F, A, J, S and E are set once for movement commands; G01 lists all five.
- G02/G03 description speaks of an XYZ end point; the usage line has only X and Y.
- G05 is titled Bézier but described as a B-spline; the usage line prints I and J as mandatory while the text makes them optional after the first G5.
- M05 heading says gripper open; its description says it closes the gripper.
- M08 covers digital and analog pins but M09 only stops analog reading.
- M52: the address form is written with colons (`A:B:C:D:E:F`) and the example output uses dashes; the digits are echoed unchanged, so the radix cannot be inferred.
- M54 example sends `M53 A192 B168 C1 D3` yet shows a DNS result.
- M56 description repeats the gateway text; its example comment calls `192.168.3.1` a subnet address.
- M57 returns a bare address, whereas the Wi-Fi `IP` query documented for Delta X 1 / X 2 returns `IP:<address>`, and the `M53` example output is `IP: <address>` with a space.
- M203 is titled "Set Feedrate" but its parameter and example comment call it max feedrate.
- M205 unit is printed as `(mm/s2)` while the example comment gives 40 mm/s.
- M207 example value `Z-870` lies far outside a workspace whose height is given as 200 mm.
- M210 units are written as "unit/s" with no definition of the unit.
- M360 still lists Pen, Laser and Printer although this page has no laser power word on M03 and no hotend commands.
- Spec page: the pinout and port photos are the Delta X 2 files (connectors CUSTOM, Stepper Motor, T0, Laser/Vacuum/Heater; ports USB, UART, 12VDC) and do not match the X2 Plus port list or its Ethernet interface. The port list says 12 VDC while the table says 12–24 VDC. The paragraph introducing the ports names the robot "Delta X 2".
