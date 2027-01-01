import test from "node:test";
import assert from "node:assert/strict";
import {props,propTree,prefabSlot} from "./ui/src/props.mjs";

test("props have unique names, grounded parts and independent material edits",()=>{
  assert.equal(new Set(props.map(prop=>prop.name)).size,props.length);
  for (const prop of props) {
    const first = propTree(prop,[0,0,0]);
    const second = propTree(prop,[1,0,0]);
    const bottom = Math.min(...first.children.map(({transform:t})=>t.position[1]-t.scale[1]/2));
    assert.ok(Math.abs(bottom)<.001,prop.name);
    first.children[0].components.mesh.color[0] = -1;
    assert.ok(second.children[0].components.mesh.color[0]>=0);
  }
});

test("prefab placement advances past seven copies and reuses deleted slots after float conversion",()=>{
  const entities = [];
  for (let i=0;i<15;i++) {
    const position = prefabSlot(entities).map(Math.fround);
    entities.push({prefab:i%2+1,transform:{position}});
  }
  assert.equal(new Set(entities.map(e=>e.transform.position.join(","))).size,15);
  const [removed] = entities.splice(4,1);
  assert.deepEqual(prefabSlot(entities).map(Math.fround),removed.transform.position);
});
