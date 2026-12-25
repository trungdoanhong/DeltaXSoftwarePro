import { describe, expect, it, vi } from "vitest";
import { validateGScript } from "../../api/mock/programs/checker";
import type { PluginInfo } from "../../api/types";
import { paths } from "../../i18n/paths";
import { program } from "../../i18n/program";
import { drawingBox, heights, onRobot, penSpot } from "../../../plugins/art/src/compose";
import { cornersPaper, paperCorners } from "../../../plugins/art/src/paper";
import { pattern } from "../../../plugins/art/src/patterns";
import { DX, MAX_PLUGIN_POINTS, answer, localText, parseRequest, readStrokes, type Host } from "./bridge";

const translator = (lang: "en" | "vi") => (key: string, vars?: Record<string, string | number>) => {
  let text = paths[lang][key] ?? program[lang][key];
  if (text === undefined) throw new Error(`missing ${lang} text: ${key}`);
  for (const [name, value] of Object.entries(vars ?? {})) text = text.replaceAll(`{${name}}`, String(value));
  return text;
};

const plugin: PluginInfo = {
  manifest: {
    id: "com.example.test",
    version: "1.0.0",
    sdk: 1,
    name: { en: "Test" },
    description: { en: "A test" },
    author: "Tester",
    namespace: "Test",
    permissions: ["project.read"],
  },
  enabled: true,
  installedAt: 0,
  source: "file",
  sha256: "0".repeat(64),
  size: 1,
};

function host(lang: "en" | "vi" = "en", core: Host["core"] = async () => ({ ok: true })) {
  return {
    plugin,
    context: () => ({ sdk: 1, language: lang, theme: "light" as const, colors: {} }),
    core: vi.fn(core),
    t: translator(lang),
    openProgram: vi.fn(),
    stop: vi.fn(),
  };
}

const call = (method: string, params?: unknown) => ({ dx: DX, id: 7, method, params }) as const;

/** The Delta X 3 of `profiles/delta-x-3.toml`. */
const workspace = { radius: 170, zMin: -518, zMax: -300 };

/**
 * What Delta X Art asks for: Truchet tiles in two pens on an A7-ish sheet found by its three
 * corners, the far edge 1 mm higher and the right edge 0.5 mm lower, on the simulated robot.
 */
function artRequest() {
  const paper = cornersPaper({ x: -40, y: -30, z: -400 }, { x: 40, y: -30, z: -400.5 }, { x: -40, y: 30, z: -399 })!;
  const box = drawingBox(paper, 5);
  const art = onRobot(pattern({ kind: "truchet", seed: 7, detail: 1, pens: 2, width: box.width, height: box.height }), paper);
  const pen = { press: 0.5, lift: 8, drawSpeed: 40, travelSpeed: 120 };
  const h = heights(paper, pen);
  return {
    title: "Delta X Art: truchet",
    layers: art.map((strokes, i) => ({ name: ["Black", "Red"][i], strokes })),
    drawZ: h.drawZ,
    travelZ: h.travelZ,
    drawSpeed: pen.drawSpeed,
    travelSpeed: pen.travelSpeed,
    surface: h.surface,
    penChange: penSpot(paper),
    simulator: "robot0",
    from: paperCorners(paper)[0],
    workspace,
  };
}

describe("messages from a plugin page", () => {
  it("only well-formed calls are read", () => {
    expect(parseRequest({ dx: DX, id: 1, method: "project.info" })).toEqual({ dx: DX, id: 1, method: "project.info", params: undefined });
    expect(parseRequest(null)).toBeNull();
    expect(parseRequest("project.info")).toBeNull();
    expect(parseRequest({ dx: "plugin/2", id: 1, method: "project.info" })).toBeNull();
    expect(parseRequest({ dx: DX, id: "1", method: "project.info" })).toBeNull();
    expect(parseRequest({ dx: DX, id: Infinity, method: "project.info" })).toBeNull();
    expect(parseRequest({ dx: DX, id: 1, method: "x".repeat(65) })).toBeNull();
  });

  it("strokes are lists of finite points, single points dropped, with a limit", () => {
    expect(readStrokes([[[0, 0], [1, 1]], [[5, 5]]])).toEqual([[[0, 0], [1, 1]]]);
    expect(() => readStrokes("nope")).toThrow();
    expect(() => readStrokes([[[0, NaN], [1, 1]]])).toThrow();
    expect(() => readStrokes([[[0, 0], [1, 1], [2, 2]]], 2)).toThrowError(expect.objectContaining({ code: "invalidArgument" }));
    expect(MAX_PLUGIN_POINTS).toBe(48000);
  });

  it("the plugin's text in the app's language, else English", () => {
    expect(localText({ en: "Art", vi: "Vẽ" }, "vi")).toBe("Vẽ");
    expect(localText({ en: "Art" }, "vi")).toBe("Art");
  });
});

describe("answering a plugin page", () => {
  it("project calls go to the core, which decides; its refusal reaches the page as it is", async () => {
    const h = host("en", async () => {
      throw { code: "permissionDenied", message: "com.example.test may not write points" };
    });
    const reply = await answer(call("points.save", { name: "TestA" }), h);
    expect(h.core).toHaveBeenCalledWith("points.save", { name: "TestA" });
    expect(reply).toEqual({ dx: DX, id: 7, error: { code: "permissionDenied", message: "com.example.test may not write points" } });

    const ok = host();
    expect(await answer(call("project.info"), ok)).toEqual({ dx: DX, id: 7, result: { ok: true } });
    expect(ok.core).toHaveBeenCalledWith("project.info", null);
  });

  it("anything else is refused, and nothing reaches the core", async () => {
    const h = host();
    for (const method of ["devices.move", "programs.run", "__proto__", "app.settings"]) {
      const reply = await answer(call(method), h);
      expect(reply, method).toMatchObject({ error: { code: "unsupported" } });
    }
    expect(h.core).not.toHaveBeenCalled();
  });

  it("the phone's calls need phone, and driving with it also devices.control", async () => {
    const withPhone = (permissions: PluginInfo["manifest"]["permissions"]) => {
      const h = { ...host(), plugin: { ...plugin, manifest: { ...plugin.manifest, permissions } }, phone: vi.fn(async (method: string) => ({ method })) };
      return h;
    };
    const none = withPhone(["project.read"]);
    expect(await answer(call("phone.sheet"), none)).toMatchObject({ error: { code: "permissionDenied" } });
    expect(await answer(call("phone.state"), none)).toMatchObject({ error: { code: "permissionDenied" } });
    expect(none.phone).not.toHaveBeenCalled();
    const look = withPhone(["phone"]);
    expect(await answer(call("phone.state"), look)).toMatchObject({ result: { method: "phone.state" } });
    expect(await answer(call("phone.drive", { device: "robot0", on: true }), look)).toMatchObject({ error: { code: "permissionDenied" } });
    expect(look.phone).toHaveBeenCalledTimes(1);
    const drive = withPhone(["phone", "devices.control"]);
    expect(await answer(call("phone.drive", { device: "robot0", on: true }), drive)).toMatchObject({ result: { method: "phone.drive" } });
    expect(drive.phone).toHaveBeenCalledWith("phone.drive", { device: "robot0", on: true });
    // Never the core: the phone's link and drive are the window's.
    expect(drive.core).not.toHaveBeenCalled();
    // Without a phone link (the stand-in app), refused plainly.
    const { phone: _no, ...bare } = drive;
    expect(await answer(call("phone.open"), bare)).toMatchObject({ error: { code: "unsupported" } });
  });

  it("STOP, the context and opening a program are the window's own", async () => {
    const h = host("vi");
    expect(await answer(call("app.stop"), h)).toEqual({ dx: DX, id: 7, result: null });
    expect(h.stop).toHaveBeenCalledTimes(1);
    expect(await answer(call("app.context"), h)).toMatchObject({ result: { language: "vi" } });
    await answer(call("programs.open", { id: "p1" }), h);
    expect(h.openProgram).toHaveBeenCalledWith("p1");
    expect(await answer(call("programs.open", {}), h)).toMatchObject({ error: { code: "invalidArgument" } });
  });

  it("an SVG is read into strokes in millimetres, centred on 0", async () => {
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path d="M0 0 L10 0 L10 10"/></svg>';
    const reply = await answer(call("paths.parse", { fileName: "a.svg", text: svg, width: 50 }), host());
    expect(reply).toHaveProperty("result");
    const { strokes } = (reply as { result: { strokes: [number, number][][] } }).result;
    const xs = strokes.flat().map((p) => p[0]);
    expect(Math.min(...xs)).toBeCloseTo(-25, 3);
    expect(Math.max(...xs)).toBeCloseTo(25, 3);
    expect(await answer(call("paths.parse", { fileName: "a.png", text: "x" }), host())).toMatchObject({ error: { code: "unsupported" } });
  });
});

describe("the drawing program of a plugin", () => {
  async function drawn(request: Record<string, unknown>, lang: "en" | "vi" = "en") {
    const reply = await answer(call("paths.program", request), host(lang));
    if (!("result" in reply)) throw new Error(JSON.stringify(reply.error));
    return reply.result as { source: string; strokes: unknown[][]; layers: { name: string; strokes: number }[]; reach: { outside: number; height: boolean } };
  }

  it("two pens on tilted paper: one pen change between them, the height follows the paper", async () => {
    for (const lang of ["en", "vi"] as const) {
      const result = await drawn(artRequest(), lang);
      const lines = result.source.split("\n");
      expect(validateGScript(result.source).diagnostics, lang).toEqual([]);
      expect(result.layers.map((l) => l.name)).toEqual(["Black", "Red"]);
      expect(result.layers.every((l) => l.strokes > 0)).toBe(true);
      expect(result.layers[0].strokes + result.layers[1].strokes).toBe(result.strokes.length);
      // Runs as written on the simulated robot, needs the check on a real one.
      expect(lines).toContain('assert(#Checked == 1 OR #robot0.Simulated == 1, "' + translator(lang)("program.example.pick.assert") + '")');
      // One wait for the second pen, after the first pen's strokes, over the near left corner of the sheet.
      expect(lines.filter((l) => l === "#Draw_PenReady = 0")).toHaveLength(1);
      const wait = lines.indexOf("#Draw_PenReady = 0");
      expect(lines[wait - 1]).toMatch(/^G01 X-40 Y-30 F\[#Draw_TravelF\]/);
      expect(lines.slice(wait + 1, wait + 5)).toEqual([expect.stringMatching(/^logMessage\(".*Red.*#Draw_PenReady = 1/), "WHILE #Draw_PenReady == 0", "    delay(200)", "ENDWHILE"]);
      // Every pen-down follows the tilt.
      expect(lines.some((l) => /Z\[#Draw_DrawZ [+-] \d/.test(l))).toBe(true);
      expect(lines.filter((l) => l.endsWith("F[#Draw_DrawF]")).every((l) => /^G01 Z\[#Draw_DrawZ( [+-] [\d.]+)?\] F\[#Draw_DrawF\]$/.test(l))).toBe(true);
      expect(result.reach).toEqual({ outside: 0, height: false });
    }
  });

  it("bad requests are refused", async () => {
    const base = artRequest();
    const refused = async (request: Record<string, unknown>) => (await answer(call("paths.program", request), host())) as { error?: { code: string } };
    expect((await refused({ ...base, layers: [] })).error?.code).toBe("invalidArgument");
    expect((await refused({ ...base, travelZ: base.drawZ })).error?.code).toBe("invalidArgument");
    expect((await refused({ ...base, drawSpeed: 0 })).error?.code).toBe("invalidArgument");
    expect((await refused({ ...base, layers: Array.from({ length: 13 }, () => base.layers[0]) })).error?.code).toBe("invalidArgument");
    // A robot name that is not a name is left out, and then the check is needed.
    const odd = await drawn({ ...base, simulator: 'x"); G28; ("' });
    expect(odd.source).toContain('assert(#Checked == 1, "');
  });

  it("matches the saved program the core's tests run", async () => {
    // `crates/deltax-core/tests/plugins.rs` runs this file on the simulated Delta X 3. After
    // changing what the drawing program writes, regenerate it with
    //   UPDATE_FIXTURES=1 npx vitest run src/features/plugins/bridge.test.ts
    const source = (await drawn(artRequest())).source;
    const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env ?? {};
    // @ts-expect-error -- no Node type definitions in this project; this runs under vitest only
    const { readFileSync, writeFileSync } = await import("node:fs");
    const file = new URL("../../../fixtures/plugins/art-two-pens.gscript", import.meta.url);
    if (env.UPDATE_FIXTURES) {
      writeFileSync(file, source);
      return;
    }
    expect(readFileSync(file, "utf8")).toBe(source);
  });
});

describe("what a plugin shows in the 3D view", () => {
  it("is shown only after the core allowed it", async () => {
    const path = { device: "robot0", name: "Layer 1", points: [{ x: 0, y: 0, z: 0 }, { x: 1, y: 0, z: 0 }] };
    const h: Host = { ...host("en", async () => path), showPath: vi.fn(), showDryRun: vi.fn() };
    await answer({ dx: DX, id: 1, method: "view.show", params: path }, h);
    expect(h.showPath).toHaveBeenCalledWith(path);
    const report = { verdict: "completed", devices: [] };
    h.core = vi.fn(async () => report);
    await answer({ dx: DX, id: 2, method: "programs.dryRun", params: { source: "G28" } }, h);
    expect(h.showDryRun).not.toHaveBeenCalled();
    await answer({ dx: DX, id: 3, method: "programs.dryRun", params: { source: "G28", show: true, name: "Square", device: "robot0" } }, h);
    expect(h.showDryRun).toHaveBeenCalledWith(report, "Square", "robot0", null);
    const refused: Host = { ...host("en", async () => Promise.reject({ code: "permissionDenied", message: "no" })), showPath: vi.fn() };
    const reply = await answer({ dx: DX, id: 4, method: "view.show", params: path }, refused);
    expect("error" in reply && reply.error.code).toBe("permissionDenied");
    expect(refused.showPath).not.toHaveBeenCalled();
  });

  it("draws a try's scene, checked here and not sent to the core", async () => {
    const report = { verdict: "completed", devices: [] };
    const h: Host = { ...host("en", async () => report), showDryRun: vi.fn() };
    const scene = { boxes: [{ x: -1000, y: 850, z: -144, size: [1200, 800, 144], turn: 90, look: "board" }], carried: { size: [400, 300, 250] } };
    await answer({ dx: DX, id: 1, method: "programs.dryRun", params: { source: "G28", show: true, name: "Pallet", device: "robot0", scene } }, h);
    expect(h.core).toHaveBeenCalledWith("programs.dryRun", { source: "G28", show: true, name: "Pallet", device: "robot0" });
    expect(h.showDryRun).toHaveBeenCalledWith(report, "Pallet", "robot0", {
      boxes: [{ x: -1000, y: 850, z: -144, size: [1200, 800, 144], turn: 90, look: "board" }],
      parts: [],
      carried: { size: [400, 300, 250], turn: 0, look: "part" },
    });
    const weld = { start: [-100, 650, 450], end: [100, 650, 450], torchLength: 150 };
    const args = { device: "robot0", source: "G90", homed: true, show: true, name: "Seam" };
    await answer({ dx: DX, id: 4, method: "programs.dryRun", params: { ...args, scene: { weld } } }, h);
    expect(h.core).toHaveBeenLastCalledWith("programs.dryRun", { ...args, previewToolLength: 150 });
    expect(h.showDryRun).toHaveBeenLastCalledWith(report, "Seam", "robot0", { boxes: [], parts: [], carried: null, weld });
    const inlineReplay = vi.fn();
    const reply = await answer({ dx: DX, id: 5, method: "programs.dryRun", params: { ...args, inline:true, scene:{weld} } }, {...h,inlineReplay});
    expect(reply).toMatchObject({result:report});
    expect(inlineReplay).toHaveBeenCalledWith(expect.objectContaining({weld}));
    expect(h.showDryRun).toHaveBeenCalledTimes(2);
    expect(h.core).toHaveBeenLastCalledWith("programs.dryRun", { ...args, previewToolLength:150 });
    const bad = await answer({ dx: DX, id: 2, method: "programs.dryRun", params: { source: "G28", show: true, scene: { carried: { size: [1, 2] } } } }, h);
    expect("error" in bad && bad.error.code).toBe("invalidArgument");
    const hidden = await answer({ dx: DX, id: 3, method: "programs.dryRun", params: { source: "G28", scene } }, h);
    expect("error" in hidden && hidden.error.message).toMatch(/show/);
  });
});
