import { fileURLToPath } from "node:url";
import { defineConfig } from "@playwright/test";

const hardware = process.env.AURORA_HARDWARE === "1";

export default defineConfig({
  testDir: "../playtests",
  testMatch: "engine-preview.spec.mjs",
  outputDir: "../test-results/engine-preview",
  workers: 1,
  timeout: 65_000,
  use: {
    baseURL: "http://127.0.0.1:43127",
    browserName: "chromium",
    headless: !hardware,
    viewport: { width: 1280, height: 800 },
    trace: "retain-on-failure",
    launchOptions: {
      executablePath: process.platform === "darwin"
        ? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
        : undefined,
      args: hardware ? ["--enable-unsafe-webgpu"] : ["--enable-unsafe-webgpu", "--use-angle=swiftshader"],
    },
  },
  webServer: {
    command: "python3 -m http.server 43127 --bind 127.0.0.1 --directory dist/engine-preview",
    cwd: fileURLToPath(new URL("..", import.meta.url)),
    url: "http://127.0.0.1:43127",
    reuseExistingServer: true,
  },
});
