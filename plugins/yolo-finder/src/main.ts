// Delta X YOLO Finder: the page of a plugin whose helper program runs a YOLO model for Vision.
// It shows how the helper runs, loads a model into it, and tries it on a camera picture.

import { AppError, connect, type VisionJobInfo } from "../../sdk";
import { text, type Key } from "./text";

const app = connect();
const COLOURS = ["#e8505b", "#14b1ab", "#f59e0b", "#6366f1", "#22c55e", "#ec4899", "#0ea5e9", "#a855f7"];

interface HelperRun {
  state: "starting" | "running" | "failed" | "stopped";
  problem?: string | null;
  output?: string[];
}
interface ModelState {
  model: string | null;
  classes: Record<string, string>;
}
interface Found {
  class: number;
  box?: [number, number, number, number];
  rbox?: { cx: number; cy: number; w: number; h: number; angle: number };
  confidence?: number;
}

let run: HelperRun | null = null;
let model: ModelState | null = null;
let jobs: VisionJobInfo[] = [];
let job: string | null = null;
let busy = false;
let note: { tone: "ok" | "warn" | "error"; text: string } | null = null;

const t = (key: Key, vars?: Record<string, string | number>) => text(app.context().language, key, vars);
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const escape = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const problem = (e: unknown) => (e instanceof AppError ? `${e.code}: ${e.message}` : e instanceof Error ? e.message : String(e));

async function helperJson<T>(path: string, options?: Parameters<typeof app.helper>[1]): Promise<T> {
  const answer = await app.helper(path, options);
  const value = answer.text ? JSON.parse(answer.text) : null;
  if (answer.status >= 400) throw new Error(value?.error ?? `${path}: ${answer.status}`);
  return value as T;
}

async function refresh() {
  run = (await app.helperState().catch(() => null)) as HelperRun | null;
  model = run?.state === "running" ? await helperJson<ModelState>("/state").catch(() => null) : null;
  render();
}

async function work(job: () => Promise<void>) {
  if (busy) return;
  busy = true;
  render();
  try {
    await job();
  } catch (e) {
    note = { tone: "error", text: problem(e) };
  } finally {
    busy = false;
    render();
  }
}

const loadModel = () =>
  work(async () => {
    const file = await app.files.open(["pt"], "base64");
    if (!file || !("base64" in file)) return;
    note = { tone: "warn", text: t("model.loading") };
    render();
    model = await helperJson<ModelState>(`/model?name=${encodeURIComponent(file.name)}`, { method: "POST", base64: file.base64, timeoutMs: 300_000 });
    note = { tone: "ok", text: t("model.loaded", { name: file.name }) };
  });

const tryIt = () =>
  work(async () => {
    if (!job) return;
    const shot = await app.picture(job);
    const began = performance.now();
    const answer = await helperJson<{ objects: Found[] }>(`/detect?job=${encodeURIComponent(shot.job)}&width=${shot.width}&height=${shot.height}`, {
      method: "POST",
      base64: shot.jpeg,
      headers: { "Content-Type": "image/jpeg" },
    });
    const ms = Math.round(performance.now() - began);
    await draw(shot.jpeg, shot.width, shot.height, answer.objects);
    $("found").textContent = t("try.found", { n: answer.objects.length, ms });
  });

async function draw(jpeg: string, width: number, height: number, objects: Found[]) {
  const canvas = $<HTMLCanvasElement>("canvas");
  const image = new Image();
  image.src = `data:image/jpeg;base64,${jpeg}`;
  await image.decode();
  canvas.width = width;
  canvas.height = height;
  const g = canvas.getContext("2d")!;
  g.drawImage(image, 0, 0, width, height);
  const line = Math.max(2, width / 320);
  g.lineWidth = line;
  g.font = `${Math.round(line * 7)}px sans-serif`;
  for (const o of objects) {
    const colour = COLOURS[o.class % COLOURS.length];
    g.strokeStyle = colour;
    g.fillStyle = colour;
    const name = `${model?.classes[String(o.class)] ?? o.class} ${o.confidence !== undefined ? Math.round(o.confidence * 100) + "%" : ""}`;
    if (o.box) {
      const [x1, y1, x2, y2] = o.box;
      g.strokeRect(x1, y1, x2 - x1, y2 - y1);
      g.fillText(name, x1, y1 - line * 2);
    } else if (o.rbox) {
      const r = o.rbox;
      g.save();
      g.translate(r.cx, r.cy);
      g.rotate((r.angle * Math.PI) / 180);
      g.strokeRect(-r.w / 2, -r.h / 2, r.w, r.h);
      g.restore();
      g.fillText(name, r.cx, r.cy);
    }
  }
}

function render() {
  const state = run?.state ?? "stopped";
  const classes = Object.values(model?.classes ?? {});
  $("side").innerHTML = `
  <section>
    <h2>${t("helper")}</h2>
    <p class="${state === "running" ? "ok" : "warn"}">${run ? t(`helper.${state}` as Key) : t("helper.none")}</p>
    ${run?.problem ? `<p class="error">${escape(run.problem)}</p>` : ""}
    ${run?.output?.length ? `<details><summary><small>${t("helper.output")}</small></summary><pre>${escape(run.output.slice(-15).join("\n"))}</pre></details>` : ""}
  </section>
  <section>
    <h2>${t("model")}</h2>
    <p>${model?.model ? escape(t("model.in", { name: model.model, n: classes.length, classes: classes.join(", ") })) : t("model.none")}</p>
    <button class="btn primary" id="load" ${busy || state !== "running" ? "disabled" : ""}>${t("model.load")}</button>
  </section>
  <section>
    <h2>${t("use")}</h2>
    <p class="hint">${t("use.hint")}</p>
  </section>
  <section>
    <h2>${t("try")}</h2>
    ${
      jobs.length
        ? `<select id="job">${jobs.map((j) => `<option value="${escape(j.id)}" ${j.id === job ? "selected" : ""}>${escape(j.name)}</option>`).join("")}</select>
           <button class="btn" id="try" ${busy || !model?.model ? "disabled" : ""}>${t("try.go")}</button>`
        : `<p class="hint">${t("try.none")}</p>`
    }
  </section>
  ${note ? `<p class="${note.tone}">${escape(note.text)}</p>` : ""}`;
  $("load")?.addEventListener("click", () => void loadModel());
  $("try")?.addEventListener("click", () => void tryIt());
  $("job")?.addEventListener("change", (e) => {
    job = (e.target as HTMLSelectElement).value;
  });
}

async function start() {
  jobs = (await app.visionJobs().catch(() => [])).filter((j) => j.camera);
  job = jobs[0]?.id ?? null;
  await refresh();
  // The helper may still be starting, or restart.
  setInterval(() => void refresh(), 3000);
}

app.onContext(() => render());
void start();
