import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { archiveCommand, archiveDirectory, flatNativePlayer } from "./packaging.mjs";

test("Windows packaging uses Windows APIs and literal paths", () => {
  const path = "C:\\editor (local)\\Éxport ' ➜";
  const cmd = archiveCommand(path, path + ".zip", "win32");
  assert.equal(cmd.file,"powershell.exe");
  assert.equal(cmd.options.env.AURORA_ZIP_SOURCE,path);
  assert.equal(cmd.options.env.AURORA_ZIP_DEST,path+".zip");
  assert.ok(!cmd.args.join(" ").includes(path));
  assert.ok(cmd.args.at(-1).includes("CreateFromDirectory"));
  assert.ok(cmd.args.at(-1).includes("$false"));
});

function entries(bytes) {
  const end = bytes.lastIndexOf(Buffer.from("504b0506","hex"));
  assert.notEqual(end,-1);
  let cursor = bytes.readUInt32LE(end + 16);
  const result = [];
  for (let i=0; i<bytes.readUInt16LE(end+10); i++) {
    assert.equal(bytes.readUInt32LE(cursor),0x02014b50);
    const name = bytes.readUInt16LE(cursor+28);
    result.push(bytes.toString("utf8",cursor+46,cursor+46+name));
    cursor += 46 + name + bytes.readUInt16LE(cursor+30) + bytes.readUInt16LE(cursor+32);
  }
  return result.sort();
}

test("Windows player is flat; host archive contains the packaged bytes and paths",async (t) => {
  const dir = await mkdtemp(join(tmpdir(),"aurora pack "));
  t.after(() => rm(dir,{recursive:true,force:true}));
  const output = join(dir,"Export ' Éditor");
  await mkdir(output);
  const src = join(dir,"test-stub"), data = Buffer.from('{"test":true}');
  await writeFile(src,"binary fixture");
  await flatNativePlayer(output,src,data,"win32");
  assert.deepEqual((await readdir(output)).sort(),["aurora-scene.exe","scene.json"]);
  assert.deepEqual(await readFile(join(output,"scene.json")),data);
  assert.equal(await readFile(join(output,"aurora-scene.exe"),"utf8"),"binary fixture");
  await writeFile(join(output,".hidden"),"included");
  const archive = join(dir,"test.zip");
  await archiveDirectory(output,archive);
  assert.deepEqual(entries(await readFile(archive)),[".hidden","aurora-scene.exe","scene.json"]);
});
