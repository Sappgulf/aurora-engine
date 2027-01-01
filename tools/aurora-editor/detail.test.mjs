import test from "node:test";
import assert from "node:assert/strict";
import {cameraView, captureKey, comparisonWarning, detailSummary, timingReport} from "./ui/src/timing.mjs";

test("weighted triangle savings preserve actual counts, empty frames and old diagnostics", () => {
  const row = (full,submitted) => ({frame_ms:12,detail:{full_triangles:full,submitted_triangles:submitted}});
  const frames = [row(900,450),row(100,100)];
  assert.deepEqual(detailSummary(frames),{samples:2,full:500,submitted:275,savedPercent:45});
  assert.equal(detailSummary([{frame_ms:12}]),null);
  assert.equal(detailSummary([row(0,0)]).savedPercent,null);
  assert.deepEqual(timingReport(frames,[]).current.summary.detail,detailSummary(frames));
});

test("restorable orbit uses degrees and changing view invalidates an edit capture", () => {
  const state = {scene:1,playing:false,view_target:[1,2,3],view_angles:[Math.PI/2,-Math.PI/4],view_distance:8};
  const view = cameraView(state);
  assert.deepEqual(view,{target:[1,2,3],yaw:90,pitch:-45,distance:8});
  assert.notEqual(captureKey(state),captureKey({...state,view_distance:7}));
  assert.equal(cameraView({...state,shot_preview:0}),null);
  assert.equal(cameraView({...state,playing:true}),null);
  assert.equal(captureKey({...state,playing:true}),captureKey({...state,playing:true,view_distance:7}));
});

test("avoid misleading deltas across different scenes, shot times, resolutions or orbit views", () => {
  const frame = {scene:1,playing:false,shot_preview:null,rendered:[800,600],view:{distance:8}};
  for (const patch of [{scene:2},{playing:true},{shot_preview:0},{rendered:[400,300]},{view:{distance:5}}])
    assert.match(comparisonWarning(frame,{...frame,...patch}),/differs/);
  assert.equal(comparisonWarning(frame,{...frame,revision:5,adaptive_detail:true}),"");
});

test("captures and comparisons distinguish clip poses, overlays and viewport sizes", () => {
  const frame = {scene:1, clip_preview:[4,2,0], overlays:true, surface:[1280,720]};
  for (const patch of [{clip_preview:null}, {clip_preview:[5,2,0]}, {clip_preview:[4,1,0]},
    {clip_preview:[4,2,.2]}, {overlays:false}, {surface:[1920,1080]}]) {
    const changed = {...frame,...patch};
    assert.notEqual(captureKey(frame),captureKey(changed));
    assert.match(comparisonWarning(frame,changed),/differs/);
  }
  assert.equal(comparisonWarning(frame,structuredClone(frame)),"");
  assert.equal(comparisonWarning({}, {clip_preview:null}),"");
});

test("capture reports transient local light pressure and exact pose totals",()=>{
  const frames = [3,1,0].map((over_budget,i)=>({frame_ms:10,lights:{over_budget},poses:{updated:i,reused:2-i}}));
  assert.deepEqual(timingReport(frames,[]).current.summary.costs,
    {peakDropped:3,limitedFrames:2,updated:3,reused:3});
});
