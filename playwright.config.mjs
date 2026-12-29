import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "e2e",
  // one daemon on one fixed port, so tests must not run in parallel
  workers: 1,
  fullyParallel: false,
  timeout: 60_000,
  reporter: [["list"]],
});
