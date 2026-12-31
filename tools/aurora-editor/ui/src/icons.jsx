import React from "react";

const paths = {
  aurora: "M2 20 11.8 3l4 6.9-2.5 4.3-1.5-2.6L7.1 20Zm10.1 0 5-8.6L22 20Z",
  scene: "m3 8 9-5 9 5-9 5Zm0 5 9 5 9-5m-18 4 9 5 9-5",
  cube: "m12 2.8 8 4.6v9.2l-8 4.6-8-4.6V7.4zM4 7.4l8 4.6 8-4.6M12 12v9.2",
  linked: "m9.5 14.5 5-5m-2.2-2.3 2-2a4 4 0 0 1 5.5 5.8l-3.3 3.3a4 4 0 0 1-5.7 0m.9 2.5-2 2a4 4 0 0 1-5.5-5.8l3.3-3.3a4 4 0 0 1 5.7 0",
  light: "M12 3v2m0 14v2M3 12h2m14 0h2M5.6 5.6 7 7m10 10 1.4 1.4M5.6 18.4 7 17M17 7l1.4-1.4M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0",
  camera: "M3 6h12v12H3zm12 4 6-3v10l-6-3",
  empty: "M7 4H4v3m13-3h3v3M4 17v3h3m13-3v3h-3m-5-12v8m-4-4h8",
  move: "M12 2v20M2 12h20M9 5l3-3 3 3m-6 14 3 3 3-3M5 9l-3 3 3 3m14-6 3 3-3 3",
  rotate: "M4 11a8 8 0 1 1 1.1 5M4 5v6h6",
  scale: "M4 13v7h7v-7zm8 0 8-9m-7 0h7v7",
  undo: "M8 5 3 10l5 5m-4-5h10a6 6 0 0 1 6 6v2",
  redo: "m16 5 5 5-5 5m4-5H10a6 6 0 0 0-6 6v2",
  play: "m7 4 13 8-13 8z",
  stop: "M5 5h14v14H5z",
  export: "M12 15V3m-4 4 4-4 4 4M4 14v6h16v-6",
  expand: "M3 9V3h6m6 0h6v6M3 15v6h6m6 0h6v-6",
  restore: "M9 3v6H3m12-6v6h6M9 21v-6H3m12 6v-6h6",
  frame: "M3 9V4h5m8 0h5v5M3 15v5h5m8 0h5v-5m-7-3a2 2 0 1 1-4 0 2 2 0 0 1 4 0",
  search: "M16 11a5 5 0 1 1-10 0 5 5 0 0 1 10 0m-.8 3.8 4.5 4.5",
  folder: "M3 6h6l2 2h10v11H3z",
  eye: "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zm13 0a3 3 0 1 1-6 0 3 3 0 0 1 6 0",
  tune: "M3 7h7m5 0h6M3 17h11m5 0h2M12 5v4m4 6v4",
  grid: "M4 4h6v6H4zm10 0h6v6h-6zM4 14h6v6H4zm10 0h6v6h-6z",
  arrow: "m9 5 7 7-7 7",
  plus: "M12 5v14m-7-7h14",
  pencil: "m4 16-1 5 5-1L20 8l-4-4zM14 6l4 4",
  close: "m6 6 12 12m0-12L6 18",
  branch: "M6 4v11a3 3 0 0 0 3 3h10m-13-9h9",
  duplicate: "M8 8h12v12H8zM4 16V4h12",
  snap: "M5 4h4v8a3 3 0 0 0 6 0V4h4v8a7 7 0 0 1-14 0zm0 3h4m6 0h4",
  home: "m3 11 9-7 9 7v9h-7v-6h-4v6H3z",
};
export function Icon({name,size=16,className=""}) {
  return <svg aria-hidden="true" className={`icon ${className}`} width={size} height={size}
    viewBox="0 0 24 24" fill={name==="aurora" ? "currentColor" : "none"} stroke={name==="aurora" ? "none" : "currentColor"}
    strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round"><path d={paths[name]}/></svg>;
}
