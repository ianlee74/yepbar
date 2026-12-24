import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  server: { port: 5174, strictPort: true },
  // Old browsers don't matter here: WebView2 updates itself. The polyfill would need an inline script.
  build: { target: "es2023", modulePreload: { polyfill: false }, assetsInlineLimit: 0 },
  test: { environment: "jsdom", globals: true, setupFiles: "./src/test-setup.ts" },
});
