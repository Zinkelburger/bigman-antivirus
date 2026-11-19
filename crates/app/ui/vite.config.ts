import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

// `--mode browser` runs the UI against fixture data in a normal browser.
// Any other mode is the Tauri webview talking to bigmand.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  clearScreen: false,
  server: { port: 1420, strictPort: true, host: "127.0.0.1" },
  build: { target: "es2022", outDir: "dist", sourcemap: false },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test-setup.ts"],
    css: false,
    // A hang guard, not a speed check: these tests click through whole pages
    // against the fixture daemon (which answers at once), so their time is
    // processor work, and on a machine busy with other builds that work takes
    // several times longer than 5 seconds of wall clock. Speed is asserted
    // where it matters, in processor time (timeline.test.ts).
    testTimeout: 60_000,
    hookTimeout: 60_000,
  },
});
