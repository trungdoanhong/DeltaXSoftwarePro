// The GScript program of a touch script. The steps stay in the screen's pixels
// (`Tap(540, 1200)`), so the program reads like the test it is; small functions at its top
// turn a pixel into a place on the robot, following a screen that is turned or tilted, and
// touch it. Heights, speeds and times are variables at the top. The program stops at its
// first lines until the user has checked it, except on a simulated robot. Pure.

import { own, robotPrefix } from "../../sdk";
import { mm, toRobot, type P3, type Px, type Screen } from "./screen";
import { stepPixels, type Keyboard, type Step } from "./steps";

export interface Motion {
  /** mm above the screen between touches. */
  hover: number;
  /** mm the pen is pushed into the screen: only as far as its spring tip gives. */
  press: number;
  /** mm the pen lifts between the two taps of a double tap. */
  lift: number;
  /** mm above the highest point of the screen the tool travels at. */
  clearance: number;
  /** mm/s between touches, and going down and up. */
  speed: number;
  touchSpeed: number;
  /** ms a tap stays down, between the taps of a double tap, before a camera check. */
  tapMs: number;
  gapMs: number;
  settleMs: number;
}

export const MOTION: Motion = { hover: 5, press: 0.3, lift: 1.5, clearance: 20, speed: 150, touchSpeed: 30, tapMs: 60, gapMs: 80, settleMs: 500 };

/** What each value may be: a pen pushed further than its spring gives breaks a screen. */
export const LIMITS: Record<keyof Motion, [number, number]> = {
  hover: [2, 50],
  press: [0, 1],
  lift: [0.5, 10],
  clearance: [5, 200],
  speed: [1, 1000],
  touchSpeed: [1, 200],
  tapMs: [10, 5000],
  gapMs: [10, 5000],
  settleMs: [0, 60000],
};

/** The motion values that are out of range. */
export function motionProblems(motion: Motion): (keyof Motion)[] {
  return (Object.keys(LIMITS) as (keyof Motion)[]).filter((key) => {
    const [lo, hi] = LIMITS[key];
    return !(motion[key] >= lo && motion[key] <= hi);
  });
}

/** Several devices in a jig: how many in a row and in a column, and the step between them. */
export interface Tray {
  cols: number;
  rows: number;
  /** From one device to the next in a row, and from one row to the next, robot mm. */
  col: P3;
  row: P3;
}

export const ONE_DEVICE: Tray = { cols: 1, rows: 1, col: { x: 0, y: 0, z: 0 }, row: { x: 0, y: 0, z: 0 } };
export const MAX_DEVICES = 20;

export interface ProgramTexts {
  title: string;
  check: string;
  hover: string;
  press: string;
  lift: string;
  speed: string;
  touchSpeed: string;
  tapMs: string;
  gapMs: string;
  settleMs: string;
  loops: string;
  safeZ: string;
  screen: string;
  trayCols: string;
  trayRows: string;
  colStep: string;
  rowStep: string;
  device: string;
  fails: string;
  assertChecked: string;
  assertPress: string;
  assertHover: string;
  assertSafe: string;
  spot: string;
  over: string;
  home: string;
  nextDevice: string;
  type: string;
  checkStep: string;
  checkFailed: string;
  park: string;
  done: string;
  doneFails: string;
}

export interface TouchRequest {
  texts: ProgramTexts;
  screen: Screen;
  motion: Motion;
  steps: Step[];
  keyboard: Keyboard;
  /** Times the whole script runs, and ms between two runs. */
  loops: number;
  loopWait: number;
  tray: Tray;
  /** Let the program run unchecked on this robot when it is a simulator (a plain name). */
  simulator: string | null;
  /** The robot it is written for, when it is known. */
  robot?: string | null;
  /** The taught point the tool waits at while the camera looks, when there is one. */
  park: string | null;
}

const PLAIN = /^[A-Za-z_][A-Za-z0-9_]*$/;
const quote = (s: string) => s.replace(/["\r\n]/g, " ");

/** The devices of a tray as offsets from the first one, row by row. */
export function deviceOffsets(tray: Tray): P3[] {
  const offsets: P3[] = [];
  for (let r = 0; r < Math.max(1, tray.rows); r++) {
    for (let c = 0; c < Math.max(1, tray.cols); c++) {
      offsets.push({ x: c * tray.col.x + r * tray.row.x, y: c * tray.col.y + r * tray.row.y, z: c * tray.col.z + r * tray.row.z });
    }
  }
  return offsets;
}

/** The highest point of the screens of every device, robot mm. */
export function highest(screen: Screen, tray: Tray): number {
  const corners: Px[] = [
    [0, 0],
    [screen.width, 0],
    [0, screen.height],
    [screen.width, screen.height],
  ];
  const top = Math.max(...corners.map((c) => toRobot(screen, c).z));
  return top + Math.max(...deviceOffsets(tray).map((o) => o.z));
}

/** The height the tool travels at: clear of every screen, and no higher than the robot reaches. */
export function safeZ(screen: Screen, tray: Tray, motion: Motion, zMax: number | null): number {
  const wanted = highest(screen, tray) + motion.hover + motion.clearance;
  return mm(zMax === null ? wanted : Math.min(wanted, zMax));
}

export interface Reach {
  /** Touches outside the robot's radius. */
  outside: number;
  /** A height (pressed, hovering or travelling) the robot cannot go to. */
  height: boolean;
}

/** Whether the robot reaches every touch of the script on every device. */
export function reach(request: Pick<TouchRequest, "screen" | "motion" | "steps" | "keyboard" | "tray">, workspace: { radius: number; zMin: number; zMax: number } | null): Reach {
  if (!workspace) return { outside: 0, height: false };
  const { screen, motion, tray } = request;
  const pixels = request.steps.flatMap((s) => stepPixels(s, request.keyboard));
  let outside = 0;
  let height = highest(screen, tray) + motion.hover > workspace.zMax;
  for (const offset of deviceOffsets(tray)) {
    for (const px of pixels) {
      const p = toRobot(screen, px);
      const [x, y, z] = [p.x + offset.x, p.y + offset.y, p.z + offset.z];
      if (Math.hypot(x, y) > workspace.radius) outside++;
      if (z - motion.press < workspace.zMin || z + motion.hover > workspace.zMax) height = true;
    }
  }
  return { outside, height };
}

const FUNCTIONS = (t: ProgramTexts) => `; ${t.spot}
FUNCTION Spot(px, py)
    #TX = #AX + (#BX - #AX) * #px / #W + (#CX - #AX) * #py / #H + #DevX
    #TY = #AY + (#BY - #AY) * #px / #W + (#CY - #AY) * #py / #H + #DevY
    #TZ = #AZ + (#BZ - #AZ) * #px / #W + (#CZ - #AZ) * #py / #H + #DevZ
ENDFUNCTION

; ${t.over}
FUNCTION Over(px, py)
    Spot(#px, #py)
    IF #High == 1
        G01 X[#TX] Y[#TY] Z[#SafeZ] F[#Speed]
        #High = 0
    ENDIF
    G01 X[#TX] Y[#TY] Z[#TZ + #Hover] F[#Speed]
ENDFUNCTION

FUNCTION Away()
    G01 Z[#SafeZ] F[#Speed]
    #High = 1
ENDFUNCTION

FUNCTION Down()
    G01 Z[#TZ - #Press] F[#TouchSpeed]
ENDFUNCTION

FUNCTION Up()
    G01 Z[#TZ + #Hover] F[#TouchSpeed]
ENDFUNCTION

FUNCTION Tap(px, py)
    Over(#px, #py)
    Down()
    G04 P[#TapMs]
    Up()
ENDFUNCTION

FUNCTION DoubleTap(px, py)
    Over(#px, #py)
    Down()
    G04 P[#TapMs]
    G01 Z[#TZ + #Lift] F[#TouchSpeed]
    G04 P[#GapMs]
    Down()
    G04 P[#TapMs]
    Up()
ENDFUNCTION

FUNCTION LongPress(px, py, ms)
    Over(#px, #py)
    Down()
    G04 P[#ms]
    Up()
ENDFUNCTION

FUNCTION Slide(qx, qy, ms)
    LOCAL #fromX = #TX
    LOCAL #fromY = #TY
    LOCAL #fromZ = #TZ
    Spot(#qx, #qy)
    LOCAL #far = #sqrt((#TX - #fromX) ^ 2 + (#TY - #fromY) ^ 2 + (#TZ - #fromZ) ^ 2)
    LOCAL #feed = #round(#max(1, #far * 1000 / #max(1, #ms)))
    G01 X[#TX] Y[#TY] Z[#TZ - #Press] F[#feed]
ENDFUNCTION

FUNCTION Swipe(px, py, qx, qy, ms)
    Over(#px, #py)
    Down()
    Slide(#qx, #qy, #ms)
    Up()
ENDFUNCTION

FUNCTION Drag(px, py, qx, qy, hold, ms)
    Over(#px, #py)
    Down()
    G04 P[#hold]
    Slide(#qx, #qy, #ms)
    G04 P[#TapMs]
    Up()
ENDFUNCTION`;

/** The fastest a swipe or a drag of the script asks the pen to go along the screen, mm/s. */
export function fastestSlide(screen: Screen, steps: Step[]): number {
  let fastest = 0;
  for (const step of steps) {
    if (step.kind !== "swipe" && step.kind !== "drag") continue;
    const [a, b] = [toRobot(screen, [step.x, step.y]), toRobot(screen, [step.x2, step.y2])];
    fastest = Math.max(fastest, (Math.hypot(b.x - a.x, b.y - a.y, b.z - a.z) * 1000) / Math.max(1, step.ms));
  }
  return fastest;
}

/** Above this a robot hardly follows: the swipe takes longer than asked. */
export const FAST_SLIDE = 500;

/** The GScript of one step, without its indentation. `number` counts the steps from 1. */
function stepLines(step: Step, number: number, request: TouchRequest): string[] {
  const t = request.texts;
  const n = (v: number) => String(Math.round(v));
  switch (step.kind) {
    case "tap":
      return [`Tap(${n(step.x)}, ${n(step.y)})`];
    case "doubleTap":
      return [`DoubleTap(${n(step.x)}, ${n(step.y)})`];
    case "longPress":
      return [`LongPress(${n(step.x)}, ${n(step.y)}, ${n(step.ms)})`];
    case "swipe":
      return [`Swipe(${n(step.x)}, ${n(step.y)}, ${n(step.x2)}, ${n(step.y2)}, ${n(step.ms)})`];
    case "drag":
      return [`Drag(${n(step.x)}, ${n(step.y)}, ${n(step.x2)}, ${n(step.y2)}, ${n(step.hold)}, ${n(step.ms)})`];
    case "wait":
      return [`G04 P${n(step.ms)}`];
    case "type": {
      const lines = [`; ${t.type}: "${quote(step.text)}"`];
      for (const px of stepPixels(step, request.keyboard)) lines.push(`Tap(${n(px[0])}, ${n(px[1])})`);
      return lines;
    }
    case "check": {
      const job = quote(step.job.trim());
      const list = "#VisionLists.Touch";
      const failed =
        step.expect === "found"
          ? `${list}.Count == 0`
          : step.expect === "pass"
            ? `${list}.Count == 0 OR ${list}.0.Pass != 1`
            : `${list}.Count == 0 OR ${list}.0.Text != "${quote(step.text)}"`;
      const message = `${t.checkFailed} ${number} (${job})`;
      const lines = [`; ${t.checkStep} ${number}: ${job}`, "Away()"];
      if (request.park) lines.push(`G01 X[#${request.park}.X] Y[#${request.park}.Y] Z[#${request.park}.Z] F[#Speed]    ; ${t.park}`);
      lines.push("G04 P[#SettleMs]", `detect("${job}", "Touch")`);
      if (step.log) lines.push(`IF ${list}.Count > 0`, `    readDetection("Touch", 0, "T")`, `    logPart("T")`, "ENDIF");
      lines.push(`IF ${failed}`);
      if (step.onFail === "stop") lines.push(`    assert(0, "${quote(message)}")`);
      else lines.push("    #Fails = #Fails + 1", `    logMessage("${quote(message)}")`);
      lines.push("ENDIF");
      if (request.park) lines.push("Away()");
      return lines;
    }
    case "repeat":
      return [`FOR #Again${number} = 1 TO ${n(step.times)}`];
    case "end":
      return ["ENDFOR"];
  }
}

const pad = (line: string, comment: string) => `${line.padEnd(22)} ; ${comment}`;

/** The program of a touch script. The request is taken as checked (`stepProblems`, `reach`). */
export function touchProgram(request: TouchRequest, zMax: number | null = null): string {
  const { texts: t, screen: s, motion: m, tray } = request;
  const devices = Math.max(1, tray.cols) * Math.max(1, tray.rows);
  const counts = request.steps.some((step) => step.kind === "check" && step.onFail === "count");
  const checks = request.steps.some((step) => step.kind === "check");
  const out: string[] = [`; ${t.title}`, `; ${t.check}`, ""];
  out.push(pad(`#Hover = ${mm(m.hover)}`, t.hover), pad(`#Press = ${mm(m.press)}`, t.press), pad(`#Lift = ${mm(m.lift)}`, t.lift));
  // Speeds are whole numbers: some robots take no decimals in F.
  out.push(pad(`#Speed = ${Math.round(m.speed)}`, t.speed), pad(`#TouchSpeed = ${Math.round(m.touchSpeed)}`, t.touchSpeed));
  out.push(pad(`#TapMs = ${Math.round(m.tapMs)}`, t.tapMs), pad(`#GapMs = ${Math.round(m.gapMs)}`, t.gapMs));
  if (checks) out.push(pad(`#SettleMs = ${Math.round(m.settleMs)}`, t.settleMs));
  out.push(pad(`#Loops = ${Math.max(1, Math.round(request.loops))}`, t.loops), pad(`#SafeZ = ${safeZ(s, tray, m, zMax)}`, t.safeZ), "");
  out.push(`; ${t.screen}`, `#W = ${s.width}`, `#H = ${s.height}`);
  for (const [name, p] of [["A", s.a], ["B", s.b], ["C", s.c]] as const) out.push(`#${name}X = ${mm(p.x)}`, `#${name}Y = ${mm(p.y)}`, `#${name}Z = ${mm(p.z)}`);
  if (devices > 1) {
    out.push("", pad(`#TrayCols = ${Math.max(1, tray.cols)}`, t.trayCols), pad(`#TrayRows = ${Math.max(1, tray.rows)}`, t.trayRows));
    out.push(`; ${t.colStep}`, `#ColDX = ${mm(tray.col.x)}`, `#ColDY = ${mm(tray.col.y)}`, `#ColDZ = ${mm(tray.col.z)}`);
    out.push(`; ${t.rowStep}`, `#RowDX = ${mm(tray.row.x)}`, `#RowDY = ${mm(tray.row.y)}`, `#RowDZ = ${mm(tray.row.z)}`);
  }
  out.push("", `; ${t.device}`, "#DevX = 0", "#DevY = 0", "#DevZ = 0", "#High = 1");
  if (counts) out.push(pad("#Fails = 0", t.fails));
  out.push("");
  const simulated = request.simulator && PLAIN.test(request.simulator) ? ` OR #${request.simulator}.Simulated == 1` : "";
  out.push(`assert(#Checked == 1${simulated}, "${quote(t.assertChecked)}")`);
  out.push(`assert(#Press >= 0 AND #Press <= ${LIMITS.press[1]}, "${quote(t.assertPress)}")`);
  out.push(`assert(#Hover >= ${LIMITS.hover[0]}, "${quote(t.assertHover)}")`);
  out.push(`assert(#SafeZ >= ${mm(highest(s, tray))} + #Hover, "${quote(t.assertSafe)}")`);
  out.push("", FUNCTIONS(t), "", pad("G28", t.home), "Away()");

  let depth = 0;
  const emit = (line: string) => out.push("    ".repeat(depth) + line);
  emit("FOR #Loop = 1 TO #Loops");
  depth++;
  if (devices > 1) {
    emit("FOR #TrayRow = 0 TO (#TrayRows - 1)");
    depth++;
    emit("FOR #TrayCol = 0 TO (#TrayCols - 1)");
    depth++;
    emit(`; ${t.nextDevice}`);
    emit("#DevX = #TrayCol * #ColDX + #TrayRow * #RowDX");
    emit("#DevY = #TrayCol * #ColDY + #TrayRow * #RowDY");
    emit("#DevZ = #TrayCol * #ColDZ + #TrayRow * #RowDZ");
    emit("Away()");
  }
  const base = depth;
  request.steps.forEach((step, index) => {
    if (step.kind === "end") depth = Math.max(base, depth - 1);
    for (const line of stepLines(step, index + 1, request)) emit(line);
    if (step.kind === "repeat") depth++;
  });
  depth = base;
  if (devices > 1) {
    depth--;
    emit("ENDFOR");
    depth--;
    emit("ENDFOR");
  }
  if (request.loopWait > 0) {
    emit(`IF #Loop < #Loops`);
    emit(`    G04 P${Math.round(request.loopWait)}`);
    emit("ENDIF");
  }
  depth--;
  emit("ENDFOR");
  out.push("Away()");
  if (counts) out.push(`logMessage("${quote(t.doneFails)}")`, "logMessage(#Fails)");
  else out.push(`logMessage("${quote(t.done)}")`);
  return own(robotPrefix("Touch", request.robot ?? request.simulator), out.join("\n") + "\n");
}
