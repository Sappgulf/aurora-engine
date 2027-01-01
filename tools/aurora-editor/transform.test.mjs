import test from "node:test";
import assert from "node:assert/strict";
import { scaleTogether, applyTransform } from "./ui/src/transform.mjs";

test("linked scale preserves proportions from any edited axis and rejects overflow atomically", () => {
  const scale = [2, 4, 8];
  for (const axis of [0, 1, 2]) {
    assert.deepEqual(scaleTogether(scale, axis, scale[axis] / 2), [1, 2, 4]);
  }
  assert.deepEqual(scaleTogether(scale, 0, 250), [250, 500, 1000]);
  assert.equal(scaleTogether(scale, 0, 251), null);
  assert.equal(scaleTogether(scale, 2, 0.01), null);
  assert.deepEqual(scale, [2, 4, 8]);
});

test("selective paste preserves other channels and skips empty history entries", () => {
  const a = {position:[1,2,3], rotation:[15,45,0], scale:[2,2,2]};
  const b = {position:[0,0,0], rotation:[0,0,0], scale:[1,1,1]};
  for (const key of Object.keys(a)) {
    const result = applyTransform(a, b, key);
    assert.deepEqual(result, {...a, [key]:b[key]});
    assert.equal(applyTransform(result, b, key), null);
  }
  assert.deepEqual(applyTransform(a, b, "all"), b);
  assert.equal(applyTransform(a, structuredClone(a), "all"), null);
});

// A frame acknowledgement, like the browser bridge, is asynchronous even
// though a person can blur the next axis before React sees the first edit.
function axisFixture(create) {
  let transform = {position:[2,1,0], rotation:[0,0,0], scale:[2,4,8]};
  let state = {scene:1,selection:7,revision:10,generation:{}};
  let chain = Promise.resolve(), shouldReject = false, afterCommit = null, fenceError = false;
  const commands = [];
  const queue = create(() => ({...state, transform:structuredClone(transform)}), (_origin, task) => {
    const result = chain.then(() => {
      if (fenceError) { fenceError = false; throw new Error("Viewport stopped drawing"); }
      return task(async command => {
      await new Promise(resolve=>setTimeout(resolve,1));
      if (shouldReject) throw new Error("Engine rejected the edit");
      commands.push(command);
      transform = command.transform;
      state = {...state,revision:state.revision+1};
      const receipt = {state:{...state}};
      afterCommit?.();
      return receipt;
    });
    });
    chain = result.catch(()=>{});
    return result;
  });
  const edit = (property,axis,value,linked=false) => queue.submit({scene:1,id:7,property,axis,value,linked});
  return {queue,edit,commands,transform:()=>transform,state:patch=>{state={...state,...patch};},reject:()=>{shouldReject=true;},recover:()=>{shouldReject=false;},fenceError:()=>{fenceError=true;},afterCommit:fn=>{afterCommit=fn;}};
}

test("rapid adjacent axis edits merge against each acknowledged authoritative transform",async()=>{
  const {createTransformAxisQueue} = await import("./ui/src/transform.mjs");
  const f = axisFixture(createTransformAxisQueue);
  await Promise.all([f.edit("position",0,0),f.edit("position",2,-3),f.edit("rotation",1,45)]);
  assert.deepEqual(f.commands.map(command=>command.transform.position),[[0,1,0],[0,1,-3],[0,1,-3]]);
  assert.deepEqual(f.transform().rotation,[0,45,0]);
  await Promise.all([f.edit("scale",0,4,true),f.edit("scale",2,8,true)]);
  assert.deepEqual(f.transform().scale,[2,4,8]);
});

test("pending axis edits never cross selection, viewport generation or unrelated revision changes",async()=>{
  const {createTransformAxisQueue} = await import("./ui/src/transform.mjs");
  for (const patch of [{selection:8},{scene:2},{generation:{}},{revision:11}]) {
    const f = axisFixture(createTransformAxisQueue);
    const pending = f.edit("position",0,0);
    f.state(patch);
    await assert.rejects(pending,/changed|cancel/i);
    assert.equal(f.commands.length,0);
  }
  const f = axisFixture(createTransformAxisQueue);
  const pending = f.edit("position",0,0);
  f.queue.invalidate();
  await assert.rejects(pending,/changed|cancel/i);
  assert.equal(f.commands.length,0);
});

test("an explicitly rejected axis write cancels queued sibling edits; new input may retry",async()=>{
  const {createTransformAxisQueue} = await import("./ui/src/transform.mjs");
  const f = axisFixture(createTransformAxisQueue);
  f.reject();
  const outcomes = await Promise.allSettled([f.edit("position",0,0),f.edit("position",2,-3)]);
  assert.equal(outcomes[0].status,"rejected");
  assert.match(outcomes[0].reason.message,/Engine rejected/);
  assert.equal(outcomes[1].status,"rejected");
  assert.match(outcomes[1].reason.message,/changed|cancel/i);
  assert.equal(f.commands.length,0);
  assert.deepEqual(f.transform().position,[2,1,0]);
  f.recover();
  await f.edit("position",2,-4);
  assert.deepEqual(f.transform().position,[2,1,-4]);
});

test("a newer unrelated revision after a committed edit cancels the rest of its queued chain",async()=>{
  const {createTransformAxisQueue} = await import("./ui/src/transform.mjs");
  const f = axisFixture(createTransformAxisQueue);
  f.afterCommit(()=>f.state({revision:12}));
  const result=await Promise.allSettled([f.edit("position",0,0),f.edit("position",2,-3)]);
  assert.equal(result[0].status,"fulfilled");
  assert.equal(result[1].status,"rejected");
  assert.deepEqual(f.transform().position,[0,1,0]);
  assert.equal(f.commands.length,1);
});


test("a failed viewport fence cannot leave later queued transforms running",async()=>{
  const {createTransformAxisQueue} = await import("./ui/src/transform.mjs");
  const f = axisFixture(createTransformAxisQueue);
  f.fenceError();
  const result=await Promise.allSettled([f.edit("position",0,0),f.edit("position",2,-3)]);
  assert.equal(result[0].status,"rejected");
  assert.match(result[0].reason.message,/stopped drawing/);
  assert.equal(result[1].status,"rejected");
  assert.equal(f.commands.length,0);
});

test("viewport edit transactions fence direct commands and serialize their exact acknowledgement mailbox",async()=>{
  const {editViewport} = await import("./ui/src/agent.js");
  const actions = [], applied = [];
  let agent = null, active = 0, revision = 0;
  const child = {
    auroraGame(action,payload) {
      assert.equal(action,"agent");
      assert.equal(active++,0,"no two acknowledgements may be in flight");
      const request = JSON.parse(payload);
      actions.push(request.action);
      setTimeout(()=>{
        if (request.action === "edit") {applied.push(request.args); revision++;}
        agent = {id:request.id,error:null,created:[]};active--;
      },3);
    },
    auroraState:()=>JSON.stringify({agent,revision}),
    requestAnimationFrame:callback=>setTimeout(callback,1),
    cancelAnimationFrame:clearTimeout,
  };
  const result = await Promise.all([editViewport(child,async commit=>{
    assert.equal(revision,0);return commit({op:"first"});
  }),editViewport(child,async commit=>{
    assert.equal(revision,1);return commit({op:"second"});
  })]);
  assert.deepEqual(actions,["noop","edit","noop","edit"]);
  assert.deepEqual(applied,[{op:"first"},{op:"second"}]);
  assert.deepEqual(result.map(reply=>reply.state.revision),[1,2]);
});
