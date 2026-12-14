import { expect, it } from "vitest";
import { numberField, tabIndex, tabList, tabPanel } from "../starter/sdk/ui";

it("keeps native decimal precision on unconstrained Paint and Print fields", () => {
  const html = numberField({label:"Offset (mm)",value:-0.125,step:"any",data:{set:"face.x",num:"1"}});
  expect(html).toContain('data-set="face.x" data-num="1"');
  expect(html).toContain('step="any" required value="-0.125"');
  expect(html).not.toMatch(/min=|max=|undefined/);
});

it("wraps on enabled tabs and leaves Escape to the host", () => {
  expect(tabIndex("ArrowLeft",0,3)).toBe(2);
  expect(tabIndex("ArrowRight",2,3)).toBe(0);
  expect(tabIndex("Home",1,3)).toBe(0);
  expect(tabIndex("End",1,3)).toBe(2);
  expect(tabIndex("Escape",1,3)).toBeNull();
  expect(tabIndex("ArrowRight",-1,0)).toBeNull();
  const markup = tabList("A & B",[{key:"one",label:"<one>"},{key:"two",label:"Two",invalid:true}],"two");
  expect(markup).toContain('aria-label="A &amp; B"');
  expect(markup).toContain("&lt;one&gt;");
  expect(markup.match(/tabindex="0"/g)).toHaveLength(1);
  expect(tabPanel("two","")).toContain('aria-labelledby="tab-two"');
});
