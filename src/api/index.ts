// Import the API from here, never from commands.ts directly. Outside Tauri (plain browser
// via `npm run dev`) the mock backend is used, so the UI can be developed, screenshotted and
// tested without the Rust core or any hardware. A page served by the app's remote door
// reaches the real core over HTTP.
// OWNER: lead (contract).
import { api as tauriApi, type Api } from "./commands";
import { gatedApi } from "./connectGate";
import { mockApi } from "./mock";
import { mockIsRemote, mockRemoteSession } from "./mock/access";
import { isRemoteDoor, remoteApi, remoteSession as doorSession, type RemoteSession } from "./remote";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
export const api: Api = gatedApi(isRemoteDoor ? remoteApi : isTauri ? tauriApi : mockApi);
/** Set when this page is a browser at the remote door: it pairs before anything else. */
export const remoteSession: RemoteSession | null = isRemoteDoor
  ? doorSession
  : !isTauri && mockIsRemote
    ? mockRemoteSession
    : null;
export type { Api, PickFileOptions } from "./commands";
export { elbotCalibration } from "./remote";
export type { RemoteSession } from "./remote";
export * from "./types";
export * from "./errors";
