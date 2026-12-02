# Delta X robots — text ("useful") commands and control tutorials

Rules for this file: every fact comes from the pages in section 1. "not stated" means the pages do not say it — nothing is filled in from other knowledge. `>>>` on the source pages marks a line sent by the robot. In exchanges below, `->` is host to robot and `<-` is robot to host.

## 1. Source

| Page | Title | Written for |
|---|---|---|
| https://docs.deltaxrobot.com/reference/gcodes/useful_commands/ | Useful G-code commands | Per-command "Model" tags: Delta X 1, Delta X 2, Delta X 3, Delta X S |
| https://docs.deltaxrobot.com/tutorials/control_guides/control_delta_x2_by_arduino/ | Control Delta X 2 with Arduino | Delta X 2 (UART header) |
| https://docs.deltaxrobot.com/tutorials/control_guides/termite/ | Control Delta X 3 and Delta X S with Termite | Delta X 3 (firmware < 2.0.0), Delta X S V4, Delta X S V5 only |

Read on 2026-12-02. All pages were read completely, including the wiring image of the Arduino tutorial. The GitHub project linked from the Arduino tutorial (`https://github.com/minhhieubkdn/DeltaX2_Arduino_Control/`) was not read.

Important scope notes:

- Delta X 2 Plus is not named in any model tag on the Useful commands page.
- The Termite guide does not cover Delta X 1, Delta X 2 or Delta X 2 Plus. Its serial settings and replies are recorded in section 5 as evidence for X3 / X S, not as facts about the other models.

## 2. Model coverage (as tagged on the Useful commands page)

| Command | X1 | X2 | X3 | X S | X2 Plus |
|---|---|---|---|---|---|
| `IsDelta` | yes | yes | yes | yes | not named |
| `Disconnect` | yes | yes | yes | yes | not named |
| `Position` | yes | yes | yes | yes | not named |
| `PositionOffset` | yes | yes | yes | yes | not named |
| `Angle` | yes | yes | yes | yes | not named |
| `HTs` | yes | yes | yes | yes | not named |
| `IMEI` | yes | yes | yes | yes | not named |
| `Infor` | yes | yes | yes | yes | not named |
| `DeltaState` | no | yes | yes | no | not named |
| Feedback string | no | yes, as `FEEDBACK:<custom_string>` (note only) | yes | yes | not named |
| `Emergency:<state>` | no | yes | yes | yes | not named |
| `TempState` / `Temp` | ambiguous | ambiguous | no | no | not named |
| `SSID:` / `PSWD:` / `IP` | yes | yes | no | no | not named |

## 3. Command reference (page order)

No command on this page takes G-code style parameters. Text is sent exactly as written. "Persisted?" is "—" for queries.

| Command | Syntax | Parameters | Reply | Persisted? | Notes / restrictions |
|---|---|---|---|---|---|
| Identify robot | `IsDelta` | none | `YesDelta` | — | Used to test whether a COM port is a Delta robot. Baud 115200. |
| Disconnect | `Disconnect` | none | not stated | — | Sent when ending a control session. X3: updates the connection state and indicator; the host must still close the COM port itself. Effect on other models: not stated. |
| Current position | `Position` | none | X1 / X2 / X S: `X30.4 Y90 Z-800 W50 U90`<br>X3: `31.00,43.00,-291.00` | — | X3: X,Y,Z in mm, two decimals, computed from emitted motor steps, in the base frame (ignores the `M206` working origin), no W/U; `G93` returns the same. X3 before homing: `Error:XYZ position is unknown; home with G28`. |
| Position offset | `PositionOffset` | none | X1 / X2 / X S: `X0.5 Y1.2 Z-2.2`<br>X3: `0.00,0.00,0.00` at the working origin | — | X3: XYZ relative to the working origin set by `M206`, mm, two decimals; equals `Position` when no working origin is enabled; needs `G28` first. X1 / X2 / X S meaning: only "related to the working offset". |
| Theta angles | `Angle` | none | X1 / X2 / X S: `X2.46 Y2.46 Z2.46`<br>X3: `2.46,2.46,2.46` | — | Degrees, the three upper arms. X3: two decimals; needs `G28` first. |
| Endstop states | `HTs` | none | `111` | — | State of the three home sensors. Digit order and polarity: not stated. |
| IMEI | `IMEI` | none | X1 / X2 / X S: `0004-0000-0000-0012`<br>X3: `IMEI:0002-0000-0001` | — | X3 adds the `IMEI:` prefix. |
| Robot information | `Infor` | none | Four lines, see section 3.1 | — | Model, mainboard version, firmware version. Samples exist only for X S and X3. |
| Active status | `DeltaState` | none | One word, e.g. `Free` | — | X2 values: `Free`, `Running`, `Wait`, `Almostdone`, `Done`. X3 values: `Free`, `Running`, `Wait`, `Executed`, `Done`, `Stop`, `SendConfirm`. Meanings: not stated. |
| Set feedback string | X S: `Feedback: done`<br>X3: `FEEDBACK:done`<br>X2: `FEEDBACK:<custom_string>` | The text after the colon. X3: 1–24 printable ASCII characters immediately after `FEEDBACK:` | X S: the page shows `set feedback string to 'done'` after `>>>` (literal reply or explanation: unclear)<br>X3: the new string, e.g. `done`<br>X2: not stated | X3: saved to EEPROM. Others: not stated | Changes the message the robot sends after executing a command. X3: send only while idle. |
| Emergency | `Emergency:<state>` | state: `Reset`, `Stop`, `Pause`, `Resume` | not stated on this page (X3 / X S replies: section 5.4) | — | X3 and X S V4/V5: exact spelling, no space after the colon. Stop and Pause interrupt the current move. Resume only clears the software stop/pause condition; it does not continue the interrupted path. Stop does not guarantee the queue is cleared. X2: tagged, no detail. |
| Hot-end temperature | `TempState`<br>`Temp` | none | `T:27.3` (`TempState`)<br>`T:28.2` (`Temp`) | — | Model tags in this section are ambiguous (see section 7). |
| Wi-Fi credentials | `SSID:<wifi_name>`<br>`PSWD:<wifi_password>` | Text after the colon | `Ok` after each line | not stated | X1 and X2. The robot must be switched to Wi-Fi mode (how: not stated). The robot returns its IP after a successful connection. |
| Query IP | `IP` | none | `IP:192.168.233.1` | — | X1 and X2. |

### 3.1 `Infor` samples

Delta X S:

```text
@IMWI Technology
Main_board_version: V1.0
Firmware_version: V1.0
Model: DELTA_XS_V4_D800
```

Delta X 3:

```text
@Delta X Robotics
Main_board_version: V1.02
Firmware_version: 1.08
Model: DELTA_X_3
```

Delta X 1 and Delta X 2: tagged as supported, sample output not shown.

### 3.2 Example exchanges shown on the page

```text
-> IsDelta
<- YesDelta

-> Position                 (X1 / X2 / X S)
<- X30.4 Y90 Z-800 W50 U90

-> Position                 (X3)
<- 31.00,43.00,-291.00

-> SSID:IMWI wifi           (X1 / X2)
<- Ok
-> PSWD:onlyuknow
<- Ok
<- IP:192.168.233.1

-> IP
<- IP:192.168.233.1
```

## 4. Arduino tutorial — Delta X 2 over the UART header

### 4.1 Wiring (from the diagram)

| Robot "Serial Port" pin | Connected to |
|---|---|
| RX | Arduino Pro Mini `TXO` (same net as the USB-TTL adapter's `RXD`) |
| TX | Arduino Pro Mini `RXI` (same net as the USB-TTL adapter's `TXD`) |
| GND | Arduino `GND`, USB-TTL `GND` |
| VCC | Arduino `VCC`, USB-TTL `5V` pin |

| Item | Value |
|---|---|
| Location of the port | Beside the main USB port on the robot body |
| Pin order as drawn | RX, TX, GND, VCC |
| Logic level | not stated in text; the diagram's VCC net includes the USB-TTL adapter's `5V` pin |
| Baud rate, frame format | not shown in the tutorial |
| Line terminator | not shown in the tutorial |
| Other parts | Push button between Arduino pin 2 and GND (read active-low), USB-TTL module (labelled HW-597) used to upload the sketch |
| Two circuits in the diagram | "Upload Sketch Circuit" (Arduino + USB-TTL) and "Execute Circuit" (Arduino + robot). Whether both may be connected at once: not stated |

### 4.2 Commands the sketch sends

Initialisation list, in order:

```gcode
G28
M203 S<feedrate>          ; integer
M204 A<accel>             ; integer
M205 S<begin_vel>
M360 E0
G01 X0 Y0 Z<z_safe>
```

Drawing list (built when the button is pressed):

```gcode
M03
G01 X<start_radius> Y0 Z<z_exe>
G02 X<x> Y0 I<i> J0       ; repeated; each arc is a half turn ending on the opposite side of its centre, end point moves outward by <step> each time
M05
G01 X0 Y0 Z<z_safe>
```

| Item | Value |
|---|---|
| How lines are transmitted, whether the sketch waits for a reply between lines | not shown (the sending function's body is not on the page) |
| Sketch-side storage | Two arrays of 20 strings (a limit of the example sketch, not a stated robot limit) |
| Numeric values (`feedrate`, `accel`, `begin_vel`, `z_safe`, `z_exe`, radii, step) | not shown |
| Safety note | Choose `z_safe` so the end effector cannot touch anything along its path; keep the spiral inside the robot's working range |
| Arc direction evidence | None: the half-turn arcs work with either sense of `G02` |

## 5. Termite guide — Delta X 3 and Delta X S only

Do not treat this section as a statement about Delta X 1, Delta X 2 or Delta X 2 Plus.

### 5.1 Serial settings

| Setting | Value |
|---|---|
| Baud rate | 115200 |
| Data bits | 8 |
| Stop bits | 1 |
| Parity | none |
| Flow control | none |
| Text sent by the host | Each line terminated with CR-LF (terminal option "Append CR-LF") |
| Line ending of robot replies | not stated |
| USB bridge seen in the screenshot | USB-SERIAL CH340 (name may differ) |
| Power | USB carries communication only; motion needs the robot's power supply |

### 5.2 Normal session

| Step | Send | Expected |
|---|---|---|
| 1 | `IsDelta` | `YesDelta` |
| 2 | `Infor` | Model and firmware lines |
| 3 | `G28` | Wait for homing to finish and for the completion reply, normally `Ok` |
| 4 | `Position` | X3: comma-separated XYZ |
| 5 | `G90` | Selects absolute mode; no motion |
| 6 | X3: `G01 X0 Y0 Z-360 F100 A1000 J10000 S0 E0`<br>X S: `G01 X0 Y0 Z-750 F100 A1000 J10000 S0 E0` | `Ok`. F 100 mm/s, A 1000 mm/s², J 10000 mm/s³, S and E 0; these stay in effect for later moves |
| 7 | `G01 X10`, then `G01 X0` | `Ok` after each |

Flow rule stated by the guide: send one line at a time and wait for `Ok` before the next line; do not paste a whole sequence at once. The screenshot also uses the short form `G1`.

### 5.3 Other facts

| Item | Value |
|---|---|
| Rejected movement command | The robot reports an error (text not given); check firmware reference, G90/G91 mode and workspace |
| No reply at all | Check connection, 115200 baud and the CR-LF option |
| Closing the port | Does not stop a move that is already executing. `Emergency:Stop` is not needed for a normal disconnect |
| X3 firmware above 2.0.0 | Reference not yet published; the guide follows the older X3 reference |

### 5.4 Emergency commands (X3, X S V4/V5)

| Command | Reply | Effect |
|---|---|---|
| `Emergency:Stop` | `Delta:Stop` | Interrupts movement. May be sent without waiting for the current move's `Ok`. Queued commands are not guaranteed to be cleared. |
| `Emergency:Pause` | `Delta:Pause` | Requests a pause; on this firmware it also interrupts the active path and cannot continue it. |
| `Emergency:Resume` | X S: `Delta:Resume`. X3: its configured completion reply, normally `Ok` | Clears the software stop/pause condition so commands run again. Does not restart the interrupted path, does not home, does not release a physical E-stop. Pending commands may execute. |
| `Emergency:Reset` | `Delta:Reset`, then the controller restarts | USB may drop. Afterwards: reconnect, `IsDelta`, `G28`, `G90`; unsaved settings are lost. |
| `Robot:QueueClear` | not stated | X S V5 only. Discards waiting G-code commands; does not stop an active move. Not in the X3 or X S V4 firmware covered. |

Recovery order given by the guide: fix the cause → release the physical E-stop if used → make sure no unwanted commands are pending (X S V5: `Robot:QueueClear`; X3 / X S V4: restart with `Emergency:Reset` if unsure) → `Emergency:Resume` → `G28` → `G90` → `Position` → send a fresh target. Exact spelling is required: no space after the colon.

## 6. Legacy-app assumptions checked against these pages

| Assumption | Result |
|---|---|
| 115200 baud | Confirmed (Useful commands page; Termite guide). |
| 8-N-1 | Stated only by the Termite guide (X3 / X S). Silent for X1 / X2 / X2 Plus. |
| Lines end in LF | Not confirmed. The only statement is CR-LF from the host, for X3 / X S. Silent for X1 / X2 / X2 Plus. |
| `IsDelta` → `YesDelta` | Confirmed for X1, X2, X3, X S. X2 Plus not named. |
| Success reply is `Ok` | Shown for `SSID:` / `PSWD:` (X1 / X2) and called the normal completion reply for X3 / X S. The reply is configurable (feedback string) on X2, X3 and X S. G-code pages for X1 / X2 / X2 Plus give no reply text. |
| Errors start with `Unknown:` | Silent. The only error text on any page read is the X3 line starting `Error:`. |
| `Position` replies comma-separated numbers | Contradicted for X1 / X2 / X S (`X30.4 Y90 Z-800 W50 U90`). Comma form is X3 only and always three values. Note: a Delta X 2 tested on 2026-12-03 answered in the comma form (`0.00,0.00,-238.00`), so the app accepts both forms on every robot. |

## 7. Not stated / unclear

Missing information a simulator author needs:

- Line terminator accepted and emitted by X1 / X2 / X2 Plus; line ending of replies on every model.
- Whether text queries are followed by a completion line, and the reply to `Disconnect`.
- Case sensitivity and tolerance for spaces (the feedback command is written with a space on X S and must have none on X3).
- Number formatting of X1 / X2 / X S replies: the samples mix `30.4`, `90` and `2.46`, so the decimal count is not fixed by the page. Which axes `Position` prints on robots without W/U.
- `HTs`: digit order, which value means triggered.
- `DeltaState`: meaning of each word, when each occurs, and how `Almostdone` / `Done` relate to the completion reply.
- X2 behaviour of `Emergency:<state>` (replies, queue handling) and of `FEEDBACK:` (default string, limits, persistence).
- `Infor` output for X1 and X2.
- Which of `Temp` / `TempState` belongs to which model.
- Wi-Fi: how to enter Wi-Fi mode, TCP/UDP port, whether `IP:<address>` is pushed automatically after `PSWD:` or only after sending `IP` (the syntax block lists `IP` as a third line, the example shows the address after a blank line), whether credentials are stored, failure reply.
- Whether any of this page applies to Delta X 2 Plus.
- UART header on X2: baud, logic level, whether it behaves exactly like the USB port.

Inconsistencies on the source pages:

- Temperature section: the model tags read "Delta X 2", then "Delta X 1", then "Delta X 2" around two code blocks (`TempState`, `Temp`). Reading tags as captions above each block gives `TempState` = X2 and `Temp` = X1; reading them as captions below (the style used elsewhere on the page) gives `TempState` = X1 and `Temp` = X2.
- The shared `Position` sample for X1 / X2 / X S contains W and U and a Z of -800, although X1 and X2 are 3/4-axis robots with a 200 mm workspace height.
- IMEI samples have four groups for X1 / X2 / X S and three groups for X3.
- Feedback section is tagged "Delta X 3, Delta X S" while a trailing note adds an X2 form; the X S sample has a space after the colon and its `>>>` line reads like a description rather than device output.
- Emergency section is tagged for X2 but all behavioural detail is limited to X3 and X S V4/V5.
- `Infor` is tagged for four models but sampled for two.
- Arduino tutorial: prerequisites list a USB-TTL module and the diagram wires it in parallel with the robot's UART lines; the page does not say the two must not be connected together.
