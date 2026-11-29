/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Tauri expects a fixed port and no screen clearing.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**", "**/mods/**"] } },
  // Production builds are minified (default minifier): enough to deter casual copying.
  build: { target: "es2022", sourcemap: false },
  test: { environment: "node", include: ["ui/**/*.test.ts"] },
});
