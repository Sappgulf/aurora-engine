// A deterministic camera route for comparing curved primitive detail.
// Run with node scripts/detail-scene.mjs > garden.aurora.json
const scene = {
  id:1, name:"Copper Garden", entities:[],
  environment:{sky:true,background:[.065,.095,.2],horizon:[.93,.55,.39],ambient:1.7,
    exposure:1.15,bloom:.55,fog:.012,clouds:.24,occlusion:.95,reflections:true},
};
let next = 2;
function add(name,position,components,scale=[1,1,1],rotation=[0,0,0]) {
  scene.entities.push({name,id:next++,parent:null,transform:{position,scale,rotation},components});
}
const copper = {color:[.96,.55,.26],roughness:.29,metallic:.86,emission:0};
const enamel = {color:[.08,.29,.33],roughness:.32,metallic:.35,emission:0};
const amber = {color:[1,.67,.26],roughness:.25,metallic:.2,emission:2};
const ice = {color:[.36,.88,1],roughness:.17,metallic:.2,emission:1.45};
function form(name,shape,material,position,scale,rotation) {
  add(name,position,{mesh:{shape,...material},body:{kind:"none"}},scale,rotation);
}
add("Dusk",[0,0,0],{light:{color:[1,.84,.7],intensity:3.4}},undefined,[-38,30,0]);
form("Pool","cube",{...enamel,roughness:.13},[0,-.2,-24],[48,.38,75]);
form("Walk","cube",{...enamel,surface:"tiles"},[0,.03,-22],[3,.12,64]);
for (let i=0;i<32;i++) {
  const z=5-i*1.8;
  for (const side of [-1,1]) {
    form("Edge light","sphere",amber,[1.48*side,.16,z],[.16,.16,.16]);
    for (let row=0;row<4;row++) {
      const x=side*(2.5+row*2.1);
      const y=1.25+row*.6+.72*Math.sin(i*.49+row);
      const accent=(i+row)%4===0 ? amber : ice;
      form("Stem","capsule",enamel,[x,y/2,z],[.35,y,.35]);
      form("Collar","torus",copper,[x,y-.08,z],[.6,.23,.6]);
      form("Lamp","sphere",accent,[x,y+.18,z],[.38,.38,.38]);
    }
  }
  if (i%4===0) {
    form("Arch","torus",copper,[0,.12,z],[10,.95,10],[90,0,0]);
    form("Inlay","torus",amber,[0,.12,z+.18],[10.6,.18,10.6],[90,0,0]);
  }
}
for (const [at,position,pitch,fov,blend] of [
  [0,[0,7,15],-17,45,0],[5,[0,1.4,7],0,52,4],[11,[0,1.4,-17],0,52,6],
  [12,[0,10,-5],-31,47,0],[16,[0,4,-16],-12,45,4],
]) add("Shot "+at,position,{camera:{fov,shot:{at,blend}}},undefined,[pitch,0,0]);
console.log(JSON.stringify({version:2,name:scene.name,startup:1,next_id:next,scenes:[scene],prefabs:[],
  render_scale:1,spatial_antialiasing:true,adaptive_detail:true}));
