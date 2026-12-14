import { fromFrame } from "../../../src/api/armPose";
import type { PhoneState, WorkFrame } from "../../sdk";
import { point, type Point, type Seam } from "./model";
import { round } from "./plan";

export function phoneSample(s:PhoneState) {
  if (s.status !== "connected" || !s.seen || !s.pose || s.drive.on || s.drive.moving || s.hold ||
    !(s.tracking==="sheet" || (s.tracking==="ar" && s.aligned))) return null;
  const p = s.pose.position.map(round) as Point;
  return point(p) ? {p,frame:JSON.stringify([s.phone?.name,s.tracking,s.squareMm,s.camera])} : null;
}

export function translate(p:Point,origin:Point,target:Point) {
  return p.map((v,i)=>round(v-origin[i]+target[i])) as Point;
}

// Flat ASCII DXF in millimetres, robot-aligned axes. Never interpret blocks,
// paper space, non-default OCS or non-mm drawings as robot coordinates.
export function edges(text:string):Seam[] {
  if (text.length>4_000_000) return [];
  const lines = text.trim().split(/\r?\n/);
  const result:Seam[] = [];
  let entities = false;
  for (let i=0;i+1<lines.length;) {
    const code = lines[i++].trim(), value = lines[i++].trim();
    if (code==="9" && value==="$INSUNITS" && !["0","4"].includes(lines[i+1]?.trim())) return [];
    if (code!=="0") continue;
    if (value==="SECTION") entities = lines[i]?.trim()==="2" && lines[i+1]?.trim()==="ENTITIES";
    if (value==="ENDSEC") entities = false;
    if (!entities || (value!=="LINE" && value!=="ARC")) continue;
    const data = new Map<string,number>();
    while (i+1<lines.length && lines[i].trim()!=="0") {
      const key = lines[i++].trim(), raw = lines[i++].trim();
      data.set(key,raw ? Number(raw) : NaN);
    }
    const get = (k:number,d=NaN) => data.get(String(k)) ?? d;
    if (get(67,0)!==0 || get(210,0)!==0 || get(220,0)!==0 || get(230,1)!==1) continue;
    const x=get(10),y=get(20),z=get(30,0);
    let s:Seam;
    if (value==="LINE") {
      s = {start:[x,y,z].map(round) as Point,end:[get(11),get(21),get(31,0)].map(round) as Point};
    } else {
      const r=get(40), start=get(50), sweep=((get(51)-start)%360+360)%360;
      if (!(r>0 && sweep>0)) continue;
      const at = (t:number):Point => {
        const a = (start+t*sweep)*Math.PI/180;
        return [round(x+r*Math.cos(a)),round(y+r*Math.sin(a)),round(z)];
      };
      s = {kind:"arc",start:at(0),via:[at(0.5)],end:at(1)};
    }
    if (point(s.start) && point(s.end) && (!s.via || s.via.every(point))) result.push({...s,draft:true});
    if (result.length===500) break;
  }
  return result;
}

// Transform a measured displacement, never a command. The robot point at the
// anchor remains fixed even when the selected work frame has a non-zero origin.
export function anchored(p:Point,origin:Point,target:Point,frame?:WorkFrame):Point|null {
  if (!frame) return translate(p,origin,target);
  const [x,y,z]=translate(p,origin,[0,0,0]);
  const out=fromFrame({x,y,z},frame);
  return out ? translate([out.x,out.y,out.z],frame.origin,target) : null;
}
