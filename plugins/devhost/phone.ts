// The stand-in's phone: it answers a page's `phone.*` calls as the app's window does
// (`src/features/phone/forPlugins.ts`), without a real phone. `phone.open` shows a code and
// waits; `dxDev.phone({ connected: true })` links a pretend phone tracked in AR, then
// `dxDev.phone({ hold, spray, at, turn })` holds its buttons and moves it (mm and degrees from
// where the button was pressed). While the page's drive is on, the switch is on and the button
// is held, the robot's tool follows it as the app's drive does: scaled, within 150 mm of where
// it started, the tool turning with the phone (from W180 U0 V0, the arm's tool straight down).
// Turning the switch off ends the drive; nothing moves a real machine.

import type { PhoneView } from "../../src/features/phone/forPlugins";
import type { PluginRobot } from "../../src/features/plugins/calls";

import { frameAxes, turnMatrix } from "../../src/api/armPose";
import type { WorkFrame } from "../../src/api/types";
import { phoneTarget, phoneToolTurn, recordingTarget, TEACH_NEED } from "../../src/features/phone/motion";

type V3 = [number, number, number];

export interface PhoneChange {
  /** A pretend phone joins (true) or leaves (false) the link the page opened. */
  connected?: boolean;
  tracking?: "ar" | "sheet";
  aligned?: boolean;
  /** Tracked now. */
  seen?: boolean;
  hold?: boolean;
  spray?: boolean;
  /** Where the phone is (mm, the tracking axes), from where it was when the button went down. */
  at?: V3;
  /** How the phone turned (W U V degrees) from when the button went down. */
  turn?: V3;
}

interface Deps {
  controlOn(): boolean;
  robot(id: string): PluginRobot | undefined;
  /** A robot moved. */
  moved(): void;
  /** The page is told about the phone. */
  post(view: PhoneView): void;
}

const QR = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 21 21" shape-rendering="crispEdges"><rect width="21" height="21" fill="#fff"/><path d="M1 1h7v7H1zM13 1h7v7h-7zM1 13h7v7H1z" fill="none" stroke="#000"/><path d="M3 3h3v3H3zM15 3h3v3h-3zM3 15h3v3H3zM10 2h1v2h-1zM9 9h3v3H9zM14 14h2v2h-2zM17 17h2v2h-2zM10 15h2v1h-2z"/></svg>`;

const refused = (code: string, message: string) => Object.assign(new Error(message), { code });

export function standInPhone(deps: Deps) {
  let view: PhoneView = closed();
  let drive: { frame: WorkFrame | null; turn: 0 | 90 | 180 | 270; device: string; on: boolean; scale: number; feed: number; turnTool: boolean } | null = null;
  /** Where the tool was when the button went down. */
  let base: { at: V3; turn: V3 | null } | null = null;
  let phoneAt: V3 = [0, 0, 0];
  let phoneTurn: V3 = [0, 0, 0];
  let codes = 0;

  function closed(): PhoneView {
    return {
      status: "closed",
      error: null,
      link: null,
      phone: null,
      tracking: null,
      aligned: false,
      squareMm: 24,
      camera: null,
      teach: null,
      seen: false,
      hold: false,
      spray: false,
      pose: null,
      zero: null,
      rate: 0,
      drive: { frame: null, sample: null, mine: false, device: null, on: false, blocked: null, moving: false, ended: false, atEdge: false, atTurnEdge: false, target: null },
    };
  }

  function driveView(): PhoneView["drive"] {
    const blocked = !drive ? null : !deps.controlOn() ? "The plugin's control switch is off." : !deps.robot(drive.device)?.connected ? "The robot is not connected." : !deps.robot(drive.device)?.homed ? "The robot is not homed." : null;
    return { ...view.drive, frame: drive?.frame?.name ?? null, mine: !!drive, device: drive?.device ?? null, on: !!drive?.on, blocked };
  }

  /** Move the tool after the phone, as the app's drive does. */
  function follow() {
    const d = driveView();
    const r = drive ? deps.robot(drive.device) : undefined;
    if (drive && (d.blocked || !view.seen || (drive.frame && view.tracking !== "sheet" && !view.aligned))) {
      drive.on = false;
      d.on = false;
    }
    const ready = !!drive && d.on && !d.blocked && view.status === "connected" && view.seen && view.hold && !!r?.position;
    if (!ready || !drive || !r?.position) {
      base = null;
      view = { ...view, drive: { ...d, moving: false, atEdge: false, sample: null, target: null } };
      return;
    }
    if (!base) base = { at: [r.position.x, r.position.y, r.position.z], turn: drive.turnTool && r.arm ? [180, 0, 0] : null };
    const axes = drive.frame ? frameAxes(drive.frame)! : drive.turn;
    const [x, y, z] = base.at;
    const { target, held } = phoneTarget({ x, y, z }, [0, 0, 0], phoneAt, drive.scale, axes);
    const tool = base.turn && phoneToolTurn(base.turn, turnMatrix(phoneTurn), turnMatrix([0, 0, 0]), axes);
    const sent = tool ? { ...target, turn: tool.turn } : target;
    r.position = target;
    deps.moved();
    const sample = recordingTarget(sent, drive.frame, [180, 0, 0]);
    view = { ...view, drive: { ...d, moving: true, atEdge: held, atTurnEdge: !!tool?.held, target: sent, sample } };
  }

  function tell() {
    view = { ...view, drive: driveView() };
    follow();
    deps.post(structuredClone(view));
    return structuredClone(view);
  }

  return {
    get view() {
      return structuredClone(view);
    },

    async call(method: string, params: Record<string, unknown>): Promise<unknown> {
      switch (method) {
        case "phone.state":
          return tell();
        case "phone.open":
          if (view.status === "closed" || params.newCode) {
            const code = String(100000 + ((++codes * 271_829) % 900_000));
            const url = `https://phone.example/#code=${code}`;
            view = { ...closed(), squareMm: view.squareMm, status: "waiting", link: { code, links: [{ url, door: "192.168.1.20", qrSvg: QR }] } };
          }
          return tell();
        case "phone.close":
          drive = null;
          view = { ...closed(), squareMm: view.squareMm };
          return tell();
        case "phone.zero":
          view = { ...view, zero: view.pose };
          return tell();
        case "phone.sheet": {
          if (view.drive.on || view.hold) throw refused("busy", "release the phone first");
          if (params.squareMm != null) {
            if (view.teach || view.aligned) throw refused("busy", "end teaching or aligned AR first");
            if (typeof params.squareMm !== "number" || !(params.squareMm >= 2 && params.squareMm <= 200)) throw refused("invalidArgument", "check square size");
            view.squareMm = params.squareMm;
          }
          if (params.teach && view.tracking !== "sheet") throw refused("notConnected", "choose printed sheet mode");
          if (typeof params.teach === "boolean") view.teach = params.teach ? { count: 0, need: TEACH_NEED, solving: false } : null;
          return tell();
        }
        case "phone.drive": {
          if (params.on && (view.hold || view.teach)) throw refused("busy", "release the phone and finish teaching first");
          if (!deps.controlOn()) throw refused("controlDisabled", "the plugin's control switch is off");
          const device = String(params.device ?? "");
          if (!deps.robot(device)) throw refused("notFound", `no device ${device}`);
          const scale = typeof params.scale === "number" ? Math.min(1, Math.max(0.05, params.scale)) : 0.5;
          const feed = typeof params.feed === "number" ? Math.min(300, Math.max(1, params.feed)) : 50;
          const frame = deps.robot(device)?.frames?.find((f) => f.name === params.frame) ?? null;
          if (params.frame && (!frame || !frameAxes(frame) || (view.tracking !== "sheet" && !view.aligned))) throw refused("invalidArgument", "check the sheet frame");
          const turn = params.turn === 90 || params.turn === 180 || params.turn === 270 ? params.turn : 0;
          if (frame && turn) throw refused("invalidArgument", "choose a frame without a manual turn");
          drive = { frame, turn, device, on: params.on === true, scale, feed, turnTool: params.turnTool === true };
          return tell();
        }
        case "phone.stopDrive":
          drive = null;
          base = null;
          view = { ...view, drive: closed().drive };
          return tell();
      }
      throw refused("invalidArgument", `unknown call ${method}`);
    },

    /** `dxDev.phone(change)`: the pretend phone joins, moves, holds its buttons. */
    set(change: PhoneChange): PhoneView {
      if (change.connected === true) {
        if (view.status === "closed") throw new Error("the page has not opened a link: it calls app.phone.open() first");
        view = { ...view, status: "connected", phone: { name: "Stand-in phone" }, tracking: "ar", seen: true, rate: 30 };
      } else if (change.connected === false) {
        view = { ...view, status: "waiting", phone: null, tracking: null, aligned: false, camera: null, teach: null, seen: false, hold: false, spray: false, pose: null, rate: 0 };
      }
      if (view.status === "connected") {
        if (change.tracking) {
          view.tracking = change.tracking;
          view.camera = change.tracking === "sheet" ? "guessed" : null;
        }
        if (change.aligned != null) view.aligned = change.aligned;
        if (view.teach && change.at && ++view.teach.count >= view.teach.need) {
          view.teach = null;
          view.camera = "taught";
        }
        if (change.seen !== undefined) view = { ...view, seen: change.seen };
        if (change.at) phoneAt = change.at;
        if (change.turn) phoneTurn = change.turn;
        const spray = change.spray ?? (change.hold === false ? false : view.spray);
        const hold = (change.hold ?? view.hold) || spray;
        if (!hold) {
          phoneAt = [0, 0, 0];
          phoneTurn = [0, 0, 0];
        }
        view = {
          ...view,
          hold,
          spray: !!drive && spray,
          pose: { position: phoneAt, rotation: [[1, 0, 0], [0, -1, 0], [0, 0, -1]] },
        };
      }
      return tell();
    },

    /** The page was closed or loaded again: its drive ends (the link stays, as in the app). */
    pageClosed() {
      drive = null;
      base = null;
      view = { ...view, drive: closed().drive };
    },

    /** The control switch changed: the page is told, the drive stops while it is off. */
    controlChanged() {
      if (drive) tell();
    },
  };
}
