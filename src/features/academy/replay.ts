// Build a seekable, isolated replay. No wall-clock interpolation across grip events.
import { byId } from "./curriculum";
import { sample, update, wait, travel, contact, sequence, slots, type Lab, type Pose, type Action } from "./lab";

export const frameMs = 40;
export function replay(id: number) {
  const frames: { lab: Lab; caption: string }[] = [];
  const { skill } = byId(id);
  let lab = sample(id);
  const hold = (caption: string, ms = 1400) => {
    for (let i = 0; i < ms; i += frameMs) frames.push({ lab, caption });
  };
  const move = (tip: Pose, caption: string) => {
    const origin = lab.tip;
    for (let n = 1; n <= 25; n++) {
      const k = (1 - Math.cos(Math.PI * n / 25)) / 2;
      const at = (axis: keyof Pose) => origin[axis] + (tip[axis] - origin[axis]) * k;
      lab = { ...lab, tip: { x: at("x"), y: at("y"), z: at("z"), w: at("w") } };
      hold(caption, frameMs);
    }
  };
  const act = (action: Action) => {
    lab = update(lab, action);
    while (lab.queue.length) {
      hold("ac." + lab.queue[0].phase, frameMs);
      lab = update(lab, { type: "tick", ms: frameMs });
    }
  };
  const home = { x: 0, y: 0, z: -608, w: 0 };
  const pick = { x: 0, y: -10, z: contact, w: 0 };
  const safe = { ...pick, z: travel };
  if (skill === "tour" || skill === "review") {
    for (const view of ["cell", "table", "tray"] as const) {
      lab = { ...lab, view };
      hold("guide." + id + "." + (view === "cell" ? 1 : view === "table" ? 2 : 3), 2200);
    }
  } else if (skill === "wrist" || skill === "position") {
    lab = { ...lab, view: "tool", tip: home, homed: true };
    hold("common.home");
    if (skill === "wrist") {
      move({ ...home, w: 10 }, "guide.2.2");
      move(home, "guide.2.3");
    } else {
      move({ ...home, x: 10 }, "guide.3.1");
      move({ ...home, x: 20 }, "guide.3.1");
      move({ ...home, x: 20, y: -10 }, "guide.3.2");
      move({ ...safe, x: 20, w: 30 }, "guide.3.3");
    }
  } else if (skill === "vacuum") {
    lab = { ...lab, view: "tool", tip: safe };
    hold("guide.4.1");
    lab = { ...lab, marks: ["vacuum"] };
    hold("guide.4.2", 2000);
    lab = { ...lab, marks: [] };
    hold("guide.4.3");
  } else if (skill === "points" || skill === "fixed") {
    lab = { ...lab, tip: wait, parts: [pick] };
    move(safe, "ac.approach");
    move(pick, "ac.lower");
    if (skill === "fixed") lab = { ...lab, held: true, parts: [] };
    hold(skill === "fixed" ? "ac.take" : "guide.5.2");
    move(safe, "ac.lift");
    const place = slots(lab)[0];
    move({ ...place, z: travel }, "ac.transfer");
    move(place, "ac.descend");
    if (lab.held) lab = { ...lab, held: false, placed: [place] };
    hold(skill === "fixed" ? "ac.release" : "guide.5.3");
    move({ ...place, z: travel }, "ac.clear");
  } else if (skill === "scale" || skill === "region" || skill === "model") {
    hold("guide." + id + ".1");
    lab = { ...lab, roi: 85, spacing: 100, marks: ["A", "B", "sample"] };
    hold("guide." + id + ".2", 2400);
    lab = { ...lab, capture: true, marks: [...lab.marks, "verify", "detect", "reject"] };
    hold("guide." + id + ".3", 1800);
  } else if (skill === "recovery") {
    for (const value of ["miss", "empty", "full"] as const) {
      act({ type: "fault", value });
      hold("ac." + value);
      act({ type: "recover", value });
      hold("ac.recover." + value);
    }
  } else {
    lab = { ...lab, tip: wait, view: "table", rows: skill === "matrix" ? 2 : 1,
      product: "D600", counter: true, blocks: [...sequence], marks: ["preview"] };
    act({ type: "feed" });
    act({ type: "capture" });
    hold("ac.inspect");
    if (skill === "batch") { act({ type: "pick" }); act({ type: "capture" }); }
    if (skill !== "feed") act({ type: "run" });
    if (lab.placed.length) lab = { ...lab, view: "tray" };
  }
  hold("guide." + id + ".why", 2400);
  return frames;
}
