// Page side of agent access: receives requests from the local server, runs
// them against the live viewport, and reports each request's own outcome.
import { importModel, importSound } from "./assets.js";

const FRAME_TIMEOUT = 12_000;
let nextRequest = 1;

const parse = (text) => JSON.parse(text || "null");

/** Runs one viewport action and resolves in the same frame that rendered it. */
function perform(child, action, args = null, onFrame = () => undefined) {
  if (typeof child?.auroraGame !== "function") return Promise.reject(new Error("The viewport is still starting."));
  const id = nextRequest++;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(
      "The viewport is not drawing. Bring the editor window to the front and try again.")), FRAME_TIMEOUT + 250);
    child.auroraGame("agent", JSON.stringify({ id, action, args, expires: Date.now() + FRAME_TIMEOUT }));
    const check = () => {
      const state = parse(child.auroraState());
      if (state?.agent?.id !== id) { child.requestAnimationFrame(check); return; }
      clearTimeout(timer);
      if (state.agent.error) { reject(new Error(state.agent.error)); return; }
      try { resolve({ state, created: state.agent.created, frame: onFrame() }); }
      catch (error) { reject(error); }
    };
    // Registered after the viewport's own redraw request, so it runs after it.
    child.requestAnimationFrame(check);
  });
}

function documentOf(child, full) {
  const project = parse(child.auroraDocument);
  if (!full) project.assets = (project.assets ?? []).map(({ id, name, data }) => ({ id, name, encoded_bytes: data.length }));
  if (!full) project.sounds = (project.sounds ?? []).map(({ id, name, data }) => ({ id, name, encoded_bytes: data.length }));
  return project;
}

/** WebGPU canvases can only be read during the frame that drew them. */
function capture(child, maxWidth) {
  const source = child.document.querySelector("canvas");
  const scale = Math.min(1, maxWidth / source.width);
  const copy = document.createElement("canvas");
  copy.width = Math.max(1, Math.round(source.width * scale));
  copy.height = Math.max(1, Math.round(source.height * scale));
  copy.getContext("2d").drawImage(source, 0, 0, copy.width, copy.height);
  return { width: copy.width, height: copy.height, data: copy.toDataURL("image/jpeg", 0.88).split(",")[1] };
}

const nextFrame = (child) => new Promise((resolve) => child.requestAnimationFrame(resolve));

async function screenshot(child, { max_width: maxWidth = 1280, through_camera: throughCamera = false, clean = false }) {
  const before = parse(child.auroraState());
  try {
    if (throughCamera && !before.playing) await perform(child, "play", true);
    if (clean) await perform(child, "overlays", false);
    // Shadow maps, textures, and layout changes settle on the following frame.
    await perform(child, "noop");
    // Each further frame refines anti-aliasing and soft shadows.
    for (let i = 0; i < 14; i++) await nextFrame(child);
    return (await perform(child, "noop", null, () => capture(child, maxWidth))).frame;
  } finally {
    if (clean) await perform(child, "overlays", before.overlays).catch(() => {});
    if (throughCamera && !before.playing) await perform(child, "play", false).catch(() => {});
  }
}

const methods = {
  async snapshot(child, { full = false }) {
    const { state } = await perform(child, "noop");
    return { state, project: documentOf(child, full) };
  },
  async command(child, { action, args }) {
    const { state, created } = await perform(child, action, args);
    return { state, created, project: documentOf(child, false) };
  },
  async import_model(child, { files, asset }) {
    const model = await importModel(files.map(({ name, data }) =>
      new File([Uint8Array.from(atob(data), (letter) => letter.charCodeAt(0))], name)));
    return methods.command(child, asset
      ? { action: "reimport", args: { asset, data: model.data } }
      : { action: "import", args: model });
  },
  async import_sound(child, { name, data }) {
    const file = new File([Uint8Array.from(atob(data), (letter) => letter.charCodeAt(0))], name);
    return methods.command(child, { action: "import_sound", args: await importSound(file) });
  },
  screenshot,
  async diagnostics(child) {
    await perform(child, "noop");
    return parse(child.auroraDiagnostics());
  },
};

export function connectAgents(childWindow, onActivity) {
  const events = new EventSource("/api/agent/events");
  let queue = Promise.resolve();
  events.addEventListener("ready", () => onActivity("connected"));
  // Another editor tab took over; do not fight it for the connection.
  events.addEventListener("replaced", () => { events.close(); onActivity("replaced"); });
  events.addEventListener("error", () => onActivity("offline"));
  events.addEventListener("request", (event) => {
    const { id, method, params } = JSON.parse(event.data);
    queue = queue.then(async () => {
      let answer;
      onActivity("working");
      try {
        if (!Object.hasOwn(methods, method)) throw new Error("Unknown agent method.");
        for (let i = 0; i < 100 && typeof childWindow()?.auroraGame !== "function"; i++) await new Promise((next) => setTimeout(next, 100));
        answer = { id, result: await methods[method](childWindow(), params ?? {}) };
      } catch (error) { answer = { id, error: error.message || "Request failed." }; }
      await fetch("/api/agent/result", {
        method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(answer),
      }).catch(() => {});
      onActivity("active");
    });
  });
  return () => events.close();
}
