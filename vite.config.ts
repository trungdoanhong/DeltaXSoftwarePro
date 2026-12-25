import { defineConfig } from "vite";
import { dirname } from "node:path";
import { buildPage } from "./plugins/starter/scripts/build.mjs";
import { withPolicy } from "./plugins/starter/scripts/dev.mjs";
import react from "@vitejs/plugin-react";

const host = process.env.TAURI_DEV_HOST;
let serve = false;

export default defineConfig({
  plugins: [react(), {
    name: "remote-plugin-preview",
    enforce: "pre",
    configResolved(config) { serve = config.command === "serve"; },
    async load(id) {
      if (!id.endsWith("/index.html?dx-preview")) return;
      const page = withPolicy(await buildPage(dirname(id)));
      // srcdoc inherits the Remote workbench's script-src 'self'. A separate
      // document keeps the starter kit policy without relaxing the workbench.
      if (serve) return `export default {srcdoc: ${JSON.stringify(page)}}`;
      const ref = this.emitFile({ type: "asset", name: "plugin.html", source: page });
      return `export default {src: import.meta.ROLLUP_FILE_URL_${ref}}`;
    },
  }],
  // The robots' 3D models (src/features/robot3d/models).
  assetsInclude: ["**/*.glb"],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**", "**/target/**", "**/crates/**"] },
  },
  build: {
    target: "es2022",
    sourcemap: false,
  },
  test: {
    environment: "node",
    include: ["src/**/*.test.{ts,tsx}", "plugins/**/*.test.ts", "scripts/**/*.test.ts"],
    // Without it `*.css?raw` is an empty text (src/components/kit.test.ts reads the styles).
    css: true,
  },
});
