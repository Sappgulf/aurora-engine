import test from "node:test";
import assert from "node:assert/strict";
import {props,propTree,prefabSlot,kits,findProps,objectCount} from "./ui/src/props.mjs";

test("props have unique names, grounded parts and independent material edits",()=>{
  assert.equal(new Set(props.map(prop=>prop.name)).size,props.length);
  for (const prop of props) {
    const first = propTree(prop,[0,0,0]);
    const second = propTree(prop,[1,0,0]);
    // Project the local bounds onto world Y, including tilted and horizontal parts.
    const bottom = Math.min(...first.children.map(({transform:t,components})=>{
      assert.equal(t.rotation.length,3);
      const [x,y,z]=t.rotation.map(a=>a*Math.PI/180);
      const [sx,scaleY,sz]=t.scale;
      // The torus mesh tube has a 0.15-unit radius in viewport.rs.
      const sy = scaleY * (components.mesh.shape==="torus" ? .3 : 1);
      const height = Math.abs(sx*(Math.cos(x)*Math.sin(z)+Math.sin(x)*Math.sin(y)*Math.cos(z)))
        + Math.abs(sy*(Math.cos(x)*Math.cos(z)-Math.sin(x)*Math.sin(y)*Math.sin(z)))
        + Math.abs(sz*Math.sin(x)*Math.cos(y));
      return t.position[1]-height/2;
    }));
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

test("sets retain editable subgroups and account for all scene slots",()=>{
  const count = node=>1+(node.children??[]).reduce((sum,child)=>sum+count(child),0);
  for (const item of [...props,...kits]) {
    const tree=propTree(item,[0,0,0]);
    assert.equal(count(tree),objectCount(item));
    for (const part of item.parts) {
      assert.ok(part.components.mesh.color.every(c=>c>=0 && c<=1));
      assert.ok(part.transform.scale.every(s=>s>=.01));
    }
    if (item.members) assert.deepEqual(tree.children.map(c=>c.name),item.members.map(m=>m.prop.name));
  }
  const camp = findProps("  FIRE   pit ", "Sets")[0];
  assert.equal(camp.name,"Forest camp");
  const tree=propTree(camp,[0,0,0]);
  tree.children[0].transform.position[0]=99;
  assert.notEqual(propTree(camp,[0,0,0]).children[0].transform.position[0],99);
  assert.equal(findProps("fire","Industrial").length,0);
});

test("library previews and self-contained models ship for every collection",async()=>{
  const {readFile} = await import("node:fs/promises");
  const {workshop,realistic,previewPath} = await import("./ui/src/props.mjs");
  const {workshopModel} = await import("../../scripts/workshop-models.mjs");
  const catalog=[...props,...kits,...workshop,...realistic];
  assert.equal(new Set(catalog.map(previewPath)).size,catalog.length);
  for (const prop of catalog) {
    const read = ext=>readFile(new URL("./ui/public/"+previewPath(prop)+ext,import.meta.url));
    const preview=await read(".jpg");
    assert.equal(preview.readUInt16BE(),0xffd8,prop.name);
    if (!prop.file) continue;
    const glb=await read(".glb");
    assert.equal(glb.toString("ascii",0,4),"glTF");
    assert.equal(glb.readUInt32LE(8),glb.length);
    assert.ok(glb.length<=16*1024*1024);
    const json=JSON.parse(glb.toString("utf8",20,20+glb.readUInt32LE(12)));
    assert.ok(json.images.length && json.images.every(i=>i.bufferView!=null && !i.uri));
    assert.ok(json.buffers.every(b=>!b.uri));
    if (prop.folder==="workshop") assert.ok(glb.equals(workshopModel(prop.file)),prop.name);
  }
  assert.equal(findProps("brass","All","Workshop")[0].name,"Signal lantern");
  assert.equal(findProps("leather","All","Realistic")[0].name,"Lounge chair");
});
