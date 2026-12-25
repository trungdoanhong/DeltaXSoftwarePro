// Delta X Art: a robot with a pen becomes a drawing machine. The page makes a picture
// (a pattern, a photo turned into lines, an SVG), lays it on the paper, and asks the app to
// write the GScript that draws it; the user reads that program and runs it.

import { AppError, connect, type App, type Drawing, type Project, type Robot } from "../../sdk";
import { MAX_POINTS, drawingBox, duration, heights, onRobot, penSpot, pointCount, type Pen } from "./compose";
import { cornersPaper, paperCorners, placedPaper, SIZES, tilt, type P3, type Paper, type SizeName } from "./paper";
import { fit, pattern, PATTERNS, type Art, type PatternKind, type Pt } from "./patterns";
import { photo, PHOTO_STYLES, toGray, type Gray, type PhotoStyle } from "./photo";
import { TEXT, type Lang } from "./text";

const PEN_COLORS = ["#1f2937", "#dc2626", "#2563eb"];

interface Settings {
  robot: string | null;
  size: SizeName | "custom";
  width: number;
  height: number;
  landscape: boolean;
  place: "center" | "corners";
  cx: number;
  cy: number;
  angle: number;
  z: number;
  corners: (P3 | null)[];
  margin: number;
  source: "pattern" | "photo" | "svg";
  kind: PatternKind;
  seed: number;
  detail: number;
  pens: number;
  style: PhotoStyle;
  photoDetail: number;
  contrast: number;
  penNames: string[];
  pen: Pen;
  name: string;
}

const DEFAULTS: Settings = {
  robot: null,
  size: "A5",
  width: 148,
  height: 210,
  landscape: true,
  place: "center",
  cx: 0,
  cy: 0,
  angle: 0,
  z: -400,
  corners: [null, null, null],
  margin: 10,
  source: "pattern",
  kind: "spirograph",
  seed: 7,
  detail: 4,
  pens: 2,
  style: "spiral",
  photoDetail: 5,
  contrast: 0,
  penNames: [],
  pen: { press: 0.5, lift: 8, drawSpeed: 40, travelSpeed: 120 },
  name: "",
};

let app: App;
let lang: Lang = "en";
let settings: Settings = structuredClone(DEFAULTS);
let project: Project | null = null;
let gray: Gray | null = null;
let svg: { name: string; text: string } | null = null;
let drawing: Drawing | null = null;
let problem: string | null = null;
let playing = 0;

const t = (key: keyof (typeof TEXT)["en"], vars?: Record<string, string | number>) => {
  let s: string = TEXT[lang][key] ?? TEXT.en[key];
  for (const [k, v] of Object.entries(vars ?? {})) s = s.split(`{${k}}`).join(String(v));
  return s;
};

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

function robot(): Robot | null {
  return project?.robots.find((r) => r.id === settings.robot) ?? project?.robots[0] ?? null;
}

function penName(i: number): string {
  return settings.penNames[i]?.trim() || t(`pen.${i}` as "pen.0");
}

function paper(): Paper | null {
  if (settings.place === "corners") {
    const [a, b, c] = settings.corners;
    return a && b && c ? cornersPaper(a, b, c) : null;
  }
  const [w, h] = settings.size === "custom" ? [settings.width, settings.height] : SIZES[settings.size];
  const [width, height] = settings.landscape ? [Math.max(w, h), Math.min(w, h)] : [Math.min(w, h), Math.max(w, h)];
  return placedPaper(width, height, [settings.cx, settings.cy], settings.angle, settings.z);
}

/** The picture on the paper, in paper millimetres, one list of strokes per pen. */
async function picture(p: Paper): Promise<Art> {
  const box = drawingBox(p, settings.margin);
  if (settings.source === "pattern") {
    return pattern({ kind: settings.kind, seed: settings.seed, detail: settings.detail, pens: settings.pens, ...box });
  }
  if (settings.source === "photo") {
    if (!gray) return [];
    return photo(gray, { style: settings.style, detail: settings.photoDetail, contrast: settings.contrast, ...box });
  }
  if (!svg) return [];
  const read = await app.readDrawing(svg.name, svg.text, box.width, 0.15);
  return fit([read.strokes as Pt[][]], box.width, box.height);
}

// ───────────────────────────── saving the settings ─────────────────────────────

let saveTimer = 0;
function remember() {
  clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => void app.save(settings).catch(() => {}), 600);
}

// ───────────────────────────── the drawing ─────────────────────────────

let computeId = 0;
let computeTimer = 0;
function recompute() {
  clearTimeout(computeTimer);
  computeTimer = window.setTimeout(() => void compute(), 120);
}

async function compute() {
  const id = ++computeId;
  problem = null;
  const p = paper();
  if (!p) {
    drawing = null;
    problem = t("paper.need");
    render();
    return;
  }
  try {
    const art = await picture(p);
    if (id !== computeId) return;
    if (pointCount(art) === 0) {
      drawing = null;
      problem = settings.source === "photo" ? t("photo.need") : settings.source === "svg" ? t("svg.need") : t("empty");
      render();
      return;
    }
    if (pointCount(art) > MAX_POINTS) {
      drawing = null;
      problem = t("tooMany", { n: pointCount(art), max: MAX_POINTS });
      render();
      return;
    }
    const robotLayers = onRobot(art, p);
    const h = heights(p, settings.pen);
    const r = robot();
    const result = await app.drawingProgram({
      title: title(),
      layers: robotLayers.map((strokes, i) => ({ name: penName(i), strokes })),
      drawZ: h.drawZ,
      travelZ: h.travelZ,
      drawSpeed: settings.pen.drawSpeed,
      travelSpeed: settings.pen.travelSpeed,
      surface: h.surface,
      penChange: penSpot(p),
      simulator: r?.simulated ? r.id : null,
      robot: r?.id ?? null,
      from: paperCorners(p)[0],
      workspace: r?.workspace ?? null,
    });
    if (id !== computeId) return;
    drawing = result;
  } catch (e) {
    if (id !== computeId) return;
    drawing = null;
    problem = e instanceof AppError ? e.message : String(e);
  }
  render();
}

function title(): string {
  if (settings.source === "pattern") return `${t(`pattern.${settings.kind}` as "pattern.spirograph")} #${settings.seed}`;
  if (settings.source === "photo") return t(`style.${settings.style}` as "style.spiral");
  return svg?.name ?? "SVG";
}

// ───────────────────────────── the preview ─────────────────────────────

function drawPreview(upTo = Infinity) {
  const canvas = $<HTMLCanvasElement>("preview");
  const box = canvas.parentElement!.getBoundingClientRect();
  const ratio = window.devicePixelRatio || 1;
  canvas.width = Math.max(1, Math.floor(box.width * ratio));
  canvas.height = Math.max(1, Math.floor(box.height * ratio));
  const ctx = canvas.getContext("2d")!;
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  ctx.clearRect(0, 0, box.width, box.height);
  const p = paper();
  const r = robot();
  const reach = r?.workspace?.radius ?? 0;
  const corners = p ? paperCorners(p) : [];
  const xs = [...corners.map((c) => c[0]), ...(reach ? [-reach, reach] : [])];
  const ys = [...corners.map((c) => c[1]), ...(reach ? [-reach, reach] : [])];
  if (xs.length === 0) return;
  const [minX, maxX, minY, maxY] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  const pad = 16;
  const scale = Math.min((box.width - 2 * pad) / (maxX - minX || 1), (box.height - 2 * pad) / (maxY - minY || 1));
  const ox = box.width / 2 - ((minX + maxX) / 2) * scale;
  const oy = box.height / 2 + ((minY + maxY) / 2) * scale;
  const at = ([x, y]: Pt): Pt => [ox + x * scale, oy - y * scale];
  const css = getComputedStyle(document.documentElement);
  const color = (name: string, fallback: string) => css.getPropertyValue(`--dx-${name}`).trim() || fallback;

  if (reach) {
    ctx.beginPath();
    const [cx, cy] = at([0, 0]);
    ctx.arc(cx, cy, reach * scale, 0, Math.PI * 2);
    ctx.setLineDash([4, 4]);
    ctx.strokeStyle = color("border-strong", "#999");
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.setLineDash([]);
  }
  if (corners.length) {
    ctx.beginPath();
    corners.forEach((c, i) => (i ? ctx.lineTo(...at(c)) : ctx.moveTo(...at(c))));
    ctx.closePath();
    ctx.fillStyle = "#fffdf8";
    ctx.shadowColor = "rgba(0,0,0,0.18)";
    ctx.shadowBlur = 8;
    ctx.fill();
    ctx.shadowBlur = 0;
    ctx.strokeStyle = color("border-strong", "#bbb");
    ctx.stroke();
  }
  if (!drawing) return;
  ctx.lineWidth = Math.max(0.6, Math.min(1.4, scale * 0.4));
  ctx.lineJoin = "round";
  ctx.lineCap = "round";
  let index = 0;
  let pen = 0;
  let left = drawing.layers[0]?.strokes ?? 0;
  for (const stroke of drawing.strokes) {
    while (left === 0 && pen < drawing.layers.length - 1) left = drawing.layers[++pen].strokes;
    left--;
    if (index++ >= upTo) break;
    ctx.beginPath();
    stroke.forEach((q, i) => (i ? ctx.lineTo(...at(q)) : ctx.moveTo(...at(q))));
    ctx.strokeStyle = PEN_COLORS[pen % PEN_COLORS.length];
    ctx.stroke();
  }
}

function play() {
  if (!drawing) return;
  const total = drawing.strokes.length;
  const started = performance.now();
  const run = ++playing;
  const frame = () => {
    if (run !== playing) return;
    const shown = Math.floor(((performance.now() - started) / 8000) * total);
    drawPreview(shown);
    if (shown < total) requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}

// ───────────────────────────── the page ─────────────────────────────

function field(label: string, control: string, hint = ""): string {
  return `<label class="field"><span class="label">${label}</span>${control}${hint ? `<span class="hint">${hint}</span>` : ""}</label>`;
}

function num(id: string, value: number, step = "any", extra = ""): string {
  return `<input id="${id}" type="number" step="${step}" value="${value}" ${extra}>`;
}

function options<T extends string>(values: readonly T[], selected: T, label: (v: T) => string): string {
  return values.map((v) => `<option value="${v}"${v === selected ? " selected" : ""}>${label(v)}</option>`).join("");
}

function escape(text: string): string {
  return text.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
}

function build() {
  const s = settings;
  const robots = project?.robots ?? [];
  $("controls").innerHTML = `
    <section>
      <h2>${t("robot")}</h2>
      ${robots.length
        ? field(t("robot.which"), `<select id="robot">${robots.map((r) => `<option value="${escape(r.id)}"${r.id === robot()?.id ? " selected" : ""}>${escape(r.name)} (${escape(r.modelName ?? r.model)})${r.simulated ? ` · ${t("robot.sim")}` : ""}</option>`).join("")}</select>`)
        : `<p class="note">${t("robot.none")}</p>`}
    </section>
    <section>
      <h2>${t("picture")}</h2>
      <div class="tabs" role="tablist">
        ${(["pattern", "photo", "svg"] as const).map((k) => `<button role="tab" data-source="${k}" aria-selected="${s.source === k}">${t(`source.${k}`)}</button>`).join("")}
      </div>
      <div data-show="pattern">
        ${field(t("pattern.kind"), `<select id="kind">${options(PATTERNS, s.kind, (k) => t(`pattern.${k}` as "pattern.spirograph"))}</select>`)}
        <div class="row">
          ${field(t("pattern.seed"), num("seed", s.seed, "1", 'min="0"'))}
          <button id="shuffle" class="btn">${t("pattern.shuffle")}</button>
        </div>
        ${field(t("detail"), `<input id="detail" type="range" min="1" max="10" value="${s.detail}">`)}
        ${field(t("pens"), `<select id="pens">${options(["1", "2", "3"], String(s.pens), (v) => v)}</select>`)}
      </div>
      <div data-show="photo">
        ${field(t("photo.file"), `<input id="photo" type="file" accept="image/*">`, t("photo.hint"))}
        ${field(t("photo.style"), `<select id="style">${options(PHOTO_STYLES, s.style, (k) => t(`style.${k}` as "style.spiral"))}</select>`)}
        ${field(t("detail"), `<input id="photoDetail" type="range" min="1" max="10" value="${s.photoDetail}">`)}
        ${field(t("photo.contrast"), `<input id="contrast" type="range" min="-1" max="1" step="0.1" value="${s.contrast}">`)}
      </div>
      <div data-show="svg">
        ${field(t("svg.file"), `<input id="svg" type="file" accept=".svg,.dxf,image/svg+xml">`, t("svg.hint"))}
      </div>
    </section>
    <section>
      <h2>${t("paper")}</h2>
      <div class="tabs" role="tablist">
        ${(["center", "corners"] as const).map((k) => `<button role="tab" data-place="${k}" aria-selected="${s.place === k}">${t(`place.${k}`)}</button>`).join("")}
      </div>
      <div data-place-show="center">
        <div class="row">
          ${field(t("paper.size"), `<select id="size">${options([...Object.keys(SIZES), "custom"] as (SizeName | "custom")[], s.size, (k) => (k === "custom" ? t("paper.custom") : k))}</select>`)}
          <label class="check"><input id="landscape" type="checkbox"${s.landscape ? " checked" : ""}> ${t("paper.landscape")}</label>
        </div>
        <div class="row" data-custom>
          ${field(t("paper.width"), num("width", s.width, "1", 'min="20"'))}
          ${field(t("paper.height"), num("height", s.height, "1", 'min="20"'))}
        </div>
        <div class="row">
          ${field(t("paper.cx"), num("cx", s.cx))}
          ${field(t("paper.cy"), num("cy", s.cy))}
          ${field(t("paper.angle"), num("angle", s.angle, "1"))}
        </div>
        <div class="row">
          ${field(t("paper.z"), num("z", s.z, "0.1"), t("paper.z.hint"))}
          <button id="zHere" class="btn">${t("here")}</button>
        </div>
      </div>
      <div data-place-show="corners">
        <p class="note">${t("corners.hint")}</p>
        ${[0, 1, 2].map((i) => {
          const c = s.corners[i];
          return `<div class="row corner"><span class="grow">${t(`corner.${i}` as "corner.0")}: ${c ? `<span class="mono">X${c.x} Y${c.y} Z${c.z}</span>` : `<span class="muted">${t("corner.unset")}</span>`}</span><button class="btn" data-corner="${i}">${t("here")}</button></div>`;
        }).join("")}
      </div>
      ${field(t("paper.margin"), num("margin", s.margin, "1", 'min="0"'))}
    </section>
    <section>
      <h2>${t("pen")}</h2>
      <div class="row">
        ${field(t("pen.press"), num("press", s.pen.press, "0.1", 'min="0"'), t("pen.press.hint"))}
        ${field(t("pen.lift"), num("lift", s.pen.lift, "1", 'min="2"'))}
      </div>
      <div class="row">
        ${field(t("pen.drawSpeed"), num("drawSpeed", s.pen.drawSpeed, "1", 'min="1"'))}
        ${field(t("pen.travelSpeed"), num("travelSpeed", s.pen.travelSpeed, "1", 'min="1"'))}
      </div>
      <div id="penNames"></div>
    </section>
  `;
  wire();
  showTabs();
  buildPenNames();
}

function buildPenNames() {
  const count = settings.source === "pattern" ? settings.pens : 1;
  $("penNames").innerHTML = Array.from({ length: count }, (_, i) =>
    field(`<span class="swatch" style="background:${PEN_COLORS[i]}"></span>${t("pen.name", { n: i + 1 })}`, `<input data-pen="${i}" type="text" maxlength="30" value="${escape(settings.penNames[i] ?? "")}" placeholder="${escape(penName(i))}">`),
  ).join("");
  document.querySelectorAll<HTMLInputElement>("[data-pen]").forEach((input) =>
    input.addEventListener("input", () => {
      settings.penNames[Number(input.dataset.pen)] = input.value;
      changed();
    }),
  );
}

function showTabs() {
  document.querySelectorAll<HTMLElement>("[data-show]").forEach((el) => (el.hidden = el.dataset.show !== settings.source));
  document.querySelectorAll<HTMLElement>("[data-place-show]").forEach((el) => (el.hidden = el.dataset.placeShow !== settings.place));
  document.querySelectorAll<HTMLElement>("[data-source]").forEach((el) => el.setAttribute("aria-selected", String(el.dataset.source === settings.source)));
  document.querySelectorAll<HTMLElement>("[data-place]").forEach((el) => el.setAttribute("aria-selected", String(el.dataset.place === settings.place)));
  const custom = document.querySelector<HTMLElement>("[data-custom]");
  if (custom) custom.hidden = settings.size !== "custom";
}

function changed() {
  remember();
  recompute();
}

function bindNumber(id: string, set: (value: number) => void) {
  const input = document.getElementById(id) as HTMLInputElement | null;
  input?.addEventListener("input", () => {
    const value = Number(input.value);
    if (input.value.trim() !== "" && Number.isFinite(value)) {
      set(value);
      changed();
    }
  });
}

async function penNow(): Promise<P3 | null> {
  try {
    project = await app.project();
  } catch (e) {
    say(e instanceof AppError ? e.message : String(e), true);
    return null;
  }
  const position = robot()?.position;
  if (!position) {
    say(t("here.none"), true);
    return null;
  }
  return { x: round(position.x), y: round(position.y), z: round(position.z) };
}

function round(v: number): number {
  return Math.round(v * 100) / 100;
}

function wire() {
  const s = settings;
  $("robot")?.addEventListener("change", (e) => {
    s.robot = (e.target as HTMLSelectElement).value;
    changed();
  });
  document.querySelectorAll<HTMLElement>("[data-source]").forEach((b) =>
    b.addEventListener("click", () => {
      s.source = b.dataset.source as Settings["source"];
      showTabs();
      buildPenNames();
      changed();
    }),
  );
  document.querySelectorAll<HTMLElement>("[data-place]").forEach((b) =>
    b.addEventListener("click", () => {
      s.place = b.dataset.place as Settings["place"];
      showTabs();
      changed();
    }),
  );
  $("kind").addEventListener("change", (e) => {
    s.kind = (e.target as HTMLSelectElement).value as PatternKind;
    changed();
  });
  bindNumber("seed", (v) => (s.seed = Math.max(0, Math.round(v))));
  $("shuffle").addEventListener("click", () => {
    s.seed = Math.floor(Math.random() * 100000);
    ($("seed") as HTMLInputElement).value = String(s.seed);
    changed();
  });
  bindNumber("detail", (v) => (s.detail = v));
  $("pens").addEventListener("change", (e) => {
    s.pens = Number((e.target as HTMLSelectElement).value);
    buildPenNames();
    changed();
  });
  $("style").addEventListener("change", (e) => {
    s.style = (e.target as HTMLSelectElement).value as PhotoStyle;
    changed();
  });
  bindNumber("photoDetail", (v) => (s.photoDetail = v));
  bindNumber("contrast", (v) => (s.contrast = v));
  $<HTMLInputElement>("photo").addEventListener("change", async (e) => {
    const file = (e.target as HTMLInputElement).files?.[0];
    if (!file) return;
    try {
      const bitmap = await createImageBitmap(file);
      const scale = Math.min(1, 400 / Math.max(bitmap.width, bitmap.height));
      const [w, h] = [Math.max(1, Math.round(bitmap.width * scale)), Math.max(1, Math.round(bitmap.height * scale))];
      const canvas = new OffscreenCanvas(w, h);
      const ctx = canvas.getContext("2d")!;
      ctx.drawImage(bitmap, 0, 0, w, h);
      gray = toGray(ctx.getImageData(0, 0, w, h).data, w, h);
      recompute();
    } catch {
      say(t("photo.bad"), true);
    }
  });
  $<HTMLInputElement>("svg").addEventListener("change", async (e) => {
    const file = (e.target as HTMLInputElement).files?.[0];
    if (!file) return;
    svg = { name: file.name, text: await file.text() };
    recompute();
  });
  $("size").addEventListener("change", (e) => {
    s.size = (e.target as HTMLSelectElement).value as Settings["size"];
    showTabs();
    changed();
  });
  $<HTMLInputElement>("landscape").addEventListener("change", (e) => {
    s.landscape = (e.target as HTMLInputElement).checked;
    changed();
  });
  bindNumber("width", (v) => (s.width = v));
  bindNumber("height", (v) => (s.height = v));
  bindNumber("cx", (v) => (s.cx = v));
  bindNumber("cy", (v) => (s.cy = v));
  bindNumber("angle", (v) => (s.angle = v));
  bindNumber("z", (v) => (s.z = v));
  bindNumber("margin", (v) => (s.margin = Math.max(0, v)));
  bindNumber("press", (v) => (s.pen.press = Math.max(0, v)));
  bindNumber("lift", (v) => (s.pen.lift = Math.max(2, v)));
  bindNumber("drawSpeed", (v) => (s.pen.drawSpeed = Math.max(1, v)));
  bindNumber("travelSpeed", (v) => (s.pen.travelSpeed = Math.max(1, v)));
  $("zHere").addEventListener("click", async () => {
    const here = await penNow();
    if (!here) return;
    s.z = here.z;
    ($("z") as HTMLInputElement).value = String(here.z);
    changed();
  });
  document.querySelectorAll<HTMLElement>("[data-corner]").forEach((b) =>
    b.addEventListener("click", async () => {
      const here = await penNow();
      if (!here) return;
      const i = Number(b.dataset.corner);
      s.corners[i] = here;
      try {
        await app.savePoint({ name: `ArtPaper${i + 1}`, ...here });
      } catch (e) {
        say(e instanceof AppError ? e.message : String(e), true);
      }
      build();
      changed();
    }),
  );
}

function render() {
  const s = $("summary");
  const create = $<HTMLButtonElement>("create");
  const p = paper();
  const lines: string[] = [];
  if (drawing) {
    const st = drawing.stats;
    lines.push(
      `<div class="stats"><span><b>${st.strokes}</b> ${t("stat.strokes")}</span><span><b>${(st.drawn / 1000).toFixed(1)}</b> ${t("stat.meters")}</span><span><b>${duration(drawing.seconds, { h: t("unit.h"), min: t("unit.min"), s: t("unit.s") })}</b> ${t("stat.time")}</span></div>`,
    );
    if (drawing.layers.length > 1) lines.push(`<p class="note">${t("stat.pens", { pens: drawing.layers.map((l) => l.name).join(", ") })}</p>`);
    if (drawing.reach.outside > 0) lines.push(`<p class="warn">${t("warn.outside", { n: drawing.reach.outside })}</p>`);
    if (drawing.reach.height) lines.push(`<p class="warn">${t("warn.height")}</p>`);
  }
  if (p && tilt(p) >= 0.05) lines.push(`<p class="note">${t("paper.tilt", { mm: tilt(p).toFixed(2) })}</p>`);
  if (problem) lines.push(`<p class="note">${escape(problem)}</p>`);
  const r = robot();
  if (r && !r.simulated && drawing) lines.push(`<p class="note">${t("real")}</p>`);
  s.innerHTML = lines.join("");
  create.disabled = !drawing || !project?.robots.length;
  $<HTMLButtonElement>("play").disabled = !drawing;
  drawPreview();
}

let sayTimer = 0;
function say(text: string, bad = false) {
  const el = $("say");
  el.textContent = text;
  el.className = bad ? "say bad" : "say";
  el.hidden = false;
  clearTimeout(sayTimer);
  sayTimer = window.setTimeout(() => (el.hidden = true), 6000);
}

async function createProgram() {
  if (!drawing) return;
  const name = ($("name") as HTMLInputElement).value.trim() || t("program.default");
  settings.name = name;
  remember();
  try {
    const made = await app.saveProgram({ name, source: drawing.source, device: robot()?.id ?? null });
    say(t("program.made", { name: made.name || made.id }));
    await app.openProgram(made.id);
  } catch (e) {
    say(e instanceof AppError ? e.message : String(e), true);
  }
}

function frame() {
  document.body.innerHTML = `
    <main>
      <aside id="controls"></aside>
      <div class="stage">
        <div class="canvas"><canvas id="preview"></canvas></div>
        <div id="summary"></div>
        <div class="actions">
          <button id="play" class="btn">${t("play")}</button>
          <input id="name" type="text" maxlength="80" placeholder="${escape(t("program.default"))}" value="${escape(settings.name)}">
          <button id="create" class="btn primary">${t("create")}</button>
        </div>
        <p class="note small">${t("after")}</p>
        <div id="say" class="say" hidden></div>
      </div>
    </main>`;
  $("play").addEventListener("click", play);
  $("create").addEventListener("click", () => void createProgram());
  new ResizeObserver(() => drawPreview()).observe($("preview").parentElement!);
  build();
}

/** The project changed in the app: show its robots again, and redraw for the one chosen. */
async function reread() {
  const robots = (list: Project | null) => JSON.stringify(list?.robots.map((r) => [r.id, r.name, r.model, r.simulated]) ?? []);
  const before = robots(project);
  try {
    project = await app.project();
  } catch {
    return;
  }
  if (robots(project) !== before) build();
  await compute();
}

async function start() {
  app = connect();
  lang = app.context().language;
  app.onContext((c) => {
    // Context may arrive before the initial project and settings have loaded.
    if (!document.getElementById("preview")) return;
    if (c.language !== lang) {
      lang = c.language;
      frame();
      render();
    } else drawPreview();
  });
  app.onProjectChange(() => void reread());
  try {
    project = await app.project();
  } catch {
    project = null;
  }
  let kept: Partial<Settings> | null = null;
  try {
    kept = await app.load<Partial<Settings>>();
  } catch {
    // Nothing kept: the defaults.
  }
  if (kept) settings = { ...structuredClone(DEFAULTS), ...kept, pen: { ...DEFAULTS.pen, ...(kept.pen ?? {}) } };
  else {
    // A first guess for the paper: halfway down the robot's reach. The program will not run
    // on a real robot before its heights were checked.
    const ws = robot()?.workspace;
    if (ws) settings.z = Math.round((ws.zMin + ws.zMax) / 2);
  }
  lang = app.context().language;
  frame();
  await compute();
}

void start();
