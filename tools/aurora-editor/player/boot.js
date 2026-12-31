const status = document.querySelector("#status");
const canvas = document.querySelector("canvas");
const editor = location.search === "?editor=1";
canvas.addEventListener("contextmenu", (event) => event.preventDefault());
canvas.addEventListener("pointerdown", () => canvas.focus({ preventScroll: true }));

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
  window.auroraGame("load", JSON.stringify(await response.text()));
  await new Promise(requestAnimationFrame);
  await new Promise(requestAnimationFrame);
  const state = JSON.parse(window.auroraState());
  if (state.error) throw new Error(state.error);
  status.textContent = "Right-drag to orbit · scroll to zoom";
}

boot().catch((error) => {
  status.textContent = error.message;
  window.auroraBootError = error.message;
});
