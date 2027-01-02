import {test} from "node:test";
import assert from "node:assert/strict";
import {observePlay,playPhase} from "./ui/src/play-observation.mjs";

const frame = play => ({playing:true, play:{player:{},scene:1,seconds:0,...play}});
const empty = () => ({active:null,entries:[]});

test("an observed run keeps messages once per display, including level transitions and finish",()=>{
  const names = new Map([[1,"North field"]]);
  const first = observePlay(empty(),frame({seconds:5,message:"Go north"}),names);
  names.set(1,"Renamed field");
  assert.equal(first.entries[0].sceneName,"North field");
  const same = observePlay(first,frame({seconds:6,message:"Go north"}));
  assert.equal(same.entries,first.entries);
  const gone = observePlay(same,frame({seconds:8}));
  const repeated = observePlay(gone,frame({seconds:9,message:"Go north"}));
  const finished = observePlay(repeated,frame({scene:2,seconds:1,message:"Next level",finished:"Well done"}));
  assert.deepEqual(finished.entries.map(({scene,kind,text})=>[scene,kind,text]),[
    [1,"Message","Go north"],[1,"Message","Go north"],[2,"Message","Next level"],[2,"Finish","Well done"],
  ]);
  assert.equal(observePlay(finished,{playing:false}).entries,finished.entries);
  assert.deepEqual(observePlay(finished,frame({scene:2,seconds:0, message:"Restart"})).entries.map(e=>e.text),["Restart"]);
});

test("message history keeps only the latest 24 entries and clears for a new run",()=>{
  let current = empty();
  for (let number=0;number<30;number++) current = observePlay(current,frame({seconds:number,message:String(number)}));
  assert.equal(current.entries.length,24);
  assert.equal(current.entries[0].text,"6");
  current = observePlay(current,{playing:false});
  assert.equal(current.entries.length,24);
  assert.deepEqual(observePlay(current,frame({})).entries,[]);
});

test("phases ignore per-frame player coordinates and use a whole-second countdown",()=>{
  assert.deepEqual(playPhase(frame({intro:{remaining:2.7}})),{kind:"intro",remaining:3});
  assert.deepEqual(playPhase(frame({intro:{remaining:2.3},paused:true})),{kind:"paused"});
  assert.deepEqual(playPhase(frame({intro_handoff:true})),{kind:"handoff"});
  assert.deepEqual(playPhase(frame({finished:"Success",paused:true})),{kind:"finished"});
  assert.deepEqual(playPhase({playing:true,play:null}),{kind:"orbit"});
  assert.deepEqual(playPhase({playing:false}),{kind:"edit"});
});
