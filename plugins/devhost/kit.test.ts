// The plugin starter kit (`plugins/starter`) stays in step with the app: its check knows
// the app's rules, its stand-in serves the page with the app's policy and runs the app's own
// handling of the calls (`host.js` is what `npm run plugins` builds now), and the example it
// ships passes its own check and writes programs the app's GScript check accepts.

import { afterAll, describe, expect, it } from "vitest";
import { PLUGIN_PERMISSIONS, PLUGIN_SDK } from "../../src/api/pluginTypes";
import { validateGScript } from "../../src/api/mock/programs/checker";
import { PLUGIN_ID, PLUGIN_NAMESPACE, PLUGIN_VERSION } from "../../src/features/plugins/calls";
import { DEFAULTS, squareProgram } from "../starter/src/square";
import { TEXT, text } from "../starter/src/text";

interface Fs {
  readFileSync(path: string, encoding: "utf8"): string;
  readdirSync(path: string): string[];
  existsSync(path: string): boolean;
  writeFileSync(path: string, text: string): void;
  mkdtempSync(prefix: string): string;
  mkdirSync(path: string, options?: object): void;
  rmSync(path: string, options?: object): void;
  cpSync(from: string, to: string, options?: object): void;
}
// @ts-expect-error -- no Node type definitions in this project; this runs under vitest only
const fs: Fs = await import("node:fs");
// @ts-expect-error -- as above
const { tmpdir }: { tmpdir(): string } = await import("node:os");
const { readFileSync, writeFileSync, mkdtempSync, mkdirSync, rmSync, cpSync } = fs;
const join = (...parts: string[]) => parts.join("/").replace(/\/+/g, "/");

// @ts-expect-error -- as above
const { fileURLToPath, pathToFileURL }: { fileURLToPath(url: URL): string; pathToFileURL(path: string): URL } = await import("node:url");
// Forward slashes on every system, so that `join` above holds on Windows too.
const root = fileURLToPath(new URL("../..", import.meta.url)).replace(/\\/g, "/").replace(/\/$/, "");
const kit = join(root, "plugins", "starter");
const load = (path: string) => import(/* @vite-ignore */ pathToFileURL(join(kit, "scripts", path)).href);

const scratch = mkdtempSync(join(tmpdir(), "dx-kit-"));
afterAll(() => rmSync(scratch, { recursive: true, force: true }));

/** A copy of the example plugin with `change` applied, to see what the check says. */
function variant(name: string, change: (dir: string) => void): string {
  const dir = join(scratch, name);
  mkdirSync(dir, { recursive: true });
  for (const item of ["plugin.json", "index.html", "icon.svg", "src"]) cpSync(join(kit, item), join(dir, item), { recursive: true });
  change(dir);
  return dir;
}

describe("the starter kit's check", () => {
  it("knows the app's rules", async () => {
    const check = await load("check.mjs");
    expect(check.SDK).toBe(PLUGIN_SDK);
    expect(check.PERMISSIONS).toEqual(PLUGIN_PERMISSIONS);
    expect(check.ID.source).toBe(PLUGIN_ID.source);
    expect(check.VERSION.source).toBe(PLUGIN_VERSION.source);
    expect(check.NAMESPACE.source).toBe(PLUGIN_NAMESPACE.source);
  });

  it("passes the example and every plugin of this repository", async () => {
    const { checkPlugin } = await load("check.mjs");
    const example = checkPlugin(kit);
    expect(example.errors).toEqual([]);
    expect(example.warnings).toEqual([]);
    const folders = fs.readdirSync(join(root, "plugins")).filter((name) => fs.existsSync(join(root, "plugins", name, "plugin.json")));
    expect(folders.length).toBeGreaterThan(7);
    for (const name of folders) expect(checkPlugin(join(root, "plugins", name)).errors, name).toEqual([]);
  });

  it("finds what the app or its sealed frame would refuse", async () => {
    const { checkPlugin } = await load("check.mjs");
    const add = (dir: string, code: string) => writeFileSync(join(dir, "src", "extra.ts"), code);
    const errors = (dir: string) => checkPlugin(dir).errors.join("\n");
    expect(errors(variant("net", (d) => add(d, 'export const get = () => fetch("https://example.com");')))).toMatch(/network/);
    expect(errors(variant("cdn", (d) => writeFileSync(join(d, "index.html"), readFileSync(join(kit, "index.html"), "utf8").replace("</head>", '<script src="https://cdn.example.com/x.js"></script></head>'))))).toMatch(/network/);
    expect(errors(variant("store", (d) => add(d, 'localStorage.setItem("a", "b");')))).toMatch(/app\.save/);
    expect(errors(variant("dialog", (d) => add(d, 'alert("hi");')))).toMatch(/dialog/);
    expect(errors(variant("top", (d) => add(d, 'window.open("x");')))).toMatch(/out of the frame/);
    const ungranted = variant("perm", (d) => {
      const m = JSON.parse(readFileSync(join(d, "plugin.json"), "utf8"));
      m.permissions = ["project.read"];
      m.id = "Bad Id";
      m.keywords = ["ok", "bad\nterm"];
      m.namespace = "x";
      delete m.name.en;
      writeFileSync(join(d, "plugin.json"), JSON.stringify(m));
    });
    const found = errors(ungranted);
    expect(found).toMatch(/keywords/);
    expect(found).toMatch(/"points\.write", which plugin\.json does not ask for/);
    expect(found).toMatch(/"programs\.write"/);
    expect(found).toMatch(/id "Bad Id"/);
    expect(found).toMatch(/namespace "x"/);
    expect(found).toMatch(/name needs English/);
    // Comments say nothing about what the code does.
    expect(errors(variant("comment", (d) => add(d, "// fetch(url) is not allowed here\nexport const x = 1;")))).toBe("");
    const unused = variant("unused", (d) => {
      const m = JSON.parse(readFileSync(join(d, "plugin.json"), "utf8"));
      writeFileSync(join(d, "src", "main.ts"), "export {};");
      writeFileSync(join(d, "plugin.json"), JSON.stringify(m));
    });
    expect(checkPlugin(unused).warnings.join("\n")).toMatch(/never uses it/);
  });
});

describe("the stand-in app", () => {
  it("serves the page with the app's policy for plugin pages", async () => {
    const shell = readFileSync(join(root, "src-tauri", "src", "plugins.rs"), "utf8");
    const rust = shell.match(/pub const PAGE_CSP: &str =\s*"([\s\S]*?)";/)![1].replace(/\\\n/g, "");
    const { PAGE_CSP } = await load("dev.mjs");
    expect(PAGE_CSP).toBe(rust);
  });

  it("is the build of plugins/devhost as it is now", async () => {
    const { buildHost } = await import(/* @vite-ignore */ join(root, "plugins", "build.mjs") as string);
    expect(readFileSync(join(kit, "dev", "host.js"), "utf8") === (await buildHost()), "npm run plugins builds plugins/starter/dev/host.js again").toBe(true);
  }, 60_000);
});

describe("the example plugin", () => {
  it("builds into a file the app reads", async () => {
    const { buildFile } = await load("build.mjs");
    const file = await buildFile(kit);
    expect(file.format).toBe("dxplugin/1");
    expect(file.manifest).toEqual(JSON.parse(readFileSync(join(kit, "plugin.json"), "utf8")));
    expect(file.icon).toMatch(/^<svg/);
    expect(file.page).toMatch(/<script>[\s\S]+<\/script>/);
    expect(file.page).not.toContain("<!-- SCRIPT -->");
  }, 60_000);

  it("writes programs the app's GScript check accepts, in both languages", () => {
    for (const lang of ["en", "vi"] as const) {
      const t = TEXT[lang];
      const texts = {
        title: text(lang, "program.title", { size: DEFAULTS.size, z: DEFAULTS.z, laps: 2 }),
        check: t["program.check"],
        workZ: t["program.workZ"],
        safeZ: t["program.safeZ"],
        speed: t["program.speed"],
        assert: t["program.assert"],
        home: t["program.home"],
      };
      for (const robot of [null, "robot0"]) {
        const result = validateGScript(squareProgram({ ...DEFAULTS, laps: 3 }, texts, robot));
        expect(result.diagnostics, lang).toEqual([]);
      }
      // The core runs this one on a simulated robot (crates/deltax-core/tests/plugin_starter.rs).
      if (lang === "en") {
        const path = "fixtures/plugins/starter-square.gscript";
        const source = squareProgram({ ...DEFAULTS, laps: 2 }, texts, "robot0");
        if ((globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env.UPDATE_FIXTURES) writeFileSync(path, source);
        expect(readFileSync(path, "utf8"), "UPDATE_FIXTURES=1 npx vitest run plugins/devhost/kit.test.ts").toBe(source);
      }
    }
  });

  it("has every text in English and Vietnamese, in the same order", () => {
    expect(Object.keys(TEXT.vi)).toEqual(Object.keys(TEXT.en));
  });
});
