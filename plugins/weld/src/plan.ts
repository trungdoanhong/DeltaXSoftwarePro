// Geometry and process descriptions for the twin. No device access.
import { CatmullRomCurve3, Vector3 } from "three";
import { offsetAt } from "./offsets";
import type { Seam, Point } from "./model";

// [default, minimum, maximum, step] for simulation, never a qualified welding recipe.
export const fields = {
  beadWidth:[6,1,40,0.1], beadHeight:[2,0.2,15,0.1],
  speed:[50,1,200,1], work:[0,-45,45,0.1], travel:[0,-45,45,0.1],
  approach:[0,0,250,0.1], withdraw:[0,0,250,0.1],
  current:[0,0,500,1], pre:[0,0,5000,1], crater:[0,0,5000,1], post:[0,0,5000,1],
  width:[6,0.1,40,0.1], pitch:[20,2,150,0.1],
  stitch:[30,2,500,0.1], gap:[20,2,500,0.1],
  passes:[1,1,10,1], step:[5,0.1,100,0.1], layers:[1,1,10,1], rise:[3,0.1,100,0.1],
  indexAngle:[0,-180,180,0.1], pivotX:[0,-10000,10000,0.1], pivotY:[650,-10000,10000,0.1],
  copies:[1,1,20,1], dx:[0,-1000,1000,0.1], dy:[60,-1000,1000,0.1],
};
export type Field = keyof typeof fields;
export const choices = {
  weave:["none","zigzag","triangle"], mode:["continuous","intermittent","tack"], mirror:["none","flipX","flipY"],
} as const;
export type Options = { [K in Field]: number } & { [K in keyof typeof choices]: typeof choices[K][number] };
export const defaults = Object.fromEntries([
  ...Object.entries(fields).map(([k,[v]]) => [k,v]), ...Object.entries(choices).map(([k,v]) => [k,v[0]]),
]) as Options;
export const settings = (s:Seam) => ({...defaults,...s.options});
export function validOptions(o:Partial<Options>) {
  return !!o && typeof o === "object" && !Array.isArray(o) && Object.entries(o).every(([k,v]) => {
    if (Object.hasOwn(choices,k)) return typeof v==="string" && (choices[k as keyof typeof choices] as readonly string[]).includes(v);
    if (!Object.hasOwn(fields,k) || typeof v !== "number") return false;
    const [,min,max,step] = fields[k as Field];
    return v>=min && v<=max && Math.abs(Math.round(v/step)*step-v)<1e-7;
  });
}

const vec = (p:Point) => new Vector3(...p);
export const round = (v:number) => Math.round(v*1000)/1000 + 0;
export const xyz = (p:Vector3) => p.toArray().map(round) as Point;
export const nodes = (s:Seam) => [s.start,...s.via ?? [],s.end];
export const distance = (a:Point,b:Point) => vec(a).distanceTo(vec(b));
export const measure = (ps:Point[]) => ps.reduce((sum,p,i) => i ? sum+distance(p,ps[i-1]) : 0,0);

function circle(a:Vector3,m:Vector3,b:Vector3) {
  // Oriented circumcircle through the taught midpoint, including major arcs.
  const u = m.clone().sub(a), v = b.clone().sub(a), n = u.clone().cross(v);
  if (n.length() < 1e-6*u.length()*v.length()) return [];
  const c = v.clone().cross(n).multiplyScalar(u.lengthSq())
    .addScaledVector(n.clone().cross(u),v.lengthSq()).divideScalar(2*n.lengthSq()).add(a);
  const radius = a.distanceTo(c);
  n.normalize();
  const start = a.clone().sub(c);
  const end = b.clone().sub(c);
  const angle = Math.atan2(start.clone().cross(end).dot(n),start.dot(end));
  const sweep = angle > 0 ? angle : angle + 2*Math.PI;
  const count = Math.max(2,Math.ceil(sweep/0.08),Math.ceil(radius*sweep/5));
  if (!Number.isFinite(count) || count>1200) return [];
  return Array.from({length:count+1},(_,i) => start.clone().applyAxisAngle(n,sweep*i/count).add(c));
}

export function centreline(s:Seam):Point[] {
  const controls = nodes(s).map(vec);
  if (controls.some((p,i) => i && p.distanceTo(controls[i-1])<0.01)) return [];
  if (!s.via?.length) return [s.start,s.end];
  const path = s.kind === "arc" ? circle(controls[0],controls[1],controls[2])
    : new CatmullRomCurve3(controls).getPoints(Math.min(1200,Math.max(12*(controls.length-1),Math.ceil(measure(nodes(s))/4))));
  return path.map(xyz);
}

export interface Pose { point:Point; w:number; u:number }
export interface Run { layer:number; pass:number; copy:number; poses:Pose[]; before?:Pose; after?:Pose; options:Options; seam:number }
export type Issue = "short"|"outside"|"curveError"|"tooMany"|"invalid"|"overlap";
export type Plan = {runs:Run[]; error?:Issue; seam?:number};
const rad = Math.PI/180;

export function plan(seams:Seam[],offset=0):Plan {
  const runs:Run[] = [];
  let count = 0;
  for (const [i,s] of seams.entries()) {
    const fail = (error:Issue):Plan => ({runs:[],error,seam:i+offset});
    if (distance(s.start,s.end)<0.01) return fail("short");
    const points = centreline(s).map(vec);
    if (!points.length) return fail("curveError");
    const arc = [0];
    for (let j=1;j<points.length;j++) arc.push(arc[j-1]+points[j].distanceTo(points[j-1]));
    const length = arc[arc.length-1];
    const o = settings(s);
    if (o.copies>1 && !o.dx && !o.dy && !o.indexAngle) return fail("overlap");
    const span = o.mode==="continuous" ? length : o.mode==="tack" ? 3 : o.stitch;
    const spacing = span+o.gap;
    const repeat = o.layers*o.passes*o.copies;
    if (runs.length+Math.ceil(length/spacing)*repeat>120 || (o.weave!=="none" && length/o.pitch>600)) return fail("tooMany");
    for (let copy=0;copy<o.copies;copy++) for (let layer=0;layer<o.layers;layer++) for (let pass=0;pass<o.passes;pass++) {
      for (let lo=0;lo<length-0.001;lo+=spacing) {
        const hi = Math.min(lo+span,length);
        if (hi-lo < 0.01) continue;
        const cuts = arc.filter(t => t>lo && t<hi);
        for (const [pct] of s.offsets??[]) {
          const at=length*pct/100;
          if (at>lo && at<hi) cuts.push(at);
        }
        if (o.weave!=="none") {
          for (let t=lo+o.pitch/4;t<hi-0.001;t+=o.pitch/4) cuts.push(t);
        }
        const times = [lo,...cuts.sort((a,b)=>a-b),hi];
        const poses:Pose[] = [];
        let j=1;
        let firstAxis = new Vector3(), lastAxis = new Vector3();
        for (const t of times) {
          if (t!==hi && t!==lo && hi-t<0.01) continue;
          while (j<arc.length-1 && arc[j]<t) j++;
          const p = points[j-1].clone().lerp(points[j],(t-arc[j-1])/(arc[j]-arc[j-1]));
          const direction = points[j].clone().sub(points[j-1]).normalize();
          const side = new Vector3(-direction.y,direction.x,0);
          if (side.lengthSq()<1e-8) side.set(0,1,0);
          side.normalize();
          const phase = ((t-lo)/o.pitch)%1;
          const amplitude = o.weave==="none" || t===hi ? 0 : o.weave==="zigzag"
            ? 1-4*Math.abs(((phase+0.25)%1)-0.5) : 1-Math.abs(2*phase-1);
          p.addScaledVector(side,pass*o.step+o.width*amplitude/2);
          p.z += layer*o.rise;
          if (s.offsets) p.add(new Vector3(...offsetAt(s.offsets,100*t/length)));
          // Work and travel lean are measured from vertical in the local XY heading.
          const axis = new Vector3(side.y,-side.x,0).multiplyScalar(Math.tan(o.travel*rad))
            .addScaledVector(side,Math.tan(o.work*rad));
          axis.z = 1;
          axis.normalize();
          if (copy%2 && o.mirror!=="none") {
            const k = o.mirror==="flipX" ? "x" : "y";
            const normal=new Vector3(k==="x"?1:0,k==="y"?1:0,0)
              .applyAxisAngle(new Vector3(0,0,1),(s.mirrorYaw??0)*rad);
            const mid=points[0].clone().lerp(points[points.length-1],0.5);
            p.sub(mid).reflect(normal).add(mid);
            axis.reflect(normal);
          }
          if (copy && o.indexAngle) {
            const pivot=new Vector3(o.pivotX,o.pivotY,0), up=new Vector3(0,0,1);
            p.sub(pivot).applyAxisAngle(up,copy*o.indexAngle*rad).add(pivot);
            axis.applyAxisAngle(up,copy*o.indexAngle*rad);
          }
          p.x += copy*o.dx;
          p.y += copy*o.dy;
          const point = xyz(p);
          if (poses.length && distance(point,poses[poses.length-1].point)<0.001) continue;
          if (!poses.length) firstAxis = axis;
          lastAxis = axis;
          poses.push({point,w:round(180-Math.asin(axis.y)/rad),u:round(Math.atan2(axis.x,axis.z)/rad)});
          if (++count>2400) return fail("tooMany");
        }
        const a = poses[0], b = poses[poses.length-1];
        if (poses.length<2 || distance(a.point,b.point)<0.01) return fail("curveError");
        const before = o.approach ? {...a,point:xyz(vec(a.point).addScaledVector(firstAxis,o.approach))} : undefined;
        const after = o.withdraw ? {...b,point:xyz(vec(b.point).addScaledVector(lastAxis,o.withdraw))} : undefined;
        runs.push({seam:i+offset,layer,pass,copy,poses,before,after,options:o});
      }
    }
  }
  return {runs};
}
