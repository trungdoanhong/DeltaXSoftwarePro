# Delta X S V5 (D400 / D600 / D800) — protocol reference

Conventions used in this file:

- Only facts found on the source pages are written down. **"not stated"** means the pages read do not say; it does not mean "no".
- Source tags: **[G]** G-code page, **[S4]/[S6]/[S8]** specification pages (D400/D600/D800), **[C]** control guide, **[T]** Termite guide, **[U]** Useful Commands page, **[IMG]** number or label read from a picture on the page (no text equivalent on the page — treat with more care).
- `<x>` = a value, `[ ]` = optional word. Reply text in `code` is the exact text shown on the page.

## 1. Source

Read on **2026-12-02**.

| Tag | URL | Page title | Note |
|---|---|---|---|
| [G] | https://docs.deltaxrobot.com/reference/gcodes/gc_xs_v5/ | Delta X S V5 — G-code reference | Read completely (44 command sections). |
| [S4] | https://docs.deltaxrobot.com/reference/specifications/delta_xs_v5/sp_v5_d400/ | Delta X S V5 D400 — Specifications | Read completely. |
| [S6] | https://docs.deltaxrobot.com/reference/specifications/delta_xs_v5/sp_v5_d600/ | Delta X S V5 D600 — Specifications | Read completely. |
| [S8] | https://docs.deltaxrobot.com/reference/specifications/delta_xs_v5/sp_v5_d800/ | Delta X S V5 D800 — Specifications | Read completely. |
| [C] | https://docs.deltaxrobot.com/tutorials/control_guides/control_delta_xs/ | Delta X S — Control guide | Short stub; links to [T] and to the V4/V5 references. |
| [T] | https://docs.deltaxrobot.com/tutorials/control_guides/termite/ | Control Delta X 3 and Delta X S with Termite | Linked from [C]; holds the connection steps. Read completely. |
| [U] | https://docs.deltaxrobot.com/reference/gcodes/useful_commands/ | Useful G-code commands | Linked from [T]; holds the text commands. Read completely. |

Pictures looked at for [IMG] facts: reach and safe-area drawings of each size (the V5 pages reuse the same drawings as the V4 pages), the V5 controller interface drawing, and two Termite screenshots. The moving-base drawings and the V5 input/output wiring pictures were not transcribed. A separate "Delta X S V5 — I/O wiring guide" exists on the site and was **not** read.

## 2. Identity & specs

### Variants [S4][S6][S8]

| Item | D400 | D600 | D800 |
|---|---|---|---|
| Working space (text) | D = 400 mm, H = 200 mm | D = 600 mm, H = 211 mm | D = 800 mm, H = 240 mm |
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
| Number of axes | 3/4/5/6 | 3/4/5/6 | 3/4/5/6 |
| Power supply | 24 VDC – 30 A | 24 VDC – 40 A | 24 VDC – 30 A |
| Weight | 25 kg | 27 kg | 25 kg |

The working volume in the drawings is a cylinder with a chamfered (conical) bottom that narrows to the smaller diameter. The drawings do not label which surfaces the vertical dimension is measured from, and do not give G-code Z values.

Common to all three sizes [S4][S6][S8]:

| Item | Value |
|---|---|
| Controller board | Delta X S Board (ARM Cortex-M7) |
| Communication | USB, UART, Ethernet, RS232, RS485 |
| Inputs | 2 analog, 4 digital |
| Outputs | 8 digital |
| Materials | Aluminium upper arms, base frame, moving base and motor mounts; carbon-fibre lower arms; 3D-printed PLA cover |
| End effectors | not stated (no end-effector commands on [G]) |
| Model string | not stated for V5 (the only XS `Infor` example on [U] reads `Model: DELTA_XS_V4_D800`) |
| Firmware / board version | not stated for V5 |

### Axes [G]

| Axis | Exists | Unit | Range |
|---|---|---|---|
| X, Y, Z | yes | mm | not stated in G-code terms (see variants table; lower Z limit is user-set with `M207`) |
| W = axis 4 | optional, enabled with `M60 D1` | degree (rotary) or mm (linear), decided by the steps-per-unit setting | min/max set with `M60 Q`/`P` |
| U = axis 5 | optional, enabled with `M61 D1` | same rule | set with `M61` |
| V = axis 6 | optional, enabled with `M62 D1`. Written **V** in `G0/G1/G2/G3/M206`, but **R** in `G6`. | same rule | set with `M62` |
| Theta 1/2/3 (`G6`) | yes | degrees | not stated |

### I/O

| Kind | Indices | Value range / level | Source |
|---|---|---|---|
| Digital outputs | D0–D7 | on/off; 24 VDC, max 500 mA per pin | [G][S4] |
| PWM outputs | P0–P7 (same physical outputs as D0–D7: D or P picks digital or PWM control of that index) | 0–255 (`M03`) or 0–65535 (`M04`) | [G] |
| Digital inputs | I0–I3 on the INPUT connector; I4, I5 on the E-STOP connector (usable as ordinary inputs when the E-stop is not enabled) | 0 or 1; 24 VDC / 3 mA | [G][S4] |
| Analog inputs | A0, A1 | 0–10 VDC; raw 12-bit value 0–4095 | [G][S4] |
| Home sensors | 3 (read with `HTs`) | 3 digits | [U] |

### Communication ports and connectors

| Port | Details | Source |
|---|---|---|
| USB0 | USB; also the port used to update firmware. Reported as `USB` by `M49`. Serial at 115200 baud. | [S6][G][T] |
| USB1 | Second USB port, isolated from all other power supplies. Opened with `M42`. | [S6][G] |
| RS232 | DB9. Pin 2 = T1OUT, pin 3 = R1IN, pin 5 = GND. Opened with `M40`. | [S6][G] |
| RS485 | DB9. Pin 1 = RX+, 2 = RX−, 3 = TX−, 4 = TX+, 5 = GND. Opened with `M41`. Has a full-duplex and a half-duplex mode (how to choose: not stated). | [S6][G] |
| Ethernet | Listed under Communication, and `M50`–`M57` exist. No RJ45 socket is visible in the V5 interface drawing. Default IP / port: not stated (examples: IP 192.168.1.98, port 8080). | [S4][G][IMG] |
| INPUT connector (DB9 male adapter) | Pin 1 = I0, 2 = I1, 3 = I2, 4 = I3, 5 = GND, 6 = A0, 7 = A1, 8 = 24 V, 9 = GND | [S4][S8] |
| OUTPUT connector (DB15 male adapter) | Pins 1–8 = D0–D7. Pins 9–15: the three pages disagree (see section 10). | [S4][S6][S8] |
| E-STOP connector | Pin 1 = GND, 2 = I4 (IN4), 3 = I5 (IN5), 4 = 24 V | [S4][S6] |
| PWR | Round power connector | [IMG] |
| Front-panel indicators | "Run" (green) and "Power" (red) | [IMG] |

## 3. Transport & framing

| Item | Value | Source |
|---|---|---|
| USB serial format | 115200 baud, 8 data bits, 1 stop bit, no parity, no flow control | [T] |
| Terminator sent by the host | CR-LF (terminal set to "Append CR-LF"). Whether LF alone or CR alone is accepted: not stated. | [T] |
| Terminator on replies | not stated | — |
| Case | G/M words are shown in upper case. Text commands are mixed case and must be written "exactly as shown". Case-insensitivity: not stated. | [T] |
| Separators | One space between words in every example; a letter is followed directly by its value. No space after the colon in `Emergency:…`. | [G][T] |
| Leading zeros | Page uses `G0`/`G1`/`G01`, `G02`/`G03`, `G4`, `G6`; M-codes `M03 M04 M05 M07 M08`. Whether `M3`, `M5`, `M7`, `M8` are accepted: not stated. | [G] |
| Comments | Examples show `; comment` after a command. Whether the firmware strips them: not stated. | [G] |
| Maximum line length | not stated | — |
| Several items on one line | Several D and P words (`M03 D0 D1 W1`, `M05 D2 D3 P4`), several I/A words (`M07 I0 I3 A1`, `M08`). | [G] |
| How many commands before waiting | Guide: send one line, wait for `Ok`, then the next. **On RS485 this is mandatory**: wait for the reply to each command before sending the next, or communication fails. | [T][G] |
| Queueing | `G0`/`G1` add a move to a queue. Several moves can be sent ahead; `Emergency:Stop` does not guarantee the queue is cleared. **`Robot:QueueClear`** (V5 only) discards pending G-code commands. Queue depth: not stated. | [G][T] |
| Port numbers | 0 = USB0, 1 = RS232, 2 = RS485, 3 = USB1, 4 = Ethernet (RJ45). `M08 P` accepts 0, 1, 2 (full-duplex only), 3 — not 4. `M100 C` accepts 0, 1, 3, 4 — not 2. | [G] |
| Opening extra ports | `M40` (RS232), `M41` (RS485), `M42` (USB1): `A1` open / `A0` close, optional `B<baud>`. Ethernet: `M50 A1`. | [G] |
| Ethernet | "Ethernet port number" set with `M51` (example 8080). The XS pages do not say TCP or UDP explicitly. IP via `M53` (saved to EEPROM on V5). | [G] |
| Reply routing | Auto reports go to the port chosen with `P`/`C` (USB0 at start-up). Routing of other replies: not stated. | [G] |

## 4. Handshake & identification

The text commands come from [U], which groups "Delta X 1 / Delta X 2 / Delta X S" together and does not separate V4 from V5.

| Command | Exact reply (example) | Notes | Source |
|---|---|---|---|
| `IsDelta` | `YesDelta` | Detection at 115200 baud. | [T][U] |
| `Infor` | 4 lines: `@IMWI Technology` / `Main_board_version: V1.0` / `Firmware_version: V1.0` / `Model: DELTA_XS_V4_D800` | This is the only XS example and it is a V4 model. The V5 strings are not stated. | [U] |
| `IMEI` | `0004-0000-0000-0012` | No prefix (unlike X3). | [U] |
| `Position` | `X30.4 Y90 Z-800 W50 U90` | Format given for X1/X2/XS. **Unclear** — see section 10, item 1. | [U] |
| `PositionOffset` | `X0.5 Y1.2 Z-2.2` | "Position information related to the working offset"; exact meaning for XS not stated. | [U] |
| `Angle` | `X2.46 Y2.46 Z2.46` | Theta angles in degrees. | [U] |
| `HTs` | `111` | Three home-sensor states. | [U] |
| `M49` | Port configuration, four lines (see section 6) | The reply differs between V4 (has `TTL`, `RJ45:` and `Port:` lines) and V5 (has a `USB1` line). | [G] |
| `DeltaState` | not listed for Delta X S (the page lists Delta X 2 and Delta X 3 only) | — | [U] |

## 5. Completion & errors

| Topic | What the pages say | Source |
|---|---|---|
| Success reply | `Ok` | [G][T] |
| When `Ok` is sent for `G28` | After homing finishes. | [T] |
| When `Ok` is sent for moves | Not stated outright. The guide says to send `Emergency:Stop` without waiting "for the current movement's Ok reply", which implies `Ok` arrives when the move completes. | [T] |
| `Ok` stated explicitly for | `M03`/`M04` ("Each command returns Ok"), `M05`, each `M08` configuration command, `M52`, `M53`, `M54`; `G90`/`G01` in the guide. | [G][T] |
| Commands that reply with data | `G93`, `M07`, `M49`, `M57`, `M220`, and the text queries in section 4. Whether `Ok` follows: not stated (the V5 `M49` example shows no `Ok`). | [G] |
| `M07` timing | One reply line per selected input "when the I/O board replies" — the values come from a separate I/O board. Delay and behaviour if that board does not answer: not stated. | [G] |
| Error: reports on RS485 | `Unknown: This function cannot be used on RS485!` — for `M08 … P2` in half-duplex mode, and for `M100 … C2` | [G] |
| Error: missing required word | `Unknown:Gcode wrong!` — for `M203` without J, `M204` without A, `M205` without S | [G] |
| `M08 … P4` (Ethernet) | "not accepted"; reply text not stated | [G] |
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
| G2, G3 | `G02 I<offset> J<offset> [X<pos>] [Y<pos>] [W<angle>] [U<angle>] [V<angle>] [F<val>] [A<val>] [S<val>] [E<val>]` | I, J: mm, **both required** (even when zero), offsets from the arc start to the centre. X, Y: end point, mm. W/U/V: axis units. F, A, S, E as for G1. | not stated | F/A/S/E modal | **On XS V5: G2 = clockwise, G3 = counter-clockwise.** Arc in the XY plane; Z does not change. J is the centre's Y offset, not jerk. |
| G4 | `G4 P<value>` | P: milliseconds. Range not stated. | not stated | n/a | Dwell. |
| G6 | `G6 [X<angle>] [Y<angle>] [Z<angle>] [W<pos>] [U<pos>] [R<pos>] [F<val>] [A<val>] [J<val>] [S<val>] [E<val>]` | X, Y, Z: Theta 1, 2, 3 in degrees. W, U: axis 4, 5. **R: axis 6** (not V). F/A/J/S/E: Cartesian mm/s, mm/s², mm/s³. | not stated | F/A/J/S/E modal | Joint-angle move. |
| G28 | `G28` | none | `Ok` after homing finishes [T] | n/a | Homes all axes toward their end stops. |
| G90 | `G90` | none | `Ok` [T] | not stated | Absolute mode. |
| G91 | `G91` | none | not stated | not stated | Relative mode: coordinates are relative to the last position. |
| G93 | `G93` | none | `<x>,<y>,<z>[,<w>][,<u>][,<v>]`, two decimals. Examples: `0.00,0.00,-750.00`; with W enabled at 90°: `0.00,0.00,-750.00,90.00` | n/a | X/Y/Z in mm, then the positions of **enabled** W, U, V in that order (disabled axes left out). No leading `+`, no zero padding. |
| M03, M04 (digital) | `M03 D<pin> W<state>` · `M04 D<pin> W<state>` | pin = 0–7. state: `W1` on, `W0` off. **W always required.** | `Ok` | not stated | Several outputs per line: `M03 D1 D2 W1`. |
| M03 (PWM, 8-bit) | `M03 P<pin> W<value>` | pin = 0–7. value = 0–255. | `Ok` | not stated | — |
| M04 (PWM, 16-bit) | `M04 P<pin> W<value>` | pin = 0–7. value = 0–65535. | `Ok` | not stated | — |
| M05 | `M05 D<pin>` · `M05 P<pin>` | D pin = 0–7 (output off). P pin = 0–7 (PWM to zero). | `Ok` | not stated | Several per line, D and P mixed: `M05 D2 D3 P4`. At least one D or P is needed; **bare `M05` does not turn everything off**. |
| M07 | `M07 I<pin>` · `M07 A<pin>` · `M07 I<digital_pin> A<analog_pin>` | I pin = 0–5. A pin = 0 or 1. At least one input required. | One line per input: `I<pin> V<value>` (0 or 1), `A<pin> V<value>` (raw 12-bit, 0–4095) | n/a | Answers arrive "when the I/O board replies". Example: `M07 I0 I3 A1` → `I0 V1` / `I3 V0` / `A1 V2478`. |
| M08 | `M08 I<pin> [B<enable>] [P<port>]` · `M08 A<pin> [C<period_us>] [P<port>]` | I: 0–5. B: 1 enable, 0 disable; default 1. A: 0 or 1. C: period in **microseconds**; default 500000. P: 0 USB0, 1 RS232, 2 RS485, 3 USB1. | `Ok` for each configuration command. Reports: `I<pin> V<value>`, `A<pin> V<value>` | not stated | Digital inputs report on change, analog inputs on a timer. Start-up destination is USB0. The chosen port must be open first. `P2` needs full-duplex RS485; in half-duplex → `Unknown: This function cannot be used on RS485!`. `P4` (Ethernet) is not accepted. Inputs assigned to an enabled emergency stop do not produce ordinary reports. Minimum period and the C value that disables analog reports are set by the I/O-board firmware — not stated. |
| M40 | `M40 A<x> [B<y>]` | A: 1 open, 0 close RS232. B: baud. Range/default not stated. | not stated | not stated | — |
| M41 | `M41 A<x> [B<y>]` | A: 1 open, 0 close RS485. B: baud. | not stated | not stated | On RS485 the host must wait for each reply before sending the next command. |
| M42 | `M42 A<x> [B<y>]` | A: 1 open, 0 close **USB1** port. B: baud. | not stated | not stated | — |
| M49 | `M49` | none | Four lines: `USB:1 BAUD:115200` / `RS232:0 BAUD:115200` / `RS485:1 BAUD:115200` / `USB1:1 BAUD:115200` | n/a | USB0 is labelled `USB`. Values are examples of the current configuration, not defaults. No Ethernet lines and no `Ok` are shown. |
| M50 | `M50 A<x>` | 1 = enable RJ45, 0 = disable | not stated | not stated | — |
| M51 | `M51 B<x>` | Ethernet port number. Range not stated. | not stated | not stated | Example `M51 B8080`. |
| M52 | `M52 A<x> B<y> C<z> D<t> E<u> F<v>` | Six MAC bytes in **decimal**, 0–255, all required | `Ok` | EEPROM, at once | `M52 A2 B23 C34 D45 E56 F67` = 02:17:22:2D:38:43. |
| M53 | `M53 A<x> B<y> C<z> D<t>` | Four IP octets, decimal 0–255, all required | `Ok` | EEPROM, at once | Example `M53 A192 B168 C1 D98`. |
| M54 | `M54 A<x> B<y> C<z> D<t>` | DNS address, four octets, all required | `Ok` | EEPROM, at once | — |
| M55 | `M55 A<x> B<y> C<z> D<t>` | Gateway address, four octets, all required | not stated | EEPROM, at once | — |
| M56 | `M56 A<x> B<y> C<z> D<t>` | Subnet mask, four octets, all required | not stated | EEPROM, at once | — |
| M57 | `M57` | none | `IP:<address>`, e.g. `IP:192.168.1.98` | n/a | Returns the **configured** IP only (no port, unlike V4). |
| M60 | `M60 [D<val>] [E<val>] [I<val>] [S<val>] [R<val>] [U<val>] [P<val>] [Q<val>] [H<val>] [A<val>] [J<val>] [F<val>]` | Axis 4. D: 1 enable / 0 disable axis. E: 1/0 end stop enabled. I: 1/0 end-stop logic inverted. S: homing speed (unit/s). R: back-off distance from the end stop during homing (unit). U: steps per unit. P: max position. Q: min position. H: home position. A: max acceleration (unit/s²). J: max jerk (unit/s³). F: max velocity (unit/s). Ranges/defaults not stated. | not stated | EEPROM, at once | Unit = degree (rotary) or mm (linear), per the steps-per-unit setting. |
| M61 | same word list as M60 | Axis 5 | not stated | EEPROM, at once | — |
| M62 | same word list as M60 | Axis 6 | not stated | EEPROM, at once | — |
| M84 | `M84` | none | not stated | n/a | Disables the steppers. Effect on the position reference: not stated. No "enable steppers" command is documented. |
| M100 | `M100 [A<mode>] [B<time>] [C<port>]` | A: 0 off; 1 report while moving plus the final position when the move completes; 2 periodic while moving and idle. B: interval in ms, at least 10 (below 10 disables). C: 0 USB0, 1 RS232, 3 USB1, 4 Ethernet. Defaults not stated. | Acknowledgement not stated. Reports: `Position:<x>,<y>,<z>[,<w>][,<u>][,<v>]` | not stated | Two decimals; enabled auxiliary axes appended in W, U, V order. `C2` (RS485) → `Unknown: This function cannot be used on RS485!`. Open the port first. |
| M203 | `M203 J<value>` | Jerk, mm/s³, required. Range not stated. | not stated; without J → `Unknown:Gcode wrong!` | modal; `M500` | Note the word is **J** (X3 uses S). |
| M204 | `M204 A<value>` | Acceleration, mm/s², required | not stated; without A → `Unknown:Gcode wrong!` | modal; `M500` | — |
| M205 | `M205 S<value>` | Start and end velocity, mm/s, required | not stated; without S → `Unknown:Gcode wrong!` | modal; `M500` | Sets both to the same value. |
| M206 | `M206 [X<value>] [Y<value>] [Z<value>] [W<value>] [U<value>] [V<value>]` | Origin offset: X/Y/Z mm; W/U/V axis units | not stated | not stated | Offset used by absolute moves. The origin must lie inside the workspace and axis limits. |
| M207 | `M207 Z<value>` | Lowest permitted Z, mm | not stated | EEPROM, at once | Below the workspace limit → rejected. Above the home Z → the extra limit is disabled. `M207` without Z → disables the limit. |
| M210 | `M210 [F<value>] [A<value>] [J<value>] [S<value>] [E<value>]` | Theta group: speed, acceleration, jerk, start velocity, end velocity (the V5 page writes the units as unit/s, unit/s², unit/s³) | not stated | modal; `M500` | — |
| M211 | `M211 [F<value>] [A<value>] [J<value>] [S<value>] [E<value>]` | Axis 4: unit/s, unit/s², unit/s³, unit/s, unit/s | not stated | modal; `M500` | — |
| M212 | same as M211 | Axis 5 | not stated | modal; `M500` | — |
| M213 | same as M211 | Axis 6 | not stated | modal; `M500` | — |
| M220 | `M220 [I<val>]` | 0 (default): Theta group. 1: axis 4. 2: axis 5. 3: axis 6. | I1 example: `WF:2000.00 WA:4000.00 WJ:800000.00 WS:30.00 WE:30.00`. I0 uses labels F, A, J, S, E; I2 uses the U prefix; I3 the V prefix. | n/a | Two decimals. The chosen auxiliary axis must be enabled (reply when it is not: not stated). |
| M500 | `M500` | none | not stated | — | Saves the current motion parameters and "supported configuration settings" to EEPROM. |
| M501 | `M501` | none | not stated | — | **Resets to firmware defaults and saves them to EEPROM at once** (overwrites what was saved; no `M500` needed). |
| M502 | `M502` | none | not stated | — | **Reloads the saved settings from EEPROM.** |
| M600 | `M600 [A<pin>] [B<pin>]` | A: first digital input, 0–5. B: second digital input, 0–5. | not stated | EEPROM, at once | Enables emergency-stop monitoring on two inputs. Example `M600 A4 B5` (the E-STOP connector carries I4 and I5). |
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
| Robot:QueueClear | `Robot:QueueClear` | none | not stated | n/a | **XS V5 only.** Discards waiting G-code commands. Use after the robot has stopped and before `Emergency:Resume`. Does not stop a move that is running. |

### 6.3 Examples (only where they clarify syntax) [G]

```
G01 F1500 A15000 J550000 S100 E100   ; parameters only
G01 X0 Y0 Z-750
G01 W90                              ; axis 4 only
G02 X0 Y-50 I-50 J0 F200             ; from X50 Y0: 90 deg clockwise around X0 Y0
G03 X50 Y0 I0 J50 F200               ; 90 deg counter-clockwise back
G4 P500
G6 X20 Y0 Z0 F200
G93            ->  0.00,0.00,-750.00            (no auxiliary axis enabled)
G93            ->  0.00,0.00,-750.00,90.00      (W enabled, at 90)
M03 D0 W1          ; output 0 on        M03 D0 W0   ; output 0 off
M03 D1 D2 W1       ; two outputs on
M03 P3 W128        ; PWM 128/255        M04 P4 W32768   ; PWM 32768/65535
M05 D2 D3 P4
M07 I0 I3 A1   ->  I0 V1 / I3 V0 / A1 V2478
M08 I3 B1 P0       ; report I3 changes on USB0      M08 I3 B0   ; stop
M08 A1 C500000 P0  ; report A1 every 500 ms on USB0
M42 A1 B115200     ; open USB1
M51 B8080
M53 A192 B168 C1 D98
M57            ->  IP:192.168.1.98
M60 D1 E1 I0 S15 R5 U8.333 P178 Q0 H45 A4000 J900000 F2000
M100 A1 B200 C0    ; position every 200 ms while moving + final position, on USB0
M100 A2 B200 C0    ; also while idle
M100 A0 C0         ; stop
M203 J1200000
M205 S40
M206 X20 Y-10 Z-750 W0 U0 V0
M207 Z-870
M210 F2000 A4000 J800000 S30 E30
M220 I1        ->  WF:2000.00 WA:4000.00 WJ:800000.00 WS:30.00 WE:30.00
M600 A4 B5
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

Recovery after a stop, V5 [T]: `Emergency:Stop` → `Delta:Stop`; `Robot:QueueClear`; `Emergency:Resume` → `Delta:Resume`; `G28`; `G90`; `Position`; then a new target.

## 7. Modal state & defaults

| Item | Value | Source |
|---|---|---|
| Units | mm; axis 4/5/6 in degrees or mm; mm/s, mm/s², mm/s³; dwell in ms; `M08 C` in µs; `M100 B` in ms | [G] |
| Absolute/relative at power-up | not stated | — |
| Default F / A / J / S / E | not stated. Example values: F1500 A15000 J550000 S100 E100; `M210 F2000 A4000 J800000 S30 E30` | [G] |
| Motion parameters | Modal per group: Theta group (`G0/G1/G2/G3/G6` words, `M203/M204/M205/M210`), axis 4 (`M211`), axis 5 (`M212`), axis 6 (`M213`) | [G] |
| Auto-report destination at start-up | USB0 | [G] |
| `M08` defaults | B = 1; C = 500000 µs | [G] |
| Saved to EEPROM at once | `M52` (MAC), `M53`–`M56` (IP, DNS, gateway, mask), `M60`–`M62` (axis 4/5/6 configuration), `M207` (Z limit), `M600` (E-stop inputs) | [G] |
| Saved by `M500` | motion parameters and "supported configuration settings" | [G] |
| Persistence of `M40`–`M42`, `M50`, `M51`, `M206`, `M08`, `M100`, `M601`, `G90/G91` | not stated | — |
| `M500` | Save current settings to EEPROM | [G] |
| `M501` | Reset to firmware defaults **and write them to EEPROM** | [G] |
| `M502` | Reload the saved settings from EEPROM | [G] |

Note: `M501`/`M502` are the other way round compared with Marlin.

## 8. Unsolicited messages

| Message | Format | Trigger | Source |
|---|---|---|---|
| Digital input change | `I<pin> V<value>` (0 or 1) | After `M08 I<pin> [B1]`, on each change; sent to the port chosen with P. Not sent for inputs that serve an enabled E-stop. | [G] |
| Analog input sample | `A<pin> V<value>` (0–4095) | After `M08 A<pin> [C<period_us>]`, at the requested period | [G] |
| Position report | `Position:<x>,<y>,<z>[,<w>][,<u>][,<v>]` (two decimals) | After `M100 A1` (while moving, plus one final report at the end of the move) or `A2` (always), every B ms, on port C | [G] |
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
| `M211`/`M212` "enable the axis first" note | present | absent |
| `M600` | fixed `M600 A8 B9` | `M600 [A<pin>] [B<pin>]`, pins 0–5 (example A4 B5) |
| `Robot:QueueClear` | not available | available |
| "Each command returns Ok" stated for `M03`/`M04`/`M05`/`M08` | no | yes |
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
| Arc direction | G2 = CCW | V5: G2 = CW (V4: G2 = CCW) |
| Example Ethernet port | 8844 | 8080 |

## 10. Not stated / unclear

Things a simulator author needs that the pages do not give:

1. **`Position` reply format on XS.** [U] lists `X30.4 Y90 Z-800 W50 U90` for "Delta X 1 / Delta X 2 / Delta X S". A Termite screenshot on [T] (a test at Z-650, robot not named) shows a comma-separated reply with four values, read from the picture as roughly `3.00,-2.50,-577.00,0.00` [IMG, low resolution] — which looks like the V5 `G93` format with one auxiliary axis. The two do not agree; confirm on hardware.
2. `Infor` output of a V5 robot (model string, firmware version) — needed to tell V5 from V4. Only a V4 example exists.
3. Whether `Ok` is sent when a move is accepted or when it finishes (only implied: when it finishes), and the queue depth.
4. Whether data replies (`G93`, `M07`, `M49`, `M57`, `M220`, text queries) are followed by `Ok`.
5. Reply to `Robot:QueueClear`, and to most set commands (`M40`–`M42`, `M50`, `M51`, `M55`, `M56`, `M60`–`M62`, `M84`, `M100`, `M203`–`M207`, `M210`–`M213`, `M500`–`M502`, `M600`, `M601`).
6. Value ranges and defaults for F/A/J/S/E, for baud rates, for the Ethernet port, and for every `M60`-family word.
7. Factory-default IP, port, MAC; whether Ethernet and the extra ports are on by default; TCP vs UDP; where the Ethernet socket is (none in the interface drawing); how to read the Ethernet port back (`M49` and `M57` do not show it on V5).
8. G-code Z of the home position and of the top/bottom of the workspace for each size.
9. Error texts other than the two `Unknown:` strings; what `M08 … P4`, a move outside the workspace, or a move below the `M207` limit returns.
10. `M08` analog: minimum period and the C value that turns reports off. How the I/O board delay affects `M07` timing.
11. Exact `M220 I0` line (only the labels F, A, J, S, E are named) and the reply for a disabled axis.
12. Hardware E-stop behaviour: what is sent when the button is pressed or released, and how it interacts with `Emergency:Resume`; reply to `M600`/`M601`; what `M600` with a missing A or B does.
13. Whether `G28` is required before moves; what `M84` does to the position reference; how to re-enable the motors.
14. How RS485 full-duplex vs half-duplex is selected.
15. `Feedback:` exact syntax and reply; whether `DeltaState` exists on XS.
16. Line terminator accepted/sent, case sensitivity, comment handling, maximum line length.
17. Persistence of `M40`–`M42`, `M50`, `M51`, `M206`, `M601`.

Inconsistencies on the pages:

- OUTPUT connector pins 9–15 differ on each size page: D400 "Pin 9~11 - 24VDC … Pin 12~15 - GND"; D600 "Pin 9~15: GND"; D800 "Pin 9~12 - 24VDC … Pin 12~15 - GND" (pin 12 in both groups).
- Spec says "2 Analog Input, 4 Digital Input", while the G-code page takes digital inputs 0–5 (I4/I5 are the E-stop pins).
- Analog range is written "0-4096" on the spec pages and "0–4095" on the G-code page.
- D400: text says "H = 200mm"; the reach drawing shows 183 mm total (167 mm full-diameter part) [IMG].
- D800: this page says "H = 240mm" (matches the drawing); the V4 D800 page says "H = 300mm" with the same drawing.
- D600 is listed at 40 A / 27 kg, while both D400 and the larger D800 are 30 A / 25 kg.
- "Ethernet" and "UART" are listed under Communication, but the V5 interface drawing shows only USB0, USB1, RS232, RS485 (no RJ45, no TTL), and `M49` on V5 lists no Ethernet state.
- `M08` accepts RS485 (full-duplex) but not Ethernet; `M100` accepts Ethernet but rejects RS485 outright.
- Axis 6 is the word `V` in `G0/G1/G2/G3/M206` but `R` in `G6`.
- Error spelling: "Unknown: This function cannot be used on RS485!" (space) vs "Unknown:Gcode wrong!" (no space).
- `M210` units are written unit/s on V5 but mm/s on V4 and in `G0/G1`.
- [U] lists the XS text commands without separating V4 from V5, and its only XS `Infor` example is a V4 D800.
