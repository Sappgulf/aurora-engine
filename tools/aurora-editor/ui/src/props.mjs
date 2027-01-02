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
function sculpt(shape,name,color,position,scale,rotation=[0,0,0],emission=0) {
  const part = box(name,color,position,scale,emission);
  part.transform.rotation = rotation;
  part.components.mesh.shape = shape;
  return part;
}
const round = (...args)=>sculpt("sphere",...args);
const shaft = (...args)=>sculpt("cylinder",...args);
const taper = (...args)=>sculpt("pylon",...args);
const tilt = (...args)=>sculpt("cube",...args);
const bark = "#623a37", mint = "#6ab763", amber = "#ed8536";
const red = "#df5941", pink = "#f59ca5", rose = "#c05a70", slate = "#8391a1";
const ink = "#242f40", navy = "#26477c", sky = "#397bb2";
const embers = box("Embers",gold,[0,.26,0],[.61,.13,.58],1.6);
const bulb = box("Emitter",cream,[0,2.52,.17],[.14,.12,.12],1.2);
const sides = [-1,1];
const lamp = box("Frosted glass",gold,[0,2.08,0],[.4,.55,.4],2);
lamp.components.point_light = {color:[1,.68,.32], intensity:7, range:5};

const beaconGlass = shaft("Beacon glass",gold,[0,2.75,0],[.52,.5,.52],[0,0,0],1.9);
beaconGlass.components.point_light = {color:[1,.68,.28],intensity:9,range:6,shadows:false};

export const props = [
  {name:"Harbor lamp", category:"Lighting", parts:[
    box("Foot",steel,[0,.09,0],[.52,.18,.52]),
    taper("Post",steel,[0,.96,0],[.15,1.68,.15]),
    box("Collar",brass,[0,1.76,0],[.58,.1,.58]), lamp,
    ...sides.flatMap(x=>sides.map(z=>box("Frame",steel,[x*.21,2.08,z*.21],[.04,.56,.04]))),
    taper("Copper shade",steel,[0,2.45,0],[.86,.2,.86]),
    shaft("Trim",brass,[0,2.36,0],[.88,.055,.88]),
    round("Finial",brass,[0,2.55,0],[.19,.12,.19]),
  ]},
  {name:"Park bench", category:"Town", parts:[
    ...sides.flatMap(s=>[
      box("Leg",steel,[s*.78,.21,0],[.12,.42,.65]),
      box("Back support",steel,[s*.78,.69,-.29],[.1,.65,.1]),
    ]),
    ...[-1,0,1].map(i=>box("Seat slat",wood,[0,.46,i*.21],[2,.08,.19])),
    ...[.71,.95].map(y=>box("Back slat",wood,[0,y,-.21],[2,.2,.08])),
  ]},
  {name:"Cedar planter", category:"Nature", parts:[
    box("Tub",wood,[0,.26,0],[1.25,.52,.78]),
    ...[.08,.5].map(y=>box("Band",steel,[0,y,0],[1.3,.075,.82])),
    ...[-1,0,1].flatMap(i=>[
      round("Shrub",dark,[i*.38,.7,0],[.4,.39,.62]),
      round("Leaves",leaf,[i*.38,.91-i*.07,.04],[.34,.2,.48]),
    ]),
  ]},
  {name:"Alpine fir", category:"Nature", parts:[
    taper("Trunk",bark,[0,.62,0],[.43,1.24,.43]),
    ...[2.15,1.8,1.43,1.04,.68].flatMap((w,i)=>{
      const y = .84+.52*i;
      return [sculpt("cone","Boughs",[dark,"#1c6960","#20806c",leaf,"#55a379"][i],
        [0,y+.66,0],[w,1.42,w]),
        ...Array.from({length:5},(_,j)=>{
          const a = (j*72+i*38)*Math.PI/180;
          return taper("Branch tips",i<2?dark:leaf,[Math.cos(a)*w*.34,y+.11,Math.sin(a)*w*.34],
            [w*.35,.35,w*.34],[0,j*72,0]);
        })];
    }),
    sculpt("cone","Snow",cream,[0,4.12,0],[.26,.52,.26]),
  ]},
  {name:"Freight case", category:"Industrial", parts:[
    box("Shell",brass,[0,.55,0],[1.45,1.06,1.04]),
    ...sides.flatMap(s=>[
      box("Strap",steel,[s*.5,.56,0],[.14,1.12,1.12]),
      box("Latch",cream,[s*.5,.72,.58],[.2,.23,.06]),
    ]),
    box("Lid",steel,[0,1.03,0],[1.5,.08,1.08]),
    box("ID plate",cream,[0,.71,.54],[.51,.24,.05]),
  ]},
  {name:"Road barrier", category:"Town", parts:[
    ...sides.flatMap(s=>[
      box("Base",steel,[s*.86,.07,0],[.32,.14,.76]),
      box("Post",steel,[s*.86,.59,0],[.15,.94,.15]),
      box("Beacon",gold,[s*.86,1.13,0],[.13,.16,.13],1.6),
    ]),
    ...Array.from({length:9},(_,i)=>tilt("Reflector",i%2?cream:amber,[(i-4)*.26,.75,.14],[.237,.46,.16],[0,0,-24])),
  ]},
  {name:"Power cell", category:"Industrial", parts:[
    shaft("Core",blue,[0,.8,0],[.68,1.28,.68],[0,0,0],1.3),
    ...[.12,1.48].map(y=>taper("Housing",steel,[0,y,0],[1,.24,1])),
    ...[.52,.8,1.08].map(y=>shaft("Cooling ring",steel,[0,y,0],[.82,.095,.82])),
    ...sides.flatMap(x=>sides.map(z=>box("Rail",brass,[x*.39,.8,z*.39],[.09,1.12,.09]))),
  ]},
  {name:"Transit arch", category:"Lighting", parts:[
    ...sides.flatMap(s=>[
      box("Foundation",steel,[s*1.18,.22,0],[.58,.44,.76]),
      box("Pillar",cream,[s*1.18,1.56,0],[.34,2.24,.5]),
      box("Guide strip",blue,[s*1.18,1.56,.26],[.08,2.12,.035],1.5),
    ]),
    box("Lintel",steel,[0,2.88,0],[2.94,.4,.68]),
    box("Sign",blue,[0,2.88,.35],[1.38,.095,.035],1.7),
  ]},
  {name:"Dock fence", category:"Town", parts:[
    ...sides.flatMap(s=>[
      box("Post",wood,[s*1.11,.6,0],[.2,1.2,.2]),
      box("Cap",brass,[s*1.11,1.22,0],[.24,.08,.24]),
    ]),
    ...[.42,.95].map(y=>box("Rail",wood,[0,y,.16],[2.4,.16,.12])),
  ]},
  {name:"Market stall", category:"Town", parts:[
    box("Counter",wood,[0,.46,0],[2.2,.92,.86]),
    box("Rim",cream,[0,.96,0],[2.36,.08,1.04]),
    ...sides.map(s=>box("Post",wood,[s*1.03,1.62,-.34],[.11,1.4,.11])),
    ...Array.from({length:9},(_,i)=>{
      const x=(i-4)*.3, color=i%2?cream:red;
      return [tilt("Canvas",color,[x,2.31,0],[.3,.085,1.86],[16,0,0]),
        round("Scalloped hem",color,[x,2,.88],[.308,.35,.095])];
    }).flat(),
    ...[-1,0,1].flatMap((i,k)=>[
      box("Basket",bark,[i*.71,1.06,0],[.68,.12,.67]),
      ...Array.from({length:9},(_,n)=>round("Fruit",[gold,mint,red][k],
        [i*.71+(n%3-1)*.21,1.19+(n===4?.11:0),(Math.floor(n/3)-1)*.21],[.221,.225,.225])),
      ...sides.map(d=>tilt("Leaves",leaf,[i*.71+d*.066,1.437,0],[.14,.039,.07],[0,0,26*d])),
      tilt("Price tag",cream,[i*.71,.85,.51],[.36,.23,.04],[-12,0,0]),
      box("Price",bark,[i*.71,.86,.54],[.17,.038,.025]),
    ]),
  ]},
  {name:"Picnic table", category:"Town", parts:[
    ...sides.flatMap(s=>[
      box("Trestle",steel,[s*.79,.4,0],[.16,.8,.73]),
      box("Crossbar",steel,[s*.79,.35,0],[.16,.14,1.88]),
      box("Seat",wood,[0,.47,s*.78],[2.22,.1,.38]),
    ]),
    ...[-1,0,1].map(i=>box("Tabletop",wood,[0,.85,i*.32],[2.32,.1,.305])),
  ]},
  {name:"Mail kiosk", category:"Town", parts:[
    box("Foot",steel,[0,.08,0],[.74,.16,.6]),
    box("Pedestal",red,[0,.56,0],[.44,.8,.44]),
    box("Box",red,[0,1.25,0],[.86,.74,.68]),
    box("Hood",cream,[0,1.66,0],[.96,.1,.78]),
    box("Slot",ink,[0,1.41,.35],[.64,.095,.04]),
    box("Label",cream,[0,1.15,.35],[.33,.18,.035]),
  ]},
  {name:"Bus shelter", category:"Town", parts:[
    box("Rear wall",dark,[0,1.25,-.59],[2.94,2.5,.13]),
    ...sides.map(s=>box("Pillar",steel,[s*1.39,1.25,.55],[.13,2.5,.13])),
    box("Roof",leaf,[0,2.56,0],[3.1,.17,1.6]),
    box("Seat",wood,[0,.53,-.25],[2.5,.13,.58]),
    box("Route board",cream,[.78,1.52,-.5],[.79,1.28,.06]),
    ...[0,1,2,3].map(i=>box("Route",i%2?red:dark,[.78,1.92-.23*i,-.45],[.54,.07,.04])),
    box("Strip",gold,[0,2.44,.32],[2.54,.08,.08],1.2),
  ]},
  {name:"Desert cactus", category:"Nature", parts:[
    shaft("Stem",leaf,[0,1.19,0],[.48,2.38,.48]),
    round("Crown",leaf,[0,2.38,0],[.48,.47,.48]),
    ...sides.flatMap(s=>[
      shaft("Branch",dark,[s*.43,1.08+s*.25,0],[.32,.65,.32],[0,0,90]),
      shaft("Tip",leaf,[s*.68,1.45+s*.25,0],[.33,.74,.33]),
      ...[1.08,1.82].map(y=>round("Joint",leaf,[s*.68,y+s*.25,0],[.33,.33,.33])),
      round("Bloom",pink,[s*.68,2+s*.25,0],[.19,.18,.19]),
    ]),
    ...Array.from({length:9},(_,i)=>shaft("Rib",mint,[.225*Math.sin(i*.698),1.22,.225*Math.cos(i*.698)],[.05,2.34,.05])),
    round("Bud",gold,[0,2.61,0],[.26,.18,.26]),
  ]},
  {name:"Blossom tree", category:"Nature", parts:[
    taper("Trunk",bark,[0,1.17,0],[.5,2.34,.49],[0,0,0]),
    ...sides.flatMap(s=>[
      taper("Limb",bark,[s*.54,1.72+s*.21,0],[.29,1.68,.29],[0,0,-s*51]),
      taper("Fork",bark,[s*.89,2.09+s*.21,.26],[.18,.92,.18],[43,0,-s*12]),
    ]),
    ...[[-1,2.26,.12,1.58],[1.02,2.68,.16,1.73],[.08,2.93,-.54,2.05],[-.23,3.36,.33,1.94]].flatMap(([x,y,z,w])=>[
      round("Shadow petals",rose,[x,y,z],[w,.91,w*.89]),
      round("Blossoms",pink,[x-.18,y+.31,z+.14],[w*.88,.99,w*.8]),
      round("Blossoms","#e77691",[x+.39,y+.25,z+.24],[w*.67,.84,w*.6]),
      round("Sunlit petals","#ffc8bf",[x-.24,y+.59,z+.23],[w*.67,.57,w*.55]),
    ]),
    ...Array.from({length:12},(_,i)=>round("Fallen petals",i%2?pink:rose,
      [Math.cos(i*2.4)*(.4+.08*i),.018,Math.sin(i*2.4)*(.4+.08*i)],[.14,.035,.09])),
  ]},
  {name:"Mushroom patch", category:"Nature", parts:[
    ...[-1,0,1].flatMap((i,n)=>{
      const h=[.34,.76,.5][n], x=i*.53, z=i? .22:-.18;
      return [taper("Stem",cream,[x,h/2,z],[.2,h,.2]),
        round("Gills",cream,[x,h-.02,z],[.53,.15,.53]),
        round("Cap",red,[x,h+.057,z],[.6,.32,.6]),
        ...[0,1,2,3,4].map(j=>round("Spot",cream,[x+.18*Math.sin(j*1.257),h+.176,z+.18*Math.cos(j*1.257)],[.105,.05,.105])),
        round("Crown",cream,[x,h+.214,z],[.136,.036,.136])];
    }),
  ]},
  {name:"Trail marker", category:"Nature", parts:[
    box("Post",wood,[0,1.03,0],[.17,2.06,.17]),
    ...sides.flatMap(s=>[
      box("Sign",s>0?leaf:brass,[s*.36,1.5+s*.24,.15],[1.18,.34,.12]),
      box("Tip",s>0?leaf:brass,[s*1.02,1.5+s*.24,.15],[.15,.18,.12]),
      box("Stripe",cream,[s*.39,1.5+s*.24,.22],[.59,.055,.025]),
    ]),
  ]},
  {name:"Fire pit", category:"Nature", parts:[
    shaft("Ash",ink,[0,.026,0],[1.42,.052,1.42]),
    ...Array.from({length:11},(_,i)=>round("River stone",[slate,steel,"#807277"][i%3],
      [.73*Math.sin(i*.571),.17,.73*Math.cos(i*.571)],[.49,.34,.39],[0,i*360/11,0])),
    ...sides.flatMap(s=>[
      shaft("Charred log",bark,[0,.17,s*.22],[.21,1.09,.21],[0,0,90]),
      shaft("Split log",wood,[s*.2,.31,0],[.17,1.03,.17],[90,0,0]),
    ]),
    {...embers,components:{...embers.components,point_light:{color:[1,.39,.09],intensity:6,range:4,shadows:false},
      particles:{look:"fire",color:[1,.46,.12],glow:2,rate:28,lifetime:.86,speed:1.4,spread:18,size:.23,gravity:-.7}}},
  ]},
  {name:"Field generator", category:"Industrial", parts:[
    box("Skid",steel,[0,.12,0],[1.86,.24,1.15]),
    box("Motor",brass,[0,.68,0],[1.61,.9,1]),
    ...Array.from({length:6},(_,i)=>box("Vent",ink,[-.62+i*.14,.67,.51],[.077,.56,.045])),
    box("Controls",steel,[.51,.67,.53],[.47,.62,.13]),
    box("Readout",blue,[.51,.79,.61],[.34,.16,.04],1),
    shaft("Exhaust",steel,[-.54,1.29,-.24],[.2,.37,.2]),
  ]},
  {name:"Solar array", category:"Industrial", parts:[
    box("Base",steel,[0,.13,0],[1.28,.26,.86]),
    box("Mast",slate,[0,.77,0],[.24,1.18,.24]),
    tilt("Frame",steel,[0,1.82,0],[2.8,1.45,.15],[-32,0,0]),
    ...Array.from({length:12},(_,i)=>box("Cell",i%2?navy:sky,[(i%4-1.5)*.67,1.82+(Math.floor(i/4)-1)*.45,.09],[.64,.41,.045])),
  ]},
  {name:"Signal tower", category:"Industrial", parts:[
    taper("Foot",steel,[0,.21,0],[1.18,.42,1.18]),
    ...Array.from({length:7},(_,i)=>shaft("Mast",i%2?cream:red,[0,.69+i*.54,0],[.43,.54,.43])),
    ...sides.map(s=>box("Antenna",steel,[s*.4,3.22,0],[.38,.95,.23])),
    round("Beacon",red,[0,4.35,0],[.31,.3,.31],[0,0,0],3),
    ...sides.map(s=>shaft("Brace",steel,[s*.37,1,0],[.11,1.75,.11],[0,0,s*23])),
  ]},
  {name:"Cargo pallet", category:"Industrial", parts:[
    ...[-1,0,1].map(i=>box("Runner",wood,[i*.65,.08,0],[.17,.16,1.24])),
    ...Array.from({length:6},(_,i)=>box("Slat",wood,[0,.2,(i-2.5)*.22],[1.62,.08,.19])),
    ...sides.map(s=>box("Parcel",cream,[s*.36,.61,0],[.69,.74,1.1])),
    ...sides.map(s=>box("Binding",dark,[s*.36,.62,0],[.09,.78,1.14])),
  ]},
  {name:"Navigation console", category:"Industrial", parts:[
    box("Foot",steel,[0,.09,0],[1.18,.18,.88]),
    box("Column",navy,[0,.68,0],[.66,1.05,.54]),
    box("Keyboard",slate,[0,1.11,.14],[1.18,.14,.97]),
    box("Monitor",ink,[0,1.62,-.24],[1.31,.93,.26]),
    box("Display",navy,[0,1.65,-.1],[1.14,.68,.04],.25),
    ...[.65,.43,.58,.27].map((w,i)=>box("Telemetry",i===1?gold:blue,[-.48+w/2,1.86-i*.137,-.072],[w,.048,.018],1)),
    ...[.2,.34,.16].map((h,i)=>box("Signal",mint,[.26+i*.1,1.41+h/2,-.072],[.06,h,.018],.75)),
    ...[-1,0,1].map(i=>box("Key",i?cream:red,[i*.29,1.2,.34],[.21,.04,.16])),
  ]},
  {name:"Work light", category:"Lighting", parts:[
    shaft("Stand",steel,[0,.1,0],[.62,.2,.62]),
    ...sides.map(s=>shaft("Brace",steel,[s*.3,.49,0],[.085,1.09,.085],[0,0,s*33])),
    shaft("Mast",brass,[0,1.32,0],[.14,2.44,.14]),
    box("Yoke",steel,[0,2.52,0],[1.63,.13,.16]),
    ...sides.flatMap(s=>[
      box("Housing",brass,[s*.51,2.86,0],[.81,.61,.34]),
      box("Lens",cream,[s*.51,2.86,.19],[.68,.46,.055],2),
    ]),
    {...bulb,components:{...bulb.components,point_light:{color:[.76,.88,1],intensity:14,range:7,shadows:false}}},
  ]},
  {name:"Courtyard fountain", category:"Town", parts:[
    shaft("Stone footing",slate,[0,.09,0],[2.84,.18,2.84]),
    shaft("Water",blue,[0,.27,0],[2.43,.12,2.43],[0,0,0],.16),
    ...Array.from({length:16},(_,i)=>{
      const a=i*Math.PI/8;
      return tilt("Basin coping",i%2?cream:slate,[1.25*Math.sin(a),.28,1.25*Math.cos(a)],
        [.49,.22,.27],[0,i*22.5,0]);
    }),
    taper("Pedestal",slate,[0,.52,0],[.64,.56,.64]),
    taper("Upper bowl",cream,[0,.86,0],[.64,.21,.64],[180,0,0]),
    round("Water crown",blue,[0,.98,0],[.25,.26,.25],[0,0,0],.4),
    ...sides.flatMap(x=>sides.map(z=>round("Splash",blue,[x*.28,.36,z*.28],[.06,.1,.07]))),
  ]},
  {name:"Tile-roof kiosk", category:"Town", parts:[
    box("Stone footing",slate,[0,.09,0],[2.55,.18,1.84]),
    box("Cabinet",navy,[0,.59,0],[2.31,.87,1.56]),
    box("Service ledge",wood,[0,1.06,.55],[2.43,.1,.77]),
    box("Rear wall",leaf,[0,1.68,-.73],[2.31,1.22,.12]),
    ...sides.flatMap(x=>sides.map(z=>box("Post",wood,[x*1.08,1.63,z*.68],[.14,1.16,.14]))),
    ...sides.flatMap(side=>Array.from({length:10},(_,i)=>shaft("Glazed roof tile",
      [rose,red,"#ad594a"][i%3],[(i-4.5)*.244,2.42,side*.48],[.26,1.13,.22],[side*113,0,0]))),
    shaft("Ridge cap",red,[0,2.64,0],[.29,2.62,.29],[0,0,90]),
    box("Board",ink,[0,1.72,-.645],[.92,.57,.075]),
    ...[.56,.68,.42].map((w,i)=>box("Chalk lettering",cream,[0,1.84-i*.135,-.6],[w,.027,.021])),
  ]},
  {name:"Street clock", category:"Town", parts:[
    taper("Footing",steel,[0,.19,0],[.65,.38,.65]),
    shaft("Post",steel,[0,1.31,0],[.18,2.24,.18]),
    ...[.34,.53,2.35].map(y=>shaft("Collar",brass,[0,y,0],[.31,.1,.31])),
    shaft("Housing",steel,[0,2.78,0],[1,.25,1],[90,0,0]),
    ...sides.flatMap(z=>[
      shaft("Rim",brass,[0,2.78,z*.14],[.96,.09,.96],[90,0,0]),
      shaft("Face",cream,[0,2.78,z*.192],[.83,.021,.83],[90,0,0],.12),
      ...Array.from({length:12},(_,i)=>{
        const a=i*Math.PI/6;
        return tilt("Hour tick",ink,[Math.sin(a)*.34,2.78+Math.cos(a)*.34,z*.21],
          [.021,i%3===0?.084:.049,.018],[0,0,-i*30]);
      }),
      tilt("Minute hand",ink,[.12,2.85,z*.23],[.034,.29,.027],[0,0,-60]),
      tilt("Hour hand",ink,[-.086,2.84,z*.24],[.052,.23,.027],[0,0,57]),
    ]),
    round("Finial",brass,[0,3.33,0],[.15,.17,.15]),
  ]},
  {name:"Flower cart", category:"Town", parts:[
    box("Stand",steel,[.56,.305,0],[.16,.61,.5]),
    box("Tray",wood,[0,.71,0],[1.62,.19,1.02]),
    ...sides.flatMap(z=>[
      shaft("Tire",ink,[-.44,.36,z*.56],[.72,.14,.72],[90,0,0]),
      shaft("Wheel",brass,[-.44,.36,z*.65],[.55,.065,.55],[90,0,0]),
      shaft("Hub",steel,[-.44,.36,z*.7],[.19,.08,.19],[90,0,0]),
    ]),
    ...[-.5,0,.5].flatMap((x,i)=>[
      taper("Flower pot",red,[x,.92,0],[.39,.26,.39],[180,0,0]),
      shaft("Soil",bark,[x,1.06,0],[.34,.07,.34]),
      ...[-1,0,1].flatMap((s,j)=>{
        const h=.12+j*.059;
        return [shaft("Stem",leaf,[x+s*.085,1.08+h/2,s*.075],[.025,h,.025]),
          round("Petals",[pink,gold,"#f1eed2"][i],[x+s*.085,1.09+h,s*.075],[.14,.11,.15])];
      }),
    ]),
  ]},
  {name:"Pier beacon", category:"Lighting", parts:[
    taper("Stone footing",slate,[0,.2,0],[1.68,.4,1.68]),
    taper("Lighthouse tower",cream,[0,1.36,0],[1.28,1.97,1.28]),
    ...[.86,1.65].map((y,i)=>shaft("Paint band",red,[0,y,0],[1.16-i*.23,.18,1.16-i*.23])),
    box("Door",navy,[0,.73,.616],[.34,.7,.11]),
    shaft("Gallery",steel,[0,2.43,0],[1.22,.16,1.22]),
    ...Array.from({length:8},(_,i)=>shaft("Post",steel,
      [.54*Math.sin(i*Math.PI/4),2.62,.54*Math.cos(i*Math.PI/4)],[.068,.32,.068])),
    sculpt("torus","Gallery handrail",steel,[0,2.79,0],[1.19,.28,1.19]),
    beaconGlass,
    sculpt("cone","Copper hood",brass,[0,3.18,0],[.91,.54,.91]),
    round("Finial",steel,[0,3.48,0],[.12,.15,.12]),
  ]},
  {name:"Bell buoy", category:"Industrial", parts:[
    taper("Float",red,[0,.24,0],[1.58,.48,1.58],[180,0,0]),
    shaft("Deck",cream,[0,.5,0],[1.42,.13,1.42]),
    shaft("Bell",brass,[0,1.11,0],[.39,.39,.39]),
    ...sides.map(x=>shaft("Frame",red,[x*.31,1.02,0],[.105,1.03,.105],[0,0,x*21])),
    shaft("Bell yoke",steel,[0,1.41,0],[.097,.61,.097],[0,0,90]),
    round("Clapper",ink,[0,.88,0],[.12,.13,.12]),
    sculpt("torus","Eye",steel,[0,1.64,0],[.26,.22,.26],[90,0,0]),
  ]},
  {name:"Rope basket", category:"Industrial", parts:[
    shaft("Basket",wood,[0,.24,0],[.94,.48,.85]),
    ...[.09,.39,.49].map(y=>sculpt("torus","Willow rim",brass,[0,y,0],[1,.27,.92])),
    ...[.45,.54,.63].map((y,i)=>sculpt("torus","Hemp coil",cream,[0,y,0],[.78-i*.1,.34,.73-i*.08])),
    sculpt("torus","Handle",wood,[.28,.54,.06],[.33,.27,.33],[81,0,-18]),
    sculpt("torus","Handle",wood,[-.28,.54,.06],[.33,.27,.33],[81,0,18]),
  ]},
  {name:"Harbor cart", category:"Industrial", parts:[
    ...sides.map(z=>shaft("Tire",ink,[.37,.3,z*.49],[.6,.15,.6],[90,0,0])),
    ...sides.map(z=>shaft("Hub",brass,[.37,.3,z*.56],[.35,.056,.35],[90,0,0])),
    ...sides.map(z=>box("Shaft",wood,[-.36,.38,z*.42],[2.31,.12,.095])),
    box("Foot",steel,[-.85,.22,0],[.17,.44,.43]),
    box("Bed",navy,[.21,.56,0],[1.25,.28,.86]),
    ...sides.map(z=>box("Side slat",wood,[.21,.74,z*.39],[1.27,.12,.08])),
    ...sides.map(x=>box("End slat",wood,[.21+x*.58,.74,0],[.088,.12,.79])),
    ...[.07,.42].map(x=>taper("Cargo sack",cream,[x,.84,0],[.34,.42,.42],[180,0,0])),
  ]},
  {name:"Hilltop observatory", category:"Town", parts:[
    shaft("Foundation",slate,[0,.13,0],[3.32,.26,3.32]),
    shaft("Wall",cream,[0,.99,0],[2.92,1.46,2.92]),
    shaft("Upper cornice",navy,[0,1.74,0],[3.06,.12,3.06]),
    round("Copper dome",dark,[0,1.79,0],[2.96,2.03,2.96]),
    tilt("Observing slit",ink,[0,2.46,1.016],[.42,1.56,.15],[41,0,0]),
    shaft("Viewing tube",steel,[0,2.66,.96],[.45,1.04,.45],[56,0,0]),
    shaft("Viewing rim",brass,[0,2.97,1.41],[.51,.17,.51],[56,0,0]),
    shaft("Objective",blue,[0,3.026,1.49],[.35,.045,.35],[56,0,0],.25),
    box("Door",navy,[0,.71,1.438],[.69,.91,.15]),
    box("Lintel",wood,[0,1.19,1.485],[.86,.12,.17]),
    box("Step",slate,[0,.08,1.62],[.9,.16,.29]),
    ...sides.map(x=>tilt("Window",blue,[x*1.02,.98,1.035],[.34,.38,.062],[0,x*44,0],.45)),
  ]},
  {name:"Stargazing rail", category:"Town", parts:[
    ...sides.map(x=>box("Stone foot",slate,[x*.94,.11,0],[.39,.22,.5])),
    ...sides.map(x=>tilt("Post",steel,[x*.94,.7,0],[.155,1.15,.15],[0,0,x*4])),
    ...[.71,1.23].map(y=>box("Handrail",wood,[0,y,0],[2.22,.15,.18])),
    ...[-.6,0,.6].map(x=>box("Baluster",steel,[x,.96,0],[.051,.55,.07])),
    ...sides.map(x=>round("Cap",brass,[x,1.36,0],[.15,.17,.15])),
  ]},
  {name:"Star chart stand", category:"Town", parts:[
    taper("Plinth",navy,[0,.11,0],[.68,.22,.65]),
    shaft("Pedestal",steel,[0,.6,0],[.18,.98,.18]),
    tilt("Chart case",steel,[0,1.16,0],[1.17,.81,.135],[-28,0,0]),
    tilt("Chart",navy,[0,1.194,.066],[1.06,.7,.034],[-28,0,0]),
    ...[[-.37,.16],[-.1,.24],[.14,.06],[.22,-.15],[.42,-.09],[-.24,-.17]].map(([x,y],i)=>
      round("Star",i===2?gold:cream,[x,1.21+y*.88,.105-y*.47],[.071,.07,.051],[0,0,0],.5)),
    tilt("Base line",blue,[0,.972,.23],[.87,.018,.024],[-28,0,0],.24),
  ]},
  {name:"Weather mast", category:"Industrial", parts:[
    taper("Footing",slate,[0,.14,0],[.72,.28,.72]),
    shaft("Mast",steel,[0,1.26,0],[.118,2.32,.118]),
    box("Sensor housing",cream,[0,1.83,.16],[.39,.34,.32]),
    ...[1.74,1.82,1.9].map(y=>box("Vents",ink,[0,y,.331],[.29,.023,.037])),
    shaft("Rotor spindle",brass,[0,2.53,0],[.14,.48,.14]),
    ...[0,1,2].flatMap(i=>{
      const a=i*2*Math.PI/3;
      return [
        tilt("Rotor arm",steel,[.255*Math.sin(a),2.68,.255*Math.cos(a)],[.059,.059,.51],[0,i*120,0]),
        round("Cup",red,[.53*Math.sin(a),2.68,.53*Math.cos(a)],[.26,.18,.26]),
      ];
    }),
    round("Top cap",brass,[0,2.78,0],[.15,.12,.15]),
  ]},
  {name:"Creek footbridge", category:"Town", parts:[
    box("Deck",wood,[0,.23,0],[2.1,.24,9.7]),
    ...sides.flatMap(x=>[
      box("Stringer",bark,[x*.82,.125,0],[.22,.25,9.83]),
      ...[-4.5,-2.25,0,2.25,4.5].map(z=>box("Rail post",wood,[x*.98,.71,z],[.135,.88,.15])),
      box("Handrail",wood,[x*.98,1.18,0],[.13,.14,9.62]),
      box("Lower rail",bark,[x*.98,.73,0],[.095,.085,9.49]),
    ]),
    ...Array.from({length:24},(_,i)=>box("Deck board",i%4===0?"#bb8057":wood,
      [0,.365,(i-11.5)*.401],[2.1,.035,.39])),
    ...sides.map(s=>tilt("End ramp",wood,[0,.2025,s*5.19],[2.14,.115,.79],[s*22,0,0])),
  ]},
  {name:"Stream gauge", category:"Industrial", parts:[
    taper("Anchor",slate,[0,.13,0],[.62,.26,.5]),
    box("Galvanized post",steel,[0,1.02,0],[.14,1.84,.15]),
    box("Scaled plate",cream,[0,1.11,.089],[.24,1.4,.032]),
    ...Array.from({length:11},(_,i)=>box("Depth graduation",i%5===0?red:ink,
      [i%5===0?0:.052,.49+i*.121,.11],[i%5===0?.19:.075,.027,.016])),
    round("Reflector",gold,[0,2.02,.088],[.14,.15,.07],[0,0,0],.32),
  ]},
  {name:"Rescue ladder", category:"Industrial", parts:[
    ...sides.flatMap(x=>[
      box("Foot plate",steel,[x*.41,.05,0],[.25,.1,.37]),
      box("Rail",red,[x*.41,1.04,0],[.12,1.98,.13]),
      round("Rail cap",cream,[x*.41,2.07,0],[.14,.14,.15]),
    ]),
    ...Array.from({length:7},(_,i)=>shaft("Grip rung",i%3===0?cream:steel,[0,.22+i*.27,0],
      [.075,.83,.075],[0,0,90])),
  ]},
  {name:"Foam boom", category:"Industrial", parts:[
    shaft("Tow line",bark,[0,.16,0],[.052,3.55,.052],[0,0,90]),
    ...[-1.38,-.69,0,.69,1.38].flatMap((x,i)=>[
      shaft("Foam float",i%2===0?amber:red,[x,.17,0],[.34,.57,.34],[0,0,90]),
      ...sides.map(s=>shaft("Reflective collar",cream,[x+s*.184,.175,0],[.35,.052,.35],[0,0,90])),
    ]),
  ]},
  {name:"Sluice gate", category:"Industrial", parts:[
    ...sides.flatMap(x=>[
      box("Foot",slate,[x*.89,.1,0],[.5,.2,.62]),
      box("Guide post",steel,[x*.89,1.38,0],[.22,2.6,.23]),
      box("Gate track",brass,[x*.775,1.03,.045],[.067,1.6,.11]),
    ]),
    box("Gate panel",dark,[0,.84,0],[1.56,1.27,.13]),
    ...[.36,.81,1.28].map(y=>box("Stiffener",steel,[0,y,.085],[1.57,.09,.075])),
    box("Headstock",steel,[0,2.6,0],[2.02,.19,.32]),
    shaft("Lift screw",brass,[0,2.12,0],[.09,1.65,.09]),
    sculpt("torus","Handwheel",red,[0,2.98,0],[.57,.22,.57]),
    box("Wheel spoke",red,[0,2.98,0],[.49,.05,.062]),
    box("Wheel spoke",red,[0,2.98,0],[.062,.05,.49]),
  ]},
  {name:"Riprap bank", category:"Nature", parts:[
    ...[
      [-1.17,.04,.88,.47,.64,0],[-.36,-.19,1.05,.68,.75,29],[.57,.16,1.0,.57,.76,-24],
      [1.34,-.09,.86,.39,.62,45],[-.91,.46,.64,.3,.53,57],[.13,.44,.72,.44,.49,-36],
      [1.01,.39,.58,.31,.51,12],
    ].map(([x,z,sx,sy,sz,yaw],i)=>taper("Armor stone",i%3===0?steel:slate,
      [x,sy/2,z],[sx,sy,sz],[0,yaw,0])),
  ]},
];

// Keep set members as editable subgroups. Flatten translations only for the
// isometric thumbnails, which share individual prop meshes without cloning.
function kit(name, layout) {
  const members = layout.map(([title,x,z])=>({
    prop:props.find(item=>item.name===title), position:[x,0,z],
  }));
  const parts = members.flatMap(({prop,position})=>prop.parts.map(({components,transform})=>({
    components,transform:{...transform,position:transform.position.map((v,i)=>v+position[i])},
  })));
  return {name, category:"Sets", parts, members};
}

export const kits = [
  kit("Spillway works", [["Sluice gate",0,-.67],["Riprap bank",-.45,1.25],
    ["Stream gauge",1.81,.42],["Work light",-1.93,-.72]]),
  kit("Falls station", [["Rescue ladder",-.8,-.8],["Foam boom",.2,1.15],
    ["Stream gauge",2.08,.12],["Harbor lamp",-2.02,-.3]]),
  kit("Creek crossing", [["Creek footbridge",0,0],["Stream gauge",1.8,3.6],
    ["Trail marker",-1.8,5.1],["Harbor lamp",1.7,-5.1],["Cedar planter",-1.75,-4.64]]),
  kit("Stargazing terrace", [["Hilltop observatory",0,-1.4],["Star chart stand",2.24,.55],
    ["Weather mast",-2.42,-1.24],["Stargazing rail",.08,2.25],["Park bench",-2.19,.83]]),
  kit("Harbor lookout", [["Pier beacon",0,-2],["Harbor cart",-2,.1],["Bell buoy",2,-.15],
    ["Rope basket",1.2,1.65],["Dock fence",-1.2,-2.15]]),
  kit("Clock square", [["Courtyard fountain",0,.4],["Tile-roof kiosk",-2.1,-1.9],["Street clock",2,-1.5],
    ["Flower cart",2.1,1.45],["Park bench",-2.1,1.4]]),
  kit("Night market", [["Market stall",0,-1],["Harbor lamp",-1.9,-.5],["Cedar planter",1.95,-.8],
    ["Picnic table",.6,1.65],["Mail kiosk",-1.7,1.5]]),
  kit("Forest camp", [["Alpine fir",-2,-1.65],["Blossom tree",1.65,-1.9],["Park bench",-.55,-.8],
    ["Fire pit",0,1.05],["Mushroom patch",1.72,1.46],["Trail marker",-2.1,.84]]),
  kit("Relay station", [["Signal tower",-2,-1.65],["Solar array",.5,-1.9],["Field generator",1.7,-.2],
    ["Navigation console",-.3,.08],["Power cell",-1.96,.23],["Road barrier",.8,1.65]]),
  kit("Freight yard", [["Transit arch",0,-1.9],["Work light",2,-1.1],["Cargo pallet",-1.55,0],
    ["Freight case",1.2,.26],["Road barrier",-1,1.68]]),
];

export function propTree(prop, position) {
  const children = prop.members
    ? prop.members.map(member=>propTree(member.prop,member.position.slice()))
    : structuredClone(prop.parts);
  return {name:prop.name, transform:{position,rotation:[0,0,0],scale:[1,1,1]}, children};
}

export function findProps(query,category,style="Stylized") {
  const words = query.toLowerCase().trim().split(/\s+/);
  if (style !== "Stylized") return (style==="Workshop" ? workshop : realistic).filter(({name,tags})=>
    words.every(word=>(name+" "+tags).toLowerCase().includes(word)));
  return [...props,...kits].filter(item=>{
    if (category !== "All" && item.category !== category) return false;
    const text = [item.name,item.category,...(item.members ?? []).map(m=>m.prop.name),
      item.parts.some(p=>p.components.point_light) ? "lit light" : "",
      item.parts.some(p=>p.components.particles) ? "particles" : ""].join(" ").toLowerCase();
    return words.every(word=>text.includes(word));
  });
}

export function objectCount(prop) {
  if (prop.file) return 1;
  return 1 + prop.parts.length + (prop.members?.length ?? 0);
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

// CC0 models, packaged with their texture maps. See docs/PROP_SOURCES.md.
export const realistic = [
  ["Portable generator","portable_generator","industrial power"],
  ["Lounge chair","mid_century_lounge_chair","leather furniture interior"],
  ["Film camera","Camera_01","vintage photography"],
  ["Wooden crate","wooden_crate_01","storage chest freight"],
  ["Tree stump","tree_stump_01","forest nature wood"],
  ["Boulder","boulder_01","nature rock stone"],
  ["Steel drum","Barrel_01","red barrel industrial"],
  ["Red apple","food_apple_01","fruit food market"],
].map(([name,file,tags])=>({name,file,tags,folder:"realistic"}));

export const workshop = [
  ["Signal lantern","signal-lantern","lamp brass enamel camping"],
  ["Station clock","station-clock","time dial vintage"],
  ["Camp kettle","camp-kettle","kitchen red tea enamel"],
  ["Ribbon mic","ribbon-mic","microphone music recording nickel"],
  ["Kiln vase","kiln-vase","ceramic pottery celadon"],
  ["Cable reel","cable-reel","cord workshop industrial"],
  ["Pressure gauge","pressure-gauge","dial brass meter industrial"],
  ["Handwheel valve","handwheel-valve","water valve plumbing industrial"],
  ["Inspection mirror","inspection-mirror","optics lens reflector brass"],
  ["Harbor capstan","harbor-capstan","marine dock mooring winch"],
  ["Deck vent","deck-vent","marine ship ventilation cowl"],
  ["Signal float","signal-float","marine buoy marker fishing"],
  ["Survey telescope","survey-telescope","observatory optics tripod science"],
  ["Balance weight","balance-weight","brass scale calibration science"],
  ["Amber dropper","amber-dropper","bottle glass laboratory science"],
  ["Rescue ring","rescue-ring","water safety lifebuoy marine foam"],
  ["Sampling canister","sampling-canister","water field test steel laboratory"],
  ["Intake strainer","intake-strainer","water pipe pump screen plumbing"],
  ["Mooring bollard","mooring-bollard","marine dock pier iron cleat"],

].map(([name,file,tags])=>({name,file,tags,folder:"workshop"}));

export const previewPath = prop=>prop.file ? prop.folder+"/"+prop.file : "stylized/"+prop.name.toLowerCase().replaceAll(" ","-");
