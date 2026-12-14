import { numberField } from "../../sdk";
import { icon } from "./icons";
import type { Job, Seam } from "./model";
import { choices, fields, nodes, settings, type Field } from "./plan";
import { studio } from "./text";

type Text = typeof studio.en;

export const steps = ["part","seamTab","torchTab","processTab","cell"] as const;
export type Step = typeof steps[number];

export function tabs(t:Text, active:Step, has3D:boolean) {
  const items = steps.map(key => `<button role="tab" id="tab-${key}" data-step="${key}"
    aria-selected="${key===active}" aria-controls="panel-${key}" tabindex="${key===active?0:-1}"
    ${key==="part" && !has3D?"disabled":""}>${t[key]}</button>`);
  return `<nav class="tabs" role="tablist" aria-label="${t.steps}">${items.join("")}</nav>`;
}

export function panel(key:Step, body:string) {
  return `<div role="tabpanel" id="panel-${key}" aria-labelledby="tab-${key}" hidden>${body}</div>`;
}


// Units are independent of the translated labels and never enter the numeric value.
export const units: Record<Field,string> = {
  work:"°", travel:"°", speed:"mm/s", approach:"mm", withdraw:"mm",
  current:"A", pre:"ms", crater:"ms", post:"ms", beadWidth:"mm", beadHeight:"mm",
  width:"mm", pitch:"mm", stitch:"mm", gap:"mm", passes:"", layers:"", copies:"",
  step:"mm", rise:"mm", dx:"mm", dy:"mm", indexAngle:"°", pivotX:"mm", pivotY:"mm",
};

export const label = (s:Seam,k:number) => !k ? "A" : k===nodes(s).length-1 ? "B" : String(k);
export function editor(job:Job,t:Text,target:number) {
  const s = job.seams[job.selected], o = settings(s);
  const nums = (...keys:Field[]) => keys.map(key => {
    const [,min,max,step] = fields[key];
    const label = [t[key], units[key]].filter(Boolean).join(", ");
    const input = numberField({label, value:o[key], min,max,step, data:{field:key}});
    if (key!=="work" && key!=="travel") return input;
    return `<div class="angle">${input}
      <input type="range" data-angle="${key}" min="${min}" max="${max}" step="${step}" value="${o[key]}" aria-label="${t[key]} (°)">
    </div>`;
  }).join("");
  const pick = (key:keyof typeof choices) => `<label class="dx-field"><span>${t[key]}</span><select data-choice="${key}">${choices[key].map(k=>`<option value="${k}" ${k===o[key]?"selected":""}>${t[k]}</option>`).join("")}</select></label>`;
  const seam = `
    <div class="actions kinds">${(["line","arc","curve"] as const).map(k=>`<button data-kind="${k}" aria-pressed="${(s.kind??"line")===k}">${t[k]}</button>`).join("")}</div>
    <div class="fields"><span></span><span>X</span><span>Y</span><span>Z</span>
    ${nodes(s).map((p,k) => `<label>${label(s,k)}</label>`+p.map((v,i)=>`<input aria-label="${label(s,k)} ${"XYZ"[i]} (mm)" data-node="${k}" data-axis="${i}" type="number" required min="-10000" max="10000" step="0.001" value="${v}">`).join("")).join("")}</div>
    ${s.kind==="curve"?`<div class="actions"><button id="insert" ${s.via!.length>=20?"disabled":""}>${icon("mark")}${t.insert}</button><button id="trim" ${s.via!.length<=1?"disabled":""}>${icon("minus")}${t.trim}</button></div>`:""}
    ${s.draft?`<p class="bad">${t.draftHint}</p>`:""}
    <div class="actions"><button id="reverse">${icon("swap")}${t.reverse}</button><button id="remove" ${job.seams.length===1?"disabled":""}>${icon("trash")}${t.remove}</button></div>
    <details id="teach"><summary>${t.teach}</summary>
      <label>${t.selected}<select id="target">${nodes(s).map((_,i)=>`<option value="${i}" ${i===target?"selected":""}>${label(s,i)}</option>`).join("")}</select></label>
      <p class="sub">${t.poseHint}</p>
      <div class="actions"><button id="capture">${t.capture}</button><select aria-label="${t.taught}" id="taught" hidden></select><button id="apply" hidden>${t.apply}</button></div>
      <details id="import"><summary>${t.import}</summary>
        <label>${t.frame}<select id="frame"></select></label>
        <p class="sub">${t.phoneHint}</p>
        <div class="actions"><button id="anchor">${t.anchor}</button><button id="phone">${t.phone}</button><button id="verify">${t.verify}</button></div>
        <p class="sub">${t.dxfHint}</p>
        <div class="actions"><button id="dxf">${t.dxf}</button><select id="edges" aria-label="DXF" hidden></select><button id="addEdge" hidden>${t.addEdge}</button></div>
      </details><p id="message" role="status"></p>
    </details>
  `;
  const torch = `<section id="torch"><h2>${t.torch}</h2>
    <div class="options">${nums("work","travel","speed","approach","withdraw")}</div>
  </section>`;
  const process = `<section id="process"><h2>${t.process}</h2><p class="sub">${t.sequence}</p>
      <div class="options">${nums("current","pre","crater","post","beadWidth","beadHeight")}${pick("weave")}${o.weave!=="none"?nums("width","pitch"):""}</div>
      <div class="actions"><button id="saveRecipe">${t.saveRecipe}</button><button id="loadRecipe" ${!job.recipe?"disabled":""}>${t.loadRecipe}</button></div><p id="recipe"></p>
    </section>
    <section id="pattern"><h2>${t.pattern}</h2><div class="options">
      ${pick("mode")}${o.mode==="intermittent"?nums("stitch"):""}${o.mode!=="continuous"?nums("gap"):""}
      ${nums("passes","layers","copies")}${o.passes>1?nums("step"):""}${o.layers>1?nums("rise"):""}
      ${o.copies>1?nums("dx","dy","indexAngle","pivotX","pivotY")+pick("mirror"):""}
    </div></section>
    <details id="offsets"><summary>${t.offsets}${s.offsets?" · "+s.offsets.length:""}</summary>
      <p class="sub">${t.offsetHint}</p>
      <div class="actions"><button id="loadOffsets">${t.loadOffsets}</button>
      ${s.offsets?`<button id="clearOffsets">${t.clearOffsets}</button>`:""}</div>
      <p id="offsetError" role="status"></p>
      ${s.offsets?`<pre>percent,dx,dy,dz\n${s.offsets.join("\n")}</pre>`:""}
    </details>`;
  return {seam,torch,process};
}
