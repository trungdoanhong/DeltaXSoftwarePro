// A pass is visible only where the replayed tip actually follows the seam.
// All effects are functions of the timeline, including when seeking backwards.
import type { DryRunPoint } from "../../api/types";
import type { WeldPass } from "./load";

type Tip = Pick<DryRunPoint, "x" | "y" | "z">;

export function weldTrack(pass: WeldPass, path: readonly DryRunPoint[]) {
  if (pass.runs) return runTrack(pass.runs, path);
  const { start: a, end: b } = pass;
  const d = b.map((n, i) => n - a[i]);
  const length = Math.hypot(...d);
  // The core keeps samples about 1 mm apart and can round the corner
  // between travel and the seam. Find the closest sample, not an exact XYZ.
  const tolerance = Math.min(1.5, length / 4);
  const distance = (p: Tip, v: number[]) => Math.hypot(p.x - v[0], p.y - v[1], p.z - v[2]);
  // The last visit to A before the pass excludes the trip from home and any dwell at A.
  let from = -1;
  let to = -1;
  let nearestA = tolerance;
  let nearestB = tolerance;
  for (const p of path) {
    const da = distance(p, a);
    const db = distance(p, b);
    if (to < 0 && da <= nearestA) {
      from = p.tMs ?? 0;
      nearestA = da;
    }
    if (from >= 0 && db <= nearestB && (to < 0 || db < nearestB)) {
      to = p.tMs ?? 0;
      nearestB = db;
    }
  }
  if (from < 0 || to <= from) return null;
  return {
    intervals:[{from,to}],
    from, to, length,
    at(t: number, p: Tip) {
      if (t < from) return { mm: 0, arc: false };
      if (t >= to) return { mm: length, arc: false };
      const k = ((p.x - a[0]) * d[0] + (p.y - a[1]) * d[1] + (p.z - a[2]) * d[2]) / (length * length);
      const onLine = k >= 0 && k < 1 && distance(p, a.map((v, i) => v + k * d[i])) <= tolerance;
      return { mm: length * Math.max(0, Math.min(1, k)), arc: onLine };
    },
  };
}

// Locate each contact interval in order. A repeated visit to the same point
// (e.g. the next layer) must never light the arc during the preceding travel.
function runTrack(runs: NonNullable<WeldPass["runs"]>, path: readonly DryRunPoint[]) {
  const intervals: {from:number; to:number; offset:number; edges:{p:number[]; d:number[]; size:number; at:number}[]}[] = [];
  let cursor = 0, length = 0;
  function visit(v: number[], last: boolean, tolerance: number) {
    let best = -1, distance = tolerance;
    for (let i = cursor; i < path.length; i++) {
      const p = path[i];
      const d = Math.hypot(p.x-v[0],p.y-v[1],p.z-v[2]);
      if (d > tolerance && best >= 0) break;
      if (d < distance || (last && d === distance)) {
        best = i;
        distance = d;
      }
    }
    return best;
  }
  for (const run of runs) {
    const a = run[0], b = run[run.length-1];
    const tol = Math.min(1.5, Math.hypot(...a.map((n,i) => n-b[i]))/3);
    const start = visit(a,true,tol);
    if (start < 0) return null;
    cursor = start+1;
    const end = visit(b,false,tol);
    if (end < 0) return null;
    const from = path[start].tMs ?? 0, to = path[end].tMs ?? 0;
    if (to <= from) return null;
    cursor = end;
    const offset = length;
    const edges = run.slice(1).map((q,i) => {
      const p = run[i], d = q.map((v,k) => v-p[k]);
      const size = Math.hypot(...d), at = length;
      length += size;
      return {p,d,size,at};
    });
    intervals.push({from,to,offset,edges});
  }
  if (!intervals.length) return null;
  return {
    intervals,
    from: intervals[0].from, to: intervals[intervals.length-1].to, length,
    at(t: number, p: Tip) {
      const interval = intervals.find(r => t < r.to);
      if (!interval || t < interval.from) return {mm: interval?.offset ?? length, arc:false};
      let mm = interval.offset, nearest = Infinity;
      for (const {p:a,d,size,at} of interval.edges) {
        const x = p.x-a[0], y = p.y-a[1], z = p.z-a[2];
        const k = Math.min(1,Math.max(0,(x*d[0]+y*d[1]+z*d[2])/(size*size)));
        const delta = Math.hypot(x-d[0]*k,y-d[1]*k,z-d[2]*k);
        if (delta < nearest) { nearest = delta; mm = at + size*k; }
      }
      return {mm, arc:nearest <= 1.5};
    },
  };
}

// Illustrative phases relative to the observed tip contact. No power-source I/O.
export function phaseAt(process:NonNullable<WeldPass["process"]>, intervals:readonly {from:number;to:number}[], t:number) {
  for (const [i,{from,to}] of intervals.entries()) {
    const {pre,crater,post,seam,current} = process[i];
    if (t < from-pre) break;
    if (t >= to+crater+post) continue;
    const label = t<from ? "dryview.weld.pre" as const : t<to ? null :
      t<to+crater ? "dryview.weld.crater" as const : "dryview.weld.post" as const;
    return {seam,current,label};
  }
  return null;
}
