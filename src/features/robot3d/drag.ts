// Dragging taught points, keep-out boxes and belts in the 3D view. Each target moves on a
// horizontal plane of the robot (its own Z), a belt along one line of it; a press on a target must travel a few pixels
// before anything moves, so a click moves nothing. A press anywhere else, a secondary button,
// or Shift / Ctrl / Cmd at the press is left to the view's own controls (turn, pan).
//
// Pointer events only: this file listens to no key. Esc stays STOP. Shift is read from the
// pointer event itself (10 mm steps while it is held during the move).
// OWNER: ui-robot3d.
import * as THREE from "three";

export interface DragTarget {
  object: THREE.Object3D;
  kind: "point" | "box" | "belt";
  key: string | number;
  /** robot Z of the horizontal plane it moves on */
  planeZ: number;
  /** its robot XY when the drag starts */
  start: [number, number];
  /** It moves along this line only (a unit vector), and `value` is the number it starts at:
   * the number is what is snapped, not X and Y. */
  line?: { way: readonly [number, number]; value: number };
}

export interface DragHandlers {
  enabled(): boolean;
  onStart(t: DragTarget): void;
  onMove(t: DragTarget, xy: [number, number]): void;
  /** xy null: cancelled (pointer lost) */
  onEnd(t: DragTarget, xy: [number, number] | null): void;
  onHover?(t: DragTarget | null): void;
  /** A press on a target released before it travelled DRAG_START_PX: nothing moved. */
  onClick?(t: DragTarget): void;
  wake(): void;
}

/** How far (CSS px) a press on a target must travel before the drag starts. */
export const DRAG_START_PX = 4;
/** A point is picked when the pointer is this close (CSS px) to it on screen, even off its mark. */
export const POINT_PICK_PX = 10;
/**
 * A plane seen this flat (sine of the angle between the ray and the plane) gives positions
 * that leap far for a pixel of pointer travel: such moves are ignored.
 */
const GRAZING = 0.03;

/** Where a ray meets the horizontal plane z = planeZ (world), or null (parallel / behind). */
export function rayOnPlane(origin: THREE.Vector3, direction: THREE.Vector3, planeZ: number): [number, number] | null {
  if (Math.abs(direction.z) < 1e-9) return null;
  const t = (planeZ - origin.z) / direction.z;
  if (!(t >= 0) || !Number.isFinite(t)) return null;
  return [origin.x + direction.x * t, origin.y + direction.y * t];
}

const clean = (v: number) => (Object.is(v, -0) ? 0 : v);

/** Snap to 1 mm, or 10 mm with snap10 (Shift held during the pointer move). */
export function snapXy(xy: [number, number], snap10: boolean): [number, number] {
  const step = snap10 ? 10 : 1;
  return [clean(Math.round(xy[0] / step) * step), clean(Math.round(xy[1] / step) * step)];
}

/** The number a target on a line stands at when dragged to `xy`. */
export function lineValue(t: Pick<DragTarget, "start" | "line">, xy: readonly [number, number]): number {
  if (!t.line) return 0;
  const { way, value } = t.line;
  return value + (xy[0] - t.start[0]) * way[0] + (xy[1] - t.start[1]) * way[1];
}

/** Where a target on a line goes for a pointer at `xy`: on the line, its number snapped. */
export function snapLine(t: Pick<DragTarget, "start" | "line">, xy: [number, number], snap10: boolean): [number, number] {
  if (!t.line) return snapXy(xy, snap10);
  const by = snapXy([lineValue(t, xy), 0], snap10)[0] - t.line.value;
  return [t.start[0] + by * t.line.way[0], t.start[1] + by * t.line.way[1]];
}

/** Whether the pointer travelled far enough from the press to start a drag. */
export function pastThreshold(from: [number, number], to: [number, number], px = DRAG_START_PX): boolean {
  return Math.hypot(to[0] - from[0], to[1] - from[1]) >= px;
}

/** Only the primary button without the modifiers the view pans with may start a drag. */
export function mayGrab(e: Pick<PointerEvent, "button" | "shiftKey" | "ctrlKey" | "metaKey" | "isPrimary">): boolean {
  return e.button === 0 && e.isPrimary !== false && !e.shiftKey && !e.ctrlKey && !e.metaKey;
}

/** The pointer events the controller reads. */
type PointerLike = Pick<
  PointerEvent,
  | "pointerId"
  | "clientX"
  | "clientY"
  | "button"
  | "buttons"
  | "shiftKey"
  | "ctrlKey"
  | "metaKey"
  | "isPrimary"
  | "stopPropagation"
  | "stopImmediatePropagation"
  | "preventDefault"
>;

interface Grab {
  target: DragTarget;
  pointerId: number;
  down: [number, number];
  /** start XY minus where the ray met the plane at the press: kept while dragging. */
  offset: [number, number];
  started: boolean;
  last: [number, number] | null;
  /** controls.enabled before the drag turned it off. */
  controlsWere: boolean;
}

/**
 * Turns presses on the targets into drags on their planes. Listens in the capture phase on
 * `dom` (the renderer's canvas, so the pixel maths match the picture), ahead of the view's
 * OrbitControls, and stops a press that hit a target from reaching them.
 */
export class DragController {
  private targets: DragTarget[] = [];
  private grab: Grab | null = null;
  private hovered: DragTarget | null = null;
  private readonly raycaster = new THREE.Raycaster();
  private readonly ndc = new THREE.Vector2();
  private readonly v = new THREE.Vector3();
  private readonly off: (() => void)[] = [];

  constructor(
    private readonly dom: HTMLElement,
    private readonly camera: THREE.Camera,
    private readonly controls: { enabled: boolean },
    /** world z of robot z 0, i.e. helpers.position.z */
    private readonly robotZ: () => number,
    private readonly handlers: DragHandlers,
  ) {
    const listen = (type: string, fn: (e: PointerEvent) => void) => {
      const bound = (e: Event) => fn.call(this, e as PointerEvent);
      dom.addEventListener(type, bound, { capture: true });
      this.off.push(() => dom.removeEventListener(type, bound, { capture: true }));
    };
    listen("pointerdown", this.down);
    listen("pointermove", this.move);
    listen("pointerup", this.up);
    listen("pointercancel", this.lost);
    listen("lostpointercapture", this.lost);
    listen("pointerleave", this.leave);
  }

  /**
   * The objects that can be dragged now. During a drag the one being dragged is followed by
   * kind and key, so the scene may be rebuilt under it (its new object takes over).
   */
  setTargets(targets: DragTarget[]): void {
    this.targets = [...targets];
    const g = this.grab;
    if (g) {
      const same = targets.find((t) => t.kind === g.target.kind && t.key === g.target.key);
      if (same) g.target = { ...g.target, object: same.object };
      else this.cancel();
    }
    const h = this.hovered;
    if (h && !g) {
      const still = targets.find((t) => t.kind === h.kind && t.key === h.key) ?? null;
      if (still) this.hovered = still;
      else this.setHover(null);
    }
  }

  dispose(): void {
    this.cancel();
    this.setHover(null);
    for (const off of this.off.splice(0)) off();
    this.targets = [];
  }

  // ── events ──

  private down(e: PointerLike) {
    if (this.grab || !mayGrab(e) || !this.handlers.enabled()) return;
    const hit = this.pick(e);
    if (!hit) return;
    const plane = this.planeAt(e, hit.planeZ);
    if (!plane) return;
    // Ours: the view must not turn as well.
    e.stopImmediatePropagation();
    e.stopPropagation();
    e.preventDefault();
    this.grab = {
      target: hit,
      pointerId: e.pointerId,
      down: [e.clientX, e.clientY],
      offset: [hit.start[0] - plane[0], hit.start[1] - plane[1]],
      started: false,
      last: null,
      controlsWere: this.controls.enabled,
    };
    try {
      this.dom.setPointerCapture?.(e.pointerId);
    } catch {
      // A pointer already gone: the up or cancel that follows ends it.
    }
  }

  private move(e: PointerLike) {
    const g = this.grab;
    if (!g) {
      this.hover(e);
      return;
    }
    if (e.pointerId !== g.pointerId) return;
    if (!this.handlers.enabled()) {
      this.cancel();
      return;
    }
    if (!g.started) {
      if (!pastThreshold(g.down, [e.clientX, e.clientY])) return;
      g.started = true;
      this.controls.enabled = false;
      this.dom.style.cursor = "grabbing";
      this.handlers.onStart(g.target);
    }
    const xy = this.xyAt(e, g);
    if (xy && (!g.last || xy[0] !== g.last[0] || xy[1] !== g.last[1])) {
      g.last = xy;
      this.handlers.onMove(g.target, xy);
    }
    this.handlers.wake();
  }

  private up(e: PointerLike) {
    const g = this.grab;
    if (!g || e.pointerId !== g.pointerId) return;
    this.grab = null;
    this.release(g);
    if (g.started) {
      const xy = this.xyAt(e, g) ?? g.last;
      this.controls.enabled = g.controlsWere;
      this.handlers.onEnd(g.target, xy);
    } else {
      this.handlers.onClick?.(g.target);
    }
    this.hover(e);
    this.handlers.wake();
  }

  /** pointercancel / lostpointercapture: the drag is given up. */
  private lost(e: PointerLike) {
    const g = this.grab;
    if (!g || e.pointerId !== g.pointerId) return;
    this.cancel();
  }

  private leave() {
    if (!this.grab) this.setHover(null);
  }

  // ── helpers ──

  private cancel() {
    const g = this.grab;
    if (!g) return;
    this.grab = null;
    this.release(g);
    if (g.started) {
      this.controls.enabled = g.controlsWere;
      this.handlers.onEnd(g.target, null);
    }
    this.setHover(null);
    this.handlers.wake();
  }

  private release(g: Grab) {
    try {
      if (this.dom.hasPointerCapture?.(g.pointerId)) this.dom.releasePointerCapture(g.pointerId);
    } catch {
      // Already released.
    }
  }

  private hover(e: PointerLike) {
    // A button held without a drag of ours: the view is being turned or moved.
    const hit = e.buttons === 0 && this.handlers.enabled() ? this.pick(e) : null;
    this.setHover(hit);
  }

  private setHover(t: DragTarget | null) {
    const was = this.hovered;
    this.hovered = t;
    this.dom.style.cursor = t ? "grab" : "";
    if (was === t || (was && t && was.kind === t.kind && was.key === t.key)) return;
    this.handlers.onHover?.(t);
    this.handlers.wake();
  }

  /** The ray under the pointer, in world space. */
  private aim(e: Pick<PointerLike, "clientX" | "clientY">): boolean {
    const rect = this.dom.getBoundingClientRect();
    if (!(rect.width > 0 && rect.height > 0)) return false;
    this.ndc.set(((e.clientX - rect.left) / rect.width) * 2 - 1, -((e.clientY - rect.top) / rect.height) * 2 + 1);
    this.camera.updateMatrixWorld();
    this.raycaster.setFromCamera(this.ndc, this.camera);
    return true;
  }

  /** The target under the pointer: a point near it on screen first, then the nearest mesh hit. */
  private pick(e: Pick<PointerLike, "clientX" | "clientY">): DragTarget | null {
    if (!this.targets.length || !this.aim(e)) return null;
    const rect = this.dom.getBoundingClientRect();
    let best: { d: number; t: DragTarget } | null = null;
    for (const t of this.targets) {
      if (t.kind !== "point" || !shown(t.object)) continue;
      t.object.getWorldPosition(this.v).project(this.camera);
      if (this.v.z > 1 || this.v.z < -1) continue;
      const px = rect.left + ((this.v.x + 1) / 2) * rect.width;
      const py = rect.top + ((1 - this.v.y) / 2) * rect.height;
      const d = Math.hypot(px - e.clientX, py - e.clientY);
      if (d <= POINT_PICK_PX && (!best || d < best.d)) best = { d, t };
    }
    if (best) return best.t;
    const objects = this.targets.filter((t) => shown(t.object)).map((t) => t.object);
    for (const hit of this.raycaster.intersectObjects(objects, true)) {
      if (!shown(hit.object)) continue;
      const owner = this.ownerOf(hit.object);
      if (owner) return owner;
    }
    return null;
  }

  private ownerOf(object: THREE.Object3D): DragTarget | null {
    for (let o: THREE.Object3D | null = object; o; o = o.parent) {
      const t = this.targets.find((t) => t.object === o);
      if (t) return t;
    }
    return null;
  }

  /** Where the ray under the pointer meets the target's plane, robot XY; null when it does not or too flat. */
  private planeAt(e: Pick<PointerLike, "clientX" | "clientY">, planeZ: number): [number, number] | null {
    if (!this.aim(e)) return null;
    const { origin, direction } = this.raycaster.ray;
    if (Math.abs(direction.z) < GRAZING) return null;
    return rayOnPlane(origin, direction, this.robotZ() + planeZ);
  }

  /** The snapped robot XY the target is dragged to. */
  private xyAt(e: PointerLike, g: Grab): [number, number] | null {
    const plane = this.planeAt(e, g.target.planeZ);
    if (!plane) return null;
    return snapLine(g.target, [plane[0] + g.offset[0], plane[1] + g.offset[1]], e.shiftKey);
  }
}

/** Visible, with every parent. */
function shown(object: THREE.Object3D): boolean {
  for (let o: THREE.Object3D | null = object; o; o = o.parent) if (!o.visible) return false;
  return true;
}
