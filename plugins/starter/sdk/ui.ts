// Optional presentation helpers for self-contained plugin pages. All sizes have
// desktop defaults so the same file works on hosts predating the sizing tokens.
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
export function usePluginStyles() {
  const root = document.documentElement;
  if (root.classList.contains("dx-ui")) return;
  const style = document.createElement("style");
  style.textContent = styles;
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
