import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { findObjects, indexObjects } from "./ui/src/search.mjs";
import { BUDGET, LIMIT, captureKey, summarize, timingReport } from "./ui/src/timing.mjs";

test("search ranks exact names, distinguishes duplicate sources and matches IDs literally", () => {
  const entries = indexObjects({
    scenes: [{ id: 1, name: "Room", entities: [
      { id: 20, name: "Café table", components: {} },
      { id: 21, name: "Bell", parent: 20, components: { sound: {} } },
      { id: 22, name: "Entrance", prefab: 3, components: {} },
    ] }],
    prefabs: [{ id: 3, name: "Door", entities: [{ id: 2, name: "Bell", components: { mesh: { shape: "cube" } } }] }],
  });
  const ids = (q, scene = 1) => findObjects(entries, q, scene).map(item => item.id);
  assert.deepEqual(ids("bell"), [21, 2]);
  assert.deepEqual(ids("bell", 3), [2, 21]);
  assert.deepEqual(ids(" cafe   SOUND "), [21]);
  assert.deepEqual(ids("#2"), [2]);
  assert.deepEqual(ids("prefab cube"), [2]);
  assert.deepEqual(ids("door scene"), [22]);
  assert.deepEqual(ids("no such thing"), []);
  assert.deepEqual(ids(""), [20, 21, 22, 2]);
});

test("Lost Beacon can be searched by parent, trigger and component", async () => {
  const project = JSON.parse(await readFile(new URL("./player/playground.json", import.meta.url)));
  const entries = indexObjects(project);
  assert.deepEqual(findObjects(entries, "beacon goal", project.startup).map(item => item.name), ["Finish"]);
  assert.deepEqual(findObjects(entries, "player animation", project.startup).map(item => item.name), ["Explorer"]);
});

test("frame statistics use the middle pair, nearest-rank p95 and p99, and strict frame budget", () => {
  const rows = values => values.map(frame_ms => ({ frame_ms }));
  assert.equal(summarize([]), null);
  assert.equal(summarize(rows([30, 10])).median, 20);
  assert.equal(summarize(rows([31, 16, 8])).median, 16);
  assert.equal(summarize(rows([BUDGET, BUDGET + .01])).overBudget, 1);
  const run = rows(Array.from({length: LIMIT}, (_, i) => LIMIT - i));
  const stats = summarize(run);
  assert.equal(stats.p95, 114);
  assert.equal(stats.p99, 119);
  assert.equal(stats.median, 60.5);
  assert.equal(stats.last.frame_ms, 1);
  assert.equal(run[0].frame_ms, LIMIT);
  const report = JSON.parse(JSON.stringify(timingReport(rows([1]), run)));
  assert.equal(report.current.complete, false);
  assert.equal(report.baseline.complete, true);
  assert.deepEqual(report.baseline.frames, run);
  assert.equal(timingReport(run, []).baseline, null);
});

test("prevent mixed captures across scene, revision, play and rendering changes", () => {
  const state = { scene: 1, revision: 2, playing: true, play: {scene: 3}, rendered: [600, 400], surface: [800, 600] };
  const key = captureKey(state);
  assert.equal(key, captureKey({...state, time: 5, selection: 9}));
  for (const change of [{scene: 2}, {revision: 3}, {play:{scene:4}}, {playing:false},
    {rendered:[400,300]}, {surface:[900,600]}, {spatial_antialiasing_active:true}, {ray_shadows_active:true}]) {
    assert.notEqual(key, captureKey({...state,...change}));
  }
});
