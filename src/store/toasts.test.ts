import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ui, useUi } from "./ui";

describe("notes", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    useUi.setState({ toasts: [] });
  });
  afterEach(() => {
    for (const toast of useUi.getState().toasts) ui.dismissToast(toast.id);
    vi.useRealTimers();
  });

  it("counts the same note on the one that shows", () => {
    const first = ui.toast("error", "That position is outside the reachable area.");
    const again = ui.toast("error", "That position is outside the reachable area.");
    expect(again).toBe(first);
    expect(useUi.getState().toasts).toEqual([
      expect.objectContaining({ id: first, count: 2, text: "That position is outside the reachable area." }),
    ]);
    ui.toast("error", "Another one");
    expect(useUi.getState().toasts).toHaveLength(2);
  });

  it("closes an error by itself, but not while it is held", () => {
    const id = ui.toast("error", "No reply");
    vi.advanceTimersByTime(9000);
    ui.holdToast(id, true);
    vi.advanceTimersByTime(60_000);
    expect(useUi.getState().toasts).toHaveLength(1);
    ui.holdToast(id, false);
    vi.advanceTimersByTime(10_000);
    expect(useUi.getState().toasts).toHaveLength(0);
  });

  it("closes a success note sooner than an error", () => {
    ui.toast("success", "Saved");
    ui.toast("error", "No reply");
    vi.advanceTimersByTime(5000);
    expect(useUi.getState().toasts.map((x) => x.text)).toEqual(["No reply"]);
  });
});
