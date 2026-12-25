// Example programs offered in an empty project or an empty program. Their comments are
// translated; the code is not. Those that move a robot never run as inserted: they stop
// at its first line until the user has checked the positions for their own machine.
// OWNER: ui-program.
import { own, robotPrefix } from "../../api/gscriptText";
import type { ToolInfo, Workspace } from "../../api/types";

type Translate = (key: string, vars?: Record<string, string | number>) => string;

export type ExampleId = "count" | "pick" | "smooth" | "glue" | "vision" | "visionBelt";

export interface Example {
  id: ExampleId;
  /** i18n key of its name. */
  titleKey: string;
  /** i18n key of one line about what it shows. */
  hintKey: string;
  /** Name for a program created from it. */
  nameKey: string;
  /** True when it sends commands to a robot. */
  moves: boolean;
}

/** What an example needs to know about the robot it is written for. */
export interface ExampleRobot {
  workspace: Workspace | null;
  tools: readonly ToolInfo[];
  id?: string;
}

export const EXAMPLES: Example[] = [
  { id: "count", titleKey: "program.example.count.title", hintKey: "program.example.count.hint", nameKey: "program.example.count.name", moves: false },
  { id: "pick", titleKey: "program.example.pick.title", hintKey: "program.example.pick.hint", nameKey: "program.example.pick.name", moves: true },
  { id: "smooth", titleKey: "program.example.smooth.title", hintKey: "program.example.smooth.hint", nameKey: "program.example.smooth.name", moves: true },
  { id: "glue", titleKey: "program.example.glue.title", hintKey: "program.example.glue.hint", nameKey: "program.example.glue.name", moves: true },
  { id: "vision", titleKey: "program.example.vision.title", hintKey: "program.example.vision.hint", nameKey: "program.example.vision.name", moves: true },
  { id: "visionBelt", titleKey: "program.example.visionBelt.title", hintKey: "program.example.visionBelt.hint", nameKey: "program.example.visionBelt.name", moves: true },
];

/** Pad code so the comments line up in a column. */
function line(code: string, comment?: string): string {
  return comment ? `${code.padEnd(28)} ; ${comment}` : code;
}

function countExample(t: Translate): string {
  return own(robotPrefix("Example", null), [
    `; ${t("program.example.count.c1")}`,
    `; ${t("program.example.count.c2")}`,
    "#Tray.Rows = 3",
    "#Tray.Columns = 4",
    line("#Tray.Spacing = 25", t("program.example.count.spacing")),
    "#Tray.Count = 0",
    "",
    "FOR #Tray.Row = 0 TO (#Tray.Rows - 1)",
    "    FOR #Tray.Column = 0 TO (#Tray.Columns - 1)",
    "        #Tray.X = #Tray.Column * #Tray.Spacing",
    "        #Tray.Y = #Tray.Row * #Tray.Spacing",
    "        #Tray.Count = #Tray.Count + 1",
    "        delay(150)",
    "    ENDFOR",
    `    logMessage("${t("program.example.count.row")}")`,
    "ENDFOR",
    "",
    "IF #Tray.Count == #Tray.Rows * #Tray.Columns",
    `    logMessage("${t("program.example.count.all")}")`,
    "ELSE",
    `    logMessage("${t("program.example.count.some")}")`,
    "ENDIF",
    "",
  ].join("\n"));
}

/** Whole numbers well inside a robot's reach, or zeros when the robot is not known. */
export function pickPositions(workspace: Workspace | null): { x: number; safeZ: number; partZ: number } {
  if (!workspace || !(workspace.zMax > workspace.zMin) || !(workspace.radius > 0)) return { x: 0, safeZ: 0, partZ: 0 };
  const depth = workspace.zMax - workspace.zMin;
  return {
    x: Math.round((workspace.radius * 0.35) / 5) * 5,
    safeZ: Math.round(workspace.zMax - depth * 0.2),
    partZ: Math.round(workspace.zMax - depth * 0.4),
  };
}

/** How this robot switches its vacuum; the plain `M03`/`M05` when the robot is not known. */
export function vacuumLines(tools: readonly ToolInfo[]): { on: string; off: string } {
  const vacuum = tools.find((tool) => tool.kind === "vacuum");
  return { on: vacuum?.on ?? "M03", off: vacuum?.off ?? "M05" };
}

function pickExample(t: Translate, robot: ExampleRobot | null): string {
  const p = pickPositions(robot?.workspace ?? null);
  const vacuum = vacuumLines(robot?.tools ?? []);
  return own(robotPrefix("Example", robot?.id), [
    `; ${t("program.example.pick.c1")}`,
    `; ${t("program.example.pick.c2")}`,
    `; ${t("program.example.pick.c3")}`,
    "",
    `#Pick.X = ${-p.x}`,
    "#Pick.Y = 0",
    `#Place.X = ${p.x}`,
    "#Place.Y = 0",
    line(`#SafeZ = ${p.safeZ}`, t("program.example.pick.safeZ")),
    line(`#PartZ = ${p.partZ}`, t("program.example.pick.partZ")),
    line("#Speed = 100", t("program.example.pick.speed")),
    "",
    `assert(#Checked == 1, "${t("program.example.pick.assert")}")`,
    "",
    line("G28", t("program.example.pick.home")),
    line("G01 Z[#SafeZ] F[#Speed]", t("program.example.move.up")),
    "",
    `; ${t("program.example.pick.pick")}`,
    line("G01 X[#Pick.X] Y[#Pick.Y]", t("program.example.move.over")),
    line("G01 Z[#PartZ]", t("program.example.move.down")),
    line(vacuum.on, t("program.example.pick.on")),
    line("G04 P300", t("program.example.move.wait", { ms: 300 })),
    line("G01 Z[#SafeZ]", t("program.example.move.back")),
    "",
    `; ${t("program.example.pick.place")}`,
    line("G01 X[#Place.X] Y[#Place.Y]", t("program.example.move.toPlace")),
    line("G01 Z[#PartZ]", t("program.example.move.down")),
    line(vacuum.off, t("program.example.pick.off")),
    line("G04 P300", t("program.example.move.wait", { ms: 300 })),
    line("G01 Z[#SafeZ]", t("program.example.move.back")),
    "",
    `logMessage("${t("program.example.pick.done")}")`,
    "",
  ].join("\n"));
}

/**
 * The same circle three ways. Each move of a Delta X ends at the start/end speed (M205 S)
 * before the next one starts, so many short moves slow down at every point; a higher
 * start/end speed, or arcs the robot cuts itself, keep the motion flowing.
 */
function smoothExample(t: Translate, robot: ExampleRobot | null): string {
  const p = pickPositions(robot?.workspace ?? null);
  return own(robotPrefix("Example", robot?.id), [
    `; ${t("program.example.smooth.c1")}`,
    `; ${t("program.example.smooth.c2")}`,
    `; ${t("program.example.smooth.c3")}`,
    `; ${t("program.example.smooth.c4")}`,
    "",
    line(`#Path.R = ${p.x}`, t("program.example.smooth.radius")),
    line(`#Path.Wave = ${Math.round(p.x / 4)}`, t("program.example.smooth.wave")),
    line(`#Path.Z = ${p.safeZ}`, t("program.example.smooth.z")),
    line("#Path.Seg = 1", t("program.example.smooth.seg")),
    line("#Path.Speed = 100", t("program.example.pick.speed")),
    line("#Path.Slow = 10", t("program.example.smooth.slow")),
    line("#Path.Rise = 5", t("program.example.smooth.rise")),
    line("#Path.N = #round(2 * #Path.R / #Path.Seg)", t("program.example.smooth.n")),
    "",
    `assert(#Checked == 1, "${t("program.example.pick.assert")}")`,
    "",
    line("G28", t("program.example.pick.home")),
    "G01 X[#Path.R] Y0 Z[#Path.Z] F[#Path.Speed]",
    "",
    `; 1. ${t("program.example.smooth.way1")}`,
    "M204 A1000",
    "M205 S20",
    "FOR #Path.K = 1 TO #Path.N",
    "    #Path.X = #Path.R - 2 * #Path.R * #Path.K / #Path.N",
    "    #Path.Y = #Path.Wave * #sin(#Path.K * 720 / #Path.N)",
    "    G01 X[#Path.X] Y[#Path.Y] F[#Path.Speed]",
    "ENDFOR",
    line("G04 P500", t("program.example.move.wait", { ms: 500 })),
    "",
    `; 2. ${t("program.example.smooth.way2")}`,
    `;    ${t("program.example.smooth.way2b")}`,
    `;    ${t("program.example.smooth.way2c")}`,
    "M205 S[#Path.Speed]",
    "FOR #Path.K = 1 TO #Path.N",
    "    #Path.X = -#Path.R + 2 * #Path.R * #Path.K / #Path.N",
    "    #Path.Y = -#Path.Wave * #sin(#Path.K * 720 / #Path.N)",
    "    #Path.V = #min(#Path.Speed, #Path.Slow + #Path.Rise * #min(#Path.K, #Path.N - #Path.K))",
    "    G01 X[#Path.X] Y[#Path.Y] F[#Path.V]",
    "ENDFOR",
    "",
    `; ${t("program.example.smooth.back")}`,
    "M205 S20",
    `logMessage("${t("program.example.smooth.done")}")`,
    "",
  ].join("\n"));
}

/**
 * Glue on a part the conveyor carries. The shape is written as if the part stood still;
 * `SYNC` makes the robot follow the belt, so the same lines land on the moving part.
 * Only straight lines: which way G02 turns differs between Delta X models.
 */
function glueExample(t: Translate, robot: ExampleRobot | null): string {
  const p = pickPositions(robot?.workspace ?? null);
  const valve = vacuumLines(robot?.tools ?? []);
  return own(robotPrefix("Example", robot?.id), [
    `; ${t("program.example.glue.c1")}`,
    `; ${t("program.example.glue.c2")}`,
    `; ${t("program.example.glue.c3")}`,
    `; ${t("program.example.glue.c4")}`,
    "",
    line("#Belt.X = 0", t("program.example.glue.beltX")),
    line("#Belt.Y = 20", t("program.example.glue.beltY")),
    line("#Part.X = -15", t("program.example.glue.partX")),
    line(`#Part.Y = ${-p.x}`, t("program.example.glue.partY")),
    line("#Part.W = 30", t("program.example.glue.width")),
    line("#Part.H = 15", t("program.example.glue.height")),
    line(`#SafeZ = ${p.safeZ}`, t("program.example.pick.safeZ")),
    line(`#GlueZ = ${p.partZ}`, t("program.example.glue.z")),
    line("#Speed = 40", t("program.example.glue.speed")),
    "",
    `assert(#Checked == 1, "${t("program.example.pick.assert")}")`,
    "",
    line("G28", t("program.example.pick.home")),
    "G01 X[#Part.X] Y[#Part.Y] Z[#SafeZ] F100",
    `; ${t("program.example.glue.wait")}`,
    "",
    `; ${t("program.example.glue.follow")}`,
    "SYNC (#Belt.X, #Belt.Y, 0)",
    line("G01 Z[#GlueZ] F[#Speed]", t("program.example.move.glueDown")),
    line(valve.on, t("program.example.glue.on")),
    "G01 X[#Part.X + #Part.W]",
    "G01 Y[#Part.Y + #Part.H]",
    "G01 X[#Part.X]",
    "G01 Y[#Part.Y]",
    line(valve.off, t("program.example.glue.off")),
    line("G01 Z[#SafeZ]", t("program.example.move.back")),
    line("SYNC OFF", t("program.example.glue.release")),
    "",
    `logMessage("${t("program.example.glue.done")}")`,
    "",
  ].join("\n"));
}

/** Which Vision job a pick program asks, and the list it reads. */
export interface VisionSource {
  job: string;
  list: string;
}

/** The job Vision makes with "Try with the practice camera". */
export const PRACTICE_VISION: VisionSource = { job: "Practice", list: "Parts" };

/**
 * Pick every part a Vision job sees and put it at one place spot. `detect` takes the
 * picture; each part is then read with `readDetection` into `#VisionItems.P`.
 */
export function visionExample(t: Translate, robot: ExampleRobot | null, source: VisionSource = PRACTICE_VISION): string {
  const p = pickPositions(robot?.workspace ?? null);
  const vacuum = vacuumLines(robot?.tools ?? []);
  const radius = robot?.workspace?.radius ?? 0;
  const list = source.list;
  return own(robotPrefix("Example", robot?.id), [
    `; ${t("program.example.vision.c1")}`,
    `; ${t("program.example.vision.c2", { job: source.job })}`,
    `; ${t("program.example.vision.c3")}`,
    `; ${t("program.example.vision.c4")}`,
    "",
    line("#Place.X = 0", t("program.example.vision.place")),
    `#Place.Y = ${-Math.round((radius * 0.6) / 5) * 5}`,
    line(`#SafeZ = ${p.safeZ}`, t("program.example.pick.safeZ")),
    line(`#PartZ = ${p.partZ}`, t("program.example.pick.partZ")),
    line("#Speed = 100", t("program.example.pick.speed")),
    "",
    `assert(#Checked == 1, "${t("program.example.pick.assert")}")`,
    "",
    line("G28", t("program.example.pick.home")),
    line("G01 Z[#SafeZ] F[#Speed]", t("program.example.move.up")),
    "",
    `; ${t("program.example.vision.look")}`,
    `detect("${source.job}", "${list}")`,
    `#Count = #VisionLists.${list}.Count`,
    "",
    "FOR #I = 0 TO (#Count - 1)",
    `    readDetection("${list}", #I, "P")`,
    `    ${line("IF #VisionItems.P.Pass == 0 THEN CONTINUE", t("program.example.vision.failed"))}`,
    `    ; ${t("program.example.pick.pick")}`,
    line("    G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]", t("program.example.move.over")),
    line("    G01 Z[#PartZ]", t("program.example.move.down")),
    `    ${line(vacuum.on, t("program.example.pick.on"))}`,
    line("    G04 P300", t("program.example.move.wait", { ms: 300 })),
    line("    G01 Z[#SafeZ]", t("program.example.move.back")),
    `    ; ${t("program.example.pick.place")}`,
    line("    G01 X[#Place.X] Y[#Place.Y]", t("program.example.move.toPlace")),
    line("    G01 Z[#PartZ]", t("program.example.move.down")),
    `    ${line(vacuum.off, t("program.example.pick.off"))}`,
    line("    G04 P300", t("program.example.move.wait", { ms: 300 })),
    line("    G01 Z[#SafeZ]", t("program.example.move.back")),
    "ENDFOR",
    "",
    `logMessage("${t("program.example.vision.done")}")`,
    "",
  ].join("\n"));
}

/** A pick window on a belt: parts are picked from `from` to `to` along robot `axis`. */
export interface BeltWindow {
  axis: "X" | "Y";
  from: number;
  to: number;
}

/** The job Vision makes with "Try with the practice belt", and its window. */
export const PRACTICE_BELT: VisionSource & { window: BeltWindow } = {
  job: "Belt practice",
  list: "BeltParts",
  window: { axis: "X", from: -60, to: 40 },
};

/**
 * Pick parts off a moving conveyor that a Vision job watches. Each picture lists only new
 * parts; the program waits until a part rides into the pick window, then follows it with
 * `SYNC … AT` the moment of the picture, so the coordinates of the picture are used as they
 * are.
 */
export function visionBeltExample(
  t: Translate,
  robot: ExampleRobot | null,
  source: VisionSource & { window: BeltWindow } = PRACTICE_BELT,
): string {
  const p = pickPositions(robot?.workspace ?? null);
  const vacuum = vacuumLines(robot?.tools ?? []);
  const radius = robot?.workspace?.radius ?? 0;
  const { list, window: w } = source;
  return own(robotPrefix("Example", robot?.id), [
    `; ${t("program.example.visionBelt.c1")}`,
    `; ${t("program.example.visionBelt.c2", { job: source.job })}`,
    `; ${t("program.example.vision.c3")}`,
    `; ${t("program.example.vision.c4")}`,
    "",
    line("#Place.X = 0", t("program.example.vision.place")),
    `#Place.Y = ${-Math.round((radius * 0.6) / 5) * 5}`,
    line(`#From = ${w.from}`, t("program.example.visionBelt.from", { axis: w.axis })),
    line(`#To = ${w.to}`, t("program.example.visionBelt.to")),
    line(`#SafeZ = ${p.safeZ}`, t("program.example.pick.safeZ")),
    line(`#PartZ = ${p.partZ}`, t("program.example.pick.partZ")),
    line("#Speed = 200", t("program.example.visionBelt.speed")),
    line("#Parts = 6", t("program.example.visionBelt.parts")),
    "",
    `assert(#Checked == 1, "${t("program.example.pick.assert")}")`,
    "",
    line("G28", t("program.example.pick.home")),
    line("G01 Z[#SafeZ] F[#Speed]", t("program.example.move.up")),
    "#Picked = 0",
    "#Missed = 0",
    "WHILE #Picked < #Parts",
    `    ; ${t("program.example.visionBelt.look")}`,
    `    detect("${source.job}", "${list}")`,
    `    FOR #I = 0 TO (#VisionLists.${list}.Count - 1)`,
    `        readDetection("${list}", #I, "P")`,
    `        ${line("IF #VisionItems.P.Pass == 0 THEN CONTINUE", t("program.example.vision.failed"))}`,
    `        ; ${t("program.example.visionBelt.wait")}`,
    `        waitForPart("P", "${w.axis}", #From, #To)`,
    "        IF #VisionItems.P.Missed == 1",
    "            #Missed = #Missed + 1",
    "        ELSE",
    `            ; ${t("program.example.visionBelt.follow")}`,
    "            SYNC #VisionItems.P.Belt AT #VisionItems.P.Time",
    line("            G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y] Z[#SafeZ] F[#Speed]", t("program.example.move.over")),
    line("            G01 Z[#PartZ]", t("program.example.move.down")),
    `            ${line(vacuum.on, t("program.example.pick.on"))}`,
    line("            G04 P100", t("program.example.move.wait", { ms: 100 })),
    line("            G01 Z[#SafeZ]", t("program.example.move.back")),
    `            ${line("SYNC OFF", t("program.example.visionBelt.release"))}`,
    `            ; ${t("program.example.pick.place")}`,
    line("            G01 X[#Place.X] Y[#Place.Y] F[#Speed]", t("program.example.move.toPlace")),
    `            ${line(vacuum.off, t("program.example.pick.off"))}`,
    "            #Picked = #Picked + 1",
    "        ENDIF",
    "    ENDFOR",
    `    IF #VisionLists.${list}.Count == 0`,
    `        ${line("delay(100)", t("program.example.visionBelt.again"))}`,
    "    ENDIF",
    "ENDWHILE",
    "",
    `logMessage("${t("program.example.visionBelt.done")}")`,
    "",
  ].join("\n"));
}

/**
 * Pick parts out of a bin that a Vision job sees with a depth camera. The pile changes with
 * each pick, so each part is taken from a new picture: the highest the tool can reach. The
 * tool comes down above the part's top, then onto it, and goes back up above the walls.
 */
export function visionBinExample(t: Translate, robot: ExampleRobot | null, source: VisionSource & { safeZ: number }): string {
  const vacuum = vacuumLines(robot?.tools ?? []);
  const radius = robot?.workspace?.radius ?? 0;
  const list = source.list;
  return own(robotPrefix("Example", robot?.id), [
    `; ${t("program.example.visionBin.c1")}`,
    `; ${t("program.example.visionBin.c2", { job: source.job })}`,
    `; ${t("program.example.vision.c3")}`,
    `; ${t("program.example.vision.c4")}`,
    "",
    line("#Place.X = 0", t("program.example.visionBin.place")),
    `#Place.Y = ${-Math.round((radius * 0.8) / 5) * 5}`,
    line(`#SafeZ = ${source.safeZ}`, t("program.example.visionBin.safeZ")),
    line("#Above = 20", t("program.example.visionBin.above")),
    line("#Speed = 100", t("program.example.pick.speed")),
    "",
    `assert(#Checked == 1, "${t("program.example.pick.assert")}")`,
    "",
    line("G28", t("program.example.pick.home")),
    line("G01 Z[#SafeZ] F[#Speed]", t("program.example.move.up")),
    "#Picked = 0",
    "#Left = 1",
    "WHILE #Left == 1",
    `    ; ${t("program.example.visionBin.look")}`,
    `    detect("${source.job}", "${list}")`,
    `    readDetection("${list}", 0, "P")`,
    "    IF #VisionItems.P.Found == 1",
    line("        G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]", t("program.example.move.over")),
    line("        G01 Z[#VisionItems.P.Z + #Above]", t("program.example.visionBin.overTop")),
    line("        G01 Z[#VisionItems.P.Z]", t("program.example.visionBin.onTop")),
    `        ${line(vacuum.on, t("program.example.pick.on"))}`,
    line("        G04 P300", t("program.example.move.wait", { ms: 300 })),
    line("        G01 Z[#SafeZ]", t("program.example.visionBin.up")),
    `        ; ${t("program.example.pick.place")}`,
    line("        G01 X[#Place.X] Y[#Place.Y]", t("program.example.move.toPlace")),
    `        ${line(vacuum.off, t("program.example.pick.off"))}`,
    "        #Picked = #Picked + 1",
    "    ELSE",
    `        ${line("#Left = 0", t("program.example.visionBin.none"))}`,
    "    ENDIF",
    "ENDWHILE",
    "",
    `logMessage("${t("program.example.visionBin.done")}")`,
    "",
  ].join("\n"));
}

/** The text of an example, with comments in the current language, written for `robot`. */
export function exampleSource(id: ExampleId, t: Translate, robot: ExampleRobot | null = null): string {
  if (id === "count") return countExample(t);
  if (id === "glue") return glueExample(t, robot);
  if (id === "vision") return visionExample(t, robot);
  if (id === "visionBelt") return visionBeltExample(t, robot);
  return id === "pick" ? pickExample(t, robot) : smoothExample(t, robot);
}
