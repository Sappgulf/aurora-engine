import assert from "node:assert/strict";
import test from "node:test";
import { arrange, initialLayout, pattern, subtreeSize } from "./ui/src/layout.mjs";

const item = (id, x, parent = null) => ({id, parent, transform:{position:[x,2,3], scale:[1,2,3]}});
const source = item(1, 5);
const plan = options => pattern(source, {...initialLayout,...options}, 100, 1);

test("rows include the original and reserve every descendant regardless of scene order", () => {
  const size = subtreeSize({entities:[item(3,1,2),item(2,2,1),source,item(4,4)]},source);
  assert.equal(size,3);
  const options = {...initialLayout,axis:"Y",spacing:-2};
  assert.match(pattern(source,options,8,size).error,/slots/);
  const row = pattern(source,options,9,size);
  assert.equal(row.added,9);
  assert.deepEqual(row.command,{op:"pattern",id:1,positions:[[5,0,3],[5,-2,3],[5,-4,3]]});
});

test("grid supports independent signed steps and ring anchors the original on the rim", () => {
  assert.deepEqual(plan({mode:"Grid",plane:"YZ",columns:2,rows:2,depth:-4}).positions,[[5,4,3],[5,2,-1],[5,4,-1]]);
  assert.deepEqual(plan({mode:"Ring"}).positions,[[1,2,7],[-3,2,3],[1,2,-1]]);
  assert.deepEqual(source.transform.position,[5,2,3]);
});

test("rejects invalid or indistinguishable copies before editing", () => {
  for (const options of [{columns:102},{columns:2.5},{spacing:""},{spacing:1e-12},{spacing:9999},
    {mode:"Grid",rows:1},{mode:"Ring",radius:-1},{mode:"Ring",columns:2}]) assert.ok(plan(options).error);
  assert.equal(plan({columns:101}).added,100);
});

test("align preserves non-target fields and skips unchanged siblings", () => {
  const sibling = item(3,8);
  const result = arrange(source,[item(2,5),sibling],"Align","X");
  assert.deepEqual(result.commands,[{op:"set_transform",id:3,transform:{position:[5,2,3],scale:[1,2,3]}}]);
  assert.equal(sibling.transform.position[0],8);
  assert.ok(arrange(source,[item(2,9,1)],"Align","X").error);
});

test("distribute keeps endpoints fixed, handles ties and detects precision loss", () => {
  const result = arrange(source,[item(4,6),item(2,0),item(3,5)],"Distribute","X");
  assert.deepEqual(result.commands.map(c=>[c.id,c.transform.position[0]]),[[1,2],[3,4]]);
  assert.ok(arrange(source,[item(2,5),item(3,5)],"Distribute","X").error);
  assert.ok(arrange(source,[item(2,5),item(3,5.0000005)],"Distribute","X").error);
});
