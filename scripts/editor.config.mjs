import { defineConfig } from "@playwright/test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const hardware = process.env.AURORA_HARDWARE === "1";
const baseURL = `http://127.0.0.1:${Number(process.env.AURORA_EDITOR_PORT || 43128)}`;
export default defineConfig({
  testDir: "../playtests",
  testMatch: ["editor.spec.mjs", "editor-agent.spec.mjs"],
  outputDir: "../test-results/editor",
  workers: 1,
  timeout: 120_000,
  reporter: "line",
  use: {
    baseURL,
    browserName: "chromium",
    headless: !hardware,
    viewport: { width: 1536, height: 1024 },
    trace: "retain-on-failure",
    launchOptions: {
      executablePath: process.platform === "darwin" ? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" : undefined,
      args: hardware ? ["--enable-unsafe-webgpu"] : ["--enable-unsafe-webgpu", "--use-angle=swiftshader"],
    },
  },
  webServer: { command: "npm run editor", cwd: root, url: baseURL, reuseExistingServer: true },
});
