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
    expect(preview(seam,arm,power,false)).toBe(script);
    expect(script).not.toMatch(/OUT |M0[35]|ArcOn=[^=]/);
    expect(preview({ start: seam.end, end: seam.start },arm,power,true)).toContain("G01 X-100 Y650 Z450 W180 U0 V0 F50");
    expect(Object.keys(words.vi)).toEqual(Object.keys(words.en));
  });

  it("requires a connected simulated pair, known source signals and valid identifiers", () => {
    for (const change of [{ simulated:false }, { connected:false }, { model:"delta-x-3" }, { id:"robot0\nG28" }]) {
      expect(preview(seam,{...arm,...change},power,false)).toBeNull();
    }
    for (const change of [{ simulated:false }, { model:"modbus-io" }, { connection:"lost" }, { state:{} },
        { id:"io0\nG28" }, { state:{signals:{values:{ Ready:1, Fault:0, ArcOn:1, TestFault:0 }}} }]) {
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
