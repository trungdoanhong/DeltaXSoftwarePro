import { describe, expect, it } from "vitest";
import { Ray, Vector3 } from "three";
import { inspect, traceHit } from "./inspect";
import { length, sample, validJob, type Job, type Seam } from "./model";
import { bodies, features, fitPart, onPart, place, shapes, type Part } from "./part";
import { plan } from "./plan";
import { studio } from "./text";
import project from "../dev/project.json";

const part=fitPart(sample());
const arm=project.robots[0];
const pick=(p:Part,x:number,y:number)=>onPart(new Ray(new Vector3(x,y,1200),new Vector3(0,0,-1)),p,true);
const tilt=(p:Part)=>features(p).filter(e=>e.kind==="joint").map(e=>e.seam);

describe("Weld fixture editor",()=>{
  it("keeps saved plates, rejects invalid rotations and shares language keys",()=>{
    const old=JSON.parse(JSON.stringify(part));
    delete old.height;
    delete old.yaw;
    expect(validJob({...sample(),part:old})).toBe(true);
    expect(validJob({...sample(),part:{...part,yaw:181}})).toBe(false);
    expect(validJob({...sample(),part:{...part,height:0}})).toBe(false);
    expect(Object.keys(studio.en)).toEqual(Object.keys(studio.vi));
  });
  it("offers a valid one-click seam on every primitive and suggests both tee faces",()=>{
    for (const shape of shapes) {
      const p={...part,shape};
      expect(bodies(p).length).toBeGreaterThan(0);
      const seams=features(p).map(e=>e.seam);
      expect(validJob({part:p,seams,selected:0})).toBe(true);
      for (const seam of seams) expect(plan([seam]).error).toBeUndefined();
    }
    const tee={...part,shape:"tee" as const};
    expect(tilt(tee).map(s=>s.options?.work)).toEqual([45,-45]);
    expect(tilt(tee).map(s=>inspect(s,tee,arm))).toEqual([null,null]);
    expect(pick(tee,0,650)).toEqual([0,650,530]);
    expect(pick(tee,0,665)).toEqual([0,665,450]);
    expect(pick(tee,151,650)).toBeNull();
    expect(tilt({...part,shape:"angle"})[0].start).toEqual([-150,728,450]);
  });
  it("picks the actual pipe rim and never fills the central opening",()=>{
    const p={...part,shape:"pipe" as const};
    expect(pick(p,0,650)).toBeNull();
    expect(bodies({...p,depth:40,thickness:30})[0].bore).toBe(120);
    expect(pick(p,150,650)).toEqual([150,650,450]);
    const rim=features(p)[0].seam;
    expect(length(rim)).toBeCloseTo(150*Math.PI,0);
    expect(inspect(rim,p,arm)).toBeNull();
    expect(inspect(sample().seams[0],p,arm)?.reason).toBe("offPart");
  });
  it("translates and turns a linked pattern, its mirror, pivots and measured offsets together",()=>{
    const job:Job={part,selected:0,seams:[{...sample().seams[0],via:[[0,680,450]],kind:"arc",
      options:{mirror:"flipY",copies:2,indexAngle:10}, offsets:[[0,2,1,0]]}]};
    const moved=place(job,{...part,x:20,z:470,yaw:90},true);
    expect(moved.seams[0].start).toEqual([20,550,470]);
    expect(moved.seams[0].via).toEqual([[-10,650,470]]);
    expect(moved.seams[0].offsets).toEqual([[0,-1,2,0]]);
    expect(moved.seams[0].options).toMatchObject({dx:-60,dy:0,pivotX:20,pivotY:650});
    const first=plan(job.seams).runs,second=plan(moved.seams).runs;
    expect(second.length).toBe(2);
    first.forEach((r,i)=>r.poses.forEach(({point:[x,y,z]},j)=>{
      const q=second[i].poses[j].point;
      expect(q[0]).toBeCloseTo(20-(y-650),2);
      expect(q[1]).toBeCloseTo(650+x,2);
      expect(q[2]).toBeCloseTo(z+20,2);
    }));
    expect(place(job,moved.part!,false).seams).toEqual(job.seams);
    expect(job.seams[0].start).toEqual([-100,650,450]);
    expect(pick(moved.part!,20,550)).toEqual([20,550,470]);
  });
});

describe("Weld preflight",()=>{
  const s=sample().seams[0];
  it("checks the inside of segments and distinguishes off-face, tilt and reach",()=>{
    expect(inspect(s,part,arm)).toBeNull();
    expect(inspect(s,{...part,z:456},arm)?.reason).toBe("insidePart");
    expect(inspect(s,{...part,z:470},arm)?.reason).toBe("torchHit");
    expect(inspect(s,{...part,z:420},arm)?.reason).toBe("offPart");
    expect(inspect({...s,end:[100,1200,450]},part,arm)?.reason).toBe("reachHint");
    const tee={...part,shape:"tee" as const};
    const crossing:Seam={start:[0,590,450],end:[0,710,450]};
    expect(inspect(crossing,tee,arm)?.reason).toBe("torchHit");
    expect(inspect({...tilt(tee)[0],options:{work:-45}},tee,arm)?.reason).toBe("torchHit");
    expect(inspect({...s,draft:true},part,arm)?.reason).toBe("reviewDraft");
  });
  it("reports link proximity from recorded joint samples and accepts a clear pose",()=>{
    const pivot=([x,y,z]:number[])=>({joints:[{node:"a",pivot:[x,y,z] as [number,number,number],
      axis:[0,0,1] as [number,number,number],zero:0}],tool:[0,650,600] as [number,number,number]});
    const trace=[{tMs:0,x:0,y:650,z:450,joints:[0,0,0,0,0,0]}];
    const runs=plan([s]).runs;
    expect(traceHit(part,trace,pivot([0,650,450]),runs)?.hit.reason).toBe("armHit");
    expect(traceHit(part,trace,pivot([0,650,800]),runs)).toBeNull();
    expect(traceHit(part,[],pivot([0,650,450]),runs)).toBeNull();
  });
  it("tracks layer and pass independently across intermittent runs",()=>{
    const runs=plan([{...s,options:{layers:2,passes:2,mode:"intermittent"}}]).runs;
    expect(runs).toHaveLength(16);
    expect(runs.map(r=>r.layer)).toEqual([...Array(8).fill(0),...Array(8).fill(1)]);
    expect(runs[12]).toMatchObject({pass:1,copy:0,layer:1});
  });
});
