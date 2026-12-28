# Delta X Software Pro — User guide

This guide is for people who run Delta X robots, conveyors and sliders with Delta X Software
Pro. It covers connecting, moving the robot by hand, teaching points, writing and running
programs, picking parts a camera sees, and what to do when something stops.

> **Before anything else:** a robot moves fast and hard enough to hurt. Keep the robot's own
> emergency stop or power switch within reach whenever it is powered. The app's STOP button
> stops sending commands, but some older firmware finishes the move it is on.

---

## 1. First start

1. Install the app for your system and open it.
2. The **start screen** shows first the **project** that is open. A project is a folder that
   holds everything of one cell: its devices, programs, variables, taught points, vision
   jobs and window layout. Everything saves itself as you work: there is no Save button.
   The first project is called *Default*; give each cell its own project with
   **New project**. It can start empty or from a **template** that sets up a whole cell
   (see [Projects](#13-projects)).
3. **Open project** takes you to the workbench of that project. **Open folder…**, **Open
   project file…** and the list of other recent projects switch to another one.
4. Below, under **Devices**, is what is plugged into this computer and what each device is
   (Delta X robot, conveyor, encoder…). **Connect** adds a device to the open project and
   opens the workbench.

The app always opens on the start screen, so you see which project you are in. A project
whose operator screen is set to open at start opens on the operator screen instead.

**New to robotics?** Choose **Start learning** for [Delta X Academy](d600-feeder/academy.md).
**Create and learn** opens 15 lessons beside the workbench. Practice on the
D600 simulator with the regular Control, Program, Vision, Variables and
Production panels. Close the guide to keep working on the same project.
Use **Variables → Tray** to change its dimensions before the next run.

**No robot at hand?** Under *Try the simulator*, pick a model and press **Start**. A
simulated device behaves like the real one and nothing real moves. It is the best place to
learn the app and to try programs. To see a whole cell work, press **New project** and
choose a template: it runs on a simulated robot a minute later.

---

## 2. Connecting a device

| How it is connected | What to do |
|---|---|
| USB cable | Press **Connect** on its card on the start screen. |
| USB, not recognised | Press **Choose device type…** on the card and pick the model. A Slider X always needs this: it cannot be detected. |
| Ethernet or Wi-Fi | Under *Connect over the network*, type the robot's address and press **Connect**. |
| Later, from the workbench | **+ Add device** at the bottom of the device list. |

### Chose the wrong model?

In the workbench, open the **⋯** menu of the device in the device list and pick **Change
model…**, then the model that is really on that port. A connected device is disconnected,
changed and connected again; nothing moves. The device keeps its id, so programs still find
it; a name that was only the old model's name follows the new model.

What was set for the old model (a tighter workspace, the safe height, the tool) is cleared:
the new model starts from its own limits. Programs written for the old model are not
changed: read them before you run them. A simulator plays one model: remove it and start a
simulator of the other model.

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

## 3. The main window

After connecting, the app opens its **main window**, the workbench:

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

**Practising on a simulated Elbot?** Try the [illustrated Vision Home Recovery tutorial](vision-home-recovery/README.md)
to compare four possible joint poses from one virtual camera image. This review works before
homing and leaves Home unchanged.

### Jogging

- Pick a **step** (0.1 to 50 mm) and a **speed**, then press an arrow on the jog pad. A short
  press moves one step; holding the button keeps moving until you let go.
- With the control panel selected you can use the keyboard: **← →** move X, **↑ ↓** move Y,
  **Page Up / Page Down** move Z. The keys do nothing while you are typing in a field.
- Extra axes (W, U…) have their own buttons on models that have them.
- **Axes** says how many axes this robot has fitted: 3 (X, Y, Z), then W, U and V in that
  order, up to every axis of the model (6 on a Delta X S). The position, the jog buttons,
  **Go to a position** and the 3D view then show only those. Each robot of the project
  keeps its own choice. It sends nothing to the robot: an axis is enabled on the robot
  itself. Until you choose, every axis of the model is shown.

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

A point belongs to the robot it was taught with: the same numbers are another place for
another robot. With several robots in the project, → is switched off on the points of the
others. For a point whose robot is not known (made by a program, a template or an older
version of the app) the first press asks, the second one moves.

---

## 6. Programs

### Writing

- Press **New program**, or start from an example (*Counting loop*, *Pick and place*, *Smooth path*).
- The book button at the top of the editor opens **GScript reference**. *Learn* has short
  lessons in order (a first program, moving safely, variables, decisions and loops, the tool
  and inputs, functions, checks, several devices, the camera), each with a program to insert
  into the open one. *Reference* lists every keyword, command and function, and the commands
  of the device you choose, each with an example; search by name or by words of its
  description.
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
  lets the robot finish its move, then ends this program; the big **STOP** stops everything
  at once.
- A program that ends before its last line, by **Stop** or by an error, also stops the belts
  and sliders it started. One that reaches its last line leaves its belt running. Outputs
  stay as they are, so a held part does not drop.
- The line that runs is highlighted. Output and errors appear under the editor; click an
  error to jump to its line.
- Right-click a line number to **Run from line n**.
- **Dry run** (the flask next to Run) tries the program as it is in the editor on a simulated
  copy of the cell: the real robots do not move. The *Dry run* tab under the editor says
  whether it ran to the end, the cycle time, how far each robot went and how often its tool
  came on, and any collision; click a line to go there. Collisions are checked only against
  what you described: the table height and keep-out boxes in the Control panel's
  **Obstacles and tool** section, and the bins of vision jobs. A real robot can take a little longer
  than the dry run's cycle time.
- While a program runs, manual control of its devices is blocked, so a jog cannot collide
  with the program.
- Several programs can run at the same time, one per robot. Programs can coordinate through
  project variables. Robots that share the parts of one belt: see *Several robots on one
  belt* in section 9.

### Checking a program before it runs

A program with the line `assert(#Checked == 1, "…")` has to be checked on the machine first.
The programs the app and its plugins write all have it. The app does not start such a program
on a real robot until someone has ticked **Checked on** (the robot's name) under the toolbar of
the Program panel; the operator screen and a PLC are told so too.

- The tick belongs to that program and to that robot, not to the project: checking the tray
  program says nothing about another one.
- It goes away when what was checked is no longer what runs: the text is changed, a point or a
  list the program uses is taught again, the robot's model, tools or frames are changed, or the
  project is opened from a `.dxproject` file.
- A simulated robot needs no tick when the line also says `OR #robot0.Simulated == 1`. A dry
  run never needs one.
- `#Checked` cannot be answered from the Variables panel or by another program. A program from
  before this version with `#Checked = 1` in its text stays as it is until its text is changed.

**Names.** Variables belong to the whole project, so two programs that both write `#Speed`
change each other. The programs the app writes give their own variables a name in front:
`#Tray_Speed`, `#Draw_DrawZ`. Do the same in yours when several programs share a project.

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
- **A tool that turns:** a `W` (or `U`) word on a move goes to the robot as written while it
  follows the belt.
- The older form `G01 X… Y… SYNC` (a `SYNC` word at the end of a move), which programs of
  Delta X Software 2 use, still works, in its own way: see *The older `G01 … SYNC` form* in
  section 9.
- **`SYNC (vx, vy, vz) AT t`** follows the part from an earlier moment `t` (seconds on the
  app's clock) instead of from the SYNC line: the coordinates are where the part lay at `t`.
  This is how a program follows a part a camera saw a moment ago (see *Parts on a running
  conveyor* in section 9). A moment more than a few hundredths of a second in the future is
  refused.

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

### A tray or pallet

A tray is a grid of places. You do not write the formula: teach three corners and the app
makes the list of every place.

1. Open **Tray / pallet…** (**Make from…** in the Program panel, or the command palette).
2. Press **Teach the corners**. The dialog shrinks to one row above the panels and Control
   opens. Jog the tool to corner 1 and press **Here** in that row, then do the same for corners
   2 and 3; press a number to teach that corner again. **Back to the tray** opens the dialog
   again. The corners are the **first place** (row 1, column 1), the **end of the first row**
   (row 1, last column) and the **start of the last row** (last row, column 1). Each position is
   saved as a taught point. **Here** works when the robot is homed and stands still. Points
   taught earlier (section 5) can be chosen from the lists in the dialog instead.
3. Type the rows and columns, and choose the order: **Row by row** or **Back and forth**. The
   picture numbers the places in the order they are visited and shows the spacing; a warning
   tells you when a place, or the lift above it, is outside the robot's reach.
4. Press one of:
   - **Only save the list**: the places become the project variable `#Tray` (or the name you
     gave), a list of points you can see in the Variables panel.
   - **Save and add to the open program**: also adds the loop below the cursor of the open
     program.
   - **Save as a new program**: also makes a new program that homes and visits every place.

The corners are saved with the list, as `TrayFirst`, `TrayRowEnd` and `TrayLastRow` for the
list `Tray`. To change a tray later, type its name in the dialog: corners, rows and columns
come back.

The loop the app writes:

```gcode
; Tray #Tray: 4 rows x 6 columns = 24 places
#Tray_Lift = 20      ; mm above a place while travelling
FOR EACH #Tray_Place IN #Tray
    G01 X[#Tray_Place_current_X] Y[#Tray_Place_current_Y] Z[#Tray_Place_current_Z + #Tray_Lift] F[#Tray_Speed]
    G01 Z[#Tray_Place_current_Z]
    ; the tool is at the place: pick or put the part here
    G01 Z[#Tray_Place_current_Z + #Tray_Lift]
ENDFOR
```

- The tray may be tilted or turned: the places follow the three corners, in X, Y and Z.
- `FOR EACH #Tray_Place IN #Tray` sets `#Tray_Place` to the number of the place, counted from
  0, and `#Tray_Place_current_X`, `_Y`, `_Z` to its position. A loop cannot have the
  name of a taught point: the program does not start and says so.
- To read one place by its number, use a counter: `#Tray.#N.X` is the X of place `#N`
  (`#Tray.0.X` is the first, `#Tray.Count` is how many there are). This is how a program
  continues a tray that is half full: keep the next number in a project variable.
- The list is a copy of the corners at the time you made it. **When the tray moves, teach
  the corners again and make the list again** under the same name; the programs stay as
  they are.
- A new program waits until you have checked it. Check the places and the lift on your
  machine, then tick **Checked on** (see *Checking a program before it runs*).

### Drawing from an SVG or DXF file

**Draw from SVG / DXF…** (**Make from…** in the Program panel, or the command palette) turns a
drawing into a program of straight moves: for a pen, a glue valve or a laser.

1. Choose the file. The app reads lines, polylines, rectangles, circles, ellipses, arcs and
   curves. **Text, pictures, reused shapes (`<use>`) and DXF blocks are left out**, and the
   dialog says how many: turn text into outlines and explode blocks in the drawing program
   first. A DXF file must be in text (ASCII) form.
2. **On the table**: the width in mm (the height follows; *Use this size* takes the size
   the file gives), where the centre goes, and a turn in degrees. The picture shows the
   drawing inside the robot's reach, seen from above.
3. **Detail**: curves are cut into straight moves that stay this close to the drawing.
   Smaller is finer and makes a longer program (the limit is 6000 points).
4. **Heights and speeds**: the height of the tool tip while it draws (jog the tool down to
   the surface and press *Use the robot's height now*), the lift between strokes, and the
   two speeds.
5. **Tool**: *Always on* for a pen, or *On for each stroke* to switch the robot's tool on at
   the start of every stroke and off at its end (a glue valve, a laser).
6. Press **Make the program**.

The program is plain GScript you can read and change. The heights and speeds are variables
at its top (`#Draw_DrawZ`, `#Draw_TravelZ`, `#Draw_DrawF`, `#Draw_TravelF`), so you change them in one place.
It lowers the start/end speed (`M205`) for the drawing so the robot does not stop at every
point, and puts the usual value back at the end (see *Moving smoothly through many points*).
Like the tray program it waits until you have ticked **Checked on**.

**On a moving belt:** tick **The part moves on a belt** and give the belt speed along X and
Y. The program then draws inside `SYNC (…)` … `SYNC OFF`, so the drawing lands on the moving
part (see *Working on a moving conveyor*). Put your own wait for the part where the comment
says so. The dialog checks the reach where the drawing is written, not along the belt: the
robot must also reach as far as the part travels while it is drawn, and the dialog tells you
that distance.

Strokes are ordered so that the moves between them are short. The time shown is an
estimate. Units: an SVG with a size in mm, cm or inches and a DXF with its units set are
read at their real size; otherwise set the width yourself.

**Try every new program on a simulator first**, then on the real robot at a low speed (a low `F`,
or the speed limit on) and with nothing under the tool.

---

## 7. STOP and faults

### STOP

The red **STOP** button at the top (or the `Esc` key, anywhere in the app) stops every program
and sends a stop to every device. After a STOP a robot answers questions but does not move
until you press **Home** again. **Stop** in the editor waits for the robot's move to end, so
that robot needs no Home. A program that starts with `G28` does what Home does, so you can run it again
straight away.

STOP is a software stop. **It is not an emergency stop**: it depends on the computer, the
cable and the firmware. Your cell needs its own emergency stop. STOP also leaves the outputs
of a PLC or I/O module as they are (section 12).

### Faults

When something goes wrong that the app cannot safely continue from (a device stops
answering, a cable is unplugged during a move), it **stops everything** and shows a red
*Fault* banner with what happened.

1. Read the banner: which device, which program, what happened.
2. If a device is *out of use*, check its cable and power, then press **Reconnect**.
3. Check the cell is safe, then press **Reset fault** and confirm.

A camera that sends no picture is not a fault: only the program that asked for the picture
stops, with the reason in its output.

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

With **Path** on (the button at the top of the panel), the view also draws:

- **the path of the program that is open in the Program panel**: moves at the working
  height as solid lines, moves above it (travel) as dashed lines. It is drawn from the
  program text, before anything runs, so you can see where a tray loop or a drawing will go
  and whether it stays inside the reach;
- **the places of the project's lists of points** (a tray made with *Tray / pallet*, a
  list filled by Vision) as small circles.

The view reads straight moves (`G00`, `G01`) with numbers, with variables the program sets
itself, with project variables, and `FOR` and `FOR EACH` loops over known values. Moves
that use values known only while the program runs (a part found by the camera, a signal),
and arcs, are not drawn; the note under the view says how many. The path is a drawing of
the text, not of what the robot did.

With **Cell** on, the view from above also draws what is around the robot, in the robot's
millimetres:

- **what each camera sees**: a dashed frame with the names of its jobs (a camera that is
  not calibrated yet cannot be drawn; the note under the view names it);
- **the belt**: a grey band with arrows for the way it runs, and its speed when it has no
  encoder;
- **the pick window**: the stretch of the belt the open program waits for parts in (its
  `waitForPart` line);
- **the parts of the last picture**, in the colour of their kind. Parts on a belt are drawn
  where the belt has carried them since the picture; a part the robot went for leaves the
  belt. Parts that lie still stay where the picture saw them and turn faint after a minute:
  the note says how old the picture is;
- **a ring** on the part a running program is going for; a dashed ring is a part the belt
  carried past the pick window before the robot could go;
- **the trays**: the outline and the name of every list of places.

With **3D** on, Elbot uses a six-axis arm model. For Delta X 2, Delta X 3 and the three
sizes of Delta X S, the panel draws the
robot itself in 3D instead of the two views: the base, the three arms, the six rods and the
platform (on a Delta X S, also the shaft that turns its fourth axis and, on the D800, the
wrist of its fifth and sixth, each drawn only when **Axes** counts it), posed where the
robot is now and following it as it moves, inside the frame of its reach, with the taught
points and a dot on the tool. Drag to turn the view, drag with the right button (or with
Shift) to move it, use the wheel to zoom, and double-click or press **Front view** to look
from the front again. While the position is unknown (before Home) the robot is drawn in a
resting pose; a position the arms cannot reach leaves the robot where it last could be.
Placing a target with the mouse and **Path** work in the two flat views only.

With **Cell** on, the 3D view also draws the table, the keep-out boxes, the belts and what
each calibrated camera sees, and **the other robots of the cell**, each posed where it is now.
The app knows where another robot stands from a camera both robots are calibrated with
(Vision, step Calibration, one calibration per robot): a robot with no camera in common
with this one is not drawn. When both robots have a table height, the difference says how
much higher one stands. A belt whose job has no camera (cartons whose places a sensor's
program puts on the list) is drawn where its places lie across it, once the list holds a
place. The belts run on past every robot's reach.

The machines are drawn as well, so that the cell looks as it stands and runs:

- **every robot on its stand**, four posts and a ring of beams around its widest part. When
  two robots stand so near that their stands would be one in the other, both turn red and a
  note under the view says how far apart they are and how far apart they need to be: check
  where the robot stands, or its calibration with the camera;
- **a conveyor under every belt**: its frame, belt, rollers and legs, with the name of its
  conveyor or encoder. The strips across the belt run as fast as the belt does;
- **what rides the belts**: every part the tracking holds (in the colour of its kind) and
  every carton of a list without a camera, carried on with the belt. A tool that grips over
  a part holds it until it lets go; a part let go over a carton stays in it. The view asks the
  app what the tracking holds ten times a second, so programs must run (`captureAndDetect`,
  `addObject`) for anything to ride;
- **a camera's body** over its picture, **the sensor** where the places of a list without a
  camera come in (its beam lights when one does) and **a cabinet** for each PLC or I/O module.

Each robot carries the tool chosen for it (Control panel → Tool): a suction cup, a gripper, a
pen, a laser head or a plain flange, under the wrist when axes 5 and 6 are fitted (Control
panel → Axes). The point the robot reports is drawn as the tool's tip, since a program's Z is
taught with the tool touching the part: the robot, its wrist and its tool stand that much
higher above the belts. Choose 3 axes for a Delta X S that has no wrist, or the view draws one.
The tool is drawn as long as a usual one of its kind until you give its length (Control
panel → Obstacles and tool → **Tool length**, from the flange to the tip). When the tool comes
on, the part it holds is the one the program claimed for that robot (`claimObject` with the
robot's id or name as the owner); a program that claims nothing takes the part nearest the
tool.

Every view takes the cell's shape from one place in the app: where the other robots stand,
what each camera sees and where each belt runs are worked out once, the way the programs use
them, so the drawing and a run cannot disagree. A belt is drawn as wide as the area its job
looks in (or the places on its list, with a margin) until you give its width (Vision, step 4 →
**Belt width**); two belts side by side keep their rails apart, and one whose width you gave
keeps it while the other gives way.

When the belt in the picture does not lie where the real one does, put it right in one of two
ways. In Vision, step 4, give **Belt offset to the left** (to the left of the way the belt runs;
negative is to the right), **Belt start** and **Belt end** (from the robot, along the way the belt
runs; empty is automatic). Or, in the 3D view with **Cell** on, press **Move points, boxes and
belts**: drag the belt sideways, or drag the arrow over one of its ends (Shift: 10 mm steps); the
same numbers are saved when you let go. This changes the drawing only, also while a program
runs: which way and how fast the belt runs, what the camera sees and where the robot picks stay
as they are.

A camera that looks at a slant is drawn where its calibration says it hangs and turned the way
it looks; the post that holds it is a guess. From a picture taken straight from above the height
cannot be told. The app does not know that height, how high the hall's floor is or where a
cabinet stands: they are drawn as a usual cell has them. Give each robot its table height (Control
panel) so that the belts lie where the parts are picked.

Both views shrink to hold a camera or a tray that lies outside the reach (up to three times
the reach). The drawing only shows what the app already knows: it sends nothing to a device.

Use it to check a cell before it runs and to see why a pick missed. The ring should sit on
the part when the tool comes down. If the part is drawn off the real part, look at the
camera calibration; if it is right in the picture but drifts along the belt, look at the
belt speed or the encoder; if the tool goes beside a tray place, re-teach the point.

---

## 9. Vision: picking what a camera sees

The **Vision** panel (under **+ Add panel**) lets a camera find parts lying still on the
table and gives their positions, in robot coordinates, to a program. The first version finds
parts by **colour or brightness** and by **size**; it is meant for parts that do not touch
each other, on a plain background, under steady light.

A **job** holds everything for one task. You set it up in five steps, left to right; each
step shows a tick when it is done.

**To try it without a camera**, use the **practice scenes**. The panel shows them while the
project has no job; later, press **+** beside the job's name. Each is a ready-made job,
taught and calibrated. **Table** gives a job named *Practice*: a drawn table with discs, bars
and blocks. **Moving belt** gives a job named *Belt practice* instead: the same parts
riding across the picture on a conveyor at 30 mm/s. Change that under **Belt speed** in step
Image; the job is not told, so you can practise measuring it in step Output.

**While a program runs** you can still tune how parts are found and checked: colours,
tolerances, the area searched, limits. The next picture uses it, and the Output tab of the
program says so. The camera, the belt, names, outlines, kinds, pick points and the calibration
stay as they are until the program has stopped. When someone else changed the same job from
another window, your older copy is not saved over it: the panel says so and shows the newest.

### 1. Image

Choose the camera (a USB or built-in camera, an industrial camera, the practice camera, or a
picture file). The first time, the system asks whether the app may use the camera: allow it.
Check the picture:

- **Sharpness**: turn the lens until edges are crisp.
- **Burnt-out**: if parts of the picture are pure white, lower the light or the exposure.
- **Where to look**: press **Draw the area** and drag a box to leave out everything that is
  not the table.

**Industrial cameras** (GigE Vision on a network cable, USB3 Vision on a USB 3 cable — for
example Hikrobot or Basler) need no software from their maker. The refresh button beside the
camera list looks for them on every network card and USB port; they are listed as *Industrial*
with their model and serial number.

- A GigE camera must have an address in the same network as the computer's card it is
  plugged into. One that does not is listed as *not on this network*; press **Give it an
  address** and the app gives it a free address in that network until the camera is switched
  off. To keep an address for good, set it with the maker's tool. The app picks the address
  from the top of the network (…254, …253) and skips addresses where a camera answers, but it
  cannot see other devices: if your network uses those addresses, set the camera's address
  yourself.
- **Exposure** (µs) and **Gain** (in the camera's unit, dB on most cameras) are set on the
  camera each time the app opens it. Left empty, the camera keeps its own value; a value
  given turns its automatic exposure or gain off, so the parts look the same in every
  picture. On a belt, a short exposure (1–2 ms) keeps moving parts sharp; add light rather
  than gain.
- The app sets the camera to run freely (trigger off) and keeps the newest picture: a
  picture is taken after the program asks for it. Hardware triggers are not used yet.
- On Windows, allow the app through the firewall when it asks, or no GigE camera answers.
  A USB3 Vision camera on Windows needs the WinUSB driver (the maker's driver takes the
  camera for itself).
- Pictures in Mono, Bayer (colour sensor), RGB/BGR or YUV are read; a camera set to another
  pixel format says so — choose Mono8, BayerRG8 or RGB8 in the maker's tool.

Fix the camera firmly, ideally looking straight down at the table. A camera that looks at
an angle, or has a wide lens, works too with the chessboard calibration (step 2). If the
camera moves afterwards, calibrate again. A camera fixed to the robot's arm is the
exception: see *A camera on the robot's arm* in step 2.

**More cameras.** A table wider than one picture can be watched by two or more cameras side
by side in one job: under **More cameras**, **Add a camera…** adds one (up to three besides
the first). Calibrate each camera in its own picture, with the same robot: the buttons
**Camera 1**, **Camera 2**… above the picture choose the one you look at and say which is not
calibrated yet. The number found above the picture counts that picture only. A picture of the
job is then one picture of each camera; the parts of all of them come in one list, and a
part two cameras both see (where their pictures overlap) is listed once. Use cameras of the
same kind at the same height: the parts are taught on the first camera's picture, and the
**search area** applies to that picture only (the others are looked at whole). A job on a
belt or in a bin keeps one camera: make one job for each camera. The practice scene **Camera
on the arm, two cameras** makes *Two cameras practice*: a wide practice table seen by two practice
cameras, each already calibrated.

### 2. Calibration

Calibration tells the camera where the robot is. It belongs to the **camera and the robot**
chosen in the **Robot** list: every job on the same camera shares it. When two robots pick
from one camera, calibrate the camera once with each robot (see *Marks that ride the belt*
below for a camera the robots cannot reach).

1. Home the robot. Put something pointed in the tool, or use the nozzle.
2. Jog the tool down onto a mark on the table (a cross on paper works well), at the height
   of the top of the parts.
3. Click that spot in the picture. The app fills in the robot's X and Y; press **Add point**.
   Without a robot connected you can type the numbers.
4. Do this at **four or more** spots spread over the picture, near the corners. Two points
   are the minimum and only work with a camera looking straight down.

Put the marks **at the height of the parts' tops**. A camera looking at an angle sees a
mark 10 mm lower than the parts several mm to the side of where the part really is, and the
calibration cannot tell.

The list shows the **error** of every point in mm. A point that stands out was probably
clicked or typed wrong: delete it and take it again. Tick **Check only** on one extra point
to see the real error at a spot the calculation did not use. As a guide, below 1 mm is good
for picking with a vacuum cup.

The app never moves the robot here: you move it, the app reads where it is.

**With a chessboard (tilted camera, wide lens).** Touched points alone assume a flat picture:
a wide lens bends straight lines, and between the points the error grows. Choose **Chessboard
+ 2 points** instead:

1. Print a chessboard (for example 10 × 7 squares of 20–30 mm) and glue it to something
   rigid. Measure one square with a ruler: printers often scale the page.
2. Lay it flat where the parts will be, covering as much of the picture as you can. Type the
   **square size** and press **Find the board**. The app takes the biggest chessboard it
   sees and counts its corners itself; the result says how many it found (9 × 6 for a board
   of 10 × 7 squares: it counts the **inner corners**, the points where four squares meet).
   Dots mark the corners found; the pink one is where the board starts. A board partly
   outside the picture or under glare is found as the part that shows, which is enough to
   calibrate but covers less of the picture. If the app picks something else in the
   picture, untick **Count the corners in the picture** and type the inner corners
   yourself: then only a whole board of that size is accepted.
3. The result shows the corner error, the **lens bend** it measured and how much of the
   picture the board covers. Below about a third of the picture the lens bend cannot be
   measured: use a bigger board or bring the camera closer for this step.
4. Take the board away if you like, then touch **two marks** far apart with the robot, as
   above (two board corners are fine). Add a third as a check point.

**The Delta X calibration sheet** (squares with small black-and-white codes printed in the
light ones, 4 × 4 or 8 × 8 squares) is recognised by itself: the app reads the codes, works
out the board size and its corners, and sets the inner corners for you (3 × 3 or 7 × 7). Only
the square size needs typing. The codes also let the sheet be found when part of it is cut
off or in shadow. The 4 × 4 sheet is small: it places the table well but usually covers too
little of the picture to measure the lens bend; use the 8 × 8 sheet for that.

**Marks that ride the belt (the robot cannot reach what the camera sees).** A camera beside
or above the belt upstream of the robot sees parts the robot cannot touch yet. The belt
carries the marks to the robot instead. Tick **The marks ride the belt** (shown when the job
has a belt, step 4) and:

1. Stop the belt. Lay four or more marks on it under the camera (dots on a strip of card,
   as high as the parts' tops), spread across the belt and along it.
2. Click each mark in the picture and press **Add mark**. The app notes where the belt was.
3. Run the belt until the marks are under the robot, and stop it. Jog the tool onto each mark
   and press **Touch** on its row.
4. Run the belt on by 20 mm or more (more is better), stop it, jog the tool onto one of the
   marks again, choose it under **Touch one mark again** and press **The tool is on it
   again**. This tells the app which way, in robot coordinates, the belt carries the parts,
   and how many robot mm one belt mm is.

The result then shows the belt's direction in robot coordinates. The app uses it in place of
the direction typed in step 4, so a belt that runs at a slant under the robot is followed
along its own line. The app has to know where the belt is during all this: give the job an
encoder or the conveyor that drives the belt (step 4).

**A tool laid along the belt (a belt on a switch, no encoder).** When the belt only runs and
stops on a switch and the app cannot tell where it is, calibrate with the belt standing still
and a straight tool instead: a bar with 4 marks in a row at known gaps, for example
P1–P2 50 mm, P2–P3 100 mm, P3–P4 50 mm. It needs the chessboard.

1. Choose **Chessboard + 2 points**, lay the board on the belt under the camera, find it
   (a 4 × 4 board of 20 mm squares has 3 × 3 inner corners), and take it away.
2. Under **Place the board with**, choose **Tool along the belt** and type the three gaps.
3. Stop the belt. Lay the tool along the belt's run: P1 and P2 under the camera, P3 and P4
   where the robot reaches, P1 upstream. The marks should be as high as the parts' tops.
4. Click P1 in the picture and press **Put P1 here**; the same for P2.
5. Jog the tool's tip onto P3 and press **The robot is on P3**; the same for P4.
6. Press **Lay the tool again** and repeat 3–5 with the tool near the other edge and in the
   middle of the belt. Tick **Check only** on one more placement to measure the error.

Each placement shows P3–P4 as touched and P1–P2 as the camera sees them: both should be the
gap typed (a warning says which is off). The line P3 → P4 gives the belt's direction in robot
coordinates, which the app uses in place of the one typed in step 4; there you only give the
belt's speed. A part the camera sees is then carried along that line, so a small turn in the
touches does not move the pick: it comes back to where P3 and P4 were touched.

**A camera on the robot's arm.** A camera fixed to the robot, looking down, sees a different
part of the table wherever the robot stands. Tick **The camera rides on the robot** and:

1. Home the robot and take it to where it will take its pictures from: the height (Z)
   matters, the place does not. Press **Where the robot is now**: X, Y and Z are kept.
2. Take the picture there (untick **Live** to keep it) and click every mark on it **before
   the robot moves**.
3. Then jog the tool onto each mark and add it, as above.

Afterwards a program takes the picture with the robot standing still at that same Z (within
0.5 mm), anywhere over the table: each part comes in robot coordinates, moved by as much as
the robot moved since the calibration. A picture at another height, while the robot moves,
or before it is homed gives no positions and says why. With several robots connected,
calibrate with the robot the camera rides on. The practice scene **Camera on the arm, two cameras**
makes *Arm practice*: a practice camera that follows a connected simulated robot over a
table wider than its picture, calibrated with the robot at Z −340.

**Several robots on one camera.** Choose the other robot in the **Robot** list and touch the
marks again with it. On a belt, **Use the marks of …** copies the marks clicked for the
first robot, so only the touches are new. `claimObject` then gives the parts in the
coordinates of the robot the program moves (see *Several robots on one belt*). A list made
by `detect` stays in the coordinates of the first robot calibrated: ask for the program's own
robot with `readDetection("Parts", #I, "P", "own")`.

The result also shows the **board scale**: robot mm per board mm. It should be 1.000; far from
it means the square size typed is wrong or the print was scaled. With this calibration part
sizes are compared in mm, so a part far from a tilted camera (which looks smaller) is still
recognised (step 3). The practice camera can show a chessboard to try this: tick **Show the
practice chessboard** (9 × 6, 15 mm).

### 3. Parts

Drag a box around **one** part in the picture. The app proposes how to tell it from the
background and shows how many like it are in the picture. Give it a name and press **Add
part**. Repeat for each kind of part. In the picture, found parts are outlined in their
colour; a dashed outline marks something that must not be picked:

- **Too big**: probably two parts that touch.
- **Cut off**: the part lies on the edge of the picture or of the search area.

Under **Fine-tune** you can change how much the size may differ, ask for round parts only,
and adjust the colour or brightness limits.

At the top of the step, **Find parts by** chooses how: **Look or shape** (the app finds
them, as above and below) or **External detector** (a program of yours finds them, for
example a YOLO model): see *Parts found by an external detector* below.

#### Parts found by their shape

Some parts cannot be told from the table by colour or brightness: a metal part on a metal
table, a white part on a white belt, light that changes over the day. And some parts must be
put down **facing one way**, which their colour cannot tell. For these, find the part by its
**outline**: in the proposal, set **Find by** to **Shape**. The app then teaches the edges
inside the box and draws them on the picture as dots. (When a part hardly stands out, the
app proposes its shape by itself.)

- **Leave out an area**: edges inside the box that are not the part (a label, a hole that
  is not always there, a shadow, a neighbour's edge) can be left out. Press it and drag a
  box over them; the outline is taught again without them. **Bring back the areas left
  out** undoes it.
- The part is found at **any turn**, also when it touches another part or is partly hidden
  (about a third of its outline may be missing), and whatever its colour.
- Its direction is known over a **whole turn** (−180° to 180°) when it looks different every
  way round, like an L or a bracket. A part that looks the same after half a turn (a bar)
  or a quarter turn (a square) has its direction known to ±90° or ±45°; a round part has
  none. The app finds this when it teaches the part and shows it in the proposal; under
  **Fine-tune**, **Looks the same after** changes it.
- **Outline must match at least** (Fine-tune, 70 % by default) is how much of the outline
  must land on edges in the picture. Lower it for parts often half hidden; raise it if
  something else is taken for the part.
- **Pick point**: the point given to the robot (`X`, `Y`) is the middle of the tightest box
  around the outline, which for an L or a ring is not on the part at all. Press **Set on
  the picture** and click where the robot should take the part: on the sample while the
  proposal is open, or later (under **Fine-tune**) on any part of that kind the picture
  shows. The point turns with every part found, and a cross marks it; the box is still drawn
  around the part. **Back to the middle** undoes it. A round part is always taken at its
  middle. For a part that looks the same after half a turn, the robot takes it at the
  point or at the one half a turn round, whichever its direction gives: the same place on
  the part. The cell map still draws the part's box around that point.

The camera list has **Practice shapes**: grey brackets and tabs, the colour of the table,
some touching, to try this without a camera.

**Calibrate before teaching parts.** On a calibrated camera a part's size is measured and
compared in **mm**, so a part far from a tilted camera, which looks smaller, is still found.
A part taught before calibration is measured in mm, where it was taught, as soon as the
camera is calibrated. Until then the step warns that sizes are compared in pixels. A part
taught with an older version of the app shows *size still in pixels*: press **Teach again**
and drag a box around one of them. Its Type number, name, colour and shape stay; the size and
tolerance are new.

#### Checking parts

A part can be **checked** as well as found: measured, looked over, and then passed or
failed. Open **Checks** under the part in the Parts step.

For a part found by its **shape**, checks are drawn on its good sample: choose a tool, then
drag on the sample. Each check moves and turns with every part found.

- **Distance**: drag a line across the part. The length is from the first edge to the last
  edge along that line, for example a part's length or the width of a slot. Draw the line a
  little beyond the edges.
- **Hole**: drag a box around a round hole or boss. Its diameter is measured; **Moved at
  most** also fails a part whose hole is not where it is on the sample.
- **Present**: drag a box around something that must be there (a mark, a clip, a label). It
  gives how much the area looks like the sample, 0–100 %; 70 % at least by default.
- **Spots here** and **Spots anywhere**: the area, or the whole part, compared with the
  sample. Scratches, dents and dirt show as spots; the value is the largest spot, in mm²
  (1 mm² at most by default). **Difference** sets how much a pixel must differ to count;
  edges are allowed a little more, so a part that is a fraction of a pixel off is not a
  spot.
- **Defects (learned)**: the whole part compared with what several good parts look like,
  learned from the good parts themselves. Press **Learn a good part** and click a good part
  on the picture, or **Learn every part shown** while only good parts are under the camera;
  learn a few, under the lights the line will see (morning, evening, the lamp moved). At
  each point the check knows the good parts' brightness and how much it varies; on a part
  being checked the light is matched first (brighter, dimmer, brighter on one side), then a
  point further from the good parts than **Spreads allowed** times their variation (5 by
  default) is part of a defect. The value is the largest defect in mm², as for spots. No bad
  part is needed. Until two good parts are learned the check fails with *not learned yet*;
  **Forget** starts again (do so after teaching the part again).

For a part found by **colour or brightness**, **Width** and **Length** check its size. They
are measured on its blob, which is less exact (about ±0.5 mm on the practice camera):
leave room in the limits.

Each check has a **smallest** and a **largest** value that passes (leave one empty for no
limit) and can be switched off. **On the picture** shows what the last picture measured,
and why it failed: too small, too large, nothing to measure, moved, or not learned yet. Lengths are in mm on
a calibrated camera, in pixels otherwise. On the picture each part says **Pass** or
**Fail**, with its checks drawn on it; a failed part is still listed, with its position, so
a program can push it aside.

A bad part looks less like the good one than a good part does: if a bad part is no longer
found at all, lower **Outline must match at least** under Fine-tune (60 % suits most
checked parts). Teaching the part again by its shape removes the checks drawn on its old
sample, as they would no longer be in the same place.

In a program, after `readDetection`:

```
IF #VisionItems.P.Pass == 1          ; every check passed
    ; … pick it and place it with the good parts …
ELSE
    #Why = #VisionItems.P.Failed      ; the names of the checks that failed, e.g. "Hole, Surface"
    ; … push it into the reject bin, count it, tell the PLC …
ENDIF
#Length = #VisionItems.P.Checks.Length   ; the value one check measured
logPart("P")                             ; write the part in the production journal
```

`Checked` is 1 when the part has checks. A check's name becomes its variable name: letters
and digits are kept, anything else becomes `_`.

`detect` lists the failed parts too, so the program looks at `Pass`: the programs the app
writes leave a failed part where it is. `claimObject` and `objectsInArea` never give a failed
part unless they are asked: a robot that takes the rejects off a belt asks with the last word
`"failed"`: `claimObject("Belt", #R, "rejects", -100, 100, -80, 80, -1, 30000, "failed")`.
On a belt one failed picture is enough to fail a part; three good ones in a row clear it.

The camera list has **Practice checks**: nine metal plates, four good and five each with one
fault (no hole, a small hole, short, scratched, no mark). The practice scene **Check parts** sets up a
job that checks them: length, hole, mark and surface. On that camera the length was
measured to within 0.03 mm and the hole to within 0.01 mm. Checks have not yet been tried on
a real camera: lighting, focus and a sharp picture matter far more there.

#### Kinds of look-alike parts

Some parts are found alike, the same size and colour, but are of different kinds: discs
with a ring, a dot or a slot pressed into them, caps with different marks. **Kinds**, under
a part in the Parts step, sorts them by their details. You name the kinds and show a few of
each; the app learns from them, with nothing to install:

1. Type a kind's name under **Kinds** and **Add** it, for every kind.
2. Click **Click examples** beside a kind, then click the middle of each part of that kind
   on the picture. Each click adds an example (the part must be found whole there). Click
   the button again when done. Two examples of each kind is the least; five or more from
   different pictures, turned different ways, is better.
3. Click **Train**. The app says how many examples it learned from and the share of them it
   would put in another kind, each left out in turn: near 0 % is good; above 10 %, add
   examples of the kinds it mixes up, or improve the light.

Each part found then has its kind, written under it on the picture. A part that looks like
none of the kinds taught, or that the app is not sure about, is *unclear* (not sure which
kind) and is not given to the program. Adding, renaming or removing examples asks for
training again: until then parts are given no kind.

In a program, after `readDetection`, `#VisionItems.P.Kind` is the kind's name and
`#VisionItems.P.KindScore` how many of the nearest examples agreed (0.66 to 1):

```
IF #VisionItems.P.Kind == "Ring"
    ; … place it with the rings …
ENDIF
```

The camera list has **Practice look-alikes**: twelve brass discs, alike but for the marks
pressed into them (blank, dimple, ring, dot, slot). The practice scene **Look-alike parts**
sets up a job with the five kinds already taught; **Lay out other parts** under Kinds lays
the discs out anew, to see how it does on pictures it has never seen. Kinds have not yet
been tried on a real camera.

#### Reading codes

A job can read printed codes, with their text: **QR codes**, **Data Matrix**, and the
barcodes **Code 128**, **EAN-13**, **UPC-A** and **Code 39**. In the Parts step press
**Read codes**: it adds a part that reads codes, with no box to draw and nothing to teach.
Codes are read turned any way, anywhere in the search area.

Under **Fine-tune**, tick only the kinds your labels use: fewer kinds, fewer surprises. Two
code parts can split the kinds, for example one for square codes and one for barcodes; a
code goes to the first part that reads its kind. A code part has no checks. Under the part
the step lists what the last picture read.

On the picture each code is outlined, with a thicker line along its top (the way it reads)
and its text. Its position is the code's centre and `A` is the way it reads, over a whole
turn for a square code; a barcode reads the same from either end. In a program, after
`readDetection`:

```
#Label = #VisionItems.P.Text            ; what the code says
IF #VisionItems.P.Code == "QR"          ; QR, DataMatrix, Code128, EAN13, UPCA or Code39
    ; … put it with the boxes …
ENDIF
```

The camera list has **Practice codes**: nine labels, QR codes, Data Matrix and barcodes,
turned every way, some small, one with a blot and one scratched. The practice scene **Read codes** sets
up a job that reads them all. The app reads QR codes of every version, up to 177 × 177
modules, and Data Matrix square (up to 44 × 44) and rectangular (8 × 18 to 16 × 48). On the
practice camera the smallest square module read was 2.4 pixels and the narrowest bar 1.6
pixels; in the tests a version 40 QR code read at 2.2 pixels a module. Smaller was not tried.
Dates and lot numbers printed in letters are read by a text part (next section).
`logPart("P")` after `readDetection` writes the code's text in the production
journal, where it can be searched later (see *Every part written down*). Codes have not yet been
read on a real camera: a sharp picture, even light and no glare on the label matter most.

#### Reading printed text

A job can read lines of printed characters, such as a lot number or a date printed by an
inkjet coder or a thermal printer. The app learns the characters from your own labels:

1. In the Parts step press **Read text**, then drag a box around **one line** on the picture,
   with a little room around it and nothing else in it.
2. Type what the line says, exactly, and press **Teach**. The app cuts the line into its
   characters and keeps a picture of each. A wrong box or text is refused with what to do;
   the box stays so you can correct the text.
3. The proposal shows the **format** the line suggests and how many lines of that format it
   reads on the picture. Name the part and add it.
4. Characters it has not seen yet are taught the same way: under **Fine-tune**, **Teach more
   characters**, and box a line that shows them. Up to three samples of each character are
   kept, so teaching a few labels makes reading steadier.

The **format** says what each place of a line must be: `9` a digit, `A` a letter, `*` any
character, `\x` the character x itself (`\A` is the letter A), anything else itself. Spaces
only show where the gaps are. `LOT 9999-A` reads `LOT 4471-B` but not `LOT 44Z1-B`; a line
that does not fit is not read at all. So a part for lot numbers and a part for dates can share
a label: each reads only its own lines. A character the format names must have been taught.
**How alike each character must be** (75 % at first) is the bar every character of a line
must pass; a smudged or scratched character lowers it and the line is left out.

On the picture each line read is outlined, with a thicker line along its top (the way it
reads); lines are read turned any way, upside down too. The position is the middle of the
line and `A` the way it reads. Under the part the step lists what the last picture read, with
the score. In a program, after `readDetection`, `#VisionItems.P.Text` is the line read.
A line that cannot be read is missing from the list: count the lines to find a missing or
damaged print. `logPart("P")` writes the text in the production journal.

The camera list has **Practice text**: six labels with a lot line and a date line printed in
dots, three straight and three turned (one upside down), one date scratched and one never
printed. The practice scene **Read printed text** sets up a job with a part for lots and one for dates.

Characters are compared as pictures: it works for one printer and one font at a time, as on a
production line, not for handwriting or for any font. Characters that look alike (`0` and
`O`, `8` and `B`, `1` and `I`) are told apart by the format. Text has not yet been read on a
real camera: a sharp picture with the line at least about 20 pixels high, and light that does
not shine back off the label, matter most.

### 4. Output

Choose the **list name** programs will read, the **order** of the parts (nearest to the
robot's centre, by X, by Y, or largest first) and, if you want, the most parts to return.
**Take a picture and list the parts** shows exactly what a program would get. Parts that lie
still are numbered on the picture as in the list.

Click a part in the picture, in any step but Calibration, to read what it is, where it lies
and its size; on an unclear one, why it is not given. A part that failed a check is outlined
in red, with **Fail** at its own top.

A job whose parts have checks also has **Keep pictures of failed parts**: every part a
program writes down with `logPart` that failed a check is saved as a picture, the part
outlined in red, for the Production panel (see *Every part written down*).

If the parts ride on a conveyor, tick **The parts ride on a conveyor** and give the belt
speed along robot X and Y in mm/s (see *Parts on a running conveyor* below). The order
**Soonest to leave the belt first** then puts first the part that will leave first. Under
**Belt position from**, choose the belt's encoder, or the X Conveyor that drives it when it
has no encoder (see below).

### 5. Run

When every step has its tick, the job is ready. In a program:

```
detect("Practice", "Parts")          ; take one picture, fill the list
#Count = #VisionLists.Parts.Count    ; how many parts
FOR #I = 0 TO (#Count - 1)
    readDetection("Parts", #I, "P")  ; part number #I, nearest first
    G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]
    ; … go down, pick, lift, place …
ENDFOR
```

- `detect("job", "list")` takes one picture and stores the clear parts it finds. Unclear
  parts are left out; `#VisionLists.Parts.Ambiguous` says how many.
- `readDetection("list", index, "P")` copies one part into `#VisionItems.P`: `X`, `Y` (mm),
  `A` (direction of the long side, degrees; `AngleKnown` is 0 for round parts; for a part
  found by its shape, the direction of the part itself, −180° to 180° when it looks
  different every way round), `Type` (the
  part's number), `Label` (its name), `W` and `L` (short and long side, mm), `Confidence`
  (0–1, how sure the app or the detector is: how well the size or the outline fits). `Found`
  is 0 when there is no part with that index. With a fourth word, `"own"`, the position is in
  the coordinates of the robot the program moves instead of the camera's first robot; the
  program stops with the reason when the camera is not calibrated with that robot. A checked part also has `Pass`, `Failed` and
  `Checks.<name>` (see *Checking parts* above).
- If the job does not exist, the camera gives no picture or is not calibrated, the program
  stops there with the reason.

**Create a pick program** writes a complete program for the job: it picks every part and
puts it at one place. Like the other examples that move a robot, it waits until you
have checked the heights and the place spot for your robot and ticked **Checked on**. The same program is offered with the examples as **Pick what the camera
sees**.

Good to know:

- The camera must not see the robot's arm when the picture is taken: move the robot out of
  the picture before `detect`.
- X and Y come from the camera; the height (Z) is yours to set in the program.
- So far this has been measured on the practice camera only (parts found within 0.1 mm
  there); a real camera has only been checked for giving a live picture, on macOS. **Try
  it on a simulator first, then on the real robot at a low speed with nothing
  that can break under the tool.**

### Parts on a running conveyor

A camera over a running belt sees the same part in several pictures, and by the time the
robot gets there the part has moved on. A job that knows the belt speed (step 4) handles
both:

- `detect` lists **only new parts**: a part already listed by an earlier picture of the same
  job and list is left out. `#VisionLists.<list>.Known` says how many were left out.
- Every part also gets `Time`, the moment the picture was taken (seconds on the app's clock),
  and `Belt`, the belt velocity. X and Y are where the part lay **at that moment**.
- `waitForPart("P", "X", from, to)` waits until part `P` has ridden to `from` along robot X
  (or `"Y"`). If it is already past `to` when the wait starts, it does not wait and sets
  `#VisionItems.P.Missed` to 1: too late, skip it. When it returns, `X`, `Y` and `Time` of
  the part are updated to where it is at that moment.
- `SYNC #VisionItems.P.Belt AT #VisionItems.P.Time` makes the robot follow the part from the
  moment of its picture, so the part's X and Y can be used as they are.

```
detect("Belt practice", "BeltParts")          ; only parts not listed before
FOR #I = 0 TO (#VisionLists.BeltParts.Count - 1)
    readDetection("BeltParts", #I, "P")
    waitForPart("P", "X", -60, 40)            ; until it rides into reach
    IF #VisionItems.P.Missed == 0
        SYNC #VisionItems.P.Belt AT #VisionItems.P.Time
        G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y] Z-344 F200
        G01 Z-387                             ; down onto the part, still following it
        M03 D4
        G04 P100
        G01 Z-344
        SYNC OFF
        ; … place it …
    ENDIF
ENDFOR
```

Call `detect` again and again (in a `WHILE` loop) to see the parts that came since. The
example **Pick from a moving belt**, also made by **Create a pick program** for a belt job,
does exactly this; start it on the practice belt.

- **Measure the belt velocity in robot coordinates**, as for `SYNC`. A wrong speed makes the
  robot miss parts more the longer it waits: the error at the pick is about the distance
  from the camera to the pick spot times how far off the speed is (1 % off over 400 mm is
  4 mm). The easiest way is **Measure with the camera** in step 4: run the belt at its
  working speed with a few parts on it and the robot out of the picture. The camera follows
  the parts for 3 seconds and shows the velocity along robot X and Y, how many parts it
  followed and how much they disagree; **Use this velocity** puts it in the job. Measure
  again whenever the belt speed is changed.
- **Choose the pick window** (`from` … `to`) inside the robot's reach and leave room: the
  robot needs time to get down to the part.
- **To put parts down facing one way**, find them by their shape and turn the tool to the
  part's `A` **before** the `SYNC … AT` line (`G01 W[#VisionItems.P.A]` on a robot with a
  turning axis), not in the move under SYNC: a large turn while following the belt can take
  longer than the robot is given to answer. At the place spot, turn back to the same W for
  every part.
- Without an encoder the belt must run steadily at the speed given: a belt that speeds up
  or slows down is not followed, unless the app drives it (below). Stop the pick program
  before switching such a belt off: the app does not see it stop.
- **Picture delay** (step 4): a camera hands over its picture some time after it took it,
  and the parts have moved on by then. Watch the robot come down over a part at the pick
  height with the vacuum off: if it arrives d mm behind the part on a belt running at
  v mm/s, add d ÷ v × 1000 ms; if it arrives ahead, take some off.

**A belt the app runs and stops, without an encoder.** When an X Conveyor drives the belt
and the program runs and stops it, choose that conveyor under **Belt position from**. The
app then follows the belt from the speeds it gives it:

- Put the conveyor in speed mode and set its acceleration in the program, so the app knows
  how fast the belt gets going and stops: `conveyor0 M310 2`, then `conveyor0 M315 A500`.
- Run and stop the belt **only from programs** (`conveyor0 M311 60`, `conveyor0 M311 0`):
  while a program runs, commands typed by hand are refused anyway. A speed set on the
  conveyor's own buttons, or a belt that slips, is not seen.
- Measured in the simulator: a Delta X 2 with a tilted camera beside a belt running at a
  25° slant to the robot, stopped and started by the program, picked 10 parts out of 10,
  the worst 0.37 mm from its centre.

**With an encoder on the belt.** An X Encoder on the belt, or the encoder input of the X
Conveyor that drives it, tells how far the belt has really moved. Choose it in step 4 under
**Encoder on the belt** and set the **scale**: belt mm per encoder unit (1 when the encoder
already counts in mm, −1 when it counts the other way). The velocity you typed then only
gives the **direction** of the belt; how far parts have gone comes from the encoder.

- The encoder must be connected in the app. While the job runs, the app asks it for its
  position every 50 ms (it turns that on itself if needed).
- Put the encoder in a mode that reports a position in mm (on the X Conveyor, the encoder's
  position mode), and do not reset its position while parts are being picked.
- Each picture is stamped with the encoder position at the moment it was taken; `waitForPart`
  and `SYNC … AT` then follow the real belt, also when it slows down or stops.
- So far measured on the simulator and the practice belt only: a Delta X 3 picked 6 parts
  in a row, within 0.07 mm of each; with the belt running at 24 mm/s instead of the 30 mm/s
  typed and the X Conveyor's encoder chosen, still within 0.06 mm. **Try it on the simulator first, then on the real
  robot at a low belt speed with the vacuum off.**

### Several robots on one belt

When two or more robots pick from the same belt, each part must go to one robot only. For
that the app keeps **one table of parts for each vision job**, shared by every program that
runs. A part gets a number (its `UID`) when the camera first sees it and keeps it while the
belt carries it, and a robot **claims** a part before it goes for it: a claimed part is given
to nobody else.

One program takes the pictures and each robot runs its own program. Start them one after the
other with **Run**, each robot's program with its own device chosen.

```
; program "Look": takes the pictures, needs no device
LABEL LOOK
captureAndDetect("Belt practice")
delay(50)
JUMP LOOK
```

```
; program of the first robot. The second robot runs the same with "robot1", #P1, #Picked1
#Picked0 = 0
WHILE #Picked0 < 100
    claimObject("Belt practice", #P0, "robot0", -50, 40, -70, 70)
    IF #P0.Found == 1
        SYNC #P0.Belt AT #P0.Time                ; follow the part from where it is now
        G01 X[#P0.X] Y[#P0.Y] Z-344 F200
        G01 Z-387                                ; down onto the part, still following it
        M03 D4
        G04 P100
        G01 Z-344
        SYNC OFF
        completeObject("Belt practice", #P0.UID, "robot0")
        ; … place it …
        #Picked0 = #Picked0 + 1
    ELSE
        delay(20)                                ; nothing in reach yet: ask again
    ENDIF
ENDWHILE
```

- **Variables are shared by all programs**, so each robot's program uses its own names
  (`#P0`, `#P1`).
- **`t`, the first argument**, says which vision job: its name in quotes, or its number (0 is
  the first job in the Vision panel).
- **`claimObject(t, #result, "owner", minX, maxX, minY, maxY[, type[, leaseMs[, which]]])`** gives the
  owner one part inside the area: the one furthest along the belt that nobody holds.
  `#result.Found` is 1 when there is one, with `.UID`, `.X`, `.Y`, `.A`, `.Type`, `.Time`
  (now) and `.Belt` (the belt velocity). A part can be claimed once two pictures in a row
  have shown it. The claim lasts 30 seconds (or `leaseMs`); asking again renews it. A part that failed a
  check is not given: `which` is `"good"` (the parts that passed, or have no checks) unless
  you write `"failed"` or `"any"`. The result also says everything `detect` says of a part
  (`.Pass`, `.Failed`, `.Checks`, `.Kind`, `.Text` …).
- **`completeObject(t, uid, "owner")`** says the part was picked. **`releaseObject`** gives it
  back for another robot to take; **`removeObject`** also takes it out of the list. The
  program stops with an error if the owner does not hold the part any more (its claim ran
  out).
- **`#result.Status`** says why nothing was given: `READY` (there is simply no part in the
  area), `VISION_NOT_READY` (no picture yet), `VISION_STALE` (no picture for 2 seconds: is
  the Look program still running?), `ENCODER_NOT_READY` or `ENCODER_STALE` (the belt's
  encoder is not reporting). **Nothing is given unless the status is `READY`**, so a robot
  never goes for a part whose place is only guessed.
- **Each robot gets the parts in its own coordinates.** Calibrate the camera with every
  robot (step 2). `claimObject` and `objectsInArea` then take the area in the coordinates of
  the robot the program moves, and give `X`, `Y`, `A` and `Belt` in them too, however that
  robot stands or is turned. Without a calibration for a robot, the coordinates of the first
  calibrated robot are used.
- **Two cameras over one belt** are two jobs. A part both see is handed out once: the app
  knows it by where the belt has carried it, so give both jobs the same encoder (or the same
  belt speed) and calibrate both cameras with one robot in common.
- **To look without claiming:** `objectsInArea(t, #Zone, minX, maxX, minY, maxY[, type[, which]])`
  gives `#Zone.Count` and `#Zone.0.UID`, `.X`, `.Y` …. The whole table shows in the Variables
  list as `#<list>.Count`, `#<list>.0.X` … (the job's list name), and its health as
  `#Tracking.<n>.State`.
- **`setObjectOffset(t, uid, "owner", dx, dy, dz[, angle])`** shifts where a claimed part is
  picked. **`updateTracking(t)`** writes the list variables again with where the parts are
  now.
- **Parts given by hand:** `addObject("Bin", type, x, y, z, width, length, angle)` puts a part
  into a list, ready to claim with `claimObject("Bin", …)`; `clearObjects("Bin")` empties it.
  Useful to try a program without a camera, or for parts another program found.
- **Places seen by a sensor (cartons on a second belt):** make a vision job with no camera,
  only the belt and its encoder, and let a program put the places on its list when the sensor
  switches: `waitUntil(#io0.Box == 1, 60000)` then `addObject("Cartons", 0, x, y, z, …)` with
  where the place is at the sensor. The list then follows that belt's encoder. Call
  `updateTracking("Cartons")` once at the start, so that the encoder is already reporting;
  the place is put where the belt is when `addObject` runs, so a slow signal (a PLC read
  every 20 ms) puts it that much behind. Give the places in the coordinates of the project's
  first robot: every other robot that is calibrated with a camera the first one is calibrated
  with too gets them from `claimObject` in its own coordinates, and asks for an area in its
  own coordinates, as for parts a camera saw.

So far measured on simulators and the practice belt only: two Delta X 3 over one belt
(30 mm/s), asking for the same area, picked 6 parts in a row, three each, no part twice, each
within 0.09 mm. In a second simulated cell, two Delta X S D600 simulators standing differently along an X
Conveyor with an X Encoder, the camera calibrated with each through marks that rode the belt,
picked 8 parts out of 8, each robot from its own coordinates, the worst 0.31 mm from its
centre. **Try it with one real robot first, at a low belt speed with the vacuum
off, then with two.**

#### Pictures on a trigger

On a fast belt a program that takes pictures as fast as it loops may take them too late or
too seldom. Under **Pictures** in step 4, a belt job can take them another way. This applies
to `captureAndDetect`; `detect` still takes its picture when it is called.

- **When the program asks** (as before): each `captureAndDetect` takes a picture at once.
- **Every … mm of belt**: `captureAndDetect` waits until the belt has run that far since the
  last picture, from the encoder (or the conveyor, or the speed typed in), then takes one.
  A slow or standing belt still gets a picture every second, so the list never goes stale.
  To have every part in two pictures or more, keep the distance at most half the picture's
  length along the belt less a part's length.
- **When a sensor fires the camera**: an industrial camera takes the picture when its input
  line fires. Wire a sensor across the belt (or a robot output) to the camera's input,
  give its **Input line** number (Line0, Line1 … as the camera's manual names them) and
  whether it fires on the **rising** or **falling edge**. With a **Strobe output line**, the
  camera switches that output on while the picture is exposed, to flash a light. Every
  picture is kept (the last 64) and stamped with the moment it was taken;
  `captureAndDetect` hands them over in order, so on a fast belt no part is missed and none
  is listed twice. Between parts it waits a fifth of a second for the sensor, then returns:
  run it in a loop as before. While a program follows the belt, the Vision panel shows the
  last picture the sensor fired. `detect` (without following the belt) takes the newest
  picture the sensor fired since the program's last `detect` of that job, the first time
  one fired up to two seconds before; when none came since, it waits for the next, up to
  10 s, then stops the program with a message. A program that loops on `detect` gets one
  picture for each part that passes the sensor, the parts carried along with the belt from
  the moment the picture was taken.

The practice belt has a simulated sensor across the middle of its picture: choose **When a
sensor fires the camera** for the **Belt practice** job to try it. Measured on the practice
belt run by a simulated X Conveyor at 20, 60 and 150 mm/s, ten parts each time: with the
sensor, one picture for each part that passed, every part listed, each once; every 40 mm of
belt, the same, with 19 pictures over 750 mm (38 at 20 mm/s, one a second). A program looping
on `detect` at 30 and 90 mm/s got eight pictures in a row exactly one part apart (2.5 s and
0.83 s), none twice. **Not tried yet on a real camera, sensor or strobe**: the line names
and the strobe setting differ from one maker to another.

#### Shiny and clear parts

Glossy parts (metal, polished plastic, wet or coated parts) throw back the light as bright
spots that burn out to pure white: the part looks cut, split or off centre. Clear parts
(glass, clear plastic) hardly show on a plain table. Get the light right first; the app's
options help with what remains. **Light** in step 1 (Image):

| Parts | Light and filters first | Then in the app |
| --- | --- | --- |
| Glossy, curved (cans, bolts, polished parts) | A diffuse light: a dome, or a ring behind a diffuser sheet; a polarizer on the lens and one on the light, crossed | **Leave out glare** |
| Glossy, flat (sheet metal, foil) | Light from low on the side, or a coaxial light | **Leave out glare** |
| Clear (glass, clear plastic) | A backlight under the parts: a light panel under a frosted plate | **Backlight**, find the parts **by brightness, darker** |
| Bright and dark in one picture | Even light; lower the exposure until nothing burns out | **HDR** (an industrial camera) |

- **Leave out glare (glossy parts)**: small burnt-out spots, a quarter of the smallest part
  or less, are filled in from around them before parts are looked for. A large burnt-out
  area is left as it is: that is light to fix, not a reflection.
- **Backlight (clear parts)**: on a backlight a clear part shows as a dark rim (its edge
  bends the light away) around the light that passes through it. Find the parts **by
  brightness, darker**: the rim is found, and what it encloses counts as part of the part,
  so a clear disc is found as a disc, with its size. Opaque parts on the backlight are
  dark all over and found the same way: give them their own size to tell them apart.
- **HDR: merge three exposures**: each picture is merged from three, at a quarter of the
  exposure set, the exposure set and four times it, so bright and dark areas both keep
  their detail. It needs an exposure on the camera (step 1), takes three times as long, and
  is for parts that stand still. A reflection merged this way is no longer burnt out, but
  it is still white, not the part's colour: for reflections, **Leave out glare** without
  HDR is the better choice. Merged pictures look different (a white part on a dark belt
  turns grey, the dark belt lighter): teach the parts with HDR on.
  On a camera that **a sensor fires** (step Output), the sensor fires the exposure set and
  the camera takes the quarter and the four times right after it, fired by the app; the
  three are merged into the picture of that moment. The parts must stay still for those
  few milliseconds (a part stopped at the sensor, or a slow belt), and a sensor that fires
  again meanwhile is missed. The camera must take a trigger from software
  (`TriggerSoftware`); if it cannot, the picture fails and says so.

The practice scene **Shiny and clear parts** sets up two jobs: **Glossy practice** (red
discs and blue bars with reflections, some on their edge, and matte ones to compare,
taught from the matte ones) and **Clear practice** (clear discs on a backlight, with dark
bars to leave out). Measured on them: with glare left out, every glossy part found, each
once, the worst 0.39 mm from its centre (0.72 mm with the glare left in); every clear disc
found within 0.01 mm of its centre at its true size (none without **Backlight**); HDR left
none of the 3026 burnt-out pixels. **Not tried yet on real parts or a real camera.**

#### Picking from a bin

Parts poured into a bin lie on one another, turned any way, with nothing to tell them apart
from above but their height. A **depth camera** (a 3D camera) sees how high everything is:
the app finds the parts **on top of the pile**, by the size of their top, and gives only
those the tool can reach straight down without touching the bin's wall or a part beside it,
**the highest first**.

**1. Image.** Choose a depth camera:

- **Practice bin (3D)**: a drawn bin of fourteen boxes, to try everything without a camera.
- **A depth picture file (16-bit PNG)…**: a depth picture saved by a 3D camera's own
  program. Each pixel is the distance from the camera, in depth units; 0 means not
  measured. Give the lens in step Parts.
- **A 3D camera (Delta X 3D API)…**: type the address of the program that runs the camera,
  e.g. `http://192.168.1.50:8850`. Each picture is asked for with `GET /depth`; the answer is
  JSON:

  | Key | What |
  | --- | --- |
  | `width`, `height` | Size of the depth picture, pixels |
  | `fx`, `fy`, `cx`, `cy` | The lens: focal lengths and centre, pixels |
  | `mmPerUnit` | Millimetres in one depth unit (1 when left out) |
  | `depth` | Base64 of the depths: 16-bit little-endian, row by row from the top, 0 = not measured |

  Most 3D cameras (structured light, stereo, time of flight) come with a library that gives
  exactly this; a short program around it answers the app. One comes with the app,
  `examples/depth/deltax_depth_bridge.py` (Python 3): `--realsense` for an Intel RealSense
  (`pip install pyrealsense2`), `--orbbec` for an Orbbec (`pip install pyorbbecsdk`), or
  `--file bin.png` / `--folder pictures/` for depth pictures saved by any camera, with the
  lens given as `--fx --fy --cx --cy --mm-per-unit` or in a JSON file beside each picture. It
  answers at `http://127.0.0.1:8850`; `--try` prints what one picture holds.

The picture shows the depth in colour: near surfaces light and warm, far ones dark.

**2. Parts.** No sample to draw: give

- **Bin**: X and Y of the middle of its inside, its width and length, how it is turned, all
  in robot coordinates; **Floor Z** (the inside floor) and **Rim Z** (the top of its walls).
- **Tool**: the **radius** of the gripper or suction cup, the **clearance** to keep around
  it, the **part height**, the least step between a part and what it lies on, and **Tilt at
  most**: a part whose top leans more than this (degrees from level) is not given; leave it
  empty when the tool takes any tilt.
- **Each part**: the **width and length of its top** as seen from above, with a
  **tolerance** (how much bigger or smaller a top may be and still count).

On the picture, parts that can be picked are outlined; the others are dashed and **unclear**:
**covered** (another part lies on it), **out of reach** (the tool would touch the wall or a
higher part beside it) or **tilted** more than the tool takes.

The top of each part is measured as a plane: a part leaning on another is found with its true
size, and gives how far its top is **tilted** from level and the way it faces (**Lean**, the
robot direction its top leans towards; the high side is opposite).

**3. Calibration.** Touch three or more points with the tool where the camera sees them (the
corners of the bin's rim are good, spread out and not in a line): click the point on the
picture, move the robot onto it, then **Add point**. The app places the camera in robot
coordinates from them and says how well the points agree; above 2 mm, touch them again.

**4. Output.** The list is in **Highest first** order. Each part gives X, Y, its turn A,
**Z, the height of its top**, **Tilt** (degrees from level) and **Lean** (the direction its top
faces, degrees from robot X; 0 when level). A wrist that turns can use them to come square onto
a leaning part.

**5. Run.** Move sideways only above the walls, come down above the part's top first, then
onto it, and take a new picture after each pick, as the pile changes. **Create a pick program**
writes this for the job, shortened here; the vacuum lines are those of your robot's tool, and
it waits until you have checked its heights and ticked **Checked on**:

```
#Place.X = 0
#Place.Y = -135
#SafeZ = -320
#Above = 20
G28
G01 Z[#SafeZ] F100
#Left = 1
WHILE #Left == 1
    detect("Bin practice", "Bin")
    readDetection("Bin", 0, "P")
    IF #VisionItems.P.Found == 1
        G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]
        G01 Z[#VisionItems.P.Z + #Above]
        G01 Z[#VisionItems.P.Z]
        M03
        G04 P300
        G01 Z[#SafeZ]
        G01 X[#Place.X] Y[#Place.Y]
        M05
    ELSE
        #Left = 0
    ENDIF
ENDWHILE
```

When no part is found but some are unclear, parts are left that cannot be picked now (covered
or against a wall): shake the bin, or tip it.

The practice scene **Bin of parts** sets up the **Bin practice** job, calibrated.
Measured on it: of the fourteen boxes, the eight on top found, each top within 0.5 mm of its
height and 2° of its turn, three left out as covered or out of reach; picking the highest box
each time emptied the bin, all fourteen, the worst 0.21 mm from a box's middle and 0.09 mm in
Z. A program run on the simulator emptied it without the tool touching a wall. Touched points
0.3 mm off still placed the camera within 0.5 mm. On a pile where boxes lean on others
(measured in the tests, see the roadmap) each top's tilt came within 0.1°, and no part
tilted beyond the tool was given. **Not done: the pick program does not turn the tool to a
tilted top. Not tried yet on a real 3D camera or a real bin.**

### Parts found by an external detector (YOLO…)

When parts do not stand out by colour or brightness (mixed products, printed boxes, parts on
a busy background), a program outside the app can find them: a YOLO model in Python, an
OpenCV script, a C# or C++ program. The detector is a small web server: the app sends it the
picture of the job's search area and it answers with what it sees, in pixels of that
picture. Everything else stays the app's, exactly as for parts it finds itself: calibration
to robot millimetres, pick order, **At most**, conveyors, several robots on one belt, and
`detect()` / `readDetection()` in programs. A detector only reports positions; it never
moves anything.

**Set it up**

1. Set up steps **Image** and **Calibration** as usual.
2. In step **Parts**, choose **Find parts with: External detector**. A job finds its parts
   one way only: switching deletes the parts it has (the app asks first). To use both, make
   two jobs on the same camera.
3. Under **Where is the detector?**, choose one:
   - **Create a detector to start from**: the app writes `detectors/detector.py` (and the
     helper `deltax_detector.py` next to it) into the project folder and starts it with
     Python. It reports one box in the middle of the picture, enough to try the whole way;
     then open `detector.py` and write how to find your parts in `find()`, yourself or with
     an AI assistant (see *Let an AI assistant write the detector* below).
   - **Enter its command**: your own script, which the app starts while the project is open
     (see *Let the app start the detector* below).
   - **Enter its address**: a detector that runs on its own, started by hand or on another
     computer (one with a GPU), for example `http://192.168.1.50:8000`.
4. The box turns green, **Ready**, with the detector's name, the address the app asks it at,
   how many pictures were sent, answered and failed, and how long the last answer took.
5. Press **Take a picture and detect**. Every object the detector reports is drawn on the
   picture with its type and confidence. Objects no part takes yet are drawn grey and dashed.
6. Under **Types the detector reports**, press **Add as part** on each type you want to
   pick. The part gets the detector's label as its name and a colour; its **Type** (the
   number programs see) is the next free one, so it may differ from the detector's own
   number (YOLO counts from 0). You can also add a part for a type number by hand, before
   the detector answers.
7. Steps **Output** and **Run** are the same as for any job.

Objects the detector reports are left out, drawn grey on the picture, when no part takes
their type, when that part is switched off, or when they are less sure than **Confidence at
least**. A part that touches the edge of the picture or of the search area is not picked,
as with colour parts. In programs, `#VisionItems.P.Confidence` gives how sure the detector
was (0–1).

**Detector settings** (in step Parts):

| Setting | What it does |
|---|---|
| Wait for an answer at most | Longer than this, the picture counts as failed: `detect()` stops the program that asked, as when a camera gives no picture. Robots, belts and other programs are not affected. |
| Confidence at least | Objects less sure than this are left out. |
| Send pictures at most | Wider pictures are scaled down before they are sent (faster); the answer is scaled back. Empty: full size. |

**Live** follows the detector's pace: a new picture is sent only once the answer to the last
one is in. Each job has its own detector, and a detector gets one picture at a time.

**Let the app start the detector**

Choose **Enter its command** and give the command, its arguments, the folder it runs in
(relative to the project folder) and any variables. The app picks a free port each time it
starts the detector: `{host}` and `{port}` in the arguments become that address
(`127.0.0.1` and the port), and the detector also gets them as the variables
`DELTAX_DETECTOR_HOST` and `DELTAX_DETECTOR_PORT` (with `DELTAX_JOB`, the job's name). Scripts
built on `deltax_detector.py` read them by themselves. Press **Save and start**. From then on
the app starts the detector whenever this project is open, starts it again if it ends (at
most 3 times a minute, then it waits for you), and stops it when the project closes, the job
is deleted or the app quits. The box shows whether it runs, why it stopped, and its last
lines of output: look there first when it is not ready. When the detector stops because a
Python module is missing, the box says which one and gives the command that installs it, for
example `python3 -m pip install ultralytics`.

A project is a folder or a file that can come from anyone, and a command in it is a program
on your computer. So when a project you open wants to start a detector this computer has not
allowed yet, the box turns yellow: *This project wants to run this command on this
computer*, with the full command, folder and variables. It runs only after you press **Allow
on this computer and start**. Allow it only if you trust where the project came from. The
permission is kept on this computer, not in the project; the same project in another folder,
on another computer, or with a changed command asks again. AI control cannot allow or start
a detector, and a paired browser cannot allow one: do it at the computer that runs the app,
or with `deltax-pro remote detectors` when it runs without a window.

On macOS an app started from the Dock does not see the `PATH` of your terminal. The app also
looks for the command in the usual places of Python (Homebrew, `~/.local/bin`, Miniconda,
Anaconda, pyenv). If it is still not found, write its full path, for example the `python` of
your virtual environment.

**Write your own detector.** In Python, copy `deltax_detector.py` next to your script and
write a function that gets the picture and returns boxes:

```python
import deltax_detector as dx

def find(picture):
    image = picture.image()          # a Pillow image; picture.bgr() for OpenCV
    # ... find the objects ...
    return [dx.box(0, 120, 80, 200, 140, confidence=0.9, label="bottle")]

dx.serve(find, name="My detector", classes={0: "bottle"})
```

**Try it without the app.** Under **Pictures to try a detector on**, press **Save a sample
picture**: the app saves exactly what the detector gets (the search area, scaled down as
set) into `detectors/samples/`. Save a few, with parts in different places. Then, in a
terminal, in the `detectors` folder:

```bash
python3 detector.py --try
```

It runs `find()` on every picture in `samples/` (or on the pictures and folders you give
after `--try`), prints each object it returned, says what the app would refuse and why, and
draws the boxes into `detectors/tried/` (with Pillow). It ends with an error when `find()`
failed or returned something the app refuses. When it looks right, stop and start the
detector in step **Parts** so the app runs the new version.

**Let an AI assistant write the detector.** **Create a detector to start from** also writes
`AGENTS.md` and `CLAUDE.md` into `detectors/`: notes for AI coding assistants (Claude Code,
Codex and others read them by themselves) on what `find()` gets and returns, the pixel
coordinates and angles, the rules (load the model once, answer in time, which Python runs
it) and how to test with `--try`. Save a few sample pictures, open the `detectors` folder in
the assistant and say what to find, for example *"find the red and the blue caps; red is
class 0, blue is class 1"*. It can run `--try` and look at the drawn pictures to check its
own work. Read what it changed before you start the detector, and install what it asks for
with the `pip install` command it gives.

In any other language, answer two HTTP requests (the *Delta X Detector API*, described in
[`examples/detectors/README.md`](../examples/detectors/README.md)): `GET /info` with the
detector's name and classes, and `POST /detect` with a JPEG, answered with
`{"objects": [{"class": 0, "box": [x1, y1, x2, y2], "confidence": 0.9}]}`.

**Sample detectors.** The folder [`examples/detectors`](../examples/detectors) holds
detectors to start from:

| File | What it does | Needs |
|---|---|---|
| `my_detector.py` | The template **Create a detector to start from** writes: one box in the middle, with what to change. | Python |
| `center_box.py` | Reports one object in the middle of every picture: tries the whole way before your detector is ready. | Python |
| `color_detect.py` | Finds coloured patches (`--find 0=red --find 1=blue`), with their direction. | Python, Pillow |
| `yolov8_detect.py` | Runs a YOLO model (Ultralytics), plain or rotated boxes. | Python, Ultralytics |

Copy the one you want, with `deltax_detector.py`, into a folder of your project, for example
`detectors`, and set the command to `python yolov8_detect.py --model best.pt` with folder
`detectors`.

### Programs from Delta X Software 2

Programs that use the tracking commands of Delta X Software 2 run here. Besides the commands
above these are accepted: `deleteObject(index)`, `deleteFirstObject`, `captureCamera` (one
picture for the tracking the program used last) and
`#Zone = #GetObjectInArea(0, X_MIN=-100, X_MAX=100)`. `pauseCamera` and `resumeCamera` do
nothing: here the camera only takes a picture when a program asks.

What to check when you bring such a program over:

- **Tracking number N is the N-th job in the Vision panel**, counted from 0. Give the job
  the list name the program reads (step 4, *Output*).
- **Positions, heights, speeds and the belt velocity** are those of your cell, as before.
- A few things are done differently on purpose. A part counts as missing only where the
  picture should have shown it. A part seen in one picture only that then leaves the view is
  dropped. Where the parts lie still (no conveyor), `completeObject` takes the part out of
  the list at once. A part is forgotten after it has ridden 3 metres.

#### The older `G01 … SYNC` form

Those programs give the belt velocity once and then mark the moves that go to a part with a
`SYNC` word at the end:

```
SYNC (30, 0, 0)                           ; only tells the belt velocity
G01 X[#T.X] Y[#T.Y] Z-300 F600 SYNC       ; go to where the part will be
G01 Z-330 SYNC                            ; down onto it
; … vacuum on …
G04 P100 SYNC                             ; ride along with it for 0.1 s
G01 Z-300 SYNC
G01 X0 Y-100 F600                         ; a move without SYNC goes where it says
```

- In a program that has such lines, `SYNC (vx, vy, vz)` only tells the belt velocity; the
  robot moves as usual until a move ends in `SYNC`.
- **A move that ends in `SYNC`** is one ordinary move, with the robot's own speeding up and
  slowing down, to where the part will be when the robot gets there. Its coordinates are
  where the part lies when the first such move of a row is sent (or at `t` after
  `SYNC … AT t`); the moves that follow it directly keep talking about the same part.
- **`G04 P… SYNC`** rides along with the belt for that time. A move without `SYNC` ends the
  row.
- The tool is over the part **at the end** of each such move, not all the way along it. To
  stay on a part along a path (glue, drawing), use `SYNC (…)` … `SYNC OFF` as in section 6.
- A move the robot cannot finish in time ("cannot catch the part") stops the program; so
  does an arc (`G02`/`G03`) ending in `SYNC`.
- **When the robot gets there depends on its acceleration.** A Delta X 2 cannot be asked for
  it, so the app sets a cautious one when the following starts (`M204 A1000`, `M205 S20`),
  and it stays until the program or the robot's restart changes it. To use your own, put
  `M204 A…` and `M205 S…` before the first `SYNC` line.

So far measured on simulators only: two Delta X 2 running the *multi-robot sorting* example
of Delta X Software 2 on one belt (30 mm/s) reached each part within 0.06 mm, no part
twice. How closely a real robot follows the timing the app counts with has not been
measured: **try it on the real robot at a low belt speed with the vacuum off.**

---

## 10. The operator screen

The operator screen is for the people who run a finished cell all day. It shows only what
they need: what the cell is doing, one big button for the next step, **STOP**, and the few
values the engineer chose. Everything else (panels, programs, settings) stays out of reach.

### Setting it up (engineer)

**Operator → Set up operator screen…** in the top bar (or the palette, Ctrl/Cmd+K):

- **Heading**: the name shown at the top; empty uses the project's name.
- **Products**: what the cell can make. Each product starts its programs in the order you
  give. The operator picks the product before pressing Run. Without products, Run starts the
  programs of *Run project*. A product may have a **code**: what a code printed on the part
  or the tray says for it.
- **Vision jobs by product**: a name your programs use in place of a Vision job, for example
  `detect("Parts camera", "Parts")`, and for each product the job it means. Changing the
  product then changes what the camera looks for, with the same program. Every product
  names a job for each such name.
- **Values to show**: variables your programs update, such as a counter (`#Count`). The
  operator only reads them.
- **Values the operator may change**: number variables, each with a minimum, a maximum and
  an optional step (for example a speed from 100 to 500 in steps of 50). The app refuses
  anything outside these limits, whoever asks.
- **Camera**: the picture of a vision job, with the parts it finds.
- **Open the operator screen when the app starts with this project**: for a cell that should
  come up ready to run after power-on.

Run waits, and the line at the top says for what, while a job the programs look with has no
camera, or its USB camera, picture file or folder is not there. An industrial or 3D camera is
only found missing when a picture is asked for.

If the setup was changed elsewhere while this window was open, **Save** refuses and keeps what
you typed; **Load the saved setup** starts again from the newest.

**Changing the product.** The operator chooses it on the screen while the cell is stopped; a
PLC writes its number
(section 12); a program that read a code calls `selectProduct` with the code's text:

```
detect("Tray code", "Codes")
readDetection("Codes", 0, "C")
selectProduct(#VisionItems.C.Text)     ; the product with this code (or name, or number)
detect("Parts camera", "Parts")        ; the new product's job
```

While the cell runs, the product can change only to one that runs the same programs: the
programs go on, and the Production panel ends the run (*Product changed*) and starts one of
the new product. A product with other programs waits until the cell is stopped. A code no
product has stops the program with the code in its message.

Leaving the operator screen asks for the **engineer password** when one is set (Settings →
Access, section 16). A project made with an earlier version may still have a PIN: it is
asked only while no engineer password is set, and the setup dialog can remove it.

The setup is saved in the project (`operator.json`). **Save and open** shows the screen at
once.

### Running the cell (operator)

The coloured band under the heading always says what the cell is doing and what to do next:

| The band says | The big button |
|---|---|
| Ready | **Run** starts the chosen product. |
| Running | **Stop** stops this product's programs. The robot then goes Home before the next Run. |
| Needs Home | **Home** brings the robot to its home position, after you confirm that nobody and nothing is within its reach. |
| Not connected | Wait, or check the cable and the power of the device it names. |
| Fault | The steps below the buttons: connect the device again, confirm that the cell is safe, Home, Run. |

The red **STOP** button (and Esc) stops every device and program at once, the same as in the
workbench. The device list shows each device: ready, needs Home, connecting or connection lost.

The lock at the top right leaves the operator screen, after the engineer password if one is
set.

When production is counted (next section), the screen also shows the totals of the shift, or
of today when the project has no shifts: parts made, running time and faults.

---

## 11. Production: what the cell made

The app keeps a journal of the cell in the project: every **Run**, what it made, how many,
how it ended, and every fault. It is kept when the app closes, and after a power cut too.

**+ Add panel → Production** shows it:

- **Period**: this shift, today, yesterday, the last 7 or 30 days.
- **Totals**: parts made, running time, faults (with the time from each fault to its reset).
- **By product**: the same numbers for each product of the operator screen.
- **Runs**: when each run started, the product, the parts, the running time, how it ended and
  where it was started from.
- **Faults**: when, what, on which device and program, and how long until it was reset.

**CSV** above a table saves it as a file for a spreadsheet. The file has every line of the
period, with times on this computer's clock.

### What counts as a run

A run is the cell started as a whole: **Run** on the operator screen, or **Run project**. It
ends when the last of its programs stops. A single program started from the editor is a
test: it is not written down.

| A run ended as | Meaning |
|---|---|
| Finished | Every program reached its end. |
| Stopped | Someone stopped its programs. The journal says from where when it knows. |
| STOP pressed | STOP (or Esc) halted every device and program. |
| Script error | A program stopped on an error in the script. |
| Fault | A device fault stopped the cell (no answer, connection lost). |
| App closed | The project or the app was closed while it ran. |

### Setting it up (engineer)

The gear at the top right of the Production panel:

- **Variable that counts parts**: a number variable your programs raise by one for every
  part made, for example `#made = #made + 1`. A run counts what the variable rises by while
  it runs, so a program that starts again at 0 loses nothing. Without it, runs are timed but
  not counted.
- **Shifts**: when each shift starts. A shift lasts until the next one starts; a night shift
  may run over midnight. Without shifts, totals are per day.
- **Clear history…**: starts the history over, for example after trial runs. The journal so
  far is kept in the project folder as `.production.old.jsonl`.

A run that goes on from one shift into the next is split between them: each shift gets the
running time and the parts made inside it (to the minute).

The setup (`production.json`) travels with the project. The journal itself
(`.production.jsonl`) stays on this computer: a project file opened on another cell starts
with an empty history.

### Every part written down (traceability)

A program that checks parts or reads codes can write each part in the journal with
`logPart`, right after `readDetection`:

```
readDetection("Found", 0, "P")
logPart("P")                    ; the part, its checks, its values and its code's text
IF #VisionItems.P.Pass == 1
    ; … pick it …
ENDIF
```

`logPart` writes only while the cell runs (**Run** or **Run project**); a program started
from the editor is a test and nothing is written. It stops with an error when the item was
not found. Each line has the time, the run, the job and the part, Pass or Fail with the
names of the failed checks, every value measured with its limits, the code's kind and text,
and where the part was.

The Production panel then adds **Parts written down**:

- **Parts**, how many **passed** (of those checked) and how many **failed**, and how many
  codes were read.
- **Why parts failed**: each failed check with how many parts it failed, most first. A part
  that failed two checks is counted under both.
- **Measurements**: for each value measured, how many, the mean, the spread (σ), the limits,
  the **Cpk** and the latest 200 values against the limits (out of limits in red). Cpk is how
  far the nearest limit is from the mean, in three spreads: 1.33 and up is a capable
  process (green), 1 to 1.33 is tight (orange), below 1 makes rejects (red). It needs at
  least two values and both or one limit.
- The parts themselves, newest first (the 100 newest; the **CSV** has every one). **Only
  failed parts** hides the rest.

**Keep pictures of failed parts** (Output step of the job) saves each failed part's picture
with the part outlined in red, in the project folder under `.failed-parts`; the picture
button in the parts table shows it. The newest 2000 are kept.

**Find a part by its code** searches the whole journal, not only the period, for parts whose
code's text holds what you type, for example a lot number: when it was made, in which run,
whether it passed.

On the practice camera **Practice checks**, a run of 18 plates wrote 18 parts, 5 failed, with
each failed plate's picture saved and its reasons counted. Not yet tried on a real camera
or a real production line.

---

## 12. The line: PLC, I/O, readers and buttons

A cell rarely stands alone. This part connects it to what is around it: a PLC or an I/O
module (Modbus), a barcode reader or a scale (lines of text), a PLC that runs the cell, and
push buttons wired to an input. Everything connected is a device in the **Devices** list,
like a robot.

### A PLC or an I/O module (Modbus)

1. **+ Add device → PLC / I/O**. Choose **Network (Modbus TCP)** and enter the address, the
   port (502 unless the device says otherwise) and the unit; or **Serial line (Modbus RTU)**
   with the port, the speed, the parity and the unit. The unit is the station number set in
   the device (also called slave ID), usually 1.
2. The device's Control panel says **No signals yet**. Press **Set up signals** and give a
   name to every address the cell uses:

   | Column | Meaning |
   |---|---|
   | Name | A letter, then letters, digits and `_`. Programs use this name. |
   | Kind | *Output bit (coil)* and *Holding register* can be written; *Input bit* and *Input register* can only be read. |
   | Address | From 0. Many PLC manuals count from 1 with a prefix: 40001 is holding register 0, 30001 input register 0, 10001 input bit 0, 00001 coil 0. |
   | Value | For registers: 16 or 32 bits, with or without sign, or a 32-bit decimal number. Tick *low word first* if 32-bit values come out wrong. |
   | Scale | The program sees the raw value times this: 0.1 for a value sent in tenths. |

3. The Control panel now shows every signal live. A switch or a field writes the ones that
   can be written. The app reads all signals again every 100 ms (changeable in the table).

In a program (`io0` is the device's id, shown when you rename it):

```gcode
waitUntil(#io0.PartReady == 1, 60000)   ; wait for a signal, at most 60 s
G01 X0 Y0 Z-360
io0 Gripper=1                           ; write a signal and wait until the device has it
#made = #made + 1
io0 Made=[#made]                        ; the value can be an expression
IF #io0.Connected == 0 THEN logMessage("the PLC is not connected")
```

Every device also answers `#io0.Connected` (1 while it is connected) and `#io0.Simulated`
(1 for a simulated device), so a signal cannot have one of these two names.

- `#io0.Name` is the value as last read. While the device is not connected it has no value:
  a condition on it stops the program instead of going on with an old value.
- A line `io0 Name=value` waits for the device's answer. Writing a read-only signal, or to a
  device that is not connected, stops the program with the reason.
- **STOP does not change the outputs of an I/O module.** A lamp or a valve you switched on
  stays on. If something must switch off when the cell stops, wire it through the machine's
  safety circuit, or switch it off in the program.

The **Simulator** tab has a simulated PLC / I/O module to try this without hardware: each
output is wired back to the input with the same number.

### A barcode reader, a scale, a sensor (lines of text)

**+ Add device → Reader / scale**, over a serial port (choose the speed set in the device,
often 9600) or over the network. The device must send one line per reading, ended by Enter
(CR or LF). Its Control panel shows the last line and how many lines have come.

```gcode
#n = #device0.Count
waitUntil(#device0.Count > #n, 10000)   ; wait for the next reading
#code = #device0.Text                   ; the whole line, e.g. a barcode
#weight = #device0.Value                ; the first number in the line, e.g. "ST,GS, 12.5 g" → 12.5
```

To send a line to such a device, write it after the device's id: `device0 T` (many scales
answer `T` by taring).

### Letting a PLC run the cell (PLC connection)

**Settings → Line control → Let a PLC run this cell.** The app then answers as a Modbus TCP
server on the port shown (1502 unless you change it) and the PLC is the client. Like AI
control, the PLC connection is off until you turn it on, and it belongs to this computer, not to the
project.

A command is given when its coil goes from 0 to 1. All addresses start at 0.

| Area | Address | Meaning |
|---|---|---|
| Coil (PLC writes) | 0 | **Run**: start the cell |
| | 1 | **Stop**: stop the cell |
| | 2 | **Home**: home every connected robot (only while the cell is ready) |
| | 16–31 | Free bits for programs: `#PLC.In0` … `#PLC.In15` |
| Input bit (PLC reads) | 0 | Ready: Run would be accepted now; bit 3 tells whether a robot must be homed first |
| | 1 | Running |
| | 2 | Fault |
| | 3 | A robot must be homed first |
| | 4 | The emergency stop is pressed or not known |
| | 16–31 | Free bits written by programs: `#PLC.Out0` … `#PLC.Out15` |
| Holding register (PLC writes) | 0 | Product, counted from 1 in the order of the operator screen (while the cell runs, only one with the same programs) |
| | 16–31 | Free words for programs: `#PLC.InWord0` … `#PLC.InWord15` |
| Input register (PLC reads) | 0 | State: 0 not ready, 1 ready, 2 running, 3 fault |
| | 1–2 | Parts made (the count of the Production panel), 32 bits, high word first |
| | 3 | Product chosen now (0: none) |
| | 6 | Heartbeat: seconds since the app started |
| | 16–31 | Free words written by programs: `#PLC.OutWord0` … `#PLC.OutWord15` |

- **Run** does what Run on the operator screen does: the programs of the chosen product, or
  the project's start list when it has no products. **Stop** does what Stop there does.
- A fault can only be reset at the computer, after someone has looked at the cell. The PLC
  sees the Fault bit and waits.
- The free bits and words are ordinary variables: `waitUntil(#PLC.In0 == 1, 60000)`,
  `#PLC.Out0 = 1`.
- Every command of the PLC is in the production journal with the door *PLC*, and the last
  ones are listed on the settings page with the reason when one was refused.
- **Modbus has no password.** Anything on the same network can connect. Keep the cell on the
  machine network and enter the PLC's address under **Only from this address**.
- The cell keeps running when the PLC disconnects. If the line must stop then, let the PLC
  watch the heartbeat and the Running bit and decide; if the cell must stop when the PLC is
  gone, have the program check a free bit the PLC keeps writing.

### Start and Stop buttons, and the emergency stop

**Settings → Line control → Buttons and emergency stop.** These are kept with the project.
Each button is chosen from the inputs of the project's devices: `io0.Start` for a signal of a
PLC or I/O module, `robot0.I2` for a digital input of a robot. Add the device to the project
first.

- **Start button** and **Stop button** act when their signal goes from 0 to 1, exactly like
  Run and Stop on the operator screen.
- **Emergency-stop signal** is watched all the time. Pressed: the programs stop and the cell
  goes into a fault that names the signal; it can be reset once the button is released.
  While it is pressed, or cannot be read (the device is disconnected, the name is wrong),
  **nothing moves**: no program, no Home, no jog, no conveyor. The bar at the top says why.
  Losing the signal while something moves stops it with a fault. Reading a position and STOP
  always work.
- The simulated I/O module starts with every signal at 0. With *1 = fine* that reads as
  pressed: set the signal to 1 first.
- **Contact**: choose *1 = fine (normally closed)* whenever you can. A broken wire then
  reads as pressed.
- A robot's input works as a button only on robots that report their inputs by themselves
  (Delta X 3 and Delta X S). The page says so when a robot cannot. Wire the emergency stop to
  a PLC or I/O module: a robot's own input is not read again while the robot is stopped.

This emergency-stop signal stops the programs and the robots **through software**. It does
not replace the hardware emergency-stop circuit that cuts the power of the machine: wire
that circuit first, and give the app a spare contact of it so that the app knows.

---

## 13. Projects

- **Start screen**: the open project (what is in it, rename), **New project**, **Open
  folder…**, **Open project file…** and the other recent projects.
- **Project menu** (top left of the workbench): the same, plus commands to show the
  folder and save the project as one file. The arrow to the left returns to the start screen.
- A project folder can be copied to another computer or kept in version control: it is plain
  text.
- Variables marked *saved with the project* (the pin in the Variables panel) keep their value
  between runs; the others are cleared when the app restarts.

### Starting from a template

**New project** asks for a name and what the cell will do. *Empty project* starts with
nothing. These templates set up a whole cell.

| Template | What the cell does | It asks |
|---|---|---|
| **Pick and place** | Takes a part at the point `Pick` and puts it at `Place`, again and again, until Stop. | The robot model. |
| **Sort with a camera** | A camera sees the parts on a table. Each kind of part goes to its own bin (`Bin1`, `Bin2`…). When the table is empty it looks again. | The robot model; without the simulator, how many kinds of parts (2 to 6). |
| **Pick from a belt** | A camera sees parts on a running conveyor. The robot follows each one, takes it off and puts it at `Place`. | The robot model. |
| **Fill a tray** | Takes parts at `Pick` and puts one into every place of a tray, then stops and says that the tray is full. | The robot model, the rows, the columns and the distance between places. |
| **Pack into cartons** | Picks parts from one conveyor and fills cartons on a second conveyor. | The robot model. |
| **[Vibratory feeder · D600](d600-feeder/README.md)** | A camera finds three scattered bars. Axis W aligns them in a tray. The program ends when the saved Tray list is complete. | Always a simulated four-axis Delta X S D600. |

For the feeder, choose **Create the cell → Open the operator screen → Home → Run**.
With the default tray, check the previous run for three pickups, zero misses and three releases. See the
[illustrated feeder exercise](d600-feeder/README.md) for wrist angles, tray positions and
a second batch. This template has no hardware mode.

For **Pack into cartons** on a Delta X S D800 with a PLC that runs the cartons' conveyor,
follow the step-by-step guide:
[English](../src/features/templates/guide/packing-cartons.md) ·
[Tiếng Việt](../src/features/templates/guide/packing-cartons.vi.md).
In the app it is the panel **Cell guide**, under **Add panel**. It stays in view beside the
other panels.

The other templates ask **Try it on the simulator first** (on by default).

- **On**: a simulated robot of that model is added and connected. The camera templates use
  the practice camera with its ready-made Vision job (*Practice* or *Belt practice*), already
  calibrated. The cell runs at once: **Open the operator screen**, **Home**, **Run**. Nothing
  real moves.
- **Off**: no device is added. Connect your own robot from the start screen afterwards. The
  camera templates make an empty Vision job (*Parts* or *Belt*) for you to set up.

What a template makes is what you could have made by hand, and you can change all of it:

- **Taught points** for every spot the robot goes to (Control panel → Taught points), placed
  inside the reach of the model you chose, plus the variable `Speed`. In the camera
  templates the camera says where a part is and the point `Part` says how low the tool goes
  to take it: teach it with the tool touching the top of a part (only its Z is used).
- **A program** that reads those points (plus a line program for packing). Open it to see every
  move. A tray is the list `Tray`, made from the three corner points `TrayFirst`,
  `TrayRowEnd` and `TrayLastRow`.
- **The operator screen**: one product that starts the program, the number of parts made,
  the speed the operator may change, and the camera picture for the camera templates.
  *Pick from a belt* also shows the parts that rode past.
- **The part counter** of the Production panel (the variable `Made`).

*Pick from a belt* starts at 300 mm/s: a belt does not wait, and a slower robot lets parts
ride past. A part that is already past the pick window when the robot is ready (the first
one after Home, usually) is counted as missed, not picked.

**Checking positions on a physical cell.** This applies only to templates that offer
hardware mode. Their program begins with
`assert(#Checked == 1 OR #robot0.Simulated == 1, …)`: it runs on a simulator and waits for
your check on a real robot. The feeder instead requires simulation whatever was checked.

1. Teach every point again on your machine (Taught points, the ↻ button of each). For a
   tray, teach the three corners, then make the list again with **Tray / pallet…** under
   the same name `Tray`.
2. For a camera template, set up the Vision job: camera, calibration, parts (see
   [Vision](#9-vision-picking-what-a-camera-sees)). In *Sort with a camera*, the kinds are
   told apart by `#VisionItems.P.Type`: the number of each taught part.
3. Only after checking the positions on the machine, tick **Checked on** in the Program
   panel. Leave the `assert` line as it is.

---

## 14. Settings

Open **Settings** with the gear at the top right.

| Section | What you can change |
|---|---|
| General | Language (English, Tiếng Việt), light or dark theme, jog steps. |
| Safety | Home before moving, cautious motion after homing, **speed limit**, time limits, automatic port checking. |
| AI control | The built-in server for AI assistants (see below). |
| Line control | The PLC connection, the Start and Stop buttons and the emergency-stop signal (section 12). |
| Access | The engineer password and remote access: the app in a browser on the same network (section 16). |
| About | Version and updates. |

**Updates**: release builds look for a newer version shortly after starting. A new version is
announced, never installed on its own, and installing is refused while a device is connected
or a program runs, because the app restarts.

---

## 15. AI control

The app can let an AI assistant (such as Claude) look at your devices, programs and logs,
and, if you allow it, act.

1. **Settings → AI control**: turn on **Let AI connect**, then press **Copy the install
   prompt** and send it to your AI assistant (Claude Code, Codex, Claude Desktop, Cursor,
   Gemini CLI…). The assistant adds the app's MCP server to itself (`<app> mcp`, which finds
   the running app by itself: no address or token to copy) and checks the connection. Claude
   Desktop must be quit and opened again afterwards. The configuration to paste by hand is
   shown under it.
2. Out of the box the assistant can only **look**. To let it run programs and move devices,
   turn on **Allow AI control**. Turn it off again whenever you leave the machine.
3. Every call the assistant makes is listed in the app as it happens.

Whatever you allow, the assistant can always press STOP, can never reset a fault, and can
never change its own access. The speed limit applies to it too.

---

## 16. Roles and remote access

Two kinds of people use a cell:

- An **operator** runs it from the operator screen: Run, Stop, Home, choose the product,
  change the values the engineer allowed, and follow the steps out of a fault.
- An **engineer** sets it up and programs it: everything else in the app.

### The engineer password

**Settings → Access → Engineer password.** Choose a password of at least 6 characters. From
then on, leaving the operator screen asks for it, at the computer and in a paired browser.
Five wrong tries in a row lock the question for 30 seconds.

- The password belongs to the computer, not to a project: every project opened here uses it.
- Without a password, anyone at the computer can leave the operator screen, and a browser
  can never become an engineer.
- It keeps people out of the interface. It does not protect the project files on the disk.
- Forgotten: delete the file `access.json` in the app's data folder (Settings → About shows
  where), then set a new one.

### The app in a browser (remote access)

A phone, a tablet or a laptop on the same network can open the app's interface in its
browser: nothing is installed on it. Remote access is off until you turn it on.

1. At the computer: **Settings → Access → Remote access**, turn on **Open the app in a browser
   on this network** and confirm. The page then shows the **address**, for example
   `http://192.168.1.43:8787`.
2. Still there, press **Show a code**: a QR code and six digits, valid for 5 minutes, usable
   once.
3. On the phone: point the camera at the QR code and open the link it offers. The phone is
   paired and opens the operator screen. The phone must be on the same network. When the page
   does not open, choose another address next to the QR code and scan again.

Without a camera, type the address into the browser, then the six digits and a name for the
device ("Phone at line 2"). Pairing is done once; the browser then opens the operator screen
every time. Add the page to the phone's home screen to open it with one tap.

**Paired browsers** lists every browser that was paired, when it was last seen, and a button
to unpair it. An unpaired browser is refused at once, also while its page is open. Up to 20
browsers can be paired.

**Extra rights** of a paired device: the key button next to its name. An operator's browser
needs none. They are for an Elbot pendant, which can then work without the engineer password:

| Right | What the device may then do |
|---|---|
| **Jog** | Jog the Elbot. The other rights need this one. |
| **Outputs** | Switch the digital outputs and read M12. |
| **Motors on and release** | Hold and release the motors. |
| **Save points P1 to P16** | Save the point the arm stands at. |
| **Connect and disconnect the Elbot** | Connect and disconnect it. |
| **Dry run, run and finish programs** | Use the programs of the open project. They can move other devices too. |

Only one device at a time can have extra rights, and they go when it is unpaired. The pendant
shows a new right after it connects again. Whoever holds the pendant can then move the arm
without a password: give rights only to one that stays at the cell. A pendant that got its
rights from files in an earlier version keeps them; the files are read once and then deleted.

What a browser may do:

| | Can | Cannot |
|---|---|---|
| **Not paired** | See the pairing page. | Anything else. |
| **Paired (operator)** | The operator screen: Run, Stop, STOP, Home, choose the product, change the allowed values, reconnect a device and reset a fault after confirming that the cell is safe. | Jog, send commands, open or change programs, devices, settings or the project. |
| **Paired, after the engineer password** | The workbench: devices, jogging, programs, variables, vision, production, the operator setup, and in Settings → Access a pairing code for another browser, unpairing and changing the password. It lasts 8 hours, or until the lock on the operator screen is used, the app restarts or the browser is unpaired. | What needs the computer itself: see below. |

**Plugins in a browser.** After the engineer password, Delta X Pallet, Print, Art and Touch work
on the open project: the points and programs they save are in the project, as at the computer. A
design such as a pallet's layers stays in the browser that made it, one for each project; it is not
on the computer or another phone. The other plugin pages show a sample cell in a browser and save
nothing, and a line above the page says which kind it is. Installed plugins run only at the
computer.

**On a phone** the devices are behind the button with the robot in the top bar, and **Panels** at
the end of the tabs opens any other panel. STOP is always at the top right, and in the title of
every dialog.

Only at the computer that runs the app:

- turning remote access on and off and changing its port;
- the switches of AI control and of the PLC connection;
- allowing the command that starts a detector, and installing or allowing plugins;
- file dialogs for opening and saving projects, importing and exporting programs, and
  saving the production CSV;
- updates;
- the first engineer password (a browser can change an existing one).

Things to know before you use it:

- **The connection is not encrypted.** Anyone on the same network could read it, the
  engineer password included when it is typed in a browser. Use remote access only on a network
  you trust, such as the cell's own network, never on a public one. Remote access listens on
  every network the computer is on, a VPN included.
- **Someone must be able to see the cell before pressing Run or Home.** A browser can be in
  another room; the robot cannot tell.
- A run started from a browser is written to the production journal with the door *Remote*.
- When the connection drops, the page says so and catches up by itself when it is back. The
  cell does not stop because a browser went away: use STOP, or the robot's emergency stop.
- If another program uses port 8787, the page says so: choose another port.

### A cell without a screen (Raspberry Pi)

On a computer without a screen, start the app without its window. Remote access is then
its only interface and is always on:

```
deltax-pro serve
```

It prints the addresses to open, and a pairing code when no browser is paired yet:

```
Delta X Software Pro is running without a window.
Project: Sorting (/home/pi/…/projects/Sorting)
Open it in a browser on the same network:
  http://192.168.1.50:8787
Pairing code: 950731 (valid for 5 minutes; a new one: deltax-pro remote pair)
Press Ctrl+C to stop.
```

| Command | What it does |
|---|---|
| `deltax-pro serve` | Runs the app without a window. `--port 9000` listens on another port; `--project <folder or .dxproject file>` opens that project first; `--data-dir <folder>` keeps settings and projects in that folder. |
| `deltax-pro remote pair` | Shows a new pairing code. The running app takes it at once. |
| `deltax-pro remote password` | Sets, changes or removes the engineer password. Type it at the prompt; it is shown as you type. |
| `deltax-pro remote detectors` | Shows the commands of external detectors that wait for permission, and asks for each one whether this computer may run it. The running app starts an allowed one within a few seconds. |
| `deltax-pro --help` | Lists the commands. |

- It opens the last project, or the one given with `--project`, and connects the devices
  that connect by themselves, as the window does. A project whose operator setup has
  products is ready to Run from a phone as soon as it is paired.
- To bring a project to the Pi, copy its folder (or its `.dxproject` file) and start with
  `--project`, or build it from a laptop's browser as engineer.
- Set the engineer password once with `deltax-pro remote password`; until then every paired
  browser is an operator.
- To start it at power-on, run the command from a service of the system (a systemd unit on
  a Raspberry Pi) as the user that owns the data folder.
- Do not run the window and `deltax-pro serve` on the same data folder at the same time:
  both would open the same devices.
- `serve` needs the same system libraries as the window, so install the normal package.

---

## 17. Plugins

A plugin adds a tool to the app: drawing with a pen, printing, testing touch screens, teaching
a finder with your own pictures. Open the **Plugins** panel (**Add panel → Plugins**).

### Installing one

- **Store** lists the plugins Delta X made or reviewed. **Install** downloads the file and
  checks that it is the one the store names. New versions are installed only when you choose.
- **Install from file…** takes a `.dxplugin` file, for example your own. Nobody reviewed it.

Before it is installed, **It may** lists everything the plugin asks for. Read that list: the
plugin can reach nothing else. It runs in a sealed frame, sees only the project data named
there, and may replace only the programs it made itself. A plugin that writes a program never
runs it unless it may control the cell; you read the program and press **Run**.

### Plugins that may move the robot

A plugin that asks to control the cell gets a switch, **Allow this plugin to control**.

- The switch is off after installing and each time the app starts. Only someone at the
  computer can turn it on.
- While it is on, the bar at the top names the plugin. It can act only while no program runs,
  and every command it gives is written to the production journal.
- It can never reset a fault. **Esc** and **STOP** work in every plugin page too.

### Helper programs

Some plugins bring a program of their own, for example to train a model. It runs outside the
frame with the full rights of your user account, and the install page says so. Install such a
plugin only when you trust who made it. From a file, it is accepted only in **Developer mode**.

### Turning off and removing

Turn a plugin off to keep it without using it. **Remove** deletes its files from this
computer; the points and programs it wrote stay in your projects. A plugin that the store
withdraws is turned off, and the panel says why.

To make a plugin, see the [plugin guide](../plugins/README.md).

---

## 18. Elbot pendant

A small touch screen that shows the state of an Elbot and moves it, over Wi-Fi. It talks to the
app, never to the arm: the computer with the app must be on, with
[remote access](#the-app-in-a-browser-remote-access) turned on.

1. On the pendant, choose the Wi-Fi network and type its password.
2. In the app: **Settings → Access → Show a code**. On the pendant tap **Pair** and type the
   six digits.
3. A paired pendant is an operator: it shows the state, and it can Home the arm. For more,
   press the key button next to its name in **Settings → Access** and give it the
   [extra rights](#the-app-in-a-browser-remote-access) it needs. Connect the pendant again to
   see a new right.

Things to know:

- **It is not an emergency stop.** Letting go of a jog button asks the arm to stop, over Wi-Fi.
  Keep the hardware emergency stop within reach.
- When the pendant says a stop is not confirmed, look at the arm before you go on.
- It works with one Elbot in the open project. Do not jog from the app at the same time.
- Lost it? Unpair it in **Settings → Access**: it is refused at once.

Installing its firmware and every page of it: [Elbot pendant](../tools/elbot-pendant/README.md).

---

## 19. Troubleshooting

| What you see | What to try |
|---|---|
| The device is not on the start screen | Check the cable and power, then **Scan again**. On Windows, install the USB-serial driver of the robot's board. |
| "Port busy" | Another program has the port open (the old Delta X Software, a serial monitor). Close it. |
| A USB device shows "Not recognised" | Press **Choose device type…** and pick the model. |
| Moves are disabled | Hover the disabled button: it says why (not homed, stopped, a program is running, a fault). |
| "Outside the workspace" | The target is beyond what the robot can reach at that height. Move closer to the centre or to a different height. |
| The robot moves slower than the program says | The speed limit is on (chip **≤ … mm/s** in the control panel). |
| STOP did not stop the move at once | Some older firmware finishes the current move after a software stop. Use the robot's emergency stop when it matters. |
| "Nothing may move" is shown | The emergency stop is pressed, or its signal cannot be read. Release the button, or connect the PLC or I/O module it is wired to. If the bar says the line setup cannot be read, check the buttons and the emergency stop under Settings → Line control and press **Save this setup**. |
| "… was damaged" is shown | A file of the project could not be read, for example after a power cut. What it held is not in use; the file as it was is kept beside it with the name shown. Check that part of the project, then press **I have seen it**. |
| "… cannot be saved" is shown | The disk is full, or something else holds the file. Leave the app open: it keeps trying, and the line goes away once saving works. |
| A program fails with a message from `assert` | That is the program's own check: read the message and fix the value it names. |
| The phone cannot open the address | Is the phone on the same network as the computer (not on mobile data or a guest Wi-Fi)? Is remote access on (Settings → Access shows **On**)? Does the computer's firewall let the port through? |
| The browser asks for a pairing code again | It was unpaired at the app, or the browser's site data was cleared. Pair it again with a new code. |
| "That is not the code shown at the app" | A code works once and for 5 minutes, and is replaced after five wrong tries. Press **Show a code** again. |
| Vision: the camera is not in the list | Plug it in and press the refresh button next to the camera list. Close other programs that use the camera. |
| Vision: "not allowed to use the camera" | Allow Delta X Software Pro under the system's privacy settings for the camera (macOS: System Settings → Privacy & Security → Camera), then press **Try again**. |
| Vision finds nothing, or finds too much | Step **Parts**: teach the part again with a tighter box, or open **Fine-tune**. Even light and a plain background of another colour help most. |
| Vision: the external detector is not ready | Is it running and answering at the address in step **Parts**? Open that address followed by `/info` in a browser: it should show the detector's name. A detector on another computer must listen on its network address (`--host 0.0.0.0`), and its firewall must let the port through. |
| Vision: a detector the app starts says "Not running" | Open **Output** in its box: the detector's own messages say why (a missing model file, a Python package not installed: the box gives the `pip install` command). "The command was not found": write the full path of `python`. |
| Vision: "The external detector … did not answer within … ms" | Raise **Wait for an answer at most**, or lower **Send pictures at most** so it has less to look at. |
| The robot goes beside the part | Step **Calibration**: look at the error of each point and take the worst one again; add a check point. If the camera was moved, calibrate again. |

For anything else, open **+ Add panel → Console** and look at the last lines: they show every
command sent and every answer received.
