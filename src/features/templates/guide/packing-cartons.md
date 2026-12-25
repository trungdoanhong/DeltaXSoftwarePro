# Pack pouches into cartons · D800, two conveyors, a PLC

A Delta X S D800 with axis W picks thin rectangular pouches from belt 1 while it runs, turns each pouch straight and packs it into a carton standing still on belt 2. A PLC runs and stops belt 2.

![Seen from above: the camera, the pick area on belt 1, the robot and the carton on belt 2](cell.svg)

Who does what:

- The camera finds the pouches and measures their position and the direction of the long side.
- The app moves the robot. When a carton is full, it sends the PLC one pulse to change cartons.
- The PLC runs belt 2, stops it when the next carton reaches the sensor and reports back to the app.
- Belt 1 runs all the time. It does not have to be connected to the app.

This cell fits when pouches need no alignment by logo, a layer holds up to 2 × 3 pouches and the carton stands still while it is filled.

You need:

- A D800 robot with axis W and a vacuum cup on output D0.
- A fixed camera looking down on belt 1, upstream of the pick area.
- A PLC with Modbus TCP or Modbus RTU.
- A sensor that sees a carton at the packing position, and a signal that says belt 2 stands still.
- An emergency stop circuit that cuts the robot and both conveyors.

> The STOP button and the Esc key in the app stop the robot. They do not stop a conveyor that the PLC runs. This software does not replace the emergency stop circuit.

> This cycle has been tested on simulators only. On the real machine, follow every slow-speed step of this guide.

## Practise on the simulator

Do this before the machine is ready. Nothing real moves.

1. On the start screen press **New project**, type a name, choose **Pack into cartons** and press **Next**.
2. Choose the robot Delta X S, then the size 800 mm in the box beside it.
3. Leave **Try it on the simulator first** on.
4. **Turn parts with axis W**: choose **Straighten the edges · No logo needed**.
5. **Carton conveyor mode**: choose **Indexing · Stop to fill each carton**.
6. Choose the rows and columns. Enter **Inside depth** and **Layers**, plus **Layer height** when there are several layers. On the simulator a D800 carton can be up to 66 mm deep.
7. Press **Create the cell**, then **Open the operator screen**.
8. Press **Home**, confirm, then press **Run**.

Watch the robot fill a carton, belt 2 bring the next one and the robot carry on. On the simulator, a simulated X Conveyor does the work of the PLC. The project for the real machine uses the PLC signals.

To practise measuring a belt, change **Belt speed** in Vision, step **Image**, then measure it in step **Output**.

## Prepare the PLC signals

The app is the Modbus client, the PLC is the Modbus server (slave). Turn on the Modbus server of the PLC; some PLCs need an extra program block for it. The cell uses three signals:

| Name | Written by | Meaning |
|---|---|---|
| `Box` | PLC | 1 while a carton is at the packing position |
| `Stopped` | PLC | 1 only when belt 2 stands completely still |
| `Advance` | App | 100 ms pulse: change one carton |

Suggested addresses. The app counts from 0; the last column is how many PLC manuals write them:

| Name | Kind | Address | PLC manual |
|---|---|---|---|
| `Box` | **Input bit** | 0 | 10001 |
| `Stopped` | **Input bit** | 1 | 10002 |
| `Advance` | **Output bit (coil)** | 0 | 00001 |

If the PLC has registers only, use three **Holding register** signals with the values 0 and 1. `Advance` must be readable and writable, because the app reads it back before every carton change.

- Take `Stopped` from the drive or the encoder of belt 2. Without either, let the PLC wait for a while after it removes the run command before it reports 1.
- Debounce `Box`. Carton flaps and gaps must not make the signal flicker.
- The app reads the signals at intervals, 100 ms by default. Every state must last at least 200 ms, so the gap between two cartons must be long enough.

> Do not wire `Advance` straight to a contactor. Use it as a request to the PLC program, so the PLC keeps the interlocks and the safety of the conveyor.

## Write the PLC sequence

![Timing of the signals Advance, Stopped and Box through one carton change](plc.svg)

One carton change, by the numbers in the picture:

1. The robot has risen clear of the full carton. The app sets `Advance` for 100 ms.
2. The PLC starts belt 2 and sets `Stopped` to 0 at once.
3. The full carton leaves the sensor, `Box` goes to 0.
4. The next carton reaches the sensor, `Box` goes to 1. The PLC stops the belt.
5. The belt stands still and the PLC sets `Stopped` to 1. The robot starts packing.

Three rules:

- Change cartons only on the rising edge of `Advance`. Holding `Advance` at 1 must not run the belt any further.
- `Stopped` must go to 0 before the next carton reaches the sensor. Otherwise the program stops with an error.
- While the robot packs, `Box` and `Stopped` must stay at 1.

An example in Structured Text. Rename the variables and add the interlocks of your machine:

```
AdvanceEdge(CLK := Advance);

IF NOT SafetyOk THEN
  Step := 0;
ELSE
  CASE Step OF
    0: (* wait for a request *)
      IF AdvanceEdge.Q THEN
        Step := 1;
      END_IF
    1: (* the old carton leaves *)
      IF NOT Sensor THEN
        Step := 2;
      END_IF
    2: (* wait for the next one *)
      IF Sensor THEN
        Step := 0;
      END_IF
  END_CASE
END_IF

RunBelt2 := SafetyOk
  AND (Step <> 0);
Standstill(IN := NOT RunBelt2,
  PT := T#300ms);
Stopped := Standstill.Q;
Box := Sensor;
```

Add a timeout in the PLC: when no carton comes for too long, stop the belt and tell the operator. The 300 ms above is only an example. Measure how long the belt takes to stand still on your machine.

## Create the project for the real machine

1. Press **New project**, type a name, choose **Pack into cartons** and press **Next**.
2. Choose Delta X S and the size 800 mm. Turn **Try it on the simulator first** off.
3. **Turn parts with axis W**: choose **Straighten the edges · No logo needed**.
4. **Long side in the carton**: 0 lies along the X axis of the robot, 90 lies across it.
5. **Carton conveyor mode**: choose **Indexing · Stop to fill each carton**. **Belt 2 controller**: choose **PLC · One index per pulse**.
6. Keep `io0`, `Box`, `Stopped` and `Advance`. If you change a name here, use the same name when you set up the signals.
7. Choose the **Rows** and **Columns** of one layer. **Timeout per step (s)** must be longer than a carton change takes.
8. Enter the carton size, then press **Create the cell**.

How to measure the carton:

- **Inside depth**: from the floor to the highest edge, flaps included if they stand up. A soft pouch usually sags below the cup, so add the sag you measure.
- **Layer height**: stack a few layers by hand, measure the total height and divide it by the number of layers.

The robot crosses 30 mm above the rim. That height cannot go above Z −728 on a D800, so belt 2 must stand low enough below the robot. The program checks this when it starts.

## Connect the robot and check axis W

> Clear the area the robot can reach and stay out of it. Keep a hand near the emergency stop.

1. Open the project, press **Add device** and connect the Delta X S. Check that the size is D800.
2. In **Control**, set **Axes** to 4, then press **Home**.
3. Jog each axis in small steps. See that X, Y, Z and W change the right way.
4. Jog W to −90, then to +90. The air hose and the cables must not pull or twist.
5. Watch W as the angle grows: the tool must turn from X+ toward Y+. If it turns the other way, correct the direction of axis W on the robot before you go on.
6. Under **Tool**, choose **Vacuum**, press **On**, then **Off**. Try to hold a real pouch.

If W shows no number, axis W is not enabled on the robot. Choose the robot in the **Console** and send `M60 D1`. The robot remembers this setting. If W cannot reach ±90, the limits of axis W are too narrow; change them as the robot manual describes, once you are sure that the cables do not twist.

## Connect the PLC and test the signals

1. Press **Add device**, open the tab **PLC / I/O** and choose **Network (Modbus TCP)**.
2. Enter the IP address of the PLC. The port is usually 502 and the **Unit** usually 1. Press **Connect**. For an RS-485 PLC, choose **Serial line (Modbus RTU)** instead.
3. In **Control**, choose the PLC and press **Set up signals**.
4. Add `Box`, `Stopped` and `Advance` with the same kinds and addresses as in the PLC.
5. Set **Read every** to 50 ms if the PLC and the network can keep up, then press **Save**.

The project needs a device with the ID `io0`. The first PLC of a project gets this ID.

Test line by line, with nobody near belt 2:

| Do this | You must see |
|---|---|
| Station empty, belt 2 still | `Box` off, `Stopped` on |
| Put a carton at the sensor | `Box` on, without flicker |
| Turn `Advance` on, then off | The belt moves exactly one carton, `Stopped` goes off and on again |
| Turn `Advance` on and leave it | The belt still moves only one carton. Turn `Advance` off afterwards |

If a line does not match, correct the PLC before you go on.

## Set up and calibrate the camera

Open **Vision** and choose the job `Belt` that the project made.

1. Step **Image**: choose the camera. Use **Draw the area** to keep only the belt surface and leave out its sides and the robot base.
2. Glossy pouches: use a diffuse light and turn on **Leave out glare (glossy parts)**.
3. Moving belt: set a short exposure, about 1–2 ms, so the edges of a pouch stay sharp. Add light if the picture is dark.
4. Step **Calibration**: the robot must be homed. The marks must lie at the height of the top of a pouch.

Choose **How to calibrate** by where the camera stands:

- The robot can touch everything the camera sees: use **Touch points** with at least 4 marks spread wide, or **Chessboard + 2 points**. Add one **Check only** point to know the real error.
- The robot cannot reach the camera's view: tick **The marks ride the belt (the robot cannot reach what the camera sees)**. This needs an encoder on the belt, or a belt that the app runs.
- The robot cannot reach it and belt 1 has no encoder: choose **Chessboard + 2 points**, then **Tool along the belt**.

Read the error under **Result**. If it says **Too far off**, delete the point with the large error and take it again.

> Do not move the camera after calibration. If somebody bumps it, calibrate again.

Along the belt, the camera should see more than one pouch length plus the distance the belt runs in 1 second. A pouch must be seen in two pictures in a row before the robot picks it. The robot arm must not cover the picture.

## Teach the pouch and measure belt 1

Teach the pouch after calibration, so its size is measured in mm.

1. Stop belt 1 and lay one flat pouch under the camera.
2. Step **Parts**: drag a box around the pouch.
3. **Looks the same after**: choose **Half turn**. Both ends of the pouch then count as the same.
4. Press **Add part**. Lay down more pouches at several angles and see that the outline follows their edges.

Pouches must not touch or overlap. Pouches that stick together are left out.

Step **Output**:

1. Tick **The parts ride on a conveyor**.
2. With an encoder on belt 1: choose it under **Belt position from**. Without one, the belt must run very steadily.
3. Run belt 1 at its working speed with a few pouches on it and the robot out of the picture.
4. Press **Measure with the camera**, then **Use this velocity**. Measure again whenever you change the belt speed.

Open step **Run** and check the line **Ready: a program can use this job.**

## Teach the points and the Box list

Go to **Control** and open **Taught points**. Jog the robot to each place, then press the ↻ button of that point. Both belts must stand still.

| Point | Where to put the cup |
|---|---|
| `Part` | Touching the top of a pouch on belt 1. Only its height Z is used |
| `BeltFrom` | One corner of the pick area on belt 1 |
| `BeltTo` | The opposite corner of the pick area |
| `BoxFirst` | The place in row 1, column 1, on the carton floor |
| `BoxRowEnd` | The place in row 1, last column, on the carton floor |
| `BoxLastRow` | The place in the last row, column 1, on the carton floor |

- The pick area should come after the camera's view. Leave some room before the edge of the robot's reach, because the robot comes down while it follows the belt.
- To teach a point in the carton, put the carton exactly where the PLC stops it, lay a pouch in the place and lower the cup until it touches the top of the pouch.
- The cup must reach the floor without touching the walls. Check it with W at 0, the angle at which the robot puts pouches down.
- With a single row you do not need to teach `BoxLastRow`. With a single column you do not need `BoxRowEnd`.

After teaching the three corners, save the places again:

1. Open **Program**, press **Make from…**, then **Tray / pallet…** In a narrow panel the button shows only a wand.
2. Check the three corners, the rows, the columns and the list name `Box`.
3. Press **Only save the list**.

> Every time you teach a corner of the carton again, save the `Box` list again. The program uses the list, not the three corner points.

The arrow button **Go** sends the robot straight to a point. It does not avoid the carton walls, so for a point in the carton, jog above that place first and then go down. Try every point at a low speed. When all of them are right, open **Program** and tick **Checked on Delta X S** under the toolbar; your robot's own name stands there. Teaching a point or saving the list again takes the tick away, because the program then goes somewhere else.

## First run

**Dry run** cannot check this cell: it takes no pictures with a real camera and the PLC does not answer. Run the machine slowly instead, in two rounds.

Before you start:

- The station is empty, belt 2 stands still, `Advance` is off.
- **Settings** → **Safety**: turn on **Speed limit** with a low value. It must still be clearly faster than belt 1, or the robot cannot keep up with the pouches.
- Belt 1 runs slowly. After changing its speed, measure it again in Vision.

Round 1, air closed:

1. Press **Run project**. The robot homes, then belt 2 brings a carton into the station.
2. See that the robot comes down on the middle of a pouch on belt 1. If it always arrives behind the pouch, add (offset in mm ÷ belt speed in mm/s × 1000) ms to **Picture delay**. If it arrives ahead, take some off.
3. See that the cup crosses the rim and goes down into every place without touching anything.
4. Press **STOP** to end.

Round 2, air open:

1. Take the carton out of the station, press **Home**, then **Run project**.
2. Fill one carton. Check the direction of the pouches, the height of each layer and the carton change.
3. If upper layers are squeezed or dropped, correct `PartThickness` in **Variables**. If a pouch brushes the rim, raise `CartonDepth`.
4. Raise the belt speed and the speed limit little by little. Change one thing at a time, then fill a whole carton.

## Daily use, stopping and restarting

Every day, press **Operator** → **Open the operator screen**, choose **Pack into cartons**, then **Home** and **Run**. The screen shows the pouches packed, the full cartons and the pouches in the current carton. The robot speed can be set from 50 to 500 mm/s.

At the start the station must be empty and belt 2 must stand still. The program always calls for a new carton first.

After stopping in the middle:

1. Wait until everything stands still. Belt 2 may still be bringing a carton.
2. If the cup is still inside the carton, take the carton out first. Homing does not know about the carton walls.
3. Take off a pouch that still hangs on the cup.
4. Take the unfinished carton out of the station. The program does not remember how many pouches it holds.
5. Open the PLC in **Control**. If `Advance` is still on, turn it off.
6. Press **Home**, then run again.

If the connection is lost, the fault bar appears at the top. Check the machine, reconnect the device, press **Reset fault**, then follow the six steps above.

> The software does not know whether a pouch really holds on the cup. If the count must be certain, weigh the cartons or check them with a camera at the end of the line.

## When something goes wrong

| Message | Check |
|---|---|
| **Start with belt 2 stopped and the station clear.** | Take the carton out of the station. `Box` must be off, `Stopped` must be on |
| **Check the advance output.** | `Advance` is still on. Turn it off, and see whether the PLC writes to this address itself |
| **The previous carton did not clear the sensor.** | Belt 2 does not run, or the gap between two cartons is too short |
| **No motion feedback from belt 2.** | `Stopped` must go to 0 as soon as the belt runs and stay there for at least 200 ms |
| **No new carton at the sensor within the timeout.** | No cartons left, or the timeout is shorter than a carton change |
| **Belt 2 did not confirm a stop.** | The belt still moves, or the PLC does not set `Stopped` to 1 |
| **Carton missing or belt 2 no longer stopped.** | `Box` or `Stopped` flickered during packing. Debounce it and check where the sensor is |
| **The robot cannot rise clear of the carton rim.** | Lower belt 2, use a shallower carton, or check `BoxFirst` and `CartonDepth` |
| **Check the W axis and its reported position.** | Axis W is not enabled, or its limits are too narrow |
| **No edge direction.** | Teach the rectangular pouch again and choose **Half turn** |
| **Rebuild the Box list with the configured number of pockets.** | Save **Tray / pallet…** again with the right rows and columns |
| **Check the robot, I/O and drive connections.** | The robot and the PLC must both be connected, and both be real devices |
| **No part to pick for a while.** | Only a reminder. Check belt 1, the camera and the corners `BeltFrom` and `BeltTo` |

When the robot runs but picks badly:

| What you see | Try |
|---|---|
| Always off to the same side along the belt | Measure the belt speed again, then adjust **Picture delay** |
| Further off the further it picks from the camera | The belt speed is wrong, or the belt runs unevenly. Fit an encoder |
| Pouches lie askew in the carton | Check which way W turns and the angle `PouchAngle` |
| Many pouches missed | Slow the belt down, space the pouches out, or widen the pick area within reach |
| Pouches fall on the way | Check the cup and the vacuum, then lower the robot speed |
