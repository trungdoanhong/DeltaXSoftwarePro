// The API through the remote door: the same interface in the browser of a phone or laptop
// on the cell's network. Calls go to `POST /api/call`, events come as server-sent events.
// Browsers pair once or use an explicitly enabled LAN Operator session.
// Engineer access still requires the password.
// OWNER: lead (contract).
import { makeApi, type Api, type Invoke } from "./commands";
import type { AccessStatus, ApiError, CommandRecord, CoreEvent, DeviceId } from "./types";

/** The door marks the page it serves; everywhere else this is false. */
export const isRemoteDoor =
  typeof document !== "undefined" &&
  document.querySelector('meta[name="deltax-door"]')?.getAttribute("content") === "remote";

/** What a browser at the remote door does before and beside the API. */
export interface RemoteSession {
  /** Is the app there, and is this browser paired with it? */
  hello(): Promise<{ version: string; paired: boolean; directOperator?: boolean }>;
  /** Pair with the code shown at the app. Rejects with `permissionDenied` when it is wrong. */
  pair(code: string, name: string): Promise<AccessStatus>;
  /** Unpair this browser. */
  forget(): Promise<void>;
  /** Told whenever the live connection to the app is lost or back. Returns how to stop. */
  onLink(listener: (connected: boolean) => void): () => void;
}

const UNREACHABLE = "The app cannot be reached. Check that this device is on the cell's network.";
const ONLY_AT_THE_COMPUTER = "This can only be done at the computer that runs the app.";

function fail(code: ApiError["code"], message: string): never {
  const error: ApiError = { code, message };
  throw error;
}

let lostPairing = false;

/** This browser is not paired any more (unpaired at the app): start over at the pairing screen. */
function onUnpaired() {
  if (lostPairing) return;
  lostPairing = true;
  window.location.reload();
}

async function request<T>(path: string, body?: unknown, whenUnpaired?: () => void): Promise<T> {
  let response: Response;
  try {
    response = await fetch(path, {
      method: body === undefined ? "GET" : "POST",
      headers: body === undefined ? undefined : { "Content-Type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
      credentials: "same-origin",
      cache: "no-store",
    });
  } catch {
    fail("disconnected", UNREACHABLE);
  }
  let value: unknown = null;
  try {
    const text = await response.text();
    value = text ? JSON.parse(text) : null;
  } catch {
    fail("internal", `The app answered something unreadable (${response.status}).`);
  }
  if (response.ok) return value as T;
  if (response.status === 401) whenUnpaired?.();
  const error = value as Partial<ApiError> | null;
  if (error && typeof error.code === "string" && typeof error.message === "string") throw error;
  return fail("internal", `The app refused the call (${response.status}).`);
}

const invoke: Invoke = (name, args) => request("/api/call", { name, args: args ?? {} }, onUnpaired);

/** A review belongs to the paired browser. It cannot authorize arbitrary console text. */
export const elbotCalibration = isRemoteDoor ? {
  reviewOutputMode: (device: DeviceId, mode: "pnp" | "npn") =>
    invoke<string>("review_elbot_output_mode", { device, mode }),
  setOutputMode: (device: DeviceId, mode: "pnp" | "npn", nonce: string) =>
    invoke<CommandRecord>("set_elbot_output_mode", { device, mode, nonce, confirmed: true }),
  reviewDrive: (device: DeviceId, fault: string) =>
    invoke<string>("review_elbot_drive_reset", { device, fault }),
  resetDrive: (device: DeviceId, nonce: string) =>
    invoke<CommandRecord>("reset_elbot_drive", { device, nonce, confirmed: true }),
} : null;

const linkListeners = new Set<(connected: boolean) => void>();
let linked = true;

function setLinked(connected: boolean) {
  if (linked === connected) return;
  linked = connected;
  for (const listener of linkListeners) listener(connected);
}

/** How often a browser whose event stream ended for good asks whether the app is back. */
const RETRY_MS = 3000;

/**
 * The browser gave up on the event stream. Unpaired: start over at the pairing screen. Else
 * wait for the app and load the page again, which brings the whole state.
 */
function waitForTheApp() {
  const ask = () => {
    remoteSession
      .hello()
      .then((hello) => {
        if (!hello.paired && !hello.directOperator) onUnpaired();
        else window.location.reload();
      })
      .catch(() => setTimeout(ask, RETRY_MS));
  };
  ask();
}

async function subscribeEvents(onBatch: (batch: CoreEvent[]) => void): Promise<() => void> {
  return new Promise((resolve, reject) => {
    const source = new EventSource("/api/events");
    let opened = false;
    const close = () => source.close();
    source.onmessage = (message) => {
      setLinked(true);
      // The first message says the stream is open; after a lost connection it carries the
      // current state in place of what was missed.
      if (!opened) {
        opened = true;
        resolve(close);
      }
      try {
        const batch = JSON.parse(message.data) as CoreEvent[];
        if (batch.length) onBatch(batch);
      } catch {
        // A cut-off message: the next one (or the reconnect) brings the state again.
      }
    };
    source.onerror = () => {
      if (!opened) {
        if (source.readyState === EventSource.CLOSED) {
          reject({ code: "disconnected", message: UNREACHABLE } satisfies ApiError);
        }
        return;
      }
      // What is on the screen may be out of date from here on.
      setLinked(false);
      // The browser reconnects by itself while it can. When it gave up, the door refused
      // this browser or was away for too long.
      if (source.readyState === EventSource.CLOSED) waitForTheApp();
    };
  });
}

const atTheComputer = async (): Promise<never> => fail("unsupported", ONLY_AT_THE_COMPUTER);

export const remoteApi: Api = makeApi({
  invoke,
  subscribeEvents,
  native: {
    // File dialogs open on the computer that runs the app, not in this browser.
    pickFiles: atTheComputer,
    pickFolder: atTheComputer,
    pickSaveFile: atTheComputer,
    revealPath: atTheComputer,
    // Plugins run only in the app's own window.
    pluginFrame: atTheComputer,
    openExternal: async (url) => {
      window.open(url, "_blank", "noopener,noreferrer");
    },
  },
});

export const remoteSession: RemoteSession = {
  async hello() {
    const info = await request<{ version: string; paired: boolean; lanOperator?: boolean }>("/api/hello");
    if (!info.paired && info.lanOperator && !new URLSearchParams(location.search).has("pair")) {
      await request("/api/lan-operator", {});
      return { ...info, directOperator: true };
    }
    return info;
  },
  pair: (code, name) => request("/api/pair", { code, name }),
  forget: async () => {
    await request("/api/forget", {});
  },
  onLink: (listener) => {
    linkListeners.add(listener);
    return () => linkListeners.delete(listener);
  },
};
