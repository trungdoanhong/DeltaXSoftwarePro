import { describe, expect, it } from "vitest";
import { previewCore, previews } from "./remotePreview";

describe("Remote plugin previews", () => {
  it("ships only the eight sample pages and seals each before its first script", async () => {
    expect(previews.map(p => p.plugin.manifest.id.split(".").pop()).sort()).toEqual([
      "art", "learn", "paint", "pallet", "print", "square", "touch", "weld",
    ]);
    for (const preview of previews) {
      const page = await preview.load();
      if (!("srcdoc" in page)) throw new Error("Expected dev preview");
      const { srcdoc } = page;
      expect(srcdoc).toContain("<script>");
      expect(srcdoc.split("<script>")[0]).toContain("connect-src 'none'");
      expect(preview.plugin.control).toBe(false);
    }
  }, 20000);

  it("keeps writes in one tab and refuses control even for Paint", async () => {
    const paint = previews.find(p => p.plugin.manifest.namespace === "Paint")!;
    const call = previewCore(paint);
    await call("storage.set", { value: "test" });
    expect(await call("storage.get", {})).toBe("test");
    expect(await previewCore(paint)("storage.get", {})).toBeNull();
    expect(await call("control.state", {})).toMatchObject({ allowed: false });
    for (const method of ["control.act", "control.run", "control.stopProgram", "net.fetch", "phone.drive"]) {
      await expect(call(method, {})).rejects.toBeDefined();
    }
    const learn = previewCore(previews.find(p => p.plugin.manifest.namespace === "Learn")!);
    await expect(learn("helper.fetch", {})).rejects.toBeDefined();
    expect(await learn("vision.jobs", {})).toEqual([]);
  });

  it("uses the sample arm and walks a path entirely in the browser", async () => {
    const call = previewCore(previews.find(p => p.plugin.manifest.namespace === "Weld")!);
    expect(await call("project.info", {})).toMatchObject({ robots: [{ model: "elbot", simulated: true }] });
    const report = await call("programs.dryRun", { source: "G01 X100 Y500 Z300 F100", path: true });
    expect(report).toMatchObject({ verdict: "completed", devices: [{ simulated: true, robot: { end: { x: 100 } } }] });
  });
});
