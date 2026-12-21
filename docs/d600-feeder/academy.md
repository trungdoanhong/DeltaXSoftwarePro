# Delta X Academy • D600

Open **Start learning** on the start screen. Use a local window with no physical
device connected and no active run. Opening a lesson loads an independent
practice scene. It does not open, change or run a saved project.

Choose the lesson number in the sidebar, or in the list above the exercise on a
small screen. Use the controls under the model. Three check marks unlock a
question. Select an answer to finish the lesson. Review the explanation, try
the extra exercise, or reset the sample. The last lesson number and completion
marks are local to this app or browser if storage is available. Reopening a
lesson restores its starting conditions, including an empty counter.

**STOP** and **Esc** still request the application-wide stop. They also freeze
practice, including a held part. Reset the lesson to start a new example.
Never use a software stop as an emergency stop.

## Practice samples

Every row opens with its own sample state. Work through the rows in order
or revisit one independently. The camera view is a simulated top-down image.
In the 3D views, drag to orbit, scroll to zoom or double-click to reset.

| Lesson | Try this | Check |
|---|---|---|
| 01 · Tour | Visit Table, Camera and Tray. Find the cup, camera post and feeder. | Three bars are on the table and three pockets are empty. |
| 02 · Reference | Home the virtual D600, turn W one step each way. | Z is −608 mm in this exercise. Only W changes with rotation. |
| 03 · Jog | Step X twice forward, Y once back and W twice forward. | X 20, Y −10, Z −672 mm and W 30°. |
| 04 · Tool | Turn on suction, lift 30 mm, lower and release. | The grip signal follows the held bar. |
| 05 · Teach | Move to and save Pick, Place and Safe in order. | Contact is −702 mm. Safe is −672 mm. |
| 06 · Fixed cycle | Assemble the six motion blocks, read the excerpt and run. | Exactly one bar is released. The cup is empty. |
| 07 · Image | Increase the half-width of the region from 35 to 85 mm, capture and detect. | All three centres are eligible. |
| 08 · Mapping | Select A then B. Try 90 mm, then 100 mm and check C. | Only the second scale gives 0.25 mm/px and C within 0.5 mm. |
| 09 · Shape | Select one isolated rectangle. Detect and reject ambiguous objects. | Three bars remain. A is the angle. W in a detection is width. |
| 10 · Vision pick | Capture, take one, then run the rest. Inspect the standard program. | The first pick uses −40° and releases at 0°. Counts are 3 placed and 0 missed. |
| 11 · Feeder | Shake, wait until stable and detect again. | After settling, X and the long-axis angle have changed sign. |
| 12 · Pattern | Try an X offset. Set two rows, three columns and pitch 48 mm. Run. | A second batch fills row two. All six pockets are occupied. |
| 13 · Recovery | Inject a miss, empty table and full tray separately. Choose the matching recovery. | Wrong recovery leaves the fault active. A miss never increases output. |
| 14 · Operation | Name a product, enable Made, preview and run. | The preview ends with three releases. Try the real project wizard below. |
| 15 · Review | Read all five topics and identify missing evidence. | A course mark records reading only. It cannot enable hardware. |

## Move from the lab to the standard project

From lesson 10 onwards, choose **Open D600 template**. Give a new project a
unique name, confirm **Vibratory feeder · D600**, and follow the
[illustrated operator exercise](README.md). Use the default simulated device.
The project starts with the standard three-slot GScript, regardless of lab
settings. The operator preview, jog poses, two-row refill and injected faults
are local exercises. They are not written to the project or sent to a device.

The lab uses known synthetic geometry and a simulated grip signal. The desktop
simulator processes rendered images. The feeder animation illustrates two
settled layouts, without a dynamics model. The timing, tool output, clearance
and validation tolerances are teaching values only. Physical commissioning
requires a separate site-specific assessment. See the
[OSHA industrial robot systems technical manual](https://www.osha.gov/otm/section-4-safety-hazards/chapter-4)
for background on safeguards and integration.

## Offline classroom

With the repository dependencies already installed, run
`node scripts/build-academy.mjs`. Open `bundles/tutorials/Delta-X-Academy/Academy.html`
in a WebGL-capable browser. The mock backend is used. No installation,
network service or camera permission is needed. A relative link such as
`Academy.html?academy=8` opens a fresh calibration sample. The offline build
is intended for these exercises and the D600 wizard, not plugin installation.
