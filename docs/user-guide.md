# Delta X Software Pro — User guide

This guide is for people who run Delta X robots, conveyors and sliders with Delta X Software
Pro. It covers connecting, moving the robot by hand, teaching points, writing and running
programs, and what to do when something stops.

> **Before anything else:** a robot moves fast and hard enough to hurt. Keep the robot's own
> emergency stop or power switch within reach whenever it is powered. The app's STOP button
> stops sending commands, but some older firmware finishes the move it is on.

---

## 1. First start

1. Install the app for your system and open it.
2. The **start screen** lists what is plugged into this computer and what each device is
   (Delta X robot, conveyor, encoder…).
3. On the right is your **project**. A project is a folder that holds your devices,
   programs, variables and window layout. Everything saves itself as you work: there is no
   Save button. The first project is called *Default*.

**No robot at hand?** Under *Try the simulator*, pick a model and press **Start**. A
simulated device behaves like the real one and nothing real moves. It is the best place to
learn the app and to try programs.

**Coming from Delta X Software 2?** Press **Import from Delta X Software** at the top of the
start screen. The app finds the old settings on this computer, lists the old projects, and
copies the one you choose into a new project: devices, variables and saved programs. It
never changes the old app's files. Whatever it cannot bring over is listed with the reason
(for example "no saved port: add it again in Devices").

---

## 2. Connecting a device

| How it is connected | What to do |
|---|---|
| USB cable | Press **Connect** on its card on the start screen. |
| USB, not recognised | Press **Choose device type…** on the card and pick the model. A Slider X always needs this: it cannot be detected. |
| Ethernet or Wi-Fi | Under *Connect over the network*, type the robot's address and press **Connect**. |
| Later, from the workbench | **+ Add device** at the bottom of the device list. |

### The safety checklist

The first time you connect a real device (not a simulator), the app shows a short checklist:
a clear work area, the emergency stop within reach, what STOP does, and homing first. It also
offers the **speed limit** (see below), unticked: tick it if you want it while you learn.
Press **I checked, connect** to go on.
The checklist appears once.

### The speed limit

The speed limit is **off** unless you turn it on. Without it, every move runs at the speed it
asks for (`F` in a program, the jog speed, the motion settings), as in Delta X Software 2.

While the speed limit is on, **no robot move goes faster than the limit** (50 mm/s unless you
change it), whether you jog, a program runs or an AI assistant moves the robot. Faster
speeds in a program are lowered automatically; the program itself is not changed, and the
program's output says so the first time it happens in a run.

- The control panel shows a chip such as **≤ 50 mm/s** while it is on. Click it to change it.
- Turn it on or off, or change the speed, in **Settings → Safety → Speed limit**.

---

## 3. The workbench

After connecting, the app opens the **workbench**:

| Area | What it is for |
|---|---|
| Device list (left) | Every device of the project, connected or not. Click one to control it. |
| **Control** | Move the selected device by hand. |
| **Program** | Write and run programs. |
| **Workspace** (right) | Where the robot's tool is, seen from above and from the side. |

More panels are one click away under **+ Add panel**: **Variables** (every project variable,
live) and **Console** (the raw command traffic, for troubleshooting; you can also type a
command there). Drag a panel's tab to rearrange the layout. **Reset panel layout** in the
command palette (`Ctrl+K`, or `⌘K` on a Mac) brings the default back.

---

## 4. Moving the robot by hand

### Home first

A robot does not know where it is until it is homed. Press **Home** before the first move,
after a STOP, and whenever the app asks for it. Until then the move controls stay disabled
and say why.

### Jogging

- Pick a **step** (0.1 to 50 mm) and a **speed**, then press an arrow on the jog pad. A short
  press moves one step; holding the button keeps moving until you let go.
- With the control panel selected you can use the keyboard: **← →** move X, **↑ ↓** move Y,
  **Page Up / Page Down** move Z. The keys do nothing while you are typing in a field.
- Extra axes (W, U…) have their own buttons on models that have them.

### Tool

Switch the vacuum, gripper or other tool on and off in the **Tool** box. Models with several
tools let you choose which one is fitted.

### More controls

Folded sections under the jog pad hold the less frequent controls:

- **Go to a position**: type the coordinates you want (leave an axis empty to keep it where it
  is) and press **Go**.
- **Motion settings**: speed, acceleration and the other values the robot uses for moves.
- **Inputs and outputs**: read inputs, switch outputs.
- **Motors**: switch the motors off to move the arms by hand, and on again.

If a move would leave the area the robot can reach, the app refuses it before anything is
sent and tells you which limit it would cross.

---

## 5. Teaching points

A **taught point** is a robot position saved under a name, such as `P1` or `Pick.Above`.

1. Jog the robot to the position.
2. In **Taught points** (control panel), type a name or keep the suggested one, and press
   **Save current position**.
3. The point appears in the list, in the Variables panel, and as a diamond in the Workspace
   view.

Each point in the list has four buttons:

| Button | What it does |
|---|---|
| → | Moves the robot to the point. |
| Add to program | Adds the line `G01 X[#P1.X] Y[#P1.Y] Z[#P1.Z]` below the cursor in the open program. |
| ↻ | Replaces the point with the current position (re-teaching). |
| 🗑 | Deletes the point (press twice to confirm). |

Because programs refer to points by name, re-teaching a point moves every line that uses
it; you do not need to edit the program. Points are saved with the project.

---

## 6. Programs

### Writing

- Press **New program**, or start from an example (*Counting loop*, *Pick and place*, *Smooth path*).
- The editor checks the program as you type. Problems are underlined and listed under the
  editor. Hover a command to see what it does; suggestions appear as you type.
- A program can move the robot with G-code (`G01 X100 Y0 Z-350 F100`) and use variables,
  conditions, loops and functions. A short example using taught points:

```gcode
; Pick from P1 and place at P2, five times
G28
FOR #i = 1 TO 5
    G01 X[#P1.X] Y[#P1.Y] Z[#P1.Z + 20]
    G01 Z[#P1.Z]
    M03            ; vacuum on
    G04 P150       ; wait 150 ms
    G01 Z[#P1.Z + 20]
    G01 X[#P2.X] Y[#P2.Y] Z[#P2.Z + 20]
    G01 Z[#P2.Z]
    M05            ; vacuum off
    G01 Z[#P2.Z + 20]
ENDFOR
```

- `logMessage("text")` writes to the program's output; `assert(condition, "message")` stops
  the program with your message when a condition is false; `waitUntil(condition, timeout)`
  waits for a variable (for example one an operator sets in the Variables panel).
- Lines that start with a device name send that line to another device, for example
  `conveyor0 M311 50`. Such a line also makes that device the default for the lines after
  it; write `SELECT robot0` to switch back.

### Running

- Choose the device at the top of the editor and press **Run** (`F5`). **Stop** (`Shift+F5`)
  stops this program; the big **STOP** stops everything.
- The line that runs is highlighted. Output and errors appear under the editor; click an
  error to jump to its line.
- Right-click a line number to **Run from line n**.
- While a program runs, manual control of its devices is blocked, so a jog cannot collide
  with the program.
- Several programs can run at the same time, one per robot. Programs can coordinate through
  project variables.

### Moving smoothly through many points

A Delta X robot plans each move on its own: it speeds up from the **start/end speed**
(`M205 S`) to the move's speed `F`, then slows back down to the start/end speed at the end of
the move, before the next one starts. A path made of many short moves (a curve from a
drawing or a camera) therefore slows down at every point, and the robot jerks.

To pass through many short points without jerking:

1. **Set the start/end speed to the speed of the path** (`M205 S` equal to `F`). A move whose
   start/end speed is at least its `F` runs at constant speed from start to end, so the
   moves join without slowing down. Measured on the simulated Delta X 2, steps of 1 mm, and
   even 0.5 mm, at 100 mm/s keep up: the app sends the next line within a millisecond.
2. **Start and stop softly by changing only `F`.** With the start/end speed that high, the
   robot jumps straight to `F` when it starts from standstill. Give the first steps a low
   `F` that rises a little on each step, and lower it again over the last steps (the example
   below does this in one line with `#min`).
3. **Nothing but moves inside the loop.** An `M` command (`M204`, `M205`, a tool), `G04`, a
   `Position` query or `waitUntil` between two moves makes the robot stop completely there.
   Set `M204`/`M205` before the loop and put them back after it.
4. **Sharp corners:** at full speed a sharp corner shakes the robot. Split the path there and
   take the corner with the usual low start/end speed.
5. **Plain arcs:** `G02` / `G03` (arcs) and `G05` (a smooth curve) are cut by the robot itself
   and need none of this.

After Home the app sets gentle values (low acceleration and start/end speed); a program
that needs others sets them itself. The **Smooth path** example (offered with the other
examples) runs a wave made of 1 mm steps twice, first with the usual values and then this
way, so you can see and hear the difference. Try it on a simulator first, then on the robot
with nothing under the tool.

### Working on a moving conveyor (glue, drawing, inspection)

To glue, draw or inspect a part **while the conveyor carries it**, write the shape as if the
part stood still and tell the robot how fast the belt moves:

```
G01 X-15 Y-60 Z-344 F100        ; above the part's first corner, as it arrives
SYNC (0, 20, 0)                 ; the belt moves +20 mm/s along Y (robot coordinates)
G01 Z-387 F40                   ; down onto the part
M03 D4                          ; glue on
G01 X15
G01 Y-45
G01 X-15
G01 Y-60
M05                             ; glue off
G01 Z-344                       ; lift, still above the part
SYNC OFF                        ; back to normal moves
```

- **After `SYNC (vx, vy, vz)`** the coordinates of every move are on the part, as it
  lay at the moment the SYNC line was accepted. The app adds the belt's travel to each move
  before it goes to the robot.
- **`F` is the speed along the part.** The robot itself moves faster or slower, depending on
  the belt; the app checks that speed against the robot's maximum and the speed limit and
  refuses the line if it is too fast.
- **Arcs** (`G02`/`G03`) are cut into pieces of about 1 mm on the part. `G04` waits *on the
  part*: the robot keeps following it.
- **The first move after SYNC** starts softly and catches up with the part.
- **Reach:** a move whose end point will have left the robot's reach by the time the robot
  gets there is refused, and the program stops there.
- **Jog, Go to and `G91`** are refused while the robot follows the belt. **Home and STOP end
  the following.** `SYNC OFF` ends it too, slowing down first if the robot is still
  moving. When the program ends, the app sends `SYNC OFF` itself.
- The control panel shows **"Following 20 mm/s"** while the robot follows a belt.
- `SYNC` goes to the robot the program's moves go to (the device chosen next to **Run**).
  With several robots, name one: `SYNC robot1 (0, 20, 0)` … `SYNC robot1 OFF`.
- **Measure the belt velocity in robot coordinates**: run the belt at a known speed and see
  which way a part moves under the robot. A wrong direction makes the robot draw a stretched
  shape beside the part.
- The older form `G01 X… Y… SYNC` (a `SYNC` word at the end of a move) still works: it
  follows the belt for that line only, with the velocity of the last `SYNC (vx, vy, vz)`.

Known limits, so far measured only on the simulators (shape error below 0.06 mm at 40 mm/s
on a Delta X 2 and a Delta X 3):

- An `M` line (glue on/off) makes the robot stop for a moment where it is; the part moves on
  a little meanwhile. Put the glue on and off at the corners of the shape.
- A Delta X 3 pauses very briefly between moves (it answers when a move is over), which shows
  as tiny stops along the path.
- Corners are taken without slowing down.
- How long a real USB link takes has not been measured on the robot yet: **try it on the
  simulator first, then on the real robot with the glue off and nothing on the belt.**

The **Glue on a moving belt** example (offered with the other examples) does exactly this.

**Try every new program on a simulator first**, then on the real robot at a low speed (a low `F`,
or the speed limit on) and with nothing under the tool.

---

## 7. STOP and faults

### STOP

The red **STOP** button at the top (or the `Esc` key, anywhere in the app) stops every program
and sends a stop to every device. After a STOP a robot answers questions but does not move
until you press **Home** again.

STOP is a software stop. **It is not an emergency stop**: it depends on the computer, the
cable and the firmware. Your cell needs its own emergency stop.

### Faults

When something goes wrong that the app cannot safely continue from (a device stops
answering, a cable is unplugged during a move), it **stops everything** and shows a red
*Fault* banner with what happened.

1. Read the banner: which device, which program, what happened.
2. If a device is *held*, check its cable and power, then press **Reconnect**.
3. Check the cell is safe, then press **Reset fault** and confirm.

Programs never restart by themselves after a fault, and a robot may need homing again.
An AI assistant can never reset a fault: only the person at the machine can.

---

## 8. Workspace view

The **Workspace** panel draws the area where the app lets the tool go:

- **From above (X–Y)**: the reach circle with rings every 50 mm.
- **From the side (X–Z)**: the reachable height band.

The dot is the tool. It is blue when the position is known, amber when it has not been
confirmed since the last home, and red if it is outside the area. Diamonds are taught
points; hover one to see its coordinates. Near the top edge of the band the arms may reach a
little less than the drawing shows.

---

## 9. Projects

- **Project menu** (top left): new project, open, recent projects, rename, show the folder,
  import from Delta X Software.
- A project folder can be copied to another computer or kept in version control: it is plain
  text.
- Variables marked *saved with the project* (the pin in the Variables panel) keep their value
  between runs; the others are cleared when the app restarts.

---

## 10. Settings

Open **Settings** with the gear at the top right.

| Section | What you can change |
|---|---|
| General | Language (English, Tiếng Việt), light or dark theme, jog steps. |
| Safety | Home before moving, cautious motion after homing, **speed limit**, time limits, automatic port checking. |
| AI control | The built-in server for AI assistants (see below). |
| About | Version and updates. |

**Updates**: release builds look for a newer version shortly after starting. A new version is
announced, never installed on its own, and installing is refused while a device is connected
or a program runs, because the app restarts.

---

## 11. AI control

The app can let an AI assistant (such as Claude) look at your devices, programs and logs,
and, if you allow it, act.

1. **Settings → AI control**: turn the server on. The page shows the line to give your AI
   assistant.
2. Out of the box the assistant can only **look**. To let it run programs and move devices,
   turn on **Allow AI control**. Turn it off again whenever you leave the machine.
3. Every call the assistant makes is listed in the app as it happens.

Whatever you allow, the assistant can always press STOP, can never reset a fault, and can
never change its own access. The speed limit applies to it too.

---

## 12. Troubleshooting

| What you see | What to try |
|---|---|
| The device is not on the start screen | Check the cable and power, then **Scan again**. On Windows, install the USB-serial driver of the robot's board. |
| "Port busy" | Another program has the port open (the old Delta X Software, a serial monitor). Close it. |
| A USB device shows "Not recognised" | Press **Choose device type…** and pick the model. |
| Moves are disabled | Hover the disabled button: it says why (not homed, stopped, a program is running, a fault). |
| "Outside the workspace" | The target is beyond what the robot can reach at that height. Move closer to the centre or to a different height. |
| The robot moves slower than the program says | The speed limit is on (chip **≤ … mm/s** in the control panel). |
| STOP did not stop the move at once | Some older firmware finishes the current move after a software stop. Use the robot's emergency stop when it matters. |
| A program fails with a message from `assert` | That is the program's own check: read the message and fix the value it names. |

For anything else, open **+ Add panel → Console** and look at the last lines: they show every
command sent and every answer received.
