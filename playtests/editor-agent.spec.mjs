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
    // Objects can change while the game runs, but not which scene is open.
    expect((await mcp.use("update_objects", { updates: [{ id: byName.Arch, name: "Archway" }] })).updated[0].name).toBe("Archway");
    expect(await mcp.refused("manage_scene", { action: "add", name: "Later" })).toMatch(/Stop play/i);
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
  await expect.poll(async () => (await read()).project.scenes[0].environment?.ambient).toBeCloseTo(1.4);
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
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeEnabled({ timeout: 25000 });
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
    const outcome = await mcp.raw("playtest", { steps: [{ seconds: .5 }, forward(1.6)] });
    expect(outcome.isError).toBeFalsy();
    await writeFile(info.outputPath("start.jpg"), Buffer.from(outcome.content[0].data, "base64"));
    expect(JSON.parse(outcome.content[1].text)).toMatchObject({ finished: null, collectibles: 6, score: 1 });
    // Bots have to find the key, open the gate, and ride the ferry to the beacon.
    expect(await mcp.use("run_bots", { minutes: 60 })).toMatchObject({ has_goal: true, finished: true, collectibles: 6 });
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
  // The preset crate starts at height 4, and the editor's 3D spacing can
  // put it directly above the player's spawn. Keep that dynamic body in the
  // scene, but out of the deliberately straight jump/collect test route.
  const object = async (name) => (await read()).project.scenes[0].entities.find(item => item.name === name);
  await page.locator(".tree").getByRole("button", {name:"Crate",exact:true}).click();
  await expect(page.locator(".inspector .object-identity strong")).toHaveText("Crate");
  await page.getByLabel("Position X", {exact:true}).fill("4");
  await page.getByLabel("Position X", {exact:true}).press("Enter");
  await expect.poll(async () => (await object("Crate")).transform.position).toEqual([4,4,0]);
  // Put the pickup directly into the player's route; stay strict about its geometry.
  await page.locator(".tree").getByRole("button", {name:"Pickup",exact:true}).click();
  await expect(page.locator(".inspector .object-identity strong")).toHaveText("Pickup");
  await page.getByLabel("Position X", { exact: true }).fill("0");
  await page.getByLabel("Position X", { exact: true }).press("Enter");
  await page.getByLabel("Position Z", { exact: true }).fill("-3");
  await page.getByLabel("Position Z", { exact: true }).press("Enter");
  await expect.poll(async () => (await object("Pickup")).transform.position).toEqual([0,1,-3]);
  await expect.poll(async () => {const [x,,z] = (await object("Player")).transform.position; return [x,z];}).toEqual([0,0]);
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

test("an agent makes a landscape game with rules, sound and enemies, edits it live, and shares it as one page", async ({ page, context }, info) => {
  await page.goto("/");
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeEnabled({ timeout: 25000 });
  const mcp = agent();
  const wav = info.outputPath("beep.wav"), html = info.outputPath("game.html");
  const samples = Buffer.alloc(1600);
  for (let i = 0; i < 800; i++) samples.writeInt16LE(Math.round(Math.sin(i / 4) * 9000), i * 2);
  const header = Buffer.alloc(44);
  header.write("RIFF"); header.writeUInt32LE(36 + samples.length, 4); header.write("WAVEfmt ", 8); header.writeUInt32LE(16, 16);
  header.writeUInt16LE(1, 20); header.writeUInt16LE(1, 22); header.writeUInt32LE(8000, 24); header.writeUInt32LE(16000, 28);
  header.writeUInt16LE(2, 32); header.writeUInt16LE(16, 34); header.write("data", 36); header.writeUInt32LE(samples.length, 40);
  await writeFile(wav, Buffer.concat([header, samples]));
  try {
    await mcp.use("new_project", { name: "Tiny <quest>" });
    const { sounds } = await mcp.use("manage_sound", { action: "import", path: wav });
    expect(sounds).toEqual([{ id: expect.any(Number), name: "beep", encoded_bytes: expect.any(Number) }]);
    const { created: [land] } = await mcp.use("create_objects", { objects: [{ name: "Land", components: { terrain: { size: 40, resolution: 65 }, scatter: [{ plant: "grass" }] } }] });
    await mcp.use("sculpt_terrain", { id: land.id, strokes: [{ at: [0, 0], radius: 30, tool: "hills", amount: 4 }, { at: [0, 0], radius: 12, tool: "flatten", height: 1 }] });
    await mcp.use("add_character", { name: "Hero", position: [0, 1.92, 4], components: { player: {}, health: { max: 2 } } });
    const { created: [box, gate, beep] } = await mcp.use("create_objects", { objects: [
      { name: "Box", position: [3, 8, 0], components: { mesh: {} } },
      { name: "Gate", position: [0, 2.5, 0], scale: [3, 3, .4], components: { mesh: {}, rules: [{ when: { event: "use" }, once: true, do: [{ action: "set", variable: "open", value: 1 }, { action: "hide" }] }] } },
      { name: "Beep", components: { sound: { file: sounds[0].id } } },
    ] });
    expect(beep.name).toBe("Beep");
    const { objects: [rested] } = await mcp.use("drop_to_ground", { ids: [box.id] });
    expect(rested.position[1]).toBeCloseTo(1.5, 1);
    expect((await mcp.use("get_scene")).objects.find((item) => item.id === land.id).terrain?.heights).toBeUndefined();
    expect(await mcp.refused("update_objects", { updates: [{ id: gate.id, components: { rules: [{ when: { event: "sneeze" }, do: [] }] } }] })).toContain("sneeze");

    const opened = await mcp.use("playtest", { keep_playing: true, steps: [{ seconds: .9, forward: 1 }, { seconds: .3, interact: true }] });
    expect(opened.variables).toMatchObject({ open: 1 });
    // The running game takes the edit and keeps its progress.
    await mcp.use("create_objects", { objects: [{ name: "Finish", position: [0, 2, -4], scale: [3, 2, 2], components: { trigger: { action: "goal", message: "Home" } } }] });
    const done = await mcp.use("playtest", { steps: [{ seconds: 2, forward: 1 }] });
    expect(done).toMatchObject({ finished: "Home" });

    await mcp.use("export_project", { platform: "page", path: html });
  } finally { mcp.close(); }
  // The page has to work from disk, without a server.
  const game = await context.newPage();
  await game.goto(`file://${html}`);
  await expect(game).toHaveTitle("Tiny <quest>");
  await expect.poll(() => game.evaluate(() => JSON.parse(window.auroraState?.() || "null")?.objects), { timeout: 30000 }).toBe(6);
  await expect(game.locator("#status")).toBeHidden();
  await game.waitForTimeout(1500);
  await game.screenshot({ path: info.outputPath("page.png") });
});

test("landscape, brushes and bots from the panels", async ({ page }, info) => {
  await page.goto("/");
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeEnabled({ timeout: 25000 });
  const read = () => page.frameLocator("iframe").locator("canvas").evaluate(() => ({
    state: JSON.parse(window.auroraState()), project: JSON.parse(window.auroraDocument) }));
  await page.getByRole("button", { name: "Add object", exact: true }).click();
  await page.getByRole("button", { name: "Landscape", exact: true }).click();
  await expect(page.locator(".tree").getByRole("button", { name: "Landscape", exact: true })).toBeVisible();
  const heights = async () => (await read()).project.scenes[0].entities.find((item) => item.components.terrain).components.terrain.heights;
  const before = await heights();
  await page.getByRole("button", { name: "Raise", exact: true }).click();
  await expect(page.locator(".brush-bar")).toBeVisible();
  const box = await page.locator("iframe").boundingBox();
  await page.mouse.move(box.x + box.width * .3, box.y + box.height * .7);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * .4, box.y + box.height * .72, { steps: 8 });
  await page.mouse.up();
  await expect.poll(heights).not.toBe(before);
  await page.screenshot({ path: info.outputPath("brush.png") });
  await page.locator(".brush-bar button").click();
  await expect(page.locator(".brush-bar")).toBeHidden();
  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await expect.poll(heights).toBe(before);

  await page.getByRole("button", { name: "Playtest", exact: true }).click();
  await expect(page.locator(".library, main").first()).toContainText("Add a Player to the scene");
  await page.getByRole("button", { name: "Add object", exact: true }).click();
  await page.locator(".object-menu").getByRole("button", { name: "Player", exact: true }).click();
  await page.getByRole("button", { name: "Run bots" }).click();
  await expect(page.locator(".playtest-report")).toContainText("Places explored", { timeout: 60000 });
});

test("an agent authors camera cues and explicitly skips an intro before gameplay", async ({page}) => {
  await page.goto("/");
  await expect(page.getByRole("button",{name:"Play",exact:true})).toBeEnabled({timeout:25000});
  const mcp = agent();
  try {
    await mcp.use("new_project",{template:"playground"});
    const result = await mcp.use("create_objects",{objects:[{name:"Arrival camera",position:[4,2,8],components:{camera:{fov:50,shot:{at:0,blend:0}}}}]});
    expect(result.created).toHaveLength(1);
    expect((await mcp.use("set_intro",{seconds:12})).intro_seconds).toBe(12);
    await mcp.use("set_playing",{playing:true});
    const read = () => page.frameLocator("iframe").locator("canvas").evaluate(() => JSON.parse(window.auroraState()));
    await expect.poll(async()=>Boolean((await read()).play?.intro)).toBe(true);
    expect(await mcp.refused("playtest",{steps:[{seconds:1,forward:1}],keep_playing:true})).toMatch(/intro/i);
    const after = await mcp.raw("playtest",{steps:[{seconds:0.5}],keep_playing:true,skip_intro:true});
    expect(after.isError).toBeFalsy();
    expect((await read()).play?.intro).toBeNull();
    await mcp.use("set_playing",{playing:false});
    expect((await mcp.use("set_intro",{seconds:null})).intro_seconds).toBeNull();
  } finally {mcp.close();}
});
