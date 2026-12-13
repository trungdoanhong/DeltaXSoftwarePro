#!/usr/bin/env node
// Delta X phone trial (roadmap stage 39 (a)): the stand-in for the app's side on the local
// network. It serves receive.html at /receive and keeps the recordings it is given in a
// folder; it also serves the recording page at / for a try on this computer.
//
//   node tools/phone-trial/serve.mjs [folder] [--port 8850] [--page https://…/] [--square 24]
//
// It prints the link for the phone (the public recording page with this computer's address
// and a code) and writes it as a QR code picture into the folder (qr.svg) when the trial
// tool can draw one. Recordings need the code: another device on the network cannot drop
// files here without it.
//
// Live view: http://localhost:<port>/live on this computer shows the phone as a spray gun
// over the sheet in 3D. The phone's page and the live page agree on a WebRTC connection
// through /live/offer and /live/answer (the phone's side needs the code), and the live page
// hands each picture to the trial tool's `live` worker through /live/frame. The live page
// and its calls answer only on this computer.

import { createServer } from "node:http";
import { readFile, writeFile, mkdir, readdir, stat } from "node:fs/promises";
import { networkInterfaces } from "node:os";
import { join, dirname, basename, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { randomInt } from "node:crypto";
import { execFile, spawn } from "node:child_process";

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
const square = option("--square", "24");
const page = option("--page", "https://trungdoanhong.github.io/DeltaXSoftwarePro/phone-trial/");
const folder = resolve(args[0] ?? join(here, "../../bundles/phone-trial"));
const code = String(randomInt(0, 1e6)).padStart(6, "0");
const MAX = 400 * 1024 * 1024;

await mkdir(folder, { recursive: true });

const addresses = Object.values(networkInterfaces())
  .flat()
  .filter((a) => a && a.family === "IPv4" && !a.internal)
  .map((a) => a.address);

const tool = join(here, "../../target/release/examples/phone_trial");
const three = join(here, "../../node_modules/three");

// The live worker: pictures in on stdin, one JSON line out for each, in order.
let worker = null;
function startWorker() {
  const w = { child: spawn(tool, ["live", folder, "--square", square], { stdio: ["pipe", "pipe", "inherit"] }),
              hello: null, pending: [], buf: "" };
  w.child.on("error", (err) => { w.failed = err.message; for (const p of w.pending.splice(0)) p.reject(err); });
  w.child.on("exit", () => {
    for (const p of w.pending.splice(0)) p.reject(new Error("the live worker stopped"));
    if (worker === w) worker = null;
  });
  w.child.stdout.on("data", (d) => {
    w.buf += d;
    let i;
    while ((i = w.buf.indexOf("\n")) >= 0) {
      const line = JSON.parse(w.buf.slice(0, i));
      w.buf = w.buf.slice(i + 1);
      if (line.ready) { w.hello = line; console.log(`live: camera ${line.camera}${line.from ? " from " + line.from : ""}`); }
      else w.pending.shift()?.resolve(line);
    }
  });
  worker = w;
}
function pose(jpeg) {
  if (!worker) startWorker();
  const w = worker;
  return new Promise((resolve, reject) => {
    w.pending.push({ resolve, reject });
    const len = Buffer.alloc(4);
    len.writeUInt32LE(jpeg.length);
    w.child.stdin.write(len);
    w.child.stdin.write(jpeg);
  });
}

// The live view's hand-shake: the phone's offer and the live page's answer.
let offer = null;
const answers = new Map();
const isLocal = (req) => ["127.0.0.1", "::1", "::ffff:127.0.0.1"].includes(req.socket.remoteAddress);
const body = async (req, max) => {
  const chunks = [];
  let size = 0;
  for await (const chunk of req) {
    size += chunk.length;
    if (size > max) throw new Error("too large");
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
};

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
    if (url.pathname.startsWith("/live/") && url.pathname !== "/live/offer" && url.pathname !== "/live/answer" && !isLocal(req)) {
      return send(res, 403, "text/plain", "only on this computer");
    }
    if (req.method === "GET" && (url.pathname === "/live" || url.pathname === "/live.html")) {
      if (!isLocal(req)) return send(res, 403, "text/plain", "only on this computer");
      return send(res, 200, "text/html; charset=utf-8", await readFile(join(here, "live.html")));
    }
    if (req.method === "GET" && url.pathname.startsWith("/vendor/")) {
      if (!isLocal(req)) return send(res, 403, "text/plain", "only on this computer");
      const name = url.pathname.slice("/vendor/".length);
      const file = name.startsWith("addons/")
        ? resolve(three, "examples/jsm", name.slice("addons/".length))
        : resolve(three, "build", name);
      if (!file.startsWith(three + "/") || !file.endsWith(".js")) return send(res, 404, "text/plain", "not found");
      return send(res, 200, "text/javascript; charset=utf-8", await readFile(file));
    }
    if (url.pathname === "/live/offer" && req.method === "POST") {
      if (url.searchParams.get("code") !== code) return send(res, 403, "text/plain", "wrong code");
      offer = { id: (offer?.id ?? 0) + 1, at: Date.now(), sdp: (await body(req, 64 * 1024)).toString("utf8") };
      console.log("live: the phone asks to connect");
      return send(res, 200, "application/json", JSON.stringify({ id: offer.id }));
    }
    if (url.pathname === "/live/offer" && req.method === "GET") {
      if (!isLocal(req)) return send(res, 403, "text/plain", "only on this computer");
      const after = Number(url.searchParams.get("after") || 0);
      // An offer older than a minute is from a phone that has given up waiting.
      if (!offer || offer.id <= after || Date.now() - offer.at > 60000) return send(res, 204, "text/plain", "");
      return send(res, 200, "application/json", JSON.stringify({ id: offer.id, sdp: offer.sdp }));
    }
    if (url.pathname === "/live/answer" && req.method === "POST") {
      if (!isLocal(req)) return send(res, 403, "text/plain", "only on this computer");
      answers.set(Number(url.searchParams.get("id")), (await body(req, 64 * 1024)).toString("utf8"));
      return send(res, 200, "text/plain", "ok");
    }
    if (url.pathname === "/live/answer" && req.method === "GET") {
      if (url.searchParams.get("code") !== code) return send(res, 403, "text/plain", "wrong code");
      const sdp = answers.get(Number(url.searchParams.get("id")));
      return sdp ? send(res, 200, "text/plain", sdp) : send(res, 204, "text/plain", "");
    }
    if (url.pathname === "/live/frame" && req.method === "POST") {
      try {
        const answer = await pose(await body(req, 16 * 1024 * 1024));
        return send(res, 200, "application/json", JSON.stringify({ ...answer, worker: worker?.hello ?? null }));
      } catch (err) {
        return send(res, 503, "text/plain", `${err.message} (is the trial tool built? cargo build --release -p deltax-vision --example phone_trial)`);
      }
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
      // A new camera teaching: the live worker starts again with it.
      if (name.endsWith("calibrate.dxrec") && worker) worker.child.stdin.end();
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
  console.log(`Live view on this computer: http://localhost:${port}/live`);
  const first = addresses[0];
  if (first) {
    const link = `${page}?app=${encodeURIComponent(`http://${first}:${port}`)}&code=${code}`;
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
