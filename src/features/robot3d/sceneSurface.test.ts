import { afterEach, expect, it, vi } from "vitest";
import { sceneFrames } from "./sceneSurface";

afterEach(() => vi.unstubAllGlobals());

it("coalesces changes and drops pending and late frames when replacing a model", () => {
  const queue: FrameRequestCallback[] = [];
  vi.stubGlobal("requestAnimationFrame", (fn: FrameRequestCallback) => queue.push(fn) - 1);
  const cancel = vi.fn();
  vi.stubGlobal("cancelAnimationFrame", cancel);
  const tick = vi.fn(() => old.wake());
  const old = sceneFrames(tick);
  old.wake();
  old.wake();
  expect(queue).toHaveLength(1);
  queue[0](10);
  expect(queue).toHaveLength(2);
  old.dispose();
  old.dispose();
  expect(cancel).toHaveBeenCalledExactlyOnceWith(1);

  const next = sceneFrames(tick);
  next.wake();
  old.wake();
  queue[1](20);
  expect(tick).toHaveBeenCalledTimes(1);
  queue[2](30);
  expect(tick).toHaveBeenLastCalledWith(30);
  expect(queue).toHaveLength(3);
  next.dispose();
});
