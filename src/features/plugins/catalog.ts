// Single event subscription and cache for the local plugin list. The remote
// door has a separate set of bundled samples and never reads installed plugins.
import { useEffect, useMemo } from "react";
import { create } from "zustand";
import { api, type PluginInfo, type PluginStoreView } from "../../api";
import { isRemoteDoor } from "../../api/remote";
import { onCoreEvent } from "../../store/events";
import { openPanel } from "../../workspace/panels";
import { useAccess } from "../access/accessStore";
import { localText } from "./bridge";
import { previews } from "./remotePreview";

interface PluginsState {
  list: PluginInfo[] | null;
  failed: string | null;
}

const usePlugins = create<PluginsState>(() => ({ list: null, failed: null }));

function message(e: unknown): string {
  return typeof (e as Error)?.message === "string" ? (e as Error).message : String(e);
}

let subscribers = 0;
let unsubscribe: (() => void) | undefined;
let revision = 0;

export async function refreshPlugins() {
  if (isRemoteDoor) return;
  const current = ++revision;
  try {
    const list = await api.pluginList();
    if (current === revision) usePlugins.setState({ list, failed: null });
  } catch (e) {
    if (current === revision) usePlugins.setState({ failed: message(e) });
  }
}

export function usePluginCatalog(enabled = true) {
  const catalog = usePlugins();
  useEffect(() => {
    if (!enabled || isRemoteDoor) return;
    if (++subscribers === 1) {
      unsubscribe = onCoreEvent("plugins", () => void refreshPlugins());
      void refreshPlugins();
    }
    return () => {
      if (--subscribers === 0) unsubscribe?.();
    };
  }, [enabled]);
  return catalog;
}

const empty: PluginInfo[] = [];
const samples = previews.map((p) => p.plugin);

export function useInstalledPlugins() {
  return usePluginCatalog().list ?? empty;
}

export function usePanelPlugins(enabled = true) {
  const role = useAccess((s) => s.status?.role);
  const { list } = usePluginCatalog(enabled);
  return useMemo(() => {
    if (isRemoteDoor) return role === "engineer" ? samples : empty;
    return list?.filter((p) => p.enabled && !p.withdrawn) ?? empty;
  }, [list, role]);
}

interface StoreState {
  view: PluginStoreView | null;
  reading: boolean;
  failed: string | null;
}

export const useStore = create<StoreState>(() => ({ view: null, reading: false, failed: null }));

/** Read what the store offers; with `fresh`, the store's list is read again first. */
export async function loadStore(fresh: boolean) {
  if (fresh) useStore.setState({ reading: true });
  try {
    useStore.setState({ view: await api.pluginStore(fresh), failed: null });
  } catch (e) {
    useStore.setState({ failed: message(e) });
  } finally {
    if (fresh) useStore.setState({ reading: false });
  }
}

/** Open the page of a plugin in a tab of its own. */
export function openPlugin(plugin: PluginInfo, lang: string) {
  openPanel("plugins", { plugin: plugin.manifest.id, title: localText(plugin.manifest.name, lang) }, plugin.manifest.id, plugin.manifest.panel?.place);
}
