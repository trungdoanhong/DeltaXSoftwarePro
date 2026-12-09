// Build this plugin into one `.dxplugin` file, the file the app installs.
//
//   npm run build
//
// The plugin folder holds `plugin.json` (the manifest), `index.html` (the page, with a
// `<!-- SCRIPT -->` mark where the code goes), `src/main.ts`, an optional `icon.svg` and, for
// a plugin with a helper program, its files in `helper/` (carried in the file, base64).
// The code is bundled into one script inside the page: a plugin page loads nothing from
// anywhere. The file is written to `dist/<name>-<version>.dxplugin`, after the check of
// `scripts/check.mjs` passes.

import { build } from "vite";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { MAX_FILE, MAX_HELPER_FILE, checkFile, checkPlugin, helperFiles, report } from "./check.mjs";

export const FORMAT = "dxplugin/1";
export const MARK = "<!-- SCRIPT -->";

async function bundle(entry) {
  const result = await build({
    configFile: false,
    logLevel: "warn",
    build: {
      write: false,
      minify: true,
      target: "es2022",
      lib: { entry, formats: ["iife"], name: "plugin" },
    },
  });
  const outputs = (Array.isArray(result) ? result : [result]).flatMap((r) => r.output);
  const chunk = outputs.find((o) => o.type === "chunk");
  if (!chunk) throw new Error(`${entry}: no script came out`);
  return chunk.code;
}

/** The page of the plugin in `dir`: its HTML with the bundled code inside. */
export async function buildPage(dir) {
  const shell = readFileSync(join(dir, "index.html"), "utf8");
  if (!shell.includes(MARK)) throw new Error(`index.html has no ${MARK} where the code goes`);
  const code = await bundle(join(dir, "src", "main.ts"));
  // Nothing in the script may end the <script> element early.
  return shell.replace(MARK, () => `<script>${code.replace(/<\/(script)/gi, "<\\/$1")}</script>`);
}

/** The plugin file of `dir`, as the app reads it. */
export async function buildFile(dir) {
  const manifest = JSON.parse(readFileSync(join(dir, "plugin.json"), "utf8"));
  const iconPath = join(dir, "icon.svg");
  const files = manifest.helper ? Object.fromEntries(helperFiles(dir).map((path) => [path, readFileSync(join(dir, "helper", path)).toString("base64")])) : {};
  return {
    format: FORMAT,
    manifest,
    ...(existsSync(iconPath) ? { icon: readFileSync(iconPath, "utf8").trim() } : {}),
    page: await buildPage(dir),
    ...(Object.keys(files).length ? { files } : {}),
  };
}

/** Check, build and write `dir/dist/<name>-<version>.dxplugin`; returns its path. */
export async function pack(dir, { quiet = false } = {}) {
  const found = checkPlugin(dir);
  if (!quiet || found.errors.length) report(found, dir);
  if (found.errors.length) throw new Error("the check found problems: nothing was built");
  const file = await buildFile(dir);
  const text = JSON.stringify(file);
  const problems = checkFile(text, !!file.files);
  if (problems.length) throw new Error(problems.join("\n"));
  const slug = file.manifest.name.en.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  const out = join(dir, "dist");
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  const target = join(out, `${slug}-${file.manifest.version}.dxplugin`);
  writeFileSync(target, text);
  if (!quiet) console.log(`Built ${target} (${Math.round(text.length / 1024)} KB of at most ${(file.files ? MAX_HELPER_FILE : MAX_FILE) / 1024 / 1024} MB).`);
  return target;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const dir = resolve(process.argv[2] ?? join(dirname(fileURLToPath(import.meta.url)), ".."));
  try {
    await pack(dir);
    console.log("Install it in Delta X Software Pro: Plugins → Install from file…");
  } catch (e) {
    console.error(e instanceof Error ? e.message : e);
    process.exit(1);
  }
}
