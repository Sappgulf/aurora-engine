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
const maxBytes = 2 * 1024 * 1024;
const mimes = {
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

async function requestProject(request) {
  const chunks = [];
  let length = 0;
  for await (const chunk of request) {
    length += chunk.length;
    if (length > maxBytes) return null;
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
    const executable = join(output, platform === "win32" ? "aurora-scene.exe" : "aurora-scene");
    await copyFile(player, executable);
    await chmod(executable, 0o755);
    await writeFile(join(output, "scene.json"), data);
  }
  const archive = join(directory, "scene.zip");
  await execute("zip", ["-q", "-r", archive, "."], { cwd: output });
  return archive;
}

async function exportProject(request, response, mode) {
  if (request.headers.origin !== origin || request.headers["content-type"] !== "application/json") {
    fail(response, 403, "Exports are available only from the local editor.");
    return;
  }
  const length = Number(request.headers["content-length"]);
  if (!Number.isSafeInteger(length) || length <= 0 || length > maxBytes) {
    fail(response, 413, "Project must be between 1 byte and 2 MiB.");
    return;
  }
  if (exporting) { fail(response, 409, "An export is already running."); return; }
  exporting = true;
  let directory;
  try {
    const data = await requestProject(request);
    if (!data || data.length !== length) { fail(response, 400, "Incomplete project."); return; }
    try { await execute(player, ["--verify"], { input: data }); }
    catch (error) { fail(response, 422, error.message); return; }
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

async function handle(request, response) {
  response.setHeader("X-Content-Type-Options", "nosniff");
  if (request.headers.host !== authority) { fail(response, 403, "Use the editor's loopback address."); return; }
  const path = decodeURIComponent(new URL(request.url, origin).pathname);
  if (request.method === "POST" && ["/api/export/web", "/api/export/native"].includes(path)) {
    await exportProject(request, response, path.split("/").at(-1));
    return;
  }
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
createServer((request, response) => {
  handle(request, response).catch(() => {
    if (!response.headersSent) fail(response, 400, "Invalid request.");
    else response.destroy();
  });
}).listen(port, "127.0.0.1", () => console.log(`Aurora Editor · ${origin}/`));
