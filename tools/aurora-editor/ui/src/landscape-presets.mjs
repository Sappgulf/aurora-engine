const paint = (at,radius,ground) => ({at,radius,brush:{tool:"paint",ground}});
const level = (at,radius,height,strength=1) => ({at,radius,brush:{tool:"flatten",height,strength}});
const raise = (at,radius,amount) => ({at,radius,brush:{tool:"raise",amount}});
const hills = (at,radius,amount,scale,seed) => ({at,radius,brush:{tool:"hills",amount,scale,seed}});

export const landscapeStyles = ["Landscape","Alpine pass","Red rock basin","Mossy lake","Willow river","Cascade gorge","Coastal dunes","Granite tarn","Flooded quarry","Salt marsh","Limestone terraces"];

export function waterSheet({
  name="Water surface", position=[0,0,0], extent=20, length=extent, rotation=[0,0,0],
  surface="water", color=[.075,.42,.49], roughness=.22,
}={}) {
  return {
    name,
    transform:{position,rotation,scale:[extent,1,length]},
    components:{mesh:{shape:"plane",surface,color,roughness,metallic:0,emission:0}},
  };
}

export function riverSheet(options={}) {
  return waterSheet({name:"River section",extent:12,length:24,surface:"river",...options});
}

export function waterfallGroup({position=[0,0,0],width=5,height=7,pool=true}={}) {
  const slope=63, radians=slope*Math.PI/180;
  const length=height/Math.sin(radians);
  const foot=[0,-height/2,-length*Math.cos(radians)/2];
  const children=[
    waterSheet({name:"Falling sheet",extent:width,length,rotation:[-slope,0,0],
      surface:"waterfall",color:[.34,.69,.78],roughness:.21}),
  ];
  if (pool) children.push(waterSheet({name:"Plunge pool", position:[0,foot[1]-.08,foot[2]-width*.55],
    extent:width*2.55,length:width*2.6,color:[.076,.39,.48]}));
  return {name:"Waterfall",transform:{position,rotation:[0,0,0],scale:[1,1,1]},components:{},children};
}

export function landscapeStyle(name,seed) {
  switch (name) {
    case "Alpine pass":
      return {
        layers:[{plant:"pine",density:.9,scale:1.3,seed:6,ground:"rock"},
          {plant:"rock",density:1.1,scale:1.2,seed:9,ground:"gravel"}],
        strokes:[
          hills([0,0],102,17,29,seed),paint([0,0],100,"snow"),
          raise([-22,-24],32,16),raise([21,-27],32,20),
          level([0,8],19,0),paint([0,8],12,"gravel"),
          paint([-24,-7],17,"rock"),paint([20,-9],16,"rock"),
          level([0,-17],12,-2),paint([0,-17],10,"ice"),
        ],
      };
    case "Red rock basin":
      return {
        layers:[{plant:"rock",density:1.5,scale:1.1,seed:4,ground:"rock"},
          {plant:"bush",density:1.2,scale:.7,seed:9,ground:"sand"}],
        strokes:[
          hills([0,0],100,10,23,seed),paint([0,0],100,"clay"),
          raise([-30,-16],26,14),raise([27,1],26,17),
          paint([-30,-16],23,"rock"),paint([27,1],23,"rock"),
          level([0,8],17,0),paint([0,8],16,"sand"),paint([-6,-16],11,"gravel"),
        ],
      };
    case "Mossy lake":
      return {
        layers:[{plant:"pine",density:1.3,scale:1.2,seed:5,ground:"moss"},
          {plant:"rock",density:1.1,scale:.9,seed:7,ground:"gravel"}],
        children:[waterSheet({name:"Lake water",position:[0,-1.6,-6],extent:50})],
        strokes:[
          hills([0,0],100,7,38,seed),paint([0,0],100,"moss"),
          level([0,-6],42,0),raise([0,-6],30,-9),paint([0,-6],26,"sand"),
          paint([0,21],9,"gravel"),level([0,27],11,0),
        ],
      };
    case "Willow river": {
      const bends = [-42,-32,-22,-12,-2,8,18,28,38,46];
      return {
        layers:[{plant:"tree",density:1.05,scale:1.5,seed:15,ground:"moss"},
          {plant:"flowers",density:3.3,scale:.9,seed:9,ground:"grass"},
          {plant:"rock",density:.75,scale:.9,seed:27,ground:"gravel"}],
        children:[riverSheet({name:"Valley river",position:[0,-1.45,3],extent:22,length:84,color:[.062,.31,.36]})],
        strokes:[hills([0,0],100,6,36,seed),paint([0,0],100,"grass"),
          ...bends.flatMap(z=>[
            level([0,z],18,-3.2,.94),paint([0,z],12,"silt"),
            paint([-13,z+2],4,"gravel"),paint([15,z],4.5,"moss"),
          ]),level([0,-43],11,1),level([0,48],11,1),
        ],
      };
    }
    case "Cascade gorge":
      return {
        layers:[{plant:"pine",density:1.0,scale:1.35,seed:11,ground:"moss"},
          {plant:"rock",density:1.4,scale:1.25,seed:12,ground:"basalt"}],
        children:[
          riverSheet({name:"Upper stream",position:[0,5.75,14],extent:10,length:19.2,color:[.096,.42,.51]}),
          waterfallGroup({position:[0,1.05,2],width:6,height:9.4,pool:false}),
          waterSheet({name:"Lower pool",position:[0,-3.7,-12],extent:29,length:32,color:[.054,.35,.43]}),
        ],
        strokes:[hills([0,0],100,6,35,seed),paint([0,0],100,"moss"),
          raise([0,21],27,14),raise([-10,9],17,9),raise([11,10],17,11),
          paint([0,11],26,"basalt"),level([0,16],13,4.2),level([0,8],9,4.7),
          level([0,4],6,3.4),level([0,1],6,-4.7),
          level([0,-13],23,-7.8),paint([0,-13],20,"gravel"),
          level([0,-34],12,0.4),paint([0,-32],11,"silt"),
        ],
      };
    case "Coastal dunes":
      return {
        layers:[{plant:"grass",density:11,scale:.75,seed:25,ground:"gravel"},
          {plant:"rock",density:1.1,scale:1.3,seed:77,ground:"basalt"}],
        children:[waterSheet({name:"Coastal shallows",position:[0,-1.9,-94],extent:190,length:164,color:[.07,.52,.56]})],
        strokes:[hills([0,11],101,7,23,seed),paint([0,0],100,"sand"),
          ...[-46,-24,0,24,46].map(x=>level([x,-43],25,-5.2)),
          ...[-39,-16,11,37].map(x=>raise([x,12],19,5)),
          paint([-23,3],10,"gravel"),paint([23,7],14,"gravel"),paint([34,-16],10,"basalt"),
          level([0,25],12,0),
        ],
      };
    case "Granite tarn":
      return {
        layers:[{plant:"rock",density:1.5,scale:1.4,seed:17,ground:"basalt"},
          {plant:"pine",density:.6,scale:.95,seed:41,ground:"gravel"}],
        children:[waterSheet({name:"Glacial tarn",position:[0,-2.6,-5],extent:54,length:46,color:[.054,.4,.45]})],
        strokes:[hills([0,0],100,10,31,seed),paint([0,0],100,"snow"),
          raise([-31,-17],28,16),raise([28,-18],24,14),
          paint([-26,-10],22,"basalt"),paint([25,-9],22,"basalt"),
          level([0,-5],39,.65),raise([0,-5],28,-12),paint([0,-5],26,"rock"),
          paint([-15,8],11,"ice"),paint([0,17],15,"gravel"),level([0,26],13,0),
        ],
      };
    case "Flooded quarry":
      return {
        layers:[{plant:"rock",density:1.35,scale:1.2,seed:13,ground:"rock"},
          {plant:"bush",density:1.2,scale:.65,seed:32,ground:"clay"}],
        children:[
          riverSheet({name:"Spillway",position:[0,3.9,13],extent:7,length:14,color:[.086,.38,.41]}),
          waterfallGroup({position:[0,.5,5],width:6,height:6.8,pool:false}),
          waterSheet({name:"Quarry pool",position:[0,-2.95,-9],extent:41,length:32,color:[.065,.32,.37]}),
        ],
        strokes:[hills([0,0],100,7,29,seed),paint([0,0],100,"clay"),
          level([0,-8],38,2),paint([0,-8],35,"rock"),
          level([0,-8],30,-1.8),paint([0,-8],28,"gravel"),
          level([0,-8],23,-7.4),paint([0,-8],20,"silt"),
          raise([0,15],17,9),level([0,15],13,3.35),level([0,8],8,3.35),
          level([0,3],5,-4.5),paint([0,13],12,"basalt"),
          level([0,-37],13,0),paint([0,-37],10,"dirt"),
        ],
      };
    case "Salt marsh":
      return {
        layers:[{plant:"grass",density:19,scale:1.1,seed:39,ground:"moss"},
          {plant:"grass",density:12,scale:.79,seed:72,ground:"silt"},
          {plant:"rock",density:.58,scale:.8,seed:76,ground:"gravel"}],
        children:[waterSheet({name:"Tidal flats",position:[0,-1.62,0],extent:119,length:119,color:[.12,.34,.31],roughness:.29})],
        strokes:[hills([0,0],100,4,27,seed),level([0,0],97,-.35),paint([0,0],100,"silt"),
          ...[[-35,-29],[-15,-16],[-3,0],[17,19],[38,38]].flatMap(at=>[level(at,19,-3.8),paint(at,12,"sand")]),
          ...[[22,-10],[7,-29],[-29,9],[-9,29],[24,42]].flatMap(at=>[
            raise(at,16,3.2),paint(at,12,"moss"),
          ]),paint([24,6],10,"gravel"),level([17,46],12,.6),
        ],
      };
    case "Limestone terraces":
      return {
        layers:[{plant:"rock",density:1.45,scale:1.19,seed:57,ground:"rock"},
          {plant:"bush",density:1.9,scale:.75,seed:13,ground:"moss"},
          {plant:"grass",density:8,scale:.78,seed:31,ground:"grass"}],
        children:[
          waterSheet({name:"Upper spring",position:[0,5.35,18],extent:21,length:22,color:[.16,.52,.48]}),
          waterfallGroup({position:[0,3.35,7],width:6.3,height:4,pool:false}),
          waterSheet({name:"Middle terrace",position:[0,1.3,1],extent:20,length:16,color:[.10,.47,.43]}),
          waterfallGroup({position:[0,-.38,-7],width:6.8,height:3.4,pool:false}),
          waterSheet({name:"Lower terrace",position:[0,-2.13,-17],extent:28,length:23,color:[.075,.44,.42]}),
        ],
        strokes:[hills([0,0],100,6,36,seed),paint([0,0],100,"grass"),
          raise([0,18],33,10),paint([0,7],36,"rock"),
          level([0,19],16,4.4),paint([0,18],15,"sand"),
          level([0,1],13,-.5),paint([0,1],12,"sand"),
          level([0,-18],18,-5.7),paint([0,-18],16,"sand"),
          ...[-1,1].flatMap(side=>[
            raise([side*8,8],6.8,4.4),paint([side*8,8],6,"rock"),
            raise([side*8,-5],6.4,4.1),paint([side*8,-5],5.9,"rock"),
          ]),
          paint([-18,6],11,"moss"),paint([16,-6],11,"moss"),
          level([0,-36],13,0),paint([0,-36],11,"gravel"),
        ],
      };
    default:
      return {strokes:[
        hills([0,0],100,9,34,seed),level([0,0],16,0),paint([0,0],7,"dirt"),
      ]};
  }
}
