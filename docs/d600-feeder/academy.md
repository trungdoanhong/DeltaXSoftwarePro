# Delta X Academy • D600

Choose **Start learning → Create and learn** in a local window. Pick a new
project name. Keep physical devices disconnected. The guide opens next to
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
a lesson mark. A wrong answer gives a hint. **Skip lesson** moves ahead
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
| 1 · Cell | Orbit in Workspace. Select Table for a close view. | Locate the camera, cup and three empty pockets. |
| 2 · Wrist | In Control, Home and jog W one step each way. | W returns to 0°. |
| 3 · Position | From Home, jog X and Y. Use Go to a position for Z and W. | X 20, Y −10, Z −672, W 30°. |
| 4 · Tool | Home. Switch the simulated vacuum on and off. | The output changes. There is no part in the cup. |
| 5 · Points | Save Safe (0, −10, −672), Pick (0, −10, −702) and Place (−48, −116, −702). Lift to −672 before travelling sideways. | Each named point is saved in Variables. |
| 6 · Fixed pick | Create the sample and use Dry run in Program. | The report finishes without a collision. The sample is outside the project start list. |
| 7 · Image | In Vision → Practice draw a region around the table. Take a picture in Output. | Blue bars remain in the result. |
| 8 · Scale | Inspect the existing Practice calibration. Convert 400 px at 0.25 mm/px. | Enter 100 mm. |
| 9 · Part | In Parts draw a box around one bar, inspect the proposal and cancel it. Test Output. | Check X, Y and angle A. |
| 10 · Batch | Home if needed. With the cup off, choose Run project. | Made matches the tray size. Taken and PutDown both increase by that amount. |
| 11 · Refill | Create the sample and press Run in Program. Test Vision → Output again. | Three eligible bars appear. Refilling clears the virtual tray. |
| 12 · Tray | In Variables select Tray. Save 2 rows, 3 columns, 48 mm pitch. Run project. | Made reaches 6. The second refill preserves the first row. |
| 13 · Recovery | Match a response to a miss, an empty table and a full tray. | These are decisions only. Production counts stay unchanged. |
| 14 · Operator | Save Operator setup with Made. Open Operator and run. Return to Production. | Compare the latest run with the tray size. |
| 15 · Review | Read and acknowledge five commissioning topics. | Course completion grants no permission to move hardware. |

### How to read a batch

**Waiting for a new run** means a prior value of Made does not count.
During a run each check in the grid represents one placement in the
program's row order. It uses Made and the change in both counters since
the run started. This diagram shows counts. The camera does
not inspect the tray pockets. A final **Batch complete** requires a completed
program and matching counts. In lesson 12 look for **6/6 placed**,
**Picked 6** and **Released 6**. Then answer the question.

![Lesson 12 showing six simulated placements and the end-of-lesson question](academy-tray.png)

For a fresh batch after an empty camera result, use lesson 11. To return
to the default tray, set one row, three columns, 48 mm pitch and zero X offset.
See the [illustrated operator exercise](README.md) for the default cycle.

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
