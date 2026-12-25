// The phone drives a robot (roadmap stage 39): one drive for the whole window, owned by
// one plugin page at a time. While the button is held, the tip goes where it was when the
// hold began plus the phone's move since then, scaled, turned into the robot's frame
// and kept within a box, through the core's follow (smooth, speed-capped, stopped by the core
// when the targets stop coming). On an arm the tool can turn as the phone turns (one degree
// for one degree, within TURN_MAX_DEG); otherwise its direction is kept.
//
// Releasing the button ends a hold. A stale pose stream, lost link or focus, STOP, a
// blocked robot, a closed page or a revoked switch also disarms the drive, including
// pending requests. It tells the phone what to show. OWNER: ui-phone.
import { create } from "zustand";
import { turnOfPose } from "../../api/armPose";
import type { ApiError, FollowRequest, FollowTarget, JogLease, WorkFrame } from "../../api/types";
import { t } from "../../i18n";
import { controlBlock, deviceBlock, motionBlock } from "../../panels/control/guard";
import { Follower } from "../../panels/workspace/useFollow";
import { useApp } from "../../store/app";
import { useStop } from "../stop/stop";
import { phoneTarget, phoneToolTurn, sub, STALE_MS, TEACH_NEED, type M3, type SheetTurn, type V3, type Xyz } from "./motion";
import { phoneLink, usePhone } from "./phoneLink";

/** Each plugin page has its own identity, even after reopening the same plugin. */
export type DriveOwner = symbol;

export interface DriveSettings {
  owner: DriveOwner;
  device: string;
  /** The switch: the robot follows only while it is on. */
  on: boolean;
  scale: number;
  turn: SheetTurn;
  /** Snapshot the taught frame. Editing it while armed must stop the drive. */
  frame: WorkFrame | null;
  axes: M3 | null;
  tool: string;
  source: "sheet" | "ar" | null;
  aligned: boolean;
  /** Top speed, mm/s. */
  feed: number;
  /** The tool turns as the phone turns (an arm whose position has W U V). */
  turnTool: boolean;
  /** The phone shows a Spray button next to Hold to move (teaching paint). */
  spray: boolean;
}

export interface DriveState {
  settings: DriveSettings | null;
  /** Why the robot cannot move now, in the app's language, or null. */
  blocked: string | null;
  moving: boolean;
  /** The target is at the edge of the box. */
  atEdge: boolean;
  /** The tool's turn is at its limit. */
  atTurnEdge: boolean;
  /** Where the tip is asked to go now (with the tool's turn when it turns). */
  target: FollowTarget | null;
  /** The follow ended while the button was still held (refused, out of reach, stopped,
   *  the window lost focus): the robot waits for the button to be let go and pressed again. */
  ended: boolean;
}

export const usePhoneDrive = create<DriveState>(() => ({
  settings: null,
  blocked: null,
  moving: false,
  atEdge: false,
  atTurnEdge: false,
  target: null,
  ended: false,
}));

const set = (part: Partial<DriveState>) => usePhoneDrive.setState(part);

// A stop must also invalidate a switch check that has not answered yet.
let pending: DriveSettings | null = null;
let follower: Follower | null = null;
let session: { base: Xyz; phoneBase: V3; toolBase: V3 | null; phoneTurnBase: M3 | null } | null = null;
/** The button is held and a session began: a follow that ends now leaves `ended` until release. */
let holding = false;

/** Why the drive's robot cannot move now, in words, or null. */
function blockOf(s: DriveSettings): string | null {
  const app = useApp.getState();
  const device = app.devices[s.device];
  if (!device || device.config.kind !== "robot") return t("phone.drive.noRobot");
  const robot = device.state.robot ?? null;
  const block = motionBlock(
    controlBlock(deviceBlock(device, app.cell), robot?.stopped ?? false),
    robot?.homed ?? "unknown",
    app.settings?.safety.requireHome ?? true,
  );
  if (block) return t(`control.block.${block}`);
  if (!robot?.position) return t("control.positionUnknown");
  const p = usePhone.getState();
  if (p.teach || p.teaching) return t("phone.drive.teaching");
  if (s.source !== p.source || s.aligned !== p.aligned || p.status !== "connected") return t("phone.drive.link");
  if (s.tool !== toolKey(s.device)) return t("phone.drive.changed");
  if (s.frame) {
    if (p.source !== "sheet" && !p.aligned) return t("phone.drive.align");
    const current = device.config.options.frames?.find((f) => f.name === s.frame?.name);
    if (!current || !s.axes || !turnOfPose(robot.position) || JSON.stringify(current) !== JSON.stringify(s.frame)) return t("phone.drive.changed");
  }
  return null;
}

export function toolKey(device: string) {
  const o = useApp.getState().devices[device]?.config.options;
  return JSON.stringify([o?.toolName, o?.toolLength, o?.toolOffset]);
}

function letGo() {
  holding = false;
  if (!session) return;
  session = null;
  follower?.stop();
  set({ target: null, atEdge: false, atTurnEdge: false, ended: false });
}

function streamFresh() {
  const p = usePhone.getState();
  return p.hold && p.tracking && performance.now() - p.foundAt < STALE_MS;
}

/** A new pose, a button, the link or the robot changed: move the target, start or let go. */
function step(newPose = false) {
  const d = usePhoneDrive.getState();
  const s = d.settings;
  const p = usePhone.getState();
  const pose = p.pose;
  const ready = !!s && s.on && !d.blocked && p.status === "connected" && p.hold && p.tracking && !!pose?.found && !!pose.position;
  if (!ready || !s || !follower) {
    const interrupted = holding && p.hold && s?.on && !d.blocked;
    letGo();
    if (interrupted) {
      holding = true;
      if (!d.ended) set({ ended: true });
    } else if (d.ended) set({ ended: false });
    return;
  }
  const now = pose!.position!;
  if (!session) {
    if (holding) return; // the follow ended while held: wait for a new press
    const at = useApp.getState().devices[s.device]?.state.robot?.position;
    if (!at) return;
    const base = { x: at.x, y: at.y, z: at.z };
    const toolBase: V3 | null = s.turnTool && at.w != null && at.u != null && at.v != null ? [at.w, at.u, at.v] : null;
    session = { base, phoneBase: now, toolBase, phoneTurnBase: toolBase ? pose!.rotation : null };
    holding = true;
    set({ target: base, ended: false });
    follower.start(base);
    return;
  }
  // Robot telemetry and control checks must never renew a phone heartbeat.
  if (!newPose) return;
  const { base, phoneBase, toolBase, phoneTurnBase } = session;
  const next = phoneTarget(base, phoneBase, now, s.scale, s.axes ?? s.turn);
  let target: FollowTarget = next.target;
  let atTurnEdge = false;
  if (toolBase && phoneTurnBase && pose!.rotation) {
    const tool = phoneToolTurn(toolBase, phoneTurnBase, pose!.rotation, s.axes ?? s.turn);
    atTurnEdge = tool.held;
    target = { ...next.target, turn: tool.turn };
  }
  set({ target, atEdge: next.held, atTurnEdge });
  follower.move(target);
}

function followChanged(state: "idle" | "starting" | "on") {
  const moving = state !== "idle";
  if (!moving && session) {
    // The core ended it (refused, out of reach, stopped) or the window lost focus: hold
    // still until the button is let go and pressed again.
    session = null;
    set({ moving, ended: holding, target: null, atEdge: false, atTurnEdge: false });
  } else set({ moving });
  say();
}

const onKey = (e: KeyboardEvent) => {
  // Esc is STOP everywhere (the app stops every device); it also turns the drive off.
  if (e.key === "Escape") phoneDrive.off();
};
const onBlur = () => phoneDrive.off();

/** The robot stopped being movable: the switch goes off and is turned on again by hand. */
function recheck() {
  if (pending && blockOf(pending)) phoneDrive.off(pending.owner);
  const s = usePhoneDrive.getState().settings;
  const blocked = s ? blockOf(s) : null;
  if (blocked !== usePhoneDrive.getState().blocked) set({ blocked });
  if (s?.on && blocked) {
    phoneDrive.off();
    return;
  }
  step();
}

let saidAt = 0;
let sayTimer: ReturnType<typeof setTimeout> | null = null;
/** Tell the phone what to show, a few times a second at most while moving. */
function say() {
  const now = performance.now();
  const d = usePhoneDrive.getState();
  if (d.moving && now - saidAt < 150) {
    sayTimer ??= setTimeout(() => {
      sayTimer = null;
      say();
    }, 150);
    return;
  }
  saidAt = now;
  const s = d.settings;
  const p = usePhone.getState();
  const delta = p.pose?.found && p.pose.position && p.zero ? sub(p.pose.position, p.zero.position) : null;
  const robot = s ? (useApp.getState().devices[s.device]?.config.name ?? null) : null;
  phoneLink.say({
    robot,
    armed: !!s?.on && !d.blocked && !d.ended,
    moving: d.moving,
    reason: s?.on ? (d.blocked ?? (d.ended ? t("phone.drive.ended") : null)) : t("phone.drive.offOnPhone"),
    teach: p.teach ? { count: p.teach.pictures.length, need: TEACH_NEED } : null,
    delta,
    spray: !!s?.spray,
  });
}

let unsubscribe: (() => void) | null = null;
function watch(on: boolean) {
  if (on === !!unsubscribe) return;
  if (!on) {
    unsubscribe?.();
    unsubscribe = null;
    if (sayTimer) clearTimeout(sayTimer);
    sayTimer = null;
    window.removeEventListener("keydown", onKey, true);
    window.removeEventListener("blur", onBlur);
    return;
  }
  const offPhone = usePhone.subscribe((p, prev) => {
    // WebRTC can take seconds to report that a tab vanished. A stale stream
    // must not leave an armed drive waiting for the first returning packet.
    if (prev.tracking && !p.tracking) phoneDrive.off();
    if (pending && (p.hold || !p.pose?.found || p.phone !== prev.phone)) phoneDrive.off(pending.owner);
    // A new pose moves the target; a button, the link or the freshness may end it.
    const changed = p.teach !== prev.teach || p.status !== prev.status || p.source !== prev.source || p.aligned !== prev.aligned;
    if (changed || p.pose !== prev.pose || p.hold !== prev.hold || p.tracking !== prev.tracking) {
      if (changed) recheck();
      else step(p.pose !== prev.pose);
      say();
    }
  });
  const offApp = useApp.subscribe((a, prev) => {
    if (a.devices !== prev.devices || a.cell !== prev.cell || a.settings !== prev.settings) recheck();
  });
  // STOP also arrives from the top bar and from Esc inside a sandboxed plugin.
  const offStop = useStop.subscribe((s, prev) => {
    if (s.sending > prev.sending) phoneDrive.off();
  });
  window.addEventListener("keydown", onKey, true);
  window.addEventListener("blur", onBlur);
  unsubscribe = () => {
    offPhone();
    offApp();
    offStop();
  };
}

export const phoneDrive = {
  /**
   * An arm request belongs to one page and one setup until the switch check answers.
   * `follow` starts the motion in the plugin's name: the core journals it and ends it when
   * the plugin's control switch goes off.
   */
  async set(next: DriveSettings, controlAllowed: () => Promise<boolean>, follow: (request: FollowRequest) => Promise<JogLease>) {
    const prev = usePhoneDrive.getState().settings;
    if ((pending && pending.owner !== next.owner) || (prev?.on && prev.owner !== next.owner)) {
      throw { code: "conflict", message: "another plugin's page drives the robot with the phone now" } satisfies ApiError;
    }
    // A previous setup must not react to a new hold during the permission check.
    this.off(next.owner);
    if (next.on) {
      const p = usePhone.getState();
      const focused = typeof document === "undefined" || document.hasFocus();
      if (!focused || useStop.getState().sending || p.hold || p.teach || p.teaching || !p.tracking || !p.pose?.found || !p.source) {
        throw { code: "busy", message: "check tracking, release the phone and return to the app before following" } satisfies ApiError;
      }
      pending = next;
      watch(true);
      try {
        const allowed = await controlAllowed();
        if (pending !== next) throw { code: "cancelled", message: "the phone drive request was stopped" } satisfies ApiError;
        if (!allowed) throw { code: "controlDisabled", message: "turn on this plugin's control switch in the Plugins panel first" } satisfies ApiError;
      } catch (e) {
        if (pending === next) this.off(next.owner);
        throw e;
      }
      pending = null;
    }
    letGo();
    follower = new Follower(next.device, next.feed, followChanged, streamFresh, follow);
    set({ settings: next, blocked: blockOf(next), moving: false, ended: false });
    watch(true);
    recheck();
    say();
  },

  /** Turn the switch off (the settings stay). */
  off(owner?: DriveOwner) {
    if (owner == null || pending?.owner === owner) pending = null;
    const s = usePhoneDrive.getState().settings;
    if (!s && !pending) watch(false);
    if (!s?.on || (owner && s.owner !== owner)) return;
    letGo();
    set({ settings: { ...s, on: false }, ended: false });
    say();
  },

  /** The plugin's page closed: off and forgotten. */
  release(owner: DriveOwner) {
    this.off(owner);
    if (usePhoneDrive.getState().settings?.owner !== owner) return;
    follower = null;
    watch(!!pending);
    set({ settings: null, blocked: null, moving: false, ended: false, target: null, atEdge: false, atTurnEdge: false });
    say();
  },
};
