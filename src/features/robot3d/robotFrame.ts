// The frame a delta robot hangs in, drawn in 3D: the one sold with the robot when its size is
// known, else a plain square stand around it (`buildStand`). With it, the ground the cell
// stands on (a kit frame stands on a bench, a plain stand on the floor of the hall) and how
// near two frames may come. Display only. OWNER: ui-robot3d.
import * as THREE from "three";
import type { CellBelt } from "../cellmap/model";
import { buildStand, SIZES, type Footprint } from "./cellEquipment";

/** A frame of aluminium profile that comes with a robot, in the robot's own coordinates. */
export interface KitFrame extends Footprint {
  /** The side of the square profile. */
  bar: number;
  /** From its feet to the top of its upper bars. */
  height: number;
  /** The middle of the cross bar the robot hangs from; a shorter bar runs from it to +Y. */
  crossY: number;
}

/**
 * The frames whose sizes are known, by profile.
 *
 * Delta X 2: the Pick and Place frame of the assembly guide, in 20 x 20 mm profile. Four
 * 500 mm posts, nine 490 mm bars and one of 235 mm make it 530 x 490 x 540 mm outside. The
 * robot is bolted under the cross bar and the short bar at three holes 80 mm from its axis
 * (at 90, 210 and 330 degrees in its CAD), so the cross bar's middle is at Y -40 and the
 * short bar ends on the inside of the +Y bar, at Y -30 + 235.
 */
const KIT_FRAMES: Record<string, KitFrame> = {
  "delta-x-2": { bar: 20, xMin: -265, xMax: 265, yMin: -265, yMax: 225, height: 540, crossY: -40 },
};

export function kitFrameOf(profile: string): KitFrame | null {
  return KIT_FRAMES[profile] ?? null;
}

/** What a robot's frame covers; `room` is how far the robot reaches out from its axis. */
export function footprintOf(profile: string, room: number): Footprint {
  const kit = kitFrameOf(profile);
  if (kit) return kit;
  const half = room + SIZES.standRoom + SIZES.beam;
  return { xMin: -half, xMax: half, yMin: -half, yMax: half };
}

/** Whether the cell stands on a bench: every robot of it hangs in its kit frame. */
export const onBench = (profiles: readonly string[]): boolean => profiles.length > 0 && profiles.every((p) => kitFrameOf(p));

/** From the top of a bench conveyor's belt to its underside, mm. */
export const BENCH_DEPTH = 45;

/**
 * The height of what the cell stands on. All heights are in the viewed robot's millimetres:
 * `top` is that robot's base, `floor` the table or the belts. When every robot of the cell
 * has a kit frame it is the bench the frame stands on; the frame is drawn taller when the
 * parts lie too low for it. Otherwise it is the floor of the hall.
 */
export function groundOf(profiles: readonly string[], top: number, floor: number, belts: boolean): number {
  const kit = onBench(profiles) ? kitFrameOf(profiles[0]) : null;
  if (!kit) return floor - SIZES.ground;
  // A belt runs over the frame's lower bars, not through them.
  return Math.min(top + kit.bar - kit.height, belts ? floor - BENCH_DEPTH - kit.bar : floor);
}

const around = (points: readonly (readonly [number, number])[]): Footprint => ({
  xMin: Math.min(...points.map((p) => p[0])),
  xMax: Math.max(...points.map((p) => p[0])),
  yMin: Math.min(...points.map((p) => p[1])),
  yMax: Math.max(...points.map((p) => p[1])),
});

/** What the belts and the rails beside them cover, square to the viewed robot. */
export const beltGround = (belts: readonly CellBelt[]): Footprint[] =>
  belts.filter((b) => b.band.length > 0).map((b) => {
    const [f, rail] = [around(b.band), 21];
    return { xMin: f.xMin - rail, xMax: f.xMax + rail, yMin: f.yMin - rail, yMax: f.yMax + rail };
  });

/** What the kit frames of the cell cover, square to the viewed robot; plain stands are left out. */
export function frameGround(robots: readonly { profile: string; place: { x: number; y: number; turn: number } }[]): Footprint[] {
  return robots.flatMap(({ profile, place }) => {
    const foot = kitFrameOf(profile);
    if (!foot) return [];
    const [c, s] = [Math.cos(THREE.MathUtils.degToRad(place.turn)), Math.sin(THREE.MathUtils.degToRad(place.turn))];
    return around(cornersOf(foot).map(([x, y]): [number, number] => [place.x + c * x - s * y, place.y + s * x + c * y]));
  });
}

const cornersOf = (f: Footprint): [number, number][] => [
  [f.xMin, f.yMin],
  [f.xMax, f.yMin],
  [f.xMax, f.yMax],
  [f.xMin, f.yMax],
];

export const PROFILE_BLACK = 0x24272b;
const BRACKET = 0xb9bdc2;
/** A corner bracket's two legs and its width. */
const BRACKET_LEG = 20;
const BRACKET_WIDTH = 17;

/** The cross section of a square T-slot profile: a groove along the middle of each side. */
export function profileShape(bar: number): THREE.Shape {
  const h = bar / 2;
  const slot = bar * 0.15;
  const depth = bar * 0.28;
  const shape = new THREE.Shape();
  const side = [
    [-h, -h],
    [-slot, -h],
    [-slot, -h + depth],
    [slot, -h + depth],
    [slot, -h],
  ];
  for (let turn = 0; turn < 4; turn++) {
    const [c, s] = [[1, 0], [0, 1], [-1, 0], [0, -1]][turn];
    side.forEach(([x, y], i) => {
      const at: [number, number] = [c * x - s * y, s * x + c * y];
      if (turn === 0 && i === 0) shape.moveTo(...at);
      else shape.lineTo(...at);
    });
  }
  shape.closePath();
  return shape;
}

/** A robot's frame in its own coordinates, from `ground` up to its base at `top`. */
export function buildRobotFrame(profile: string, room: number, top: number, ground: number, colour?: THREE.Color): THREE.Group {
  const kit = kitFrameOf(profile);
  if (!kit) return buildStand(room, top, ground, colour);
  const group = new THREE.Group();
  group.name = "stand";
  group.userData = { cell: "stand", kit: profile };
  const { bar, xMin, xMax, yMin, yMax } = kit;
  const h = bar / 2;
  const black = new THREE.MeshStandardMaterial({ color: colour ?? PROFILE_BLACK, metalness: 0.35, roughness: 0.5 });
  const grey = new THREE.MeshStandardMaterial({ color: colour ?? BRACKET, metalness: 0.5, roughness: 0.45 });
  const section = profileShape(bar);

  /** A bar centred at (x, y, z) along one axis. */
  const rod = (axis: "x" | "y" | "z", length: number, x: number, y: number, z: number) => {
    const geometry = new THREE.ExtrudeGeometry(section, { depth: length, bevelEnabled: false });
    geometry.translate(0, 0, -length / 2);
    if (axis === "x") geometry.rotateY(Math.PI / 2);
    if (axis === "y") geometry.rotateX(Math.PI / 2);
    const mesh = new THREE.Mesh(geometry, black);
    mesh.position.set(x, y, z);
    mesh.userData = { bar: axis, length };
    group.add(mesh);
  };
  const triangle = new THREE.Shape();
  triangle.moveTo(0, 0);
  triangle.lineTo(BRACKET_LEG, 0);
  triangle.lineTo(0, BRACKET_LEG);
  triangle.closePath();
  const prism = new THREE.ExtrudeGeometry(triangle, { depth: BRACKET_WIDTH, bevelEnabled: false });
  prism.translate(0, 0, -BRACKET_WIDTH / 2);
  /** A corner bracket in the corner at `at`, its legs along `a` and `b`. */
  const bracket = (at: THREE.Vector3Tuple, a: THREE.Vector3Tuple, b: THREE.Vector3Tuple) => {
    const [u, v] = [new THREE.Vector3(...a), new THREE.Vector3(...b)];
    const mesh = new THREE.Mesh(prism, grey);
    mesh.quaternion.setFromRotationMatrix(new THREE.Matrix4().makeBasis(u, v, u.clone().cross(v)));
    mesh.position.set(...at);
    mesh.userData = { bracket: true };
    group.add(mesh);
  };

  const middleX = (xMin + xMax) / 2;
  const middleY = (yMin + yMax) / 2;
  const across = xMax - xMin - 2 * bar;
  const upper = top + h;
  const lower = ground + h;
  for (const [z, inward] of [[upper, -1], [lower, 1]]) {
    // The bars along Y run the whole depth; those along X lie between them.
    for (const x of [xMin + h, xMax - h]) rod("y", yMax - yMin, x, middleY, z);
    for (const y of [yMin + h, yMax - h]) rod("x", across, middleX, y, z);
    for (const sx of [-1, 1]) {
      for (const sy of [-1, 1]) {
        const x = sx < 0 ? xMin + bar : xMax - bar;
        const y = sy < 0 ? yMin + bar : yMax - bar;
        bracket([x, y, z], [-sx, 0, 0], [0, -sy, 0]);
        bracket([x, y + sy * h, z + inward * h], [-sx, 0, 0], [0, 0, inward]);
        bracket([x + sx * h, y, z + inward * h], [0, -sy, 0], [0, 0, inward]);
      }
    }
  }
  for (const x of [xMin + h, xMax - h]) {
    for (const y of [yMin + h, yMax - h]) rod("z", upper - lower - bar, x, y, (upper + lower) / 2);
  }
  // What the robot hangs from: the cross bar, and the short bar from it to the +Y side.
  const from = kit.crossY + h;
  const to = yMax - bar;
  rod("x", across, middleX, kit.crossY, upper);
  rod("y", to - from, 0, (from + to) / 2, upper);
  bracket([xMin + bar, from, upper], [1, 0, 0], [0, 1, 0]);
  bracket([xMax - bar, from, upper], [-1, 0, 0], [0, 1, 0]);
  bracket([-h, from, upper], [-1, 0, 0], [0, 1, 0]);
  bracket([-h, to, upper], [-1, 0, 0], [0, -1, 0]);
  return group;
}

/** A robot placed in the cell: its axis, how far it is turned (radians), its frame. */
export interface Placed {
  x: number;
  y: number;
  turn: number;
  foot: Footprint;
}

/**
 * How far apart two robots stand, and how far apart, on the line between them, their frames
 * need them. Two turned rectangles are clear of one another once they are along one of
 * their four sides' directions, so the smallest distance that does it is what they need.
 */
export function framesApart(a: Placed, b: Placed): { gap: number; need: number } {
  const [dx, dy] = [b.x - a.x, b.y - a.y];
  const gap = Math.hypot(dx, dy);
  const [ux, uy] = gap > 1e-6 ? [dx / gap, dy / gap] : [1, 0];
  /** What a frame covers along (nx, ny), from its robot's axis. */
  const span = (p: Placed, nx: number, ny: number): [number, number] => {
    const [c, s] = [Math.cos(p.turn), Math.sin(p.turn)];
    const along = cornersOf(p.foot).map(([x, y]) => (c * x - s * y) * nx + (s * x + c * y) * ny);
    return [Math.min(...along), Math.max(...along)];
  };
  let need = Infinity;
  for (const angle of [a.turn, a.turn + Math.PI / 2, b.turn, b.turn + Math.PI / 2]) {
    let [nx, ny] = [Math.cos(angle), Math.sin(angle)];
    if (ux * nx + uy * ny < 0) [nx, ny] = [-nx, -ny];
    const towards = ux * nx + uy * ny;
    if (towards < 1e-6) continue;
    need = Math.min(need, Math.max(0, span(a, nx, ny)[1] - span(b, nx, ny)[0]) / towards);
  }
  return { gap, need };
}
