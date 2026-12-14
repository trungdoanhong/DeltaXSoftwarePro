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
  min: number;
  max: number;
  step: number;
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
  const suffix = unit ? `<span class="dx-suffix">${escape(unit)}</span>` : "";
  return `<label class="dx-field"><span>${escape(label)}</span><span class="dx-number">
    <input type="number" ${attrs} min="${min}" max="${max}" step="${step}" required value="${value}">${suffix}
  </span></label>`;
}
