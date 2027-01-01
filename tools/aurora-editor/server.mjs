import { AgentRelay } from "./agent.mjs";
import { archiveDirectory, flatNativePlayer } from "./packaging.mjs";
import { singlePage } from "./page.mjs";
import { spawn } from "node:child_process";
import { createReadStream } from "node:fs";
import { access, chmod, copyFile, cp, mkdir, mkdtemp, rm, stat, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join, resolve, sep } from "node:path";
import { pipeline } from "node:stream/promises";
import { fileURLToPath } from "node:url";

const dist = fileURLToPath(new URL("../../dist/aurora-editor/", import.meta.url));
const port = Number(process.env.AURORA_EDITOR_PORT ?? 43128);
if (!Number.isInteger(port) || port < 1024 || port > 65535) throw new Error("Invalid AURORA_EDITOR_PORT");
const authority = `127.0.0.1:${port}`;
const origin = `http://${authority}`;
const platform = process.platform;
const player = join(dist, "native", platform === "win32" ? "aurora-scene.exe" : "aurora-scene");
const maxBytes = 32 * 1024 * 1024;
// Agent messages may carry a base64 model or capture inside JSON.
const maxAgentBytes = 48 * 1024 * 1024;
const relay = new AgentRelay();
const mimes = {
  ".jpg": "image/jpeg", ".glb": "model/gltf-binary",
  ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8", ".json": "application/json", ".wasm": "application/wasm",
};
let exporting = false;

function fail(response, status, message) {
  response.writeHead(status, { "Content-Type": "text/plain; charset=utf-8" }).end(message);
}

function execute(command, args, { cwd, input } = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, { cwd, stdio: ["pipe", "ignore", "pipe"], timeout: 30_000 });
    let error = "";
    child.stderr.setEncoding("utf8");
    child.stderr.on("data", (text) => { if (error.length < 2048) error += text; });
    child.stdin.on("error", () => {});
    child.on("error", reject);
    child.on("close", (code) => {
      if (code === 0) resolve();
      else reject(new Error(error.trim().split("\n")[0] || "Packaging command failed."));
    });
    child.stdin.end(input);
  });
}

async function readBody(request, limit = maxBytes) {
  const chunks = [];
  let length = 0;
  for await (const chunk of request) {
    length += chunk.length;
    if (length > limit) return null;
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}

const plist = `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>aurora-scene</string>
<key>CFBundleIdentifier</key><string>com.aurora-engine.scene-player</string>
<key>CFBundleName</key><string>Aurora Scene</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>`;

async function bundle(mode, data, directory) {
  const output = join(directory, "output");
  await mkdir(output);
  if (mode === "web") {
    await cp(join(dist, "player"), output, { recursive: true });
    await writeFile(join(output, "scene.json"), data);
  } else if (platform === "darwin") {
    const contents = join(output, "Aurora Scene.app", "Contents");
    await mkdir(join(contents, "MacOS"), { recursive: true });
    await mkdir(join(contents, "Resources"));
    const executable = join(contents, "MacOS", "aurora-scene");
    await copyFile(player, executable);
    await chmod(executable, 0o755);
    await writeFile(join(contents, "Info.plist"), plist);
    await writeFile(join(contents, "Resources", "scene.json"), data);
    await execute("codesign", ["--force", "--sign", "-", join(output, "Aurora Scene.app")]);
  } else {
    await flatNativePlayer(output, player, data);
  }
  const archive = join(directory, "scene.zip");
  await archiveDirectory(output, archive);
  return archive;
}

async function exportProject(request, response, mode) {
  const trusted = request.headers.origin === origin || relay.authorized(request);
  if (!trusted || request.headers["content-type"] !== "application/json") {
    fail(response, 403, "Exports are available only from the local editor.");
    return;
  }
  const length = Number(request.headers["content-length"]);
  if (!Number.isSafeInteger(length) || length <= 0 || length > maxBytes) {
    fail(response, 413, "Project must be between 1 byte and 32 MiB.");
    return;
  }
  if (exporting) { fail(response, 409, "An export is already running."); return; }
  exporting = true;
  let directory;
  try {
    const data = await readBody(request);
    if (!data || data.length !== length) { fail(response, 400, "Incomplete project."); return; }
    try { await execute(player, ["--verify"], { input: data }); }
    catch (error) { fail(response, 422, error.message); return; }
    if (mode === "page") {
      const page = Buffer.from(await singlePage(join(dist, "player"), data));
      response.writeHead(200, { "Content-Type": "application/octet-stream", "Content-Length": page.length,
        "Content-Disposition": 'attachment; filename="aurora-game.html"', "Cache-Control": "no-store" }).end(page);
      return;
    }
    directory = await mkdtemp(join(tmpdir(), "aurora-export-"));
    const archive = await bundle(mode, data, directory);
    response.writeHead(200, { "Content-Type": "application/zip", "Content-Length": (await stat(archive)).size,
      "Content-Disposition": 'attachment; filename="aurora-scene.zip"', "Cache-Control": "no-store" });
    await pipeline(createReadStream(archive), response);
  } catch (error) {
    console.error("Aurora export:", error.message);
    if (!response.headersSent) fail(response, 500, "Aurora could not package this export.");
    else response.destroy();
  } finally {
    exporting = false;
    if (directory) await rm(directory, { recursive: true, force: true });
  }
}

function sendJson(response, value) {
  response.writeHead(200, { "Content-Type": "application/json", "Cache-Control": "no-store" }).end(JSON.stringify(value));
}

async function handleAgent(request, response, route) {
  const { method, headers } = request;
  // The page side: only this editor's own document may receive or answer requests.
  const samePage = headers["sec-fetch-site"] === "same-origin";
  if (method === "GET" && route === "events" && samePage) { relay.attach(response); return; }
  if (method === "GET" && route === "setup" && samePage) {
    sendJson(response, { command: process.execPath, args: [fileURLToPath(new URL("./mcp.mjs", import.meta.url))] });
    return;
  }
  if (method === "POST" && route === "result" && headers.origin === origin) {
    const body = await readBody(request, maxAgentBytes);
    if (!body) { fail(response, 413, "Agent result is too large."); return; }
    relay.answer(JSON.parse(body));
    sendJson(response, {});
    return;
  }
  // The agent side: requires the token stored in the user's own state directory.
  if (!relay.authorized(request)) { fail(response, 403, "Agent access requires this editor's local token."); return; }
  if (method === "GET" && route === "status") { sendJson(response, { connected: relay.connected, url: `${origin}/` }); return; }
  if (method === "POST" && route === "call") {
    const body = await readBody(request, maxAgentBytes);
    if (!body) { fail(response, 413, "Agent request is too large."); return; }
    const { method: name, params } = JSON.parse(body);
    sendJson(response, await relay.call(name, params));
    return;
  }
  fail(response, 404, "Not found.");
}

async function handle(request, response) {
  response.setHeader("X-Content-Type-Options", "nosniff");
  if (request.headers.host !== authority) { fail(response, 403, "Use the editor's loopback address."); return; }
  const path = decodeURIComponent(new URL(request.url, origin).pathname);
  if (request.method === "POST" && ["/api/export/web", "/api/export/native", "/api/export/page"].includes(path)) {
    await exportProject(request, response, path.split("/").at(-1));
    return;
  }
  if (path.startsWith("/api/agent/")) { await handleAgent(request, response, path.slice("/api/agent/".length)); return; }
  if (!["GET", "HEAD"].includes(request.method)) { fail(response, 405, "Method not allowed."); return; }
  const viewport = path.startsWith("/player/");
  const root = resolve(dist, viewport ? "player" : "ui");
  const suffix = viewport ? path.slice("/player/".length) : path.slice(1);
  const file = resolve(root, suffix && !suffix.endsWith("/") ? suffix : `${suffix}index.html`);
  if (!file.startsWith(root + sep)) { fail(response, 404, "Not found."); return; }
  let metadata;
  try { metadata = await stat(file); }
  catch { fail(response, 404, "Not found."); return; }
  if (!metadata.isFile()) { fail(response, 404, "Not found."); return; }
  response.writeHead(200, { "Content-Type": mimes[extname(file)] ?? "application/octet-stream",
    "Content-Length": metadata.size, "Cache-Control": "no-store" });
  if (request.method === "HEAD") response.end();
  else await pipeline(createReadStream(file), response);
}

await Promise.all([access(join(dist, "ui", "index.html")), access(join(dist, "player", "index.html")), access(player)]);
const server = createServer((request, response) => {
  handle(request, response).catch(() => {
    if (!response.headersSent) fail(response, 400, "Invalid request.");
    else response.destroy();
  });
});
server.on("error", (error) => {
  console.error(error.code === "EADDRINUSE" ? `Port ${port} is already in use.` : error.message);
  process.exit(error.code === "EADDRINUSE" ? 98 : 1);
});
server.listen(port, "127.0.0.1", () => {
  try { relay.advertise(port); }
  catch (error) { console.error("Agent access is unavailable:", error.message); }
  console.log(`Aurora Editor · ${origin}/`);
});
process.on("exit", () => relay.withdraw());
for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) process.on(signal, () => process.exit(0));
if (process.env.AURORA_EDITOR_EXIT_WITH_PARENT === "1") {
  // The desktop app holds our stdin open, so it closes even if the app crashes.
  process.stdin.on("end", () => process.exit(0)).on("error", () => process.exit(0)).resume();
}
