import * as T from "three";
import { TransformControls } from "three/addons/controls/TransformControls.js";
import { disposeCell } from "../../../src/features/robot3d/cellScene";
import type { Job, Point, Seam } from "./model";
import { centreline, nodes, round, settings } from "./plan";
import { centre, features, radians, type Part } from "./part";
import type { Finding } from "./inspect";

export type Tool="select"|"edge"|"translate"|"rotate"|"tilt"|"inspect";
type Angle="work"|"travel";
export type Changes = {
  edge:(s:Seam)=>void;
  transform:(p:Part,commit:boolean)=>void;
  tilt:(key:Angle,value:number,commit:boolean)=>void;
  review:(index:number)=>void;
};
const vec=(p:Point)=>new T.Vector3(...p);
const up=new T.Vector3(0,0,1);
const material=(color:number)=>new T.MeshBasicMaterial({color,depthTest:false,depthWrite:false});
const pointOnRing=(dir:T.Vector3,deg:number,r:number)=>dir.clone().multiplyScalar(Math.sin(deg*radians)*r).addScaledVector(up,Math.cos(deg*radians)*r);

export class Handles {
  readonly group=new T.Group();
  private pivot=new T.Object3D();
  private transform:TransformControls;
  private angle?:{key:Angle;dir:T.Vector3;r:number;origin:T.Vector3;value:number};
  private hovered?:T.Mesh;
  private tolerance:()=>number;
  private pending?:Part;
  private part!:Part;
  private mode:Tool="select";

  constructor(scene:T.Scene,camera:T.OrthographicCamera,canvas:HTMLCanvasElement,private actions:Changes,
    enableOrbit:(enabled:boolean)=>void,paint:()=>void) {
    this.tolerance=()=>7*(camera.top-camera.bottom)/(camera.zoom*Math.max(1,canvas.clientHeight));
    const control=this.transform=new TransformControls(camera,canvas);
    control.enabled=false;
    control.setSize(0.85);
    scene.add(this.pivot,control.getHelper(),this.group);
    control.addEventListener("change",paint);
    control.addEventListener("dragging-changed",e=>{
      enableOrbit(!e.value);
      if (!e.value && this.pending) {
        const next=this.pending;
        this.pending=undefined;
        actions.transform(next,true);
      }
    });
    control.addEventListener("objectChange",()=>{
      if (!control.dragging) return;
      const {x,y,z}=this.pivot.position;
      this.pending={...this.part,x:round(x),y:round(y),z:round(z),yaw:round(this.pivot.rotation.z/radians)};
      actions.transform(this.pending,false);
    });
  }

  clear() {
    this.pending=undefined;
    this.angle=undefined;
    this.transform.detach();
    this.transform.enabled=false;
    this.group.visible=false;
  }

  draw(job:Job,mode:Tool,tip:T.Vector3,focus:number,findings:(Finding|null)[],snap:boolean) {
    this.mode=mode;
    const part=this.part=job.part!;
    this.group.visible=true;
    disposeCell(this.group);
    this.hovered=undefined;
    const c=this.transform;
    if (mode==="translate" || mode==="rotate") {
      if (!c.dragging) {
        this.pivot.position.copy(centre(part));
        this.pivot.rotation.set(0,0,part.yaw*radians);
        c.setMode(mode);
        c.showX=c.showY=mode==="translate";
        c.showZ=true;
        c.setTranslationSnap(snap?5:null);
        c.setRotationSnap(snap?5*radians:null);
        c.attach(this.pivot);
        c.enabled=true;
      }
      return;
    }
    if (c.enabled) {
      this.pending=undefined;
      c.dragging=false;
      c.detach();
      c.enabled=false;
    }
    if (mode!=="tilt") this.angle=undefined;
    const stroke=(ps:T.Vector3[],width:number,color:number,data:object)=>{
      const curve=new T.CurvePath<T.Vector3>();
      for (let i=1;i<ps.length;i++) curve.add(new T.LineCurve3(ps[i-1],ps[i]));
      const shape=new T.TubeGeometry(curve,Math.max(1,ps.length-1),width,8,false);
      const mesh=new T.Mesh(shape,material(color));
      mesh.userData={...data,color,points:ps};
      mesh.renderOrder=3;
      this.group.add(mesh);
    };
    if (mode==="edge") {
      for (const edge of features(part)) {
        const ps=centreline(edge.seam).map(vec);
        if (ps.length<2) continue;
        stroke(ps,edge.kind==="joint"?3:1.7,edge.kind==="joint"?0xffb43c:0x2799ff,{seam:edge.seam});
      }
    }
    if (mode==="inspect") {
      findings.forEach((issue,index)=>{
        if (!issue) return;
        const dot=new T.Mesh(new T.SphereGeometry(6),material(issue.level==="bad"?0xef4444:0xeab308));
        dot.position.set(...issue.point);
        dot.renderOrder=5;
        dot.userData.index=index;
        this.group.add(dot);
      });
    }
    if (mode!=="tilt") return;
    const s=job.seams[job.selected],pts=nodes(s),options=settings(s);
    const travel=vec(pts[Math.min(focus+1,pts.length-1)]).sub(vec(pts[Math.max(0,focus-1)]));
    travel.z=0;
    if (travel.lengthSq()<1e-8) travel.set(1,0,0);
    travel.normalize();
    for (const key of ["work","travel"] as const) {
      const dir=key==="work"?up.clone().cross(travel):travel;
      const r=key==="work"?74:103,color=key==="work"?0x26c5fa:0xffac32;
      const data={key,dir,r,origin:tip.clone(),value:options[key]};
      const at=(a:number)=>pointOnRing(dir,a,r).add(tip);
      stroke(Array.from({length:61},(_,i)=>at(-45+1.5*i)),1.7,color,{ring:data});
      const bead=new T.Mesh(new T.SphereGeometry(5),material(color));
      bead.position.copy(at(options[key]));
      bead.userData.ring=data;
      bead.renderOrder=5;
      this.group.add(bead);
    }
  }

  // The camera is orthographic. Distance to the ray is proportional to screen
  // distance, so adjacent joints remain selectable at any zoom or panel size.
  private nearest(caster:T.Raycaster) {
    let best:T.Mesh|undefined;
    let min=this.tolerance()**2;
    for (const child of this.group.children) {
      const points:T.Vector3[]|undefined=child.userData.points;
      if (!points) continue;
      for (let i=1;i<points.length;i++) {
        const d=caster.ray.distanceSqToSegment(points[i-1],points[i]);
        if (d<min) { best=child as T.Mesh; min=d; }
      }
    }
    return best;
  }

  down(caster:T.Raycaster) {
    if (this.transform.enabled || this.mode!=="tilt") return false;
    this.angle=this.nearest(caster)?.userData.ring;
    return !!this.angle;
  }
  drag(ray:T.Ray,commit=false) {
    if (!this.angle) return false;
    const {key,dir,r,origin}=this.angle;
    let min=Infinity,value=0;
    for (let i=-90;i<=90;i++) {
      const d=ray.distanceSqToPoint(pointOnRing(dir,i/2,r).add(origin));
      if (d<min) {min=d;value=i/2;}
    }
    if (commit) this.angle=undefined;
    this.actions.tilt(key,value,commit);
    return true;
  }
  cancel() {
    if (!this.angle) return;
    const {key,value}=this.angle;
    this.angle=undefined;
    this.actions.tilt(key,value,false);
  }
  hover(caster:T.Raycaster) {
    if (this.mode!=="edge" || !this.group.visible) return false;
    const next=this.nearest(caster);
    if (next===this.hovered) return false;
    if (this.hovered) (this.hovered.material as T.MeshBasicMaterial).color.set(this.hovered.userData.color);
    this.hovered=next;
    if (next) (next.material as T.MeshBasicMaterial).color.set(0x5cf3bd);
    return true;
  }
  click(caster:T.Raycaster) {
    const data=this.mode==="edge"?this.nearest(caster)?.userData:
      caster.intersectObjects(this.group.children,false)[0]?.object.userData;
    if (data?.seam) { this.actions.edge(data.seam); return true; }
    if (data?.index!==undefined) { this.actions.review(data.index); return true; }
    return this.mode==="edge";
  }
}
