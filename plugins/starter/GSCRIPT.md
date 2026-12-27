# GScript reference

<!-- Generated from Delta X Software Pro (`UPDATE_FIXTURES=1 cargo test -p deltax-core --test plugin_starter`). Do not edit. -->

GScript is the language of the programs a plugin writes with `app.saveProgram()` and the user runs from the app's editor. A line is a G-code command for a device (`G01 X10 Y20 Z-400 F100`), a statement of the language (`IF`, `WHILE`, `#Name = …`) or a comment after `;`. Variables begin with `#`; `[expression]` puts a value into a command (`G01 Z[#SafeZ]`). Lengths are millimetres in the robot's frame (Z is negative below the robot), speeds mm/s.

The commands at the end are those of a Delta X 3. A Delta X 2 and a Delta X S take the same moves; the app's editor checks a program against the robot it runs on. *End effectors* at the very end gives the lines that switch the tool of each robot.

## Expressions

Operators, lowest precedence first: `OR` `||`, `XOR` `^^`, `AND` `&&`, comparisons (`==` `!=` `<=` `>=` `<` `>`, or `EQ` `NE` `LE` `GE` `LT` `GT`), `+` `-`, `*` `/` `%`, `^` (power, right associative). Word operators need spaces around them. Parentheses group. Division is not rounded (`7 / 2` is 3.5); dividing by zero stops the program. A condition is true when it is not 0. A taught point `Pick` reads as `#Pick.X`, `#Pick.Y`, `#Pick.Z`.

A built-in call stands on a line of its own and is written either way: `assert(#A > 0, "…")` or `M98 Passert(#A > 0, "…")`.

## Keywords

### IF

`IF condition [THEN statement]`

Run the following block when the condition is true (not 0). With THEN, run one statement on the same line.

```gscript
IF #Count > 0
    logMessage("Part found")
ENDIF
```

### THEN

`IF condition THEN statement`

Separates the condition of an IF or ELIF from a statement on the same line.

```gscript
IF #Count >= 10 THEN #Done = 1
```

### ELIF

`ELIF condition [THEN statement]`

Another condition, checked only when the IF and earlier ELIF conditions were false.

```gscript
IF #Type == 0
    #Bin = 1
ELIF #Type == 1
    #Bin = 2
ENDIF
```

### ELSE

`ELSE [statement]`

The block that runs when no IF or ELIF condition was true.

```gscript
IF #Ready == 1
    G01 Z-300
ELSE
    logMessage("Not ready")
ENDIF
```

### ENDIF

`ENDIF`

Ends an IF block.

```gscript
IF #A > #B
    #Max = #A
ENDIF
```

### FOR

`FOR #counter = start TO limit [STEP step]`

Repeat a block while the counter goes from start to limit (both included).

```gscript
FOR #Index = 1 TO 3
    logMessage(#Index)
ENDFOR
```

### EACH

`FOR EACH #item IN #List`

Repeat a block for every element of a list (#List.0, #List.1, …) that has an X value. #item is the number of the element, from 0; its values are #item_current_X, _Y, _Z. Any element is read with a counter as #List.#Index.X.

```gscript
FOR EACH #Part IN #Parts
    logMessage(#Part_current_X)
ENDFOR
```

### IN

`FOR EACH #item IN #List`

Names the list of a FOR EACH loop.

```gscript
FOR EACH #Part IN #Parts
    #Sum = #Sum + #Part_current_X
ENDFOR
```

### TO

`FOR #counter = start TO limit`

Gives the last value of a FOR counter.

```gscript
FOR #Row = 0 TO (#Rows - 1)
    #Total = #Total + #Row
ENDFOR
```

### STEP

`FOR #counter = start TO limit STEP step`

The amount added to a FOR counter after each pass. May be negative, never 0.

```gscript
FOR #Z = -300 TO -340 STEP -10
    G01 Z[#Z]
ENDFOR
```

### ENDFOR

`ENDFOR`

Ends a FOR block.

```gscript
FOR #I = 1 TO 3
    #Sum = #Sum + #I
ENDFOR
```

### WHILE

`WHILE condition`

Repeat a block as long as the condition is true.

```gscript
#Count = 0
WHILE #Count < 3
    #Count = #Count + 1
ENDWHILE
```

### ENDWHILE

`ENDWHILE`

Ends a WHILE block.

```gscript
WHILE #Busy == 1
    delay(50)
ENDWHILE
```

### BREAK

`BREAK`

Leave the innermost FOR or WHILE loop.

```gscript
WHILE 1 == 1
    IF #Stop == 1 THEN BREAK
    delay(100)
ENDWHILE
```

### CONTINUE

`CONTINUE`

Skip the rest of this pass of the innermost FOR or WHILE loop.

```gscript
FOR #I = 1 TO 5
    IF #I == 3 THEN CONTINUE
    logMessage(#I)
ENDFOR
```

### SWITCH

`SWITCH value`

Run the CASE whose value equals the given value, or DEFAULT. Cases do not fall through.

```gscript
SWITCH #Type
CASE 1
    #Bin = 10
CASE 2
    #Bin = 20
DEFAULT
    #Bin = 0
ENDSWITCH
```

### CASE

`CASE value`

One branch of a SWITCH.

```gscript
SWITCH #Color
CASE "red"
    #Bin = 1
ENDSWITCH
```

### DEFAULT

`DEFAULT`

The SWITCH branch that runs when no CASE matches.

```gscript
SWITCH #Type
CASE 1
    #Bin = 10
DEFAULT
    #Bin = 0
ENDSWITCH
```

### ENDSWITCH

`ENDSWITCH`

Ends a SWITCH block.

```gscript
SWITCH #Type
CASE 1
    #Bin = 10
ENDSWITCH
```

### FUNCTION

`FUNCTION Name(parameter, ...)`

Define a function. Call it on a line of its own (also after IF ... THEN): Name(arguments), or #Result = #Name(arguments) to keep the value of its RETURN. Then use #Result in conditions and calculations: a function cannot be called inside an expression (IF Name(...), assert(Name(...), ...), #A = #Name(...) + 1, G01 X[Name(...)]), and the checker reports that (GS1412). In an expression, a math function of the same name keeps its math meaning.

```gscript
FUNCTION Sum(limit)
    LOCAL #total = 0
    FOR #i = 1 TO #limit
        #total = #total + #i
    ENDFOR
    RETURN #total
ENDFUNCTION
#Total = #Sum(4)
IF #Total > 5 THEN logMessage(#Total)
```

### ENDFUNCTION

`ENDFUNCTION`

Ends a FUNCTION definition.

```gscript
FUNCTION Open()
    M03
ENDFUNCTION
```

### RETURN

`RETURN [value]`

Leave the running function, optionally giving a value back to the caller.

```gscript
FUNCTION Double(value)
    RETURN #value * 2
ENDFUNCTION
```

### LOCAL

`LOCAL #name [= value]`

Declare a variable that exists only inside the running function.

```gscript
FUNCTION Area(w, h)
    LOCAL #result = #w * #h
    RETURN #result
ENDFUNCTION
```

### LABEL

`LABEL name`

Mark a line as the target of JUMP.

```gscript
LABEL LOOP
G01 X10
G01 X0
JUMP LOOP
```

### JUMP

`JUMP name`

Continue at the line after a LABEL in the same block.

```gscript
LABEL RETRY
#Tries = #Tries + 1
IF #Tries < 3 THEN JUMP RETRY
```

### GOTO

`GOTO lineNumber`

Continue at the line numbered N<lineNumber> in the same block.

```gscript
N100 #Counter = #Counter + 1
IF [#Counter < 9] THEN GOTO 100
```

### SELECT

`SELECT deviceId`

Make a device the target of the lines without a device prefix that follow, and the default of its family. A line with a device prefix (conveyor0 M311 50) does the same: plain G-code after it goes to that device until another prefix or SELECT, so write SELECT robot0 (or robot0 G01 ...) to send moves to the robot again. M-codes of a family go to that family's default: M310-M315 conveyor, M316-M319 and M422 encoder, M320-M323 slider.

```gscript
conveyor0 M311 50
SELECT robot0
G28
```

### MOVE

`MOVE #Point [XYZ] [F<feed>]`

Move in a straight line to a named point in G90. Elbot uses the taught tool orientation when W, U and V are all present. Add XYZ to keep the current orientation for this move. In G91 the coordinates are relative offsets.

```gscript
MOVE #A0 XYZ F100
```

### SYNC

`SYNC [robotId] (vx, vy, vz) [AT t] | SYNC [robotId] OFF`

Make a robot follow a conveyor that moves at (vx, vy, vz) mm/s. From this line on, the coordinates of the moves are on the object the belt carries, as it lay when SYNC ran, and F is the speed along the object; G02/G03 and G04 stay on the object too. With AT t the coordinates are where the object lay at moment t instead: give a vision part's #VisionItems.P.Time to pick it where the picture saw it. SYNC OFF ends it (the app does it when the program ends). Without a robot named, SYNC goes to the robot the program's moves go to. Jog, Go to and G91 wait for SYNC OFF; Home and STOP end it.

```gscript
SYNC (0, 120, 0)
G01 X10 Y0 Z-300 F50
SYNC OFF
```

### PATH

`PATH BEGIN [F<mm/s>] [A<mm/s²>] [OUT D<output> [T1] [S<ms>] [E<ms>]] … PATH END`

On a six-joint arm: the moves written between PATH BEGIN and PATH END (G01, G02 and G03, a move on each line; loops and variables may write them) go to the robot as one path that it plays without stopping at their points, as a glue bead along a contour needs. The tip keeps to the lines and arcs, slows down on sharp corners and stops where the path turns back. F is the speed along the path and A its acceleration, for this path only; OUT D2 S200 E100 switches output D2 on 200 ms before the arm starts and off 100 ms after it stops. Every move is checked from where the one before it ends, before anything moves; in a work frame they are written in it. Only moves go inside, without F; a path holds at most 5000 moves and about a minute of motion. The robot receives it as one line, PATH F40 | G01 … | G01 …, which the console takes as well.

```gscript
G01 X0 Y600 Z400 W180 U0 V0 F100
PATH BEGIN F40 OUT D2 S200 E100
G01 X80
G01 Y650
G03 X60 Y670 I-20 J0
G01 X0
G01 Y600
PATH END
```

### M98

`M98 P<name>[(arguments)]`

Call a built-in primitive or a subprogram defined by an O<name> line.

```gscript
M98 P2000
M98 Pdelay(500)
O2000
G01 Z-300
M99
```

### M99

`M99`

Return from a subprogram. The last top-level M99 after O<name> ends its definition.

```gscript
O2000
G01 Z-320
G01 Z-300
M99
```

### #io0.Signal

`#<io device>.<signal>`

The value of a signal of a PLC or I/O module, as last read (bits are 0 or 1). It has no value while the device is not connected: a condition on it stops the program.

```gscript
waitUntil(#io0.PartReady == 1, 60000)
```

### io0 Signal=value

`<io device> <signal>=<value>`

Write a signal of a PLC or I/O module and wait until the device has it. The value may be an expression in brackets. A signal that is read only stops the program.

```gscript
io0 Picked=1
io0 Made=[#made]
```

### #device0.Text

`#<text device>.Text | .Value | .Count`

The last line a text device sent by itself (a barcode reader, a scale): the line, the first number in it, and how many lines have come since it connected.

```gscript
#n = #device0.Count
waitUntil(#device0.Count > #n, 10000)
#code = #device0.Text
```

### #robot0.I0

`#<robot>.I<n> | .A<n>`

A digital or analog input of a robot, as last read (M07) or reported by the robot.

```gscript
M07 I0
IF #robot0.I0 == 1 THEN logMessage("part there")
```

### #PLC.In0

`#PLC.In<0-15> | #PLC.InWord<0-15> | #PLC.Out<0-15> | #PLC.OutWord<0-15>`

Free bits and words of the PLC door: the PLC writes In and InWord, the program writes Out and OutWord for the PLC to read.

```gscript
#PLC.Out0 = 1
waitUntil(#PLC.In0 == 1, 60000)
```

## Functions

### abs

`#abs(value)`

Absolute value.

```gscript
#Error = #abs(#Target - #Actual)
```

### atan

`#atan(value)`

Arc tangent, in degrees.

```gscript
#Angle = #atan(1)
```

### atan2

`#atan2(y, x)`

Angle of the point (x, y), in degrees.

```gscript
#Angle = #atan2(#DY, #DX)
```

### ceil

`#ceil(value)`

Smallest whole number not below the value.

```gscript
#Trips = #ceil(#Parts / 6)
```

### cloudPointAddCalibration

`#cloudPointAddCalibration(imageX, imageY, imageZ, realX, realY, realZ[, confidence[, label]])`

Add a calibration point that pairs a camera position with a robot position. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointAddCalibration(#Camera.X, #Camera.Y, 0, #robot0.X, #robot0.Y, #robot0.Z)
```

### cloudPointBuildGrid

`#cloudPointBuildGrid([resolution])`

Build the interpolation grid from the calibration points. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointBuildGrid()
```

### cloudPointClear

`#cloudPointClear()`

Remove all calibration points. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointClear()
```

### cloudPointExport

`#cloudPointExport([variableName])`

Copy the calibration points into variables. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointExport()
```

### cloudPointGetConfidence

`#cloudPointGetConfidence(imageX, imageY, imageZ[, method])`

Confidence (0 to 1) of the mapping at a camera position. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointGetConfidence(#Camera.X, #Camera.Y, 0)
```

### cloudPointGetCount

`#cloudPointGetCount()`

Number of calibration points. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointGetCount()
```

### cloudPointGetError

`#cloudPointGetError(imageX, imageY, imageZ[, method])`

Estimated mapping error at a camera position. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointGetError(#Camera.X, #Camera.Y, 0)
```

### cloudPointGetImageX

`#cloudPointGetImageX(index)`

Camera X of a calibration point. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointGetImageX(0)
```

### cloudPointGetImageY

`#cloudPointGetImageY(index)`

Camera Y of a calibration point. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointGetImageY(0)
```

### cloudPointGetImageZ

`#cloudPointGetImageZ(index)`

Camera Z of a calibration point. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointGetImageZ(0)
```

### cloudPointGetPointConfidence

`#cloudPointGetPointConfidence(index)`

Confidence of a calibration point. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointGetPointConfidence(0)
```

### cloudPointGetPointError

`#cloudPointGetPointError(index)`

Error of a calibration point. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointGetPointError(0)
```

### cloudPointGetRealX

`#cloudPointGetRealX(index)`

Robot X of a calibration point. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointGetRealX(0)
```

### cloudPointGetRealY

`#cloudPointGetRealY(index)`

Robot Y of a calibration point. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointGetRealY(0)
```

### cloudPointGetRealZ

`#cloudPointGetRealZ(index)`

Robot Z of a calibration point. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointGetRealZ(0)
```

### cloudPointImport

`#cloudPointImport([variableName])`

Read calibration points from variables. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointImport()
```

### cloudPointIsValid

`#cloudPointIsValid()`

1 when the mapping can be used, else 0. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointIsValid()
```

### cloudPointLoad

`#cloudPointLoad([fileName])`

Load calibration points from a file. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointLoad()
```

### cloudPointRemove

`#cloudPointRemove(index)`

Remove one calibration point. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointRemove(0)
```

### cloudPointSave

`#cloudPointSave([fileName])`

Save the calibration points to a file. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointSave()
```

### cloudPointTransformX

`#cloudPointTransformX(imageX, imageY, imageZ[, method])`

Robot X for a camera position. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointTransformX(#Camera.X, #Camera.Y, 0)
```

### cloudPointTransformY

`#cloudPointTransformY(imageX, imageY, imageZ[, method])`

Robot Y for a camera position. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointTransformY(#Camera.X, #Camera.Y, 0)
```

### cloudPointTransformZ

`#cloudPointTransformZ(imageX, imageY, imageZ[, method])`

Robot Z for a camera position. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointTransformZ(#Camera.X, #Camera.Y, 0)
```

### cloudPointUpdate

`#cloudPointUpdate(index, imageX, imageY, imageZ, realX, realY, realZ[, confidence])`

Replace one calibration point. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointUpdate(0, #Camera.X, #Camera.Y, 0, #robot0.X, #robot0.Y, #robot0.Z)
```

### cloudPointValidate

`#cloudPointValidate([validationRatio])`

Check the mapping against a share of its own points; returns the error. Needs a feature that is not part of this version.

```gscript
#Value = #cloudPointValidate()
```

### cos

`#cos(degrees)`

Cosine of an angle in degrees.

```gscript
#X = 50 * #cos(30)
```

### exp

`#exp(value)`

e raised to a power.

```gscript
#Gain = #exp(-#T / 10)
```

### floor

`#floor(value)`

Largest whole number not above the value.

```gscript
#Row = #floor(#Index / 4)
```

### GetObjectInArea

`#GetObjectInArea(t, X_MIN=minimum, X_MAX=maximum)`

The older way to ask which parts lie between two X (or Y_MIN, Y_MAX) limits: the answer has .Count and .0.UID, .0.X, .0.Y … like objectsInArea, which new programs use. It reserves nothing. t is a vision job: its name in quotes, or its number (0 is the first job in the Vision panel).

```gscript
#Zone = #GetObjectInArea(0, X_MIN=-100, X_MAX=100)
logMessage(#Zone.Count)
```

### log

`#log(value)`

Natural logarithm.

```gscript
#L = #log(#Ratio)
```

### log10

`#log10(value)`

Base-10 logarithm.

```gscript
#Digits = #floor(#log10(#Value)) + 1
```

### Map

`#Matrix.Map(x, y)`

Transform a point with a matrix variable ("m11,m12,m21,m22,dx,dy" or a 3x3 matrix). The result is a point with .X and .Y.

```gscript
#Pick = #CameraToRobot.Map(#Target.X, #Target.Y)
```

### max

`#max(a, b)`

The larger of two values.

```gscript
#Y = #max(-100, #min(100, #Target))
```

### min

`#min(a, b)`

The smaller of two values.

```gscript
#Z = #min(-300, #TaughtZ)
```

### pow

`#pow(base, exponent)`

Base raised to a power.

```gscript
#Area = #pow(#Side, 2)
```

### round

`#round(value)`

Nearest whole number (halves away from zero).

```gscript
#Count = #round(#Length / 25)
```

### sin

`#sin(degrees)`

Sine of an angle in degrees.

```gscript
#Y = 50 * #sin(30)
```

### sqrt

`#sqrt(value)`

Square root.

```gscript
#Length = #sqrt(#DX * #DX + #DY * #DY)
```

### tan

`#tan(degrees)`

Tangent of an angle in degrees.

```gscript
#Slope = #tan(45)
```

## Built-in calls

### addCarton

`addCarton(t, #seen, #places[, type])`

Put the places of a carton the sensor saw (#seen from waitSensor) on job t's list, where the belt has carried them since: one place per point of #places, a tray taught with a carton standing where the sensor saw it (its front at the sensor), in the coordinates of the job (a job without a camera: the project's first robot). The places are claimed like parts (claimObject, completeObject). The list counts the cartons: #<list>.Cartons.Seen, .Full, .Short (gone out of every robot's reach with places still empty), .Open, and .Last (.Id, .Full, .Places, .Empty) for the last that ended.

```gscript
addCarton("Cartons", #Seen, #Box)
claimObject("Cartons", #S, "robot0", -300, 300, -300, 300)
```

### addObject

`addObject(list, type, x, y, z, width, length, angle)`

Put a part into a list by hand, ready to be claimed: into the vision job that publishes that list (it then rides with the job's belt), or into a list of its own, which claimObject("list", …) reads. For trying a program without a camera, or for parts another program found.

```gscript
addObject("Bin", 0, 10, 20, -300, 20, 20, 0)
claimObject("Bin", #P, "robot0", -100, 100, -100, 100)
```

### assert

`M98 Passert(condition[, message])`

Stop the program with the message when the condition is false. #Checked in it is this program's own check: a person ticks it next to Run.

```gscript
M98 Passert(#SafeZ > #PickZ, "Unsafe Z configuration")
```

### captureAndDetect

`captureAndDetect(t)`

Take a picture with a vision job and bring the table of its parts up to date: each part gets a number (UID) it keeps while the belt carries it, and may be claimed once two pictures in a row have shown it. The table shows as #<list>.Count, #<list>.0.X, .Y, .A, .UID, .Type, .State … (the job's list name) and #Tracking.<n>.State, .LastCommittedFrameId …. Run it in a loop, in one program only. A job set to take its pictures every so many mm of belt waits for the belt to run that far; one set to take them when a sensor fires takes in every picture since the last call (it waits up to 0.2 s for one). A picture taken while the belt's encoder said nothing (its reports came late) is left out and counted in #Tracking.<n>.FramesSkipped; the program stops only when the encoder stops reporting. t is a vision job: its name in quotes, or its number (0 is the first job in the Vision panel).

```gscript
LABEL LOOK
captureAndDetect("Belt practice")
delay(20)
JUMP LOOK
```

### captureCamera

`captureCamera`

Take one picture for the tracking this program used last (tracking 0 when none yet): the same as captureAndDetect.

```gscript
captureCamera
```

### claimObject

`claimObject(t, #result, "owner", minX, maxX, minY, maxY[, type[, leaseMs[, which]]])`

Give one part inside the area to an owner (one name per robot): the part furthest along the belt that nobody holds. #result.Found is 1 when there is one, with .UID, .X, .Y, .A, .Directed (1 for a measured 360-degree direction), .Type, .Time (now) and .Belt (the belt velocity): SYNC #result.Belt AT #result.Time follows it. Two programs never get the same part. The claim lasts leaseMs (30 s when not given); asking again renews it. #result.Status says why nothing is given (VISION_STALE: no picture for 2 s). type -1 or left out: any kind. On a moving belt a part the robot would not get to and take before it leaves its reach (from where its tool is, its speed and the belt's) is left for a robot further on, so the area can be the robot's whole reach. which: "good" (default) gives parts that passed or have no checks, "failed" the others, "any" both. t is a vision job: its name in quotes, or its number (0 is the first job in the Vision panel).

```gscript
claimObject("Belt practice", #P, "robot0", -60, 40, -70, 70)
IF #P.Found == 1
    SYNC #P.Belt AT #P.Time
    G01 X[#P.X] Y[#P.Y] Z-300
    SYNC OFF
    completeObject("Belt practice", #P.UID, "robot0")
ENDIF
```

### clearObjects

`clearObjects(list)`

Take every part out of a list. On a belt with a sensor, the moments it switched that no program has had yet are forgotten too: a line started afresh with it does not get the cartons that passed while nothing ran.

```gscript
clearObjects("Bin")
```

### completeObject

`completeObject(t, uid, "owner")`

The claimed part was picked: nobody is given it again. On a belt it stays in the list as PICKED until it has ridden away. The program stops with an error when the owner does not hold the part (its claim ran out).

```gscript
completeObject(0, #P.UID, "robot0")
```

### delay

`M98 Pdelay(milliseconds)`

Pause the program without sending anything to a device.

```gscript
M98 Pdelay(500)
```

### deleteFirstObject

`deleteFirstObject`

Take the first part out of the list this program used last.

```gscript
deleteFirstObject
```

### deleteObject

`deleteObject(index)`

Take one part out of the list this program used last, by its place in the list (from 0).

```gscript
deleteObject(0)
```

### detect

`detect("job", "list")`

Take a picture with a vision job and store the parts found, in robot coordinates, as #VisionLists.<list>: .Count, then .0.X, .0.Y, .0.A (angle; for a part found by its shape, its direction over a whole turn when it has one), .0.Type, .0.Label … for each part in pick order. A part whose kind is checked also has .Pass (1 passed, 0 failed), .Failed (the names of the checks it failed) and .Checks.<name> (each value measured); a printed code read has .Text (what it says) and .Code (QR, DataMatrix, Code128, EAN13, UPCA or Code39). Without "list" the job's own list name is used. "job" may be a role the products name (operator setup): the job of the product chosen now. On a job whose parts ride a conveyor, only parts no earlier picture listed are given, each with .Time (when the picture was taken) and .Belt (the belt velocity) for SYNC … AT.

```gscript
detect("Practice", "Parts")
#n = #VisionLists.Parts.Count
```

### logMessage

`M98 PlogMessage(message)`

Print a message or a value to the program output.

```gscript
M98 PlogMessage("Part found")
```

### logPart

`logPart("item")`

Write part #VisionItems.<item> down in the production journal of the run: its kind, pass or fail and the checks it failed, the code's text, each value measured, where it was (and the picture of a failed part, when its job keeps them). Call it once for each part the program is done with. A program started from the editor is a test: nothing is written.

```gscript
readDetection("Plates", 0, "P")
logPart("P")
```

### objectsInArea

`objectsInArea(t, #result, minX, maxX, minY, maxY[, type[, which]])`

List the parts inside an area that could be claimed now: #result.Count, #result.0.UID, .X, .Y …. It reserves nothing; use claimObject to take one. which: "good" (default) gives parts that passed or have no checks, "failed" the others, "any" both.

```gscript
objectsInArea(0, #Zone, -100, 100, -60, 60)
logMessage(#Zone.Count)
```

### pauseCamera

`pauseCamera`

Kept so that programs of Delta X Software 2 run: it does nothing. Here the camera only takes a picture when a program asks (captureAndDetect).

```gscript
pauseCamera
```

### practiceFeed

`practiceFeed(["keep"])`

Refill the virtual feeder with three scattered bars and clear the output tray. Pass keep as a string to retain placed parts. Requires the simulated four-axis D600 and the Practice table. No hardware output.

```gscript
practiceFeed()
delay(500)
detect("Practice", "Parts")
```

### readDetection

`readDetection("list", index, "item"[, "own"])`

Copy part number index (from 0) of a detect list to #VisionItems.<item>: .Found is 1 when there is such a part, then .X, .Y, .A, .W, .L, .Type, .Label, .Confidence (and .Z, the top of a part in a bin; .Time, .Belt on a conveyor). Positions are in the coordinates of the robot the camera was first calibrated with; when another robot takes the parts, add "own": they are then in the coordinates of the robot the program moves (calibrate the camera with it too).

```gscript
readDetection("Parts", #i, "P")
G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]
```

### releaseObject

`releaseObject(t, uid, "owner")`

Give a claimed part back, not picked: another owner may take it. The program stops with an error when the owner does not hold the part.

```gscript
releaseObject(0, #P.UID, "robot0")
```

### removeObject

`removeObject(t, uid, "owner")`

Like completeObject, and the part also leaves the list programs see.

```gscript
removeObject(0, #P.UID, "robot0")
```

### resumeCamera

`resumeCamera`

Kept so that programs of Delta X Software 2 run: it does nothing. Take pictures with captureAndDetect in a loop.

```gscript
resumeCamera
```

### selectProduct

`selectProduct(product)`

Choose the product the cell makes: its name, its code (set in the operator setup) or its number (from 1). From then on a Vision job asked for by a role of the products (detect("Top camera")) is the new product's. While the cell runs, only a product that runs the same programs can be chosen: the run ends as a changeover and the next one goes on.

```gscript
detect("Tray code", "Codes")
readDetection("Codes", 0, "C")
IF #VisionItems.C.Found == 1
  selectProduct(#VisionItems.C.Text)
ENDIF
detect("Parts camera", "Parts")
```

### send

`M98 Psend(deviceId, command[, responseVariable[, timeoutMs]])`

Send one command to a device, wait for it to finish and optionally store the reply.

```gscript
M98 Psend(robot0, "Position", #Reply, 3000)
```

### sendGcode

`M98 PsendGcode(deviceId, command[, responseVariable[, timeoutMs]])`

Same as send: send one G-code line to a device and wait for it to finish.

```gscript
M98 PsendGcode(device0, "M42 P1", #Reply, 1000)
```

### setObjectOffset

`setObjectOffset(t, uid, "owner", dx, dy, dz[, angle])`

Shift where a claimed part is picked (mm, and degrees): every later position of that part has the shift added. Only its holder may.

```gscript
setObjectOffset(0, #P.UID, "robot0", 0, 5, 0)
```

### stopSyncConveyor

`M98 PstopSyncConveyor`

Legacy flag, accepted for old programs. It has no effect.

```gscript
M98 PstopSyncConveyor
```

### syncConveyor

`M98 PsyncConveyor`

Legacy flag, accepted for old programs. It has no effect.

```gscript
M98 PsyncConveyor
```

### syncDelay

`M98 PsyncDelay(robotId, milliseconds)`

Make a robot dwell while it keeps following the conveyor.

```gscript
M98 PsyncDelay(robot0, 200)
```

### updateTracking

`updateTracking(t)`

Write the list variables again with where the parts are now (#<list>.0.X … and #<list>.Time). The parts ride with the belt between pictures whether this is called or not.

```gscript
updateTracking(0)
#x = #BeltParts.0.X
```

### useFrame

`useFrame(["frame"])`

On a six-joint arm: the moves after it are in this work frame (Control → Work frames: taught by three points on a jig or a pallet): X Y Z from its origin along its axes, W U V turned with it. When the jig moves, teach the frame's three points again and the program goes on hitting the same spots on it. useFrame() without a name goes back to the robot's own coordinates. Positions read stay in the robot's own coordinates.

```gscript
useFrame("Pallet")
G01 X0 Y0 Z50 W180 U0 V0
useFrame()
```

### useTool

`useTool("tool")`

On a six-joint arm: from here on the robot carries this tool of its list (Control → Obstacles and tool): the moves after it put that tool's tip where they say, and the position read is of its tip. The choice is kept as the robot's setting, as if made in the Control panel. Change the tool where the robot stands still and nothing is held by a conveyor.

```gscript
useTool("Gun")
G01 X300 Y600 Z200 W180 U0 V0
```

### waitForPart

`waitForPart("item", "X" | "Y", from[, to])`

On a conveyor: wait until part #VisionItems.<item> has ridden to `from` along robot X or Y (by the belt encoder when the job has one), then put where it is now into its X, Y and Time. #VisionItems.<item>.Missed becomes 1 when it is already past `to`: too late to pick.

```gscript
waitForPart("P", "X", -60, 40)
IF #VisionItems.P.Missed == 0
  SYNC #VisionItems.P.Belt AT #VisionItems.P.Time
  G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]
ENDIF
```

### waitSensor

`waitSensor(t, #result[, timeoutMs])`

Wait for the next time the sensor of job t's belt saw something (Vision, step Output, Belt → Sensor). The app keeps every moment the sensor switched and where the belt was then, so a program that comes late misses nothing and places what the sensor saw from that moment, not from when it asked. #result.Found is 1 with .Time and .Travel (the belt's run then), .Count (how often it switched so far) and .Waiting (moments still kept); 0 when the timeout (60 s if not given) passed first. .Status says why the sensor cannot be read.

```gscript
updateTracking("Cartons")
WHILE 1
    waitSensor("Cartons", #Seen, 60000)
    IF #Seen.Found == 1
        addCarton("Cartons", #Seen, #Box)
    ENDIF
ENDWHILE
```

### waitUntil

`M98 PwaitUntil(condition, timeoutMs[, pollMs[, message]])`

Wait until the condition becomes true; stop the program when the timeout passes first.

```gscript
M98 PwaitUntil(#Vacuum.OK == 1, 500, 10, "Vacuum timeout")
```

## Delta X 3 commands

### Angle

`Angle`

Report the angles of the three arms in degrees.

```gscript
Angle
```

### DeltaState

`DeltaState`

Report the activity state in one word: Free, Running, Wait, Executed, Done, Stop or SendConfirm.

```gscript
DeltaState
```

### Disconnect

`Disconnect`

Tell the robot that the control session ends (it updates its indicator). No reply is documented.

```gscript
Disconnect
```

### Emergency:Pause

`Emergency:Pause`

Interrupt the active path; on this firmware it cannot be continued.

```gscript
Emergency:Pause
```

### Emergency:Reset

`Emergency:Reset`

Restart the controller. The link may drop; reconnect and home afterwards.

```gscript
Emergency:Reset
```

### Emergency:Resume

`Emergency:Resume`

Leave the software stop or pause state so commands run again. It does not continue the interrupted path, and commands still queued in the robot may run.

```gscript
Emergency:Resume
```

### Emergency:Stop

`Emergency:Stop`

Interrupt the current move at once. Commands already queued in the robot are not cleared. Home the robot afterwards.

```gscript
Emergency:Stop
```

### FEEDBACK:

`FEEDBACK:<text>`

Change the text the robot sends when a command completes (1 to 24 characters, saved at once). The app expects the text set in the profile, so changing it makes commands time out.

```gscript
FEEDBACK:Ok
```

### FirmwareVersion

`FirmwareVersion`

Legacy query: report the firmware version as FirmwareVersion:<version>.

```gscript
FirmwareVersion
```

### G01

`G01 [X<mm>] [Y<mm>] [Z<mm>] [W<deg>] [U<deg>] [F<mm/s>] [A<mm/s2>] [J<mm/s3>] [S<mm/s>] [E<mm/s>]`

Linear move. F, A, J, S and E stay in effect for later moves; a line with only those words sets them without moving. G00 is the same command.

```gscript
G01 X0 Y0 Z-360 F100 A1000 J10000 S0 E0
```

### G02

`G02 I<mm> J<mm> [X<mm>] [Y<mm>] [W<deg>] [U<deg>] [F<mm/s>] [A<mm/s2>] [S<mm/s>] [E<mm/s>]`

Arc in the XY plane; I and J are the offsets from the start to the centre and are both required. On this firmware G02 turns counter-clockwise and G03 clockwise.

```gscript
G02 X0 Y50 I-50 J0
```

### G04

`G04 P<ms>`

Wait for P milliseconds.

```gscript
G04 P500
```

### G06

`G06 [X<deg>] [Y<deg>] [Z<deg>] [F<mm/s>] [A<mm/s2>] [J<mm/s3>] [S<mm/s>] [E<mm/s>]`

Joint move: X, Y and Z are the angles of arm 1, 2 and 3 in degrees.

```gscript
G06 X10 Y10 Z10
```

### G28

`G28`

Home the three arms on their sensors; W and U go to their home angles. Needed before the first XYZ move.

```gscript
G28
```

### G90

`G90`

Absolute coordinates.

```gscript
G90
```

### G91

`G91`

Relative coordinates: each move is an offset from the last position.

```gscript
G91
```

### G93

`G93`

Report the tool position as x,y,z in base coordinates. Needs G28 first.

```gscript
G93
```

### HTs

`HTs`

Report the three home sensors as three digits.

```gscript
HTs
```

### IMEI

`IMEI`

Report the robot's serial identity.

```gscript
IMEI
```

### Infor

`Infor`

Report the maker, main board version, firmware version and model on four lines.

```gscript
Infor
```

### IsDelta

`IsDelta`

Ask whether a Delta robot is on this port; it answers YesDelta.

```gscript
IsDelta
```

### M03

`M03 D<0-4> | M03 P<0-1> W<0-255> | M03 S<0-100>`

Switch on a digital output (D4 is the selected end effector), set a PWM output on the 8-bit scale, or drive the end effector (gripper: S0 open to S100 closed).

```gscript
M03 D0
```

### M04

`M04 D<0-4> | M04 P<0-1> W<0-65535> | M04 S<0-100>`

Same as M03, with the PWM value on the 16-bit scale.

```gscript
M04 P1 W32768
```

### M05

`M05 | M05 D<0-4> | M05 P<0-1>`

Switch off the selected end effector (no word), a digital output or a PWM output.

```gscript
M05 D0
```

### M07

`M07 I<0-3>... | M07 A<0-1>...`

Read inputs: one reply line per input, I<n> V<0|1> for digital and A<n> V<0-1023> for analog.

```gscript
M07 I0 I3
```

### M08

`M08 I<0-3> B<0|1> | M08 A<0-1> C<period>`

Automatic input reports: digital inputs on change (B1 on, B0 off), analog inputs every C/10 ms (C above 50; C0 off).

```gscript
M08 I3 B1
```

### M203

`M203 S<mm/s3>`

Set the jerk for later moves (1 to 10000000).

```gscript
M203 S550000
```

### M204

`M204 A<mm/s2>`

Set the acceleration for later moves (1 to 50000).

```gscript
M204 A15000
```

### M205

`M205 S<mm/s>`

Set both the start and the end speed (0 to 20000; the planner keeps them 2 mm/s below the feed).

```gscript
M205 S50
```

### M206

`M206 [X<mm>] [Y<mm>] [Z<mm>]`

Set the working origin in base coordinates; later absolute targets are relative to it. M206 X0 Y0 Z0 returns to base coordinates. Not saved.

```gscript
M206 X20 Y-10 Z-360
```

### M207

`M207 Z<mm>`

Set the lowest permitted Z in base coordinates.

```gscript
M207 Z-420
```

### M210

`M210 [F<mm/s>] [A<mm/s2>] [J<mm/s3>] [S<mm/s>] [E<mm/s>]`

Set the motion parameters for later moves without moving.

```gscript
M210 F1500 A15000 J550000 S50 E50
```

### M220

`M220 [I<0-3>]`

Report settings: I0 (default) motion as F: A: J: S: E:, I1 the W axis, I2 the U axis, I3 the gripper.

```gscript
M220 I0
```

### M360

`M360 E<0-2>`

Select the end effector that M03 S, M03 D4 and M05 act on: 0 vacuum, 1 gripper, 2 pen.

```gscript
M360 E1
```

### M361

`M361 P<mm>`

Set the shortest distance the robot moves (default and minimum 0.1 mm).

```gscript
M361 P0.1
```

### M43

`M43 A<0|1> B<baud>`

Enable or disable UART2 and set its baud rate (both words required). Saved at once; send it over USB.

```gscript
M43 A1 B115200
```

### M44

`M44 A<0|1> B<baud>`

Enable or disable UART3 and set its baud rate (both words required). Saved at once; send it over USB.

```gscript
M44 A1 B115200
```

### M50

`M50 A<0|1>`

Enable or disable the Ethernet port. Saved at once.

```gscript
M50 A1
```

### M500

`M500`

Save the current settings (motion, calibration, geometry, communication) to permanent memory.

```gscript
M500
```

### M501

`M501`

Reset every setting to the factory defaults and save them. Clears the working origin and the XYZ reference. On this firmware M501 and M502 are the other way round from most G-code machines.

```gscript
M501
```

### M502

`M502`

Reload the saved settings. Clears the working origin and the XYZ reference.

```gscript
M502
```

### M51

`M51 B<port>`

Set the TCP server port; the server restarts on it. Saved at once.

```gscript
M51 B8844
```

### M52

`M52 A<n> B<n> C<n> D<n> E<n> F<n>`

Set the MAC address as six decimal bytes. Saved at once.

```gscript
M52 A2 B23 C34 D45 E56 F67
```

### M53

`M53 A<n> B<n> C<n> D<n>`

Set the IP address as four decimal octets. Saved at once.

```gscript
M53 A192 B168 C1 D100
```

### M54

`M54 A<n> B<n> C<n> D<n>`

Set the DNS address. Saved at once.

```gscript
M54 A192 B168 C1 D1
```

### M55

`M55 A<n> B<n> C<n> D<n>`

Set the gateway address. Saved at once.

```gscript
M55 A192 B168 C1 D1
```

### M56

`M56 A<n> B<n> C<n> D<n>`

Set the subnet mask. Saved at once.

```gscript
M56 A255 B255 C255 D0
```

### M57

`M57`

Report the configured IP address (Ethernet must be enabled).

```gscript
M57
```

### M58

`M58`

Report all Ethernet settings on one line.

```gscript
M58
```

### M60

`M60 [P<max deg>] [Q<min deg>] [H<home deg>] [A<min pulse us>] [B<max pulse us>]`

Configure the W axis: angle limits, home angle and servo pulse widths. Saved at once.

```gscript
M60 P180 Q0 H90 A500 B2500
```

### M61

`M61 [P<max deg>] [Q<min deg>] [H<home deg>] [A<min pulse us>] [B<max pulse us>]`

Configure the U axis: angle limits, home angle and servo pulse widths. Saved at once.

```gscript
M61 P180 Q0 H90 A500 B2500
```

### M62

`M62 [P<max deg>] [Q<min deg>] [H<home deg>]`

Configure the gripper range used by M03 S0 to S100. Saved at once.

```gscript
M62 P100 Q0 H50
```

### M84

`M84`

Motors off. The XYZ reference is lost: home with G28 before the next move.

```gscript
M84
```

### M85

`M85`

Motors on. After M84 the robot still needs G28.

```gscript
M85
```

### M9

`M9 A<0-1>`

Stop the automatic reports of an analog input.

```gscript
M9 A1
```

### Position

`Position`

Report the tool position as x,y,z in base coordinates. Needs G28 first.

```gscript
Position
```

### PositionOffset

`PositionOffset`

Report the tool position relative to the working origin set with M206.

```gscript
PositionOffset
```

### ROBOTMODEL

`ROBOTMODEL`

Legacy query: report the model as MODEL:<name>.

```gscript
ROBOTMODEL
```

## End effectors

The lines that select and switch the tool of each robot, as the app sends them. Select the tool once near the top of a program, after `G28`; `on` and `off` then act on it. A level (`{value}`) is a number in the range given. Give the tool time to grip or let go before moving (`G04 P300` waits 300 ms).

### Delta X 2

| Tool | Select | On | On at a level | Off |
|---|---|---|---|---|
| vacuum | `M360 E0` | `M03` | – | `M05` |
| gripper | `M360 E1` | `M03` | `M03 S{value}` (0 to 100) | `M05` |
| pen | `M360 E2` | – | – | – |
| laser | `M360 E3` | – | `M03 S{value}` (0 to 255) | `M05` |
| custom | `M360 E5` | `M03` | `M03 S{value}` (0 to 255) | `M05` |

### Delta X 3

| Tool | Select | On | On at a level | Off |
|---|---|---|---|---|
| vacuum | `M360 E0` | `M03 D4` | – | `M05` |
| gripper | `M360 E1` | – | `M03 S{value}` (0 to 100) | `M05` |
| pen | `M360 E2` | – | – | – |

### Delta X S D400

| Tool | Select | On | On at a level | Off |
|---|---|---|---|---|
| vacuum | – | `M03 D0 W1` | – | `M05 D0` |

### Delta X S D600

| Tool | Select | On | On at a level | Off |
|---|---|---|---|---|
| vacuum | – | `M03 D0 W1` | – | `M05 D0` |

### Delta X S D800

| Tool | Select | On | On at a level | Off |
|---|---|---|---|---|
| vacuum | – | `M03 D0 W1` | – | `M05 D0` |

### Elbot

| Tool | Select | On | On at a level | Off |
|---|---|---|---|---|
| vacuum | – | `M03 D0 W1` | – | `M05 D0` |
