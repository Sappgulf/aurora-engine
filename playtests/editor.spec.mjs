import { expect, test } from "@playwright/test";
import { execFile, spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdir, readFile } from "node:fs/promises";
import { createConnection, createServer as createTcpServer } from "node:net";
import { join } from "node:path";
import { promisify } from "node:util";

const exec = promisify(execFile);
const origin = "http://127.0.0.1:43128";
const readState = (page) => page.frameLocator("iframe").locator("canvas").evaluate(() => JSON.parse(window.auroraState()));
const readProject = (page) => page.frameLocator("iframe").locator("canvas").evaluate(() => JSON.parse(window.auroraDocument));
const readSelected = (page) => page.frameLocator("iframe").locator("canvas").evaluate(() => {
  const state = JSON.parse(window.auroraState());
  const project = JSON.parse(window.auroraDocument);
  return project.scenes.find((scene) => scene.id === state.scene)?.entities.find((entity) => entity.id === state.selection);
});
async function ready(page) {
  await page.goto("/");
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeEnabled({ timeout: 25000 });
}
async function input(page, label, value) {
  const field = page.getByLabel(label, { exact: true });
  await field.fill(String(value));
  await field.press("Enter");
}
async function download(page, display, destination) {
  const pending = page.waitForEvent("download", { timeout: 45000 });
  await page.getByRole("button", { name: "Export", exact: true }).click();
  await page.getByRole("button", { name: display }).click();
  await (await pending).saveAs(destination);
}

test("scene authoring, components, gizmos, prefabs, history, save and reopen", async ({ page }, testInfo) => {
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await ready(page);
  await page.screenshot({ path: testInfo.outputPath("desktop.png") });
  const original = await readSelected(page);
  expect(original.name).toBe("Relay");

  const viewport = page.frameLocator("iframe").locator("canvas");
  const box = await viewport.boundingBox();
  const state = await readState(page);
  const [x, y] = state.handles[0];
  await page.mouse.move(box.x + x - 4, box.y + y);
  await page.mouse.down();
  await expect.poll(async () => (await readState(page)).dragging).toBe(true);
  await page.mouse.move(box.x + x + 53, box.y + y, { steps: 6 });
  await page.mouse.up();
  await expect.poll(async () => (await readSelected(page)).transform.position[0]).toBeGreaterThan(0.2);
  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await expect.poll(async () => (await readSelected(page)).transform.position[0]).toBe(0);
  await page.getByRole("button", { name: "Redo", exact: true }).click();
  await expect.poll(async () => (await readSelected(page)).transform.position[0]).toBeGreaterThan(0.2);
  await page.getByRole("button", { name: "Rotate", exact: true }).click();
  await expect.poll(async () => (await readState(page)).gizmo).toBe("rotate");
  const [rx, ry] = (await readState(page)).handles[1];
  const rotation = (await readSelected(page)).transform.rotation;
  await page.mouse.move(box.x + rx, box.y + ry);
  await page.mouse.down();
  await expect.poll(async () => (await readState(page)).dragging).toBe(true);
  await page.mouse.move(box.x + rx + 26, box.y + ry + 20, { steps: 5 });
  await page.mouse.up();
  await expect.poll(async () => (await readSelected(page)).transform.rotation).not.toEqual(rotation);
  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await expect.poll(async () => (await readSelected(page)).transform.rotation).toEqual(rotation);
  await page.getByRole("button", { name: "Scale", exact: true }).click();
  await expect.poll(async () => (await readState(page)).gizmo).toBe("scale");
  const [sx, sy] = (await readState(page)).handles[0];
  await page.mouse.move(box.x + sx - 4, box.y + sy);
  await page.mouse.down();
  await expect.poll(async () => (await readState(page)).dragging).toBe(true);
  await page.mouse.move(box.x + sx + 30, box.y + sy, { steps: 4 });
  await page.mouse.up();
  await expect.poll(async () => (await readSelected(page)).transform.scale[0]).toBeGreaterThan(1.1);

  await input(page, "Name", "Edited Relay");
  await expect.poll(async () => (await readSelected(page))?.name).toBe("Edited Relay");
  await page.getByLabel("Add component").selectOption("spin");
  await expect.poll(async () => (await readSelected(page)).components.spin?.degrees_per_second).toBe(32);
  await input(page, "Degrees per second", 92);
  await expect.poll(async () => (await readSelected(page)).components.spin?.degrees_per_second).toBe(92);

  page.once("dialog", (dialog) => dialog.accept("Field relay"));
  await page.getByRole("button", { name: "Save selection" }).click();
  await expect(page.getByRole("button", { name: "Instantiate Field relay" })).toBeVisible();
  page.once("dialog", (dialog) => dialog.accept("Second scene"));
  await page.getByRole("button", { name: "Add scene" }).click();
  await expect.poll(async () => (await readProject(page)).scenes.length).toBe(2);
  await page.getByRole("button", { name: "Instantiate Field relay" }).click();
  await expect.poll(async () => (await readSelected(page))?.name).toBe("Edited Relay");
  const instance = await readSelected(page);
  expect(instance.id).not.toBe(original.id);
  expect(instance.components.spin.degrees_per_second).toBe(92);
  const project = await readProject(page);
  const newScene = project.scenes.find((item) => item.name === "Second scene");
  expect(newScene.entities.some((entity) => entity.parent === instance.id)).toBe(true);
  await page.getByRole("button", { name: "Set startup" }).click();
  await expect.poll(async () => (await readProject(page)).startup).toBe(newScene.id);

  const revision = (await readState(page)).revision;
  await page.getByRole("button", { name: "Play", exact: true }).click();
  await expect.poll(async () => (await readState(page)).time).toBeGreaterThan(.4);
  expect((await readState(page)).revision).toBe(revision);
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  expect((await readSelected(page)).transform).toEqual(instance.transform);

  const saving = page.waitForEvent("download");
  await page.locator(".toolbar").getByRole("button", { name: "Signal Station", exact: true }).click();
  await page.getByRole("button", { name: "Save project" }).click();
  const data = JSON.parse(await readFile(await (await saving).path(), "utf8"));
  expect(data.startup).toBe(newScene.id);

  await page.reload();
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeEnabled();
  await expect.poll(async () => (await readProject(page)).scenes.length).toBe(2);
  await page.getByLabel("Open Aurora project file").setInputFiles({
    name: "bad.aurora.json", mimeType: "application/json", buffer: Buffer.from('{"version":9}'),
  });
  await expect(page.getByRole("status")).toContainText(/missing field|unsupported/i);
  expect((await readProject(page)).scenes.length).toBe(2);
  await page.getByLabel("Open Aurora project file").setInputFiles({
    name: "saved.aurora.json", mimeType: "application/json",
    buffer: Buffer.from(JSON.stringify({ ...data, name: "Imported Station" })),
  });
  await expect.poll(async () => (await readProject(page)).name).toBe("Imported Station");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.getByRole("button", { name: "Export", exact: true })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
  await page.screenshot({ path: testInfo.outputPath("mobile.png") });
  expect(errors).toEqual([]);
});

async function listen(server) {
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return server.address().port;
}

async function launchAndCheck(executable, expected) {
  const reserved = createTcpServer();
  const port = await listen(reserved);
  await new Promise((resolve) => reserved.close(resolve));
  const child = spawn(executable, [], {
    stdio: "ignore", env: { ...process.env, AURORA_AGENT_PORT: String(port) },
  });
  try {
    async function engineState() {
      return new Promise((resolve) => {
        const socket = createConnection({ port, host: "127.0.0.1" });
        socket.setTimeout(1500);
        socket.on("connect", () => socket.write('{"id":1,"cmd":"state"}\n'));
        let line = "";
        socket.on("data", (buffer) => {
          line += buffer.toString();
          if (line.includes("\n")) {
            resolve(JSON.parse(line.trim()).result);
            socket.destroy();
          }
        });
        for (const event of ["error", "timeout", "close"]) {
          socket.on(event, () => { socket.destroy(); resolve(null); });
        }
      });
    }
    await expect.poll(async () => (await engineState())?.scene, { timeout: 20_000 }).toBe(expected.id);
    await expect.poll(async () => (await engineState())?.time).toBeGreaterThan(.1);
    expect((await engineState()).objects).toBe(expected.entities.length);
  } finally {
    child.kill();
  }
}

test("native and WebGPU exports run the edited startup scene", async ({ page }, testInfo) => {
  await ready(page);
  const forbidden = await page.request.post(`${origin}/api/export/web`, {
    headers: { Origin: "http://example.invalid", "Content-Type": "application/json" }, data: "{}",
  });
  expect(forbidden.status()).toBe(403);
  const invalid = await page.request.post(`${origin}/api/export/web`, {
    headers: { Origin: origin, "Content-Type": "application/json" }, data: "{}",
  });
  expect(invalid.status()).toBe(422);
  page.once("dialog", (dialog) => dialog.accept("Exported scene"));
  await page.getByRole("button", { name: "Add scene" }).click();
  await expect.poll(async () => (await readProject(page)).scenes.length).toBe(2);
  await page.getByRole("button", { name: "Add object" }).click();
  await page.getByRole("button", { name: "Sphere", exact: true }).click();
  await expect.poll(async () => (await readSelected(page))?.components.mesh?.shape).toBe("sphere");
  await input(page, "Position X", 1.25);
  await page.getByRole("button", { name: "Set startup" }).click();
  const startup = (await readProject(page)).scenes[1];
  await expect.poll(async () => (await readProject(page)).startup).toBe(startup.id);
  await page.locator(".scene-list").getByRole("button", { name: "Signal Station", exact: true }).click();
  await expect.poll(async () => (await readState(page)).scene).not.toBe(startup.id);

  const zip = testInfo.outputPath("web.zip");
  await download(page, /Standalone WebGPU/, zip);
  const web = testInfo.outputPath("web");
  await mkdir(web, { recursive: true });
  await exec("unzip", ["-q", zip, "-d", web]);
  const staticServer = createServer(async (request, response) => {
    const name = new URL(request.url, "http://test").pathname.split("/").at(-1) || "index.html";
    try {
      const bytes = await readFile(join(web, name));
      const type = name.endsWith(".wasm") ? "application/wasm" : name.endsWith(".js") ? "text/javascript" : name.endsWith(".json") ? "application/json" : "text/html";
      response.writeHead(200, { "Content-Type": type }).end(bytes);
    } catch { response.writeHead(404).end(); }
  });
  const port = await listen(staticServer);
  try {
    const exported = await page.context().newPage();
    await exported.goto(`http://127.0.0.1:${port}/nested/`);
    await expect.poll(() => exported.evaluate(() => JSON.parse(window.auroraState?.() || "null")?.scene), { timeout: 20_000 }).toBe(startup.id);
    await expect(exported.getByRole("status")).toContainText("Right-drag");
    await expect.poll(() => exported.evaluate(() => JSON.parse(window.auroraDiagnostics?.() || "null")?.mesh_draw_calls)).toBe(1);
    const packed = JSON.parse(await readFile(join(web, "scene.json"), "utf8"));
    expect(packed.scenes[1].entities[0].transform.position[0]).toBe(1.25);
    await exported.close();
  } finally { staticServer.close(); }

  const nativeZip = testInfo.outputPath("native.zip");
  await download(page, /Native application/, nativeZip);
  const native = testInfo.outputPath("native");
  await mkdir(native, { recursive: true });
  await exec("unzip", ["-q", nativeZip, "-d", native]);
  const app = join(native, "Aurora Scene.app");
  const executable = process.platform === "darwin" ? join(app, "Contents", "MacOS", "aurora-scene") : join(native, "aurora-scene");
  if (process.platform === "darwin") await exec("codesign", ["--verify", "--strict", app]);
  const source = process.platform === "darwin" ? join(app, "Contents", "Resources", "scene.json") : join(native, "scene.json");
  const result = await exec(executable, ["--verify", source]);
  expect(JSON.parse(result.stdout).startup).toBe(startup.id);
  await launchAndCheck(executable, startup);
});
