// Stage 39(b): the same pose in XR, the sheet, the arm and the recording.
import { describe, expect, it } from "vitest";
import page from "../../../web/phone/index.html?raw";
import { frameAxes, fromFrame, turnMatrix } from "../../api/armPose";
import type { WorkFrame } from "../../api/types";
import { phoneTarget, phoneToolTurn, recordingTarget, type M3, type V3 } from "./motion";

const panel: WorkFrame = { name: "Sheet", origin: [90, 600, 300], xPoint: [90, 792, 300], planePoint: [90, 600, 492] };
const axes = frameAxes(panel)!;
const identity = turnMatrix([0, 0, 0]);
type Pose = { position: V3; rotation: M3 };
const near = (a: number[], b: number[]) => a.forEach((v, i) => expect(v).toBeCloseTo(b[i], 6));

describe("a sheet taught by three corners", () => {
  it("registers the phone page's XR positions and camera axes at a sighting, then corrects drift", () => {
    // The public page is a single, self-contained HTML file.
    const source = page.slice(page.indexOf("function registration("), page.indexOf("async function resumeScan"));
    const register = new Function(source + "\nreturn registration;")() as (raw: Pose, sheet: Pose) => (now: Pose) => Pose;
    const raw: Pose = { position: [50, 10, 20], rotation: turnMatrix([0, 0, 90]) };
    const sheet: Pose = { position: [100, 110, 350], rotation: turnMatrix([180, 0, 0]) };
    const map = register(raw, sheet);
    near(map(raw).position, sheet.position);
    const moved: Pose = { position: [50, -90, 30], rotation: identity };
    const at = map(moved);
    near(at.position, [200, 110, 340]);
    near(at.rotation[0], [0, -1, 0]);
    near(at.rotation[1], [-1, 0, 0]);
    const corrected = register({ ...moved, position: [55, -90, 30] }, at);
    near(corrected({ ...moved, position: [55, -90, 30] }).position, at.position);
  });

  it("turns displacement and rotation about the taught axes and applies the box in robot space", () => {
    const base = { x: 100, y: 640, z: 350 };
    const { target, held } = phoneTarget(base, [10, 20, 300], [110, 820, 260], 0.5, axes);
    expect(target).toEqual({ x: 80, y: 690, z: 500 });
    expect(held).toBe(true);
    // A positive turn around sheet Z rotates around robot X.
    near(phoneToolTurn([0, 0, 0], identity, turnMatrix([0, 0, -30]), axes).turn, [30, 0, 0]);
    near(phoneToolTurn([0, 0, 0], identity, turnMatrix([0, 0, -80]), axes).turn, [60, 0, 0]);
  });

  it("records a fixed orientation and transforms it back once on replay", () => {
    const at = { x: 100, y: 640, z: 350 };
    const sample = recordingTarget(at, panel, [165, 10, -30])!;
    expect([sample.x, sample.y, sample.z]).toEqual([40, 50, 10]);
    const [w, u, v] = sample.turn!;
    const replay = fromFrame({ x: sample.x, y: sample.y, z: sample.z, w, u, v }, panel)!;
    expect(replay).toMatchObject(at);
    // Each conversion rounds the three angles to the nearest 0.001°.
    expect(Math.abs(replay.w - 165)).toBeLessThanOrEqual(0.0011);
    expect(replay.u).toBe(10);
    expect(replay.v).toBe(-30);
    expect(recordingTarget(at, panel, null)).toBeNull();
    expect(recordingTarget(at, { ...panel, xPoint: panel.origin }, [0, 0, 0])).toBeNull();
  });
});
