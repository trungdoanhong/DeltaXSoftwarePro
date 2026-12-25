// The toolpath as a GScript program for one robot and one tool. Values the user may want to
// change at the machine are variables at the top (the bed's height, speeds, the flow, how
// long the flow leads); each move names them (`Z[#BedZ + 1.8]`, `F[#F]`), so raising the
// bed or slowing down is one line, and a hook may change the flow or the speed for the next
// layers. The program stops at its first lines until the user has checked it, except on a
// simulated robot. Pure.

import { assignedNames, own, robotPrefix } from "../../sdk";
import { DIALECTS, type Family, type Placement } from "./machine";
import { beadArea, type Material } from "./material";
import { hookRuns, liftBefore, liftDevices, stepLines, type Hook, type StepTexts } from "./process";
import { actions, fill, type Tool } from "./tool";
import type { Layer, P3, Run, Toolpath } from "./toolpath";

export interface Workspace {
  radius: number;
  zMin: number;
  zMax: number;
}

export interface ProgramTexts extends StepTexts {
  title: string;
  check: string;
  bedZ: string;
  centre: string;
  speed: string;
  firstSpeed: string;
  travel: string;
  hop: string;
  clearance: string;
  flow: string;
  speedScale: string;
  leadMs: string;
  level: string;
  retract: string;
  retractSpeed: string;
  e0: string;
  minLayer: string;
  liftAt: string;
  axisNote: string;
  assertChecked: string;
  assertBed: string;
  prepare: string;
  home: string;
  startHooks: string;
  layer: string;
  layerEnd: string;
  setTime: string;
  finish: string;
  done: string;
}

export interface PrintJob {
  texts: ProgramTexts;
  toolpath: Toolpath;
  material: Material;
  tool: Tool;
  family: Family;
  /** The robot's id (a plain name: letters, digits, `_`). */
  robot: string;
  /** Let the program run unchecked on this robot when it is a simulator. */
  simulated: boolean;
  placement: Placement;
  hooks: Hook[];
  workspace: Workspace | null;
}

export interface Reach {
  /** Points out of the robot's radius, heights out of its range (printing or travelling). */
  outside: number;
  low: boolean;
  high: boolean;
  /** Highest Z the tool goes to, robot mm. */
  top: number;
}

export interface Stats {
  layers: number;
  lines: number;
  bytes: number;
  /** Without speeding up and slowing down, at the set speeds. */
  seconds: number;
  /** mm³ of bead laid, mm printed and travelled. */
  volume: number;
  printed: number;
  travelled: number;
}

export interface Printed {
  source: string;
  stats: Stats;
  reach: Reach;
}

/** At most this much a program a plugin saves. */
export const MAX_PROGRAM = 8 * 1024 * 1024;

const mm = (v: number) => {
  const r = Math.round(v * 100) / 100;
  return String(Object.is(r, -0) ? 0 : r);
};
const units = (v: number) => {
  const r = Math.round(v * 1000) / 1000;
  return String(Object.is(r, -0) ? 0 : r);
};
const quote = (s: string) => s.replace(/["\r\n]/g, " ");
const pad = (line: string, comment: string) => `${line.padEnd(24)} ; ${comment}`;
const PLAIN = /^[A-Za-z_][A-Za-z0-9_]*$/;
const d2 = (a: P3, b: P3) => Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2]);

/** A hook step that stops the flow first: anything but setting a variable or a message. */
function breaksFlow(hook: Hook): boolean {
  return hook.steps.some((s) => s.kind !== "set" && s.kind !== "message");
}

/** The points of a run with segments shorter than `min` mm merged (the last point kept). */
export function merge(points: P3[], min: number): P3[] {
  if (!(min > 0) || points.length < 3) return points;
  const out: P3[] = [points[0]];
  for (let i = 1; i < points.length - 1; i++) if (d2(out[out.length - 1], points[i]) >= min) out.push(points[i]);
  const last = points[points.length - 1];
  if (out.length > 1 && d2(out[out.length - 1], last) < min) out.pop();
  out.push(last);
  return out;
}

/** Where along a run the flow stops: the point `back` mm before its end, cutting a segment there. */
export function splitBeforeEnd(points: P3[], back: number): { flow: P3[]; dry: P3[] } {
  let total = 0;
  for (let i = 1; i < points.length; i++) total += d2(points[i - 1], points[i]);
  const keep = Math.max(total / 2, total - back);
  if (!(back > 0) || keep >= total) return { flow: points, dry: [] };
  let s = 0;
  for (let i = 1; i < points.length; i++) {
    const l = d2(points[i - 1], points[i]);
    if (s + l >= keep) {
      const t = l > 0 ? (keep - s) / l : 0;
      const [a, b] = [points[i - 1], points[i]];
      const cut: P3 = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
      return { flow: [...points.slice(0, i), cut], dry: [cut, ...points.slice(i)] };
    }
    s += l;
  }
  return { flow: points, dry: [] };
}

/** The program, its numbers and whether the robot reaches every point. */
export function printProgram(job: PrintJob): Printed {
  const { texts: t, material: m, tool, placement: p, toolpath } = job;
  const d = DIALECTS[job.family];
  const axis = tool.kind === "axis";
  const robot = PLAIN.test(job.robot) ? job.robot : "robot0";
  const acts = actions(tool, d, m.temperature > 0);
  const area = beadArea(m.width, m.layer);
  const layers = toolpath.layers.filter((l) => l.runs.some((r) => r.points.length > 1));
  const lifts = liftDevices(job.hooks);
  const hooksAt = (at: Hook["at"]) => job.hooks.filter((h) => h.at === at && h.enabled && h.steps.length);
  const top = layers.length ? Math.max(...layers.map((l) => l.z)) : 0;
  const ws = job.workspace;
  const reach: Reach = { outside: 0, low: false, high: false, top: -Infinity };
  const check = (x: number, y: number, z: number) => {
    if (!ws) return;
    if (Math.hypot(x, y) > ws.radius + 1e-6) reach.outside++;
    if (z < ws.zMin - 1e-6) reach.low = true;
    if (z > ws.zMax + 1e-6) reach.high = true;
  };
  const stats: Stats = { layers: layers.length, lines: 0, bytes: 0, seconds: 0, volume: 0, printed: 0, travelled: 0 };

  const out: string[] = [`; ${t.title}`, `; ${t.check}`, ""];
  out.push(pad(`#BedZ = ${mm(p.bedZ)}`, t.bedZ));
  out.push(`; ${t.centre}: X ${mm(p.x)}, Y ${mm(p.y)}`);
  out.push(pad(`#Speed = ${Math.max(1, Math.round(m.speed))}`, t.speed), pad(`#FirstSpeed = ${Math.max(1, Math.round(m.firstSpeed))}`, t.firstSpeed));
  out.push(pad(`#Travel = ${Math.max(1, Math.round(m.travel))}`, t.travel), pad(`#Hop = ${mm(m.hop)}`, t.hop), pad(`#Clearance = ${mm(p.clearance)}`, t.clearance));
  out.push(pad("#Flow = 1", t.flow), pad("#SpeedScale = 1", t.speedScale), pad(`#LeadMs = ${Math.round(m.leadMs)}`, t.leadMs));
  if (tool.kind === "pwm") out.push(pad(`#Level = ${units(tool.level)}`, t.level));
  if (axis) {
    out.push(pad(`#Retract = ${units(tool.retract)}`, t.retract), pad(`#RetractSpeed = ${Math.max(1, Math.round(tool.retractSpeed))}`, t.retractSpeed));
    out.push(pad("#E0 = 0", t.e0));
    if (job.family === "xs") out.push(`; ${t.axisNote}`);
  }
  if (m.minLayer > 0) out.push(pad(`#MinLayerMs = ${Math.round(m.minLayer * 1000)}`, t.minLayer));
  if (lifts.length) out.push(pad(`#LiftAt = ${mm(lifts[0].start)}`, t.liftAt));
  out.push(`#Layers = ${layers.length}`, "#Layer = 0", "#F = #FirstSpeed", "");
  out.push(`assert(#Checked == 1${job.simulated ? ` OR #${robot}.Simulated == 1` : ""}, "${quote(t.assertChecked)}")`);
  if (ws) out.push(`assert(#BedZ >= ${mm(ws.zMin)} AND #BedZ <= ${mm(ws.zMax)}, "${quote(t.assertBed)}")`);
  out.push("");

  const f = (e: string) => ({ valve: tool.valve, pwm: tool.pwm, robot, temp: m.temperature, e });
  const act = (a: keyof typeof acts, e = "#E0") => fill(acts[a], f(e));
  const ePos = (e: number) => (e === 0 ? "#E0" : `#E0 + ${units(e)} * #Flow`);

  // Prepare before homing: homing then sets an extruder axis to its start.
  const prep = act("prepare");
  if (prep.length) out.push(`; ${t.prepare}`, ...prep);
  out.push(pad("G28", t.home));
  for (const l of lifts) out.push(`${l.device} M322 [#LiftAt]`, `SELECT ${robot}`);
  for (const h of hooksAt("start")) {
    out.push(`; ${t.startHooks}`);
    for (const s of h.steps) out.push(...stepLines(s, d, robot, t));
  }

  // Where the tool is (part mm, z above the bed), and whether material is coming.
  let at: P3 | null = null;
  let flowing = false;
  const robotZ = (z: number, n: number) => p.bedZ + z - liftBefore(job.hooks, n);

  const move = (q: P3, e: string | null) => `G01 X${mm(p.x + q[0])} Y${mm(p.y + q[1])} Z[#BedZ + ${mm(q[2])}]${e ? ` W[${e}]` : ""} F[#F]`;

  layers.forEach((layer: Layer, li) => {
    const n = li + 1;
    const speedVar = li === 0 ? "#FirstSpeed" : "#Speed";
    const startHooks = hooksAt("layerStart").filter((h) => hookRuns(h, n));
    const endHooks = hooksAt("layerEnd").filter((h) => hookRuns(h, n));
    out.push("", `; ${t.layer} ${n} / ${layers.length}: ${mm(layer.z)} mm`, `#Layer = ${n}`);
    if (startHooks.some(breaksFlow) && flowing) {
      out.push(...act("stop", ePos(0)));
      flowing = false;
    }
    for (const h of startHooks) for (const s of h.steps) out.push(...stepLines(s, d, robot, t));
    out.push(`#F = #round(${speedVar} * #SpeedScale)`);
    let e = 0;
    let layerSeconds = 0;
    const speed = li === 0 ? m.firstSpeed : m.speed;
    const perMm = area * layer.flow * (axis ? tool.perMm3 : 0);
    // Moves the robot would skip, or axis steps it would lose, are merged into the next.
    const minLen = Math.max(d.minMove, axis && perMm > 0 ? d.minStep / perMm : 0.05);

    layer.runs.forEach((run: Run, ri) => {
      if (run.points.length < 2) return;
      const points = merge(run.points, minLen);
      const next = layer.runs[ri + 1] ?? layers[li + 1]?.runs[0];
      // Across layers the flow goes on only when nothing waits in between.
      const lastOfLayer = ri === layer.runs.length - 1;
      const pause = endHooks.some(breaksFlow) || hooksAt("layerStart").some((h) => hookRuns(h, n + 1) && breaksFlow(h)) || m.minLayer > 0;
      const nextJoined = !!next && next.joined && !(lastOfLayer && pause);
      const first = points[0];
      if (!(flowing && run.joined)) {
        if (flowing) {
          out.push(...act("stop", ePos(e)));
          flowing = false;
        }
        // Travel: up, across, down.
        if (at) {
          out.push(`G01 Z[#BedZ + ${mm(at[2] + m.hop)}] F[#Travel]`);
          check(p.x + at[0], p.y + at[1], robotZ(at[2] + m.hop, n));
          stats.travelled += m.hop;
        } else {
          out.push(`G01 X${mm(p.x + first[0])} Y${mm(p.y + first[1])} Z[#BedZ + #Clearance] F[#Travel]`);
          check(p.x + first[0], p.y + first[1], robotZ(p.clearance, n));
        }
        out.push(`G01 X${mm(p.x + first[0])} Y${mm(p.y + first[1])} Z[#BedZ + ${mm(first[2] + m.hop)}] F[#Travel]`);
        out.push(`G01 Z[#BedZ + ${mm(first[2])}] F[#Travel]`);
        check(p.x + first[0], p.y + first[1], robotZ(first[2] + m.hop, n));
        const across = at ? Math.hypot(first[0] - at[0], first[1] - at[1]) : 0;
        stats.travelled += across + m.hop;
        layerSeconds += (across + 2 * m.hop) / Math.max(1, m.travel);
        out.push(...act("start", ePos(e)));
        layerSeconds += m.leadMs / 1000;
        flowing = true;
      } else if (at && d2(at, first) > 1e-6) {
        // Joined: print on to the start of this run.
        const l = d2(at, first);
        e += l * perMm;
        stats.printed += l;
        out.push(move(first, axis ? ePos(e) : null));
      }
      const { flow, dry } = !axis && !nextJoined ? splitBeforeEnd(points, m.earlyOff) : { flow: points, dry: [] };
      for (let i = 1; i < flow.length; i++) {
        const l = d2(flow[i - 1], flow[i]);
        e += l * perMm;
        stats.printed += l;
        layerSeconds += l / Math.max(0.5, speed);
        out.push(move(flow[i], axis ? ePos(e) : null));
        check(p.x + flow[i][0], p.y + flow[i][1], robotZ(flow[i][2], n));
      }
      if (!nextJoined) {
        out.push(...act("stop", ePos(e)));
        flowing = false;
        for (let i = 1; i < dry.length; i++) {
          const l = d2(dry[i - 1], dry[i]);
          stats.printed += l;
          layerSeconds += l / Math.max(0.5, speed);
          out.push(move(dry[i], null));
        }
      }
      at = points[points.length - 1];
    });

    const layerLength = layer.runs.reduce((s, r) => s + r.points.slice(1).reduce((a, q, i) => a + d2(r.points[i], q), 0), 0);
    stats.volume += layerLength * area * layer.flow;
    stats.seconds += layerSeconds;
    if (endHooks.length) {
      out.push(`; ${t.layerEnd}`);
      if (endHooks.some(breaksFlow) && flowing) {
        out.push(...act("stop", ePos(e)));
        flowing = false;
      }
      for (const h of endHooks) for (const s of h.steps) out.push(...stepLines(s, d, robot, t));
    }
    if (m.minLayer > 0 && layerSeconds < m.minLayer) {
      out.push(pad(`G04 P[#round(#max(0, #MinLayerMs - ${Math.round(layerSeconds * 1000)} / #SpeedScale))]`, t.setTime));
      stats.seconds += m.minLayer - layerSeconds;
    }
    if (axis && e > 0) out.push(`#E0 = #E0 + ${units(e)} * #Flow`);
  });

  out.push("");
  if (flowing) out.push(...act("stop", "#E0"));
  const fin = act("finish");
  if (fin.length) out.push(`; ${t.finish}`, ...fin);
  const endZ = top + p.clearance;
  const zMax = ws ? ws.zMax : null;
  out.push(zMax !== null ? `G01 Z[#min(#BedZ + ${mm(endZ)}, ${mm(zMax)})] F[#Travel]` : `G01 Z[#BedZ + ${mm(endZ)}] F[#Travel]`);
  for (const h of hooksAt("end")) for (const s of h.steps) out.push(...stepLines(s, d, robot, t));
  out.push(`logMessage("${quote(t.done)}")`);

  // The highest the tool goes: the start, each layer's travels, the end.
  if (layers.length) {
    reach.top = Math.max(robotZ(p.clearance, 1), ...layers.map((l, i) => robotZ(l.z + m.hop, i + 1)), robotZ(endZ, layers.length));
  }
  // The names in the lines the user wrote (the tool's, the hooks') are theirs, for another
  // program perhaps. One that is also ours, like #Speed, means ours and takes the new name.
  const written = new Set(
    [
      ...Object.values(job.tool.lines),
      ...job.hooks.flatMap((h) => h.steps.flatMap((s) => (s.kind === "set" || s.kind === "gscript" ? stepLines(s, d, robot, t) : []))),
    ].flatMap((text) => (text ?? "").split("\n").map((line) => line.trim())),
  );
  const ours = assignedNames(out.filter((line) => !line.split("\n").some((l) => written.has(l.trim()))).join("\n"));
  const theirs = [...assignedNames([...written].join("\n"))].filter((name) => !ours.has(name));
  const source = own(robotPrefix("Print", robot), out.join("\n") + "\n", theirs);
  stats.lines = out.length;
  stats.bytes = new TextEncoder().encode(source).length;
  return { source, stats, reach };
}
