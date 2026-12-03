import { afterEach, describe, expect, it, vi } from "vitest";
import type { ApiError, VisionJob } from "../types";
import { BELT_PRACTICE_JOB, beltPartsAt, mockDetect, PRACTICE_JOB, SIM_BELT_CAMERA, SIM_CAMERA, visionMock as api } from "./vision";
import { fitCalibration } from "./vision/calib";
import { SCENE_ITEMS, toPixel, toRobot } from "./vision/scene";

async function rejection(promise: Promise<unknown>): Promise<ApiError> {
  try {
    await promise;
  } catch (e) {
    return e as ApiError;
  }
  throw new Error("expected the call to be rejected");
}

const blank = (name: string): VisionJob => ({
  id: "",
  name,
  camera: SIM_CAMERA,
  belt: null,
  imageSize: null,
  region: null,
  parts: [],
  output: { list: "Parts", order: "nearestRobot", maxParts: null },
});

describe("mock vision slice", () => {
  it("the practice camera maps pixels and robot positions both ways", () => {
    for (const item of SCENE_ITEMS) {
      const [u, v] = toPixel(item.x, item.y);
      const [x, y] = toRobot(u, v);
      expect(x).toBeCloseTo(item.x, 9);
      expect(y).toBeCloseTo(item.y, 9);
      expect(u).toBeGreaterThan(0);
      expect(v).toBeLessThan(600);
    }
  });

  it("practice makes a taught, calibrated job that finds the parts where they are", async () => {
    const job = await api.visionPractice();
    expect(job.name).toBe(PRACTICE_JOB);
    expect(job.parts.map((p) => p.name)).toEqual(["Red disc", "Blue bar", "Green disc", "White block"]);
    // Asking again keeps the one job.
    expect((await api.visionPractice()).id).toBe(job.id);
    const state = await api.visionState();
    expect(state.jobs.filter((j) => j.name === PRACTICE_JOB)).toHaveLength(1);
    expect(state.setups.find((s) => s.camera === SIM_CAMERA)?.calibration.fit?.maxMm).toBeLessThan(1e-6);

    const seen = await api.visionDetect(PRACTICE_JOB);
    expect(seen.parts).toHaveLength(11);
    expect(seen.unclear).toBe(1);
    const clear = SCENE_ITEMS.filter((i) => !i.touching);
    for (const part of seen.parts) {
      const truth = clear.find((i) => Math.hypot(i.x - part.x!, i.y - part.y!) < 0.01);
      expect(truth, `${part.name} at ${part.x}, ${part.y}`).toBeDefined();
      expect(part.name).toBe(truth!.name);
    }
    // Nearest to the robot's centre first.
    const reach = seen.parts.map((p) => Math.hypot(p.x!, p.y!));
    expect([...reach].sort((a, b) => a - b)).toEqual(reach);

    const frame = await api.visionFrame(job.id);
    expect(frame.calibrated).toBe(true);
    expect(frame.found.filter((f) => f.unclear === "tooBig")).toHaveLength(1);
  });

  it("order, limit and search area shape the list", async () => {
    const job = await api.visionPractice();
    const some = await api.visionSaveJob({ ...job, output: { list: "Top", order: "byX", maxParts: 3 } });
    let seen = mockDetect(some.id);
    expect(seen.list).toBe("Top");
    expect(seen.parts).toHaveLength(3);
    expect(seen.parts[0].x!).toBeLessThan(seen.parts[2].x!);
    // Only the right half of the picture.
    await api.visionSaveJob({ ...some, region: { x: 400, y: 0, width: 400, height: 600 }, output: { ...some.output, maxParts: null } });
    seen = mockDetect(some.id);
    expect(seen.parts.length).toBeGreaterThan(0);
    expect(seen.parts.every((p) => p.u >= 400)).toBe(true);
    expect(seen.unclear).toBe(0);
    await api.visionPractice();
  });

  it("teaches a part from a box around it and counts the ones like it", async () => {
    const job = await api.visionSaveJob(blank("t-teach"));
    const [u, v] = toPixel(-20, 12);
    const proposal = await api.visionTeach(job.id, { x: u - 80, y: v - 80, width: 160, height: 160 });
    expect(proposal.found).toBe(3);
    expect(proposal.quality).toBe("good");
    expect(proposal.part.finder.kind).toBe("color");
    expect(proposal.part.length / proposal.part.width).toBeCloseTo(32 / 12, 5);
    // A box around nothing gives a proposal nobody should accept.
    expect((await api.visionTeach(job.id, { x: 2, y: 2, width: 30, height: 30 })).quality).toBe("poor");
    expect((await rejection(api.visionTeach(job.id, { x: 2, y: 2, width: 3, height: 3 }))).code).toBe("invalidArgument");
    await api.visionDeleteJob(job.id);
  });

  it("refuses jobs it cannot use and detection without robot positions", async () => {
    expect((await rejection(api.visionSaveJob(blank("  ")))).code).toBe("invalidArgument");
    const bad = { ...blank("t-bad"), output: { list: "my list", order: "byX" as const, maxParts: null } };
    expect((await rejection(api.visionSaveJob(bad))).code).toBe("invalidArgument");
    await api.visionPractice();
    expect((await rejection(api.visionSaveJob(blank("practice")))).code).toBe("conflict");
    expect((await rejection(api.visionFrame("nowhere"))).code).toBe("notFound");

    const file = await api.visionSaveJob({ ...blank("t-file"), camera: "file:/tmp/table.png" });
    expect((await rejection(api.visionDetect(file.id))).message).toContain("not calibrated");
    expect((await api.visionState()).cameras.map((c) => c.kind)).toContain("file");
    await api.visionDeleteJob(file.id);
    expect((await rejection(api.visionDeleteJob(file.id))).code).toBe("notFound");
  });

  it("fits a calibration from clicked points and reports the error of each", () => {
    const at = (x: number, y: number, check = false) => ({ image: toPixel(x, y), robot: [x, y] as [number, number], check });
    const two = fitCalibration([at(-60, -40), at(60, 40)], false);
    expect(two?.kind).toBe("similarity");
    expect(two?.maxMm).toBeLessThan(1e-6);
    expect(two?.mmPerPx).toBeCloseTo(0.25, 6);
    expect(fitCalibration([at(0, 0)], false)).toBeNull();

    // One point typed 2 mm off shows up in the errors; the check point is not used.
    const wrong = { ...at(60, -40), robot: [62, -40] as [number, number] };
    const fit = fitCalibration([at(-60, -40), wrong, at(60, 40), at(-60, 40), at(0, 0, true)], false);
    expect(fit?.kind).toBe("homography");
    expect(fit?.residualsMm).toHaveLength(5);
    expect(fit!.maxMm).toBeGreaterThan(0.3);
    expect(fit!.checkMaxMm).toBeGreaterThan(0.2);
    expect(fit!.checkMaxMm).toBeLessThan(1.5);
  });

  describe("the practice belt", () => {
    afterEach(() => vi.useRealTimers());

    it("lists each part riding past once, with the moment of the picture", async () => {
      vi.useFakeTimers({ toFake: ["Date"] });
      const start = Date.now();
      const job = await api.visionPractice(true);
      expect(job.name).toBe(BELT_PRACTICE_JOB);
      expect(job.camera).toBe(SIM_BELT_CAMERA);
      expect(job.belt?.velocity).toEqual([30, 0]);
      expect(job.output).toEqual({ list: "BeltParts", order: "firstToLeave", maxParts: null });
      expect((await api.visionState()).cameras.map((c) => c.id)).toContain(SIM_BELT_CAMERA);

      // Some time after the belt started: a few parts in view, furthest along first.
      vi.setSystemTime(start + 9000);
      const first = mockDetect(job.id);
      expect(first.parts.length).toBeGreaterThanOrEqual(2);
      expect(first.belt).toEqual([30, 0]);
      expect(first.time).toBeCloseTo((start + 9000) / 1000, 6);
      const xs = first.parts.map((p) => p.x!);
      expect([...xs].sort((a, b) => b - a)).toEqual(xs);

      // Half a second later the same parts are known: only one that came in since is new.
      vi.setSystemTime(start + 9500);
      expect(mockDetect(job.id).parts).toEqual([]);
      vi.setSystemTime(start + 12000);
      const next = mockDetect(job.id);
      expect(next.parts.length).toBeLessThanOrEqual(1);
      for (const part of [...first.parts, ...next.parts]) {
        const at = start + (part === next.parts[0] ? 12000 : 9000);
        expect(beltPartsAt(at).some((i) => Math.hypot(i.x - part.x!, i.y - part.y!) < 0.01)).toBe(true);
      }
    });
  });
});
