# Elbot (six-axis arm, ELBOT-V1) — protocol reference

Conventions used in this file:

- Elbot has no page on docs.deltaxrobot.com yet. What is written here was read from the
  behaviour of the Elbot firmware and from the documents of the Elbot's own control software
  (AlphaX), both reference only.
- Source tags: **[FW]** the firmware's behaviour (default branch `Elbot`, read 2026-12-11, X S I/O rechecked 2026-12-22),
  **[AX]** the AlphaX control software's documents (read 2026-12-11), **[assumed]** a choice
  made here because neither says.
- **"not stated"** means the sources read do not say; it does not mean "no".
- `<x>` = a value, `[ ]` = optional word. Reply text in `code` is the exact text.

What was seen on a real Elbot is in the [hardware checklist](../../hardware-checklist.md). Every
line here should be checked against a recording.

## 1. Identity & specs

| Item | Value | Source |
|---|---|---|
| Model string (`Infor` → `Model:`) | `ELBOT-V1` | [FW] |
| Firmware version (`Infor` → `Firmware_version:`) | `1.00` | [FW] |
| Main board (`Infor` → `Main_board_version:`) | `V2.0` | [FW] |
| Axes | six revolute joints J1–J6, servo drives on a CAN bus | [FW] |
| Joint limits (degrees) | J1 −170…170, J2 −85…135, J3 −80…90, J4 −160…160, J5 −125…125, J6 −360…360 | [FW] defaults |
| Home angles | all joints 0° | [FW] defaults |
| Inputs and outputs | 10 digital inputs `I0`–`I9`, 4 analog inputs `A0`–`A3`, 8 digital outputs `D0`–`D7` (OUT1–OUT8, PNP or NPN for all eight), 2 analog outputs `P0`–`P1`. The flange has its own 2 digital inputs and 2 digital outputs | [FW] |

### Geometry [FW]

Denavit–Hartenberg parameters (standard form, lengths in mm, angles in degrees):

| Joint | a | d | α | θ offset | direction |
|---|---|---|---|---|---|
| 1 | 140 | 315 | 90 | 0 | +1 |
| 2 | 460 | 0 | 0 | 90 | +1 |
| 3 | 100 | 0 | 90 | 0 | +1 |
| 4 | 0 | 600 | −90 | 0 | +1 |
| 5 | 0 | 0 | −90 | 0 | +1 |
| 6 | 0 | −115 | 0 | 0 | −1 |

The joint angle in the chain is `direction × angle + offset`. The base frame is the chain's
frame turned +90° about Z; the tool frame is the last link's frame multiplied by
`[[0,−1,0],[−1,0,0],[0,0,−1]]`. Computed from these values, all joints at 0° put the tool
at **X0 Y855 Z875, W−90 U0 V0**: the upper arm stands up, the forearm and the tool point
along +Y, the tool's axis is horizontal. Z = 0 is the plane the base frame starts from
[assumed: the mounting face].

These are the firmware's compiled values. The firmware also has commands that change the
geometry and joint limits at run time (§4, settings); a robot set up differently differs.

### Orientation [FW]

`W`, `U`, `V` are the tool's orientation as rotations about the base X, Y and Z axes in
degrees, applied Z, then Y, then X: `R = Rz(V) · Ry(U) · Rx(W)`. `U` stays within −90…90.

## 2. Transport

| Item | Value | Source |
|---|---|---|
| Serial (USB) | 115200 baud, 8N1 | [FW] |
| Line end | `\n` (a `\r` before it is ignored) | [FW] |
| Longest line | 255 characters; a longer line is dropped with `Unknown:Line too long, dropped` | [FW] |
| Other ports | RS485 and Ethernet exist; not covered here | [FW] |

## 3. Handshake, completion and errors

| Item | Value | Source |
|---|---|---|
| Handshake | `IsElbot` → `YesElbot` | [FW] |
| Completion text | `Ok` (changeable with `Feedback:<text>`) | [FW] |
| When `Ok` comes for a move | when the move has finished | [FW] |
| Error lines | start with `Unknown:` | [FW] |
| Queue | G and M codes wait in the robot's queue and run in order; text commands (`Position`, `Emergency:…`, `Jog:…`, `Motion:…`) and `M463` are answered at once, also while a move runs | [FW] |

Lines that also mean a command failed, without the `Unknown:` prefix [FW]:

| Line | Meaning |
|---|---|
| `Delta:Robot is stopped or paused!` | a G code while the robot is stopped |
| `Delta:EStop Pressing!` | a G code while the emergency-stop button is pressed; also sent by itself when the button is pressed |
| `DriveEnable:FAIL`, `DriveEnable:UNCALIBRATED RUN=M209` | `M85` failed; the second means the Home reference was never saved |
| `DriveDisable:FAIL` | `M84` failed |
| `BrakeRelease:FAIL`, `BrakeLock:FAIL` | `M86` / `M87` failed |
| `DriveFault:ResetFail` | `M208` could not clear the drive fault |
| `EmergencyResumeFail:…` | `Emergency:Resume` failed |
| `Jog:Rejected <reason>` | a jog was not started |

## 4. Commands

### Motion [FW]

| Command | Reply | Meaning |
|---|---|---|
| `G00` / `G01 [X] [Y] [Z] [W] [U] [V] [F] [A] [J] [S] [E]` | `Ok` when done | Move the tool to a pose (mm, degrees) along a straight line. `G00` is the same command [assumed: the firmware plans the two a little differently; not stated how]. Axes left out keep their value (absolute mode) or do not move (relative mode). F, A, J, S, E set the motion values for this and later moves. |
| `G02` / `G03 I<mm> J<mm> [X] [Y] [W] [U] [V] [F] [A] [S] [E]` | `Ok` when done | Arc in the XY plane; I and J (both required) are the offsets from the start to the centre. G02 is clockwise seen from above, G03 counter-clockwise; Z does not change. The end must lie on the circle within 0.4 mm (`Unknown:Incorrect move point!`); an end within 0.2 mm of the start is a full circle. |
| `G04 P<ms>` | `Ok` after the wait | Wait (0 to 86 400 000 ms). |
| `G06 [X] [Y] [Z] [W] [U] [R]` | `Ok` when done | Go to the pose of these joint angles (J1–J6 in degrees; J6 is `R`) along a straight tool path. |
| `G07 [X] [Y] [Z] [W] [U] [R] [F] [A] [J] [S] [E]` | `Ok` when done | Joint move: every joint to its angle, all arriving together. Joints left out keep their angle. Send `G90` first when the mode may be relative. |
| `G28` | `Ok` when done | Move every joint to its Home angle (0°). This is not a search for switches: the drives know where they are. Its own speed profile is set with `M216`. |
| `G90` / `G91` | `Ok` | Absolute / relative coordinates. |
| `G93` | the position line | Same as `Position`. |
| `M210 [F] [A] [J] [S] [E]` | `Ok` | Set the motion values without moving. |
| `M216 [F] [A] [J] [S] [E]` | `Ok`; bare `M216` answers `HomeMotion:F.. A.. J.. S.. E..` | The speed profile of `G28`, in joint degrees/s, /s², /s³. |

Motion values [FW]: F (mm/s) above 0 and at most 4000; A (mm/s²) above 0 and at most
60 000; J (mm/s³) above 0 and at most 6 000 000; S and E (mm/s) from 0 to F. Out of range:
`Unknown:Motion parameters require finite F/A/J > 0 and 0 <= Vs/Ve <= F`. Power-on values:
F100 A100 J5000 S0 E0. The AlphaX software's own defaults are F50 A800 J255000 S0 E0 [AX].
A move shorter than 0.2 mm is not made [FW].

A target that cannot be reached (outside the arm's reach or a joint limit) is refused before
anything moves: `Unknown:DesiredPoint is outside the moving area!` or
`Unknown:Linear move is unreachable or discontinuous!` [FW]. Moves are refused with
`Unknown:Motors disabled` while the drives are off and `Unknown:24V power source is not ready`
without motor power [FW].

### Text queries [FW]

| Command | Reply |
|---|---|
| `IsElbot` | `YesElbot` |
| `Infor` | four lines: `@Delta X Robotics`, `Main_board_version: V2.0`, `Firmware_version: 1.00`, `Model: ELBOT-V1` |
| `Position` | `x,y,z,w,u,v`, each with a sign and three decimals (`+000.000,+855.000,+875.000,-090.000,+000.000,+000.000`), read from the drives; `Unknown:Read actual position failed!` when they cannot be read |
| `Angle` | `j1,j2,j3,j4,j5,j6` in degrees, three decimals |
| `State` | `State:j1,…,j6;x,y,z,w,u,v` (four decimals) |
| `FirmwareVersion` | `FirmwareVersion:1.00` |
| `ROBOTMODEL` | `MODEL:ELBOT-V1` |
| `IMEI` | `IMEI:<text>` |

### Stop and resume [FW]

| Command | Reply | Meaning |
|---|---|---|
| `Emergency:Stop` | `Delta:Stop` | Quick stop of every drive; the queue is emptied; the robot stays stopped (the stop latch) until `Emergency:Resume`. |
| `Emergency:Pause` | `Delta:Pause` | The same as `Emergency:Stop`. |
| `Emergency:Resume` | `Delta:Resume`, or `Unknown:Emergency resume failed; robot remains stopped` | Leaves the stop latch: the drives take the pose they are in. Fails when the robot is not in its stop latch, the emergency-stop button is pressed, a drive is faulted or a jog runs. |
| `Emergency:Reset` | `Delta:Reset` | Restarts the controller. |
| `Motion:Stop` | `Motion:Stopping`, then `Motion:Stopped` | A controlled stop of the current move that can be resumed; the queue is emptied. |
| `Motion:Resume` | `Motion:Resumed`, or `Unknown:Motion resume blocked…` | Continues after `Motion:Stop`. |
| `Robot:QueueClear` | `Ok` | Empties the queue. |

After power-on the robot is stopped when it could not read its pose from the drives
(`Warning: failed to read initial pose from drive, using defaults`); otherwise it says
`Init Success!` [FW].

### Drives [FW]

| Command | Reply | Meaning |
|---|---|---|
| `M85` | `Ok`, or a `DriveEnable:` line | Switch the drives on at the pose they are in. Refused while the stop latch is set (use `Emergency:Resume`). |
| `M84` | `Ok`, or `DriveDisable:FAIL` | Switch the drives off. **The arm loses its holding torque and can fall.** The robot then refuses moves until `M85`. Refused while stopped or faulted. |
| `M86` / `M87` | `Ok`, or `BrakeRelease:FAIL` / `BrakeLock:FAIL` | Release / lock the brakes. |
| `M208` | `DriveFault:None`, `DriveFault:ResetOK` or `DriveFault:ResetFail` | Clear a drive fault (takes up to about 8 s). |
| `M209` | `OK` | Save the pose the arm is in now as its Home reference (all joints 0°). Nothing moves. Changes what every taught point means. |
| `M211` | `T1:..,T2:..,…,T6:..` | Saved Home offsets in encoder counts. |
| `M212` / `M213` | `T1:..,T2:..,…,T6:..` | Actual motor positions / drive targets in counts. A failed read identifies the affected axis. |
| `M214` | `C1:..,C2:..,…,C6:..` or `CommandOrigin:UNCALIBRATED` | Command origins in counts or an indication that they have not been calibrated. |
| `M431` | `Map:ON`, `Map:OFF` or `Map:UNAVAILABLE` | Coordinate mapping status. |
| `M433` | `KinematicFrames:BEGIN` through `KinematicFrames:END` | Kinematic frames, joint directions and limits. |
| `M437` | `JointDynamics:E.. V.. A..` | Joint limit enforcement, speed and acceleration limits. |
| `M462` | `DriveMode=…` then `PlannerTiming:…` or `Timing:…` | Drive and timing diagnostics. |
| `M463` | `MotorState:axes=6 status_words=[…] valid=[…] fault=<0/1> maintenance_disabled=<0/1> config_pending=<0/1> estop_latched=<0/1> estop_pressed=<0/1> motion_stop=<0/1> robot_stop=<0/1> busy=<0/1>`, possibly after `MotorDiag:` lines | The drives' state. Answered at once, also while stopped, and changes nothing. A drive is on when its status word, masked with `0x6F`, is `0x27`. `maintenance_disabled=1` after `M84`. |

### Read diagnostics during a fault on Elbot X S

In the desktop **Console**, select the Elbot, open **Diagnostics**, choose a
command and press **Read**. Start with `M463` for drive and stop signals.
You can also read `Angle`, `Position`, `M211`–`M214`, `M216`, `M431`, `M433`,
`M437` and `M462` while stopped. These reads leave the stop and the Console
draft in place. No command is retried. If the link is quarantined after a
timeout, check the connection and use **Reconnect** in the fault banner.

Bare `M216` returns the Home speed profile. Adding a parameter makes it a
settings change. Resolve the cause of the fault and check the work area
before clearing a fault. A cell reset does not clear a drive fault.
Only after recovery, review and send any intended change explicitly.
Read back the setting with the bare command.

### Set Home in Delta X Software Pro

In **Control → Diagnostics → Set Home (M209)**, check the selected Elbot and
whether it is simulated. **Read angles** asks for the six joint angles.
The display shows the last readings. After power loss, verify the actual
mechanical reference marks independently. Neither the reported angles nor
the 3D view establishes physical alignment.

**Save current pose as Home…** opens a review. Confirm only if all six
joints are stationary at the intended reference. **Save Elbot Home** sends
one `M209`. Cancel to leave the reference unchanged. The review expires after
30 seconds. A stop or a change in the reported pose invalidates the review.

An `OK` acknowledges the new reference. This does not run `G28`, so the app
can still show **Needs Home**. Verify the new reference and every taught
point before running a program. If there is no acknowledgement, check the
Console and the robot state before considering another write.

### Inputs and outputs [FW]

On the X S controller, T0 is the default. I0–I7 correspond to IN1–IN8.
I8 and I9 are the default emergency-stop pair. A0 and A1 read AI1 and AI2.
A2 and A3 report raw current and temperature readings. T1 selects the tool
flange. For example, `M07 I0 I1 T1` reads TI0 and TI1. D0 on the flange
is independent of the controller's D0.

P0 and P1 use the PWM command syntax to set analog levels through a
12-bit DAC. There is no pulse frequency setting. An 8-bit value selects
the DAC code W × 16 (0–4080). A 16-bit value selects the integer part of
W × 4095 / 65535 (0–4095). An acknowledgement confirms the command only.
The Control panel shows the last acknowledged setting for each output.

| Command | Reply | Meaning |
|---|---|---|
| `M03 D<0-7>… [W<0-255>] [T<0/1>]` | `Ok` | Output on (`W1`, the default) or off (`W0`). `T1` addresses the tool's outputs (D0–D1, W 0 or 1). |
| `M03 P<0-1>… W<0-255>` | `Ok` | Set an analog level using an 8-bit integer. W defaults to 1 if omitted. |
| `M04 P<0-1>… W<0-65535>` | `Ok` | Set an analog level using a 16-bit integer. W is required. |
| `M05 D<0-7>… [T<0/1>]` | `Ok` | Digital output off. T1 accepts D0 or D1 only. |
| `M05 P<0-1>…` | `Ok` | Reset only the selected analog levels to zero. |
| `M05 U<0-7> [T<0/1>]` | `Ok` | Reset the digital output and any analog output at the same index. T1 accepts only U0 or U1 and resets just the flange output. |
| `M07 I<n>… A<n>… [T<0/1>]` | one line per input, `I<n> V<0/1>`, `A<n> V<value>` or `TI<n> V<0/1>`, without `Ok` | Digital first, then analog, in ascending order. T1 accepts I0 and I1 only. |
| `M08 I<n> [B<0/1>] [T<0/1>]` | `Ok` | Enable or disable digital change reports. T1 reports TI0 or TI1. |
| `M11 P<1/2>` | `DO MODE ALL:<1/2> SAFE_OFF:<0/1>`, then `Ok` | Saves one mode for D0–D7. A mode change turns all eight off and zeros P0 and P1 (`SAFE_OFF:1`). Repeating the current mode preserves the outputs. T1 is unaffected. |
| `M12` | `DO MODE:` followed by eight comma-separated values, then `Ok` | Reads D0–D7 in order. Each value is 1 for PNP or 2 for NPN. This reports the configuration, not a voltage measurement. |

On IOMbV3.1, D0–D7 correspond to OUT1–OUT8. When on, PNP sources +24 V and NPN sinks to
0 V. Check the wiring and secure any load before changing mode. A gripper may release.
In Remote, an Engineer can review and confirm the change in Control → I/O → Controller · T0.
The panel reads the mode before and after the change.

### Jog [FW]

A jog moves while the computer keeps sending a heartbeat and stops by itself 350 ms after
the last one.

| Command | Reply | Meaning |
|---|---|---|
| `Jog:START T0 N<0-5> Q<deg/s>` | `Jog:Started` or `Jog:Rejected <reason>` | Turn joint N (0 = J1) at Q degrees/s (signed, at most 120). |
| `Jog:START T1 F<0/1> [X Y Z <mm/s>] [A B C <deg/s>]` | the same | Move the tool: X, Y, Z along and A, B, C about the base axes (F0) or the tool axes (F1); at most 300 mm/s and 120 degrees/s. |
| `Jog:HEARTBEAT` | nothing | Keep the jog going. |
| `Jog:STOP` | `Jog:Stopping`, then `Jog:Stopped <reason>` once the arm has settled; `Jog:Stopped IDLE` when no jog runs | Stop the jog. |
| `Jog:STATE` | `Jog:State ACTIVE` or `Jog:State IDLE` | |

Reasons a jog stops: `USER`, `DEADMAN` (no heartbeat), `LIMIT`, `IK`, `IK_JUMP`, `DYNAMICS`
(a joint limit or the arm's reach: an ordinary stop) and `BRAKE_FAILED`, `FEEDBACK`,
`SETTLE_TIMEOUT`, `FAULT`, `ESTOP`, `MOTION` (not ordinary). A jog is rejected with
`INVALID`, `BUSY`, `LIMIT`, `POWER_NOT_READY`, `FEEDBACK`, `FK`, `DRIVE_NOT_READY`,
`MOTION_STOP`, `ROBOT_STOP`, `ESTOP`, `DRIVE_FAULT` or `SETTLE_PENDING`. While a jog runs
the robot may send `Jog:Info NORMAL`, `Jog:Info SPEED_REDUCED` or `Jog:Info WRIST_ASSIST`.

### Joint buffer [FW]

The computer plans a path itself and uploads the joint angles along it; the arm plays them
at a fixed rate, joined smoothly. Two banks of at most 6000 samples. Over USB or Ethernet
only. None of these lines is answered with `Ok`.

| Command | Reply | Meaning |
|---|---|---|
| `EBUF:BEGIN P<0/1> N<samples> H<hz> S1 T1 J<job> K0 C0` | `EBUF:READY P.. N.. H.. MAX6000 J.. K.. C..` | Start uploading a bank: N samples (2 to 6000) at H samples a second; S1 T1: the path starts and ends at rest; J a job number. |
| `EBUF:BLOCK P<b> I<first> N<count> C<crc>`, then the bytes | `EBUF:BLOCKOK P.. I.. N.. REC<received>` | Up to 128 samples of 32 bytes each, little-endian: six joint angles (float, radians), a speed (float, ≥ 0), then six zero bytes. C is the CRC-16/CCITT-FALSE of the bytes, in hex. |
| `EBUF:END P<b>` | `EBUF:DONE P.. N..` | The bank is complete. |
| `G120 P<b> H<hz>` | `EBUF:STARTED P..`, `EBUF:PATHDONE P..`, then `EBUF:FINISHED P..` once the arm has settled | Play a bank. Refused when its first sample is more than 0.5° from where the joints are, above 500 samples a second, or beyond a joint's speed or acceleration. |
| `EBUF:STATUS` | `EBUF:STATUS …` | The banks and what plays. |
| `EBUF:CLEAR [P<b>]` | `EBUF:CLEARED …` | Empty a bank (not while it plays). |

A bank that runs short ends with `EBUF:UNDERRUN`, one that fails with `EBUF:FAILED P.. R<reason>`.
Errors start with `Unknown:`. The joint limits used are 180, 180, 180, 250, 250 and 360 °/s
and 800 °/s² [FW: the defaults].

### Output on a path [FW]

The arm switches one output on before a buffered path and off after it, under its own
watch, while the computer sends a beat. Made for welding (an "arc OK" input may confirm the
arc); used for any output that must be on along a path.

| Command | Reply | Meaning |
|---|---|---|
| `ARC:ARM T<0/1> U<0/1> V<0/1> Q<0/1> R<0/1> D<out> I<in> A<ms> B<ms> L<ms> S<ms> E<ms> J<job>` | `ARC:ARMED J..` | Get ready: output D (T1 on the tool flange), Q1 waits for input I (U1 on the flange, V1 active high) for at most A ms (100–10 000), held B ms; L the beat's time limit (500–3000 ms); S ms between the output on and the arm starting, E ms between the arm stopping and the output off (0–60 000); R1 also needs the USB line to stay open. |
| `ARC:RUN J<job> P<b> H<hz> [Q<b2>]` | `ARC:IGNITING`, (`ARC:ARCOK`), `ARC:ACTIVE`, the bank's `EBUF:` lines, `ARC:ENDING`, then `ARC:DONE J..` | Switch the output on and play the bank (a bank of that job cannot be played by `G120`). |
| `ARC:HB J<job>` | nothing | The beat, from `ARC:ARM` until `ARC:DONE`. |
| `ARC:STOP J<job>` | `ARC:STOPPED J.. R..` | Output off, the path stopped. |
| `ARC:STATE` | `ARC:STATE S<OFF/ARMED/IGNITING/ACTIVE/ENDING/FAULT> J.. O<T/C><out> ARCOK<0/1> OUT<0/1> R<reason>` | |
| `ARC:CLEAR` | `ARC:CLEARED J..` | Leave a fault; the watch takes no other path until then. |

A fault turns the output off and stops the path: `ARC:FAULT J.. R<reason>` with
`HEARTBEAT_TIMEOUT`, `USB_DISCONNECTED`, `ESTOP`, `DRIVE_FAULT`, `MOTION_STOPPED`,
`POWER_LOSS`, `ARC_OK_TIMEOUT`, `ARC_OK_LOST`, `EBUF_UNDERRUN` and others. The output cannot be
switched at a point in the middle of a path: G-code (`M03`) waits until the bank has played.

### Settings [FW]

`M500` saves the settings, `M501` loads them, `M502` restores the defaults. `M11`, `M209`,
`M216` with parameters, `M430`, `M432`, `M434`–`M436` (mapping, frames and joint limits),
`M460`/`M461` (drive mode, bus cycle), `M41`/`M43` (RS485 ports), `M50`–`M56` (Ethernet),
`M600`–`M602` (emergency-stop inputs), `Feedback:`, `Address:`, `IMEI:` and `ROBOTMODEL:`
change what the robot stores or how it is reached.

## 5. Unsolicited messages [FW]

| Line | When |
|---|---|
| `Init Success!` / `Warning: failed to read initial pose from drive, using defaults` | after power-on |
| `Delta:EStop Pressing!` | the emergency-stop button was pressed; the robot is then in its stop latch |
| `DriveFault:CODE=0x<code> NODE=<n> SW=0x<word>` | a drive faulted: every drive quick-stops and the robot is stopped until `M208` |
| `Unknown:24V power lost during motion` | motor power went away while moving |
| `I<n> V<v>` / `A<n> V<v>` | input reports after `M08` |
| `Jog:Info …` | while a jog runs |

## 6. Differences from the Delta X robots

- Six joints; the firmware solves the arm itself and refuses what it cannot reach.
- The drives are switched on (`M85`) and off (`M84`) explicitly; off means the arm can fall.
- `G28` moves to the Home angles; the Home reference itself is saved with `M209`.
- A drive fault stops the robot until `M208`.
- Jog is done by the firmware with a heartbeat, not by short moves.
- `Emergency:Resume` fails when the robot is not stopped (the Delta X robots answer it anyway).

## 7. Not stated

- The direction of `G02` / `G03`, and how `G00` differs from `G01`.
- Whether `M85` succeeds when the drives are already on [assumed: yes, nothing moves].
- What a move does to the queue while the robot answers `Unknown:…` for an earlier one.
- The payload, speed and repeatability of the arm.
