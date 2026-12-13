// A plugin's page and the phone (roadmap stage 39, permission `phone`): the window's side of
// the `phone.*` calls and of the `phone` event. The page links a phone (the QR code), reads
// where it is and which buttons are held, and, with `devices.control` and its switch on, sets
// up the app's one drive (`drive.ts`), whose rules stay the app's. The bridge checked the
// permissions before a call comes here. OWNER: ui-phone.
import { api } from "../../api";
import type { ApiError } from "../../api/types";
import { frameAxes, turnOfPose } from "../../api/armPose";
import { useApp } from "../../store/app";
import { recordingTarget, TEACH_NEED } from "./motion";
import { PANEL, phoneDrive, toolKey, usePhoneDrive, type DriveSettings } from "./drive";
import type { M3, SheetTurn, V3 } from "./motion";
import { phoneLink, usePhone } from "./phoneLink";

/** What a page is told about the phone (`phone.state`, and the `phone` event). */
export interface PhoneView {
  status: "closed" | "opening" | "waiting" | "connecting" | "connected";
  error: string | null;
  /** The code, and for each address of the remote door the phone page's URL and its QR code (SVG). */
  link: { code: string; links: { url: string; door: string; qrSvg: string }[] } | null;
  phone: { name: string } | null;
  /** How the phone is tracked: by itself in AR, or against the printed sheet. */
  tracking: "ar" | "sheet" | null;
  /** AR is registered to the printed sheet. */
  aligned: boolean;
  squareMm: number;
  camera: "taught" | "guessed" | null;
  teach: { count: number; need: number; solving: boolean } | null;
  /** The phone is tracked now (a pose within the last 300 ms). */
  seen: boolean;
  hold: boolean;
  /** The Spray button is held (the drive's `spray`). */
  spray: boolean;
  /** mm; rows: the camera's axes (x right, y down, z where it looks), in the tracking frame. */
  pose: { position: V3; rotation: M3 } | null;
  zero: { position: V3; rotation: M3 } | null;
  /** Poses a second. */
  rate: number;
  drive: {
    /** This plugin set the drive up. */
    mine: boolean;
    device: string | null;
    on: boolean;
    /** Why the robot cannot move now, in the app's language. */
    blocked: string | null;
    moving: boolean;
    /** The follow ended while the button was held: it waits for a new press. */
    ended: boolean;
    atEdge: boolean;
    atTurnEdge: boolean;
    /** The selected sheet frame, or null for robot coordinates. */
    frame: string | null;
    /** Target expressed in that frame, including the fixed tool turn. */
    sample: { x: number; y: number; z: number; turn?: [number, number, number] } | null;
    /** Where the tip is sent now (mm; `turn`: the tool's W U V, degrees). */
    target: { x: number; y: number; z: number; turn?: V3 } | null;
  };
}

function problem(code: ApiError["code"], message: string): ApiError {
  return { code, message };
}

export function phoneView(owner: string): PhoneView {
  const p = usePhone.getState();
  const d = usePhoneDrive.getState();
  const at = d.settings && useApp.getState().devices[d.settings.device]?.state.robot?.position;
  const mine = d.settings?.owner === owner;
  const found = p.pose?.found && p.pose.position && p.pose.rotation ? { position: p.pose.position, rotation: p.pose.rotation } : null;
  return {
    status: p.status,
    error: p.error,
    link: p.link,
    phone: p.phone ? { name: p.phone.name } : null,
    tracking: p.source,
    aligned: p.aligned,
    squareMm: p.squareMm,
    camera: p.source === "sheet" ? p.pose?.camera ?? null : null,
    teach: p.teach ? { count: p.teach.pictures.length, need: TEACH_NEED, solving: p.teaching } : null,
    seen: p.tracking,
    hold: p.hold,
    spray: p.trigger,
    pose: found,
    zero: p.zero,
    rate: Math.round(p.rate * 10) / 10,
    drive: {
      mine,
      device: d.settings?.device ?? null,
      on: !!d.settings?.on,
      blocked: mine ? d.blocked : null,
      moving: mine && d.moving,
      ended: mine && d.ended,
      atEdge: mine && d.atEdge,
      atTurnEdge: mine && d.atTurnEdge,
      frame: mine ? d.settings?.frame?.name ?? null : null,
      sample: mine && d.target ? recordingTarget(d.target, d.settings?.frame ?? null, at ? turnOfPose(at) : null) : null,
      target: mine && d.target ? { x: d.target.x, y: d.target.y, z: d.target.z, ...(d.target.turn ? { turn: d.target.turn } : {}) } : null,
    },
  };
}

const num = (v: unknown, fallback: number, min: number, max: number, name: string): number => {
  if (v == null) return fallback;
  if (typeof v !== "number" || !Number.isFinite(v) || v < min || v > max) throw problem("invalidArgument", `${name} must be a number from ${min} to ${max}`);
  return v;
};

export interface PhoneCallContext {
  /** The plugin's id: the drive's owner. */
  owner: string;
  /** Whether the person at the computer turned on its control switch (`control.state`). */
  controlAllowed(): Promise<boolean>;
}

/** `phone.open`, `phone.close`, `phone.state`, `phone.zero`, `phone.sheet`, `phone.drive`, `phone.stopDrive`. */
export async function phoneCall(method: string, params: Record<string, unknown>, c: PhoneCallContext): Promise<unknown> {
  switch (method) {
    case "phone.state":
      return phoneView(c.owner);
    case "phone.open": {
      // The phone reaches the app through the remote door, on the local network.
      const door = await api.remoteStatus();
      if (!door.running) {
        if (params.openDoor !== true) throw problem("notConnected", "the remote door is off: the phone reaches the app through it (open it with openDoor: true)");
        await api.remoteSetEnabled(true);
      }
      const s = usePhone.getState().status;
      if (s === "closed" || params.newCode === true) await phoneLink.open();
      return phoneView(c.owner);
    }
    case "phone.close":
      phoneDrive.release(c.owner);
      phoneLink.close();
      return phoneView(c.owner);
    case "phone.zero":
      phoneLink.setZero();
      return phoneView(c.owner);
    case "phone.sheet": {
      const p = usePhone.getState();
      const drive = usePhoneDrive.getState();
      if (drive.settings?.on || drive.moving || p.hold || p.teaching) throw problem("busy", "stop following and release the phone first");
      if (params.squareMm != null) {
        if (p.teach || p.aligned) throw problem("busy", "finish teaching or end aligned AR first");
        phoneLink.setSquare(num(params.squareMm, p.squareMm, 2, 200, "squareMm"));
      }
      if (params.teach === true) {
        if (p.status !== "connected" || p.source !== "sheet" || !p.phone) throw problem("notConnected", "link a phone in printed sheet mode");
        phoneLink.teachStart();
      } else if (params.teach === false) phoneLink.teachCancel();
      return phoneView(c.owner);
    }
    case "phone.drive": {
      const device = params.device;
      if (typeof device !== "string" || !device) throw problem("invalidArgument", "device must be a robot's id");
      const on = params.on === true;
      if (on && !(await c.controlAllowed())) throw problem("controlDisabled", "turn on this plugin's control switch in the Plugins panel first");
      const now = usePhoneDrive.getState().settings;
      if (now && now.owner !== c.owner && now.owner !== PANEL && now.on) throw problem("conflict", "another plugin's page drives the robot with the phone now");
      const turn = params.turn ?? 0;
      if (turn !== 0 && turn !== 90 && turn !== 180 && turn !== 270) throw problem("invalidArgument", "turn must be 0, 90, 180 or 270");
      const p = usePhone.getState();
      if (on && (p.hold || p.teach || p.teaching)) throw problem("busy", "release the phone and finish teaching first");
      const options = useApp.getState().devices[device]?.config.options;
      const frame = options?.frames?.find((f) => f.name === params.frame) ?? null;
      const axes = frame && frameAxes(frame);
      if (params.frame != null && (!axes || turn !== 0)) throw problem("invalidArgument", "choose a valid sheet frame without a manual turn");
      if (frame && p.source !== "sheet" && !p.aligned) throw problem("invalidArgument", "align AR to the sheet first");
      const settings: DriveSettings = {
        frame: frame ? structuredClone(frame) : null,
        axes,
        tool: toolKey(device),
        source: p.source,
        aligned: p.aligned,
        owner: c.owner,
        device,
        on,
        scale: num(params.scale, 0.5, 0.05, 1, "scale"),
        turn: turn as SheetTurn,
        feed: num(params.feed, 50, 1, 300, "feed"),
        turnTool: params.turnTool === true,
        spray: params.spray === true,
      };
      phoneDrive.set(settings);
      return phoneView(c.owner);
    }
    case "phone.stopDrive":
      if (usePhoneDrive.getState().settings?.owner === c.owner) phoneDrive.off();
      return phoneView(c.owner);
    default:
      throw problem("unsupported", `${JSON.stringify(method)} is not a plugin call`);
  }
}

/**
 * Tell a page about the phone while it listens: at most about 30 times a second, and while
 * its drive is on, check its control switch once a second (the drive goes off with it).
 * Returns the way to stop.
 */
export function watchPhone(owner: string, post: (view: PhoneView) => void, controlAllowed: () => Promise<boolean>): () => void {
  let timer: ReturnType<typeof setTimeout> | null = null;
  let last = 0;
  const flush = () => {
    timer = null;
    last = performance.now();
    post(phoneView(owner));
  };
  const changed = () => {
    if (timer) return;
    timer = setTimeout(flush, Math.max(0, 33 - (performance.now() - last)));
  };
  const offPhone = usePhone.subscribe(changed);
  const offDrive = usePhoneDrive.subscribe(changed);
  const check = setInterval(() => {
    const s = usePhoneDrive.getState().settings;
    if (s?.owner !== owner || !s.on) return;
    void controlAllowed().then(
      (allowed) => !allowed && phoneDrive.off(),
      () => phoneDrive.off(),
    );
  }, 1000);
  flush();
  return () => {
    offPhone();
    offDrive();
    clearInterval(check);
    if (timer) clearTimeout(timer);
    phoneDrive.release(owner);
  };
}
