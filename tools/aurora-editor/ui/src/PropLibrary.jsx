import React, {useState,useRef,useEffect} from "react";
import { importModel } from "./assets.js";
import { Dialog } from "./dialogs.jsx";
import { findProps, objectCount, previewPath } from "./props.mjs";

const categories = ["All","Sets","Town","Nature","Industrial","Lighting"];

export function PropLibrary({place,close,disabled,remaining,inPrefab,style,setStyle}) {
  const [query,setQuery] = useState("");
  const [category,setCategory] = useState("All");
  const [loading,setLoading] = useState("");
  const [error,setError] = useState("");
  const request = useRef(null);
  const grid = useRef(null);
  useEffect(()=>()=>request.current?.abort(),[]);
  const results = findProps(query,category,style);
  const locked = disabled || Boolean(loading);
  async function choose(prop) {
    if (request.current || disabled) return;
    setError("");
    if (!prop.file) {
      try { place(prop); } catch (e) { setError(e.message); }
      return;
    }
    const controller = new AbortController();
    request.current = controller;
    setLoading(prop.name);
    try {
      const response = await fetch("/"+previewPath(prop)+".glb",{signal:controller.signal});
      if (!response.ok) throw new Error("Model unavailable. Try again or reinstall the editor.");
      const model = await importModel([new File([await response.blob()],prop.name+".glb")]);
      if (!controller.signal.aborted) place(prop,model);
    } catch (e) {
      if (!controller.signal.aborted) setError(e.message);
    } finally {
      request.current = null;
      if (!controller.signal.aborted) setLoading("");
    }
  }
  return <Dialog title="Prop library" close={close}>
    <div className="prop-styles" role="group" aria-label="Art style">
      {["Stylized","Workshop","Realistic"].map(label=><button type="button" key={label} aria-pressed={style===label}
        disabled={locked} onClick={()=>{setStyle(label);setError("");}}>{label}</button>)}
    </div>
    <div className="prop-tools">
      <input data-initial-focus type="search" aria-label="Search props" placeholder="Search props and sets…"
        readOnly={Boolean(loading)} value={query} onChange={e=>{setQuery(e.target.value);setError("");}}
        onKeyDown={event=>{
          if (event.repeat || event.nativeEvent.isComposing || locked) return;
          if (event.key === "ArrowDown") {
            const first = grid.current?.querySelector("button:not(:disabled)");
            if (first) {
              event.preventDefault();
              first.focus();
            }
            return;
          }
          if (event.key === "Enter" && results.length === 1 && objectCount(results[0]) <= remaining) {
            event.preventDefault();
            choose(results[0]);
          }
        }}/>
      {style==="Stylized" ? <select aria-label="Prop category" value={category} disabled={Boolean(loading)} onChange={e=>{setCategory(e.target.value);setError("");}}>
        {categories.map(name=><option key={name}>{name}</option>)}
      </select> : style==="Workshop" ? <small>Aurora<br/>Originals</small> : <small>Poly Haven · CC0<br/>1K textures</small>}
    </div>
    {error && <div role="alert" className="prop-error">{error}</div>}
    <div className="prop-summary">
      <span role="status">{results.length} {results.length===1?"result":"results"}
        {results.length===1 && !locked && objectCount(results[0])<=remaining && " · Enter to place"}{loading && " · Loading "+loading+"…"}</span>
      <span>{inPrefab?"Places under prefab root":"Places near view center"} · {remaining} object slots free</span>
    </div>
    {!results.length && <button className="object-action" type="button" onClick={()=>{setCategory("All");setQuery("");setError("");}}>
      Clear search and filters
    </button>}
    <div className="prop-grid" ref={grid} key={style+":"+category+":"+query}>
      {results.map(prop=>{
        const count = objectCount(prop);
        return <button type="button" key={prop.name} disabled={locked || count>remaining}
          aria-label={`Place ${prop.name}`} onClick={()=>choose(prop)}>
          <img alt="" src={"/"+previewPath(prop)+".jpg"}/>
          <strong>{prop.name}</strong>
          <small>{count>remaining ? `Needs ${count} slots` :
            prop.file ? "Textured GLB" : prop.members ? `Set · ${prop.members.length} props` :
            prop.parts.length+" parts"+(prop.parts.some(p=>p.components.point_light) ? " · Lit" : "")}</small>
        </button>;
      })}
    </div>
  </Dialog>;
}
