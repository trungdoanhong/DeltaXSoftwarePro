# Delta X Academy 2.0 • D600

Choose **Start learning** in a local window. Select **Vibratory feeder**
for the 15 lessons below or [Conveyor packing](#vision-conveyor-packing)
for 20 lessons with two moving belts. Pick a lesson in one of five chapters. For a first visit, start at lesson 1.

- **Watch demo** plays a local 3D example with a synchronized camera view.
  Pause, scrub the timeline or set playback speed from 0.25× to 2×.
  Watching leaves the project untouched and earns no marks.
- **Guided** shows the next action, hints and pointers in the workbench.
  Choose **Create and learn** and pick a new project name.
- **Independent** gives you the goal without step pointers or solutions.
  Use the same panels. The learning path counts independent passes separately.

![Lesson 12 replay with the virtual camera and the simulated D600](academy-demo.png)

## Your practice project

Keep physical devices disconnected. The guide opens next to
the regular workbench in a simulated D600 project. You operate the panels
yourself. A highlighted control suggests the next action. Choose **Show me**
to find it again, or use the eye button to hide pointers. **Open** switches
panels. It never starts a program or moves the simulator.

The first view labels the camera, cup and tray. Before Home, the robot is
drawn at rest. Choose **Table** for a closer look. Orbit and zoom freely
after a lesson frames the scene. In the batch exercises an orange line
traces the reported tool positions. The wrist diagram shows W in degrees.
On a small screen, the current instruction appears below the workspace.

Use the lesson selector to revisit a topic. Each lesson has three checks
and a question. When the three checks pass, answer the question to earn
a lesson mark. Incorrect graded checks and answers cost 10 points each
from 100, down to 50 on a pass. Only completed attempts count. Open
**Learning path** for the best score, error count and lessons to revisit. **Skip lesson** moves ahead
without awarding a mark. **Practise again** clears the attempt, keeps earned
marks and rechecks saved data. Use **Hint** and **Why it works** for context.
Checkboxes record your own observations. Other checks read the current project, robot or run results.
Closing the guide leaves the project open and does not stop a run. Use
**Delta X Academy** to reopen the guide or **Resume here** on the start
screen. Points, programs, the tray and operator settings belong to the
project. Lesson number and completion marks stay on this computer when
local storage is available. Retrying within a lesson reuses its sample.
Returning later and choosing **Create sample in Program** creates a new one.

**STOP** and **Esc** request an application-wide stop. After stopping,
return to Control and Home the simulator before another run. Never rely
on a software stop as an emergency stop.

## Workbench lessons

| Lesson | Action | Check |
| --- | --- | --- |
| 1 · Cell | Orbit in Workspace. Select Table for a close view. | Locate the camera and cup. Enter the number of pockets in your current tray. |
| 2 · Wrist | In Control, Home and jog W one step each way. | W returns to 0°. |
| 3 · Position | From Home, jog X and Y. Use Go to a position for Z and W. | X 20, Y −10, Z −672, W 30°. |
| 4 · Tool | Home. Switch the simulated vacuum on and off. | The output changes. There is no part in the cup. |
| 5 · Points | Save Safe (0, −10, −672), Pick (0, −10, −702) and Place (−48, −116, −702). Lift to −672 before travelling sideways. | Each named point is saved in Variables. |
| 6 · Fixed pick | Arrange the pick and place steps, create the sample and use Dry run in Program. | The report finishes without a collision. The sample is outside the project start list. |
| 7 · Image | In Vision → Practice draw a region around the table. Take a picture in Output. | Blue bars remain in the result. |
| 8 · Scale | Inspect the existing Practice calibration. Convert 400 px at 0.25 mm/px. | Enter 100 mm for AB. Check that the error at C is below 0.5 mm. |
| 9 · Part | In Parts draw a box around one bar, inspect the proposal and cancel it. Test Output. | Read X, Y and angle A. In the size exercise select the blue 32 × 12 mm bar and try ±1 mm. Find all three targets with no distractors. |
| 10 · Batch | Home if needed. With the cup off, choose Run project. | Made matches the tray size. Taken and PutDown both increase by that amount. |
| 11 · Refill | Arrange shake, settle and detect. Create the sample and press Run in Program. Test Vision → Output again. | Three eligible bars appear. Refilling clears the virtual tray. |
| 12 · Tray | In Variables select Tray. Save 2 rows, 3 columns, 48 mm pitch and zero offset. Run project. | Made reaches 6. The second refill preserves the first row. |
| 13 · Recovery | Resolve a miss, stop, wrong part, overlap, calibration drift, empty table and full tray. | After each fix, capture again and verify one pick and release in the isolated exercise. Production counts stay unchanged. |
| 14 · Operator | Save Operator setup with Made. Open Operator and run. Return to Production. | Compare the latest run with the tray size. |
| 15 · Review | Review five commissioning topics and identify what still needs checking before a physical trial. | Course completion grants no permission to move hardware. |

### How to read a batch

**Waiting for a new run** means a prior value of Made does not count.
During a run each check in the grid represents one placement in the
program's row order. It uses Made and the change in both counters since
the run started. At the end the guide also reads the simulated world.
Each pocket must contain exactly one bar within 1 mm of its centre with
its long axis within 2° of horizontal. A 180° turn is equivalent. The cup
must be empty. These are simulation checks, independent of the camera. In lesson 12 look for **6/6 placed**,
**Picked 6** and **Released 6**. Then answer the question.

![Lesson 12 showing six simulated placements and the end-of-lesson question](academy-tray.png)

For a fresh batch after an empty camera result, use lesson 11. To return
to the default tray, set one row, three columns, 48 mm pitch and zero X offset.
See the [illustrated operator exercise](README.md) for the default cycle.

## Practical exam

Choose **Create exam project** from the learning path or after lesson 15.
Create a separate simulation project. It contains a D600, a Practice
camera and basic variables, with no program on the start list. Each
requirement earns 20 points. All five are required for a pass.

1. In **Vision → Practice → Image**, draw a search region around the three
   blue bars. In **Output**, detect all three.
2. In **Variables**, edit **Tray** to two rows, three columns, 48 mm pitch
   and zero offset. Save.
3. Arrange the six sections of the cycle. Check the sequence, expand
   **GScript** to read the generated program, then create it. Check that
   this is the only program selected for startup.
4. In **Control**, Home the simulator. In **Program**, complete a dry run
   with no reported collision.
5. At 80/100, choose **Run project** in **Workspace**. Wait for the second
   refill, six releases and the final inspection. A pass reads **100/100**.
   If a requirement was missing when you started, correct it before running
   a new batch.

![A completed practical exam with all six slots occupied](academy-exam.png)

In the exam, **Retry** resets the simulated table, tray contents and world
counters. It keeps your project, tray dimensions and previous pass on this
computer. Turn off the simulated vacuum first. Repeat the checks for a fresh result. An identical start program can be reused.
The exam has its own result, separate from the 15 lesson marks.

## Vision Conveyor Packing

Choose **Start learning → Conveyor packing**. The D600 scene starts with
a local example. Select **Whole cell** to see the arm, **Both belts** to
zoom in. Orbit the view, change the speed or pause to inspect the camera.
The two numbered grids on the right represent two separate cartons.

![Four aligned pouches, two full cartons and the final exam settings](packing-exam.png)

### Work through the five chapters

1. **Set up the cell, 1–4.** Follow a pouch from the upper belt to the
   lower belt. Watch X, Y, Z and W during transfer. Choose **Guided**.
   Change each belt speed independently. The orange light barrier registers
   a carton edge. The encoder questions use sample pulse counts. The
   virtual station itself uses constant speeds.
2. **Machine vision, 5–8.** Set a 40 × 20 mm pouch. Select a pouch on
   the camera image and inspect its centre. One white patch near one
   end identifies the printed end. In lesson 8 enable **White print · 360°**
   with the print hidden and select the unmarked pouch. Expect rejection.
   Without a unique mark a rectangle only defines an axis modulo 180°.
3. **Tracking, 9–12.** Pause and choose a clear pouch with its centre
   inside the dashed window. Compare its X at capture with where the
   cup will meet it. Enable **Follow belts** and **Align W**. The generated
   program turns at clearance, follows the pouch, lifts it, then rotates
   to zero before following the carton.
4. **Cartons, 13–16.** At detection the front crosses X = −50 mm.
   The two default centres are 28 and 84 mm behind that edge. For six
   pockets try 144 × 72 mm, two rows and three columns. Each pocket
   needs at least 8 mm beyond the pouch size in both dimensions.
5. **Production, 17–20.** Start the simulation and watch it finish.
   A red cross indicates an incorrect orientation. In lesson 18 observe
   the failed run all the way through, select **Normal** and repeat.
   Compare supply with demand in lesson 19. Use **Independent** to practise
   without the explanation. Enter the requested result and choose **Test**.

![A missing white mark is rejected during practice](packing-mark.png)

### Practical exam and desktop project

Use 40 × 20 mm pouches, a 112 × 72 mm carton with one row and two columns,
30 mm/s infeed and 28 mm/s outfeed. Enable all three functions. A complete
local run needs four correct placements, two full cartons and no misses.
Scrubbing is for review. **Run again** starts a fresh attempt. Course
marks are saved locally, separately from the feeder course.

Choose **Create simulator project** after the exam or from a normal
lesson setup. Alternatively choose **New project → Pack into cartons**,
select the simulated **Delta X S D600** and enable **Vision Conveyor
Packing**. Set the same dimensions and speeds. This creates a separate project with two editable GScript
programs. It does not run them. The browser mock previews the station.
Use the desktop simulator to exercise tracking.

![Belt practice detecting white-ended pouches in the simulated project](packing-vision.png)

- In **Vision → Belt practice**, check the camera, calibration and pouch
  model. The preset is for a blue rectangle with a white patch centred
  30% of the long side from its centre. A cut outline, missing or double
  patch must not be used as a direction. An arbitrary printed logo would
  require its own recognition method.
- In **Vision → Cartons → Output**, inspect the virtual Box input. In
  **Variables**, check the points in **Box**. They move together from
  the sensor timestamp. The simulator creates a carton every 250 mm.
- In **Program**, read **Line** for image capture and sensor handling,
  then **Pack into cartons** for assignment, rotation, tracking and
  pickup checks. Both programs must be on the start list.
- With the simulated D600 and virtual I/O only, Home in **Control** and
  choose **Run project**. Compare Made, pickups, releases, full and short
  cartons. Choose **Stop** after two full cartons. Check the run journal.
  The desktop programs run continuously until stopped or interrupted.
  The teaching timeline is bounded to two cartons and uses simplified timing.

The training model uses rigid pouches with visible top faces. It does
not simulate flexible film, suction leakage or a physical installation.

## Offline classroom

The single-file classroom retains independent practice scenes, a local
grip signal and illustrative shaking. Its marks are separate. The D600
wizard can take the tray dimensions from a lesson. Camera images, faults
and simulated poses in the classroom are temporary. The desktop simulator
processes synthetic images. Neither environment models feeder dynamics or
validates a physical cell.

With the repository dependencies already installed, run
`node scripts/build-academy.mjs`. Open `bundles/tutorials/Delta-X-Academy/Academy.html`
in a WebGL-capable browser. The mock backend is used. No installation,
network service or camera permission is needed. A relative link such as
`Academy.html?academy=8` opens a fresh calibration sample. The offline build
is intended for these exercises and the D600 wizard, not plugin installation.
