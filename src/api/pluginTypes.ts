// Plugins: mirrors `crates/deltax-contract/src/plugins.rs` 1:1 (camelCase).
// OWNER: lead (contract). Re-exported by ./types.

/** Version of the calls a plugin page may make (`PLUGIN_SDK`). */
export const PLUGIN_SDK = 1;
/** `format` of a `.dxplugin` file. */
export const PLUGIN_FILE_FORMAT = "dxplugin/1";
/** Extension of a plugin file, without the dot. */
export const PLUGIN_FILE_EXTENSION = "dxplugin";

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

/** `file`: a file the user chose, which nobody reviewed. */
export type PluginSource = "file";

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
}

/** Where the sealed frame of a plugin gets its page: an address of the app, or the page itself. */
export type PluginFrameSource = { src: string } | { srcdoc: string };
