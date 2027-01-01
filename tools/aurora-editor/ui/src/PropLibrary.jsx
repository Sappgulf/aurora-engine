import React from "react";
import { Dialog } from "./dialogs.jsx";
import { props } from "./props.mjs";

// Orthographic thumbnails use the actual boxes and material colors of each prop.
function Thumbnail({parts}) {
  const faces = [];
  for (const {transform,components} of parts) {
    const corners = Array.from({length:8},(_,i)=>{
      const [x,y,z] = transform.position.map((v,k)=>v + transform.scale[k]*(i & (1<<k) ? .5 : -.5));
      return [x-.62*z, .22*x+.36*z-y, .62*x+.5*y+z];
    });
    for (const [indices,light] of [[[1,3,7,5],.65],[[4,5,7,6],1],[[2,3,7,6],1.25]]) {
      const points = indices.map(i=>corners[i]);
      const color = components.mesh.color.map(v=>Math.min(255,Math.round(v*255*light)));
      faces.push({points,depth:points.reduce((sum,p)=>sum+p[2],0),fill:'rgb('+color.join(',')+')'});
    }
  }
  const all = faces.flatMap(face=>face.points);
  const xs = all.map(p=>p[0]), ys = all.map(p=>p[1]);
  const left = Math.min(...xs), top = Math.min(...ys);
  return <svg aria-hidden="true" viewBox={[left-.1,top-.1,Math.max(...xs)-left+.2,Math.max(...ys)-top+.2].join(" ")}>
    {faces.sort((a,b)=>a.depth-b.depth).map(({points,fill},i)=>
      <polygon key={i} fill={fill} points={points.map(([x,y])=>[x,y].join(",")).join(" ")}/>)}
  </svg>;
}

export function PropLibrary({place,close,disabled}) {
  return <Dialog title="Prop library" close={close}>
    <p>Choose a prop to place it on the ground near the view center. Edit its parts in the hierarchy or save the group as a prefab.</p>
    <div className="prop-grid">
      {props.map(prop=><button type="button" key={prop.name} disabled={disabled}
        aria-label={`Place ${prop.name}`} onClick={()=>place(prop)}>
        <Thumbnail parts={prop.parts}/>
        <strong>{prop.name}</strong>
        <small>{prop.parts.length} parts{prop.parts.some(p=>p.components.point_light) && " · Lit"}</small>
      </button>)}
    </div>
  </Dialog>;
}
