import React, { useMemo, useState } from "react";
import { Dialog } from "./dialogs.jsx";
import { arrange, axes, initialLayout, modes, pattern, subtreeSize } from "./layout.mjs";

const format = value => Number(value.toFixed(4)).toString();

function PlacementPreview({ positions, plane }) {
  const [x,y] = [...plane].map(axis => axes.indexOf(axis));
  const xs = positions.map(point => point[x]), ys = positions.map(point => point[y]);
  const rangeX = Math.max(...xs) - Math.min(...xs), rangeY = Math.max(...ys) - Math.min(...ys);
  const scale = Math.min(340 / rangeX, 116 / rangeY);
  const midX = Math.min(...xs) + rangeX / 2, midY = Math.min(...ys) + rangeY / 2;
  return <svg className="placement-preview" viewBox="0 0 400 160" role="img"
    aria-label={`${positions.length} object origins in the ${plane} plane. Original marked with a square.`}>
    <path d="M12 80H388 M200 10V150" stroke="#38424e" strokeDasharray="3 4"/>
    <text x="380" y="73">+{plane[0]}</text><text x="208" y="15">+{plane[1]}</text>
    {positions.map((point,index) => {
      const cx = 200 + (point[x] - midX) * scale, cy = 80 - (point[y] - midY) * scale;
      return <g key={index}><title>{point.map(format).join(", ")}</title>
        {index === 0 ? <rect x={cx-5} y={cy-5} width="10" height="10" rx="2" fill="#f5ca8e"/>
          : <circle cx={cx} cy={cy} r={positions.length > 32 ? 1.7 : 3.6} fill="#9cc8f4"/>}</g>;
    })}
  </svg>;
}

export function LayoutDialog({ scene, source, close, apply }) {
  const [settings, setSettings] = useState(initialLayout);
  const [chosen, setChosen] = useState(new Set());
  const [filter, setFilter] = useState("");
  const { mode, axis, plane } = settings;
  const existing = mode === "Align" || mode === "Distribute";
  const siblings = useMemo(() => scene.entities.filter(item => item.parent === source.parent && item.id !== source.id), [scene,source]);
  const size = useMemo(() => subtreeSize(scene, source), [scene, source]);
  const matches = siblings.filter(item => item.name.toLowerCase().includes(filter.trim().toLowerCase()));
  const plan = existing ? arrange(source, siblings.filter(item => chosen.has(item.id)), mode, axis)
    : pattern(source, settings, 2048 - scene.entities.length, size);
  function field(key, title, choices) {
    const props = { "aria-label":title, value:settings[key], onChange:event => setSettings({...settings, [key]:event.target.value}) };
    const count = key === "columns" || key === "rows";
    return <label><span>{title}</span>{choices
      ? <select {...props}>{choices.map(choice => <option key={choice}>{choice}</option>)}</select>
      : <input type="number" step={count ? 1 : "any"} {...props}/>}</label>;
  }
  const view = mode === "Row" ? axis + (axis === "Z" ? "X" : "Z") : plane;
  const moves = plan.commands?.length ?? 0;
  const changes = new Map(plan.points?.filter(point => point.changed).map(point => [point.item.id, point.position[axes.indexOf(axis)]]));
  return <Dialog title="Arrange objects" close={close}>
    <div className="layout-source"><strong>{source.name}</strong> · #{source.id} · Local coordinates
      {changes.has(source.id) && <span> → {axis} {format(changes.get(source.id))}</span>}</div>
    <div className="layout-inputs">
      {field("mode","Layout",modes)}
      {existing || mode === "Row" ? field("axis","Axis",axes) : field("plane","Plane",["XZ","XY","YZ"])}
      {!existing && <>
        {field("columns",mode === "Grid" ? "Columns" : "Total including original")}
        {mode === "Grid" && field("rows","Rows")}
        {mode === "Ring" ? field("radius","Radius") : field("spacing",mode === "Grid" ? `${plane[0]} spacing` : "Spacing")}
        {mode === "Grid" && field("depth",`${plane[1]} spacing`)}
      </>}
    </div>
    {existing ? <>
      <p>{mode === "Align" ? "Match the selected origin on one axis." : "Space origins evenly between the two outermost positions."} Only objects with the same parent are listed.</p>
      <input type="search" placeholder="Filter by name" aria-label="Filter siblings" value={filter} onChange={event => setFilter(event.target.value)}/>
      <div className="layout-buttons">
        <button type="button" disabled={!matches.length} onClick={() => setChosen(new Set([...chosen,...matches.map(item => item.id)]))}>Select matches</button>
        <button type="button" disabled={!chosen.size} onClick={() => setChosen(new Set())}>Clear ({chosen.size})</button>
      </div>
      <div className="layout-list">
        {!matches.length && <p className="empty">{siblings.length ? "No matching objects." : "No other objects share this parent."}</p>}
        {matches.map(item => <label key={item.id}><input type="checkbox" checked={chosen.has(item.id)}
          onChange={event => {
            const next = new Set(chosen);
            if (event.target.checked) next.add(item.id); else next.delete(item.id);
            setChosen(next);
          }}/>
          <span>{item.name} · #{item.id}</span><small>{format(item.transform.position[axes.indexOf(axis)])}
            {changes.has(item.id) && <b> → {format(changes.get(item.id))}</b>}</small>
        </label>)}
      </div>
    </> : <>
      {plan.positions && <PlacementPreview positions={[source.transform.position,...plan.positions]} plane={view}/>}
      <p>Square marks the original. Dots show copy origins. {mode === "Ring" ? `The center is one radius toward −${plane[0]}.` : "Negative spacing reverses direction."} Children move with their parent.</p>
    </>}
    <div className="layout-footer">
      <span aria-live="polite">{plan.error ?? (existing ? (moves ? `${moves} to move · one undo step` : "Already arranged.")
        : `${plan.added} new objects including children · one undo step`)}</span>
      <button type="button" disabled={Boolean(plan.error) || (existing && !moves)}
        onClick={() => apply(existing ? "batch" : "edit", existing ? plan.commands : plan.command)}>
        {existing ? "Apply layout" : "Create copies"}</button>
    </div>
  </Dialog>;
}
