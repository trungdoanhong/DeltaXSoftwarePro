# Delta X S V4 (D400 / D600 / D800) — protocol reference

Conventions used in this file:

- Only facts found on the source pages are written down. **"not stated"** means the pages read do not say; it does not mean "no".
- Source tags: **[G]** G-code page, **[S4]/[S6]/[S8]** specification pages (D400/D600/D800), **[C]** control guide, **[T]** Termite guide, **[U]** Useful Commands page, **[IMG]** number or label read from a picture on the page (no text equivalent on the page — treat with more care).
- `<x>` = a value, `[ ]` = optional word. Reply text in `code` is the exact text shown on the page.

## 1. Source

Read on **2026-12-02**.

| Tag | URL | Page title | Note |
|---|---|---|---|
| [G] | https://docs.deltaxrobot.com/reference/gcodes/gc_xs_v4/ | Delta X S V4 — G-code reference | Read completely (44 command sections). |
| [S4] | https://docs.deltaxrobot.com/reference/specifications/delta_xs_v4/sp_v4_d400/ | Delta X S V4 D400 — Specifications | Read completely. |
| [S6] | https://docs.deltaxrobot.com/reference/specifications/delta_xs_v4/sp_v4_d600/ | Delta X S V4 D600 — Specifications | Read completely. |
| [S8] | https://docs.deltaxrobot.com/reference/specifications/delta_xs_v4/sp_v4_d800/ | Delta X S V4 D800 — Specifications | Read completely. |
| [C] | https://docs.deltaxrobot.com/tutorials/control_guides/control_delta_xs/ | Delta X S — Control guide | Short stub; links to [T] and to the V4/V5 references. |
| [T] | https://docs.deltaxrobot.com/tutorials/control_guides/termite/ | Control Delta X 3 and Delta X S with Termite | Linked from [C]; holds the connection steps. Read completely. |
| [U] | https://docs.deltaxrobot.com/reference/gcodes/useful_commands/ | Useful G-code commands | Linked from [T]; holds the text commands. Read completely. |

Pictures looked at for [IMG] facts: reach and safe-area drawings of each size, the V4 controller interface photo, the V4 input and output adapter pictures, and two Termite screenshots. The moving-base drawings (3/4/5-axis) were not transcribed.

## 2. Identity & specs

### Variants [S4][S6][S8]

| Item | D400 | D600 | D800 |
|---|---|---|---|
| Working space (text) | D = 400 mm, H = 200 mm | D = 600 mm, H = 211 mm | D = 800 mm, H = 300 mm |
| Reach drawing: top Ø / bottom Ø [IMG] | Ø400 / Ø320 | Ø600 / Ø440 | Ø800 / Ø640 |
| Reach drawing: height of the full-diameter part / total height [IMG] | 167 / 183 mm | 177 / 211 mm | 200 / 240 mm |
| Reach drawing: vertical distance from the top of the robot to the top of the working volume [IMG] | 568 mm | 618 mm | 728 mm |
| Safe-area drawing: safe-area Ø [IMG] | Ø660 | Ø750 | Ø940 |
| Mounting plate / hole pattern [IMG] | 250 × 250, holes 190 × 190, Ø8 | 262 × 262, holes 190 × 190, Ø8 | 270 × 270, holes 220 × 220, Ø8 |
| Max payload | 2 kg | 2 kg | 2 kg |
| Max speed | 3 m/s | 3 m/s | 3 m/s |
| Max acceleration | 50 m/s² | 50 m/s² | 50 m/s² |
| Repeatability | ±0.15 mm | ±0.15 mm | ±0.15 mm ("Pose repeatability") |
| Position accuracy | ±0.15 mm | ±0.15 mm | ±0.15 mm |
| Number of axes | 3/4/5 | 3/4/5 | 3/4/5 |
| Power supply | 24 VDC – 30 A | 24 VDC – 40 A | 24 VDC – 30 A |
| Weight | 25 kg | 27 kg | 25 kg |

The working volume in the drawings is a cylinder with a chamfered (conical) bottom that narrows to the smaller diameter. The drawings do not label which surfaces the vertical dimension is measured from, and do not give G-code Z values.

Common to all three sizes [S4][S6][S8]:

| Item | Value |
|---|---|
| Controller board | Delta X S Board (ARM Cortex-M7) |
| Communication | USB, UART, Ethernet, RS232, RS485 |
| Inputs | 4 analog, 8 digital |
| Outputs | 8 digital, 8 relay |
| Materials | Aluminium upper arms, base frame, moving base and motor mounts; carbon-fibre lower arms; 3D-printed PLA cover |
| End effectors | not stated (no end-effector commands on [G]) |
| Model string | `DELTA_XS_V4_D800` in the `Infor` example [U]; strings for D400/D600: not stated |
| Firmware / board version in example | `Firmware_version: V1.0`, `Main_board_version: V1.0` [U] |

### Axes [G]

| Axis | Exists | Unit | Range |
|---|---|---|---|
| X, Y, Z | yes | mm | not stated in G-code terms (see variants table; lower Z limit is user-set with `M207`) |
| W = axis 4 | optional, enabled with `M60 D1` | degree (rotary) or mm (linear), decided by the steps-per-unit setting | min/max set with `M60 Q`/`P` |
| U = axis 5 | optional, enabled with `M61 D1` | same rule | set with `M61` |
| V = axis 6 | optional, enabled with `M62 D1`. Written **V** in `G0/G1/G2/G3/M206`, but **R** in `G6`. | same rule | set with `M62` |
| Theta 1/2/3 (`G6`) | yes | degrees | not stated |

### I/O

| Kind | Indices | Value range | Source |
|---|---|---|---|
| Digital outputs | D0–D15 | on/off | [G]; output connector pins 1–16 [S4] |
| — of which relay | D0–D7 | relay contacts | [IMG] adapter board silk-screen |
| — of which NPN | D8–D15 | NPN (sinking) outputs | [IMG] adapter board silk-screen |
| PWM-capable outputs | P0, P1, P2, P3, P4, P8, P9, P10, P14, P15 | 0–255 (`M03`) or 0–65535 (`M04`) | [G] |
| Digital inputs | I0–I7 | 0 or 1 | [G][S4] |
| E-stop inputs | I8, I9 ("standard XS V4 E-stop inputs") | — | [G] |
| Analog inputs | A0–A3 | 0–4095 | [G][S4] |
| Home sensors | 3 (read with `HTs`) | 3 digits | [U] |

### Communication ports and connectors

| Port | Details | Source |
|---|---|---|
| USB | Type-B socket labelled USB. Serial at 115200 baud. | [IMG][T] |
| RS232 | DB9. Pin 2 = T1OUT, pin 3 = R1IN, pin 5 = GND. Opened with `M40`. | [S4][G] |
| RS485 | Terminals GND / A+ / B−. Opened with `M41`. | [IMG][G] |
| TTL | Terminals GND / TX / RX. Opened with `M42`. Voltage level: not stated. | [IMG][G] |
| Ethernet | RJ45 labelled ETHERNET. Enabled with `M50`. Default IP / port: not stated (examples: IP 192.168.1.5, port 8080). | [IMG][G] |
| INPUT connector | 15 pins: 1–8 = digital inputs 0–7; 9, 10 = GND; 11–14 = analog inputs 0–3; 15 = 24 VDC | [S4] |
| OUTPUT connector | 25 pins: 1–16 = digital outputs 0–15; 17–22 = GND; 23–25 = 24 VDC | [S4] |
| E-STOP connector | Two-terminal block labelled "A / B" | [IMG] |
| POWER | 24 VDC / GND | [IMG] |
| Motor connectors | THETA1, THETA2, THETA3, AXIS4, AXIS5, AXIS6 | [IMG] |
| Electrical levels | Digital inputs are drawn opto-isolated with 24 V switches/sensors; analog inputs are drawn with a "0–10V Signal". No voltage/current figures are given in text for V4. | [IMG] |

## 3. Transport & framing

| Item | Value | Source |
|---|---|---|
| USB serial format | 115200 baud, 8 data bits, 1 stop bit, no parity, no flow control | [T] |
| Terminator sent by the host | CR-LF (terminal set to "Append CR-LF"). Whether LF alone or CR alone is accepted: not stated. | [T] |
| Terminator on replies | not stated | — |
| Case | G/M words are shown in upper case. Text commands are mixed case and must be written "exactly as shown". Case-insensitivity: not stated. | [T] |
| Separators | One space between words in every example; a letter is followed directly by its value. No space after the colon in `Emergency:…`. | [G][T] |
| Leading zeros | Page uses `G0`/`G1`/`G01`, `G02`/`G03`, `G4`/`G04`, `G6`; M-codes `M03 M04 M05 M07 M08`. Whether `M3`, `M5`, `M7`, `M8` are accepted: not stated. | [G] |
| Comments | Examples show `; comment` after a command. Whether the firmware strips them: not stated. | [G] |
| Maximum line length | not stated | — |
| Several items on one line | Several D or P words (`M03 D0 D1 W1`, `M05 D2 D3`), several I/A words (`M07 I0 I3 A2`, `M08`). | [G] |
| How many commands before waiting | Guide: send one line, wait for `Ok`, then the next. **On RS485 this is mandatory**: wait for the reply to each command before sending the next, or communication fails. | [T][G] |
| Queueing | `G0`/`G1` add a move to a queue. Several moves can be sent ahead; `Emergency:Stop` does not guarantee the queue is cleared, and `Robot:QueueClear` is **not available** on XS V4. Queue depth: not stated. | [G][T] |
| Port numbers used by `M08 P` and `M100 C` | 0 = USB, 1 = RS232, 2 = RS485 (rejected for reports), 3 = TTL, 4 = Ethernet (RJ45) | [G] |
| Opening extra ports | `M40` (RS232), `M41` (RS485), `M42` (TTL): `A1` open / `A0` close, optional `B<baud>`. Ethernet: `M50 A1`. | [G] |
| Ethernet | "Server port" set with `M51` (example 8080). The XS pages do not say TCP or UDP explicitly. IP via `M53` (session only on V4). | [G] |
| Reply routing | The `G93` reply is **always sent on USB**, even if the command came in on another port. Auto reports go to the port chosen with `P`/`C` (USB at start-up). Routing of other replies: not stated. | [G] |

## 4. Handshake & identification

The text commands come from [U], which groups "Delta X 1 / Delta X 2 / Delta X S" together and does not separate V4 from V5.

| Command | Exact reply (example) | Notes | Source |
|---|---|---|---|
| `IsDelta` | `YesDelta` | Detection at 115200 baud. | [T][U] |
| `Infor` | 4 lines: `@IMWI Technology` / `Main_board_version: V1.0` / `Firmware_version: V1.0` / `Model: DELTA_XS_V4_D800` | Values are examples. | [U] |
| `IMEI` | `0004-0000-0000-0012` | No prefix (unlike X3). | [U] |
| `Position` | `X30.4 Y90 Z-800 W50 U90` | Format given for X1/X2/XS. **Unclear** — see section 10, item 1. | [U] |
| `PositionOffset` | `X0.5 Y1.2 Z-2.2` | "Position information related to the working offset"; exact meaning for XS not stated. | [U] |
| `Angle` | `X2.46 Y2.46 Z2.46` | Theta angles in degrees. | [U] |
| `HTs` | `111` | Three home-sensor states. | [U] |
| `M49` | Port configuration, multi-line (see section 6) | The reply differs between V4 (has `TTL`, `RJ45:` and `Port:` lines) and V5 (has a `USB1` line). | [G] |
| `DeltaState` | not listed for Delta X S (the page lists Delta X 2 and Delta X 3 only) | — | [U] |

## 5. Completion & errors

| Topic | What the pages say | Source |
|---|---|---|
| Success reply | `Ok` | [G][T] |
| When `Ok` is sent for `G28` | After homing finishes. | [T] |
| When `Ok` is sent for moves | Not stated outright. The guide says to send `Emergency:Stop` without waiting "for the current movement's Ok reply", which implies `Ok` arrives when the move completes. | [T] |
| `Ok` shown explicitly for | `M52`, `M53`, `M54` ("Response: Ok"); last line of the `M49` reply; `G90`/`G01` in the guide. | [G][T] |
| Commands that reply with data | `G93` (USB only), `M07`, `M49`, `M57`, `M220`, and the text queries in section 4. Only the `M49` example shows a trailing `Ok`; for the others it is not stated. | [G] |
| Error: reports on RS485 | `Unknown: This function cannot be used on RS485!` — for `M08 … P2` and `M100 … C2` | [G] |
| Error: missing required word | `Unknown:Gcode wrong!` — for `M203` without J, `M204` without A, `M205` without S | [G] |
| `M57` when Ethernet is unavailable | The reply says RJ45 is disabled, or the Ethernet hardware is missing, or the cable is unplugged. Exact texts: not stated. | [G] |
| `M207` below the workspace limit | "rejected"; text not stated | [G] |
| `M206` origin outside workspace / axis limits | must be inside; error text not stated | [G] |
| Other errors (unknown command, out of range, move outside workspace) | text not stated | — |
| Emergency replies | `Emergency:Stop` → `Delta:Stop`; `Emergency:Pause` → `Delta:Pause`; `Emergency:Resume` → `Delta:Resume`; `Emergency:Reset` → `Delta:Reset` then the controller restarts. | [T] |

Note the two error spellings differ: one has a space after `Unknown:`, the other does not.

## 6. Command reference

### 6.1 G/M commands (page order) [G]

| Command | Syntax | Parameters (unit, range, default) | Reply | Persisted? | Notes / restrictions |
|---|---|---|---|---|---|
| G0, G1 | `G1 [X<pos>] [Y<pos>] [Z<pos>] [W<angle>] [U<angle>] [V<angle>] [F<val>] [A<val>] [J<val>] [S<val>] [E<val>]` | X, Y, Z: mm. W, U, V: axis 4/5/6 position in that axis's unit (degree or mm). F: mm/s (max rate). A: mm/s². J: mm/s³. S: begin velocity mm/s. E: finish velocity mm/s. Ranges and defaults not stated. | `Ok` [T] | F/A/J/S/E modal (kept until changed); `M500` saves "motion parameters" | Linear move, added to the queue. Omitted motion words keep their current values. No difference between G0 and G1 is stated. |
| G2, G3 | `G02 I<offset> J<offset> [X<pos>] [Y<pos>] [W<angle>] [U<angle>] [V<angle>] [F<val>] [A<val>] [S<val>] [E<val>]` | I, J: mm, **both required** (even when zero), offsets from the arc start to the centre. X, Y: end point, mm. W/U/V: axis units. F, A, S, E as for G1. | not stated | F/A/S/E modal | **On XS V4: G2 = counter-clockwise, G3 = clockwise**, seen from +Z looking at the XY plane. Z does not change. J is the centre's Y offset, not jerk. "Use G90 absolute positioning for arc commands." "Keep the center's X coordinate nonzero for this implementation." |
| G4 | `G4 P<value>` | P: milliseconds. Range not stated. | not stated | n/a | Dwell. |
| G6 | `G6 [X<angle>] [Y<angle>] [Z<angle>] [W<pos>] [U<pos>] [R<pos>] [F<val>] [A<val>] [J<val>] [S<val>] [E<val>]` | X, Y, Z: Theta 1, 2, 3 in degrees. W, U: axis 4, 5. **R: axis 6** (not V). F/A/J/S/E: Cartesian mm/s, mm/s², mm/s³. | not stated | F/A/J/S/E modal | Joint-angle move. |
| G28 | `G28` | none | `Ok` after homing finishes [T] | n/a | Homes all axes toward their end stops. |
| G90 | `G90` | none | `Ok` [T] | not stated | Absolute mode. |
| G91 | `G91` | none | not stated | not stated | Relative mode: coordinates are relative to the last position. |
| G93 | `G93` | none | `<x>,<y>,<z>` in mm, two decimals, e.g. `0.00,0.00,-561.50`. **Always sent on USB.** | n/a | Auxiliary axes are not included. The Z value includes the robot's configured vertical reference offset: with a 188.5 mm offset and no user offset, G-code Z-750 reads back as -561.50. Use `M100` for positions in the G-code frame. |
| M03, M04 (digital) | `M03 D<x> W<state>` · `M04 D<x> W<state>` | x = 0…15. state: 1 = on, 0 = off. **W always required.** | not stated | not stated | Several outputs per line: `M03 D0 D1 W1`. |
| M03 (PWM, 8-bit) | `M03 P<x> W<y>` | x ∈ {0, 1, 2, 3, 4, 8, 9, 10, 14, 15}. y = 0–255. | not stated | not stated | — |
| M04 (PWM, 16-bit) | `M04 P<x> W<y>` | Same pins. y = 0–65535. | not stated | not stated | — |
| M05 | `M05 D<x>` · `M05 P<x>` | D x = 0…15. P x ∈ {0, 1, 2, 3, 4, 8, 9, 10, 14, 15}. | not stated | not stated | Output off / PWM to zero. Several per line. At least one D or P is needed; **bare `M05` does not turn everything off**. |
| M07 | `M07 I<x>` · `M07 A<x>` | I x = 0–7. A x = 0–3. | One line per input: `I<x> V<val>` (val 0 or 1), `A<x> V<val>` (val 0–4095) | n/a | Several channels per line, digital and analog mixed: `M07 I0 I3 A2`. |
| M08 | `M08 I<pin> [B<enable>] [P<port>]` · `M08 A<pin> [C<period_us>] [P<port>]` | I: 0–7. B: 1 enable, 0 disable; default 1. A: 0–3. C: period in **microseconds**; default 500000. P: 0 USB, 1 RS232, 3 TTL, 4 Ethernet. | Acknowledgement not stated. Reports: `I<x> V<val>`, `A<x> V<val>` | not stated | Digital inputs report on change, analog inputs on a timer. Start-up destination is USB. The chosen port must be open first. `P2` (RS485) → `Unknown: This function cannot be used on RS485!`. Minimum period and the C value that disables analog reports are "determined by the I/O board" — not stated. |
| M40 | `M40 A<x> [B<y>]` | A: 1 open, 0 close RS232. B: baud. Range/default not stated. | not stated | not stated | — |
| M41 | `M41 A<x> [B<y>]` | A: 1 open, 0 close RS485. B: baud. | not stated | not stated | On RS485 the host must wait for each reply before sending the next command. |
| M42 | `M42 A<x> [B<y>]` | A: 1 open, 0 close **TTL** port. B: baud. | not stated | not stated | — |
| M49 | `M49` | none | Seven lines: `USB:1 BAUD:115200` / `RS232:0 BAUD:115200` / `RS485:1 BAUD:115200` / `TTL:1 BAUD:115200` / `RJ45:1` / `Port:8080` / `Ok` | n/a | Values are examples of the current configuration, not defaults. |
| M50 | `M50 A<x>` | 1 = enable RJ45, 0 = disable | not stated | not stated | — |
| M51 | `M51 B<x>` | Ethernet server port. Range not stated. | not stated | not stated | Example `M51 B8080`. |
| M52 | `M52 A<x> B<y> C<z> D<t> E<u> F<v>` | Six MAC bytes in **decimal**, 0–255, all required | `Ok` | EEPROM, at once | `M52 A2 B23 C34 D45 E56 F67` = 02:17:22:2D:38:43. |
| M53 | `M53 A<x> B<y> C<z> D<t>` | Four IP octets, decimal 0–255, all required | `Ok` | **Session only**; not stored by `M500` | — |
| M54 | `M54 A<x> B<y> C<z> D<t>` | DNS address, four octets, all required | `Ok` | Session only; not stored by `M500` | — |
| M55 | `M55 A<x> B<y> C<z> D<t>` | Gateway address, four octets, all required | not stated | Session only; not stored by `M500` | — |
| M56 | `M56 A<x> B<y> C<z> D<t>` | Subnet mask, four octets, all required | not stated | Session only; not stored by `M500` | — |
| M57 | `M57` | none | `IP:<address>:<port>`, e.g. `IP:192.168.1.5:8080` | n/a | Active IP and server port. Needs `M50 A1` and a connected cable; otherwise an explanatory reply (text not stated). |
| M60 | `M60 [D<val>] [E<val>] [I<val>] [S<val>] [R<val>] [U<val>] [P<val>] [Q<val>] [H<val>] [A<val>] [J<val>] [F<val>]` | Axis 4. D: 1 enable / 0 disable axis. E: 1/0 end stop enabled. I: 1/0 end-stop logic inverted. S: homing speed (unit/s). R: back-off distance from the end stop during homing (unit). U: steps per unit. P: max position. Q: min position. H: home position. A: max acceleration (unit/s²). J: max jerk (unit/s³). F: max velocity (unit/s). Ranges/defaults not stated. | not stated | Needs `M500` to be stored | Unit = degree (rotary) or mm (linear), per the steps-per-unit setting. |
| M61 | same word list as M60 | Axis 5 | not stated | Needs `M500` | — |
| M62 | same word list as M60 | Axis 6 | not stated | Needs `M500` | — |
| M84 | `M84` | none | not stated | n/a | Disables the steppers. Effect on the position reference: not stated. No "enable steppers" command is documented. |
| M100 | `M100 [A<mode>] [B<time>] [C<port>]` | A: 0 off, 1 periodic while moving, 2 periodic while moving and idle. B: interval in ms, at least 10 (below 10 disables). C: 0 USB, 1 RS232, 3 TTL, 4 Ethernet. Defaults not stated. | Acknowledgement not stated. Reports: `Position:<x>,<y>,<z>[,<w>][,<u>][,<v>]` | not stated | Two decimals; enabled auxiliary axes appended in W, U, V order. G-code coordinate frame. `C2` (RS485) → `Unknown: This function cannot be used on RS485!`. Open the port first. |
| M203 | `M203 J<value>` | Jerk, mm/s³, required. Range not stated. | not stated; without J → `Unknown:Gcode wrong!` | modal; `M500` | Note the word is **J** (X3 uses S). |
| M204 | `M204 A<value>` | Acceleration, mm/s², required | not stated; without A → `Unknown:Gcode wrong!` | modal; `M500` | — |
| M205 | `M205 S<value>` | Start and end velocity, mm/s, required | not stated; without S → `Unknown:Gcode wrong!` | modal; `M500` | Sets both to the same value. |
| M206 | `M206 [X<value>] [Y<value>] [Z<value>] [W<value>] [U<value>] [V<value>]` | Origin offset: X/Y/Z mm; W/U/V axis units | not stated | not stated | Offset used by absolute moves. The origin must lie inside the workspace and axis limits. |
| M207 | `M207 Z<value>` | Lowest permitted Z, mm | not stated | EEPROM, at once | Below the workspace limit → rejected. Above the home Z → the extra limit is disabled. `M207` without Z → disables the limit. |
| M210 | `M210 [F<value>] [A<value>] [J<value>] [S<value>] [E<value>]` | Theta group (Cartesian): mm/s, mm/s², mm/s³, mm/s, mm/s | not stated | modal; `M500` | Omitted words keep their values. |
| M211 | `M211 [F<value>] [A<value>] [J<value>] [S<value>] [E<value>]` | Axis 4: unit/s, unit/s², unit/s³, unit/s, unit/s | not stated | modal; `M500` | Enable the axis with `M60` first; stay inside its configured limits. |
| M212 | same as M211 | Axis 5 | not stated | modal; `M500` | Enable the axis with `M61` first. |
| M213 | same as M211 | Axis 6 | not stated | modal; `M500` | — |
| M220 | `M220 [I<val>]` | 0 (default): Theta group. 1: axis 4. 2: axis 5. 3: axis 6. | I1 example: `WF:2000.00 WA:4000.00 WJ:800000.00 WS:30.00 WE:30.00`. I0 uses labels F, A, J, S, E; I2 uses the U prefix; I3 the V prefix. | n/a | Two decimals. The chosen auxiliary axis must be enabled (reply when it is not: not stated). |
| M500 | `M500` | none | not stated | — | Saves the current motion parameters and "supported configuration settings" to EEPROM. Does **not** store the `M53`–`M56` network values on XS V4. |
| M501 | `M501` | none | not stated | — | **Resets to firmware defaults and saves them to EEPROM at once** (overwrites what was saved; no `M500` needed). |
| M502 | `M502` | none | not stated | — | **Reloads the saved settings from EEPROM.** |
| M600 | `M600 A8 B9` | Fixed form: inputs I8 and I9 | not stated | EEPROM, at once | Enables emergency-stop monitoring on the standard XS V4 E-stop inputs. |
| M601 | `M601` | none | not stated | not stated | Disables the E-stop button. |

### 6.2 Text commands [U][T]

| Command | Syntax | Parameters | Reply | Persisted? | Notes / restrictions |
|---|---|---|---|---|---|
| IsDelta | `IsDelta` | none | `YesDelta` | n/a | — |
| Disconnect | `Disconnect` | none | not stated | n/a | End of a control session; the host still closes the port. |
| Position | `Position` | none | `X30.4 Y90 Z-800 W50 U90` (format listed for X1/X2/XS) | n/a | See section 10, item 1. |
| PositionOffset | `PositionOffset` | none | `X0.5 Y1.2 Z-2.2` | n/a | — |
| Angle | `Angle` | none | `X2.46 Y2.46 Z2.46` | n/a | — |
| HTs | `HTs` | none | `111` | n/a | — |
| IMEI | `IMEI` | none | `0004-0000-0000-0012` | n/a | — |
| Infor | `Infor` | none | four lines, see section 4 | n/a | — |
| Feedback | `Feedback: done` | text after the colon | shown as `set feedback string to 'done'` | not stated | Sets the completion text. The page shows a space after the colon and what looks like a description rather than a literal reply — exact syntax and reply are unclear. |
| Emergency:Stop | `Emergency:Stop` | none | `Delta:Stop` | n/a | Interrupts the current move. Send at once. Does **not** guarantee the queue is cleared. |
| Emergency:Pause | `Emergency:Pause` | none | `Delta:Pause` | n/a | Also interrupts the active path; not pause-and-continue. |
| Emergency:Resume | `Emergency:Resume` | none | `Delta:Resume` | n/a | Clears the software stop/pause state; queued commands may run; does not release a physical e-stop. |
| Emergency:Reset | `Emergency:Reset` | none | `Delta:Reset`, then restart | n/a | Controller restart; USB may drop. Then reconnect, `IsDelta`, `G28`, `G90`. |

`Robot:QueueClear` is **not available** on XS V4. If unsure what is still queued, restart the controller instead of resuming [T].

### 6.3 Examples (only where they clarify syntax) [G]

```
G01 F1500 A15000 J550000 S100 E100   ; parameters only
G01 X0 Y0 Z-750
G01 W90                              ; axis 4 only
G02 X20 Y50 I-30 J0 F200             ; from X50 Y20: 90 deg counter-clockwise around X20 Y20
G03 X50 Y20 I0 J-30 F200             ; 90 deg clockwise back
G4 P500
G6 X20 Y0 Z0 F200
M03 D0 W1          ; output 0 on        M03 D0 D1 W1   ; two outputs
M05 D0             ; output 0 off
M07 I0 I3 A2   ->  I0 V1 / I3 V0 / A2 V3946
M08 I3 B1 P0       ; report I3 changes on USB       M08 I3 B0   ; stop
M08 A2 C500000 P0  ; report A2 every 500 ms on USB
M40 A1 B115200
M51 B8080
M53 A192 B168 C1 D5
M57            ->  IP:192.168.1.5:8080
M60 D1 E1 I0 S30 R20 U8.333330 P180 Q-179 H2 A150000 J5000000 F2000
M100 A1 B200 C0    ; position every 200 ms while moving, on USB
M100 A2 B200 C0    ; also while idle
M100 A0 C0         ; stop
M203 J1200000
M205 S40
M206 X20 Y-10 Z-750 W0 U0
M207 Z-870
M210 F2000 A4000 J800000 S30 E30
M220 I1        ->  WF:2000.00 WA:4000.00 WJ:800000.00 WS:30.00 WE:30.00
M600 A8 B9
```

First-move sequence from the guide [T] (choose a Z that suits the robot size; Z-750 "is not a common working height for every XS model"):

```
IsDelta            -> YesDelta
Infor              -> (4 lines)
G28                -> Ok          (after homing)
Position           -> current position
G90                -> Ok
G01 X0 Y0 Z-750 F100 A1000 J10000 S0 E0   -> Ok
G01 X10            -> Ok
G01 X0             -> Ok
```

## 7. Modal state & defaults

| Item | Value | Source |
|---|---|---|
| Units | mm; axis 4/5/6 in degrees or mm; mm/s, mm/s², mm/s³; dwell in ms; `M08 C` in µs; `M100 B` in ms | [G] |
| Absolute/relative at power-up | not stated | — |
| Default F / A / J / S / E | not stated. Example values: F1500 A15000 J550000 S100 E100; `M210 F2000 A4000 J800000 S30 E30` | [G] |
| Motion parameters | Modal per group: Theta group (`G0/G1/G2/G3/G6` words, `M203/M204/M205/M210`), axis 4 (`M211`), axis 5 (`M212`), axis 6 (`M213`) | [G] |
| Auto-report destination at start-up | USB | [G] |
| `M08` defaults | B = 1; C = 500000 µs | [G] |
| Vertical reference offset | Exists and is added to the `G93` Z value (example 188.5 mm). Per-model value: not stated. | [G] |
| Saved to EEPROM at once | `M52` (MAC), `M207` (Z limit), `M600` (E-stop inputs) | [G] |
| Saved by `M500` | motion parameters and "supported configuration settings"; axis 4/5/6 configuration (`M60`–`M62`) needs `M500` | [G] |
| Never saved (session only) | `M53`–`M56` (IP, DNS, gateway, mask) | [G] |
| Persistence of `M40`–`M42`, `M50`, `M51`, `M206`, `M08`, `M100`, `M601`, `G90/G91` | not stated | — |
| `M500` | Save current settings to EEPROM | [G] |
| `M501` | Reset to firmware defaults **and write them to EEPROM** | [G] |
| `M502` | Reload the saved settings from EEPROM | [G] |

Note: `M501`/`M502` are the other way round compared with Marlin.

## 8. Unsolicited messages

| Message | Format | Trigger | Source |
|---|---|---|---|
| Digital input change | `I<x> V<val>` (val 0 or 1) | After `M08 I<x> [B1]`, on each change; sent to the port chosen with P | [G] |
| Analog input sample | `A<x> V<val>` (val 0–4095) | After `M08 A<x> [C<period_us>]`, at the requested period | [G] |
| Position report | `Position:<x>,<y>,<z>[,<w>][,<u>][,<v>]` (two decimals) | After `M100 A1` (while moving) or `A2` (always), every B ms, on port C | [G] |
| E-stop pressed / released notice | not stated | — | — |
| Boot text | not stated | — | — |

## 9. Differences

XS V5 vs XS V4:

| Topic | XS V4 | XS V5 |
|---|---|---|
| Arc direction | G2 = CCW, G3 = CW | G2 = CW, G3 = CCW |
| Arc caveats | "Use G90" for arcs; keep the centre's X non-zero | none stated |
| `G93` reply | X,Y,Z only; always on USB; Z includes the vertical reference offset | X,Y,Z plus enabled W,U,V; no USB-only or offset note |
| Digital outputs | D0–D15 | D0–D7 |
| PWM outputs | P ∈ {0,1,2,3,4,8,9,10,14,15} | P0–P7 |
| Digital inputs | I0–I7 (+ I8, I9 for E-stop) | I0–I5 (I4, I5 double as E-stop inputs) |
| Analog inputs | A0–A3 | A0, A1 |
| `M08 P` ports | 0 USB, 1 RS232, 3 TTL, 4 Ethernet; RS485 rejected | 0 USB0, 1 RS232, 2 RS485 (full-duplex only), 3 USB1; Ethernet not accepted |
| `M42` | opens the TTL port | opens the USB1 port |
| `M49` example | USB, RS232, RS485, TTL, `RJ45:`, `Port:`, `Ok` | USB, RS232, RS485, USB1 (four lines shown) |
| `M53`–`M56` | session only, not stored by `M500` | saved to EEPROM |
| `M57` reply | `IP:<address>:<port>` (active address; needs cable) | `IP:<address>` (configured address) |
| `M60`–`M62` | stored with `M500` | saved to EEPROM by the command itself |
| `M100 A1` | periodic while moving | while moving, plus a final report when the move completes |
| `M100 C` ports | 0 USB, 1 RS232, 3 TTL, 4 Ethernet | 0 USB0, 1 RS232, 3 USB1, 4 Ethernet |
| `M210` units | mm/s … (Cartesian) | written as unit/s … |
| `M600` | fixed `M600 A8 B9` | `M600 [A<pin>] [B<pin>]`, pins 0–5 (example A4 B5) |
| `Robot:QueueClear` | not available | available |
| Spec: axes | 3/4/5 | 3/4/5/6 |
| Spec: inputs / outputs | 4 analog + 8 digital in; 8 digital + 8 relay out | 2 analog + 4 digital in; 8 digital out |
| Spec: D800 working height | 300 mm | 240 mm |
| Controller ports | USB, RS232, Ethernet, TTL, RS485 (A+/B−) | USB0, USB1, RS232, RS485 (RX+/RX−/TX−/TX+) |

XS vs X3, where the pages make it obvious:

| Topic | X3 (fw < 2.0.0) | XS |
|---|---|---|
| Extra axes | W, U servo angles | W, U, V configurable axes 4/5/6 |
| `M60`/`M61`/`M62` | W limits+pulses / U limits+pulses / gripper range | axis 4 / 5 / 6 configuration |
| Jerk command | `M203 S<jerk>` | `M203 J<jerk>` |
| Digital output | `M03 D<n>` on, `M05 D<n>` off | `M03 D<n> W<1 or 0>`, `M05 D<n>` |
| End-effector commands (`M360`, `M03 S`, bare `M05`) | yes | none; bare `M05` selects nothing |
| Analog scale | 0–1023 | 0–4095 |
| `M08` analog interval | `C` in tenths of a millisecond | `C` in microseconds |
| Only on X3 | `M9`, `M43`, `M44`, `M58`, `M85`, `M360`, `M361`, `DeltaState` | — |
| Only on XS | — | `M40`, `M41`, `M42`, `M49`, `M100`, `M211`–`M213`, `M600`, `M601` |
| `M220 I1…I3` | axis/gripper configuration | movement parameters |
| `Position` reply | `x,y,z` | `X.. Y.. Z.. W.. U..` (per [U]) |
| `IMEI` reply | `IMEI:` prefix | no prefix |
| `Infor` first line | `@Delta X Robotics` | `@IMWI Technology` |
| `Emergency:Resume` reply | `Ok` | `Delta:Resume` |
| Feedback string | `FEEDBACK:<string>` | `Feedback: done` |
| Error prefix on the pages | `Error:` | `Unknown:` |
| F/A/J/S/E ranges | stated | not stated |
| Homing needed before XYZ moves | stated | not stated |
| Arc direction | G2 = CCW | V4: G2 = CCW (V5: G2 = CW) |
| Example Ethernet port | 8844 | 8080 |

## 10. Not stated / unclear

Things a simulator author needs that the pages do not give:

1. **`Position` reply format on XS.** [U] lists `X30.4 Y90 Z-800 W50 U90` for "Delta X 1 / Delta X 2 / Delta X S". A Termite screenshot on [T] (a test at Z-650, robot not named) shows a comma-separated reply with four values, read from the picture as roughly `3.00,-2.50,-577.00,0.00` [IMG, low resolution]. The two do not agree; confirm on hardware.
2. Whether `Ok` is sent when a move is accepted or when it finishes (only implied: when it finishes), and the queue depth.
3. Whether data replies (`G93`, `M07`, `M57`, `M220`, text queries) are followed by `Ok` (only the `M49` example shows one).
4. Reply to most set commands (`M03`–`M05`, `M08`, `M40`–`M42`, `M50`, `M51`, `M55`, `M56`, `M60`–`M62`, `M84`, `M100`, `M203`–`M207`, `M210`–`M213`, `M500`–`M502`, `M600`, `M601`).
5. Value ranges and defaults for F/A/J/S/E, for baud rates, for the Ethernet port, and for every `M60`-family word.
6. Factory-default IP, port, MAC; whether Ethernet and the extra serial ports are on by default; TCP vs UDP (only "server port" is said).
7. G-code Z of the home position and of the top/bottom of the workspace for each size; the per-model "vertical reference offset" (188.5 mm is given only as an example).
8. Error texts other than the two `Unknown:` strings; the three `M57` failure texts; what a move outside the workspace or below the `M207` limit returns.
9. `M08` analog: minimum period and the C value that turns reports off.
10. Exact `M220 I0` line (only the labels F, A, J, S, E are named) and the reply for a disabled axis.
11. Hardware E-stop behaviour: what is sent when the button is pressed or released, and how it interacts with `Emergency:Resume`.
12. Whether `G28` is required before moves; what `M84` does to the position reference; how to re-enable the motors.
13. What happens when an arc centre has X = 0 on V4, and when arcs are sent in G91.
14. `Feedback:` exact syntax and reply; whether `DeltaState` exists on XS.
15. Model strings for D400 and D600; `Infor` values for real V4 firmware.
16. Line terminator accepted/sent, case sensitivity, comment handling, maximum line length.
17. Persistence of `M40`–`M42`, `M50`, `M51`, `M206`, `M601`.

Inconsistencies on the pages:

- D400: text says "H = 200mm"; the reach drawing shows 183 mm total (167 mm full-diameter part) [IMG].
- D800: V4 page says "H = 300mm"; the reach drawing shows 240 mm total [IMG], and the V5 D800 page (same drawing) says "H = 240mm".
- "Number of axes 3/4/5" on the spec pages, but the G-code page documents axis 6 (`M62`, `M213`, word V) and the controller photo has an AXIS6 connector.
- "8 Digital Output, 8 Relay" on the spec pages, but "Pin 1~16: digital output pins (0~15)" and `M03 D` accepts 0–15. The adapter picture suggests D0–D7 are the relays and D8–D15 the NPN outputs.
- "8 Digital Input" (I0–I7), yet `M600 A8 B9` uses inputs I8 and I9.
- D600 is listed at 40 A / 27 kg, while both D400 and the larger D800 are 30 A / 25 kg.
- Axis 6 is the word `V` in `G0/G1/G2/G3/M206` but `R` in `G6`.
- Error spelling: "Unknown: This function cannot be used on RS485!" (space) vs "Unknown:Gcode wrong!" (no space).
- `M211` and `M212` say the axis must be enabled first; `M213` does not say so.
- `M57` returns address and port in one line, while `M49` reports the port on its own `Port:` line.
