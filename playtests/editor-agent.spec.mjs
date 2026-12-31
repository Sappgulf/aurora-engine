// Drives the live editor through the real MCP server, as an agent would.
import { expect, test } from "@playwright/test";
import { spawn } from "node:child_process";
import { readFile, stat, writeFile } from "node:fs/promises";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const port = String(process.env.AURORA_EDITOR_PORT || 43128);

function agent() {
  const child = spawn(process.execPath, [fileURLToPath(new URL("../tools/aurora-editor/mcp.mjs", import.meta.url))],
    { env: { ...process.env, AURORA_EDITOR_PORT: port }, stdio: ["pipe", "pipe", "inherit"] });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  let id = 0;
  async function raw(name, args = {}) {
    child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id: ++id, method: "tools/call", params: { name, arguments: args } })}\n`);
    return JSON.parse((await lines.next()).value).result;
  }
  return {
    close: () => child.kill(),
    raw,
    async use(name, args) {
      const result = await raw(name, args);
      expect(result.isError, `${name}: ${result.content[0].text}`).toBeFalsy();
      return JSON.parse(result.content.at(-1).text);
    },
    async refused(name, args) {
      const result = await raw(name, args);
      expect(result.isError).toBe(true);
      return result.content[0].text;
    },
  };
}

test("an agent builds, inspects, captures, plays, saves and exports the open project", async ({ page }, info) => {
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto("/");
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeEnabled({ timeout: 25000 });
  const mcp = agent();
  try {
    expect((await mcp.use("open_editor")).project).toBe("Signal Station");
    await mcp.use("new_project", { name: "Agent courtyard" });
    const { created } = await mcp.use("create_objects", { objects: [
      { name: "Ground", scale: [16, .2, 16], position: [0, -.1, 0], components: { mesh: { color: "#59636b" } } },
      { name: "Lamp", position: [2, 0, 0], children: [
        { name: "Post", position: [0, 1, 0], scale: [.15, 2, .15], components: { mesh: { shape: "cylinder" } } },
        { name: "Bulb", position: [0, 2.2, 0], scale: [.4, .4, .4], components: { mesh: { shape: "sphere", color: "#ffc070", emission: 4 }, point_light: { color: "#ffb060", intensity: 25, range: 9 } } }] },
      { name: "Arch", position: [-2, 1, 0], scale: [3, 3, 3], components: { mesh: { shape: "torus", color: "#4bb7a8" }, motion: { offset: [0, .4, 0], period: 1 } } },
      { name: "Shot", position: [6, 4, 8], look_at: [0, 1, 0], components: { camera: {} } },
    ] });
    expect(created.map((item) => item.name)).toEqual(["Ground", "Lamp", "Post", "Bulb", "Arch", "Shot"]);
    const byName = Object.fromEntries(created.map((item) => [item.name, item.id]));
    expect(created[2].parent).toBe(byName.Lamp);
    await expect(page.locator(".tree").getByRole("button", { name: "Arch", exact: true })).toBeVisible();

    const { updated } = await mcp.use("update_objects", { updates: [
      { id: byName.Arch, name: "Gate", components: { mesh: { metallic: .8 } } }, { id: byName.Lamp, position: [3, 0, 1] }] });
    expect(updated.find((item) => item.name === "Gate").components.mesh).toMatchObject({ shape: "torus", metallic: .8 });
    expect((await mcp.use("duplicate_object", { id: byName.Lamp, count: 2, offset: [-3, 0, 0] })).created).toHaveLength(6);
    // One undo reverses the whole duplication, however many objects it made.
    await mcp.use("history", { action: "undo" });
    expect((await mcp.use("get_scene")).objects).toHaveLength(6);
    expect(await mcp.refused("update_objects", { updates: [{ id: byName.Lamp, name: "Lost" }, { id: byName.Lamp, parent: byName.Bulb }] })).toMatch(/cyclic/);
    expect((await mcp.use("get_scene")).objects.some((item) => item.name === "Lost")).toBe(false);

    const { environment } = await mcp.use("set_environment", { background: "#0a0e1c", ambient: .2, bloom: .9, fog: .02 });
    expect(environment.exposure).toBeCloseTo(1.1);
    const prefab = await mcp.use("manage_prefab", { action: "save", object: byName.Lamp });
    await mcp.use("manage_prefab", { action: "place", prefab: prefab.prefab, position: [-4, 0, 3] });

    const night = await mcp.raw("screenshot", { clean: true, max_width: 800 });
    expect(night.content[0].mimeType).toBe("image/jpeg");
    const image = Buffer.from(night.content[0].data, "base64");
    await writeFile(info.outputPath("agent-view.jpg"), image);
    // A blank canvas compresses to a few kilobytes; a lit scene does not.
    expect(image.length).toBeGreaterThan(9000);
    await mcp.use("save_screenshot", { through_camera: true, clean: true, path: info.outputPath("agent-camera.jpg") });
    expect((await mcp.use("get_project")).playing).toBe(false);

    await mcp.use("set_playing", { playing: true });
    expect(await mcp.refused("delete_objects", { ids: [byName.Arch] })).toMatch(/Stop play mode/);
    await mcp.use("set_playing", { playing: false });
    expect((await mcp.use("delete_objects", { ids: [byName.Lamp, byName.Bulb] })).deleted).toBe(3);

    const path = info.outputPath("agent.aurora.json");
    await mcp.use("save_project", { path });
    expect(JSON.parse(await readFile(path, "utf8")).name).toBe("Agent courtyard");
    expect(await mcp.refused("save_project", { path })).toMatch(/overwrite/);
    await mcp.use("open_project", { path });
    const zip = info.outputPath("agent.zip");
    await mcp.use("export_project", { platform: "web", path: zip });
    expect((await stat(zip)).size).toBeGreaterThan(100_000);
    expect(errors).toEqual([]);
  } finally { mcp.close(); }
});

test("agent access rejects callers without the local token", async ({ request, baseURL }) => {
  for (const [method, route] of [["post", "call"], ["get", "status"], ["get", "events"], ["get", "setup"], ["post", "result"]]) {
    const response = await request[method](`/api/agent/${route}`, { headers: { Origin: "https://example.com" }, ...(method === "post" && { data: { method: "snapshot" } }) });
    expect(response.status(), route).toBe(403);
  }
  const exported = await request.post(`${baseURL}/api/export/web`, { headers: { Origin: "https://example.com" }, data: {} });
  expect(exported.status()).toBe(403);
});

test("scene settings, new components and keyboard deletion", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeEnabled({ timeout: 25000 });
  const read = () => page.frameLocator("iframe").locator("canvas").evaluate(() => ({
    state: JSON.parse(window.auroraState()), project: JSON.parse(window.auroraDocument) }));
  await page.locator(".scene-row").first().click();
  await page.getByLabel("Look").selectOption("Night");
  await expect.poll(async () => (await read()).project.scenes[0].environment?.ambient).toBeCloseTo(.18);
  await page.getByLabel("Look").selectOption("Studio");
  await expect.poll(async () => (await read()).project.scenes[0].environment).toBeUndefined();
  await page.getByRole("button", { name: "Add object", exact: true }).click();
  await page.getByRole("button", { name: "Point light", exact: true }).click();
  await expect(page.getByLabel("Range", { exact: true })).toHaveValue("8");
  // Typed values finer than the arrow step are kept, not silently reverted.
  await page.getByLabel("Intensity", { exact: true }).fill("12.35");
  await page.getByLabel("Intensity", { exact: true }).press("Enter");
  const light = async () => { const { state, project } = await read(); return project.scenes[0].entities.find((item) => item.id === state.selection); };
  await expect.poll(async () => (await light())?.components.point_light?.intensity).toBeCloseTo(12.35);
  const before = (await read()).project.scenes[0].entities.length;
  await page.locator(".tree").getByRole("button", { name: "Point light", exact: true }).press("Delete");
  await expect.poll(async () => (await read()).project.scenes[0].entities.length).toBe(before - 1);

  // A rejected edit must not stop later viewport changes from autosaving.
  const canvas = page.frameLocator("iframe").locator("canvas");
  await canvas.evaluate(() => window.auroraGame("edit", JSON.stringify({ op: "remove", id: 9999 })));
  await expect(page.getByRole("status")).toContainText("not found");
  await canvas.press("Control+z");
  await expect.poll(async () => (await read()).project.scenes[0].entities.length).toBe(before);
  await expect(page.getByText("Saved locally", { exact: true })).toBeVisible();
  await page.reload();
  await expect.poll(async () => (await read()).project.scenes[0].entities.length, { timeout: 25000 }).toBe(before);

  await page.getByRole("button", { name: "Agents", exact: true }).click();
  await expect(page.getByRole("dialog")).toContainText("claude mcp add");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();
});

test("an agent finishes the playable sample, and a person can build and play a level", async ({ page }, info) => {
  await page.goto("/");
  const play = page.getByRole("button", { name: "Play", exact: true });
  await expect(play).toBeEnabled({ timeout: 25000 });
  const canvas = page.frameLocator("iframe").locator("canvas");
  const read = () => canvas.evaluate(() => ({ state: JSON.parse(window.auroraState()), project: JSON.parse(window.auroraDocument) }));
  const mcp = agent();
  try {
    await mcp.use("new_project", { template: "playground" });
    const forward = (seconds) => ({ seconds, forward: 1 });
    // Up the ramp, wait for the ferry, ride it, run onto the launch pad, land, and reach the beacon.
    const outcome = await mcp.raw("playtest", { steps: [{ seconds: .5 }, forward(3.55), { seconds: 1.95 }, forward(.5), { seconds: 3.6 }, forward(3.25), { seconds: .5 }, forward(1)] });
    expect(outcome.isError).toBeFalsy();
    await writeFile(info.outputPath("goal.jpg"), Buffer.from(outcome.content[0].data, "base64"));
    const result = JSON.parse(outcome.content[1].text);
    expect(result).toMatchObject({ finished: "You reached the beacon!", collectibles: 5 });
    expect(result.score).toBeGreaterThanOrEqual(10);
    expect((await read()).state).toMatchObject({ playing: false, play: null, can_undo: false });
    expect(await mcp.refused("playtest", { steps: [{ seconds: 25 }, { seconds: 25 }] })).toContain("30 seconds");

    await mcp.use("new_project", { name: "Hand made" });
    expect(await mcp.refused("playtest", { steps: [forward(1)] })).toContain("player component");
    await mcp.use("create_objects", { objects: [{ name: "Ground", position: [0, -.5, 0], scale: [30, 1, 30], components: { mesh: {} } }] });
  } finally { mcp.close(); }

  for (const name of ["Player", "Crate", "Pickup"]) {
    await page.getByRole("button", { name: "Add object", exact: true }).click();
    await page.locator(".object-menu").getByRole("button", { name, exact: true }).click();
    await expect(page.locator(".tree").getByRole("button", { name, exact: true })).toBeVisible();
  }
  await page.getByLabel("Position Z", { exact: true }).fill("-3");
  await page.getByLabel("Position Z", { exact: true }).press("Enter");
  await page.getByLabel("Message", { exact: true }).fill("Nice!");
  await page.getByLabel("Message", { exact: true }).press("Enter");
  const pickup = async () => (await read()).project.scenes[0].entities.find((item) => item.name === "Pickup");
  await expect.poll(async () => (await pickup()).components.trigger.message).toBe("Nice!");
  // The inspector refreshes shortly after the viewport, so allow it to catch up.
  await expect(async () => {
    await page.getByLabel("Message", { exact: true }).fill("");
    await page.getByLabel("Message", { exact: true }).press("Enter");
    await expect.poll(async () => (await pickup()).components.trigger.message, { timeout: 1000 }).toBeUndefined();
  }).toPass({ timeout: 6000 });

  // The viewport takes the keyboard when Play starts, so Space jumps instead of pressing Stop.
  await play.click();
  await expect.poll(async () => (await read()).state.play?.player?.grounded).toBe(true);
  await page.keyboard.down("Space");
  await expect.poll(async () => (await read()).state.play.player.position[1]).toBeGreaterThan(1.5);
  await page.keyboard.up("Space");
  await page.keyboard.down("w");
  await expect.poll(async () => (await read()).state.play.score).toBe(1);
  await page.keyboard.up("w");
  await page.keyboard.press("r");
  await expect.poll(async () => (await read()).state.play?.score).toBe(0);
  await page.keyboard.press("Escape");
  await expect(play).toBeVisible();
  expect((await read()).project.scenes[0].entities).toHaveLength(4);
});
