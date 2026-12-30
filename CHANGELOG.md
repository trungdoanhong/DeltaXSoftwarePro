# Changelog

All notable changes to Delta X Software Pro. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[Semantic Versioning](https://semver.org). The release workflow copies the section of a
version into its GitHub release; see [docs/release.md](docs/release.md).

## [Unreleased]

## [1.0.0-beta.10] - 2026-12-30

### Device connections

- Start and Add Device reuse the port, baud rate and model found during
  scanning. When a controller only identifies its family, choose the exact
  model before connecting. This covers Delta X robots and X Conveyor boards.
- A controller that restarts when its serial port opens gets one more
  identification attempt. Motion commands are never retried.
- Control checks replacement ports against the saved device. If a different
  known model answers at connection time, the app stops before sending setup
  commands. Open Details to inspect a failed connection.

### Linux ARM64 and Remote

- Linux ARM64 installers are now available alongside Linux x64, Windows x64
  and universal macOS builds. For 64-bit Raspberry Pi OS or Debian, choose
  the file ending in `arm64.deb`.
- Direct Operator access on a trusted network is optional and off by default.
  Linux can follow the Wi-Fi interface when it changes networks. Anyone on
  the matching subnet can Home and Run, so only enable this on networks
  you trust. Setup still requires the Engineer password.
- The optional Raspberry Pi Wi-Fi setup portal is a separate tool in
  `tools/pi-wifi-setup`. Updating the app does not install or enable it.

### Plugins

- Updating or uninstalling a plugin stops its helper process before replacing
  its files, preventing locked files on Windows.

Connection changes were tested with simulated devices. Check the port and
model on your equipment before use.

## [1.0.0-beta.9] - 2026-12-29

This beta updates Delta X S homing, Elbot moves, conveyor packing, Vision
and touch controls. The new motion behaviour was tested on simulators only.
Before production use, review existing programs, taught positions and tool
orientation and verify the changes on your equipment.

**Elbot compatibility.** In absolute mode, `MOVE` and `MOVETO` now use the
taught orientation when a point includes all three angles W, U and V.
Use `MOVE #Point XYZ` to retain the current orientation for that move.

### Delta X S firmware compatibility

- Home, jog, position requests and new Pack into cartons programs use `Position`.
  Older controllers may answer `G93` on a different port. Existing programs are
  unchanged. Use `Position` to refresh coordinates in them.
- Home waits for confirmation that the controller queue is empty before resuming.
  It supports both V5 queue-clear commands and distinguishes a failed readback
  after homing from a failed homing move.

### Conveyor packing

These options apply to new **Pack into cartons** projects. Existing projects
keep their programs. The new cycles were tested on simulators only.

- Straighten plain rectangular parts with axis W on four-axis Delta X S D600
  and D800 robots. No logo or printed mark is needed. Either end may lead.
- Enter the inside depth of the carton. The robot crosses the rim with 30 mm
  to spare and stops at the start when its workspace leaves no room for that.
- Fill several layers in **Indexing** mode. Teach the bottom layer only.
- Teach **BeltFrom** and **BeltTo**, two opposite corners of the area to pick
  from, in either order. A message appears when no part arrives there for a
  while.
- The practice belt has a **Belt speed** of its own (Vision, step Image). Before, a practice
  cell for plain parts ran at 30 mm/s whatever speed was chosen, and missed the first part.
- The **Cell guide** panel leads through a D800 cell with a PLC step by step, in
  English and Vietnamese: signals, PLC sequence, camera, taught points, first run
  and restarting. Open it from the last page of **New project** or **Add panel**.
- **Tray / pallet** opens with the taught corners, name, rows and columns of the
  tray the project already has. Saving the list again is now the main button.

### 3D view

- A Delta X 2 is drawn in its own aluminium frame, 530 x 490 x 540 mm, instead of a
  heavy stand on the floor. With **Cell** on, the whole frame is in the picture. The
  frame is a drawing only: use keep-out boxes to keep the robot away from its posts.
- A camera that looks at a slant is drawn where its calibration says it hangs, turned the
  way it looks. It used to hang straight above its picture. The post that holds it is a guess.
- A belt whose **Belt width** is not set is drawn as wide as the area its job looks in, not
  as the whole picture. Around a Delta X 2 it is a slim conveyor of black profile that runs
  through the frame.
- A belt can be put where the real one lies: **Belt offset to the left**, **Belt start** and
  **Belt end** in Vision, step Output, or dragged in the 3D view with **Move points, boxes and
  belts**. Only the drawing changes, not the picking.

### Phones and tablets

Stacking boxes with an Elbot from a phone and a tablet, as someone new to the app. Checked in a
browser at the sizes of phones and tablets with a simulated Elbot, not on a real phone, tablet or
robot.

- **Delta X Pallet**, **Print**, **Art** and **Touch** now work on the open project from a paired
  browser with the engineer password: the points and programs they save are really in the
  project. Before, the pages worked on a sample, said "Saved" and saved nothing. The other
  plugin pages still show a sample there and say so. A pallet's design stays in that browser.
- **Delta X Pallet** marks the tab where something is missing and leads there, has a button to the
  next tab, and shows its messages where they can be read. On a phone the picture is on top; on a
  tablet held upright it stands beside the form.
- **STOP stays in one place** on a narrow screen. Before, a longer state such as "Running program"
  moved it to another row, and with it the jog buttons.
- On a touch screen every dialog has its own **STOP** button, since it covers the one in the top bar
  and a phone has no Esc key.
- On a phone the devices are behind one button in the top bar, the five pages of **Control** have
  names under their icons, and notes no longer cover the jog buttons. Hints about keys are gone
  on devices without a keyboard.
- An empty **Program** panel offers the tools that write a program, Delta X Pallet among them. With
  a six-joint arm, **Tray / pallet** points to Delta X Pallet for stacking in layers.
- **Tray / pallet** no longer has to cover the jog buttons. **Teach the corners** shrinks it to one
  row above the panels: jog in Control, press **Here** for each corner, then go back to the dialog
  with everything as it was. The same on a computer. **Here** now waits until the robot is homed
  and stands still.
- After Home the Elbot's wrist is straight and it refuses moves along X and turns V. A step, **Go to**
  or a taught point refused there now says to press **Ready pose** first, instead of "The device
  rejected the command". Any other place the arm cannot get to is reported as out of reach.
- **Show a code** (Settings → Access) also shows a QR code: scan it with the phone's camera and the
  phone opens the app and is paired, with nothing to type. When the computer is on several
  networks, the address a phone most likely reaches comes first and another can be chosen.
- The operator screen in a browser says how an engineer gets in, also when nothing is set to run,
  and its top fits one line on a phone.
- After a reload, the list of panels names each plugin again instead of "Plugins".

### Vision panel

Checked with the practice cameras only.

- Deleting a job, a part, a check, a kind or a calibration asks first, starting on **Cancel**.
  Before, one press on the bin deleted a part with everything taught.
- A part that failed a check is outlined in red, with **Fail** at its own top. The number that
  passed and failed stands above the picture.
- Click a part in the picture to read what it is, where and how large, or why it is unclear.
  This works on a touch screen too.
- A job with several cameras shows each camera's picture, says which one is not calibrated
  yet and opens it. Before, the second camera could not be looked at or calibrated in the job.
- After a sample is boxed, the parts like it are outlined before you add it.
- The parts listed in step Output are numbered on the picture, and the whole table fits.
- The practice scenes are open again at any time: press **+**.
- The lines step Run suggests no longer stop the program when the picture has no part, and
  using a part that was not found says so instead of asking to teach a point.
- A picture file or folder that is gone is named, with the way to choose another one.
- Fine-tuning labels and the practice hall's fields have room again, and the practice cameras
  are named in Vietnamese.

### Vision on a belt

Tested on simulators only.

- **A part that failed a check is no longer handed to a robot.** `claimObject` and
  `objectsInArea` give parts that passed or have no checks; add `"failed"` or `"any"` as the
  last word to ask for the others. New programs that use `detect` leave failed parts where
  they are. A `detect` program saved before needs a line after `readDetection`:
  `IF #VisionItems.P.Pass == 0 THEN CONTINUE`.
- Two Vision jobs that watch one belt hand out each part once. The Output step says when their
  belts are set differently.
- What `claimObject` gives now has the same fields as a `detect` list: the checks, kind, text
  and code.
- `readDetection("Parts", #I, "P", "own")` gives a part in the coordinates of the robot the
  program moves, for several robots on one camera.
- **Confidence** means one thing: how sure the finder is of a part. A program that compared it
  with 1 for parts found by colour must be changed.

### Elbot by hand

Tested on simulators only.

- A step of one joint, and **Ready**, go to the angle shown, also after a program left the arm
  in relative mode (`G91`). Before, the arm turned by the whole angle. A joint line typed in
  relative mode is held to the joint limits too.
- The Console asks before `M208` (clear a drive fault) and `M11` (type of the outputs) in the
  app's own window, as it does in a browser.
- Nothing is queued behind **Motors off**: a line sent at that moment is refused.
- In a paired browser, **Motors off** says it is done at the computer, instead of failing
  after the question.

### Points belong to a robot

- Renaming a taught point in **Edit** updates its references in saved programs.
  Comments and quoted text stay unchanged.
- A taught point remembers the robot it was taught with. **Go**, **Add to path** and **Edit**
  are switched off for a point of another robot, and a point whose robot is not known asks
  for a second press. Another robot's points are not drawn in a robot's Workspace view.
- Changing one arm's tool moves only the points taught with that arm.
- **Tray / pallet** saves its corners with the list; typing the name of a saved tray brings
  it back.

### On a line and without a window

- The PLC's **Ready** bit is on only when Run would be accepted: not with a device of the
  program disconnected or a program that still has to be checked on the machine.
- `deltax-pro serve` keeps the computer from slowing it down or falling asleep while devices
  are connected, as the app with a window does.
- Esc stops the cell in every plugin page, also one whose author forgot it.
- A device keeps its kind when its model is changed: `robot0` cannot become a conveyor.
- A dry run no longer reports a problem when the real robot stands at a home a little higher
  than the simulator's.

### Setting up

- The safety checklist is also asked before the devices of an opened project connect by
  themselves, on a computer where nobody has answered it yet.
- Two settings changed quickly from two panels are both kept; a refused change shows what is
  really saved.
- A robot's reach is drawn as moves are checked: the narrower of the model's and its own.
- A vision job with a second camera that is not calibrated shows **Calibration** as to do.
- The cell guide remembers its step for each project.
- **Run** says which device is missing by the same rule the program follows: a belt line alone
  needs the belt, not the robot, and a line that starts with `robot1` sends the lines after it
  there too.
- The user guide has two new chapters: Plugins, and the Elbot pendant.

### Vision and operator setup, shared

Tested on simulators only.

- Two windows no longer overwrite each other. A job, a calibration or the operator setup that
  was changed elsewhere meanwhile is not replaced by an older copy; the window says so.
- Every open window shows a changed job or calibration at once.
- **While a program runs, a job can only be tuned**: how parts are found and checked. Its
  camera, belt, names, outlines, kinds and pick points, the calibration, and deleting a job
  wait until it stops. Before, they changed under the running program.
- The operator screen names a USB camera, picture file or folder that is not there, and Run
  waits for it.
- The 3D practice bin and 3D cameras on the network are listed as what they are, not as a USB
  camera that was pulled out.

### Access

Tested on simulators only.

- Direct Operator access is off by default. Enabling it on a trusted network
  lets anyone on the configured local subnet use Home and Run without pairing.
  Engineer access still requires the password.
- **Settings → Access** shows the extra rights of each paired device: jog, outputs, motors,
  points, connect, programs. They replace the six `elbot-pendant*.id` files, which are taken
  over once. The pendant needs no new firmware.
- The command that starts a detector can be allowed only at the computer that runs the app, or
  there with `deltax-pro remote detectors` when it runs without a window. A paired browser no
  longer can.
- A plugin that links a phone asks before it turns on remote access. A robot moved by phone is
  written in the journal under the plugin's name, and stops when the plugin's control switch
  goes off.
- With **Check new ports automatically** off, connecting the project's devices opens only the
  ports known to be theirs.
- AI may stop a program also while AI control is off.

### Words and controls

- The same thing has one name in every panel, plugin, pendant text and guide, above all in
  Vietnamese: dụng cụ, vật, ô, thùng, ngõ ra, Về gốc, DỪNG. Saved programs keep their
  comments. The plugins and the pendant show the new words from their next version.
- The problems of a program, and why it stopped before it started, are told in Vietnamese when
  the app is.
- A failed action says what went wrong in one sentence of the app's language. When macOS,
  Windows or Linux refuses a port, camera or file, the message says that, not that an engineer
  is needed.
- A number field keeps what you typed and marks it when it is wrong, instead of putting the old
  number back without a word.
- Every question before something is deleted or lost looks the same and starts on **Cancel**.
- **Make from** and **+** in the Program panel list the same tools, with the plugins that write
  programs. **Commands** (Ctrl/⌘ K) can save the project as a file and open one.
- The operator screen names the robot when the robot is offline, not the conveyor.

### Programs

Tested on simulators only.

- **Each program that requires manual `#Checked` confirmation has its own check.**
  After verifying the program on the relevant equipment, tick **Checked on** in the
  Program panel. Until then, the app refuses to start that program on a real device,
  including from the operator screen or a PLC. Changing the program, a point it uses
  or the robot's tools clears the check. Opening a `.dxproject` file requires a new
  confirmation. Programs without a manual check can still run without this prompt.
- The programs the app and its plugins write name their variables after themselves
  (`#Tray_Speed`), so two of them in one project no longer change each other. Programs you have
  keep their names.
- A loop named like a taught point wrote over that point. Such a program now does not start and
  says why. A point has one value: writing `#Pick.X` moves the point `Pick`.
- **Pallet** no longer picks up a part that failed its check.
- Plugins that write programs need this version of the app (plugin calls 4).
- **A program that ends early stops every belt and slider it started**, also after an error
  in Vision. Before, only the device it commanded last was stopped, so a belt could keep
  running. Outputs stay as they are.
- **Dry run** shows when the vacuum of a Delta X S is on, and the part it carries.

### Emergency stop and damaged files

Tested on simulators only.

- While the emergency-stop signal reads pressed, or cannot be read, nothing moves: no
  program, no Home, no jog and no conveyor, from the app, a PLC, a plugin or an AI
  assistant. Before, only programs were refused. **A project with an emergency-stop signal
  now waits for its I/O module before anything moves.**
- Losing that signal while a conveyor or a jog runs by hand stops it with a fault.
- A damaged line setup locks the cell until it is saved again, and says so. Before, the app
  went on without watching the emergency stop.
- A line at the top names every file that is damaged or cannot be saved. The file as it was
  is kept, and a failed save is tried again.
- A damaged operator setup refuses Run until it is saved again. Stop on the operator screen
  stops every program it started, also when one was deleted since.
- A deleted product or Vision job never passes its place on to the next one made. What a
  product uses cannot be deleted, and products follow a program that is renamed.

## [1.0.0-beta.8] - 2026-12-23

This beta adds stop-to-fill carton packing, automatic logo alignment and
hands-on training for D600 and Elbot. The new packing cycles were tested
on simulators. Validate your equipment, signals and taught positions
before production use.

**Compatibility.** Existing Pro projects keep their programs. Create a new
project to use the new packing options. Import from Delta X Software 2 and
the startup scan for its settings have been removed. Individual program
files can still be opened.

### Conveyor packing

- Choose **Indexing** in **Pack into cartons** to stop the second conveyor
  for each carton and advance after the last lift. Try it with a simulated
  X Conveyor and logo alignment. Site projects support a PLC index request
  or an X Conveyor with separate stop feedback.
- Align printed pouches in **Pack into cartons** on four-axis Delta X S
  D600 and D800 robots. New projects can turn W using a measured 360°
  direction and a reference angle. Try it with the marked practice pouches.

### Elbot control and training

- The [Elbot touch pendant](https://github.com/trungdoanhong/DeltaXSoftwarePro/tree/v1.0.0-beta.8/tools/elbot-pendant)
  works through Remote. Review existing pairings before enabling Remote.
  Paired operators can request Home. Jog, digital output, motor, teaching
  and connection controls require additional permissions. Pendant firmware
  is installed separately.
- Learn Elbot pick and place and palletizing in ten Delta X Academy lessons.
  Replay the arm in 3D, teach a fixed pickup, fill a 2 × 4 tray, stack two
  layers and practise resuming a partly filled tray on the simulator.
- Read Elbot joint angles and M463 from Diagnostics after a stop. Motion,
  I/O writes and Home configuration retain their existing restrictions.
- Inspect Elbot X S drive status and settings in Console → Diagnostics
  while stopped or faulted. A rejected command stays in the input for
  review. Diagnostics never resends it.
- Set the current Elbot pose as Home (M209) in Control → Diagnostics.
  Check the six joint angles and confirm once. Saving the reference does
  not move the arm. Check taught points before running a program.
- Fixed an older Cartesian sample overwriting a newer Elbot angle reading.
- Elbot Control now shows the arm in 3D alongside joint and Cartesian jog,
  taught points, I/O, tool setup and diagnostics. Jog one step in a taught
  work frame, preview a path and copy its coordinates into a new program.
  Label pins in the project and inspect the last drive readings by joint.
- Fixed absolute TCP steps when a previous command left Elbot in relative mode.
- Elbot on the X S controller now has separate controller and flange I/O
  in Control. Read all inputs, switch digital outputs and set analog levels
  on P0 and P1 using 8-bit or 16-bit commands. Tested in simulation.

### Delta X Academy and workspace

- Vision Conveyor Packing adds 20 Academy lessons, a two-belt D600
  simulation and a practical exam. Configure the carton and belt speeds,
  inspect the print direction and create a separate simulator project.
- Vision can identify the marked end of a rectangular colour blob.
  Tracked objects now expose Directed for full-turn measurements.
- Delta X Academy 2.0 adds a five-chapter learning path, 3D playback,
  guided and independent practice, saved scores and seven recovery drills.
  Build a cycle in a separate D600 exam project and verify the positions
  and angles of six simulated parts.
- Delta X Academy guides 15 D600 lessons in the workbench. The simulated
  project keeps your taught points, programs and tray after the guide closes.
  The guide now points to individual controls, frames the tool and tray in
  3D, compares pickups and releases with the tray and suggests how to recover.
  Each lesson has a practical question. Retry keeps earned marks.
- Weld, Paint and Print share a responsive inspector and preview layout.
- New browser practice projects start without unrelated demo programs or points.
  The four-axis D600 preview reports the fitted wrist and simulated home height.
- Practise camera-guided picking from a vibratory feeder with a simulated
  four-axis Delta X S D600. Choose up to eight tray pockets.
  The simulator refills after each group of three if more pockets remain.
  Dry runs keep the fitted axes of the simulated robot.
- The 3D view now reads alpha from short and full CSS hex colours in packaged builds.
- The operator screen waits for Home to finish and requires a fresh Home
  after a latched STOP even when initial homing is optional.
- Plugins can declare bilingual search terms in `plugin.json`. Exact STOP
  requests stay first in Commands. Navigation to taught points and Vision
  Home Recovery now waits for the Control panel to mount.
- Esc now requests STOP even in text fields and dialogs. Use the close button
  to dismiss a dialog without stopping. The workbench shows when a robot
  needs homing after STOP, and a deliberate stop in the mock no longer appears
  as a program failure.
- Control and Program show their companion panels. Vision and plugins expand
  for more room. Narrow windows offer a panel switcher. Secondary labels and
  log metadata are easier to read in light and dark themes.
- Search for 3D, taught points, ChArUco or an available plugin from Commands.
  Installed plugins put Open before their permission details.

## [1.0.0-beta.7] - 2026-12-16

Try Vision Home Recovery on a simulated Elbot. The remote Home calibration
feature is separate and can change a real robot's reference. These changes
have not been validated on physical hardware.

### Added

- [Vision Home Recovery](https://github.com/trungdoanhong/DeltaXSoftwarePro/blob/v1.0.0-beta.7/docs/vision-home-recovery/README.md) for the built-in
  Elbot simulator. Compare joint solutions and export the two ChArUco boards
  as PDF or SVG. Confirmation leaves Home and the device unchanged.
- A paired remote engineer can review and explicitly confirm an Elbot Home
  reference for one connection. This is separate from the simulator experiment.

### Fixed

- A long press on a touch jog button no longer opens the browser menu during a hold.

## [1.0.0-beta.6] - 2026-12-15

This beta adds Elbot simulation, 3D playback and practice cells. Weld, Paint
and Print are separate plugins. Weld previews run on a simulated Elbot only.
The new Elbot and phone workflows have been tested in simulation. Trials on
a physical robot are still pending.

### Added

- **Delta X Weld 0.4.4** lets you pick an edge on a plate, joint, box or pipe
  and move the seams with the part. Adjust torch angles in 3D, review possible
  contact and scrub through Elbot poses. Follow the arc layer by layer with the
  full arm in a second view. Five tabs in a single sidebar leave more room for
  the 3D preview. Includes phone and DXF drafts, offline measured offsets and
  CSV simulation records. A simulated Elbot alone can run the preview. Source
  fault testing is optional. Simulation only, with no welding output.
- Weld, Paint and Print share keyboard navigation across tabs, numeric fields
  with optional units and touch-sized actions through the plugin SDK.
- Maximize the active workbench panel or restore the layout from its tab.
  The application STOP stays visible.

- **A path through several points.** `PATH BEGIN F20 OUT D0 S50 E0` … `PATH END` runs a
  robot's moves between them as one path: an Elbot goes round the points without stopping,
  slowing only at sharp corners, with the output on along the whole path. For glue and
  sealant along a part.
- **Delta X Paint.** A plugin for glue and paint on the Elbot: beads along a DXF or SVG
  drawing laid on a work frame, and a face painted by zig-zag passes with the gun square to
  it, the passes spaced from the spray's width and the gun switched past the edges. It writes
  the program and tries it in 3D.
- **A practice report.** A run on the simulators tells, on the operator screen and in the
  production journal, how many parts the simulated tool truly took, how many times it missed,
  and how far from the parts' centres it took them on average: a calibration 5 mm off still
  takes the parts, and now shows as 5 mm.
- **A Pack into cartons template.** New project → Pack into cartons makes a packing cell
  that runs on the simulators at once: the practice belt's parts go into the cartons a
  practice light barrier sees on a second belt, and the operator screen counts the cartons
  that left full and short.
- **A practice light barrier.** A belt sensor on a simulated device can be played by the app:
  practice cartons pass it, one every so many mm of the belt's travel, and the input goes
  dark while one passes. A cell with cartons can be set up and run on simulators alone.
- **A sensor on a belt, and cartons.** A belt job takes a Sensor (Vision, step Output): a
  PLC's signal or a robot's input. The app keeps where the belt was each time it saw
  something, so a carton is placed from that moment, not from when a program read the signal.
  `waitSensor` waits for the next one and `addCarton` puts the places of a taught tray on the
  job's list as one carton; `#<list>.Cartons` counts the cartons seen, full, short and open.
- **Claim only what is still in reach.** On a moving belt, `claimObject` leaves out a part
  or a place that will have left the robot's reach by the time the robot gets there and has
  picked, from where it is, its speed and the belt's.
- **The cell in 3D.** With 3D on, the Workspace panel's Cell button draws the table, the
  keep-out boxes, the belts and what each calibrated camera sees around the robot.
- **Play a dry run in 3D.** After Try in the program editor, Play in 3D plays the program
  on the robot in the Workspace view: the arms follow its path, a timeline can be played or
  scrubbed with the program line, and a box or the table turns red when the tool enters it.
  Nothing is sent to the robot.
- **The other robots of the cell in 3D.** With Cell on, the 3D view draws every robot
  that is calibrated with a camera this robot is calibrated with too, where that camera says
  it stands, posed where it is now. A belt whose vision job has no camera (cartons put on
  its list by a sensor's program) is drawn where its places lie, and belts run on past every
  robot's reach.
- **The whole cell in 3D.** With Cell on, every robot stands on its stand, the belts are
  conveyors with a frame and strips that run with the belt, and the parts and cartons the
  tracking holds ride on them; a gripping tool holds a part and a carton keeps what was put in
  it. Cameras, the sensor of a belt without a camera and a cabinet for each PLC are drawn too.
  Two robots standing so near that their stands would be one in the other turn red, with a
  note saying how far apart they need to be. Each robot carries its tool (suction cup,
  gripper…), its tip where the robot reports, so that the wrist and the tool no longer go
  through the belts; two belts side by side keep apart, and what leaves a belt's end is no
  longer drawn.
- **Places on a belt without a camera reach every robot in its own coordinates.** They are
  given in the coordinates of the project's first robot; another robot calibrated with a
  camera the first one is calibrated with too gets them from `claimObject` in its own, and
  asks for its area in its own, without a shift written in its program.
- **Move taught points and keep-out boxes in the 3D view** (Move points and boxes): drag
  one, with its X and Y beside it; it is saved when you let go. A point the robot cannot
  reach is not moved. Add a box puts a new keep-out box in the middle of the table.

- **Practice that tells the truth.** A simulated robot's suction takes a practice part only
  where its tool truly is: the part is then gone from the practice camera's picture, a part
  let go on the practice belt rides on, and a tool that comes down beside every part, or too
  high above one, takes nothing. Where each simulated robot truly stands (Control →
  Obstacles and tool) and where each practice camera hangs (Vision, step Image) can be set,
  so a calibration that is off shows as misses, as on a real cell. The variables
  `Practice.Taken`, `Practice.Missed` and `Practice.PutDown` count them, and in 3D a miss
  leaves a red ring where the tool came down.
- **Practice with your own parts.** Vision, step Image, of the practice camera or the
  practice belt: *Add a part from a 3D file* reads glTF/GLB, OBJ with its MTL and textures,
  FBX, 3MF, USDZ, STL or PLY, shows it lying on the table to set its unit, the side it lies
  on and its colour, and keeps it in the project (`objects/<id>.glb`). Tick the project's
  parts to lay them on the practice table or send them down the practice belt, in shares,
  spaced and turned at random. The practice cameras draw them from above with their
  textures, a simulated tool takes one only inside its outline and no higher than its top,
  and the 3D view draws the model on the belt, in the tool and in the carton.
  No 3D file at hand: *Simple shape* makes a box or a cylinder from its sizes and colour,
  with a photo of its top if you have one.

### Changed

- **Vision's start page.** Without a job, Vision now puts New job first, then the practice
  scenes as cards grouped by what they teach (find and pick, check and read, hard cases),
  each with a picture of its scene, in place of ten buttons and a long paragraph.
- **The cell is laid out in one place.** Where the other robots stand, what each camera sees
  and where each belt runs are worked out once by the core, as the programs use them, and the
  2D cell map, the 3D view and the browser preview all draw that. Before, the window worked
  them out again on its own and the 2D and 3D views drew the belts differently.
- **A belt's width and a tool's length can be set**: Vision, step 4 → Belt width, and the
  Control panel's Obstacles and tool → Tool length. Not set, they are drawn as usual ones.
- **In 3D a tool holds the part its program claimed for that robot**, not the one nearest it;
  the flat strip drawn under each conveyor is gone.
- **Delta X S is one robot in the model lists, with its size beside it** (400, 600 or
  800 mm) instead of three lines D400, D600 and D800: on the start screen, for the
  simulator, in Add device, in Change model and in New project. A robot that says its size
  when it connects is still recognised on its own.
- **A simulated Delta X S can change its size** from its menu in the device list (Change
  size…): it reconnects as the new size and keeps its id, name and taught points. Before,
  the simulator had to be removed and started again.

### Fixed

- The workbench keeps STOP visible when touch controls need a second row.
- Switching dry runs refreshes collision markers even when their names and
  timestamps match. Weld discards late previews after STOP or a project change.
- **A try follows the tool a program picks.** After `useTool("Gun")`, a dry run drew
  the path, the trail and the collisions at the gun's tip; it kept the tool in use when the
  run began.
- **A cell no longer slows down when nobody is at the computer.** macOS put the app to sleep
  (App Nap) when its window was covered and the user away: its timers ran late, a running cell
  lost a part in five and, after 20 minutes, faulted on a PLC timeout. While a device is
  connected the app now tells macOS, and Windows, that it must stay on time; while programs
  run the computer does not fall asleep either (the display may).

- **A belt camera keeps looking when the encoder's reports come in late.** When the
  computer was held up for a second (another program using every core), the encoder's
  reports came in late and `captureAndDetect` stopped its program with "the encoder has not
  reported its position lately": the camera stopped and the robots had no more parts. Such a
  picture is now left out and counted in `#Tracking.<n>.FramesSkipped`, and the next one
  counts again; the program still stops when the encoder stops reporting.
- **The Delta X S D600 in 3D has one open side on its electrics box.** Its model showed the
  openings for the controller's ports on two sides of the box; the second side is now closed,
  as on the robot.
- **`addObject` into the list of a vision job with no camera works** (places a sensor's program puts on
  a belt): it turns the belt's encoder on first instead of failing, and
  `updateTracking` does too.
- **A dry run of a robot standing at home starts at home without a note**: the twin is no longer
  sent to the real robot's home position, which lies above the area moves may go to, so the
  note "could not go where the real one stands" no longer appears.
- **A dry run's collisions and its notes name the robot** ("Delta X 3 starts not homed") instead of its internal id.
- **Add a device in an empty Control panel opens the Add device dialog** where you are,
  instead of leaving the project for the start screen.
- **The 3D view of the Delta X S D400 and D600 now draws axes 5 and 6** when the robot's
  Axes count includes them. Their CAD has no wrist for those axes; the D800's, on the same
  platform, is used.
- **A Delta X S set to 5 axes no longer shows the axis 6 motor**, its pulleys and its
  sensor hanging beside the wrist: they were drawn with axis 5 and stayed when axis 6 was
  hidden. All three sizes.

## [1.0.0-beta.5] - 2026-12-09

### Changed

- **The operator screen says "Not ready" before Run, not an error after it.** When a camera
  job the programs look with has no camera, or a New project cell made on the simulator has
  not been checked on the real robot, Run stays off and the band says what is missing in
  plain words ("Tell the engineer"). An error from a program is shown as a plain sentence,
  with the technical message below it as details; a camera job without a camera says so in
  the camera card.
- **The two stops on the operator screen say how they differ**: "Stop the run" ends this
  run (Home before the next one), STOP halts everything at once, like Esc. STOP is DỪNG in
  Vietnamese, as in the main window. The way out is a button with the word Exit, not a
  lock alone.
- **No more editing a program to run a template on a real robot.** `#Checked` is a project
  variable; under Control → Taught points, tick "These positions were checked on the real
  robot". Programs made before keep working as they were.
- **New project**: the dialog says which step it is (1 of 2, 2 of 2), the camera line is
  "Pictures from" and says a real camera is chosen later in Vision, and a cell made for a
  real robot ends with a Connect the robot button that opens Add device.
- **Run project** tells where the operator screen's programs come from (its products) when
  the project has products.
- **Vision**: real cameras come first in the camera list; the practice cameras are grouped
  at its end.
- **The main window opens with Console, Variables and Plugins**, the console in a low strip.
  A saved layout is kept. With no plugin installed, the Plugins page has a button to the
  store ("Cửa hàng" in Vietnamese, no longer "Chợ").
- **Names of taught points in the 3D view no longer print over each other**: a name that
  would cover another one hides until the view turns; the names are bolder.
- **Narrow windows**: the project's name keeps about a dozen letters (the labels of the top
  bar give way first, below 1000 px, with the bare program count), and a group's tabs
  scroll sideways with the open one in view instead of hiding it in a drop-down list.
- **Smaller things a newcomer stumbled on**: one of something is said in the singular ("1
  variable", "1 run"); a port where no Delta X device answered reads the same, and as
  plainly, in Add device as on the start screen; a project that is gone is "Not found"
  everywhere. Vision's Output step is ticked only once the job has parts, and "unclear"
  says what it means. The command palette shows that Esc closes it (STOP's Esc works
  outside it). The operator screen's two fault counts are "Device faults" and "Program
  errors", each explained, and days are written with the month's name (7 Dec, 7 thg 12).
  Installing a plugin folds its size and fingerprint into Technical details. Motion
  settings say in a few words what each value does, PWM outputs are marked PWM, and
  Obstacles is "Obstacles for dry runs".

## [1.0.0-beta.4] - 2026-12-09

### Added

- **A folder of pictures as a camera.** Vision → Image → camera → *A folder of pictures…*
  shows the folder's pictures (png, jpg, bmp) by name. ◀ ▶ over the picture, or ← → with the
  panel in focus, show the one before or after, so one job's parts can be tried on many
  samples quickly; a program takes the next picture each time it looks. Tried with the
  owner's inkjet photos; no camera or robot involved.

- **Delta X Print, a plugin for 3D printing with a paste.** Any Delta X robot prints clay,
  porcelain, cream, chocolate, mortar or plastic: a vessel made from numbers, an STL file or
  a drawing becomes a spiral or level layers with walls and a solid bottom, with a texture
  or rounded corners, laid by the robot's own tool (a valve, a pump's level, an extruder
  axis, or your own lines). Hooks add waits, an input, the operator, or a lift on a slider
  between layers. Recipes are kept with the project and can be copied out and shared. The
  page writes the GScript; you read it and run it. It is in the plugin store (Plugins panel →
  Store). Tried on the simulators only.

- **GScript reference panel.** A book button in the program editor opens *GScript
  reference*: nine short lessons, from a first program to the camera, each with a program to
  insert and try with Dry run, and every keyword, command and function to search, with its
  example. The language is described in English and Vietnamese, also in the editor's hover
  help; a device's own commands (G-codes, M-codes) in English, as its documentation has them.

- **Plugins with more rights.** A plugin may now ask for data: camera pictures of a vision
  job, the production journal, the devices and their log, the project's variables, a folder
  of its own in the project, files the user picks, and network addresses its file names
  (shown at install, with a warning when it may also see camera pictures). An update that
  asks for more says so first. Tried with the simulator and the practice camera.

- **Plugins that control the cell.** A plugin with "devices.control" may run programs,
  home, jog, move, set outputs and belts, through the same checks as the app's buttons,
  only while someone at the computer turns on **Allow this plugin to control** (off each
  time the app starts) and only while the cell is in Manual. The top bar names it, the
  production journal lists every command it gave, and Esc and Stop win. Tried on the
  simulator only.

- **Plugins with a helper program, and plugin panels.** A plugin may bring a program the
  app runs outside the frame, with the computer's full rights: from a file only in
  **Developer mode** (Plugins panel), from the store only after a review of that file. A
  helper can be a finder for Vision (**Use a plugin's finder** in a job's Parts step): the
  app drops its late answers and parts no robot reaches. A plugin may also open as a panel
  of the workbench (**+ Add panel**).

- **Delta X Learn, a plugin to teach Vision your parts.** One page, five steps: **Collect**
  pictures with a vision job's camera (one, a series that skips pictures like the last
  ones, or files), **Label** them (Vision's own finder proposes boxes, and so does the model
  once there is one; straight or turned boxes, keys and touch), **Train** on this computer
  with one button (Ultralytics YOLO, on the GPU when there is one, with progress and mAP),
  **Test** on pictures kept apart (what it missed and got wrong, a confidence slider, the
  speed here, and the model next to Vision's own finder on a live picture), and **Use** a
  version as the finder of a vision job (one part per class, versions v1, v2… kept with the
  project, roll back). Pictures Vision was not sure about wait to be labelled for the next
  version. Training needs Python with Ultralytics: the page installs it after asking. It is
  in the plugin store (Plugins panel → Store). Tried in the plugin stand-in and end to end on
  the practice belt; not on a real camera.
- **Delta X Learn: train on another computer.** **Save a training package…** puts the
  pictures, labels and training settings in one `.dxlearn` file; **Open a training
  package…** in Delta X Learn on the computer with the graphics card loads it (after asking
  when it would replace pictures there). That computer trains, **Save the model…** writes a
  `.dxmodel` (the model with its classes, mAP and confidence), and **Bring in a model** here
  takes it back as the next version, warning when the labels changed since the package was
  made. The collecting computer needs no Python. Tried in the plugin stand-in; not between
  two computers.
- **Vision: Delta X Learn in the Parts step.** A line points to it, and plugins get two calls
  for it: `vision.found` (a picture with the parts the job's finder saw) and
  `vision.useFinder` (a job finds its parts with the plugin's finder).

- **AI: dry runs.** An AI assistant connected to the app can try a program before anyone
  runs it (the MCP tool `dry_run`): the program is played on a simulated copy of the cell,
  robots homed where the real ones stand, much faster than real time. It answers how the
  run ended and on which line, the cycle time, where each robot went, how often its tool
  came on, what the program printed and the variables it changed. Nothing in the app
  changes and no robot moves, so it works without "Allow AI control". Real cameras and the
  PLC are not part of it. Tried on the simulator only.
- **Dry run in the program editor.** A **Dry run** button next to Run tries the program as it
  is in the editor on the simulated cell, and a *Dry run* tab under the editor says how it
  ended, the cycle time, each robot's travel and how often its tool or outputs came on, and
  any collision, with a link to its line. The real robots do not move.
- **Obstacles for dry runs.** In the Control panel, *Obstacles* takes the table height under
  a robot and keep-out boxes (a feeder, a camera stand). A dry run, in the app or by an AI
  assistant, reports a tool that goes below the table, into a box or into a vision bin's
  wall or floor, with the line. They are not sent to the robot and do not stop a real run.
- **Touch mode.** On a screen you can touch (a touch panel paired at the remote door, a
  tablet) the app turns on bigger buttons, taller tabs and its own on-screen keyboard: a
  number pad for numbers, the full keyboard for text and the engineer password. The keyboard
  never takes the focus from the field and has no Esc key (Esc stays STOP). Settings →
  General → Touch screen: Auto, On or Off, kept for each screen. On the operator screen,
  values get − and + buttons and, in touch mode, products are big tiles. Tried in the mock
  interface (mouse and an emulated phone) only, not yet on a real touch panel.

- **A number pad on the pairing screen.** A browser at the remote door types its pairing
  code with on-screen number keys, so a touch panel with no keyboard (a board computer's
  touchscreen, a tablet) can pair. On a touch screen the code field no longer takes focus
  first, so a phone's own keyboard does not cover the pad. Tried in the mock interface only.

- **Vision: `detect` and HDR on a camera fired by a sensor.** On a belt job whose camera a
  sensor fires, `detect` now takes the newest picture the sensor fired since its last call
  (waiting for the next when none came), so a program looping on `detect` gets one picture
  per part. HDR now works on such a camera too: the two other exposures are taken right
  after the sensor fires. Tried on the simulator only.

- **Vision: kinds of look-alike parts.** Parts found alike (same size and colour) are
  sorted by their details into kinds learned in the app: name the kinds, click a few
  examples of each on the picture, train. Programs read `Kind`; a part like none of the
  kinds is left unclear. **Try telling look-alike parts apart** makes the practice. Tried
  on the practice camera only.

- **Vision: a camera on the robot's arm, and several cameras in one job.** A camera fixed
  to the robot is calibrated once with the robot at a height (**The camera rides on the
  robot**); then every picture taken at that height gives the parts in robot coordinates
  wherever the robot looked from. A job may add up to three **More cameras** over the same
  table: one picture of each, and a part two cameras see is listed once. **Try a camera on
  the arm, and two cameras** makes both practices. Tried on the simulator only.

- **Product changeover.** In the operator setup each product names the Vision jobs its
  programs use: a program asks for `detect("Parts camera")` and gets the chosen product's
  job, so changing the product changes what the camera looks for without editing the
  program. The product changes by the operator, by a PLC (its number), or by a program that
  read a code on the part or the tray (`selectProduct`, with the codes set per product).
  While the cell runs it changes only to a product with the same programs, and the
  Production panel starts a new run for it. Not yet tried on a real cell.

- **Vision: tilted parts in a bin, and real 3D cameras.** The top of each part in a bin is
  measured as a plane, so a part leaning on another is found with its true size and gives
  **Tilt** and **Lean** (the way its top faces). **Tilt at most**, in the Tool settings,
  keeps a part leaning more than the tool takes out of the list (*unclear: tilted*). A small
  bridge program, `examples/depth/deltax_depth_bridge.py`, serves an Intel RealSense, an
  Orbbec or saved depth pictures to the app. Not yet tried on a real 3D camera.

- **Vision: defects learned from good parts.** A new check for parts found by their shape,
  **Defects (learned)**, learns how good parts look and how much they vary from a few good
  ones (click each on the picture, or learn every part shown); anything outside that
  variation is a defect, with its size and place. No bad part is needed, and a lamp that is
  brighter, dimmer or lower on one side is matched before parts are judged. Not yet tried on
  a real camera.

- **Vision: printed text and larger codes.** In the Parts step, **Read text** teaches a part
  that reads printed lines such as lot numbers and dates: drag a box round one line and type
  what it says; more characters are taught the same way. A **format** (`9` a digit, `A` a
  letter, the rest itself) says what each line must be, so look-alike characters are told
  apart and a line that does not fit is not read. Lines are read turned any way; programs
  get the line in `Text`. **Try reading printed text** sets up a job on the new practice
  camera **Practice text**. Codes: QR codes of every version (up to 177 × 177 modules) and
  rectangular Data Matrix are read too. Not yet tried on a real camera.

- **Production: every part written down.** `logPart("P")` after `readDetection` writes a
  checked part or a read code in the production journal while the cell runs. The
  Production panel then shows how many parts passed and failed, why parts failed, the mean,
  spread and **Cpk** of each measurement with its latest values against the limits, and
  every part (CSV too). **Keep pictures of failed parts** (Output step) saves each failed
  part's picture with the part outlined, and **Find a part by its code** searches the whole
  journal for a lot number or a serial. Not yet tried on a real line.

- **Vision: picking from a bin.** A job on a depth camera (the new **Practice bin (3D)**, a
  16-bit depth picture file, or a 3D camera's program answering the Delta X 3D API) finds the
  parts on top of a pile by the size of their top and gives only those the tool reaches
  without touching the wall or a part beside them, highest first, each with the Z of its
  top. The camera is calibrated from three or more points touched with the tool.
  **Try picking from a bin** sets up a practice job. Not yet tried on a real 3D camera.

- **Vision: shiny and clear parts.** Under **Light** in the Image step, **Leave out glare**
  fills small burnt-out reflections in before parts are looked for, **Backlight** finds a
  clear part on a backlight by its dark rim and counts what it encloses, and **HDR** merges
  each picture from three exposures (an industrial camera with an exposure set). The user
  guide has a light and filter table. **Try shiny and clear parts** sets up two practice
  jobs, on new practice cameras **Practice glossy** and **Practice clear**. Not yet tried on
  a real camera.

- **Vision: pictures on a trigger.** Under **Pictures** in the Output step, a belt job can
  take its pictures every so many mm of belt travel, or when a sensor fires an industrial
  camera's input line, with an output line flashing a strobe during the exposure. Every
  triggered picture is kept and stamped with the moment it was taken, and
  `captureAndDetect` takes them in, in order: on a fast belt no part is missed and none is
  listed twice. The practice belt has a simulated sensor. Not yet tried on a real camera.
- **Vision: read codes.** In the Parts step, **Read codes** adds a part that reads QR
  codes, Data Matrix and the barcodes Code 128, EAN-13, UPC-A and Code 39, turned any way,
  with their text: nothing to teach. Programs read `Text` and `Code` (its kind) to sort or
  check by the code. A new practice camera, **Practice codes**, has nine labels, and **Try
  reading codes** sets up a job for them. Written in the app (no library), not yet tried on
  a real camera.
- **Vision: check parts.** Under each part in the Parts step, **Checks** measures every
  part found and passes or fails it. On the good sample of a part found by its shape, draw
  a **Distance** (edge to edge along a line), a **Hole** (diameter, and how far it moved), a
  **Present** area (how much it looks like the sample) or **Spots** (scratches, dents, dirt:
  the largest spot that differs from the sample); a part found by colour checks its
  **Width** and **Length**. Each check has limits; the picture says Pass or Fail with the
  checks drawn on each part, and programs read `Pass`, `Failed`, `Checked` and
  `Checks.<name>` to push a bad part aside, count it or tell a PLC. A new practice camera,
  **Practice checks**, has good and bad metal plates, and **Try checking parts** sets up a
  job for them.
- **Plugins** (panel **Plugins**). A plugin adds a tool to the app: install it from one
  `.dxplugin` file after seeing what it may do, turn it off, remove it. It runs in a sealed
  page with no network and never moves a device: it reads the project and writes taught
  points and programs under its own name, which you read and run yourself. Plugins are used
  only at the computer, not by AI clients or the remote door. Esc in a plugin is STOP.
- **Delta X Art**, the first plugin (`plugins/art`): a robot with a pen becomes a drawing
  machine. Patterns (spirograph, harmonograph, flow, Truchet tiles, rings), a photo turned
  into a spiral, squiggles or hatching, or an SVG / DXF; paper placed by size or taught by
  three corners, a tilted sheet followed point by point; one to three pens, the robot
  waiting over the corner of the sheet while you change the pen; a preview, the ink and the
  time, then one program in the editor.
- **Delta X Touch**, the second plugin (`plugins/touch`): a robot with a touch pen becomes
  a finger for testing phones and touch screens. Teach three spots of the screen and the
  plugin knows where every pixel is, tilt included; lay taps, double taps, long presses,
  swipes, drags, waits and typed text on a screenshot; repeat blocks; have a vision job
  check the screen between steps; test several devices in a jig. Ready-made tests: an
  accuracy grid, lines, an endurance run. A recorder page for the phone logs every touch,
  and the report measures that log against the test: the error of each touch in mm,
  touches not felt, pass or fail. The plugin writes one program to read and run. It is
  in the plugin store (Plugins panel → Store). Tried on the simulator only.
- **The plugin store** (Plugins panel, tab **Store**): plugins reviewed by Delta X, installed
  in one click after seeing what they may do. The app checks the store's signed list and that
  each file is the one the list names; a new version is offered as an update and installed
  only when you choose. A plugin the store withdraws is turned off on every computer that
  reads the list, with the reason, and cannot be turned on again. Plugin authors: see
  `plugins/README.md` for the SDK and how to get a plugin into the store.
- **Make your own plugin, with an AI assistant** (Plugins panel → *Make your own plugin*):
  the plugin starter kit (`plugins/starter`, `npx degit trungdoanhong/DeltaXSoftwarePro/plugins/starter my-plugin`)
  needs no copy of the app. Open it in Claude Code, Codex or Cursor and say what you want:
  its `AGENTS.md` gives the assistant the rules, the calls and how programs must be
  written. `npm run dev` runs the plugin in a stand-in for the app, sealed as in the app,
  answering its calls the way the app does on a sample project and checking every program
  it saves; `npm run check` finds what the app would refuse; `npm run build` makes the
  `.dxplugin` file.
- **Vision: find parts by their shape.** In the Parts step, set **Find by** to **Shape** in
  the proposal: the app teaches the part's outline (drawn on the picture) and finds it
  whatever its colour and the light, at any turn, touching another part or partly hidden.
  Its direction `A` is given over a whole turn (−180° to 180°) when it looks different every
  way round, so a program can put every part down facing one way. **Leave out an area**
  drops edges that are not the part; Fine-tune sets how much of the outline must match.
  **Pick point**: click on the part where the robot should take it (an L, whose middle is
  off the part); the point turns with every part found. A new practice camera, **Practice
  shapes**, shows grey parts on a grey table to try it.
- **Workspace view: the robot in 3D** (button **3D**, Delta X 2, Delta X 3 and the three
  sizes of Delta X S, with the shaft of its fourth axis and, on the D800, the wrist of its
  fifth and sixth). The robot
  is drawn from its CAD, with its real arms, rods and platform, posed where it is now and
  moving with it, inside its reach and with the taught points. Drag to turn the view, wheel
  to zoom, double-click for the front view. It only draws: nothing is sent to a device.
- **The axes a robot has** (Control panel, **Axes**: from 3 up to every axis of the model,
  6 on a Delta X S). The position, the jog buttons, *Go to a position* and the 3D view show only
  the axes the robot has fitted (W, then U, then V); each robot of the project keeps its
  own. Nothing is sent to the robot. A project imported from Delta X Software keeps its
  DOF choice.
- **Workspace view: the cell** (button **Cell**). The view from above now also draws what
  is around the robot, in the robot's millimetres: the frame each camera sees, the belt
  and the way it runs, the pick window of the open program, the parts of the last picture
  (belt parts carried on with the belt), a ring on the part the program is going for, and
  the trays by name. Both views shrink to hold a camera or tray outside the reach. It only
  draws: no command is added and nothing is sent to a device.
- **Vision calibration: the chessboard counts itself.** *Find the board* no longer asks for
  the number of inner corners: the app takes the biggest chessboard in the picture and
  counts them, so only the square size is typed. A board partly outside the picture is
  found as the part that shows. Untick *Count the corners in the picture* to give the
  count yourself, as before.

### Changed

- **Vision, reading printed text on real codes.** Inkjet and dot codes printed sideways
  on sachets and bottles, several lines set close together, faint dots beside bold ones,
  shine and a textured ground now read. Each line is found from its whole block of print
  and measured against its own ink, so a faint line next to a bold one is no longer lost
  and the grain of the ground is not taken for print. When you teach a line, a new choice,
  **Reads** (→ ↓ ← ↑), says which way it reads; a tall box starts at top to bottom. Tried
  on six photos of real codes on dark sachets and a bottle: 13 of their 15 lines read
  right, none wrong; a very faint code read at 63 % (under the 75 % bar) and one line at
  74 %. An embossed code on white reads 1 line of 5. Not tried with a camera yet.
- **Vision, finding by shape**: a part that looks alike turned half round (a plate with a
  hole at one end and a mark at the other) is no longer found the wrong way round.
- **Delta X S**: the profiles of the three sizes now give the arm lengths and the joint
  limits of the robot's firmware, so the app also refuses a position the arms cannot reach
  (a few corners at the top edge of the D400 and D600 workspaces). Not tried on a real robot.
- **Operator screen**: a Run whose program stops on an error no longer looks like a good
  start. A red band says which program stopped, at which line and why, and to tell the
  engineer, until the next Run; the totals count such Runs as *Stopped by an error*.
- **One red button**: STOP (Esc) is the only red button. The device, program and project
  Stop buttons are neutral; on the operator screen the button that ends the run reads
  **Stop the run**.
- **Run project** with no program chosen yet opens the list with **Save and run**. It says
  which program stopped on an error right after the start.
- The **Vision** and **Production** panels are tabs of the default layout (Reset the panel
  layout to get them), and the program toolbar has **Make from…** for the tray and the
  drawing helpers.
- Notes in the corner close by themselves (errors after 10 s) unless the pointer is on
  them, and the same note again shows ×2 instead of a second one. A jog outside the
  reachable area is said under the jog buttons.
- **Control**: the three speeds are told apart (jog speed, speed of this move, default
  speed) and the motion settings explain themselves when pointed at; the taught-point
  buttons are named (Go, Insert, Re-teach) where there is room; D0, P0, I0 and A0 say what
  they are.
- The example programs say what every move does, and the names of points in the
  Workspace panel no longer cover each other.
- **Tray / pallet**: each corner has **Here**, which saves where the robot is and uses it;
  corners not chosen yet are a hint, not an error; the save buttons say where the list
  goes (**Only save the list**, **Save and add to the open program**, **Save as a new
  program**).
- **Vision**: a part's outline colour is drawn as a ring and named as the colour of its
  outline, apart from the colour the part is found by.
- **Settings**: the safety time limits are typed in seconds; the lists of AI tools are
  closed until opened; the line's Start, Stop and emergency-stop signals are chosen from
  the inputs of the project's devices; the dialog is a little taller.
- **Start screen**: the open project is labelled *Current project*, the network fields
  have visible labels, and the offer to import the old app's projects is a card there
  instead of floating over the simulator.
- **Operator screen**: the shift's count is not shown twice, messages show seconds, a
  wrong password or PIN says what to do when it is forgotten, and the import offer no
  longer appears there.
- Plainer words: *remote access* and *PLC connection* (were "door"), a device *out of use*
  after a failed command (was "held"), *main window* (was "workbench"); Add device shows
  short port names.

### Fixed

- **An external detector's error stays shown.** When a detector refused a picture (an
  HTTP 500 such as "CUDA out of memory") while the app was still asking it who it is, its
  late answer wiped the reason from the Vision panel. A picture's answer now wins.

- **Delta X Print writes the same program on every computer.** On a round wall two points
  can be equally far from the line it is drawn with; which one was kept depended on the
  last digit of the computer's arithmetic, so macOS and Linux wrote slightly different
  paths. Ties now go to the first point everywhere.

- **The top bar no longer slides away.** Once a program had been opened in the editor, a
  click could scroll the whole window up and hide the top bar with STOP. Tried in the
  browser preview.

- **Delta X 3: jogging down right after Home.** A real Delta X 3 homes at about Z −291,
  where the app's model of the arms already puts them past their angle limit; the first
  moves down went, then the app refused the next one ("needs arm 1 at −37.0 degrees")
  and the robot stayed put. A move that brings the arms closer to their limits is no
  longer refused, as was already the case for the workspace heights. Not tried on the robot yet.
- **Linux single-board computers**: the start screen no longer lists the board's debug
  console (`ttyFIQ0` on a Radxa ROCK or another Rockchip board) as a device that the
  system refused. It is never probed either.
- **The app starts in under a second again.** The printed-text practice was built when the
  app started and took about 6 s, during which the window said it was starting. It now
  takes about 0.1 s (measured on an M-series Mac, release build).
- **Delta X 3: holding a jog button no longer judders.** With the cautious
  motion Home sets (start and end speed 0), the robot came to rest after every 2 mm
  segment. Held segments now start and end near the hold speed (at most 20 mm/s), and the
  working values are put back when the button is let go. Tried on the simulator only.

## [1.0.0-beta.3] - 2026-12-07

### Added

- **Change model…** in a device's menu: a device connected as the wrong model (a Delta X 2
  as a Delta X 3, a conveyor as a robot) is changed in place. It keeps its id, so programs
  still find it; a connected device is disconnected and connected again; what was set for
  the old model (workspace, safe height, tool) is cleared. A simulator cannot change its
  model.
- **Operator screen**: one page for the people who run a cell. It shows what the cell is
  doing, one big button for the next step (Run, Stop, Home), STOP, the steps out of a fault,
  and what the engineer chose: products (each starts its programs in order), values to
  show, values the operator may change within limits, a camera picture and the programs'
  messages. Optional: open it when the app starts. Set it up with
  **Operator → Set up operator screen…**; saved in the project. AI control cannot use it.
- **Production panel** (+ Add panel → Production): the app now keeps a journal of the cell in
  the project — every Run (product, start, end, parts, how it ended, where it was started
  from) and every fault with the time until its reset. The panel shows totals for the shift,
  the day or the last 7 or 30 days, a line per product, and saves the runs or the faults as a
  CSV file. Set the variable that counts parts and the shift start times with the gear in
  the panel. The journal survives a restart and a power cut.
- The operator screen shows the totals of the shift (or of today): parts, running time,
  faults.
- **PLC and I/O modules (Modbus TCP and RTU)**: + Add device → PLC / I/O. Give its addresses
  names in a signal table; the Control panel shows them live and writes the ones that can be
  written. Programs read a signal as `#io0.Name`, write it with the line `io0 Name=value` and
  wait for it with `waitUntil(#io0.PartReady == 1, 60000)`. A simulated module is in the
  Simulator tab.
- **Text devices** (barcode reader, scale): + Add device → Reader / scale, over a serial port
  or the network. Programs read the last line as `#device0.Text`, the first number in it as
  `#device0.Value` and the number of lines as `#device0.Count`. Digital and analog inputs of
  a robot read as `#robot0.I0` / `#robot0.A0`.
- **PLC door** (Settings → Line control, off by default): the app answers as a Modbus TCP
  server. A PLC presses Run, Stop and Home, chooses the product and reads Ready, Running,
  Fault, the count and a heartbeat; 16 free bits and words each way are the variables
  `#PLC.In0`, `#PLC.Out0`, `#PLC.InWord0`, `#PLC.OutWord0`… The register map is on the
  settings page and in the user guide.
- **Start and Stop buttons and a watched emergency-stop signal** on a signal of a PLC or I/O
  module or on a robot input (Settings → Line control, kept with the project). A pressed
  emergency stop stops the programs and faults the cell; a signal that cannot be read keeps
  the cell from running. It does not replace a hardware emergency-stop circuit.
- The production journal records the new doors *PLC* and *Button*.
- Settings → AI control: **Copy the install prompt**. Sent to an AI assistant (Claude Code,
  Codex, Claude Desktop, Cursor, Gemini CLI…), it makes the assistant add the app's MCP
  server to itself and check the connection; nothing secret is in it.
- **Tray / pallet** (the + of the Program panel, or the command palette): choose three
  taught corners, give rows and columns and the order (row by row, or back and forth). The
  app saves the list of every place as a project variable and writes the `FOR EACH` loop, or
  a whole program, that visits them. The tray may be tilted or turned.
- **Draw from SVG / DXF**: turns the lines and curves of a drawing into a GScript program of
  straight moves for a pen, a glue valve or a laser, with the size, place, turn, detail,
  heights and speeds you give, a preview inside the robot's reach, and optionally `SYNC` for
  a part on a moving belt. Text, pictures, reused shapes and blocks are left out and counted.
- **Path in the Workspace view**: the moves of the open program (work moves solid, travel
  dashed) and the places of the project's lists, drawn from the program text before it runs.
- **Roles** (Settings → Access): an *operator* runs the cell from the operator screen, an
  *engineer* sets it up. An **engineer password**, kept on the computer, is asked before
  leaving the operator screen. It replaces the PIN of the operator setup; a PIN a project
  already has is asked only while no password is set.
- **Remote door** (Settings → Access, off by default): the app's own interface in the browser
  of a phone, tablet or laptop on the same network. A browser is paired once with a six-digit
  code shown at the app and then opens the operator screen: Run, Stop, Home, choose the
  product, change the allowed values, leave a fault. With the engineer password it gets the
  workbench for 8 hours. File dialogs, updates and the switches of the doors stay at the
  computer. The connection is not encrypted: for a trusted network only. The production
  journal records the door *Remote*.
- **Without a window**: `deltax-pro serve` runs the app on a computer without a screen (a
  Raspberry Pi) with the remote door as its interface; `deltax-pro remote pair` shows a
  pairing code and `deltax-pro remote password` sets the engineer password there.
  `deltax-pro --help` lists the commands.
- GScript: an item of a list can be read by a counter, `#Tray.#N.X`. An item past the end of
  a list is named in the error with the size of the list.
- **App templates** in **New project**: *Pick and place*, *Sort with a camera*, *Pick from a
  belt* and *Fill a tray*. A template asks for the robot model (and the size of the tray, or
  the number of kinds to sort) and makes the taught points, one program, the operator screen
  and the part counter. With **Try it on the simulator first** it also adds a simulated
  robot and the practice camera, so the cell runs at once: operator screen, Home, Run.
  Without it, the program stops at its first line on a real robot until the points are
  taught again on that machine and `#Checked = 1` is set.
- GScript: `#robot0.Simulated` is 1 when the device is a simulator. A signal of a PLC can no
  longer be called `Simulated`.

### Changed

- The start screen puts the open project first: its name, what is in it (devices, programs,
  vision jobs), **Open project**, **New project**, **Open folder…**, **Open project file…**
  and the other recent projects. The devices to connect come below it. The app now always
  opens on the start screen (or on the operator screen when the project asks for it),
  instead of going straight to the workbench when a device connects by itself.

### Fixed

- Detectors built on `deltax_detector.py` start at once: they no longer look up the
  computer's name first, which could take many seconds with a slow DNS.
- Linux: the window no longer shows garbled stripes on some graphics chips (seen on a
  Raspberry Pi 5). The app turns off WebKitGTK's DMA-BUF renderer unless
  `WEBKIT_DISABLE_DMABUF_RENDERER` is already set.

## [1.0.0-beta.2] - 2026-12-06

### Added

- Vision: a job can let a program outside the app find its parts (a YOLO model, an OpenCV
  script, a C# program…): **Parts → Find parts with: External detector**. The detector is a
  small web server that answers the *Delta X Detector API*: `GET /info` (its name and
  classes) and `POST /detect` with a JPEG of the search area, answered with boxes in pixels
  (`box` [x1, y1, x2, y2] or a turned `rbox`). The app turns them into robot coordinates;
  pick order, **At most**, conveyors and `detect()` / `readDetection()` work as for colour
  parts. Each job has its own detector, on this computer or another one.
- **Where is the detector?** in the Parts step: create one to start from (the app writes
  `detectors/detector.py` into the project and runs it), give its command, or give its
  address (`http://host:port`). The step shows whether it is ready (its name, the address,
  pictures sent / answered / failed, last answer time), draws what it reports with type and
  confidence, greys out what no part takes, and adds a part for a detector type in one click.
  Live follows the detector's pace. A detector that does not answer in time stops only the
  program that asked.
- `#VisionItems.P.Confidence`: how sure the detector was (1 for parts the app finds itself).
- The app can start the detector itself (command, arguments, folder, variables) on a free
  port it picks (`{host}` / `{port}`, `DELTAX_DETECTOR_HOST` / `DELTAX_DETECTOR_PORT`), start
  it again if it ends, and stop it with the project. A command that comes with a project runs
  only after the operator allows it **on this computer**; the permission is not stored in
  the project, and a changed command asks again. AI control cannot allow or start one. When
  Python stops for a missing module, the app says which and gives the `pip install` command.
- Detectors for AI assistants to write: **Create a detector to start from** also writes
  `AGENTS.md` / `CLAUDE.md` (what `find()` gets and returns, the rules, how to test), and
  **Save a sample picture** saves what the detector gets into `detectors/samples/`.
  `python3 detector.py --try` runs `find()` on them without the app, checks the answer as the
  app would and draws the boxes into `detectors/tried/`.
- `examples/detectors`: `deltax_detector.py`, a one-file Python helper (`serve(find)`,
  `box`, `rbox`, the picture as Pillow or OpenCV), a template, and samples: one box in the
  middle (Python only), colour patches (Pillow), YOLO (Ultralytics), with the API described
  for other languages.

## [1.0.0-beta.1] - 2026-12-06

First version of the rewrite of Delta X Software (C++/Qt) on Tauri 2, Rust and React. It is
tested against the built-in device simulators. On real hardware only a Delta X 2 over USB
(firmware older than February 2024) and a USB camera have been tried: connecting, Home,
jogging, Go to a position, teaching points, a program that draws shapes in the air, and a
Vision job that finds colour circles and moves the robot above them. **Tools (vacuum,
gripper), I/O, conveyors and the other robot models have not been run on real hardware yet.**
This is a pre-release: keep a hand on the robot's power switch.

### Added

- A G-code line that uses a point not taught yet (`G01 X[#Park.X]`) stops with "#Park.X has
  no value: the point Park is not taught" and says where to teach it, instead of "requires a
  finite number; received 'Park.X'". Nothing is sent to the device.
- Vision: Calibration now comes before Parts. A part taught before the camera was calibrated
  is measured in mm where it was taught as soon as it is, so parts far from a tilted camera
  (which look smaller) are no longer missed. Teaching on a calibrated camera counts the parts
  in the picture in mm too. A part taught with an earlier version, whose size is still in
  pixels, says so and has **Teach again**: it keeps its Type number, name, colour and shape.
- A camera that sends no picture (or any other program function that times out) ends only
  the program that asked for it. It no longer faults the cell, so the robot and the belt
  keep their state and there is no fault to reset.
- A program's `G28` homes a robot that a stop left in its software stop, as the Home button
  does. After stopping a program to edit it, Run starts it again: no need to stop the other
  programs and press Home first.
- While the project's programs run, "Run project" turns into "Stop project": it stops those
  programs only and leaves devices and other programs as they are. STOP (Esc) still halts
  everything.
- Delta X 2 moves may go up to 900 mm/s, the firmware's own cap (the website gives 800),
  so a move that follows the belt can run 800 mm/s relative to the part.
- Vision, step Output: "Measure with the camera" watches the belt until you press Stop and
  shows the average over every part that rode past, with the slowest and fastest round. It
  is also there when the calibration gave the belt's way; it then takes only the measured
  speed along that way.
- The belt pick example runs until STOP (`#Count = 0`), rides along 10 mm instead of 40 and
  takes parts in a pick area 30 mm longer along the belt, so a part that comes close behind
  another is caught more often. Its comments say how many parts a robot can keep up with.
  `#OffsetX` and `#OffsetY` shift where the robot goes on each part, for a cell that lands
  a steady few millimetres off.
- Program tabs show a close button on hover (middle click closes too). Closing a tab only
  hides it: the program stays in the project and in "Run project", and a running program
  keeps its tab. The + next to the tabs creates or imports a program and lists the closed
  ones to open again; the … menu keeps rename, delete, examples and find. Closed tabs are
  remembered per project.
- An example program that checks the camera calibration of a belt cell with the belt
  standing still (`crates/deltax-core/tests/programs/belt-calibration-check.gscript`): it
  takes one picture and stops the tool a few millimetres above each part in reach, so any
  offset comes from the calibration alone, not from timing. In the simulated cell it stopped
  0.8 mm from the part's centre and left the two parts out of reach.
- One project per robot system. Opening a project (and starting the app) connects its devices
  again, each found on its USB adapter (serial number, else VID/PID and what answers on the
  port) when the port has another name; a device that moved keeps its new port. A device that
  is not found, or two identical robots that both moved, are named in a warning instead of
  guessed. "Connect when the project opens" in a device's menu turns this off per device; new
  devices have it on.
- "Run project" next to STOP starts the project's chosen programs in their order, each on its
  device, with one click; the arrow next to it chooses them. It starts nothing while a device
  is missing or one of them already runs, and stops the ones it started if one fails. Nothing
  runs by itself when a project opens.
- Project menu: "Save project as file…" writes the project folder to one `.dxproject` file
  (without its trash); "Open project file…" unpacks one next to the other projects, under a
  free name, to carry a project to another computer.
  Tested with simulated devices on fake USB ports (renamed, swapped, missing, COM ports on
  the other computer); not yet with real USB adapters.
- Two example programs for sorting by colour from a belt without an encoder
  (`crates/deltax-core/tests/programs/belt-sort-*.gscript`): one takes pictures, one claims
  the parts coming into reach, follows each one down, and drops it in its type's bin. They
  refuse to run until the part height is measured and `#Checked = 1`, and they can do a dry
  run without the vacuum. Before going down the robot rides along above the part for
  `#FollowMm` (40 mm). They refuse a travel height above Z −275: higher, a Delta X 2 cannot
  reach part of the belt (arm 2 at its limit). In a simulated cell (Delta X 2, belt at
  100 mm/s, white, red and beige squares 220 mm apart) 9 of 9 were sorted, picked within
  0.3 mm, each after riding along 39–40 mm; a pick and a drop take about 1.9 s.
- Vision: calibration with a straight tool laid along a belt that stands still, for a camera
  upstream of the robot on a belt that only runs and stops on a switch (no encoder). The
  chessboard maps the camera; a tool with 4 marks at known gaps (P1, P2 clicked on the
  picture, P3, P4 touched with the robot, 2–3 placements across the belt and one to check)
  places it in robot coordinates and gives the belt's direction, so only its speed is typed.
  Each placement shows P3–P4 as touched, P1–P2 as seen and how far its line turns. Tested in
  a simulated cell (Delta X 2, tilted camera 150 mm upstream): 8 of 8 parts picked within
  0.4 mm.
- Vision: **Picture delay** on a belt job, the time a camera takes to hand over a picture;
  parts are placed where the belt had them when the picture was taken. In the simulated cell
  a camera 80 ms late put every pick 4.8 mm behind its part until the delay was typed in.
- Mouse control in the workspace view. With "Use the mouse" on, a click in the view from
  above or from the side places a target (snapped to taught points, the centre and the jog
  step; Shift keeps one axis, Alt turns snapping off) and shows the line to it, the
  distance and the time at the jog speed (within the speed limit), in red when it is
  outside the reach. The robot moves only when the target is confirmed: Go, Enter or a
  double click. The wheel changes the target's Z, never the robot's; Delete clears the
  target; Esc stays STOP. Right-click: go here, save as a taught point without moving, add
  the move to the open program, copy the coordinates.
- Follow mode in the workspace view: hold the left button over the view from above (X–Y)
  or from the side (X–Z) and drag, and the robot goes after the pointer, close to real
  time and without jerks; let go and it slows down to a stop. The app plans the path in
  segments of 0.1 s with a gentle acceleration (400 mm/s²), never faster than the jog
  speed or the speed limit, and brakes so that it stops on the pointer without
  overshooting. Each segment starts at the speed the one before ended at: a Delta X 3
  ramps within each move line; a Delta X 2 gets its start speed raised for the run so it
  does not slow at every joint, and gets its own back afterwards. Targets beyond the reach
  are pulled to its edge (the arms' joint limits included). Like hold-to-jog it is a
  dead-man: it stops within 450 ms when the pointer's signal stops, after 30 s, on a stop or
  any change of the cell. Tested on the Delta X 2 and Delta X 3 simulators: the robot
  follows a target dragged at 60 mm/s at an even 58–60 mm/s (X2) and 52–63 mm/s (X3),
  about 12 mm behind, with about 10 lines a second.

- Start screen: devices plugged into the computer, connect in two clicks, a simulator to
  practise on, robots over the network, recent projects.
- Control panel built from each device's profile: home, jog (step or hold), go to a
  position, tool, I/O. Delta X 2, Delta X 3, X Conveyor, X Encoder and X Slider.
- GScript / G-code editor with checking as you type, autocomplete, a Problems list, Run and
  Stop, live output and a variables table; several programs at once, one per robot.
- Safety rules in the core: one command in flight per device, quarantine and a cell fault
  after a lost reply, a STOP that only Home clears, no manual control while a program runs,
  and lines that rewrite stored settings or network setup kept for the operator.
- Projects are folders of plain text files that save as you work; settings from Delta X
  Software 2 can be imported.
- Optional MCP server for AI assistants, read-only until *Allow AI control* is on.
- Device simulators (`dxsim`) speaking the real protocol, for trying the app and for tests.
- In-app updates from GitHub releases, never installed while a device is connected or a
  program runs.
- Teach points: save the robot's position under a name, go back to it, re-teach it, and add a
  move to it to the open program in one click (`G01 X[#P1.X] Y[#P1.Y] Z[#P1.Z]`).
- Workspace view: the tool and the taught points from above and from the side, inside the
  reach the app checks moves against.
- A one-time safety checklist before the first connection to a real device, and an optional
  speed limit (off by default, 50 mm/s when turned on) that the core applies to every robot
  move: jog, go to, programs and AI.
- The Slider X travel comes from its profile.
- Conveyor tracking for glue, drawing and inspection on a moving part: `SYNC (vx, vy, vz)`
  … `SYNC OFF` (or `SYNC robot1 …` to name the robot). After SYNC the moves are written on
  the part as if it stood still and `F` is the speed along it; the app adds the belt's travel to each move, cuts arcs into
  1 mm pieces, keeps `G04` on the part, starts the first move softly, checks reach and speed,
  and plans every move again for the moment it is written to the robot. Home and STOP end it;
  the program's end sends `SYNC OFF`. A `W` or `U` word on a followed move goes out as
  written. A "Following … mm/s" badge in the control panel and a **Glue on a moving belt** example.
  Measured on the Delta X 2 and Delta X 3 simulators only.
- Vision, first stage: pick parts that lie still, seen by a camera. A **Vision** panel
  (under *+ Add panel*) sets a job up in five steps — Image, Parts, Calibration, Output,
  Run. Cameras: USB or built-in, a picture file, and a practice camera that needs no
  hardware. Parts are taught by dragging a box around one sample and found by colour or
  brightness and size; parts that touch or are cut off by the edge are marked and left out.
  Calibration by touching points with the robot (two or more, four or more recommended),
  with the error of every point and separate check points. Programs read the parts in robot
  coordinates with `detect("job", "list")` and `readDetection("list", index, "P")`. A *Pick
  what the camera sees* example and a guide section. The image processing is written in
  Rust, without OpenCV. **Measured on the practice camera only** (0.1 mm there). A real
  camera has only been seen to give a live picture (an iPhone used as a camera on macOS,
  1280 × 720); finding parts under real light, calibrating and picking with a real robot
  have not been tried yet, and neither have cameras on Windows and Linux.
- *Measure with the camera* (Vision, step Output, belt jobs): the camera follows the parts
  on the running belt for 3 seconds and gives the belt velocity in robot coordinates, with
  how many parts it followed and how much they disagree; one click puts it in the job. For
  belts without an encoder, whose speed must be known. **Measured on the practice belt
  only**: a belt running at 24 mm/s measured 23.996 mm/s.
- Vision calibration with a printed chessboard. One picture of the board measures how the
  camera looks at the table (tilt, perspective) and the bend of its lens; two marks touched
  with the robot then place the table in robot coordinates. Parts taught on such a camera
  keep their size in mm, so they are still recognised far from a tilted camera. The result
  shows the lens bend, how much of the picture the board covers and the board scale (a wrong
  square size or a scaled print shows there). The practice cameras can show a chessboard.
  **Measured on a modelled camera only** (25° tilt, a wide-angle lens bend): within 0.01 mm
  over the whole picture, against 11.6 mm for six touched points without the lens. Not yet
  tried with a real camera and a printed board.
- The Delta X calibration sheet (ChArUco: squares with codes in them, 4 × 4 or 8 × 8, as
  used by Delta X Software 2) is recognised by itself in the chessboard calibration: only its
  square size is typed. A board that is not found now says so plainly. **Checked on one
  picture of a real 4 × 4 sheet from a USB camera** (7 of 8 codes read, all 9 corners found)
  and on modelled 4 × 4 and 8 × 8 sheets (8 × 8, tilted, bent lens: within 0.06 mm over the
  picture); calibrating with it in the app has not been tried yet.
- Several robots on one belt, and the tracking commands of Delta X Software 2. Each vision
  job has one table of parts shared by all programs: `captureAndDetect` brings it up to
  date, `claimObject` gives a part to one owner only, `completeObject` / `releaseObject` /
  `removeObject` settle it, and `objectsInArea`, `setObjectOffset`, `updateTracking`,
  `addObject`, `clearObjects`, `deleteObject`, `deleteFirstObject`, `captureCamera` and
  `#GetObjectInArea` work as well (`pauseCamera` and `resumeCamera` are accepted and do
  nothing). Nothing is claimed while the pictures or the encoder have stopped
  (`#result.Status`). The older `G01 … SYNC` form now meets the part: one ordinary move to
  where the part will be when the robot gets there, and `G04 P… SYNC` rides along. A guide
  section, and the checks to do when bringing a program over. **Measured on simulators
  only**: two Delta X 3 sharing one belt picked 6 parts, no part twice, within 0.09 mm; two
  Delta X 2 ran the *multi-robot sorting* example of Delta X Software 2 within 0.06 mm.
- Vision on a belt with an encoder. A belt job can name an encoder (an X Encoder, or the X
  Conveyor's encoder input) with a scale; every picture is then stamped with the belt's
  position and `waitForPart` / `SYNC … AT` follow how far the belt really went, also when it
  runs at another speed or stops. The app turns on the encoder's 50 ms position reports
  while waiting. `waitForPart` now also updates the part's `X`, `Y` and `Time`. **Measured
  on simulators only**: belt at 24 mm/s while the job said 30, 6 parts picked within 0.06 mm.
- Vision on a running conveyor. A job can carry the belt velocity; `detect` then lists only
  parts no earlier picture listed, each with the moment of its picture (`Time`) and the belt
  velocity (`Belt`). `SYNC (vx, vy, vz) AT t` follows a part from that moment, and
  `waitForPart("P", "X", from, to)` waits until it rides into the pick window (`Missed` when
  it is already past). A *Soonest to leave the belt first* order, a practice belt (parts
  riding across the practice camera at 30 mm/s), a *Pick from a moving belt* example and a
  guide section. **Measured on the Delta X 3 simulator only**: 6 parts picked in a row, the
  tool within 0.07 mm of each part at the bottom. Without an encoder the belt must run at a
  steady, known speed.
- Three simulated cells run end to end in the tests (`crates/deltax-core/tests/cells.rs`):
  a Delta X 2 sorting parts by colour to a place for each colour; a Delta X 2 picking from a
  belt seen by a tilted camera beside it, the belt at a slant to the robot, run and stopped
  by the program, with no encoder; two Delta X S D600 standing differently along an X
  Conveyor with an X Encoder. **Simulators only**: 10 of 10, 10 of 10 and 8 of 8 parts picked, the worst
  0.37 mm from its centre.
- Vision calibration with marks that ride the belt, for a camera the robot cannot reach:
  the marks are clicked in the picture, carried to the robot by the belt and touched there,
  and one is touched again further on, which gives the belt's direction in robot
  coordinates (used in place of the typed one) and robot mm per belt mm.
- One calibration per camera and robot. `claimObject` and `objectsInArea` take the area and
  give `X`, `Y`, `A` and `Belt` in the coordinates of the robot the program moves.
- A belt without an encoder that the app drives: a belt job can follow the X Conveyor that
  runs it, from the speeds the programs give it (`M311`) and its acceleration (`M315 A`).
- The console is no longer open by default (it is under *+ Add panel*).
- A user guide ([docs/user-guide.md](docs/user-guide.md)), with a section on moving
  smoothly through many points, and a *Smooth path* example program that runs a wave of
  1 mm steps twice: with the usual values, then with the start/end speed at the path speed
  and a soft start and stop.
- English and Vietnamese.
- Industrial cameras for vision: GigE Vision and USB3 Vision (Hikrobot, Basler and other
  GenICam cameras), without the maker's software, through the Rust library `viva-genicam`.
  They are found on every network card and USB port; exposure and gain are kept with the
  project and set on the camera; a GigE camera outside the computer's network can be given
  a free address in it until it is switched off. Tried with the library's simulated GigE
  camera and with a real **Hikrobot MV-CS016-10GC** (GigE, colour, 1440 × 1080) on macOS:
  found, chosen in Vision's Image step, live colour picture, exposure and gain set from the
  app and kept in the project. A camera still held by a program that just quit is tried
  again for a few seconds instead of failing at once. Not yet tried: "Give it an address"
  on a real camera, USB3 Vision, Windows and Linux.
- Delta X S V5 robots, sizes D400, D600 and D800: profiles and simulators. Not yet tried
  on a real robot; the values the maker's pages leave open (model string, working-volume
  heights, vacuum on output 0, several replies) are assumed and listed in
  `profiles/README.md`.

### Fixed

- Vision: when a part taught by brightness (a white one) and a part taught by colour both
  matched the same blob, the brightness part could take a red or beige blob. A part found by
  its colour now keeps the blob.
- A printed Delta X calibration sheet seen slanted, with grey dark squares, was not found
  ("a corner … is not sharp"): a few corners did not settle in the small window around
  them. Such a corner now gets a wider window before it counts as hidden.
- A vision job whose USB camera was swapped for another one only said "Not found": USB
  cameras are known by the name they report, and the new one reports another name. The
  Image step now marks the job's camera "not found", says so, and offers the USB cameras
  plugged in now ("Use KS2A543"); the calibration stays with the old camera.
- A robot and an X Conveyor whose USB sockets were swapped: the robot's saved port was
  still plugged in, but the conveyor answered there, so connecting only said the device was
  not recognised. The control panel now also looks for the device on the other ports when
  it did not answer on its own one, says what answers there instead ("X Conveyor answers on
  cu.usbserial-1130, not this device") and offers "Use cu.usbserial-1140".
- A device whose saved USB port is no longer there (plugged into another socket, so macOS
  names the port `cu.usbserial-1130` instead of `cu.usbserial-1140`) only said "Not found."
  when connecting. The message now names the port that is not plugged in, and the control
  panel looks for the device on the other ports (handshake only, as the start screen does)
  and offers "Use cu.usbserial-1130", which saves that port and connects; "Change port…"
  is next to it, with the ports present listed when nothing answered. The start screen
  does the same: the device shows on the port it answers on ("was on cu.usbserial-1140"),
  even a port saved for another device of the project, and Connect saves that port first;
  the device saved there says that another device answers on its port.
- Jog steps pressed faster than the robot moves went wrong, sometimes backwards: a step
  pressed while the one before was still moving was sent without its `G91 … G90` and ran
  as an absolute move (+10 mm went *to* X 10), and its reach was checked from where the
  robot stood before the steps still waiting. Each step (and Go to, Home and the other
  actions of the control panel and the AI tools) is now worked out only once the one
  before it is done, so quick presses add up step by step; a hold-to-jog keeps its turn
  until it ends. Steps still waiting when Stop is pressed do not run. **Measured on the
  Delta X 2 simulator**: five presses of +10 mm, 0 to 400 ms apart, all end 50 mm further
  (before: 40, 60 or 70 mm at some paces). Not yet tried on a real robot.
- Holding a jog button (longer than 0.3 s) moved the robot at the jog speed in 0.15 s
  pieces of `G91`, the move, `G90` and the speed put back, so it went on in surges and ran
  on up to 15 mm after the button was let go. A hold now moves gently, as in Delta X
  Software 2: at its own speed (*Settings → General → Speed while held*, 20 mm/s), in 0.1 s
  pieces of one line each (`G01 X-56 F20` on a Delta X 2), and the working speed is put
  back once when it ends. **Measured on the Delta X 2 simulator**, replies 10 ms late:
  an even 20 mm/s (before: 17 mm/s, down to 14 at times), 2.4 mm after the release, 24
  lines for 40 mm (before: about 5 lines per piece). Not yet tried on a real robot.
- Vision: an industrial camera's exposure or gain outside what the camera takes gave only
  "That value is not valid". The Image step now shows the range the camera takes (read
  when it opens), a value outside it goes back to the last one, and the core refuses it
  saying the range.
- A command the robot rejected was shown in a toast but not written to the app's log
  file; it now is, with the device, the command and the reply.
- Vision: round parts seen by a tilted camera look oval in the picture and were not found
  as round. With a calibration, roundness is now judged in mm on the table.
- Vision: a second touch of a belt mark where the tool already stood (it did not follow
  the mark) gave a belt that does not move. It now gives no direction and says why.
- macOS: some USB cameras (for example "HD USB Camera") crashed the camera thread and
  never showed a picture. The camera library chose a picture format and a frame rate that
  did not belong together, and the camera refused them. They are now chosen together, and a
  camera that still refuses gives a plain error instead of a crash.
- A program error named its line twice ("Stopped at line 16: Line 16: …"), in the program
  banner, the output and the AI tools. The line is now shown once.
- Delta X 2: setting the speed had no effect on the real robot. The app sent `M203 S`,
  which this firmware accepts and ignores; it now sends `G01 F`, like Delta X Software 2.
  The simulators no longer treat `M203` as a speed either.
- Speed limit: every move without its own `F` now gets one within the limit, so the limit
  holds even when the robot's real speed differs from what the app believed.
- A jog or Go to at its own speed no longer changes the speed of the programs run after
  it: the working speed (and the other motion values) is set back right after the move.
- When the speed limit slows a move of a program, the program output says so once per
  run (the speed asked, the speed sent, and where to change the limit).
