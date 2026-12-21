import { expect, it, vi } from "vitest";
import { installStopShortcut } from "./shortcut";

it("requests STOP once per Escape press without swallowing the overlay dismissal", () => {
  const win = new EventTarget() as Window;
  const stop = vi.fn();
  const close = vi.fn();
  const remove = installStopShortcut(win, stop);
  win.addEventListener("keydown", close);
  const press = (key: string, repeat = false) => {
    const event = Object.assign(new Event("keydown", { cancelable: true }), { key, repeat, isComposing: true });
    event.preventDefault();
    win.dispatchEvent(event);
  };
  press("Enter");
  press("Escape");
  press("Escape", true);
  expect(stop).toHaveBeenCalledTimes(1);
  expect(close).toHaveBeenCalledTimes(3);
  press("Escape");
  remove();
  press("Escape");
  expect(stop).toHaveBeenCalledTimes(2);
});
