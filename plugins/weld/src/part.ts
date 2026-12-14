// A parametric fixture in robot mm. The origin is the top centre of its base.
import { Box3, Plane, Ray, Vector3 } from "three";
import type { Job, Point, Seam } from "./model";
import { distance, nodes, plan, round, xyz } from "./plan";

export const shapes = ["plate","butt","lap","tee","angle","box","pipe"] as const;
export type Shape = typeof shapes[number];
export const dimensions = {
  x:[-10000,10000], y:[-10000,10000], z:[-10000,10000],
  width:[40,2000], depth:[40,2000], thickness:[1,100], height:[10,1000], yaw:[-180,180],
};
export type Dimension = keyof typeof dimensions;
export type Part = Record<Dimension,number> & {shape:Shape};
export const extra={height:80,yaw:0};
export type Mode = "line"|"arc"|"curve";
const up=new Vector3(0,0,1);
export const radians=Math.PI/180;

export function validPart(p:Part) {
  if (!p || !shapes.includes(p.shape)) return false;
  const data={...extra,...p};
  return Object.entries(dimensions).every(([k,[min,max]])=>{
    const v=data[k as Dimension];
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
  return {shape,x:clamp(x.mid),y:clamp(y.mid),z:clamp(z.lo),...extra,
    width:Math.min(2000,Math.max(300,x.size+100)),depth:Math.min(2000,Math.max(180,y.size+110)),thickness:12};
}

export const centre=(p:Part)=>new Vector3(p.x,p.y,p.z);
export const world=(p:Part,q:Vector3)=>q.clone().applyAxisAngle(up,p.yaw*radians).add(centre(p));
export const local=(p:Part,q:Vector3)=>q.clone().sub(centre(p)).applyAxisAngle(up,-p.yaw*radians);

// Rigid motion keeps the design in the part frame. Resizing never scales a weld.
export function place(job:Job,next:Part,linked:boolean):Job {
  const out=structuredClone(job);
  const prev=job.part!;
  out.part=next;
  if (!linked || (prev.x===next.x && prev.y===next.y && prev.z===next.z && prev.yaw===next.yaw)) return out;
  const rotate=(x:number,y:number,z:number)=>new Vector3(x,y,z).applyAxisAngle(up,(next.yaw-prev.yaw)*radians);
  for (const s of out.seams) {
    for (const q of nodes(s)) q.splice(0,3,...xyz(world(next,local(prev,new Vector3(...q)))));
    for (const row of s.offsets??[]) row.splice(1,3,...xyz(rotate(row[1],row[2],row[3])));
    const o=s.options;
    if (o?.mirror && o.mirror!=="none") s.mirrorYaw=round(((s.mirrorYaw??0)+next.yaw-prev.yaw)%360);
    if (o && (o.copies??1)>1) {
      const step=rotate(o.dx??0,o.dy??60,0);
      const pivot=world(next,local(prev,new Vector3(o.pivotX??0,o.pivotY??650,prev.z)));
      const tenth=(n:number)=>Math.round(n*10)/10;
      o.dx=tenth(step.x); o.dy=tenth(step.y);
      o.pivotX=tenth(pivot.x); o.pivotY=tenth(pivot.y);
    }
  }
  return out;
}

export interface Slab { centre:Point; size:Point; bore?:number }
export const wall=(p:Part)=>Math.min(p.thickness,p.shape==="pipe"?p.width/2-1:p.depth/2);
// Primitives are in the part's own frame. A pipe is an annulus with its rim at Z=0.
export function bodies(p:Part):Slab[] {
  const {width:w,depth:d,thickness:h,shape,height}=p;
  const block=(cy:number,top:number,depth:number,t=h):Slab=>({centre:[0,cy,top-t/2],size:[w,depth,t]});
  if (shape==="butt") return [-1,1].map(sign=>block(sign*d/4,0,d/2));
  if (shape==="lap") return [block(0,0,d),block(d/4,h,d/2)];
  if (shape==="box") return [block(0,0,d,height)];
  if (shape==="pipe") return [{...block(0,0,w,height),bore:w/2-wall(p)}];
  if (shape==="tee" || shape==="angle") return [block(0,0,d),block(shape==="tee"?0:(d-wall(p))/2,height,wall(p),height)];
  return [block(0,0,d)];
}
export function slabs(p:Part) {
  return bodies(p).map(b=>({...b,centre:xyz(world(p,new Vector3(...b.centre)))}));
}
export function bounds(s:Slab) {
  return new Box3().setFromCenterAndSize(new Vector3(...s.centre),new Vector3(...s.size));
}

export interface Edge { kind:"joint"|"rim"|"outline"; seam:Seam }
export function features(p:Part) {
  const out:Edge[]=[];
  const at=(x:number,y:number,z=0)=>xyz(world(p,new Vector3(x,y,z)));
  const line=(a:Point,b:Point,work=0,joint=false)=>out.push({kind:joint?"joint":"outline",
    seam:{start:a,end:b,options:{work,approach:20,withdraw:20}}});
  const w=p.width/2,d=p.depth/2,t=wall(p);
  if (p.shape==="pipe") {
    for (const r of [w,w-t]) for (const sign of [1,-1]) out.push({kind:"rim",seam:{
      kind:"arc",start:at(sign*r,0),via:[at(0,sign*r)],end:at(-sign*r,0),options:{approach:20,withdraw:20}}});
    return out;
  }
  const joint=(y:number,work:number)=>line(at(-w,y),at(w,y),work,true);
  if (p.shape==="butt") joint(0,0);
  if (p.shape==="lap") joint(0,-45);
  if (p.shape==="angle") joint(d-t,-45);
  if (p.shape==="tee") { joint(t/2,45); joint(-t/2,-45); }
  for (const b of bodies(p)) {
    const [,y,z]=b.centre, [,depth,h]=b.size;
    const lo=y-depth/2,hi=y+depth/2,top=z+h/2;
    const corners=[at(-w,lo,top),at(w,lo,top),at(w,hi,top),at(-w,hi,top)];
    corners.forEach((a,i)=>{
      const b=corners[(i+1)%4];
      if (!out.some(e=>(distance(e.seam.start,a)+distance(e.seam.end,b)<0.01)||
        (distance(e.seam.start,b)+distance(e.seam.end,a)<0.01))) line(a,b);
    });
  }
  return out;
}

// A nearer side blocks selection of the surface behind it.
export function onPart(ray:Ray,p:Part,snap:boolean):Point|null {
  const r=new Ray(local(p,ray.origin),ray.direction.clone().applyAxisAngle(up,-p.yaw*radians));
  if (r.direction.z>=-1e-5) return null;
  let nearest=Infinity, selected:Vector3|null=null;
  for (const b of bodies(p)) {
    const box=bounds(b);
    const hit=b.bore!==undefined ? r.intersectPlane(new Plane(up,0),new Vector3()) : r.intersectBox(box,new Vector3());
    if (!hit || hit.distanceTo(r.origin)>=nearest) continue;
    if (b.bore!==undefined && (hit.length()>p.width/2 || hit.length()<b.bore)) continue;
    nearest=hit.distanceTo(r.origin);
    selected=null;
    if (Math.abs(hit.z-box.max.z)>1e-5) continue;
    if (snap) {
      for (const k of ["x","y"] as const) {
        const mid=b.centre[k==="x"?0:1],lo=box.min[k],hi=box.max[k];
        const anchors=[lo,hi,mid,0].filter(v=>v>=lo && v<=hi);
        hit[k]=anchors.find(v=>Math.abs(hit[k]-v)<=3)??Math.min(hi,Math.max(lo,Math.round(hit[k]/5)*5));
      }
      if (b.bore!==undefined) hit.setLength(Math.max(b.bore,Math.min(p.width/2,hit.length())));
    }
    selected=hit;
  }
  return selected ? xyz(world(p,selected)) : null;
}

export function marked(kind:Mode,points:Point[]):Seam|null {
  if (points.length<(kind==="line"?2:3) || points.length>(kind==="line"?2:kind==="arc"?3:22)) return null;
  if (points.some((p,i)=>i>0 && distance(p,points[i-1])<0.01)) return null;
  const seam={kind,start:points[0],end:points[points.length-1],via:points.slice(1,-1)};
  return plan([seam]).error ? null : seam;
}
