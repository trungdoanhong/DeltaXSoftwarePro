// One persistent WebGL surface. Only the core's recorded joints pose the Elbot.
// In edit mode the torch is a direction indicator at the selected seam.
import * as T from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import elbot from "../../../src/features/robot3d/models/elbot.glb?url";
import { poseArm, readArmRig, type ArmRig } from "../../../src/features/robot3d/armRig";
import { disposeCell } from "../../../src/features/robot3d/cellScene";
import { buildRuns, torchModel } from "../../../src/features/robot3d/weld";
import { phaseAt, weldTrack } from "../../../src/features/dryview/weld";
import type { WeldPass } from "../../../src/features/dryview/load";
import { sampleAt, type Playback } from "../../../src/features/dryview/model";
import type { DryRunReport } from "../../sdk";
import { point, type Job, type Point } from "./model";
import { centreline, nodes, plan, xyz } from "./plan";
import { onPart, slabs, type Part } from "./part";

type View = "iso"|"top"|"front"|"cell";
type Hooks = {
  mark:(p:Point|null)=>void;
  move:(k:number,p:Point)=>void;
  pick:(i:number)=>void;
  tick:(ms:number,end:number,playing:boolean,phase:ReturnType<typeof phaseAt>,arc:boolean,robot:boolean)=>void;
};
const up=new T.Vector3(0,0,1);
const v=(p:Point)=>new T.Vector3(...p);
const lineMaterial=(color:number)=>new T.LineBasicMaterial({color});
const fill=(color:number)=>new T.MeshBasicMaterial({color});
const rad=Math.PI/180;

export class Viewport {
  readonly root=document.createElement("div");
  private renderer=new T.WebGLRenderer({antialias:true,alpha:true});
  private scene=new T.Scene();
  private camera=new T.OrthographicCamera(-1,1,1,-1,1,40000);
  private overview=new T.OrthographicCamera(-920,920,715,-715,1,5000);
  private controls:OrbitControls;
  private work=new T.Group();
  private guides=new T.Group();
  private indicator=torchModel(150);
  private grid=new T.GridHelper(2500,100,0x6989a7,0x7894ad);
  private labels: {el:HTMLElement;p:T.Vector3}[]=[];
  private part!:Part;
  private job!:Job;
  private view:View="iso";
  private span=400;
  private ratio=1;
  private sized=false;
  private marking=false;
  private dragGuide=new T.Line(new T.BufferGeometry(),lineMaterial(0xffb54b));
  snap=true;
  private rig?:ArmRig;
  private robot?:T.Group;
  private playback?:{pb:Playback; weld:ReturnType<typeof buildRuns>; pass:WeldPass; track:NonNullable<ReturnType<typeof weldTrack>>};
  private frame=0;
  private last=0;
  private ms=0;
  speed=1;
  playing=false;
  get replaying() {return !!this.playback;}

  constructor(private hooks:Hooks) {
    this.root.className="viewport";
    const canvas=this.renderer.domElement;
    this.root.append(canvas);
    this.renderer.setPixelRatio(Math.min(2,devicePixelRatio));
    this.camera.up.copy(up);
    this.overview.up.copy(up);
    this.overview.position.set(1900,1480,1480);
    this.overview.lookAt(0,340,480);
    this.controls=new OrbitControls(this.camera,canvas);
    this.controls.minZoom=0.2;
    this.controls.maxZoom=16;
    this.controls.maxPolarAngle=Math.PI/2;
    this.controls.addEventListener("change",()=>this.paint());
    const sun=new T.DirectionalLight(0xfff6e9,2.3);
    sun.position.set(-450,750,1100);
    const rim=new T.DirectionalLight(0xd7eaff,1.6);
    rim.position.set(400,-800,550);
    this.grid.rotation.x=Math.PI/2;
    this.grid.material.transparent=true;
    this.grid.material.opacity=0.18;
    this.scene.add(new T.HemisphereLight(0xffffff,0xc7d4ee,1.9),sun,rim,this.grid,this.work,this.guides,this.indicator);
    this.dragGuide.visible=false;
    this.scene.add(this.dragGuide);
    new ResizeObserver(()=>this.resize()).observe(this.root);
    this.bind(canvas);
    // The plugin build inlines the same binary as the app. Parse bytes locally:
    // the sealed frame has no network, even for its own assets.
    const bytes=Uint8Array.from(atob(elbot.split(",")[1]),c=>c.charCodeAt(0));
    new GLTFLoader().parse(bytes.buffer,"",({scene})=>{
      const rig=readArmRig(scene.userData);
      if (!rig) return;
      this.rig=rig;
      for (const joint of rig.joints) {
        const node=scene.getObjectByName(joint.node);
        if (node) node.matrixAutoUpdate=false;
      }
      this.robot=scene;
      scene.visible=false;
      this.scene.add(scene);
      if (this.playback) this.seek(this.ms);
    },()=>{ /* A missing model leaves the actual tip path and torch available. */ });
  }

  private resize() {
    const w=this.root.clientWidth,h=this.root.clientHeight;
    if (!w || !h) return;
    this.ratio=w/h;
    this.renderer.setSize(w,h,false);
    if (!this.sized && this.part) {
      this.sized=true;
      return this.fit();
    }
    this.frustum();
    this.paint();
  }

  private frustum() {
    const half=this.span/2;
    this.camera.left=-half*Math.max(1,this.ratio);
    this.camera.right=-this.camera.left;
    this.camera.top=half*Math.max(1,1/this.ratio);
    this.camera.bottom=-this.camera.top;
    this.camera.updateProjectionMatrix();
  }

  fit(view:View=this.view) {
    this.view=view;
    const {x,y,z,width,depth}=this.part;
    const all=view==="cell", top=view==="top";
    const centre=all ? new T.Vector3(0,340,480) : new T.Vector3(x,y,z+(top?0:56));
    const dir=top ? new T.Vector3(0,-0.0001,1) : view==="front" ? new T.Vector3(0,-1,0)
      : all ? new T.Vector3(1.2,0.72,0.68) : new T.Vector3(-0.32,1,0.95);
    this.span=all ? 1550 : Math.max(245,width/Math.max(1,this.ratio)*1.36,depth*1.2,0.4*width+170);
    this.camera.zoom=1;
    this.camera.position.copy(centre).addScaledVector(dir.normalize(),16000);
    this.controls.target.copy(centre);
    this.frustum();
    this.controls.update();
    this.paint();
  }

  private paint() {
    const renderer=this.renderer;
    if (this.part) this.grid.position.z=this.view==="cell"?0:this.part.z-this.part.thickness-2;
    renderer.render(this.scene,this.camera);
    // A second camera shares the same scene, recorded pose and WebGL context.
    // Keep the whole robot visible while inspecting the arc up close.
    if (this.view!=="cell" && this.robot?.visible) {
      const {clientWidth:w,clientHeight:h}=this.root;
      const size=Math.min(220,Math.floor(w*0.28),Math.floor(h*0.49));
      if (size>=89) {
        const height=Math.round(size*715/920);
        renderer.setScissorTest(true);
        const y=h-height-8;
        renderer.setScissor(7,y-1,size+2,height+2);
        renderer.setClearColor(0x526884,1);
        renderer.clear();
        renderer.setScissor(8,y,size,height);
        renderer.setViewport(8,y,size,height);
        renderer.setClearColor(0x162130,1);
        this.grid.position.z=0;
        renderer.render(this.scene,this.overview);
        renderer.setClearColor(0,0);
        renderer.setScissorTest(false);
        renderer.setViewport(0,0,w,h);
      }
    }
    for (const {el,p} of this.labels) {
      const q=p.clone().project(this.camera);
      el.style.left=(q.x+1)*50+"%";
      el.style.top=(1-q.y)*50+"%";
      el.hidden=this.replaying;
    }
  }

  private drawPart(part:Part) {
    if (this.part && JSON.stringify(this.part)===JSON.stringify(part)) return;
    const first=!this.part;
    this.part={...part};
    disposeCell(this.work);
    this.grid.position.set(part.x,part.y,part.z-part.thickness-2);
    for (const [i,slab] of slabs(part).entries()) {
      const geo=new T.BoxGeometry(...slab.size);
      const metal=new T.MeshStandardMaterial({color:i?0x879caf:0x7389a1,metalness:0.42,roughness:0.55});
      const plate=new T.Mesh(geo,metal);
      plate.position.set(...slab.centre);
      plate.add(new T.LineSegments(new T.EdgesGeometry(geo),lineMaterial(0x384d66)));
      this.work.add(plate);
    }
    if (first) this.fit();
  }

  private clearLabels() {
    this.labels.forEach(l=>l.el.remove());
    this.labels=[];
  }

  draw(job:Job,part:Part,draft:Point[]|null,focus:number) {
    this.stop();
    this.dragGuide.visible=false;
    this.job=job;
    this.marking=draft!==null;
    this.drawPart(part);
    if (this.view==="cell" || (draft && this.view==="front")) this.fit("iso");
    this.clearLabels();
    disposeCell(this.guides);
    this.indicator.visible=false;
    const strokes=(ps:Point[],color:number,i:number,thickness:number)=>{
      if (ps.length<2) return;
      const mesh=new T.InstancedMesh(new T.CylinderGeometry(thickness,thickness,1,10).rotateX(Math.PI/2),fill(color),ps.length-1);
      const pose=new T.Object3D();
      for (let j=1;j<ps.length;j++) {
        const a=v(ps[j-1]),b=v(ps[j]);
        pose.position.copy(a).lerp(b,0.5);
        pose.position.z+=0.7;
        pose.scale.z=a.distanceTo(b);
        pose.quaternion.setFromUnitVectors(up,b.sub(a).normalize());
        pose.updateMatrix();
        mesh.setMatrixAt(j-1,pose.matrix);
      }
      mesh.userData.seam=i;
      mesh.geometry.addEventListener("dispose",()=>mesh.dispose());
      this.guides.add(mesh);
    };
    for (const [i,seam] of job.seams.entries()) {
      const active=i===job.selected && !draft;
      if (!active) { strokes(centreline(seam),0xdbe9fc,i,1.6); continue; }
      const {runs}=plan([seam]);
      if (!runs.length) strokes(nodes(seam),0xff775c,i,2);
      for (const r of runs) {
        strokes(r.poses.map(p=>p.point),0x00d9ff,i,2.2);
        if (r.before) strokes([r.before.point,r.poses[0].point],0xffb451,i,1);
        if (r.after) strokes([r.poses[r.poses.length-1].point,r.after.point],0xffb451,i,1);
      }
      if (runs.length) {
        const dest=v(nodes(seam)[focus]??seam.start);
        const pose=runs[0].poses.reduce((a,b)=>v(b.point).distanceTo(dest)<v(a.point).distanceTo(dest)?b:a);
        this.indicator.position.set(...pose.point);
        this.indicator.quaternion.setFromEuler(new T.Euler((pose.w-180)*rad,pose.u*rad,0,"ZYX"));
        this.indicator.visible=true;
      }
    }
    if (draft) strokes(draft,0xffb54b,-1,1.8);
    const markers=draft??nodes(job.seams[job.selected]);
    markers.forEach((p,i)=>{
      const el=document.createElement("span");
      el.className="pin"+(i===focus?" focus":"");
      el.textContent=draft?String(i+1):i===0?"A":i===markers.length-1?"B":String(i);
      this.root.append(el);
      this.labels.push({el,p:v(p)});
    });
    this.renderer.domElement.style.cursor=draft?"crosshair":"grab";
    this.paint();
  }

  private bind(canvas:HTMLCanvasElement) {
    const caster=new T.Raycaster();
    const ray=(e:PointerEvent)=>{
      const r=canvas.getBoundingClientRect();
      caster.setFromCamera(new T.Vector2(2*(e.clientX-r.left)/r.width-1,1-2*(e.clientY-r.top)/r.height),this.camera);
      return caster.ray;
    };
    let gesture:{x:number;y:number;node:number;pointer:number;plane:T.Plane;origin:T.Vector3;delta:T.Vector3}|undefined;
    canvas.addEventListener("pointerdown",e=>{
      if (this.replaying || e.button!==0 || !e.isPrimary) return;
      const node=this.marking?-1:this.labels.findIndex(({el})=>{
        const r=el.getBoundingClientRect();
        return Math.hypot(e.clientX-r.left-r.width/2,e.clientY-r.top-r.height/2)<15;
      });
      const origin=this.labels[node]?.p.clone()??new T.Vector3();
      const normal=Math.abs(ray(e).direction.z)<0.12?caster.ray.direction.clone():up;
      const plane=new T.Plane().setFromNormalAndCoplanarPoint(normal,origin);
      const delta=origin.clone().sub(ray(e).intersectPlane(plane,new T.Vector3())??origin);
      gesture={x:e.clientX,y:e.clientY,node,pointer:e.pointerId,plane,origin,delta};
      if (node>=0) {
        e.stopImmediatePropagation();
        canvas.setPointerCapture(e.pointerId);
        this.controls.enabled=false;
      }
    },true);
    const drag=(e:PointerEvent)=>{
      if (!gesture || gesture.node<0 || gesture.pointer!==e.pointerId) return;
      const p=ray(e).intersectPlane(gesture.plane,new T.Vector3());
      if (!p) return;
      p.add(gesture.delta);
      if (this.snap) {
        for (const k of ["x","y","z"] as const) if (!gesture.plane.normal[k]) p[k]=Math.round(p[k]/5)*5;
      }
      if (!point(xyz(p))) return;
      const pin=this.labels[gesture.node];
      if (!pin) return;
      pin.p.copy(p);
      const pts=this.labels.map(l=>l.p.clone().addScaledVector(up,1));
      this.dragGuide.geometry.dispose();
      this.dragGuide.geometry=new T.BufferGeometry().setFromPoints(pts);
      this.dragGuide.visible=true;
      this.paint();
      return xyz(p);
    };
    canvas.addEventListener("pointermove",drag);
    canvas.addEventListener("pointerup",e=>{
      const g=gesture;
      if (!g || g.pointer!==e.pointerId) return;
      const clicked=Math.hypot(g.x-e.clientX,g.y-e.clientY)<4;
      const p=clicked?xyz(g.origin):drag(e);
      this.dragGuide.visible=false;
      gesture=undefined;
      this.controls.enabled=true;
      if (this.replaying) return;
      if (g.node>=0) return this.hooks.move(g.node,p??xyz(g.origin));
      if (!clicked) return;
      const r=ray(e);
      if (this.marking) return this.hooks.mark(onPart(r,this.part,this.snap));
      const hit=caster.intersectObjects(this.guides.children,false)[0];
      if (hit && hit.object.userData.seam>=0 && hit.object.userData.seam<this.job.seams.length) this.hooks.pick(hit.object.userData.seam);
    });
    canvas.addEventListener("lostpointercapture",()=>{
      if (gesture?.node!=null && gesture.node>=0) {
        this.dragGuide.visible=false;
        this.labels[gesture.node]?.p.copy(gesture.origin);
        this.paint();
      }
      gesture=undefined;
      this.controls.enabled=true;
    });
  }

  play(report:DryRunReport,device:string,pass:WeldPass) {
    const points=report.devices.find(d=>d.id===device)?.robot?.path;
    if (!points?.length || report.verdict!=="completed" || report.collisions?.length) return false;
    const track=weldTrack(pass,points);
    if (!track) return false;
    this.stop();
    const pb:Playback={device,points,durationMs:Math.max(report.simulatedMs,points[points.length-1].tMs??0),collisions:[]};
    const weld=buildRuns(pass,points,pass.runs??[[pass.start,pass.end]],false);
    this.playback={pb,pass,weld,track};
    this.guides.visible=this.indicator.visible=false;
    this.scene.add(weld.group);
    if (this.view==="top" || this.view==="front") this.fit("iso");
    this.seek(track.from);
    this.toggle();
    return true;
  }

  seek(ms:number) {
    if (!this.playback) return;
    const {pb,weld,track,pass}=this.playback;
    this.ms=Math.max(0,Math.min(ms,pb.durationMs));
    const sample=sampleAt(pb,this.ms);
    const posed=this.rig && sample.joints?.length===6 ? poseArm(this.rig,sample.joints) : null;
    if (this.robot) {
      this.robot.visible=!!posed;
      if (posed) for (const [name,m] of posed.nodes) {
        const node=this.robot.getObjectByName(name);
        if (node) {node.matrix.fromArray(m);node.matrixWorldNeedsUpdate=true;}
      }
    }
    weld.update(this.ms,sample,posed?.tool??null);
    const phase=pass.process ? phaseAt(pass.process,track.intervals,this.ms) : null;
    if (this.ms>=pb.durationMs) this.playing=false;
    this.hooks.tick(this.ms,pb.durationMs,this.playing,phase,weld.arc.visible,!!posed);
    this.paint();
  }

  rewind() {
    if (!this.playback) return;
    this.seek(this.playback.track.from);
    if (!this.playing) this.toggle();
  }

  toggle() {
    if (!this.playback) return;
    cancelAnimationFrame(this.frame);
    this.playing=!this.playing;
    this.last=performance.now();
    this.seek(this.ms>=this.playback.pb.durationMs ? this.playback.track.from : this.ms);
    const advance=(now:number)=>{
      if (!this.playing) return;
      this.seek(this.ms+Math.max(0,now-this.last)*this.speed);
      this.last=now;
      if (this.playing) this.frame=requestAnimationFrame(advance);
    };
    if (this.playing) this.frame=requestAnimationFrame(advance);
  }

  stop() {
    if (!this.playback) return;
    this.playing=false;
    cancelAnimationFrame(this.frame);
    this.scene.remove(this.playback.weld.group);
    disposeCell(this.playback.weld.group);
    this.playback=undefined;
    if (this.robot) this.robot.visible=false;
    this.guides.visible=true;
    for (const l of this.labels) l.el.hidden=false;
    this.paint();
  }
}
