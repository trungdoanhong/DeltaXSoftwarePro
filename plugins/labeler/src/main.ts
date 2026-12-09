// Delta X Label: pictures from a vision job's camera, boxed and named, become a YOLO dataset
// and, on a training computer, a model. Everything is kept in the plugin's own folder of the
// project (`labels.json`, `images/`, `dataset/`, `models/`); nothing moves a device.

import { AppError, connect, type VisionJobInfo } from "../../sdk";
import { boxFrom, counts, datasetPlan, EMPTY, nextFile, parseLabels, removeClass, type Labels, type Shot } from "./dataset";
import { text, type Key } from "./text";

const app = connect();
/** Where trainer/trainer.py answers: the address plugin.json names. */
const TRAINER = "http://127.0.0.1:8855";
const COLOURS = ["#e8505b", "#14b1ab", "#f59e0b", "#6366f1", "#22c55e", "#ec4899", "#0ea5e9", "#a855f7"];

let labels: Labels = structuredClone(EMPTY);
let jobs: VisionJobInfo[] = [];
let job: string | null = null;
let current = -1;
let selected = -1;
let klass = 0;
let busy = false;
let note: { tone: "ok" | "warn" | "error"; text: string } | null = null;
let epochs = 50;
let training: string | null = null;
let trained = false;
const pictures = new Map<string, HTMLImageElement>();

const t = (key: Key, vars?: Record<string, string | number>) => text(app.context().language, key, vars);
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const escape = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

function say(tone: "ok" | "warn" | "error", value: string) {
  note = { tone, text: value };
  render();
}

async function saveLabels() {
  await app.files.write("labels.json", { text: JSON.stringify(labels) });
}

async function picture(shot: Shot): Promise<HTMLImageElement> {
  const kept = pictures.get(shot.file);
  if (kept) return kept;
  const body = await app.files.read(shot.file, "base64");
  const image = new Image();
  image.src = `data:image/jpeg;base64,${"base64" in body ? body.base64 : ""}`;
  await image.decode();
  pictures.set(shot.file, image);
  return image;
}

async function run(work: () => Promise<void>) {
  if (busy) return;
  busy = true;
  render();
  try {
    await work();
  } catch (e) {
    say("error", e instanceof AppError ? `${e.code}: ${e.message}` : message(e));
  } finally {
    busy = false;
    render();
  }
}

const shoot = () =>
  run(async () => {
    if (!job) return;
    const shot = await app.picture(job);
    const file = nextFile(labels);
    await app.files.write(file, { base64: shot.jpeg });
    labels.shots.push({ file, width: shot.width, height: shot.height, job: shot.job, at: shot.at, boxes: [] });
    current = labels.shots.length - 1;
    selected = -1;
    await saveLabels();
    note = null;
  });

/** Write `dataset/` from the labels; returns its files. */
async function writeDataset(): Promise<string[]> {
  await app.files.delete("dataset").catch(() => undefined);
  const plan = datasetPlan(labels);
  for (const file of plan) {
    const body = file.text !== undefined ? { text: file.text } : await app.files.read(file.from!, "base64");
    await app.files.write(`dataset/${file.path}`, body);
  }
  return plan.map((f) => f.path);
}

const exportDataset = () =>
  run(async () => {
    const files = await writeDataset();
    const done = await app.files.export("dataset");
    if (done) say("ok", t("export.done", { n: files.length }));
  });

async function trainer<T>(path: string, options?: Parameters<typeof app.fetch>[1]): Promise<T> {
  const answer = await app.fetch(`${TRAINER}${path}`, options);
  if (answer.status >= 400) throw new Error(`${path}: ${answer.status} ${answer.text ?? ""}`);
  return (answer.text ? JSON.parse(answer.text) : null) as T;
}

const train = () =>
  run(async () => {
    try {
      await trainer("/status");
    } catch {
      return say("warn", t("train.unreachable", { address: TRAINER }));
    }
    trained = false;
    const files = await writeDataset();
    await trainer("/reset", { method: "POST" });
    for (const [i, path] of files.entries()) {
      training = t("train.sending", { i: i + 1, n: files.length });
      render();
      await trainer(`/files?path=${encodeURIComponent(path)}`, { method: "PUT", file: `dataset/${path}` });
    }
    await trainer(`/train?epochs=${epochs}`, { method: "POST" });
    for (;;) {
      const status = await trainer<{ state: string; epoch?: number; epochs?: number; message?: string }>("/status");
      training = t("train.status", { status: status.epoch ? `${status.epoch} / ${status.epochs}` : status.state });
      render();
      if (status.state === "done") break;
      if (status.state === "failed") throw new Error(status.message ?? "training failed");
      await new Promise((r) => setTimeout(r, 2000));
    }
    await app.fetch(`${TRAINER}/model`, { saveTo: "models/best.pt", timeoutMs: 120_000 });
    training = null;
    trained = true;
    say("ok", t("train.done"));
  }).finally(() => {
    training = null;
    render();
  });

const saveModel = () =>
  run(async () => {
    const model = await app.files.read("models/best.pt", "base64");
    const done = await app.files.save("best.pt", model);
    if (done) say("ok", t("train.saved", { name: done.name }));
  });

// ───────────────────────────── drawing ─────────────────────────────

const canvas = $<HTMLCanvasElement>("canvas");
let drag: { from: [number, number]; to: [number, number] } | null = null;

function at(event: PointerEvent): [number, number] {
  const r = canvas.getBoundingClientRect();
  return [((event.clientX - r.left) / r.width) * canvas.width, ((event.clientY - r.top) / r.height) * canvas.height];
}

async function draw() {
  const g = canvas.getContext("2d")!;
  const shot = labels.shots[current];
  $("draw-hint").textContent = shot ? t("draw", { name: labels.classes[klass] ?? "" }) : t("draw.none");
  if (!shot) {
    g.clearRect(0, 0, canvas.width, canvas.height);
    return;
  }
  const image = await picture(shot);
  if (labels.shots[current] !== shot) return;
  canvas.width = shot.width;
  canvas.height = shot.height;
  g.drawImage(image, 0, 0, shot.width, shot.height);
  const line = Math.max(2, shot.width / 320);
  g.font = `${Math.round(line * 7)}px sans-serif`;
  shot.boxes.forEach((b, i) => {
    const colour = COLOURS[b.c % COLOURS.length];
    g.lineWidth = i === selected ? line * 2 : line;
    g.strokeStyle = colour;
    g.strokeRect(b.x, b.y, b.w, b.h);
    const name = labels.classes[b.c] ?? "?";
    const w = g.measureText(name).width + line * 4;
    g.fillStyle = colour;
    g.fillRect(b.x, b.y - line * 9, w, line * 9);
    g.fillStyle = "#fff";
    g.fillText(name, b.x + line * 2, b.y - line * 2);
  });
  if (drag) {
    g.setLineDash([line * 3, line * 2]);
    g.strokeStyle = COLOURS[klass % COLOURS.length];
    g.lineWidth = line;
    g.strokeRect(drag.from[0], drag.from[1], drag.to[0] - drag.from[0], drag.to[1] - drag.from[1]);
    g.setLineDash([]);
  }
}

canvas.addEventListener("pointerdown", (event) => {
  if (!labels.shots[current]) return;
  canvas.setPointerCapture(event.pointerId);
  const p = at(event);
  drag = { from: p, to: p };
});
canvas.addEventListener("pointermove", (event) => {
  if (!drag) return;
  drag.to = at(event);
  void draw();
});
canvas.addEventListener("pointerup", (event) => {
  const shot = labels.shots[current];
  if (!drag || !shot) return;
  const { from } = drag;
  const to = at(event);
  drag = null;
  const box = boxFrom(from, to, klass, shot.width, shot.height);
  if (box) {
    shot.boxes.push(box);
    selected = shot.boxes.length - 1;
    void saveLabels();
  } else {
    // A click: the smallest box under it.
    const hits = shot.boxes.map((b, i) => ({ b, i })).filter(({ b }) => to[0] >= b.x && to[0] <= b.x + b.w && to[1] >= b.y && to[1] <= b.y + b.h);
    hits.sort((a, b) => a.b.w * a.b.h - b.b.w * b.b.h);
    selected = hits[0]?.i ?? -1;
  }
  render();
});
window.addEventListener("keydown", (event) => {
  const shot = labels.shots[current];
  if ((event.key === "Delete" || event.key === "Backspace") && shot && selected >= 0 && !(event.target instanceof HTMLInputElement)) {
    shot.boxes.splice(selected, 1);
    selected = -1;
    void saveLabels();
    render();
  }
});

// ───────────────────────────── the side ─────────────────────────────

function side(): string {
  const n = counts(labels);
  const withBoxes = labels.shots.filter((s) => s.boxes.length).length;
  const boxes = n.reduce((a, b) => a + b, 0);
  return `
  <section>
    <h2>${t("job")}</h2>
    ${
      jobs.length
        ? `<select id="job">${jobs.map((j) => `<option value="${escape(j.id)}" ${j.id === job ? "selected" : ""}>${escape(j.name)}</option>`).join("")}</select>
           <button class="btn primary" id="shoot" ${busy || !job ? "disabled" : ""}>${t("shoot")}</button>
           <p class="hint">${t("shoot.hint")}</p>`
        : `<p class="warn">${t("job.none")}</p>`
    }
  </section>
  <section>
    <h2>${t("classes")}</h2>
    <div class="list">${labels.classes
      .map(
        (name, i) => `<div class="item ${i === klass ? "on" : ""}" data-class="${i}">
          <span class="swatch" style="background:${COLOURS[i % COLOURS.length]}"></span>
          <span class="grow">${escape(name)}</span><small>${n[i]}</small>
          ${labels.classes.length > 1 ? `<button class="x" data-remove-class="${i}" title="${escape(t("class.remove", { name }))}">×</button>` : ""}
        </div>`,
      )
      .join("")}</div>
    <div class="row"><input id="new-class" placeholder="${escape(t("class.new"))}" maxlength="40"><button class="btn" id="add-class">${t("class.add")}</button></div>
  </section>
  <section>
    <h2>${t("pictures", { n: labels.shots.length })}</h2>
    <div class="list">${
      labels.shots
        .map(
          (s, i) => `<div class="item ${i === current ? "on" : ""}" data-shot="${i}">
            <span class="grow mono">${escape(s.file.replace("images/", ""))}</span><small>${t("boxes", { n: s.boxes.length })}</small>
            <button class="x" data-remove-shot="${i}" title="${escape(t("picture.remove"))}">×</button>
          </div>`,
        )
        .reverse()
        .join("") || `<p class="hint">${t("pictures.none")}</p>`
    }</div>
  </section>
  <section>
    <h2>${t("dataset")}</h2>
    <p class="hint">${t("dataset.counts", { pictures: withBoxes, boxes })}</p>
    <button class="btn" id="export" ${busy || !withBoxes ? "disabled" : ""}>${t("export")}</button>
  </section>
  <section>
    <h2>${t("train")}</h2>
    <p class="hint">${t("train.hint", { address: TRAINER })}</p>
    <label class="row"><small>${t("train.epochs")}</small><input id="epochs" type="number" min="1" max="1000" value="${epochs}" style="width:90px"></label>
    <button class="btn primary" id="train" ${busy || !withBoxes ? "disabled" : ""}>${t("train.send")}</button>
    ${training ? `<p class="hint">${escape(training)}</p>` : ""}
    ${trained ? `<button class="btn" id="save-model" ${busy ? "disabled" : ""}>${t("train.save")}</button>` : ""}
  </section>
  ${note ? `<p class="${note.tone}">${escape(note.text)}</p>` : ""}`;
}

function render() {
  $("side").innerHTML = side();
  void draw();
  $("job")?.addEventListener("change", (e) => {
    job = (e.target as HTMLSelectElement).value;
    void app.save({ job });
  });
  $("shoot")?.addEventListener("click", () => void shoot());
  $("export")?.addEventListener("click", () => void exportDataset());
  $("train")?.addEventListener("click", () => void train());
  $("save-model")?.addEventListener("click", () => void saveModel());
  $<HTMLInputElement>("epochs")?.addEventListener("change", (e) => {
    epochs = Math.max(1, Math.min(1000, Math.round(Number((e.target as HTMLInputElement).value)) || 50));
  });
  const add = () => {
    const input = $<HTMLInputElement>("new-class");
    const name = input.value.trim();
    if (!name || labels.classes.includes(name)) return;
    labels.classes.push(name);
    klass = labels.classes.length - 1;
    void saveLabels();
    render();
  };
  $("add-class")?.addEventListener("click", add);
  $<HTMLInputElement>("new-class")?.addEventListener("keydown", (e) => {
    if (e.key === "Enter") add();
  });
  document.querySelectorAll<HTMLElement>("[data-class]").forEach((el) =>
    el.addEventListener("click", () => {
      klass = Number(el.dataset.class);
      const shot = labels.shots[current];
      // Selected box: give it this class.
      if (shot && selected >= 0) {
        shot.boxes[selected].c = klass;
        void saveLabels();
      }
      render();
    }),
  );
  document.querySelectorAll<HTMLElement>("[data-remove-class]").forEach((el) =>
    el.addEventListener("click", (e) => {
      e.stopPropagation();
      labels = removeClass(labels, Number(el.dataset.removeClass));
      klass = 0;
      selected = -1;
      void saveLabels();
      render();
    }),
  );
  document.querySelectorAll<HTMLElement>("[data-shot]").forEach((el) =>
    el.addEventListener("click", () => {
      current = Number(el.dataset.shot);
      selected = -1;
      render();
    }),
  );
  document.querySelectorAll<HTMLElement>("[data-remove-shot]").forEach((el) =>
    el.addEventListener("click", (e) => {
      e.stopPropagation();
      const i = Number(el.dataset.removeShot);
      const [gone] = labels.shots.splice(i, 1);
      void app.files.delete(gone.file).catch(() => undefined);
      pictures.delete(gone.file);
      current = Math.min(current, labels.shots.length - 1);
      selected = -1;
      void saveLabels();
      render();
    }),
  );
}

async function start() {
  try {
    jobs = (await app.visionJobs()).filter((j) => j.camera);
  } catch (e) {
    say("error", message(e));
  }
  const kept = await app.load<{ job?: string }>().catch(() => null);
  job = jobs.find((j) => j.id === kept?.job)?.id ?? jobs[0]?.id ?? null;
  try {
    const body = await app.files.read("labels.json");
    labels = parseLabels(JSON.parse("text" in body ? body.text : "null"));
  } catch {
    labels = structuredClone(EMPTY);
  }
  current = labels.shots.length - 1;
  render();
}

app.onContext(() => render());
void start();
