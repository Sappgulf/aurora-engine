import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { assetReferences, inspectScene, checkImport } from "./ui/src/audit.mjs";

test("the playable sample has a player and a finish, the display scene needs neither", async () => {
  for (const file of ["playground", "signal-station"]) {
    const project = JSON.parse(await readFile(new URL(`./player/${file}.json`, import.meta.url)));
    const scene = project.scenes.find(item => item.id === project.startup);
    const report = inspectScene(scene, project.prefabs);
    const name = id => scene.entities.find(item => item.id === id).name;
    assert.deepEqual(report.players.map(name), file === "playground" ? ["Explorer"] : []);
    assert.deepEqual(report.goals.map(name), file === "playground" ? ["Finish"] : []);
  }
});

test("linked players and win rules reveal their instances, file references reveal their source", () => {
  const prefab = { id: 8, name: "Hero", entities: [
    { id: 9, name: "Body", components: { player: {}, model: 11, sound: {file: 12} } },
    { id: 10, name: "Exit", components: { rules: [{do: [{ action: "win" }]}] } },
  ] };
  const scene = { id: 1, name: "Room", entities: [
    { id: 2, prefab: 8, components: {} }, { id: 3, prefab: 8, components: {} },
    { id: 4, name: "Bell", components: {sound: {file: 12}} },
  ] };
  assert.deepEqual(inspectScene(scene, [prefab]), {objects: 7, players: [2, 3], goals: [2, 3]});
  const uses = assetReferences({scenes: [scene], prefabs: [prefab]});
  assert.equal(uses.get(11).length, 1);
  assert.deepEqual(uses.get(12).map(use => [use.scene, use.object]), [[1, 4], [8, 9]]);
});

test("asynchronous imports stop if the document changes or Play starts", () => {
  for (const kind of ["sound", "project", "model"]) {
    for (const live of [null, {revision: 3}, {revision: 2, playing: true}]) {
      assert.throws(() => checkImport(live, 2, kind), new RegExp(kind));
    }
    assert.doesNotThrow(() => checkImport({revision: 2, playing: false}, 2, kind));
  }
});
