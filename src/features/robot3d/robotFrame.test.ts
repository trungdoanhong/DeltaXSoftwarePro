// A robot's frame in 3D: a Delta X 2 hangs in the kit's own frame, bolted where its CAD has
// the holes; other robots in a plain stand; two frames say when they would be one in the other.
import * as THREE from "three";
import { describe, expect, it } from "vitest";
import { postWay, SIZES } from "./cellEquipment";
import { BENCH_DEPTH, beltGround, buildRobotFrame, footprintOf, frameGround, framesApart, groundOf, kitFrameOf } from "./robotFrame";

const TOP = 58;
const kit = kitFrameOf("delta-x-2")!;
const foot = TOP + kit.bar - kit.height;

function boxOf(object: THREE.Object3D): THREE.Box3 {
  object.updateMatrixWorld(true);
  return new THREE.Box3().setFromObject(object);
}

describe("the Delta X 2's frame", () => {
  const frame = buildRobotFrame("delta-x-2", 208, TOP, foot);

  it("is 530 x 490 x 540 mm, its upper bars on the robot's lid", () => {
    const size = boxOf(frame).getSize(new THREE.Vector3());
    expect(size.x).toBeCloseTo(530, 3);
    expect(size.y).toBeCloseTo(490, 3);
    expect(size.z).toBeCloseTo(540, 3);
    expect(boxOf(frame).max.z).toBeCloseTo(TOP + 20, 3);
  });

  it("is made of the bars and brackets of the kit's part list", () => {
    const lengths = frame.children.filter((c) => c.userData.bar).map((c) => Math.round(c.userData.length as number));
    const count = (mm: number) => lengths.filter((l) => l === mm).length;
    expect([count(500), count(490), count(235)]).toEqual([4, 9, 1]);
    expect(lengths).toHaveLength(14);
    expect(frame.children.filter((c) => c.userData.bracket)).toHaveLength(28);
  });

  it("has a bar over each of the robot's three mounting holes", () => {
    const upper = frame.children.filter((c) => c.userData.bar && c.userData.bar !== "z").map(boxOf);
    for (const degrees of [90, 210, 330]) {
      const [x, y] = [80 * Math.cos((degrees * Math.PI) / 180), 80 * Math.sin((degrees * Math.PI) / 180)];
      const over = upper.filter((b) => b.min.z > 0 && b.min.x <= x && x <= b.max.x && b.min.y <= y && y <= b.max.y);
      expect(over, `${degrees}`).toHaveLength(1);
      expect(over[0].min.z).toBeCloseTo(TOP, 3);
    }
  });

  it("leaves the arms room, and its bars and brackets do not run into one another", () => {
    // The widest an elbow gets: the shoulder and the whole upper arm, level.
    const reach = 83.7 + 120;
    expect(Math.min(-kit.xMin, kit.xMax, -kit.yMin, kit.yMax) - kit.bar).toBeGreaterThan(reach);
    const boxes = frame.children.map(boxOf);
    for (let i = 0; i < boxes.length; i++) {
      for (let j = i + 1; j < boxes.length; j++) {
        // Brackets of one corner share it: their boxes may meet, their triangles do not.
        if (frame.children[i].userData.bracket && frame.children[j].userData.bracket) continue;
        const both = boxes[i].clone().intersect(boxes[j]);
        const size = both.isEmpty() ? new THREE.Vector3() : both.getSize(new THREE.Vector3());
        expect(Math.min(size.x, size.y, size.z)).toBeLessThan(0.01);
      }
    }
  });

  it("is drawn taller when the ground lies lower", () => {
    const tall = boxOf(buildRobotFrame("delta-x-2", 208, TOP, foot - 100));
    expect([tall.min.z, tall.max.z].map(Math.round)).toEqual([foot - 100, TOP + 20]);
  });
});

describe("what the cell stands on", () => {
  it("is the bench a kit frame stands on, lower when the table or a belt needs it", () => {
    expect(groundOf(["delta-x-2"], TOP, -300, false)).toBe(foot);
    expect(groundOf(["delta-x-2"], TOP, -500, false)).toBe(-500);
    // A belt's body lies over the lower bars.
    expect(groundOf(["delta-x-2", "delta-x-2"], TOP, -400, true)).toBe(-400 - BENCH_DEPTH - 20);
  });

  it("is the hall's floor as soon as one robot hangs in a plain stand", () => {
    expect(groundOf(["delta-x-s-d800"], 193, -780, true)).toBe(-780 - SIZES.ground);
    expect(groundOf(["delta-x-2", "delta-x-s-d800"], TOP, -300, true)).toBe(-300 - SIZES.ground);
  });
});

describe("two frames", () => {
  const at = (x: number, y: number, degrees: number, profile: string, room = 300) => ({ x, y, turn: (degrees * Math.PI) / 180, foot: footprintOf(profile, room) });
  const room = 300 + SIZES.standRoom + SIZES.beam;

  it("need their two halves between plain stands, more on the diagonal", () => {
    const plain = "delta-x-s-d800";
    expect(framesApart(at(0, 0, 0, plain), at(250, 0, 0, plain))).toEqual({ gap: 250, need: 2 * room });
    const diagonal = framesApart(at(0, 0, 0, plain), at(500, 500, 0, plain));
    expect(diagonal.need).toBeCloseTo(2 * room * Math.SQRT2, 3);
    expect(diagonal.gap).toBeLessThan(diagonal.need);
  });

  it("of the Delta X 2 touch at 530 mm along X and 490 mm along Y", () => {
    expect(framesApart(at(0, 0, 0, "delta-x-2"), at(600, 0, 0, "delta-x-2")).need).toBeCloseTo(530, 6);
    expect(framesApart(at(0, 0, 0, "delta-x-2"), at(0, 600, 0, "delta-x-2")).need).toBeCloseTo(490, 6);
    // Turned half round, the two long sides (265 mm from the axis) or the two short ones meet.
    expect(framesApart(at(0, 0, 0, "delta-x-2"), at(0, -600, 180, "delta-x-2")).need).toBeCloseTo(530, 6);
    expect(framesApart(at(0, 0, 0, "delta-x-2"), at(0, 600, 180, "delta-x-2")).need).toBeCloseTo(450, 6);
  });

  it("standing on the same spot still need room", () => {
    const same = framesApart(at(0, 0, 0, "delta-x-2"), at(0, 0, 0, "delta-x-2"));
    expect(same.gap).toBe(0);
    expect(same.need).toBeGreaterThan(400);
  });
});

describe("a camera's post in a cell of kit frames", () => {
  const ways = [
    { side: [0, 1] as [number, number], reach: 220 },
    { side: [0, -1] as [number, number], reach: 220 },
    { side: [1, 0] as [number, number], reach: 260 },
    { side: [-1, 0] as [number, number], reach: 260 },
  ];
  const here = { profile: "delta-x-2", place: { x: 0, y: 0, turn: 0 } };
  const belt = { job: "a", list: "a", camera: true, widthSet: false, origin: [0, 0] as [number, number], direction: [0, 1] as [number, number], speed: 30, band: [[-80, -900], [80, -900], [80, 900], [-80, 900]] as [number, number][] };

  it("keeps its usual place when nothing is there", () => {
    expect(postWay([0, 0], ways, [])).toMatchObject({ side: [0, 1], reach: 220 });
    // A plain stand is the app's own guess: only a kit frame is known to be there.
    expect(frameGround([here, { profile: "delta-x-s-d800", place: { x: 900, y: 0, turn: 0 } }])).toHaveLength(1);
  });

  it("stands outside the frame and beside the belt", () => {
    const taken = [...frameGround([here]), ...beltGround([belt])];
    expect(taken).toHaveLength(2);
    expect(postWay([0, 0], ways, taken)).toMatchObject({ side: [1, 0], reach: 290 });
    // Without the belt the frame's near side, +Y, is the closest.
    expect(postWay([0, 0], ways, taken.slice(0, 1))).toMatchObject({ side: [0, 1], reach: 250 });
  });

  it("goes round a frame that is turned", () => {
    const [turned] = frameGround([{ ...here, place: { x: 100, y: 0, turn: 90 } }]);
    expect([turned.xMin, turned.xMax, turned.yMin, turned.yMax].map(Math.round)).toEqual([-125, 365, -265, 265]);
  });
});
