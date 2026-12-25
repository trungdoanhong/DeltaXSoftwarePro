// The palletizing program: GScript the engineer reads. The places of one layer and of the
// layer above are a table in the program (pallet mm), the count of boxes already on the
// pallet is a project variable kept over a restart, and every height, speed and wait is a
// variable at the top. The same text with `trial` is what the page tries on the robot's
// simulated twin: no waits, from an empty pallet, until it is full.

import { familyOf, plainId, readInputLine, readyLine, signalOff, toRobot, type Family, type Placement, type Signal, type ToolLines, type V3 } from "./cell";
import { firstLayer, layer, placeOrder, stack, stats, type Design, type Place } from "./pattern";
import { own, type Robot, type WorkFrame } from "../../sdk";

export type SourceKind = "fixed" | "vision";

export interface Source {
  kind: SourceKind;
  /** The taught point (name without #) where the tool's tip grips a box: its X Y Z for a fixed place, its Z for Vision. */
  point: string;
  /** A fixed place: the signal that a box is there (none: always). */
  ready: Signal;
  /** Vision: the job that takes the picture and the list its parts are on. */
  job: string;
  list: string;
}

export interface Moves {
  /** mm above a place the box goes straight down from, slowly. */
  approach: number;
  /** mm above the pallet's boards the tool travels at over the pallet (over the full stack). */
  clear: number;
  /** Robot Z the tool rises to after a pick, before it goes over to the pallet. */
  travelZ: number;
  /** mm/s between places, and for the last part down and the first part up. */
  speed: number;
  slow: number;
  /** Degrees about the vertical the tool is turned at the pick, and added to every place. */
  pickTurn: number;
  placeTurn: number;
  gripMs: number;
  releaseMs: number;
}

export interface Full {
  /** Set while the pallet is full: a PLC bit, a variable or none (the program's own `#<key>_Full` always). */
  signal: Signal;
  /** A new pallet: the operator sets the count to 0 (page, Variables panel, operator screen), or a PLC bit goes on. */
  newPallet: Signal;
  /** At a full pallet: wait for a new one and go on, or end the program. */
  then: "wait" | "stop";
}

export interface Job {
  name: string;
  /** Letters and digits: the program's variables begin with `Pallet<key>_`. */
  key: string;
  design: Design;
  placement: Placement;
  /** A named tool of an arm to use, or null. */
  toolName: string | null;
  tool: ToolLines;
  /** The axis that turns a box on a Delta X robot ("W"), or none. An arm turns with V. */
  turnAxis: "none" | "W";
  source: Source;
  moves: Moves;
  full: Full;
}

export const MOVES: Moves = { approach: 100, clear: 900, travelZ: 1000, speed: 300, slow: 60, pickTurn: 0, placeTurn: 0, gripMs: 300, releaseMs: 300 };

/** Comments of the program, in the user's language (text.ts). */
export interface ProgramWords {
  title: (name: string, layers: number, perLayer: number, boxes: number) => string;
  check: string;
  checkFail: string;
  pallet: string;
  boxH: string;
  perLayer: string;
  layers: string;
  total: string;
  frame: (name: string) => string;
  corner: string;
  turn: string;
  moves: string;
  approach: string;
  clear: string;
  travelZ: string;
  speed: string;
  slow: string;
  pickTurn: string;
  placeTurn: string;
  grip: string;
  release: string;
  count: (v: string) => string;
  countBad: string;
  pick: string;
  pickPoint: (p: string) => string;
  home: string;
  ready: string;
  swing: string;
  over: string;
  tool: string;
  full: string;
  fullMsg: string;
  waitNew: string;
  stopFull: string;
  table: string;
  layerA: string;
  layerB: string;
  waitBox: string;
  vision: string;
  visionNone: string;
  place: string;
  counted: string;
  trial: string;
}

const ownPrefix = (job: Job) => `Pallet${job.key}`;
export const varPrefix = (job: Job) => `${ownPrefix(job)}_`;
export const countVar = (job: Job) => `${varPrefix(job)}Done`;

const num = (v: number) => {
  const r = Math.round(v * 100) / 100;
  return String(r === 0 ? 0 : r);
};

export interface Written {
  source: string;
  boxes: number;
  /** The tool at every place, pallet mm: at the box's top and above it at the approach, for the reach. */
  places: V3[];
}

export type WriteProblem = "noRobot" | "robotId" | "frame" | "toolLines" | "point" | "vision" | "turn" | "pattern" | "key";

/** The places as the program's table holds them: the first layer and the one above, in their order. */
export function tables(d: Design): [Place[], Place[]] {
  return [placeOrder(d, layer(d, 0)), placeOrder(d, layer(d, 1))];
}

/** Why a program cannot be written for this robot, or null. */
export function writeProblem(job: Job, robot: Robot | null, frames: WorkFrame[], points: { name: string }[]): WriteProblem | null {
  if (!robot) return "noRobot";
  if (!/^[A-Za-z0-9]{1,12}$/.test(job.key)) return "key";
  const family = familyOf(robot);
  if (job.placement.frame && (family !== "arm" || !toRobot(job.placement, frames))) return "frame";
  if (!job.tool.on.trim() || !job.tool.off.trim()) return "toolLines";
  if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(job.source.point) || !points.some((p) => p.name === job.source.point)) return "point";
  if (job.source.kind === "vision" && !(job.source.job.trim() && /^[A-Za-z_][A-Za-z0-9_ ]*$/.test(job.source.list))) return "vision";
  if (job.source.ready.kind === "robot" && !plainId(robot.id)) return "robotId";
  const turns = firstLayer(job.design).some((p) => p.turned) || tables(job.design)[1].some((p) => p.turned);
  if (turns && family !== "arm" && job.turnAxis === "none") return "turn";
  if (firstLayer(job.design).length === 0) return "pattern";
  return null;
}

const indent = (lines: string[], by = "    ") => lines.map((l) => (l ? by + l : l));

/** A line with its comment after it, lined up. */
const note = (line: string, comment: string) => `${line}${" ".repeat(Math.max(1, 24 - line.length))}; ${comment}`;

/** The program. `trial`: for the dry run (no waits, from an empty pallet, ends when full). */
export function palletProgram(job: Job, robot: Robot, words: ProgramWords, trial = false): Written {
  const d = job.design;
  const family: Family = familyOf(robot);
  const arm = family === "arm";
  const inFrame = arm && !!job.placement.frame;
  const s = stats(d);
  const m = job.moves;
  const count = trial ? `${varPrefix(job)}Try` : countVar(job);
  const fullVar = `${varPrefix(job)}Full`;
  const pick = job.source.point;
  const id = robot.id;
  const out: string[] = [];
  const push = (...l: string[]) => out.push(...l);

  push(`; ${words.title(job.name, d.layers, s.perLayer, s.boxes)}`);
  if (trial) push(`; ${words.trial}`);
  push(`; ${words.check}`, "");
  push(`; ${words.pallet}`);
  push(note(`#BoxH = ${num(d.box.height)}`, words.boxH));
  push(note(`#PerLayer = ${s.perLayer}`, words.perLayer));
  push(note(`#Layers = ${d.layers}`, words.layers));
  push(note(`#Total = ${s.boxes}`, words.total));
  const over = inFrame ? toRobot(job.placement, robot.frames ?? []) : null;
  if (inFrame) {
    push(`; ${words.frame(job.placement.frame!)}`);
    if (over) {
      const c = over([d.pallet.length / 2, d.pallet.width / 2, 0]);
      push(note(`#OverX = ${num(c[0])}`, words.over), `#OverY = ${num(c[1])}`);
    }
  } else {
    push(note(`#PalX = ${num(job.placement.x)}`, words.corner));
    push(`#PalY = ${num(job.placement.y)}`);
    push(`#PalZ = ${num(job.placement.z)}`);
    push(note(`#PalTurn = ${num(job.placement.turn)}`, words.turn));
  }
  push("", `; ${words.moves}`);
  push(note(`#Approach = ${num(m.approach)}`, words.approach));
  push(note(`#ClearZ = ${num(m.clear)}`, words.clear));
  push(note(`#TravelZ = ${num(m.travelZ)}`, words.travelZ));
  push(note(`#Speed = ${num(m.speed)}`, words.speed));
  push(note(`#Slow = ${num(m.slow)}`, words.slow));
  if (arm || job.turnAxis !== "none") {
    push(note(`#PickTurn = ${num(m.pickTurn)}`, words.pickTurn));
    push(note(`#PlaceTurn = ${num(m.placeTurn)}`, words.placeTurn));
  }
  push(note(`#GripMs = ${num(m.gripMs)}`, words.grip));
  push(note(`#ReleaseMs = ${num(m.releaseMs)}`, words.release));
  push("");
  const sim = plainId(id) ? ` OR #${id}.Simulated == 1` : "";
  push(`assert(#Checked == 1${sim}, "${words.checkFail}")`);
  if (trial) push(`#${count} = 0`);
  else push(`; ${words.count(`#${count}`)}`);
  push(`assert(#${count} >= 0 AND #${count} <= #Total, "${words.countBad}")`);
  push(`; ${words.pickPoint(`#${pick}`)}`, "");

  if (arm) {
    // Around the robot, not across it: a straight line from the pick to the pallet may pass
    // by the arm's own base, where it cannot reach.
    push(`; ${words.swing}`);
    push(
      "FUNCTION Swing(x0, y0, x1, y1, v)",
      "    LOCAL #r = #sqrt(#x0 * #x0 + #y0 * #y0)",
      "    LOCAL #a = #atan2(#y1, #x1)",
      "    LOCAL #turn = #a - #atan2(#y0, #x0)",
      "    IF #turn > 180",
      "        #turn = #turn - 360",
      "    ENDIF",
      "    IF #turn < -180",
      "        #turn = #turn + 360",
      "    ENDIF",
      "    IF #turn > 5",
      "        G03 X[#r * #cos(#a)] Y[#r * #sin(#a)] I[0 - #x0] J[0 - #y0] W180 U0 V[#v] F[#Speed]",
      "    ELIF #turn < -5",
      "        G02 X[#r * #cos(#a)] Y[#r * #sin(#a)] I[0 - #x0] J[0 - #y0] W180 U0 V[#v] F[#Speed]",
      "    ENDIF",
      "ENDFUNCTION",
      "",
    );
  }
  push(note(`G28`, words.home));
  const ready = readyLine(robot);
  // Swing reads the current TCP before it queues the first arc. Wait for the
  // Ready pose to be reported so the calculation cannot use the home pose.
  if (ready) push(note(ready, words.ready), "Position", "Angle");
  if (job.toolName && arm) push(`useTool("${job.toolName}")`);
  if (job.tool.select.trim()) push(note(job.tool.select.trim(), words.tool));
  push(`#${fullVar} = 0`, "");

  // The orientation part of a move: the tool straight down, turned about the vertical.
  const turnOf = (expr: string) => (arm ? ` W180 U0 V[${expr}]` : job.turnAxis === "W" ? ` W[${expr}]` : "");
  const pickTurn = arm || job.turnAxis !== "none" ? "#PickTurn" : "";
  const placeTurn = inFrame ? "#PlaceTurn + #T" : "#PlaceTurn + #PalTurn + #T";

  push("WHILE 1 == 1");
  const loop: string[] = [];
  // A full pallet.
  loop.push(`IF #${count} >= #Total`);
  if (trial) {
    loop.push("    BREAK");
  } else {
    loop.push(`    ; ${words.full}`);
    loop.push(`    #${fullVar} = 1`);
    if (job.full.signal.kind === "plc") loop.push(`    #PLC.Out${job.full.signal.index} = 1`);
    if (job.full.signal.kind === "variable") loop.push(`    #${job.full.signal.name} = 1`);
    loop.push(`    logMessage("${words.fullMsg}")`);
    if (job.full.then === "stop") {
      loop.push(`    ; ${words.stopFull}`, "    BREAK");
    } else {
      loop.push(`    ; ${words.waitNew}`);
      if (job.full.newPallet.kind !== "none") {
        loop.push(`    WHILE ${signalOff(job.full.newPallet, id)}`, "        delay(200)", "    ENDWHILE", `    #${count} = 0`);
      } else {
        loop.push(`    WHILE #${count} >= #Total`, "        delay(500)", "    ENDWHILE");
      }
      loop.push(`    #${fullVar} = 0`);
      if (job.full.signal.kind === "plc") loop.push(`    #PLC.Out${job.full.signal.index} = 0`);
      if (job.full.signal.kind === "variable") loop.push(`    #${job.full.signal.name} = 0`);
    }
  }
  loop.push("ENDIF");

  // The place of the next box.
  loop.push("", `; ${words.table}`);
  loop.push(`#Box = #${count}`);
  loop.push("#Layer = #floor(#Box / #PerLayer)");
  loop.push("#K = #Box - #Layer * #PerLayer");
  loop.push("#Z = (#Layer + 1) * #BoxH");
  const [a, b] = tables(d);
  const cases = (places: Place[]) => {
    const l = ["SWITCH #K"];
    places.forEach((p, i) => l.push(`CASE ${i}`, `    #X = ${num(p.x)}`, `    #Y = ${num(p.y)}`, `    #T = ${p.turned ? 90 : 0}`));
    l.push("ENDSWITCH");
    return l;
  };
  const same = JSON.stringify(a) === JSON.stringify(b);
  if (same) {
    loop.push(`; ${words.layerA}`, ...cases(a));
  } else {
    loop.push("IF #Layer % 2 == 0", `    ; ${words.layerA}`, ...indent(cases(a)), "ELSE", `    ; ${words.layerB}`, ...indent(cases(b)), "ENDIF");
  }

  // Pick.
  loop.push("", `; ${words.pick}`);
  if (job.source.kind === "vision" && !trial) {
    loop.push(`; ${words.vision}`, "#Seen = 0", "WHILE #Seen == 0", `    detect("${job.source.job}", "${job.source.list}")`, `    readDetection("${job.source.list}", 0, "Box")`, "    IF #VisionItems.Box.Found == 1 THEN #Seen = #VisionItems.Box.Pass", `    IF #Seen == 0 THEN logMessage("${words.visionNone}")`, "    IF #Seen == 0 THEN delay(500)", "ENDWHILE");
    loop.push(`#PX = #VisionItems.Box.X`, `#PY = #VisionItems.Box.Y`);
    if (pickTurn) loop.push(`#PT = #PickTurn + #VisionItems.Box.A`);
  } else {
    if (job.source.ready.kind !== "none" && !trial) {
      loop.push(`; ${words.waitBox}`);
      const read = job.source.ready.kind === "robot" ? readInputLine(family, job.source.ready.index) : "";
      if (read) loop.push(read);
      loop.push(`WHILE ${signalOff(job.source.ready, id)}`, "    delay(100)");
      if (read) loop.push(`    ${read}`);
      loop.push("ENDWHILE");
    }
    loop.push(`#PX = #${pick}.X`, `#PY = #${pick}.Y`);
    if (pickTurn) loop.push(`#PT = #PickTurn`);
  }
  if (inFrame) loop.push("useFrame()");
  const pt = pickTurn ? turnOf("#PT") : "";
  if (arm && plainId(id)) loop.push(`Swing(#${id}.X, #${id}.Y, #PX, #PY, #PT)`);
  loop.push(`G01 X[#PX] Y[#PY] Z[#TravelZ]${pt} F[#Speed]`);
  loop.push(`G01 X[#PX] Y[#PY] Z[#${pick}.Z + #Approach]${pt} F[#Speed]`);
  loop.push(`G01 X[#PX] Y[#PY] Z[#${pick}.Z]${pt} F[#Slow]`);
  loop.push(job.tool.on.trim(), "G04 P[#GripMs]");
  loop.push(`G01 X[#PX] Y[#PY] Z[#${pick}.Z + #Approach]${pt} F[#Slow]`);
  loop.push(`G01 X[#PX] Y[#PY] Z[#TravelZ]${pt} F[#Speed]`);

  // Place.
  loop.push("", `; ${words.place}`);
  const placeT = turnOf(placeTurn);
  if (inFrame) {
    if (over) loop.push("Swing(#PX, #PY, #OverX, #OverY, #PT)");
    loop.push(`useFrame("${job.placement.frame}")`);
    loop.push(`G01 X[#X] Y[#Y] Z[#ClearZ]${placeT} F[#Speed]`);
    loop.push(`G01 X[#X] Y[#Y] Z[#Z + #Approach]${placeT} F[#Speed]`);
    loop.push(`G01 X[#X] Y[#Y] Z[#Z]${placeT} F[#Slow]`);
    loop.push(job.tool.off.trim(), "G04 P[#ReleaseMs]");
    loop.push(`G01 X[#X] Y[#Y] Z[#Z + #Approach]${placeT} F[#Slow]`);
    loop.push(`G01 X[#X] Y[#Y] Z[#ClearZ]${placeT} F[#Speed]`);
  } else {
    loop.push("#RX = #PalX + #X * #cos(#PalTurn) - #Y * #sin(#PalTurn)");
    loop.push("#RY = #PalY + #X * #sin(#PalTurn) + #Y * #cos(#PalTurn)");
    if (arm) loop.push("Swing(#PX, #PY, #RX, #RY, #PT)");
    loop.push(`G01 X[#RX] Y[#RY] Z[#PalZ + #ClearZ]${placeT} F[#Speed]`);
    loop.push(`G01 X[#RX] Y[#RY] Z[#PalZ + #Z + #Approach]${placeT} F[#Speed]`);
    loop.push(`G01 X[#RX] Y[#RY] Z[#PalZ + #Z]${placeT} F[#Slow]`);
    loop.push(job.tool.off.trim(), "G04 P[#ReleaseMs]");
    loop.push(`G01 X[#RX] Y[#RY] Z[#PalZ + #Z + #Approach]${placeT} F[#Slow]`);
    loop.push(`G01 X[#RX] Y[#RY] Z[#PalZ + #ClearZ]${placeT} F[#Speed]`);
  }
  loop.push(note(`#${count} = #Box + 1`, words.counted));
  push(...indent(loop), "ENDWHILE");
  if (inFrame) push("useFrame()");
  push(`G01 Z[#TravelZ] F[#Speed]`);

  // Where the tool goes over the pallet: each place, its approach and the clear height above it.
  const places: V3[] = stack(d).flatMap((p): V3[] => [
    [p.x, p.y, p.top],
    [p.x, p.y, p.top + m.approach],
    [p.x, p.y, Math.max(m.clear, p.top + m.approach)],
  ]);
  return { source: own(ownPrefix(job), out.join("\n") + "\n"), boxes: s.boxes, places };
}
