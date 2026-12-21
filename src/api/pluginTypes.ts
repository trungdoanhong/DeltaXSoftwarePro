// Plugins: mirrors `crates/deltax-contract/src/plugins.rs` 1:1 (camelCase).
// OWNER: lead (contract). Re-exported by ./types.

import type { DetectorRun } from "./types";

/** Version of the calls a plugin page may make (`PLUGIN_SDK`). */
export const PLUGIN_SDK = 3;
/** `format` of a `.dxplugin` file. */
export const PLUGIN_FILE_FORMAT = "dxplugin/1";
/** Extension of a plugin file, without the dot. */
export const PLUGIN_FILE_EXTENSION = "dxplugin";
/** `format` of the plugin store's list (`index.json`). */
export const PLUGIN_STORE_FORMAT = "dxstore/1";

/** What a plugin may do besides drawing its own page. Each is shown before installing. */
export type PluginPermission =
  | "project.read"
  | "points.write"
  | "programs.write"
  | "programs.try"
  | "view.draw"
  | "camera.read"
  | "journal.read"
  | "devices.read"
  | "variables.read"
  | "variables.write"
  | "files"
  | "files.pick"
  | "network"
  | "phone"
  | "devices.control"
  | "helper";

/** In the order the core sorts them. */
export const PLUGIN_PERMISSIONS: readonly PluginPermission[] = [
  "project.read",
  "points.write",
  "programs.write",
  "programs.try",
  "view.draw",
  "camera.read",
  "journal.read",
  "devices.read",
  "variables.read",
  "variables.write",
  "files",
  "files.pick",
  "network",
  "phone",
  "devices.control",
  "helper",
];

/** The steps of trust: data (reads and keeps data), control (moves devices while its switch is
 *  on), helper (runs a program with the computer's full rights). */
export type PluginLevel = "data" | "control" | "helper";

export function permissionLevel(permission: PluginPermission): PluginLevel {
  return permission === "devices.control" ? "control" : permission === "helper" ? "helper" : "data";
}

export function manifestLevel(manifest: { permissions: PluginPermission[] }): PluginLevel {
  const levels = manifest.permissions.map(permissionLevel);
  return levels.includes("helper") ? "helper" : levels.includes("control") ? "control" : "data";
}

/** The plugin's page is offered under "+ Add panel" with the app's own panels. */
export interface PluginPanel {
  place?: "center" | "right" | "bottom";
}

/** A program the app starts for a plugin, outside the sealed frame. */
export interface PluginHelper {
  /** A program on the system (`python3`) or a path in its files (`bin/driver`). */
  command: string;
  /** `{port}` and `{host}` are replaced by where the app expects it to answer. */
  args?: string[];
  /** It answers the Delta X Detector API: Vision jobs may use it to find their parts. */
  finder?: boolean;
}

/** Texts by language code; `en` is always there. */
export type PluginTexts = Record<string, string>;

export interface PluginManifest {
  /** Search terms from plugin.json, independent of the current language. */
  keywords?: string[];
  /** Reverse domain name, lowercase: `com.deltaxrobot.art`. */
  id: string;
  version: string;
  sdk: number;
  name: PluginTexts;
  description: PluginTexts;
  author: string;
  homepage?: string;
  license?: string;
  /** How the names of the taught points it saves begin: `Art` for `ArtPaperA`. */
  namespace: string;
  permissions: PluginPermission[];
  /** The addresses it may reach with `network`: `https://host`, `http://host:port`. */
  network?: string[];
  /** Its page is also a panel of the workbench. */
  panel?: PluginPanel | null;
  /** A program the app starts while the plugin is on (needs `helper`). */
  helper?: PluginHelper | null;
}

/** `file`: a file the user chose, which nobody reviewed. `store`: the plugin store, reviewed. */
export type PluginSource = "file" | "store";

/** How a plugin of the store was reviewed: made by Delta X, or made by someone else and reviewed. */
export type PluginTier = "official" | "reviewed";

/** A plugin the store's list withdraws: the app turns it off and it cannot be turned on. */
export interface PluginWithdrawal {
  id: string;
  /** The versions withdrawn; none (or absent) means every version. */
  versions?: string[];
  /** Why, by language code; `en` is always there. */
  reason: PluginTexts;
}

export interface PluginInfo {
  manifest: PluginManifest;
  /** A turned-off plugin keeps its files but its page does not open. */
  enabled: boolean;
  installedAt: number;
  source: PluginSource;
  sha256: string;
  /** Bytes of its page. */
  size: number;
  /** An SVG text or a `data:image/png;base64,…` URL. */
  icon?: string;
  /** For a plugin from the store: how it was reviewed. */
  tier?: PluginTier;
  /** Withdrawn by the store: turned off, and it stays off. */
  withdrawn?: PluginWithdrawal;
  /** Bytes of its helper program's files. */
  helperSize?: number;
  /** Now: the person at the computer let it control the cell. Off whenever the app starts. */
  control?: boolean;
  /** Now: its helper program, as the app runs it. */
  helperRun?: DetectorRun | null;
}

/** A plugin file read before it is installed: what the user is asked to agree to. */
export interface PluginPreview {
  manifest: PluginManifest;
  source: PluginSource;
  sha256: string;
  size: number;
  icon?: string;
  /** The version installed now, if this plugin is installed. */
  installed?: string;
  /** Permissions this file asks for that the installed version did not have. */
  newPermissions: PluginPermission[];
  /** Network addresses this file names that the installed version did not. */
  newNetwork?: string[];
  /** For a plugin from the store: how it was reviewed. */
  tier?: PluginTier;
  /** Bytes of its helper program's files. */
  helperSize?: number;
  /** It has a helper program and comes from a file while developer mode is off. */
  needsDeveloperMode?: boolean;
}

/** A plugin offered by the store. */
export interface StorePlugin {
  manifest: PluginManifest;
  tier: PluginTier;
  /** SHA-256 of its file, hex: the file is refused unless it matches. */
  sha256: string;
  /** Bytes of its file. */
  size: number;
  icon?: string;
  /** When this version entered the store: `2026-12-08`. */
  published: string;
  /** The version installed on this computer, if any. */
  installed?: string;
  /** The store has a newer version than the one installed. */
  update: boolean;
}

/** What the store offers, as this computer last read it. */
export interface PluginStoreView {
  /** This build of the app knows the store's address and key. */
  configured: boolean;
  /** The list's number: each new list has a larger one, and an older list is refused. */
  sequence: number;
  /** When the list was last changed: `2026-12-08`. */
  updated?: string;
  /** When this computer last read it (ms since the Unix epoch). */
  checkedAt?: number;
  plugins: StorePlugin[];
  withdrawn: PluginWithdrawal[];
  /** Why the last attempt to read the list failed (the list shown is the one read before). */
  error?: string;
}

/** Where the sealed frame of a plugin gets its page: an address of the app, or the page itself. */
export type PluginFrameSource = { src: string } | { srcdoc: string };
