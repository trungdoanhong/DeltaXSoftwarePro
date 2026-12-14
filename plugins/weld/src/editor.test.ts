import { describe, expect, it } from "vitest";
import { numberField } from "../../sdk";
import { editor, panel, steps, tabs, units } from "./editor";
import { sample } from "./model";
import { fields } from "./plan";
import { studio } from "./text";

describe("Weld settings", () => {
  it("keeps precision, escapes plugin text and only accepts data attributes", () => {
    const props = { label: 'X <tool>', unit: 'mm & °', value: -123.456, min: -10000, max: 10000, step: 0.001 };
    const html = numberField({ ...props, data: { part: 'x" onclick="bad' } });
    expect(html).toContain("X &lt;tool&gt;");
    expect(html).toContain("mm &amp; °");
    expect(html).toContain('data-part="x&quot; onclick=&quot;bad"');
    expect(html).toContain('min="-10000" max="10000" step="0.001" required value="-123.456"');
    expect(() => numberField({ ...props, data: { 'x onclick': 'bad' } })).toThrow();
    expect(numberField({ ...props, unit: "" })).not.toContain("dx-suffix");
  });

  it("connects every tab to its own panel with a single keyboard entry point", () => {
    for (const t of Object.values(studio)) {
      const nav = tabs(t,"seamTab",false);
      expect(nav.match(/role="tab"/g)).toHaveLength(5);
      expect(nav.match(/tabindex="0"/g)).toHaveLength(1);
      expect(nav).toContain(`disabled>${t.part}</button>`);
      for (const key of steps) {
        expect(nav).toContain(`aria-controls="panel-${key}"`);
        expect(panel(key,"")).toContain(`aria-labelledby="tab-${key}"`);
      }
    }
  });

  for (const [lang,t] of Object.entries(studio)) {
    it(`renders the same bounds and units above the inputs in ${lang}`, () => {
      const job = sample();
      const s = job.seams[0];
      s.options = {mode:"intermittent", weave:"triangle", copies:2, passes:2, layers:2};
      const {seam,torch,process} = editor(job,t,0);
      const html = seam + torch + process;
      expect(torch).toContain('data-field="work"');
      expect(process).toContain('data-field="layers"');
      expect(seam).toContain('id="teach"');
      for (const key of Object.keys(fields) as (keyof typeof fields)[]) {
        const [,min,max,step] = fields[key];
        const row = html.split("<label").find(line => line.includes(`data-field="${key}"`))!.split("</label>")[0];
        expect(row).toContain(`<span>${[t[key],units[key]].filter(Boolean).join(", ")}</span>`);
        expect(row).toContain(`min="${min}" max="${max}" step="${step}"`);
        expect(t[key]).not.toContain(" · ");
        expect(row).not.toContain("dx-suffix");
      }
      expect(html).toContain('aria-label="A X (mm)"');
      expect(html).toContain('aria-label="B Z (mm)"');
      expect(html).toContain('data-angle="work"');
    });
  }
});
