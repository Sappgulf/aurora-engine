import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdir, mkdtemp, rm, symlink, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { AgentRelay } from "./agent.mjs";
import { applyComponents, color, lookRotation, nodeFromEntity, nodeSpec, subtree, transformOf } from "./agent-scene.mjs";

test("components merge over current values and defaults", () => {
  const start = applyComponents({}, { mesh: { shape: "torus", color: "#ff0080" } });
  assert.deepEqual(start.mesh.color, [1, 0, 128 / 255]);
  assert.equal(start.mesh.roughness, .62);
  const next = applyComponents(start, { mesh: { metallic: 1 }, spin: {} });
  assert.equal(next.mesh.shape, "torus");
  assert.equal(next.mesh.metallic, 1);
  assert.equal(next.spin.degrees_per_second, 32);
  assert.deepEqual(applyComponents(next, { mesh: null, spin: null }), {});
  assert.deepEqual(applyComponents({}, { trigger: { action: "goal" }, particles: { color: "#000000" } }).particles.color, [0, 0, 0]);
  assert.throws(() => applyComponents({}, { physics: {} }), /Unknown component/);
  assert.throws(() => color("red"), /#rrggbb/);
});

test("look_at aims -Z using the engine's XYZ Euler order", () => {
  for (const direction of [[1, -.4, .3], [-.2, .7, .9], [0, -1, 0], [0, 0, 1]]) {
    const [x, y, z] = lookRotation(direction).map((value) => value * Math.PI / 180);
    // Rx * Ry * Rz applied to (0, 0, -1); Rz leaves it unchanged.
    const forward = [-Math.sin(y), Math.sin(x) * Math.cos(y), -Math.cos(x) * Math.cos(y)];
    const length = Math.hypot(...direction);
    forward.forEach((value, i) => assert.ok(Math.abs(value - direction[i] / length) < 1e-6, `${direction}`));
    assert.ok(Number.isFinite(z));
  }
  assert.throws(() => transformOf({ position: [1, 1, 1], look_at: [1, 1, 1] }), /must differ/);
});

test("object trees validate nested fields and round-trip from a scene", () => {
  assert.throws(() => nodeSpec({ name: "A", children: [{ name: "B", colour: 1 }] }), /B: unknown field "colour"/);
  const transform = transformOf({});
  const scene = { entities: [
    { id: 1, name: "Root", parent: null, transform, components: {} },
    { id: 2, name: "Child", parent: 1, transform, components: { model: 9 } },
    { id: 3, name: "Other", parent: null, transform, components: {} }] };
  assert.deepEqual([...subtree(scene, 1)], [1, 2]);
  const node = nodeFromEntity(scene, scene.entities[0]);
  assert.equal(node.children[0].components.model, 9);
});

test("relay requires its token and reports a missing editor window", async () => {
  const relay = new AgentRelay();
  assert.equal(relay.authorized({ headers: {} }), false);
  assert.equal(relay.authorized({ headers: { authorization: "Bearer nope" } }), false);
  assert.equal(relay.authorized({ headers: { authorization: `Bearer ${relay.token}` } }), true);
  assert.match((await relay.call("snapshot")).error, /No editor window/);
});

test("MCP server speaks the protocol and explains a missing editor", async (t) => {
  const state = await mkdtemp(join(tmpdir(), "aurora-agent-"));
  const child = spawn(process.execPath, [fileURLToPath(new URL("./mcp.mjs", import.meta.url))], {
    env: { ...process.env, AURORA_EDITOR_STATE_DIR: state, AURORA_EDITOR_PORT: "" }, stdio: ["pipe", "pipe", "inherit"] });
  t.after(async () => { child.kill(); await rm(state, { recursive: true, force: true }); });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  async function ask(id, method, params) {
    child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
    const reply = JSON.parse((await lines.next()).value);
    assert.equal(reply.id, id);
    return reply;
  }
  const hello = await ask(1, "initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "test", version: "1" } });
  assert.equal(hello.result.protocolVersion, "2025-06-18");
  assert.match(hello.result.instructions, /\+Y is up/);
  const { tools } = (await ask(2, "tools/list")).result;
  assert.ok(tools.length >= 20);
  const intro = tools.find(tool => tool.name === "set_intro");
  const skip = tools.find(tool => tool.name === "skip_intro");
  assert.ok(intro && skip, "agent API exposes explicit authoring and skip commands");
  assert.deepEqual(intro.inputSchema.required,["seconds"]);
  assert.deepEqual(skip.inputSchema.properties,{});
  assert.equal(tools.find(tool=>tool.name==="playtest").inputSchema.properties.skip_intro.type,"boolean");
  const camera = tools.find(tool=>tool.name==="update_objects").inputSchema.properties.updates.items.properties.components.properties.camera.anyOf[0];
  assert.ok(camera.properties.shot,"agents need to author or remove a camera cue");

  for (const tool of tools) {
    assert.equal(tool.inputSchema.type, "object");
    assert.ok(tool.description.length > 20);
    // Clients may run read-only tools without asking, so none may write files.
    if (tool.annotations.readOnlyHint) assert.equal(tool.inputSchema.properties.path, undefined, tool.name);
  }
  for (const seed of [0, 1.5, 65536]) {
    const result = (await ask(100 + Math.floor(seed), "tools/call", { name: "run_bots", arguments: { seed } })).result;
    assert.equal(result.isError, true);
    assert.match(result.content[0].text, /seed/);
  }
  const missing = (await ask(3, "tools/call", { name: "get_project", arguments: {} })).result;
  assert.equal(missing.isError, true);
  assert.match(missing.content[0].text, /open_editor/);
  assert.match((await ask(4, "tools/call", { name: "get_scene", arguments: { scen: 1 } })).result.content[0].text, /Unknown argument "scen"/);
  assert.equal((await ask(5, "nope")).error.code, -32601);

  // A record left by a stopped editor must not hand its token to whoever has the port now.
  let contacted = 0;
  const stranger = createServer((_, response) => { contacted++; response.end(JSON.stringify({ connected: true, url: "file:///elsewhere" })); });
  await new Promise((ready) => stranger.listen(0, "127.0.0.1", ready));
  t.after(() => stranger.close());
  const { port } = stranger.address();
  const gone = spawn(process.execPath, ["-e", ""]);
  await new Promise((exited) => gone.on("exit", exited));
  await writeFile(join(state, `${port}.json`), JSON.stringify({ port, pid: gone.pid, token: "secret" }));
  assert.match((await ask(6, "tools/call", { name: "get_project", arguments: {} })).result.content[0].text, /open_editor/);
  assert.equal(contacted, 0);

  // Links inside a model's folder may not lead out of it.
  const folder = join(state, "model");
  await mkdir(folder);
  await writeFile(join(state, "private.bin"), "private");
  await symlink(join(state, "private.bin"), join(folder, "mesh.bin"));
  await writeFile(join(folder, "model.gltf"), JSON.stringify({ buffers: [{ uri: "mesh.bin" }] }));
  const escaped = (await ask(7, "tools/call", { name: "manage_model", arguments: { action: "import", path: join(folder, "model.gltf") } })).result;
  assert.match(escaped.content[0].text, /outside the model's folder/);
});
