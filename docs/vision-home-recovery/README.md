# Vision Home Recovery on a simulated Elbot

**Goal:** use one virtual camera image to compare four possible joint configurations and
check which one agrees with an assumed range of readings. Finish with a simulated
confirmation. This exercise never moves the robot, changes Home or writes offsets.

You need a desktop build with **Vision Home Recovery**. No camera, printed board or
physical robot is needed. The feature is available only for a connected built-in Elbot
simulator in the local desktop window.

## 1. Open the example

1. On the start screen, under **Try the simulator**, choose **Elbot** and press **Start**.
2. In the device list select that Elbot. Check for **Connected** and **Simulated**.
3. Open **Control** and press **Vision Home Recovery** in the row with **Home**.
   Leave **Home** alone. You can review an example before the simulator is homed.
4. On first use, wait for the virtual camera to be prepared from 32 synthetic poses.
   Leave **Camera view** on **Example · Lost references** and the ±15° box clear.

## 2. Match the scene to the image

![Simulated Elbot with the fixed reference board on the left, a smaller wrist board and a camera on the right](rig.png)

In this illustration, the board on the stand stays fixed relative to the robot base.
The second board follows the wrist. The dashed lines show the camera looking at both.
In the camera image, find the fixed board on the left and the wrist board on the right.

![Virtual camera and 3D view above four joint solutions](solutions.png)

- **Virtual camera** marks 49 inner corners on each board. RMS measures the pixel
  discrepancy when the estimated wrist board is projected back onto the image. It does
  not tell you the position error in millimetres or which turn of J6 is correct.
- **3D preview** shows the row you select. Drag to rotate, scroll to zoom and press
  **Front view** to reset the view. The simulator itself stays still.
- **Readings** shows the simulated joint readings after losing their references.
  Each solution is a possible set of angles for the same flange pose. **4/4** means
  all four remain possible.

## 3. Try to tell the solutions apart

Select **Solution 1**, then **Solution 4**. J4 changes by about 180° and J5 changes sign.
Now compare **Solution 3** and **Solution 4**. J1 through J5 agree. J6 reads −344.99°
in one and +15.01° in the other, exactly 360° apart. Both show the same wrist orientation.
One picture cannot recover that turn count.

Even when **Solution 4** is selected, **Confirm simulation** stays disabled. Selecting
a row changes the preview only.

## 4. Check the assumed bound and offsets

Select **Assume each reading is within ±15°**. Each of the six differences must fit that
bound, without adding or subtracting whole turns. This is an assumption of the exercise.
An incorrect reference can still select the wrong turn.

![Only Solution 4 remains under the simulated bound and the offset row is visible](offsets.png)

Expect **1/4**, **Solution 4** and the **Offset** row. For each axis subtract the reading
from the proposed angle. For example, J1 is 4.00° − 11.00° = −7.00°. For J6 the offset
is 15.01° − 7.00° = +8.01°. Solution 3 would need −351.99° on J6 alone.

Press **Confirm simulation**. Look for **Confirmed** and a green review message.
Nothing moves. **Capture again** starts the example over. **Close** discards the review.
Use **Close** or × to exit normally. **Esc** also triggers STOP.

## 5. Try live and blocked views

| Camera view | What to check |
|---|---|
| **Live · Current Elbot** | The virtual camera follows the connected simulator. Wait for it to stop and press **Freeze frame** before filtering. **Resume live view** clears the review. The starting pose can have a straight wrist. |
| **Example · Straight wrist** | Both boards are visible but J4 and J6 cannot be separated reliably. Expect no preview solution and no confirmation. |
| **Example · Hidden board** | The wrist board is missing. The fixed board alone cannot locate the wrist. Confirmation remains disabled. |

Return to **Example · Lost references** to repeat the exercise. If the button is absent,
check the build, the selected device and the **Simulated** label. The remote page and
real Elbot connections do not offer this review.
