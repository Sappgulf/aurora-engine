import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {finishes, hexColor, matchingMeshes, materialEdits, palette, rgb, shadeSphere} from "./ui/src/materials.mjs";

const project = JSON.parse(readFileSync(new URL("./player/playground.json",import.meta.url)));
const scene = project.scenes[0], coin = scene.entities.find(e=>e.id===10);
const item = (id,patch) => ({id,components:{mesh:{...coin.components.mesh,...patch}}});
const brass = finishes[0].value;

test("palette groups shapes and missing plain surfaces across scene and prefab without rounding colors", () => {
  const same = item(2,{shape:"cube",surface:"plain"});
  const different = item(3,{color:[1,.77251,.2275]});
  assert.equal(hexColor(different.components.mesh.color),hexColor(coin.components.mesh.color));
  const set = {scenes:[{name:"Test",entities:[coin,different]}],prefabs:[{name:"Source",entities:[same]}]};
  assert.deepEqual(palette(set).map(m=>m.count),[2,1]);
  assert.deepEqual(matchingMeshes(set.scenes[0],coin),[coin]);
  assert.deepEqual(matchingMeshes({entities:[same,different,item(4,{surface:"metal"})]},coin),[same]);
});

test("material edits keep coin triggers, spin, geometry and excluded objects intact", () => {
  const targets = matchingMeshes(scene,coin);
  assert.equal(targets.length,6);
  const before = structuredClone(targets);
  const {commands} = materialEdits(targets.slice(1),brass,"all");
  assert.deepEqual(commands.map(c=>c.id),[11,12,13,14,55]);
  for (const {components} of commands) {
    assert.deepEqual(components,{...coin.components,mesh:{shape:"torus",...brass}});
  }
  assert.deepEqual(targets,before);
});

test("selective application, no changes and batch capacity", () => {
  const mesh = coin.components.mesh;
  const apply = channel=>materialEdits([coin],brass,channel).commands[0].components.mesh;
  assert.deepEqual(apply("color"),{...mesh,color:brass.color});
  assert.deepEqual(apply("finish"),{...brass,color:mesh.color,shape:mesh.shape});
  assert.deepEqual(materialEdits([coin],{...mesh,surface:"plain"},"all").commands,[]);
  assert.equal(materialEdits(Array.from({length:512},(_,i)=>item(i+1,{})),brass,"all").commands.length,512);
  assert.match(materialEdits(Array(513).fill(coin),brass,"all").error,/512/);
});

test("preview keeps corners transparent, responds to each channel and renders every preset", () => {
  const render = value => {
    const pixels = new Uint8ClampedArray(32*32*4);
    shadeSphere(value,32,pixels);
    assert.equal(pixels[3],0);
    assert.equal(pixels[4*(16*32+16)+3],255);
    return pixels;
  };
  for (const {value} of finishes) {
    assert.equal(render(value).length,4096);
    assert.deepEqual(rgb(hexColor(value.color)),value.color);
  }
  for (const change of [{roughness:1},{metallic:0},{emission:4},{color:[0,0,1]}])
    assert.notDeepEqual(render({...brass,...change}),render(brass));
});
