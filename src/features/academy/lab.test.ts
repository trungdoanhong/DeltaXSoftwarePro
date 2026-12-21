import { describe, expect, it } from "vitest";
import { academy } from "../../i18n/academy";
import { batch, calibration, checks, faults, inFrame, objectives, sample, sequence, slots, update, validTray, type Action } from "./lab";

function lab(id: number) {
  let state = sample(id);
  const send = (action: Action) => { state = update(state, action); };
  function finish() {
    for (let n = 0; state.queue.length && n < 1000; n++) send({ type: "tick", ms: 100 });
    expect(state.queue).toHaveLength(0);
  }
  return { get s() { return state; }, send, finish };
}

describe("D600 Academy", () => {
  it("pairs both languages and provides a fresh, unsolved sample for each lesson", () => {
    expect(Object.keys(academy.vi)).toEqual(Object.keys(academy.en));
    for (let i = 1; i <= 15; i++) {
      const goals = objectives(sample(i));
      expect(goals).toHaveLength(3);
      expect(goals.every(Boolean)).toBe(false);
      for (const part of ["title","goal","s1","s2","s3","why","fix","quiz","yes","no","extra"]) {
        for (const dict of [academy.en, academy.vi]) expect(dict["ac." + i + "." + part]?.trim()).toBeTruthy();
      }
    }
  });

  it("requires Home, checks reach and prevents sideways motion below travel height", () => {
    const h = lab(2);
    h.send({ type: "jog", axis: "w", value: 15 });
    expect(h.s.message).toBe("needHome");
    h.send({ type: "home" });
    h.send({ type: "jog", axis: "x", value: 221 });
    expect(h.s.tip.x).toBe(0);
    h.send({ type: "jog", axis: "z", value: -80 });
    h.send({ type: "jog", axis: "y", value: 10 });
    expect(h.s.message).toBe("limit");
    expect(h.s.tip.y).toBe(0);
  });

  it("teaches each pose only at the correct tip location", () => {
    const h = lab(5);
    for (const value of ["Pick","Place","Safe"]) {
      h.send({ type: "point", value });
      expect(h.s.message).toBe("wrongPoint");
      h.send({ type: "goto", value });
      h.finish();
      h.send({ type: "point", value });
    }
    expect(objectives(h.s).every(Boolean)).toBe(true);
  });

  it("blocks incomplete instructions, then picks at the fixed point", () => {
    const h = lab(6);
    h.send({ type: "block", value: "take" });
    h.send({ type: "run" });
    expect(h.s.queue).toHaveLength(0);
    for (const value of sequence) h.send({ type: "block", value });
    h.send({ type: "run" });
    h.finish();
    expect(h.s.placed).toEqual(slots(h.s).slice(0, 1));
    expect(objectives(h.s).every(Boolean)).toBe(true);
  });

  it("limits the ROI and rejects a scale that misses the independent mark", () => {
    expect(inFrame(sample(7))).toHaveLength(1);
    expect(calibration(100).scale).toBeCloseTo(.25);
    expect(calibration(100).error).toBeCloseTo(0);
    expect(calibration(90).error).toBeGreaterThan(5);
    const h = lab(8);
    for (const value of ["A", "B"]) h.send({ type: "select", value });
    for (const value of [90, 100]) {
      h.send({ type: "set", key: "spacing", value });
      h.send({ type: "measure" });
      h.send({ type: "verify" });
      expect(objectives(h.s).every(Boolean)).toBe(value === 100);
    }
  });

  it("locks detection until the shake and settling interval both end", () => {
    const h = lab(11);
    h.send({ type: "feed" });
    h.send({ type: "tick", ms: 960 });
    h.send({ type: "tick", ms: 499 });
    h.send({ type: "detect" });
    expect(h.s.capture).toBe(false);
    h.send({ type: "tick", ms: 1 });
    h.send({ type: "detect" });
    expect(h.s.parts).toEqual(batch(true));
    expect(objectives(h.s).every(Boolean)).toBe(true);
  });

  it("respects the tray footprint, refills once and aligns six releases", () => {
    const h = lab(12);
    h.send({type:"set", key:"rows", value:2});
    h.send({type:"set", key:"columns", value:4});
    h.send({type:"set", key:"offset", value:80});
    h.send({type:"set", key:"pitch", value:64});
    expect(validTray(h.s)).toBe(false);
    h.send({type:"run"});
    expect(h.s.queue).toHaveLength(0);
    h.send({type:"reset"});
    h.send({type:"set", key:"rows", value:2});
    h.send({type:"run"});
    h.finish();
    expect(h.s.placed).toEqual(slots(h.s));
    expect(h.s.placed).toHaveLength(6);
    expect(h.s.miss).toBe(0);
    expect(h.s.held).toBe(false);
    expect(objectives(h.s).every(Boolean)).toBe(true);
    h.send({type:"run"});
    expect(h.s.message).toBe("full");
  });

  it("freezes a held part on STOP and never resumes on a late tick or Run", () => {
    const h = lab(10);
    h.send({type:"capture"});
    h.send({type:"pick"});
    for (let i=0; i<50 && !h.s.held; i++) h.send({type:"tick",ms:100});
    expect(h.s.held).toBe(true);
    h.send({type:"stop"});
    const frozen = h.s;
    h.send({type:"tick",ms:9000});
    h.send({type:"run"});
    expect(h.s).toBe(frozen);
    expect(h.s.placed).toHaveLength(0);
    h.send({type:"reset"});
    expect(h.s.held).toBe(false);
    expect(h.s.queue).toHaveLength(0);
  });

  it("requires a matching recovery without counting missed picks", () => {
    const h = lab(13);
    for (const value of faults) {
      h.send({type:"fault",value});
      h.send({type:"recover",value:value === "miss" ? "empty" : "miss"});
      expect(h.s.fault).toBe(value);
      h.send({type:"recover",value});
      expect(h.s.placed).toHaveLength(0);
    }
    expect(h.s.miss).toBe(1);
    expect(objectives(h.s).every(Boolean)).toBe(true);
  });

  it("requires product setup and keeps the final review local", () => {
    const h = lab(14);
    h.send({type:"run"});
    expect(h.s.message).toBe("setup");
    h.send({type:"product",value:"D600"});
    h.send({type:"counter"});
    h.send({type:"preview"});
    h.send({type:"run"});
    h.finish();
    expect(objectives(h.s).every(Boolean)).toBe(true);
    const review = lab(15);
    for (const value of checks) review.send({type:"check",value});
    expect(objectives(review.s).every(Boolean)).toBe(true);
    expect(review.s.queue).toHaveLength(0);
  });
});
