import { connect, type DeviceInfo, type Robot } from "../../sdk";
import { length, limit, check, compile, point, sample, sourceState, validJob, type Job, type Point, type Seam } from "./model";
import { studio as words } from "./text";
import { readOffsets } from "./offsets";
import { editor } from "./editor";
import { anchored, edges, phoneSample } from "./teach";
import { distance, measure, nodes, round, settings, type Field } from "./plan";
import { iso, scene, projection } from "./view";

import { Viewport } from "./viewport";
import { dimensions, fitPart, marked, shapes, type Dimension, type Mode, type Shape } from "./part";

let stage:Viewport|undefined;
let draft:Point[]|null=null;
let mode:Mode="line";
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
let scope: "single"|"resume"|"all" = "single";
let axes = "";
let target = 0;
let taught:Awaited<ReturnType<typeof app.project>>["points"] = [];
let cad:Seam[] = [];
let anchor:{robot:Point; sample:NonNullable<ReturnType<typeof phoneSample>>}|null = null;
const selectBox = (id:string) => el(id) as HTMLSelectElement;
const range = () => scope==="single" ? [active()] : job.seams.slice(scope==="all"?0:job.selected);
const plan = () => check(range(),arm,scope==="all"?0:job.selected);
const program = () => arm && power ? compile(plan(), arm, power, lang === "vi") : null;
const invalid = () => !!document.querySelector("input:invalid");
const reviewed = () => scope!=="resume" || (el("review") as HTMLInputElement).checked;
function history() {
  const t=words[lang];
  el("historyList").textContent = (job.records??[]).map(r =>
    new Date(r.date).toLocaleString(lang)+" · "+title(r.seam)+" · "+(r.ok?t.done:t.failed)+" · "+r.runs+" "+t.runs+" · "+fmt(r.mm)+" mm · "+t.cycle+" "+fmt(r.seconds)+" s"
  ).join("\n");
  el("history").hidden = !job.records?.length;
}
function choices() {
  selectBox("taught").replaceChildren(...taught.map((p,i)=>new Option(p.name,String(i))));
  el("taught").hidden=el("apply").hidden=!taught.length;
  selectBox("edges").replaceChildren(...cad.map((s,i)=>new Option(`${i+1} · ${words[lang][s.kind??"line"]} · ${fmt(length(s))} mm · ${s.start.join(", ")}`,String(i))));
  el("edges").hidden=el("addEdge").hidden=!cad.length;
}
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
  const frames=arm?.frames??[];
  const select=selectBox("frame");
  const key=JSON.stringify([lang,arm?.id,frames]);
  if (select.dataset.frames!==key) {
    select.dataset.frames=key;
    select.replaceChildren(new Option(words[lang].base,""),...frames.map(f=>new Option(f.name,f.name)));
    if (!frames.some(f=>f.name===axes)) axes="";
    select.value=axes;
  }
  picker("arm", arms, arm?.id);
  picker("power", sources, power?.id);
  const t = words[lang];
  const state = sourceState(power);
  const src = program();
  const valid = !invalid();
  const result=plan();
  const why = !valid ? "badField" : result.error;
  el("summary").textContent = why ? "" : result.runs.length+" "+(result.runs.length===1?t.oneRun:t.runs)+" · "+fmt(result.runs.reduce((v,r)=>v+measure(r.poses.map(p=>p.point)),0))+" mm";
  el("reviewLabel").hidden=scope!=="resume";
  notice("status",readError ? t.readError : [arm ? arm.name : t.noArm,
    power ? power.name + " · " + t[state] : t.noSource].join("  /  "),!arm || state !== "ready");
  notice("warning",why ? (result.seam==null?"":title(result.seam)+" · ")+t[why] : "",true);
  (el("run") as HTMLButtonElement).disabled = busy || !!draft || !valid || !src || !reviewed();
  (el("draw") as HTMLButtonElement).disabled = busy || !!why || !arm || result.runs.length!==1;
  el("run").textContent = busy ? t.running : t.preview;
  el("code").textContent = valid ? src ?? "" : "";
  el("source").hidden = !valid || !src;
}

// Signal changes are not robot project changes. Poll the read-only device snapshot
// without rebuilding the editor while the operator is typing.
async function readDevices(full: boolean) {
  const previous = JSON.stringify([arm?.id,arm?.frames,power?.id,sourceState(power)]);
  try {
    if (full || readError) {
      const project = await app.project();
      if (JSON.stringify(taught)!==JSON.stringify(project.points)) { taught=project.points; choices(); }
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
  if (previous!==JSON.stringify([arm?.id,arm?.frames,power?.id,sourceState(power)])) {
    if (stage?.replaying || busy) stop();
    notice("result","");
    (el("review") as HTMLInputElement).checked=false;
    anchor=null;
  }
  updateStatus();
}

function refresh(full = true): Promise<void> {
  if (reading) return full ? reading.then(() => refresh(true)) : reading;
  reading = readDevices(full).finally(() => { reading = null; });
  return reading;
}

function draw() {
  el("timeline").hidden=true;
  el("cellView").hidden=true;
  if (stage) stage.draw(job,job.part!,draft,target);
  else el("view").innerHTML = scene(job,view);
  const t=words[lang];
  el("length").textContent = t.length+" · "+fmt(length(active()))+" mm";
  el("total").textContent = t.total+" · "+fmt(job.seams.reduce((sum,s) => sum+length(s),0))+" mm";
  el("list").innerHTML = job.seams.map((s,i) =>
    `<button data-pick="${i}" aria-pressed="${i===job.selected}">${title(i)}${s.draft?" · "+t.draft:""}<span>${fmt(length(s))} mm</span></button>`).join("");
  el("list").scrollLeft=(el("list").children[job.selected] as HTMLElement).offsetLeft;
  el("hint").textContent = draft ? [t.markHint,draft.length+" / "+(mode==="line"?2:mode==="arc"?3:22)].join(" · ") : stage?t.move:t.fallback;
  el("inspector").inert=!!draft;
  el("tools").hidden=!!draft || !stage;
  el("marking").hidden=!draft;
  (el("stepBack") as HTMLButtonElement).disabled=!draft?.length;
  el("finish").hidden=mode!=="curve";
  (el("finish") as HTMLButtonElement).disabled=!draft || draft.length<3;
}

function render() {
  const t = words[lang];
  document.documentElement.lang = lang;
  const open = [...document.querySelectorAll("details[open]")].map(d=>d.id);
  const scroll = document.getElementById("inspector")?.scrollTop??0;
  target = Math.min(target,nodes(active()).length-1);
  const error = document.getElementById("save")?.textContent ?? "";
  const full=job.seams.length>=limit?"disabled":"";
  const part=job.part!;
  const options=(items:readonly (keyof typeof t)[])=>items.map(k=>`<option value="${k}">${t[k]}</option>`).join("");
  document.body.innerHTML = `
    <header>
      <div class="actions"><h1>Delta X Weld</h1><span>${t.simulation}</span></div>
      <div class="actions"><select id="scope" aria-label="${t.scope}">${options(["single","all","resume"])}</select>
        <button class="primary" id="run"></button></div>
    </header>
    <div class="devices actions"><p id="status"></p>
      <select id="arm" aria-label="Elbot" hidden></select>
      <select id="power" aria-label="Weld Simulator" hidden></select>
      <button id="refresh" aria-label="${t.retry}" title="${t.retry}">↻</button>
      <small id="summary"></small>
    </div>
    <label id="reviewLabel" hidden><input type="checkbox" id="review">${t.review}</label>
    <div class="alerts"><p id="save" role="alert"></p><p id="warning" role="alert"></p><p id="result" role="status"></p></div>
    <main>
      <div class="plot">
        <div class="bar toolbar">
          <div id="tools" class="actions">
            <select id="mode" aria-label="${t.mark}">${options(["line","arc","curve"])}</select>
            <button id="mark" ${full}>＋ ${t.mark}</button>
          </div>
          <div id="marking" class="actions">
            <button id="stepBack" aria-label="${t.undo}">↶</button><button id="finish">${t.finish}</button>
            <button id="cancel">${t.cancel}</button>
          </div>
          <div class="actions views">
            <button id="iso">${t.iso}</button><button id="top">${t.top}</button><button id="front">${t.front}</button>
            <button id="cellView">Elbot</button>
          </div>
        </div>
        <div id="surface" aria-label="${t.rotate}">${stage?"":'<svg id="view" viewBox="0 0 510 300"></svg>'}</div>
        <div id="timeline" hidden>
          <div class="bar"><strong id="phase"></strong><small id="clock"></small></div>
          <div class="actions">
            <button id="rewind" title="${t.rewind}">↺</button><button id="pause"></button>
            <input id="seek" type="range" min="0" step="1" aria-label="${t.seek}">
            <select id="speed" aria-label="${t.rate}">${[0.25,0.5,1,2,4].map(v=>`<option value="${v}">${v}×</option>`).join("")}</select>
            <button id="editAgain">${t.editAgain}</button>
          </div>
        </div>
        <div class="bar caption"><small id="hint"></small><strong id="length"></strong></div>
      </div>
      <aside id="inspector">
        <details id="workpiece" ${stage?"":"hidden"}><summary>${t.part} · ${t[part.shape]}</summary>
          <select id="shape" aria-label="${t.part}">${options(shapes)}</select>
          <div class="options dimensions">${(Object.keys(dimensions) as Dimension[]).map(k=>`<label>${t[k]}<input type="number" data-part="${k}" min="${dimensions[k][0]}" max="${dimensions[k][1]}" step="0.001" required value="${part[k]}"></label>`).join("")}</div>
          <div class="actions"><button id="fitPart">${t.fitPart}</button><label><input type="checkbox" id="snap" ${stage?.snap?"checked":""}>${t.snap}</label></div>
          <p class="sub">${t.visual}</p>
        </details>
        <div class="bar"><h2>${t.job} · ${job.seams.length}</h2><small id="total"></small></div>
        <div id="list"></div>
        <div class="actions">
          <button id="add" ${full}>＋ ${t.add}</button>
          <button id="undo" ${undo.length?"":"disabled"}>↶ ${t.undo}</button>
          <button id="example" ${full}>${t.example}</button>
          <button id="back" title="${t.back}" ${!job.selected?"disabled":""}>←</button>
          <button id="forward" title="${t.forward}" ${job.selected===job.seams.length-1?"disabled":""}>→</button>
        </div>
        <section id="edit">
          <div class="bar"><h2>${title(job.selected)}</h2><small>${t.xyz}</small></div>
          ${editor(job,t,target)}
        </section>
        <details id="source"><summary>${t.program}</summary><button id="draw">${t.draw}</button><pre id="code"></pre></details>
        <details id="history"><summary>${t.history}</summary><button id="export">${t.export}</button><pre id="historyList"></pre></details>
      </aside>
    </main>`;
  selectBox("scope").value=scope;
  selectBox("shape").value=part.shape;
  selectBox("mode").value=mode;
  selectBox("speed").value=String(stage?.speed??1);
  if (stage) el("surface").append(stage.root);
  else bindView();
  for (const id of open) if (id) el(id).setAttribute("open","");
  choices();
  history();
  notice("save",error,true);
  draw();
  updateStatus();
  el("inspector").scrollTop=scroll;
}

function mark(p:Point|null) {
  if (!draft) return;
  const t=words[lang];
  if (!p) return notice("result",t.miss,true);
  if (draft.length && distance(draft[draft.length-1],p)<0.01) return notice("result",t.short,true);
  draft.push(p);
  notice("result","");
  draw();
  if (draft.length===(mode==="line"?2:mode==="arc"?3:22)) finish();
}

function finish() {
  if (!draft) return;
  const seam=marked(mode,draft);
  if (!seam) {
    draft.pop();
    draw();
    return notice("result",words[lang].retryPoint,true);
  }
  draft=null;
  target=0;
  add(seam);
}

function stop() {
  revision++;
  draft=null;
  notice("result","");
  draw();
  updateStatus();
}

function createStage() {
  return new Viewport({
    mark, pick:select,
    move(k,p) {
      const node=nodes(active())[k];
      target=k;
      selectBox("target").value=String(k);
      if (!distance(node,p)) return draw();
      remember();
      node.splice(0,3,...p);
      changed();
    },
    tick(ms,end,playing,phase,arc,robot) {
      const t=words[lang];
      el("tools").hidden=true;
      el("timeline").hidden=false;
      el("cellView").hidden=!robot;
      el("hint").textContent=robot?t.orbit:t.tipOnly;
      el("clock").textContent=(ms/1000).toFixed(2)+" / "+(end/1000).toFixed(2)+" s";
      const seek=el("seek") as HTMLInputElement;
      seek.max=String(end);
      seek.value=String(ms);
      el("pause").textContent=playing?"Ⅱ":"▶";
      el("pause").title=playing?t.pause:t.play;
      const lit=phase?.current ? t.arcOn+" · "+phase.current+" A" : t.arcOn;
      el("phase").textContent=phase ? title(phase.seam-1)+" · "+(phase.label?t[phase.label]:arc?lit:t.transit)
        : ms>=end?t.done:t.transit;
      el("phase").classList.toggle("lit",arc);
    },
  });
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
    const key = (e.target as Element).getAttribute("data-node");
    const start = view, camera=projection(job,view);
    const node = key!==null ? nodes(active())[Number(key)] : null;
    const origin = node?.slice() as Point;
    const scale = (svg as unknown as SVGSVGElement).getScreenCTM()?.a || 1;
    const version = revision;
    svg.setPointerCapture(e.pointerId);
    let moved = false;
    svg.onpointermove = m => {
      const dx = m.clientX-e.clientX, dy = m.clientY-e.clientY;
      if (Math.hypot(dx,dy)<4) return;
      if (node) {
        const p=camera.shift(origin,dx/scale,dy/scale);
        if (!point(p) || revision!==version) return;
        if (!moved) remember();
        moved=true;
        node.splice(0,3,...p);
        svg.innerHTML=scene(job,view,camera);
        return;
      }
      moved = true;
      view = { yaw: start.yaw+dx/100, pitch: Math.max(-1.57,Math.min(1.57,start.pitch+dy/100)) };
      svg.innerHTML = scene(job,view);
    };
    svg.onlostpointercapture = () => {
      svg.onpointermove = null;
      if (node && moved) changed();
    };
    svg.onpointerup = () => { if (!moved && pick) select(Number(pick)); };
  };
}

async function show(run: boolean) {
  if (busy || draft || !arm || document.querySelector("input:invalid")) return;
  const version = revision;
  if (stage?.replaying) draw();
  busy = true;
  notice("result","");
  updateStatus();
  try {
    if (!run) {
      const paths = plan().runs;
      if (paths.length!==1) return;
      await app.showPath({device:arm.id,name:title(job.selected),points:paths[0].poses.map(({point:[x,y,z]})=>({x,y,z}))});
      if (revision===version) notice("result",words[lang].shown);
      return;
    }
    // The twin starts with fresh signals. Recheck the project source before creating it.
    const device = arm.id;
    const source = program();
    await refresh();
    if (!source || version !== revision || source !== program()) return;
    if (!power || !reviewed()) return;
    const runs = plan().runs;
    const paths = runs.map(r=>r.poses.map(p=>p.point));
    const start = paths[0][0], end = paths[0][paths[0].length-1];
    const inline=!!stage && app.context().inlineReplay===true;
    const weld={ start,end,sourceId:power.id,torchLength:150,
      process:runs.map(({seam,options:{pre,current,crater,post}})=>({seam:seam+1,pre,current,crater,post})),
      runs:paths.length===1 && paths[0].length===2 ? undefined : paths };
    const report = await app.dryRun({
      device, source, homed: true, path: true, pathPoints: 3000, show: true, inline,
      name: scope==="single" ? title(job.selected) : words[lang][scope], scene:{weld},
    });
    if (revision !== version || source !== program() || !reviewed()) return;
    const t = words[lang];
    const hit = report.collisions?.[0];
    const ok = !hit && report.verdict==="completed";
    const records = [...new Set(runs.map(r=>r.seam))].map(seam=>{
      const subset=runs.filter(r=>r.seam===seam);
      return {seam,date:Date.now(),ok,runs:subset.length,mm:subset.reduce((n,r)=>n+measure(r.poses.map(p=>p.point)),0),seconds:report.simulatedMs/1000};
    });
    job.records=[...records,...job.records??[]].slice(0,100);
    history();
    saveJob();
    if (hit) notice("result",t.collision + " · " + (hit.name ?? hit.with),true);
    else if (report.verdict !== "completed") notice("result",t.failed+" · "+(report.error?.message ?? report.verdict),true);
    else if (inline && !stage?.play(report,device,weld)) notice("result",t.noTrack,true);
    else if (!inline) notice("result",t.done+" · "+fmt(report.simulatedMs/1000)+" s");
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
    if (input.id==="review") {
      if (!input.checked) stop();
      return updateStatus();
    }
    if (input.id==="seek") return stage?.seek(input.valueAsNumber);
    if (input.dataset.angle) {
      const num=document.querySelector<HTMLInputElement>(`input[data-field="${input.dataset.angle}"]`)!;
      num.value=input.value;
      num.dispatchEvent(new Event("input",{bubbles:true}));
      return;
    }
    if (!input.dataset.node && !input.dataset.field && !input.dataset.part) return;
    if (stage?.replaying) draw();
    revision++;
    (el("review") as HTMLInputElement).checked=false;
    notice("result","");
    if (input.validity.valid) {
      if (input.dataset.edited !== "1") remember();
      input.dataset.edited = "1";
      if (input.dataset.part) job.part![input.dataset.part as Dimension]=input.valueAsNumber;
      else if (input.dataset.field) {
        (active().options??={})[input.dataset.field as Field]=input.valueAsNumber;
        const angle=document.querySelector<HTMLInputElement>(`input[data-angle="${input.dataset.field}"]`);
        if (angle) angle.value=input.value;
      }
      else nodes(active())[Number(input.dataset.node)][Number(input.dataset.axis)]=input.valueAsNumber;
      (el("undo") as HTMLButtonElement).disabled = false;
      draw();
      saveJob();
    }
    updateStatus();
  };
  document.body.onchange = e => {
    const field = e.target as HTMLInputElement;
    delete field.dataset.edited;
    if (field.dataset.angle) {
      delete document.querySelector<HTMLInputElement>(`input[data-field="${field.dataset.angle}"]`)!.dataset.edited;
      return;
    }
    if (field.dataset.part && field.validity.valid) return stage?.fit();
    if (field.id==="snap" && stage) { stage.snap=field.checked; return; }
    if (field.id==="speed" && stage) { stage.speed=Number(field.value); return; }
    if (field.id==="mode") { mode=field.value as Mode; return; }
    if (field.id==="shape") { remember(); job.part!.shape=field.value as Shape; return changed(); }
    if (field.dataset.choice) {
      remember();
      active().options={...active().options,[field.dataset.choice]:field.value};
      return changed();
    }
    if (["passes","layers","copies"].includes(field.dataset.field??"") && field.validity.valid) return render();
    if (field.id==="frame") { axes=field.value; anchor=null; revision++; return; }
    if (field.id==="target") {target=Number(field.value); return draw();}
    if (field.id==="scope") scope=field.value as typeof scope;
    else if (field.id === "power") power = sources.find(d => d.id === field.value);
    else if (field.id === "arm") {arm = arms.find(r => r.id === field.value); anchor=null; axes="";}
    else return;
    if (stage?.replaying) draw();
    revision++;
    (el("review") as HTMLInputElement).checked=false;
    notice("result", "");
    updateStatus();
  };
  document.body.onclick = e => {
    const b = (e.target as HTMLElement).closest("button");
    if (!b || b.disabled) return;
    if (b.dataset.pick) return select(Number(b.dataset.pick));
    const s = active();
    if (b.dataset.kind) {
      const kind=b.dataset.kind as Seam["kind"];
      if (kind===(s.kind??"line")) return;
      remember();
      s.kind=kind;
      const mid=s.start.map((v,i)=>round((v+s.end[i])/2)) as Point;
      const [x,y,z]=s.end.map((v,i)=>v-s.start[i]);
      const off = Math.hypot(x,y)>0.01 ? [-y/5,x/5,0] : [z/5,0,0];
      s.via=kind==="line"?[]:[mid.map((v,i)=>round(Math.max(-10000,Math.min(10000,v+off[i])))) as Point];
      return changed();
    }
    if (stage && (b.id==="iso" || b.id==="top" || b.id==="front")) return stage.fit(b.id);
    switch (b.id) {
      case "cellView": return stage?.fit("cell");
      case "fitPart": remember(); job.part=fitPart(job,job.part!.shape); changed(); return stage?.fit("iso");
      case "mark": revision++; draft=[]; notice("result",""); draw(); return updateStatus();
      case "stepBack": draft?.pop(); notice("result",""); return draw();
      case "finish": return finish();
      case "cancel": case "editAgain": return stop();
      case "pause": return stage?.toggle();
      case "rewind": return stage?.rewind();
      case "clearOffsets": remember(); delete s.offsets; return changed();
      case "loadOffsets": {
        const version=revision;
        return void app.files.open(["csv"]).then(file=>{
          if (!file) return;
          if (version!==revision) return notice("offsetError",words[lang].stale,true);
          const rows="text" in file && readOffsets(file.text);
          if (!rows) return notice("offsetError",words[lang].badOffsets,true);
          remember();
          s.offsets=rows;
          changed();
        }).catch(e=>notice("offsetError",String(e),true));
      }
      case "export": {
        const rows=(job.records??[]).map(r=>[new Date(r.date).toISOString(),r.seam+1,r.runs,fmt(r.mm),r.ok,fmt(r.seconds)].join(","));
        const text=["simulation_utc,seam,planned_runs,planned_mm,job_ok,job_seconds",...rows].join("\r\n");
        return void app.files.save("weld-sim.csv",{text}).catch(e=>notice("result",String(e),true));
      }
      case "capture": case "apply": case "dxf": case "addEdge": case "phone": case "anchor": case "verify":
        return void teach(b.id);
      case "insert": {
        const a=s.via![s.via!.length-1];
        remember();
        s.via!.push(a.map((v,i)=>round((v+s.end[i])/2)) as Point);
        return changed();
      }
      case "trim": remember(); s.via!.pop(); return changed();
      case "saveRecipe": {
        const {speed,current,pre,crater,post,weave,width,pitch}=settings(s);
        job.recipe=JSON.parse(JSON.stringify({speed,current,pre,crater,post,weave,width,pitch}));
        changed();
        return notice("recipe",words[lang].recipeSaved);
      }
      case "loadRecipe": {
        remember();
        s.options={...s.options,...job.recipe};
        return changed();
      }
      case "back": case "forward": {
        remember();
        job.seams.splice(job.selected,1);
        job.selected+=b.id==="back"?-1:1;
        job.seams.splice(job.selected,0,s);
        return changed();
      }
      case "example":
        return add({...sample().seams[0],kind:"arc",via:[[0,690,450]],options:{work:5,travel:4,approach:20,withdraw:25,speed:40,current:80,pre:200,post:300,crater:100,weave:"zigzag",pitch:30,width:4}});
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
        s.via?.reverse();
        if (s.offsets && s.offsets.length>1) s.offsets=s.offsets.reverse().map(([pct,x,y,z])=>[100-pct,x,y,z]);
        [s.start,s.end] = [s.end,s.start];
        return changed();
      case "undo": job = {...undo.pop()!,records:job.records}; return changed();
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
  job.part??=fitPart(job);
  try { stage=createStage(); } catch (error) { console.warn("Weld 3D unavailable",error); }
  render();
  bind();
  app.onStop(()=>{ stop(); void refresh(); });
  app.onContext(c => { if (lang!==c.language) { lang=c.language; revision++; render(); } });
  app.onProjectChange(() => void refresh());
  await refresh();
  window.setInterval(() => { if (!document.hidden) void refresh(false); },1500);
}
void start();

function add(s:Seam) {
  if (job.seams.length>=limit || !validJob({seams:[s],selected:0})) return notice("message",words[lang].badField,true);
  remember();
  job.seams.push(s);
  job.selected=job.seams.length-1;
  changed();
  el("inspector").scrollTop=0;
}

async function teach(id:string) {
  const t=words[lang], version=revision, index=target;
  const report=(msg:string,bad=true)=>notice("message",msg,bad);
  const stale=()=>version!==revision || index!==target;
  const dest=nodes(active())[index];
  try {
    if (id==="dxf") {
      const file=await app.files.open(["dxf"]);
      if (!file || !("text" in file)) return;
      cad=edges(file.text);
      choices();
      return report(cad.length?"":t.badFile);
    }
    const frame=arm?.frames?.find(f=>f.name===axes);
    if (axes && !frame) return report(t.frameError);
    if (id==="addEdge") {
      const s=cad[selectBox("edges").selectedIndex];
      const move=(p:Point)=>{
        const out=anchored(p,s.start,dest,frame);
        if (!out) throw t.frameError;
        return out;
      };
      return add({...s,start:move(s.start),end:move(s.end),via:s.via?.map(move)});
    }
    let p:Point;
    if (id==="capture" || id==="apply") {
      const pos=id==="apply" ? taught[selectBox("taught").selectedIndex] :
        (await app.project()).robots.find(r=>r.id===arm?.id && r.connected && r.homed && r.simulated && r.model==="elbot")?.position;
      if (!pos) return report(t.noPoint);
      p=[round(pos.x),round(pos.y),round(pos.z)];
    } else {
      const sample=phoneSample(await app.phone.state());
      if (stale()) return report(t.stale);
      if (!sample) {anchor=null;return report(t.lost);}
      if (id==="anchor") {
        anchor={sample,robot:[...dest]};
        return report(t.anchored,false);
      }
      if (!anchor) return report(t.needAnchor);
      if (anchor.sample.frame!==sample.frame) {anchor=null;return report(t.lost);}
      const out=anchored(sample.p,anchor.sample.p,anchor.robot,frame);
      if (!out) return report(t.frameError);
      p=out;
      if (id==="verify") return report(t.delta+" · "+fmt(distance(p,dest))+" mm",false);
    }
    if (stale()) return report(t.stale);
    if (!point(p)) return report(t.invalid);
    remember();
    if (id==="phone") active().draft=true;
    dest.splice(0,3,...p);
    changed();
    report(p.join(", ")+" mm",false);
  } catch (e) {
    report(String(e));
  }
}
