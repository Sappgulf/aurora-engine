const paint = (at,radius,ground) => ({at,radius,brush:{tool:"paint",ground}});
const level = (at,radius,height,strength=1) => ({at,radius,brush:{tool:"flatten",height,strength}});
const raise = (at,radius,amount) => ({at,radius,brush:{tool:"raise",amount}});
const hills = (at,radius,amount,scale,seed) => ({at,radius,brush:{tool:"hills",amount,scale,seed}});

export const landscapeStyles = ["Landscape","Alpine pass","Red rock basin","Mossy lake"];

export function waterSheet({
  name="Water surface", position=[0,0,0], extent=20, color=[.075,.42,.49],
}={}) {
  return {
    name,
    transform:{position,rotation:[0,0,0],scale:[extent,1,extent]},
    components:{mesh:{shape:"plane",surface:"water",color,roughness:.18,metallic:.11,emission:0}},
  };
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
    default:
      return {strokes:[
        hills([0,0],100,9,34,seed),level([0,0],16,0),paint([0,0],7,"dirt"),
      ]};
  }
}
