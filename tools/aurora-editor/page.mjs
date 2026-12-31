// Packs a game into one HTML file that runs from any web host or from disk.
import { readFile, readdir } from "node:fs/promises";
import { join } from "node:path";
import { gzipSync } from "node:zlib";

const escaped = (text) => text.replace(/[&<>"]/g, (letter) => `&#${letter.charCodeAt(0)};`);
const packed = (data) => gzipSync(data, { level: 9 }).toString("base64");

export async function singlePage(player, scene) {
  const files = await readdir(player);
  const script = files.find((name) => /^aurora-scene-[0-9a-f]+\.js$/.test(name));
  const wasm = files.find((name) => /^aurora-scene-[0-9a-f]+_bg\.wasm$/.test(name));
  if (!script || !wasm) throw new Error("The web player is incomplete. Run `npm run editor:build`.");
  const read = (name) => readFile(join(player, name));
  const [html, boot] = (await Promise.all(["index.html", "boot.js"].map(read))).map(String);
  const style = html.match(/<style>[\s\S]*?<\/style>/)[0];
  const name = String(JSON.parse(scene).name ?? "Aurora game");
  // Base64 cannot contain "<", so nothing in the data can end its script tag.
  const data = (id, content) => `<script type="text/plain" id="${id}">${packed(content)}</script>`;
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<title>${escaped(name)}</title>
${style}
</head>
<body>
<canvas id="aurora-canvas" tabindex="0" aria-label="${escaped(name)}"></canvas>
<p id="status" role="status">Loading ${escaped(name)}…</p>
${data("engine-code", await read(script))}
${data("engine", await read(wasm))}
${data("scene", scene)}
${data("boot", boot)}
<script type="module">
const unpack = async (id) => {
  const bytes = Uint8Array.from(atob(document.getElementById(id).textContent), (letter) => letter.charCodeAt(0));
  return new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip")));
};
const load = async (id) => import(URL.createObjectURL(new Blob([await (await unpack(id)).text()], { type: "text/javascript" })));
try {
  window.auroraScene = await (await unpack("scene")).text();
  const engine = await load("engine-code");
  await engine.default({ module_or_path: await (await unpack("engine")).arrayBuffer() });
  await load("boot");
} catch (error) { document.querySelector("#status").textContent = "This game could not start: " + error.message; }
</script>
</body>
</html>
`;
}
