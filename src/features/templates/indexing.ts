// Belt 2 advances only between cartons. The robot worker owns the entire cycle,
// including the drive, so a camera worker cannot advance a partly filled carton.
import type { TraySpec } from "../paths/tray";
import { type Packing, packFields } from "./packing";

export interface Indexing {
  drive: "practice" | "conveyor" | "plc";
  io: string;
  conveyor: string;
  present: string;
  stopped: string;
  advance: string;
  speed: number;
  timeout: number;
  rows: number;
  columns: number;
}

export function indexingDefaults(simulate: boolean): Indexing {
  return {
    drive: simulate ? "practice" : "plc", io: "io0", conveyor: "conveyor0",
    present: "Box", stopped: "Stopped", advance: "Advance",
    speed: 28, timeout: 30, rows: 1, columns: 2,
  };
}

// The marked pouch editor owns dimensions and belt speed when it is present.
export function indexSettings(i: Indexing, pack?: Packing): Indexing {
  if (pack) return { ...i, speed: pack.outfeed, rows: pack.rows, columns: pack.columns };
  return i;
}

export function indexingProblem(i: Indexing, pack?: Packing) {
  const whole = (n: number, max: number) => Number.isInteger(n) && n >= 1 && n <= max;
  if (!whole(i.timeout, 300) || (i.drive !== "plc" && !whole(i.speed, 500)) || !whole(i.rows, 2) || !whole(i.columns, 3)) {
    return "templates.index.range";
  }
  if (i.drive === "practice" && !packFields.outfeed.includes(i.speed)) return "templates.index.range";
  const names = [i.present, i.stopped, ...(i.drive === "plc" ? [i.advance] : [])];
  if (!["practice", "plc", "conveyor"].includes(i.drive) ||
      !/^io\d{1,3}$/.test(i.io) || (i.drive !== "plc" && !/^conveyor\d{1,3}$/.test(i.conveyor)) ||
      names.some(s => !/^[A-Za-z][A-Za-z0-9_]{0,31}$/.test(s) || /^(connected|simulated)$/i.test(s)) ||
      new Set(names.map(s => s.toLowerCase())).size !== names.length ||
      (i.drive === "practice" && (i.io !== "io0" || i.conveyor !== "conveyor0")) ||
      (pack && i.drive !== "practice")) return "templates.index.names";
  return null;
}

// Keep the original two-pocket reference, extending inwards for additional rows.
// These are teaching placeholders. Marked practice uses its actual carton geometry.
export function indexedGrid(spec: TraySpec, i: Indexing): TraySpec {
  const { first, rowEnd } = spec;
  return { ...spec, rows: i.rows, columns: i.columns,
    rowEnd: { ...first, x: i.columns > 1 ? rowEnd.x : first.x },
    lastRow: { ...first, y: first.y + 30 * (i.rows - 1) } };
}

type Translate = (key: string) => string;

export function indexCycle(t: Translate, i: Indexing, robot: string) {
  const { io, conveyor, drive, speed } = i;
  const practice = drive === "practice";
  const box = `#${io}.${i.present}`;
  const stopped = practice ? `#${conveyor}.Running == 0` : `#${io}.${i.stopped} == 1`;
  const connected = `#${robot}.Connected == 1 AND #${io}.Connected == 1` + (drive === "plc" ? "" : ` AND #${conveyor}.Connected == 1`);
  const guard = (condition: string, key: string) => `assert(${condition}, "${t("templates.index." + key)}")`;
  const wait = (condition: string, key: string) =>
    `waitUntil(${condition}, ${i.timeout * 1000}, 20, "${t("templates.index." + key)}")`;
  const moving = `#${io}.${i.stopped} == 0`;
  const ready = guard(`${connected} AND ${box} == 1 AND ${stopped}`, "lost");
  const devices = [io, ...(drive === "plc" ? [] : [conveyor])];
  const matched = devices.map(d => `#${d}.Simulated == #${robot}.Simulated`).join(" AND ");
  const capacity = guard(`#Box.Count == ${i.rows * i.columns}`, "capacity");
  const requestOff = guard(`#${io}.${i.advance} == 0`, "request");
  const preflight = [
    guard(practice ? `#${robot}.Simulated == 1 AND ${matched}` : matched, "devices"),
    guard(connected, "devices"),
    capacity,
    ...(drive === "plc" ? [requestOff] : []),
    ...(practice ? [`${conveyor} M310 2`, `${conveyor} M315 A500`, `${conveyor} M311 0`, `SELECT ${robot}`, "delay(200)"] : []),
    // A stopped practice run may leave a virtual box here. The next run
    // discards it via the clear/arrival sequence. Never discard a site box.
    practice ? guard(stopped, "stop") : guard(`${box} == 0 AND ${stopped}`, "empty"),
    "#Full = 0", "#Filled = 0",
  ];
  // On the PLC branch a rising edge requests ONE locally interlocked index.
  // A held command must never mean continuous run or another cycle.
  const advance = [
    `; ${t("templates.index.next")}`,
    capacity,
    guard(`${connected} AND ${stopped}`, "stop"),
    ...(drive === "plc" ? [
      requestOff,
      `${io} ${i.advance}=1`, "delay(100)", `${io} ${i.advance}=0`,
    ] : [`${conveyor} M311 ${speed}`]),
    wait(`${box} == 0`, "clear"),
    // Broken feedback must not let the drive run past a new carton while
    // waiting for motion. A failed wait stops the active drive in the core.
    ...(!practice ? [
      wait(`${moving} OR ${box} == 1`, "motion"),
      guard(moving, "motion"),
    ] : []),
    wait(`${box} == 1`, "arrival"),
    ...(drive === "plc" ? [] : [`${conveyor} M311 0`]),
    wait(stopped, "stop"),
    // Practice ramps at 500 mm/s². Do not use a time delay as site feedback.
    `delay(${practice ? Math.ceil(1000 * speed / 500) + 100 : 100})`,
    ready,
    `SELECT ${robot}`,
    "#Filled = 0",
  ];
  const lifted = guard(`#abs(#${robot}.Z - #Slot_current_Z - #Lift) <= 0.1`, "lift");
  return { preflight, advance, ready, lifted };
}
