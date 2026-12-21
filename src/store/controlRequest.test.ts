import { expect, it } from "vitest";
import { ui, useUi, type ControlRequest } from "./ui";

it("acknowledges only the current navigation and cancels it when leaving the device or project", () => {
  const first: ControlRequest = { device: "r1", project: "test", destination: "points" };
  const next: ControlRequest = { ...first, destination: "recovery" };
  ui.requestControl(first);
  ui.requestControl(next);
  ui.finishControlRequest(first);
  expect(useUi.getState().controlRequest).toBe(next);
  ui.finishControlRequest(next);
  expect(useUi.getState().controlRequest).toBeNull();
  ui.requestControl(first);
  ui.setActiveDevice("r2");
  expect(useUi.getState().controlRequest).toBeNull();
  ui.requestControl(next);
  ui.showStart();
  expect(useUi.getState().controlRequest).toBeNull();
});
