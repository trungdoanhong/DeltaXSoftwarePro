# G-code macro programming — reference

## Verdict: PC-software scripting, not firmware macros

The page describes the scripting layer of the Delta X **desktop software's G-code editor**: the script is interpreted by the PC software. The page never says this in one sentence, but its content leaves no other reading:

| Evidence on the page | Why it means "PC side" |
|---|---|
| `#Response` is "the string … sent from the robot to the software" | The interpreter sits where robot replies arrive |
| `#GLOBAL_` variables are visible to "the program of other robots in the project" | A project with several robots exists only in the PC software |
| `#O0_X` … hold objects "detected by the camera"; `M98 PpauseCamera`, `M98 PcaptureCamera` | Camera and object tracking live in the PC software |
| `M98 PsendExternalMCU` sends to a microcontroller "connecting to the software" | Same |
| All four screenshots show a desktop editor (Lock Editor, Save, Format, Color, Auto Numbering, a Variables panel listing `#100`–`#105`) | Same |

Nothing on the page says that any robot or accessory firmware understands `GOTO`, `IF`, `#` variables, `O`/`M98`/`M99` or the `#` math functions.

---

## 1. Source

Read on 2026-12-02 with a browser: full page text, and the four screenshots that carry the examples (`GOTO.png`, `VARIABLES.png`, `subprogram.png`, `subprogram2.png`).

| URL | Page title |
|---|---|
| https://docs.deltaxrobot.com/reference/macro_programming/macro_programming/ | "G-code macro programming" (section: Programming) |

---

## 2. Program structure

| Construct | Syntax | Example | Notes |
|---|---|---|---|
| Sequence number | `N<number>` at the start of a line | `N10 G01 X100 Y-100 Z-300` | Target of `GOTO`. The editor has an "Auto Numbering" option. The page text calls it "the sequence number (N number)" |
| Comment | `;` to end of line | `IF [#100 GE 200] THEN GOTO 15   ;//if #100 >= 200 then GOTO N15` | Only form used in a code sample. One sample line also carries a remark in round brackets; whether `( … )` is a comment form is not stated |

Program from the page's screenshots (used by several rows below):

```text
N10 #100 = 0
N20 O1000
N30 G01 Z-310
N35 G01 X-100
N40 G01 Z-330
N45 G01 Z-310
N50 G01 X100
N55 G01 Z-330
N65 M99
N75 M98 P1000
N85 #100 = #100 + 1
N95 IF [#100 LE 2] THEN GOTO 75
```

---

## 3. Variables

| Kind | Syntax | Example | Notes |
|---|---|---|---|
| Numbered variable | `#<number>` | `#100 = 0` | "Pound sign followed by a number"; number of digits "however many … your controller supports" (no limit given) |
| Named variable | `#<name>` | `#result = #pow(2,3)` | Appears only in examples; naming rules not stated |
| Assignment | `#<var> = <expression>` | `#100 = #100 + 1` | A variable returns the last value assigned |
| Global variable | `#GLOBAL_<name>` | `#GLOBAL_IsRunning` | Readable by the programs of other robots in the same project |
| Substitution into a G-code word | `<letter>[#<var>]` | `G01 X[#O0_X]` | Shown only in this one example |
| Null test | compare with `NULL` | `IF [#O0_X != NULL] THEN G01 X[#O0_X]` | A deleted object's variables are `NULL` |

System variables:

| Variable | Meaning |
|---|---|
| `#X`, `#Y`, `#Z`, `#W`, `#U`, `#V` | Current robot position |
| `#F`, `#A`, `#S`, `#E` | Current robot speed, acceleration, start speed, end speed |
| `#ConveyorSpeed`, `#ConveyorDirection` | Speed and direction of the conveyor |
| `#O0_X`, `#O0_Y`, `#O0_Z`, `#O0_W`, `#O0_H` | Position and size of the first object detected by the camera |
| `#O<id>_X`, `_Y`, `_Z`, `_W`, `_H` | Same for object `<id>`; `<id>` is the order in which the object appeared. `NULL` once the object is deleted |
| `#Response` | Last string sent from the robot to the software |
| `#I<index>` | State of input pin `<index>` |

Example for the last two rows:

```text
G28          robot replies  Ok      ->  #Response = "Ok"
M7 I0        robot replies  I0 V1   ->  #Response = "I0 V1", #I0 = 1
M7 I2        robot replies  I2 V0   ->  #Response = "I2 V0", #I2 = 0
```

---

## 4. Expressions

### Conditional expressions

| Rule | Detail |
|---|---|
| Delimiters | Must be enclosed in square brackets `[` `]` |
| Shape | Two operands and one comparison operator |
| Operands | A `#` variable or a number |
| Spacing | A space is required between the operator and each operand |
| Grouping | Comparisons may be nested in further brackets and joined with `AND`, `OR`, `XOR` |

| Operator | Alias | Meaning |
|---|---|---|
| `EQ` | `==` | equal |
| `NE` | `!=` | not equal |
| `GT` | `>` | greater than |
| `GE` | `>=` | greater than or equal |
| `LT` | `<` | less than |
| `LE` | `<=` | less than or equal |

Example: `[[0 LE #100] AND [#100 LE 1000]]` — true when `#100` is 0 to 1000.

### Arithmetic

Only `+` is shown (`#100 = #100 + 1`). Other operators, precedence and number format are not stated.

### Math functions

Angles are in degrees.

| Function | Result | Example |
|---|---|---|
| `#sin([value])` | sine; argument in degrees | `#sin([value])` |
| `#cos([value])` | cosine; argument in degrees | `#cos([value])` |
| `#tan([value])` | tangent; argument in degrees | `#tan([value])` |
| `#asin([value])` | arc sine; result in degrees | `#asin([value])` |
| `#atan([value])` | arc tangent; result in degrees | `#atan([value])` |
| `#atan2(x, y)` | two-argument arc tangent; result in degrees. Argument order printed as `(x, y)` | `#atan2(x, y)` |
| `#abs([value])` | absolute value | `#abs([value])` |
| `#sqrt([value])` | square root | `#sqrt([value])` |
| `#pow([value1],[value2])` | `value1` raised to `value2` | `#result = #pow(2,3)` gives `#result = 8` |

The page gives a worked example only for `#pow`; the other rows repeat the printed signature.

---

## 5. Control flow

| Construct | Syntax | Example | Behaviour |
|---|---|---|---|
| Unconditional jump | `GOTO <N number>` | `N5 GOTO 15` jumps over `N10` to `N15` (program: `N0 G28` / `N5 GOTO 15` / `N10 G01 X100 Y-100 Z-300` / `N15 M03`) | Execution continues at the line with that sequence number. The section is titled "Jumping Ahead", but the page's own loop example jumps backward (`N95 … GOTO 75`) |
| Conditional | `IF [<conditional expression>] THEN <command>` | `IF [#100 GE 200] THEN GOTO 15` | True: the command after `THEN` runs. False: execution falls through to the next line |
| Loop | No dedicated construct | `N85 #100 = #100 + 1` / `N95 IF [#100 LE 2] THEN GOTO 75` | Built from `IF … THEN GOTO` to an earlier line |

`ELSE`, `ENDIF`, `WHILE`, `FOR` do not appear on the page.

---

## 6. Subprograms

| Construct | Syntax | Example | Notes |
|---|---|---|---|
| Define | `O<number>` … body … `M99` | `N20 O1000` … `N65 M99` (program in section 2) | The number is the subprogram's name. `M99` ends it |
| Call | `M98 P<name>` | `N75 M98 P1000` | |
| Run another G-code file | `M98 F<file_name>` | `M98 Fpick_char` | `pick_char` is the name of a G-code file. Extension and folder not stated |

In the page's example the definition (`N20`–`N65`) sits in the middle of the main flow, between `N10` and the first call at `N75`. The page does not say whether the interpreter skips a definition it meets in sequence.

---

## 7. Built-in functions (called with `M98 P<name>`)

| Call | Effect |
|---|---|
| `M98 PpauseCamera` | Pause reading image frames from the camera |
| `M98 PresumeCamera` | Resume reading the camera |
| `M98 PcaptureCamera` | Capture one frame from the camera |
| `M98 PdeleteFirstObject` | Delete the first element in the container of tracked objects |
| `M98 PclearObjects` | Clear all tracked objects in the container |
| `M98 PsyncConveyor` | Synchronise the robot with the conveyor |
| `M98 PstopSyncConveyor` | Stop synchronising the robot with the conveyor |
| `M98 PsendExternalMCU("<text>")` | Send a string to the external microcontroller connected to the software. Example: `M98 PsendExternalMCU("Hello World")` |

---

## 8. Not stated / unclear

1. Which software and version implements this language; the page names none.
2. Arithmetic operators other than `+`, operator precedence, numeric type, string handling.
3. Initial value of an unassigned variable (the screenshot's Variables panel shows `0` for `#100`–`#105`), variable lifetime, and scope outside `#GLOBAL_`.
4. Case sensitivity of keywords, operators, function names and variable names.
5. What may follow `THEN` (examples show `GOTO` and a `G01` move only).
6. Whether a subprogram definition met in sequence is skipped; nesting and recursion limits; arguments and return values; `M99` outside a subprogram.
7. `GOTO` to a missing sequence number; duplicate sequence numbers; lines without `N`.
8. Exact semantics of `NULL` in arithmetic or in other comparisons.
9. Whether function arguments need the square brackets shown in the signatures: signatures print `#sin([value])`, the only worked example is `#pow(2,3)` without them.
10. When `#Response`, `#I<index>` and the object variables are updated relative to script execution (before the next line, asynchronously, …).
11. What `M98 PsyncConveyor` does in detail, and which conveyor `#ConveyorSpeed` / `#ConveyorDirection` refer to when several exist.
12. Error behaviour for syntax errors.

Inconsistencies on the page:

- The second conditional sample reads `[[0 < #100] AND [#100 > 1000]]` with the remark "True if the value of #100 is 0 to 1000". `#100 > 1000` contradicts the remark; the first sample uses `LE` for the same statement.
- The math list prints `#cos` twice and has no arc cosine.
- `#atan2(x, y)` prints the arguments in the order x, y; whether that is the real order is not stated.
- Heading "Conditional Expresssions" and "variabel" are misspelt on the page (irrelevant to syntax).
