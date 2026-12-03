// Import the API from here, never from commands.ts directly. Outside Tauri (plain browser
// via `npm run dev`) the mock backend is used, so the UI can be developed, screenshotted and
// tested without the Rust core or any hardware.
// OWNER: lead (contract).
import { api as tauriApi, type Api } from "./commands";
import { gatedApi } from "./connectGate";
import { mockApi } from "./mock";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
export const api: Api = gatedApi(isTauri ? tauriApi : mockApi);
export type { Api, PickFileOptions } from "./commands";
export * from "./types";
export * from "./errors";
