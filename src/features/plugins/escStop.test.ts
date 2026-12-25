import { describe, expect, it } from "vitest";
import { readRust } from "../../testing/rust";
import { ESC_STOP, withEscStop } from "./escStop";
import { parseRequest } from "./bridge";

describe("Esc in a plugin page", () => {
  it("is the stop key before anything the page does itself", () => {
    expect(withEscStop("<!DOCTYPE html>\n<html></html>")).toBe(`<!DOCTYPE html>${ESC_STOP}\n<html></html>`);
    expect(withEscStop("<p>hello</p>")).toBe(`${ESC_STOP}<p>hello</p>`);
  });

  it("asks for a stop the app understands, with the text the core puts in", () => {
    expect(parseRequest({ dx: "plugin/1", id: 0, method: "app.stop" })).toMatchObject({ method: "app.stop" });
    expect(readRust("crates/deltax-core/src/plugins.rs").text).toContain(ESC_STOP);
  });
});
