# Roadmap: from a stand-alone cell to a production line

Approved on 2026-12-07. This plan closes the gaps between what Delta X Software Pro does
today and what common automation jobs need. Each stage ends in something usable and in a
test session on real hardware.

## Five rules that keep the app consistent

1. **Everything connected to the cell is a device of the project.** A PLC, a barcode reader
   or a scale sits in the same Devices list as a robot: it has a name, a connection state
   and a place in the cell's faults. No loose functions in GScript.
2. **One set of operator commands, several doors.** The operator screen, a PLC and a phone
   all call the same Run / Stop / Home / choose product commands. Each door has its own
   switch, off by default, like "Allow AI control".
3. **Helpers produce GScript you can see.** Tray patterns, SVG/DXF import and app templates
   create programs or point lists the engineer can read and change. There is one way to
   program.
4. **One place for each thing.** Devices = what is connected. Programs = logic. Operator
   screen = running. Production = numbers. Settings → control rights = who may control.
5. **Every stage ends with a session on real hardware.** What was not tried on a real
   machine is written down as not tried.

## Stages

| Stage | What | Done when | Size |
|---|---|---|---|
| **1. Production data** | A journal kept in the project (runs, stops, faults, which door gave the command). Each Run is a record: product, start, end, count, how it ended. A **Production** panel: today / shift, fault history, CSV export. The operator screen shows the totals of the shift. | Run two products, cause one fault, export a CSV with the right numbers; nothing is lost over a restart. | Small |
| **2. Line connection** | (a) **Modbus TCP/RTU** device with a table of named signals, read and written by name in GScript. (b) **Text device** over TCP or serial (barcode reader, scale). (c) **PLC door**: the cell is a Modbus server; the PLC presses Run / Stop and reads Running / Fault / Count. (d) Inputs as external Start / Stop buttons and as a watched emergency-stop signal. | With a simulated PLC in the tests, then with a real one: the PLC runs and stops the cell; a program waits for a PLC signal and picks. | Large |
| **3. Path tools** | **Tray / pallet**: teach three corners, give rows and columns, get a list of points. **SVG / DXF import** to a path (drawing, glue), previewed in the workspace view, usable with `SYNC` on a belt. | A 4×6 tray without writing a formula; an SVG logo drawn on the simulator and on a robot. | Medium |
| **4. Roles and remote access** | Two roles: **Operator** and **Engineer** (an engineer password instead of the single PIN). **Remote door**: the same interface in the browser of a phone or laptop on the same network, paired with a code, opening on the operator screen. Runs without a screen on a Pi. | A Pi without a screen: a phone opens the operator screen and can Run / Stop; without pairing it cannot get in. | Large |
| **5. Fast set-up** | **App templates** when a project is made: pick and place, sorting by camera, picking from a belt, tray filling. Each asks a few questions and creates the devices, programs and operator screen. | A newcomer sets up a sorting cell on the simulator in 10 minutes without writing a line. | Medium |
| **6. Measured on real machines** | Tracking error against belt speed on Delta X 2 and 3; several robots on one belt; the real protocol of Delta X 1 and Delta X S; Windows and Linux builds with hardware. The results go into the docs as numbers that can be published. | A measured table "belt speed → error"; a test record for each model. | Medium, needs the machines |
| **7. Cell map** | The Workspace view shows the whole cell in the robot's coordinates, not only the robot: the belt with its direction and the window the robot picks in, the area the camera sees and the parts it finds now, trays and bins by name, next to the reach, the tool and the taught points it shows today. Display only: it adds no command and moves nothing. | On the simulator, then on a real cell with a camera and a belt: a part the camera finds is drawn where the robot then picks it; when a pick misses, the view shows whether the camera, the belt or a taught point is off. | Medium |
| **8. Find by shape** | A part can be taught by its outline, not only by its colour or brightness: draw a box around a sample, the app keeps its edges (with areas to ignore) and finds it in every picture by its shape, whatever its colour, under changing light, turned any way, partly hidden or touching another part. Each part found gets its full direction, 0–360° (front and back told apart), and a match score, so a program can place every part facing the way it was taught. Pure Rust like the rest of Vision; calibration, the belt, pick order, the cell map and the external detector work with it unchanged. | On the practice camera, then on a real camera: parts the same colour as the table and parts that are not symmetric are found on a table and on a belt and placed all facing one way; a measured table of the error in position and angle and of the time per picture. | Large |
| **9. Plugins** | (a) **Plugins in the app**: a plugin is one `.dxplugin` file (a manifest and one web page) installed on the computer from a file. It runs in a sealed frame with no network and no way into the app but a short list of calls, each behind a permission shown before it is installed and checked by the core: read the project (robots, reach, position, taught points), write taught points and programs under its own name. It never moves a device: like every helper it makes GScript the user reads and runs. The first plugin, **Delta X Art**, turns a robot with a pen into a drawing machine: patterns, a photo turned into lines, an SVG; the paper taught by three corners (a tilted table is followed); one pen or several with a pause to change it; a preview and the time it takes. (b) **The plugin store**: a signed list of reviewed plugins on GitHub, browsed and installed from the app, updated by hand, with a list of withdrawn plugins the app turns off; an SDK and a guide for other authors. | (a) Delta X Art installed from its file draws a pattern, a photo and an SVG with two pens on the simulator, then on a robot with a pen holder; a plugin without a permission is refused by the core. (b) A plugin installed from the store; a withdrawn one is turned off. | Large |
| **10. Check parts** | A job can check every part it finds, not only find it. The checks are taught on the good sample of a part found by its shape, so each part found is turned onto the sample before it is measured: **width and length**, **distance** between two edges along a line, **circle** (a hole's diameter and where it is), **present** (something there or not in an area), and **compare with the good one** (spots that differ: a scratch, a chip, a missing piece). Each check has its limits; each part gets *pass* or *fail* with the measured values, in the picture and in `VisionLists` for a program (to push a failed part aside, count it, or tell a PLC). | On the practice camera with good and bad parts: every bad part fails for the right reason and no good part fails; a measured table of the spread of each measurement; then on a real camera. | Large |
| **11. Read codes** | The camera reads **QR**, **Data Matrix** and **1D barcodes** (Code 128, EAN-13 / UPC-A, Code 39) as parts of a job, any turn, with their text: a program sorts by the text and the journal keeps it. Pure Rust, written in the app. Reading printed text (dates, lot numbers) is not part of this stage. | Codes printed in the practice scene, turned, small and slightly damaged, are read with the right text; then printed labels on a real camera. | Medium |
| **12. Pictures on a trigger** | An industrial camera takes a picture when a sensor (or the robot's output) fires its input line, with its output line lighting a strobe during the exposure; or the app takes a picture every N mm of belt travel from the encoder. Every picture is kept and stamped with the moment of its exposure, so on a fast belt no part is missed and none is listed twice. | On the practice belt at three speeds: each part listed once, by distance and by a simulated trigger; then a real GigE camera with a sensor and a strobe. | Medium |
| **13. Clear and shiny parts** | Several exposures merged into one picture (HDR) for parts with dark and burnt-out areas; burnt-out reflections left out of colour, brightness and shape finding; a backlight setting for clear parts (they are found by their dark rim on a bright light); a guide to light and filters. | On practice scenes with glossy and clear parts: found as well as matte ones; then real parts under real lights. | Small |
| **14. Picking from a bin (3D)** | A depth camera (simulated, a depth picture file, or a 3D camera through a small program of its maker's SDK answering the *Delta X 3D API*) gives the heights of the bin. The app finds the parts on top of the pile, picks the highest one the tool can reach without touching the bin's walls, and gives X, Y, Z (and the turn) to a program. The depth camera is calibrated to the robot by touching three or more points. | On a simulated pile in a bin: the robot empties the bin on the simulator without touching the walls; then a real 3D camera. | Large |

Stage 6 is not only at the end: the test session of every stage collects part of it.

## Status

| Stage | State |
|---|---|
| 1. Production data | Built (2026-12-07). Checked with simulated devices: two products and Run project, a device fault, a restart, the CSV export. **Not tried on a real machine yet.** |
| 2. Line connection | Built (2026-12-07). Checked in the tests with a Modbus TCP server and client on this computer and the robot simulators: a PLC runs, stops and homes the cell and chooses the product; a program waits for a PLC signal, "picks" and reports the count; Start / Stop buttons and the emergency stop on an I/O signal and on a robot input; a barcode reader and a scale line. The screens were looked at with the mock backend. **Not tried yet: a real PLC, a real I/O module, Modbus RTU on a real serial line, a real barcode reader or scale, real buttons.** |
| 3. Path tools | Built (2026-12-07). Checked in the tests with the simulated Delta X 3: a 4×6 tray made by the app is visited place by place; an SVG logo and a DXF plate made by the app are drawn; a drawing on a moving belt follows it with `SYNC` and lets go. The two dialogs and the path in the Workspace view were looked at with the mock backend (light, dark, narrow window). **Not tried yet: a tray and a drawing on a real robot, a real pen, glue valve or laser, a real belt, large SVG / DXF files from real drawing programs.** |
| 4. Roles and remote access | Built (2026-12-07). Checked on this Mac with the app running without a window (`deltax-pro serve`, a development build) and a browser on the same computer at phone size: without pairing every call and the event stream are refused; paired with the printed code, the browser opens the operator screen and homes, runs and stops a simulated Delta X 3, and the journal records the door `remote`; an operator is refused Run program, jogging and the door's switch; the engineer password set with `deltax-pro remote password` opens the workbench in the browser; with the app stopped the page says that the connection is lost, and it comes back by itself, still paired, when the app is started again. The tests cover pairing, the levels of every command, reconnecting and unpairing. The pairing screen and Settings → Access were looked at with the mock backend. **Not tried yet: a real Raspberry Pi without a screen, a real phone over Wi-Fi, the door opened from the app's window and in a release build (embedded interface), Windows and Linux, a real robot run from a phone, starting at power-on as a service.** |
| 5. Fast set-up | Built (2026-12-07). Checked in the tests with the simulated Delta X 3 and the practice camera, each cell built the way the wizard builds it and run from the operator screen: pick and place runs until Stop and is journalled with its count; sorting puts the 11 parts of the practice table each into the bin of its kind (picks within 0.02 mm of the part); picking from the belt takes 20 parts in a row off the running belt (within 0.06 mm; the one part that was past the window before the robot was homed is counted as missed); a 3×4 tray is filled place by place and the run ends; the same program on a robot that is not a simulator stops at its first line and nothing moves. The wizard was gone through with the mock backend (English and Vietnamese, light and dark, a narrow window): a sorting cell and a belt cell were made and run from the operator screen, a tray that does not fit is refused, and a cell without the simulator lists what to do on a real robot. With the real core (the app running without a window on this Mac, a development build, a browser on the same computer as engineer): New project → *Sort with a camera* → Create the cell made the simulated robot, the Vision job, the points, the program and the operator screen; Home and Run on the operator screen sorted 6 parts in 36 s, and Stop ended the run. **Not tried yet: a newcomer timed against the 10 minutes, any template on a real robot, a real camera or a real belt, the wizard on Windows and Linux.** |
| 6 | Not started. |
| 7. Cell map | Built (2026-12-07). With **Cell** on, the top view of the Workspace panel draws, in the robot's millimetres: the frame each calibrated camera sees (and the area a job looks in), the belt with arrows for its way and its speed, the pick window of the open program's `waitForPart`, the parts of the last pictures in the colour of their kind (belt parts carried on with the encoder position the app already holds, or with the belt speed and the time; parts the robot went for leave the belt; a still picture older than a minute is drawn faint), a ring on the part a running program is going for (dashed when the belt carried it past the window), and the outline and name of every list of places; both views widen, up to three times the reach, to hold a camera or tray outside the reach. Display only: it adds no command and asks no device anything. Checked in the unit tests (pixel to millimetre with and without lens correction, the belt band, the pick window, parts on a still table and on a belt by time and by encoder, the widened views and the pointer in them); with the mock backend in English and Vietnamese, light and dark, wide and narrow; and with the real core running without a window and a simulated Delta X 3: on the practice camera the 11 parts are drawn and the tool goes to the ringed part each time; on the practice belt the ring rides with the belt and the tool follows it during the pick. **Not tried yet: a real camera with a real calibration (the camera frame of a calibration with lens correction was not compared with the core's own numbers), a real belt, a real encoder (parts carried on by its count), a camera in front of the robot outside the reach, a missed pick on a real cell (whether the view tells camera, belt or taught point apart), a real robot.** |
| 8. Find by shape | Built (2026-12-08). In the Parts step a part can be taught by its **shape**: the proposal's **Find by** switch (Look / Shape) teaches the edges inside the box, drawn on the picture; **Leave out an area** drops edges that are not the part. When a part hardly stands out, the app proposes its shape by itself. The outline is found by its edge directions (pure Rust, an image pyramid, then a least-squares fit to a fraction of a pixel), whatever the colour and light, at any turn, touching another part or with about a third of it hidden. At teaching the app finds how the part repeats (whole turn, half, quarter, round) and gives its direction over the whole turn when it has one (`A` from −180° to 180°), with a match score; Fine-tune sets how much of the outline must match and how it repeats. **Pick point**: a click on the sample, or later on any part of that kind in the picture, sets where the robot takes it (the middle of an L's box is off the part); it turns with every part found, the box stays drawn around the part. Calibration, the belt, pick order, the cell map and the external detector are unchanged; the camera list has **Practice shapes** (grey brackets and tabs on a table of nearly the same grey, two of them touching). Measured: on Practice shapes (800 × 600), 10 parts found by outline where colour and brightness find none, position within 0.084 mm, direction within 0.117°, 0.12 s for the picture; with the real core and a simulated Delta X S D600 with a turning axis, 8 parts picked from a table and put down facing one way (spread 0.07°, worst pick 0.160 mm), and from a belt at 40 mm/s (spread 0.04°, worst pick 0.140 mm); with the pick point set where a bracket's arms meet, 13 mm from the middle of its box, the 4 brackets lying every way were each taken on the part, within 0.159 mm of that point (spread 0.07°). Checked in unit tests (any turn to a fraction of a pixel, changing light, a part the colour of the table, partly hidden and touching parts, symmetry, areas left out, a larger picture than the one taught) and with the mock backend in English and Vietnamese, light and dark, wide and narrow. A large turn of W in the move under `SYNC … AT` takes longer than the robot is given to answer: the programs turn W before the SYNC line, and the guide says so. **Not tried yet: a real camera (real edges, reflections, a lens that bends), a real robot with a turning axis (which way a positive W turns was assumed in the simulation), a real belt, parts that are not flat, a pick point set on a real part with a real gripper. The cell map draws a part's box around its pick point, not around the part.** |
| 9. Plugins | (a) Built (2026-12-08). The Plugins panel installs a `.dxplugin` file after showing what it may do (and that nobody reviewed it), turns plugins on and off, removes them, and opens each in a tab. The page runs in a sealed frame served by the shell with no network; the core checks every call against what was granted (read the project; taught points named with the plugin's namespace; programs marked as its own, never replacing another's or a running one; 1 MB of its own data in the project), only for the person at the computer (not AI clients, the remote door or programs). Esc in a plugin page is STOP. **Delta X Art 0.1.0** (`plugins/art`): five patterns, a photo in three line styles, an SVG or DXF; paper by size and place or taught by three corners (a tilted sheet is followed point by point); up to three pens, the robot waiting over the sheet's corner for `#PenReady` between them; a preview with Play, the ink and the time; the program is the app's drawing program, runs unchecked only on a simulated robot. Checked in the unit tests (the file, the permissions, the namespace, the program mark, the storage, the calls and their limits, the patterns, the photo styles, the paper and its tilt); with the real core and a simulated Delta X 3: the two-pen program of an Art pattern on a tilted sheet, saved through the plugin's own call, draws its 48 strokes, waits at the pen change until `#PenReady = 1`, and puts the pen down where the sheet is; through the shell's commands as the window calls them; with the mock backend in English and Vietnamese, light and dark, wide and narrow (install, the page, a robot added while it is open, the preview, Create the program, Esc); in the real app window on macOS (a debug build with its own data folder and simulators): installing Art from its file, its page drawing the preview, and a probe plugin that found no Tauri globals and had its fetches (https, `ipc://`, `http://ipc.localhost`), a remote picture, `parent.document`, `window.open`, navigating the app window, a raw IPC message, a call without its permission and calls that are not plugin calls all refused, while `project.info` answered. **Not tried yet: WebView2 and WebKitGTK windows, a photo and an SVG drawn end to end on the simulator (only their strokes were checked), Windows and Linux, a real robot with a pen holder, a real tilted table.** (b) Not started. |
| 10. Check parts | Built (2026-12-08). Under each part of the Parts step, **Checks**: on the good sample of a part found by its shape, **Distance** (a line drawn across the part: first to last edge), **Hole** (diameter, and how far it moved), **Present** (likeness of an area, %) and **Spots** in an area or over the whole part (the largest spot that differs, mm²); for a part found by colour or brightness, **Width** and **Length** (a part found by its shape measures them with Distance). Each check has limits and can be switched off; the picture says *Pass* / *Fail* with the checks drawn on each part, the step shows what the last picture measured and why a check failed; programs read `Pass`, `Failed` (names), `Checked` and `Checks.<name>`, and the Run step's lines pick only good parts. Checked in the tests on a new practice camera, **Practice checks** (nine plates: four good, five each with one fault): every bad plate fails for its own fault, no good one fails, each plate found within 0.5° of its turn; on the good plates the length measured 39.989 ± 0.026 mm (true 40), the hole 7.995 ± 0.006 mm (true 8), the mark 99.6 % alike, no spot; 22 ms for the picture. A GScript program run on the simulated Delta X 3 counted 4 good and 5 rejected plates. Finding by shape now tells apart a part that looks alike turned half round (it kept only the best turn before). The Parts step was gone through with the mock backend (English and Vietnamese, light and dark, a narrow window): checks drawn on the sample, limits, values, pass and fail on the picture. **Not done: the reject count in the production journal (a program counts rejects with `Pass`). Not tried yet: a real camera, real parts, the real app window.** |
| 11. Read codes | Built (2026-12-08). In the Parts step, **Read codes** adds a part that reads **QR** (versions 1–10, levels L/M/Q/H), **Data Matrix** (ECC200, square 10×10 to 44×44) and the barcodes **Code 128**, **EAN-13**, **UPC-A** and **Code 39**, turned any way, with their text: nothing to teach; the kinds to read are ticked under Fine-tune, a code goes to the first part of its kind. The picture outlines each code, its top and its text; programs read `Text` and `Code`, and the Run step's lines keep the text. Written in the app in pure Rust (Reed–Solomon, the decoders, finding codes on the picture). Checked in the tests on a new practice camera, **Practice codes** (nine labels: three QR, two Data Matrix, four barcodes, turned 8° to 183°, modules down to 2.4 px for square codes and 1.6 px for bars, one QR with a blot and one Data Matrix scratched): all nine read with the right text, each centre within 4 px and its turn within 3°, nothing else read, in 12 ms for the picture; only the kinds asked for are read. A GScript program run on the simulator sorted the labels by `Code` and found one by its `Text`. The Parts and Run steps were gone through with the mock backend (English and Vietnamese, light and dark, a narrow window). **Not done: the code's text in the production journal; rectangular Data Matrix, QR above version 10, printed text (OCR). Not tried yet: a real camera, printed labels, the real app window.** |
| 12. Pictures on a trigger | Built (2026-12-08). Under **Pictures** in the Output step a belt job takes its pictures when a program asks (as before), **every N mm of belt travel** (from the encoder, the conveyor or the speed; at least once a second on a slow or standing belt), or **when a sensor fires** an industrial camera's input line (rising or falling edge), with an output line on during the exposure for a **strobe**. Triggered pictures are kept in the camera's thread (the last 64), numbered and stamped when they arrive; `captureAndDetect` takes in every one since its last call, each with the belt travel at its own moment. The practice belt has a simulated sensor across the middle of its picture. Checked in the tests on the practice belt run by a simulated X Conveyor at 20, 60 and 150 mm/s, ten parts each: with the sensor one picture per part that passed (±1 at the start), every part that passed listed and each once; every 40 mm the same, 19 pictures over 750 mm (38 at 20 mm/s, one a second). The Output step was gone through with the mock backend (English and Vietnamese, light and dark, a narrow window). **Not done: `detect` (without tracking) still takes its picture when called. Not tried yet: a real GigE or USB3 camera on a trigger, a real sensor and strobe (feature names differ by maker), the real app window.** |
| 13. Clear and shiny parts | Not started. |
| 14. Picking from a bin | Not started. |

What stage 1 decided, for the stages after it:

- A *run* is the cell started as a whole (Run on the operator screen, Run project). A single
  program started from the editor is a test and is not written down.
- Every run records its *door* (`operator`, `app`, `ai`, `remote`, `system`). A new door of
  stage 2 or 4 adds a value here and calls the same engine commands.
- The journal is `.production.jsonl` in the project folder, one entry per line, only
  appended to. It is hidden so that a project file carries the setup (`production.json`) to
  another cell, not the history.

## Later, or not planned

- **Later, when a customer needs it:** OPC UA, MQTT, block programming, a 3D
  simulation of the whole cell, traceability by product code.
- **Not planned:** 3D printing. Laser marking uses the path tools of stage 3 with an output
  switched on and off.
- **Software cannot replace it:** rated safety. Stage 2 only watches an emergency-stop
  signal; a cell still needs a hardware stop circuit.
- **Wi-Fi hotspot on a Pi:** set aside; it would join stage 4.
- **The Workspace view after stage 7:** a dry run of a program in the view before the robot
  runs it, the true shape of the reach instead of a cylinder, moving taught points and tray
  corners in the view. Keep-out zones are a safety function of the core and need their own
  design and hardware session.
- **Vision after stage 14:** reading printed text (dates, lot numbers), filters and several
  regions per job, keeping the pictures of failed picks and running saved pictures through a
  job again, a camera on the arm, tilting the tool to pick a part lying at an angle in a bin.

## Why this order

- Stage 1 is small and continues the operator screen. Its journal is the base for stage 2
  (commands from a PLC are written to it) and stage 4 (who did what).
- Stage 2 is what blocks putting a cell into a real line.
- Stage 5 comes after stages 2 and 3 because the templates use their devices and tools.
- Stage 7 comes after the hardware sessions that stages 1 to 5 still owe: it only shows what
  Vision and the belt already know, and those sessions decide what the map must make
  visible.
- Stage 8 closes the biggest gap against industrial vision software: today a part must
  stand out from the table by colour or brightness, and its angle is an axis, so a part that
  is not symmetric cannot be placed facing one way.
- Stage 9 opens the app to work Delta X does not write itself. Its first plugin is a
  drawing machine because drawing needs no camera, belt or PLC, runs on the small robots
  makers and schools have, and is a visible result; the store comes after one real plugin
  has shown which calls a plugin needs.

- Stages 10 to 14 (approved 2026-12-08) close what industrial vision software does and this
  app did not: checking parts, reading codes, pictures on a trigger, hard surfaces, bins.
  Checking comes first because it reuses the outline of stage 8 to turn each part onto its
  sample; the 3D bin comes last because it needs a camera the cells do not have yet.

## Open decisions

1. Which PLC brands do customers use most? Modbus TCP comes first because nearly every PLC
   has it.
2. Remote access in stage 4 serves the interface to browsers on the local network.
   Decided: plain HTTP on a trusted network; no TLS and nothing over the internet.

What stage 5 decided, for the stage after it:

- A template is a helper like the tray and drawing tools: it lives in the interface
  (`src/features/templates/`), makes only what a user could make by hand through the
  existing commands (a simulated device, taught points, one visible GScript program, the
  operator screen, the part counter), and adds no command to the core.
- A program made for a cell that was never checked on a real machine begins with
  `assert(#Checked == 1 OR #robot0.Simulated == 1, …)`: it runs on a simulator and stops at
  its first line on a real robot. `Simulated` is a field of every device.
- A new template needs its saved plan in `fixtures/templates/` and a run in
  `crates/deltax-core/tests/templates.rs`: the cell is built the way the wizard builds it
  and run from the operator screen on the simulators.
- Open questions for the real-hardware session: whether a template should walk the user
  through teaching each point on the real robot (go there, jog, save) instead of listing the
  steps; whether the belt template should set the belt speed from the encoder by itself; and
  which further templates customers ask for first (two robots on one belt, a camera on the
  arm, a PLC that starts the cell).

What stage 4 decided, for the stages after it:

- A new command of the interface must be given a level in
  `crates/deltax-remote/src/dispatch.rs` (read, operate, engineer, or only at the computer);
  a test fails until it has one.
- The engineer password is the computer's (`access.json` in the data folder), not a
  project's. The PIN of the operator setup is gone; an old one is honoured only while no
  password is set.
- A paired person may reset a fault from a browser after confirming that the cell is safe.
  AI and a PLC still cannot.
- Open questions for the real-hardware session: whether Run and Home from a browser should
  need someone at the cell (a physical enable button), whether the cell should stop when the
  browser that started it goes away, and how a Pi is found on the network without typing an
  address (a network name, a QR code on the pairing page).

What stage 2 decided, for the stages after it:

- Signals have no functions in GScript: a program reads `#io0.Name` and writes with the
  device line `io0 Name=value`. A new kind of device brings fields and lines, not functions.
- A door is a switch of this computer (`Settings.line`, like AI control); what a door is
  wired to (buttons, the emergency-stop signal) belongs to the project (`line.json`).
- PLC Run is the operator's Run: the chosen product's programs, else the start list. A PLC
  cannot reset a fault.
- Open questions for the real-hardware session: which PLC brands customers use (word order
  of 32-bit values, address offsets), whether the cell should stop by itself when the PLC
  disconnects, and whether STOP should switch off chosen outputs of an I/O module.
