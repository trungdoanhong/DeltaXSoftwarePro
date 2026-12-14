import { connect, type DeviceInfo, type Robot } from "../../sdk";
import { length, limit, preview, problem, sample, sourceState, validJob, type Job, type Point } from "./model";
import { words } from "./text";
import { iso, scene } from "./view";

const app = connect();
const el = (id: string) => document.getElementById(id)!;
const fmt = (n: number) => String(Number(n.toFixed(2)));
let lang = app.context().language;
let job = sample();
const undo: Job[] = [];
let arm: Robot | undefined;
let power: DeviceInfo | undefined;
let arms: Robot[] = [];
let sources: DeviceInfo[] = [];
let reading: Promise<void> | null = null;
let readError = false;
let busy = false;
let view = { ...iso };
let revision = 0;
let save = Promise.resolve();
const active = () => job.seams[job.selected];
const title = (i: number) => words[lang].seam + " " + String(i+1).padStart(2,"0");
const points = () => [active().start,active().end].map(([x,y,z]) => ({x,y,z}));
const program = () => arm && power ? preview(active(), arm, power, lang === "vi") : null;

function notice(id: string, message: string, bad = false) {
  el(id).className = bad ? "bad" : "good";
  el(id).textContent = message;
}

function saveJob() {
  const data = structuredClone(job);
  save = save.then(() => app.save(data)).then(() => notice("save",""))
    .catch(() => notice("save",words[lang].saveError,true));
}

function picker(id: string, items: { id: string; name: string }[], selected?: string) {
  const select = el(id) as HTMLSelectElement;
  select.hidden = items.length < 2;
  if (select.hidden) return;
  const labels = items.map(item => item.name + " · " + item.id);
  if (select.length !== items.length || items.some((item,i) => select.options[i].value !== item.id || select.options[i].text !== labels[i])) {
    select.replaceChildren(...items.map((item,i) => new Option(labels[i],item.id)));
  }
  select.value = selected ?? "";
}

function updateStatus() {
  picker("arm", arms, arm?.id);
  picker("power", sources, power?.id);
  const t = words[lang];
  const state = sourceState(power);
  const src = program();
  const valid = !document.querySelector("input:invalid");
  const why = !valid ? "invalid" : problem(active(), arm);
  notice("status",readError ? t.readError : [arm ? arm.name : t.noArm,
    power ? power.name + " · " + t[state] : t.noSource].join("  /  "),!arm || state !== "ready");
  notice("warning",why ? t[why] : "",true);
  (el("run") as HTMLButtonElement).disabled = busy || !valid || !src;
  (el("draw") as HTMLButtonElement).disabled = busy || !!why || !arm;
  el("run").textContent = busy ? t.running : t.run;
  el("code").textContent = valid ? src ?? "" : "";
  el("source").hidden = !valid || !src;
}

// Signal changes are not robot project changes. Poll the read-only device snapshot
// without rebuilding the editor while the operator is typing.
async function readDevices(full: boolean) {
  const previous = program();
  try {
    if (full || readError) {
      const project = await app.project();
      arms = project.robots.filter(r => r.model === "elbot" && r.arm && r.simulated && r.connected);
      arm = arms.find(r => r.id === arm?.id) ?? arms[0];
    }
    sources = (await app.devices()).filter(d => d.model === "welder-sim" && d.simulated && d.kind === "io");
    power = sources.find(d => d.id === power?.id) ?? sources.find(d => d.connection === "connected") ?? sources[0];
    readError = false;
  } catch {
    arm = power = undefined;
    arms = [];
    sources = [];
    readError = true;
  }
  if (previous !== program()) notice("result","");
  updateStatus();
}

function refresh(full = true): Promise<void> {
  if (reading) return full ? reading.then(() => refresh(true)) : reading;
  reading = readDevices(full).finally(() => { reading = null; });
  return reading;
}

function draw() {
  el("view").innerHTML = scene(job,view);
  el("length").textContent = words[lang].length + " · " + fmt(length(active())) + " mm";
  el("total").textContent = words[lang].total + " · " + fmt(job.seams.reduce((sum,s) => sum+length(s),0)) + " mm";
  el("list").innerHTML = job.seams.map((s,i) =>
    `<button class="bar" data-pick="${i}" aria-pressed="${i===job.selected}">${title(i)}<span>${fmt(length(s))} mm</span></button>`).join("");
}

function render() {
  const t = words[lang];
  document.documentElement.lang = lang;
  const error = document.getElementById("save")?.textContent ?? "";
  document.body.innerHTML = `
    <header><h1>${t.title}</h1><span>${t.simulation}</span></header>
    <main>
      <aside>
        <div class="bar"><h2>${t.job} · ${job.seams.length}</h2><small id="total"></small></div>
        <div id="list"></div>
        <div class="actions">
          <button id="add" ${job.seams.length>=limit?"disabled":""}>＋ ${t.add}</button>
          <button id="undo" ${undo.length?"":"disabled"}>↶ ${t.undo}</button>
        </div>
        <p id="save" role="alert"></p>
      </aside>
      <div class="plot">
        <div class="bar"><strong id="length"></strong><div>
          <button id="iso">${t.iso}</button> <button id="top">${t.top}</button> <button id="front">${t.front}</button>
        </div></div>
        <svg id="view" viewBox="0 0 510 300" aria-label="${t.rotate}"></svg>
        <small>${t.view}</small>
      </div>
      <section id="edit">
        <div class="bar"><h2>${title(job.selected)}</h2><small>${t.xyz}</small></div>
        <div class="fields" id="fields"><span></span><span>X</span><span>Y</span><span>Z</span>
          ${(["start","end"] as const).map((key,i) => `<label>${i?"B":"A"} · ${t[key]}</label>` +
            active()[key].map((v,k) => `<input aria-label="${t[key]} ${"XYZ"[k]}" data-key="${key}" data-axis="${k}" type="number" required min="-10000" max="10000" step="0.001" value="${v}">`).join("")).join("")}
        </div>
        <p id="warning" role="alert"></p>
        <div class="bar"><button id="reverse">⇄ ${t.reverse}</button><button id="remove" ${job.seams.length===1?"disabled":""}>${t.remove}</button></div>
      </section>
      <section id="simulation">
        <div class="bar"><h2>${t.cell}</h2><button id="refresh" aria-label="${t.retry}" title="${t.retry}">↻</button></div>
        <select id="arm" aria-label="Elbot" hidden></select>
        <select id="power" aria-label="Weld Simulator" hidden></select>
        <p id="status"></p>
        <div class="actions"><button id="draw">${t.draw}</button><button class="primary" id="run"></button></div>
        <p class="sub">${t.hint}</p><p id="result" role="status"></p>
        <details id="source"><summary>${t.program}</summary><pre id="code"></pre></details>
      </section>
    </main>`;
  notice("save",error,true);
  draw();
  updateStatus();
  const list = el("list");
  const button = list.children[job.selected] as HTMLElement;
  list.scrollTop = button.offsetTop - (list.children[0] as HTMLElement).offsetTop;
  list.scrollLeft = button.offsetLeft - (list.children[0] as HTMLElement).offsetLeft;
  bindView();
}

function changed() {
  revision++;
  saveJob();
  render();
}

function remember() {
  undo.push(structuredClone(job));
  if (undo.length>50) undo.shift();
}

function select(i: number) {
  if (i === job.selected) return;
  job.selected = i;
  changed();
}

function bindView() {
  const svg = el("view");
  svg.onpointerdown = e => {
    const pick = (e.target as Element).closest("[data-pick]")?.getAttribute("data-pick");
    const start = view;
    svg.setPointerCapture(e.pointerId);
    let moved = false;
    svg.onpointermove = m => {
      const dx = m.clientX-e.clientX, dy = m.clientY-e.clientY;
      if (Math.hypot(dx,dy)<4) return;
      moved = true;
      view = { yaw: start.yaw+dx/100, pitch: Math.max(-1.57,Math.min(1.57,start.pitch+dy/100)) };
      svg.innerHTML = scene(job,view);
    };
    svg.onlostpointercapture = () => { svg.onpointermove = null; };
    svg.onpointerup = () => { if (!moved && pick) select(Number(pick)); };
  };
}

async function show(run: boolean) {
  if (busy || !arm || document.querySelector("input:invalid")) return;
  const version = revision;
  busy = true;
  notice("result","");
  updateStatus();
  try {
    if (!run) {
      await app.showPath({device:arm.id,name:title(job.selected),points:points()});
      if (revision===version) notice("result",words[lang].shown);
      return;
    }
    // The twin starts with fresh signals. Recheck the project source before creating it.
    const device = arm.id;
    const source = program();
    await refresh();
    if (!source || version !== revision || source !== program()) return;
    const report = await app.dryRun({
      device, source, homed: true, path: true, pathPoints: 3000, show: true, name: title(job.selected),
      scene: { weld: { ...active(), torchLength: 150 } },
    });
    if (revision !== version || source !== program()) return;
    const t = words[lang];
    const hit = report.collisions?.[0];
    if (hit) notice("result",t.collision + " · " + (hit.name ?? hit.with),true);
    else if (report.verdict !== "completed") notice("result",t.failed+" · "+(report.error?.message ?? report.verdict),true);
    else notice("result",t.done+" · "+fmt(report.simulatedMs/1000)+" s");
  } catch (e) {
    if (revision===version) notice("result",String(e),true);
  } finally {
    busy = false;
    updateStatus();
  }
}

function bind() {
  document.body.oninput = e => {
    const input = e.target as HTMLInputElement;
    if (!input.dataset.key) return;
    notice("result","");
    if (input.validity.valid) {
      const p: Point = active()[input.dataset.key as "start"|"end"];
      const i = Number(input.dataset.axis);
      if (p[i] !== input.valueAsNumber) {
        if (input.dataset.edited !== "1") remember();
        input.dataset.edited = "1";
        p[i] = input.valueAsNumber;
        (el("undo") as HTMLButtonElement).disabled = false;
        draw();
        revision++;
        saveJob();
      }
    }
    updateStatus();
  };
  document.body.onchange = e => {
    const field = e.target as HTMLInputElement;
    delete field.dataset.edited;
    if (field.id === "power") power = sources.find(d => d.id === field.value);
    else if (field.id === "arm") arm = arms.find(r => r.id === field.value);
    else return;
    revision++;
    notice("result", "");
    updateStatus();
  };
  document.body.onclick = e => {
    const b = (e.target as HTMLElement).closest("button");
    if (!b || b.disabled) return;
    if (b.dataset.pick) return select(Number(b.dataset.pick));
    const s = active();
    switch (b.id) {
      case "add": {
        remember();
        const y = s.end[1] > 9900 ? -60 : 60;
        job.seams.push({ start: [...s.end], end: [s.end[0],Number((s.end[1]+y).toFixed(3)),s.end[2]] });
        job.selected = job.seams.length-1;
        return changed();
      }
      case "remove":
        remember();
        job.seams.splice(job.selected,1);
        job.selected = Math.min(job.selected,job.seams.length-1);
        return changed();
      case "reverse":
        remember();
        [s.start,s.end] = [s.end,s.start];
        return changed();
      case "undo": job = undo.pop()!; return changed();
      case "iso": view = {...iso}; return draw();
      case "top": view = { yaw:0, pitch:Math.PI/2 }; return draw();
      case "front": view = { yaw:0, pitch:0 }; return draw();
      case "draw": return void show(false);
      case "run": return void show(true);
      case "refresh": return void refresh();
    }
  };
}

async function start() {
  try {
    const data = await app.load<Job>();
    if (data !== null) {
      if (!validJob(data)) throw new Error();
      job = data;
    }
  } catch {
    document.body.textContent = words[lang].loadError;
    return;
  }
  // The context can arrive while the saved design is loading.
  lang = app.context().language;
  render();
  bind();
  app.onContext(c => { lang = c.language; render(); });
  app.onProjectChange(() => void refresh());
  await refresh();
  window.setInterval(() => { if (!document.hidden) void refresh(false); },1500);
}
void start();
