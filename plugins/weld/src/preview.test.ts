import { expect, it, vi } from "vitest";
import type { DryRunReport } from "../../sdk";
import { check, sample } from "./model";
import { requestPreview } from "./preview";

const runs = check(sample().seams).runs;
const robot = (id:string,x:number) => ({id,name:id,robot:{travelMm:200,movingMs:10,path:[{x,y:650,z:450}]}});
const report: DryRunReport = {verdict:"completed",simulatedMs:10,devices:[robot("robot0",0),robot("robot1",100)]};
const selection = {source:"G90",device:"robot1",revision:1,reviewed:true};

it("leaves the source out of default previews and takes the requested trace", async () => {
  const dryRun = vi.fn(async () => report);
  const reply = await requestPreview({dryRun}, async()=>{}, ()=>selection,runs,"Pass",true);
  expect(reply?.trace[0].x).toBe(100);
  expect(reply?.weld).not.toHaveProperty("sourceId");
  expect(dryRun).toHaveBeenCalledWith(expect.objectContaining({device:"robot1",inline:true}));
});

it.each([{revision:2},{device:"robot0"},{sourceId:"io1"},{source:null},{reviewed:false}])(
  "drops a stale response after a stop or change %j", async change => {
    let finish!: (r:DryRunReport)=>void;
    const current = {...selection,sourceId:"io0"};
    const dryRun = vi.fn(()=>new Promise<DryRunReport>(r=>{finish=r;}));
    const pending = requestPreview({dryRun},async()=>{},()=>current,runs,"Pass",true);
    await Promise.resolve();
    expect(dryRun).toHaveBeenCalledOnce();
    Object.assign(current,change);
    finish(report);
    expect(await pending).toBeUndefined();
  });

it("does not dispatch after a failed preflight", async () => {
  const dryRun = vi.fn(async()=>report);
  let source:string|null = "G90";
  await requestPreview({dryRun},async()=>{source=null;},()=>({...selection,source}),runs,"Pass",false);
  expect(dryRun).not.toHaveBeenCalled();
});
