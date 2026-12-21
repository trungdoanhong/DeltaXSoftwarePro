// Mock backend slice: app info, settings, AI control, project, layout, legacy import,
// native helpers. OWNER: ui-workspace.
//
// Settings, the AI-control switches and one layout per project live in `localStorage`, so a
// reload behaves like restarting the app. Projects and the recent list are in memory.
// Development helpers are attached to `window.__mock` (see the bottom of this file).

import type { McpActivity, ProjectInfo, RecentProject, Settings } from "../types";
import { fileName, LEGACY_DEFAULT_PATH, legacyImportItems, legacyScan } from "./project/legacy";
import { makeToken, MOCK_TOOLS, nextFakeActivity, statusFrom, type McpStored } from "./project/mcp";
import { LIMITS, sanitizeSettings, settingsProblem } from "./project/settings";
import { KEYS, readJson, writeJson } from "./project/storage";
import { closeMockSessions } from "./devices";
import { mockPluginFiles } from "./plugins";
import { db, defaultSettings, delay, emit, fail, now, type ProjectApi } from "./state";

const PROJECTS_DIR = "/mock/Documents/Delta X Software Pro";
const DAY = 24 * 60 * 60 * 1000;

// ── settings + AI control: restored from storage when the module loads ──

function loadMcp(): McpStored {
  const defaults = defaultSettings().mcp;
  const stored = readJson<Partial<McpStored>>(KEYS.mcp) ?? {};
  const port =
    typeof stored.port === "number" && stored.port >= LIMITS.port.min && stored.port <= LIMITS.port.max
      ? stored.port
      : defaults.port;
  return {
    enabled: stored.enabled === true,
    allowControl: stored.allowControl === true,
    port,
    token: typeof stored.token === "string" ? stored.token : null,
  };
}

let mcp = loadMcp();

function applyMcp(next: McpStored) {
  mcp = next;
  writeJson(KEYS.mcp, mcp);
  db.mcp = statusFrom(mcp);
  db.settings = { ...db.settings, mcp: { enabled: mcp.enabled, allowControl: mcp.allowControl, port: mcp.port } };
  emit({ kind: "mcpStatus", status: db.mcp });
  emit({ kind: "settings", settings: db.settings });
  return db.mcp;
}

db.settings = {
  ...sanitizeSettings(readJson(KEYS.settings), defaultSettings()),
  mcp: { enabled: mcp.enabled, allowControl: mcp.allowControl, port: mcp.port },
};
db.mcp = statusFrom(mcp);

// ── projects (in memory) ──

const projects = new Map<string, ProjectInfo>([[db.project.path, db.project]]);

let recent: RecentProject[] = [
  { name: db.project.name, path: db.project.path, openedAt: now(), missing: false },
  { name: "Conveyor sorting", path: `${PROJECTS_DIR}/Conveyor sorting`, openedAt: now() - 2 * DAY, missing: false },
  { name: "Old test cell", path: "/mock/USB/Old test cell", openedAt: now() - 40 * DAY, missing: true },
];

function cleanName(name: string): string {
  const trimmed = name.trim();
  if (!trimmed) fail("invalidArgument", "the project name is empty");
  if (/[\\/:*?"<>|]/.test(trimmed)) fail("invalidArgument", "the project name contains a character folders cannot have");
  if (trimmed.length > 80) fail("invalidArgument", "the project name is longer than 80 characters");
  return trimmed;
}

// Keep the default demo points and programs out of newly created projects.
type Contents = Pick<typeof db, "devices" | "vars" | "programs" | "workers" | "cell">;
const contents = new Map<string, Contents>();

function switchTo(project: ProjectInfo): ProjectInfo {
  if (db.project.path !== project.path) {
    if (db.cell.running.length || db.cell.mode === "autoRunning") {
      fail("cellAuto", "stop the running project first");
    }
    closeMockSessions();
    const { devices, vars, programs, workers, cell } = db;
    contents.set(db.project.path, { devices, vars, programs, workers, cell });
    const next: Contents = contents.get(project.path) ?? {
      devices: new Map(), vars: new Map(), programs: new Map(), workers: new Map(),
      cell: { mode: "ready", fault: null, quarantined: [], running: [] },
    };
    Object.assign(db, next);
  }
  projects.set(project.path, project);
  db.project = project;
  db.layout = readJson(KEYS.layout(project.path));
  recent = [
    { name: project.name, path: project.path, openedAt: now(), missing: false },
    ...recent.filter((r) => r.path !== project.path),
  ].slice(0, 10);
  emit({ kind: "project", project });
  return project;
}

// ── legacy import ──

let legacyInstalled = true;

// ── native helpers: fake paths instead of dialogs, so flows can be driven by tests ──

const FAKE_FOLDERS = [`${PROJECTS_DIR}/Conveyor sorting`, `${PROJECTS_DIR}/Palletizing demo`, "/mock/Desktop/Drawing tests"];
let folderIndex = 0;
let pluginPick = 0;

export const projectMock: ProjectApi = {
  appInfo: async () => ({
    name: "Delta X Software Pro",
    version: "3.0.0-mock",
    os: "browser",
    arch: "mock",
    dataDir: "/mock/data",
    projectsDir: PROJECTS_DIR,
    debugBuild: true,
  }),
  // The browser preview has no releases to install.
  checkUpdate: async () => ({ status: "notConfigured" }),
  installUpdate: async () => {
    fail("unsupported", "updates are not set up in this build");
  },

  getSettings: async () => db.settings,
  setSettings: async (settings: Settings) => {
    const problem = settingsProblem(settings);
    if (problem) fail("invalidArgument", problem);
    // `mcp`, `line`, `remote` and `plugins` are read-only here: only their own calls change them.
    db.settings = { ...settings, mcp: db.settings.mcp, line: db.settings.line, remote: db.settings.remote, plugins: db.settings.plugins };
    writeJson(KEYS.settings, db.settings);
    emit({ kind: "settings", settings: db.settings });
    return db.settings;
  },

  mcpStatus: async () => db.mcp,
  mcpSetEnabled: async (enabled) => {
    await delay(150); // the real server takes a moment to bind its port
    return applyMcp({ ...mcp, enabled, token: mcp.token ?? (enabled ? makeToken() : null) });
  },
  mcpSetAllowControl: async (allow) => applyMcp({ ...mcp, allowControl: allow }),
  mcpSetPort: async (port) => {
    if (!Number.isInteger(port) || port < LIMITS.port.min || port > LIMITS.port.max) {
      fail("invalidArgument", `the port must be a whole number from ${LIMITS.port.min} to ${LIMITS.port.max}`);
    }
    return applyMcp({ ...mcp, port });
  },
  mcpRegenerateToken: async () => applyMcp({ ...mcp, token: makeToken() }),
  mcpTools: async () => MOCK_TOOLS,

  projectInfo: async () => db.project,
  recentProjects: async () => recent,
  newProject: async (name, parentDir) => {
    const clean = cleanName(name);
    const path = `${parentDir ?? PROJECTS_DIR}/${clean}`;
    if (projects.has(path)) fail("conflict", `a project folder named "${clean}" already exists`);
    return switchTo({ name: clean, path, isDefault: false, createdAt: now(), updatedAt: now() });
  },
  openProject: async (path) => {
    if (/\.dxproject$/i.test(path)) {
      // A project file unpacks into a new folder next to the other projects.
      const stem = cleanName(fileName(path).replace(/\.dxproject$/i, ""));
      let folder = `${PROJECTS_DIR}/${stem}`;
      for (let n = 2; projects.has(folder); n++) folder = `${PROJECTS_DIR}/${stem} (${n})`;
      return switchTo({ name: stem, path: folder, isDefault: false, createdAt: now() - 7 * DAY, updatedAt: now() });
    }
    if (recent.some((r) => r.path === path && r.missing)) fail("notFound", `the folder ${path} no longer exists`);
    const existing = projects.get(path);
    return switchTo(
      existing ?? { name: fileName(path), path, isDefault: false, createdAt: now() - 7 * DAY, updatedAt: now() },
    );
  },
  renameProject: async (name) => {
    const clean = cleanName(name);
    const project = { ...db.project, name: clean, updatedAt: now() };
    projects.set(project.path, project);
    db.project = project;
    recent = recent.map((r) => (r.path === project.path ? { ...r, name: clean } : r));
    emit({ kind: "project", project });
    return project;
  },

  exportProject: async (dest) => {
    await delay(200);
    console.info(`[mock] export ${db.project.path} to ${dest}`);
  },

  getLayout: async () => {
    db.layout = readJson(KEYS.layout(db.project.path));
    return db.layout ?? null;
  },
  setLayout: async (layout) => {
    db.layout = layout;
    writeJson(KEYS.layout(db.project.path), layout);
  },

  importLegacyScan: async (path) => {
    await delay(250);
    // A file the operator picked always "contains" the fixture projects.
    return legacyScan(path != null || legacyInstalled, path ?? LEGACY_DEFAULT_PATH);
  },
  importLegacy: async (request) => {
    await delay(500);
    const items = legacyImportItems(request.project, request.programFiles);
    if (!items) fail("notFound", `the old settings have no project named "${request.project}"`);
    let path = `${PROJECTS_DIR}/${request.project}`;
    for (let n = 2; projects.has(path); n++) path = `${PROJECTS_DIR}/${request.project} ${n}`;
    const project = switchTo({
      name: fileName(path),
      path,
      isDefault: false,
      createdAt: now(),
      updatedAt: now(),
    });
    return { project, imported: items.imported, skipped: items.skipped };
  },

  pickFiles: async (options) => {
    const extensions = options?.extensions ?? [];
    if (extensions.includes("dxproject")) return ["/mock/Downloads/Belt cell.dxproject"];
    if (extensions.includes("dxplugin")) {
      // Each pick offers the next file: the built plugins, the sample, the plugin the mock store
      // withdraws, then one that asks to control the cell.
      const files = Object.keys(mockPluginFiles());
      return [files[pluginPick++ % files.length]];
    }
    if (extensions.includes("ini")) return ["/mock/Backup/DeltaRobotSoftware/settings.ini"];
    const programs = ["/mock/Documents/Delta X programs/pick-place.gcode", "/mock/Documents/Delta X programs/palletize.gscript"];
    const wanted = extensions.length ? programs.filter((p) => extensions.some((e) => p.endsWith(`.${e}`))) : programs;
    return options?.multiple ? wanted : wanted.slice(0, 1);
  },
  pickFolder: async () => FAKE_FOLDERS[folderIndex++ % FAKE_FOLDERS.length],
  pickSaveFile: async (options) => `/mock/Desktop/${options.defaultName ?? "project"}.${options.extension}`,
  revealPath: async (path) => {
    console.info(`[mock] reveal ${path}`);
  },
  openExternal: async (url) => {
    if (typeof window !== "undefined") window.open(url, "_blank", "noopener");
  },
};

// ── development helpers ──

/** Emit `count` fake AI tool calls, one every `everyMs` (the first immediately). */
export function emitFakeAiActivity(count = 1, everyMs = 700): McpActivity[] {
  const sent: McpActivity[] = [];
  for (let i = 0; i < count; i++) {
    const activity = nextFakeActivity(now() + i * everyMs, mcp.allowControl);
    sent.push(activity);
    if (i === 0) emit({ kind: "mcpActivity", activity });
    else setTimeout(() => emit({ kind: "mcpActivity", activity: { ...activity, ts: now() } }), i * everyMs);
  }
  return sent;
}

/** Pretend the legacy app is (not) installed in its default location. */
export function setLegacyInstalled(installed: boolean) {
  legacyInstalled = installed;
}

if (typeof window !== "undefined") {
  const host = window as unknown as { __mock?: Record<string, unknown> };
  host.__mock = Object.assign(host.__mock ?? {}, {
    /** `__mock.aiActivity(5)` — fake AI tool calls for the AI chip and the activity list. */
    aiActivity: emitFakeAiActivity,
    /** `__mock.legacy(false)` — the first-run scan finds nothing. */
    legacy: setLegacyInstalled,
  });
}
