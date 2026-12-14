// Check the source graph before bundling, including type imports and re-exports.
import { expect, it } from "vitest";
import ts from "typescript";

const root = ts.sys.getCurrentDirectory().replaceAll("\\","/") + "/";
const files = (folder:string) => ts.sys.readDirectory(root+folder, [".ts",".tsx",".js",".mjs"],
  ["**/node_modules/**","**/dist/**","**/dev/**","**/*.test.*"], ["**/*"]);
const options = {moduleResolution:ts.ModuleResolutionKind.Bundler};
function violations(entries:string[], shared:boolean) {
  const seen = new Set<string>();
  const issues:string[] = [];
  function visit(file:string) {
    if (seen.has(file)) return;
    seen.add(file);
    const text = ts.sys.readFile(file)!;
    for (const ref of ts.preProcessFile(text,true,true).importedFiles) {
      const spec = ref.fileName.split("?")[0];
      if (!spec.startsWith(".") && !spec.startsWith("/")) continue;
      const path = spec.startsWith("/") ? root+spec.slice(1) : file.slice(0,file.lastIndexOf("/")+1)+spec;
      const target = ts.resolveModuleName(path,file,options,ts.sys).resolvedModule?.resolvedFileName
        ?? ts.sys.resolvePath(path);
      const relative = target.replaceAll("\\","/").slice(root.length);
      const allowed = relative.startsWith("shared/") || (!shared && relative.startsWith("plugins/") && !relative.startsWith("plugins/devhost/"));
      if (!allowed) issues.push(file.slice(root.length)+" → "+ref.fileName);
      else if (/\.[cm]?[jt]sx?$/.test(target)) visit(target);
    }
  }
  entries.forEach(visit);
  return issues;
}

it("keeps shipped plugin code independent of app internals, even through re-exports", () => {
  const entries = ts.sys.getDirectories(root+"plugins").flatMap(name => {
    const folder = "plugins/"+name;
    return ts.sys.fileExists(root+folder+"/plugin.json") ? files(folder+"/src") : [];
  });
  expect(entries.some(f=>f.endsWith("/weld/src/main.ts"))).toBe(true);
  expect(violations(entries,false)).toEqual([]);
});

it("keeps shared rendering independent of both plugins and the host", () => {
  const entries = files("shared");
  expect(entries.length).toBeGreaterThan(0);
  expect(violations(entries,true)).toEqual([]);
});
