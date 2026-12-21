// Optional presentation helpers for self-contained plugin pages. All sizes have
// desktop defaults so the same file works on hosts predating the sizing tokens.
const workspaceStyles = `
.dx-workspace {
  display:grid;grid-template-columns:clamp(320px,40%,400px) minmax(0,1fr);
  height:100%;line-height:1.45;min-width:0;
}
.dx-workspace > aside {
  min-width:0;min-height:0;overflow:auto;padding:4px var(--dx-gap-md,12px) 0;
  background:var(--dx-bg-sunken,#f5f5f4);border-right:1px solid var(--dx-border,#0002);
  overflow-wrap:anywhere;
}
.dx-workspace > aside > :last-child {margin-bottom:var(--dx-gap-md,12px)}
.dx-workspace section {
  display:flex;flex-direction:column;gap:var(--dx-gap-sm,8px);
  padding:10px 0 12px;border-bottom:1px solid var(--dx-border,#0002)
}
.dx-workspace section:last-child {border-bottom:0}
.dx-workspace h2 {
  font-size:var(--dx-caption);text-transform:uppercase;letter-spacing:.06em;
  color:var(--dx-text-2,#5f5e5a);margin:6px 0 0;
}
.dx-workspace :focus-visible {outline:2px solid var(--dx-accent,#2563eb);outline-offset:1px}
.dx-workspace :is(button,select) {min-width:0;max-width:100%;overflow-wrap:anywhere}
.dx-workspace button.primary,.dx-workspace button.primary:hover:enabled {
  background:var(--dx-accent,#2563eb);color:var(--dx-accent-fg,#fff);border-color:var(--dx-accent,#2563eb)
}
.dx-workspace button.primary:hover:enabled {filter:brightness(1.08)}
@media(max-width:760px) {
  .dx-workspace {grid-template-columns:minmax(0,1fr);height:auto}
  .dx-workspace > aside {border-right:0;border-bottom:1px solid var(--dx-border,#0002);max-height:max(395px,58vh)}
  .dx-workspace .preview {height:max(370px,46vh);padding:10px 8px}
}
`;

const formStyles = `
.row .dx-field { flex: 1; }
.row { display: flex; gap: 8px; }
.field { display: flex; flex-direction: column; gap: 3px; flex: 1; min-width: 0; font-size: var(--dx-small); color: var(--text2); }
small, .hint { font-size: var(--dx-caption); color: var(--text3); margin: 0; }
input, select { min-width:0; max-width:100%; width: 100%; height: var(--dx-control); padding: 0 8px; border: 1px solid var(--line2); border-radius: var(--radius); background: var(--elev); color: var(--text); font: inherit; }
input[type="file"] { height: auto; padding: 5px; }
textarea { width: 100%; padding: 6px 8px; border: 1px solid var(--line2); border-radius: var(--radius); background: var(--elev); color: var(--text); font: var(--dx-caption)/1.4 var(--dx-mono); resize: vertical; }
input[type="checkbox"] { width: auto; height: auto; margin: 0 6px 0 0; }
.btn { min-height: var(--dx-control); padding: 4px 12px; border: 1px solid var(--line2); border-radius: var(--radius); background: var(--elev); color: var(--text); font: inherit; cursor: pointer; }
.btn:hover:not(:disabled), .icon:hover:not(:disabled) { background: var(--hover); }
.btn:disabled, .icon:disabled { opacity: .45; cursor: default; }
.btn.on, .icon.on { border-color: var(--accent); box-shadow: inset 0 0 0 1px var(--accent); }
.btn.set::after { content: " ✓"; color: var(--success); }
.icon { width: var(--dx-control); height: var(--dx-control); flex: none; padding: 0; border: 1px solid var(--line2); border-radius: var(--radius); background: var(--elev); color: var(--text2); font: inherit; cursor: pointer; }
.ok { color: var(--success); margin: 0; }
.warn { color: var(--warning); margin: 0; }
.error { color: var(--danger); margin: 0; }
.tools { display: flex; flex-wrap: wrap; gap: 6px; }
.step-row { border: 1px solid var(--line); border-radius: var(--radius); background: var(--elev); padding: 5px 7px; display: flex; flex-direction: column; gap: 5px; }
.step-row.block { background: none; border-style: dashed; }
.step-head { display: flex; align-items: center; gap: 6px; }
.step-head b { color: var(--accent); min-width: 18px; }
.grow { flex: 1; }
.step-fields { display: flex; flex-wrap: wrap; gap: 6px; align-items: end; }
.mini { display: flex; flex-direction: column; font-size: var(--dx-caption); color: var(--text3); width: 62px; }
.mini input { height: var(--dx-control); padding: 0 5px; }
.step-fields .wide { flex: 1 1 100%; height: var(--dx-control); }
.step-fields select { flex: 1 1 45%; height: var(--dx-control); }
.tick { display: flex; align-items: center; font-size: var(--dx-small); color: var(--text2); }
.slider { display: flex; align-items: end; gap: 12px; }
.slider .field { max-width: 360px; }
input[type="range"] { height: auto; padding: 0; border: 0; background: none; }
.stats { margin: 0; padding-left: 18px; color: var(--text2); }
.step-fields .mini.grow { flex: 1; width: auto; }
.step-fields small { flex: 1 1 100%; }
.step-fields textarea.wide { height: auto; }
.step-head select { width: auto; height: var(--dx-control); }
`;

const styles = `
:root.dx-ui {
  --dx-body:var(--dx-font-size,13px);
  --dx-small:var(--dx-font-size-sm,12px);
  --dx-caption:var(--dx-font-size-xs,11px);
  --dx-title:var(--dx-font-size-lg,15px);
  --dx-control:var(--dx-h-control,30px);
  --dx-mono:var(--dx-font-mono,"SF Mono",Menlo,Consolas,monospace);
  font:var(--dx-body)/1.4 var(--dx-font-ui,system-ui,sans-serif);
  font-variant-numeric:tabular-nums;
}
.dx-ui :is(.dx-value,input[type=number]) {
  font-family:var(--dx-mono);
  font-variant-numeric:tabular-nums;
}
.dx-ui input[type=number] {
  text-align:right;
  appearance:textfield;
  -moz-appearance:textfield;
}
.dx-ui input[type=number]::-webkit-inner-spin-button,
.dx-ui input[type=number]::-webkit-outer-spin-button {appearance:none;margin:0}
.dx-field {
  display:grid;
  grid-template-columns:minmax(0,1fr) minmax(110px,48%);
  gap:var(--dx-gap-sm,8px);
  align-items:center;
  font-size:var(--dx-small);
  color:var(--dx-text-2,#5f5e5a);
  overflow-wrap:anywhere;
}
.dx-number {
  display:flex;
  align-items:center;
  min-width:0;
  border:1px solid var(--dx-border-strong,#0003);
  border-radius:var(--dx-radius,6px);
  background:var(--dx-bg,#fff);
}
.dx-number input[type=number] {
  box-sizing:border-box;
  flex:1;
  width:0;
  min-width:0;
  min-height:calc(var(--dx-control) - 2px);
  border:0;
  padding:3px 6px;
  background:transparent;
  font-size:var(--dx-body);
  color:var(--dx-text,#1c1c1a);
}
.dx-number:focus-within {outline:2px solid var(--dx-accent,#2563eb);outline-offset:1px}
.dx-number input:focus {outline:none}
.dx-number:has(input:invalid) {border-color:var(--dx-danger,#dc2626)}
.dx-suffix {
  flex:none;
  white-space:nowrap;
  font-size:var(--dx-caption);
  box-sizing:content-box;
  min-width:2.5em;
  padding-right:5px;
  color:var(--dx-text-2,#5f5e5a);
}
.dx-ui aside .dx-field {
  display:flex; flex-direction:column; gap:3px; align-items:stretch; min-width:0;
}
.dx-ui aside .dx-number {background:var(--dx-bg-elev,#fff)}
.dx-ui aside .dx-number input[type=number] {
  font:inherit; height:auto; padding:0 8px; text-align:left;
}
.dx-tabs {
  position:sticky; top:0; z-index:1; display:flex; flex-wrap:wrap;
  gap:4px; margin-top:4px; background:var(--dx-bg-sunken,#f5f5f4);
}
.dx-tabs button {
  flex:1 0 auto; min-height:var(--dx-control); padding:0 5px; border:0;
  border-radius:0; border-bottom:2px solid transparent; font:inherit;
  background:none; color:var(--dx-text-2,#5f5e5a); cursor:pointer;
}
.dx-tabs button:hover:enabled {background:var(--dx-bg-hover,#0001)}
.dx-tabs button:disabled {opacity:.45;cursor:default}
.dx-tabs [aria-selected=true] {
  color:var(--dx-text,#1c1c1a); border-bottom-color:var(--dx-accent,#2563eb); font-weight:600;
}
.dx-tabs .invalid::after {
  content:"";display:inline-block;width:6px;height:6px;margin-left:3px;
  border-radius:50%;background:var(--dx-danger,#dc2626);
}
.dx-status {font-size:var(--dx-caption);overflow-wrap:anywhere}
.dx-actions {display:flex;align-items:center;flex-wrap:wrap;gap:6px}
.dx-actions button {min-height:var(--dx-control)}
.dx-ui aside :is(.field,.tick) {font-size:var(--dx-small)}
.dx-ui aside :is(.field input:not([type=checkbox],[type=range]),.field select,.btn) {min-height:var(--dx-control)}
.dx-ui aside :is(small,h2,.hint) {font-size:var(--dx-caption)}
.dx-ui aside :focus-visible {outline:2px solid var(--dx-accent,#2563eb);outline-offset:1px}
`;

/** Call once to opt into app typography, right-aligned numbers and unit fields. */
export function usePluginStyles(layout?: "workspace" | "form") {
  const root = document.documentElement;
  if (root.classList.contains("dx-ui")) return;
  const style = document.createElement("style");
  style.textContent = (layout === "form" ? formStyles : "") + (layout ? workspaceStyles : "") + styles;
  document.head.append(style);
  root.classList.add("dx-ui");
}

interface NumberField {
  label: string;
  value: number;
  unit?: string;
  min?: number;
  max?: number;
  step: number | "any";
  data?: Record<string, string>;
}

const escape = (s: string) => s.replaceAll("&", "&amp;").replaceAll("<", "&lt;")
  .replaceAll(">", "&gt;").replaceAll('"', "&quot;");

/** Markup for one required number, preserving native validation and precision. */
export function numberField({label, value, unit, min, max, step, data = {}}: NumberField): string {
  const attrs = Object.entries(data).map(([key, text]) => {
    if (!/^[a-z][a-z0-9-]*$/.test(key)) throw new Error("Invalid field attribute");
    return `data-${key}="${escape(text)}"`;
  }).join(" ");
  const bounds = (min == null ? "" : ' min="'+min+'"') + (max == null ? "" : ' max="'+max+'"');
  const suffix = unit ? `<span class="dx-suffix">${escape(unit)}</span>` : "";
  return `<label class="dx-field"><span>${escape(label)}</span><span class="dx-number">
    <input type="number" ${attrs}${bounds} step="${step}" required value="${value}">${suffix}
  </span></label>`;
}

interface Tab {
  key:string;
  label:string;
  disabled?:boolean;
  invalid?:boolean;
}

/** A single tab strip per plugin. IDs and data attributes are shared with tabPanel. */
export function tabList(label:string, items:readonly Tab[], active:string) {
  const buttons = items.map(({key,label,disabled,invalid}) => {
    const id = escape(key);
    return `<button role="tab" id="tab-${id}" data-step="${id}" class="${invalid?"invalid":""}"
      aria-selected="${key===active}" aria-controls="panel-${id}" tabindex="${key===active?0:-1}"
      ${disabled?"disabled":""}>${escape(label)}</button>`;
  });
  return `<nav class="tabs dx-tabs" role="tablist" aria-label="${escape(label)}">${buttons.join("")}</nav>`;
}

/** The body is trusted markup rendered by the plugin. */
export function tabPanel(key:string, body:string, hidden=false) {
  const id = escape(key);
  return `<div role="tabpanel" id="panel-${id}" aria-labelledby="tab-${id}"${hidden?" hidden":""}>${body}</div>`;
}

export function tabIndex(key:string, index:number, count:number) {
  if (count < 1 || index < 0) return null;
  switch (key) {
    case "Home": return 0;
    case "End": return count-1;
    case "ArrowLeft": return (index+count-1)%count;
    case "ArrowRight": return (index+1)%count;
    default: return null;
  }
}

/** Use the click path for keyboard navigation too, including page exit rules. */
export function bindTabs(activate:(key:string)=>void) {
  document.body.addEventListener("click", event => {
    const tab = (event.target as HTMLElement).closest<HTMLButtonElement>(".dx-tabs [data-step]");
    if (!tab || tab.disabled) return;
    activate(tab.dataset.step!);
    document.querySelector<HTMLButtonElement>('.dx-tabs [aria-selected="true"]')?.focus({preventScroll:true});
  });
  document.body.addEventListener("keydown", event => {
    const tab = (event.target as HTMLElement).closest<HTMLButtonElement>(".dx-tabs [data-step]");
    if (!tab || event.altKey || event.metaKey || event.ctrlKey) return;
    const enabled = [...tab.parentElement!.querySelectorAll<HTMLButtonElement>("button:enabled")];
    const next = tabIndex(event.key,enabled.indexOf(tab),enabled.length);
    if (next === null) return;
    event.preventDefault();
    enabled[next].click();
    document.querySelector('.dx-tabs [aria-selected="true"]')?.scrollIntoView({block:"nearest"});
  });
}
