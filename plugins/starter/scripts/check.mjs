// Check this plugin before it is built: the manifest as the app reads it, the permissions
// its code uses, and what the app's sealed frame would block (the network, storage of the
// browser, dialogs, the app's window).
//
//   npm run check
//
// Errors stop the build; warnings are worth reading. The app checks the file again when it
// is installed and checks every call of the page.

import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

/** The plugin calls this kit's SDK knows (`sdk/index.ts`). */
export const SDK = 1;
export const PERMISSIONS = ["project.read", "points.write", "programs.write"];
export const ID = /^[a-z0-9][a-z0-9-]*(\.[a-z0-9][a-z0-9-]*)+$/;
export const VERSION = /^\d{1,9}\.\d{1,9}\.\d{1,9}(-[0-9A-Za-z]+(\.[0-9A-Za-z]+)*)?$/;
export const NAMESPACE = /^[A-Z][A-Za-z0-9]{1,15}$/;
export const MAX_FILE = 20 * 1024 * 1024;
export const MAX_ICON = 256 * 1024;
const MAX_NAME = 60;
const MAX_DESCRIPTION = 400;
const LANG = /^[A-Za-z0-9-]{2,8}$/;

/** What in the code needs which permission. */
const USES = [
  { permission: "project.read", pattern: /\.project\(\s*\)|["']project\.info["']/ },
  { permission: "points.write", pattern: /\.savePoint\(|["']points\.save["']/ },
  { permission: "programs.write", pattern: /\.saveProgram\(|["']programs\.save["']/ },
];

/** What the sealed frame refuses, and what to do instead. */
const BLOCKED = [
  { pattern: /\bfetch\s*\(|\bXMLHttpRequest\b|\bWebSocket\b|\bEventSource\b|\bsendBeacon\b/, why: "reaches the network, which a plugin page has none of: put what it needs inside the page, or let the user choose a file (<input type=file>)" },
  { pattern: /\b(src|href)\s*=\s*["']https?:\/\/|url\(\s*["']?https?:\/\/|\bimport\s*\(\s*["']https?:/, why: "loads something from the network, which a plugin page cannot: bundle it into the page" },
  { pattern: /\blocalStorage\b|\bsessionStorage\b|\bindexedDB\b|\bdocument\.cookie\b/, why: "uses the browser's storage, which a sealed page does not have: use app.load() and app.save()" },
  { pattern: /\b(window\.)?(alert|confirm|prompt)\s*\(/, why: "opens a browser dialog, which a sealed page cannot: show the message in the page" },
  { pattern: /\bwindow\.open\s*\(|\b(top|parent)\.(location|document)\b|\bwindow\.top\b/, why: "reaches out of the frame, which the app refuses" },
  { pattern: /<form\b/i, why: "uses a <form>, which the page may not submit: handle the button in code" },
];

const read = (path) => readFileSync(path, "utf8");

function sources(dir) {
  const out = [];
  const walk = (folder) => {
    for (const entry of readdirSync(folder, { withFileTypes: true })) {
      const path = join(folder, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (/\.(ts|tsx|js|mjs)$/.test(entry.name) && !/\.test\.[jt]sx?$/.test(entry.name)) out.push(path);
    }
  };
  if (existsSync(join(dir, "src"))) walk(join(dir, "src"));
  return out;
}

/** What comments say is not what the code does: drop comment lines and comments at line ends. */
function code(text) {
  return text
    .split("\n")
    .map((line) => (/^\s*(\/\/|\/\*|\*)/.test(line) ? "" : line.replace(/\s\/\/\s.*$/, "")))
    .join("\n");
}

function texts(errors, field, value, max) {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    errors.push(`plugin.json: ${field} must be texts by language: { "en": "…", "vi": "…" }`);
    return;
  }
  for (const [lang, text] of Object.entries(value)) {
    if (!LANG.test(lang)) errors.push(`plugin.json: ${field}: ${JSON.stringify(lang)} is not a language code`);
    if (typeof text !== "string") errors.push(`plugin.json: ${field}.${lang} must be a text`);
    else if ([...text.trim()].length > max) errors.push(`plugin.json: ${field}.${lang} is longer than ${max} characters`);
  }
  if (typeof value.en !== "string" || !value.en.trim()) errors.push(`plugin.json: ${field} needs English ("en")`);
}

/** The manifest's problems, as the app would refuse it. */
export function checkManifest(m) {
  const errors = [];
  if (typeof m !== "object" || m === null) return ["plugin.json must be an object"];
  if (typeof m.id !== "string" || !ID.test(m.id) || m.id.length > 64) {
    errors.push(`plugin.json: id ${JSON.stringify(m.id)} must be lowercase words with dots, like com.yourname.tool (at most 64 characters)`);
  }
  if (typeof m.version !== "string" || !VERSION.test(m.version) || m.version.length > 40) {
    errors.push(`plugin.json: version ${JSON.stringify(m.version)} must be like 1.2.0 or 1.2.0-beta.1`);
  }
  if (!Number.isInteger(m.sdk) || m.sdk < 1) errors.push("plugin.json: sdk must be 1");
  else if (m.sdk > SDK) errors.push(`plugin.json: sdk ${m.sdk} is newer than this kit's SDK (${SDK})`);
  texts(errors, "name", m.name, MAX_NAME);
  texts(errors, "description", m.description, MAX_DESCRIPTION);
  if (typeof m.author !== "string" || !m.author.trim() || [...m.author.trim()].length > 100) {
    errors.push("plugin.json: author must be 1 to 100 characters");
  }
  if (m.homepage !== undefined && (typeof m.homepage !== "string" || !m.homepage.startsWith("https://") || m.homepage.length > 300)) {
    errors.push("plugin.json: homepage must be an https:// address");
  }
  if (m.license !== undefined && (typeof m.license !== "string" || m.license.length > 60)) {
    errors.push("plugin.json: license must be a short text, like MIT");
  }
  if (typeof m.namespace !== "string" || !NAMESPACE.test(m.namespace)) {
    errors.push(`plugin.json: namespace ${JSON.stringify(m.namespace)} must be a capital letter, then 1 to 15 letters or digits, like Art`);
  }
  if (!Array.isArray(m.permissions)) errors.push("plugin.json: permissions must be a list (it may be empty)");
  else {
    for (const p of m.permissions) {
      if (!PERMISSIONS.includes(p)) errors.push(`plugin.json: permission ${JSON.stringify(p)} is not one of ${PERMISSIONS.join(", ")}`);
    }
    if (new Set(m.permissions).size !== m.permissions.length) errors.push("plugin.json: a permission is listed twice");
  }
  return errors;
}

/** Problems of a built file's text. */
export function checkFile(text) {
  return text.length > MAX_FILE ? [`the plugin file is ${Math.round(text.length / 1024 / 1024)} MB; the app takes at most 20 MB`] : [];
}

/** Check the plugin in `dir`. */
export function checkPlugin(dir) {
  const errors = [];
  const warnings = [];
  const manifestPath = join(dir, "plugin.json");
  let manifest = null;
  if (!existsSync(manifestPath)) errors.push("plugin.json is missing");
  else {
    try {
      manifest = JSON.parse(read(manifestPath));
      errors.push(...checkManifest(manifest));
    } catch (e) {
      errors.push(`plugin.json is not JSON: ${e instanceof Error ? e.message : e}`);
    }
  }
  if (!existsSync(join(dir, "src", "main.ts"))) errors.push("src/main.ts is missing: it is where the page's code starts");
  const htmlPath = join(dir, "index.html");
  const html = existsSync(htmlPath) ? read(htmlPath) : null;
  if (html === null) errors.push("index.html is missing");
  else if (!html.includes("<!-- SCRIPT -->")) errors.push("index.html needs a <!-- SCRIPT --> line where the code goes");
  const iconPath = join(dir, "icon.svg");
  if (existsSync(iconPath)) {
    const icon = read(iconPath).trim();
    if (statSync(iconPath).size > MAX_ICON) errors.push("icon.svg is larger than 256 KB");
    if (!icon.startsWith("<svg") && !(icon.startsWith("<?xml") && icon.includes("<svg"))) errors.push("icon.svg must be an SVG");
  } else warnings.push("no icon.svg: the app shows a plain one");

  const files = sources(dir).map((path) => ({ name: relative(dir, path), text: code(read(path)) }));
  if (html !== null) files.push({ name: "index.html", text: html.replace(/<!--[\s\S]*?-->/g, "") });
  for (const file of files) {
    for (const rule of BLOCKED) {
      const hit = file.text.match(rule.pattern);
      if (hit) {
        const line = file.text.slice(0, hit.index).split("\n").length;
        errors.push(`${file.name}:${line}: ${JSON.stringify(hit[0].trim())} ${rule.why}`);
      }
    }
  }
  const all = files.map((f) => f.text).join("\n");
  const granted = Array.isArray(manifest?.permissions) ? manifest.permissions : [];
  for (const use of USES) {
    const used = use.pattern.test(all);
    if (used && !granted.includes(use.permission)) {
      errors.push(`the code calls what needs "${use.permission}", which plugin.json does not ask for: add it to permissions`);
    }
    if (!used && granted.includes(use.permission)) {
      warnings.push(`plugin.json asks for "${use.permission}" but the code never uses it: ask only for what the plugin needs`);
    }
  }
  // A program that moves a robot stops at its first lines until the user has checked it.
  const moves = /["'`][^"'`\n]*\bG0?[0-3]\b[^"'`\n]*\bZ/.test(all) || /["'`]G28\b/.test(all);
  if (moves && !/#Checked/.test(all)) {
    warnings.push("the code writes motion (G0/G1/G28) but no #Checked: a program for a real robot should stop until the user has checked it (see AGENTS.md, Programs)");
  }
  return { errors, warnings, manifest };
}

export function report({ errors, warnings }, dir) {
  const where = relative(process.cwd(), dir) || ".";
  for (const w of warnings) console.warn(`warning: ${w}`);
  for (const e of errors) console.error(`error: ${e}`);
  if (!errors.length) console.log(`${where}: the check passed${warnings.length ? ` with ${warnings.length} warning(s)` : ""}.`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const dir = resolve(process.argv[2] ?? join(dirname(fileURLToPath(import.meta.url)), ".."));
  const found = checkPlugin(dir);
  report(found, dir);
  if (found.errors.length) process.exit(1);
}
