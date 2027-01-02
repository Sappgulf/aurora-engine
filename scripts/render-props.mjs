// Render library thumbnails with the built WebGPU player and a fixed studio rig.
// Run from the repository root with the local editor server running.
import { chromium } from "playwright";
import { mkdir, readFile } from "node:fs/promises";
import { props, kits, realistic, workshop, previewPath } from "../tools/aurora-editor/ui/src/props.mjs";

const root = "tools/aurora-editor/ui/public";
const browser = await chromium.launch({
  executablePath:process.platform==="darwin"?"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome":undefined,
  args:["--enable-unsafe-webgpu"],
});
try {
  const page = await browser.newPage({viewport:{width:480,height:400}});
  await page.goto(`http://127.0.0.1:${process.env.AURORA_EDITOR_PORT || 43128}/player/?editor=1`);
  await page.waitForFunction(()=>window.auroraState?.() && JSON.parse(window.auroraState()));
  await mkdir(root+"/stylized",{recursive:true});
  for (const prop of [...workshop,...realistic,...props,...kits]) {
    const {file,name,parts,members} = prop;
    const path = previewPath(prop);
    const prefixes = process.argv.slice(2);
    if (prefixes.length && !prefixes.some(prefix=>path.startsWith(prefix))) continue;
    const entities = [], assets = [];
    const scene = {id:1,name,environment:{sky:false,background:[.13,.16,.2],ambient:1.55,exposure:1.15,occlusion:1},entities};
    const project = {name,version:2,next_id:3,startup:1,assets,prefabs:[],sounds:[],scenes:[scene]};
    const add = (position,rotation,components)=>entities.push({id:project.next_id++,name,
      transform:{position,rotation,scale:[1,1,1]},components});
    let size, h, angle;
    if (file) {
      const data = await readFile(root+"/"+path+".glb","base64");
      assets.push({id:2,name,data});
      [size,h,angle] = {
        "signal-lantern":[.355,.16,22], "station-clock":[.25,.11,17], "camp-kettle":[.32,.10,23],
        "ribbon-mic":[.322,.14,27], "kiln-vase":[.37,.155,29], "cable-reel":[.367,.11,28],
        "pressure-gauge":[.202,.086,13], "handwheel-valve":[.192,.078,28], "inspection-mirror":[.177,.008,24],
        "harbor-capstan":[.39,.152,24], "deck-vent":[.37,.149,26], "signal-float":[.32,.134,20],
        "survey-telescope":[.39,.159,29], "balance-weight":[.147,.058,20], "amber-dropper":[.164,.073,23],
        "rescue-ring":[.79,.075,19], "sampling-canister":[.33,.125,20],
        "intake-strainer":[.32,.124,17], "mooring-bollard":[.39,.149,22],
        Barrel_01:[1,.43,30], Camera_01:[.32,.023,20], boulder_01:[2,.39,35],
        food_apple_01:[.105,.045,30], mid_century_lounge_chair:[1.56,.53,32],
        portable_generator:[1,.28,32], tree_stump_01:[1.67,.12,28], wooden_crate_01:[.83,.16,28],
      }[file];
      add([0,0,0],[0,angle,0],{model:2});
    } else {
      const extent = axis=>Math.max(...parts.map(({transform:t})=>Math.abs(t.position[axis])+t.scale[axis]/2));
      const height = extent(1), width = extent(0)*2, depth = extent(2)*2;
      h = height*.46;
      size = Math.max(height+.32*depth,.79*width+.36*depth,.86*depth);
      add([0,0,0],[0,members?15:28,0],{});
      for (const {transform,components} of parts) entities.push({id:project.next_id++,name,parent:3,transform,components});
    }
    add([0,5,0],[-52,30,0],{light:{color:[1,.96,.91],intensity:3.4}});
    add([0,h+size*.71,size*1.8],[-21.53,0,0],{camera:{fov:36,shot:{at:0,blend:0}}});
    const rev = await page.evaluate(()=>JSON.parse(window.auroraState()).revision);
    await page.evaluate(p=>window.auroraGame("load",JSON.stringify(p)),JSON.stringify(project));
    await page.waitForFunction(r=>{
      const s=JSON.parse(window.auroraState());
      return s.error || s.revision!==r;
    },rev);
    const error = await page.evaluate(()=>JSON.parse(window.auroraState()).error);
    if (error) throw new Error(name+": "+error);
    await page.evaluate(()=>window.auroraGame("shot_preview","0"));
    await page.waitForFunction(()=>JSON.parse(window.auroraState()).shot_preview===0);
    await page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done()))));
    await page.screenshot({path:root+"/"+path+".jpg",type:"jpeg",quality:92});
  }
} finally {
  await browser.close();
}
