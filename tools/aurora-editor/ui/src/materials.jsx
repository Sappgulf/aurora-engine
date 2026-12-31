import React, {useEffect, useMemo, useRef, useState} from "react";
import {Dialog} from "./dialogs.jsx";
import {surfaceNames} from "./catalog.js";
import {finishes, hexColor, matchingMeshes, material, materialEdits, mixMaterial, palette, rgb, shadeSphere} from "./materials.mjs";

function Sample({label, value}) {
  const ref = useRef(null);
  useEffect(() => {
    const ctx = ref.current.getContext("2d");
    if (!ctx) return;
    const image = ctx.createImageData(144,144);
    shadeSphere(value,144,image.data);
    ctx.putImageData(image,0,0);
  }, [value]);
  return <figure>
    <canvas width="144" height="144" ref={ref} aria-hidden="true"/>
    <figcaption>{label} · {hexColor(value.color).toUpperCase()}<br/>{surfaceNames[value.surface]}</figcaption>
  </figure>;
}

export function MaterialDialog({project, scene, source, close, apply}) {
  const original = useMemo(() => material(source.components.mesh), [source]);
  const library = useMemo(() => palette(project), [project]);
  const matches = useMemo(() => matchingMeshes(scene,source), [scene,source]);
  const [draft,setDraft] = useState(original);
  const [channel,setChannel] = useState("all");
  const [group,setGroup] = useState(false);
  const [excluded,setExcluded] = useState(new Set());
  const [typed,setTyped] = useState(null);
  const invalid = typed != null && !/^#?[0-9a-f]{6}$/i.test(typed) && channel !== "finish";
  const [preset,setPreset] = useState("");
  const targets = useMemo(() => group ? matches.filter(item => !excluded.has(item.id)) : [source],
    [group,matches,excluded,source]);
  const {commands,error} = materialEdits(targets,draft,channel);
  const update = patch => {setDraft({...draft,...patch});setPreset("");};
  const preview = useMemo(() => mixMaterial(original,draft,channel),[channel,draft,original]);
  function slider(field,title,min,max,step) {
    return <label className="material-slider"><span>{title}</span>
      <input type="range" aria-label={title} min={min} max={max} step={step} value={draft[field]} disabled={channel==="color"}
        onChange={event => update({[field]:Number(event.target.value)})}/>
      <output>{preview[field].toFixed(2)}</output></label>;
  }
  return <Dialog title="Material Studio" close={close}>
    <div className="material-samples">
      <Sample label="Original" value={original}/><Sample label="Draft" value={preview}/>
    </div>
    <small>Studio lighting estimate. Check surface patterns and scene lighting in the viewport.</small>
    <div className="material-controls">
      <label className="field"><span>Load material</span>
        <select value={preset} onChange={event => {
          const id = event.target.value;
          setPreset(id);
          setTyped(null);
          setDraft(id === "reset" ? original : (id.startsWith("p") ? finishes : library)[Number(id.slice(1))].value);
        }}>
          <option disabled value="">Custom</option>
          <option value="reset">Original · {source.name}</option>
          <optgroup label="Studio finishes">{finishes.map(({name},i) => <option key={name} value={"p"+i}>{name}</option>)}</optgroup>
          <optgroup label="From this project">{library.map(({name,count,value},i) =>
            <option key={i} value={"m"+i}>{name} · {hexColor(value.color)} · {surfaceNames[value.surface]} ×{count}</option>)}</optgroup>
        </select>
      </label>
      <label className="field"><span>Apply</span><select value={channel} onChange={event => setChannel(event.target.value)}>
        <option value="all">Entire material</option><option value="color">Only color</option><option value="finish">Keep original color</option>
      </select></label>
      <div className="field"><span>Base color</span><div className="material-color">
        <input aria-label="Base color" type="color" value={hexColor(preview.color)} disabled={channel==="finish"}
          onChange={event => {setTyped(null);update({color:rgb(event.target.value)});}}/>
        <input aria-label="Hex color" aria-invalid={invalid} value={channel==="finish" ? hexColor(original.color) : typed ?? hexColor(draft.color)}
          disabled={channel==="finish"} spellCheck={false} onChange={event => {
            const value = event.target.value.trim();
            setTyped(value);
            if (/^#?[0-9a-f]{6}$/i.test(value)) update({color:rgb("#"+value.replace(/^#/,""))});
          }}/>
      </div></div>
      <label className="field"><span>Surface</span><select value={preview.surface} disabled={channel==="color"}
        onChange={event => update({surface:event.target.value})}>
        {Object.entries(surfaceNames).map(([id,name]) => <option key={id} value={id}>{name}</option>)}
      </select></label>
      {slider("roughness","Roughness",.04,1,.01)}
      {slider("metallic","Metallic",0,1,.01)}
      {slider("emission","Emission",0,8,.01)}
    </div>
    <label className="field"><span>Targets</span><select value={group?"matches":"one"} onChange={event=>setGroup(event.target.value==="matches")}>
      <option value="one">{source.name} · #{source.id}</option>
      <option value="matches">Same material in {scene.name} ({matches.length})</option>
    </select></label>
    {group && <div className="layout-buttons">
      <button type="button" disabled={!excluded.size} onClick={() => setExcluded(new Set())}>Select all</button>
      <button type="button" disabled={!targets.length} onClick={() => setExcluded(new Set(matches.map(item => item.id)))}>Clear ({targets.length})</button>
    </div>}
    {group && <div className="layout-list">{matches.map(item => <label key={item.id}>
      <input type="checkbox" checked={!excluded.has(item.id)} onChange={event => {
        const next = new Set(excluded);
        if (event.target.checked) next.delete(item.id); else next.add(item.id);
        setExcluded(next);
      }}/><span>{item.name} · #{item.id}</span>
    </label>)}</div>}
    <div className="layout-footer">
      <span aria-live="polite">{invalid ? "Use six hex digits, e.g. #47dfff." : error || (!targets.length ? "Choose a mesh." : commands.length ?
        `${commands.length} to update · one undo step` : "No changes.")}</span>
      <button type="button" disabled={invalid || !commands?.length} onClick={()=>apply("batch",commands)}>Apply material</button>
    </div>
  </Dialog>;
}
