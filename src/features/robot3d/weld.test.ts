import { describe, expect, it } from "vitest";
import { readScene, type WeldPass } from "../dryview/load";
import { phaseAt, weldTrack } from "../dryview/weld";
import { Matrix4, Vector3 } from "three";
import { buildRuns, buildWeld } from "./weld";
import { disposeCell } from "./cellScene";

const pass: WeldPass = { start: [-100, 650, 450], end: [100, 650, 450], torchLength: 150 };
const tip = (x: number, tMs: number, z = 450) => ({ x, y: 650, z, tMs });
const path = [tip(-100, 0, 600), tip(-100, 1000), tip(-100, 1050), tip(0, 3050), tip(100, 5050)];

describe("the simulated weld", () => {
  it("keeps bead width and height through seeking and allows a custom fixture", () => {
    const view = buildRuns(pass, path, [[pass.start,pass.end]], false, [{width:10,height:2}]);
    const m = new Matrix4();
    for (const i of [4,3]) {
      view.update(path[i].tMs,path[i],null);
      view.bead.getMatrixAt(0,m);
      const scale = new Vector3().setFromMatrixScale(m);
      expect(scale.x * 6.8).toBeCloseTo(10);
      expect(scale.y * 3.4).toBeCloseTo(2);
      expect(scale.z).toBeCloseTo(i===4?200:100);
    }
    disposeCell(view.group);
  });

  it("bounds the temporary tool and both endpoints before drawing", () => {
    expect(readScene({ weld: pass })?.weld).toEqual(pass);
    for (const bad of [{ torchLength: 0 }, { torchLength: Infinity }, { end: pass.start }, { start: [0, 1] }, { end: [0, 1, NaN] }]) {
      expect(() => readScene({ weld: { ...pass, ...bad } })).toThrow();
    }
  });

  it("skips approach, dwell, departure and incomplete passes, including on reversed seams", () => {
    const track = weldTrack(pass, path)!;
    expect(track.from).toBe(1050);
    expect(track.at(1000, path[1])).toEqual({ mm: 0, arc: false });
    expect(track.at(3050, tip(0, 3050, 473)).arc).toBe(false);
    expect(track.at(5050, path[4])).toEqual({ mm: 200, arc: false });
    expect(weldTrack(pass, path.slice(0, -1))).toBeNull();
    const reverse = weldTrack({ ...pass, start: pass.end, end: pass.start }, [tip(100, 0), tip(-100, 4000)])!;
    expect(reverse.at(1000, tip(50, 1000))).toEqual({ mm: 50, arc: true });
  });

  it("finds the seam when the core samples either side of the corner", () => {
    const samples = [
      { x: -99.72, y: 650.26, z: 450.45, tMs: 4040 }, tip(-98.51, 4140), tip(99.95, 8130), tip(100, 8150),
    ];
    expect(weldTrack(pass, samples)).toMatchObject({ from: 4040, to: 8150 });
  });

  it("poses the torch and bead from the same sample, also after a backward seek", () => {
    const scene = buildWeld(pass, path);
    scene.update(5050, path[4], [100, 650, 600]);
    expect(scene.guide.visible).toBe(false);
    expect(scene.arc.visible).toBe(false);
    scene.update(3050, path[3], [0, 650, 600]);
    expect(scene.torch.position.toArray()).toEqual([0, 650, 450]);
    expect(scene.arc.visible).toBe(true);
    expect(scene.bead.scale.x).toBe(100);
    expect(scene.guide.scale.x).toBe(100);
    scene.group.updateMatrixWorld(true);
    expect(scene.arc.matrixWorld.elements.slice(12, 15)).toEqual(scene.torch.position.toArray());
    scene.update(0, path[0], [-100, 650, 750]);
    expect(scene.arc.visible || scene.bead.visible).toBe(false);
    expect(scene.guide.scale.x).toBe(200);
    disposeCell(scene.group);
  });
});

it("replays curves and skips the gap between separate runs, in either direction", () => {
  const runs = [[pass.start,[-80,660,450],[-60,650,450]],[[30,650,450],pass.end]];
  const weld = readScene({weld:{...pass,end:runs[0][2],runs}})!.weld!;
  const path = [tip(-100,10),{...tip(-80,20),y:660},tip(-60,30),tip(30,100),tip(100,200)];
  const track = weldTrack(weld,path)!;
  expect(track.at(20,path[1]).arc).toBe(true);
  expect(track.at(60,tip(0,60)).arc).toBe(false);
  expect(track.at(140,tip(50,140)).mm).toBeCloseTo(Math.sqrt(500)*2+20);
  expect(weldTrack(weld,path.slice(0,-1))).toBeNull();
  const scene = buildWeld(weld,path);
  scene.update(200,path[4],null);
  expect(scene.guide.visible).toBe(false);
  scene.update(20,path[1],null);
  expect(scene.arc.visible && scene.guide.visible).toBe(true);
  scene.update(0,path[0],null);
  expect(scene.bead.visible).toBe(false);
  disposeCell(scene.group);
  for (const bad of [[],[[pass.start]],Array(121).fill(runs[0]),[[pass.start,pass.start]],[[pass.start,[NaN,0,0]]]]) {
    expect(() => readScene({weld:{...pass,runs:bad}})).toThrow();
  }
});

it("bounds process metadata and distinguishes gas, contact, crater and idle",()=>{
  const process=[{seam:1,current:80,pre:200,crater:100,post:300}];
  const intervals=[{from:1000,to:2000}];
  const phase=(t:number)=>phaseAt(process,intervals,t)?.label;
  expect([799,800,1000,2000,2100,2400].map(phase)).toEqual([undefined,"dryview.weld.pre",null,"dryview.weld.crater","dryview.weld.post",undefined]);
  expect(()=>readScene({weld:{...pass,process:[]}})).toThrow();
  expect(()=>readScene({weld:{...pass,process:[{...process[0],current:-1}]}})).toThrow();
});

it("keeps inline and Workspace replay aligned across a gap and a backward seek", () => {
  const runs: NonNullable<WeldPass["runs"]> = [
    [pass.start, [-60,660,450], [-20,650,450]], [[40,650,450],pass.end],
  ];
  const job = {...pass, runs};
  const trace = [tip(-100,10),{...tip(-60,50),y:660},tip(-20,90),tip(40,150),tip(100,210)];
  const workspace = buildWeld(job,trace);
  const editor = buildRuns(job,trace,runs,false);
  for (const index of [4,1,3,2,1]) {
    const p = trace[index];
    for (const view of [workspace,editor]) view.update(p.tMs,p,null);
    expect(editor.torch.position.toArray()).toEqual(workspace.torch.position.toArray());
    expect(editor.arc.visible).toBe(workspace.arc.visible);
    expect(editor.bead.visible).toBe(workspace.bead.visible);
    expect(editor.guide.visible).toBe(workspace.guide.visible);
  }
  disposeCell(workspace.group);
  disposeCell(editor.group);
});

it("scales the tool mesh and the clearance probes on the same axis", async () => {
  const { torchLength, torchClearance, torchModel } = await import("../../../shared/robot3d");
  const { Box3 } = await import("three");
  for (const length of [torchLength, 225]) {
    const model = torchModel(length);
    const bounds = new Box3().setFromObject(model);
    expect(bounds.max.z).toBeCloseTo(length);
    const probes = torchClearance(length);
    expect(probes.at(-1)![0]).toBeCloseTo(148*length/150);
    for (const [z,r] of probes) {
      expect(z).toBeLessThanOrEqual(bounds.max.z);
      expect(r).toBeLessThanOrEqual(bounds.max.x);
    }
    disposeCell(model);
  }
});
