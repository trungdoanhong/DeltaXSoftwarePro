// Machine tending: the robot feeds a CNC machine from a tray of raw parts and puts the
// finished ones back, talking to the machine on I/O (its door, its chuck, the cycle). One
// gripper, so a finished part is taken out first and the raw one put in after. Where it is in
// the tray and whether a part is in the machine are project variables kept over a restart.

import { familyOf, plainId, readInputLine, readyLine, signalOff, TOOL_LINES, type Family, type Signal, type ToolLines } from "./cell";
import { own, type Robot } from "../../sdk";

/** An output: of the robot (D<n>), a bit of the PLC door, or none. */
export interface Output {
  kind: "none" | "robot" | "plc";
  index: number;
}

export interface Tray {
  /** The taught point where the tip grips the first part (row 0, column 0). */
  point: string;
  columns: number;
  rows: number;
  /** From one part to the next along the robot's X (columns) and Y (rows), mm. */
  pitchX: number;
  pitchY: number;
}

export interface Tending {
  name: string;
  key: string;
  tray: Tray;
  /** Finished parts go back into the slot their raw part came from (true), or into a second tray. */
  backToSlot: boolean;
  out: Tray;
  /** The taught point where the tip holds a part in the chuck, and the way in: from (load + approach) to the load point. */
  load: string;
  approach: [number, number, number];
  /** An arm's tool at the chuck: W U V, degrees. At the trays the tool points straight down. */
  loadTurn: [number, number, number];
  travelZ: number;
  speed: number;
  slow: number;
  gripMs: number;
  releaseMs: number;
  /** The machine: ready for a part (its cycle has ended, door can open). */
  ready: Signal;
  doorOpen: Output;
  doorIsOpen: Signal;
  doorClose: Output;
  chuckClose: Output;
  chuckIsClosed: Signal;
  chuckOpen: Output;
  start: Output;
  /** How long the cycle start is held on, ms. */
  startMs: number;
  /** ms to wait after the chuck is told to move when it has no signal back. */
  chuckMs: number;
  /** The gripper's lines. */
  tool: ToolLines;
}

const NONE_IN: Signal = { kind: "none", index: 0, name: "" };

export const TENDING: Tending = {
  name: "",
  key: "A",
  tray: { point: "PalletRaw", columns: 4, rows: 3, pitchX: 60, pitchY: 60 },
  backToSlot: true,
  out: { point: "PalletOut", columns: 4, rows: 3, pitchX: 60, pitchY: 60 },
  load: "PalletChuck",
  approach: [0, -200, 0],
  loadTurn: [180, 0, 0],
  travelZ: 900,
  speed: 250,
  slow: 40,
  gripMs: 400,
  releaseMs: 400,
  ready: { kind: "robot", index: 0, name: "" },
  doorOpen: { kind: "robot", index: 1 },
  doorIsOpen: { kind: "robot", index: 1, name: "" },
  doorClose: { kind: "robot", index: 2 },
  chuckClose: { kind: "robot", index: 3 },
  chuckIsClosed: NONE_IN,
  chuckOpen: { kind: "robot", index: 4 },
  start: { kind: "robot", index: 5 },
  startMs: 500,
  chuckMs: 800,
  tool: TOOL_LINES.arm,
};

export interface TendingWords {
  title: (name: string, parts: number) => string;
  check: string;
  checkFail: string;
  tray: string;
  out: string;
  load: string;
  moves: string;
  travelZ: string;
  speed: string;
  slow: string;
  grip: string;
  release: string;
  chuckMs: string;
  startMs: string;
  state: (slot: string, inMachine: string) => string;
  stateBad: string;
  home: string;
  ready: string;
  waitReady: string;
  door: string;
  unload: string;
  pick: string;
  loadPart: string;
  startCycle: string;
  done: string;
  trayDone: string;
  trial: string;
}

/** The line that sets an output on (1) or off (0). */
export function outputLine(o: Output, family: Family, on: boolean): string {
  if (o.kind === "plc") return `#PLC.Out${o.index} = ${on ? 1 : 0}`;
  if (o.kind !== "robot") return "";
  if (family === "arm" || family === "xs") return on ? `M03 D${o.index} W1` : `M05 D${o.index}`;
  if (family === "x3") return on ? `M03 D${o.index}` : `M05 D${o.index}`;
  return "";
}

export type TendingProblem = "noRobot" | "notArm" | "point" | "tray" | "signal" | "output" | "key" | "robotId" | "tool";

export function tendingProblem(t: Tending, robot: Robot | null, points: { name: string }[]): TendingProblem | null {
  if (!robot) return "noRobot";
  const family = familyOf(robot);
  if (family !== "arm") return "notArm";
  if (!/^[A-Za-z0-9]{1,12}$/.test(t.key)) return "key";
  const named = (n: string) => /^[A-Za-z_][A-Za-z0-9_]*$/.test(n) && points.some((p) => p.name === n);
  if (!named(t.tray.point) || !named(t.load) || (!t.backToSlot && !named(t.out.point))) return "point";
  const trays = t.backToSlot ? [t.tray] : [t.tray, t.out];
  if (!trays.every((x) => Number.isInteger(x.columns) && Number.isInteger(x.rows) && x.columns >= 1 && x.rows >= 1 && x.columns * x.rows <= 500)) return "tray";
  const signals = [t.ready, t.doorIsOpen, t.chuckIsClosed];
  if (signals.some((s) => s.kind === "robot") && !plainId(robot.id)) return "robotId";
  if (signals.some((s) => (s.kind === "robot" || s.kind === "plc") && !(Number.isInteger(s.index) && s.index >= 0 && s.index <= 15))) return "signal";
  if (signals.some((s) => s.kind === "variable" && !/^[A-Za-z_][A-Za-z0-9_.]{0,39}$/.test(s.name))) return "signal";
  const outs = [t.doorOpen, t.doorClose, t.chuckClose, t.chuckOpen, t.start];
  if (outs.some((o) => o.kind !== "none" && !(Number.isInteger(o.index) && o.index >= 0 && o.index <= 15))) return "output";
  if (t.chuckClose.kind === "none" || t.chuckOpen.kind === "none" || t.start.kind === "none") return "output";
  if (!t.tool.on.trim() || !t.tool.off.trim()) return "tool";
  return null;
}

const num = (v: number) => {
  const r = Math.round(v * 100) / 100;
  return String(r === 0 ? 0 : r);
};
const note = (line: string, comment: string) => `${line}${" ".repeat(Math.max(1, 24 - line.length))}; ${comment}`;
const indent = (lines: string[]) => lines.map((l) => (l ? "    " + l : l));

/** The tending program. `trial`: no waits for the machine, from the first slot, ends at the tray's end. */
export function tendingProgram(t: Tending, robot: Robot, words: TendingWords, trial = false): string {
  const family = familyOf(robot);
  const id = robot.id;
  const prefix = `Tend${t.key}`;
  const p = `${prefix}_`;
  const slot = trial ? `${p}TrySlot` : `${p}Slot`;
  const inMachine = trial ? `${p}TryIn` : `${p}InMachine`;
  const parts = t.tray.columns * t.tray.rows;
  const out: string[] = [];
  const down = " W180 U0 V0";
  const at = ` W${num(t.loadTurn[0])} U${num(t.loadTurn[1])} V${num(t.loadTurn[2])}`;
  const set = (o: Output, on: boolean) => outputLine(o, family, on);
  const wait = (s: Signal): string[] => {
    if (trial || s.kind === "none") return [];
    const read = s.kind === "robot" ? readInputLine(family, s.index) : "";
    return [...(read ? [read] : []), `WHILE ${signalOff(s, id)}`, "    delay(100)", ...(read ? [`    ${read}`] : []), "ENDWHILE"];
  };

  out.push(`; ${words.title(t.name, parts)}`);
  if (trial) out.push(`; ${words.trial}`);
  out.push(`; ${words.check}`, "");
  out.push(note(`#Columns = ${t.tray.columns}`, words.tray), `#Rows = ${t.tray.rows}`, `#PitchX = ${num(t.tray.pitchX)}`, `#PitchY = ${num(t.tray.pitchY)}`);
  if (!t.backToSlot) out.push(note(`#OutColumns = ${t.out.columns}`, words.out), `#OutPitchX = ${num(t.out.pitchX)}`, `#OutPitchY = ${num(t.out.pitchY)}`);
  out.push(note(`#InX = ${num(t.approach[0])}`, words.load), `#InY = ${num(t.approach[1])}`, `#InZ = ${num(t.approach[2])}`);
  out.push("", `; ${words.moves}`);
  out.push(note(`#TravelZ = ${num(t.travelZ)}`, words.travelZ), note(`#Speed = ${num(t.speed)}`, words.speed), note(`#Slow = ${num(t.slow)}`, words.slow));
  out.push(note(`#GripMs = ${num(t.gripMs)}`, words.grip), note(`#ReleaseMs = ${num(t.releaseMs)}`, words.release));
  out.push(note(`#ChuckMs = ${num(t.chuckMs)}`, words.chuckMs), note(`#StartMs = ${num(t.startMs)}`, words.startMs), "");
  const sim = plainId(id) ? ` OR #${id}.Simulated == 1` : "";
  out.push(`assert(#Checked == 1${sim}, "${words.checkFail}")`);
  if (trial) out.push(`#${slot} = 0`, `#${inMachine} = 0`);
  else out.push(`; ${words.state(`#${slot}`, `#${inMachine}`)}`);
  out.push(`assert(#${slot} >= 0 AND #${slot} <= #Columns * #Rows AND (#${inMachine} == 0 OR #${inMachine} == 1), "${words.stateBad}")`, "");
  out.push(note("G28", words.home));
  if (readyLine(robot)) out.push(note(readyLine(robot), words.ready));
  out.push("");

  // The tool at a slot of a tray: #SX #SY #SZ.
  const slotOf = (tray: Tray, index: string, cols: string, px: string, py: string) => [
    `#Col = ${index} % ${cols}`,
    `#Row = #floor(${index} / ${cols})`,
    `#SX = #${tray.point}.X + #Col * ${px}`,
    `#SY = #${tray.point}.Y + #Row * ${py}`,
    `#SZ = #${tray.point}.Z`,
  ];
  const traySteps = (gripping: boolean) => [
    "G01 X[#SX] Y[#SY] Z[#TravelZ]" + down + " F[#Speed]",
    "G01 X[#SX] Y[#SY] Z[#SZ]" + down + " F[#Slow]",
    ...(gripping ? [t.tool.on, "G04 P[#GripMs]"] : [t.tool.off, "G04 P[#ReleaseMs]"]),
    "G01 X[#SX] Y[#SY] Z[#TravelZ]" + down + " F[#Slow]",
  ];
  const L = `#${t.load}`;
  const inPoint = `X[${L}.X + #InX] Y[${L}.Y + #InY] Z[${L}.Z + #InZ]`;
  const loadPoint = `X[${L}.X] Y[${L}.Y] Z[${L}.Z]`;
  const intoMachine = [`G01 X[${L}.X + #InX] Y[${L}.Y + #InY] Z[#TravelZ]${at} F[#Speed]`, `G01 ${inPoint}${at} F[#Speed]`, `G01 ${loadPoint}${at} F[#Slow]`];
  const outOfMachine = [`G01 ${inPoint}${at} F[#Slow]`, `G01 X[${L}.X + #InX] Y[${L}.Y + #InY] Z[#TravelZ]${at} F[#Speed]`];
  const chuck = (o: Output, back: Signal) => [set(o, true), ...(back.kind === "none" || trial ? ["G04 P[#ChuckMs]"] : wait(back)), set(o, false)];

  out.push("WHILE 1 == 1");
  const loop: string[] = [];
  loop.push(`; ${words.waitReady}`, ...wait(t.ready));
  if (t.doorOpen.kind !== "none") loop.push(`; ${words.door}`, set(t.doorOpen, true), ...wait(t.doorIsOpen), set(t.doorOpen, false));
  // Take the finished part out and put it away.
  loop.push("", `IF #${inMachine} == 1`, `    ; ${words.unload}`);
  loop.push(...indent([...intoMachine, t.tool.on, "G04 P[#GripMs]", ...chuck(t.chuckOpen, NONE_IN), ...outOfMachine]));
  const back = `#${slot} - 1`;
  loop.push(
    ...indent(
      t.backToSlot ? slotOf(t.tray, `(${back})`, "#Columns", "#PitchX", "#PitchY") : slotOf(t.out, `(${back})`, "#OutColumns", "#OutPitchX", "#OutPitchY"),
    ),
  );
  loop.push(...indent(traySteps(false)), `    #${inMachine} = 0`, "ENDIF");
  // The tray is used up.
  loop.push("", `IF #${slot} >= #Columns * #Rows`, `    logMessage("${words.trayDone}")`, "    BREAK", "ENDIF");
  // Take a raw part and load it.
  loop.push("", `; ${words.pick}`, ...slotOf(t.tray, `#${slot}`, "#Columns", "#PitchX", "#PitchY"), ...traySteps(true));
  loop.push("", `; ${words.loadPart}`, ...intoMachine, ...chuck(t.chuckClose, t.chuckIsClosed), t.tool.off, "G04 P[#ReleaseMs]", ...outOfMachine);
  loop.push(`#${slot} = #${slot} + 1`, `#${inMachine} = 1`);
  if (t.doorClose.kind !== "none") loop.push(set(t.doorClose, true), "G04 P[#ChuckMs]", set(t.doorClose, false));
  loop.push(`; ${words.startCycle}`, set(t.start, true), "G04 P[#StartMs]", set(t.start, false));
  loop.push(`; ${words.done}`);
  out.push(...indent(loop.filter((l) => l !== "")), "ENDWHILE");
  const lines = out.filter((l, i, all) => !(l === "" && all[i - 1] === ""));
  return own(prefix, lines.join("\n") + "\n");
}
