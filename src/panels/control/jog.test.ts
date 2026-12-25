import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { JogLease } from "../../api/types";
import {
  HOLD_DELAY_MS,
  JogPress,
  isQuietJogError,
  isTypingTarget,
  jogKey,
  jogLabel,
  jointStep,
  sameTarget,
  type JogBackend,
  type JogTarget,
} from "./jog";
import { jogPointerHandlers, type JogPointer } from "./jogPointer";

const X_PLUS: JogTarget = { axis: "x", direction: 1 };
const Z_MINUS: JogTarget = { axis: "z", direction: -1 };

function fakeBackend(overrides: Partial<JogBackend> = {}) {
  const calls: string[] = [];
  const errors: [unknown, string][] = [];
  const changes: [JogTarget | null, boolean][] = [];
  const lease: JogLease = { id: 7, device: "robot0", heartbeatMs: 450, maxMs: 30000 };
  const backend: JogBackend = {
    step: async (t) => void calls.push(`step ${t.axis}${t.direction}`),
    start: async (t) => {
      calls.push(`start ${t.axis}${t.direction}`);
      return lease;
    },
    pulse: async (id) => void calls.push(`pulse ${id}`),
    stop: async (id) => void calls.push(`stop ${id}`),
    onError: (e, source) => void errors.push([e, source]),
    onChange: (t, holding) => void changes.push([t, holding]),
    ...overrides,
  };
  return { backend, calls, errors, changes };
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

it("labels Cartesian, rotation and joint jogs with their signed direction", () => {
  expect(jogLabel(X_PLUS)).toBe("X+");
  expect(jogLabel({ axis: "w", direction: -1 })).toBe("W−");
  expect(jogLabel({ axis: "x", joint: 6, direction: -1 })).toBe("J6−");
});

describe("JogPress", () => {
  it("a user-frame press never starts a firmware hold, even on a long press", async () => {
    const { backend, calls } = fakeBackend();
    const jog = new JogPress(backend);
    jog.press(X_PLUS, true);
    await vi.advanceTimersByTimeAsync(2500);
    expect(calls).toEqual([]);
    jog.release();
    expect(calls).toEqual(["step x1"]);
    jog.press(Z_MINUS, true);
    jog.cancel();
    jog.release();
    expect(calls).toEqual(["step x1"]);
  });

  it("turns a short press into one step", async () => {
    const { backend, calls, changes } = fakeBackend();
    const jog = new JogPress(backend);
    jog.press(X_PLUS);
    expect(jog.active).toEqual(X_PLUS);
    await vi.advanceTimersByTimeAsync(100);
    jog.release();
    await vi.advanceTimersByTimeAsync(1000);
    expect(calls).toEqual(["step x1"]);
    expect(jog.active).toBeNull();
    expect(changes).toEqual([
      [X_PLUS, false],
      [null, false],
    ]);
  });

  it("does not step when a short press is abandoned", async () => {
    const { backend, calls } = fakeBackend();
    const jog = new JogPress(backend);
    jog.press(X_PLUS);
    jog.cancel();
    await vi.advanceTimersByTimeAsync(1000);
    expect(calls).toEqual([]);
  });

  it("holds with a heartbeat and stops on release", async () => {
    const { backend, calls, changes } = fakeBackend();
    const jog = new JogPress(backend);
    jog.press(Z_MINUS);
    await vi.advanceTimersByTimeAsync(HOLD_DELAY_MS);
    expect(calls).toEqual(["start z-1"]);
    await vi.advanceTimersByTimeAsync(460);
    expect(calls).toEqual(["start z-1", "pulse 7", "pulse 7", "pulse 7"]);
    expect(changes.at(-1)).toEqual([Z_MINUS, true]);
    jog.release();
    await vi.advanceTimersByTimeAsync(1000);
    expect(calls.at(-1)).toBe("stop 7");
    expect(calls.filter((c) => c === "stop 7")).toHaveLength(1);
    expect(calls.filter((c) => c.startsWith("step"))).toHaveLength(0);
  });

  it("stops a hold that is abandoned (pointer left, blur, unmount)", async () => {
    const { backend, calls } = fakeBackend();
    const jog = new JogPress(backend);
    jog.press(X_PLUS);
    await vi.advanceTimersByTimeAsync(HOLD_DELAY_MS + 200);
    jog.cancel();
    jog.cancel();
    await vi.advanceTimersByTimeAsync(500);
    expect(calls.filter((c) => c === "stop 7")).toHaveLength(1);
    expect(calls.at(-1)).toBe("stop 7");
  });

  it("stops the lease as soon as it arrives when released while starting", async () => {
    let grant!: (lease: JogLease) => void;
    const { backend, calls } = fakeBackend({
      start: () => new Promise<JogLease>((resolve) => (grant = resolve)),
    });
    const jog = new JogPress(backend);
    jog.press(X_PLUS);
    await vi.advanceTimersByTimeAsync(HOLD_DELAY_MS);
    jog.release();
    expect(calls).toEqual([]);
    grant({ id: 9, device: "robot0", heartbeatMs: 450, maxMs: 30000 });
    await vi.advanceTimersByTimeAsync(500);
    expect(calls).toEqual(["stop 9"]);
  });

  it("reports a refused hold and goes back to idle", async () => {
    const refused = { code: "notHomed", message: "robot0 is not homed" };
    const { backend, calls, errors } = fakeBackend({ start: async () => Promise.reject(refused) });
    const jog = new JogPress(backend);
    jog.press(X_PLUS);
    await vi.advanceTimersByTimeAsync(HOLD_DELAY_MS + 50);
    expect(errors).toEqual([[refused, "start"]]);
    expect(jog.active).toBeNull();
    jog.release();
    await vi.advanceTimersByTimeAsync(500);
    expect(calls).toEqual([]);
  });

  it("ends quietly when the other side ended the hold", async () => {
    const ended = { code: "outOfWorkspace", message: "edge" };
    let pulses = 0;
    const { backend, calls, errors } = fakeBackend({
      pulse: async () => {
        pulses += 1;
        if (pulses >= 2) throw ended;
      },
    });
    const jog = new JogPress(backend);
    jog.press(X_PLUS);
    await vi.advanceTimersByTimeAsync(HOLD_DELAY_MS + 1000);
    expect(pulses).toBe(2);
    expect(errors).toEqual([[ended, "pulse"]]);
    expect(jog.active).toBeNull();
    jog.release();
    expect(calls.filter((c) => c.startsWith("stop"))).toHaveLength(0);
  });

  it("lets a new press replace the current one without stepping the old", async () => {
    const { backend, calls } = fakeBackend();
    const jog = new JogPress(backend);
    jog.press(X_PLUS);
    jog.press(Z_MINUS);
    jog.release();
    await vi.advanceTimersByTimeAsync(500);
    expect(calls).toEqual(["step z-1"]);
  });

  it("reports a failed step", async () => {
    const failed = { code: "outOfWorkspace", message: "too far" };
    const { backend, errors } = fakeBackend({ step: async () => Promise.reject(failed) });
    const jog = new JogPress(backend);
    jog.press(X_PLUS);
    jog.release();
    await vi.advanceTimersByTimeAsync(10);
    expect(errors).toEqual([[failed, "step"]]);
  });
});

describe("jog button pointers", () => {
  function button() {
    const { backend, calls } = fakeBackend();
    const press = new JogPress(backend);
    const jog = {
      down: (target: JogTarget) => press.press(target),
      up: () => press.release(),
      cancel: () => press.cancel(),
      pointerGone: () => press.cancel(),
    };
    const pointer = { current: null as JogPointer | null };
    const handlers = () => jogPointerHandlers(jog, X_PLUS, pointer);
    const event = {
      pointerId: 5, pointerType: "touch", isPrimary: true, button: 0, clientX: 20, clientY: 20,
      preventDefault: vi.fn(),
      currentTarget: {
        setPointerCapture: vi.fn(),
        getBoundingClientRect: () => ({ left: 0, top: 0, right: 40, bottom: 40 }),
      },
    };
    return { handlers, event, calls };
  }

  it("keeps pulsing through a touch context menu until the finger lifts", async () => {
    const { handlers, event, calls } = button();
    handlers().onPointerDown(event);
    expect(event.currentTarget.setPointerCapture).toHaveBeenCalledWith(5);
    await vi.advanceTimersByTimeAsync(500);
    const menu = { preventDefault: vi.fn() };
    handlers().onContextMenu(menu);
    expect(menu.preventDefault).toHaveBeenCalledOnce();
    handlers().onPointerMove({ ...event, clientY: 22 });
    handlers().onPointerUp({ ...event, pointerId: 6 });
    await vi.advanceTimersByTimeAsync(500);
    expect(calls.at(-1)).toBe("pulse 7");
    handlers().onPointerUp(event);
    handlers().onLostPointerCapture(event);
    await vi.advanceTimersByTimeAsync(500);
    expect(calls).toEqual(["start x1", "pulse 7", "pulse 7", "pulse 7", "pulse 7", "stop 7"]);
  });

  it.each(["onPointerCancel", "onLostPointerCapture", "onPointerLeave", "onPointerMove"] as const)(
    "stops on %s outside without restarting on re-entry",
    async (action) => {
      const { handlers, event, calls } = button();
      handlers().onPointerDown(event);
      await vi.advanceTimersByTimeAsync(HOLD_DELAY_MS);
      handlers()[action]({ ...event, clientX: 41 });
      handlers().onPointerMove(event);
      handlers().onPointerUp(event);
      await vi.advanceTimersByTimeAsync(500);
      expect(calls).toEqual(["start x1", "stop 7"]);
    },
  );

  it("steps once on tap, never on release outside or a second finger", () => {
    const { handlers, event, calls } = button();
    handlers().onPointerDown(event);
    handlers().onPointerUp({ ...event, clientX: -1 });
    handlers().onPointerDown(event);
    handlers().onPointerDown({ ...event, isPrimary: false, pointerId: 6 });
    handlers().onPointerUp(event);
    expect(calls).toEqual([]);
    handlers().onPointerDown(event);
    handlers().onPointerUp(event);
    expect(calls).toEqual(["step x1"]);
  });

  it("still cancels a mouse hold on a context menu", async () => {
    const { handlers, event, calls } = button();
    handlers().onPointerDown({ ...event, pointerType: "mouse" });
    await vi.advanceTimersByTimeAsync(HOLD_DELAY_MS);
    handlers().onContextMenu(event);
    expect(calls).toEqual(["start x1", "stop 7"]);
  });
});

describe("keyboard helpers", () => {
  it("maps arrows and page keys to axes the robot has", () => {
    const axes = ["x", "y", "z"] as const;
    expect(jogKey("ArrowLeft", axes)).toEqual({ axis: "x", direction: -1 });
    expect(jogKey("ArrowRight", axes)).toEqual({ axis: "x", direction: 1 });
    expect(jogKey("ArrowUp", axes)).toEqual({ axis: "y", direction: 1 });
    expect(jogKey("ArrowDown", axes)).toEqual({ axis: "y", direction: -1 });
    expect(jogKey("PageUp", axes)).toEqual({ axis: "z", direction: 1 });
    expect(jogKey("PageDown", axes)).toEqual({ axis: "z", direction: -1 });
    expect(jogKey("a", axes)).toBeNull();
    expect(jogKey("PageUp", ["x", "y"])).toBeNull();
  });

  it("recognises text fields", () => {
    expect(isTypingTarget({ tagName: "INPUT" })).toBe(true);
    expect(isTypingTarget({ tagName: "select" })).toBe(true);
    expect(isTypingTarget({ tagName: "DIV", isContentEditable: true })).toBe(true);
    expect(isTypingTarget({ tagName: "BUTTON" })).toBe(false);
    expect(isTypingTarget(null)).toBe(false);
  });

  it("keeps quiet about a hold that simply ended", () => {
    expect(isQuietJogError({ code: "cancelled", message: "" }, "pulse")).toBe(true);
    expect(isQuietJogError({ code: "notFound", message: "" }, "pulse")).toBe(true);
    expect(isQuietJogError({ code: "outOfWorkspace", message: "" }, "pulse")).toBe(false);
    expect(isQuietJogError({ code: "cancelled", message: "" }, "step")).toBe(false);
  });
});

describe("an arm's joints", () => {
  it("turn by a step from where they are, the others left alone", () => {
    expect(jointStep(1, 0, 5)).toEqual({ type: "moveJoints", joints: [5, null, null, null, null, null], feed: null });
    expect(jointStep(5, -60.25, -0.1, 10)).toEqual({ type: "moveJoints", joints: [null, null, null, null, -60.35, null], feed: 10 });
  });

  it("are moved by the typed action only: a line written here would follow the mode a program left", () => {
    const files = import.meta.glob("../**/*.{ts,tsx}", { eager: true, query: "?raw", import: "default" }) as Record<string, string>;
    const writers = Object.entries(files).filter(([path, text]) => !path.includes(".test.") && /["'`]G07/.test(text));
    expect(writers.map(([path]) => path)).toEqual([]);
  });

  it("are other buttons than the axis they ride on", () => {
    expect(sameTarget({ axis: "x", direction: 1 }, { axis: "x", direction: 1 })).toBe(true);
    expect(sameTarget({ axis: "x", direction: 1, joint: 2 }, { axis: "x", direction: 1 })).toBe(false);
    expect(sameTarget({ axis: "x", direction: 1, joint: 2 }, { axis: "x", direction: 1, joint: 2 })).toBe(true);
    expect(sameTarget(null, { axis: "x", direction: 1 })).toBe(false);
  });
});
