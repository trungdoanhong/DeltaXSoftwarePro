// The mock's GScript reference: keywords, built-in commands, functions and the G/M words of
// each device kind. Text follows the legacy language reference and docs/reference/devices.
// OWNER: ui-program.
import type { DeviceKind, ReferenceItem } from "../../types";

// ── language tables (also used by the mock checker and the toy runner) ──

/** Statement and structure keywords of the language (the legacy analyzer's list). */
export const KEYWORDS = [
  "IF", "THEN", "ELIF", "ELSE", "ENDIF",
  "FOR", "EACH", "IN", "TO", "STEP", "ENDFOR",
  "WHILE", "ENDWHILE", "BREAK", "CONTINUE",
  "SWITCH", "CASE", "DEFAULT", "ENDSWITCH",
  "FUNCTION", "ENDFUNCTION", "RETURN", "LOCAL",
  "LABEL", "JUMP", "GOTO", "SELECT", "SYNC", "PATH", "M98", "M99",
] as const;

/** Word operators usable inside conditions. */
export const WORD_OPERATORS = ["AND", "OR", "XOR", "NOT", "EQ", "NE", "LT", "LE", "GT", "GE"] as const;

export interface PrimitiveSpec {
  /** Lookup key: lower-case, no underscores. */
  key: string;
  /** Name as documented. */
  name: string;
  signature: string;
  summary: string;
  example: string;
  min: number;
  max: number;
  /** Diagnostic code for a wrong argument count (legacy numbering). */
  code: string;
  /** Works in v1 (false: needs vision / tracking, which comes later). */
  available: boolean;
}

function primitive(
  name: string,
  signature: string,
  min: number,
  max: number,
  code: string,
  summary: string,
  example: string,
  available = true,
): PrimitiveSpec {
  return { key: name.toLowerCase(), name, signature, summary, example, min, max, code, available };
}

export const PRIMITIVES: PrimitiveSpec[] = [
  primitive("send", "send(device, command[, replyVariable[, timeoutMs]])", 2, 4, "GS1913",
    "Send one command to a device and wait until the device answers. The answer can be stored in a variable.",
    'send(robot0, "Position", #Pos, 3000)'),
  primitive("sendGcode", "sendGcode(device, command[, replyVariable[, timeoutMs]])", 2, 4, "GS1913",
    "Same as send. Kept for older programs.",
    'sendGcode(robot0, "G28")'),
  primitive("assert", "assert(condition[, message])", 1, 2, "GS1914",
    "Stop the program with the message when the condition is not true. Use it to check things before the robot moves. #Checked in it is this program's own check: a person ticks it next to Run.",
    'assert(#Count > 0, "Nothing to pick")'),
  primitive("waitUntil", "waitUntil(condition, timeoutMs[, pollMs[, message]])", 2, 4, "GS1916",
    "Wait until the condition becomes true. The program stops with the message if it takes longer than the timeout.",
    'waitUntil(#Ready == 1, 5000, 50, "Part did not arrive")'),
  primitive("delay", "delay(milliseconds)", 1, 1, "GS1912",
    "Wait for a time without sending anything to a device. Stop still works while waiting.",
    "delay(500)"),
  primitive("logMessage", "logMessage(message)", 1, 1, "GS1917",
    "Write a line to the Output pane. The message can be text or a value.",
    'logMessage("Row finished")'),
  primitive("practiceFeed", 'practiceFeed(["keep"])', 0, 1, "GS1917",
    "Refill the four-axis D600 simulator with three parts. Pass keep as a string to retain placed parts. No physical output.", "practiceFeed()"),
  primitive("detect", "detect(\"job\"[, \"list\"])", 1, 2, "GS1917",
    "Take a picture with a vision job and store the parts found, in robot coordinates, as #VisionLists.<list>: .Count, then .0.X, .0.Y, .0.A (angle; for a part found by its shape, its direction over a whole turn when it has one), .0.Type, .0.Label … for each part in pick order.",
    'detect("Practice", "Parts")'),
  primitive("readDetection", "readDetection(\"list\", index, \"item\"[, \"own\"])", 3, 4, "GS1917",
    "Copy part number index (from 0) of a detect list to #VisionItems.<item>: .Found is 1 when there is such a part, then .X, .Y, .A, .W, .L, .Type, .Label (and .Z, the top of a part in a bin; .Time, .Belt on a conveyor). \"own\": in the coordinates of the robot the program moves.",
    'readDetection("Parts", #i, "P")'),
  primitive("waitForPart", "waitForPart(\"item\", \"X\" | \"Y\", from[, to])", 3, 4, "GS1917",
    "On a conveyor: wait until part #VisionItems.<item> has ridden to `from` along robot X or Y (by the belt encoder when the job has one), then put where it is now into its X, Y and Time. #VisionItems.<item>.Missed becomes 1 when it is already past `to`: too late to pick.",
    'waitForPart("P", "X", -60, 40)'),
  primitive("logPart", "logPart(\"item\")", 1, 1, "GS1917",
    "Write part #VisionItems.<item> down in the production journal of the run: its kind, pass or fail and the checks it failed, the code's text, each value measured, where it was (and the picture of a failed part, when its job keeps them). Call it once for each part the program is done with. A program started from the editor is a test: nothing is written.",
    'logPart("P")'),
  primitive("selectProduct", "selectProduct(product)", 1, 1, "GS1917",
    "Choose the product the cell makes: its name, its code (set in the operator setup) or its number (from 1). From then on a Vision job asked for by a role of the products (detect(\"Top camera\")) is the new product's. While the cell runs, only a product that runs the same programs can be chosen: the run ends as a changeover and the next one goes on.",
    'selectProduct(#VisionItems.C.Text)'),
  primitive("useTool", "useTool(\"tool\")", 1, 1, "GS1917",
    "On a six-joint arm: from here on the robot carries this tool of its list (Control → Obstacles and tool): the moves after it put that tool's tip where they say, and the position read is of its tip. The choice is kept as the robot's setting, as if made in the Control panel. Change the tool where the robot stands still and nothing is held by a conveyor.",
    'useTool("Gun")'),
  primitive("useFrame", "useFrame([\"frame\"])", 0, 1, "GS1917",
    "On a six-joint arm: the moves after it are in this work frame (Control → Work frames: taught by three points on a jig or a pallet): X Y Z from its origin along its axes, W U V turned with it. When the jig moves, teach the frame's three points again and the program goes on hitting the same spots on it. useFrame() without a name goes back to the robot's own coordinates. Positions read stay in the robot's own coordinates.",
    'useFrame("Pallet")'),
  primitive("syncDelay", "syncDelay(robot, milliseconds)", 2, 2, "GS1912",
    "Wait while the robot keeps following the conveyor.", "syncDelay(robot0, 200)", false),
  primitive("captureAndDetect", "captureAndDetect([trackingId])", 0, 1, "GS1915",
    "Take a camera frame and detect objects.", "captureAndDetect(0)", false),
  primitive("updateTracking", "updateTracking([trackingId])", 0, 1, "GS1915",
    "Update tracked object positions from the encoder.", "updateTracking(0)", false),
  primitive("claimObject", "claimObject(trackingId, result, owner, minX, maxX, minY, maxY[, typeFilter[, leaseMs[, which]]])",
    7, 10, "GS1910", "Reserve one tracked object for this robot. which: \"good\" (default) gives parts that passed or have no checks, \"failed\" the others, \"any\" both.",
    "claimObject(0, #Target, \"robot0\", -100, 100, -100, 100)", false),
  primitive("releaseObject", "releaseObject(trackingId, uid, owner)", 3, 3, "GS1911",
    "Give up an object that was claimed but not picked.", 'releaseObject(0, #Target.UID, "robot0")', false),
  primitive("completeObject", "completeObject(trackingId, uid, owner)", 3, 3, "GS1911",
    "Mark a claimed object as picked.", 'completeObject(0, #Target.UID, "robot0")', false),
  primitive("removeObject", "removeObject(trackingId, uid, owner)", 3, 3, "GS1911",
    "Remove an object from tracking.", 'removeObject(0, #Target.UID, "robot0")', false),
  primitive("getObjectInArea", "#GetObjectInArea(trackingId, X_MIN=…, X_MAX=…)", 1, 5, "GS1917",
    "Older form of objectsInArea.", "#Found = #GetObjectInArea(0, X_MIN=-100, X_MAX=100)", false),
  primitive("objectsInArea", "objectsInArea(trackingId, result, minX, maxX, minY, maxY[, type[, which]])", 6, 8, "GS1917",
    "List the tracked objects inside an area.", "objectsInArea(0, #Found, -100, 100, -100, 100)", false),
  primitive("setObjectOffset", "setObjectOffset(trackingId, uid, owner, dx, dy, dz[, angle])", 6, 7, "GS1917",
    "Shift the pick point of a claimed object.", 'setObjectOffset(0, #Target.UID, "robot0", 2, -1, 0)', false),
  primitive("addObject", "addObject(list, type, x, y, z, width, length, angle)", 8, 8, "GS1917",
    "Add an object to an object list.", "addObject(Parts, 0, 10, 20, -300, 5, 6, 90)", false),
  primitive("waitSensor", "waitSensor(trackingId, result[, timeoutMs])", 2, 3, "GS1918",
    "Wait for the next time the sensor of a job's belt saw something, and where the belt was then.",
    'waitSensor("Cartons", #Seen, 60000)', false),
  primitive("addCarton", "addCarton(trackingId, sensorResult, places[, type])", 3, 4, "GS1918",
    "Put the places of a carton the sensor saw on a job's list, as one carton.",
    'addCarton("Cartons", #Seen, #Box)', false),
  primitive("clearObjects", "clearObjects(list)", 0, 1, "GS1917", "Empty an object list.", "clearObjects(Parts)", false),
  primitive("deleteFirstObject", "deleteFirstObject", 0, 0, "GS1917",
    "Remove the first object of the active list.", "deleteFirstObject()", false),
  primitive("deleteObject", "deleteObject(index)", 1, 1, "GS1917",
    "Remove one object of the active list.", "deleteObject(3)", false),
  primitive("pauseCamera", "pauseCamera", 0, 0, "GS1917", "Pause the camera.", "pauseCamera()", false),
  primitive("captureCamera", "captureCamera", 0, 0, "GS1917", "Take one camera frame.", "captureCamera()", false),
  primitive("resumeCamera", "resumeCamera", 0, 0, "GS1917", "Resume the camera.", "resumeCamera()", false),
  primitive("syncConveyor", "syncConveyor", 0, 0, "GS1917", "Legacy conveyor sync flag.", "syncConveyor()", false),
  primitive("stopSyncConveyor", "stopSyncConveyor", 0, 0, "GS1917",
    "Legacy conveyor sync flag.", "stopSyncConveyor()", false),
];

const primitiveByKey = new Map(PRIMITIVES.map((p) => [p.key, p]));

/** Look up a built-in command by any spelling (`log_message`, `LogMessage`, `updateTracking0`). */
export function findPrimitive(name: string): PrimitiveSpec | undefined {
  let key = name.replace(/_/g, "").toLowerCase();
  const numbered = /^(updatetracking|captureanddetect)\d+$/.exec(key);
  if (numbered) key = numbered[1];
  return primitiveByKey.get(key);
}

export interface MathSpec {
  name: string;
  signature: string;
  summary: string;
  example: string;
  args: number;
}

export const MATH_FUNCTIONS: MathSpec[] = [
  { name: "sin", signature: "#sin(degrees)", summary: "Sine of an angle in degrees.", example: "#y = #sin(90)", args: 1 },
  { name: "cos", signature: "#cos(degrees)", summary: "Cosine of an angle in degrees.", example: "#x = #cos(0)", args: 1 },
  { name: "tan", signature: "#tan(degrees)", summary: "Tangent of an angle in degrees.", example: "#t = #tan(45)", args: 1 },
  { name: "atan", signature: "#atan(value)", summary: "Angle in degrees whose tangent is the value.", example: "#a = #atan(1)", args: 1 },
  { name: "atan2", signature: "#atan2(y, x)", summary: "Angle in degrees of the point (x, y), from -180 to 180.", example: "#a = #atan2(#dy, #dx)", args: 2 },
  { name: "sqrt", signature: "#sqrt(value)", summary: "Square root. A negative value stops the program.", example: "#d = #sqrt(#dx * #dx + #dy * #dy)", args: 1 },
  { name: "abs", signature: "#abs(value)", summary: "The value without its sign.", example: "#d = #abs(#a - #b)", args: 1 },
  { name: "round", signature: "#round(value)", summary: "Nearest whole number.", example: "#n = #round(2.6)", args: 1 },
  { name: "floor", signature: "#floor(value)", summary: "Whole number at or below the value.", example: "#n = #floor(2.6)", args: 1 },
  { name: "ceil", signature: "#ceil(value)", summary: "Whole number at or above the value.", example: "#n = #ceil(2.2)", args: 1 },
  { name: "min", signature: "#min(a, b)", summary: "The smaller of two values.", example: "#z = #min(#a, -300)", args: 2 },
  { name: "max", signature: "#max(a, b)", summary: "The larger of two values.", example: "#z = #max(#a, -340)", args: 2 },
  { name: "pow", signature: "#pow(base, exponent)", summary: "The base raised to the exponent.", example: "#v = #pow(2, 3)", args: 2 },
  { name: "log", signature: "#log(value)", summary: "Natural logarithm. Zero or a negative value stops the program.", example: "#v = #log(#x)", args: 1 },
  { name: "log10", signature: "#log10(value)", summary: "Base-10 logarithm. Zero or a negative value stops the program.", example: "#v = #log10(100)", args: 1 },
  { name: "exp", signature: "#exp(value)", summary: "e raised to the value.", example: "#v = #exp(1)", args: 1 },
];

/** Text commands every Delta X robot answers (not G/M words). */
export const TEXT_COMMANDS = [
  "IsDelta", "Position", "PositionOffset", "Angle", "HTs", "IMEI", "Infor", "DeltaState",
  "ROBOTMODEL", "FirmwareVersion", "MainboardVersion", "Disconnect", "IsXConveyor", "Reset",
];

// ── reference items ──

type Row = [name: string, signature: string, summary: string, example: string | null];

const KEYWORD_ROWS: Row[] = [
  ["IF", "IF condition … ENDIF", "Run the lines up to ENDIF only when the condition is true. One line: IF condition THEN statement.", "IF #Count > 0\n    G01 Z[#PickZ]\nENDIF"],
  ["THEN", "IF condition THEN statement", "Puts the statement on the same line as its IF.", "IF #i == 3 THEN CONTINUE"],
  ["ELIF", "ELIF condition", "Inside IF: checked when the conditions above were false.", "ELIF #Count == 0"],
  ["ELSE", "ELSE", "Inside IF: runs when no condition above was true.", null],
  ["ENDIF", "ENDIF", "Ends an IF block.", null],
  ["FOR", "FOR #i = start TO end [STEP step] … ENDFOR", "Repeat the lines up to ENDFOR, counting the variable from start to end.", "FOR #i = 1 TO 5\n    logMessage(#i)\nENDFOR"],
  ["EACH", "FOR EACH #item IN #list … ENDFOR", "Repeat once for every item of a list. #item is the number of the item, from 0; its values are #item_current_X, _Y, _Z. Any item is read with a counter as #List.#Index.X.", "FOR EACH #part IN #Parts"],
  ["IN", "FOR EACH #item IN #list", "Names the list a FOR EACH loop goes through.", null],
  ["TO", "FOR #i = start TO end", "The last value of a FOR loop.", null],
  ["STEP", "FOR #i = start TO end STEP step", "How much a FOR loop counts each time. Negative counts down.", "FOR #i = 10 TO 0 STEP -2"],
  ["ENDFOR", "ENDFOR", "Ends a FOR loop.", null],
  ["WHILE", "WHILE condition … ENDWHILE", "Repeat the lines up to ENDWHILE as long as the condition is true.", "WHILE #Count < 10\n    #Count = #Count + 1\nENDWHILE"],
  ["ENDWHILE", "ENDWHILE", "Ends a WHILE loop.", null],
  ["BREAK", "BREAK", "Leave the FOR or WHILE loop now.", "IF #Count == 5 THEN BREAK"],
  ["CONTINUE", "CONTINUE", "Skip to the next round of the FOR or WHILE loop.", "IF #i == 3 THEN CONTINUE"],
  ["SWITCH", "SWITCH value … ENDSWITCH", "Run the CASE that equals the value. Only one CASE runs.", "SWITCH #Type\nCASE 1\n    #Bin = 10\nDEFAULT\n    #Bin = 0\nENDSWITCH"],
  ["CASE", "CASE value", "Inside SWITCH: runs when the SWITCH value equals this value.", null],
  ["DEFAULT", "DEFAULT", "Inside SWITCH: runs when no CASE matched.", null],
  ["ENDSWITCH", "ENDSWITCH", "Ends a SWITCH block.", null],
  ["FUNCTION", "FUNCTION Name(parameters) … ENDFUNCTION", "Define your own function. Call it with #Name(values).", "FUNCTION Double(x)\n    RETURN #x * 2\nENDFUNCTION"],
  ["ENDFUNCTION", "ENDFUNCTION", "Ends a FUNCTION.", null],
  ["RETURN", "RETURN [value]", "Leave the function and give back a value.", "RETURN #total"],
  ["LOCAL", "LOCAL #name [= value]", "A variable that exists only inside the function.", "LOCAL #total = 0"],
  ["LABEL", "LABEL name", "A named place in the program that JUMP can go to.", "LABEL AGAIN"],
  ["JUMP", "JUMP name", "Continue at the LABEL with that name.", "IF #Count < 7 THEN JUMP AGAIN"],
  ["GOTO", "GOTO number", "Continue at the line that starts with N<number>. Kept for older programs; prefer LABEL and JUMP.", "GOTO 100"],
  ["SELECT", "SELECT device", "Lines without a device name go to this device from here on.", "SELECT robot0"],
  ["SYNC", "SYNC [robot] (vx, vy, vz) [AT t] | SYNC [robot] OFF", "Follow a conveyor moving at (vx, vy, vz) mm/s: the moves after it are on the object, F is the speed along the object. With AT t, the coordinates are where the object lay at moment t (a vision part's #VisionItems.P.Time). SYNC OFF ends it. Without a robot named, the robot the program's moves go to.", "SYNC (0, 120, 0)"],
  ["PATH", "PATH BEGIN [F<mm/s>] [A<mm/s²>] [OUT D<output> …] … PATH END", "On a six-joint arm: the moves between PATH BEGIN and PATH END (G01, G02, G03, a move on each line) are played as one path, without stopping at their points. F and A are the path's speed and acceleration; OUT switches an output on along it.", "PATH BEGIN F40 OUT D2\nG01 X80\nG01 Y50\nPATH END"],
  ["M98", "M98 Pname(arguments)", "Call a built-in command or a subprogram (older style). You can also write name(arguments).", 'M98 PlogMessage("Hello")'],
  ["M99", "M99", "End of a subprogram: go back to the line after its M98.", null],
  ["AND", "a AND b", "True when both sides are true.", "IF #x > 0 AND #y > 0"],
  ["OR", "a OR b", "True when at least one side is true.", "IF #Type == 1 OR #Type == 2"],
  ["XOR", "a XOR b", "True when exactly one side is true.", null],
  ["NOT", "NOT a", "True when the value is false.", "IF NOT #Ready"],
];

const ROBOT_ROWS: Row[] = [
  ["G00", "G00 [X] [Y] [Z] [W] [U] [F]", "Move in a straight line to the position (same as G01).", "G00 X0 Y0 Z-300"],
  ["G01", "G01 [X] [Y] [Z] [W] [U] [F] [A]", "Move in a straight line. X Y Z in mm, F speed in mm/s, A acceleration in mm/s².", "G01 X50 Y-20 Z-320 F200"],
  ["G02", "G02 I J [X] [Y] [F]", "Arc move. I and J are the offsets from the start to the centre of the circle, in mm.", "G02 I20 J0 X40 Y0"],
  ["G03", "G03 I J [X] [Y] [F]", "Arc move in the other direction. I and J are the offsets to the centre, in mm.", "G03 I20 J0 X40 Y0"],
  ["G04", "G04 P<milliseconds>", "Wait for a time.", "G04 P500"],
  ["G06", "G06 [X] [Y] [Z] [F]", "Move the three arms to angles in degrees.", "G06 X10 Y10 Z10"],
  ["G28", "G28", "Home the robot. Needed before any move.", "G28"],
  ["G90", "G90", "Absolute mode: positions are measured from the origin.", "G90"],
  ["G91", "G91", "Relative mode: positions are measured from where the robot is now.", "G91"],
  ["G93", "G93", "Ask for the current position.", "G93"],
  ["M03", "M03 [S<value>] | M03 D<output>", "Turn the end effector on (vacuum on, gripper close), or a digital output with D.", "M03"],
  ["M05", "M05 [D<output>]", "Turn the end effector off (vacuum off, gripper open), or a digital output with D.", "M05"],
  ["M07", "M07 I<input> | M07 A<input>", "Read a digital (I) or analog (A) input.", "M07 I0"],
  ["M84", "M84", "Motors off. The robot must be homed again afterwards.", "M84"],
  ["M85", "M85", "Motors on.", "M85"],
  ["M203", "M203 S<jerk>", "Jerk for the next moves, in mm/s³.", "M203 S550000"],
  ["M204", "M204 A<acceleration>", "Acceleration for the next moves, in mm/s².", "M204 A1200"],
  ["M205", "M205 S<speed>", "Start and end speed of the next moves, in mm/s.", "M205 S20"],
  ["M206", "M206 [X] [Y] [Z]", "Set the working origin. Later positions are measured from it.", "M206 X0 Y0 Z-300"],
  ["M210", "M210 [F] [A] [J] [S] [E]", "Set speed, acceleration, jerk and start/end speed in one line.", "M210 F200 A1200"],
  ["M360", "M360 E<kind>", "Choose the end effector: 0 vacuum, 1 gripper, 2 pen.", "M360 E0"],
  ["Position", "Position", "Ask the robot where it is.", 'send(robot0, "Position", #Pos, 3000)'],
];

const CONVEYOR_ROWS: Row[] = [
  ["M310", "M310 <mode>", "Motion mode: 0 output pins, 1 position, 2 velocity, 3 input control.", "M310 2"],
  ["M311", "M311 <speed>", "Velocity mode: run at this speed in mm/s. The sign is the direction, 0 stops.", "M311 50"],
  ["M312", "M312 <position>", "Position mode: move to this position in mm.", "M312 200"],
  ["M313", "M313 <speed>", "Speed of position moves, in mm/s.", "M313 80"],
  ["M315", "M315 [S|R|A|P]", "Read or change the conveyor settings (pulses per mm, direction, acceleration).", "M315"],
];

const ENCODER_ROWS: Row[] = [
  ["M316", "M316 <mode>", "Encoder mode: 0 absolute position, 1 change since the last report.", "M316 0"],
  ["M317", "M317 [T<period>] | M317 R", "Read the encoder position. T reports every period in ms, R sets the position to zero.", "M317"],
  ["M318", "M318 [S|R|C]", "Read or change the encoder settings (pulses per mm, direction, scale).", "M318"],
];

const SLIDER_ROWS: Row[] = [
  ["M320", "M320", "Home the slider.", "M320"],
  ["M321", "M321 <speed>", "Moving speed in mm/s.", "M321 60"],
  ["M322", "M322 <position>", "Move to a position in mm, measured from home.", "M322 150"],
  ["M323", "M323", "Release the motor so the slider can be moved by hand.", "M323"],
  ["M324", "M324 <acceleration>", "Acceleration in mm/s².", "M324 500"],
];

const DEVICE_ROWS: Record<DeviceKind, Row[]> = {
  robot: ROBOT_ROWS,
  conveyor: [...CONVEYOR_ROWS, ...ENCODER_ROWS],
  encoder: ENCODER_ROWS,
  slider: SLIDER_ROWS,
  generic: [],
  io: [
    ["Signal=value", "<signal>=<value>", "Write a signal and wait until the device has it.", "Picked=1"],
    ["Signal?", "<signal>?", "Read a signal now.", "PartReady?"],
  ],
};

function items(rows: Row[], category: ReferenceItem["category"], profile: string | null): ReferenceItem[] {
  return rows.map(([name, signature, summary, example]) => ({ name, category, signature, summary, example, profile }));
}

/** A few Vietnamese summaries, as the core gives one for every entry of the language. */
const MOCK_VI: Record<string, string> = {
  IF: "Chạy khối lệnh phía sau khi điều kiện đúng (khác 0).",
  FOR: "Lặp lại một khối lệnh trong khi biến đếm đi từ giá trị đầu đến giá trị cuối.",
  WHILE: "Lặp lại một khối lệnh chừng nào điều kiện còn đúng.",
  delay: "Tạm dừng chương trình mà không gửi gì tới thiết bị.",
  logMessage: "In một thông báo hoặc một giá trị ra phần kết quả của chương trình.",
  waitUntil: "Chờ tới khi điều kiện đúng; dừng chương trình nếu hết thời gian chờ trước.",
  sin: "Sin của một góc tính bằng độ.",
};

/** Everything the editor needs: language items plus the G/M words of the device kind. */
export function referenceItems(kind: DeviceKind | null, profile: string | null): ReferenceItem[] {
  const language = languageItems().map((item) => (MOCK_VI[item.name] ? { ...item, summaryVi: MOCK_VI[item.name] } : item));
  return [...language, ...items(DEVICE_ROWS[kind ?? "robot"], "deviceCommand", profile)];
}

function languageItems(): ReferenceItem[] {
  return [
    ...items(KEYWORD_ROWS, "keyword", null),
    ...PRIMITIVES.filter((p) => p.available).map<ReferenceItem>((p) => ({
      name: p.name,
      category: "primitive",
      signature: p.signature,
      summary: p.summary,
      example: p.example,
      profile: null,
    })),
    ...MATH_FUNCTIONS.map<ReferenceItem>((f) => ({
      name: f.name,
      category: "function",
      signature: f.signature,
      summary: f.summary,
      example: f.example,
      profile: null,
    })),
  ];
}
