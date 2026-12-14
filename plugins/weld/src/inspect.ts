// Sampled clearances in the plugin's reference geometry. The core separately
// decides reachability, cell collisions and the verdict of the simulated job.
import { Euler, Vector3 } from "three";
import { poseArm, type ArmRig } from "../../../src/features/robot3d/armRig";
import { apply } from "../../../src/features/robot3d/rig";
import type { DryRunReport, Robot } from "../../sdk";
import type { Point, Seam } from "./model";
import { bodies, bounds, local, radians, type Part } from "./part";
import { plan, xyz, type Pose, type Run } from "./plan";

export type Finding = {level:"bad"|"warn"; reason:"reachHint"|"torchHit"|"insidePart"|"offPart"|"reviewDraft"|"invalidPath"|"armHit"|"sampleLimit"; point:Point};
export type TracePoint = NonNullable<NonNullable<DryRunReport["devices"][number]["robot"]>["path"]>[number];

function clearance(p:Part) {
  const shapes=bodies(p).map(body=>({box:bounds(body),bore:body.bore}));
  return (q:Vector3)=>{
    const l=local(p,q);
    let min=Infinity;
    for (const {box,bore} of shapes) {
      // Signed distance inside, Euclidean distance outside.
      const dz=Math.max(l.z-box.max.z,box.min.z-l.z);
      if (bore!==undefined) {
        const r=Math.hypot(l.x,l.y),dr=Math.max(bore-r,r-box.max.x);
        min=Math.min(min,dr>0 && dz>0?Math.hypot(dr,dz):Math.max(dr,dz));
      } else {
        const edge=Math.max(l.x-box.max.x,box.min.x-l.x,l.y-box.max.y,box.min.y-l.y,dz);
        min=Math.min(min,edge>0?box.distanceToPoint(l):edge);
      }
    }
    return min;
  };
}

const axis=(pose:Pose)=>new Vector3(0,0,1).applyEuler(new Euler((pose.w-180)*radians,pose.u*radians,0,"ZYX"));
const tip=(pose:Pose)=>new Vector3(...pose.point);
// Section centres and radii approximate the existing 150 mm visual tool.
const sections=[[6,1],[13,5],[19,8],[28,10],[40,12],[53,10],[71,9],[88,14],[103,20],[121,20],[139,26],[148,30]];
function probe(distance:ReturnType<typeof clearance>,q:Vector3,dir:Vector3):Finding|null {
  if (distance(q)<-0.2) return {level:"bad",reason:"insidePart",point:xyz(q)};
  for (const [z,r] of sections) {
    if (distance(q.clone().addScaledVector(dir,z))<r-0.2) return {level:"bad",reason:"torchHit",point:xyz(q)};
  }
  return null;
}

export function inspect(s:Seam,part:Part,arm?:Robot):Finding|null {
  const runs=plan([s]).runs,w=arm?.workspace;
  if (!runs.length) return {level:"bad",reason:"invalidPath",point:s.start};
  const distance=clearance(part);
  let warning:Finding|null=s.draft?{level:"warn",reason:"reviewDraft",point:s.start}:null;
  let budget=16000;
  for (const run of runs) {
    const poses=[...(run.before?[run.before]:[]),...run.poses,...(run.after?[run.after]:[])];
    for (const [i,b] of poses.entries()) {
      const a=poses[i-1]??b;
      const from=tip(a),to=tip(b),dir=axis(a),end=axis(b);
      const count=Math.max(1,Math.ceil(from.distanceTo(to)/3));
      const contact=i>Number(!!run.before) && i<=run.poses.length-1+Number(!!run.before);
      for (let k=1;k<=count;k++) {
        const q=from.clone().lerp(to,k/count);
        if (w && (Math.hypot(q.x,q.y)>w.radius || q.z<w.zMin || q.z>w.zMax)) return {level:"bad",reason:"reachHint",point:xyz(q)};
        if (--budget<0) return {level:"warn",reason:"sampleLimit",point:xyz(q)};
        const hit=probe(distance,q,dir.clone().lerp(end,k/count).normalize());
        if (hit) return hit;
        if (contact && !warning && distance(q)>1+run.layer*run.options.rise) warning={level:"warn",reason:"offPart",point:xyz(q)};
      }
    }
  }
  return warning;
}

// Test actual sampled poses including transfers. Rounded links are an estimate,
// not a CAD intersection test. A missing joint stream cannot clear the arm.
export function traceHit(part:Part,points:TracePoint[],rig:ArmRig,runs:Run[]) {
  const distance=clearance(part);
  if (!runs.length) return null;
  for (const p of points) {
    if (p.joints?.length!==6) continue;
    const pose=poseArm(rig,p.joints);
    const q=new Vector3(p.x,p.y,p.z),tool=new Vector3(...pose.tool);
    let hit=probe(distance,q,tool.clone().sub(q).normalize());
    const pivots=rig.joints.map(j=>new Vector3(...apply(pose.nodes.get(j.node)!,j.pivot)));
    pivots.push(tool);
    for (let i=1;!hit && i<pivots.length;i++) {
      const a=pivots[i-1],b=pivots[i],count=Math.max(1,Math.ceil(a.distanceTo(b)/20));
      for (let k=0;k<=count;k++) {
        const v=a.clone().lerp(b,k/count);
        if (distance(v)<(i<4?50:34)) {
          hit={level:"bad",reason:"armHit",point:xyz(v)};
          break;
        }
      }
    }
    if (hit) {
      let nearest=Infinity,seam=runs[0].seam;
      for (const run of runs) for (const pose of run.poses) {
        const d=q.distanceToSquared(tip(pose));
        if (d<nearest) {nearest=d;seam=run.seam;}
      }
      return {hit,seam};
    }
  }
  return null;
}
