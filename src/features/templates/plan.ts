// App templates: what a new project gets when the user says what the cell will do. A plan
// is the taught points, the program and the operator screen of one template, written for a
// robot. Like the path tools, a template only writes what the user could have made by
// hand: points in "Taught points", a GScript program, the operator setup. Pure.
// OWNER: ui-templates.
import { indexCycle, indexSettings, indexedGrid, indexingProblem, type Indexing } from "./indexing";
import { CLEARANCE, cartonDefaults, cartonProblem, floorZ, travelTop, type Carton } from "./carton";
import { boxPitch, packingGrid, packingProblem, packingRig, type Packing } from "./packing";
import type { OperatorInput, OperatorValue, Point3, RobotGeometry, ToolInfo, VarValue, Workspace } from "../../api/types";
import { pickPositions, vacuumLines, type BeltWindow } from "../../panels/program/examples";
import { outOfReach, trayPoints, trayValue, type TraySpec } from "../paths/tray";

import { FEEDER_TABLE_Z, defaultTray, feederSlots, validFeederTray, type FeederTray } from "./feeder";
export { FEEDER_TABLE_Z, FEEDER_PROFILE, FEEDER_MODEL } from "./feeder";

type Translate = (key: string, vars?: Record<string, string | number>) => string;

export type TemplateId = "empty" | "pickPlace" | "sort" | "belt" | "tray" | "pack" | "feeder";

/** The templates that make a cell, in the order they are offered. */
export const CELL_TEMPLATES = ["pickPlace", "sort", "belt", "tray", "pack", "feeder"] as const;
export type CellTemplateId = (typeof CELL_TEMPLATES)[number];

/** Which practice job of Vision a template uses on the simulator. */
export function practiceOf(template: TemplateId): "table" | "belt" | null {
  return template === "sort" || template === "feeder" ? "table" : template === "belt" || template === "pack" ? "belt" : null;
}

/** The answers to the few questions a template asks. */
export interface TemplateAnswers {
  feeder?: FeederTray;
  packing?: Packing;
  indexing?: Indexing;
  /** Site setting. Practice pouches use a zero reference by default. */
  logoReference?: number | null;
  /**
   * Straighten a part by its edges: the robot angle of its long side in the carton, −90 to
   * 90. A plain rectangle looks the same after half a turn, so either end may lead. With
   * `packing` the practice pouches are found without their mark.
   */
  pouchAngle?: number | null;
  /** The carton's depth and layers. Left out: a flat tray with one layer. */
  carton?: Carton;
  /** Tray: rows, columns and the distance between two places, mm. */
  rows: number;
  columns: number;
  pitch: number;
  /** Sorting with a camera that is set up later: how many kinds of part. */
  kinds: number;
}

export const DEFAULT_ANSWERS: TemplateAnswers = { rows: 3, columns: 4, pitch: 25, kinds: 3 };

export const MIN_KINDS = 2;
export const MAX_KINDS = 6;
export const MAX_TRAY_SIDE = 20;

/** The robot a plan is written for. */
export interface PlanRobot {
  profile?: string;
  /** The word programs use for it (`robot0`). */
  id: string;
  workspace: Workspace | null;
  /** Its arms, when they are known: near the top of the workspace they reach less far. */
  geometry?: RobotGeometry | null;
  tools: readonly ToolInfo[];
}

/** One kind of part a camera tells apart: the number `readDetection` gives, and its name. */
export interface PartKind {
  type: number;
  name: string;
}

/** The Vision job a plan reads. */
export interface PlanVision {
  /** The job's name, as `detect` takes it. */
  job: string;
  /** The job's id, for the camera picture on the operator screen; null: not made yet. */
  jobId: string | null;
  list: string;
  kinds: PartKind[];
  /** Belt: where along the belt parts are picked. */
  window: BeltWindow | null;
}

export interface PlanVar {
  name: string;
  value: VarValue;
  persistent: boolean;
}

/**
 * The cartons of a packing cell: a belt job without a camera whose places a sensor beside
 * the belt puts on its list. On the simulator the sensor is an input of a simulated I/O
 * module that practice cartons pass.
 */
export interface CartonsPlan {
  /** The job's name (the tracking id programs use) and its list. */
  job: string;
  list: string;
  /** The belt's speed along robot +X, mm/s. */
  speed: number;
  /** The sensor's signal on the I/O module: its name and discrete input. */
  signal: string;
  input: number;
  /** The practice cartons: one every `every` mm of belt, each `length` mm long. */
  every: number;
  length: number;
}

export interface CellPlan {
  template: CellTemplateId;
  /** Taught points and numbers the program reads; saved with the project. */
  vars: PlanVar[];
  program: { name: string; source: string };
  /** Programs that run beside the robot's, on no device (the line: pictures, a sensor). */
  more: { name: string; source: string }[];
  /** Only indexed practice needs a moving belt job for the virtual photoeye. */
  indexing?: Indexing;
  /** The cartons' belt of a packing cell. */
  cartons: CartonsPlan | null;
  operator: {
    /** Name of the one product. */
    product: string;
    values: OperatorValue[];
    inputs: OperatorInput[];
    /** Id of the Vision job whose picture is shown. */
    camera: string | null;
  };
  /** The variable the program raises for every part. */
  countVar: string;
}

/** How far above a spot the robot travels, mm. */
const LIFT = CLEARANCE;

const round5 = (value: number) => Math.round(value / 5) * 5;
const point = (x: number, y: number, z: number): VarValue => ({ type: "point3", value: { x, y, z } });
const number = (value: number): VarValue => ({ type: "number", value });

/** Pad code so the comments line up in a column. */
function line(code: string, comment?: string): string {
  return comment ? `${code.padEnd(20)} ; ${comment}` : code;
}

const indent = (lines: string[], by: number) => lines.map((text) => (text ? " ".repeat(by) + text : text));

/** The names of the bins of a sorting cell, in the order of the kinds. */
export const binName = (index: number) => `Bin${index + 1}`;

/**
 * Where the bins stand: on an arc at one side of the robot, away from the middle of the
 * table where the camera looks (a part lying in a bin must not be seen as a part to pick).
 */
export function binSpots(count: number, workspace: Workspace | null): Point3[] {
  const p = pickPositions(workspace);
  const reach = (workspace?.radius ?? 0) * 0.7;
  return Array.from({ length: count }, (_, i) => {
    const angle = ((count === 1 ? 270 : 230 + (80 * i) / (count - 1)) * Math.PI) / 180;
    return { x: Math.round(reach * Math.cos(angle)), y: Math.round(reach * Math.sin(angle)), z: p.partZ };
  });
}

/** The tray of the tray template: `rows` × `columns` places `pitch` mm apart, right of the middle. */
export function traySpec(answers: TemplateAnswers, workspace: Workspace | null): TraySpec {
  const p = pickPositions(workspace);
  const width = (answers.columns - 1) * answers.pitch;
  const depth = (answers.rows - 1) * answers.pitch;
  const cx = round5((workspace?.radius ?? 0) * 0.3);
  const x0 = Math.round(cx - width / 2);
  const y0 = Math.round(-depth / 2);
  return {
    first: { x: x0, y: y0, z: p.partZ },
    rowEnd: { x: x0 + width, y: y0, z: p.partZ },
    lastRow: { x: x0, y: y0 + depth, z: p.partZ },
    rows: answers.rows,
    columns: answers.columns,
    order: "snake",
  };
}

/** Why the answers cannot be used, as an i18n key; null when they are fine. */
export function answersProblem(template: TemplateId, answers: TemplateAnswers, workspace: Workspace | null, geometry?: RobotGeometry | null): string | null {
  const ref = answers.logoReference;
  if (template === "pack" && ref !== undefined && (ref === null || !Number.isFinite(ref) || Math.abs(ref) > 180)) {
    return "templates.pack.range";
  }
  const angle = answers.pouchAngle;
  if (template === "pack" && angle !== undefined && (angle === null || !Number.isFinite(angle) || Math.abs(angle) > 90 || ref !== undefined)) {
    return "templates.pack.angleRange";
  }
  if (template === "pack" && answers.packing && packingProblem(answers.packing)) return "templates.pack.fit";
  if (template === "pack") {
    const indexing = answers.indexing && indexingProblem(indexSettings(answers.indexing, answers.packing), answers.packing);
    if (indexing) return indexing;
    return cartonProblem(answers.carton ?? cartonDefaults(true), !!answers.indexing, pickPositions(workspace).partZ, workspace, geometry);
  }
  if (template === "feeder" && !validFeederTray(answers.feeder ?? defaultTray)) return "guide.range";
  if (template === "tray") {
    const whole = (n: number) => Number.isInteger(n) && n >= 1 && n <= MAX_TRAY_SIDE;
    if (!whole(answers.rows) || !whole(answers.columns)) return "templates.problem.traySize";
    if (answers.rows * answers.columns < 2) return "templates.problem.trayOne";
    if (!(answers.pitch >= 5 && answers.pitch <= 200)) return "templates.problem.pitch";
    if (workspace && outOfReach(trayPoints(traySpec(answers, workspace)), workspace, LIFT) > 0) return "templates.problem.trayReach";
  }
  if (template === "sort" && !(Number.isInteger(answers.kinds) && answers.kinds >= MIN_KINDS && answers.kinds <= MAX_KINDS)) {
    return "templates.problem.kinds";
  }
  return null;
}

/** The kinds of a camera that is set up later: numbered as Vision numbers its parts. */
export function unnamedKinds(t: Translate, count: number): PartKind[] {
  return Array.from({ length: count }, (_, i) => ({ type: i + 1, name: t("templates.kind", { n: i + 1 }) }));
}

/** The first lines of every program: what it is, and the stop before a real robot moves. */
function header(t: Translate, template: CellTemplateId, robot: PlanRobot, extra: string[] = []): string[] {
  return [
    `; ${t(`templates.${template}.c1`)}`,
    ...extra.map((text) => `; ${text}`),
    `; ${t("templates.program.sim")}`,
    `; ${t("templates.program.real")}`,
    `assert(#Checked == 1 OR #${robot.id}.Simulated == 1, "${t("templates.program.assert")}")`,
    "",
  ];
}

/** Go above a spot, down, switch the vacuum, wait, up again. `spot` is the text before `.X`. */
function visit(spot: string, tool: string, comment: string, feed = "", wait = 300): string[] {
  const at = (axis: string) => `#${spot}${axis}`;
  return [
    `G01 X[${at("X")}] Y[${at("Y")}] Z[${at("Z")} + #Lift]${feed}`,
    `G01 Z[${at("Z")}]`,
    line(tool, comment),
    `G04 P${wait}`,
    `G01 Z[${at("Z")} + #Lift]`,
  ];
}

function pickPlacePlan(t: Translate, robot: PlanRobot): Pick<CellPlan, "vars" | "program"> {
  const p = pickPositions(robot.workspace);
  const vacuum = vacuumLines(robot.tools);
  const source = [
    ...header(t, "pickPlace", robot),
    line(`#Lift = ${LIFT}`, t("templates.program.lift")),
    "#Made = 0",
    "",
    line("G28", t("templates.program.home")),
    "WHILE 1",
    `    ; ${t("templates.program.pick")}`,
    ...indent(visit("Pick.", vacuum.on, t("templates.program.on"), " F[#Speed]"), 4),
    `    ; ${t("templates.program.place")}`,
    ...indent(visit("Place.", vacuum.off, t("templates.program.off")), 4),
    "    #Made = #Made + 1",
    "ENDWHILE",
    "",
  ].join("\n");
  return {
    vars: [
      { name: "Pick", value: point(-p.x, 0, p.partZ), persistent: true },
      { name: "Place", value: point(p.x, 0, p.partZ), persistent: true },
    ],
    program: { name: t("templates.pickPlace.program"), source },
  };
}

function sortPlan(t: Translate, robot: PlanRobot, vision: PlanVision): Pick<CellPlan, "vars" | "program"> {
  const p = pickPositions(robot.workspace);
  const vacuum = vacuumLines(robot.tools);
  const bins = binSpots(vision.kinds.length, robot.workspace);
  const waitY = -round5((robot.workspace?.radius ?? 0) * 0.6);
  const choose = vision.kinds.flatMap((kind, i) => [
    `${i === 0 ? "IF" : "ELIF"} #VisionItems.P.Type == ${kind.type}`,
    `    ${line(`#Bin = #${binName(i)}`, kind.name)}`,
  ]);
  const source = [
    ...header(t, "sort", robot, [t("templates.sort.c2", { job: vision.job })]),
    line("#PartZ = #Part.Z", t("templates.program.partZ")),
    line(`#Lift = ${LIFT}`, t("templates.program.lift")),
    "#Made = 0",
    "",
    line("G28", t("templates.program.home")),
    "WHILE 1",
    `    ; ${t("templates.sort.look")}`,
    "    G01 X[#Wait.X] Y[#Wait.Y] Z[#Wait.Z] F[#Speed]",
    `    detect("${vision.job}", "${vision.list}")`,
    `    #Count = #VisionLists.${vision.list}.Count`,
    "    IF #Count == 0",
    `        ${line("delay(500)", t("templates.sort.again"))}`,
    "    ENDIF",
    "    FOR #I = 0 TO (#Count - 1)",
    `        readDetection("${vision.list}", #I, "P")`,
    `        ${line("IF #VisionItems.P.Pass == 0 THEN CONTINUE", t("templates.program.failed"))}`,
    `        ; ${t("templates.sort.choose")}`,
    `        #Bin = #${binName(0)}`,
    ...indent([...choose, "ENDIF"], 8),
    `        ; ${t("templates.program.pick")}`,
    "        G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y] Z[#PartZ + #Lift]",
    "        G01 Z[#PartZ]",
    `        ${line(vacuum.on, t("templates.program.on"))}`,
    "        G04 P300",
    "        G01 Z[#PartZ + #Lift]",
    `        ; ${t("templates.sort.place")}`,
    ...indent(visit("Bin.", vacuum.off, t("templates.program.off")), 8),
    "        #Made = #Made + 1",
    "    ENDFOR",
    "ENDWHILE",
    "",
  ].join("\n");
  return {
    vars: [
      { name: "Wait", value: point(0, waitY, p.safeZ), persistent: true },
      // On a real robot the height of a pick is taught like every other spot, not typed.
      { name: "Part", value: point(0, 0, p.partZ), persistent: true },
      ...bins.map((spot, i) => ({ name: binName(i), value: point(spot.x, spot.y, spot.z), persistent: true })),
    ],
    program: { name: t("templates.sort.program"), source },
  };
}

/** One tray, refilled in groups of three. Every new pick needs a fresh image and a confirmed release.
 * The simulator measures W and the camera angle in the same positive direction. */
export const cycleOrder = ["prepare", "supply", "locate", "grasp", "deposit", "count"] as const;

export function feederSections(t: Translate, robot: PlanRobot, vision: PlanVision) {
  const vacuum = vacuumLines(robot.tools);
  const kind = vision.kinds.find((part) => part.name === "Blue bar");
  if (!kind) throw new Error(t("templates.feeder.missing"));
  return {
    prepare: [
      `; ${t("templates.feeder.c1")}`,
      `assert(#${robot.id}.Simulated == 1, "${t("templates.feeder.only")}")`,
      "practiceFeed()",
      "#Made = 0",
      "#Lift = 30",
      "#InBatch = 0",
      "G90",
      `delay(500)          ; ${t("templates.feeder.settle")}`,
      "#StartTaken = #Practice.Taken",
      "#StartPlaced = #Practice.PutDown",
    ],
    supply: [
      "FOR EACH #Pocket IN #Tray",
      "    IF #InBatch == 3",
      '        practiceFeed("keep")',
      "        delay(500)",
      "        #InBatch = 0",
      "    ENDIF",
    ],
    locate: [
      "    G01 X[#Wait.X] Y[#Wait.Y] Z[#Wait.Z] W0 F[#Speed]",
      `    detect("${vision.job}", "${vision.list}")`,
      "    #Found = 0",
      `    FOR #I = 0 TO (#VisionLists.${vision.list}.Count - 1)`,
      `        readDetection("${vision.list}", #I, "P")`,
      `        IF #Found == 0 AND #VisionItems.P.Type == ${kind.type} AND #VisionItems.P.AngleKnown == 1 AND #VisionItems.P.Pass == 1`,
      "            #PickX = #VisionItems.P.X",
      "            #PickY = #VisionItems.P.Y",
      "            #PickA = #VisionItems.P.A",
      "            #Found = 1",
      "        ENDIF",
      "    ENDFOR",
      `    assert(#Found == 1, "${t("templates.feeder.none")}")`,
      `    assert(#abs(#PickX) <= 85 AND #abs(#PickY) <= 50, "${t("templates.feeder.outside")}")`,
    ],
    grasp: [
      `    ; ${t("templates.feeder.pick")}`,
      "    G01 X[#PickX] Y[#PickY] Z[#Part.Z + #Lift] W[#PickA]",
      "    G01 Z[#Part.Z]",
      `    ${vacuum.on}`,
      "    delay(300)",
      `    assert(#Practice.Taken == #StartTaken + #Made + 1, "${t("templates.feeder.miss")}")`,
      "    G01 Z[#Part.Z + #Lift]",
    ],
    deposit: [
      `    ; ${t("templates.feeder.align")}`,
      "    G01 X[#Pocket_current_X] Y[#Pocket_current_Y] Z[#Pocket_current_Z + #Lift] W0",
      "    G01 Z[#Pocket_current_Z]",
      `    ${vacuum.off}`,
      "    delay(300)",
      `    assert(#Practice.PutDown == #StartPlaced + #Made + 1, "${t("templates.feeder.release")}")`,
    ],
    count: [
      "    G01 Z[#Pocket_current_Z + #Lift]",
      "    #Made = #Made + 1",
      "    #InBatch = #InBatch + 1",
      "ENDFOR",
      "G01 X[#Wait.X] Y[#Wait.Y] Z[#Wait.Z] W0",
      `logMessage("${t("templates.feeder.full")}")`,
      "",
    ],
  };
}

function feederPlan(t: Translate, robot: PlanRobot, vision: PlanVision, tray = defaultTray): Pick<CellPlan, "vars" | "program"> {
  if (!validFeederTray(tray)) throw new Error(t("templates.problem.trayReach"));
  const sections = feederSections(t, robot, vision);
  const source = cycleOrder.flatMap(key => sections[key]).join("\n");
  const top = FEEDER_TABLE_Z + 3;
  return {
    vars: [
      { name: "Wait", value: point(0, -160, top + 30), persistent: true },
      { name: "Part", value: point(0, 0, top), persistent: true },
      { name: "Tray", value: trayValue(feederSlots(tray)), persistent: true },
    ],
    program: { name: t("templates.feeder.program"), source },
  };
}

/** The pick window used until a belt job says where its parts are picked. */
const DEFAULT_WINDOW: BeltWindow = { axis: "X", from: -60, to: 40 };

function beltPlan(t: Translate, robot: PlanRobot, vision: PlanVision): Pick<CellPlan, "vars" | "program"> {
  const p = pickPositions(robot.workspace);
  const vacuum = vacuumLines(robot.tools);
  const w = vision.window ?? DEFAULT_WINDOW;
  const placeY = -round5((robot.workspace?.radius ?? 0) * 0.6);
  const source = [
    ...header(t, "belt", robot, [t("templates.belt.c2", { job: vision.job })]),
    line(`#From = ${w.from}`, t("templates.belt.from", { axis: w.axis })),
    line(`#To = ${w.to}`, t("templates.belt.to")),
    line("#PartZ = #Part.Z", t("templates.program.partZ")),
    line(`#Lift = ${LIFT}`, t("templates.program.lift")),
    "#Made = 0",
    "#Missed = 0",
    "",
    line("G28", t("templates.program.home")),
    "G01 X[#Place.X] Y[#Place.Y] Z[#Place.Z + #Lift] F[#Speed]",
    "WHILE 1",
    `    ; ${t("templates.belt.look")}`,
    `    detect("${vision.job}", "${vision.list}")`,
    `    FOR #I = 0 TO (#VisionLists.${vision.list}.Count - 1)`,
    `        readDetection("${vision.list}", #I, "P")`,
    `        ${line("IF #VisionItems.P.Pass == 0 THEN CONTINUE", t("templates.program.failed"))}`,
    `        ; ${t("templates.belt.wait")}`,
    `        waitForPart("P", "${w.axis}", #From, #To)`,
    "        IF #VisionItems.P.Missed == 1",
    "            #Missed = #Missed + 1",
    "        ELSE",
    `            ; ${t("templates.belt.follow")}`,
    "            SYNC #VisionItems.P.Belt AT #VisionItems.P.Time",
    "            G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y] Z[#PartZ + #Lift] F[#Speed]",
    "            G01 Z[#PartZ]",
    `            ${line(vacuum.on, t("templates.program.on"))}`,
    "            G04 P100",
    "            G01 Z[#PartZ + #Lift]",
    `            ${line("SYNC OFF", t("templates.belt.release"))}`,
    `            ; ${t("templates.program.place")}`,
    ...indent(visit("Place.", vacuum.off, t("templates.program.off"), " F[#Speed]", 100), 12),
    "            #Made = #Made + 1",
    "        ENDIF",
    "    ENDFOR",
    `    IF #VisionLists.${vision.list}.Count == 0`,
    `        ${line("delay(100)", t("templates.belt.again"))}`,
    "    ENDIF",
    "ENDWHILE",
    "",
  ].join("\n");
  return {
    vars: [
      { name: "Place", value: point(0, placeY, p.partZ), persistent: true },
      { name: "Part", value: point(0, 0, p.partZ), persistent: true },
    ],
    program: { name: t("templates.belt.program"), source },
  };
}

function trayPlan(t: Translate, robot: PlanRobot, answers: TemplateAnswers): Pick<CellPlan, "vars" | "program"> {
  const p = pickPositions(robot.workspace);
  const vacuum = vacuumLines(robot.tools);
  const spec = traySpec(answers, robot.workspace);
  const places = answers.rows * answers.columns;
  const source = [
    ...header(t, "tray", robot, [
      t("templates.tray.c2", { rows: answers.rows, columns: answers.columns, places }),
      t("templates.tray.c3"),
    ]),
    line(`#Lift = ${LIFT}`, t("templates.program.lift")),
    "#Made = 0",
    "",
    line("G28", t("templates.program.home")),
    "FOR EACH #Place IN #Tray",
    `    ; ${t("templates.program.pick")}`,
    ...indent(visit("Pick.", vacuum.on, t("templates.program.on"), " F[#Speed]"), 4),
    `    ; ${t("templates.tray.put")}`,
    ...indent(visit("Place_current_", vacuum.off, t("templates.program.off")), 4),
    "    #Made = #Made + 1",
    "ENDFOR",
    "",
    `logMessage("${t("templates.tray.full")}")`,
    "",
  ].join("\n");
  return {
    vars: [
      { name: "Pick", value: point(-round5((robot.workspace?.radius ?? 0) * 0.45), 0, p.partZ), persistent: true },
      { name: "TrayFirst", value: { type: "point3", value: spec.first }, persistent: true },
      { name: "TrayRowEnd", value: { type: "point3", value: spec.rowEnd }, persistent: true },
      { name: "TrayLastRow", value: { type: "point3", value: spec.lastRow }, persistent: true },
      { name: "Tray", value: trayValue(trayPoints(spec)), persistent: true },
    ],
    program: { name: t("templates.tray.program"), source },
  };
}

/** The cartons' belt of the packing template. */
export const CARTONS: CartonsPlan = {
  job: "Cartons",
  list: "Cartons",
  // Two places a carton, a carton every 250 mm: 0.32 places a second, a little fewer than
  // the practice belt brings parts (one every 2.5 s), so cartons leave full.
  speed: 40,
  signal: "Box",
  // Not an output's number: the simulated module wires each output back to its input.
  input: 8,
  every: 250,
  length: 100,
};

/** Where the parts' belt is, robot Y: the practice belt carries its parts within ±62 mm. */
const PARTS_Y = 70;

/**
 * The places of one carton when its front stands at the sensor: two places in a row along
 * the belt, on the cartons' belt beside the parts' belt. The sensor stands upstream of the
 * robot, so a carton's places are within reach from the moment it is seen.
 */
export function cartonSpec(workspace: Workspace | null, carton = cartonDefaults(true), geometry?: RobotGeometry | null): TraySpec {
  const z = floorZ(pickPositions(workspace).partZ, carton, workspace, geometry);
  const radius = workspace?.radius ?? 0;
  const y = -round5(radius * 0.6);
  const front = -round5(radius * 0.25);
  const first = { x: front - 30, y, z };
  return { first, rowEnd: { x: front - 70, y, z }, lastRow: first, rows: 1, columns: 2, order: "rows" };
}

/**
 * Two opposite corners of the part of belt 1 the robot may pick from, until they are taught:
 * across the practice belt, and along it as far as the robot reaches.
 */
export function beltCorners(workspace: Workspace | null): [Point3, Point3] {
  const { partZ: z } = pickPositions(workspace);
  const y = PARTS_Y;
  const x = Math.floor((Math.sqrt(Math.max(0, (workspace?.radius ?? 0) ** 2 - y * y)) * 0.95) / 5) * 5;
  return [{ x: -x, y: -y, z }, { x, y, z }];
}

function packPlan(t: Translate, robot: PlanRobot, vision: PlanVision, answers: TemplateAnswers): Pick<CellPlan, "vars" | "program" | "more" | "indexing"> {
  const vacuum = vacuumLines(robot.tools);
  const pack = answers.packing;
  // How the wrist turns a part: by its printed end (360°), by its edges (180°) or not at all.
  const edges = answers.pouchAngle !== undefined;
  const directed = !edges && (!!pack || answers.logoReference !== undefined);
  const turned = edges || directed;
  const carton = answers.carton ?? cartonDefaults(true);
  const problem = answersProblem("pack", answers, robot.workspace, robot.geometry);
  if (problem) throw new Error(t(problem));
  const rig = packingRig(robot.profile ?? "");
  if (turned && !rig) throw new Error(t("templates.pack.axes"));
  const indexing = answers.indexing && indexSettings(answers.indexing, pack);
  const base = cartonSpec(robot.workspace, carton, robot.geometry);
  const [beltFrom, beltTo] = beltCorners(robot.workspace);
  const spec = pack && rig ? packingGrid(pack, rig.tableZ + 3) : indexing ? indexedGrid(base, indexing) : base;
  const cycle = indexing && indexCycle(t, indexing, robot.id);
  // The reference is the reading with the part lying the way it should in the carton.
  // Pick with the difference, then unwind to zero after lift. Never turn inside SYNC.
  const reference = edges ? "#PouchAngle" : "#LogoReference";
  const half = edges ? 90 : 180;
  const turn = (target: "#PickA" | "0") => [
    `        G01 W${target === "0" ? target : `[${target}]`} F[#Speed]`,
    "        G93",
    `        assert(#abs(#${robot.id}.W - ${target}) <= 0.1, "${t("templates.pack.wrist")}")`,
  ];
  const c = CARTONS;
  const owner = `"${robot.id}"`;
  const parts = `"${vision.job}"`;
  const cartons = `"${c.job}"`;
  const start = [
    ...(pack ? [
      `assert(#${robot.id}.Simulated == 1, "${t("templates.pack.simOnly")}")`,
      "#Taken0 = #Practice.Taken", "#Released0 = #Practice.PutDown",
    ] : indexing ? [
      `; ${t("templates.index.title")}`,
      `assert(#Checked == 1 OR #${robot.id}.Simulated == 1, "${t("templates.program.assert")}")`,
    ] : header(t, "pack", robot, [t("templates.pack.c2", { job: vision.job, cartons: c.job })])),
    // Address the same robot we checked even if the active device changed.
    ...(cycle ? [`SELECT ${robot.id}`] : []),
    ...(turned ? [
      `; ${t(edges ? "templates.pack.edges.c" : pack ? "templates.pack.marked" : "templates.pack.referenceHint")}`,
      `assert(#abs(${reference}) <= ${half}, "${t(edges ? "templates.pack.angleRange" : "templates.pack.range")}")`,
      "G93",
      // An unset GScript field reads as its own name. Explain a missing axis
      // before any arithmetic (or motion) rather than showing a numeric error.
      `assert(#${robot.id}.W != "${robot.id}.W", "${t("templates.pack.wrist")}")`,
      "G90",
    ] : []),
    line(`#Lift = ${LIFT}`, t("templates.program.lift")),
    line("#PartZ = #Part.Z", t("templates.program.partZ")),
    `; ${t("templates.carton.c")}`,
    cycle ? `assert(#CartonDepth >= 0 AND #Layers >= 1 AND (#Layers == 1 OR #Layers * #PartThickness <= #CartonDepth), "${t("templates.carton.check")}")`
      : `assert(#CartonDepth >= 0, "${t("templates.carton.checkDepth")}")`,
    "#TravelZ = #max(#PartZ, #Box.0.Z + #CartonDepth) + #Lift",
    ...(robot.workspace ? [`assert(#TravelZ <= ${travelTop(robot.workspace, robot.geometry)}, "${t("templates.carton.high")}")`] : []),
    "#Made = 0",
    "",
    ...(cycle?.preflight ?? []),
    ...(cycle && !turned ? ["G90"] : []),
    line("G28", t("templates.program.home")),
  ];
  const claim = [
    `    ; ${t(pack ? "templates.pack.part.practice" : "templates.pack.part")}`,
    `    claimObject(${parts}, #P, ${owner}, ${pack ? `-1000, 15, ${-PARTS_Y}, ${PARTS_Y}` : "#BeltFrom.X, #BeltTo.X, #BeltFrom.Y, #BeltTo.Y"})`,
  ];
  // Nothing in the area is normal between parts. Say it once when it lasts, about 10 s: the
  // area, the belt's speed or the job may be wrong, and the robot just stands there.
  const idle = [
    "#Idle = #Idle + 1",
    "IF #Idle == 500",
    `    logMessage("${t(pack ? "templates.pack.idle.practice" : "templates.pack.idle", { job: vision.job })}")`,
    "ENDIF",
  ];
  // Over a deep carton the robot travels far above the belt. Going all the way down and up
  // while it follows a part could take longer than the part stays in reach.
  const low = [
    `; ${t("templates.carton.low")}`,
    "IF #TravelZ > #PartZ + #Lift",
    pack ? "    G01 X0 Y0 Z[#TravelZ] F[#Speed]"
      : "    G01 X[(#BeltFrom.X + #BeltTo.X) / 2] Y[(#BeltFrom.Y + #BeltTo.Y) / 2] Z[#TravelZ] F[#Speed]",
    "    G01 Z[#PartZ + #Lift]",
    "ENDIF",
  ];
  const pick = [
    ...(turned ? [
      edges ? `        assert(#P.AngleKnown == 1, "${t("templates.pack.noEdges")}")`
        : `        assert(#P.Directed == 1, "${t("templates.pack.direction")}")`,
      `        #PickA = #P.A - ${reference}`,
      `        IF #PickA > ${half}`,
      `            #PickA = #PickA - ${2 * half}`,
      "        ENDIF",
      `        IF #PickA < -${half}`,
      `            #PickA = #PickA + ${2 * half}`,
      "        ENDIF",
      ...turn("#PickA"),
    ] : []),
    `        ${line("SYNC #P.Belt AT #P.Time", t("templates.belt.follow"))}`,
    "        G01 X[#P.X] Y[#P.Y] Z[#PartZ + #Lift] F[#Speed]",
    "        G01 Z[#PartZ]",
    ...(cycle ? [`        ${cycle.ready}`] : []),
    `        ${line(vacuum.on, t("templates.program.on"))}`,
    "        G04 P100",
    "        G01 Z[#PartZ + #Lift]",
    `        ${line("SYNC OFF", t("templates.belt.release"))}`,
    `        ${line("G01 Z[#TravelZ]", t("templates.carton.up"))}`,
    ...(pack ? [`        assert(#Practice.Taken == #Taken0 + #Made + 1, "${t("templates.feeder.miss")}")`] : []),
    `        completeObject(${parts}, #P.UID, ${owner})`,
    ...(turned ? turn("0") : []),
  ];
  const released = pack ? [
    `        assert(#Practice.PutDown == #Released0 + #Made + 1, "${t("templates.feeder.release")}")`,
  ] : [];
  const source = [
    ...start,
    ...(cycle ? [] : [...low, "#Idle = 0"]),
    "WHILE 1",
    ...(cycle ? [
      ...indent(cycle.advance, 4),
      "    FOR #Layer = 0 TO (#Layers - 1)",
      ...indent([
        "    FOR EACH #Slot IN #Box",
        `        ${line("#SlotZ = #Slot_current_Z + #Layer * #PartThickness", t("templates.carton.layer"))}`,
        ...indent(low, 8),
        "        #Idle = 0",
        "        WHILE 1",
        `            ${cycle.ready}`,
        ...indent(claim, 8),
        "            IF #P.Found == 1",
        "                BREAK",
        "            ENDIF",
        ...indent(idle, 12),
        "            delay(20)",
        "        ENDWHILE",
        ...pick,
        `        ${cycle.ready}`,
        "        G01 X[#Slot_current_X] Y[#Slot_current_Y] Z[#TravelZ] F[#Speed]",
        `        ${cycle.ready}`,
        "        G01 Z[#SlotZ]",
        `        ${cycle.ready}`,
        `        ${line(vacuum.off, t("templates.program.off"))}`,
        "        G04 P100",
        "        G01 Z[#TravelZ]",
        "        G93",
        `        ${cycle.lifted}`,
        ...released,
        `        ${cycle.ready}`,
        "        #Made = #Made + 1",
        "        #Filled = #Filled + 1",
        "    ENDFOR",
      ], 4),
      "    ENDFOR",
      "    #Full = #Full + 1",
    ] : [
      ...claim,
      "    IF #P.Found == 1",
      "        #Idle = 0",
      ...pick,
      `        ; ${t("templates.pack.place")}`,
      `        claimObject(${cartons}, #S, ${owner}, -1000, ${pack ? 120 : 1000}, -1000, 1000)`,
      ...(pack ? ["        #Waits = 0"] : []),
      "        WHILE #S.Found == 0",
      ...(pack ? ["            #Waits = #Waits + 1", `            assert(#Waits < 1000, "${t("templates.pack.timeout")}")`] : []),
      `            ${line("delay(20)", t("templates.pack.wait"))}`,
      `            claimObject(${cartons}, #S, ${owner}, -1000, ${pack ? 120 : 1000}, -1000, 1000)`,
      "        ENDWHILE",
      "        SYNC #S.Belt AT #S.Time",
      "        G01 X[#S.X] Y[#S.Y] Z[#TravelZ] F[#Speed]",
      "        G01 Z[#S.Z]",
      `        ${line(vacuum.off, t("templates.program.off"))}`,
      "        G04 P100",
      "        G01 Z[#TravelZ]",
      "        SYNC OFF",
      ...released,
      `        completeObject(${cartons}, #S.UID, ${owner})`,
      "        #Made = #Made + 1",
      ...indent(low, 8),
      "    ELSE",
      ...indent(idle, 8),
      `        ${line("delay(20)", t("templates.belt.again"))}`,
      "    ENDIF",
    ]),
    "ENDWHILE",
    "",
  ].join("\n");
  const counts = `#${c.list}.Cartons`;
  const lineSource = cycle ? [
    `; ${t("templates.index.camera")}`,
    "WHILE 1",
    `    ${line(`captureAndDetect(${parts})`, t("templates.pack.line.look"))}`,
    "    delay(200)",
    "ENDWHILE",
    "",
  ].join("\n") : [
    `; ${t("templates.pack.line.c1")}`,
    `; ${t("templates.pack.line.c2", { signal: c.signal })}`,
    `; ${t("templates.pack.line.c3")}`,
    "#Boxes = 0",
    "#Full = 0",
    "#Short = 0",
    line(`clearObjects("${c.list}")`, t("templates.pack.line.clear")),
    "WHILE 1",
    `    ${line(`captureAndDetect(${parts})`, t("templates.pack.line.look"))}`,
    `    ${line(`waitSensor(${cartons}, #Seen, 300)`, t("templates.pack.line.seen"))}`,
    "    IF #Seen.Found == 1",
    `        ${line(`addCarton(${cartons}, #Seen, #Box)`, t("templates.pack.line.add"))}`,
    "        #Boxes = #Boxes + 1",
    "    ENDIF",
    "    IF #Boxes > 0",
    `        ${line(`#Full = ${counts}.Full`, t("templates.pack.line.full"))}`,
    `        ${line(`#Short = ${counts}.Short`, t("templates.pack.line.short"))}`,
    "    ENDIF",
    "ENDWHILE",
    "",
  ].join("\n");
  return {
    vars: [
      ...(pack || indexing ? [{ name: "PackingCapacity", value: number(spec.rows * spec.columns * (indexing ? carton.layers ?? 1 : 1)), persistent: true }] : []),
      { name: "CartonDepth", value: number(carton.depth ?? 0), persistent: true },
      ...(indexing ? [
        { name: "Layers", value: number(carton.layers ?? 1), persistent: true },
        { name: "PartThickness", value: number(carton.thickness ?? 0), persistent: true },
      ] : []),
      ...(edges ? [{ name: "PouchAngle", value: number(answers.pouchAngle ?? 0), persistent: true }] : []),
      ...(directed ? [{ name: "LogoReference", value: number(answers.logoReference ?? 0), persistent: true }] : []),
      // The height of a pick. The practice belt is where the carton stands on the simulator.
      { name: "Part", value: point(0, 0, carton.practice ? spec.first.z : pickPositions(robot.workspace).partZ), persistent: true },
      ...(pack ? [] : [
        { name: "BeltFrom", value: { type: "point3" as const, value: beltFrom }, persistent: true },
        { name: "BeltTo", value: { type: "point3" as const, value: beltTo }, persistent: true },
      ]),
      { name: "BoxFirst", value: { type: "point3", value: spec.first }, persistent: true },
      { name: "BoxRowEnd", value: { type: "point3", value: spec.rowEnd }, persistent: true },
      { name: "BoxLastRow", value: { type: "point3", value: spec.lastRow }, persistent: true },
      { name: "Box", value: trayValue(trayPoints(spec)), persistent: true },
    ],
    program: { name: t("templates.pack.program"), source },
    more: [{ name: t("templates.pack.line"), source: lineSource }],
    indexing,
  };
}

/** Speed the operator may choose, mm/s, and the speed a new cell starts with. */
const SPEED = { min: 20, max: 300, step: 10, start: 100 };
/**
 * A belt does not wait: at 200 mm/s the simulated robot falls behind the practice belt (a
 * part every 2.5 s) and lets about one part in seven ride past; at 300 it keeps up.
 */
const BELT_SPEED = { min: 50, max: 500, step: 10, start: 300 };

/**
 * Everything one template adds to a new project, written for `robot`. `vision` is the job
 * the camera templates read (the practice job on the simulator).
 */
export function buildPlan(
  template: CellTemplateId,
  t: Translate,
  robot: PlanRobot,
  answers: TemplateAnswers,
  vision: PlanVision | null,
): CellPlan {
  const needVision = (): PlanVision => {
    if (!vision) throw new Error(`the ${template} template needs a vision job`);
    return vision;
  };
  const made: Pick<CellPlan, "vars" | "program"> & Partial<Pick<CellPlan, "more" | "indexing">> =
    template === "feeder" ? feederPlan(t, robot, needVision(), answers.feeder) :
    template === "pickPlace"
      ? pickPlacePlan(t, robot)
      : template === "sort"
        ? sortPlan(t, robot, needVision())
        : template === "belt"
          ? beltPlan(t, robot, needVision())
          : template === "pack"
            ? packPlan(t, robot, needVision(), answers)
            : trayPlan(t, robot, answers);
  const values: OperatorValue[] = [{ var: "Made", label: t("templates.operator.made"), unit: t("templates.operator.pieces") }];
  if (template === "feeder") values.push(
    { var: "PickX", label: "X", unit: "mm" },
    { var: "PickY", label: "Y", unit: "mm" },
    { var: "PickA", label: t("templates.feeder.angle"), unit: "°" },
  );
  if (template === "belt") values.push({ var: "Missed", label: t("templates.operator.missed"), unit: t("templates.operator.pieces") });
  if (template === "pack") {
    values.push({ var: "Full", label: t("templates.operator.full"), unit: t("templates.operator.cartons") });
    if (answers.indexing) values.push({ var: "Filled", label: t("templates.index.filled"), unit: t("templates.operator.pieces") });
    else values.push({ var: "Short", label: t("templates.operator.short"), unit: t("templates.operator.cartons") });
  }
  const indexing = made.indexing;
  const speed = template === "belt" || template === "pack" ? BELT_SPEED : SPEED;
  return {
    template,
    // `#Checked` is a project variable, not a line of the program: the Control panel ticks it
    // (Taught points) once the positions were checked on the real robot.
    vars: [
      { name: "Speed", value: number(speed.start), persistent: true },
      ...(template === "feeder" ? [] : [{ name: "Checked", value: number(0), persistent: true }]),
      ...made.vars,
    ],
    program: made.program,
    more: made.more ?? [],
    ...(indexing ? { indexing } : {}),
    cartons: template !== "pack" || (indexing && indexing.drive !== "practice") ? null : {
      ...CARTONS, signal: indexing?.present ?? CARTONS.signal,
      speed: answers.packing?.outfeed ?? indexing?.speed ?? CARTONS.speed,
      length: answers.packing?.length ?? CARTONS.length, every: boxPitch,
    },
    operator: {
      product: t(`templates.${template}.product`),
      values,
      inputs: [{ var: "Speed", label: t("templates.operator.speed"), unit: "mm/s", min: speed.min, max: speed.max, step: speed.step }],
      camera: vision?.jobId ?? null,
    },
    countVar: "Made",
  };
}
