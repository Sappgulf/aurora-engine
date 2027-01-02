import { expect, test } from "@playwright/test";
import { execFile, spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { createConnection, createServer as createTcpServer } from "node:net";
import { join } from "node:path";
import { promisify } from "node:util";
import { PNG } from "pngjs";

const exec = promisify(execFile);
const origin = `http://127.0.0.1:${Number(process.env.AURORA_EDITOR_PORT || 43128)}`;
const readState = (page) => page.frameLocator("iframe").locator("canvas").evaluate(() => JSON.parse(window.auroraState()));
const readProject = (page) => page.frameLocator("iframe").locator("canvas").evaluate(() => JSON.parse(window.auroraDocument));
const readSelected = (page) => page.frameLocator("iframe").locator("canvas").evaluate(() => {
  const state = JSON.parse(window.auroraState());
  const project = JSON.parse(window.auroraDocument);
  return [...project.scenes, ...project.prefabs].find((scene) => scene.id === state.scene)?.entities.find((entity) => entity.id === state.selection);
});
async function ready(page) {
  await page.goto("/");
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeEnabled({ timeout: 25000 });
}
async function input(page, label, value) {
  const field = page.getByLabel(label, { exact: true });
  await field.fill(String(value));
  await field.press("Enter");
}
async function download(page, display, destination) {
  const pending = page.waitForEvent("download", { timeout: 45000 });
  await page.getByRole("button", { name: "Export", exact: true }).click();
  await page.getByRole("button", { name: display }).click();
  await (await pending).saveAs(destination);
}

// Chromium can inject a mouse-down while winit's pointer-move redraw is
// still queued under CPU load. Wait for an authoritative new viewport frame
// before pressing a handle, like a real pointer that has arrived at it.
async function movePointer(page, x, y) {
  const viewport = page.frameLocator("iframe").locator("canvas");
  const readFrame = () => viewport.evaluate(() => JSON.parse(window.auroraDiagnostics()).frame);
  const before = await readFrame();
  await page.mouse.move(x, y, {steps:3});
  await expect.poll(readFrame,{timeout:10000}).toBeGreaterThan(before);
  await viewport.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
}

test("rapid inspector axis edits preserve acknowledged sibling fields and reject invalid linked scale", async ({page}) => {
  await ready(page);
  const original = await readSelected(page);
  const before = original.transform;
  const [x,y,z] = before.position;
  const rotation = [...before.rotation]; rotation[1] += 15;
  // Do not wait between field submissions. Each write must merge the actual
  // document revision acknowledged by the previous queued axis.
  await input(page,"Position X",x+1.25);
  await input(page,"Position Z",z-2.5);
  await input(page,"Rotation Y",rotation[1]);
  await expect.poll(async()=>(await readSelected(page)).transform).toEqual({...before,position:[x+1.25,y,z-2.5],rotation});
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect.poll(async()=>(await readSelected(page)).transform).toEqual({...before,position:[x+1.25,y,z-2.5]});
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect.poll(async()=>(await readSelected(page)).transform.position).toEqual([x+1.25,y,z]);
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect.poll(async()=>(await readSelected(page)).transform).toEqual(before);
  await page.getByRole("button",{name:"Link axes",exact:true}).click();
  await input(page,"Scale X",2000);
  await expect(page.getByRole("status")).toContainText("Every scale axis");
  await expect(page.getByLabel("Scale X",{exact:true})).toHaveValue(String(Number(before.scale[0].toFixed(3))));
  expect((await readSelected(page)).transform).toEqual(before);
});

test("scene authoring, components, gizmos, prefabs, history, save and reopen", async ({ page }, testInfo) => {
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await ready(page);
  await page.screenshot({ path: testInfo.outputPath("desktop.png") });
  const original = await readSelected(page);
  expect(original.name).toBe("Relay");

  const viewport = page.frameLocator("iframe").locator("canvas");
  await page.bringToFront();
  await viewport.focus();
  await expect(viewport).toBeFocused();
  // Surface resize and editor layout settle independently on a Retina window.
  // Obtain gizmo coordinates only after the renderer matches this canvas.
  await expect.poll(() => viewport.evaluate(canvas => {
    const state = JSON.parse(window.auroraState());
    const rect = canvas.getBoundingClientRect();
    return [Math.round(rect.width * devicePixelRatio), Math.round(rect.height * devicePixelRatio)]
      .every((value,i) => Math.abs(state.surface[i] - value) <= 1);
  })).toBe(true);
  const box = await viewport.boundingBox();
  const state = await readState(page);
  const [x, y] = state.handles[0];
  await movePointer(page, box.x + x - 4, box.y + y);
  await page.mouse.down();
  await expect.poll(async () => (await readState(page)).dragging).toBe(true);
  await page.mouse.move(box.x + x + 53, box.y + y, { steps: 6 });
  await page.mouse.up();
  await expect.poll(async () => (await readSelected(page)).transform.position[0]).toBeGreaterThan(0.2);
  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await expect.poll(async () => (await readSelected(page)).transform.position[0]).toBe(0);
  await page.getByRole("button", { name: "Redo", exact: true }).click();
  await expect.poll(async () => (await readSelected(page)).transform.position[0]).toBeGreaterThan(0.2);
  await page.getByRole("button", { name: "Rotate", exact: true }).click();
  await expect.poll(async () => (await readState(page)).gizmo).toBe("rotate");
  const [rx, ry] = (await readState(page)).handles[1];
  const rotation = (await readSelected(page)).transform.rotation;
  await movePointer(page, box.x + rx, box.y + ry);
  await page.mouse.down();
  await expect.poll(async () => (await readState(page)).dragging).toBe(true);
  await page.mouse.move(box.x + rx + 26, box.y + ry + 20, { steps: 5 });
  await page.mouse.up();
  await expect.poll(async () => (await readSelected(page)).transform.rotation).not.toEqual(rotation);
  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await expect.poll(async () => (await readSelected(page)).transform.rotation).toEqual(rotation);
  await page.getByRole("button", { name: "Scale", exact: true }).click();
  await expect.poll(async () => (await readState(page)).gizmo).toBe("scale");
  const [sx, sy] = (await readState(page)).handles[0];
  await movePointer(page, box.x + sx - 4, box.y + sy);
  await page.mouse.down();
  await expect.poll(async () => (await readState(page)).dragging).toBe(true);
  await page.mouse.move(box.x + sx + 30, box.y + sy, { steps: 4 });
  await page.mouse.up();
  await expect.poll(async () => (await readSelected(page)).transform.scale[0]).toBeGreaterThan(1.1);

  await input(page, "Name", "Edited Relay");
  await expect.poll(async () => (await readSelected(page))?.name).toBe("Edited Relay");
  await page.getByLabel("Add component").selectOption("spin");
  await expect.poll(async () => (await readSelected(page)).components.spin?.degrees_per_second).toBe(32);
  await input(page, "Degrees per second", 92);
  await expect.poll(async () => (await readSelected(page)).components.spin?.degrees_per_second).toBe(92);

  page.once("dialog", (dialog) => dialog.accept("Field relay"));
  await page.getByRole("button", { name: "Save selection" }).click();
  await expect(page.getByRole("button", { name: "Instantiate Field relay" })).toBeVisible();
  page.once("dialog", (dialog) => dialog.accept("Second scene"));
  await page.getByRole("button", { name: "Add scene" }).click();
  await expect.poll(async () => (await readProject(page)).scenes.length).toBe(2);
  await page.getByRole("button", { name: "Instantiate Field relay" }).click();
  await expect.poll(async () => (await readSelected(page))?.name).toBe("Field relay");
  const instance = await readSelected(page);
  expect(instance.id).not.toBe(original.id);
  const project = await readProject(page);
  const newScene = project.scenes.find((item) => item.name === "Second scene");
  expect(newScene.entities).toHaveLength(1);
  const template = project.prefabs.find((item) => item.id === instance.prefab);
  expect(template.entities.find((item) => item.parent === null).components.spin.degrees_per_second).toBe(92);
  await page.getByRole("button", { name: "Edit source", exact: true }).click();
  await expect.poll(async () => (await readState(page)).scene).toBe(template.id);
  await input(page, "Degrees per second", 124);
  await expect.poll(async () => (await readSelected(page))?.components.spin?.degrees_per_second).toBe(124);
  await page.getByRole("button", { name: "Back to scene" }).click();
  await expect.poll(async () => (await readState(page)).scene).toBe(newScene.id);
  await page.locator(".tree").getByRole("button", { name: "Field relay", exact: true }).click();
  await expect.poll(async () => (await readSelected(page))?.id).toBe(instance.id);
  await page.getByRole("button", { name: "Set startup" }).click();
  await expect.poll(async () => (await readProject(page)).startup).toBe(newScene.id);

  const revision = (await readState(page)).revision;
  await page.getByRole("button", { name: "Play", exact: true }).click();
  await expect.poll(async () => (await readState(page)).time).toBeGreaterThan(.4);
  expect((await readState(page)).revision).toBe(revision);
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  expect((await readSelected(page)).transform).toEqual(instance.transform);

  const saving = page.waitForEvent("download");
  await page.locator(".toolbar").getByRole("button", { name: "Signal Station", exact: true }).click();
  await page.getByRole("button", { name: "Save project" }).click();
  const data = JSON.parse(await readFile(await (await saving).path(), "utf8"));
  expect(data.startup).toBe(newScene.id);

  await page.reload();
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeEnabled();
  await expect.poll(async () => (await readProject(page)).scenes.length).toBe(2);
  await page.getByLabel("Open Aurora project file").setInputFiles({
    name: "bad.aurora.json", mimeType: "application/json", buffer: Buffer.from('{"version":9}'),
  });
  await expect(page.getByRole("status")).toContainText(/missing field|unsupported/i);
  expect((await readProject(page)).scenes.length).toBe(2);
  await page.getByLabel("Open Aurora project file").setInputFiles({
    name: "saved.aurora.json", mimeType: "application/json",
    buffer: Buffer.from(JSON.stringify({ ...data, name: "Imported Station" })),
  });
  await expect.poll(async () => (await readProject(page)).name).toBe("Imported Station");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.getByRole("button", { name: "Export", exact: true })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
  await page.screenshot({ path: testInfo.outputPath("mobile.png") });
  expect(errors).toEqual([]);
});

test("hierarchy duplication, exact transform snapping, camera navigation and profiler capture", async ({ page }, testInfo) => {
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  await ready(page);
  // A real group with descendants, followed by one-command copy/undo/redo.
  const original = (await readProject(page)).scenes[0];
  const group = original.entities.find(item => item.name === "Field equipment");
  const children = new Set([group.id]);
  for (let n = 0; n < original.entities.length; n++) {
    for (const item of original.entities) if (children.has(item.parent)) children.add(item.id);
  }
  await page.locator(".tree").getByRole("button",{name:group.name,exact:true}).click();
  await expect.poll(async ()=>(await readSelected(page))?.id).toBe(group.id);
  await page.getByRole("button",{name:"Duplicate subtree",exact:true}).click();
  await expect.poll(async ()=>(await readSelected(page))?.name).toBe(group.name + " Copy");
  const copy = await readSelected(page);
  const duplicated = (await readProject(page)).scenes[0];
  expect(duplicated.entities.length).toBe(original.entities.length + children.size);
  const descendants = duplicated.entities.filter(item => !original.entities.some(source=>source.id===item.id));
  expect(descendants.every(item=>item.id===copy.id || descendants.some(parent=>parent.id===item.parent))).toBe(true);
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect.poll(async ()=>(await readProject(page)).scenes[0]).toEqual(original);
  await page.getByRole("button",{name:"Redo",exact:true}).click();
  await expect.poll(async ()=>(await readSelected(page))?.id).toBe(copy.id);
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect.poll(async ()=>(await readProject(page)).scenes[0]).toEqual(original);

  // Start from a light-weight new scene for a separate measured capture.
  page.once("dialog", dialog=>dialog.accept("Accuracy"));
  await page.getByRole("button",{name:"Add scene",exact:true}).click();
  await expect.poll(async ()=>(await readProject(page)).scenes.length).toBe(2);
  await page.getByRole("button",{name:"Add object",exact:true}).click();
  await page.getByRole("button",{name:"Cube",exact:true}).click();
  await expect.poll(async ()=>(await readSelected(page))?.name).toBe("Cube");
  await input(page,"Position X",.125);
  await expect.poll(async ()=>(await readSelected(page)).transform.position[0]).toBe(.125);
  await page.getByRole("button",{name:"Snap transforms",exact:true}).click();
  await page.getByLabel("Snap increment",{exact:true}).selectOption("0.25");
  await expect.poll(async ()=>(await readState(page)).snapping).toMatchObject({enabled:true,movement:.25});
  const viewport = page.frameLocator("iframe").locator("canvas");
  await page.bringToFront();
  await viewport.focus();
  await expect.poll(() => viewport.evaluate(canvas => {
    const state = JSON.parse(window.auroraState());
    const rect = canvas.getBoundingClientRect();
    return [Math.round(rect.width * devicePixelRatio), Math.round(rect.height * devicePixelRatio)]
      .every((value,i) => Math.abs(state.surface[i] - value) <= 1);
  })).toBe(true);
  const box = await viewport.boundingBox();
  const [x,y] = (await readState(page)).handles[0];
  await movePointer(page, box.x+x-3,box.y+y);
  await page.mouse.down();
  await expect.poll(async ()=>(await readState(page)).dragging).toBe(true);
  await page.mouse.move(box.x+x+67,box.y+y,{steps:6});
  await page.mouse.up();
  await expect.poll(async ()=>(await readSelected(page)).transform.position[0]).toBeGreaterThan(.125);
  const after = (await readSelected(page)).transform.position[0];
  expect((after-.125)/.25).toBeCloseTo(Math.round((after-.125)/.25),5);
  // The local coordinates remain unchanged if we merely navigate the camera.
  const pose = (await readSelected(page)).transform;
  const oldTarget = (await readState(page)).view_target;
  await page.mouse.move(box.x+box.width*.7,box.y+box.height*.4);
  await page.mouse.down({button:"middle"});
  await page.mouse.move(box.x+box.width*.7+55,box.y+box.height*.4+45,{steps:6});
  await page.mouse.up({button:"middle"});
  await expect.poll(async ()=>(await readState(page)).view_target).not.toEqual(oldTarget);
  expect((await readSelected(page)).transform).toEqual(pose);
  await page.getByRole("button",{name:"Reset view",exact:true}).click();
  await expect.poll(async ()=>(await readState(page)).view_target.map(x=>Number(x.toFixed(2)))).toEqual([0,1.48,0]);
  await page.getByRole("button",{name:"Reset transform",exact:true}).click();
  await expect.poll(async ()=>(await readSelected(page)).transform.position).toEqual([0,0,0]);
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect.poll(async ()=>(await readSelected(page)).transform).toEqual(pose);

  await page.getByRole("button",{name:"Profiler",exact:true}).click();
  const aa = page.getByRole("button",{name:/Spatial AA:/});
  const initiallyActive = (await readProject(page)).spatial_antialiasing;
  if (initiallyActive) {
    await aa.click();
    await expect.poll(async ()=>(await readState(page)).spatial_antialiasing_active).toBe(false);
    await expect(aa).toHaveText("Spatial AA: Off");
  }
  await aa.click();
  await expect(aa).toHaveText("Spatial AA: On");
  await expect.poll(async ()=>(await readState(page)).spatial_antialiasing_active).toBe(true);
  await expect.poll(async ()=>(await readProject(page)).spatial_antialiasing).toBe(true);
  const revision = (await readState(page)).revision;
  await page.getByRole("button",{name:"Capture 120 frames",exact:true}).click();
  await expect.poll(async ()=>(await readState(page)).profiling).toBe(true);
  await expect(page.getByRole("button",{name:"Capture 120 frames",exact:true})).toBeVisible({timeout:20000});
  await expect.poll(async ()=>(await readState(page)).profiling).toBe(false);
  await expect(page.getByRole("img",{name:/Frame time chart/})).toBeVisible();
  await expect(page.getByText("Median frame", {exact:true})).toBeVisible();
  await expect(page.locator(".profiler dl:first-child dd").first()).toHaveText(/\d+\.\d+ ms/);
  expect((await readState(page)).revision).toBe(revision);
  await page.screenshot({path:testInfo.outputPath("profiler-desktop.png")});
  await page.setViewportSize({width:320,height:568});
  await page.getByRole("button",{name:"Library",exact:true}).click();
  expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBe(320);
  await expect(page.getByRole("button",{name:/Spatial AA:/})).toBeVisible();
  const aaBounds = await page.getByRole("button",{name:/Spatial AA:/}).boundingBox();
  const captureBounds = await page.getByRole("button",{name:"Capture 120 frames",exact:true}).boundingBox();
  expect(captureBounds.y).toBeGreaterThanOrEqual(aaBounds.y + aaBounds.height);
  await page.screenshot({path:testInfo.outputPath("profiler-narrow.png")});
  expect(errors).toEqual([]);
});

test("viewport selects imported triangle geometry rather than empty bounding space", async ({ page }) => {
  await ready(page);
  page.once("dialog", dialog=>dialog.accept("Triangle picking"));
  await page.getByRole("button",{name:"Add scene",exact:true}).click();
  await expect.poll(async ()=>(await readProject(page)).scenes.length).toBe(2);
  const vertices = Buffer.alloc(36);
  [-1,-1,0, 1,-1,0, -1,1,0].forEach((v,i)=>vertices.writeFloatLE(v,i*4));
  const fixture = {asset:{version:"2.0"}, scene:0, scenes:[{nodes:[0]}], nodes:[{mesh:0}],
    meshes:[{primitives:[{attributes:{POSITION:0}}]}], buffers:[{byteLength:36,uri:`data:application/octet-stream;base64,${vertices.toString("base64")}`}],
    bufferViews:[{buffer:0,byteOffset:0,byteLength:36,target:34962}],
    accessors:[{bufferView:0,componentType:5126,count:3,type:"VEC3",min:[-1,-1,0],max:[1,1,0]}]};
  await page.getByLabel("Import glTF model and dependencies").setInputFiles({
    name:"Triangle.gltf", mimeType:"model/gltf+json",buffer:Buffer.from(JSON.stringify(fixture)),
  });
  await expect.poll(async ()=>(await readSelected(page))?.name).toBe("Triangle");
  const id = (await readSelected(page)).id;
  await page.getByRole("button",{name:"Frame selection",exact:true}).click();
  const viewport = page.frameLocator("iframe").locator("canvas");
  await page.bringToFront();
  await viewport.focus();
  await expect.poll(async ()=>(await readState(page)).view_distance).toBeLessThan(6);
  const box = await viewport.boundingBox();
  const state = await readState(page);
  const [yaw,pitch]=state.view_angles;
  const radial=[Math.sin(yaw)*Math.cos(pitch),Math.sin(pitch),Math.cos(yaw)*Math.cos(pitch)];
  const right=[Math.cos(yaw),0,-Math.sin(yaw)];
  const up=[-Math.sin(yaw)*Math.sin(pitch),Math.cos(pitch),-Math.cos(yaw)*Math.sin(pitch)];
  const fit=Math.min(1.8,Math.max(1,1.18*box.height/box.width));
  const eye=state.view_target.map((target,i)=>target+radial[i]*state.view_distance*fit);
  const dot=(a,b)=>a.reduce((sum,v,i)=>sum+v*b[i],0);
  const screen=(point)=>{
    const rel=point.map((value,i)=>value-eye[i]);
    const depth=-dot(rel,radial), factor=box.height/(2*depth*Math.tan(20*Math.PI/180));
    return [box.x+box.width/2+dot(rel,right)*factor, box.y+box.height/2-dot(rel,up)*factor];
  };
  // This point is inside the old AABB but outside the triangular face.
  await page.mouse.click(...screen([.75,.75,0]));
  await expect.poll(async ()=>(await readState(page)).selection).toBeNull();
  // A hit on the visible triangle must select the exact authored object.
  await page.mouse.click(...screen([-.65,-.65,0]));
  await expect.poll(async ()=>(await readState(page)).selection).toBe(id);
});

test("find, isolate and inspect: spacious desktop workspace and narrow panel switcher", async ({page},testInfo) => {
  await ready(page);
  const filter = page.getByRole("searchbox",{name:"Filter hierarchy"});
  await filter.fill("Relay");
  await expect(page.locator(".tree").getByRole("button",{name:"Relay",exact:true})).toBeVisible();
  await filter.fill("nothing matches this");
  await expect(page.getByText("No objects match", {exact:false})).toBeVisible();
  await filter.fill("");
  const box = await page.locator(".viewport").boundingBox();
  await page.getByRole("button",{name:"Expand viewport"}).click();
  await expect(page.locator(".inspector")).toBeHidden();
  expect((await page.locator(".viewport").boundingBox()).width).toBeGreaterThan(box.width + 300);
  await expect(page.getByRole("button",{name:"Restore panels"})).toBeVisible();
  await page.frameLocator("iframe").locator("canvas").press("Escape");
  await expect(page.locator(".outliner")).toBeVisible();
  await page.screenshot({path:testInfo.outputPath("graphite-desktop.png")});
  await page.setViewportSize({width:390,height:844});
  await expect(page.getByRole("navigation",{name:"Editor panels"})).toBeVisible();
  const panels = page.getByRole("navigation",{name:"Editor panels"});
  await panels.getByRole("button",{name:"Inspector"}).click();
  await expect(page.getByLabel("Position Y",{exact:true})).toBeVisible();
  await expect(page.locator(".outliner")).toBeHidden();
  await page.screenshot({path:testInfo.outputPath("graphite-inspector-390.png")});
  await panels.getByRole("button",{name:"Library"}).click();
  await page.getByRole("button",{name:"Assets",exact:true}).click();
  await expect(page.getByRole("button",{name:"Import glTF"})).toBeVisible();
  for (const w of [390,320]) {
    await page.setViewportSize({width:w,height:844});
    expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBe(w);
  }
  await panels.getByRole("button",{name:"Hierarchy"}).click();
  await expect(filter).toBeVisible();
});

test("phone touch targets and panels work one-handed without an overflow rail", async ({browser},testInfo) => {
  const context=await browser.newContext({viewport:{width:390,height:844},deviceScaleFactor:1,isMobile:true,hasTouch:true,baseURL:origin});
  try {
    const page=await context.newPage();
    await ready(page);
    const panels=page.getByRole("navigation",{name:"Editor panels"});
    await panels.getByRole("button",{name:"Inspector"}).tap();
    await expect(page.getByLabel("Position X",{exact:true})).toBeVisible();
    await expect(page.locator(".outliner")).toBeHidden();
    await page.screenshot({path:testInfo.outputPath("touch-inspector.png")});
    await panels.getByRole("button",{name:"Library"}).tap();
    await page.getByRole("button",{name:"Assets",exact:true}).tap();
    const importControl=page.getByRole("button",{name:"Import glTF",exact:true});
    expect((await importControl.boundingBox()).height).toBeGreaterThanOrEqual(44);
    expect((await page.getByRole("button",{name:"Move",exact:true}).boundingBox()).width).toBeGreaterThanOrEqual(44);
    await page.setViewportSize({width:320,height:640});
    expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBe(320);
  } finally { await context.close() }
});

test("sample preview never replaces a saved workspace", async ({page,context}) => {
  await ready(page);
  async function rename(tab, current, next) {
    await tab.locator(".toolbar").getByRole("button",{name:current,exact:true}).click();
    tab.once("dialog", dialog=>dialog.accept(next));
    await tab.getByRole("button",{name:"Rename project",exact:true}).click();
    await expect.poll(async ()=>(await readProject(tab)).name).toBe(next);
  }
  await rename(page,"Signal Station","Keep this workspace");
  await expect(page.getByText("Saved locally",{exact:true})).toBeVisible();
  await page.locator(".toolbar").getByRole("button",{name:"Keep this workspace",exact:true}).click();
  const opening=context.waitForEvent("page");
  await page.getByRole("button",{name:/Preview Signal Station/}).click();
  const showcase=await opening;
  await expect(showcase.getByRole("button",{name:"Play",exact:true})).toBeEnabled();
  await expect(showcase.getByText("Showcase · not autosaved",{exact:true})).toBeVisible();
  await rename(showcase,"Signal Station","Disposable preview");
  await showcase.close();
  await page.reload();
  await expect(page.getByRole("button",{name:"Play",exact:true})).toBeEnabled({timeout:25000});
  await expect.poll(async ()=>(await readProject(page)).name).toBe("Keep this workspace");
});

async function listen(server) {
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return server.address().port;
}

async function launchAndCheck(executable, expected) {
  const reserved = createTcpServer();
  const port = await listen(reserved);
  await new Promise((resolve) => reserved.close(resolve));
  const child = spawn(executable, [], {
    stdio: "ignore", env: { ...process.env, AURORA_AGENT_PORT: String(port) },
  });
  try {
    async function engineState() {
      return new Promise((resolve) => {
        const socket = createConnection({ port, host: "127.0.0.1" });
        socket.setTimeout(1500);
        socket.on("connect", () => socket.write('{"id":1,"cmd":"state"}\n'));
        let line = "";
        socket.on("data", (buffer) => {
          line += buffer.toString();
          if (line.includes("\n")) {
            resolve(JSON.parse(line.trim()).result);
            socket.destroy();
          }
        });
        for (const event of ["error", "timeout", "close"]) {
          socket.on(event, () => { socket.destroy(); resolve(null); });
        }
      });
    }
    await expect.poll(async () => (await engineState())?.scene, { timeout: 20_000 }).toBe(expected.id);
    await expect.poll(async () => (await engineState())?.time).toBeGreaterThan(.1);
    expect((await engineState()).objects).toBe(expected.entities.length);
  } finally {
    child.kill();
  }
}

test("glTF, linked instances, and ray shadows survive both exports and a 4K WebGPU run", async ({ page, browser }, testInfo) => {
  await ready(page);
  const forbidden = await page.request.post(`${origin}/api/export/web`, {
    headers: { Origin: "http://example.invalid", "Content-Type": "application/json" }, data: "{}",
  });
  expect(forbidden.status()).toBe(403);
  const invalid = await page.request.post(`${origin}/api/export/web`, {
    headers: { Origin: origin, "Content-Type": "application/json" }, data: "{}",
  });
  expect(invalid.status()).toBe(422);
  page.once("dialog", (dialog) => dialog.accept("Exported scene"));
  await page.getByRole("button", { name: "Add scene" }).click();
  await expect.poll(async () => (await readProject(page)).scenes.length).toBe(2);
  const initialAssetCount = (await readProject(page)).assets?.length ?? 0;
  const file = await readFile("demos/mesh/assets/studio-crate.glb");
  const jsonLength = file.readUInt32LE(12);
  const gltf = JSON.parse(file.subarray(20, 20 + jsonLength).toString("utf8"));
  gltf.buffers[0].uri = "mesh-data.bin";
  const buffer = file.subarray(28 + jsonLength);
  const assetInput = page.getByLabel("Import glTF model and dependencies");
  await assetInput.setInputFiles({
    name:"Workshop.gltf",mimeType:"model/gltf+json",buffer:Buffer.from(JSON.stringify(gltf)),
  });
  await expect(page.getByRole("status")).toContainText("mesh-data.bin");
  const ambiguous = {...gltf, buffers:[{...gltf.buffers[0],uri:"lane-a/mesh.bin"},{...gltf.buffers[0],uri:"lane-b/mesh.bin"}]};
  await assetInput.setInputFiles([
    {name:"Ambiguous.gltf",mimeType:"model/gltf+json",buffer:Buffer.from(JSON.stringify(ambiguous))},
    {name:"mesh.bin",mimeType:"application/octet-stream",buffer},
  ]);
  await expect(page.getByRole("status")).toContainText("Multiple dependencies use the filename mesh.bin");
  expect((await readProject(page)).assets ?? []).toHaveLength(initialAssetCount);
  await assetInput.setInputFiles([
    { name: "Workshop.gltf", mimeType: "model/gltf+json", buffer: Buffer.from(JSON.stringify(gltf)) },
    { name: "mesh-data.bin", mimeType: "application/octet-stream", buffer },
  ]);
  await expect.poll(async () => (await readSelected(page))?.name).toBe("Workshop");
  const model = await readSelected(page);
  expect(model.components.model).toBeTruthy();
  const changedAsset = doc => doc.assets.find(asset => asset.id === model.components.model);
  await input(page, "Position X", 1.25);
  page.once("dialog", (dialog) => dialog.accept("Linked model"));
  await page.getByRole("button", { name: "Save selection" }).click();
  await page.getByRole("button", { name: "Instantiate Linked model" }).click();
  await expect.poll(async () => (await readSelected(page))?.prefab).toBeTruthy();
  await page.getByRole("button", { name: "Instantiate Linked model" }).click();
  await expect.poll(async () => (await readProject(page)).scenes[1].entities.length).toBe(3);
  await page.getByRole("button", { name: "Edit source", exact: true }).click();
  await expect.poll(async () => (await readSelected(page))?.name).toBe("Workshop");
  await expect(page.getByRole("button", {name:"Back to scene"})).toBeVisible();
  await input(page, "Position Y", 0.75);
  await expect.poll(async () => (await readSelected(page)).transform.position[1]).toBe(0.75);
  await page.getByRole("button", { name: "Back to scene" }).click();
  await expect.poll(async () => (await readState(page)).scene).toBe((await readProject(page)).scenes[1].id);
  // Reveal dependencies in a different authoring scope and atomically refresh
  // the same model from a *different* source. No existing entities are removed.
  await page.getByRole("button", { name:"Assets",exact:true }).click();
  const usesButton = page.getByRole("button", { name:"Show uses of Workshop" });
  await expect(usesButton).toHaveText("2 direct uses");
  await expect(page.getByRole("button", { name:"Delete model Workshop" })).toBeDisabled();
  await usesButton.click();
  await page.getByRole("button", {name:"Prefab · Linked model / Workshop"}).click();
  await expect(page.getByRole("button", { name:"Back to scene" })).toBeVisible();
  await expect(page.getByLabel("Position Y", {exact:true})).toHaveValue("0.75");
  const before = await readProject(page);
  async function replaceWith(files) {
    const chooser = page.waitForEvent("filechooser");
    await page.getByRole("button", {name:"Reimport model Workshop"}).click();
    await (await chooser).setFiles(files);
  }
  await replaceWith({name:"Broken.glb",mimeType:"model/gltf-binary",buffer:Buffer.from("not a model")});
  await expect(page.getByRole("status")).toHaveClass(/error/);
  expect(await readProject(page)).toEqual(before);
  const replacement = { ...gltf, asset:{...gltf.asset, generator:"Aurora reimport fixture"} };
  replacement.materials[0].pbrMetallicRoughness.baseColorFactor = [0.82,0.34,0.11,1];
  await replaceWith([
    {name:"Different name.gltf",mimeType:"model/gltf+json",buffer:Buffer.from(JSON.stringify(replacement))},
    {name:"mesh-data.bin",mimeType:"application/octet-stream",buffer},
  ]);
  await expect.poll(async () => changedAsset(await readProject(page)).data).not.toBe(changedAsset(before).data);
  const after = await readProject(page);
  expect(after.scenes).toEqual(before.scenes);
  expect(after.prefabs).toEqual(before.prefabs);
  expect(after.assets).toHaveLength(initialAssetCount + 1);
  expect(changedAsset(after)).toMatchObject({id:model.components.model,name:"Workshop"});
  await page.getByRole("button", {name:"Undo",exact:true}).click();
  await expect.poll(async () => changedAsset(await readProject(page)).data).toBe(changedAsset(before).data);
  await page.getByRole("button", {name:"Redo",exact:true}).click();
  await expect.poll(async () => changedAsset(await readProject(page)).data).toBe(changedAsset(after).data);
  await page.screenshot({path:testInfo.outputPath("asset-usage-inspector.png")});
  await page.getByRole("button", {name:"Scene · Exported scene / Workshop"}).click();
  await expect.poll(async () => (await readSelected(page))?.id).toBe(model.id);
  await page.getByRole("checkbox", { name: /Ray shadows/ }).check();
  await expect.poll(async () => (await readState(page)).ray_shadows_active).toBe(true);
  await page.getByRole("button",{name:"Profiler",exact:true}).click();
  if (!(await readProject(page)).spatial_antialiasing) await page.getByRole("button",{name:/Spatial AA:/}).click();
  await expect.poll(async ()=>(await readState(page)).spatial_antialiasing_active).toBe(true);
  await page.getByRole("button", { name: "Set startup" }).click();
  const startup = (await readProject(page)).scenes[1];
  await expect.poll(async () => (await readProject(page)).startup).toBe(startup.id);
  await page.locator(".scene-list").getByRole("button", { name: "Signal Station", exact: true }).click();
  await expect.poll(async () => (await readState(page)).scene).not.toBe(startup.id);

  const zip = testInfo.outputPath("web.zip");
  await download(page, /Standalone WebGPU/, zip);
  const web = testInfo.outputPath("web");
  await mkdir(web, { recursive: true });
  await exec("unzip", ["-q", zip, "-d", web]);
  const staticServer = createServer(async (request, response) => {
    const name = new URL(request.url, "http://test").pathname.split("/").at(-1) || "index.html";
    try {
      const bytes = await readFile(join(web, name));
      const type = name.endsWith(".wasm") ? "application/wasm" : name.endsWith(".js") ? "text/javascript" : name.endsWith(".json") ? "application/json" : "text/html";
      response.writeHead(200, { "Content-Type": type }).end(bytes);
    } catch { response.writeHead(404).end(); }
  });
  const port = await listen(staticServer);
  try {
    const fourK = process.env.AURORA_HARDWARE === "1";
    const context = await browser.newContext({
      viewport: fourK ? { width: 1920, height: 1080 } : { width: 1000, height: 630 },
      deviceScaleFactor: fourK ? 2 : 1,
    });
    try {
      const exported = await context.newPage();
      await exported.goto(`http://127.0.0.1:${port}/nested/`);
      const state = () => exported.evaluate(() => JSON.parse(window.auroraState?.() || "null"));
      const diagnostics = () => exported.evaluate(() => JSON.parse(window.auroraDiagnostics?.() || "null"));
      await expect.poll(async () => (await state())?.scene, { timeout: 20000 }).toBe(startup.id);
      await expect(exported.getByRole("status")).toContainText("Right-drag");
      const resolution = fourK ? [3840, 2160] : [1000, 630];
      await expect.poll(async () => (await state())?.surface).toEqual(resolution);
      await expect.poll(async () => (await state())?.rendered).toEqual(resolution);
      await expect.poll(async () => (await state())?.ray_shadows_active).toBe(true);
      await expect.poll(async () => (await diagnostics())?.mesh_draw_calls).toBe(3);
      await expect.poll(async () => (await diagnostics())?.shadow_draw_calls).toBe(0);
      await expect.poll(async () => (await diagnostics())?.spatial_aa_active).toBe(true);
      const packed = JSON.parse(await readFile(join(web, "scene.json"), "utf8"));
      expect(packed.assets).toEqual(after.assets);
      expect(packed.spatial_antialiasing).toBe(true);
      expect(packed.scenes[1].entities[0].transform.position[0]).toBe(1.25);
      expect(packed.scenes[1].entities.filter((item) => item.prefab).length).toBe(2);
      expect(packed.prefabs.find((item) => item.name === "Linked model").entities[0].transform.position[1]).toBe(0.75);

      async function sample(label) {
        const report = await exported.evaluate(async (mode) => {
          const adapter = await navigator.gpu.requestAdapter();
          const info = adapter.info;
          const samples = [];
          let last = 0;
          for (let i = 0; i < 42; i++) {
            await new Promise(requestAnimationFrame);
            const data = JSON.parse(window.auroraDiagnostics());
            if (i >= 6 && data.frame !== last) samples.push(data.frame_ms);
            last = data.frame;
          }
          samples.sort((a, b) => a - b);
          const stats = JSON.parse(window.auroraDiagnostics());
          return { mode, samples: samples.length, p50: samples[Math.ceil(samples.length * .50) - 1],
            p95: samples[Math.ceil(samples.length * .95) - 1], adapter: info.vendor,
            architecture: info.architecture, description:info.description, stats, ...JSON.parse(window.auroraState()) };
        }, label);
        expect(report.samples).toBeGreaterThan(8);
        if (fourK) expect(`${report.adapter} ${report.architecture} ${report.description}`).not.toMatch(/swiftshader|llvmpipe|software/i);
        const summary = JSON.stringify(report, null, 2);
        await writeFile(testInfo.outputPath(label.replaceAll(" ", "-") + ".json"), summary);
        await testInfo.attach(label, { body: summary, contentType: "application/json" });
      }
      await sample("full-scale ray shadows");
      // Exclude the bottom status text. Check that real scene geometry reached
      // the framebuffer, rather than accepting a healthy draw counter on black.
      const pixels = PNG.sync.read(await exported.screenshot({path:testInfo.outputPath("export-full-resolution.png")}));
      expect([pixels.width,pixels.height]).toEqual(resolution);
      const colors = new Set();
      let highlights = 0;
      for (let y=10; y<pixels.height*0.85; y+=8) for (let x=10; x<pixels.width-10; x+=8) {
        const i=4*(x+y*pixels.width);
        const [r,g,b]=pixels.data.subarray(i,i+3);
        colors.add(((r >>> 4)<<8) | ((g >>> 4)<<4) | (b >>> 4));
        if (Math.max(r,g,b)>80) highlights++;
      }
      expect(colors.size).toBeGreaterThan(12);
      expect(highlights).toBeGreaterThan(12);
      await exported.evaluate((project) => window.auroraGame("load", JSON.stringify(JSON.stringify(project))), {
        ...packed, ray_traced_shadows: false, render_scale: 1,
      });
      await expect.poll(async () => (await state())?.ray_shadows_active).toBe(false);
      // Resolution may drop to hold the frame rate, but never by more than half.
      await expect.poll(async () => ((await state())?.rendered ?? [0]).every((n, i) => n >= resolution[i] / 2 && n <= resolution[i])).toBe(true);
      await expect.poll(async () => (await diagnostics())?.shadow_cache_hit).toBe(true);
      await expect.poll(async () => (await diagnostics())?.shadow_draw_calls).toBe(0);
      await expect.poll(async () => (await diagnostics())?.object_uniform_uploads).toBe(0);
      await sample("full-scale raster shadows");
      await exported.evaluate((project) => window.auroraGame("load", JSON.stringify(JSON.stringify(project))), {
        ...packed, ray_traced_shadows: false, render_scale: 0.5,
      });
      await expect.poll(async () => ((await state())?.rendered ?? [0]).every((n, i) => n >= resolution[i] / 4 && n <= resolution[i] / 2)).toBe(true);
      await expect.poll(async () => (await diagnostics())?.shadow_cache_hit).toBe(true);
      await expect.poll(async () => (await diagnostics())?.object_uniform_uploads).toBe(0);
      await sample("half-scale raster shadows");
    } finally {
      await context.close();
    }
  } finally { staticServer.close(); }

  const nativeZip = testInfo.outputPath("native.zip");
  await download(page, /Native application/, nativeZip);
  const native = testInfo.outputPath("native");
  await mkdir(native, { recursive: true });
  await exec("unzip", ["-q", nativeZip, "-d", native]);
  const app = join(native, "Aurora Scene.app");
  const executable = process.platform === "darwin" ? join(app, "Contents", "MacOS", "aurora-scene") : join(native, process.platform === "win32" ? "aurora-scene.exe" : "aurora-scene");
  if (process.platform === "darwin") await exec("codesign", ["--verify", "--strict", app]);
  const source = process.platform === "darwin" ? join(app, "Contents", "Resources", "scene.json") : join(native, "scene.json");
  const result = await exec(executable, ["--verify", source]);
  expect(JSON.parse(result.stdout).startup).toBe(startup.id);
  await launchAndCheck(executable, startup);
});

test("editor tour and audit reveal the playable sample's player without editing the project", async ({ page }) => {
  await ready(page);
  const menu = page.locator(".project-button");
  await menu.click();
  await page.getByRole("button", { name: "Editor tour…" }).click();
  await page.getByRole("button", { name: /Measure performance/ }).click();
  await expect(page.getByRole("button", { name: "Capture 120 frames" })).toBeVisible();
  await menu.click();
  page.once("dialog", dialog => dialog.accept());
  await page.getByRole("button", { name: "Open playable sample" }).click();
  await expect(menu).toContainText("Lost Beacon");
  const before = await readProject(page);
  await menu.click();
  await page.getByRole("button", { name: "Project audit…" }).click();
  const audit = page.getByRole("dialog", { name: "Project audit" });
  await expect(audit).toContainText("1 player");
  await audit.getByRole("button", { name: "Inspect player" }).click();
  await expect.poll(async () => (await readSelected(page))?.name).toBe("Explorer");
  expect(await readProject(page)).toEqual(before);
});

test("find an object from the viewport and configure a seeded playtest", async ({ page }) => {
  await ready(page);
  await page.locator(".project-button").click();
  page.once("dialog", dialog => dialog.accept());
  await page.getByRole("button", {name: "Open playable sample"}).click();
  await expect(page.locator(".project-button")).toContainText("Lost Beacon");
  const revision = (await readState(page)).revision;
  const canvas = page.frameLocator("iframe").locator("canvas");
  await canvas.press("Control+k");
  const input = page.getByRole("combobox", { name: "Find object" });
  await expect(input).toBeFocused();
  await input.fill("no match exists");
  await expect(page.getByText(/No matches\. Try/)).toBeVisible();
  await input.fill("beacon goal");
  await input.press("Enter");
  await expect.poll(async () => (await readSelected(page))?.name).toBe("Finish");
  await expect(canvas).toBeFocused();
  await page.getByRole("button", { name: "Playtest", exact: true }).click();
  const seed = page.getByRole("spinbutton", { name: "Seed", exact: true });
  await seed.fill("0");
  const run = page.getByRole("button", { name: "Run bots" });
  await expect(run).toBeDisabled();
  await seed.fill("3");
  await page.getByRole("button", { name: "Next seed" }).click();
  await expect(seed).toHaveValue("4");
  await run.click();
  await expect.poll(async () => (await readState(page)).bots?.seed).toBe(4);
  await page.locator(".playtest").getByRole("button", {name: "Stop", exact: true}).click();
  await expect.poll(async () => (await readState(page)).bots).toBeNull();
  expect((await readState(page)).revision).toBe(revision);
});

test("grid preview creates a layout in one undo step", async ({page}) => {
  await ready(page);
  const before = await readProject(page);
  const original = await readSelected(page);
  await page.getByRole("button", {name:"Arrange objects…"}).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Layout", {exact:true}).selectOption({label:"Grid"});
  await expect(dialog.locator(".placement-preview circle")).toHaveCount(11);
  const create = dialog.getByRole("button", {name:"Create copies"});
  await dialog.getByLabel("Columns").fill("0");
  await expect(create).toBeDisabled();
  await dialog.getByLabel("Columns").fill("4");
  await create.click();
  await expect.poll(async () => (await readSelected(page)).id).not.toBe(original.id);
  const [x,y,z] = original.transform.position;
  expect((await readSelected(page)).transform.position).toEqual([Math.fround(x+6),y,Math.fround(z+4)]);
  await page.getByRole("button", {name:"Undo",exact:true}).click();
  await expect.poll(() => readProject(page)).toEqual(before);
});

test("Material Studio previews, excludes one coin and restores the group in one Undo", async ({page}) => {
  await ready(page);
  await page.locator(".project-button").click();
  page.once("dialog", dialog => dialog.accept());
  await page.getByRole("button", {name:"Open playable sample"}).click();
  await expect(page.locator(".project-button")).toContainText("Lost Beacon");
  await page.frameLocator("iframe").locator("canvas").press("Control+k");
  const search = page.getByRole("combobox", {name:"Find object"});
  await search.fill("#10");
  await search.press("Enter");
  await expect.poll(async () => (await readSelected(page))?.id).toBe(10);
  const before = await readProject(page);
  const open = page.getByRole("button", {name:"Material Studio…"});
  await open.click();
  const studio = page.getByRole("dialog", {name:"Material Studio"});
  const choose = studio.getByLabel("Load material");
  await choose.selectOption({label:"Glacier"});
  await expect(studio).toContainText("Draft · #47DFFF");
  await page.keyboard.press("Escape");
  await expect(studio).toBeHidden();
  expect(await readProject(page)).toEqual(before);
  await open.click();
  await choose.selectOption({label:"Glacier"});
  await studio.getByLabel("Targets").selectOption("matches");
  await studio.getByLabel("Coin · #55").uncheck();
  await expect(studio).toContainText("5 to update");
  await studio.getByRole("button", {name:"Apply material"}).click();
  await expect.poll(async () => (await readSelected(page)).components.mesh.emission).toBe(2);
  const coins = project => project.scenes[0].entities.filter(e=>e.name==="Coin");
  expect(coins(await readProject(page)).map(e=>e.components.mesh.emission)).toEqual([2,2,2,2,2,.6]);
  await page.getByRole("button", {name:"Undo",exact:true}).click();
  await expect.poll(() => readProject(page)).toEqual(before);
});

test("camera track previews without changing the document and sequences in one Undo", async ({page}) => {
  await ready(page);
  const canvas = page.frameLocator("iframe").locator("canvas");
  await canvas.press("Control+k");
  const search = page.getByRole("combobox",{name:"Find object"});
  await search.fill("#27");
  await search.press("Enter");
  await expect.poll(async () => (await readSelected(page))?.id).toBe(27);
  await page.getByRole("button",{name:"Duplicate subtree"}).click();
  const sequence = page.getByRole("button",{name:"Sequence all 2 cameras"});
  await expect(sequence).toBeEnabled();
  const before = await readProject(page);
  await sequence.click();
  const scrub = page.getByRole("slider",{name:"Preview time"});
  await expect(scrub).toBeVisible();
  const revision = (await readState(page)).revision;
  await scrub.press("Shift+ArrowRight");
  await expect.poll(async () => (await readState(page)).shot_preview).toBe(1);
  await scrub.evaluate(slider => {
    for (let i = 0; i < 2; i++) {
      slider.dispatchEvent(new KeyboardEvent("keydown", {key:"ArrowLeft", bubbles:true, cancelable:true}));
    }
  });
  await expect.poll(async () => (await readState(page)).shot_preview).toBeCloseTo(.8);
  await scrub.press("End");
  await expect.poll(async () => (await readState(page)).shot_preview).toBe(4);
  await scrub.press("Home");
  await expect.poll(async () => (await readState(page)).shot_preview).toBe(0);
  await page.getByRole("button",{name:"Exit preview",exact:true}).click();
  await expect.poll(async () => (await readState(page)).shot_preview).toBeNull();
  expect((await readState(page)).revision).toBe(revision);
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect.poll(()=>readProject(page)).toEqual(before);
});

test("authored intro freezes gameplay, supports skip and restart, and never changes the saved scene", async ({page}) => {
  await ready(page);
  const menu = page.locator(".project-button");
  await menu.click();
  page.once("dialog", dialog => dialog.accept());
  await page.getByRole("button", {name:"Open playable sample"}).click();
  await expect(menu).toContainText("Lost Beacon");
  const project = await readProject(page);
  const camera = project.scenes[0].entities.find(entity => entity.components.camera);
  const canvas = page.frameLocator("iframe").locator("canvas");
  await canvas.press("Control+k");
  const search = page.getByRole("combobox",{name:"Find object"});
  await search.fill(`#${camera.id}`);
  await search.press("Enter");
  await expect.poll(async () => (await readSelected(page))?.id).toBe(camera.id);
  await page.getByRole("button",{name:"Add camera cue",exact:true}).click();
  await expect.poll(async () => (await readSelected(page)).components.camera.shot?.at).toBe(0);
  await page.locator(".scene-row").first().click();
  const toggle = page.getByRole("checkbox",{name:"Play camera track first"});
  await expect(toggle).toBeEnabled();
  await toggle.check();
  await input(page,"Intro duration (seconds)",12);
  await expect.poll(async () => (await readProject(page)).scenes[0].intro_seconds).toBe(12);
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect.poll(async () => (await readProject(page)).scenes[0].intro_seconds).toBe(2);
  await page.getByRole("button",{name:"Redo",exact:true}).click();
  await expect.poll(async () => (await readProject(page)).scenes[0].intro_seconds).toBe(12);
  const before = await readProject(page);
  await page.getByRole("button",{name:"Play",exact:true}).click();
  await expect.poll(async () => Boolean((await readState(page)).play?.intro)).toBe(true);
  const initial = (await readState(page)).play.player.position;
  await canvas.focus();
  await page.keyboard.down("w");
  await page.keyboard.down("Space");
  await expect.poll(async () => (await readState(page)).play.intro?.remaining).toBeLessThan(11.5);
  await page.keyboard.up("w");
  await page.keyboard.up("Space");
  expect((await readState(page)).play.seconds).toBe(0);
  expect((await readState(page)).play.player.position).toEqual(initial);
  await canvas.press("Enter");
  await expect.poll(async () => (await readState(page)).play?.intro).toBeNull();
  await expect.poll(async () => (await readState(page)).play?.intro_handoff).toBe(false);
  // The player's world can now simulate, and actual input changes horizontal position.
  await canvas.focus();
  await page.keyboard.down("w");
  await expect.poll(async () => (await readState(page)).play.player.position[2]).not.toBeCloseTo(initial[2],3);
  await page.keyboard.up("w");
  await canvas.press("r");
  await expect.poll(async () => Boolean((await readState(page)).play?.intro)).toBe(true);
  expect((await readState(page)).play.seconds).toBe(0);
  await page.getByRole("button",{name:"Stop",exact:true}).click();
  await expect.poll(()=>readProject(page)).toEqual(before);
  await input(page,"Intro duration (seconds)",0.5);
  await expect.poll(async () => (await readProject(page)).scenes[0].intro_seconds).toBe(0.5);
  await page.getByRole("button",{name:"Play",exact:true}).click();
  await expect.poll(async () => (await readState(page)).play?.seconds ?? 0).toBeGreaterThan(0.1);
  expect((await readState(page)).play.intro).toBeNull();
});

test("adaptive detail is reversible and profiler reports captured geometry", async ({page}, testInfo) => {
  await ready(page);
  await page.getByRole("button",{name:"Profiler",exact:true}).click();
  const toggle = page.getByRole("checkbox",{name:"Adaptive detail"});
  await expect(toggle).not.toBeChecked();
  await toggle.check();
  await expect.poll(async () => (await readProject(page)).adaptive_detail).toBe(true);
  await page.getByRole("button",{name:"Capture 120 frames"}).click();
  await expect(toggle).toBeDisabled();
  await expect(page.getByText("Capture complete.",{exact:true})).toBeVisible({timeout:16000});
  await expect(toggle).toBeEnabled();
  await expect(page.locator(".geometry-report")).toContainText("Adaptive");
  await expect(page.getByLabel("Local lights and animation")).toContainText("16 slots");
  const saved = page.waitForEvent("download");
  await page.getByRole("button",{name:"Save JSON",exact:true}).click();
  const path = testInfo.outputPath("matched-profile.json");
  await (await saved).saveAs(path);
  const report = JSON.parse(await readFile(path,"utf8")).current;
  expect(report.samples).toBe(120);
  expect(report.frames.every(row => Object.hasOwn(row,"gpu_frame") && Object.hasOwn(row,"gpu_timestamp_supported"))).toBe(true);
  const gpu = report.summary.gpu;
  expect(gpu.observedFrames).toBe(120);
  if (gpu.supported) expect(gpu.matchedFrames).toBeGreaterThan(0);
  else expect(gpu.matchedFrames).toBe(0);
  expect(new Set(gpu.matches.map(match=>match.frame)).size).toBe(gpu.matchedFrames);
  for (const match of gpu.matches) {
    const origin = report.frames.find(row=>row.frame===match.frame);
    expect(origin).toBeTruthy();
    expect(origin.gpu_sample_submitted).toBe(true);
    expect(match.cpu.frame_ms).toBe(origin.frame_ms);
    expect(report.frames.some(row=>row.gpu_frame===match.frame && row.frame>match.frame)).toBe(true);
  }

  await page.getByRole("button",{name:"Set baseline"}).click();
  await page.getByRole("button",{name:"Restore baseline camera"}).click();
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect(toggle).not.toBeChecked();
});

test("character clip preview preserves the document and run assignment supports undo", async ({ page }) => {
  await ready(page);
  const menu = page.locator(".project-button");
  await menu.click();
  page.once("dialog", dialog => dialog.accept());
  await page.getByRole("button", { name: "Open playable sample" }).click();
  await expect(menu).toContainText("Lost Beacon");
  await menu.click();
  await page.getByRole("button", { name: "Project audit…" }).click();
  await page.getByRole("button", { name: "Inspect player" }).click();
  const before = await readProject(page);
  const revision = (await readState(page)).revision;
  await page.getByLabel("Preview clip", { exact: true }).selectOption({ label: "Run · 0.62 s" });
  await page.getByRole("button", { name: "Advance 1/30 second" }).click();
  await expect.poll(async () => (await readState(page)).clip_preview?.[2]).toBeCloseTo(1/30);
  // Queue two steps before the next viewport poll can acknowledge the first.
  await page.getByRole("button", { name: "Advance 1/30 second" }).evaluate(async button => {
    button.click();
    await Promise.resolve();
    button.click();
  });
  await expect.poll(async () => (await readState(page)).clip_preview?.[2]).toBeCloseTo(3/30);
  await expect.poll(async () => (await readState(page)).poses.reused).toBeGreaterThan(0);
  await page.getByRole("button", { name: "Play clip" }).click();
  await expect.poll(async () => (await readState(page)).clip_preview?.[2]).toBeCloseTo(.62);
  await page.getByRole("button", { name: "Exit clip preview" }).click();
  await expect.poll(async () => (await readState(page)).clip_preview).toBeNull();
  expect((await readState(page)).revision).toBe(revision);
  expect(await readProject(page)).toEqual(before);
  await page.getByLabel("Run clip", { exact: true }).selectOption("Run");
  await expect.poll(async () => (await readSelected(page)).components.animator.run).toBe("Run");
  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await expect.poll(() => readProject(page)).toEqual(before);
});

test("prop library places a grouped light, restores it on redo and preserves the original scene", async ({page}) => {
  await ready(page);
  const before = await readProject(page);
  await page.getByRole("button",{name:"Assets",exact:true}).click();
  await page.getByRole("button",{name:/Prop library/}).click();
  const library = page.getByRole("dialog",{name:"Prop library"});
  await expect(library.getByRole("button",{name:/^Place /})).toHaveCount(52);
  const namesFit = await library.locator(".prop-grid button").evaluateAll(buttons=>
    buttons.every(button=>button.scrollHeight <= button.clientHeight+1));
  expect(namesFit).toBe(true);
  await library.getByLabel("Prop category").selectOption("Sets");
  await expect(library.getByRole("button",{name:/^Place /})).toHaveCount(10);
  await library.getByLabel("Search props").fill("no such prop");
  await library.getByRole("button",{name:"Clear search and filters"}).click();
  await library.getByLabel("Search props").fill("harbor");
  await library.getByRole("button",{name:"Place Harbor lamp"}).click();
  await expect.poll(async () => (await readSelected(page))?.name).toBe("Harbor lamp");
  const lamp = await readSelected(page);
  const placed = await readProject(page);
  const parts = placed.scenes.flatMap(s=>s.entities).filter(e=>e.parent===lamp.id);
  expect(parts).toHaveLength(11);
  expect(parts.find(e=>e.name==="Trim")?.components.mesh.shape).toBe("cylinder");
  expect(parts.filter(e=>e.components.point_light)).toHaveLength(1);
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect.poll(()=>readProject(page)).toEqual(before);
  await page.getByRole("button",{name:"Redo",exact:true}).click();
  await expect.poll(()=>readProject(page)).toEqual(placed);
});

test("a filtered prop set places editable subgroups in one Undo", async ({page})=>{
  await ready(page);
  const before = await readProject(page);
  await page.getByRole("button",{name:"Assets",exact:true}).click();
  await page.getByRole("button",{name:/Prop library/}).click();
  const library = page.getByRole("dialog",{name:"Prop library"});
  await library.getByLabel("Prop category").selectOption("Sets");
  const search = library.getByLabel("Search props");
  await search.fill("fire pit");
  await expect(library.getByRole("status")).toContainText("Enter to place");
  await search.press("Enter");
  await expect.poll(async () => (await readSelected(page))?.name).toBe("Forest camp");
  const root = await readSelected(page);
  const entities = (await readProject(page)).scenes.flatMap(s=>s.entities);
  const members = entities.filter(e=>e.parent===root.id);
  expect(members).toHaveLength(6);
  const fire = members.find(e=>e.name==="Fire pit");
  expect(entities.some(e=>e.parent===fire.id && e.components.particles?.look==="fire")).toBe(true);
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect.poll(()=>readProject(page)).toEqual(before);
});

test("realistic props import offline, reuse their model and undo independently", async ({page})=>{
  await ready(page);
  const before = await readProject(page);
  // First placement should follow the live orbit target even before the model exists.
  const viewport = await page.frameLocator("iframe").locator("canvas").boundingBox();
  const x = viewport.x + viewport.width * .7, y = viewport.y + viewport.height * .4;
  await page.mouse.move(x,y);
  await page.mouse.down({button:"middle"});
  await page.mouse.move(x+145,y+76,{steps:8});
  await page.mouse.up({button:"middle"});
  const grid = value=>Math.round(value*2)/2;
  await expect.poll(async ()=>(await readState(page)).view_target.some((v,i)=>i!==1 && grid(v)!==0)).toBe(true);
  const [px,,pz] = (await readState(page)).view_target;
  const positions = [];
  await page.getByRole("button",{name:"Assets",exact:true}).click();
  const library = page.getByRole("dialog",{name:"Prop library"});
  for (let copy=1;copy<=2;copy++) {
    await page.getByRole("button",{name:/Prop library/}).click();
    const style=library.getByRole("button",{name:"Realistic"});
    if (copy===1) await style.click();
    await expect(style).toHaveAttribute("aria-pressed","true");
    await expect(library.locator("img")).toHaveCount(8);
    const search=library.getByLabel("Search props");
    await search.fill("fruit");
    await search.press("ArrowDown");
    const tile=library.getByRole("button",{name:"Place Red apple"});
    await expect(tile).toBeFocused();
    await tile.press("Enter");
    await expect.poll(async ()=>(await readProject(page)).scenes[0].entities.length).toBe(before.scenes[0].entities.length+copy);
    const doc = await readProject(page);
    expect(doc.assets).toHaveLength(before.assets.length+1);
    const apple = await readSelected(page);
    expect(apple.components.model).toBe(doc.assets.at(-1).id);
    expect(apple.transform.position.slice(1)).toEqual([0,grid(pz)]);
    expect(apple.transform.position[0]).toBeGreaterThanOrEqual(grid(px));
    positions.push(apple.transform.position);
  }
  expect(positions[1][0]-positions[0][0]).toBeCloseTo(3.2);
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect.poll(async ()=>(await readProject(page)).scenes[0].entities.length).toBe(before.scenes[0].entities.length+1);
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect.poll(()=>readProject(page)).toEqual(before);
});

test("Workshop handles missing models and loads original props on a phone", async ({page})=>{
  await ready(page);
  await page.getByRole("button",{name:"Assets",exact:true}).click();
  await page.getByRole("button",{name:/Prop library/}).click();
  await page.setViewportSize({width:390,height:844});
  const library=page.getByRole("dialog",{name:"Prop library"});
  await library.getByRole("button",{name:"Workshop"}).click();
  await expect(library.locator("img")).toHaveCount(19);
  await expect.poll(()=>library.locator("img").evaluateAll(images=>images.every(img=>img.naturalWidth>0))).toBe(true);
  expect(await library.evaluate(d=>d.scrollWidth<=d.clientWidth)).toBe(true);
  const before=(await readState(page)).revision;
  await page.route("**/workshop/signal-lantern.glb",route=>route.fulfill({status:404}),{times:1});
  const lamp=library.getByRole("button",{name:"Place Signal lantern"});
  await lamp.click();
  await expect(library.getByRole("alert")).toContainText("Model unavailable");
  expect((await readState(page)).revision).toBe(before);
  await lamp.click();
  await expect.poll(async ()=>(await readSelected(page))?.name).toBe("Signal lantern");
});

test("prop search spans styles and slow model placement is scoped to its scene", async ({page})=>{
  await ready(page);
  const initial = (await readProject(page)).scenes[0].id;
  page.once("dialog",dialog=>dialog.accept("Other scene"));
  await page.getByRole("button",{name:"Add scene",exact:true}).click();
  await expect.poll(async ()=>(await readProject(page)).scenes.length).toBe(2);
  const before = await readProject(page);
  const other = before.scenes.find(scene=>scene.id!==initial).id;
  await expect.poll(async ()=>(await readState(page)).scene).toBe(other);
  await page.getByRole("button",{name:"Assets",exact:true}).click();
  await page.getByRole("button",{name:/Prop library/}).click();
  const library = page.getByRole("dialog",{name:"Prop library"});
  const search = library.getByLabel("Search props");
  await search.fill("pressure");
  await library.getByRole("button",{name:"Workshop"}).click();
  await expect(search).toHaveValue("pressure");
  await expect(library.getByRole("status")).toContainText("Enter to place");
  const canvas = page.frameLocator("iframe").locator("canvas");
  await page.route("**/workshop/pressure-gauge.glb",async route=>{
    const response = await route.fetch();
    await canvas.evaluate((_,id)=>window.auroraGame("scene",JSON.stringify(id)),initial);
    await expect.poll(async ()=>(await readState(page)).scene).toBe(initial);
    await route.fulfill({response});
  },{times:1});
  await search.press("Enter");
  await expect(library.getByRole("alert")).toContainText("The scene changed");
  expect(await readProject(page)).toEqual(before);
  await search.press("Enter");
  await expect.poll(async ()=>(await readSelected(page))?.name).toBe("Pressure gauge");
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect.poll(()=>readProject(page)).toEqual(before);
});

test("a message zone shows authored instructions in play without changing the project",async ({page},info)=>{
  await ready(page);
  const add = async name => {
    await page.getByRole("button",{name:"Add object",exact:true}).click();
    await page.locator(".object-menu").getByRole("button",{name,exact:true}).click();
    await expect.poll(async ()=>(await readSelected(page))?.name).toBe(name);
  };
  await add("Player");
  const player = await readSelected(page);
  await add("Message zone");
  await input(page,"Position X",player.transform.position[0]);
  await input(page,"Position Z",player.transform.position[2]);
  const text = "Follow the pier lights to the lookout, then wait beside the bell buoy.";
  const field=page.getByLabel("Text",{exact:true});
  await field.fill(text);
  await field.dispatchEvent("keydown",{key:"Enter",isComposing:true,bubbles:true});
  await expect(field).toBeFocused();
  expect((await readSelected(page)).components.rules[0].do[0].text).not.toBe(text);
  await field.press("Enter");
  await expect.poll(async ()=>(await readSelected(page))?.components.rules[0].do[0].text).toBe(text);
  const before=await readProject(page);
  await page.setViewportSize({width:390,height:780});
  await page.getByRole("button",{name:"Play",exact:true}).click();
  await expect.poll(async ()=>(await readState(page)).play?.message).toBe(text);
  await page.frameLocator("iframe").locator("canvas").screenshot({path:info.outputPath("message.png")});
  expect(await readProject(page)).toEqual(before);
});

test("playtest shows live phases and retains a downloadable transcript after stopping", async ({page},info)=>{
  await ready(page);
  const entity=(id,name,position,scale,components)=>({id,name,transform:{position,rotation:[0,0,0],scale},components});
  const scenario = {
    version:2,name:"Message Lab",startup:1,next_id:6,prefabs:[],assets:[],sounds:[],
    scenes:[{id:1,name:"Field test",entities:[
      entity(2,"Ground",[0,-.5,0],[16,1,16],{mesh:{shape:"cube",color:[.32,.4,.47],roughness:.75,metallic:0,emission:0}}),
      entity(3,"Player",[0,.92,0],[1,1,1],{player:{}}),
      entity(4,"Instructions",[0,1,0],[2,2,1],{
        rules:[{when:{event:"enter"},once:true,do:[{action:"message",text:"Follow the road."}]}],
      }),
      entity(5,"Finish",[0,1,-2.4],[2,2,1],{trigger:{action:"goal",message:"You reached the station."}}),
    ]}],
  };
  await page.getByLabel("Open Aurora project file").setInputFiles({
    name:"message-lab.aurora.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(scenario)),
  });
  await expect.poll(async ()=>(await readProject(page)).name).toBe("Message Lab");
  const before = await readProject(page);
  await page.getByRole("button",{name:"Playtest",exact:true}).click();
  const history = page.getByRole("region",{name:"On-screen messages"});
  await expect(history).toContainText("Start Play");
  await page.getByRole("button",{name:"Play",exact:true}).click();
  await expect(history.getByText("Follow the road.")).toBeVisible();
  await expect(page.getByRole("group",{name:"Gizmo"})).toHaveCount(0);
  const canvas=page.frameLocator("iframe").locator("canvas");
  await canvas.press("p");
  await expect(page.locator(".viewport-hint")).toContainText("Paused");
  await canvas.press("p");
  await expect(page.locator(".viewport-hint")).toContainText("WASD");
  await canvas.evaluate(()=>window.auroraGame("drive",JSON.stringify([{walk:[0,1],seconds:1.2}])));
  await expect(page.locator(".viewport-hint")).toContainText("Run finished");
  await expect(history.getByText("You reached the station.")).toBeVisible();
  await expect(history.locator("li")).toHaveCount(2);
  await page.screenshot({path:info.outputPath("playtest-transcript.png")});
  // Stop from editor chrome, where the iframe cannot receive the Escape key.
  await page.getByRole("button",{name:"Save messages",exact:true}).focus();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("button",{name:"Play",exact:true})).toBeVisible();
  await expect(page.getByRole("group",{name:"Gizmo"})).toBeVisible();
  await expect(history.locator("li")).toHaveCount(2);
  const transcript = info.outputPath("messages.json");
  await downloadFromButton();
  const rows=JSON.parse(await readFile(transcript,"utf8"));
  expect(rows.map(({sceneName,kind,text})=>[sceneName,kind,text])).toEqual([
    ["Field test","Message","Follow the road."],["Field test","Finish","You reached the station."],
  ]);
  expect(await readProject(page)).toEqual(before);
  await page.getByRole("button",{name:"Play",exact:true}).click();
  await expect(history.locator("li")).toHaveCount(1);
  await expect(history.getByText("You reached the station.")).toHaveCount(0);
  async function downloadFromButton() {
    const pending = page.waitForEvent("download");
    await page.getByRole("button",{name:"Save messages",exact:true}).click();
    await (await pending).saveAs(transcript);
  }
});

test("terrain starters are editable and lake water supports play without editing the document", async ({page},info)=>{
  await ready(page);
  const before = await readProject(page);
  const add = async name=>{
    await page.getByRole("button",{name:"Add object",exact:true}).click();
    await page.locator(".object-menu").getByRole("button",{name,exact:true}).click();
    await expect.poll(async ()=>(await readSelected(page))?.name).toBe(name);
  };
  for (const name of ["Alpine pass","Red rock basin","Mossy lake"]){
    await add(name);
    const terrain = await readSelected(page);
    const ground = Buffer.from(terrain.components.terrain.ground,"base64");
    expect(new Set(ground).size).toBeGreaterThan(1);
    const entities = (await readProject(page)).scenes[0].entities;
    if (name==="Mossy lake"){
      expect(entities.find(e=>e.parent===terrain.id && e.components.mesh?.surface==="water")?.components.mesh.shape).toBe("plane");
      await page.getByRole("button",{name:"Paint",exact:true}).click();
      const select=page.getByLabel("Ground",{exact:true});
      for(const label of ["Gravel","Red clay","Moss","Ice"])await expect(select.locator("option",{hasText:label})).toHaveCount(1);
      await page.locator(".brush-bar button").first().click();
    }
    await page.getByRole("button",{name:"Undo",exact:true}).click();
    await expect.poll(()=>readProject(page)).toEqual(before);
  }
  const entity=(id,name,position,scale,components)=>({id,name,transform:{position,rotation:[0,0,0],scale},components});
  const mesh={shape:"cube",color:[.57,.39,.22],roughness:.7,metallic:0,emission:0};
  const sample = {
    version:2,name:"Swimming Pond",startup:1,next_id:6,prefabs:[],assets:[],sounds:[],
    scenes:[{id:1,name:"Pond",entities:[
      entity(2,"Lake bed",[0,-4.5,0],[36,1,36],{mesh}),
      entity(3,"Player",[0,1.8,0],[1,1,1],{player:{}}),
      entity(4,"Water",[0,0,0],[6,1,6],{mesh:{...mesh,shape:"plane",surface:"water",color:[.07,.43,.5]}}),
      entity(5,"Floating crate",[1.5,2,0],[1,1,1],{mesh,body:{kind:"dynamic"}}),
    ]}],
  };
  await page.getByLabel("Open Aurora project file").setInputFiles({
    name:"pond.aurora.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(sample)),
  });
  await expect.poll(async ()=>(await readProject(page)).name).toBe("Swimming Pond");
  const pond = await readProject(page);
  await page.getByRole("button",{name:"Play",exact:true}).click();
  const canvas=page.frameLocator("iframe").locator("canvas");
  await expect.poll(async ()=>(await readState(page)).play?.swimming).toBe(true);
  await expect(page.locator(".viewport-hint")).toContainText("WASD swim");
  await expect.poll(async ()=>(await readState(page)).play?.player.position[1]).toBeGreaterThan(-.4);
  await canvas.screenshot({path:info.outputPath("swimming.png")});
  await canvas.focus();
  await page.keyboard.down("Space");
  try {
    await expect.poll(async ()=>(await readState(page)).play?.player.position[1]).toBeGreaterThan(.26);
  } finally {
    await page.keyboard.up("Space");
  }
  await canvas.evaluate(()=>window.auroraGame("drive",JSON.stringify([{walk:[0,1],seconds:2}])));
  await expect.poll(async ()=>(await readState(page)).play?.player.position[2]).toBeLessThan(-3.1);
  await expect.poll(async ()=>(await readState(page)).play?.swimming).toBe(false);
  expect(await readProject(page)).toEqual(pond);
});

test("river and waterfall starters place editable sheets, pools, and terrain in one undo step",async ({page})=>{
  await ready(page);
  const before=await readProject(page);
  const add=async name=>{
    await page.getByRole("button",{name:"Add object",exact:true}).click();
    await page.locator(".object-menu").getByRole("button",{name,exact:true}).click();
    await expect.poll(async ()=>(await readSelected(page))?.name).toBe(name);
    const parent=await readSelected(page);
    return {parent,children:(await readProject(page)).scenes[0].entities.filter(e=>e.parent===parent.id)};
  };
  const undo=async ()=>{
    await page.getByRole("button",{name:"Undo",exact:true}).click();
    await expect.poll(()=>readProject(page)).toEqual(before);
  };
  const river=await add("River section");
  expect(river.parent.components.mesh.surface).toBe("river");
  await undo();
  const falls=await add("Waterfall");
  expect(falls.children.map(e=>e.components.mesh?.surface).filter(Boolean)).toEqual(["waterfall","water"]);
  await undo();
  for(const name of ["Willow river","Cascade gorge","Coastal dunes","Granite tarn","Flooded quarry","Salt marsh","Limestone terraces"]){
    const {parent,children}=await add(name);
    expect(parent.components.terrain.resolution).toBe(129);
    expect(children.length).toBeGreaterThan(0);
    await undo();
  }
});

test("waterfall strength is undoable and controls swimmer outflow",async ({page},info)=>{
  await ready(page);
  const entity=(id,name,position,scale,components,rotation=[0,0,0])=>({id,name,
    transform:{position,rotation,scale},components});
  const mesh={shape:"cube",color:[.57,.39,.22],roughness:.7,metallic:0,emission:0};
  const sample={version:2,name:"Plunge pool",startup:1,next_id:6,prefabs:[],assets:[],sounds:[],
    scenes:[{id:1,name:"Pool",entities:[
      entity(2,"Pool bed",[0,-4.5,0],[36,1,36],{mesh}),
      entity(3,"Player",[0,.2,-.9],[1,1,1],{player:{}}),
      entity(4,"Pool",[0,0,0],[14,1,14],{mesh:{...mesh,shape:"plane",surface:"water"}}),
      entity(5,"Falling sheet",[0,3.15,1],[4,1,7],
        {mesh:{...mesh,shape:"plane",surface:"waterfall"}},[-63,0,0]),
    ]}],
  };
  await page.getByLabel("Open Aurora project file").setInputFiles({
    name:"plunge-pool.aurora.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(sample)),
  });
  await expect.poll(async ()=>(await readProject(page)).name).toBe(sample.name);
  await page.getByRole("button",{name:"Play",exact:true}).click();
  await expect(page.locator(".viewport-hint")).toContainText("Strong flow");
  await expect.poll(async ()=>(await readState(page)).play?.player.position[2]).toBeLessThan(-1.5);
  await expect(page.locator(".viewport-hint")).toContainText("WASD swim");
  await page.getByRole("button",{name:"Stop",exact:true}).click();
  await page.locator(".tree").getByRole("button",{name:"Falling sheet",exact:true}).click();
  const strength=page.getByLabel("Waterfall strength (%)",{exact:true});
  await expect(strength).toHaveValue("100");
  await strength.fill("180");
  await strength.press("Enter");
  const savedStrength=async ()=>(await readProject(page)).scenes[0].entities
    .find(item=>item.name==="Falling sheet").components.mesh.waterfall_strength;
  await expect.poll(savedStrength).toBeCloseTo(1.8);
  await page.getByRole("button",{name:"Undo",exact:true}).click();
  await expect(strength).toHaveValue("100");
  await page.getByRole("button",{name:"Redo",exact:true}).click();
  await expect(strength).toHaveValue("180");
  await strength.fill("301");
  await strength.press("Enter");
  await expect(strength).toHaveValue("180");
  await strength.fill("0");
  await strength.press("Enter");
  await expect.poll(savedStrength).toBe(0);
  const download=page.waitForEvent("download");
  await page.locator(".toolbar").getByRole("button",{name:sample.name,exact:true}).click();
  await page.getByRole("button",{name:"Save project"}).click();
  const saved=info.outputPath("fall-disabled.aurora.json");
  await (await download).saveAs(saved);
  const reopened=JSON.parse(await readFile(saved,"utf8"));
  expect(reopened.scenes[0].entities.find(item=>item.name==="Falling sheet").components.mesh.waterfall_strength).toBe(0);
  await page.getByLabel("Open Aurora project file").setInputFiles({
    name:"reopened.aurora.json",mimeType:"application/json",
    buffer:Buffer.from(JSON.stringify({...reopened,name:"Saved plunge pool"})),
  });
  await expect.poll(async ()=>(await readProject(page)).name).toBe("Saved plunge pool");
  await expect.poll(savedStrength).toBe(0);
  await page.getByRole("button",{name:"Play",exact:true}).click();
  await expect.poll(async ()=>(await readState(page)).play?.seconds).toBeGreaterThan(1.2);
  const still=(await readState(page)).play;
  expect(still.swimming).toBe(true);
  expect(still.in_waterfall).toBe(false);
  expect(still.player.position[2]).toBeCloseTo(-.9,1);
});
