import test from "node:test";
import assert from "node:assert/strict";
import {cameraTrack,initialSequence,setShot} from "./ui/src/shots.mjs";
import {captureKey,timingReport} from "./ui/src/timing.mjs";

const camera = (id,shot) => ({id,name:"Angle",components:{camera:{fov:45,shot},spin:{degrees_per_second:12}}});

test("sequence sets timed shots and leaves original components alone",()=>{
  const cameras = [camera(8),camera(2),camera(6)];
  const commands = initialSequence(cameras);
  assert.deepEqual(commands.map(c=>c.components.camera.shot),[{at:0,blend:0},{at:4,blend:2},{at:8,blend:2}]);
  assert.equal(cameras[1].components.camera.shot,undefined);
  const cleared = setShot(commands[1],null);
  assert.deepEqual(cleared.components,{camera:{fov:45},spin:{degrees_per_second:12}});
});

test("duplicate cues keep scene order and long blends are clipped",()=>{
  const scene = {entities:[camera(1,{at:5,blend:4}),camera(2,{at:3,blend:0}),camera(3,{at:5,blend:0}),camera(4),{components:{}}]};
  const {cues,warnings} = cameraTrack(scene);
  assert.deepEqual(cues.map(c=>[c.id,c.at,c.blend]),[[2,3,0],[1,5,2]]);
  assert.match(warnings[0],/only 2s/);
  assert.match(warnings[1],/#3 shares 5s with #1/);
});

test("profiling distinguishes orbit and zero time and identifies peak CPU data",()=>{
  assert.notEqual(captureKey({shot_preview:null}),captureKey({shot_preview:0}));
  assert.notEqual(captureKey({shot_preview:1}),captureKey({shot_preview:2}));
  const frames = [{frame:5,frame_ms:11},{frame:6,frame_ms:31,update_cpu_ms:19},{frame:7,frame_ms:12}];
  assert.deepEqual(timingReport(frames,[]).current.summary.slowest,frames[1]);
});

test("intro authoring only enables playable tracks within the sixty second bound",async()=>{
  const shots = await import("./ui/src/shots.mjs");
  const scene = {entities:[camera(1,{at:0,blend:0}),camera(2,{at:4,blend:2})]};
  assert.deepEqual(shots.introSettings(scene,true),{enabled:false,available:true,min:4,max:60,suggested:5,reason:""});
  assert.equal(shots.introSettings(scene,false).available,false);
  assert.equal(shots.introSettings({entities:[camera(1)]},true).available,false);
  assert.equal(shots.introSettings({entities:[camera(1,{at:61,blend:0})]},true).available,false);
  assert.equal(shots.introSettings({...scene,intro_seconds:5},true).enabled,true);
  assert.equal(shots.introSettings({entities:[camera(1,{at:4.0004,blend:0})]},true).min,4.0004);
  assert.equal(shots.introSettings({entities:[camera(1,{at:0,blend:0})]},true).suggested,2);
});
