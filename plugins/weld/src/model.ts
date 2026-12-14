// Robot coordinates in mm. The preview moves the twin, never the project devices.
import type { DeviceInfo, Robot } from "../../sdk";

import { validPart, type Part } from "./part";
import { validOffsets, type Offset } from "./offsets";
import { centreline, measure, plan, validOptions, type Options, type Plan, type Pose } from "./plan";

export type Point = [number, number, number];
export interface Seam {
  start: Point; end: Point; via?: Point[]; kind?: "line"|"arc"|"curve";
  mirrorYaw?: number; options?: Partial<Options>; draft?: boolean; offsets?:Offset[];
}
export interface RecordEntry { date:number; seam:number; mm:number; runs:number; ok:boolean; seconds:number }
export interface Job {
  part?: Part;
  seams: Seam[]; selected: number; recipe?:Partial<Options>; records?:RecordEntry[];
}
export const limit = 50;
export const sample = (): Job => ({ seams: [{ start: [-100, 650, 450], end: [100, 650, 450] }], selected: 0 });
export const length = (s: Seam) => measure(centreline(s));
export const validCoordinate = (v: number) => Number.isFinite(v) && Math.abs(v) <= 10000 && Math.round(v * 1000) / 1000 === v;
export const point = (v: unknown) => Array.isArray(v) && v.length === 3 && v.every(validCoordinate);

function validSeam(s:Seam) {
  return !!s && (s.mirrorYaw===undefined || (Number.isFinite(s.mirrorYaw) && Math.abs(s.mirrorYaw)<=360)) && point(s.start) && point(s.end) && (s.draft===undefined || typeof s.draft==="boolean")
    && (s.offsets===undefined || validOffsets(s.offsets))
    && (s.options===undefined || validOptions(s.options))
    && (s.via===undefined || (Array.isArray(s.via) && s.via.length<=20 && s.via.every(point)))
    && (s.kind==="arc" ? s.via?.length===1 : s.kind==="curve" ? !!s.via?.length
      : (s.kind===undefined || s.kind==="line") && !s.via?.length);
}
export function validJob(j: Job): boolean {
  return !!j && Array.isArray(j.seams) && j.seams.length <= limit && Number.isInteger(j.selected)
    && j.selected >= 0 && j.selected < j.seams.length && j.seams.every(validSeam)
    && (j.part===undefined || validPart(j.part))
    && (j.recipe===undefined || validOptions(j.recipe))
    && (j.records===undefined || (Array.isArray(j.records) && j.records.length<=100 && j.records.every(r =>
      r && [r.date,r.seam,r.mm,r.runs,r.seconds].every(Number.isFinite) && r.date>=0 && r.date<8640000000000000 && Number.isInteger(r.seam) && typeof r.ok==="boolean")));
}

export function check(seams:Seam[], arm?:Robot, offset=0):Plan {
  if (!seams.length || !seams.every(validSeam)) return {error:"invalid",runs:[]};
  const result = plan(seams,offset), w = arm?.workspace;
  for (const r of result.runs) {
    for (const pose of [r.before,...r.poses,r.after]) {
      if (!pose) continue;
      const [x,y,z] = pose.point;
      if (!point(pose.point) || (w && (Math.hypot(x,y)>w.radius || z<w.zMin || z>w.zMax))) {
        return {error:"outside",seam:r.seam,runs:[]};
      }
    }
  }
  return result;
}

export function problem(s: Seam, arm?: Robot) {
  return check([s],arm).error ?? null;
}

// Only an explicit opt-out permits an Elbot-only preview. A missing selection blocks a source test.
type PreviewSource = DeviceInfo | "off" | undefined;

export function sourceState(d: PreviewSource) {
  if (d === "off") return "off";
  if (!d || d.model !== "welder-sim" || !d.simulated || d.kind !== "io") return "noSource";
  if (d.connection !== "connected") return "offline";
  const v = (d.state.signals as { values?: Record<string, number> } | null)?.values;
  if (v?.Fault === 1 || v?.TestFault === 1) return "fault";
  if (v?.Ready !== 1 || v.Fault !== 0 || v.ArcOn !== 0 || v.TestFault !== 0) return "unknown";
  return "ready";
}

export function preview(s: Seam, arm: Robot, power: PreviewSource, vi: boolean): string | null {
  return compile(check([s],arm),arm,power,vi);
}

export function compile({runs,error}:Plan, arm:Robot, power:PreviewSource, vi:boolean) {
  const validId = (id: string) => /^[A-Za-z_][A-Za-z_0-9]*$/.test(id);
  if (error || !runs.length || !arm.simulated || !arm.connected || arm.model !== "elbot" || !arm.arm || !validId(arm.id)) return null;
  if (power !== "off" && (!power || sourceState(power) !== "ready" || !validId(power.id))) return null;
  const io = power === "off" ? null : "#" + power.id;
  const move = ({point:[x,y,z],w,u}:Pose, feed?:number) => `G01 X${x} Y${y} Z${z} W${w} U${u} V0${feed ? " F"+feed : ""}`;
  const lines = [
    "; Delta X Weld · " + (vi ? "Chỉ xem chuyển động · Tắt hồ quang" : "Motion preview only · Arc off"),
    `assert(#${arm.id}.Simulated == 1${io ? ` AND ${io}.Simulated == 1` : ""}, "${vi ? "Chỉ mô phỏng" : "Simulation only"}")`,
  ];
  if (io) lines.push(
    `assert(${io}.Ready == 1 AND ${io}.Fault == 0 AND ${io}.ArcOn == 0, "${vi ? "Kiểm tra Weld Simulator" : "Check Weld Simulator"}")`,
  );
  lines.push("useFrame()", "G90", "G07 X0 Y0 Z0 W0 U-90 R0");
  const dwell = (ms:number,label:string) => { if (ms) lines.push(`G04 P${ms} ; ${label}`); };
  for (const [i,r] of runs.entries()) {
    const o = r.options;
    if (runs.length>1 || o.current || o.pre || o.crater || o.post) {
      lines.push(`; ${vi?"Mối":"Seam"} ${r.seam+1} · ${vi?"Lượt":"Run"} ${i+1}`);
    }
    if (r.before) lines.push(move(r.before,100));
    lines.push(move(r.poses[0],100));
    dwell(o.pre,vi?"Khí trước":"Pre-flow");
    if (o.current) lines.push(`; ${vi?"Hồ quang mô phỏng":"Simulated arc"} · ${o.current} A`);
    if (r.poses.length===2) lines.push(move(r.poses[1],o.speed));
    else {
      lines.push("PATH BEGIN F"+o.speed);
      for (const pose of r.poses.slice(1)) lines.push(move(pose));
      lines.push("PATH END");
    }
    dwell(o.crater,vi?"Lấp lõm":"Crater");
    dwell(o.post,vi?"Khí sau":"Post-flow");
    if (r.after) lines.push(move(r.after,100));
  }
  return lines.join("\n")+"\n";
}
