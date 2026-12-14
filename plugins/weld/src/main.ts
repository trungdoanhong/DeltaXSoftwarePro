import { connect, numberField, usePluginStyles, type DeviceInfo, type Robot } from "../../sdk";
import { length, limit, check, compile, point, sample, sourceState, validJob, type Job, type Point, type Seam } from "./model";
import { studio as words } from "./text";
import { readOffsets } from "./offsets";
import { editor, panel, steps, tabs, type Step } from "./editor";
import { anchored, edges, phoneSample } from "./teach";
import { distance, measure, nodes, round, settings, type Field, type Run } from "./plan";
import { iso, scene, projection } from "./view";

import { Viewport } from "./viewport";
import { icon } from "./icons";
import { inspect, type Finding } from "./inspect";
import type { Tool } from "./handles";
import { dimensions, extra, fitPart, marked, place, shapes, wall, type Part, type Dimension, type Mode, type Shape } from "./part";

let stage:Viewport|undefined;
let linked=true;
let findings:(Finding|null)[]=[];
let playbackRuns:Run[]=[];
let inputOrigin:Job|undefined;
let step:Step="part";
let beforeReplay:Step|null=null;
let reportHit:{hit:Finding;seam:number}|null=null;
let draft:Point[]|null=null;
let mode:Mode="line";
usePluginStyles();
const app = connect();
const el = (id: string) => document.getElementById(id)!;
const csvNumber = (n: number) => String(Number(n.toFixed(2)));
const decimal = {en:new Intl.NumberFormat("en",{useGrouping:false,maximumFractionDigits:2}),
  vi:new Intl.NumberFormat("vi",{useGrouping:false,maximumFractionDigits:2})};
const fmt = (n:number) => decimal[lang].format(n);
const seconds = (ms:number) => (ms/1000).toFixed(2).replace(".",lang==="vi"?",":".");
let lang = app.context().language;
let job = sample();
const undo: Job[] = [];
let arm: Robot | undefined;
let arms: Robot[] = [];
let sources: DeviceInfo[] = [];
// Keep the selected source ID across disconnects. Only the checkbox can turn testing off.
let sourceTest: { id?: string } | null = null;
function power(): DeviceInfo | "off" | undefined {
  if (!sourceTest) return "off";
  const { id } = sourceTest;
  return sources.find(d => d.id === id);
}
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
const program = () => arm ? compile(plan(), arm, power(), lang === "vi") : null;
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
  select.disabled = !items.length;
  const labels = items.map(item => items.length===1 ? item.name : item.name+" · "+item.id);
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
  el("sourcePicker").hidden = !sourceTest || !sources.length;
  picker("power", sources, sourceTest?.id);
  const t = words[lang];
  const state = sourceState(power());
  const src = program();
  const valid = !invalid();
  const result=plan();
  const why = !valid ? "badField" : result.error;
  el("summary").textContent = why ? "" : (scope==="single"?t.planned:t[scope])+" · "+result.runs.length+" "+(result.runs.length===1?t.oneRun:t.runs)+" · "+fmt(result.runs.reduce((v,r)=>v+measure(r.poses.map(p=>p.point)),0))+" mm";
  el("reviewLabel").hidden=scope!=="resume";
  const sourceProblem = state === "off" || state === "ready" ? ""
    : state === "noSource" && sources.length ? t.selectSource : t[state];
  const problem = readError ? t.readError : [!arm && t.noArm, sourceProblem].filter(Boolean).join(" ");
  const ready = !problem;
  const status = el("status");
  status.className=ready?"ready":"bad";
  status.textContent = problem || (sourceTest ? t.sourceReady : t.ready);
  for (const key of steps) {
    const field = el("panel-"+key).querySelector("input:invalid");
    el("tab-"+key).classList.toggle("invalid",!!field);
  }
  el("outputOff").hidden=!ready;
  notice("warning",why ? (result.seam==null?"":title(result.seam)+" · ")+t[why] : "",true);
  (el("check") as HTMLButtonElement).disabled=!!draft || !valid || busy;
  (el("run") as HTMLButtonElement).disabled = busy || !!draft || !valid || !src || !reviewed();
  (el("draw") as HTMLButtonElement).disabled = busy || !!why || !arm || result.runs.length!==1;
  const label=busy?t.running:t.preview;
  if (el("run").dataset.label!==label) {
    el("run").dataset.label=label;
    el("run").innerHTML=busy?t.running:icon("play")+t.preview;
  }
  (el("pose") as HTMLButtonElement).disabled=(el("run") as HTMLButtonElement).disabled;
  el("code").textContent = valid ? src ?? "" : "";
  el("source").hidden = !valid || !src;
}

// Signal changes are not robot project changes. Poll the read-only device snapshot
// without rebuilding the editor while the operator is typing.
const deviceKey = () => JSON.stringify([arm?.id, arm?.frames, sourceTest?.id, sourceState(power())]);
async function readDevices(full: boolean) {
  const previous = deviceKey();
  const test = sourceTest;
  try {
    if (full || readError) {
      const project = await app.project();
      if (JSON.stringify(taught)!==JSON.stringify(project.points)) { taught=project.points; choices(); }
      arms = project.robots.filter(r => r.model === "elbot" && r.arm && r.simulated && r.connected);
      arm = arms.find(r => r.id === arm?.id) ?? arms[0];
    }
    if (test && test === sourceTest) {
      const devices = await app.devices();
      if (test !== sourceTest) return;
      sources = devices.filter(d => d.model === "welder-sim" && d.simulated && d.kind === "io");
      test.id ??= (sources.find(d => d.connection === "connected") ?? sources[0])?.id;
    }
    readError = false;
  } catch {
    arm = undefined;
    arms = [];
    sources = [];
    readError = true;
  }
  if (previous !== deviceKey()) {
    reportHit=null;
    if (stage?.replaying || busy) stop();
    else if (stage?.tool==="inspect") draw();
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
  if (beforeReplay) {
    showStep(beforeReplay);
    beforeReplay=null;
  }
  el("timeline").hidden=true;
  el("cellView").hidden=true;
  el("pose").hidden=!stage || !app.context().inlineReplay;
  const tool=stage?.tool??"select";
  const checking=tool==="inspect";
  findings=checking?job.seams.map(s=>inspect(s,job.part!,arm)):[];
  if (checking && reportHit) findings[reportHit.seam]=reportHit.hit;
  if (stage) stage.draw(job,job.part!,draft,target,findings);
  else el("view").innerHTML = scene(job,view);
  const t=words[lang];
  for (const b of document.querySelectorAll<HTMLButtonElement>("[data-tool]")) b.setAttribute("aria-pressed",String(b.dataset.tool===tool));
  el("toolExit").hidden=tool==="select";
  el("toolInfo").textContent=tool==="edge"?t.edgeHint:tool==="tilt"?t.tiltHint:
    tool==="translate" || tool==="rotate"?t.transformHint:checking?t.checkHint:"";
  el("inspection").hidden=!checking;
  el("angles").hidden=tool!=="tilt";
  showAngles(active());
  el("issues").innerHTML=checking?findings.map((f,i)=>`<button class="finding ${f?.level??"good"}" data-review="${i}">
    <strong>${title(i)} · ${f?.level==="bad"?t.conflict:f?t.caution:t.clear}</strong>
    ${f?`<span>${t[f.reason]}</span><small>${f.point.join(", ")} mm</small>`:""}</button>`).join(""):"";
  el("length").innerHTML = `${t.design} <span class="dx-value">${fmt(length(active()))} mm</span>`;
  el("wallNote").textContent=["tee","angle","pipe"].includes(job.part!.shape) && wall(job.part!)<job.part!.thickness?t.bodyWarning:"";
  el("total").textContent = t.total+" · "+fmt(job.seams.reduce((sum,s) => sum+length(s),0))+" mm";
  el("list").innerHTML = job.seams.map((s,i) =>
    `<button data-pick="${i}" class="${checking?findings[i]?.level??"good":""}" aria-pressed="${i===job.selected}">${title(i)}${s.draft?" · "+t.draft:""}<span class="dx-value">${fmt(length(s))} mm</span></button>`).join("");
  const chosen = selectBox("chosen");
  const labels = job.seams.map((s,i)=>title(i)+" · "+fmt(length(s))+" mm");
  if (chosen.length!==labels.length || labels.some((text,i)=>chosen.options[i].text!==text)) {
    chosen.replaceChildren(...labels.map((text,i)=>new Option(text,String(i))));
  }
  chosen.value=String(job.selected);
  scrollToSelection();
  el("hint").textContent = tool!=="select"?t.orbit:draft ? [t.markHint,draft.length+" / "+(mode==="line"?2:mode==="arc"?3:22)].join(" · ") : stage?t.move:t.fallback;
  el("settings").inert=!!draft;
  el("check").hidden=!stage;
  (el("undo") as HTMLButtonElement).disabled=!!draft || !undo.length;
  el("toolInfo").hidden=false;
  el("follow").hidden=true;
  el("tools").hidden=!!draft || !stage;
  el("marking").hidden=!draft;
  (el("stepBack") as HTMLButtonElement).disabled=!draft?.length;
  el("finish").hidden=mode!=="curve";
  (el("finish") as HTMLButtonElement).disabled=!draft || draft.length<3;
  for (const id of ["edge","mark"]) (el(id) as HTMLButtonElement).disabled=job.seams.length>=limit;
}

function render() {
  const t = words[lang];
  document.documentElement.lang = lang;
  const open = [...document.querySelectorAll("details[open]")].map(d=>d.id);
  const scroll = document.getElementById("settings")?.scrollTop??0;
  inputOrigin=undefined;
  target = Math.min(target,nodes(active()).length-1);
  const error = document.getElementById("save")?.textContent ?? "";
  const full=job.seams.length>=limit?"disabled":"";
  const part=job.part!;
  const options=(items:readonly (keyof typeof t)[])=>items.map(k=>`<option value="${k}">${t[k]}</option>`).join("");
  const btn=(id:string,label:string,name:Parameters<typeof icon>[0],tool?:Tool,show=false)=>
    `<button id="${id}" title="${label}" aria-label="${label}" ${tool?`data-tool="${tool}"`:""}>${icon(name)}${show?`<span>${label}</span>`:""}</button>`;
  const dims=(Object.keys(dimensions) as Dimension[]).filter(k=>{
    if (k==="height") return ["box","pipe","angle","tee"].includes(part.shape);
    if (k==="depth") return part.shape!=="pipe";
    if (k==="thickness") return part.shape!=="box";
    return true;
  });
  const fields=editor(job,t,target);
  const workpiece = `
    <section id="workpiece">
      <label>${t.shape}<select id="shape">${options(shapes)}</select></label>
      <div class="options dimensions">${dims.map(k=>numberField({
        label:(k==="width" && part.shape==="pipe"?t.diameter:t[k])+", "+(k==="yaw"?"°":"mm"),
        data:{part:k},min:dimensions[k][0],max:dimensions[k][1],step:0.001,value:part[k],
      })).join("")}</div>
      <label class="tick"><input type="checkbox" id="linkPart" ${linked?"checked":""}>${t.linked}</label>
      <label class="tick"><input type="checkbox" id="snap" ${stage?.snap?"checked":""}>${t.snap}</label>
      <div class="actions"><button id="fitPart">${t.fitPart}</button></div>
      <p class="sub">${t.visual}</p>
      <p class="warn" id="wallNote"></p>
    </section>`;
  const seams = `
      <section>
        <div class="bar"><h2>${t.job} · ${job.seams.length}</h2><small id="total"></small></div>
        <div id="list"></div>
        <div class="actions seamActions">
          <button id="add" ${full}>${icon("mark")}${t.add}</button>
          <button id="example" ${full}>${t.example}</button>
          <div class="reorder">
            <button id="back" title="${t.back}" aria-label="${t.back}" ${!job.selected?"disabled":""}>${icon("up")}</button>
            <button id="forward" title="${t.forward}" aria-label="${t.forward}" ${job.selected===job.seams.length-1?"disabled":""}>${icon("down")}</button>
          </div>
        </div>
      </section>
      <section id="edit">
        <div class="bar"><h2>${title(job.selected)}</h2><small>${t.xyz}</small></div>
        ${fields.seam}
      </section>`;
  const simulation = `
    <section>
      <label>${t.scope}<select id="scope">${options(["single","all","resume"])}</select></label>
      <div class="actions">${btn("pose",t.pose,"pose",undefined,true)}</div>
    </section>
    <section>
      <label class="tick"><input type="checkbox" id="testSource" ${sourceTest?"checked":""}>${t.testSource}</label>
      <label id="sourcePicker" hidden>${t.sourceLabel}<select id="power"></select></label>
    </section>
    <section id="inspection" hidden><div id="issues"></div><p class="sub">${t.estimate}</p></section>
    <details id="source"><summary>${t.program}</summary><button id="draw">${t.draw}</button><pre id="code"></pre></details>
    <details id="history"><summary>${t.history}</summary><button id="export">${t.export}</button><pre id="historyList"></pre></details>`;
  document.body.innerHTML = `
    <main>
      <aside id="inspector">
        <div id="settings">
          <section>
            <div class="options">
              <label>${t.robot}<select id="arm"></select></label>
              <label>${t.activeSeam}<select id="chosen"></select></label>
            </div>
            <div class="devices actions">
              <small>${t.simulation}</small><small id="status"></small><small id="outputOff" hidden>${t.outputOff}</small>
              ${btn("refresh",t.retry,"refresh")}
            </div>
          </section>
          ${tabs(t,step,!!stage)}
          ${panel("part",workpiece)}
          ${panel("seamTab",seams)}
          ${panel("torchTab",fields.torch)}
          ${panel("processTab",fields.process)}
          ${panel("cell",simulation)}
        </div>
        <footer>
          <p id="summary" class="sub"></p>
          <label class="tick" id="reviewLabel" hidden><input type="checkbox" id="review">${t.review}</label>
          <div class="alerts"><p id="save" role="alert"></p><p id="warning" role="alert"></p><p id="result" role="status"></p></div>
          <div class="actions">
            <button id="undo" title="${t.undo}" aria-label="${t.undo}" ${undo.length?"":"disabled"}>${icon("undo")}</button>
            ${btn("check",t.checks,"check","inspect",true)}
            <button class="primary" id="run"></button>
          </div>
        </footer>
      </aside>
      <div class="plot" id="preview">
        <div class="bar toolbar">
          <div id="tools" class="actions">
            ${btn("edge",t.edge,"edge","edge",true)}
            ${btn("translate",t.translate,"translate","translate")}
            ${btn("rotate",t.spin,"rotate","rotate")}
            ${btn("tilt",t.tilt,"tilt","tilt")}
            <select id="mode" aria-label="${t.mark}">${options(["line","arc","curve"])}</select>
            <button id="mark" title="${t.mark}" aria-label="${t.mark}" ${full}>${icon("mark")}<span>${t.mark}</span></button>
          </div>
          <div id="marking" class="actions">
            ${btn("stepBack",t.undo,"undo")}<button id="finish">${t.finish}</button>
            <button id="cancel">${t.cancel}</button>
          </div>
          <div class="actions views">
            <button id="iso">${t.iso}</button><button id="top">${t.top}</button><button id="front">${t.front}</button>
            <button id="cellView">Elbot</button>${btn("follow",t.follow,"follow",undefined,true)}
          </div>
        </div>
        <div class="toolStrip"><small id="toolInfo"></small><span id="angles"></span><button id="toolExit">${t.wipe}</button></div>
        <div id="surface" aria-label="${t.rotate}">${stage?"":'<svg id="view" viewBox="0 0 510 300"></svg>'}</div>
        <div id="timeline" hidden>
          <div class="bar"><strong id="phase"></strong><small id="layer"></small><small id="clock" class="dx-value"></small></div>
          <div id="events"></div>
          <div class="actions">
            ${btn("rewind",t.rewind,"replay")}<button id="pause"></button>
            <input id="seek" type="range" min="0" step="1" aria-label="${t.seek}">
            <select id="speed" aria-label="${t.rate}">${[0.25,0.5,1,2,4].map(v=>`<option value="${v}">${v}×</option>`).join("")}</select>
            <button id="editAgain">${t.editAgain}</button>
          </div>
        </div>
        <div class="bar caption"><small id="hint"></small><span id="length"></span></div>
      </div>
    </main>`;
  showStep(step,false);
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
  el("settings").scrollTop=scroll;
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

function scrollToSelection() {
  const list=el("list"),current=list.children[job.selected] as HTMLElement|undefined;
  if (!current || !list.clientHeight) return;
  if (current.offsetTop<list.scrollTop) list.scrollTop=current.offsetTop;
  else if (current.offsetTop+current.offsetHeight>list.scrollTop+list.clientHeight) {
    list.scrollTop=current.offsetTop+current.offsetHeight-list.clientHeight;
  }
}

function showStep(next:Step, reset=true) {
  step=next==="part" && !stage?"seamTab":next;
  for (const key of steps) {
    const selected=step===key;
    const button=el("tab-"+key);
    button.setAttribute("aria-selected",String(selected));
    button.tabIndex=selected?0:-1;
    el("panel-"+key).hidden=!selected;
  }
  if (reset) {
    const settings=el("settings");
    // On a short panel, keep the selected tab and its first inputs in view.
    settings.scrollTop=settings.clientHeight<410 ? settings.querySelector("section")!.offsetHeight : 0;
  }
  if (step==="seamTab" && reset) scrollToSelection();
}

function switchStep(next:Step) {
  if (next===step || draft) return;
  if (stage && (stage.replaying || stage.tool!=="select")) {
    stage.tool="select";
    stop();
  }
  showStep(next);
}

// Stacked layouts put the tools above the preview. Bring the active tool into view.
function revealPreview() {
  if (window.matchMedia("(max-width: 760px)").matches) el("preview").scrollIntoView({block:"nearest"});
}

function showAngles(s:Seam) {
  const t=words[lang],o=settings(s);
  el("angles").innerHTML=`<b>${t.work} ${o.work}°</b> · <b>${t.travel} ${o.travel}°</b>`;
}

function useTool(tool:Tool) {
  if (!stage || draft) return;
  revision++;
  stage.tool=tool;
  notice("result","");
  draw();
  if (tool==="inspect") showStep("cell");
  if (tool==="translate" || tool==="rotate") showStep("part");
  if (tool==="edge") showStep("seamTab");
  if (tool==="tilt") {
    showStep("torchTab");
    if (plan().error) notice("result",words[lang].noTilt,true);
  }
  if (tool!=="select") revealPreview();
  updateStatus();
}

function review(index:number) {
  if (index!==job.selected) select(index);
  const issue=findings[index];
  showStep("cell");
  if (issue) stage?.focus(issue.point);
  const item=el("issues").children[index] as HTMLElement;
  if (item) el("issues").scrollTop=item.offsetTop-(el("issues").firstElementChild as HTMLElement).offsetTop;
  notice("result",issue?words[lang][issue.reason]:words[lang].geometryOk,!!issue && issue.level==="bad");
}

function transform(p:Part,commit:boolean) {
  const out=place(job,p,linked);
  if (!validJob(out)) {
    if (commit) draw();
    return notice("result",words[lang].badField,true);
  }
  if (commit) {
    remember();
    job=out;
    return changed();
  }
  for (const field of document.querySelectorAll<HTMLInputElement>("[data-part]")) {
    field.value=String(p[field.dataset.part as Dimension]);
  }
  stage?.draw(out,p,null,target);
}

function tilt(key:"travel"|"work",value:number,commit:boolean) {
  if (commit) {
    remember();
    (active().options??={})[key]=value;
    return changed();
  }
  const out=structuredClone(job);
  const s=out.seams[out.selected];
  (s.options??={})[key]=value;
  showAngles(s);
  for (const input of document.querySelectorAll<HTMLInputElement>(`[data-field="${key}"],[data-angle="${key}"]`)) input.value=String(value);
  stage?.draw(out,out.part!,null,target);
}

function eventStrip(end:number) {
  const t=words[lang];
  const intervals=stage?.intervals??[];
  const items:string[]=[];
  let cursor=0;
  function segment(type:"pre"|"contact"|"crater"|"post"|"move",label:string,start:number,to:number) {
    const from=Math.min(end,Math.max(cursor,start));
    const until=Math.min(end,to);
    if (until<=from) return;
    const width=(until-from)*100/end;
    items.push(`<button class="${type}" data-time="${from}" aria-label="${label}" title="${label} · ${fmt((until-from)/1000)} s"
      style="left:${from*100/end}%;width:${width}%"><span>${label}</span></button>`);
    cursor=until;
  }
  for (const [i,{from,to}] of intervals.entries()) {
    const run=playbackRuns[i];
    const {pre,crater,post}=run.options;
    segment("move",t.transit,cursor,from-pre);
    segment("pre",t.earlier,from-pre,from);
    segment("contact",title(run.seam)+" · "+t.layer+" "+(run.layer+1),from,to);
    segment("crater",t.fillEnd,to,to+crater);
    segment("post",t.later,to+crater,to+crater+post);
  }
  segment("move",t.transit,cursor,end);
  el("events").innerHTML=items.join("");
}

function createStage() {
  return new Viewport({
    mark, pick(i) { select(i); showStep("seamTab"); }, review, transform, tilt,
    edge(seam) {
      if (!stage) return;
      if (job.seams.length>=limit || !validJob({seams:[seam],selected:0})) return notice("result",words[lang].badField,true);
      stage.tool="select";
      target=0;
      add(seam);
      notice("result",words[lang].edgeAdded+" "+settings(seam).work+"°");
    },
    move(k,p) {
      const node=nodes(active())[k];
      target=k;
      selectBox("target").value=String(k);
      if (!distance(node,p)) return draw();
      remember();
      node.splice(0,3,...p);
      changed();
    },
    tick(ms,end,playing,phase,arc,robot,index) {
      const t=words[lang];
      if (el("timeline").hidden) {
        eventStrip(end);
        beforeReplay=step;
        showStep("cell");
        revealPreview();
      }
      el("toolInfo").hidden=el("angles").hidden=el("toolExit").hidden=true;
      el("follow").hidden=false;
      el("follow").setAttribute("aria-pressed",String(!!stage?.follow));
      const run=playbackRuns[index];
      el("layer").textContent=t.layer+" "+(run.layer+1)+" / "+run.options.layers+" · "+t.passNo+" "+(run.pass+1)+" / "+run.options.passes;
      el("tools").hidden=true;
      el("timeline").hidden=false;
      el("cellView").hidden=!robot;
      el("hint").textContent=robot?t.orbit:t.tipOnly;
      el("clock").textContent=seconds(ms)+" / "+seconds(end)+" s";
      const seek=el("seek") as HTMLInputElement;
      seek.max=String(end);
      seek.value=String(ms);
      if (el("pause").dataset.playing!==String(playing)) {
        el("pause").innerHTML=icon(playing?"pause":"play")+`<span>${playing?t.pause:t.play}</span>`;
        el("pause").dataset.playing=String(playing);
        el("pause").setAttribute("aria-label",playing?t.pause:t.play);
      }
      el("pause").title=playing?t.pause:t.play;
      const lit=phase?.current ? t.arcOn+" · "+phase.current+" A" : t.arcOn;
      el("phase").textContent=phase ? title(phase.seam-1)+" · "+(phase.label?t[phase.label]:arc?lit:t.transit)
        : ms>=end?t.done:t.transit;
      el("phase").classList.toggle("lit",arc);
    },
  });
}

function changed() {
  reportHit=null;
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
  target=0;
  revision++;
  saveJob();
  render();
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
    svg.onpointerup = () => { if (!moved && pick) { select(Number(pick)); showStep("seamTab"); } };
  };
}

async function show(run: boolean,paused=false) {
  if (busy || draft || !arm || document.querySelector("input:invalid")) return;
  const version = revision;
  if (stage?.replaying) draw();
  if (run) {
    reportHit=null;
    const offset=scope==="all"?0:job.selected;
    const bad=range().findIndex(s=>inspect(s,job.part!,arm)?.level==="bad");
    if (bad>=0) {
      if (!stage) return notice("result",words[lang][inspect(job.seams[offset+bad],job.part!,arm)!.reason],true);
      useTool("inspect");
      review(offset+bad);
      return;
    }
    if (stage) stage.tool="select";
    draw();
  }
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
    if (!reviewed()) return;
    const runs = plan().runs;
    const paths = runs.map(r=>r.poses.map(p=>p.point));
    const start = paths[0][0], end = paths[0][paths[0].length-1];
    const inline=!!stage && app.context().inlineReplay===true;
    const weld={ start, end, torchLength:150,
      ...(sourceTest ? {sourceId:sourceTest.id} : {}),
      process:runs.map(({seam,options:{pre,current,crater,post}})=>({seam:seam+1,pre,current,crater,post})),
      runs:paths.length===1 && paths[0].length===2 ? undefined : paths };
    const report = await app.dryRun({
      device, source, homed: true, path: true, pathPoints: 3000, show: true, inline,
      name: scope==="single" ? title(job.selected) : words[lang][scope], scene:{weld},
    });
    if (revision !== version || source !== program() || !reviewed()) return;
    const t = words[lang];
    const hit = report.collisions?.[0];
    const trace=report.devices.find(d=>d.id===device)?.robot?.path??[];
    if (inline && report.verdict==="completed" && !hit) reportHit=stage?.evaluate(trace,runs)??null;
    const ok = !hit && !reportHit && report.verdict==="completed";
    const records = [...new Set(runs.map(r=>r.seam))].map(seam=>{
      const subset=runs.filter(r=>r.seam===seam);
      return {seam,date:Date.now(),ok,runs:subset.length,mm:subset.reduce((n,r)=>n+measure(r.poses.map(p=>p.point)),0),seconds:report.simulatedMs/1000};
    });
    job.records=[...records,...job.records??[]].slice(0,100);
    history();
    saveJob();
    playbackRuns=runs;
    if (reportHit) {
      useTool("inspect");
      review(reportHit.seam);
    }
    else if (hit) notice("result",t.collision + " · " + (hit.name ?? hit.with),true);
    else if (report.verdict !== "completed") notice("result",t.failed+" · "+(report.error?.message ?? report.verdict),true);
    else if (inline && !stage?.play(report,device,weld,runs,paused)) notice("result",t.noTrack,true);
    else if (inline && !stage?.armChecked) notice("result",t.limited,true);
    else if (paused && inline) notice("result",t.poseHint3d);
    else if (!inline) notice("result",t.done+" · "+fmt(report.simulatedMs/1000)+" s");
  } catch (e) {
    if (revision===version) notice("result",String(e),true);
  } finally {
    busy = false;
    updateStatus();
  }
}

function bind() {
  document.body.onkeydown = e => {
    const tab=(e.target as HTMLElement).closest<HTMLButtonElement>("[data-step]");
    if (!tab || !["ArrowLeft","ArrowRight","Home","End"].includes(e.key)) return;
    e.preventDefault();
    const available=steps.filter(k=>!(el("tab-"+k) as HTMLButtonElement).disabled);
    const index=available.indexOf(step);
    const next=e.key==="Home"?0:e.key==="End"?available.length-1:
      (index+(e.key==="ArrowRight"?1:-1)+available.length)%available.length;
    switchStep(available[next]);
    el("tab-"+step).focus();
  };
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
    reportHit=null;
    if (input.dataset.part) input.setCustomValidity("");
    if (input.validity.valid) {
      if (input.dataset.edited !== "1") remember();
      input.dataset.edited = "1";
      if (input.dataset.part) {
        inputOrigin??=structuredClone(job);
        const next={...job.part!,[input.dataset.part]:input.valueAsNumber};
        const out=place(inputOrigin,next,linked);
        if (!validJob(out)) {
          input.setCustomValidity(words[lang].badField);
          return updateStatus();
        }
        job=out;
        const pts=nodes(active());
        const opts=settings(active());
        for (const k of ["dx","dy","pivotX","pivotY"] as const) {
          const field=document.querySelector<HTMLInputElement>(`[data-field="${k}"]`);
          if (field) field.value=String(opts[k]);
        }
        for (const num of document.querySelectorAll<HTMLInputElement>("input[data-node]")) {
          num.value=String(pts[Number(num.dataset.node)][Number(num.dataset.axis)]);
        }
      }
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
    if (field.id==="chosen") return select(Number(field.value));
    if (field.id==="linkPart") { linked=field.checked; return; }
    if (field.dataset.part) {
      inputOrigin=undefined;
      if (field.validity.valid) stage?.fit();
      return;
    }
    if (field.id==="snap" && stage) { stage.snap=field.checked; return draw(); }
    if (field.id==="speed" && stage) { stage.speed=Number(field.value); return; }
    if (field.id==="mode") { mode=field.value as Mode; return; }
    if (field.id==="shape") {
      remember();
      job.part!.shape=field.value as Shape;
      changed();
      return stage?.fit("iso");
    }
    if (field.dataset.choice) {
      remember();
      active().options={...active().options,[field.dataset.choice]:field.value};
      return changed();
    }
    if (["passes","layers","copies"].includes(field.dataset.field??"") && field.validity.valid) return render();
    if (field.id==="frame") { axes=field.value; anchor=null; revision++; return; }
    if (field.id==="target") {target=Number(field.value); return draw();}
    if (field.id==="scope") scope=field.value as typeof scope;
    else if (field.id === "testSource") {
      sourceTest = field.checked ? {} : null;
      sources = [];
      void refresh();
    }
    else if (field.id === "power" && sourceTest) sourceTest.id = field.value;
    else if (field.id === "arm") {
      arm = arms.find(r => r.id === field.value);
      anchor=null;
      axes="";
      reportHit=null;
      if (stage?.tool==="inspect") draw();
    }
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
    if (b.dataset.step) return switchStep(b.dataset.step as Step);
    if (b.dataset.time) return stage?.jump(Number(b.dataset.time));
    if (b.dataset.review) return review(Number(b.dataset.review));
    if (b.dataset.tool) return useTool(stage?.tool===b.dataset.tool?"select":b.dataset.tool as Tool);
    if (b.dataset.pick) {
      if (stage?.tool==="inspect") return review(Number(b.dataset.pick));
      return select(Number(b.dataset.pick));
    }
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
    if (stage && (b.id==="iso" || b.id==="top" || b.id==="front")) {
      stage.fit(b.id);
      if (stage.follow && stage.replaying) stage.seek(Number((el("seek") as HTMLInputElement).value));
      return;
    }
    switch (b.id) {
      case "pose": return void show(true,true);
      case "toolExit": return useTool("select");
      case "follow":
        if (stage) {
          stage.follow=!stage.follow;
          stage.fit("iso");
          stage.seek(Number((el("seek") as HTMLInputElement).value));
        }
        return;
      case "cellView":
        if (stage) {
          stage.follow=false;
          el("follow").setAttribute("aria-pressed","false");
          stage.fit("cell");
        }
        return;
      case "fitPart": remember(); job.part=fitPart(job,job.part!.shape); changed(); return stage?.fit("iso");
      case "mark": useTool("select"); revision++; draft=[]; notice("result",""); draw(); return updateStatus();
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
        const rows=(job.records??[]).map(r=>[new Date(r.date).toISOString(),r.seam+1,r.runs,csvNumber(r.mm),r.ok,csvNumber(r.seconds)].join(","));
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
        const {speed,current,pre,crater,post,weave,width,pitch,beadWidth,beadHeight}=settings(s);
        job.recipe=JSON.parse(JSON.stringify({speed,current,pre,crater,post,weave,width,pitch,beadWidth,beadHeight}));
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
        if (stage) stage.tool="select";
        return add({...sample().seams[0],kind:"arc",via:[[0,690,450]],options:{work:5,travel:4,approach:20,withdraw:25,speed:40,current:80,pre:200,post:300,crater:100,weave:"zigzag",pitch:30,width:4}});
      case "add": {
        if (stage) stage.tool="select";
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
        if (s.options?.work) s.options.work=-s.options.work;
        if (s.options?.travel) s.options.travel=-s.options.travel;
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
  job.part=job.part?Object.assign({},extra,job.part):fitPart(job);
  try { stage=createStage(); } catch (error) { console.warn("Weld 3D unavailable",error); }
  render();
  bind();
  app.onStop(()=>{ if (stage) stage.tool="select"; stop(); void refresh(); });
  app.onContext(c => { if (lang!==c.language) { lang=c.language; revision++; render(); } });
  app.onProjectChange(() => void refresh());
  await refresh();
  window.setInterval(() => { if (!document.hidden && (sourceTest || readError)) void refresh(false); },1500);
}
void start();

function add(s:Seam) {
  if (job.seams.length>=limit || !validJob({seams:[s],selected:0})) return notice("message",words[lang].badField,true);
  remember();
  job.seams.push(s);
  job.selected=job.seams.length-1;
  changed();
  showStep("seamTab");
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
