// Key-value persistence for the mock backend: `localStorage` in a browser, a plain Map
// anywhere else (unit tests run in node). Never throws.
// OWNER: ui-workspace.

const memory = new Map<string, string>();

function browserStore(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null; // storage disabled (private mode, sandboxed frame)
  }
}

/** The text stored under `key`, also when it is damaged. */
export function readRaw(key: string): string | null {
  return browserStore()?.getItem(key) ?? memory.get(key) ?? null;
}

export function readJson<T>(key: string): T | null {
  try {
    const raw = readRaw(key);
    return raw == null ? null : (JSON.parse(raw) as T);
  } catch {
    return null; // corrupt entry: behave as if nothing was stored
  }
}

export function writeJson(key: string, value: unknown): void {
  const raw = JSON.stringify(value);
  memory.set(key, raw);
  try {
    browserStore()?.setItem(key, raw);
  } catch {
    // quota or disabled storage: the in-memory copy still serves this session
  }
}

export function removeKey(key: string): void {
  memory.delete(key);
  try {
    browserStore()?.removeItem(key);
  } catch {
    // ignore
  }
}

export const KEYS = {
  settings: "dxsp.mock.settings",
  mcp: "dxsp.mock.mcp",
  layout: (projectPath: string) => `dxsp.mock.layout:${projectPath}`,
};
