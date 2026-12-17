// Try the plugin in a browser, without the app: a stand-in for Delta X Software Pro that
// runs the page in the same sealed frame and answers its calls the way the app does, on a
// sample project (`dev/project.json`). The page is built again when a file changes.
//
//   npm run dev            then open http://localhost:5199
//   PORT=5300 npm run dev  another port
//
// The page is served with the app's own policy for plugin pages: no network, no frames, no
// forms. What it saves (points, programs, its own data) stays in the stand-in until Reset,
// or until dev/project.json changes: the stand-in then starts again from the new sample.

import { createServer } from "node:http";
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { buildPage } from "./build.mjs";
import { checkPlugin } from "./check.mjs";

/** What a plugin page may load in the app: nothing over a network. The app's own policy, word for word. */
export const PAGE_CSP =
  "default-src 'none'; script-src 'unsafe-inline' 'wasm-unsafe-eval' blob:; " +
  "style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; " +
  "worker-src blob:; connect-src 'none'; frame-src 'none'; child-src blob:; object-src 'none'; " +
  "form-action 'none'; base-uri 'none'";

const kit = join(dirname(fileURLToPath(import.meta.url)), "..");
const main = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
const dir = resolve((main && process.argv[2]) || kit);
const port = Number(process.env.PORT ?? 5199);

/** Changes when a file of the plugin changes: the stand-in then reloads the page. */
function stamp() {
  let latest = 0;
  const visit = (path) => {
    if (!existsSync(path)) return;
    const s = statSync(path);
    if (s.isDirectory()) for (const name of readdirSync(path)) visit(join(path, name));
    else latest = Math.max(latest, s.mtimeMs);
  };
  for (const name of ["src", "sdk", "index.html", "plugin.json", "icon.svg", "dev/project.json"]) visit(join(dir, name));
  return String(Math.round(latest));
}

let built = { stamp: "", page: "", error: "" };
async function page() {
  const now = stamp();
  if (built.stamp !== now) {
    try {
      built = { stamp: now, page: await buildPage(dir), error: "" };
    } catch (e) {
      built = { stamp: now, page: "", error: e instanceof Error ? e.message : String(e) };
    }
  }
  return built;
}

/** The page with the app's policy in it, for a frame that gets the page itself. */
export function withPolicy(page) {
  const meta = `<meta http-equiv="Content-Security-Policy" content="${PAGE_CSP}">`;
  return /<head[^>]*>/i.test(page) ? page.replace(/<head[^>]*>/i, (head) => `${head}\n${meta}`) : meta + page;
}

function send(res, status, type, body, headers = {}) {
  res.writeHead(status, { "Content-Type": type, "Cache-Control": "no-store", ...headers });
  res.end(body);
}

function serve() {
  const server = createServer(async (req, res) => {
    const url = new URL(req.url ?? "/", "http://localhost");
    try {
      switch (url.pathname) {
        case "/":
          return send(res, 200, "text/html; charset=utf-8", readFileSync(join(kit, "dev", "host.html")));
        case "/host.js":
          return send(res, 200, "text/javascript; charset=utf-8", readFileSync(join(kit, "dev", "host.js")));
        case "/api/version":
          return send(res, 200, "text/plain", stamp());
        case "/api/plugin": {
          const check = checkPlugin(dir);
          const iconPath = join(dir, "icon.svg");
          const icon = existsSync(iconPath) ? readFileSync(iconPath, "utf8") : null;
          const built = await page();
          return send(res, 200, "application/json", JSON.stringify({ manifest: check.manifest, icon, errors: check.errors, warnings: check.warnings, buildError: built.error || null }));
        }
        case "/api/project": {
          const path = join(dir, "dev", "project.json");
          return send(res, 200, "application/json", existsSync(path) ? readFileSync(path) : readFileSync(join(kit, "dev", "project.json")));
        }
        case "/page": {
          const built = await page();
          if (built.error) {
            const text = built.error.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]);
            return send(res, 200, "text/html; charset=utf-8", `<!doctype html><meta http-equiv="Content-Security-Policy" content="${PAGE_CSP}"><pre style="color:#dc2626;white-space:pre-wrap;font:12px monospace;padding:12px">The page did not build:\n\n${text}</pre>`, { "Content-Security-Policy": PAGE_CSP });
          }
          // The stand-in puts the page in its frame as `srcdoc` (as the app's browser preview
          // does); the policy then travels inside the page.
          return send(res, 200, "text/html; charset=utf-8", withPolicy(built.page), { "Content-Security-Policy": PAGE_CSP });
        }
        default:
          return send(res, 404, "text/plain", "not found");
      }
    } catch (e) {
      return send(res, 500, "text/plain", e instanceof Error ? e.message : String(e));
    }
  });

  server.listen(port, "127.0.0.1", () => {
    console.log(`The plugin runs in the stand-in app at http://localhost:${port}`);
    console.log("It is built again when a file changes. Ctrl+C stops it.");
  });
}

if (main) serve();
