// Delta X Learn: teach Vision your own parts with a YOLO model, in one page.
//
//   Collect  pictures from a vision job's camera (Vision's own finder proposes boxes), from
//            files, or the ones Vision was not sure about in production
//   Label    box and name the parts (turned boxes give the angle to pick at)
//   Train    on this computer, by the plugin's helper program (learn.py, Ultralytics)
//   Test     on the pictures kept apart, at a confidence the person chooses
//   Use      a version as the finder of a vision job
//
// Kept in the plugin's own folder of the project: `labels.json`, `images/`, `models.json`,
// `models/`, `dataset/` (written for training and export), `out/` (a file on its way to a
// folder the person picks). Nothing here moves a device.
//
// Training can happen on another computer: a `.dxlearn` package carries the pictures and
// labels there, a `.dxmodel` brings the version back (pack.ts).

import { AppError, connect, type FoundPicture, type Picture, type VisionJobInfo } from "../../sdk";
import { datasetPlan, readiness, split } from "./dataset";
import { bestThreshold, evaluate, foundBox, type Predicted, type Report, type Tried } from "./evaluate";
import {
  allStraight,
  angleTowards,
  boxAt,
  boxFromDrag,
  cornerAt,
  corners,
  dragCorner,
  EMPTY,
  fromFound,
  labelled,
  MAX_CLASSES,
  moveBox,
  newProposals,
  nextFile,
  parseLabels,
  removeClass,
  straight,
  turnBox,
  turnHandle,
  type Box,
  type Kind,
  type Labels,
  type Proposal,
  type Pt,
  type Shot,
} from "./labels";
import { EMPTY_MODELS, newestFirst, nextVersion, parseModels, sameClasses, versionOf, type Models, type Version } from "./models";
import {
  fileStem,
  fingerprint,
  fromBase64,
  modelAbout,
  PACKAGE_FORMAT,
  parseModelAbout,
  parsePackage,
  readEntry,
  readZip,
  toBase64,
  ZipWriter,
  type PackageAbout,
  type Source,
  type ZipEntry,
} from "./pack";
import { isNew, lookOf, type Look } from "./similar";
import { text, type Key } from "./text";

const app = connect();
const COLOURS = ["#e8505b", "#14b1ab", "#f59e0b", "#6366f1", "#22c55e", "#ec4899", "#0ea5e9", "#a855f7"];
const TABS = ["collect", "label", "train", "test", "use"] as const;
type Tab = (typeof TABS)[number];

interface Kept {
  tab: Tab;
  job: string | null;
  useVision: boolean;
  every: number;
  max: number;
  skipSame: boolean;
  epochs: number;
  imgsz: number;
  size: "n" | "s";
  device: "auto" | "cpu";
}
const DEFAULTS: Kept = { tab: "collect", job: null, useVision: true, every: 2, max: 50, skipSame: true, epochs: 60, imgsz: 640, size: "n", device: "auto" };

interface HelperRun {
  state: "starting" | "running" | "failed" | "stopped";
  problem?: string | null;
  output?: string[];
}
interface About {
  version?: string | null;
  name?: string | null;
  at?: number;
  classes: string[];
  kind: Kind;
  map50?: number | null;
  map?: number | null;
  precision?: number | null;
  recall?: number | null;
  epochs?: number;
  imgsz?: number;
  base?: string;
  seconds?: number;
  stopped?: boolean;
  /** The confidence with the best balance on the pictures kept apart. */
  threshold?: number | null;
  /** The mark of the labels it learnt from, as the page sent it. */
  fingerprint?: string | null;
}
interface Training {
  state: "idle" | "starting" | "training" | "done" | "failed";
  epoch?: number;
  epochs?: number;
  seconds?: number;
  left?: number;
  map50?: number | null;
  history?: number[];
  download?: boolean;
  base?: string;
  message?: string;
  result?: About;
}
interface HelperState {
  python: string;
  pythonVersion: string;
  venv: string;
  ultralytics: string | null;
  torch: string | null;
  device: string | null;
  gpu: string | null;
  training: Training;
  setup: { state: "idle" | "installing" | "done" | "failed"; log: string[]; message: string | null };
  active: About | null;
  candidate: About | null;
  review: number;
  bases: Record<string, boolean>;
}
interface ReviewPicture {
  name: string;
  at: number;
  objects: Predicted[];
  url?: string;
}
type Note = { tone: "ok" | "warn" | "error"; text: string } | null;
interface PickedPackage {
  name: string;
  source: Source;
  entries: Map<string, ZipEntry>;
  about: PackageAbout;
  labels: Labels;
}

// ───────────────────────────── state ─────────────────────────────

let kept: Kept = { ...DEFAULTS };
let labels: Labels = structuredClone(EMPTY);
let models: Models = structuredClone(EMPTY_MODELS);
let jobs: VisionJobInfo[] = [];
let run: HelperRun | null = null;
let helper: HelperState | null = null;
let current = -1;
let selected = -1;
let klass = 0;
let renaming = -1;
let busy = false;
let note: Note = null;
const capture = { on: false, kept: 0, skipped: 0 };
let looks: Look[] = [];
let review: ReviewPicture[] = [];
const testing = {
  version: null as string | null,
  tried: [] as Tried[],
  progress: null as string | null,
  threshold: 0.5,
  report: null as Report | null,
  mistake: -1,
  live: null as { picture: FoundPicture; found: Box[]; visionCount: number; ms: number } | null,
};
/** A package read and found good while Learn has pictures: opened once the person says so. */
let pendingPackage: PickedPackage | null = null;
let pushing = false;
let registering = false;
const pictures = new Map<string, HTMLImageElement>();

const t = (key: Key, vars?: Record<string, string | number>) => text(app.context().language, key, vars);
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const problem = (e: unknown) => (e instanceof AppError ? `${e.code}: ${e.message}` : e instanceof Error ? e.message : String(e));
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const pct = (v: number | null | undefined) => (v === null || v === undefined ? "–" : `${Math.round(v * 100)}%`);
const shot = () => labels.shots[current] as Shot | undefined;
const colour = (c: number) => COLOURS[c % COLOURS.length];
const when = (ms: number) => new Date(ms).toLocaleString(app.context().language === "vi" ? "vi-VN" : "en-GB", { dateStyle: "short", timeStyle: "short" });

function say(tone: "ok" | "warn" | "error", value: string) {
  note = { tone, text: value };
  render();
}

async function work(job: () => Promise<void>) {
  if (busy) return;
  busy = true;
  note = null;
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

function keep(change: Partial<Kept>) {
  kept = { ...kept, ...change };
  void app.save(kept);
}

// ───────────────────────────── files ─────────────────────────────

let saveTimer = 0;
function saveLabels() {
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => void app.files.write("labels.json", { text: JSON.stringify(labels) }).catch((e) => say("error", problem(e))), 300);
}

async function saveModels() {
  await app.files.write("models.json", { text: JSON.stringify(models) });
}

async function readJson(path: string): Promise<unknown> {
  try {
    const body = await app.files.read(path);
    return JSON.parse("text" in body ? body.text : "null");
  } catch {
    return null;
  }
}

async function image(file: string): Promise<HTMLImageElement> {
  const known = pictures.get(file);
  if (known) return known;
  const body = await app.files.read(file, "base64");
  const img = new Image();
  img.src = `data:image/jpeg;base64,${"base64" in body ? body.base64 : ""}`;
  await img.decode();
  pictures.set(file, img);
  return img;
}

/** A small grey copy of a picture, for telling it from the last ones. */
function lookOfImage(img: HTMLImageElement): Look {
  const c = document.createElement("canvas");
  [c.width, c.height] = [64, 48];
  const g = c.getContext("2d", { willReadFrequently: true })!;
  g.drawImage(img, 0, 0, 64, 48);
  const rgba = g.getImageData(0, 0, 64, 48).data;
  const grey = new Uint8Array(64 * 48);
  for (let i = 0; i < grey.length; i++) grey[i] = (rgba[i * 4] * 3 + rgba[i * 4 + 1] * 6 + rgba[i * 4 + 2]) / 10;
  return lookOf(grey, 64, 48);
}

// ───────────────────────────── the helper ─────────────────────────────

async function helperJson<T>(path: string, options?: Parameters<typeof app.helper>[1]): Promise<T> {
  const answer = await app.helper(path, options);
  let value: { error?: string } | null = null;
  try {
    value = answer.text ? JSON.parse(answer.text) : null;
  } catch {
    value = null;
  }
  if (answer.status >= 400) throw new Error(value?.error ?? `${path}: ${answer.status}`);
  return value as T;
}

const ready = () => run?.state === "running" && helper !== null;
const canLearn = () => ready() && helper!.ultralytics !== null;

let pollTimer = 0;
let lastSeen = "";
async function poll() {
  window.clearTimeout(pollTimer);
  run = (await app.helperState().catch(() => null)) as HelperRun | null;
  helper = run?.state === "running" ? await helperJson<HelperState>("/state").catch(() => null) : null;
  if (helper && helper.ultralytics) {
    await registerTraining();
    await syncActive();
  }
  // Drawn again only when something changed: a page drawn under the pointer loses the click.
  const seen = JSON.stringify([run, helper, note]);
  if (seen !== lastSeen) {
    lastSeen = seen;
    render();
  }
  const quick = kept.tab === "train" || helper?.training.state === "training" || helper?.training.state === "starting" || helper?.setup.state === "installing";
  pollTimer = window.setTimeout(() => void poll(), quick ? 1500 : 5000);
}

/** The helper finds parts for Vision with the version the project uses. */
async function syncActive() {
  const v = versionOf(models, models.active);
  if (!v || pushing || helper?.active?.version === v.version) return;
  pushing = true;
  try {
    await helperJson(`/model?slot=active&version=${encodeURIComponent(v.version)}`, { method: "POST", file: v.file, timeoutMs: 300_000 });
    helper = await helperJson<HelperState>("/state");
  } catch (e) {
    note = { tone: "error", text: t("use.pushFailed", { version: v.version, why: problem(e) }) };
  } finally {
    pushing = false;
  }
}

/** The helper's slot `candidate` holds version `v` (for testing or proposing). */
async function candidate(v: Version) {
  if (helper?.candidate?.version === v.version) return;
  await helperJson(`/model?slot=candidate&version=${encodeURIComponent(v.version)}`, { method: "POST", file: v.file, timeoutMs: 300_000 });
  helper = await helperJson<HelperState>("/state");
}

/** A training the helper finished becomes a version of the project, once. */
async function registerTraining() {
  const done = helper?.training;
  const result = done?.result;
  if (registering || done?.state !== "done" || !result?.at || models.versions.some((v) => v.trainedAt === result.at)) return;
  registering = true;
  try {
    const version = nextVersion(models);
    const file = `models/${version}.pt`;
    await app.helper("/train/model", { saveTo: file, timeoutMs: 300_000 });
    const r = readiness(labels);
    const v: Version = {
      version,
      file,
      at: Date.now(),
      kind: result.kind,
      classes: result.classes,
      pictures: r.pictures,
      boxes: r.boxes,
      epochs: result.epochs ?? 0,
      imgsz: result.imgsz ?? kept.imgsz,
      base: result.base ?? null,
      map50: result.map50 ?? null,
      precision: result.precision ?? null,
      recall: result.recall ?? null,
      seconds: result.seconds ?? null,
      threshold: result.threshold ?? null,
      trainedAt: result.at,
      ...(result.fingerprint ? { fingerprint: result.fingerprint } : {}),
    };
    models.versions.push(v);
    await saveModels();
    await helperJson(`/model?slot=candidate&version=${version}`, { method: "POST", file, timeoutMs: 300_000 });
    helper = await helperJson<HelperState>("/state");
    testing.version = version;
    note = { tone: "ok", text: t("train.kept", { version }) };
  } catch (e) {
    note = { tone: "error", text: problem(e) };
  } finally {
    registering = false;
  }
}

// ───────────────────────────── collect ─────────────────────────────

/** The class a part of the job's own finder goes to: its name, added when new. */
function classFor(name: string): number {
  const i = labels.classes.findIndex((c) => c.toLowerCase() === name.trim().toLowerCase());
  if (i >= 0) return i;
  const untouched = labels.classes.length === 1 && labels.classes[0] === "part" && labels.shots.every((s) => s.boxes.length === 0);
  if (untouched && name.trim()) {
    labels.classes[0] = name.trim();
    return 0;
  }
  if (labels.classes.length >= MAX_CLASSES || !name.trim()) return 0;
  labels.classes.push(name.trim());
  return labels.classes.length - 1;
}

async function addShot(jpeg: string, width: number, height: number, source: Shot["source"], job: string | null, proposals: Proposal[] = []): Promise<Shot> {
  const file = nextFile(labels);
  await app.files.write(file, { base64: jpeg });
  const s: Shot = { file, width, height, job, at: Date.now(), source, boxes: [], ...(proposals.length ? { proposals } : {}) };
  labels.shots.push(s);
  current = labels.shots.length - 1;
  selected = -1;
  saveLabels();
  return s;
}

/** One picture of the job; false when it looked like one of the last ones and was skipped. */
async function takeOne(skipSame: boolean): Promise<boolean> {
  if (!kept.job) throw new Error(t("collect.noJob"));
  const found: FoundPicture | null = kept.useVision ? await app.visionFound(kept.job) : null;
  const shotTaken: Picture = found ?? (await app.picture(kept.job));
  const img = new Image();
  img.src = `data:image/jpeg;base64,${shotTaken.jpeg}`;
  await img.decode();
  const look = lookOfImage(img);
  if (skipSame && !isNew(look, looks)) return false;
  looks = [...looks.slice(-4), look];
  const proposals: Proposal[] =
    found?.parts.filter((p) => !p.unclear).map((p) => ({ ...fromFound(classFor(p.name), p, labels.kind), from: "vision" as const })) ?? [];
  const s = await addShot(shotTaken.jpeg, shotTaken.width, shotTaken.height, "camera", shotTaken.job, proposals);
  pictures.set(s.file, img);
  return true;
}

const shootOnce = () =>
  work(async () => {
    await takeOne(false);
  });

async function startCapture() {
  if (capture.on) return;
  Object.assign(capture, { on: true, kept: 0, skipped: 0 });
  note = null;
  render();
  try {
    while (capture.on && capture.kept < kept.max) {
      if (await takeOne(kept.skipSame)) capture.kept++;
      else capture.skipped++;
      render();
      for (let waited = 0; capture.on && waited < kept.every * 1000; waited += 200) await sleep(200);
    }
    note = { tone: "ok", text: t("collect.done", { n: capture.kept, skipped: capture.skipped }) };
  } catch (e) {
    note = { tone: "error", text: problem(e) };
  } finally {
    capture.on = false;
    render();
  }
}

/** Pictures from files: made JPEG, at most 1600 pixels wide. */
async function importFiles(files: FileList) {
  await work(async () => {
    let n = 0;
    for (const file of Array.from(files)) {
      if (!file.type.startsWith("image/")) continue;
      const bitmap = await createImageBitmap(file);
      const scale = Math.min(1, 1600 / Math.max(bitmap.width, bitmap.height));
      const c = document.createElement("canvas");
      [c.width, c.height] = [Math.round(bitmap.width * scale), Math.round(bitmap.height * scale)];
      c.getContext("2d")!.drawImage(bitmap, 0, 0, c.width, c.height);
      await addShot(c.toDataURL("image/jpeg", 0.92).split(",")[1], c.width, c.height, "import", null);
      n++;
      note = { tone: "ok", text: t("collect.imported", { n }) };
      render();
    }
  });
}

async function loadReview() {
  if (!canLearn()) return;
  const list = await helperJson<{ pictures: ReviewPicture[] }>("/review");
  const known = new Map(review.map((r) => [r.name, r.url]));
  review = list.pictures.slice(0, 48).map((r) => ({ ...r, url: known.get(r.name) }));
  render();
  for (const r of review) {
    if (r.url) continue;
    const answer = await app.helper(`/review/file?name=${r.name}`, { encoding: "base64" });
    if (answer.status === 200 && answer.base64) r.url = `data:image/jpeg;base64,${answer.base64}`;
  }
  render();
}

/** The model's classes as the labels' classes, by name. */
function classMap(classes: readonly string[]): (c: number) => number | null {
  return (c) => {
    const name = classes[c];
    const i = name === undefined ? -1 : labels.classes.findIndex((x) => x.toLowerCase() === name.toLowerCase());
    return i >= 0 ? i : null;
  };
}

function modelProposals(objects: Predicted[], classes: readonly string[], least: number): Proposal[] {
  const map = classMap(classes);
  const out: Proposal[] = [];
  for (const o of objects) {
    if (o.confidence < least) continue;
    const c = map(o.class);
    if (c === null) continue;
    const f = foundBox(o);
    const b = labels.kind === "rotated" ? f : straight(f);
    out.push({ ...b, c, from: "model", confidence: Math.round(o.confidence * 100) / 100 });
  }
  return out;
}

const addReview = (which: ReviewPicture[]) =>
  work(async () => {
    const classes = helper?.active?.classes ?? [];
    for (const r of which) {
      const answer = await app.helper(`/review/file?name=${r.name}`, { encoding: "base64" });
      if (answer.status !== 200 || !answer.base64) continue;
      const img = new Image();
      img.src = `data:image/jpeg;base64,${answer.base64}`;
      await img.decode();
      const s = await addShot(answer.base64, img.naturalWidth, img.naturalHeight, "review", null, modelProposals(r.objects, classes, 0.15));
      pictures.set(s.file, img);
      await app.helper(`/review/delete?name=${r.name}`, { method: "POST" });
    }
    review = review.filter((r) => !which.includes(r));
    await loadReview();
  });

const dropReview = (which: ReviewPicture[] | "all") =>
  work(async () => {
    if (which === "all") await app.helper("/review/clear", { method: "POST" });
    else for (const r of which) await app.helper(`/review/delete?name=${r.name}`, { method: "POST" });
    review = which === "all" ? [] : review.filter((r) => !which.includes(r));
    await loadReview();
  });

// ───────────────────────────── label ─────────────────────────────

function go(i: number) {
  if (i < 0 || i >= labels.shots.length) return;
  current = i;
  selected = -1;
  render();
}

function nextToLabel() {
  const n = labels.shots.length;
  for (let k = 1; k <= n; k++) {
    const i = (current + k) % n;
    if (!labelled(labels.shots[i])) return go(i);
  }
}

function acceptProposals() {
  const s = shot();
  if (!s?.proposals?.length) return;
  s.boxes.push(...newProposals(s.boxes, s.proposals).map(({ c, cx, cy, w, h, a }) => ({ c, cx, cy, w, h, a })));
  delete s.proposals;
  saveLabels();
  render();
}

function dropProposals() {
  const s = shot();
  if (!s) return;
  delete s.proposals;
  saveLabels();
  render();
}

/** The model the helper proposes with: the one being tried, else the one in use. */
function proposer(): { slot: "candidate" | "active"; classes: string[] } | null {
  if (helper?.candidate) return { slot: "candidate", classes: helper.candidate.classes };
  if (helper?.active) return { slot: "active", classes: helper.active.classes };
  return null;
}

const suggest = (all: boolean) =>
  work(async () => {
    const by = proposer();
    if (!by) throw new Error(t("label.noModel"));
    const targets = all ? labels.shots.filter((s) => !labelled(s)) : shot() ? [shot()!] : [];
    let n = 0;
    for (const s of targets) {
      const answer = await helperJson<{ objects: Predicted[] }>(`/predict?slot=${by.slot}&conf=0.25`, { method: "POST", file: s.file, headers: { "Content-Type": "image/jpeg" } });
      s.proposals = newProposals(s.boxes, modelProposals(answer.objects, by.classes, 0.25));
      if (!s.proposals.length) delete s.proposals;
      n++;
      note = { tone: "ok", text: t("label.suggested", { n, total: targets.length }) };
      render();
    }
    saveLabels();
  });

function setKind(kind: Kind) {
  if (kind === labels.kind) return;
  labels = kind === "box" ? allStraight(labels) : { ...labels, kind };
  saveLabels();
  render();
}

function setClass(c: number) {
  klass = c;
  const s = shot();
  if (s && selected >= 0 && s.boxes[selected]) {
    s.boxes[selected].c = c;
    saveLabels();
  }
  render();
}

function turnSelected(degrees: number) {
  const s = shot();
  if (!s || selected < 0 || labels.kind !== "rotated") return;
  s.boxes[selected] = turnBox(s.boxes[selected], degrees, s.width, s.height);
  saveLabels();
  render();
}

function deleteSelected() {
  const s = shot();
  if (!s || selected < 0) return;
  s.boxes.splice(selected, 1);
  selected = -1;
  saveLabels();
  render();
}

function deleteShot() {
  const s = shot();
  if (!s) return;
  labels.shots.splice(current, 1);
  void app.files.delete(s.file).catch(() => undefined);
  pictures.delete(s.file);
  current = Math.min(current, labels.shots.length - 1);
  selected = -1;
  saveLabels();
  render();
}

// ───────────────────────────── train ─────────────────────────────

const install = () =>
  work(async () => {
    await helperJson("/setup/install", { method: "POST" });
    void poll();
  });

const train = () =>
  work(async () => {
    const plan = datasetPlan(labels);
    if (!plan.length) throw new Error(t("train.nothing"));
    await helperJson("/dataset/reset", { method: "POST" });
    for (const [i, f] of plan.entries()) {
      note = { tone: "ok", text: t("train.sending", { i: i + 1, n: plan.length }) };
      render();
      const body = f.text !== undefined ? { text: f.text } : { file: f.from! };
      await helperJson(`/dataset/file?path=${encodeURIComponent(f.path)}`, { method: "PUT", ...body, timeoutMs: 120_000 });
    }
    await helperJson(`/train?device=${kept.device}`, {
      method: "POST",
      text: JSON.stringify({ epochs: kept.epochs, imgsz: kept.imgsz, size: kept.size, kind: labels.kind, fingerprint: fingerprint(labels) }),
      headers: { "Content-Type": "application/json" },
    });
    note = { tone: "ok", text: t("train.started") };
    void poll();
  });

const stopTraining = () =>
  work(async () => {
    await helperJson("/train/stop", { method: "POST" });
    note = { tone: "warn", text: t("train.stopping") };
  });

// ───────────────────────────── test ─────────────────────────────

const runTest = () =>
  work(async () => {
    const v = versionOf(models, testing.version) ?? newestFirst(models)[0];
    if (!v) throw new Error(t("test.noVersion"));
    testing.version = v.version;
    const { test } = split(labels);
    if (!test.length) throw new Error(t("test.noPictures"));
    await candidate(v);
    const map = classMap(v.classes);
    testing.tried = [];
    testing.mistake = -1;
    testing.live = null;
    for (const [i, s] of test.entries()) {
      testing.progress = t("test.progress", { i: i + 1, n: test.length });
      render();
      const answer = await helperJson<{ objects: Predicted[]; ms: number }>("/predict?slot=candidate&conf=0.05", {
        method: "POST",
        file: s.file,
        headers: { "Content-Type": "image/jpeg" },
      });
      const found = answer.objects.flatMap((o) => {
        const c = map(o.class);
        if (c === null) return [];
        const f = foundBox(o);
        return [{ ...(v.kind === "rotated" ? f : straight(f)), c, confidence: f.confidence }];
      });
      const truth = v.kind === "rotated" ? s.boxes : s.boxes.map(straight);
      testing.tried.push({ file: s.file, truth, found, ms: answer.ms });
    }
    testing.progress = null;
    testing.threshold = v.threshold ?? bestThreshold(testing.tried, labels.classes.length);
    testing.report = evaluate(testing.tried, labels.classes.length, testing.threshold);
  });

function rescore(threshold: number) {
  testing.threshold = Math.round(threshold * 100) / 100;
  if (testing.tried.length) testing.report = evaluate(testing.tried, labels.classes.length, testing.threshold);
  render();
}

const keepThreshold = () =>
  work(async () => {
    const v = versionOf(models, testing.version);
    if (!v) return;
    v.threshold = testing.threshold;
    await saveModels();
    note = { tone: "ok", text: t("test.thresholdKept", { version: v.version, value: testing.threshold }) };
  });

const tryLive = () =>
  work(async () => {
    const v = versionOf(models, testing.version) ?? newestFirst(models)[0];
    if (!v || !kept.job) throw new Error(t(v ? "collect.noJob" : "test.noVersion"));
    testing.version = v.version;
    await candidate(v);
    const picture = await app.visionFound(kept.job);
    const answer = await helperJson<{ objects: Predicted[]; ms: number }>(`/predict?slot=candidate&conf=${testing.threshold}`, {
      method: "POST",
      base64: picture.jpeg,
      headers: { "Content-Type": "image/jpeg" },
    });
    const found = answer.objects.map((o) => {
      const f = foundBox(o);
      return v.kind === "rotated" ? f : straight(f);
    });
    testing.live = { picture, found, visionCount: picture.parts.filter((p) => !p.unclear).length, ms: answer.ms };
    testing.mistake = -1;
  });

// ───────────────────────────── use ─────────────────────────────

const activate = (v: Version) =>
  work(async () => {
    models.active = v.version;
    await saveModels();
    if (canLearn()) await syncActive();
    note = { tone: "ok", text: t("use.active", { version: v.version }) };
  });

const removeVersion = (v: Version) =>
  work(async () => {
    models.versions = models.versions.filter((x) => x !== v);
    if (models.active === v.version) models.active = null;
    await saveModels();
    await app.files.delete(v.file).catch(() => undefined);
  });

const useForJob = () =>
  work(async () => {
    const v = versionOf(models, models.active);
    if (!v) throw new Error(t("use.noneActive"));
    if (!kept.job) throw new Error(t("collect.noJob"));
    const done = await app.useFinder(kept.job, v.classes, v.threshold ?? 0.5);
    note = { tone: "ok", text: t("use.jobDone", { job: done.name, parts: done.parts.filter((p) => p.enabled).map((p) => p.name).join(", ") }) };
    jobs = (await app.visionJobs().catch(() => jobs)).filter((j) => j.camera);
  });

/** A model trained elsewhere: a `.dxmodel` of Delta X Learn or a plain YOLO `.pt`, of any size. */
const bringModel = (picked: File) =>
  work(async () => {
    if (!canLearn()) throw new Error(t("helper.needed"));
    const source = fileSource(picked);
    const isPackage = picked.name.toLowerCase().endsWith(".dxmodel");
    const version = nextVersion(models);
    const file = `models/${version}.pt`;
    let about: ReturnType<typeof parseModelAbout> = null;
    if (isPackage) {
      const entries = await readZip(source).catch(() => []);
      const json = entries.find((e) => e.name === "model.json");
      const pt = entries.find((e) => e.name === "model.pt");
      about = json ? parseModelAbout(JSON.parse(new TextDecoder().decode(await readEntry(source, json)))) : null;
      if (!about || !pt) throw new Error(t("pack.notModel"));
      await writeBytes(file, await readEntry(source, pt));
    } else if (picked.name.toLowerCase().endsWith(".pt")) {
      await writeBytes(file, await source.read(0, source.size));
    } else {
      throw new Error(t("pack.notModel"));
    }
    let loaded: About;
    try {
      loaded = await helperJson<About>(`/model?slot=candidate&version=${version}&name=${encodeURIComponent(picked.name)}`, { method: "POST", file, timeoutMs: 300_000 });
    } catch (e) {
      await app.files.delete(file).catch(() => undefined);
      throw e;
    }
    const { format: _format, fingerprint: print, ...facts } = about ?? { format: null, fingerprint: null };
    const v: Version = about
      ? {
          ...(facts as Omit<NonNullable<typeof about>, "format" | "fingerprint">),
          version,
          file,
          at: Date.now(),
          kind: loaded.kind,
          classes: loaded.classes,
          from: picked.name,
          ...(print ? { fingerprint: print } : {}),
        }
      : {
          version,
          file,
          at: Date.now(),
          kind: loaded.kind,
          classes: loaded.classes,
          pictures: 0,
          boxes: 0,
          epochs: 0,
          imgsz: 0,
          base: picked.name,
          map50: null,
          precision: null,
          recall: null,
          seconds: null,
          threshold: null,
          imported: true,
        };
    models.versions.push(v);
    await saveModels();
    helper = await helperJson<HelperState>("/state");
    testing.version = version;
    const changed = print && print !== fingerprint(labels);
    note = changed
      ? { tone: "warn", text: `${t("use.imported", { version, classes: loaded.classes.join(", ") })} ${t("pack.labelsChanged")}` }
      : { tone: "ok", text: t("use.imported", { version, classes: loaded.classes.join(", ") }) };
  });

const exportFolder = (what: "dataset" | "models") =>
  work(async () => {
    if (what === "dataset") {
      await app.files.delete("dataset").catch(() => undefined);
      for (const f of datasetPlan(labels)) {
        const body = f.text !== undefined ? { text: f.text } : await app.files.read(f.from!, "base64");
        await app.files.write(`dataset/${f.path}`, body);
      }
    }
    const done = await app.files.export(what);
    if (done) note = { tone: "ok", text: t("use.exported", { n: done.files }) };
  });

// ───────────────────────────── packages ─────────────────────────────

/** Bytes per write: their base64 stays under the 12 MB a call carries. */
const PIECE = 6 * 1024 * 1024;

const fileSource = (file: File): Source => ({
  size: file.size,
  read: async (start, end) => new Uint8Array(await file.slice(start, end).arrayBuffer()),
});

/** A file of the plugin's folder written in pieces as its bytes come. */
function piecewise(path: string) {
  let pending: Uint8Array[] = [];
  let size = 0;
  let written = 0;
  const flush = async (limit: number) => {
    const all = new Uint8Array(size);
    pending.reduce((at, p) => (all.set(p, at), at + p.length), 0);
    await app.files.write(path, { base64: toBase64(all.subarray(0, limit)) }, written > 0);
    written += limit;
    pending = limit < size ? [all.slice(limit)] : [];
    size -= limit;
  };
  return {
    async add(bytes: Uint8Array) {
      pending.push(bytes);
      size += bytes.length;
      while (size >= PIECE) await flush(PIECE);
    },
    async close(): Promise<number> {
      if (size > 0 || written === 0) await flush(size);
      return written;
    },
  };
}

async function writeBytes(path: string, bytes: Uint8Array) {
  const out = piecewise(path);
  await out.add(bytes);
  await out.close();
}

/** Copies `out/` to a folder the person picks, then empties it; false when they cancelled. */
async function hand(): Promise<boolean> {
  try {
    return (await app.files.export("out")) !== null;
  } finally {
    await app.files.delete("out").catch(() => undefined);
  }
}

/** The pictures and labels as one `.dxlearn` file, for the computer that trains. */
const exportPackage = () =>
  work(async () => {
    if (!labels.shots.length) throw new Error(t("pack.nothing"));
    const at = Date.now();
    const name = `${fileStem(labels.classes, at)}.dxlearn`;
    await app.files.delete("out").catch(() => undefined);
    const out = piecewise(`out/${name}`);
    const zip = new ZipWriter(at);
    const about: PackageAbout = {
      format: PACKAGE_FORMAT,
      at,
      fingerprint: fingerprint(labels),
      pictures: labels.shots.length,
      boxes: labels.shots.reduce((n, s) => n + s.boxes.length, 0),
      settings: { epochs: kept.epochs, imgsz: kept.imgsz, size: kept.size },
    };
    const json = (v: unknown) => new TextEncoder().encode(JSON.stringify(v, null, 1));
    await out.add(zip.add("package.json", json(about)));
    await out.add(zip.add("labels.json", json(labels)));
    for (const [i, s] of labels.shots.entries()) {
      note = { tone: "ok", text: t("pack.writing", { i: i + 1, n: labels.shots.length }) };
      render();
      const body = await app.files.read(s.file, "base64");
      await out.add(zip.add(s.file, fromBase64("base64" in body ? body.base64 : "")));
    }
    await out.add(zip.finish());
    const size = await out.close();
    const saved = await hand();
    note = saved
      ? { tone: "ok", text: t("pack.exported", { pictures: labels.shots.length, name, mb: (size / 1024 / 1024).toFixed(1) }) }
      : { tone: "warn", text: t("pack.cancelled") };
  });

/** A picked `.dxlearn`, read and checked; asks first when it would replace pictures. */
const pickPackage = (file: File) =>
  work(async () => {
    pendingPackage = null;
    const source = fileSource(file);
    const entries = new Map((await readZip(source).catch(() => [])).map((e) => [e.name, e]));
    const aboutEntry = entries.get("package.json");
    const labelsEntry = entries.get("labels.json");
    if (!aboutEntry || !labelsEntry) throw new Error(t("pack.notPackage"));
    const json = async (e: ZipEntry) => JSON.parse(new TextDecoder().decode(await readEntry(source, e))) as unknown;
    const images = new Set([...entries.keys()].filter((name) => /^images\/[A-Za-z0-9_.-]+\.jpg$/.test(name)));
    const opened = parsePackage(await json(aboutEntry), await json(labelsEntry), images);
    if (!opened) throw new Error(t("pack.notPackage"));
    const picked = { name: file.name, source, entries, ...opened };
    if (labels.shots.length) pendingPackage = picked;
    else await openPackage(picked);
  });

/** Opens a package here: its pictures and labels take the place of Learn's in this project. */
async function openPackage(p: PickedPackage) {
  pendingPackage = null;
  await app.files.delete("images").catch(() => undefined);
  pictures.clear();
  looks = [];
  for (const [i, s] of p.labels.shots.entries()) {
    note = { tone: "ok", text: t("pack.reading", { i: i + 1, n: p.labels.shots.length }) };
    render();
    const entry = p.entries.get(s.file)!;
    if (entry.size > PIECE * 2) throw new Error(t("pack.tooBig", { name: s.file }));
    await app.files.write(s.file, { base64: toBase64(await readEntry(p.source, entry)) });
  }
  labels = p.labels;
  window.clearTimeout(saveTimer);
  await app.files.write("labels.json", { text: JSON.stringify(labels) });
  keep({ ...p.about.settings });
  current = labels.shots.length - 1;
  selected = -1;
  Object.assign(testing, { tried: [], report: null, mistake: -1, live: null });
  note = { tone: "ok", text: t("pack.opened", { pictures: p.about.pictures, boxes: p.about.boxes }) };
}

const replaceWithPackage = () =>
  work(async () => {
    if (pendingPackage) await openPackage(pendingPackage);
  });

/** A version as one `.dxmodel` file (packed by the helper: the page reads at most 12 MB). */
const exportModel = (v: Version) =>
  work(async () => {
    if (!ready()) throw new Error(t("helper.needed"));
    const name = `${fileStem(v.classes, v.at)}-${v.version}.dxmodel`;
    await app.files.delete("out").catch(() => undefined);
    const answer = await app.helper(`/pack/model?about=${encodeURIComponent(JSON.stringify(modelAbout(v)))}`, {
      method: "POST",
      file: v.file,
      saveTo: `out/${name}`,
      timeoutMs: 300_000,
    });
    if (answer.status >= 400) {
      await app.files.delete("out").catch(() => undefined);
      throw new Error(t("pack.modelFailed", { status: answer.status }));
    }
    note = (await hand()) ? { tone: "ok", text: t("pack.modelSaved", { version: v.version, name }) } : { tone: "warn", text: t("pack.cancelled") };
  });

// ───────────────────────────── drawing ─────────────────────────────

const canvas = $<HTMLCanvasElement>("canvas");
let drag:
  | { mode: "draw"; from: Pt; to: Pt }
  | { mode: "move"; from: Pt; start: Box }
  | { mode: "turn" }
  | { mode: "corner"; corner: number }
  | null = null;
let drawing = 0;

function at(event: PointerEvent): Pt {
  const r = canvas.getBoundingClientRect();
  return [((event.clientX - r.left) / r.width) * canvas.width, ((event.clientY - r.top) / r.height) * canvas.height];
}

function outline(g: CanvasRenderingContext2D, b: Box, stroke: string, line: number, dash: number[] = []) {
  const p = corners(b);
  g.setLineDash(dash);
  g.strokeStyle = stroke;
  g.lineWidth = line;
  g.beginPath();
  p.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y)));
  g.closePath();
  g.stroke();
  g.setLineDash([]);
}

function tag(g: CanvasRenderingContext2D, b: Box, name: string, fill: string, line: number) {
  const top = corners(b).reduce((m, p) => (p[1] < m[1] ? p : m));
  g.font = `${Math.round(line * 6.5)}px sans-serif`;
  const w = g.measureText(name).width + line * 4;
  g.fillStyle = fill;
  g.fillRect(top[0] - w / 2, top[1] - line * 9, w, line * 8);
  g.fillStyle = "#fff";
  g.fillText(name, top[0] - w / 2 + line * 2, top[1] - line * 2.6);
}

function chart(history: number[]) {
  const g = canvas.getContext("2d")!;
  [canvas.width, canvas.height] = [640, 320];
  const style = getComputedStyle(document.documentElement);
  g.clearRect(0, 0, 640, 320);
  g.strokeStyle = style.getPropertyValue("--line2") || "#ccc";
  g.lineWidth = 1;
  g.font = "12px sans-serif";
  g.fillStyle = style.getPropertyValue("--text3") || "#888";
  for (const v of [0, 0.5, 1]) {
    const y = 290 - v * 260;
    g.beginPath();
    g.moveTo(40, y);
    g.lineTo(630, y);
    g.stroke();
    g.fillText(`${v * 100}%`, 4, y + 4);
  }
  g.fillText(t("train.chart"), 44, 20);
  if (history.length < 1) return;
  g.strokeStyle = style.getPropertyValue("--accent") || "#2563eb";
  g.lineWidth = 2.5;
  g.beginPath();
  history.forEach((v, i) => {
    const x = 40 + (history.length > 1 ? (i / (history.length - 1)) * 590 : 0);
    const y = 290 - Math.max(0, Math.min(1, v)) * 260;
    if (i) g.lineTo(x, y);
    else g.moveTo(x, y);
  });
  g.stroke();
}

/** The picture of the tab, with its boxes. */
async function draw() {
  const ticket = ++drawing;
  const g = canvas.getContext("2d")!;
  const empty = $("empty");
  const show = (on: boolean, words = "") => {
    canvas.style.display = on ? "" : "none";
    empty.style.display = on ? "none" : "";
    empty.textContent = words;
  };
  if (kept.tab === "train") {
    const history = helper?.training.history ?? [];
    show(true);
    chart(history);
    return;
  }
  if (kept.tab === "test" && testing.live) {
    const { picture, found } = testing.live;
    const img = new Image();
    img.src = `data:image/jpeg;base64,${picture.jpeg}`;
    await img.decode();
    if (ticket !== drawing) return;
    show(true);
    [canvas.width, canvas.height] = [picture.width, picture.height];
    g.drawImage(img, 0, 0);
    const line = Math.max(2, picture.width / 320);
    for (const p of picture.parts) outline(g, fromFound(0, p, "rotated"), "#94a3b8", line, [line * 3, line * 2]);
    for (const b of found) outline(g, b, "#22c55e", line);
    return;
  }
  let s: Shot | undefined = shot();
  let mistake: Report["mistakes"][number] | null = null;
  if (kept.tab === "test") {
    mistake = testing.report?.mistakes[testing.mistake] ?? null;
    s = mistake ? labels.shots.find((x) => x.file === mistake!.file) : undefined;
  }
  if (kept.tab === "use" || !s) {
    show(false, kept.tab === "test" ? t("test.empty") : kept.tab === "use" ? t("use.empty") : t("label.none"));
    return;
  }
  const img = await image(s.file).catch(() => null);
  if (ticket !== drawing || !img) return;
  show(true);
  [canvas.width, canvas.height] = [s.width, s.height];
  g.drawImage(img, 0, 0, s.width, s.height);
  const line = Math.max(2, s.width / 320);
  if (mistake) {
    const kept_ = s.boxes;
    for (const b of kept_) outline(g, b, "#22c55e", line);
    for (const b of mistake.missed) outline(g, b, "#ef4444", line * 1.5, [line * 3, line * 2]);
    for (const b of mistake.wrong) {
      outline(g, b, "#f59e0b", line * 1.5);
      tag(g, b, `${labels.classes[b.c] ?? b.c} ${Math.round(b.confidence * 100)}%`, "#f59e0b", line);
    }
    return;
  }
  for (const p of s.proposals ?? []) {
    outline(g, p, colour(p.c), line, [line * 3, line * 2]);
    tag(g, p, `${labels.classes[p.c] ?? "?"}${p.confidence !== undefined ? ` ${Math.round(p.confidence * 100)}%` : ""} ?`, colour(p.c), line);
  }
  s.boxes.forEach((b, i) => {
    outline(g, b, colour(b.c), i === selected ? line * 2 : line);
    tag(g, b, labels.classes[b.c] ?? "?", colour(b.c), line);
  });
  const sel = s.boxes[selected];
  if (sel && kept.tab === "label") {
    g.fillStyle = "#fff";
    g.strokeStyle = colour(sel.c);
    g.lineWidth = line;
    for (const [x, y] of corners(sel)) {
      g.fillRect(x - line * 2, y - line * 2, line * 4, line * 4);
      g.strokeRect(x - line * 2, y - line * 2, line * 4, line * 4);
    }
    if (labels.kind === "rotated") {
      const [hx, hy] = turnHandle(sel, line * 10);
      g.beginPath();
      g.arc(hx, hy, line * 3, 0, Math.PI * 2);
      g.fill();
      g.stroke();
    }
  }
  if (drag?.mode === "draw") outline(g, { c: klass, cx: (drag.from[0] + drag.to[0]) / 2, cy: (drag.from[1] + drag.to[1]) / 2, w: Math.abs(drag.to[0] - drag.from[0]), h: Math.abs(drag.to[1] - drag.from[1]), a: 0 }, colour(klass), line, [line * 3, line * 2]);
}

canvas.addEventListener("pointerdown", (event) => {
  const s = shot();
  if (kept.tab !== "label" || !s) return;
  canvas.setPointerCapture(event.pointerId);
  const p = at(event);
  const line = Math.max(2, s.width / 320);
  const sel = s.boxes[selected];
  if (sel && labels.kind === "rotated") {
    const [hx, hy] = turnHandle(sel, line * 10);
    if (Math.hypot(p[0] - hx, p[1] - hy) <= line * 6) return void (drag = { mode: "turn" });
  }
  if (sel) {
    const corner = cornerAt(sel, p, line * 6);
    if (corner >= 0) return void (drag = { mode: "corner", corner });
  }
  const hit = boxAt(s.boxes, p);
  if (hit >= 0) {
    selected = hit;
    klass = s.boxes[hit].c;
    drag = { mode: "move", from: p, start: { ...s.boxes[hit] } };
    return render();
  }
  // A proposal clicked is taken.
  const proposal = boxAt(s.proposals ?? [], p);
  if (proposal >= 0) {
    const [taken] = s.proposals!.splice(proposal, 1);
    if (!s.proposals!.length) delete s.proposals;
    s.boxes.push({ c: taken.c, cx: taken.cx, cy: taken.cy, w: taken.w, h: taken.h, a: taken.a });
    selected = s.boxes.length - 1;
    saveLabels();
    return render();
  }
  selected = -1;
  drag = { mode: "draw", from: p, to: p };
  void draw();
});

canvas.addEventListener("pointermove", (event) => {
  const s = shot();
  if (!drag || !s) return;
  const p = at(event);
  if (drag.mode === "draw") drag.to = p;
  else if (drag.mode === "move") s.boxes[selected] = moveBox(drag.start, p[0] - drag.from[0], p[1] - drag.from[1], s.width, s.height);
  else if (drag.mode === "turn") s.boxes[selected] = turnBox({ ...s.boxes[selected], a: 0 }, angleTowards(s.boxes[selected], p), s.width, s.height);
  else s.boxes[selected] = dragCorner(s.boxes[selected], drag.corner, p, s.width, s.height);
  void draw();
});

canvas.addEventListener("pointerup", (event) => {
  const s = shot();
  if (!drag || !s) return;
  if (drag.mode === "draw") {
    const b = boxFromDrag(drag.from, at(event), klass, s.width, s.height);
    if (b) {
      s.boxes.push(b);
      selected = s.boxes.length - 1;
      delete s.checked;
    }
  }
  drag = null;
  saveLabels();
  render();
});

window.addEventListener("keydown", (event) => {
  // Esc is STOP: the SDK passes it on; nothing here uses it.
  if (kept.tab !== "label" || event.target instanceof HTMLInputElement || event.target instanceof HTMLSelectElement || event.metaKey || event.ctrlKey) return;
  const k = event.key;
  if (/^[1-9]$/.test(k) && Number(k) <= labels.classes.length) setClass(Number(k) - 1);
  else if (k === "ArrowLeft") go(current - 1);
  else if (k === "ArrowRight") go(current + 1);
  else if (k === "Delete" || k === "Backspace") deleteSelected();
  else if (k === "q" || k === "Q") turnSelected(event.shiftKey ? -1 : -5);
  else if (k === "e" || k === "E") turnSelected(event.shiftKey ? 1 : 5);
  else if (k === "a" || k === "A") acceptProposals();
  else if (k === "n" || k === "N") nextToLabel();
  else return;
  event.preventDefault();
});

// ───────────────────────────── the page ─────────────────────────────

function jobSelect(id: string): string {
  if (!jobs.length) return `<p class="warn">${t("collect.noJobs")}</p>`;
  return `<select id="${id}">${jobs.map((j) => `<option value="${esc(j.id)}" ${j.id === kept.job ? "selected" : ""}>${esc(j.name)}${j.finder === "plugin" ? " · " + esc(t("job.plugin")) : ""}</option>`).join("")}</select>`;
}

function helperSection(): string {
  if (!run) return `<section><h2>${t("helper.title")}</h2><p class="warn">${t("helper.none")}</p></section>`;
  const output = run.output?.length ? `<details><summary><small>${t("helper.output")}</small></summary><pre>${esc(run.output.slice(-20).join("\n"))}</pre></details>` : "";
  if (run.state !== "running" || !helper) {
    return `<section><h2>${t("helper.title")}</h2><p class="warn">${t(`helper.${run.state}` as Key)}</p>${run.problem ? `<p class="error">${esc(run.problem)}</p>` : ""}${output}</section>`;
  }
  if (!helper.ultralytics) {
    const s = helper.setup;
    return `<section><h2>${t("helper.title")}</h2>
      <p class="warn">${t("setup.missing")}</p>
      <p class="hint">${t("setup.explain", { python: helper.python, venv: helper.venv })}</p>
      <button class="btn primary" id="install" ${busy || s.state === "installing" ? "disabled" : ""}>${t("setup.install")}</button>
      ${s.state === "installing" ? `<p class="hint">${t("setup.installing")}</p>` : ""}
      ${s.state === "failed" ? `<p class="error">${esc(s.message ?? "")}</p>` : ""}
      ${s.log.length ? `<pre>${esc(s.log.join("\n"))}</pre>` : ""}
      <p class="hint">${t("setup.byHand", { venv: helper.venv })}</p>${output}</section>`;
  }
  return `<section><h2>${t("helper.title")}</h2>
    <p class="ok">${t("helper.ready", { ultralytics: helper.ultralytics, device: helper.gpu ?? t("helper.cpu") })}</p>${output}</section>`;
}

function collectSide(): string {
  const r = readiness(labels);
  const waiting = labels.shots.length - r.pictures;
  return `
  <section>
    <h2>${t("collect.camera")}</h2>
    ${jobSelect("job")}
    <label class="tick"><input type="checkbox" id="use-vision" ${kept.useVision ? "checked" : ""}>${t("collect.useVision")}</label>
    <button class="btn primary" id="shoot" ${busy || capture.on || !kept.job ? "disabled" : ""}>${t("collect.shoot")}</button>
  </section>
  <section>
    <h2>${t("collect.series")}</h2>
    <div class="row">
      <label class="field">${t("collect.every")}<input id="every" type="number" min="0.5" max="60" step="0.5" value="${kept.every}"></label>
      <label class="field">${t("collect.max")}<input id="max" type="number" min="1" max="1000" value="${kept.max}"></label>
    </div>
    <label class="tick"><input type="checkbox" id="skip-same" ${kept.skipSame ? "checked" : ""}>${t("collect.skipSame")}</label>
    <p class="hint">${t("collect.seriesHint")}</p>
    ${
      capture.on
        ? `<button class="btn" id="stop-series">${t("collect.stop")}</button><p class="hint">${t("collect.running", { n: capture.kept, skipped: capture.skipped, max: kept.max })}</p>`
        : `<button class="btn" id="start-series" ${busy || !kept.job ? "disabled" : ""}>${t("collect.start")}</button>`
    }
  </section>
  <section>
    <h2>${t("collect.files")}</h2>
    <button class="btn" id="pick-files" ${busy ? "disabled" : ""}>${t("collect.import")}</button>
    <p class="hint">${t("collect.importHint")}</p>
  </section>
  <section>
    <h2>${t("collect.review")}</h2>
    ${
      !canLearn()
        ? `<p class="hint">${t("collect.reviewNeedsHelper")}</p>`
        : `<p class="hint">${t("collect.reviewHint", { n: helper!.review })}</p>
           <div class="row"><button class="btn sm" id="review-load" ${busy ? "disabled" : ""}>${t("collect.reviewShow")}</button>
           ${review.length ? `<button class="btn sm" id="review-all" ${busy ? "disabled" : ""}>${t("collect.reviewAddAll", { n: review.length })}</button><button class="btn sm danger" id="review-clear" ${busy ? "disabled" : ""}>${t("collect.reviewClear")}</button>` : ""}</div>
           <div class="thumbs">${review
             .map(
               (r, i) => `<figure>${r.url ? `<img src="${r.url}" data-review-add="${i}" title="${esc(t("collect.reviewAdd"))}">` : `<small>…</small>`}
               <small>${when(r.at)} · ${r.objects.length}</small><button class="btn sm" data-review-drop="${i}">${t("collect.reviewDrop")}</button></figure>`,
             )
             .join("")}</div>`
    }
  </section>
  <section>
    <h2>${t("collect.sum")}</h2>
    <p>${t("collect.counts", { n: labels.shots.length, done: r.pictures, waiting })}</p>
    ${waiting ? `<button class="btn sm" id="to-label">${t("collect.toLabel")}</button>` : ""}
  </section>`;
}

function labelSide(): string {
  const s = shot();
  const n = labels.shots.length;
  const sel = s?.boxes[selected];
  const counts = labels.classes.map((_, c) => labels.shots.reduce((m, x) => m + x.boxes.filter((b) => b.c === c).length, 0));
  const by = proposer();
  return `
  <section>
    <h2>${t("label.picture")}</h2>
    ${
      s
        ? `<div class="row"><button class="btn sm" id="prev" ${current <= 0 ? "disabled" : ""}>◀</button>
           <span class="grow">${t("label.of", { i: current + 1, n })} · <span class="mono">${esc(s.file.replace("images/", ""))}</span></span>
           <button class="btn sm" id="next" ${current >= n - 1 ? "disabled" : ""}>▶</button></div>
           <div class="row"><button class="btn sm" id="next-todo">${t("label.nextTodo", { n: labels.shots.filter((x) => !labelled(x)).length })}</button>
           <label class="tick"><input type="checkbox" id="checked" ${s.checked && !s.boxes.length ? "checked" : ""} ${s.boxes.length ? "disabled" : ""}>${t("label.noPart")}</label></div>
           <button class="btn sm danger" id="delete-shot">${t("label.deletePicture")}</button>`
        : `<p class="hint">${t("label.none")}</p>`
    }
  </section>
  <section>
    <h2>${t("label.classes")}</h2>
    <div class="list">${labels.classes
      .map((name, i) =>
        renaming === i
          ? `<div class="item on"><input id="rename" value="${esc(name)}" maxlength="40"></div>`
          : `<div class="item ${i === klass ? "on" : ""}" data-class="${i}">
          <span class="swatch" style="background:${colour(i)}"></span>${i < 9 ? `<span class="key">${i + 1}</span>` : ""}
          <span class="grow">${esc(name)}</span><small>${counts[i]}</small>
          <button class="x" data-rename="${i}" title="${esc(t("label.rename"))}">✎</button>
          ${labels.classes.length > 1 ? `<button class="x" data-remove-class="${i}" title="${esc(t("label.removeClass", { name }))}">×</button>` : ""}
        </div>`,
      )
      .join("")}</div>
    <div class="row"><input id="new-class" placeholder="${esc(t("label.newClass"))}" maxlength="40" style="flex:1"><button class="btn sm" id="add-class">${t("label.add")}</button></div>
  </section>
  <section>
    <h2>${t("label.kind")}</h2>
    <label class="tick"><input type="radio" name="kind" value="box" ${labels.kind === "box" ? "checked" : ""}>${t("label.kindBox")}</label>
    <label class="tick"><input type="radio" name="kind" value="rotated" ${labels.kind === "rotated" ? "checked" : ""}>${t("label.kindRotated")}</label>
    <p class="hint">${t(labels.kind === "rotated" ? "label.kindRotatedHint" : "label.kindBoxHint")}</p>
  </section>
  <section>
    <h2>${t("label.proposals")}</h2>
    ${s?.proposals?.length ? `<p>${t("label.proposalsHere", { n: s.proposals.length })}</p><div class="row"><button class="btn sm primary" id="accept">${t("label.accept")}</button><button class="btn sm" id="drop">${t("label.drop")}</button></div>` : `<p class="hint">${t("label.proposalsHint")}</p>`}
    <div class="row">
      <button class="btn sm" id="suggest" ${busy || !by || !s ? "disabled" : ""}>${t("label.suggest")}</button>
      <button class="btn sm" id="suggest-all" ${busy || !by ? "disabled" : ""}>${t("label.suggestAll")}</button>
    </div>
    ${by ? `<small>${t("label.suggestBy", { version: (by.slot === "candidate" ? helper?.candidate?.version : helper?.active?.version) ?? "?" })}</small>` : `<small>${t("label.noModel")}</small>`}
  </section>
  ${
    sel
      ? `<section><h2>${t("label.box")}</h2>
         <p><span class="swatch" style="display:inline-block;background:${colour(sel.c)}"></span> ${esc(labels.classes[sel.c] ?? "")} · ${Math.round(sel.w)} × ${Math.round(sel.h)} px${labels.kind === "rotated" ? ` · ${sel.a}°` : ""}</p>
         <div class="row">${labels.kind === "rotated" ? `<button class="btn sm" id="turn-left">⟲ 5°</button><button class="btn sm" id="turn-right">⟳ 5°</button>` : ""}
         <button class="btn sm danger" id="delete-box">${t("label.deleteBox")}</button></div></section>`
      : ""
  }
  <section>
    <h2>${t("label.keys")}</h2>
    <p class="hint">${t("label.keysHint")}</p>
  </section>`;
}

function trainSide(): string {
  const r = readiness(labels);
  const tr = helper?.training;
  const active = tr && (tr.state === "training" || tr.state === "starting");
  const base = `yolo26${kept.size}${labels.kind === "rotated" ? "-obb" : ""}.pt`;
  const download = canLearn() && helper!.bases[base] === false;
  const trained = tr?.result?.at ? (models.versions.find((v) => v.trainedAt === tr.result!.at) ?? null) : null;
  return `
  ${helperSection()}
  <section>
    <h2>${t("train.data")}</h2>
    <p>${t("train.counts", { pictures: r.pictures, boxes: r.boxes, test: r.test, kind: t(labels.kind === "rotated" ? "label.kindRotated" : "label.kindBox") })}</p>
    ${r.notes.map((n) => `<p class="warn">${esc(t(`note.${n.key}` as Key, n.vars))}</p>`).join("")}
  </section>
  <section>
    <h2>${t("pack.title")}</h2>
    <p class="hint">${t("pack.hint")}</p>
    ${
      pendingPackage
        ? `<p class="warn">${esc(t("pack.replace", { n: labels.shots.length, name: pendingPackage.name, pictures: pendingPackage.about.pictures }))}</p>
           <div class="row"><button class="btn sm danger" id="package-replace" ${busy ? "disabled" : ""}>${t("pack.replaceGo")}</button><button class="btn sm" id="package-cancel">${t("pack.cancel")}</button></div>`
        : `<div class="row"><button class="btn sm" id="package-export" ${busy || !labels.shots.length ? "disabled" : ""}>${t("pack.export")}</button><button class="btn sm" id="package-open" ${busy || active ? "disabled" : ""}>${t("pack.open")}</button></div>`
    }
  </section>
  <section>
    <h2>${t("train.how")}</h2>
    <div class="row">
      <label class="field">${t("train.epochs")}<input id="epochs" type="number" min="1" max="1000" value="${kept.epochs}"></label>
      <label class="field">${t("train.imgsz")}<select id="imgsz">${[320, 480, 640, 960].map((v) => `<option value="${v}" ${v === kept.imgsz ? "selected" : ""}>${v} px</option>`).join("")}</select></label>
    </div>
    <div class="row">
      <label class="field">${t("train.size")}<select id="size"><option value="n" ${kept.size === "n" ? "selected" : ""}>${t("train.sizeN")}</option><option value="s" ${kept.size === "s" ? "selected" : ""}>${t("train.sizeS")}</option></select></label>
      <label class="field">${t("train.device")}<select id="device"><option value="auto" ${kept.device === "auto" ? "selected" : ""}>${t("train.deviceAuto")}</option><option value="cpu" ${kept.device === "cpu" ? "selected" : ""}>CPU</option></select></label>
    </div>
    ${download ? `<p class="hint">${t("train.download", { base })}</p>` : ""}
    ${
      active
        ? `<button class="btn" id="stop-train" ${busy ? "disabled" : ""}>${t("train.stop")}</button>`
        : `<button class="btn primary" id="train" ${busy || !canLearn() || !r.ready ? "disabled" : ""}>${t("train.go")}</button>`
    }
  </section>
  ${
    tr && tr.state !== "idle"
      ? `<section><h2>${t("train.progress")}</h2>
         ${tr.state === "failed" ? `<p class="error">${esc(tr.message ?? "")}</p>` : ""}
         ${tr.state === "starting" ? `<p class="hint">${t(tr.download ? "train.downloading" : "train.starting", { base: tr.base ?? base })}</p>` : ""}
         ${
           tr.epochs
             ? `<div class="progress"><div style="width:${Math.round(((tr.epoch ?? 0) / tr.epochs) * 100)}%"></div></div>
                <p>${t("train.epoch", { i: tr.epoch ?? 0, n: tr.epochs })}${tr.left !== undefined && tr.state === "training" ? ` · ${t("train.left", { min: Math.max(1, Math.round(tr.left / 60)) })}` : ""}${tr.map50 !== undefined && tr.map50 !== null ? ` · mAP50 ${pct(tr.map50)}` : ""}</p>`
             : ""
         }
         ${tr.state === "done" && tr.result ? `<p class="ok">${t("train.done", { map: pct(tr.result.map50), seconds: Math.round(tr.result.seconds ?? 0) })}</p>${tr.result.threshold ? `<p class="hint">${t("train.threshold", { value: tr.result.threshold })}</p>` : ""}<div class="row"><button class="btn sm" id="to-test">${t("train.toTest")}</button>${trained ? `<button class="btn sm" data-export-model="${trained.version}" ${busy ? "disabled" : ""}>${t("train.exportModel")}</button>` : ""}</div>` : ""}
         </section>`
      : ""
  }`;
}

function testSide(): string {
  const versions = newestFirst(models);
  const v = versionOf(models, testing.version) ?? versions[0] ?? null;
  const rep = testing.report;
  const { test } = split(labels);
  return `
  ${canLearn() ? "" : helperSection()}
  <section>
    <h2>${t("test.version")}</h2>
    ${
      versions.length
        ? `<select id="test-version">${versions.map((x) => `<option value="${x.version}" ${x === v ? "selected" : ""}>${x.version} · ${when(x.at)}${x.version === models.active ? " · " + esc(t("use.inUse")) : ""}</option>`).join("")}</select>
           <button class="btn primary" id="run-test" ${busy || !canLearn() || !test.length ? "disabled" : ""}>${t("test.run", { n: test.length })}</button>
           ${testing.progress ? `<p class="hint">${esc(testing.progress)}</p>` : ""}
           ${v && !sameClasses(v.classes, labels.classes) ? `<p class="warn">${t("test.otherClasses", { classes: v.classes.join(", ") })}</p>` : ""}`
        : `<p class="hint">${t("test.noVersion")}</p>`
    }
  </section>
  ${
    rep
      ? `<section><h2>${t("test.result")}</h2>
         <label class="field">${t("test.threshold", { value: testing.threshold })}<input id="threshold" type="range" min="0.05" max="0.95" step="0.05" value="${testing.threshold}"></label>
         <div class="row"><button class="btn sm" id="best">${t("test.best", { value: bestThreshold(testing.tried, labels.classes.length) })}</button><button class="btn sm" id="keep-threshold" ${busy ? "disabled" : ""}>${t("test.keep", { version: testing.version ?? "" })}</button></div>
         <table><tr><th></th><th>${t("test.found")}</th><th>${t("test.right")}</th><th>${t("test.missed")}</th><th>${t("test.wrong")}</th></tr>
         ${labels.classes.map((name, c) => ({ name, s: rep.classes[c] })).filter((x) => x.s).map((x) => `<tr><td>${esc(x.name)}</td><td>${pct(x.s.recall)}</td><td>${pct(x.s.precision)}</td><td>${x.s.missed}</td><td>${x.s.wrong}</td></tr>`).join("")}
         <tr><td><b>${t("test.all")}</b></td><td><b>${pct(rep.all.recall)}</b></td><td><b>${pct(rep.all.precision)}</b></td><td>${rep.all.missed}</td><td>${rep.all.wrong}</td></tr></table>
         <p class="hint">${t("test.explain", { ms: Math.round(rep.ms) })}</p>
         <div class="legend"><span><i style="border-color:#22c55e"></i>${t("test.legendDrawn")}</span><span><i style="border-color:#ef4444;border-top-style:dashed"></i>${t("test.legendMissed")}</span><span><i style="border-color:#f59e0b"></i>${t("test.legendWrong")}</span></div>
         <div class="list">${rep.mistakes.map((m, i) => `<div class="item ${i === testing.mistake ? "on" : ""}" data-mistake="${i}"><span class="grow mono">${esc(m.file.replace("images/", ""))}</span><small>${t("test.mistake", { missed: m.missed.length, wrong: m.wrong.length })}</small></div>`).join("") || `<p class="ok">${t("test.noMistake")}</p>`}</div>
         </section>`
      : ""
  }
  <section>
    <h2>${t("test.live")}</h2>
    ${jobSelect("job")}
    <button class="btn" id="try-live" ${busy || !canLearn() || !v || !kept.job ? "disabled" : ""}>${t("test.tryLive")}</button>
    ${testing.live ? `<p>${t("test.liveResult", { model: testing.live.found.length, vision: testing.live.visionCount, ms: Math.round(testing.live.ms) })}</p><div class="legend"><span><i style="border-color:#22c55e"></i>${t("test.legendModel")}</span><span><i style="border-color:#94a3b8;border-top-style:dashed"></i>${t("test.legendVision")}</span></div>` : `<p class="hint">${t("test.liveHint")}</p>`}
  </section>`;
}

function useSide(): string {
  const versions = newestFirst(models);
  const active = versionOf(models, models.active);
  const inHelper = helper?.active?.version ?? null;
  return `
  ${helperSection()}
  <section>
    <h2>${t("use.now")}</h2>
    ${active ? `<p>${t("use.activeIs", { version: active.version, classes: active.classes.join(", "), threshold: active.threshold ?? 0.5 })}</p>` : `<p class="hint">${t("use.noneActive")}</p>`}
    ${active && canLearn() && inHelper !== active.version ? `<p class="warn">${t("use.notInHelper")}</p>` : ""}
    ${active && !sameClasses(active.classes, labels.classes) ? `<p class="warn">${t("use.classesDiffer")}</p>` : ""}
  </section>
  <section>
    <h2>${t("use.job")}</h2>
    ${jobSelect("job")}
    <button class="btn primary" id="use-job" ${busy || !active || !kept.job ? "disabled" : ""}>${t("use.jobGo")}</button>
    <p class="hint">${t("use.jobHint")}</p>
  </section>
  <section>
    <h2>${t("use.versions")}</h2>
    ${
      versions
        .map(
          (v) => `<div class="card ${v.version === models.active ? "on" : ""}">
        <div class="row"><b>${v.version}</b><span class="grow">${when(v.at)} · ${t(v.kind === "rotated" ? "label.kindRotated" : "label.kindBox")}</span>${v.version === models.active ? `<span class="chip ok">${t("use.inUse")}</span>` : ""}</div>
        <small>${esc(v.classes.join(", "))}</small>
        <small>${v.imported ? t("use.importedFrom", { name: v.base ?? "" }) : t("use.facts", { pictures: v.pictures, boxes: v.boxes, epochs: v.epochs, map: pct(v.map50), p: pct(v.precision), r: pct(v.recall) })}${v.from ? ` · ${esc(t("use.broughtFrom", { name: v.from }))}` : ""}${v.threshold !== null ? ` · ${t("use.threshold", { value: v.threshold })}` : ""}</small>
        <div class="row">${v.version === models.active ? "" : `<button class="btn sm primary" data-activate="${v.version}" ${busy ? "disabled" : ""}>${t("use.use")}</button>`}
        <button class="btn sm" data-test="${v.version}">${t("use.test")}</button>
        <button class="btn sm" data-export-model="${v.version}" ${busy || !ready() ? "disabled" : ""}>${t("use.exportModel")}</button>
        ${v.version === models.active ? "" : `<button class="btn sm danger" data-remove="${v.version}" ${busy ? "disabled" : ""}>${t("use.remove")}</button>`}</div>
      </div>`,
        )
        .join("") || `<p class="hint">${t("use.noVersions")}</p>`
    }
  </section>
  <section>
    <h2>${t("use.files")}</h2>
    <div class="row">
      <button class="btn sm" id="import-model" ${busy || !canLearn() ? "disabled" : ""}>${t("use.importModel")}</button>
      <button class="btn sm" id="export-models" ${busy || !versions.length ? "disabled" : ""}>${t("use.exportModels")}</button>
      <button class="btn sm" id="export-dataset" ${busy || !readiness(labels).ready ? "disabled" : ""}>${t("use.exportDataset")}</button>
    </div>
    <p class="hint">${t("use.filesHint")}</p>
  </section>`;
}

function statusChip(): { cls: string; words: string } {
  if (!run) return { cls: "warn", words: t("chip.noHelper") };
  if (run.state !== "running" || !helper) return { cls: "warn", words: t(`helper.${run.state}` as Key) };
  if (!helper.ultralytics) return { cls: "warn", words: t("chip.setup") };
  const tr = helper.training;
  if (tr.state === "training") return { cls: "ok", words: t("chip.training", { i: tr.epoch ?? 0, n: tr.epochs ?? 0 }) };
  const active = versionOf(models, models.active);
  return { cls: "ok", words: active ? t("chip.using", { version: active.version }) : t("chip.ready") };
}

// A press on the side panel holds its drawing: a button drawn again under the pointer loses
// the click. Drawn after the click, when the press ends.
let holding = false;
let held = false;
document.addEventListener("pointerdown", (e) => (holding = $("side").contains(e.target as Node)), true);
document.addEventListener(
  "pointerup",
  () => {
    holding = false;
    if (held) {
      held = false;
      window.setTimeout(render, 0);
    }
  },
  true,
);

function render() {
  if (holding) {
    held = true;
    return;
  }
  const todo = labels.shots.filter((s) => !labelled(s)).length;
  $("tabs").innerHTML = TABS.map(
    (tab) => `<button class="tab ${tab === kept.tab ? "on" : ""}" data-tab="${tab}">${t(`tab.${tab}` as Key)}${tab === "label" && todo ? `<small>${todo}</small>` : tab === "use" && models.versions.length ? `<small>${models.versions.length}</small>` : ""}</button>`,
  ).join("");
  const chip = statusChip();
  $("status").className = `chip ${chip.cls}`;
  $("status").textContent = chip.words;
  const side = { collect: collectSide, label: labelSide, train: trainSide, test: testSide, use: useSide }[kept.tab]();
  // What is being typed stays, with the caret.
  const active = document.activeElement;
  const focused = active instanceof HTMLInputElement && $("side").contains(active) ? { id: active.id, value: active.value, at: active.selectionStart } : null;
  $("side").innerHTML = side + (note ? `<section><p class="${note.tone}">${esc(note.text)}</p></section>` : "");
  $("bar").innerHTML =
    kept.tab === "label" && labels.kind === "rotated" ? `<small>${t("label.barRotated")}</small>` : kept.tab === "label" ? `<small>${t("label.barBox")}</small>` : "";
  $("under").innerHTML = "";
  wire();
  const again = focused?.id ? document.getElementById(focused.id) : null;
  if (focused && again instanceof HTMLInputElement) {
    if (again.type !== "checkbox" && again.type !== "radio") again.value = focused.value;
    again.focus();
    try {
      if (focused.at !== null) again.setSelectionRange(focused.at, focused.at);
    } catch {
      // Number fields have no caret.
    }
  }
  void draw();
}

function on(id: string, event: string, f: (e: Event) => void) {
  $(id)?.addEventListener(event, f);
}

function wire() {
  document.querySelectorAll<HTMLElement>("[data-tab]").forEach((el) =>
    el.addEventListener("click", () => {
      keep({ tab: el.dataset.tab as Tab });
      selected = -1;
      note = null;
      if (kept.tab === "collect" && canLearn()) void loadReview().catch(() => undefined);
      void poll();
      render();
    }),
  );
  on("job", "change", (e) => keep({ job: (e.target as HTMLSelectElement).value }));
  on("use-vision", "change", (e) => keep({ useVision: (e.target as HTMLInputElement).checked }));
  on("skip-same", "change", (e) => keep({ skipSame: (e.target as HTMLInputElement).checked }));
  on("every", "change", (e) => keep({ every: Math.min(60, Math.max(0.5, Number((e.target as HTMLInputElement).value) || 2)) }));
  on("max", "change", (e) => keep({ max: Math.min(1000, Math.max(1, Math.round(Number((e.target as HTMLInputElement).value)) || 50)) }));
  on("shoot", "click", () => void shootOnce());
  on("start-series", "click", () => void startCapture());
  on("stop-series", "click", () => {
    capture.on = false;
    render();
  });
  on("pick-files", "click", () => $<HTMLInputElement>("import").click());
  on("review-load", "click", () => void work(loadReview));
  on("review-all", "click", () => void addReview([...review]));
  on("review-clear", "click", () => void dropReview("all"));
  document.querySelectorAll<HTMLElement>("[data-review-add]").forEach((el) => el.addEventListener("click", () => void addReview([review[Number(el.dataset.reviewAdd)]])));
  document.querySelectorAll<HTMLElement>("[data-review-drop]").forEach((el) => el.addEventListener("click", () => void dropReview([review[Number(el.dataset.reviewDrop)]])));
  on("to-label", "click", () => {
    keep({ tab: "label" });
    nextToLabel();
    render();
  });
  // Label.
  on("prev", "click", () => go(current - 1));
  on("next", "click", () => go(current + 1));
  on("next-todo", "click", () => nextToLabel());
  on("checked", "change", (e) => {
    const s = shot();
    if (!s) return;
    if ((e.target as HTMLInputElement).checked) s.checked = true;
    else delete s.checked;
    saveLabels();
    render();
  });
  on("delete-shot", "click", () => deleteShot());
  document.querySelectorAll<HTMLElement>("[data-class]").forEach((el) => el.addEventListener("click", () => setClass(Number(el.dataset.class))));
  document.querySelectorAll<HTMLElement>("[data-rename]").forEach((el) =>
    el.addEventListener("click", (e) => {
      e.stopPropagation();
      renaming = Number(el.dataset.rename);
      render();
      $<HTMLInputElement>("rename")?.focus();
    }),
  );
  const finishRename = () => {
    const input = $<HTMLInputElement>("rename");
    const name = input?.value.trim();
    if (input && renaming >= 0 && name && !labels.classes.some((c, i) => i !== renaming && c.toLowerCase() === name.toLowerCase())) {
      labels.classes[renaming] = name;
      saveLabels();
    }
    renaming = -1;
    render();
  };
  on("rename", "blur", finishRename);
  on("rename", "keydown", (e) => {
    if ((e as KeyboardEvent).key === "Enter") finishRename();
  });
  document.querySelectorAll<HTMLElement>("[data-remove-class]").forEach((el) =>
    el.addEventListener("click", (e) => {
      e.stopPropagation();
      labels = removeClass(labels, Number(el.dataset.removeClass));
      klass = 0;
      selected = -1;
      saveLabels();
      render();
    }),
  );
  const addClass = () => {
    const input = $<HTMLInputElement>("new-class");
    const name = input.value.trim();
    if (!name || labels.classes.length >= MAX_CLASSES || labels.classes.some((c) => c.toLowerCase() === name.toLowerCase())) return;
    labels.classes.push(name);
    klass = labels.classes.length - 1;
    saveLabels();
    render();
  };
  on("add-class", "click", addClass);
  on("new-class", "keydown", (e) => {
    if ((e as KeyboardEvent).key === "Enter") addClass();
  });
  document.querySelectorAll<HTMLInputElement>("input[name=kind]").forEach((el) => el.addEventListener("change", () => setKind(el.value as Kind)));
  on("accept", "click", () => acceptProposals());
  on("drop", "click", () => dropProposals());
  on("suggest", "click", () => void suggest(false));
  on("suggest-all", "click", () => void suggest(true));
  on("turn-left", "click", () => turnSelected(-5));
  on("turn-right", "click", () => turnSelected(5));
  on("delete-box", "click", () => deleteSelected());
  // Train.
  on("install", "click", () => void install());
  on("epochs", "change", (e) => keep({ epochs: Math.min(1000, Math.max(1, Math.round(Number((e.target as HTMLInputElement).value)) || 60)) }));
  on("imgsz", "change", (e) => keep({ imgsz: Number((e.target as HTMLSelectElement).value) }));
  on("size", "change", (e) => keep({ size: (e.target as HTMLSelectElement).value === "s" ? "s" : "n" }));
  on("device", "change", (e) => keep({ device: (e.target as HTMLSelectElement).value === "cpu" ? "cpu" : "auto" }));
  on("train", "click", () => void train());
  on("stop-train", "click", () => void stopTraining());
  on("to-test", "click", () => {
    keep({ tab: "test" });
    render();
  });
  // Test.
  on("test-version", "change", (e) => {
    testing.version = (e.target as HTMLSelectElement).value;
    testing.report = null;
    testing.tried = [];
    render();
  });
  on("run-test", "click", () => void runTest());
  on("threshold", "input", (e) => rescore(Number((e.target as HTMLInputElement).value)));
  on("best", "click", () => rescore(bestThreshold(testing.tried, labels.classes.length)));
  on("keep-threshold", "click", () => void keepThreshold());
  document.querySelectorAll<HTMLElement>("[data-mistake]").forEach((el) =>
    el.addEventListener("click", () => {
      testing.mistake = Number(el.dataset.mistake);
      testing.live = null;
      render();
    }),
  );
  on("try-live", "click", () => void tryLive());
  // Use.
  on("use-job", "click", () => void useForJob());
  document.querySelectorAll<HTMLElement>("[data-activate]").forEach((el) => el.addEventListener("click", () => void activate(versionOf(models, el.dataset.activate!)!)));
  document.querySelectorAll<HTMLElement>("[data-remove]").forEach((el) => el.addEventListener("click", () => void removeVersion(versionOf(models, el.dataset.remove!)!)));
  document.querySelectorAll<HTMLElement>("[data-test]").forEach((el) =>
    el.addEventListener("click", () => {
      testing.version = el.dataset.test!;
      testing.report = null;
      testing.tried = [];
      keep({ tab: "test" });
      render();
    }),
  );
  on("import-model", "click", () => $<HTMLInputElement>("open-model").click());
  on("package-export", "click", () => void exportPackage());
  on("package-open", "click", () => $<HTMLInputElement>("open-package").click());
  on("package-replace", "click", () => void replaceWithPackage());
  on("package-cancel", "click", () => {
    pendingPackage = null;
    render();
  });
  document.querySelectorAll<HTMLElement>("[data-export-model]").forEach((b) =>
    b.addEventListener("click", () => {
      const v = versionOf(models, b.dataset.exportModel ?? null);
      if (v) void exportModel(v);
    }),
  );
  on("export-models", "click", () => void exportFolder("models"));
  on("export-dataset", "click", () => void exportFolder("dataset"));
}

$<HTMLInputElement>("import").addEventListener("change", (e) => {
  const input = e.target as HTMLInputElement;
  if (input.files?.length) void importFiles(input.files).finally(() => (input.value = ""));
});
$<HTMLInputElement>("open-package").addEventListener("change", (e) => {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = "";
  if (file) void pickPackage(file);
});
$<HTMLInputElement>("open-model").addEventListener("change", (e) => {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = "";
  if (file) void bringModel(file);
});

async function start() {
  const saved = await app.load<Partial<Kept>>().catch(() => null);
  kept = { ...DEFAULTS, ...(saved ?? {}) };
  if (!TABS.includes(kept.tab)) kept.tab = "collect";
  jobs = (await app.visionJobs().catch(() => [])).filter((j) => j.camera);
  if (!jobs.some((j) => j.id === kept.job)) kept.job = jobs[0]?.id ?? null;
  labels = parseLabels(await readJson("labels.json"));
  models = parseModels(await readJson("models.json"));
  current = labels.shots.length - 1;
  render();
  await poll();
  if (kept.tab === "collect") await loadReview().catch(() => undefined);
}

app.onContext(() => render());
void start();
