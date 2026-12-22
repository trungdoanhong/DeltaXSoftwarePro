// Jog input logic, free of React and the DOM so it can be tested:
//   - a short press (click, key tap) is one step;
//   - a press held longer than HOLD_DELAY_MS becomes a hold-to-jog: `start`, a heartbeat
//     `pulse` every PULSE_MS, and `stop` the moment the press ends for any reason.
// The core owns the real safety (it stops when the heartbeat is late); this only makes
// sure the UI never keeps a hold alive after the finger is gone.
// OWNER: ui-core.
import type { Axis, JogLease } from "../../api/types";

export const HOLD_DELAY_MS = 300;
export const PULSE_MS = 150;

export type JogDirection = 1 | -1;

export interface JogTarget {
  axis: Axis;
  direction: JogDirection;
  /** A six-joint arm's joint (1 to 6) turned instead of moving along `axis`. */
  joint?: number;
}

/** Keep the direction shown in the 3D view identical to the pressed button. */
export function jogLabel({ axis, joint, direction }: JogTarget): string {
  return (joint == null ? axis.toUpperCase() : "J" + joint) + (direction > 0 ? "+" : "−");
}

/** Two targets are the same button. */
export function sameTarget(a: JogTarget | null | undefined, b: JogTarget): boolean {
  return a != null && a.axis === b.axis && a.direction === b.direction && (a.joint ?? 0) === (b.joint ?? 0);
}

/** G07's letters for joints 1 to 6. */
export const JOINT_LETTERS = ["X", "Y", "Z", "W", "U", "R"] as const;

/** The line that moves every joint to these angles (degrees), joint 1 first. */
export function jointsLine(angles: readonly number[]): string {
  const word = (a: number) => {
    const r = Math.round(a * 1000) / 1000;
    return Object.is(r, -0) ? 0 : r;
  };
  return `G07 ${angles.map((a, k) => `${JOINT_LETTERS[k]}${word(a)}`).join(" ")}`;
}

/** The line that turns one joint by a step from where it is: G07 keeps the others. */
export function jointStepLine(joint: number, from: number, by: number, speed?: number): string {
  const to = Math.round((from + by) * 1000) / 1000;
  return `G07 ${JOINT_LETTERS[joint - 1]}${Object.is(to, -0) ? 0 : to}${speed == null ? "" : " F" + speed}`;
}

export type JogErrorSource = "step" | "start" | "pulse";

export interface JogBackend {
  /** One step along an axis. */
  step(target: JogTarget): Promise<unknown>;
  /** Begin a hold; resolves to the lease to keep alive. */
  start(target: JogTarget): Promise<JogLease>;
  pulse(lease: number): Promise<unknown>;
  stop(lease: number): Promise<unknown>;
  onError(error: unknown, source: JogErrorSource): void;
  /** The pressed target changed (for highlighting); `holding` once the hold is running. */
  onChange?(target: JogTarget | null, holding: boolean): void;
}

type Phase = "idle" | "pressed" | "starting" | "holding";

export class JogPress {
  private phase: Phase = "idle";
  private target: JogTarget | null = null;
  private lease: number | null = null;
  /** Identifies the current press; anything async from an older press is ignored. */
  private token = 0;
  private holdTimer: ReturnType<typeof setTimeout> | null = null;
  private pulseTimer: ReturnType<typeof setInterval> | null = null;

  constructor(private readonly backend: JogBackend) {}

  get active(): JogTarget | null {
    return this.target;
  }

  /** Pointer or key went down on a jog control. */
  press(target: JogTarget, stepOnly = false) {
    if (this.phase !== "idle") this.cancel();
    this.phase = "pressed";
    this.target = target;
    const token = ++this.token;
    if (!stepOnly) this.holdTimer = setTimeout(() => void this.beginHold(token), HOLD_DELAY_MS);
    this.backend.onChange?.(target, false);
  }

  /** The press ended normally (pointer up, key up): a short press is one step. */
  release() {
    this.end(true);
  }

  /** The press was abandoned (pointer left, focus lost, panel closed): never steps. */
  cancel() {
    this.end(false);
  }

  private end(stepIfShort: boolean) {
    const { phase, target, lease } = this;
    if (phase === "idle") return;
    this.reset();
    if (phase === "pressed" && stepIfShort && target) {
      this.backend.step(target).catch((e) => this.backend.onError(e, "step"));
    } else if (phase === "holding" && lease != null) {
      this.backend.stop(lease).catch(() => {});
    }
    // "starting": beginHold notices the new token and stops the lease when it arrives.
  }

  private reset() {
    if (this.holdTimer) clearTimeout(this.holdTimer);
    if (this.pulseTimer) clearInterval(this.pulseTimer);
    this.holdTimer = null;
    this.pulseTimer = null;
    this.phase = "idle";
    this.target = null;
    this.lease = null;
    this.token += 1;
    this.backend.onChange?.(null, false);
  }

  private async beginHold(token: number) {
    if (token !== this.token || this.phase !== "pressed" || !this.target) return;
    this.holdTimer = null;
    this.phase = "starting";
    const target = this.target;
    let lease: JogLease;
    try {
      lease = await this.backend.start(target);
    } catch (e) {
      if (token === this.token) this.reset();
      this.backend.onError(e, "start");
      return;
    }
    if (token !== this.token) {
      // Released while the hold was being set up: end it right away.
      this.backend.stop(lease.id).catch(() => {});
      return;
    }
    this.lease = lease.id;
    this.phase = "holding";
    const every = Math.max(40, Math.min(PULSE_MS, Math.floor(lease.heartbeatMs / 3)));
    this.pulseTimer = setInterval(() => this.pulse(token, lease.id), every);
    this.backend.onChange?.(target, true);
  }

  private pulse(token: number, lease: number) {
    if (token !== this.token) return;
    this.backend.pulse(lease).catch((e) => {
      if (token !== this.token) return;
      // The hold ended on the other side (edge of the workspace, time limit, a stop).
      this.reset();
      this.backend.onError(e, "pulse");
    });
  }
}

/** Keyboard jogging: arrows move X/Y, Page Up/Down move Z. */
export function jogKey(key: string, axes: readonly Axis[]): JogTarget | null {
  let target: JogTarget;
  switch (key) {
    case "ArrowLeft":
      target = { axis: "x", direction: -1 };
      break;
    case "ArrowRight":
      target = { axis: "x", direction: 1 };
      break;
    case "ArrowUp":
      target = { axis: "y", direction: 1 };
      break;
    case "ArrowDown":
      target = { axis: "y", direction: -1 };
      break;
    case "PageUp":
      target = { axis: "z", direction: 1 };
      break;
    case "PageDown":
      target = { axis: "z", direction: -1 };
      break;
    default:
      return null;
  }
  return axes.includes(target.axis) ? target : null;
}

/** True when the key event belongs to a text field (never jog while typing). */
export function isTypingTarget(target: unknown): boolean {
  const el = target as { tagName?: string; isContentEditable?: boolean } | null;
  if (!el || typeof el.tagName !== "string") return false;
  return el.isContentEditable === true || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName.toUpperCase());
}

/** Errors that only say "the hold is over": not worth a toast. */
export function isQuietJogError(error: unknown, source: JogErrorSource): boolean {
  const code = (error as { code?: string } | null)?.code;
  return source === "pulse" && (code === "cancelled" || code === "notFound");
}
