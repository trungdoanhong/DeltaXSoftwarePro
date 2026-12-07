// Build the plugins of this folder into `.dxplugin` files.
//
//   npm run plugins            every plugin (a folder with a plugin.json)
//   npm run plugins -- art     one of them
//
// A plugin folder holds `plugin.json` (the manifest), `index.html` (the page, with a
// `<!-- SCRIPT -->` mark where its code goes), `src/main.ts` and an optional `icon.svg`.
// The code is bundled into one script and put inside the page: a plugin page loads
// nothing from anywhere. The file is written to `<folder>/dist/<name>-<version>.dxplugin`.

import { build } from "vite";
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(fileURLToPath(import.meta.url));
const FORMAT = "dxplugin/1";
const MARK = "<!-- SCRIPT -->";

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

async function pack(folder) {
  const dir = join(root, folder);
  const manifest = JSON.parse(readFileSync(join(dir, "plugin.json"), "utf8"));
  const shell = readFileSync(join(dir, "index.html"), "utf8");
  if (!shell.includes(MARK)) throw new Error(`${folder}/index.html has no ${MARK}`);
  const code = await bundle(join(dir, "src", "main.ts"));
  // Nothing in the script may end the <script> element early.
  const page = shell.replace(MARK, () => `<script>${code.replace(/<\/(script)/gi, "<\\/$1")}</script>`);
  const iconPath = join(dir, "icon.svg");
  const file = {
    format: FORMAT,
    manifest,
    ...(existsSync(iconPath) ? { icon: readFileSync(iconPath, "utf8").trim() } : {}),
    page,
  };
  const slug = manifest.name.en.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  const out = join(dir, "dist");
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  const target = join(out, `${slug}-${manifest.version}.dxplugin`);
  writeFileSync(target, JSON.stringify(file));
  console.log(`${folder}: ${target.slice(root.length + 1)} (${Math.round(JSON.stringify(file).length / 1024)} KB)`);
}

const wanted = process.argv.slice(2);
const folders = readdirSync(root, { withFileTypes: true })
  .filter((d) => d.isDirectory() && existsSync(join(root, d.name, "plugin.json")))
  .map((d) => d.name)
  .filter((name) => wanted.length === 0 || wanted.includes(name));
if (folders.length === 0) {
  console.error(wanted.length ? `no plugin named ${wanted.join(", ")}` : "no plugin here");
  process.exit(1);
}
for (const folder of folders) await pack(folder);
