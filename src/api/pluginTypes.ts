// Plugins: mirrors `crates/deltax-contract/src/plugins.rs` 1:1 (camelCase).
// OWNER: lead (contract). Re-exported by ./types.

/** Version of the calls a plugin page may make (`PLUGIN_SDK`). */
export const PLUGIN_SDK = 1;
/** `format` of a `.dxplugin` file. */
export const PLUGIN_FILE_FORMAT = "dxplugin/1";
/** Extension of a plugin file, without the dot. */
export const PLUGIN_FILE_EXTENSION = "dxplugin";
/** `format` of the plugin store's list (`index.json`). */
export const PLUGIN_STORE_FORMAT = "dxstore/1";

/** What a plugin may do besides drawing its own page. Each is shown before installing. */
export type PluginPermission = "project.read" | "points.write" | "programs.write";

export const PLUGIN_PERMISSIONS: readonly PluginPermission[] = ["project.read", "points.write", "programs.write"];

/** Texts by language code; `en` is always there. */
export type PluginTexts = Record<string, string>;

export interface PluginManifest {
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
  /** For a plugin from the store: how it was reviewed. */
  tier?: PluginTier;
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
