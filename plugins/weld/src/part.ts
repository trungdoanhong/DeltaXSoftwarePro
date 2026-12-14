// The workpiece is design geometry in robot mm. Its origin is the top centre.
// It never becomes a device, a robot frame or a collision obstacle.
import { Ray, Plane, Vector3 } from "three";
import type { Job, Point, Seam } from "./model";
import { distance, nodes, plan, round, xyz } from "./plan";

export const shapes = ["plate","butt","lap"] as const;
export type Shape = typeof shapes[number];
export const dimensions = {
  x:[-10000,10000], y:[-10000,10000], z:[-10000,10000],
  width:[40,2000], depth:[40,2000], thickness:[1,100],
};
export type Dimension = keyof typeof dimensions;
export type Part = Record<Dimension,number> & {shape:Shape};
export type Mode = "line"|"arc"|"curve";

export function validPart(p:Part) {
  return !!p && shapes.includes(p.shape) && Object.entries(dimensions).every(([k,[min,max]])=>{
    const v=p[k as Dimension];
    return Number.isFinite(v) && v>=min && v<=max && round(v)===v;
  });
}

export function fitPart(job:Job, shape:Shape="plate"):Part {
  const pts=[...job.seams.flatMap(nodes),...plan(job.seams).runs.flatMap(r=>r.poses.map(p=>p.point))];
  const [x,y,z]=[0,1,2].map(i=>{
    const values=pts.map(p=>p[i]);
    const lo=Math.min(...values),hi=Math.max(...values);
    return {lo,mid:round((lo+hi)/2),size:Math.ceil((hi-lo)/10)*10};
  });
  const clamp=(n:number)=>Math.max(-10000,Math.min(10000,n));
  return {shape,x:clamp(x.mid),y:clamp(y.mid),z:clamp(z.lo),
    width:Math.min(2000,Math.max(300,x.size+100)),depth:Math.min(2000,Math.max(180,y.size+110)),thickness:12};
}

export interface Slab { centre:Point; size:Point }
export function slabs({x,y,z,width:w,depth:d,thickness:h,shape}:Part):Slab[] {
  const block=(cy:number,top:number,depth:number):Slab=>({centre:[x,cy,top-h/2],size:[w,depth,h]});
  if (shape==="butt") return [-1,1].map(sign=>block(y+sign*d/4,z,d/2));
  if (shape==="lap") return [block(y,z,d),block(y+d/4,z+h,d/2)];
  return [block(y,z,d)];
}

// Project only onto a visible top, never extend a picked face to infinity.
export function onPart(ray:Ray, part:Part, snap:boolean):Point|null {
  for (const {centre:[x,y,z],size:[w,d,h]} of slabs(part).reverse()) {
    const q=ray.intersectPlane(new Plane(new Vector3(0,0,1),-z-h/2),new Vector3());
    if (!q || ray.direction.z>=-1e-5 || Math.abs(q.x-x)>w/2 || Math.abs(q.y-y)>d/2) continue;
    // A side face may obscure the lower plate. Never draw inside the overlap.
    if (part.shape==="lap" && z<part.z && q.y>part.y) return null;
    if (snap) {
      const align=(v:number,c:number,span:number)=>c+Math.max(-span/2,Math.min(span/2,Math.round((v-c)/5)*5));
      q.x=align(q.x,x,w);
      q.y=align(q.y,part.shape==="butt"?part.y:y,part.shape==="butt"?part.depth:d);
      if (part.shape==="lap" && z<part.z) q.y=Math.min(q.y,part.y);
    }
    return xyz(q);
  }
  return null;
}

export function marked(kind:Mode,points:Point[]):Seam|null {
  if (points.length<(kind==="line"?2:3) || points.length>(kind==="line"?2:kind==="arc"?3:22)) return null;
  if (points.some((p,i)=>i>0 && distance(p,points[i-1])<0.01)) return null;
  const seam={kind,start:points[0],end:points[points.length-1],via:points.slice(1,-1)};
  return plan([seam]).error ? null : seam;
}
