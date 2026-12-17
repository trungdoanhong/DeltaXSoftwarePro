import { defineConfig } from "vite";
import { dirname } from "node:path";
import { buildPage } from "./plugins/starter/scripts/build.mjs";
import { withPolicy } from "./plugins/starter/scripts/dev.mjs";
import react from "@vitejs/plugin-react";

const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react(), {
    name: "remote-plugin-preview",
    enforce: "pre",
    async load(id) {
      if (!id.endsWith("/index.html?dx-preview")) return;
      const page = await buildPage(dirname(id));
      return `export default ${JSON.stringify(withPolicy(page))}`;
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
    include: ["src/**/*.test.{ts,tsx}", "plugins/**/*.test.ts"],
  },
});
