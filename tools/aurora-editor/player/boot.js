const status = document.querySelector("#status");
const canvas = document.querySelector("canvas");
const editor = location.search === "?editor=1";
canvas.addEventListener("contextmenu", (event) => event.preventDefault());
// Focus before the windowing layer consumes the first drag in a newly focused iframe.
canvas.addEventListener("pointerdown", () => canvas.focus({ preventScroll: true }), {capture:true});

async function boot() {
  if (!navigator.gpu) throw new Error("WebGPU is unavailable in this browser.");
  const started = performance.now();
  while (!window.auroraState?.() || JSON.parse(window.auroraState()) === null) {
    if (performance.now() - started > 15000) throw new Error("The WebGPU viewport did not start.");
    await new Promise((resolve) => setTimeout(resolve, 35));
  }
  if (editor) {
    status.hidden = true;
    return;
  }
  // A single-page game carries its scene with it.
  let scene = window.auroraScene;
  if (scene === undefined) {
    const response = await fetch("./scene.json");
    if (!response.ok) throw new Error("The exported scene.json is missing.");
    scene = await response.text();
  }
  const revision = JSON.parse(window.auroraState()).revision;
  window.auroraGame("load", JSON.stringify(scene));
  const deadline = performance.now() + 20000;
  for (;;) {
    await new Promise((resolve) => setTimeout(resolve, 30));
    const state = JSON.parse(window.auroraState());
    if (state.error) throw new Error(state.error);
    if (state.revision !== revision) break;
    if (performance.now() > deadline) throw new Error("The authored scene did not finish loading.");
  }
  // Games explain their own controls.
  const isGame = JSON.parse(scene).scenes?.some(({ entities }) => entities.some(({ components }) => components?.player));
  status.hidden = Boolean(isGame);
  status.textContent = "Right-drag to orbit · scroll to zoom";
}

boot().catch((error) => {
  status.textContent = error.message;
  window.auroraBootError = error.message;
});
