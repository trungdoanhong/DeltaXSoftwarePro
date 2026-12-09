// Build the plugin store's list (`index.json`) from its plugin files.
//
//   npm run store                 the app's store, in `store/`
//   npm run store -- --check      fail if `store/index.json` is not the list its files make
//   npm run store -- --dir fixtures/store --date 2026-12-08 --sign-test-key fixtures/store/test-only.key
//
// A store folder holds:
//   store.json        what is in the store, by hand: the plugins reviewed and their tier, and
//                     the plugins withdrawn (see plugins/README.md); a plugin with a helper
//                     program also names the sha256 of the file its review read
//                     ("helperReviewed")
//   plugins/*.dxplugin  the reviewed files
//   index.json        written here: for each plugin of store.json, its latest file
//   index.json.sig    its signature, made with the store's key (never by this script, except
//                     with a test key for the fixtures)
//
// Each list written gets the next `sequence`: the app refuses a list older than the one it
// has, so an old signed list cannot bring a withdrawn plugin back.

import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const FORMAT = "dxstore/1";
const FILE_FORMAT = "dxplugin/1";
const TIERS = ["official", "reviewed"];

function option(name) {
  const i = process.argv.indexOf(name);
  return i > 0 ? process.argv[i + 1] : undefined;
}

const dir = resolve(repo, option("--dir") ?? "store");
const check = process.argv.includes("--check");
const today = option("--date") ?? new Date().toISOString().slice(0, 10);
const testKey = option("--sign-test-key");

function fail(message) {
  console.error(`store: ${message}`);
  process.exit(1);
}

/** Whether version `a` comes after `b` (`1.2.0-beta.1` before `1.2.0`), as the app reads them. */
function newer(a, b) {
  const split = (v) => {
    const [core, pre] = v.split(/-(.*)/s);
    return [core.split(".").map(Number), pre];
  };
  const [ca, pa] = split(a);
  const [cb, pb] = split(b);
  for (let i = 0; i < 3; i++) if (ca[i] !== cb[i]) return ca[i] > cb[i];
  if (pa === undefined || pb === undefined) return pa === undefined && pb !== undefined;
  const xs = pa.split(".");
  const ys = pb.split(".");
  for (let i = 0; i < Math.min(xs.length, ys.length); i++) {
    const [x, y] = [xs[i], ys[i]];
    if (x === y) continue;
    const [nx, ny] = [/^\d+$/.test(x), /^\d+$/.test(y)];
    if (nx && ny) return Number(x) > Number(y);
    if (nx !== ny) return ny;
    return x > y;
  }
  return xs.length > ys.length;
}

const store = JSON.parse(readFileSync(join(dir, "store.json"), "utf8"));
const reviewed = store.plugins ?? {};
for (const [id, entry] of Object.entries(reviewed)) {
  if (!TIERS.includes(entry.tier)) fail(`${id}: tier must be one of ${TIERS.join(", ")}`);
}
for (const w of store.withdrawn ?? []) {
  if (!w.id || !w.reason?.en) fail("a withdrawal needs an id and an English reason");
}

// The latest file of each plugin.
const latest = new Map();
const files = existsSync(join(dir, "plugins")) ? readdirSync(join(dir, "plugins")).filter((f) => f.endsWith(".dxplugin")).sort() : [];
for (const name of files) {
  const bytes = readFileSync(join(dir, "plugins", name));
  const plugin = JSON.parse(bytes.toString("utf8"));
  if (plugin.format !== FILE_FORMAT) fail(`${name}: not a ${FILE_FORMAT} file`);
  if (!/^[a-z0-9][a-z0-9.-]*\.dxplugin$/.test(name)) fail(`${name}: name it <id>-<version>.dxplugin, lowercase`);
  const { manifest } = plugin;
  const old = latest.get(manifest.id);
  if (!old || newer(manifest.version, old.manifest.version)) latest.set(manifest.id, { name, bytes, manifest, icon: plugin.icon });
}

const previous = existsSync(join(dir, "index.json")) ? JSON.parse(readFileSync(join(dir, "index.json"), "utf8")) : null;
const plugins = Object.keys(reviewed)
  .sort()
  .map((id) => {
    const file = latest.get(id);
    if (!file) fail(`${id} is in store.json but has no file in plugins/`);
    const sha256 = createHash("sha256").update(file.bytes).digest("hex");
    // A helper program runs with the computer's full rights: its file is listed only when a
    // review read that very file (store.json: "helperReviewed": "<its sha256>").
    if (file.manifest.helper && reviewed[id].helperReviewed !== sha256) {
      fail(`${id}: ${file.name} brings a helper program; review that file, then set "helperReviewed": "${sha256}" in store.json`);
    }
    const before = previous?.plugins?.find((p) => p.manifest?.id === id && p.sha256 === sha256);
    return {
      tier: reviewed[id].tier,
      file: `plugins/${file.name}`,
      sha256,
      size: file.bytes.length,
      published: before?.published ?? today,
      manifest: file.manifest,
      ...(file.icon ? { icon: file.icon } : {}),
    };
  });
const withdrawn = store.withdrawn ?? [];

const same = previous && JSON.stringify({ plugins: previous.plugins, withdrawn: previous.withdrawn }) === JSON.stringify({ plugins, withdrawn });
const index = same
  ? previous
  : { format: FORMAT, sequence: (previous?.sequence ?? 0) + 1, updated: today, plugins, withdrawn };
const text = `${JSON.stringify(index, null, 2)}\n`;
const where = relative(repo, join(dir, "index.json"));

if (check) {
  if (!same) fail(`${where} is not the list its files make: run npm run store`);
  console.log(`${where} is up to date (list ${index.sequence}).`);
  process.exit(0);
}
if (same) {
  console.log(`${where} is up to date (list ${index.sequence}); nothing to sign.`);
  process.exit(0);
}
writeFileSync(join(dir, "index.json"), text);
console.log(`${where}: list ${index.sequence}, ${plugins.length} plugin(s), ${withdrawn.length} withdrawn.`);
if (testKey) {
  execFileSync("npx", ["tauri", "signer", "sign", "-f", resolve(repo, testKey), "-p", "", join(dir, "index.json")], {
    cwd: repo,
    stdio: ["ignore", "ignore", "inherit"],
    env: Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("TAURI_SIGNING_"))),
  });
  console.log(`Signed with the test key ${testKey}.`);
} else {
  console.log(`Now sign it with the store's key (it asks for the key's password):\n  npx tauri signer sign -f ~/.tauri/deltax-store.key ${where}`);
}
