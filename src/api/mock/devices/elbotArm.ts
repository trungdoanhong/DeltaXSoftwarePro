// The Elbot's tool pose from its joint angles, for the mock UI (the real app works it out in
// the core: crates/deltax-protocol/src/arm.rs). Values from docs/reference/devices/robot-elbot.md.
// OWNER: ui-core.

const A = [140, 460, 100, 0, 0, 0];
const D = [315, 0, 0, 600, 0, -115];
const ALPHA = [90, 0, 90, -90, -90, 0];
const OFFSET = [0, 90, 0, 0, 0, 0];
const DIRECTION = [1, 1, 1, 1, 1, -1];
/** The tool's axes in the last link's frame. */
const TOOL = [
  [0, -1, 0],
  [-1, 0, 0],
  [0, 0, -1],
];
const RAD = Math.PI / 180;

export interface ArmPose {
  x: number;
  y: number;
  z: number;
  w: number;
  u: number;
  v: number;
}

type M3 = number[][];
const mul = (a: M3, b: M3): M3 => a.map((row) => [0, 1, 2].map((j) => row[0] * b[0][j] + row[1] * b[1][j] + row[2] * b[2][j]));
const round3 = (n: number) => {
  const r = Math.round(n * 1000) / 1000;
  return Object.is(r, -0) ? 0 : r;
};

/** Where the flange is and how it is turned (W U V about X, Y, Z), for joint angles in degrees. */
export function elbotPose(q: readonly number[]): ArmPose {
  // The chain stands turned +90° about Z.
  let r: M3 = [
    [0, -1, 0],
    [1, 0, 0],
    [0, 0, 1],
  ];
  let p = [0, 0, 0];
  for (let i = 0; i < 6; i++) {
    const th = (DIRECTION[i] * q[i] + OFFSET[i]) * RAD;
    const al = ALPHA[i] * RAD;
    const [ct, st, ca, sa] = [Math.cos(th), Math.sin(th), Math.cos(al), Math.sin(al)];
    const step = [A[i] * ct, A[i] * st, D[i]];
    p = p.map((v, k) => v + r[k][0] * step[0] + r[k][1] * step[1] + r[k][2] * step[2]);
    r = mul(r, [
      [ct, -st * ca, st * sa],
      [st, ct * ca, -ct * sa],
      [0, sa, ca],
    ]);
  }
  const t = mul(r, TOOL);
  // t = Rz(v)·Ry(u)·Rx(w)
  const u = Math.asin(Math.max(-1, Math.min(1, -t[2][0])));
  const w = Math.atan2(t[2][1], t[2][2]);
  const v = Math.atan2(t[1][0], t[0][0]);
  return {
    x: round3(p[0]),
    y: round3(p[1]),
    z: round3(p[2]),
    w: round3(w / RAD),
    u: round3(u / RAD),
    v: round3(v / RAD),
  };
}
