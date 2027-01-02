#!/usr/bin/env node
// Aurora Editor MCP server (stdio). Connects agents to the running editor so
// they can build, inspect, capture, and export the project a person has open.
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { readFile, readdir, realpath, stat, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { basename, dirname, extname, isAbsolute, join, relative, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { stateDirectory } from "./agent.mjs";
import { applyComponents, color, describeScene, nodeFromEntity, nodeSpec, subtree, transformOf } from "./agent-scene.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const PROTOCOLS = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

// ---------------------------------------------------------------- connection

async function request(editor, path, body) {
  const response = await fetch(`http://127.0.0.1:${editor.port}${path}`, {
    method: body === undefined ? "GET" : "POST",
    headers: { Authorization: `Bearer ${editor.token}`, ...(body !== undefined && { "Content-Type": "application/json" }) },
    body,
  });
  if (!response.ok) throw new Error(await response.text());
  return response;
}

async function findEditor() {
  const directory = stateDirectory();
  const wanted = process.env.AURORA_EDITOR_PORT;
  let best = null;
  for (const file of await readdir(directory).catch(() => [])) {
    if (!/^\d+\.json$/.test(file) || (wanted && file !== `${wanted}.json`)) continue;
    try {
      const { port, pid, token } = JSON.parse(await readFile(join(directory, file), "utf8"));
      if (`${port}.json` !== file || !Number.isInteger(pid)) continue;
      process.kill(pid, 0); // Throws when that editor is gone and its port may be someone else's.
      const { connected } = await (await request({ port, token }, "/api/agent/status")).json();
      const modified = (await stat(join(directory, file))).mtimeMs;
      const found = { port, token, connected: connected === true, url: `http://127.0.0.1:${port}/`, modified };
      if (!best || found.connected > best.connected || (found.connected === best.connected && modified > best.modified)) best = found;
    } catch { /* stale record from a stopped editor */ }
  }
  return best;
}

async function call(method, params = {}) {
  const editor = await findEditor();
  if (!editor) throw new Error("Aurora Editor is not running. Call open_editor first.");
  const answer = await (await request(editor, "/api/agent/call", JSON.stringify({ method, params }))).json();
  if (answer.error) throw new Error(answer.error);
  return answer.result;
}

const command = (action, args = null) => call("command", { action, args });
const snapshot = () => call("snapshot");

function launch(program, args, options = {}) {
  return new Promise((done, reject) => {
    const child = spawn(program, args, { detached: true, stdio: "ignore", ...options });
    child.on("error", reject);
    child.on("spawn", () => { child.unref(); done(); });
  });
}

async function openEditor() {
  let editor = await findEditor();
  // A window that is just loading connects shortly; opening another would compete with it.
  for (let i = 0; i < 10 && editor && !editor.connected; i++) {
    await new Promise((next) => setTimeout(next, 200));
    editor = await findEditor();
  }
  if (!editor?.connected) {
    const bundled = here.match(/^(.*?\.app)\/Contents\//)?.[1];
    const app = [bundled, "/Applications/Aurora Editor.app", join(homedir(), "Applications/Aurora Editor.app")]
      .find((path) => path && existsSync(path));
    if (process.platform === "darwin" && app && !editor) await launch("/usr/bin/open", [app]);
    else {
      if (!editor) await launch(process.execPath, [join(here, "server.mjs")]);
      for (let i = 0; i < 40 && !(editor = await findEditor()); i++) await new Promise((next) => setTimeout(next, 250));
      if (!editor) throw new Error("The editor server did not start. Run `npm run editor:build` once, then try again.");
      const opener = { darwin: ["/usr/bin/open"], win32: ["explorer.exe"] }[process.platform] ?? ["xdg-open"];
      await launch(opener[0], [editor.url]);
    }
  }
  for (let i = 0; i < 80; i++) {
    editor = await findEditor();
    if (editor?.connected) {
      // The page connects before its viewport has finished loading.
      const ready = await call("snapshot").catch(() => null);
      if (ready) return overview(ready, editor);
    }
    await new Promise((next) => setTimeout(next, 250));
  }
  throw new Error(`The editor did not finish opening.${editor ? ` Open ${editor.url} in a WebGPU browser.` : ""}`);
}

// ------------------------------------------------------------------- helpers

const containers = (project) => [...project.scenes, ...project.prefabs];

function findObject(project, id) {
  for (const scene of containers(project)) {
    const entity = scene.entities.find((item) => item.id === id);
    if (entity) return { scene, entity };
  }
  throw new Error(`Object ${id} does not exist. Call get_scene for current IDs.`);
}

/** Edits apply to the open scene, so open the one that owns these objects. */
async function openOwner(live, ids) {
  const owners = new Set(ids.map((id) => findObject(live.project, id).scene.id));
  if (owners.size > 1) throw new Error("These objects are in different scenes. Edit one scene at a time.");
  const [owner] = owners;
  return owner === undefined ? live : openContainer(live, owner);
}

async function openContainer(live, id) {
  if (live.state.scene === id) return live;
  if (live.project.scenes.some((scene) => scene.id === id)) return command("scene", id);
  if (live.project.prefabs.some((prefab) => prefab.id === id)) return command("prefab", id);
  throw new Error(`Scene or prefab ${id} does not exist.`);
}

function overview({ state, project }, editor) {
  const list = (items) => items.map((item) => ({ id: item.id, name: item.name, objects: item.entities.length }));
  return {
    project: project.name, open_scene: state.scene, startup_scene: project.startup, selected_object: state.selection,
    playing: state.playing, can_undo: state.can_undo, can_redo: state.can_redo,
    scenes: list(project.scenes), prefabs: list(project.prefabs),
    models: project.assets.map(({ id, name, encoded_bytes }) => ({ id, name, encoded_bytes })), sounds: project.sounds ?? [],
    render: { ray_shadows: project.ray_traced_shadows, antialiasing: project.spatial_antialiasing, scale: project.render_scale },
    view: { target: state.view_target, yaw: degrees(state.view_angles[0]), pitch: degrees(state.view_angles[1]), distance: state.view_distance },
    ...(editor && { url: editor.url }),
  };
}

const degrees = (radians) => Number((radians * 180 / Math.PI).toFixed(2));

function createdObjects(result) {
  const created = new Set(result.created);
  const objects = containers(result.project).flatMap((scene) => scene.entities).filter((item) => created.has(item.id));
  return objects.map(({ id, name, parent }) => ({ id, name, parent }));
}

async function writeOutput(path, data, overwrite) {
  if (!isAbsolute(path)) throw new Error("Provide an absolute path.");
  try { await writeFile(path, data, { flag: overwrite ? "w" : "wx" }); }
  catch (error) {
    if (error.code === "EEXIST") throw new Error(`${path} already exists. Pass overwrite: true to replace it.`);
    throw error;
  }
  return { path, bytes: data.length };
}

/** Collects a model and the local files it references, never leaving its folder. */
async function modelFiles(path) {
  if (!isAbsolute(path) || ![".glb", ".gltf"].includes(extname(path).toLowerCase())) {
    throw new Error("Provide an absolute path to a .glb or .gltf file.");
  }
  const load = async (file, name = basename(file)) => ({ name, data: (await readFile(file)).toString("base64") });
  const files = [await load(path)];
  if (extname(path).toLowerCase() === ".gltf") {
    const source = JSON.parse(await readFile(path, "utf8"));
    const root = await realpath(dirname(path));
    const seen = new Set();
    for (const { uri } of [...(source.buffers ?? []), ...(source.images ?? [])]) {
      if (!uri || uri.startsWith("data:")) continue;
      // Follow links first, so one cannot lead out of the folder.
      const file = await realpath(resolve(root, decodeURIComponent(uri)));
      const inside = relative(root, file);
      if (inside.startsWith("..") || isAbsolute(inside)) throw new Error(`Dependency ${uri} is outside the model's folder.`);
      if (!seen.has(file)) { seen.add(file); files.push(await load(file, basename(decodeURIComponent(uri)))); }
    }
  }
  return files;
}

// --------------------------------------------------------------------- tools

const id = (description) => ({ type: "integer", description });
const text = (description, extra) => ({ type: "string", description, ...extra });
const flag = (description) => ({ type: "boolean", description });
const number = (description, minimum, maximum) => ({ type: "number", description, minimum, maximum });
const vector = (description) => ({ type: "array", items: { type: "number" }, minItems: 3, maxItems: 3, description });
const tint = (description) => ({ description: `${description} "#rrggbb" or [r,g,b] with sRGB channels 0–1.`, anyOf: [{ type: "string" }, vector("Channels")] });
const object = (properties, required = []) => ({ type: "object", properties, required, additionalProperties: false });
const optional = (schema) => ({ anyOf: [schema, { type: "null" }] });

const sounds = ["coin", "jump", "launch", "hurt", "hit", "door", "click", "win", "lose", "fire", "wind", "water", "hum", "calm_music", "adventure_music"];
const grounds = ["natural", "grass", "dirt", "rock", "sand", "snow", "gravel", "clay", "moss", "ice", "silt", "basalt"];
const rule = object({
  when: { type: "object", required: ["event"], properties: {
    event: text("enter/exit: the player touches or leaves this object. use: the player presses F near it. defeated: this enemy or the player loses all health.", { enum: ["start", "enter", "exit", "use", "timer", "signal", "defeated"] }),
    seconds: number("Interval, for timer", .1, 3600), name: text("Signal name, for signal") } },
  if: { type: "array", maxItems: 16, description: "All must hold", items: object({
    variable: text("Any name (0 until set), or score, health, collected"), is: text("Comparison", { enum: ["equal", "not_equal", "at_least", "at_most"] }), value: { type: "number" },
  }, ["variable", "is", "value"]) },
  do: { type: "array", minItems: 1, maxItems: 16, items: { type: "object", required: ["action"], description: "Fields by action: set/add {variable, value}; message {text}; signal {name}; show/hide {target?}; move {target?, offset:[x,y,z], seconds}; teleport {target}; damage {amount, negative heals}; checkpoint {}; play_sound {sound}; win {text?, scene?}; lose {text?}. target is an object name; without it the action affects this object.", properties: {
    action: text("What happens", { enum: ["set", "add", "message", "signal", "show", "hide", "move", "teleport", "damage", "checkpoint", "play_sound", "win", "lose"] }),
    variable: text("Variable name"), value: { type: "number" }, text: text("Up to 80 characters"), name: text("Signal name"), target: text("Object name"),
    offset: vector("From the authored place"), seconds: number("Duration", 0, 600), amount: { type: "number" }, sound: text("Sound", { enum: sounds }), scene: id("Scene to continue in"),
  } } },
  once: flag("Run at most once per play"),
}, ["when", "do"]);

const components = {
  type: "object", additionalProperties: false,
  description: "Omitted fields keep their current value, or a default for a new component. Set a component to null to remove it.",
  properties: {
    mesh: optional(object({
      shape: text("Each shape fits a 1-unit box centred on the origin. A ramp rises toward -Z.", { enum: ["cube", "sphere", "plane", "cylinder", "pylon", "cone", "torus", "capsule", "ramp"] }),
      surface: text("Built-in detail on top of the color", { enum: ["plain", "bricks", "planks", "tiles", "stone", "metal", "grass", "checker", "water", "river", "waterfall"] }),
      color: tint("Base color."), roughness: number("Roughness", .04, 1), metallic: number("Metallic", 0, 1),
      emission: number("Glow. 2–5 blooms strongly.", 0, 8),
    })),
    model: optional(id("Imported model ID")),
    light: optional(object({ color: tint("Light color."), intensity: number("Sun strength; 3 is typical", 0, 12) })),
    point_light: optional(object({ color: tint("Light color."), intensity: number("5–40 suits a room-sized range", 0, 500), range: number("Reach in units", .1, 200), shadows: flag("Cast shadows. Up to 4 nearby lights do.") })),
    camera: optional(object({ fov: number("Vertical field of view in degrees", 15, 100), shot: optional(object({at:number("Cue time in seconds",0,3600),blend:number("Incoming blend duration in seconds",0,3600)}, ["at","blend"])) })),
    spin: optional(object({ degrees_per_second: number("Turn rate about local Y", -720, 720) })),
    motion: optional(object({ offset: vector("Furthest travel each way from the authored position"), period: number("Seconds per cycle", .1, 600), phase: number("Start point in the cycle", 0, 1) })),
    body: optional(object({
      kind: text("dynamic: falls and gets pushed, with its children. solid: never pushed; also the default for any mesh without a body. none: everything passes through it.", { enum: ["dynamic", "solid", "none"] }),
      mass: number("Kilograms", .01, 10000), friction: number("0 is ice, 1 is rubber", 0, 2), bounce: number("1 keeps all its speed", 0, 1),
    })),
    player: optional(object({
      view: text("Camera", { enum: ["third", "first"] }), speed: number("Units per second", .1, 50), jump: number("Jump height in units", 0, 50),
      height: number("Capsule height. The object's position is its middle, so use y = height / 2 above the floor.", .4, 20),
    })),
    trigger: optional(object({
      action: text("What happens on entry. collect: the player takes the object for points. launch: throws upward. respawn: back to the start. goal: finishes, or continues in `scene`.", { enum: ["collect", "launch", "respawn", "goal"] }),
      points: { type: "integer", minimum: 0, maximum: 1000000 }, height: number("Launch height in units", .1, 100),
      scene: optional(id("Scene a goal continues in")), message: text("Shown on screen, up to 80 characters", { maxLength: 80 }),
    })),
    health: optional(object({ max: number("Player's health. Enemies and damage lower it; at zero the player dies and respawns.", .1, 10000) })),
    enemy: optional(object({
      speed: number("Chasing speed", 0, 50), sight: number("Distance at which it notices the player", 0, 500), damage: number("Health lost per hit", 0, 10000),
      height: number("Body height; the position is its middle. Jumping on it defeats it.", .4, 20),
    })),
    sound: optional(object({
      kind: text("Looping sounds during Play", { enum: sounds }), file: id("Imported sound ID, instead of kind"),
      volume: number("Loudness", 0, 1), range: number("Distance at which it fades out; 0 plays everywhere, for music", 0, 1000),
    })),
    animator: optional(object({
      idle: text("Clip name; empty matches by name"), walk: text("Clip name"), run: text("Run clip above the speed threshold"),
      run_threshold: number("Run above this speed in m/s", 0, 100), fade: number("Transition duration in seconds", 0, 2),
      jump: text("Clip name"), speed: number("Playback speed", 0, 10),
    })),
    rules: optional({ type: "array", maxItems: 32, description: "Game logic. Replaces the object's whole list.", items: rule }),
    terrain: optional(object({
      size: number("Units along each side", 4, 1000), resolution: { type: "integer", minimum: 9, maximum: 257, description: "Grid points per side; default 129" },
    })),
    scatter: optional({ type: "array", maxItems: 8, description: "Plants and rocks grown over this object's terrain or top. Replaces the whole list.", items: object({
      plant: text("What grows", { enum: ["grass", "flowers", "bush", "tree", "pine", "rock"] }),
      density: number("Per 100 square units. Grass 45, flowers 5, trees 0.5–2. At most 6000 of each are placed.", 0, 1000),
      scale: number("Size", .05, 20), seed: { type: "integer", minimum: 0 }, ground: text("Only on this ground", { enum: grounds }),
    }, ["plant"]) }),
    particles: optional(object({
      look: text("Appearance", { enum: ["glow", "fire", "smoke"] }),
      color: tint("Particle color."), glow: number("Brightness", 0, 8), rate: number("Per second. rate × lifetime may not exceed 500", .1, 400), lifetime: number("Seconds", .1, 20),
      speed: number("Units per second along local +Y", 0, 50), spread: number("Cone half-angle in degrees", 0, 180), size: number("Diameter", .01, 10), gravity: number("Downward pull; negative rises", -50, 50),
    })),
  },
};
const placement = {
  position: vector("Position relative to the parent. +Y is up."),
  rotation: vector("XYZ Euler degrees"),
  scale: vector("Scale per axis, 0.01–1000"),
  look_at: vector("Aim the object's -Z axis at this point in the parent's space. Use for cameras and directional lights. Replaces rotation."),
};
const newObject = {
  type: "object", required: ["name"], additionalProperties: false,
  properties: { name: text("1–80 characters"), ...placement, components, prefab: id("Link to this prefab"), children: { type: "array", items: { type: "object" }, description: "Nested objects with these same fields" } },
};

const maxWidth = { type: "integer", minimum: 160, maximum: 3840, description: "Default 1280" };

const tools = {
  open_editor: {
    description: "Start Aurora Editor if needed and wait until it is ready. Returns the project overview.",
    input: object({}), run: () => openEditor(),
  },
  get_project: {
    description: "Overview of the open project: scenes, prefabs, models, selection, render settings, and view.",
    readOnly: true, input: object({}), run: async () => overview(await snapshot(), await findEditor()),
  },
  get_scene: {
    description: "List every object in a scene or prefab with its transform and components.",
    readOnly: true, input: object({ scene: id("Scene or prefab ID. Defaults to the open one.") }),
    run: async ({ scene }) => {
      const { state, project } = await snapshot();
      const found = containers(project).find((item) => item.id === (scene ?? state.scene));
      if (!found) throw new Error(`Scene or prefab ${scene} does not exist.`);
      return describeScene(found);
    },
  },
  create_objects: {
    description: "Create one or more objects, with nested children, in the open scene as a single undo step. Build whole structures in one call.",
    input: object({ objects: { type: "array", minItems: 1, items: newObject }, parent: id("Parent object ID. Defaults to the scene root.") }, ["objects"]),
    run: async ({ objects, parent = null }) => {
      let live = await snapshot();
      if (parent !== null) live = await openOwner(live, [parent]);
      const prefab = live.project.prefabs.find((item) => item.id === live.state.scene);
      const target = parent ?? prefab?.entities.find((item) => item.parent === null)?.id ?? null;
      const result = await command("edit", { op: "add_tree", parent: target, nodes: objects.map(nodeSpec) });
      return { created: createdObjects(result) };
    },
  },
  update_objects: {
    description: "Change names, parents, transforms, or components of existing objects as a single undo step. Only the fields you pass change.",
    input: object({ updates: { type: "array", minItems: 1, items: object({ id: id("Object ID"), name: text("New name"), parent: optional(id("New parent, or null for the scene root")), ...placement, components }, ["id"]) } }, ["updates"]),
    run: async ({ updates }) => {
      const live = await openOwner(await snapshot(), updates.map((item) => item.id));
      const commands = updates.flatMap((update) => {
        const { entity } = findObject(live.project, update.id);
        const edits = [];
        if (update.name !== undefined) edits.push({ op: "rename", id: entity.id, name: update.name });
        if (update.parent !== undefined) edits.push({ op: "reparent", id: entity.id, parent: update.parent });
        if (Object.keys(placement).some((key) => update[key] !== undefined)) edits.push({ op: "set_transform", id: entity.id, transform: transformOf(update, entity.transform) });
        if (update.components) edits.push({ op: "set_components", id: entity.id, components: applyComponents(entity.components, update.components) });
        return edits;
      });
      if (!commands.length) throw new Error("No changes were provided.");
      const result = await command("batch", commands);
      const changed = new Set(updates.map((item) => item.id));
      const scene = containers(result.project).find((item) => item.id === result.state.scene);
      return { updated: describeScene(scene).objects.filter((item) => changed.has(item.id)) };
    },
  },
  delete_objects: {
    description: "Delete objects and all their children as a single undo step.",
    destructive: true, input: object({ ids: { type: "array", minItems: 1, items: { type: "integer" } } }, ["ids"]),
    run: async ({ ids }) => {
      const live = await openOwner(await snapshot(), ids);
      const { scene } = findObject(live.project, ids[0]);
      const wanted = new Set(ids);
      // Deleting a parent already removes its children.
      const roots = [...wanted].filter((item) => ![...wanted].some((other) => other !== item && subtree(scene, other).has(item)));
      await command("batch", roots.map((item) => ({ op: "remove", id: item })));
      return { deleted: roots.reduce((total, item) => total + subtree(scene, item).size, 0) };
    },
  },
  duplicate_object: {
    description: "Copy an object and its children one or more times, offsetting each copy from the last. Useful for rows, fences, and columns.",
    input: object({ id: id("Object to copy"), count: { type: "integer", minimum: 1, maximum: 100 }, offset: vector("Position step between copies"), rotation_step: vector("Rotation step in degrees between copies") }, ["id"]),
    run: async ({ id: source, count = 1, offset = [0, 0, 0], rotation_step: turn = [0, 0, 0] }) => {
      const live = await openOwner(await snapshot(), [source]);
      const { scene, entity } = findObject(live.project, source);
      const nodes = Array.from({ length: count }, (_, index) => {
        const node = nodeFromEntity(scene, entity);
        const step = (values, by) => values.map((value, axis) => value + by[axis] * (index + 1));
        const suffix = ` ${index + 2}`;
        return { ...node, name: entity.name.slice(0, 80 - suffix.length) + suffix,
          transform: { ...node.transform, position: step(node.transform.position, offset), rotation: step(node.transform.rotation, turn) } };
      });
      const result = await command("edit", { op: "add_tree", parent: entity.parent, nodes });
      return { created: createdObjects(result) };
    },
  },
  manage_scene: {
    description: "Add, open, rename, delete, or set the startup scene. Exports begin in the startup scene.",
    input: object({ action: text("What to do", { enum: ["add", "open", "rename", "delete", "set_startup"] }), scene: id("Scene ID. Defaults to the open scene."), name: text("Name for add or rename") }, ["action"]),
    run: async ({ action, scene, name }) => {
      if (["add", "rename"].includes(action) && !name) throw new Error("Provide a name.");
      if (action === "add") return overview(await command("edit", { op: "add_scene", name }));
      let live = await snapshot();
      if (action === "open" && scene === undefined) throw new Error("Provide the scene to open.");
      if (scene !== undefined) live = await openContainer(live, scene);
      if (action !== "open") live = await command("edit", { rename: { op: "rename_scene", name }, delete: { op: "remove_scene" }, set_startup: { op: "set_startup" } }[action]);
      return overview(live);
    },
  },
  set_environment: {
    description: "Set the open scene's sky, clouds, ambient light, exposure, bloom, fog, and screen effects. With sky on, the sky and sun light the whole scene. Only the fields you pass change.",
    input: object({
      reset: flag("Return to the neutral studio look"), sky: flag("Draw a sky with sun, clouds, and stars when it is dark"),
      background: tint("Background, or the top of the sky."), horizon: tint("Sky colour at the horizon."),
      ambient: number("Ambient light; 0.2 is night, 2 is bright studio", 0, 8), exposure: number("Exposure", .1, 8),
      bloom: number("Glow around bright areas", 0, 3), fog: number("Fog density; 0.003–0.02 is typical outdoors", 0, .5),
      clouds: number("Cloud cover", 0, 1), occlusion: number("Darkening where surfaces meet; 0.7 is typical", 0, 2), reflections: flag("Mirror nearby objects in smooth surfaces"),
    }),
    run: async ({ reset, ...fields }) => {
      const { state, project } = await snapshot();
      const current = project.scenes.find((scene) => scene.id === state.scene)?.environment ?? {};
      for (const key of ["background", "horizon"]) if (fields[key] !== undefined) fields[key] = color(fields[key]);
      const next = reset ? (Object.keys(fields).length ? fields : null) : { ...current, ...fields };
      const result = await command("edit", { op: "set_environment", environment: next });
      return { environment: result.project.scenes.find((scene) => scene.id === state.scene).environment ?? "neutral studio" };
    },
  },
  set_intro: {
    description: "Configure the open playable scene's timed camera introduction. Requires a player and at least one camera cue; all cues must fit within the duration. Stop Play before editing. Pass null to remove the introduction.",
    input: object({seconds: optional(number("Intro duration (seconds)", .1, 60))}, ["seconds"]),
    run: async ({seconds}) => {
      const result = await command("edit", {op:"set_intro",seconds});
      return {intro_seconds: result.project.scenes.find(scene => scene.id === result.state.scene)?.intro_seconds ?? null};
    },
  },
  skip_intro: {
    description: "Skip the currently running camera introduction and hand control to gameplay without firing jump or use. Does not affect the authored project.",
    input: object({}),
    run: async () => ({intro: (await command("skip_intro", null)).state.play?.intro ?? null}),
  },
  set_render_settings: {
    description: "Change project-wide render quality. These settings are saved in exports.",
    input: object({ ray_shadows: flag("Trace sun shadows against triangles"), antialiasing: flag("Smooth geometric edges"), render_scale: { type: "number", enum: [.5, .75, 1] } }),
    run: async ({ ray_shadows: rays, antialiasing, render_scale: scale }) => {
      const commands = [];
      if (rays !== undefined) commands.push({ op: "set_ray_traced_shadows", enabled: rays });
      if (antialiasing !== undefined) commands.push({ op: "set_spatial_antialiasing", enabled: antialiasing });
      if (scale !== undefined) commands.push({ op: "set_render_scale", scale });
      if (!commands.length) throw new Error("No changes were provided.");
      return overview(await command("batch", commands)).render;
    },
  },
  manage_prefab: {
    description: "save: make a reusable prefab from an object. place: add a linked instance to the open scene. edit: open the source; changes reach every instance. detach: turn an instance into ordinary objects. delete: remove an unused prefab.",
    input: object({ action: text("What to do", { enum: ["save", "place", "edit", "detach", "delete"] }), object: id("Object ID for save or detach"), prefab: id("Prefab ID for place, edit, or delete"), name: text("Prefab name for save"), position: placement.position, rotation: placement.rotation, scale: placement.scale }, ["action"]),
    run: async ({ action, object: target, prefab, name, ...pose }) => {
      const live = await snapshot();
      const source = live.project.prefabs.find((item) => item.id === prefab);
      if (["save", "detach"].includes(action)) {
        if (target === undefined) throw new Error("Provide the object ID.");
        await openOwner(live, [target]);
        const { entity } = findObject(live.project, target);
        if (action === "detach") return { created: createdObjects(await command("edit", { op: "detach_prefab", id: target })) };
        const result = await command("edit", { op: "save_prefab", id: target, name: name ?? entity.name });
        return { prefab: result.project.prefabs.at(-1).id, name: result.project.prefabs.at(-1).name };
      }
      if (!source) throw new Error("Provide an existing prefab ID.");
      if (action === "edit") return overview(await command("prefab", prefab));
      if (action === "delete") return overview(await command("edit", { op: "remove_prefab", prefab }));
      return { created: createdObjects(await command("edit", { op: "add_tree", parent: null, nodes: [nodeSpec({ name: name ?? source.name, prefab, ...pose })] })) };
    },
  },
  manage_model: {
    description: "import: bring in a local .glb or .gltf file and place it. replace: update an imported model everywhere it is used. delete: remove an unused model. To place a model again, use create_objects with components.model.",
    input: object({ action: text("What to do", { enum: ["import", "replace", "delete"] }), path: text("Absolute path for import or replace"), model: id("Model ID for replace or delete") }, ["action"]),
    run: async ({ action, path, model }) => {
      if (action !== "import" && model === undefined) throw new Error("Provide the model ID.");
      if (action === "delete") return overview(await command("edit", { op: "remove_model", asset: model }));
      if (!path) throw new Error("Provide the model's path.");
      const result = await call("import_model", { files: await modelFiles(path), ...(action === "replace" && { asset: model }) });
      return { models: overview(result).models, created: createdObjects(result) };
    },
  },
  sculpt_terrain: {
    description: "Shape or paint an object's terrain as one undo step. Coordinates are x, z in the terrain's own space, with 0, 0 in the middle. Strokes run in order, for example hills over everything, then flatten where the player starts and where buildings stand, then paint a path.",
    input: object({ id: id("Object with a terrain component"), strokes: { type: "array", minItems: 1, maxItems: 512, items: object({
      at: { type: "array", items: { type: "number" }, minItems: 2, maxItems: 2, description: "Middle, as x, z" }, radius: number("Reach; effects fade toward the edge", .1, 1500),
      tool: text("Brush", { enum: ["raise", "smooth", "flatten", "hills", "paint"] }), amount: number("raise: height in the middle, negative digs. hills: greatest height.", -300, 300),
      height: number("flatten: target height", -300, 300), strength: number("smooth and flatten: 0–1, default 1", 0, 1), scale: number("hills: distance between them, default 25", 1, 1000),
      seed: { type: "integer", minimum: 0, description: "hills: variation" }, ground: text("paint: ground type. natural is grass that turns to rock on slopes.", { enum: grounds }),
    }, ["at", "radius", "tool"]) } }, ["id", "strokes"]),
    run: async ({ id: target, strokes }) => {
      await openOwner(await snapshot(), [target]);
      await command("edit", { op: "sculpt", id: target, strokes: strokes.map(({ at, radius, tool, amount, height, strength = 1, scale = 25, seed = 1, ground = "natural" }) => ({ at, radius, brush: {
        raise: { tool, amount: amount ?? 1 }, smooth: { tool, strength }, flatten: { tool, height: height ?? 0, strength },
        hills: { tool, amount: amount ?? 5, scale, seed }, paint: { tool, ground },
      }[tool] })) });
      return { sculpted: target, strokes: strokes.length };
    },
  },
  add_character: {
    description: "Add the built-in animated explorer, a ready-made robot that idles, walks, and jumps. Give it a player component to control it, or an enemy component to have it chase the player.",
    input: object({ name: text("1–80 characters"), position: vector("Its middle; 0.92 above the floor"), components }, ["name"]),
    run: async ({ name, position = [0, .92, 0], components: parts = { player: {} } }) => {
      const result = await command("add_character", { name, position, components: applyComponents({}, parts) });
      return { created: createdObjects(result) };
    },
  },
  drop_to_ground: {
    description: "Rest objects on whatever is below them: terrain, floors, or other objects.",
    input: object({ ids: { type: "array", minItems: 1, items: { type: "integer" } } }, ["ids"]),
    run: async ({ ids }) => {
      await openOwner(await snapshot(), ids);
      let result;
      for (const target of ids) { await command("select", target); result = await command("drop"); }
      return { objects: ids.map((target) => { const { entity } = findObject(result.project, target); return { id: target, position: entity.transform.position }; }) };
    },
  },
  manage_sound: {
    description: "import: bring in a local .wav, .mp3, .ogg, or .flac file up to 8 MiB; use it through components.sound.file. delete: remove an unused sound.",
    input: object({ action: text("What to do", { enum: ["import", "delete"] }), path: text("Absolute path for import"), sound: id("Sound ID for delete") }, ["action"]),
    run: async ({ action, path, sound }) => {
      if (action === "delete") {
        if (sound === undefined) throw new Error("Provide the sound ID.");
        return { sounds: overview(await command("edit", { op: "remove_sound", sound })).sounds };
      }
      if (!path || !isAbsolute(path) || ![".wav", ".mp3", ".ogg", ".flac"].includes(extname(path).toLowerCase())) {
        throw new Error("Provide an absolute path to a .wav, .mp3, .ogg, or .flac file.");
      }
      if ((await stat(path)).size > 8 * 1024 * 1024) throw new Error("The sound exceeds 8 MiB.");
      return { sounds: overview(await call("import_sound", { name: basename(path), data: (await readFile(path)).toString("base64") })).sounds };
    },
  },
  select_object: {
    description: "Select an object for the person using the editor, opening its scene if needed, and frame it in the view.",
    input: object({ id: optional(id("Object ID, or null to clear the selection")) }, ["id"]),
    run: async ({ id: target }) => {
      if (target === null) return { selected: (await command("select", null)).state.selection };
      const { scene } = findObject((await snapshot()).project, target);
      return { selected: (await command("reveal", [scene.id, target])).state.selection };
    },
  },
  set_view: {
    description: "Move the editor's view. This does not change scene cameras.",
    input: object({ preset: text("Standard direction", { enum: ["home", "front", "right", "top"] }), target: vector("World point to orbit"), yaw: number("Degrees around the target; 0 looks from +Z, 90 from +X"), pitch: number("Degrees above the horizon", -88, 88), distance: number("Units from the target", 1, 75), create_camera: flag("Also add a scene camera that matches the resulting view") }),
    run: async ({ preset, create_camera: createCamera, ...view }) => {
      let result = preset === "home" ? await command("reset_view") : null;
      const angles = { front: { yaw: 0, pitch: 0 }, right: { yaw: 90, pitch: 0 }, top: { yaw: 0, pitch: 88 } }[preset];
      if (angles || Object.keys(view).length) result = await command("view", { ...angles, ...view });
      result ??= await snapshot();
      const created = createCamera ? createdObjects(await command("camera_from_view")) : undefined;
      return { view: overview(result).view, ...(created && { created }) };
    },
  },
  screenshot: {
    description: "See the viewport. Use it to check your work. through_camera captures what a player sees from the scene's camera.",
    readOnly: true, input: object({ through_camera: flag("Capture the scene camera's view"), clean: flag("Hide the grid, gizmo, and markers"), max_width: maxWidth }),
    run: async (options) => {
      const image = await call("screenshot", options);
      return { image, summary: { width: image.width, height: image.height } };
    },
  },
  save_screenshot: {
    description: "Save a picture of the viewport to a JPEG file.",
    destructive: true, input: object({ path: text("Absolute path ending in .jpg"), overwrite: flag("Replace an existing file"), through_camera: flag("Capture the scene camera's view"), clean: flag("Hide the grid, gizmo, and markers"), max_width: maxWidth }, ["path"]),
    run: async ({ path, overwrite, ...options }) => {
      if (!/\.jpe?g$/i.test(path)) throw new Error("The path must end in .jpg.");
      const image = await call("screenshot", options);
      return { ...await writeOutput(path, Buffer.from(image.data, "base64"), overwrite), width: image.width, height: image.height };
    },
  },
  set_playing: {
    description: "Start or stop Play, which runs animation, physics, and gameplay. Objects can be edited while it runs, and the game continues with the change. To test a level yourself, use playtest.",
    input: object({ playing: flag("true to play, false to stop") }, ["playing"]),
    run: async ({ playing }) => ({ playing: (await command("play", playing)).state.playing }),
  },
  playtest: {
    description: "Play the game yourself: hold inputs for a while, then get the outcome (position, score, goal) and a picture. Starts Play if needed. Pass keep_playing to continue from here in the next call; otherwise Play stops and the level resets.",
    input: object({
      steps: {
        type: "array", minItems: 1, maxItems: 64, description: "Run in order, 30 seconds in total. At the default speed of 5, one second of forward is 5 units.",
        items: object({
          seconds: number("How long to hold this input", 0, 20), forward: number("1 forward, -1 back", -1, 1), right: number("1 right, -1 left", -1, 1),
          jump: flag("Jump as the step begins"), interact: flag("Press Use as the step begins, for switches and doors"), turn: number("Degrees to turn right over the step", -720, 720), look_up: number("Degrees to tilt up over the step", -180, 180),
        }, ["seconds"]),
      },
      restart: flag("Begin from the start even if already playing"), keep_playing: flag("Leave Play running afterwards"),
      skip_intro: flag("Explicitly skip an active authored cinematic before applying gameplay inputs"),
    }, ["steps"]),
    run: async ({ steps, restart = false, keep_playing: keep = false, skip_intro = false }) => {
      const { state: before } = await snapshot();
      if (!before.playing) await command("play", true);
      else if (restart) await command("restart");
      try {
        if ((await snapshot()).state.play?.intro) {
          if (!skip_intro) throw new Error("Intro running. Wait for gameplay or set skip_intro explicitly.");
          await command("skip_intro", null);
        }
        await command("drive", steps.map(({ seconds, forward = 0, right = 0, jump = false, interact = false, turn = 0, look_up: up = 0 }) => ({ walk: [right, forward], jump, interact, turn: [turn, up], seconds })));
        const path = [];
        const deadline = Date.now() + 90_000;
        let play;
        do {
          await new Promise((next) => setTimeout(next, 200));
          ({ play } = (await snapshot()).state);
          if (play?.player) path.push(play.player.position.map((value) => Number(value.toFixed(2))));
        } while ((!play || play.driving) && Date.now() < deadline);
        const image = await call("screenshot", { max_width: 960 });
        const { driving, dynamic_bodies: bodies, ...outcome } = play ?? {};
        const every = Math.ceil(path.length / 24);
        return { image, summary: { ...outcome, dynamic_bodies: bodies, ...(driving && { unfinished: true }), path: path.filter((_, index) => index % every === 0) } };
      } finally {
        if (!keep) await command("play", false);
      }
    },
  },
  run_bots: {
    description: "Have bots explore the open scene to find out whether it can be finished, what is never reached, and where players die. Far more thorough than playing it yourself. Leaves a heatmap in the editor, shown in the returned picture. Uses the scene as it is now, so run it again after changes.",
    input: object({
      minutes: number("Simulated minutes to play, default 10. Use 30 or more for long levels.", .5, 60),
      seed: { type: "integer", minimum: 1, maximum: 65535, description: "Initial random seed, default 1. Change it to try another route. Outcomes can vary even with the same seed." },
    }),
    run: async ({ minutes = 10, seed = 1 }) => {
      if (!Number.isInteger(seed) || seed < 1 || seed > 65535) throw new Error("Use a whole seed from 1 to 65535.");
      if (!Number.isFinite(minutes) || minutes < .5 || minutes > 60) throw new Error("Use 0.5 to 60 simulated minutes.");
      await command("bots", { minutes, seed });
      const deadline = Date.now() + 240_000;
      let report;
      do {
        await new Promise((next) => setTimeout(next, 500));
        report = (await snapshot()).state.bots;
        if (!report) throw new Error("The scene changed during the test, so it was stopped.");
      } while (report.running && Date.now() < deadline);
      return { image: await call("screenshot", { max_width: 960 }), summary: report };
    },
  },
  history: {
    description: "Undo or redo edits, including edits made by the person using the editor.",
    input: object({ action: text("Direction", { enum: ["undo", "redo"] }), steps: { type: "integer", minimum: 1, maximum: 80 } }, ["action"]),
    run: async ({ action, steps = 1 }) => {
      let { state } = await snapshot();
      let done = 0;
      while (done < steps && state[`can_${action}`]) { ({ state } = await command(action)); done++; }
      return { steps: done, can_undo: state.can_undo, can_redo: state.can_redo };
    },
  },
  new_project: {
    description: "Replace the open project with a blank one, the Signal Station sample, or a small playable adventure. This clears undo history, so save_project first if the current work matters.",
    destructive: true, input: object({ template: text("Starting point", { enum: ["blank", "sample", "playground"] }), name: text("Project name") }),
    run: async ({ template = "blank", name }) => {
      let result = await command(template);
      if (name) result = await command("edit", { op: "name_project", name });
      return overview(result);
    },
  },
  open_project: {
    description: "Replace the open project with a .aurora.json file. This clears undo history, so save_project first if the current work matters.",
    destructive: true, input: object({ path: text("Absolute path") }, ["path"]),
    run: async ({ path }) => {
      if (!isAbsolute(path)) throw new Error("Provide an absolute path.");
      return overview(await command("load", await readFile(path, "utf8")));
    },
  },
  save_project: {
    description: "Write the open project to a .aurora.json file.",
    destructive: true, input: object({ path: text("Absolute path ending in .aurora.json"), overwrite: flag("Replace an existing file") }, ["path"]),
    run: async ({ path, overwrite }) => {
      if (!path.endsWith(".aurora.json")) throw new Error("The path must end in .aurora.json.");
      return writeOutput(path, JSON.stringify((await call("snapshot", { full: true })).project), overwrite);
    },
  },
  export_project: {
    description: "Package the project. page: one .html file that plays anywhere, easiest to share. web: a zipped WebGPU site. native: a zipped app for this computer.",
    destructive: true, input: object({ platform: text("Target", { enum: ["page", "web", "native"] }), path: text("Absolute path ending in .html for page, otherwise .zip"), overwrite: flag("Replace an existing file") }, ["platform", "path"]),
    run: async ({ platform, path, overwrite }) => {
      const ending = platform === "page" ? ".html" : ".zip";
      if (!path.endsWith(ending)) throw new Error(`The path must end in ${ending}.`);
      const { project } = await call("snapshot", { full: true });
      const editor = await findEditor();
      const response = await request(editor, `/api/export/${platform}`, JSON.stringify(project));
      return writeOutput(path, Buffer.from(await response.arrayBuffer()), overwrite);
    },
  },
  get_diagnostics: {
    description: "Renderer timings and draw counts for the latest frame, plus any status message shown in the editor.",
    readOnly: true, input: object({}),
    run: async () => {
      const diagnostics = await call("diagnostics");
      const { state } = await snapshot();
      return { ...diagnostics, surface: state.surface, rendered: state.rendered, ray_shadows_active: state.ray_shadows_active, error: state.error };
    },
  },
};

const instructions = `Aurora Editor is a 3D scene editor. These tools act on the project that is open on the user's screen, so your edits appear live and share its undo history.

Workflow: open_editor, then get_project and get_scene. Build with create_objects, passing whole trees in one call. Check with screenshot (clean: true for a presentable image) and adjust.

Conventions: +Y is up, units are metres, rotations are XYZ Euler degrees, child transforms are relative to the parent. Primitives are 1 unit across and centred, so a cube of scale [2,1,2] resting on the ground has position y = 0.5. A scene uses its first directional light and first camera. Cameras and directional lights point along their -Z axis; set look_at to aim them. Up to 16 point lights are drawn at once.

Games: every mesh is solid in Play without any setup. Add one object with a player component, then triggers for pickups, launch pads, hazards, and goals, and body {kind:"dynamic"} for things that fall. A player jumps 1.4 units high and about 3.5 units far by default. Falling off the world returns the player to the start. Game logic is rules on objects: when something happens, if conditions hold, do actions. Example, a door opened by a key: the key has rules [{when:{event:"enter"},once:true,do:[{action:"add",variable:"keys",value:1},{action:"hide"}]}] and the door has rules [{when:{event:"use"},if:[{variable:"keys",is:"at_least",value:1}],do:[{action:"move",offset:[0,3,0],seconds:1}]}]. Give the player health and add enemies for danger; add checkpoints in longer levels. Verify that a level can be finished with run_bots, and feel it out with playtest.

Outdoors: create one object with terrain and scatter components, shape it with sculpt_terrain, then use set_environment with sky: true and a directional light for the sun. Use drop_to_ground to rest things on the land. Use add_character for the player. Good looks come from a low sun, mesh surfaces, a few shadowed point lights, and fire or smoke particles.

Limits: 2048 objects per scene, 32 scenes, 32 prefabs, 32 models, 32 sounds, 32 rules per object. Prefab instances cannot be nested inside prefabs.

A failed call changes nothing. Do not replace the open project with new_project or open_project unless the user asked for that or has nothing to keep.`;

// ------------------------------------------------------------------- prompts

const prompts = {
  make_game: {
    title: "Make a game", description: "Build a complete, playable game from an idea, and test that it can be finished.",
    arguments: [{ name: "idea", description: "What the game is about", required: true }],
    text: ({ idea }) => `Make a complete, playable game in Aurora Editor: ${idea}

1. Call open_editor and get_project. If the open project has work in it, ask before replacing it, or add a scene instead.
2. Plan the level in a few sentences: where the player starts, what they do, what is in the way, how they win, and about how long it takes.
3. Build the world first (terrain or floors, sky, sun, lights), then the player, then the path, then goals, rules, enemies, sounds, and details. Create whole groups in one call.
4. Take a clean screenshot from a few angles and fix what looks empty, floating, too dark, or out of scale.
5. Call run_bots. If the bots cannot finish or never reach something, fix the level and run them again until they can.
6. Use playtest for a short stretch to check how it feels, then stop Play and tell me how to play it.`,
  },
  improve_level: {
    title: "Improve this level", description: "Test the open scene with bots, then fix what they find and make it look better.", arguments: [],
    text: () => `Improve the scene that is open in Aurora Editor without changing its idea.

Call get_scene and take a screenshot. Call run_bots and read the report: whether it can be finished, what is never reached, and where players die. Fix real problems with small edits, then run the bots again to confirm. Finally improve lighting, surfaces, and sound where they fall short, and summarize what you changed and why.`,
  },
};

// ------------------------------------------------------------------ protocol

async function runTool({ name, arguments: input = {} }) {
  try {
    if (!Object.hasOwn(tools, name)) throw new Error(`Unknown tool ${name}.`);
    const tool = tools[name];
    for (const key of Object.keys(input)) if (!Object.hasOwn(tool.input.properties, key)) throw new Error(`Unknown argument "${key}". Expected: ${Object.keys(tool.input.properties).join(", ") || "none"}.`);
    for (const key of tool.input.required) if (input[key] === undefined) throw new Error(`Missing argument "${key}".`);
    const output = await tool.run(input);
    if (!output.image) return { content: [{ type: "text", text: JSON.stringify(output) }] };
    return { content: [{ type: "image", data: output.image.data, mimeType: "image/jpeg" }, { type: "text", text: JSON.stringify(output.summary) }] };
  } catch (error) {
    return { isError: true, content: [{ type: "text", text: error.message }] };
  }
}

async function dispatch(method, params = {}) {
  switch (method) {
    case "initialize": return {
      protocolVersion: PROTOCOLS.includes(params.protocolVersion) ? params.protocolVersion : PROTOCOLS[0],
      capabilities: { tools: {}, prompts: {} }, serverInfo: { name: "aurora-editor", version: "1.0.0" }, instructions,
    };
    case "ping": return {};
    case "tools/list": return { tools: Object.entries(tools).map(([name, { description, input, readOnly = false, destructive = false }]) => ({
      name, description, inputSchema: input, annotations: { readOnlyHint: readOnly, destructiveHint: destructive, openWorldHint: false },
    })) };
    case "prompts/list": return { prompts: Object.entries(prompts).map(([name, { text: _, ...prompt }]) => ({ name, ...prompt })) };
    case "prompts/get": {
      if (!Object.hasOwn(prompts, params.name)) throw Object.assign(new Error(`Unknown prompt ${params.name}.`), { code: -32602 });
      const prompt = prompts[params.name];
      const missing = prompt.arguments.find((item) => item.required && !params.arguments?.[item.name]);
      if (missing) throw Object.assign(new Error(`Missing argument "${missing.name}".`), { code: -32602 });
      return { description: prompt.description, messages: [{ role: "user", content: { type: "text", text: prompt.text(params.arguments ?? {}) } }] };
    }
    case "tools/call": return runTool(params);
    default: throw Object.assign(new Error(`Method not found: ${method}`), { code: -32601 });
  }
}

const send = (message) => process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`);
// Edits depend on order, so requests run one at a time.
let queue = Promise.resolve();
createInterface({ input: process.stdin }).on("line", (line) => {
  if (!line.trim()) return;
  let message;
  try { message = JSON.parse(line); }
  catch { send({ id: null, error: { code: -32700, message: "Invalid JSON" } }); return; }
  if (message?.id === undefined || !message.method) return;
  queue = queue.then(async () => {
    try { send({ id: message.id, result: await dispatch(message.method, message.params) }); }
    catch (error) { send({ id: message.id, error: { code: error.code ?? -32603, message: error.message } }); }
  });
});
