import { describe, expect, it } from "vitest";
import type { VisionJob, VisionState } from "../../api/types";
import { follow, pictureKey } from "./useVision";

describe("saving a job from the panel", () => {
  it("follows the revisions its own saves made, and only those", () => {
    const own = new Map([
      ["j@1", 2],
      ["j@2", 5],
    ]);
    expect(follow(own, "j", 1)).toBe(5);
    expect(follow(own, "j", 3)).toBe(3);
    expect(follow(own, "k", 1)).toBe(1);
  });

  it("takes a new picture when something it depends on changed, and not else", () => {
    const job = { id: "j", camera: "usb:a", revision: 3 } as unknown as VisionJob;
    const state = (over: object) =>
      ({ setups: [{ camera: "usb:a", calibration: { revision: 1 } }, { camera: "usb:b", calibration: { revision: 1 } }], cameraSettings: [], ...over }) as unknown as VisionState;
    const key = pictureKey(job, state({}), 0);
    expect(pictureKey(job, state({ cameraSettings: [{ camera: "usb:b", gain: 2 }] }), 0)).toBe(key);
    expect(pictureKey(job, state({ cameraSettings: [{ camera: "usb:a", gain: 2 }] }), 0)).not.toBe(key);
    expect(pictureKey({ ...job, revision: 4 }, state({}), 0)).not.toBe(key);
    expect(pictureKey(job, state({}), 1)).not.toBe(key);
  });
});
