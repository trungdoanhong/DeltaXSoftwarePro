import { expect, it } from "vitest";
import { sourceState } from "../../../plugins/weld/src/model";
import { sourceReady } from "./replay";

it("checks real host values and plugin snapshots against the same source cases", () => {
  const model = "welder-sim";
  const config = {kind:"io",profile:model,link:{type:"simulated",model}} as const;
  const good = {Ready:1,Fault:0,ArcOn:0,TestFault:0};
  for (const values of [good,{...good,Ready:0},{...good,Fault:1},{...good,ArcOn:1},{...good,TestFault:1},{Ready:1}]) {
    const state = {signals:{values:values as Record<string,number>}};
    for (const connection of ["connected","disconnected","lost"] as const) {
      const ready = values === good && connection === "connected";
      expect(sourceReady({config,state,connection})).toBe(ready);
      expect(sourceState({id:"io0",name:"Source",model,kind:"io",simulated:true,state,connection})==="ready").toBe(ready);
    }
  }
  expect(sourceReady()).toBe(false);
  expect(sourceReady({config:{...config,link:{type:"simulated",model:"modbus-io"}},
    connection:"connected",state:{signals:{values:good}}})).toBe(false);
});
