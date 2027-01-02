// Original workshop props. Profiles are [height, radius] pairs in centimeters.
// Rotate a profile about Y, then orient the piece in the assembly.
import { PNG } from "pngjs";
import { mkdir, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const folder = fileURLToPath(new URL("../tools/aurora-editor/ui/public/workshop/",import.meta.url));
const {cos,sin,PI} = Math, tau = 2*PI;
const brass = ["Brushed brass",.88,.39,[207,146,67]];
const bronze = ["Patinated bronze",.74,.5,[103,68,44]];
const black = ["Blackened steel",.65,.43,[47,53,57]];
const ivory = ["Porcelain",0,.28,[245,228,185]];
const ember = ["Opal diffuser",0,.38,[255,187,85],[1,.35,.07]];
const enamel = ["Petrol enamel",.18,.26,[24,102,102]];
const glaze = ["Celadon glaze",.05,.22,[91,163,141]];
const red = ["Oxblood lacquer",.17,.3,[154,42,37]];
const cord = ["Braided cord",0,.85,[185,105,48]];
const nickel = ["Nickel",.86,.29,[188,189,183]];

function texture(material) {
  const png = new PNG({width:256,height:128});
  let seed = 7165;
  const random = ()=>((seed=Math.imul(seed,1664525)+1013904223>>>0)/4294967296);
  for (let y=0;y<png.height;y++) {
    const brushed = material[1]>.5 ? random()*.13 : 0;
    for (let x=0;x<png.width;x++) {
      const u = x/png.width*tau, v = y/png.height*tau;
      const waves = Math.sin(3*u+sin(v*4))+cos(5*v+sin(8*u))+sin(10*u+3*v);
      const wear = random()<.009 ? .42 : 1;
      const grain = (.94+.14*random()-.04*waves-brushed)*wear;
      const slip = material===glaze && Math.abs(sin(4*v+.95*cos(12*u)))<.16;
      const base = slip ? ivory[3] : material[3];
      const i=(y*png.width+x)*4;
      for (let k=0;k<3;k++) png.data[i+k]=Math.min(255,Math.round(base[k]*grain));
      png.data[i+3]=255;
    }
  }
  return PNG.sync.write(png);
}

function assembly() {
  const groups = new Map();
  function turn(mat,profile,x=0,y=0,z=0,tilt=0,pitch=0,n=48,yaw=0,span=tau) {
    if (!groups.has(mat)) groups.set(mat,{positions:[],uv:[],indices:[]});
    const {positions,uv,indices} = groups.get(mat);
    const start = positions.length/3;
    for (const [j,[height,r]] of profile.entries()) {
      for (let i=0;i<=n;i++) {
        const a=span*i/n, dx=r*cos(a), dz=r*sin(a);
        const px=dx*cos(tilt)-height*sin(tilt), py=height*cos(tilt)+dx*sin(tilt);
        const pz=py*sin(pitch)+dz*cos(pitch);
        const heightY=py*cos(pitch)-dz*sin(pitch);
        positions.push((x+px*cos(yaw)+pz*sin(yaw))/100,(y+heightY)/100,(z+pz*cos(yaw)-px*sin(yaw))/100);
        uv.push(i/n,j/(profile.length-1));
        if (j && i) {
          const d=start+j*(n+1)+i, b=d-n-1;
          indices.push(b-1,d-1,d,b-1,d,b);
        }
      }
    }
  }
  function disc(mat,r,h,x,y,z,pitch=0,n=40) {
    const bevel=Math.min(.24,h*.24,r*.14);
    turn(mat,[[0,0],[0,r-bevel],[bevel,r],[h-bevel,r],[h,r-bevel],[h,0]],x,y,z,0,pitch,n);
  }
  function rod(mat,x,y,x2,y2,z,r) {
    const h=Math.hypot(x2-x,y2-y);
    turn(mat,[[-r*.4,0],[0,r],[h,r],[h+r*.4,0]],x,y,z,-Math.atan2(x2-x,y2-y),0,12);
  }
  return {groups,turn,disc,rod};
}

const models = {
  "signal-lantern"({turn,disc,rod}) {
    turn(enamel,[[0,0],[0,8],[.5,8.5],[1,8.5],[1.3,8],[3,7.8],[5,6.9],[5.5,6],[6,6],[6,0]]);
    disc(brass,8.2,.42,0,1.3,0);
    disc(bronze,6.6,1,0,5.6,0);
    turn(ember,[[6.5,3.8],[7,5],[8,5.7],[10,6],[12,5.8],[18,4.9],[21,5.1]]);
    for (const s of [-1,1]) {
      rod(enamel,s*6,4,s*8,7,0,.87);
      rod(enamel,s*8,7,s*8,20,0,.87);
      rod(enamel,s*8,20,s*4,24,0,.87);
      disc(brass,1.2,.9,s*8,19,.4,PI/2);
      rod(bronze,s*8,19,s*8,27,0,.22);
      rod(bronze,s*8,27,s*4,32,0,.22);
      for (const z of [-6,6]) rod(brass,s*4,6.3,-s*4,21,z,.17);
    }
    rod(black,-4,32,4,32,0,.65);
    turn(enamel,[[20.5,0],[20.5,7.4],[21,7.4],[22,5.4],[22.8,4],[24,4],[24.7,4.5],[25,3],[25.3,0]]);
    disc(brass,7.55,.42,0,20.6,0);
    disc(black,4.12,.67,0,22.85,0);
    disc(brass,1.3,.8,0,25,0);
    disc(brass,1.25,2,0,3.5,6.8,PI/2);
  },
  "kiln-vase"({turn,disc}) {
    disc(bronze,6.8,.72,0,0,0);
    turn(glaze,[[.5,0],[.5,6.4],[1,7.4],[3,9],[7,11],[10,11.7],[13,11.9],[16,11.5],[19,10.1],
      [21,8.7],[23,6.6],[25,5.4],[27,5],[30,4.9],[31,5.3],[31.6,5.7],[32,5.4],[32,4.8],
      [31.5,4.4],[27,4.4],[24,5.2],[20,8.5],[16,10.6],[10,10.7],[5,8],[2,6],[2,0]],0,0,0,0,0,80);
    for (const y of [26.9,27.6]) turn(brass,[[y,5.04],[y+.14,5.05]]);
    turn(ivory,[[31.2,5.51],[31.6,5.76],[32.04,5.45],[32.04,4.77]]);
  },
  "camp-kettle"({turn,disc,rod}) {
    disc(black,9.2,.75,0,0,0);
    turn(red,[[.5,0],[.5,9],[1.3,9.7],[4,9.7],[12,8.3],[15,7.4],[16,7.2],[16,0]]);
    disc(ivory,9.74,.45,0,2,0);
    disc(black,7.8,.65,0,15.7,0);
    turn(red,[[16,7.4],[16.6,7.4],[17,6.1],[18,4.6],[18.4,2],[18.4,0]]);
    disc(brass,1.2,1.2,0,18.3,0);
    disc(black,2.3,1.55,0,19.25,0);
    turn(red,[[0,4],[5,3.2],[10,2],[14,1.7],[15,2.1],[15.4,2.1],[15.4,1.7],[14,1.4],[4,2.2]],-6,6,0,.85);
    turn(black,[[13,0],[13,1.55],[15,1.87],[15.25,2.18],[15.6,2.17],[15.6,1.54],[15,1.42],[13,1.38]],-6,6,0,.85);
    rod(brass,6.8,14,13.2,15,0,.85);
    rod(black,13.2,15,14.8,13,0,1.04);
    rod(black,14.8,13,14.1,5,0,1.23);
    rod(brass,14.1,5,8.8,4,0,.89);
  },
  "station-clock"({disc,rod}) {
    for (const s of [-1,1]) {
      rod(brass,5*s,4,6*s,.6,0,.85);
      disc(black,1.4,.65,6*s,0,0);
    }
    disc(enamel,10,6,0,11,-3,PI/2,72);
    disc(brass,9.95,.8,0,11,2.95,PI/2,72);
    disc(black,9.41,.32,0,11,3.7,PI/2,72);
    disc(ivory,9.04,.2,0,11,4,PI/2,72);
    for(let i=0;i<60;i++) {
      const a=i*tau/60, r=i%5 ? 8.08 : 7.25;
      rod(black,r*sin(a),11+r*cos(a),8.55*sin(a),11+8.55*cos(a),4.24,i%5?.054:.16);
    }
    rod(black,0,11,-4.2,14,4.43,.32);
    rod(black,0,11,6.1,14.4,4.51,.21);
    rod(red,-.45,12.5,2.3,3.93,4.66,.09);
    disc(brass,.61,.62,0,11,4.27,PI/2);
    disc(brass,1.35,1,0,20.85,0);
  },
  "ribbon-mic"({disc,rod,turn}) {
    turn(black,[[0,0],[0,8],[.6,8.3],[1,8.3],[1.6,7.8],[2.4,4],[2.7,2],[2.7,0]]);
    disc(nickel,7.96,.2,0,1.49,0);
    disc(brass,1.8,2.5,0,2.45,0);
    disc(nickel,.92,8,0,4,0);
    rod(black,-6.8,12,6.8,12,0,.83);
    for (const s of [-1,1]) {
      rod(black,6.8*s,12,6.8*s,22,0,.77);
      rod(brass,4*s,21,8.1*s,21,0,1.13);
    }
    turn(black,[[14,0],[14,3],[15,4.4],[16,4.8],[26,4.8],[27,4.4],[28,3],[28,0]]);
    for (let i=0;i<13;i++) disc(nickel,5,.52,0,15.85+i*.84,0);
    for (const z of [-5,5]) rod(nickel,0,15.7,0,26.6,z,.48);
    disc(brass,3.25,.6,0,27.9,0);
    disc(red,1.45,.58,0,20.9,4.93,PI/2);
    disc(brass,.86,.16,0,20.9,5.46,PI/2);
  },
  "cable-reel"({disc,turn}) {
    for (const y of [0,20]) {
      disc(black,15,1.6,0,y,0);
      disc(enamel,14.3,.45,0,y+.64,0);
      for (let i=0;i<8;i++) disc(brass,.62,.42,12*cos(i*PI/4),y+1.5,12*sin(i*PI/4),0,6);
    }
    disc(black,10,19,0,1.5,0);
    for(let i=0;i<20;i++){
      const y=2.1+i*.919;
      turn(cord,[[y-.5,9.8],[y-.42,10.33],[y-.24,10.6],[y,10.67],[y+.24,10.6],[y+.42,10.33],[y+.5,9.8]]);
    }
    turn(brass,[[21.6,5],[22.2,4.8],[22.2,3.36],[21.6,3.15]]);
  },
  "pressure-gauge"({disc,rod}) {
    disc(bronze,5.2,1.2,0,0,0);
    disc(black,1.8,4.2,0,1.2,0,0,6);
    disc(brass,7.4,3.3,0,10,-1.7,PI/2,72);
    disc(black,6.96,.36,0,10,1.55,PI/2,72);
    disc(ivory,6.5,.14,0,10,1.89,PI/2,72);
    for (let i=0;i<=40;i++) {
      const a=(-135+i*6.75)*PI/180, r=i%5===0?5.28:5.76;
      rod(black,r*sin(a),10+r*cos(a),6.06*sin(a),10+6.06*cos(a),2.05,i%5===0?.084:.033);
    }
    rod(red,-1.41,8.94,4.4,13.31,2.29,.105);
    disc(bronze,.61,.28,0,10,2.08,PI/2);
    for (const x of [-2.1,2.1]) disc(nickel,.31,.09,x,6.67,2.03,PI/2);
  },
  "handwheel-valve"({turn,disc,rod}) {
    disc(black,8,.95,0,0,0);
    disc(bronze,5.2,1.9,0,.95,0,0,8);
    turn(enamel,[[2.3,4.4],[3.4,5],[6,5.5],[8.5,4.7],[10.1,3.64],[11.3,3.64],[11.3,0]]);
    for (const z of [-6.7,5.5]) {
      disc(enamel,3.15,3.3,0,5.5,z<0?z:3,PI/2);
      disc(black,2.8,.19,0,5.5,z<0?z-.2:z+1.15,PI/2);
      disc(bronze,4.4,1.2,0,5.5,z,PI/2);
      for (const x of [-2.6,2.6]) for (const y of [3.55,7.45]) {
        disc(nickel,.44,1.45,x,y,z-.11,PI/2,6);
      }
    }
    disc(brass,1.8,2.7,0,10.95,0);
    disc(black,1.27,1.55,0,13.55,0);
    turn(red,[[13.75,5.65],[13.88,6.45],[14.35,6.86],[15.02,6.83],
      [15.44,6.3],[15.48,5.68],[15.13,5.45],[14.05,5.44],[13.75,5.65]]);
    for (const a of [0,tau/3,tau*2/3]) {
      turn(red,[[0,.64],[5.8,.43]],0,14.55,0,-PI/2,0,12,a);
    }
    disc(brass,1.52,.8,0,14.68,0,0,8);
  },
  "inspection-mirror"({turn,disc,rod}) {
    // Brass ring and brushed reflector on a knurled handle.
    turn(brass,[[0,4.4],[0,5.25],[.4,5.64],[1.19,5.64],[1.62,5.26],[1.62,4.72],
      [1.35,4.37],[0,4.4]],0,0,0,0,0,72);
    disc(nickel,4.35,.17,0,.27,0);
    turn(black,[[0,.89],[.45,1.04],[2.2,1.08],[6.8,.93],[7.3,.62],[7.4,0]],
      5.1,.99,0,-PI/2);
    rod(bronze,4.95,.99,7.1,.99,0,.68);
    for (const x of [8.1,8.45,8.8,9.15,9.5,9.85,10.2,10.55,10.9,11.25]) {
      turn(black,[[0,.96],[.1,1.11],[.23,1.12],[.3,.94]],x,.99,0,-PI/2,0,20);
    }
    turn(brass,[[0,.96],[.24,.96],[.55,0]],12,.99,0,-PI/2);
  },
  "harbor-capstan"({turn,disc}) {
    disc(black,16,2.1,0,0,0);
    disc(bronze,14.6,.8,0,2,0);
    turn(enamel,[[2.5,0],[2.5,10.8],[3.4,11.8],[5,11.6],[8,9.1],[13,7.1],
      [21,7.1],[25,8.6],[28,11],[29.5,11.1],[30.7,9.7],[30.7,0]]);
    for (const y of [5,27.8]) disc(brass,y<10?11.52:11.08,.76,0,y,0);
    for (let i=0;i<8;i++) {
      const a=i*tau/8;
      disc(nickel,1.13,.86,13.1*cos(a),2.6,13.1*sin(a),0,6);
    }
    for (let i=0;i<6;i++) {
      const a=i*tau/6;
      disc(black,1.12,.18,7.05*cos(a),30.65,7.05*sin(a));
    }
    disc(bronze,4.33,1.68,0,30.7,0,0,8);
    disc(nickel,2.7,.45,0,32.35,0,0,6);
  },
  "deck-vent"({disc,turn}) {
    disc(black,10.3,1.25,0,0,0);
    disc(nickel,9.35,.65,0,1.14,0);
    for (let i=0;i<6;i++) {
      const a=i*tau/6;
      disc(bronze,.65,.44,8*cos(a),1.79,8*sin(a),0,6);
    }
    turn(red,[[1.75,0],[1.75,6.5],[3.8,6.5],[5,5.3],[18,5.3],[20,6],[26,6],[28,4.6],[28,0]]);
    turn(red,[[0,5.28],[3.2,6.18],[6.2,8.2],[9,9.3],[10,9.3],
      [10.8,8.62],[10.8,7.85],[9.7,7.8],[6.2,6.93],[2.7,4.9],[0,4.58]],
      0,21.5,0,0,PI/2,64);
    disc(black,5.34,.26,0,21.5,3.1,PI/2);
    turn(brass,[[10.2,9.12],[10.6,9.47],[11.03,8.99],[11.05,7.91],[10.7,7.81]],
      0,21.5,0,0,PI/2,64);
  },
  "signal-float"({disc,turn}) {
    turn(black,[[0,0],[0,4],[1.5,5.83],[2.8,5.9],[3.2,4.85],[3.2,0]]);
    turn(red,[[2.85,4.7],[3.4,5.19],[6,6.27],[11,6.85],[16,6.62],[20,5.93],[23,4.72],[24.2,3.2],[24.2,0]]);
    turn(ivory,[[8.3,6.59],[10,6.83],[11,6.9],[15,6.72],[16.2,6.66]]);
    disc(bronze,3.62,.93,0,23.85,0);
    turn(brass,[[0,2.2],[.75,2.32],[1.34,1.95],[1.34,1.17],[.87,1.03],[0,1.15],[0,2.2]],
      0,26.25,-.67,0,PI/2);
    for (let i=0;i<3;i++) {
      const y=5.8+i*.71;
      turn(cord,[[y-.21,6.52],[y-.12,6.83],[y+.12,6.84],[y+.22,6.57]]);
    }
  },
  "survey-telescope"({turn,disc,rod}) {
    for (const a of [0,tau/3,2*tau/3]) {
      turn(black,[[0,.83],[24.6,.72]],-10*cos(a),.8,10*sin(a),-.407,0,12,a);
      disc(black,1.35,.82,-10*cos(a),0,10*sin(a));
      turn(brass,[[8,.87],[9.8,.87]],-10*cos(a),.8,10*sin(a),-.407,0,16,a);
    }
    disc(bronze,4.16,1.25,0,23.05,0);
    disc(brass,1.67,4.65,0,24,0);
    rod(black,-1.95,27,-1.95,31.45,0,.58);
    rod(black,1.95,27,1.95,31.45,0,.58);
    rod(nickel,-2.77,31.1,2.77,31.1,0,.64);
    const pitch=PI/2-.25;
    const bodyY=29.7, bodyZ=-7;
    turn(enamel,[[-1,1.45],[0,1.83],[3,2.02],[13.5,2.33],[14.2,2.86],[16,2.86],[16,1.9],[15.5,1.87]],
      0,bodyY,bodyZ,0,pitch,64);
    for (const offset of [2.8,12.8]) {
      disc(brass,offset>10?2.53:2.09,.59,0,bodyY+offset*cos(pitch),bodyZ+offset*sin(pitch),pitch);
    }
    disc(black,1.38,2.5,0,bodyY-2*cos(pitch),bodyZ-2*sin(pitch),pitch);
    turn(brass,[[15.8,2.7],[16.2,2.94],[16.9,2.79],[16.9,1.94],[16.4,1.8]],0,bodyY,bodyZ,0,pitch);
    disc(["Blue optical glass",.36,.14,[29,64,92]],1.8,.2,0,bodyY+16.35*cos(pitch),bodyZ+16.35*sin(pitch),pitch);
    disc(bronze,1.18,1.05,2.31,30.1,0,0,12);
  },
  "balance-weight"({turn,disc}) {
    turn(bronze,[[0,0],[0,5.35],[.25,5.77],[1,5.77],[1.35,5.41],[5.7,4.73],[7,4.1],[7.2,2.1],[7.2,0]],
      0,0,0,0,0,64);
    disc(nickel,5.48,.29,0,.83,0);
    disc(brass,4.4,.32,0,6.24,0);
    disc(black,1.9,1.3,0,7.03,0,0,8);
    turn(brass,[[0,2.52],[.34,2.87],[1.16,2.87],[1.35,2.63],[1.35,1.32],[1.05,1.15],[.33,1.15],[0,1.32],[0,2.52]],
      0,10,-.64,0,PI/2,48);
    disc(black,1.4,.17,0,4.04,5.07,PI/2,32);
    disc(brass,.99,.12,0,4.04,5.22,PI/2,8);
  },
  "amber-dropper"({turn,disc}) {
    const glass=["Amber glass",.18,.19,[148,64,19]];
    turn(glass,[[0,0],[0,3.2],[.32,3.63],[.66,3.77],[6.9,3.77],[7.6,3.59],
      [8.5,2.64],[9,1.74],[10.3,1.74],[10.3,0]],0,0,0,0,0,64);
    turn(ivory,[[2.12,3.79],[2.19,3.82],[5.89,3.82],[5.96,3.79]],0,0,0,0,0,64);
    for (const y of [2.59,5.41]) turn(black,[[y,3.825],[y+.098,3.825]],0,0,0,0,0,64);
    disc(brass,2.03,.49,0,9.1,0);
    turn(black,[[9.53,0],[9.53,1.96],[11.32,1.96],[11.54,1.52],
      [12.88,1.45],[13.72,1.12],[14.01,.51],[14.03,0]]);
    for (let n=0;n<30;n++) {
      const a=n*tau/30;
      turn(black,[[0,.071],[1.46,.071]],1.943*cos(a),9.66,1.943*sin(a),0,0,6);
    }
  },
  "rescue-ring"({turn}) {
    const foam=["Safety orange foam",.02,.72,[225,69,22]];
    const tape=["Woven reflective tape",.12,.63,[218,215,183]];
    const ring=(minor,y)=>Array.from({length:21},(_,i)=>{
      const a=i*tau/20;
      return [y+minor*sin(a),26+minor*cos(a)];
    });
    turn(foam,ring(7.2,7.2),0,0,0,0,0,96);
    for (const yaw of [0,PI/2,PI,3*PI/2]) {
      turn(tape,ring(7.34,7.2),0,0,0,0,0,8,yaw,.27);
    }
    turn(cord,Array.from({length:11},(_,i)=>[5.6+.73*sin(i*tau/10),33.2+.73*cos(i*tau/10)]),
      0,0,0,0,0,96);
  },
  "sampling-canister"({turn,disc,rod}) {
    const seal=["EPDM seal",0,.87,[31,39,42]];
    turn(nickel,[[0,0],[0,7.2],[.6,7.55],[1.4,7.55],[2,7.05],[19.8,7.05],[21,6.15],[21.3,4],[21.3,0]]);
    for (const y of [2.8,17.8]) {
      turn(enamel,[[y,7.03],[y+.19,7.33],[y+.84,7.33],[y+1.02,7.03]]);
    }
    disc(seal,4.78,.48,0,21.09,0);
    disc(brass,4.9,2.2,0,21.55,0,0,12);
    disc(black,1.5,1.05,0,23.75,0,0,12);
    for (const x of [-4.5,4.5]) {
      rod(black,x,19.8,x,26.6,0,.47);
      disc(brass,.86,.73,x,21.2,0);
    }
    rod(black,-4.5,26.6,4.5,26.6,0,.58);
    rod(seal,-2.9,26.6,2.9,26.6,0,.87);
  },
  "intake-strainer"({turn,disc,rod}) {
    const zinc=["Galvanized wire",.78,.48,[142,156,152]];
    disc(black,11.7,1.15,0,0,0,0,64);
    disc(zinc,10.9,1.25,0,1.15,0,0,64);
    turn(black,[[2.4,0],[2.4,8],[3.5,8.6],[20,8.6],[22,7.9],[22,0]],0,0,0,0,0,64);
    for (let i=0;i<32;i++) {
      const a=i*tau/32;
      turn(zinc,[[0,.18],[19,.18]],8.85*cos(a),2.2,8.85*sin(a),0,0,8);
    }
    for (let i=0;i<17;i++) {
      const y=3.1+i*1.02;
      turn(zinc,[[y-.14,8.84],[y,9.07],[y+.15,8.84]],0,0,0,0,0,64);
    }
    for (const y of [2.1,20.4]) turn(bronze,[[y,9.17],[y+.45,9.5],[y+1,9.21]]);
    disc(black,9.28,1.5,0,21,0);
    disc(zinc,6.7,1.25,0,22.45,0,0,8);
    turn(black,[[23.7,6],[26.4,6],[26.4,3.9],[24.4,3.9],[24.4,0]]);
    for(const x of [-7.6,7.6]) rod(brass,x,20.5,x,22.6,0,.58);
  },
  "mooring-bollard"({turn,disc}) {
    const iron=["Painted cast iron",.6,.59,[39,62,72]];
    disc(iron,14.5,1.9,0,0,0,0,64);
    for(const x of [-7.4,7.4]) for(const z of [-7.4,7.4]){
      disc(nickel,1.75,.36,x,1.85,z,0,16);
      disc(black,1.11,.91,x,2.18,z,0,6);
    }
    turn(iron,[[1.85,0],[1.85,9.15],[4.4,7.68],[16.6,6.07],[25,6.68],[27.1,8.5],
      [29.2,10.5],[31,10.2],[32,8.65],[32.5,3.85],[32.5,0]],0,0,0,0,0,64);
    turn(bronze,[[23.5,6.53],[24.76,6.71],[25.32,6.91]],0,0,0,0,0,64);
  },
};

function integer(n) {
  const bytes = Buffer.alloc(4);
  bytes.writeUInt32LE(n);
  return bytes;
}

// One indexed primitive per finish. All images and geometry live inside the GLB.
function encode(name,groups) {
  const primitives=[],materials=[],images=[],textures=[],accessors=[],bufferViews=[],chunks=[];
  let length=0;
  function view(bytes) {
    const index=bufferViews.push({buffer:0,byteOffset:length,byteLength:bytes.length})-1;
    const padding=Buffer.alloc((4-bytes.length%4)%4);
    chunks.push(bytes,padding);
    length+=bytes.length+padding.length;
    return index;
  }
  function attribute(values,width) {
    const array=width===1 ? new Uint32Array(values) : new Float32Array(values);
    const entry={bufferView:view(Buffer.from(array.buffer)),componentType:width===1?5125:5126,
      type:width===1?"SCALAR":"VEC"+width,count:array.length/width};
    if(width===3){
      entry.min=[Infinity,Infinity,Infinity];
      entry.max=[-Infinity,-Infinity,-Infinity];
      array.forEach((value,i)=>{
        entry.min[i%3]=Math.min(entry.min[i%3],value);
        entry.max[i%3]=Math.max(entry.max[i%3],value);
      });
    }
    return accessors.push(entry)-1;
  }
  for (const [mat,{positions,uv,indices}] of groups) {
    const index=materials.length;
    images.push({mimeType:"image/png",bufferView:view(texture(mat))});
    textures.push({source:index});
    materials.push({name:mat[0],emissiveFactor:mat[4],pbrMetallicRoughness:{
      metallicFactor:mat[1],roughnessFactor:mat[2],baseColorTexture:{index}}});
    primitives.push({material:index,indices:attribute(indices,1),
      attributes:{POSITION:attribute(positions,3),TEXCOORD_0:attribute(uv,2)}});
  }
  const gltf={asset:{version:"2.0",generator:"Aurora Workshop"},scene:0,scenes:[{nodes:[0]}],
    nodes:[{name,mesh:0}],meshes:[{primitives}],materials,images,textures,accessors,bufferViews,buffers:[{byteLength:length}]};
  const json=Buffer.from(JSON.stringify(gltf));
  const padded=Buffer.concat([json,Buffer.alloc((4-json.length%4)%4,32)]);
  return Buffer.concat([Buffer.from("glTF"),integer(2),integer(28+padded.length+length),
    integer(padded.length),Buffer.from("JSON"),padded,integer(length),Buffer.from("BIN\0"),...chunks]);
}

export function workshopModel(name) {
  const model=assembly();
  models[name](model);
  return encode(name,model.groups);
}

if (process.argv[1]===fileURLToPath(import.meta.url)) {
  await mkdir(folder,{recursive:true});
  for (const name of Object.keys(models)) await writeFile(folder+name+".glb",workshopModel(name));
}
