# Device profiles

A profile is one TOML file that describes one device model: what it is called, what it can
do, its limits, and the complete table of its commands with the way each one is answered.
The application never guesses a command, a limit or a reply text: it takes them from here.

The files in this folder are built into the application (`crates/deltax-protocol`). The
code behind them is one *family* per firmware dialect; everything that differs between two
models of a dialect is data in the profile.

| File | Model | Family | Kind |
|---|---|---|---|
| `delta-x-3.toml` | Delta X 3, firmware below 2.0.0 | `delta-x3` | robot |
| `delta-x-2.toml` | Delta X 2 | `delta-x2` | robot |
| `delta-x-s-d400.toml` | Delta X S V5, D400 (holds the command table of all three sizes) | `delta-xs` | robot |
| `delta-x-s-d600.toml` | Delta X S V5, D600 | `delta-xs` | robot |
| `delta-x-s-d800.toml` | Delta X S V5, D800 | `delta-xs` | robot |
| `x-conveyor.toml` | X Conveyor board, firmware 2.x | `x-conveyor` | conveyor |
| `desktop-conveyor.toml` | Desktop Conveyor, firmware 1.x | `x-conveyor` | conveyor |
| `x-encoder.toml` | The X Conveyor board used as an encoder | `x-conveyor` | encoder |
| `slider-x.toml` | Slider X | `slider-x` | slider |
| `generic.toml` | Any device that talks in text lines (a barcode reader, a scale) | `generic` | generic |
| `modbus-io.toml` | A PLC or I/O module that speaks Modbus | `signals` | io |

The command descriptions come from `docs/reference/devices/*.md`. Where those documents
disagree or say nothing, `docs/reference/devices/README.md` decides; every value that does
not come from the maker's pages is marked in the file and listed at the end of this page.

## Adding a model

1. Copy the profile of the closest model to `<id>.toml`. The file name must be the `id`.
2. Change the data. Use `inherit` when the new model shares most commands with another one.
3. Add the file to the `EMBEDDED` list in `crates/deltax-protocol/src/lib.rs`. The order of
   that list is the order in which models are offered and handshakes are tried.
4. Run `cargo test -p deltax-protocol`. A profile that does not load fails every test with
   the reason: an unknown key, a line that is not in the command table, a bad pattern.

A new firmware dialect (commands that complete differently, state that is tracked
differently) needs a new family in `crates/deltax-protocol/src/family/`.

## Top level

| Key | Required | Meaning |
|---|---|---|
| `id` | yes | Stable identifier, equal to the file name without `.toml`. |
| `name` | yes | Name shown to the user. |
| `kind` | yes | `robot`, `conveyor`, `encoder`, `slider`, `generic` or `io`. |
| `family` | yes | `delta-x3`, `delta-x2`, `delta-xs`, `elbot`, `x-conveyor`, `slider-x`, `generic` or `signals`. |
| `description` | yes | One or two sentences for the device picker. |
| `docs_url` | no | The maker's page for this model. |
| `baud` | yes | Serial speed. |
| `simulated` | no | The built-in simulator can stand in for this model. Default `false`. |
| `axes` | no | Axes the model has, from `x y z w u v`. |
| `end_effectors` | no | Tools the model supports: `vacuum gripper pen laser custom`. |
| `digital_inputs`, `digital_outputs`, `analog_inputs`, `pwm_outputs` | no | How many of each. Default 0. |
| `inherit` | no | Take the commands and unsolicited lines of another profile (see below). |
| `exclude` | no | Inherited commands to leave out, by name. |

Unknown keys are refused everywhere, so a typing mistake is an error and not a silent
default.

## `[tcp]`

The address offered when the device is added over the network.

| Key | Meaning |
|---|---|
| `host` | Default address; empty means the user types it. |
| `port` | Default port. |

## `[wire]`

| Key | Default | Meaning |
|---|---|---|
| `ack` | `Ok` | The text that acknowledges a command. Compared without surrounding spaces and without regard to letter case. |
| `error_prefixes` | `Unknown:`, `Error:` | A received line that starts with one of these fails the command in flight. |
| `max_line_len` | 79 | Longest line the device accepts, in characters. A longer line is refused, never cut. |

## `[handshake]`

The question that tells this kind of device from another. Leave the section out for a
device that has no harmless question (Slider X): it is then never probed, and the user adds
it by choosing its port.

| Key | Meaning |
|---|---|
| `send` | The line to send. |
| `expect` | The answer of this device. |
| `timeout_ms` | How long to wait. Default 800. |

## `[[identify]]`

Questions asked after the handshake to learn the model and the firmware version. One entry
per question, in order. Each `send` must be a command of the table.

| Key | Meaning |
|---|---|
| `send` | The line to send. |
| `timeout_ms` | How long to wait. Default 1000. A question that stays unanswered is not an error. |

The answers are read as `Key: value` or `Key:value` lines. `Model`, `Firmware_version` /
`FirmwareVersion` fill the model and the firmware version; every other key is kept as extra
information (`Main_board_version` becomes `MainboardVersion`; a line starting with `@` is
the vendor).

## `[match]`

How the profile is recognised from those answers. A profile is chosen only when it is the
single one of its kind whose rule accepts the device; otherwise the user picks.

| Key | Meaning |
|---|---|
| `models` | Regular expressions on the model string. One must match when the list is not empty. |
| `firmware_min` | Lowest firmware version accepted. |
| `firmware_below` | First firmware version no longer accepted. |

Versions are compared number by number (`1.08` is below `2.0.0`). A rule with a firmware
bound never accepts a device whose version is unknown.

## `[timeouts]`

| Key | Default | Meaning |
|---|---|---|
| `stop_ms` | 1000 | Time limit of each stop line. |
| `motion_margin_factor` | 2.0 | A move may take its estimated time multiplied by this... |
| `motion_margin_ms` | 3000 | ...plus this. |
| `motion_min_ms` | 5000 | A move is never given less than this. |

The limit of a move never exceeds the user's motion time limit. Homing, arcs, joint moves
and moves whose length or speed is not known get that limit itself. Every other command
gets the user's command time limit.

## `[workspace]`

Where the tool may go. A device's own settings can narrow this, never widen it.

| Key | Meaning |
|---|---|
| `radius` | Largest distance from the Z axis (mm). |
| `z_min`, `z_max` | Lowest and highest Z (mm). |
| `w`, `u`, `v` | `{ min = .., max = .. }` in degrees, for the turning axes that have a limit. |

## `[motion]`

| Key | Meaning |
|---|---|
| `min_step` | Shortest move the firmware executes (mm). A shorter step is refused. |
| `[motion.max]` | Largest `feed`, `accel`, `jerk`, `start_speed`, `end_speed`. A parameter without a maximum does not exist on this model. |
| `[motion.default]` | The firmware's values after power-on. |
| `[motion.cautious]` | The slow values applied when cautious motion is on: by Home through `{motion}`, or, for a model whose Home leaves it out, by the first move after Home. |

## `[robot]`

| Key | Meaning |
|---|---|
| `home` | The lines of the Home action, in order. The first must be the command that leaves the software stop (effect `resume`), or come after commands with the effect `clear_queue` that empty the robot's queue first; one must be the homing command, and the entry `{motion}` after it stands for the motion setup: the `[motion.cautious]` values when cautious motion is on, otherwise `motion_query`. Without `{motion}`, Home forgets the motion values and the first move sends the cautious ones it needs. |
| `resume_only_when_stopped` | Send the first line of `home` only while the stop latch is set. Default `false`. Delta X 2 uses it so a plain Home is just `G28`, `G90`, `Position`. |
| `motion_query` | The command that reads the motion parameters. Part of Home when cautious motion is off. |
| `connect_queries` | Everything sent on connect. Only text questions are accepted here (class `query`, not a G or M code). |
| `stopped_states` | The answers to the state question (the command with the effect `state`) that mean the software stop is on. |
| `position_query` | The command that reads the position. |
| `angles_query` | Optional: the command that reads a six-joint arm's joint angles (`Angle` on the Elbot), asked with the position after a jog and after a move by joint angles. |
| `stop` | The lines of an immediate stop. They are sent at once, ahead of everything waiting. |
| `motors_on`, `motors_off` | The lines that switch the motors. Leave out what the model does not have. |
| `motors_off_unhomes` | Switching the motors off loses the home reference. Default `true`. |
| `integer_motion` | Motion parameters are written as whole numbers. |
| `start_speed_min` | Smallest start and end speed the firmware can run with. |
| `edge_speed_margin` | Start and end speed are kept this far below the feed. |
| `tool_output` | The output number that stands for the selected tool. |
| `default_tool` | The tool the firmware uses until another one is selected. |

### Connecting, Home and the stop latch

After `Emergency:Stop` a robot stays in its software stop until `Emergency:Resume`: it keeps
every G and M code waiting without an answer (Delta X 3) or answers them with `Delta:Stop`
(Delta X 2). The application remembers this as the stop latch.

- **Connecting only asks.** The lines of `connect_queries` are all that is sent: no `G90`,
  no motion values, never `Emergency:Resume`. A robot that was stopped before the
  application connected stays stopped, and the state question tells the new session so.
  A model without a state question (Delta X S) cannot tell: Home resumes it anyway.
- **The latch is set** when a command with the effect `stop` is written, when a line with
  the effect `stopped` arrives (`Delta:Stop`, `Delta:Pause`, with or without a command
  waiting), and when the state question is answered with one of `stopped_states`. Any other
  answer to the state question leaves the latch as it is. A lost reply does not change it
  either.
- **While it is set** only text questions, the `Emergency:` commands of the table and the
  commands with the effect `clear_queue` (`Robot:QueueClear` or `Queue:Clear`) are sent. Every other line, typed or part of an action, is refused at once with the error
  `stopped`, before the home and workspace checks. A question asked with a G or M code
  (`M220`, `M07`, `G93`) is refused as well: it would wait in the robot's queue like any
  other code.
- **The latch is cleared** when the command with the effect `resume` is answered, or, for
  an `optional` resume, when its timeout runs out (the robot is then marked `stop_ignored`:
  its firmware has no software stop), and when a command with the effect `restart` is
  written. Nothing else clears it.
- **Home is the way out and the place where a session is set up.** Its first line resumes
  the firmware, so the rest passes: homing, `G90`, the motion setup, the position question.
  With `resume_only_when_stopped` the resume is left out while the latch is not set.
  A `G28` typed by hand while the latch is set is refused like everything else.
- **Before the first Home of a session** nothing has been set up. A typed absolute move
  therefore starts with `G90`, a jog with `G91` and ends with `G90`, and with cautious
  motion on a typed move carries each cautious value that this session has neither set nor
  read. This matters only when the home requirement is switched off.
- **A homing command sent as a raw line** (a script, the console) is followed by
  `position_query`, so the application learns where the robot stands as it does after Home.

`[[robot.tools]]`, one per tool:

| Key | Meaning |
|---|---|
| `kind` | `vacuum`, `gripper`, `pen`, `laser` or `custom`. |
| `select` | The line that selects the tool. |
| `on` | The line that switches it on without a level. |
| `on_value` | The line that switches it on at a level; `{value}` is replaced. Needs `value_min` and `value_max`. |
| `off` | The line that switches it off. |
| `value_default` | The level used when none is given and there is no `on` line. |
| `value_required` | Refuse "on" without a level. Set for a laser. |

The `on`, `on_value` and `off` lines and the level range (`value_min` to `value_max`) are
also published with the profile, one entry per end effector of `end_effectors` in the same
order, so the control panel and example programs use the right lines for the model.

`[robot.io]`:

| Key | Meaning |
|---|---|
| `digital_on`, `digital_off` | Lines for one digital output; `{index}` is replaced. |
| `pwm_set` | Line for one PWM output. Replaces `{index}` and `{value}`. |
| `pwm_set16`, `pwm_off` | Optional 16-bit command and dedicated zero command. The latter takes just `{index}`. |
| `flange_inputs`, `flange_outputs` | Separate digital pin counts for T1. Both default to zero. |
| `pwm_max` | Largest PWM value. |
| `read_inputs` | The command that reads inputs. The pins are appended: `M07 I0 I1 I2 I3`. |

`[robot.jog]`, for a firmware that jogs by itself while a heartbeat keeps coming (Elbot).
With it, hold-to-jog sends the start line, the heartbeat while the button is held and the
stop line and the position question when it is let go; without it, hold-to-jog moves in short
segments.

| Key | Meaning |
|---|---|
| `start` | The line that starts a jog; `{word}` and `{speed}` (signed) are replaced. |
| `words` | Axis (`x` … `v`) → the word the start line moves it with. |
| `heartbeat`, `every_ms` | The line that keeps the jog going, and how often it is sent. |
| `stop` | The line that stops the jog. |
| `joint_start` | Optional: the line that starts turning one joint of an arm, `{index}` the joint counted from 0, `{speed}` its signed speed in degrees/s (at most `max_turn`). The Control panel's joint buttons use it; a joint at its limit is only turned back. |
| `start`'s `{frame}` | Optional: where the start line names the frame, `0` for the robot's axes and `1` for the tool's own (an arm's "Tool" jog frame). A profile without it does not jog in the tool's frame. |
| `max_feed`, `max_turn` | The firmware's fastest jog along X, Y, Z (mm/s) and about W, U, V (degrees/s). |
| `tool` | Optional, an arm: words added to the start line so a turn turns about the tool's tip, `{x}` `{y}` `{z}` the tip in the flange's frame (mm), from the robot's tool settings. Left out when no tool is set. |

`[robot.geometry]`, for the reach check (leave the section out to check the workspace only):

| Key | Meaning |
|---|---|
| `f` | Side of the base triangle (mm). |
| `e` | Side of the moving-platform triangle (mm). |
| `rf` | Upper arm length (mm). |
| `re` | Forearm length (mm). |
| `z_offset` | The firmware's vertical offset: internal Z minus the Z the user sees. |
| `theta_min`, `theta_max` | Joint limits in degrees; 0 is a horizontal upper arm, positive is downwards. |

`[robot.arm]`, for a six-joint arm with a spherical wrist (Elbot). The app refuses a target the
arm cannot reach within its joint limits and a straight move that leaves its reach on the way,
checks the angles of joint moves (the `joint` effect: letters X Y Z W U R are joints 1 to 6)
against the limits, and shows the joint angles of where the tool is. When the model does not
reach where the tool is now, the robot is set up differently and nothing is refused.

| Key | Meaning |
|---|---|
| `a`, `d`, `alpha` | Standard Denavit–Hartenberg link length and offset (mm) and twist (degrees) of joints 1 to 6. |
| `offset`, `direction` | The chain's angle is `direction × joint angle + offset` (degrees). |
| `base_turn` | The robot's frame is the chain's turned this far about Z (degrees). |
| `tool` | The tool frame is the last link's frame times this rotation (three rows). |
| `min`, `max` | Joint limits in degrees. |
| `ready` | Optional: the joint angles of the pose to work from. The Control panel's *Ready pose* button moves there by joint angles. |

## `[conveyor]`

| Key | Meaning |
|---|---|
| `modes` | Mode name to firmware number: `output`, `position`, `velocity`, `input`, `manual`. |
| `speed_max` | Largest speed the typed actions accept (mm/s). Leave out when the firmware's limit depends on its calibration. |
| `stop` | The lines that stop the belt whatever its mode. |
| `connect_queries` | Questions sent on connect. |
| `recycle_mode_after_stop` | After a stop the firmware takes the next position move only once the mode has changed and changed back. |

## `[encoder]`

Present on an encoder, and on a conveyor that has an encoder input.

| Key | Meaning |
|---|---|
| `report` | Regular expression of a position report; group 1 is the position. |
| `period_min_ms`, `period_max_ms` | Range of the automatic report period. 0 always means off. |
| `connect_queries` | Questions sent on connect. |

## `[slider]`

| Key | Meaning |
|---|---|
| `position_min`, `position_max` | Travel (mm). |
| `speed_max`, `accel_max` | Largest speed and acceleration the typed actions accept. |
| `stop` | The lines that stop the slider. Empty when the model has none. |

## `[generic]`

| Key | Meaning |
|---|---|
| `completion` | When a command is finished: `reply` (the first line that comes back), `ack` (the acknowledgement text) or `immediate` (nothing is awaited). |

A generic device gets every line exactly as typed. None of the reading rules below apply to
it.

## `[[commands]]`

One entry per command, or per form of a command when the forms are answered differently
(`M317` reads the encoder, `M317 T500` sets the report period). The first entry that
matches a line wins, so the special forms come before the general one.

| Key | Required | Meaning |
|---|---|---|
| `name` | yes | The command as documented: `G01`, `M317`, `Position`, `FEEDBACK:`. A name ending in `:` matches any line that starts with it. |
| `aliases` | no | Other names for the same command (`G00` for `G01`). |
| `rest` | no | Regular expression on the words after the name. The entry applies only when it matches. |
| `class` | yes | `query` (changes nothing), `change` (changes the device's state) or `motion` (something moves). |
| `completion` | yes | `ack`: finished by the acknowledgement. `reply`: finished by a data line. `immediate`: nothing comes back. `optional`: like `reply`, but older firmware that does not know the command stays silent, so when `timeout` runs out the command finishes without an answer instead of faulting the cell (never for a motion command). Delta X 2 uses it for `Emergency:Resume`. |
| `timeout` | no | `command` (default), `motion` (estimated from distance and speed), `long` (the motion time limit), `dwell` (the `P` word plus the command limit), or a number of milliseconds. |
| `reply` | no | Regular expression of the data line that answers the command. `{n}` stands for the number of the command's first word. Without it, any line answers a `reply` command. |
| `reply_end` | no | Regular expression of the last line of an answer of several lines. |
| `effect` | no | What the command does to the state the application tracks. The names belong to the family (below). |
| `params` | no | Which words set motion parameters: `{ F = "feed", A = "accel" }`. Fields: `feed`, `accel`, `jerk`, `start`, `end`, `start_end`. |
| `operator_only` | no | `true` for a line that rewrites what the device stores or how it is reached (saved settings, factory reset, network and Wi-Fi setup, the completion text). Only the operator's console sends it; AI clients and programs get `confirmRequired`. |
| `while_stopped` | no | `true` for a G/M code the firmware takes also while its software stop is latched (Elbot `M463`, `M208`): it passes the app's stop latch, and a question of that kind may be a connect question. |
| `confirm` | no | For an `operator_only` line that can hurt or lose something: `motorsOff` (the arm can fall), `brakesRelease`, `homeReference` (taught points change meaning), `saveSettings`, `factoryReset`. The console, and the Motors switch for `motorsOff`, ask the operator first and say why. |
| `title`, `signature`, `summary`, `example` | no | The entry of the command reference. An entry without a `summary` is not listed. The `example` must be a line this profile accepts. |

A command that is not in the table can still be sent: it counts as a change, is finished by
the acknowledgement and gets the command time limit. Settings, including the ones that can
harm a calibration, are never held back from the operator; only the lines marked
`operator_only` are held back from AI clients and programs.

Effects of the robot families:

| Effect | The command... |
|---|---|
| `home` | homes the robot. Always allowed. |
| `move` | is a linear move. Needs a homed robot; its target is checked against the workspace and the reach of the arms. Without an axis word it only sets parameters. |
| `arc` | is an arc or a spline. Needs a homed robot. |
| `joint` | moves the arms by angle. Needs a homed robot; the angles are checked against the joint limits. |
| `absolute`, `relative` | switches the coordinate mode. |
| `position` | answers with the position. |
| `triple` | answers with three numbers that are not the position (angles, offsets). |
| `io_on`, `io_on16`, `io_off` | switches outputs or the tool (`io_on16`: the PWM value has 16 bits). |
| `tool_select` | selects the end effector. |
| `inputs` | answers with one line per requested input. |
| `motors_on`, `motors_off` | switches the motors. |
| `motion_report` | answers with the motion parameters. |
| `unhome` | loses the home reference. |
| `stop` | puts the robot in its stop or pause state and sets the stop latch. |
| `resume` | leaves the stop or pause state; when it is answered the stop latch is cleared. |
| `state` | answers with the activity state in one word; a word of `stopped_states` sets the stop latch. |
| `restart` | restarts the controller. The stop latch is cleared when it is written. |
| `clear_queue` | discards the commands waiting in the robot's queue, without stopping a move that runs. Allowed while the stop latch is set; Home may send it before the line that resumes. |
| `drives` | answers with the state of the drives (Elbot `MotorState:…`): a fault, the emergency-stop button, whether the drives are on, and the firmware's own emergency latch, which sets or clears the stop latch. |
| `angles` | answers with the six joint angles of an arm (Elbot `Angle`): the arm's pose for its tool position, which the joint angles the app shows keep to. |
| `fault_reset` | clears a drive fault when it succeeds (Elbot `M208`). |
| `jog` | starts the firmware's jog (Elbot `Jog:START`): the robot moves until the jog stops. Waits for Home; its speeds stay within `[robot.jog]` and the speed cap. |
| `jog_stop` | stops the firmware's jog; answered once the robot has settled. |

Effects of the `x-conveyor` family: `mode`, `run`, `move`, `move_speed`, `stop_move`,
`config`, `encoder_read`, `encoder_period`, `encoder_reset`, `encoder_config`,
`encoder_clear`, `restart`.

Effects of the `slider-x` family: `home`, `speed`, `move`, `release`, `accel`.

## `[[unsolicited]]`

Lines the device sends that are not the answer to a command.

| Key | Meaning |
|---|---|
| `pattern` | Regular expression of the whole line. |
| `role` | `report` (default): the device talking by itself. `reject`: when it arrives instead of an acknowledgement, the command in flight has failed. `data`: extra information about the command in flight. |
| `effect` | What the line does to the tracked state. Robot: `stopped` (sets the stop latch), `restarted`, `input`, `drive_fault` (a drive faulted: the robot is halted, Home is refused until the fault is cleared, and the cell faults). Conveyor: `encoder`, `restarted`. |

A line that arrives while no command is waiting never finishes anything.

## `inherit` and `exclude`

`inherit = "x-conveyor"` adds the commands and unsolicited lines of that profile after this
file's own. An own entry with the same name replaces the inherited one. `exclude` lists
inherited commands this model does not have. Only the tables are inherited; every other
section is written out in each file.

## How a typed line is read

These rules apply to every family except `generic`.

- G and M codes are recognised in any letter case and with or without leading zeros
  (`g1`, `G01`). The line is sent as typed.
- The code may be followed by its first word without a space (`G01X5`).
- A G or M line ends at `;`. The comment is not sent, so the device receives exactly what
  was checked. Text commands are sent whole (`PSWD:a;b`).
- A sequence number in front of a G or M code (`N10 G01 X100`) belongs to the program, not
  to the command, and is not sent.
- One command per line: a second G or M code on the line is refused.
- A name that starts like a code but is not one (`G1.0`, `G01,X5`) is refused.
- On a robot, every word of a move must be a letter with a plain decimal number. `X1e3`,
  `X10Y20` and `Fast` are refused.
- On a robot that is not homed, a G code that is not in the table is refused when it names
  an axis: where it would go cannot be checked.

## Values that do not come from the maker's pages

Marked `[review]` in the files: taken from the firmware reviews kept with the earlier
application, used where the maker's pages are silent. Marked `[assumed]`: a choice made
here because no source states it. Both should be confirmed on real hardware.

Delta X 3

| Value | Source |
|---|---|
| Line length 79 | [review] the firmware buffer holds 80 characters. |
| Workspace: radius 170, Z −518 to −300, W and U 0 to 360 | [review] compiled defaults. The site has no specification page for this model. |
| Motion defaults F1000 A10000 J350000 S100 E100; maxima | [review] compiled defaults and limits. |
| Geometry f 290, e 105, rf 120, re 340, joint limits −35.5° to 90° | [review] compiled values. |
| `z_offset` 68 | Chosen so that the two data points of the site hold (all joints 0° is Z −360.46, 10° is Z −382.37). The review states 64. |
| `min_step` 0.1 | [site] the `M361` default. The review mentions 0.05 and 0.2 for other builds. |
| A `Delta:Stop` or `Delta:Pause` that arrives while a command waits for its `Ok` fails that command | [assumed] the site gives the texts, not what happens to the pending command. |
| `Emergency:Resume` is also finished by `Delta:Resume` | [site] the documented answer of this model is its completion text (`Ok`); `Delta:Resume` is the answer of the other robots and is accepted too. |
| `DeltaState` answers `Stop` in the software stop, and is answered in that state | [site] lists the word without its meaning. [review] the firmware build that was read keeps answering `Free` or `Running` after `Emergency:Stop`, and gives no answer while its emergency-stop button holds the state at `Stop`. To confirm on hardware. |

Delta X 2

| Value | Source |
|---|---|
| Every reply: `Ok`, `Delta:Stop`, `Delta:Pause`, `Delta:Resume`, the `Error:` prefix | [review] the site documents no reply for this model. While stopped or paused the firmware answers G and M lines with `Delta:Stop` or `Delta:Pause`. |
| Model string `DELTA_X_2` | [assumed] by analogy with the Delta X 3. When `Infor` stays silent the user picks the model. |
| `Position` answers before homing, in either shape (`X.. Y.. Z..` or `x,y,z`) | [review]. |
| `DeltaState` and `Position` are answered in the software stop; `DeltaState` then answers `Stop` or `Pause`; the firmware writes `AlmostDone` | [review] the site lists `Free`, `Running`, `Wait`, `Almostdone`, `Done` and says nothing about a stopped robot. |
| Workspace radius 160 | [site] the drawn safe area. The firmware allows 190. |
| Z −450 to −235, home Z −238 | [review], confirmed on a real robot 2026-12-03 (`Position` after `G28`: `0.00,0.00,-238.00`); the site's example Z −232.51 is wrong (conflict 10). |
| `min_step` 0.2, start speed at least 1 | [review]. |
| Motion defaults F600 A7000, begin/end speed 40 | [review]. |
| Geometry f 290, e 106.7, rf 120, re 340.5, home angle −33.472° | [review], confirmed on a real robot (conflict 10). The lower joint limit is the home angle, as in the firmware. |
| Line length 79 | [review]. |
| No command switches the motors back on | The site documents `M84` only. |

Delta X S V5 (D400, D600, D800)

The V5 review covers position queries and queue clearing. The model text in `Infor` can be
configured. Some D800 builds report V4 or V6 in that text. Keep the original label, board
and firmware in the connection log. Do not infer support for a different robot profile
from the firmware number. Confirm these behaviors on real hardware.

| Value | Source |
|---|---|
| Model strings `DELTA_XS_V5_D400`, `_D600`, `_D800` (or without `_V5`) | [assumed] the site shows only a V4 answer (`DELTA_XS_V4_D800`). A V4 is not taken for a V5: its arcs turn the other way. |
| Z = 0 at the top of the robot; workspace Z −751 to −568 (D400), −829 to −618 (D600), −968 to −728 (D800) | [assumed] the site gives the reach drawing (depth below the robot and heights) but no G-code Z. The D400 uses the drawn 183 mm, not the text's 200 mm. |
| Workspace radius 160 / 220 / 320 mm | The bottom radius of the drawing, so the narrowing bottom of the volume is never left. |
| Vacuum on digital output D0 | [assumed] the model has no end-effector command; change `tool_output` and the tool lines to your wiring. |
| Geometry: f 340.58 / 380.58 / 511.15, e 120, rf 211.97 / 242.22 / 291.77, re 516.3 / 586 / 735.5, Z offset 193.5, joint limits −34.5° to 80° (D400, D600) and −44.5° to 85° (D800) | [firmware] the defaults of the Delta X S firmware for each size; the site does not publish them. To confirm on hardware. |
| Line length 79 | [assumed] the value of the other Delta X robots. |
| Motion defaults F1500 A15000 J550000 S100 E100; jerk limit 10 000 000, start and end speed up to 3000 | [assumed] the defaults are the page's example; the page gives only the 3 m/s and 50 m/s² limits. |
| Shortest move 0.1 mm; whole-number motion words | [assumed]. |
| `M220 I0` answers `F:… A:… J:… S:… E:…` | [assumed] the page names the labels only. |
| No `Ok` after `G93`, `M07`, `M49`, `M57`, `M220` | [assumed] the examples show none. |
| `Position` reads tool coordinates including enabled extra axes | [review] Older V5 firmware can send `G93` to a different port and omit offsets or axes. A manual `G93` reply stays in the log and does not replace the tool position. |
| Queue clear requires `Ok` before Home resumes | [review] Two V0.97 variants use different commands. Only a typed Home receiving exactly `Unknown:Gcode!` for `Robot:QueueClear` tries `Queue:Clear` once. Silence, a different rejection or failure of the alternative cancels the rest of Home. |
| The replies of the setting commands (`M40`–`M42`, `M50`, `M51`, `M55`, `M56`, `M60`–`M62`, `M84`, `M100`, `M203`–`M213`, `M500`–`M502`, `M600`, `M601`) are `Ok` | [assumed] not stated. |
| `M84` loses the home reference; no command switches the motors back on | [assumed] the effect is not stated. |
| Connecting asks only `IsDelta` and `Infor` | There is no documented stop-state query. Only an explicit Home goes through queue clear and resume. |
| `Feedback:` may stay unanswered | [assumed] its exact form and reply are unclear. |

Elbot (no page on the site: [fw] is the device page read from its firmware)

| Value | Source |
|---|---|
| Vacuum on digital output D0 | [assumed] change `tool_output` and the tool lines to your wiring. The two outputs on the tool flange (`T1`) are tracked separately. |
| Workspace: a cylinder of 1100 mm from Z0 to Z1400, W and V ±180°, U ±90° | [assumed] the arm reaches about 1.3 m; Z0 is taken to be its mounting face. The firmware refuses what the arm cannot reach. |
| Motion limits F1000, A10 000 | [assumed] well below what the firmware accepts (F4000, A60 000). |
| Shortest move 0.2 mm | [fw]. |
| `M85` succeeds when the drives are already on | [assumed] Home sends it every time. |
| `M84` loses the home reference | [assumed] an arm without holding torque may have moved. |
| `G02` turns clockwise seen from above | [assumed] not documented. |
| Line length 200 | [fw] lines up to 255 characters are read. |
| `M463` at connect | [fw] answered at once, also while stopped. |

X Conveyor, Desktop Conveyor, X Encoder

| Value | Source |
|---|---|
| `M315 P` is acknowledged with `Ok` | [assumed] the reply is not stated. |
| Desktop Conveyor: mode change before the next position move after a stop | [site] stated for firmware 1.1.3 only; data in `recycle_mode_after_stop`. |
| No speed limit enforced | The firmware's limit depends on the pulses-per-mm calibration. |
| Report period 50 to 65535 ms | [site]. |

Slider X

| Value | Source |
|---|---|
| Baud 115200 | [assumed] not documented. |
| Every command is acknowledged with `Ok` when it is done | [assumed] no reply is documented. |
| No handshake, no identity question, no stop command | The site documents five commands and nothing else. |
| After homing the position is 0 | [assumed]. |
