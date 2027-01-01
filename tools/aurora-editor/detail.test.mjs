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

test("GPU capture joins only unique completed samples to their observed originating frame", () => {
  const sample = (frame, origin, mesh, post = null) => ({frame, frame_ms: 12, gpu_timestamp_supported: true, gpu_sample_submitted: true,
    gpu_frame: origin, gpu_passes_ms: {shadow:null, mesh, sprites:null, post}});
  const rows = [sample(100,98,90), sample(101,100,2,3), sample(102,100,2,3),
    sample(104,102,4,null), sample(105,103,75), sample(106,107,95), sample(107,102,4,null)];
  const {gpu} = timingReport(rows,[]).current.summary;
  assert.deepEqual(gpu.matches.map(({frame}) => frame),[100,102]);
  assert.equal(gpu.observedFrames,7);
  assert.equal(gpu.matchedFrames,2);
  assert.deepEqual(gpu.passes.mesh,{samples:2, median:3, p95:4});
  assert.deepEqual(gpu.passes.post,{samples:1, median:3, p95:3});
  assert.deepEqual(gpu.passes.shadow,{samples:0,median:null,p95:null});
});

test("GPU capture excludes conflicting, negative and unproven frame readings; unavailable isn't zero", () => {
  const rows = [
    {frame:1, frame_ms:10, gpu_timestamp_supported:true,gpu_sample_submitted:true},
    {frame:2, frame_ms:10, gpu_sample_submitted:true,gpu_frame:1, gpu_passes_ms:{mesh:1}},
    {frame:3, frame_ms:10, gpu_sample_submitted:true,gpu_frame:1, gpu_passes_ms:{mesh:2}},
    {frame:4, frame_ms:10,gpu_frame:2,gpu_passes_ms:{mesh:-1,post:Infinity}},
    {frame:5, frame_ms:10,gpu_frame:3,gpu_passes_ms:{mesh:0}},
    {frame:6, frame_ms:10,gpu_passes_ms:{mesh:20}},
  ];
  const {gpu} = timingReport(rows,[]).current.summary;
  assert.deepEqual(gpu.matches.map(({frame})=>frame),[3]);
  assert.equal(gpu.conflictedFrames,1);
  assert.deepEqual(gpu.passes.mesh,{samples:1,median:0,p95:0});
  assert.deepEqual(gpu.passes.post,{samples:0,median:null,p95:null});
  const old = timingReport([{frame:1,frame_ms:11,gpu_passes_ms:{mesh:20}}],[]).current.summary.gpu;
  assert.equal(old.supported,false);
  assert.equal(old.matchedFrames,0);
});

test("GPU match preserves CPU timings of the originating row instead of the readback row",()=>{
  const rows = [
    {frame:80,frame_ms:17,gpu_sample_submitted:true,fixed_cpu_ms:1,update_cpu_ms:2,render_cpu_ms:3},
    {frame:82,frame_ms:90,fixed_cpu_ms:9,update_cpu_ms:12,render_cpu_ms:14,gpu_frame:80,gpu_passes_ms:{mesh:4}},
  ];
  const match = timingReport(rows,[]).current.summary.gpu.matches[0];
  assert.deepEqual(match.cpu,{frame_ms:17,fixed_cpu_ms:1,update_cpu_ms:2,render_cpu_ms:3});
});

test("duplicated observed frame with contradictory CPU timing cannot receive a trusted GPU match",()=>{
  const rows = [{frame:2,frame_ms:10,gpu_sample_submitted:true,render_cpu_ms:3},{frame:2,frame_ms:12,gpu_sample_submitted:true,render_cpu_ms:4},
    {frame:4,frame_ms:10,gpu_frame:2,gpu_passes_ms:{mesh:1}}];
  const gpu = timingReport(rows,[]).current.summary.gpu;
  assert.equal(gpu.matchedFrames,0);
  assert.equal(gpu.conflictedFrames,1);
});

test("GPU baseline delta requires complete matching captures and enough unique pass samples",async()=>{
  const timing = await import("./ui/src/timing.mjs");
  const capture = (times, scene=1) => Array.from({length:120},(_,i)=>({frame:i+1,frame_ms:17,scene,gpu_sample_submitted:true,
    gpu_frame: i>0 && i<=times.length ? i : null, gpu_passes_ms:{mesh:times[i-1]??null}}));
  const base = capture([5,6,7]);
  assert.equal(timing.gpuPassDelta(capture([2,3,4]),base,"mesh"),-3);
  assert.equal(timing.gpuPassDelta(capture([2]),base,"mesh"),null);
  assert.equal(timing.gpuPassDelta(capture([2,3,4],2),base,"mesh"),null);
  assert.equal(timing.gpuPassDelta(capture([2,3,4]).slice(0,119),base,"mesh"),null);
});

test("GPU samples cannot attach to a producer that explicitly did not submit queries",()=>{
  const rows = [
    {frame:31,frame_ms:10,gpu_timestamp_supported:true,gpu_sample_submitted:false},
    {frame:32,frame_ms:12,gpu_timestamp_supported:true,gpu_sample_submitted:true,gpu_frame:31,gpu_passes_ms:{mesh:1}},
    {frame:33,frame_ms:12,gpu_timestamp_supported:true,gpu_sample_submitted:false,gpu_frame:32,gpu_passes_ms:{mesh:3}},
  ];
  const gpu = timingReport(rows,[]).current.summary.gpu;
  assert.deepEqual(gpu.matches.map(match=>match.frame),[32]);
});

test("GPU origin without affirmative submission evidence is excluded even when the frame was observed",()=>{
  const rows = [
    {frame:41,frame_ms:12,gpu_timestamp_supported:true},
    {frame:42,frame_ms:12,gpu_timestamp_supported:true,gpu_sample_submitted:true,gpu_frame:41,gpu_passes_ms:{mesh:2}},
    {frame:43,frame_ms:15,gpu_timestamp_supported:true,gpu_sample_submitted:false,gpu_frame:42,gpu_passes_ms:{mesh:3}},
  ];
  const gpu = timingReport(rows,[]).current.summary.gpu;
  assert.deepEqual(gpu.matches.map(match=>match.frame),[42]);
});

test("GPU readback cannot be observed on the same frame that submitted the queries",()=>{
  const rows = [
    {frame:51,frame_ms:12,gpu_timestamp_supported:true,gpu_sample_submitted:true,gpu_frame:51,gpu_passes_ms:{mesh:2}},
    {frame:52,frame_ms:15,gpu_timestamp_supported:true,gpu_sample_submitted:false,gpu_frame:51,gpu_passes_ms:{mesh:3}},
  ];
  const gpu = timingReport(rows,[]).current.summary.gpu;
  assert.deepEqual(gpu.matches.map(match=>match.passes.mesh),[3]);
});

test("profiling cannot mix a cinematic camera or input handoff with active gameplay",()=>{
  const base = {scene:1,playing:true,play:{scene:1}};
  const intro = {...base,play:{scene:1,intro:{elapsed:1}}};
  const handoff = {...base,play:{scene:1,intro_handoff:true}};
  assert.notEqual(captureKey(intro),captureKey(base));
  assert.notEqual(captureKey(handoff),captureKey(intro));
  assert.notEqual(captureKey(handoff),captureKey(base));
  assert.equal(captureKey(intro),captureKey({...intro,play:{scene:1,intro:{elapsed:2}}}));
  assert.match(comparisonWarning({...base,play_phase:"intro"},{...base,play_phase:"gameplay"}),/intro|gameplay/i);
});
