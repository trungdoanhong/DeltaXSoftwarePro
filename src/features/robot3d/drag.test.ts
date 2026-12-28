import * as THREE from "three";
import { describe, expect, it, vi } from "vitest";
import { DRAG_START_PX, DragController, lineValue, mayGrab, pastThreshold, rayOnPlane, snapLine, snapXy, type DragHandlers, type DragTarget } from "./drag";

describe("where the pointer's ray meets a horizontal plane", () => {
  it("meets it below a camera looking down at a slant", () => {
    const xy = rayOnPlane(new THREE.Vector3(0, 0, 100), new THREE.Vector3(1, 0, -1).normalize(), -100);
    expect(xy?.[0]).toBeCloseTo(200);
    expect(xy?.[1]).toBeCloseTo(0);
  });

  it("does not meet a plane it runs along or one behind it", () => {
    expect(rayOnPlane(new THREE.Vector3(0, 0, 0), new THREE.Vector3(1, 0, 0), -100)).toBeNull();
    expect(rayOnPlane(new THREE.Vector3(0, 0, 0), new THREE.Vector3(0, 0, -1), 50)).toBeNull();
  });
});

describe("snapping a dragged position", () => {
  it("snaps to 1 mm, or 10 mm with Shift, never to -0", () => {
    expect(snapXy([12.4, -7.6], false)).toEqual([12, -8]);
    expect(snapXy([14.9, -15.1], true)).toEqual([10, -20]);
    const [x] = snapXy([-0.2, 0], false);
    expect(Object.is(x, -0)).toBe(false);
  });
});

describe("a target that moves along a line", () => {
  // A belt that runs at 30 degrees, dragged across: its number is 12.4 where it starts.
  const way = [-0.5, Math.sqrt(3) / 2] as const;
  const target = { start: [10, 20] as [number, number], line: { way, value: 12.4 } };

  it("stays on it, and its number is what is snapped", () => {
    const xy = snapLine(target, [10 + 20 * way[0] + 7 * way[1], 20 + 20 * way[1] - 7 * way[0]], false);
    expect(lineValue(target, xy)).toBeCloseTo(32, 6);
    expect((xy[0] - 10) * way[1] - (xy[1] - 20) * way[0]).toBeCloseTo(0, 6);
    expect(lineValue(target, snapLine(target, xy, true))).toBeCloseTo(30, 6);
  });
});

describe("a press becomes a drag", () => {
  it("only after the pointer travelled 4 px", () => {
    expect(DRAG_START_PX).toBe(4);
    expect(pastThreshold([10, 10], [12, 12])).toBe(false);
    expect(pastThreshold([10, 10], [14, 10])).toBe(true);
    expect(pastThreshold([10, 10], [13, 13])).toBe(true);
  });

  it("only with the primary button and none of the keys the view pans with", () => {
    const e = { button: 0, shiftKey: false, ctrlKey: false, metaKey: false, isPrimary: true };
    expect(mayGrab(e)).toBe(true);
    expect(mayGrab({ ...e, button: 2 })).toBe(false);
    expect(mayGrab({ ...e, shiftKey: true })).toBe(false);
    expect(mayGrab({ ...e, ctrlKey: true })).toBe(false);
    expect(mayGrab({ ...e, metaKey: true })).toBe(false);
    expect(mayGrab({ ...e, isPrimary: false })).toBe(false);
  });
});

// ── the controller on a fake canvas ──

type Listener = (e: Event) => void;

/** Just what the controller uses of an element. */
class FakeCanvas {
  style = { cursor: "" };
  private listeners = new Map<string, Set<Listener>>();
  private captured = new Set<number>();
  addEventListener(type: string, fn: Listener) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type)!.add(fn);
  }
  removeEventListener(type: string, fn: Listener) {
    this.listeners.get(type)?.delete(fn);
  }
  count() {
    return [...this.listeners.values()].reduce((n, set) => n + set.size, 0);
  }
  getBoundingClientRect() {
    return { left: 0, top: 0, width: 400, height: 400 };
  }
  setPointerCapture(id: number) {
    this.captured.add(id);
  }
  hasPointerCapture(id: number) {
    return this.captured.has(id);
  }
  releasePointerCapture(id: number) {
    if (this.captured.delete(id)) this.fire("lostpointercapture", { clientX: 0, clientY: 0 });
  }
  /** Fires a pointer event; says whether it was kept from the view's own controls. */
  fire(type: string, init: { clientX: number; clientY: number; button?: number; buttons?: number; shiftKey?: boolean }) {
    let stopped = false;
    let prevented = false;
    const e = {
      type,
      pointerId: 1,
      button: 0,
      buttons: type === "pointerdown" || type === "pointermove" ? 1 : 0,
      shiftKey: false,
      ctrlKey: false,
      metaKey: false,
      isPrimary: true,
      ...init,
      stopPropagation: () => (stopped = true),
      stopImmediatePropagation: () => (stopped = true),
      preventDefault: () => (prevented = true),
    };
    for (const fn of [...(this.listeners.get(type) ?? [])]) fn(e as unknown as Event);
    return { stopped, prevented };
  }
}

/** A camera 1 m above the robot's origin looking straight down, Y up the picture. */
function setup(robotZ = 50) {
  const camera = new THREE.PerspectiveCamera(45, 1, 1, 10000);
  camera.position.set(0, 0, 1000);
  camera.up.set(0, 1, 0);
  camera.lookAt(0, 0, 0);
  camera.updateMatrixWorld();
  const scene = new THREE.Scene();
  const helpers = new THREE.Group();
  helpers.position.z = robotZ;
  scene.add(helpers);
  const point = new THREE.Mesh(new THREE.OctahedronGeometry(5));
  point.position.set(0, 0, -300);
  const box = new THREE.Mesh(new THREE.BoxGeometry(100, 100, 100));
  box.position.set(200, 0, -250);
  helpers.add(point, box);
  scene.updateMatrixWorld(true);

  const canvas = new FakeCanvas();
  const controls = { enabled: true };
  const calls: string[] = [];
  const handlers = {
    enabled: vi.fn(() => true),
    onStart: vi.fn((t: DragTarget) => calls.push(`start ${t.key}`)),
    onMove: vi.fn((t: DragTarget, xy: [number, number]) => calls.push(`move ${t.key} ${xy.join(",")}`)),
    onEnd: vi.fn((t: DragTarget, xy: [number, number] | null) => calls.push(`end ${t.key} ${xy ? xy.join(",") : "null"}`)),
    onHover: vi.fn((t: DragTarget | null) => calls.push(`hover ${t ? t.key : "none"}`)),
    onClick: vi.fn((t: DragTarget) => calls.push(`click ${t.key}`)),
    wake: vi.fn(),
  } satisfies DragHandlers;
  const drag = new DragController(canvas as unknown as HTMLElement, camera, controls, () => robotZ, handlers);
  const targets: DragTarget[] = [
    { object: point, kind: "point", key: "P1", planeZ: -300, start: [0, 0] },
    { object: box, kind: "box", key: 0, planeZ: -200, start: [200, 0] },
  ];
  drag.setTargets(targets);

  /** Where a world point shows on the canvas. */
  const px = (x: number, y: number, z: number) => {
    const v = new THREE.Vector3(x, y, z).project(camera);
    return { clientX: ((v.x + 1) / 2) * 400, clientY: ((1 - v.y) / 2) * 400 };
  };
  return { canvas, controls, handlers, calls, drag, px, targets, point };
}

describe("dragging in the 3D view", () => {
  it("drags a taught point on its plane once the pointer travelled 4 px, the view kept still", () => {
    const { canvas, controls, handlers, calls, px } = setup();
    const at = px(0, 0, -250);
    const down = canvas.fire("pointerdown", at);
    expect(down).toEqual({ stopped: true, prevented: true });
    canvas.fire("pointermove", { clientX: at.clientX + 2, clientY: at.clientY });
    expect(handlers.onStart).not.toHaveBeenCalled();
    expect(controls.enabled).toBe(true);

    // 40 mm to the right, on the point's plane (robot Z −300 is world Z −250 here).
    canvas.fire("pointermove", px(40, 0, -250));
    expect(handlers.onStart).toHaveBeenCalledTimes(1);
    expect(controls.enabled).toBe(false);
    expect(canvas.style.cursor).toBe("grabbing");
    expect(handlers.onMove).toHaveBeenLastCalledWith(expect.objectContaining({ key: "P1" }), [40, 0]);

    canvas.fire("pointermove", { ...px(43.4, -22.6, -250), shiftKey: true });
    expect(handlers.onMove).toHaveBeenLastCalledWith(expect.objectContaining({ key: "P1" }), [40, -20]);

    canvas.fire("pointerup", px(43.4, -22.6, -250));
    expect(handlers.onEnd).toHaveBeenLastCalledWith(expect.objectContaining({ key: "P1" }), [43, -23]);
    expect(controls.enabled).toBe(true);
    // The lost capture after the release ends nothing twice.
    expect(calls.filter((c) => c.startsWith("end"))).toHaveLength(1);
  });

  it("keeps where a box was grabbed: the box moves as much as the pointer", () => {
    const { canvas, handlers, px } = setup();
    // Grab the box's top, 30 mm off its centre, and move 50 mm along Y.
    canvas.fire("pointerdown", px(230, 10, -200 + 50));
    canvas.fire("pointermove", px(230, 60, -200 + 50));
    expect(handlers.onMove).toHaveBeenLastCalledWith(expect.objectContaining({ kind: "box", key: 0 }), [200, 50]);
    canvas.fire("pointerup", px(230, 60, -200 + 50));
    expect(handlers.onEnd).toHaveBeenLastCalledWith(expect.objectContaining({ key: 0 }), [200, 50]);
  });

  it("a click moves nothing", () => {
    const { canvas, controls, handlers, px } = setup();
    canvas.fire("pointerdown", px(0, 0, -250));
    canvas.fire("pointerup", px(0, 0, -250));
    expect(handlers.onStart).not.toHaveBeenCalled();
    expect(handlers.onMove).not.toHaveBeenCalled();
    expect(handlers.onEnd).not.toHaveBeenCalled();
    expect(handlers.onClick).toHaveBeenCalledTimes(1);
    expect(controls.enabled).toBe(true);
  });

  it("leaves a press elsewhere, Shift, the right button or a disabled drag to the view", () => {
    const { canvas, handlers, px } = setup();
    expect(canvas.fire("pointerdown", px(-300, 300, -250)).stopped).toBe(false);
    canvas.fire("pointerup", px(-300, 300, -250));
    expect(canvas.fire("pointerdown", { ...px(0, 0, -250), shiftKey: true }).stopped).toBe(false);
    canvas.fire("pointerup", px(0, 0, -250));
    expect(canvas.fire("pointerdown", { ...px(0, 0, -250), button: 2 }).stopped).toBe(false);
    canvas.fire("pointerup", px(0, 0, -250));
    handlers.enabled.mockReturnValue(false);
    expect(canvas.fire("pointerdown", px(0, 0, -250)).stopped).toBe(false);
    canvas.fire("pointermove", px(50, 0, -250));
    expect(handlers.onStart).not.toHaveBeenCalled();
    expect(handlers.onClick).not.toHaveBeenCalled();
  });

  it("gives the drag up when the pointer is lost, the view given back", () => {
    const { canvas, controls, handlers, px } = setup();
    canvas.fire("pointerdown", px(0, 0, -250));
    canvas.fire("pointermove", px(30, 0, -250));
    canvas.fire("pointercancel", px(30, 0, -250));
    expect(handlers.onEnd).toHaveBeenLastCalledWith(expect.objectContaining({ key: "P1" }), null);
    expect(controls.enabled).toBe(true);
    expect(canvas.style.cursor).toBe("");
  });

  it("follows the dragged target when the scene is rebuilt under it", () => {
    const { canvas, handlers, px, drag, targets } = setup();
    canvas.fire("pointerdown", px(0, 0, -250));
    canvas.fire("pointermove", px(30, 0, -250));
    const again = new THREE.Mesh(new THREE.OctahedronGeometry(5));
    drag.setTargets([{ ...targets[0], object: again, start: [30, 0] }, targets[1]]);
    canvas.fire("pointerup", px(30, 0, -250));
    expect(handlers.onEnd).toHaveBeenLastCalledWith(expect.objectContaining({ key: "P1", object: again, start: [0, 0] }), [30, 0]);

    canvas.fire("pointerdown", px(0, 0, -250));
    canvas.fire("pointermove", px(30, 0, -250));
    drag.setTargets([targets[1]]);
    expect(handlers.onEnd).toHaveBeenLastCalledWith(expect.objectContaining({ key: "P1" }), null);
  });

  it("shows a hand over a target and says which one is under the pointer", () => {
    const { canvas, calls, px } = setup();
    canvas.fire("pointermove", { ...px(3, 3, -250), buttons: 0 });
    expect(canvas.style.cursor).toBe("grab");
    canvas.fire("pointermove", { ...px(4, 3, -250), buttons: 0 });
    canvas.fire("pointermove", { ...px(-300, 300, -250), buttons: 0 });
    expect(canvas.style.cursor).toBe("");
    // A button held without a drag: the view is turning, no hover.
    canvas.fire("pointermove", { ...px(0, 0, -250), buttons: 1 });
    expect(calls).toEqual(["hover P1", "hover none"]);
  });

  it("listens to pointer events only, and to nothing once disposed", () => {
    const { canvas, drag, controls, handlers, px } = setup();
    canvas.fire("pointerdown", px(0, 0, -250));
    canvas.fire("pointermove", px(30, 0, -250));
    drag.dispose();
    expect(handlers.onEnd).toHaveBeenLastCalledWith(expect.anything(), null);
    expect(controls.enabled).toBe(true);
    expect(canvas.count()).toBe(0);
  });
});
