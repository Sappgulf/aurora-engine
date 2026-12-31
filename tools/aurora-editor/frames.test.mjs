import test from "node:test";
import assert from "node:assert/strict";
import { waitForFrame } from "./ui/src/frames.mjs";

function viewport() {
  const callbacks = new Map();
  let id = 0;
  return {
    requestAnimationFrame(next) { callbacks.set(++id, next); return id; },
    cancelAnimationFrame(handle) { callbacks.delete(handle); },
    pending() { return callbacks.size; },
    draw() {
      for (const [key, next] of [...callbacks]) { callbacks.delete(key); next(); }
    },
  };
}

test("capture occurs in the matching frame and polling then stops", async () => {
  const view = viewport();
  let frames = 0;
  const result = waitForFrame(view, () => ++frames === 2 ? "captured" : undefined, 100);
  view.draw();
  assert.equal(view.pending(), 1);
  view.draw();
  assert.equal(frames, 2);
  assert.equal(await result, "captured");
  assert.equal(view.pending(), 0);
});

test("a stalled viewport cancels the latest callback and can receive another request", async () => {
  const view = viewport();
  const result = waitForFrame(view, () => undefined, 10);
  view.draw();
  await assert.rejects(result, /not drawing/);
  assert.equal(view.pending(), 0);
  const retry = waitForFrame(view, () => "ready", 100);
  view.draw();
  assert.equal(await retry, "ready");
});

test("viewport errors reject immediately without another poll", async () => {
  const view = viewport();
  const result = waitForFrame(view, () => { throw new Error("bad state"); }, 100);
  view.draw();
  await assert.rejects(result, /bad state/);
  assert.equal(view.pending(), 0);
});
