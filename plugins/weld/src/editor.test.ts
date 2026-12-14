import { describe, expect, it } from "vitest";
import { numberField } from "../../sdk";
import { editor, units } from "./editor";
import { sample } from "./model";
import { fields } from "./plan";
import { studio } from "./text";

describe("plugin number fields", () => {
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

  for (const [lang,t] of Object.entries(studio)) {
    it(`renders the same bounds and a separate suffix in ${lang}`, () => {
      const job = sample();
      const s = job.seams[0];
      s.options = {mode:"intermittent", weave:"triangle", copies:2, passes:2, layers:2};
      const html = editor(job,t,0);
      for (const key of Object.keys(fields) as (keyof typeof fields)[]) {
        const [,min,max,step] = fields[key];
        const row = html.split("<label").find(line => line.includes(`data-field="${key}"`))!.split("</label>")[0];
        expect(row).toContain(`<span>${t[key]}</span>`);
        expect(row).toContain(`min="${min}" max="${max}" step="${step}"`);
        expect(t[key]).not.toContain(" · ");
        if (units[key]) expect(row).toContain(`class="dx-suffix">${units[key]}</span>`);
        else expect(row).not.toContain("dx-suffix");
      }
      expect(html).toContain('aria-label="A X (mm)"');
      expect(html).toContain('aria-label="B Z (mm)"');
      expect(html).toContain('data-angle="work"');
    });
  }
});
