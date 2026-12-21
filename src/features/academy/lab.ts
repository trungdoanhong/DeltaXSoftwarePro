// The Academy is a local, deterministic teaching scene. No device handles, API or project writes.
import { feederPoses, toPixel, toRobot } from "../../api/practiceScene";
import { trayPoints } from "../paths/tray";
import { FEEDER_TABLE_Z } from "../templates/plan";

export const contact = FEEDER_TABLE_Z + 3;
export const travel = contact + 30;
export const wait = { x: 0, y: -160, z: travel, w: 0 };
export type Pose = typeof wait;
export type View = "cell" | "table" | "tray" | "camera";
export const axes = ["x", "y", "z", "w"] as const;
type Axis = typeof axes[number];
export const sequence = ["approach", "take", "lift", "transfer", "release", "clear"] as const;
export type Phase = typeof sequence[number] | "lower" | "descend" | "inspect" | "return" | "shake" | "settle";
interface Move { to: Pose; phase: Phase; duration: number }
export const faults = ["miss", "empty", "full"] as const;
export type Fault = typeof faults[number];
export const checks = ["station", "calibration", "grip", "protection", "trial"] as const;

export function batch(mirror: boolean): Pose[] {
  const sign = mirror ? -1 : 1;
  return [1, 2, 0].map(i => {
    const [x, y, w] = feederPoses[i];
    return { x: x * sign, y, w: w * sign, z: contact };
  });
}

export function sample(id: number) {
  const fixed = id >= 4 && id <= 6;
  const tip = id === 4 ? { x: 0, y: 0, z: contact, w: 0 } :
    id === 3 || id === 5 ? { ...wait, y: 0 } : { ...wait, x: 112, y: -72 };
  return {
    id, tip, view: (id <= 2 ? "cell" : id >= 7 && id <= 9 ? "camera" : "table") as View,
    parts: fixed ? [{ ...tip, x: 0, z: contact, y: 0 }] : batch(false),
    placed: [] as Pose[], held: false, homed: id !== 2, stopped: false,
    rows: 1, columns: 3, pitch: 48, offset: 0, mirror: false,
    roi: id === 7 ? 35 : 85, spacing: 0, measured: false, capture: false,
    points: [] as Pose[], blocks: [] as string[], marks: [] as string[],
    miss: 0, fault: "" as Fault | "", message: "", mode: "idle" as "idle" | "pick" | "run" | "feed",
    queue: [] as Move[], start: tip, elapsed: 0, fresh: true, product: "", counter: false,
  };
}

export type Lab = ReturnType<typeof sample>;
export type Action =
  | { type: "view"; value: View }
  | { type: "jog"; axis: Axis; value: number }
  | { type: "set"; key: "rows" | "columns" | "pitch" | "offset" | "roi" | "spacing"; value: number }
  | { type: "tick"; ms: number }
  | { type: "goto" | "block" | "point" | "check" | "product" | "select"; value: string }
  | { type: "fault" | "recover"; value: Fault }
  | { type: "load"; id: number }
  | { type: "reset" | "stop" | "home" | "grip" | "release" | "lift" | "undo" | "capture" | "measure" |
      "verify" | "run" | "pick" | "feed" | "counter" | "preview" | "detect" };

export function slots(s: Lab): Pose[] {
  const { columns, rows, pitch, offset } = s;
  const x = offset - (columns - 1) * pitch / 2;
  const first = { x, y: -116, z: contact };
  return trayPoints({ rows, columns, first, order: "rows",
    rowEnd: { ...first, x: x + (columns - 1) * pitch },
    lastRow: { ...first, y: first.y - 36 * (rows - 1) },
  }).map(p => ({ ...p, w: 0 }));
}

export const validTray = (s: Lab) => slots(s).every(p => Math.hypot(p.x, p.y) <= 220);
export const inFrame = (s: Lab) => s.parts.filter(p => Math.abs(p.x) <= s.roi && Math.abs(p.y) <= 50);
export const has = (s: Lab, name: string) => s.marks.includes(name);
const mark = (s: Lab, name: string) => has(s, name) ? s : { ...s, marks: [...s.marks, name] };
const near = (a: Pose, b: Pose) => axes.every(k => Math.abs(a[k] - b[k]) < 0.01);
const clear = (p: Pose) => ({ ...p, z: travel });
const fail = (s: Lab, message: string): Lab => ({ ...s, message });
const pointNames = ["Pick", "Place", "Safe"];
export const lessonPoints = [{ ...wait, y: 0, z: contact }, { ...wait, x: -48, y: -116, z: contact }, { ...wait, y: 0 }];

// A camera looking squarely down. The baseline is in the same plane as the parts.
// Two reference marks fix scale and rotation. C is an independent check.
export const refs = [[-50, 0], [50, 0], [0, 40]] as const;
export function calibration(spacing: number) {
  const [[u, v], [u2, v2], [u3, v3]] = refs.map(([x, y]) => toPixel(x, y));
  const dx = u2 - u, dy = v2 - v;
  const scale = spacing / Math.hypot(dx, dy);
  const factor = spacing / (dx * dx + dy * dy);
  const x = -50 + factor * ((u3 - u) * dx + (v3 - v) * dy);
  const y = factor * ((u3 - u) * dy - (v3 - v) * dx);
  return { scale, x, y, error: Math.hypot(x, y - 40) };
}

export function objectives(s: Lab): boolean[] {
  const done = (...keys: string[]) => keys.map(k => has(s, k));
  switch (s.id) {
    case 1: return done("table", "camera", "tray");
    case 2: return [s.homed, has(s, "w"), s.homed && has(s, "w") && s.tip.w === 0];
    case 3: return [s.tip.x === 20, s.tip.y === -10, s.tip.z === travel && s.tip.w === 30];
    case 4: return done("grip", "lift", "release");
    case 5: return pointNames.map((_, i) => !!s.points[i]);
    case 6: return [s.blocks.length >= 2, s.blocks.length === 6, has(s, "placed")];
    case 7: return [s.roi >= 56, s.capture && inFrame(s).length === 3, has(s, "detect")];
    case 8: return [has(s, "A") && has(s, "B"), s.measured && s.spacing === 100, has(s, "verify")];
    case 9: return done("sample", "detect", "reject");
    case 10: return done("capture", "placed", "batch");
    case 11: return done("feed", "settled", "detect");
    case 12: return [s.rows === 2 && s.columns === 3 && s.pitch === 48 && validTray(s), has(s, "refilled"), s.placed.length === 6 && has(s, "batch")];
    case 13: return done(...faults);
    case 14: return [!!s.product.trim() && s.counter, has(s, "preview"), has(s, "batch")];
    case 15: return [has(s, checks[0]) && has(s, checks[1]), has(s, checks[2]) && has(s, checks[3]), has(s, checks[4])];
    default: return [];
  }
}

const move = (phase: Phase, to: Pose, duration = 420): Move => ({ phase, to, duration });
function start(s: Lab, mode: Lab["mode"], queue: Move[]): Lab {
  return { ...s, mode, queue, elapsed: 0, start: s.tip, message: "" };
}

function vibrate(s: Lab, mode: Lab["mode"]): Lab {
  if (s.held || s.placed.length >= slots(s).length) return fail(s, "full");
  const next = { ...s, mirror: !s.mirror, capture: false, parts: batch(s.mirror), fresh: false };
  return start(mark(next, "feed"), mode, [move("shake", wait, 960), move("settle", wait, 500)]);
}

function nextPart(s: Lab, mode: "pick" | "run"): Lab {
  if (s.placed.length >= slots(s).length || (s.id === 6 && s.placed.length === 1)) {
    return start(mark(s, "batch"), "idle", [move("return", s.id === 12 ? { ...wait, x: 112, y: -72 } : wait)]);
  }
  if (!s.parts.length) return s.id === 12 ? vibrate(mark(s, "refilled"), mode) : fail(s, "empty");
  // Re-read the synthetic image after every release. Never recycle a detection list.
  const part = inFrame(s)[0];
  if (!part) return fail(s, "outside");
  const [x, y] = toRobot(...toPixel(part.x, part.y));
  const pick = s.id === 6 ? lessonPoints[0] : { ...part, x, y };
  const place = slots(s)[s.placed.length];
  return start({ ...s, capture: true }, mode, [
    move("inspect", wait), move("approach", clear(pick)), move("lower", pick, 240),
    move("take", pick, 300), move("lift", clear(pick), 240), move("transfer", clear(place), 520),
    move("descend", place, 240), move("release", place, 300), move("clear", clear(place), 240),
  ]);
}

function tick(s: Lab, ms: number): Lab {
  const [motion, ...rest] = s.queue;
  if (!motion) return s;
  const elapsed = s.elapsed + ms;
  const t = Math.min(1, elapsed / motion.duration);
  const k = t * t * (3 - 2 * t);
  const tip = { ...s.start };
  for (const axis of axes) tip[axis] += (motion.to[axis] - tip[axis]) * k;
  if (t < 1) return { ...s, elapsed, tip };
  let n: Lab = { ...s, elapsed: 0, tip: motion.to, start: motion.to, queue: rest };
  if (motion.phase === "take") {
    if (!s.parts[0] || !near(s.parts[0], n.tip)) return fail(start({ ...n, miss: n.miss + 1 }, "idle", []), "miss");
    n = { ...n, held: true, parts: n.parts.slice(1), capture: false };
  }
  if (motion.phase === "release" && n.held) {
    n = mark({ ...n, held: false, placed: [...n.placed, n.tip] }, "placed");
  }
  if (motion.phase === "shake") n = { ...n, parts: batch(n.mirror) };
  if (motion.phase === "settle") n = mark({ ...n, fresh: true }, "settled");
  if (rest.length) return n;
  if (s.mode === "run") return nextPart(n, "run");
  if (s.mode === "pick") return start(n, "idle", [move("return", wait)]);
  return { ...n, mode: "idle", message: motion.phase === "settle" ? "stable" : "finished" };
}

export function update(state: Lab, action: Action): Lab {
  if (action.type === "load") return sample(action.id);
  if (action.type === "reset") return sample(state.id);
  if (action.type === "stop") return { ...state, queue: [], mode: "idle", stopped: true, homed: false, message: "stopped" };
  if (action.type === "view") return mark({ ...state, view: action.value }, action.value);
  if (state.stopped) return state;
  if (action.type === "tick") return tick(state, action.ms);
  if (state.queue.length) return state;
  const s = { ...state, message: "" };
  if (s.fault && action.type !== "recover") return fail(s, s.fault);
  switch (action.type) {
    case "home": return { ...s, marks: [], homed: true, tip: { ...wait, y: 0, z: -608 } };
    case "jog": {
      if (!s.homed) return fail(s, "needHome");
      const tip = { ...s.tip, [action.axis]: s.tip[action.axis] + action.value };
      if (Math.hypot(tip.x, tip.y) > 220 || tip.z < contact || tip.z > -608 || Math.abs(tip.w) > 180 ||
          (tip.z < travel && action.axis !== "z")) return fail(s, "limit");
      return mark({ ...s, tip }, action.axis);
    }
    case "grip":
      if (s.held || !s.parts[0] || !near(s.tip, s.parts[0])) return fail(s, "miss");
      return mark({ ...s, held: true, parts: [], message: "liftSignal" }, "grip");
    case "lift":
      if (!s.held) return fail(s, "noGrip");
      return mark({ ...s, tip: clear(s.tip) }, "lift");
    case "release":
      if (!s.held || !has(s, "lift")) return fail(s, "noLift");
      return mark({ ...s, held: false, tip: lessonPoints[0], parts: [lessonPoints[0]] }, "release");
    case "goto": {
      const target = lessonPoints[pointNames.indexOf(action.value)];
      if (!target) return s;
      return start(s, "idle", [move("lift", clear(s.tip), 200), move("approach", clear(target)), move("lower", target, 200)]);
    }
    case "point": {
      const target = lessonPoints[s.points.length];
      if (!target || action.value !== pointNames[s.points.length] || !near(s.tip, target)) return fail(s, "wrongPoint");
      return { ...s, points: [...s.points, s.tip] };
    }
    case "block":
      if (sequence[s.blocks.length] !== action.value) return fail(s, "order");
      return { ...s, blocks: [...s.blocks, action.value] };
    case "undo": return { ...s, blocks: s.blocks.slice(0, -1) };
    case "set": {
      const bounds = { rows: [1, 2], columns: [1, 4], pitch: [40, 64], offset: [-80, 80], roi: [25, 85], spacing: [0, 200] };
      const [lo, hi] = bounds[action.key];
      if (!Number.isInteger(action.value) || action.value < lo || action.value > hi || s.placed.length) return s;
      const n = { ...s, [action.key]: action.value };
      if (action.key === "roi") return { ...n, capture: false, marks: s.marks.filter(k => k !== "detect") };
      if (action.key === "spacing") return { ...n, measured: false, marks: s.marks.filter(k => k !== "verify") };
      return n;
    }
    case "select": {
      if (action.value === "B" && !has(s, "A")) return fail(s, "chooseA");
      if (action.value === "reject" && !has(s, "detect")) return fail(s, "scan");
      return mark(s, action.value);
    }
    case "measure":
      if (!has(s, "B")) return fail(s, "chooseA");
      return { ...s, measured: true, message: s.spacing === 100 ? "" : "scale" };
    case "verify":
      return s.measured && calibration(s.spacing).error < 0.5 ? mark(s, "verify") : fail(s, "scale");
    case "capture":
      return mark({ ...s, capture: true }, "capture");
    case "detect":
      if (!s.fresh) return fail(s, "unstable");
      if (s.id === 7 && (!s.capture || inFrame(s).length !== 3)) return fail(s, "outside");
      if (s.id === 9 && !has(s, "sample")) return fail(s, "sampleFirst");
      return mark({ ...s, capture: true }, "detect");
    case "feed": return vibrate({ ...s, marks: [] }, "feed");
    case "fault": {
      const fault = action.value;
      const tip = fault === "miss" ? { ...batch(false)[0], x: 22 } : wait;
      return fail({ ...s, tip, fault, miss: s.miss + Number(fault === "miss"),
        parts: fault === "empty" ? [] : batch(false), placed: fault === "full" ? slots(s) : [] }, fault);
    }
    case "recover":
      if (!s.fault) return s;
      if (s.fault !== action.value) return fail(s, "wrongRecovery");
      return mark({ ...s, fault: "", parts: batch(false), placed: [], held: false, tip: wait, message: "ready" }, s.fault);
    case "product": return { ...s, product: action.value, marks: [] };
    case "counter": return { ...s, counter: !s.counter, marks: [] };
    case "check": return { ...s, marks: has(s, action.value) ? s.marks.filter(k => k !== action.value) : [...s.marks, action.value] };
    case "preview": return s.counter && s.product.trim() ? mark(s, "preview") : fail(s, "setup");
    case "pick":
    case "run":
      if (s.id === 10 && action.type === "pick" && has(s, "placed")) return fail(s, "scan");
      if (s.id === 6 && s.blocks.length !== sequence.length) return fail(s, "order");
      if (s.id === 10 && (!has(s, "capture") || (action.type === "run" && !has(s, "placed")))) return fail(s, "scan");
      if (s.id === 14 && !has(s, "preview")) return fail(s, "setup");
      if (!validTray(s)) return fail(s, "limit");
      if (s.placed.length >= slots(s).length || !s.parts.length) return fail(s, "full");
      return nextPart(s, action.type);
  }
}
