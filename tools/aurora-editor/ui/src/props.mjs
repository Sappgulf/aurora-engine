// Grounded, editable assemblies. The catalog and previews share the same parts.
const steel = "#404e60", brass = "#ce8644", wood = "#ab6844", cream = "#e9ddba";
const leaf = "#318571", dark = "#195853", blue = "#55ddeb", gold = "#ffbf60";
function box(name, color, position, scale, emission = 0) {
  const metal = color === steel || color === brass;
  return {
    name, transform: {position, scale, rotation:[0,0,0]},
    components: {mesh: {shape:"cube", color:color.slice(1).match(/../g).map(c=>parseInt(c,16)/255),
      metallic:metal ? .65 : 0, roughness:metal ? .38 : .76, emission,
      surface:color === wood ? "planks" : metal ? "metal" : "plain"}},
  };
}
const sides = [-1,1];
const lamp = box("Frosted glass",gold,[0,2.08,0],[.4,.55,.4],2);
lamp.components.point_light = {color:[1,.68,.32], intensity:7, range:5};

export const props = [
  {name:"Harbor lamp", parts:[
    box("Foot",steel,[0,.09,0],[.52,.18,.52]),
    box("Post",steel,[0,.96,0],[.15,1.68,.15]),
    box("Collar",brass,[0,1.76,0],[.58,.1,.58]), lamp,
    ...sides.flatMap(x=>sides.map(z=>box("Frame",steel,[x*.21,2.08,z*.21],[.04,.56,.04]))),
    box("Cap",steel,[0,2.42,0],[.68,.14,.68]),
    box("Finial",brass,[0,2.55,0],[.19,.12,.19]),
  ]},
  {name:"Park bench", parts:[
    ...sides.flatMap(s=>[
      box("Leg",steel,[s*.78,.21,0],[.12,.42,.65]),
      box("Back support",steel,[s*.78,.69,-.29],[.1,.65,.1]),
    ]),
    ...[-1,0,1].map(i=>box("Seat slat",wood,[0,.46,i*.21],[2,.08,.19])),
    ...[.71,.95].map(y=>box("Back slat",wood,[0,y,-.21],[2,.2,.08])),
  ]},
  {name:"Cedar planter", parts:[
    box("Tub",wood,[0,.26,0],[1.25,.52,.78]),
    ...[.08,.5].map(y=>box("Band",steel,[0,y,0],[1.3,.075,.82])),
    ...[-1,0,1].flatMap(i=>[
      box("Shrub",dark,[i*.38,.7,0],[.4,.39,.62]),
      box("Leaves",leaf,[i*.38,.91-i*.07,.04],[.34,.2,.48]),
    ]),
  ]},
  {name:"Alpine fir", parts:[
    box("Trunk",wood,[0,.62,0],[.29,1.24,.29]),
    ...[1.72,1.35,1.04,.71,.36].map((w,i)=>box("Boughs",i<2?dark:leaf,[0,.94+.48*i,0],[w,.56,w])),
    box("Snow",cream,[0,3.2,0],[.24,.2,.24]),
  ]},
  {name:"Freight case", parts:[
    box("Shell",brass,[0,.55,0],[1.45,1.06,1.04]),
    ...sides.flatMap(s=>[
      box("Strap",steel,[s*.5,.56,0],[.14,1.12,1.12]),
      box("Latch",cream,[s*.5,.72,.58],[.2,.23,.06]),
    ]),
    box("Lid",steel,[0,1.03,0],[1.5,.08,1.08]),
    box("ID plate",cream,[0,.71,.54],[.51,.24,.05]),
  ]},
  {name:"Road barrier", parts:[
    ...sides.flatMap(s=>[
      box("Base",steel,[s*.86,.07,0],[.32,.14,.76]),
      box("Post",steel,[s*.86,.59,0],[.15,.94,.15]),
      box("Beacon",gold,[s*.86,1.13,0],[.13,.16,.13],1.6),
    ]),
    ...Array.from({length:9},(_,i)=>box("Reflector",i%2?cream:brass,[(i-4)*.26,.75,.14],[.26,.46,.16])),
  ]},
  {name:"Power cell", parts:[
    box("Core",blue,[0,.8,0],[.68,1.28,.68],1.3),
    ...[.12,1.48].map(y=>box("Housing",steel,[0,y,0],[1,.24,1])),
    ...[.52,.8,1.08].map(y=>box("Cooling ring",steel,[0,y,0],[.82,.095,.82])),
    ...sides.flatMap(x=>sides.map(z=>box("Rail",brass,[x*.39,.8,z*.39],[.09,1.12,.09]))),
  ]},
  {name:"Transit arch", parts:[
    ...sides.flatMap(s=>[
      box("Foundation",steel,[s*1.18,.22,0],[.58,.44,.76]),
      box("Pillar",cream,[s*1.18,1.56,0],[.34,2.24,.5]),
      box("Guide strip",blue,[s*1.18,1.56,.26],[.08,2.12,.035],1.5),
    ]),
    box("Lintel",steel,[0,2.88,0],[2.94,.4,.68]),
    box("Sign",blue,[0,2.88,.35],[1.38,.095,.035],1.7),
  ]},
  {name:"Dock fence", parts:[
    ...sides.flatMap(s=>[
      box("Post",wood,[s*1.11,.6,0],[.2,1.2,.2]),
      box("Cap",brass,[s*1.11,1.22,0],[.24,.08,.24]),
    ]),
    ...[.42,.95].map(y=>box("Rail",wood,[0,y,.16],[2.4,.16,.12])),
  ]},
];

export function propTree(prop, position) {
  return {name:prop.name, transform:{position,rotation:[0,0,0],scale:[1,1,1]}, children:structuredClone(prop.parts)};
}

// Reuse gaps after deletion, and continue on another row after seven instances.
export function prefabSlot(entities) {
  const occupied = new Set(entities.filter(e=>e.parent == null && e.prefab != null).map(e=>{
    const [x,,z] = e.transform.position;
    return [Math.round(x/2.6),Math.round(z/2.6)].join(",");
  }));
  for (let i=0; ; i++) {
    const x = 1+i%7, z = Math.floor(i/7);
    if (!occupied.has([x,z].join(","))) return [x*2.6,0,z*2.6];
  }
}
