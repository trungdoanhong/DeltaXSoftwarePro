// Mock project slice: settings persistence and validation, AI-control switches, projects,
// per-project layout, legacy import. Runs in node: storage falls back to memory.
import { describe, expect, it } from "vitest";
import type { CoreEvent, Settings } from "../types";
import { emitFakeAiActivity, projectMock, setLegacyInstalled } from "./project";
import { clientConfig, makeToken, statusFrom } from "./project/mcp";
import { sanitizeSettings, settingsProblem } from "./project/settings";
import { KEYS, readJson, writeJson } from "./project/storage";
import { db, defaultSettings, subscribe } from "./state";

/** Collect the events of the next batch (the mock batches like the real shell). */
async function eventsOf(run: () => Promise<unknown>): Promise<CoreEvent[]> {
  const seen: CoreEvent[] = [];
  const off = subscribe((batch) => seen.push(...batch));
  await run();
  await new Promise((resolve) => setTimeout(resolve, 40));
  off();
  return seen;
}

async function rejection(promise: Promise<unknown>): Promise<unknown> {
  try {
    await promise;
  } catch (e) {
    return e;
  }
  throw new Error("expected the call to be rejected");
}

describe("settings", () => {
  it("saves, persists and emits; mcp stays read-only", async () => {
    const before = await projectMock.getSettings();
    const next: Settings = {
      ...before,
      language: "vi",
      theme: "dark",
      mcp: { enabled: true, allowControl: true, port: 1234 },
    };
    const events = await eventsOf(() => projectMock.setSettings(next));
    const saved = await projectMock.getSettings();
    expect(saved.language).toBe("vi");
    expect(saved.theme).toBe("dark");
    expect(saved.mcp).toEqual(before.mcp);
    expect(readJson<Settings>(KEYS.settings)?.language).toBe("vi");
    expect(events.some((e) => e.kind === "settings" && e.settings.language === "vi")).toBe(true);
    await projectMock.setSettings({ ...saved, language: "en", theme: "system" });
  });

  it("rejects values the core would refuse", async () => {
    const s = await projectMock.getSettings();
    const cases: Settings[] = [
      { ...s, safety: { ...s.safety, commandTimeoutMs: 0 } },
      { ...s, safety: { ...s.safety, motionTimeoutMs: Number.NaN } },
      { ...s, jog: { ...s.jog, steps: [] } },
      { ...s, jog: { ...s.jog, step: 7 } },
      { ...s, jog: { ...s.jog, feed: -1 } },
    ];
    for (const bad of cases) {
      expect(await rejection(projectMock.setSettings(bad))).toMatchObject({ code: "invalidArgument" });
    }
    expect(await projectMock.getSettings()).toEqual(s);
  });

  it("loads broken stored settings as defaults, field by field", () => {
    const defaults = defaultSettings();
    expect(sanitizeSettings(null, defaults)).toEqual(defaults);
    expect(sanitizeSettings("nonsense", defaults)).toEqual(defaults);
    const mixed = sanitizeSettings(
      { language: "vi", theme: "neon", safety: { requireHome: false, commandTimeoutMs: "fast" }, jog: { steps: [1, -5, 1, 10], step: 3 } },
      defaults,
    );
    expect(mixed.language).toBe("vi");
    expect(mixed.theme).toBe(defaults.theme);
    expect(mixed.safety.requireHome).toBe(false);
    expect(mixed.safety.commandTimeoutMs).toBe(defaults.safety.commandTimeoutMs);
    expect(mixed.jog.steps).toEqual([1, 10]);
    expect(mixed.jog.steps).toContain(mixed.jog.step);
    expect(settingsProblem(mixed)).toBeNull();
  });
});

describe("AI control", () => {
  it("is off by default with nothing to connect to", async () => {
    const status = await projectMock.mcpStatus();
    expect(status).toMatchObject({ enabled: false, running: false, url: null, token: null, clientConfig: null });
  });

  it("turns on with a token, an address and a client configuration", async () => {
    const events = await eventsOf(() => projectMock.mcpSetEnabled(true));
    const status = await projectMock.mcpStatus();
    expect(status.running).toBe(true);
    expect(status.token).toMatch(/^[0-9a-f]{64}$/);
    expect(status.url).toBe(`http://127.0.0.1:${status.port}/mcp`);
    // The pasted configuration starts `<app> mcp`; no secret goes into it.
    expect(status.clientConfig).not.toContain(status.token!);
    expect(JSON.parse(status.clientConfig!).mcpServers["delta-x"].args).toEqual(["mcp"]);
    expect(events.some((e) => e.kind === "mcpStatus" && e.status.enabled)).toBe(true);
    expect((await projectMock.getSettings()).mcp.enabled).toBe(true);
  });

  it("keeps control a separate switch", async () => {
    expect((await projectMock.mcpStatus()).allowControl).toBe(false);
    expect((await projectMock.mcpSetAllowControl(true)).allowControl).toBe(true);
    expect((await projectMock.mcpSetAllowControl(false)).allowControl).toBe(false);
  });

  it("changes the port and refuses bad ones", async () => {
    const status = await projectMock.mcpSetPort(40123);
    expect(status.url).toBe("http://127.0.0.1:40123/mcp");
    for (const bad of [80, 70000, 3000.5, Number.NaN]) {
      expect(await rejection(projectMock.mcpSetPort(bad))).toMatchObject({ code: "invalidArgument" });
    }
    expect((await projectMock.mcpStatus()).port).toBe(40123);
  });

  it("regenerates the token and keeps the token after off and on", async () => {
    const before = (await projectMock.mcpStatus()).token;
    const after = (await projectMock.mcpRegenerateToken()).token;
    expect(after).not.toBe(before);
    expect((await projectMock.mcpSetEnabled(false)).token).toBeNull();
    expect((await projectMock.mcpSetEnabled(true)).token).toBe(after);
    await projectMock.mcpSetEnabled(false);
  });

  it("lists read-only and control tools", async () => {
    const tools = await projectMock.mcpTools();
    expect(tools.some((t) => t.control)).toBe(true);
    expect(tools.some((t) => !t.control)).toBe(true);
    expect(new Set(tools.map((t) => t.name)).size).toBe(tools.length);
  });

  it("emits fake activity; control calls are refused while control is off", async () => {
    const events = await eventsOf(async () => void emitFakeAiActivity(8, 1));
    const activity = events.flatMap((e) => (e.kind === "mcpActivity" ? [e.activity] : []));
    expect(activity).toHaveLength(8);
    expect(activity.filter((a) => a.control).every((a) => !a.ok)).toBe(true);
  });

  it("builds status and config from stored switches", () => {
    const token = makeToken(() => 0);
    expect(token).toHaveLength(64);
    expect(statusFrom({ enabled: true, allowControl: false, port: 5000, token })).toMatchObject({
      running: true,
      url: "http://127.0.0.1:5000/mcp",
    });
    expect(statusFrom({ enabled: false, allowControl: true, port: 5000, token }).clientConfig).toBeNull();
    expect(JSON.parse(clientConfig("/x/deltax-pro")).mcpServers["delta-x"].command).toBe("/x/deltax-pro");
  });
});

describe("projects", () => {
  it("creates, renames and reopens projects, emitting `project`", async () => {
    const first = await projectMock.projectInfo();
    const events = await eventsOf(() => projectMock.newProject("  Cell A  "));
    const created = await projectMock.projectInfo();
    expect(created.name).toBe("Cell A");
    expect(created.isDefault).toBe(false);
    expect(events.some((e) => e.kind === "project" && e.project.path === created.path)).toBe(true);

    const renamed = await projectMock.renameProject("Cell B");
    expect(renamed).toMatchObject({ name: "Cell B", path: created.path });

    const recent = await projectMock.recentProjects();
    expect(recent[0]).toMatchObject({ name: "Cell B", path: created.path });
    expect(recent.some((r) => r.path === first.path)).toBe(true);

    expect((await projectMock.openProject(first.path)).name).toBe(first.name);
    expect((await projectMock.recentProjects())[0].path).toBe(first.path);
  });

  it("refuses bad names, duplicates and missing folders", async () => {
    expect(await rejection(projectMock.newProject("   "))).toMatchObject({ code: "invalidArgument" });
    expect(await rejection(projectMock.newProject("a/b"))).toMatchObject({ code: "invalidArgument" });
    expect(await rejection(projectMock.renameProject(""))).toMatchObject({ code: "invalidArgument" });
    await projectMock.newProject("Twice");
    expect(await rejection(projectMock.newProject("Twice"))).toMatchObject({ code: "conflict" });
    const missing = (await projectMock.recentProjects()).find((r) => r.missing)!;
    expect(await rejection(projectMock.openProject(missing.path))).toMatchObject({ code: "notFound" });
  });

  it("isolates taught points between new projects and restores them on reopen", async () => {
    const first = await projectMock.newProject("Training A");
    db.vars.set("Pick", { name: "Pick", persistent: true, value: { type: "number", value: 12 }, updatedAt: 0 });
    await projectMock.newProject("Training B");
    expect(db.vars.size).toBe(0);
    await projectMock.openProject(first.path);
    expect(db.vars.get("Pick")?.value).toEqual({ type: "number", value: 12 });
  });

  it("keeps one layout per project", async () => {
    const a = await projectMock.newProject("Layout A");
    expect(await projectMock.getLayout()).toBeNull();
    await projectMock.setLayout({ v: 1, mark: "a" });
    const b = await projectMock.newProject("Layout B");
    expect(await projectMock.getLayout()).toBeNull();
    await projectMock.setLayout({ v: 1, mark: "b" });
    await projectMock.openProject(a.path);
    expect(await projectMock.getLayout()).toEqual({ v: 1, mark: "a" });
    await projectMock.openProject(b.path);
    expect(await projectMock.getLayout()).toEqual({ v: 1, mark: "b" });
    expect(db.layout).toEqual({ v: 1, mark: "b" });
  });

  it("hands back whatever blob was stored (checking it is the UI's job)", async () => {
    const p = await projectMock.newProject("Corrupt");
    writeJson(KEYS.layout(p.path), "{not json");
    expect(await projectMock.getLayout()).toBe("{not json");
  });
});

describe("legacy import", () => {
  it("finds the old installation with two projects", async () => {
    const scan = await projectMock.importLegacyScan();
    expect(scan.found).toBe(true);
    expect(scan.path).toMatch(/settings\.ini$/);
    expect(scan.projects).toHaveLength(2);
    expect(scan.projects[0].devices.length).toBeGreaterThan(0);
  });

  it("reports nothing when the old app was never installed, unless a file is chosen", async () => {
    setLegacyInstalled(false);
    expect(await projectMock.importLegacyScan()).toMatchObject({ found: false, path: null, projects: [] });
    const picked = await projectMock.importLegacyScan("/somewhere/settings.ini");
    expect(picked).toMatchObject({ found: true, path: "/somewhere/settings.ini" });
    setLegacyInstalled(true);
  });

  it("imports into a new open project and says what was skipped", async () => {
    const scan = await projectMock.importLegacyScan();
    const events = await eventsOf(() =>
      projectMock.importLegacy({
        path: scan.path,
        project: scan.projects[0].name,
        programFiles: ["/old/pick.gcode", "/old/notes.docx"],
      }),
    );
    const open = await projectMock.projectInfo();
    expect(open.name).toBe(scan.projects[0].name);
    expect(events.some((e) => e.kind === "project" && e.project.path === open.path)).toBe(true);

    const again = await projectMock.importLegacy({ path: null, project: scan.projects[0].name, programFiles: ["/old/pick.gcode", "/old/notes.docx"] });
    expect(again.project.path).not.toBe(open.path);
    expect(again.imported.some((i) => i.kind === "device")).toBe(true);
    expect(again.imported.some((i) => i.kind === "program" && i.name === "pick.gcode")).toBe(true);
    expect(again.skipped.some((i) => i.kind === "program" && i.name === "notes.docx")).toBe(true);
    expect(again.skipped.length).toBeGreaterThan(1);
  });

  it("rejects an unknown legacy project", async () => {
    expect(await rejection(projectMock.importLegacy({ path: null, project: "nope", programFiles: [] }))).toMatchObject({
      code: "notFound",
    });
  });
});

describe("native helpers", () => {
  it("returns fake paths instead of opening dialogs", async () => {
    expect(await projectMock.pickFiles({ extensions: ["ini"] })).toEqual([expect.stringMatching(/settings\.ini$/)]);
    expect(await projectMock.pickFiles({ extensions: ["gcode", "gscript"], multiple: true })).toHaveLength(2);
    expect(await projectMock.pickFiles({ extensions: ["gcode"] })).toHaveLength(1);
    expect(await projectMock.pickFolder()).toMatch(/^\/mock\//);
    await expect(projectMock.revealPath("/mock/data")).resolves.toBeUndefined();
  });
});
