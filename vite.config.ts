/// <reference types="vitest/config" />
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import path from "path";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  resolve: {
    alias: {
      "@": path.resolve(__dirname, "."),
    },
  },
  test: {
    environment: "jsdom",
    testTimeout: 20000, // user-event typing + recharts in jsdom is slow on loaded machines
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    exclude: [".claude/**", "node_modules/**"],
    coverage: {
      provider: "v8",
      include: ["src/**/*.{ts,tsx}"],
      exclude: ["src/**/*.test.*", "src/test/**", "src/main.tsx"],
      reporter: ["text-summary", "lcov"],
    },
  },
  server: {
    port: 1420,
    strictPort: true,
    host: "127.0.0.1",
    // Never watch Rust build output or agent worktrees: they hold hundreds of thousands of files
    // and exhaust the OS file-watcher limit (ENOSPC), which kills `tauri dev`.
    watch: { ignored: ["**/src-tauri/**", "**/.claude/**", "**/target/**"] },
  },
});
