#!/usr/bin/env node
// Delta X phone trial (roadmap stage 39 (a)): the stand-in for the app's side on the local
// network. It serves receive.html at /receive and keeps the recordings it is given in a
// folder; it also serves the recording page at / for a try on this computer.
//
//   node tools/phone-trial/serve.mjs [folder] [--port 8850] [--page https://…/]
//
// It prints the link for the phone (the public recording page with this computer's address
// and a code) and writes it as a QR code picture into the folder (qr.svg) when the trial
// tool can draw one. Recordings need the code: another device on the network cannot drop
// files here without it.

import { createServer } from "node:http";
import { readFile, writeFile, mkdir, readdir, stat } from "node:fs/promises";
import { networkInterfaces } from "node:os";
import { join, dirname, basename, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { randomInt } from "node:crypto";
import { execFile } from "node:child_process";

const here = dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);
const option = (name, fallback) => {
  const i = args.indexOf(name);
  if (i < 0) return fallback;
  const value = args[i + 1];
  args.splice(i, 2);
  return value;
};
const port = Number(option("--port", "8850"));
const page = option("--page", "https://trungdoanhong.github.io/DeltaXSoftwarePro/phone-trial/");
const folder = resolve(args[0] ?? join(here, "../../bundles/phone-trial"));
const code = String(randomInt(0, 1e6)).padStart(6, "0");
const MAX = 400 * 1024 * 1024;

await mkdir(folder, { recursive: true });

const addresses = Object.values(networkInterfaces())
  .flat()
  .filter((a) => a && a.family === "IPv4" && !a.internal)
  .map((a) => a.address);

const send = (res, status, type, body) => {
  res.writeHead(status, { "content-type": type, "cache-control": "no-store" });
  res.end(body);
};

const server = createServer(async (req, res) => {
  const url = new URL(req.url, "http://local");
  try {
    if (req.method === "GET" && (url.pathname === "/" || url.pathname === "/index.html")) {
      return send(res, 200, "text/html; charset=utf-8", await readFile(join(here, "index.html")));
    }
    if (req.method === "GET" && (url.pathname === "/receive" || url.pathname === "/receive.html")) {
      return send(res, 200, "text/html; charset=utf-8", await readFile(join(here, "receive.html")));
    }
    if (req.method === "GET" && url.pathname === "/recordings") {
      const names = (await readdir(folder)).filter((n) => n.endsWith(".dxrec"));
      return send(res, 200, "application/json", JSON.stringify(names));
    }
    if (req.method === "POST" && url.pathname === "/recordings") {
      if (url.searchParams.get("code") !== code) return send(res, 403, "text/plain", "wrong code");
      const name = basename(url.searchParams.get("name") || "").replace(/[^\w.-]/g, "_");
      if (!name.endsWith(".dxrec")) return send(res, 400, "text/plain", "a .dxrec file is expected");
      const chunks = [];
      let size = 0;
      for await (const chunk of req) {
        size += chunk.length;
        if (size > MAX) return send(res, 413, "text/plain", "too large");
        chunks.push(chunk);
      }
      const bytes = Buffer.concat(chunks);
      const head = bytes.length >= 4 ? bytes.readUInt32LE(0) : 0;
      if (head < 2 || 4 + head > bytes.length) return send(res, 400, "text/plain", "not a recording");
      JSON.parse(bytes.subarray(4, 4 + head).toString("utf8"));
      await writeFile(join(folder, name), bytes);
      console.log(`saved ${name} (${(size / 1e6).toFixed(1)} MB)`);
      return send(res, 200, "application/json", JSON.stringify({ name, size }));
    }
    send(res, 404, "text/plain", "not found");
  } catch (err) {
    send(res, 500, "text/plain", String(err.message ?? err));
  }
});

server.listen(port, "0.0.0.0", async () => {
  console.log(`Recordings go to ${folder}`);
  console.log(`Code: ${code}`);
  for (const a of addresses) {
    const app = `http://${a}:${port}`;
    const link = `${page}?app=${encodeURIComponent(app)}&code=${code}`;
    console.log(`\nOn the phone: ${link}`);
    console.log(`Files saved on the phone: ${app}/receive?code=${code}`);
  }
  console.log(`\nOn this computer: http://localhost:${port}/?app=${encodeURIComponent(`http://localhost:${port}`)}&code=${code}`);
  const first = addresses[0];
  if (first) {
    const link = `${page}?app=${encodeURIComponent(`http://${first}:${port}`)}&code=${code}`;
    const tool = join(here, "../../target/release/examples/phone_trial");
    try {
      await stat(tool);
      execFile(tool, ["qr", link, join(folder, "qr.svg")], (err) => {
        if (!err) console.log(`QR code of the phone link: ${join(folder, "qr.svg")}`);
      });
    } catch {
      // The trial tool is not built: the link is printed above.
    }
  }
});
