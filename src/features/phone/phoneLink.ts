// The app's side of a phone's link (roadmap stage 39). A plugin opens a link (a code
// and a QR code); the phone's page hands its WebRTC offer to the remote door, this window
// takes it, answers, and from then on the phone talks to this window directly over a data
// channel. The phone is tracked one of two ways: in AR (WebXR on the phone, no marker) it
// sends its pose itself; with the sheet it sends pictures and each goes to the core for the
// phone's pose. The pose, the phone's buttons and how fresh the pose is are kept here for
// the panel and the robot.
//
// The data channel, phone → app: JSON text messages
//   {type:"hello", phone, name}               who the phone is (its own random id)
//   {type:"frame", id, n, hold, trigger}      then `n` bytes of JPEG in binary messages
//                                             anchor:true asks for the sheet pose in the ack
//   {type:"pose", position, rotation, hold, trigger}
//                                             AR: the phone's pose (mm; rows: the camera's
//                                             axes; Z up, X where the phone pointed at start,
//                                             or in sheet coordinates when squareMm is set)
//   {type:"buttons", hold, trigger}           at once when a button changes
//   {type:"zero"}                             the phone asks for a new zero
// and app → phone:
//   {type:"ack", id, found, ms}               a picture was used: send the next one
//   {type:"state", ...PhoneSays}              what the app says on the phone's screen
// OWNER: ui-phone.
import { create } from "zustand";
import { api } from "../../api";
import type { PhoneCamera, PhoneLink, PhonePose } from "../../api/types";
import { STALE_MS, TEACH_NEED, teachesMore, type M3, type V3 } from "./motion";

export type LinkStatus = "closed" | "opening" | "waiting" | "connecting" | "connected";
/** How the phone is tracked: by itself in AR, or against the printed sheet. */
export type Tracking = "ar" | "sheet";

/** What the app tells the phone to show. */
export interface PhoneSays {
  /** The robot it would move, or null when the phone moves nothing. */
  robot: string | null;
  /** The robot follows while the phone's button is held. */
  armed: boolean;
  /** The robot is following now. */
  moving: boolean;
  /** Why the phone cannot move the robot now, in the app's language. */
  reason: string | null;
  /** Teaching the camera: pictures kept of those needed. */
  teach: { count: number; need: number } | null;
  /** The phone's displacement from its zero (mm). */
  delta: V3 | null;
  /** Show the Spray button next to Hold to move (teaching paint). */
  spray?: boolean;
}

export interface Zero {
  position: V3;
  rotation: M3;
}

export interface PhoneState {
  status: LinkStatus;
  link: PhoneLink | null;
  error: string | null;
  phone: { id: string; name: string } | null;
  pose: PhonePose | null;
  /** How the phone is tracked, once it has said. */
  source: Tracking | null;
  /** The AR camera pose is already in the printed sheet's frame. */
  aligned: boolean;
  /** The newest pose that found the phone (performance.now() ms). */
  foundAt: number;
  /** The phone was seen within STALE_MS. */
  tracking: boolean;
  /** Pictures a second over the last two seconds. */
  rate: number;
  hold: boolean;
  trigger: boolean;
  zero: Zero | null;
  /** The phone's last positions (sheet frame), for the 3D trail. */
  trail: V3[];
  squareMm: number;
  teach: { pictures: string[]; poses: Zero[] } | null;
  teaching: boolean;
  cameras: PhoneCamera[];
}

const TRAIL = 400;

export const usePhone = create<PhoneState>(() => ({
  status: "closed",
  link: null,
  error: null,
  phone: null,
  pose: null,
  source: null,
  aligned: false,
  foundAt: 0,
  tracking: false,
  rate: 0,
  hold: false,
  trigger: false,
  zero: null,
  trail: [],
  squareMm: readSquare(),
  teach: null,
  teaching: false,
  cameras: [],
}));

function readSquare(): number {
  const v = Number(globalThis.localStorage?.getItem("deltax.phone.squareMm"));
  return v >= 2 && v <= 200 ? v : 24;
}

let pc: RTCPeerConnection | null = null;
let channel: RTCDataChannel | null = null;
let poll: ReturnType<typeof setInterval> | null = null;
let ticker: ReturnType<typeof setInterval> | null = null;
let lastOffer = 0;
let polling = false;
/** The picture being received: its header and the bytes so far. */
let incoming: { anchor: boolean; id: number; n: number; parts: Uint8Array[]; got: number } | null = null;
let busy = false;
const seen: number[] = [];

// Expire tracking from the last good pose, independently of the rate display.
// A returning pose may beat a delayed timeout when the window was busy.
let expiry: ReturnType<typeof setTimeout> | null = null;
function set(part: Partial<PhoneState>) {
  if (part.tracking != null) {
    if (expiry != null) clearTimeout(expiry);
    expiry = null;
    if (part.tracking && part.foundAt != null) {
      const prev = usePhone.getState();
      if (prev.tracking && part.foundAt - prev.foundAt >= STALE_MS) usePhone.setState({ tracking: false });
      expiry = setTimeout(() => set({ tracking: false }), STALE_MS);
    }
  }
  usePhone.setState(part);
}

function message(e: unknown): string {
  if (e && typeof e === "object" && "message" in e) return String((e as { message: unknown }).message);
  return String(e);
}

export const phoneLink = {
  /** Open a link (a new code) and wait for a phone. */
  async open() {
    set({ status: "opening", error: null });
    try {
      const link = await api.phoneLinkOpen();
      // Each new code starts the core's offer numbers at one again.
      lastOffer = 0;
      set({ link, status: pc && channel?.readyState === "open" ? "connected" : "waiting" });
      void api.phoneCameras().then((cameras) => set({ cameras }), () => {});
      startPolling();
    } catch (e) {
      set({ status: "closed", error: message(e) });
    }
  },

  /** Close the link and drop the phone. */
  close() {
    stopPolling();
    hangUp();
    void api.phoneLinkClose().catch(() => {});
    set({ status: "closed", link: null, phone: null, pose: null, source: null, tracking: false, hold: false, trigger: false, teach: null });
  },

  /** Drop the phone but keep waiting for one. */
  disconnect() {
    hangUp();
    set({ status: usePhone.getState().link ? "waiting" : "closed", phone: null, source: null, tracking: false, hold: false, trigger: false });
  },

  setZero() {
    const p = usePhone.getState().pose;
    if (p?.found && p.position && p.rotation) set({ zero: { position: p.position, rotation: p.rotation }, trail: [] });
  },

  setSquare(mm: number) {
    globalThis.localStorage?.setItem("deltax.phone.squareMm", String(mm));
    set({ squareMm: mm, pose: null, tracking: false, foundAt: 0, zero: null, trail: [] });
  },

  teachStart() {
    set({ error: null, teach: { pictures: [], poses: [] } });
    teachProgress();
  },

  teachCancel() {
    set({ teach: null, teaching: false });
    teachProgress();
  },

  async forgetCamera(phone: string) {
    const cameras = await api.phoneCameraForget(phone);
    set({ cameras });
  },

  /** Tell the phone what to show. */
  say(says: PhoneSays) {
    send({ type: "state", ...says });
  },
};

function send(value: unknown) {
  if (channel?.readyState === "open") {
    try {
      channel.send(JSON.stringify(value));
    } catch {
      // The channel is closing: its close event follows.
    }
  }
}

// A drive need not be set up for the phone to show teaching progress.
function teachProgress() {
  const { teach } = usePhone.getState();
  send({ type: "teach", teach: teach ? { count: teach.pictures.length, need: TEACH_NEED } : null });
}

function startPolling() {
  if (poll) return;
  poll = setInterval(() => {
    if (polling) return;
    polling = true;
    const link = usePhone.getState().link;
    api
      .phoneOfferTake(lastOffer)
      .then((offer) => {
        if (offer && link && usePhone.getState().link === link) {
          lastOffer = offer.id;
          void answer(offer.id, offer.sdp);
        }
      })
      .catch(() => {})
      .finally(() => {
        polling = false;
      });
  }, 600);
  ticker ??= setInterval(tick, 50);
}

function stopPolling() {
  if (poll) clearInterval(poll);
  poll = null;
  if (ticker) clearInterval(ticker);
  ticker = null;
}

/** Update the rate display, including when pictures stop coming. */
function tick() {
  const s = usePhone.getState();
  const now = performance.now();
  while (seen.length && now - seen[0] > 2000) seen.shift();
  const rate = seen.length / 2;
  if (Math.abs(rate - s.rate) >= 0.5) set({ rate });
}

function hangUp() {
  seen.length = 0;
  set({ source: null, aligned: false, phone: null, pose: null, zero: null, trail: [], foundAt: 0,
    tracking: false, rate: 0, hold: false, trigger: false, teach: null, teaching: false });
  incoming = null;
  busy = false;
  const old = pc;
  pc = null;
  channel = null;
  try {
    old?.close();
  } catch {
    // Already closed.
  }
}

/** Wait until the candidates are gathered (no trickle: the door passes one answer). */
function gathered(peer: RTCPeerConnection, ms: number): Promise<void> {
  if (peer.iceGatheringState === "complete") return Promise.resolve();
  return new Promise((done) => {
    const timer = setTimeout(done, ms);
    peer.addEventListener("icegatheringstatechange", () => {
      if (peer.iceGatheringState === "complete") {
        clearTimeout(timer);
        done();
      }
    });
  });
}

async function answer(id: number, sdp: string) {
  // A newer phone (or the same one after it slept) takes over.
  hangUp();
  set({ status: "connecting", error: null });
  const peer = new RTCPeerConnection({ iceServers: [] });
  pc = peer;
  peer.ondatachannel = (e) => {
    if (pc !== peer) return;
    const ch = e.channel;
    ch.binaryType = "arraybuffer";
    channel = ch;
    ch.onopen = () => {
      if (pc === peer) set({ status: "connected", zero: null, trail: [] });
    };
    ch.onclose = () => {
      if (pc === peer) phoneLink.disconnect();
    };
    ch.onmessage = (m) => {
      if (pc === peer) void received(m.data);
    };
  };
  peer.onconnectionstatechange = () => {
    if (pc !== peer) return;
    if (["disconnected", "failed", "closed"].includes(peer.connectionState)) phoneLink.disconnect();
  };
  try {
    await peer.setRemoteDescription({ type: "offer", sdp });
    await peer.setLocalDescription(await peer.createAnswer());
    await gathered(peer, 3000);
    if (pc !== peer) return;
    await api.phoneAnswerPut(id, peer.localDescription?.sdp ?? "");
  } catch (e) {
    if (pc !== peer) return;
    hangUp();
    set({ status: "waiting", error: message(e) });
  }
}

async function received(data: unknown) {
  if (typeof data === "string") {
    let m: Record<string, unknown>;
    try {
      m = JSON.parse(data) as Record<string, unknown>;
    } catch {
      return;
    }
    switch (m.type) {
      case "hello":
        set({
          phone: { id: String(m.phone ?? "phone").slice(0, 100), name: String(m.name ?? "Phone").slice(0, 60) },
        });
        break;
      case "reset":
        set({ source: null, aligned: false, hold: false, trigger: false, pose: null, tracking: false, foundAt: 0, zero: null, trail: [] });
        break;
      case "pose":
        arPose(m);
        break;
      case "frame":
        // Registration pictures never enter the drive or the camera teaching set.
        if (!m.anchor) {
          if (usePhone.getState().source !== "sheet") set({ source: "sheet", aligned: false, pose: null, tracking: false, foundAt: 0, zero: null, trail: [] });
          buttons(m);
        }
        incoming = { anchor: m.anchor === true, id: Number(m.id) || 0, n: Math.min(Number(m.n) || 0, 4 << 20), parts: [], got: 0 };
        break;
      case "buttons":
        buttons(m);
        break;
      case "zero":
        phoneLink.setZero();
        break;
    }
    return;
  }
  if (!(data instanceof ArrayBuffer) || !incoming) return;
  incoming.parts.push(new Uint8Array(data));
  incoming.got += data.byteLength;
  if (incoming.got < incoming.n) return;
  const picture = incoming;
  incoming = null;
  await locate(picture.id, picture.parts, picture.anchor);
}

const isV3 = (v: unknown): v is V3 => Array.isArray(v) && v.length === 3 && v.every((n) => typeof n === "number" && Number.isFinite(n));

/** A pose the phone found itself in AR. */
function arPose(m: Record<string, unknown>) {
  const { position, rotation } = m;
  if (!isV3(position) || !Array.isArray(rotation) || rotation.length !== 3 || !rotation.every(isV3)) return;
  const now = usePhone.getState();
  const aligned = m.squareMm != null;
  if (aligned && m.squareMm !== now.squareMm) {
    set({ aligned: false, tracking: false, pose: null, foundAt: 0, hold: false, trigger: false });
    return;
  }
  const fresh = now.source !== "ar" || aligned !== now.aligned;
  const pose: PhonePose = {
    found: true,
    position,
    rotation: rotation as M3,
    rmsPx: null,
    corners: 0,
    squares: 0,
    camera: "guessed",
    width: 0,
    height: 0,
    ms: 0,
    why: null,
  };
  seen.push(performance.now());
  const trail = fresh ? [] : now.trail;
  set({
    source: "ar",
    aligned,
    hold: m.hold === true,
    trigger: m.trigger === true,
    pose,
    foundAt: performance.now(),
    tracking: true,
    trail: [...trail.slice(-(TRAIL - 1)), position],
    zero: fresh || !now.zero ? { position, rotation: rotation as M3 } : now.zero,
    teach: null,
  });
}

function buttons(m: Record<string, unknown>) {
  const hold = m.hold === true;
  const trigger = m.trigger === true;
  const s = usePhone.getState();
  if (hold !== s.hold || trigger !== s.trigger) set({ hold, trigger });
}

function base64(parts: Uint8Array[]): string {
  let text = "";
  for (const part of parts) {
    for (let i = 0; i < part.length; i += 0x8000) {
      text += String.fromCharCode(...part.subarray(i, i + 0x8000));
    }
  }
  return btoa(text);
}

async function locate(id: number, parts: Uint8Array[], anchor: boolean) {
  const peer = channel;
  if (busy) return;
  busy = true;
  const s = usePhone.getState();
  const frame = base64(parts);
  try {
    const pose = await api.phonePose({ phone: s.phone?.id ?? "phone", frame, squareMm: s.squareMm });
    if (channel !== peer || s.squareMm !== usePhone.getState().squareMm) return;
    if (anchor) {
      send({ type: "ack", id, found: pose.found, ms: Math.round(pose.ms),
        anchor: pose.found ? { position: pose.position, rotation: pose.rotation, squareMm: s.squareMm } : null });
      return;
    }
    if (usePhone.getState().source !== "sheet") return;
    seen.push(performance.now());
    const update: Partial<PhoneState> = { pose };
    if (pose.found && pose.position && pose.rotation) {
      const now = usePhone.getState();
      update.foundAt = performance.now();
      update.tracking = true;
      update.trail = [...now.trail.slice(-(TRAIL - 1)), pose.position];
      if (!now.zero) update.zero = { position: pose.position, rotation: pose.rotation };
      const at: Zero = { position: pose.position, rotation: pose.rotation };
      if (now.teach && !now.teaching && now.teach.pictures.length < TEACH_NEED && teachesMore(now.teach.poses, at)) {
        update.teach = { pictures: [...now.teach.pictures, frame], poses: [...now.teach.poses, at] };
      }
    }
    set(update);
    if (update.teach) teachProgress();
    send({ type: "ack", id, found: pose.found, ms: Math.round(pose.ms) });
    const t = usePhone.getState().teach;
    if (t && !usePhone.getState().teaching && t.pictures.length >= TEACH_NEED) void teach();
  } catch (e) {
    if (channel !== peer) return;
    send({ type: "ack", id, found: false, ms: 0 });
    set({ error: message(e) });
  } finally {
    if (channel === peer) busy = false;
  }
}

async function teach() {
  const s = usePhone.getState();
  if (!s.teach) return;
  set({ teaching: true });
  try {
    const camera = await api.phoneCameraTeach({
      phone: s.phone?.id ?? "phone",
      label: s.phone?.name ?? "Phone",
      frames: s.teach.pictures,
      squareMm: s.squareMm,
    });
    const cameras = await api.phoneCameras();
    if (s.teach !== usePhone.getState().teach) return;
    set({ cameras, teach: null, teaching: false, zero: null, trail: [], error: null, pose: null, tracking: false, foundAt: 0 });
    phoneTaught?.(camera);
  } catch (e) {
    if (s.teach === usePhone.getState().teach) set({ teach: null, teaching: false, error: message(e) });
  } finally {
    teachProgress();
  }
}

/** Told when a camera was taught (the panel shows a note). */
let phoneTaught: ((camera: PhoneCamera) => void) | null = null;
export function onTaught(handler: ((camera: PhoneCamera) => void) | null) {
  phoneTaught = handler;
}
