# deltax-sim — assumptions

The simulators are written from `docs/reference/devices/` (the maker's site as read on
2026-12-02), then the firmware review in the legacy repository, then product brief §6.1–6.2 —
in that order, as `docs/reference/devices/README.md` prescribes. No recorded transcript of
real hardware exists yet.

This file lists every behaviour that **none of those sources states**. Each one is the most
conservative plausible choice, is marked `// ASSUMPTION:` at the place in the code that
implements it, and should be replaced by a measurement on real hardware when one is
available. "Firmware review" below means the behaviour of the reviewed firmware build, which
the site does not confirm.

## Open conflicts between sources (selectable, not assumptions)

Where two sources disagree the simulator follows the site and offers the other reading as an
option appended to the model id, for example `delta-x-2?position=comma&m501=factory`.

| Option | Default | Other value | What it changes |
|---|---|---|---|
| `position` (Delta X 2) | `comma` — `0.00,0.00,-238.00` (firmware review; a real robot, 2026-12-03) | `lettered` — `X0 Y0 Z-238 W0` (site's form) | Reply form of `Position`, `PositionOffset`, `Angle` |
| `m501` | Delta X 2: `load` (site); Delta X 3: `factory` (site) | the other one | Whether `M501` loads the saved settings or restores factory settings; `M502` does the opposite |
| `ok` (Delta X 2) | `early` — `Ok` 50 ms before the move ends (timing review) | `end` | Same effect as sending `M504 E0` |
| `g2` (Delta X 2) | `cw` — `G2` clockwise (site) | `ccw` (firmware review) | Arc direction; `G3` is the opposite |
| `infor` (Delta X 2) | `silent` (firmware review has no such command; a real robot, 2026-12-03) | `reply` (site tags it as supported) | Whether `Infor` is answered |
| `position` (Delta X S) | `comma` — `0.00,0.00,-718.00`, like modern `G93` (Termite screenshot) | `lettered` — `X0 Y0 Z-718` (useful-commands page) | Reply form of `Position` and `PositionOffset` |
| `home` (Delta X 2 and 3) | the home pose of the drawing (−238.00, −303.66) | a Z in mm, `delta-x-3?home=-291.28` (a real Delta X 3 on V1.02, 2026-12-08) | Where the robot stands after `G28` |

Also worth knowing: the site's Delta X 3 page describes a stricter firmware than the reviewed
build although both call themselves 1.08 (`Error:` lines, the `Replace …` notice, replies only
to the port that asked). The simulator follows the site.

## All devices

| # | Assumption | Why |
|---|---|---|
| A1 | Replies end with CR-LF on TCP and on the pseudo-terminal. | No page states the terminator of replies. In-memory links carry lines without a terminator. |
| A2 | Robots do not accept `;` comments: a line with a comment is malformed. | The site shows comments only in listings; the firmware review says they are not supported. |
| A3 | A reply goes to the connection that sent the command. If that serial-class connection is gone, the reply goes to the newest serial-class connection (it is still the same port); a TCP client that left gets nothing. | Stated per port by the Delta X 3 page; nothing is stated about reconnects. |

## Delta X 3 (`delta-x-3`)

| # | Assumption | Why |
|---|---|---|
| R1 | After `Emergency:Reset` the controller restarts 100 ms later and needs 1.5 s to boot; lines sent meanwhile are lost. `Init Success!` is printed on the serial side when it is ready. | The banner is documented, the boot time is not. |
| R2 | A move whose peak speed would exceed 3000 mm/s is slowed down, and reports `Replace F… A… J… S… E…` before its `Ok`. | The site documents the notice; the real limit is the motor step rate, which is not documented. |
| R3 | Before homing, the arm rests with all three upper arms horizontal (the pose the site gives as X0 Y0 Z-360.46). | The power-on pose is not documented; XYZ queries are refused until `G28` anyway. |
| R4 | Error texts the site does not give are those of the reviewed firmware: `Error:XYZ position is unknown; home with G28 before moving.`, `Error:Invalid G-code parameter.`, `Error:Invalid XYZ target kinematics.`, `Unknown:DesiredPoint.Z is lower than the moving area!`, `Unknown:DesiredPoint.Z is upper than the moving area!`, `Unknown:DesiredPoint.XY is outside the moving area!`, `Unknown:DesiredPoint is outside the moving area!` followed by `Unknown:DesiredAngle is outside the moving area!`, `Unknown:Incorrect move point!`, `Unknown:ETHERNET not open!`, `Unknown:LostGcode!`. | The site gives only `Unknown:Gcode!` and the not-homed text of the queries. |
| R5 | A line longer than 80 characters is lost as a whole, without a reply. | The limit is from the firmware review; what the tail of such a line does on real hardware depends on timing. |
| R6 | `HTs` answers `111` while the arm rests on its home sensors (straight after `G28`) and `000` otherwise. | The polarity is not documented. |
| R7 | Text that is not a known command is ignored without a reply; an unknown `Key:value` line is answered `Unknown:Gcode!`. | Not documented. |
| R8 | `Address:<0–255>` answers in the form of the `Address` query (`Address: <n>`). | The setter's reply is not documented. |
| R9 | An arc is rejected when its end point is more than 0.5 mm off the circle given by start and centre; an arc without `I` or `J` is answered `Unknown:Gcode!`. | Tolerance and error are not documented. |
| R10 | A move shorter than the minimum distance (0.1 mm) is not executed and is answered at once. | The sources say such moves are skipped, not how they are answered. |
| R11 | `M06 D<n>` switches a digital output off, like `M05 D<n>`. | Firmware review only. |
| R12 | With Ethernet disabled, `M58` answers `Ethernet:Off` and `M57` answers `Unknown:ETHERNET not open!`. | The site shows only the enabled form. |
| R13 | A joint move (`G6`) is timed as a straight Cartesian move to the same pose. | The site only says its motion settings use Cartesian units. |

## Delta X 2 (`delta-x-2`)

| # | Assumption | Why |
|---|---|---|
| X1 | Default speed 600 mm/s. (Acceleration 7000 mm/s², begin/end speed 40 mm/s, the 900 mm/s and 30000 mm/s² limits and the 0.2 mm minimum move are from the timing review.) | The default speed is in no document. |
| X2 | Geometry of the simulated arm: 402 mm of Z travel below the base, 170 mm working radius, homing at 50°/s. (The home angle −33.472°, home pose Z-238.00, is the firmware review's, confirmed on a real robot.) | Not documented. (That the robot takes its power-on pose for the home pose, so `Position` is answered before `G28`, is from the timing review.) |
| X3 | Every G/M line the robot cannot use is answered `Unknown:Gcode!`; an unreachable target is answered `Unknown:DesiredPoint is outside the moving area!`; `M360` with an unknown tool is answered `Unknown:There is no End_Effector!`. | The site gives no error text for this robot; these are the reviewed firmware's strings. |
| X4 | `Emergency:Stop`, `Pause`, `Resume` and `Reset` answer `Delta:Stop`, `Delta:Pause`, `Delta:Resume` and `Delta:Reset`; while stopped or paused, G-code is answered with `Delta:Stop` / `Delta:Pause` and is not queued. | The site documents the commands but no replies for this robot. |
| X5 | `Infor` answers four lines in the Delta X 3 layout with `Main_board_version: V1.0`, `Firmware_version: 1.0`, `Model: DELTA_X_2`. | The site tags the command as supported and shows no sample. |
| X6 | `FEEDBACK:<text>` is stored and used from the next restart; the reply is the completion text in use now. | The site documents the command for the Delta X 3 only in detail. |
| X7 | A factory reset does not rewrite the saved settings. | Not documented. |
| X8 | The hot end reads 25 °C until a target is set and then reaches it at once; `M109` therefore does not wait. | No thermal behaviour is documented. |
| X9 | `G4` without a time does nothing and is not answered. | Not documented. |
| X10 | `G5` is run as a straight line to its end point; `G6` is timed as a straight move and ignores `P`. | Shape and timing are not documented. |
| X11 | The end point of an arc is not checked against the circle; the arc keeps its start radius and the robot ends on the requested point. | Not documented. |
| X12 | `G93` answers `x,y,z` with two decimals and no completion text. | The site gives the form `<xpos>,<ypos>,<zpos>` without a sample. |
| X13 | `M7 I<n>` reads a digital input and answers `I<n> V<0|1>` without completion text. | Used by the legacy app; not on the site. |
| X14 | Same as R1 (boot time), R5 (80 characters), R6 (`HTs`) and R10 (minimum move, here 0.2 mm). Unknown text, with or without a colon, is ignored. | See there. |

## Delta X S V5 (`delta-x-s-d400`, `delta-x-s-d600`, `delta-x-s-d800`)

The command reference is `docs/reference/devices/robot-xs-v5.md`. The V5 firmware review
covers queue clearing and position replies. Select a behavior with
`delta-x-s-d800?axes=4&firmware=legacy` or the same options on D400 and D600.

| Firmware option | G93 on the simulated link | Queue clear |
|---|---|---|
| `modern` (default) | Coordinates | `Robot:QueueClear` |
| `legacy` | No reply on this secondary link | `Robot:QueueClear` |
| `legacy-no-ethernet` | No reply on this secondary link | `Queue:Clear` |

All three answer `Position` on the requesting link. An unsupported queue spelling
returns `Unknown:Gcode!`. The two V0.99 variants deliberately share a version number.
The simulation models the wire behaviors involved in Home, not the entire firmware.

| # | Assumption | Why |
|---|---|---|
| S-1 | Z = 0 is the top of the robot. The working volume is the reach drawing: full diameter from 568 / 618 / 728 mm below it, down 167 / 177 / 200 mm, then narrowing to the bottom diameter at 183 / 211 / 240 mm (D400 / D600 / D800). The D400 uses the drawn 183 mm, not the text's 200 mm. | The pages give no G-code Z for the volume or for home. |
| S-2 | The home pose is X0 Y0, 10 mm above the volume (Z-558 / Z-608 / Z-718); between it and the volume the full radius applies. At power-on the arms rest there but the robot is not homed. | Not stated. |
| S-3 | Moves with a position word are refused with `Unknown:Robot is not homed!` until `G28`; a target outside the volume (or below the `M207` floor) with `Unknown:DesiredPoint is outside the moving area!`. Every other bad line gets `Unknown:Gcode wrong!`. | Only `Unknown:Gcode wrong!` (missing word) and the RS485 text are documented. |
| S-4 | `G28` takes the distance to home at 100 mm/s plus 0.5 s. | Not stated. |
| S-5 | Power-on motion values F1500 A15000 J550000 S100 E100 (the page's example), extra axes F2000 A4000 J800000 S30 E30 (the `M210` example). Speed above 3000 mm/s and acceleration above 50000 mm/s² run at those limits; jerk is stored but not modelled (trapezoid). F, A, J must be positive, S and E not negative. | No defaults or ranges are given. |
| S-6 | `Ok` when a move, homing or dwell ends; at once for settings. Data replies (`G93`, `M07`, `M49`, `M57`, `M220`, text queries) have no `Ok` after them. | Only implied by the guide; the `M49` example shows no `Ok`. |
| S-7 | G-code runs from a queue of 50 lines; a line that does not fit, or is longer than 80 characters, is lost without a reply. Text commands are answered at once. | Queue depth and line length are not stated (the other robots' values). |
| S-8 | `Emergency:Stop` and `Emergency:Pause` abort the move (no `Ok` for it) and keep the queue; G-code sent while stopped waits without a reply; `Emergency:Resume` runs the queue. `Robot:QueueClear` empties the queue, leaves a running move alone and answers `Ok`. | The queue-clear reply assumes the default acknowledgement. Handling of lines sent while stopped is not stated. |
| S-9 | `Emergency:Reset` restarts after 100 ms and boots for 1.5 s; lines sent meanwhile are lost, no boot text. After it: not homed, outputs off, reports off, saved settings loaded. | Not stated. |
| S-10 | `Infor` normally labels the model `DELTA_XS_V5_D400` / `_D600` / `_D800`. On D800 the legacy options use the V6 and V4 labels seen in those builds. `IMEI` gives the page's example. `HTs` is `111` right after homing and `000` once the arm moved. `Disconnect` and unknown text (`Feedback:` included) get no reply. | Only a V4 `Infor` sample exists. |
| S-11 | `Position` and modern `G93` are answered before homing too. `PositionOffset` is the position minus the `M206` origin. | Not stated. |
| S-12 | `M03`/`M04` drive either D or P outputs on one line, not both; with D, W must be 0 or 1. A bare `M05` is refused as malformed. `D` and `P` drive the same eight outputs (a PWM value above 0 counts as on). | The page says W is required and bare `M05` selects nothing. |
| S-13 | The I/O board answers `M07` at once. Reports (`M08`, `M100`) go to the connection that asked whatever port is named, and the port need not be opened first. RS485 is half duplex, so `M08 … P2` gets the RS485 error; `P4` and unknown ports get `Unknown:Gcode wrong!`. Analog reports run at most every 10 ms; `C0` stops them. | Port routing, duplex mode, minimum period and the stop value are not stated. |
| S-14 | `M100` without A keeps the mode; without B the interval is 100 ms. | Not stated. |
| S-15 | `M206` words left out keep their value. `M207` below the volume is refused with `Unknown:Gcode wrong!`; at or above home it switches the floor off. `M600` needs both A and B. | Texts and defaults are not stated. |
| S-16 | A W/U/V word for an axis that is not enabled is malformed; a newly enabled axis starts at its home position (`H`); `P`/`Q` limit it. The extra axes arrive together with the arms on one trapezoid. `M220 I1`–`I3` for a disabled axis is refused; `M220 I0` has no prefix (`F:… A:…`). | Not stated. |
| S-17 | An arc end point may be 0.5 mm off its circle; equal start and end make a full circle. | Not stated. |
| S-18 | Ports start closed at 115200 baud (USB0 always open); `M501` also restores the network, axis, `M207` and E-stop settings; `M501`/`M502` do not unhome. `M84` unhomes the robot. | Not stated. |

## Elbot (`elbot`)

Written from `docs/reference/devices/robot-elbot.md` only (itself read from the firmware's
behaviour; there is no site page).

| # | Assumption | Why |
|---|---|---|
| E-1 | At power-on the arm stands at its home angles (all 0°) with its drives on and nothing latched; there is nothing to home, so moves are accepted at once. | Not stated. |
| E-2 | A linear move is solved every 5 mm (or 2° of turn) along its path; a joint jumping more than 15° between two points makes it `Unknown:Linear move is unreachable or discontinuous!`, except joints 4 and 6 within 5° of a straight wrist. A target that has no solution within the joint limits is `Unknown:DesiredPoint is outside the moving area!`. | The page names the replies, not the rule. |
| E-3 | The tool runs one trapezoid over the longer of its travel (mm) and its turn (degrees) at F. Jerk is stored but not modelled. A joint move (`G07`) takes F as degrees/s of the joint that turns most. `G28` uses its own profile (8°/s, 100°/s², set with `M216`). Standalone simulation slows moves using a 180°/s estimate. | Timing approximation. |
| E-3a | Dry run checks the peak rate of each joint between adjacent path samples before starting a move. The joint limits default to 180, 180, 180, 250, 250 and 360°/s. Rates are estimates from linear interpolation between joint samples and the simulated speed profile. A faster change within one interval can be missed. | A real Elbot refused a move at its start for excessive J4 speed near a straight wrist. An average over the full move missed the peak. |
| E-4 | The queue holds 50 lines; a line that does not fit gets `Unknown:Queue full!`. | The depth is not stated. |
| E-5 | `Motion:Stop` stops at once (`Motion:Stopping`, `Motion:Stopped`); `Motion:Resume` does not continue the interrupted move. | Not stated. |
| E-6 | `M208` takes 1 s to answer `DriveFault:ResetOK`; the emergency latch stays as it was. A fault (`set_input("fault", node)`) sends `DriveFault:CODE=0x2310 NODE=<n> SW=0x1608` on the serial port. | The fault code and timing are not stated. |
| E-7 | `G93` answers the position line with nothing after it; `M216` without words answers only `HomeMotion:…`; `M209` answers `OK`. Unknown text and malformed lines get `Unknown:Gcode!`. | Partly stated. |
| E-8 | `M463` status words: `0x1637` (operation enabled), `0x1640` (switched off), `0x1608` (fault). | Example words are not given. |
| E-9 | The firmware jog moves the arm every 10 ms and settles at once: `Jog:STOP` answers `Jog:Stopping` and `Jog:Stopped USER` together. A tool jog that has no solution stops with `IK`, one whose joints would jump with `IK_JUMP`, a joint jog past its limit with `LIMIT`. The firmware's wrist assist is not simulated: from the straight wrist of the home pose a tool jog stops with `IK`. G and M codes sent during a jog wait until it has stopped. | The page names the replies and reasons, not the timing. |
| E-10 | `Emergency:Reset` restarts after 100 ms, boots for 1.5 s (lines lost meanwhile) and says `Init Success!`; the arm keeps its angles. | Not stated. |
| E-11 | Every link (serial or TCP) is the arm's USB port: unsolicited lines (`DriveFault:`, `Delta:EStop Pressing!`, `Init Success!`) go to all of them. | The simulator serves TCP for tests; the arm has one port. |
| E-12 | The joint buffer (`EBUF:`, `G120`, `src/ebuf.rs`) follows the arm's firmware, not the page: 2 banks of up to 6000 samples, blocks of up to 128, CRC-16/CCITT-FALSE, the firmware's replies, upload checks, Hermite reconstruction, the J4/J6 limits that always apply and the 2 ms drive cycle (500 Hz at most). The drives settle at once: `EBUF:FINISHED` comes with `EBUF:PATHDONE`. Joint dynamics limits stay at their power-on state (off), with no command to change them. | The page does not describe the joint buffer. |
| E-13 | `Motion:Stop` (and every other stop) purges both joint buffer banks, and `Motion:Resume` does not continue an interrupted playback (see E-5). A stop or `EBUF:CLEAR` drops a block in transfer with `Unknown:Exec binary aborted by safety purge!` (`Motion:Stop`: `Motion:UploadAborted`). | The firmware can resume a stopped playback; the simulator does not resume moves. |
| E-14 | On an in-memory link a block's bytes come on their own channel; a line sent while they are awaited is handled as a line, and bytes nobody announced are ignored. On TCP and pseudo-terminals the bytes follow the `EBUF:BLOCK` line in the stream, as on the arm. | The firmware reads every byte of its port as binary while a block is awaited. |
| E-15 | The ARC controller (`ARC:`, `src/robot_elbot/arc.rs`) follows the arm's firmware: commands, limits, states, `ARC:<EVENT> J<job>[ R<reason>]` events, `Unknown:<last error>` refusals, no `Ok` after any `ARC:` line and no answer to `ARC:HB`. The firmware checks it on every pass of its main loop; the simulator checks it after every line, input change and timer, which is the same as far as a host can see. A heartbeat is late once more than `L` ms have passed (at `L`+1 ms). | Timing below one millisecond cannot be seen in the firmware. |
| E-16 | The simulated USB port always asserts DTR (`R1` never faults `USB_DISCONNECTED`) and the 24 V supply is always ready (no `POWER_LOSS`). | The simulator has neither signal. |
| E-17 | The drives settle at once, so at the end of a path the lines are `EBUF:PATHDONE`, `ARC:ENDING`, `EBUF:FINISHED` at the same instant and `ARC:DONE` `E` ms later. On the arm `EBUF:FINISHED` waits for the encoders to settle, so with a short `E` it can come after `ARC:DONE`. | Settling is not simulated. |
| E-18 | Lines queued while the output ignites run as on the arm (the robot is not yet moving); if one is moving or jogging when the start delay ends, the start fails with `ARC:FAULT … REBUF_START_REJECTED` and no other line. Only `M05` on the managed output counts as forcing it off. | The firmware would start the bank over the move; not observed. |
| E-19 | The six simulated axes use 1,000 counts per degree, identical actual and target counts at rest, and identical saved and command origins. Mapping is off. `M433` returns a short block with fixed limits. `M437` and `M462` report illustrative limits and timing. | Synthetic values for diagnostic tests only. |

## X Conveyor / X Encoder board 2.1.1 (`x-conveyor`, `x-encoder`)

The two ids are one board. `x-conveyor`: the encoder sits on the belt this board drives.
`x-encoder`: the encoder sits on a belt moved by something else (`set_input("belt", mm/s)`).

| # | Assumption | Why |
|---|---|---|
| C1 | Factory settings: mode 0, 31.83 motor pulses/mm, acceleration 500 mm/s², position speed 50 mm/s, encoder mode 0 with scale 2 and 10.24 pulses/mm, no reversal, Ethernet disabled, address 1. | The site states only the 50 mm/s fallback; the other numbers are its example values. |
| C2 | `Reset`: the motor stops and the board stops listening as soon as the command is accepted; it answers again 600 ms later (100 ms until the restart, 500 ms to boot). Lines sent meanwhile are lost. | The site says "restart after about 100 ms" and nothing else. |
| C3 | After a restart, periodic position reports and every change report are off. | Stated only for `M331 T`. |
| C4 | Text that is not a known command (including G-code that is not an M-code) is ignored without a reply. | Only `Unknown:Gcode!` for unknown M-codes is documented. |
| C5 | A known M-code with a missing, malformed or out-of-range argument is ignored without a reply. | No error text is documented. |
| C6 | The 128-character limit of the serial port also applies to TCP. | "Limit for TCP: not stated". |
| C7 | `M315 P` answers `Ok`; the `M312` it interrupts never sends its own `Ok`. | "Not explicitly stated". |
| C8 | The `Ok` of an `M312` move that is cut short by a mode change, an `F4` input or a reset is never sent. | Not stated. |
| C9 | `M313 0` is ignored. | A zero speed could never finish a move. |
| C10 | `M319 V` is ignored unless the encoder is in mode 2. | The site says it "needs `M316 2`". |
| C11 | `M332` / `M333` with a function and no value store the value 0. | `V` is optional; its default is not stated. |
| C12 | The encoder is perfectly calibrated: `P0:` is the belt travel in mm whatever `M318 S` and `C` say. In encoder modes 2 and 3 the position reads 0. | Pulse-level behaviour and the reply in those modes are not stated. |
| C13 | In encoder mode 1 a one-shot `M317` counts as a report: the next value is the change since it. | Not stated. |
| C14 | The encoder counts up when the belt moves in the motor's positive direction with `M315 R0` and `M318 R0`. | The sign convention is not stated. |
| C15 | No DHCP server exists on the simulated network: with the address 0.0.0.0 the live address stays 0.0.0.0. The status text printed while Ethernet initialises is not sent. | The text is not given on the page. |
| C16 | Automatic reports go to the connection that enabled them. | "Which port receives reports: not stated". |

## Slider X (`slider-x`)

The page documents five commands and no reply, timing or start-up state at all.
`docs/reference/devices/README.md` decides that the simulator answers `Ok`.

| # | Assumption | Why |
|---|---|---|
| S1 | Speed 50 mm/s and acceleration 500 mm/s² at power-up; `M320` always homes at 50 mm/s. | "Default speed" is not defined. |
| S2 | The slider takes its power-up position for 0 and accepts `M322` without homing first. | Not stated. |
| S3 | Commands run in the order received. A move (`M320`, `M322`) is answered `Ok` when the slider arrives, everything else at once. Up to 50 commands wait behind a move; more are lost. | Not stated. |
| S4 | A target outside 0–300 mm is limited to the travel; a speed above 80 mm/s or an acceleration above 900 mm/s² is limited to the specification; a missing or non-positive value changes nothing. The command is answered `Ok` either way. | Ranges come from the specification page; the behaviour beyond them is not stated. |
| S5 | After `M323` the position is kept, and the next move switches the motor on again. | Not stated. |
| S6 | Anything but `M320`–`M324` is ignored without a reply (there is no handshake). | Not stated. |

## Not simulated

- Delta X 3: factory/calibration commands (`M400`…, `M420`/`M421`, `M600`/`M601`), the
  `IMEI:<text>` setter, real jerk-limited profiles (moves use a trapezoid with the planner's
  limits), servo axes beyond storing their settings.
- Delta X 2: `M08`, the shape of `G5`, heating over time, devices on the external port
  (`M310`–`M313`, `M320`–`M323`, `M330` are accepted and not answered, as when nothing is
  attached).
- X Conveyor / X Encoder: the Desktop Conveyor firmware 1.1.3, hold-to-repeat of `F1`/`F2`
  inputs, encoder button mode (`M316 3`), pulse quantisation, Ethernet status text.
- Slider X: nothing beyond the five documented commands exists to simulate.
- Delta X S: `G6` and `Angle` (the arm geometry is not published; both are refused with
  `Unknown:Not available in the simulator (no arm geometry)`), jerk, end stops and steps per
  unit of the extra axes, the hardware E-stop button, the Ethernet port, RS485 full duplex,
  the I/O-board delay of `M07`, the `Feedback:` command.
