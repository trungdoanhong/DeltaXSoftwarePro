// Build the offline D600 classroom from the same frontend as the desktop app.
// file: loads the browser simulator. No server or device connection is needed.
import { mkdir, writeFile } from "node:fs/promises";
import { build } from "vite";

const out = new URL("../bundles/tutorials/Delta-X-Academy/", import.meta.url);
const result = await build({
  base: "./",
  build: {
    write: false,
    assetsInlineLimit: 5_000_000,
    cssCodeSplit: false,
    rollupOptions: { output: { codeSplitting: false } },
  },
});
const entry = result.output.find(item => item.type === "chunk" && item.isEntry);
const styles = result.output.find(item => item.fileName.endsWith(".css"));
if (!entry || !styles || entry.dynamicImports.length || entry.imports.length) {
  throw new Error("Expected one self-contained app entry and stylesheet");
}
const code = entry.code.replace(/<\/script/gi, "<\\/script");
const html = `<!doctype html>
<html lang="vi"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Delta X Academy · D600</title><style>${styles.source}</style></head>
<body><div id="root"></div><script type="module">
try {
  const key = "dxsp.mock.settings";
  if (!localStorage.getItem(key)) localStorage.setItem(key, JSON.stringify({language:"vi",theme:"light"}));
} catch { /* Browser storage may be disabled. */ }
${code}
</script></body></html>`;
await mkdir(out, { recursive: true });
await writeFile(new URL("Academy.html", out), html);
console.log("Saved", new URL("Academy.html", out).pathname);
