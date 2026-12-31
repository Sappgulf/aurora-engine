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
  const response = await fetch("./scene.json");
  if (!response.ok) throw new Error("The exported scene.json is missing.");
  const revision = JSON.parse(window.auroraState()).revision;
  window.auroraGame("load", JSON.stringify(await response.text()));
  const deadline = performance.now() + 20000;
  for (;;) {
    await new Promise((resolve) => setTimeout(resolve, 30));
    const state = JSON.parse(window.auroraState());
    if (state.error) throw new Error(state.error);
    if (state.revision !== revision) break;
    if (performance.now() > deadline) throw new Error("The authored scene did not finish loading.");
  }
  status.textContent = "Right-drag to orbit · scroll to zoom";
}

boot().catch((error) => {
  status.textContent = error.message;
  window.auroraBootError = error.message;
});
