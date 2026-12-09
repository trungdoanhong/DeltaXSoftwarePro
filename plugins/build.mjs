// Build the plugins of this folder into `.dxplugin` files, and the stand-in app of the
// starter kit.
//
//   npm run plugins            every plugin (a folder with a plugin.json), and the stand-in
//   npm run plugins -- art     one of them
//
// Each plugin is checked and packed by the starter kit's own scripts
// (`starter/scripts/build.mjs`), the ones authors use: one way to make a plugin file. The
// stand-in (`devhost/host.ts`, the app's own handling of plugin calls) is bundled into
// `starter/dev/host.js`, which authors get with the kit.

import { build } from "vite";
import { copyFileSync, existsSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { pack } from "./starter/scripts/build.mjs";

const root = dirname(fileURLToPath(import.meta.url));
export const HOST_OUT = join(root, "starter", "dev", "host.js");

/**
 * Files a plugin's helper carries from elsewhere in the repository, copied into its `helper/`
 * before it is packed (and ignored by git there): one copy of each to keep up to date.
 */
export const SHARED = {
  learn: { "deltax_detector.py": join(root, "..", "examples", "detectors", "deltax_detector.py") },
};

/** The stand-in's script, as `npm run plugins` writes it. */
export async function buildHost() {
  const result = await build({
    configFile: false,
    logLevel: "warn",
    build: {
      write: false,
      minify: true,
      target: "es2022",
      lib: { entry: join(root, "devhost", "host.ts"), formats: ["iife"], name: "dxDevHost" },
    },
  });
  const outputs = (Array.isArray(result) ? result : [result]).flatMap((r) => r.output);
  const chunk = outputs.find((o) => o.type === "chunk");
  if (!chunk) throw new Error("devhost: no script came out");
  return `// Generated from plugins/devhost/host.ts by \`npm run plugins\` in Delta X Software Pro. Do not edit.\n${chunk.code}`;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const wanted = process.argv.slice(2);
  const folders = readdirSync(root, { withFileTypes: true })
    .filter((d) => d.isDirectory() && existsSync(join(root, d.name, "plugin.json")))
    .map((d) => d.name)
    .filter((name) => wanted.length === 0 || wanted.includes(name));
  if (folders.length === 0) {
    console.error(wanted.length ? `no plugin named ${wanted.join(", ")}` : "no plugin here");
    process.exit(1);
  }
  if (wanted.length === 0) {
    writeFileSync(HOST_OUT, await buildHost());
    console.log(`devhost: ${relative(root, HOST_OUT)}`);
  }
  for (const folder of folders) {
    try {
      for (const [name, from] of Object.entries(SHARED[folder] ?? {})) copyFileSync(from, join(root, folder, "helper", name));
      const target = await pack(join(root, folder), { quiet: true });
      console.log(`${folder}: ${relative(root, target)}`);
    } catch (e) {
      console.error(`${folder}: ${e instanceof Error ? e.message : e}`);
      process.exitCode = 1;
    }
  }
}
