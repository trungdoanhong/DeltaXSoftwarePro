import { expect, it } from "vitest";
import { taskLayout } from "./taskLayout";

it("keeps the editor and control paired with their respective side panel", () => {
  expect(taskLayout("control", false)).toEqual({ expand: false, side: "workspace" });
  expect(taskLayout("program#pick", false)).toEqual({ expand: false, side: "variables" });
  expect(taskLayout("console", false).side).toBeUndefined();
});

it("gives vision and plugin tabs space and makes every panel reachable alone on narrow screens", () => {
  for (const id of ["vision", "plugins", "plugins#com.deltaxrobot.weld"]) expect(taskLayout(id, false).expand).toBe(true);
  for (const id of ["control", "variables", "workspace", "console", "program"]) expect(taskLayout(id, true)).toEqual({ expand: true });
});
