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
