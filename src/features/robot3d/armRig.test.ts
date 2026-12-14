// The arm's 3D pose: the model posed at a set of joint angles puts its flange where the
// robot's own kinematics (the Elbot's Denavit–Hartenberg table) puts the tool.
import { describe, expect, it } from "vitest";
import { drawnAngles, poseArm, readArmRig, toolFrame, type ArmRig } from "./armRig";
import { apply, multiply, rotation, translation, type Vec3 } from "./rig";

const files = import.meta.glob<string>("../../../shared/robot3d/models/elbot.glb", { query: "?inline", import: "default", eager: true });

function rigOf(): ArmRig {
  const data = files["../../../shared/robot3d/models/elbot.glb"];
  expect(data).toBeDefined();
  const bytes = Uint8Array.from(atob(data.slice(data.indexOf(",") + 1)), (c) => c.charCodeAt(0));
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const jsonLength = view.getUint32(12, true);
  const json = JSON.parse(new TextDecoder().decode(bytes.subarray(20, 20 + jsonLength)));
  const rig = readArmRig(json.scenes[json.scene ?? 0].extras);
  expect(rig).not.toBeNull();
  return rig!;
}

/** The Elbot's tool point (docs/reference/devices/robot-elbot.md §1). */
function firmwareTool(q: number[]): Vec3 {
  const a = [140, 460, 100, 0, 0, 0];
  const d = [315, 0, 0, 600, 0, -115];
  const alpha = [90, 0, 90, -90, -90, 0];
  const offset = [0, 90, 0, 0, 0, 0];
  const direction = [1, 1, 1, 1, 1, -1];
  const rad = Math.PI / 180;
  // Rows of the rotation; the base is the chain turned +90° about Z.
  let r = [
    [0, -1, 0],
    [1, 0, 0],
    [0, 0, 1],
  ];
  let p = [0, 0, 0];
  for (let i = 0; i < 6; i++) {
    const th = (direction[i] * q[i] + offset[i]) * rad;
    const al = alpha[i] * rad;
    const [ct, st, ca, sa] = [Math.cos(th), Math.sin(th), Math.cos(al), Math.sin(al)];
    const step = [a[i] * ct, a[i] * st, d[i]];
    p = p.map((v, k) => v + r[k][0] * step[0] + r[k][1] * step[1] + r[k][2] * step[2]);
    const link = [
      [ct, -st * ca, st * sa],
      [st, ct * ca, -ct * sa],
      [0, sa, ca],
    ];
    r = r.map((row) => [0, 1, 2].map((j) => row[0] * link[0][j] + row[1] * link[1][j] + row[2] * link[2][j]));
  }
  return p as Vec3;
}

const distance = (a: Vec3, b: Vec3) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

describe("the Elbot model", () => {
  const rig = rigOf();

  it("rests in its drawn pose", () => {
    const posed = poseArm(rig, drawnAngles(rig));
    for (const m of posed.nodes.values()) for (let i = 0; i < 16; i++) expect(m[i]).toBeCloseTo([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1][i], 9);
    expect(distance(posed.tool, rig.tool)).toBeLessThan(1e-9);
  });

  it("puts its flange where the firmware puts the tool, within 2 mm", () => {
    expect(distance(poseArm(rig, [0, 0, 0, 0, 0, 0]).tool, [0, 855, 875])).toBeLessThan(2);
    let seed = 3;
    const next = (lo: number, hi: number) => {
      seed = (seed * 16807) % 2147483647;
      return lo + ((hi - lo) * seed) / 2147483647;
    };
    for (let n = 0; n < 200; n++) {
      const q = [next(-170, 170), next(-85, 135), next(-80, 90), next(-160, 160), next(-125, 125), next(-360, 360)];
      expect(distance(poseArm(rig, q).tool, firmwareTool(q)), q.join(",")).toBeLessThan(2);
    }
  });

  it("turns a tool drawn down its −Z along the arm's tool axis", () => {
    // At home the tool points along +Y (W −90): a point 10 mm down the drawn tool's −Z lies 10 mm further along +Y.
    const frame = toolFrame([0, 855, 875], [-90, 0, 0]);
    const p = apply(frame, [0, 0, -10]);
    expect(distance(p, [0, 865, 875])).toBeLessThan(1e-9);
    // Pointing down (W 180): down.
    expect(distance(apply(toolFrame([0, 700, 400], [180, 0, 0]), [0, 0, -10]), [0, 700, 390])).toBeLessThan(1e-9);
  });
});

describe("the tool's frame", () => {
  it("is the flange turned R = Rz(V)·Ry(U)·Rx(W), then half a turn about X", () => {
    const rad = Math.PI / 180;
    for (const [w, u, v] of [
      [180, 0, 0],
      [180, 34, 0],
      [150, 20, -35],
      [-90, 45, 170],
    ] as Vec3[]) {
      const turn = multiply(rotation([0, 0, 1], v * rad), multiply(rotation([0, 1, 0], u * rad), rotation([1, 0, 0], w * rad)));
      const expected = multiply(translation([10, 20, 30]), multiply(turn, rotation([1, 0, 0], Math.PI)));
      toolFrame([10, 20, 30], [w, u, v]).forEach((x, i) => expect(x).toBeCloseTo(expected[i], 9));
    }
  });
});
