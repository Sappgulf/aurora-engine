import { execFile } from "node:child_process";
import { chmod, copyFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
const run = promisify(execFile);

export async function flatNativePlayer(output, source, sceneData, platform = process.platform) {
  const name = platform === "win32" ? "aurora-scene.exe" : "aurora-scene";
  const executable = join(output, name);
  await copyFile(source, executable);
  if (platform !== "win32") await chmod(executable, 0o755);
  await writeFile(join(output, "scene.json"), sceneData);
}

// Paths remain literal process arguments/environment values, never shell text.
// CreateFromDirectory includes all files (including dotfiles), and excludes the
// staging folder itself. System.IO.Compression is built into Windows PowerShell.
export function archiveCommand(output, archive, platform = process.platform) {
  if (platform === "win32") return {
    file: "powershell.exe",
    args: ["-NoProfile", "-NonInteractive", "-Command",
      "$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.IO.Compression.FileSystem; [System.IO.Compression.ZipFile]::CreateFromDirectory($env:AURORA_ZIP_SOURCE,$env:AURORA_ZIP_DEST,[System.IO.Compression.CompressionLevel]::Optimal,$false)"],
    options: { windowsHide:true, env:{...process.env, AURORA_ZIP_SOURCE:output, AURORA_ZIP_DEST:archive} },
  };
  return {file:"zip", args:["-q","-r",archive,"."], options:{cwd:output}};
}

export async function archiveDirectory(output, archive) {
  const {file, args, options} = archiveCommand(output, archive);
  await run(file, args, {...options, timeout:60_000});
}
