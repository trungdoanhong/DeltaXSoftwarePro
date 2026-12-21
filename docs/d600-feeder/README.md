# Delta X S D600 • Camera-guided picking from a vibratory feeder

For guided lessons, start with [Delta X Academy](academy.md).

Practise one batch with a four-axis Delta X S. A fixed camera looks down at
scattered components on a stationary table. The robot takes one at a time,
turns each with its W axis and releases it in a separate tray slot.

Use **Vibratory feeder · D600** in a build containing this template. The
screenshots show the Vietnamese browser simulator. The English controls are
given beside the Vietnamese labels. The browser uses known poses from a
drawn scene. The desktop simulator measures a synthetic image through its
Practice calibration. Small differences in the readings are normal.

## 1. Make and run the cell

1. From the start screen select **New project** (*Dự án mới*). Give the
   exercise a new name. Choose **Vibratory feeder · D600** (*Bàn rung · D600*)
   at the bottom right, then **Next** (*Tiếp*). Skip device discovery.
2. Confirm **Delta X S D600 · 4 axes · Simulator only**. Select **Create the
   cell** (*Tạo cell*). Look for one simulated robot, the **Practice** job,
   the Wait and Part points, a Tray list and the **D600 feeder** program.
   Keep the default one row of three pockets for the example below.
3. Choose **Open the operator screen** (*Mở màn hình vận hành*).
   Select **Home** (*Về gốc*) and confirm for this simulator. Wait for
   **Ready** (*Sẵn sàng*). Leave the speed at 100 mm/s.
4. Select **Run** (*Chạy*) once. The assorted practice shapes visible before
   Run give way to three blue bars. Keep the tab visible during the exercise.

![Choose the highlighted feeder tile in the last row](choose.png)

## 2. Follow one component

Watch **Camera · Practice** and the X, Y and pick angle readouts. The program
waits 500 ms after a virtual refill, moves clear, takes a fresh picture and
chooses a blue bar with a known angle. The first target on a fresh table is
near X 0, Y −10 mm, angle −40°. The camera shows only the input area.

![The first camera target and the three scattered parts](inspect.png)

At the pick the wrist matches the long side of the bar. After the simulated
vacuum takes it, the robot lifts 30 mm, turns the wrist to 0° above the tray
and lowers to release. It checks both pickup and release before counting a
part. Each trip starts with a new picture, so the list shrinks from 3 to 2 to 1.

| First batch, in observed order | Pick X, Y (mm) | Pick W | Change in W | Release X, Y (mm) |
|---|---|---|---|---|
| 1 | 0, −10 | −40° | +40° | −48, −116 |
| 2 | 54, 14 | +80° | −80° | 0, −116 |
| 3 | −56, 20 | +25° | −25° | 48, −116 |

Check **Last run** (*Lượt trước*) for **3 taken, 0 missed, 3 put down** and
the completion message. An empty camera alone proves nothing about release.
The daily total can include earlier runs. Press **Run** again without
recreating the cell. The tray is cleared, X and the angle change sign and
the last-run figures should again be 3, 0, 3. Starting from zero, the daily
quantity should now be six.

![Completed batch with the last-run tally and an empty input area](result.png)

## 3. Inspect the motion and program

After completion choose **Exit** (*Thoát*). Dismiss the legacy import suggestion
with *Để sau* if present. Under **Control** (*Điều khiển*) verify the simulated
device and the four readouts X, Y, Z, W. In this project only, with the single
feeder program selected, press **Run project** (*Chạy dự án*) once for another
batch. Watch **Workspace** (*Vùng làm việc*) for the robot, **Vision** for the
remaining bars and **Program** (*Chương trình*) for the executing line.

![D600 in the workbench with the tool on and W at minus 40 degrees](moving.png)

In **D600 feeder**, follow these lines without editing them.

- `practiceFeed()` clears the virtual tray and loads three settled bars, each
  32 × 12 mm. It models the outcome of a shake. There is no motor or I/O pulse.
- `detect("Practice", "Parts")` and `readDetection("Parts", #I, "P")` give
  robot coordinates. Only type 2 with `AngleKnown = 1` is selected. The
  program checks |X| ≤ 85 and |Y| ≤ 50 mm. The calibrated angle
  `#VisionItems.P.A` is in degrees. Field `.W` is the measured width in mm.
- `W[#PickA]` in a move sets wrist angle. `W1` in `M03 D0 W1` belongs to
  the simulated output command. The program checks `#Practice.Taken` after
  pickup and `#Practice.PutDown` after release.
- The virtual table is at Z −705 mm. The pick and release are at −702,
  travel at −672. The robot finishes at `Wait` (0, −160, −672) with W 0°.
  The loop reads each point in `Tray` in row order. The default X spacing is 48 mm.
- In **Variables → Tray** change the grid while idle. Two rows of three
  need two batches. After the first three picks, `practiceFeed("keep")`
  retains the filled pockets and prepares three new bars. The program reads
  the saved list each run. Custom point lists outside the supported grid
  remain editable as ordinary variables.

## If a check fails

| Symptom | Check in the simulator |
|---|---|
| No tile or no W readout | Use the build with this template. Start a fresh feeder project instead of adding a generic three-axis device. |
| No target or unknown angle | Restore the built-in Practice camera, its calibration and Blue bar. Hide the calibration board. A disc has no long axis. |
| Pick outside the feeder or a miss | Check the job, table Z and Part.Z against the defaults. Keep the X/Y guard in place. |
| Stopped mid-cycle | **STOP** or **Esc** stops the cell. Check whether the tool holds a part. Start a fresh exercise if interrupted while holding one. Home again when prompted. |
| Empty picture after a run | Check the three counters and the completion message. Run again to refill. |

## Where simulation ends

This cell only accepts a simulated four-axis D600. Checking taught positions
does not enable hardware. Do not reuse its coordinates, output numbers, delays
or program on a machine. The two patterns do not simulate vibration, overlaps,
occlusion, vacuum loss or settling time. A symmetric rectangle has a 180°
ambiguity. A polarised component needs a visible orientation feature and a
separate rejection test.

A physical project needs the actual feeder interface and stationary signal,
a camera calibrated in the robot frame at part height, verified tool centre
and wrist zero, grip and release feedback, tray registration and a separate
safety review. No physical equipment was tested.
