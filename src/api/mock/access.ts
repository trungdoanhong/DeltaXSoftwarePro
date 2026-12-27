// Mock backend slice: roles and the remote door. An engineer password kept in memory, a
// door that "opens" on made-up addresses, and paired browsers to look at.
// With `?door=remote` the mock plays a browser at the remote door: it must be paired
// (the code is 123456) and starts as an operator.
// OWNER: ui-access.
import type { Api } from "../commands";
import type { RemoteSession } from "../remote";
import type { AccessStatus, PairedDevice, RemoteStatus, Role } from "../types";
import { DEVICE_GRANTS } from "../../features/access/model";
import { fakeQr } from "./phone";
import { db, delay, emit, fail, now } from "./state";

type Slice = Pick<
  Api,
  | "accessStatus"
  | "accessUnlock"
  | "accessLock"
  | "accessSetPassword"
  | "remoteStatus"
  | "remoteSetEnabled"
  | "remoteSetPort"
  | "remoteStartPairing"
  | "remoteCancelPairing"
  | "remoteRemoveDevice"
  | "remoteSetGrants"
>;

export const MOCK_PAIRING_CODE = "123456";
const PAIRING_MS = 5 * 60 * 1000;
const PASSWORD_CHARS = { min: 6, max: 128 };

/** `?door=remote`: play a browser at the remote door. */
export const mockIsRemote =
  typeof window !== "undefined" && new URLSearchParams(window.location.search).get("door") === "remote";

let password: string | null = null;
let role: Role = mockIsRemote ? "operator" : "engineer";
let lockCount = 0;
export function engineerSession() {
  if (role !== "engineer") fail("permissionDenied", "Engineer required");
  return lockCount;
}
let paired = !mockIsRemote;
let wrong = 0;
let lockedUntil = 0;

const HOUR = 60 * 60 * 1000;
let devices: PairedDevice[] = [
  { id: "mock-phone", name: "Line 2 phone", pairedAt: now() - 30 * 24 * HOUR, lastSeen: now() - 2 * 60 * 1000, grants: [] },
  { id: "mock-laptop", name: "Office laptop", pairedAt: now() - 3 * 24 * HOUR, lastSeen: null, grants: [] },
];
let pairing: RemoteStatus["pairing"] = null;

function access(): AccessStatus {
  return {
    door: mockIsRemote ? "remote" : "local",
    role,
    hasPassword: password !== null,
    device: mockIsRemote ? "This browser" : null,
  };
}

function remote(): RemoteStatus {
  const { enabled, port } = db.settings.remote;
  if (pairing && pairing.expiresAt <= now()) pairing = null;
  return {
    enabled,
    running: enabled || mockIsRemote,
    port,
    urls: enabled || mockIsRemote ? [`http://192.168.1.20:${port}`, `http://deltax-cell.local:${port}`] : [],
    lastError: null,
    devices,
    pairing,
    headless: mockIsRemote,
  };
}

function setRemote(next: { enabled: boolean; port: number }) {
  db.settings = { ...db.settings, remote: next };
  emit({ kind: "settings", settings: db.settings });
  return remote();
}

function check(given: string): boolean {
  if (now() < lockedUntil) {
    fail("busy", `Too many wrong passwords. Try again in ${Math.ceil((lockedUntil - now()) / 1000)} s.`);
  }
  if (given === password) {
    wrong = 0;
    return true;
  }
  if (++wrong >= 5) {
    wrong = 0;
    lockedUntil = now() + 30_000;
  }
  return false;
}

function engineerOnly() {
  if (mockIsRemote && role !== "engineer") {
    fail("permissionDenied", "Only the engineer can do this. Enter the engineer password first.");
  }
}

export function atTheComputer() {
  if (mockIsRemote) fail("unsupported", "This can only be done at the computer that runs the app.");
}

export const accessMock: Slice = {
  accessStatus: async () => access(),
  accessUnlock: async (given) => {
    await delay(120); // checking a password takes a moment on purpose
    if (password === null) {
      if (mockIsRemote) {
        fail("permissionDenied", "No engineer password is set yet. Set one at the computer that runs the app first.");
      }
    } else if (!check(given)) {
      fail("permissionDenied", "That is not the engineer password.");
    }
    role = "engineer";
    return access();
  },
  accessLock: async () => {
    lockCount++;
    role = "operator";
    return access();
  },
  accessSetPassword: async (current, next) => {
    engineerOnly();
    await delay(120);
    if (password !== null && !check(current ?? "")) {
      fail("permissionDenied", "The current engineer password is wrong.");
    }
    if (next !== null) {
      const chars = [...next].length;
      if (chars < PASSWORD_CHARS.min || chars > PASSWORD_CHARS.max) {
        fail(
          "invalidArgument",
          `The engineer password must have ${PASSWORD_CHARS.min} to ${PASSWORD_CHARS.max} characters.`,
        );
      }
    }
    password = next;
    return access();
  },

  remoteStatus: async () => {
    engineerOnly();
    return remote();
  },
  remoteSetEnabled: async (enabled) => {
    atTheComputer();
    await delay(150); // the real door takes a moment to open its port
    if (!enabled) pairing = null;
    return setRemote({ ...db.settings.remote, enabled });
  },
  remoteSetPort: async (port) => {
    atTheComputer();
    if (!Number.isInteger(port) || port < 1024 || port > 65535) {
      fail("invalidArgument", "The port must be a whole number from 1024 to 65535.");
    }
    return setRemote({ ...db.settings.remote, port });
  },
  remoteStartPairing: async () => {
    engineerOnly();
    pairing = { code: MOCK_PAIRING_CODE, expiresAt: now() + PAIRING_MS, links: [] };
    pairing.links = remote().urls.map((url) => ({ url, qrSvg: fakeQr(`${url}/?pair#pair=${MOCK_PAIRING_CODE}`) }));
    return remote();
  },
  remoteCancelPairing: async () => {
    engineerOnly();
    pairing = null;
    return remote();
  },
  remoteRemoveDevice: async (id) => {
    engineerOnly();
    if (!devices.some((d) => d.id === id)) fail("notFound", "This browser is not paired.");
    devices = devices.filter((d) => d.id !== id);
    return remote();
  },
  remoteSetGrants: async (id, asked) => {
    engineerOnly();
    const grants = asked.includes("jog") ? DEVICE_GRANTS.filter((g) => asked.includes(g)) : [];
    const other = devices.find((d) => d.id !== id && d.grants.length > 0);
    if (grants.length && other) fail("conflict", `${other.name} already has extra rights: take them from it, or unpair it, first.`);
    if (!devices.some((d) => d.id === id)) fail("notFound", "This browser is not paired.");
    devices = devices.map((d) => (d.id === id ? { ...d, grants } : d));
    return remote();
  },
};

/** The pairing side of `?door=remote`. */
export const mockRemoteSession: RemoteSession = {
  hello: async () => ({ version: "mock", paired }),
  pair: async (code, name) => {
    await delay(300);
    if (code !== MOCK_PAIRING_CODE) fail("permissionDenied", "That is not the code shown at the app.");
    paired = true;
    devices = [...devices, { id: "mock-this", name: name.trim() || "Browser", pairedAt: now(), lastSeen: now(), grants: [] }];
    return access();
  },
  forget: async () => {
    paired = false;
    lockCount++;
    role = "operator";
    devices = devices.filter((d) => d.id !== "mock-this");
  },
  // `?door=remote&offline=1` shows the page as it is while the app cannot be reached.
  onLink: (listener) => {
    if (new URLSearchParams(window.location.search).get("offline") === "1") {
      setTimeout(() => listener(false), 1500);
    }
    return () => {};
  },
};
