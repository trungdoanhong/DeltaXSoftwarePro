import { expect, it, vi } from "vitest";
import type { DeviceInfo } from "../../sdk";
import project from "../dev/project.json";
import { WeldDevices } from "./devices";
import { sourceState } from "./model";

const robot = project.robots[0];
const io:DeviceInfo = {id:"io0",name:"Source",kind:"io",model:"welder-sim",simulated:true,connection:"connected",
  state:{signals:{values:{Ready:1,Fault:0,ArcOn:0,TestFault:0}}}};

it("reads only eligible robots, without polling I/O until requested", async () => {
  const devices = vi.fn(async () => [io]);
  const read = async () => ({...project,robots:[{...robot,simulated:false},{...robot,connected:false},robot]});
  const cell = new WeldDevices({project:read,devices},vi.fn());
  await cell.refresh();
  await cell.refresh(false);
  expect(cell.arms).toEqual([robot]);
  expect(devices).not.toHaveBeenCalled();
  expect(cell.power).toBe("off");
});

it("stops on loss of the selected source without substituting another one", async () => {
  const other = {...io,id:"io1"};
  let list = [io,other];
  const update = vi.fn();
  const cell = new WeldDevices({project:async()=>project,devices:async()=>list},update);
  cell.setTest(true);
  await cell.refresh();
  expect(cell.power).toBe(io);
  list = [other];
  await cell.refresh(false);
  expect(update).toHaveBeenLastCalledWith(true,false);
  expect(sourceState(cell.power)).toBe("noSource");
  expect(cell.test?.id).toBe(io.id);
  cell.setTest(false);
  expect(cell.power).toBe("off");
});

it("discards delayed device reads after changing mode or closing", async () => {
  let resolve!: (v:DeviceInfo[])=>void;
  const update = vi.fn();
  const cell = new WeldDevices({project:async()=>project,devices:()=>new Promise(r=>{resolve=r;})},update);
  cell.setTest(true);
  const pending = cell.refresh(false);
  cell.setTest(false);
  await cell.refresh();
  resolve([io]);
  await pending;
  expect(update).toHaveBeenCalledTimes(1);
  expect(cell.sources).toEqual([]);
  expect(cell.power).toBe("off");
});
