import { describe, expect, it } from "vitest";
import { flangeAt, forTool, frameAxes, fromFrame, inFrame, robotTurnStep, tipAt, toolStep, turnMatrix, turnOf, type ArmPose, type M3, type Vec3 } from "./armPose";
import type { Axis } from "./types";

const down = { x: 0, y: 740, z: 660, w: 180, u: 0, v: 0 };

describe("a step in an arm's tool frame", () => {
  it("goes along the tool's own axes", () => {
    // Turned over, the tool's Z points down and its Y against the robot's.
    expect(toolStep(down, "z", 10)).toMatchObject({ x: 0, y: 740, z: 650 });
    expect(toolStep(down, "y", 5)).toMatchObject({ x: 0, y: 735, z: 660 });
    expect(toolStep(down, "x", 5)).toMatchObject({ x: 5, y: 740, z: 660 });
  });

  it("turns about the tool's axes and keeps the tip where it is", () => {
    const turned = toolStep(down, "v", 10)!;
    expect(turned).toMatchObject({ x: 0, y: 740, z: 660, w: 180, u: 0, v: -10 });
    const tip: [number, number, number] = [40, 0, 100];
    const flange = flangeAt(turned, tip);
    expect(tipAt(flange, tip)).toMatchObject({ x: 0, y: 740, z: 660 });
  });

  it("needs the tool's turn", () => {
    expect(toolStep({ ...down, w: null }, "z", 1)).toBeNull();
  });
});

// What the core does, written by crates/deltax-protocol/tests/arm_pose_fixture.rs.
const fixture = Object.values(
  import.meta.glob<{
    turns: { turn: Vec3; matrix: M3; back: Vec3 }[];
    poses: {
      flange: number[];
      tool: Vec3;
      tip: number[];
      steps: { axis: Axis; step: number; to: number[] }[];
      turns: { axis: Axis; step: number; to: number[] }[];
    }[];
    frames: { origin: Vec3; xPoint: Vec3; planePoint: Vec3; axes: M3; moves: { inFrame: number[]; robot: number[] }[] }[];
  }>("../../fixtures/arm/poses.json", { eager: true, import: "default" }),
)[0];

const poseOf = ([x, y, z, w, u, v]: number[]): ArmPose => ({ x, y, z, w, u, v });
/** Two poses alike; a turn of 190° and one of −170° are the same turn (the core keeps W and V
 * near where they were, these helpers within ±180°). */
const near = (a: ArmPose, b: ArmPose, tolerance: number) =>
  (["x", "y", "z", "w", "u", "v"] as const).forEach((k) => {
    const d = (a[k] ?? 0) - (b[k] ?? 0);
    const off = k === "x" || k === "y" || k === "z" ? d : d - 360 * Math.round(d / 360);
    expect(Math.abs(off), `${k}: ${a[k]} against ${b[k]}`).toBeLessThanOrEqual(tolerance);
  });

describe("the arm arithmetic is the core's", () => {
  it("has the core's poses to check", () => {
    expect(fixture.turns.length).toBeGreaterThan(20);
    expect(fixture.poses.length).toBeGreaterThan(5);
  });

  it("turns as the core turns, and reads a turn back the same", () => {
    for (const { turn, matrix, back } of fixture.turns) {
      const m = turnMatrix(turn);
      m.forEach((row, i) => row.forEach((v, j) => expect(v).toBeCloseTo(matrix[i][j], 9)));
      turnOf(matrix).forEach((v, i) => expect(v).toBeCloseTo(back[i], 6));
    }
  });

  it("puts the tool's tip where the core does, and the flange back", () => {
    for (const { flange, tool, tip } of fixture.poses) {
      near(tipAt(poseOf(flange), tool), poseOf(tip), 0.001);
      near(flangeAt(poseOf(tip), tool), poseOf(flange), 0.002);
    }
  });

  it("ends a step in the tool's frame where the core does", () => {
    for (const { tip, steps } of fixture.poses) {
      for (const { axis, step, to } of steps) near(toolStep(poseOf(tip), axis, step)!, poseOf(to), 0.002);
    }
  });

  it("ends a turn in the robot's frame where the core does", () => {
    for (const { tip, turns } of fixture.poses) {
      for (const { axis, step, to } of turns) near(robotTurnStep(poseOf(tip), axis, step)!, poseOf(to), 0.002);
    }
  });

  it("moves a point for a new tool as the core reads it", () => {
    for (const { flange, tool, tip } of fixture.poses) {
      near(forTool(poseOf(flange), null, tool)!, poseOf(tip), 0.001);
    }
  });

  it("reads a work frame's axes and moves in it as the core does", () => {
    expect(fixture.frames.length).toBeGreaterThan(3);
    for (const { origin, xPoint, planePoint, axes, moves } of fixture.frames) {
      const frame = { name: "F", origin, xPoint, planePoint };
      const m = frameAxes(frame)!;
      m.forEach((row, i) => row.forEach((v, j) => expect(v).toBeCloseTo(axes[i][j], 9)));
      for (const move of moves) {
        near(fromFrame(poseOf(move.inFrame), frame)!, poseOf(move.robot), 0.002);
        near(inFrame(poseOf(move.robot), frame)!, poseOf(move.inFrame), 0.002);
      }
    }
  });
});

describe("a work frame", () => {
  it("needs three points apart and not on one line", () => {
    const frame = { name: "J", origin: [0, 600, 300] as Vec3, xPoint: [100, 600, 300] as Vec3, planePoint: [0, 700, 300] as Vec3 };
    expect(frameAxes(frame)).not.toBeNull();
    expect(frameAxes({ ...frame, xPoint: [5, 600, 300] })).toBeNull();
    expect(frameAxes({ ...frame, planePoint: [200, 600, 300] })).toBeNull();
  });
});
