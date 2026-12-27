// Mock backend slice: a phone tracked in space (stage 39). A link with a made-up address
// and a QR-like picture, no phone ever connects, and taught cameras kept in memory.
// OWNER: ui-phone.
import { spec } from "../../../shared/vision/boards";
import type { PhoneCamera, PhonePose } from "../types";
import { delay, fail, type PhoneApi } from "./state";

const PAGE = "https://trungdoanhong.github.io/DeltaXSoftwarePro/phone/";
let cameras: PhoneCamera[] = [];

/** A picture that looks like a QR code (it is not one: the mock has no encoder). */
export function fakeQr(text: string): string {
  let seed = 0;
  for (const c of text) seed = (seed * 31 + c.charCodeAt(0)) >>> 0;
  const n = 29;
  let d = "";
  const finder = (r: number, c: number) => {
    const inside = (r0: number, c0: number) => r >= r0 && r < r0 + 7 && c >= c0 && c < c0 + 7;
    const ring = (r0: number, c0: number) => {
      const y = r - r0, x = c - c0;
      return x === 0 || y === 0 || x === 6 || y === 6 || (x >= 2 && x <= 4 && y >= 2 && y <= 4);
    };
    if (inside(0, 0)) return ring(0, 0);
    if (inside(0, n - 7)) return ring(0, n - 7);
    if (inside(n - 7, 0)) return ring(n - 7, 0);
    return null;
  };
  for (let r = 0; r < n; r++) {
    for (let c = 0; c < n; c++) {
      seed = (seed * 1103515245 + 12345) >>> 0;
      const f = finder(r, c);
      if (f === null ? (seed >>> 16) % 2 === 0 : f) d += `M${c + 4} ${r + 4}h1v1h-1z`;
    }
  }
  const side = n + 8;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${side} ${side}" shape-rendering="crispEdges"><rect width="${side}" height="${side}" fill="#fff"/><path fill="#000" d="${d}"/></svg>`;
}

export const phoneMock: PhoneApi = {
  async phoneLinkOpen() {
    await delay(60);
    const code = Math.random().toString(36).slice(2, 12).padEnd(10, "x");
    const door = "http://192.168.1.20:8787";
    const url = `${PAGE}?app=${encodeURIComponent(door)}&code=${code}`;
    return { code, links: [{ url, door, qrSvg: fakeQr(url) }] };
  },
  async phoneLinkClose() {},
  async phoneOfferTake() {
    return null;
  },
  async phoneAnswerPut() {
    fail("notFound", "no phone offer in the mock");
  },
  async phonePose(request) {
    if (!(request.squareMm >= 2 && request.squareMm <= 200)) fail("invalidArgument", "the sheet's square must be between 2 and 200 mm");
    const none: PhonePose = {
      found: false, position: null, rotation: null, rmsPx: null, corners: 0, squares: 0,
      camera: "guessed", width: 0, height: 0, ms: 1, why: "the mock finds no sheet",
    };
    return none;
  },
  async phoneCameraTeach(request) {
    await delay(300);
    if (request.frames.length < 3) fail("invalidArgument", "the sheet was found in fewer than three pictures: show the whole sheet");
    const camera: PhoneCamera = {
      phone: request.phone, label: request.label, width: 1280, height: 720, focal: 1010,
      centre: [640, 360], k1: -0.05, k2: 0.01, rmsPx: 0.4, pictures: request.frames.length, taughtAt: Date.now(),
    };
    cameras = [...cameras.filter((c) => c.phone !== request.phone), camera];
    return camera;
  },
  async phoneCameras() {
    return cameras;
  },
  async phoneCameraForget(phone) {
    cameras = cameras.filter((c) => c.phone !== phone);
    return cameras;
  },
  async phoneSheetSvg(squareMm) {
    if (!(squareMm >= 2 && squareMm <= 200)) fail("invalidArgument", "the sheet's square must be between 2 and 200 mm");
    const side = spec.grid * squareMm + 2 * spec.margin;
    return `<svg xmlns="http://www.w3.org/2000/svg" width="${side}mm" height="${side + spec.captionHeight}mm" viewBox="0 0 ${side} ${side + spec.captionHeight}"><rect width="${side}" height="${side + spec.captionHeight}" fill="#fff"/></svg>`;
  },
};
