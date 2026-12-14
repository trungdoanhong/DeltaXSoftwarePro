import { readOffsets } from "./offsets";
import { check, compile, type Seam } from "./model";
import { centreline, nodes, plan, settings, validOptions } from "./plan";
import { anchored, edges, phoneSample, translate } from "./teach";
import { projection } from "./view";
import { studio } from "./text";
import type { PhoneState } from "../../sdk";
import complex from "../../../fixtures/plugins/weld-job.gscript?raw";

import { describe, expect, it } from "vitest";
import type { DeviceInfo, Robot } from "../../sdk";
import project from "../dev/project.json";
import script from "../../../fixtures/plugins/weld-elbot.gscript?raw";
import { length, limit, preview, problem, sample, sourceState, validJob } from "./model";
import { words } from "./text";
import { iso, scene } from "./view";

const arm: Robot = project.robots[0];
const power: DeviceInfo = {
  id: "io0", name: "Weld Simulator", kind: "io", model: "welder-sim", simulated: true, connection: "connected",
  state: { signals: { values: { Ready: 1, Fault: 0, ArcOn: 0, TestFault: 0 } } },
};
const seam = sample().seams[0];

describe("Delta X Weld", () => {
  it("previews the exact 200 mm pass tested on the core without outputs", () => {
    expect(length(seam)).toBe(200);
    expect(preview(seam,arm,"off",false)).toBe(script);
    expect(script).toContain("assert(#robot0.Simulated == 1,");
    expect(script).not.toMatch(/#io|Weld Simulator/);
    expect(preview(seam,arm,"off",true)).toContain('assert(#robot0.Simulated == 1, "Chỉ mô phỏng")');
    expect(script).not.toMatch(/OUT |M0[35]|ArcOn=[^=]/);
    expect(preview({ start: seam.end, end: seam.start },arm,power,true)).toContain("G01 X-100 Y650 Z450 W180 U0 V0 F50");
    expect(Object.keys(words.vi)).toEqual(Object.keys(words.en));
  });

  it("always requires a connected simulated Elbot and only skips source checks when opted out", () => {
    for (const change of [{ simulated:false }, { connected:false }, { model:"delta-x-3" }, { id:"robot0\nG28" }]) {
      expect(preview(seam,{...arm,...change},"off",false)).toBeNull();
      expect(preview(seam,{...arm,...change},power,false)).toBeNull();
    }
    expect(preview(seam,arm,undefined,false)).toBeNull();
    for (const fault of [{Ready:0},{Fault:1},{TestFault:1},{ArcOn:1}]) {
      const state = {signals:{values:{Ready:1,Fault:0,TestFault:0,ArcOn:0,...fault}}};
      expect(preview(seam,arm,{...power,state},false)).toBeNull();
    }
    for (const change of [{ simulated:false }, { model:"modbus-io" }, { connection:"lost" }, { state:{} },
        { id:"io0\nG28" }]) {
      expect(preview(seam,arm,{...power,...change},false)).toBeNull();
    }
    expect(sourceState({...power,state:{signals:{values:{ TestFault:1 }}}})).toBe("fault");
  });

  it("checks every coordinate, the editor selection and the two endpoints", () => {
    expect(validJob(sample())).toBe(true);
    expect(validJob({seams:[],selected:0})).toBe(false);
    expect(validJob({seams:[seam],selected:1})).toBe(false);
    expect(validJob({seams:Array(limit+1).fill(seam),selected:0})).toBe(false);
    for (const x of [NaN,Infinity,10001,0.00001]) {
      const j = sample();
      j.seams[0].end[0] = x;
      expect(validJob(j)).toBe(false);
      expect(preview(j.seams[0],arm,power,false)).toBeNull();
    }
    expect(problem({start:seam.start,end:seam.start},arm)).toBe("short");
    expect(problem({...seam,end:[1100,100,200]},arm)).toBe("outside");
    expect(problem({...seam,start:[0,0,-1]},arm)).toBe("outside");
  });

  it("projects vertical and coincident endpoints without invalid SVG", () => {
    const job = sample();
    job.seams.push({start:[0,0,0],end:[0,0,100]});
    const svg = scene(job,iso);
    expect(svg).toContain('data-pick="1"');
    expect(scene(job,{yaw:0,pitch:Math.PI/2})).not.toEqual(svg);
    job.seams = [{start:[0,0,0],end:[0,0,0]}];
    expect(scene(job,iso)).not.toMatch(/NaN|Infinity/);
  });
});

const curve:Seam = {...seam,kind:"arc",via:[[0,690,450]],options:{
  work:5,travel:4,approach:20,withdraw:25,speed:40,current:80,pre:200,post:300,crater:100,weave:"zigzag",pitch:30,width:4,
}};
const stitch:Seam = {start:[100,585,450],end:[-100,585,450],options:{mode:"intermittent",stitch:45,gap:35,approach:20,withdraw:20}};

describe("Weld job geometry",()=>{
  it("previews the exact woven and stitched job exercised on the core",()=>{
    const result=check([curve,stitch],arm);
    expect(result.runs).toHaveLength(4);
    expect(compile(result,arm,power,false)).toBe(complex);
    const motion = (script:string) => script.slice(script.indexOf("useFrame()"));
    expect(motion(compile(result,arm,"off",false)!)).toBe(motion(complex));
    expect(complex).not.toMatch(/\bOUT\b|\bM0[35]\b/);
    expect(result.runs[0].before!.point[2]).toBeGreaterThan(450);
    expect(result.runs[1].poses[1].point).toEqual([55,585,450]);
    expect(result.runs[2].poses[0].point).toEqual([20,585,450]);
    expect(Object.keys(studio.vi)).toEqual(Object.keys(studio.en));
  });
  it("follows the taught major arc in 3D and rejects coincident and collinear points",()=>{
    const arc:Seam={start:[1,0,0],via:[[-1,0,0]],end:[0,0,1],kind:"arc"};
    expect(length(arc)).toBeCloseTo(1.5*Math.PI,2);
    expect(centreline(arc).some(p=>p[0]<-0.99)).toBe(true);
    expect(problem({...arc,via:[[1,0,0]]})).toBe("curveError");
    expect(problem({...curve,via:[[0,650,450]]})).toBe("curveError");
    const spline:Seam={...curve,kind:"curve",via:[[0,670,460],[70,620,440]]};
    expect(centreline(spline)[0]).toEqual(spline.start);
    expect(centreline(spline).at(-1)).toEqual(spline.end);
    expect(nodes(spline)).toHaveLength(4);
    expect(projection(sample(),{yaw:0,pitch:0}).shift([0,0,0],0,-20)[1]).toBe(0);
  });
  it("links passes, layers and mirrored copies without mutating the original",()=>{
    const s:Seam={...seam,options:{copies:2,mirror:"flipX",passes:2,layers:2}};
    const {runs}=plan([s]);
    expect(runs).toHaveLength(8);
    expect(runs[1].poses[0].point).toEqual([-100,655,450]);
    expect(runs[2].poses[0].point).toEqual([-100,650,453]);
    expect(runs[4].poses[0].point).toEqual([100,710,450]);
    expect(settings(s).speed).toBe(50);
    expect(plan([{...s,options:{mode:"tack",gap:17}}]).runs).toHaveLength(10);
    expect(plan([{...s,options:{weave:"triangle"}}]).runs[0].poses[2].point).toEqual([-90,653,450]);
    expect(seam.start).toEqual([-100,650,450]);
  });
  it("rejects corrupt options, unsafe path sizes and out-of-workspace intermediate points",()=>{
    for (const bad of [{speed:0},{layers:1.5},{gap:NaN},{current:"5\nG28"},{weave:"script"},{pitch:null}]) {
      expect(validOptions(bad as never)).toBe(false);
      expect(preview({...seam,options:bad as never},arm,power,false)).toBeNull();
    }
    expect(problem({...seam,options:{copies:20,layers:10}})).toBe("tooMany");
    expect(problem({...seam,options:{copies:2,dy:0}})).toBe("overlap");
    expect(problem({...curve,via:[[0,1160,450]]},arm)).toBe("outside");
    expect(problem({...seam,options:{copies:2,dy:550}},arm)).toBe("outside");
    expect(validJob({...sample(),records:[{date:0,seam:0,mm:1,ok:true,runs:1,seconds:1}]})).toBe(true);
  });
  it("imports model space millimetre edges and handles a DXF arc across zero",()=>{
    const data="0\nSECTION\n2\nENTITIES\n0\nLINE\n10\n1\n20\n2\n11\n3\n21\n4\n0\nARC\n10\n0\n20\n0\n40\n10\n50\n350\n51\n10\n0\nENDSEC";
    const list=edges(data);
    expect(list).toHaveLength(2);
    expect(list[1].via).toEqual([[10,0,0]]);
    expect(list[0].draft).toBe(true);
    expect(anchored([10,0,0],[0,0,0],seam.start,{
      name:"turned",origin:[20,40,60],xPoint:[20,140,60],planePoint:[-80,40,60],
    })).toEqual([-100,660,450]);
    expect(edges("9\n$INSUNITS\n70\n1\n"+data)).toEqual([]);
    expect(edges(data.replace("ENTITIES","BLOCKS"))).toEqual([]);
    expect(edges(data.replace("LINE","LINE\n67\n1"))).toHaveLength(1);
    expect(translate(list[0].end,list[0].start,seam.start)).toEqual([-98,652,450]);
  });
  it("requires current, registered, stationary-control phone tracking",()=>{
    const state={status:"connected",seen:true,pose:{position:[1,2,3]},drive:{on:false},tracking:"sheet"} as PhoneState;
    expect(phoneSample(state)?.p).toEqual([1,2,3]);
    for (const change of [{status:"closed"},{seen:false},{hold:true},{drive:{on:true}},{tracking:"ar",aligned:false}]) {
      expect(phoneSample({...state,...change} as PhoneState)).toBeNull();
    }
  });
});

it("applies offline touch and scan offsets before fixture indexing and checks the resulting reach",()=>{
  const csv="percent,dx,dy,dz\n";
  expect(readOffsets(csv+"0,0,1,0\n45,1,2,3")).toBeNull();
  expect(readOffsets(csv+"0,0,1,101")).toBeNull();
  const offsets=readOffsets(csv+"0,0,0,1\n50,0,5,2\n100,0,0,3")!;
  const result=check([{...seam,offsets,options:{copies:2,dy:0,indexAngle:90}}],arm);
  expect(result.runs[0].poses[1].point).toEqual([0,655,452]);
  expect(result.runs[1].poses[1].point).toEqual([-5,650,452]);
  expect(problem({...seam,offsets:[[0,0,0,50]],options:{copies:2,dy:0,indexAngle:180,pivotY:1000}},arm)).toBe("outside");
});

describe("Weld 0.4.3 compatibility", () => {
  it("keeps source mode explicit and addresses only the selected IDs", () => {
    const other = {...arm, id:"robot7"};
    const alone = preview(seam,other,"off",false)!;
    expect(alone).toBe(script.replaceAll("#robot0.", "#robot7."));
    expect(preview(seam,other,{...power,id:"io3"},false)).toContain("#io3.Ready == 1");
    for (const connection of ["lost","disconnected"]) {
      expect(preview(seam,other,{...power,connection},false)).toBeNull();
    }
    expect(preview(seam,other,undefined,false)).toBeNull();
    expect(preview(seam,other,"off",false)).toBe(alone);
  });

  it("accepts saved jobs predating workpiece dimensions without mutating them", () => {
    const old = {selected:1,seams:[curve,stitch],recipe:{speed:30}};
    const before = JSON.stringify(old);
    expect(validJob(old)).toBe(true);
    expect(compile(check(old.seams, arm), arm, power, false)).toBe(complex);
    expect(JSON.stringify(old)).toBe(before);
    expect(validJob({...old, selected:2})).toBe(false);
  });
});
