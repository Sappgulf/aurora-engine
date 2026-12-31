import React, { useEffect, useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { connectAgents } from "./agent.js";
import { importModel, keepUnreadableDraft, loadDraft, saveDraft } from "./assets.js";
import { AgentsDialog, ShortcutsDialog } from "./dialogs.jsx";
import { Icon } from "./icons.jsx";
import { Profiler } from "./profiler.jsx";
import "./style.css";

const maxFileBytes = 32 * 1024 * 1024;
// A showcase tab is intentionally independent of the author's persisted draft.
const isolatedSample = new URLSearchParams(window.location.search).get("showcase") === "1";
const axisNames = ["X", "Y", "Z"];
const shapeNames = { cube: "Cube", sphere: "Sphere", plane: "Plane", cylinder: "Cylinder", pylon: "Pylon", cone: "Cone", torus: "Torus", capsule: "Capsule", ramp: "Ramp" };
const defaults = {
  mesh: { shape: "cube", color: [.49, .66, .77], roughness: .62, metallic: .1, emission: 0 },
  light: { color: [1, .88, .74], intensity: 3.3 },
  camera: { fov: 50 },
  spin: { degrees_per_second: 32 },
  point_light: { color: [1, .78, .52], intensity: 12, range: 8 },
  motion: { offset: [0, .5, 0], period: 3, phase: 0 },
  body: { kind: "dynamic", mass: 1, friction: .6, bounce: .1 },
  player: { view: "third", speed: 5, jump: 1.4, height: 1.8 },
  trigger: { action: "collect", points: 1, height: 4 },
  particles: { color: [1, .55, .2], glow: 3, rate: 40, lifetime: 1.4, speed: 1.6, spread: 18, size: .12, gravity: -.6 },
};
const look = (color, extra) => ({ mesh: { ...defaults.mesh, color, ...extra } });
// Ready-made gameplay objects: one click gives something that works in Play.
const gameplay = {
  Player: { position: [0, 1, 0], scale: [1.4, 1.8, 1.4], components: { ...look([.25, .55, .85], { shape: "capsule" }), player: defaults.player } },
  Crate: { position: [0, 4, 0], components: { ...look([.72, .5, .3], { roughness: .85, metallic: 0 }), body: defaults.body } },
  Pickup: { position: [0, 1, 0], rotation: [45, 0, 35], scale: [.5, .5, .5], components: { ...look([1, .8, .25], { emission: 1.5 }), spin: { degrees_per_second: 90 }, trigger: defaults.trigger } },
  "Launch pad": { position: [0, .06, 0], scale: [1.6, .12, 1.6], components: { ...look([.2, .85, .75], { shape: "cylinder", emission: 1.5 }), trigger: { ...defaults.trigger, action: "launch" } } },
  "Moving platform": { position: [0, 1, 0], scale: [3, .4, 3], components: { ...look([.55, .6, .68]), motion: { offset: [3, 0, 0], period: 6, phase: 0 } } },
  Goal: { position: [0, 1.25, 0], scale: [2, 2.5, 2], components: { trigger: { ...defaults.trigger, action: "goal", message: "You made it!" }, particles: { ...defaults.particles, color: [.4, .9, 1] } } },
  "Hazard zone": { position: [0, -4, 0], scale: [100, 1, 100], components: { trigger: { ...defaults.trigger, action: "respawn", message: "Try again!" } } },
  Fire: { position: [0, .1, 0], components: { particles: defaults.particles, point_light: { ...defaults.point_light, range: 6 } } },
};
const componentNames = { mesh: "Mesh", light: "Directional light", point_light: "Point light", camera: "Camera", spin: "Spin", motion: "Motion", body: "Physics body", player: "Player", trigger: "Trigger", particles: "Particles" };
const studioLook = { sky: false, background: [.358, .373, .394], horizon: [.78, .86, .94], ambient: 2, exposure: 1.1, bloom: .4, fog: 0 };
const looks = {
  Studio: null,
  Daylight: { sky: true, background: [.23, .46, .80], horizon: [.74, .85, .94], ambient: 1.6, exposure: 1, bloom: .3, fog: .008 },
  Sunset: { sky: true, background: [.25, .22, .42], horizon: [.98, .55, .34], ambient: .9, exposure: 1.1, bloom: .7, fog: .015 },
  Night: { sky: false, background: [.035, .05, .10], horizon: [.10, .14, .24], ambient: .18, exposure: 1.2, bloom: .9, fog: .025 },
};
const classNames = (...names) => names.filter(Boolean).join(" ");
const cleanTransform = () => ({ position:[0,0,0], rotation:[0,0,0], scale:[1,1,1] });
const snapPresets = { move:[.1,.25,.5,1,2,5], rotate:[5,10,15,30,45,90], scale:[.05,.1,.25,.5,1] };
const snapFields = {move:"movement", rotate:"rotation", scale:"scaling"};
function assetFilename(name) {
  return name.trim().toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "aurora-scene";
}
function download(blob, filename) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1500);
}
function PaneTitle({ children, icon, count, action, title, onAction, disabled }) {
  return <div className="pane-title">
    <h2>{icon && <Icon name={icon} size={15}/>} {children}{count != null && <small className="pane-count">{count}</small>}</h2>
    {action && <button type="button" className="icon-button" title={title} aria-label={title} onClick={onAction} disabled={disabled}>{action === "+" ? <Icon name="plus" size={15}/> : action}</button>}
  </div>;
}
function ValueInput({ value, label, change, disabled, type = "text", min, max, maxLength, optional = false, step = "any" }) {
  const [draft, setDraft] = useState(String(value));
  const cancelled = useRef(false);
  useEffect(() => setDraft(String(value)), [value]);
  return <input
    aria-label={label} type={type} min={min} max={max} maxLength={maxLength} step={step} value={draft} disabled={disabled}
    onChange={(event) => setDraft(event.target.value)}
    onKeyDown={(event) => {
      if (event.key === "Enter") event.currentTarget.blur();
      if (event.key === "Escape") { cancelled.current = true; event.currentTarget.blur(); }
    }}
    onBlur={(event) => {
      const next = type === "number" ? event.currentTarget.valueAsNumber : draft.trim();
      // `step` only sizes the arrow buttons; finer typed values are still valid.
      const { badInput, rangeUnderflow, rangeOverflow } = event.currentTarget.validity;
      const commit = !cancelled.current && !badInput && !rangeUnderflow && !rangeOverflow
        && (type === "number" ? Number.isFinite(next) : optional || Boolean(next));
      cancelled.current = false;
      if (commit && next !== value) change(next);
      else setDraft(String(value));
    }}
  />;
}

function Toggle({ value, disabled, change, error }) {
  const [checked, setChecked] = useState(value);
  useEffect(() => setChecked(value), [value, error]);
  return <input type="checkbox" checked={checked} disabled={disabled} onChange={event => {
    setChecked(event.target.checked);
    change(event.target.checked);
  }} />;
}

function Field({ name, ...props }) {
  return <label className="field"><span>{name}</span><ValueInput label={name} {...props} /></label>;
}
function ColorField({ name, value, change, disabled }) {
  const hex = "#" + value.map((value) => Math.round(value * 255).toString(16).padStart(2, "0")).join("");
  const input = useRef(null);
  useEffect(() => {
    const element = input.current;
    function chosen() {
      const next = element.value;
      if (next !== hex) change(next.slice(1).match(/../g).map((channel) => parseInt(channel, 16) / 255));
    }
    element.addEventListener("change", chosen);
    return () => element.removeEventListener("change", chosen);
  }, [hex, change]);
  return <label className="field"><span>{name}</span><span className="color-field">
    <input ref={input} aria-label={name} type="color" defaultValue={hex} key={hex} disabled={disabled} />
    <span>{hex.toUpperCase()}</span></span></label>;
}

function VectorField({ name, value, change, disabled, min }) {
  return <fieldset className="axes">
    <legend>{name}</legend>
    {axisNames.map((axis, index) => <label key={axis}>
      <span className={`axis axis-${axis.toLowerCase()}`}>{axis}</span>
      <ValueInput label={`${name} ${axis}`} type="number" value={Number(value[index].toFixed(3))} min={min} disabled={disabled}
        change={(next) => change(value.map((old, i) => i === index ? next : old))} />
    </label>)}
  </fieldset>;
}

function SceneSettings({ scene, edit, disabled }) {
  const look = { ...studioLook, ...scene.environment };
  const change = (field) => (value) => edit("set_environment", { environment: { ...look, [field]: value } });
  const number = (field, name, min, max, step) => <Field type="number" name={name} min={min} max={max} step={step}
    value={Number(look[field].toFixed(3))} change={change(field)} disabled={disabled} />;
  const current = Object.keys(looks).find((name) => JSON.stringify({ ...studioLook, ...looks[name] }) === JSON.stringify(
    Object.fromEntries(Object.keys(studioLook).map((key) => [key, look[key]]))));
  return <aside className="inspector">
    <PaneTitle icon="tune">Scene settings</PaneTitle>
    <div className="inspector-content" key={scene.id}>
      <div className="object-identity"><span className="identity-icon"><Icon size={23} name="scene"/></span>
        <div><strong>{scene.name}</strong><small>Environment</small></div></div>
      <div className="fields">
        <label className="field"><span>Look</span><select value={current ?? ""} disabled={disabled}
          onChange={(event) => edit("set_environment", { environment: looks[event.target.value] })}>
          {!current && <option value="" disabled>Custom</option>}
          {Object.keys(looks).map((name) => <option key={name}>{name}</option>)}
        </select></label>
        <label className="field"><span>Sky</span><Toggle value={look.sky} disabled={disabled} change={change("sky")} /></label>
        <ColorField name={look.sky ? "Sky color" : "Background"} value={look.background} change={change("background")} disabled={disabled} />
        {look.sky && <ColorField name="Horizon" value={look.horizon} change={change("horizon")} disabled={disabled} />}
        {number("ambient", "Ambient light", 0, 8, .1)}
        {number("exposure", "Exposure", .1, 8, .1)}
        {number("bloom", "Bloom", 0, 3, .1)}
        {number("fog", "Fog density", 0, .5, .005)}
      </div>
      <p className="empty">Select an object to edit it.</p>
    </div>
  </aside>;
}

function SceneTree({ objects, selected, choose, disabled, query = "" }) {
  const [expanded, setExpanded] = useState(() => new Set());
  useEffect(() => {
    if (selected == null) return;
    const byId = new Map(objects.map(item => [item.id, item.parent]));
    const parents = [];
    for (let p = byId.get(selected); p != null; p = byId.get(p)) parents.push(p);
    if (parents.length) setExpanded(old => parents.every(id => old.has(id)) ? old : new Set([...old, ...parents]));
  }, [selected, objects]);
  const children = new Map();
  for (const item of objects) {
    if (!children.has(item.parent)) children.set(item.parent, []);
    children.get(item.parent).push(item);
  }
  function toggle(id) {
    setExpanded((items) => {
      const next = new Set(items);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }
  const normalized = query.trim().toLowerCase();
  const visible = new Set();
  if (normalized) {
    const byId = new Map(objects.map(item => [item.id,item]));
    for (const item of objects) if (item.name.toLowerCase().includes(normalized)) {
      for (let id=item.id; id != null && !visible.has(id); id=byId.get(id)?.parent) visible.add(id);
    }
    if (!visible.size) return <p className="empty">No objects match “{query}”.</p>;
  }
  function branch(parent, depth) {
    return (children.get(parent) ?? []).filter(item => !normalized || visible.has(item.id)).map((item) => {
      const hasChildren = children.has(item.id);
      const open = Boolean(normalized) || expanded.has(item.id);
      const icon = item.prefab ? "linked" : item.components.light || item.components.point_light ? "light" : item.components.camera ? "camera" : (item.components.mesh || item.components.model) ? "cube" : "empty";
      return <li key={item.id}>
        <div className={classNames("tree-row", selected === item.id && "selected")} style={{ "--depth": depth }}>
          {hasChildren
            ? <button className="disclosure" type="button" aria-expanded={open} aria-label={`${open ? "Collapse" : "Expand"} ${item.name}`} onClick={() => toggle(item.id)}>{open ? "▾" : "▸"}</button>
            : <span className="disclosure-space" />}
          <button type="button" className="tree-label" aria-pressed={selected === item.id} disabled={disabled} onClick={() => choose(item.id)}>
            <Icon name={icon} size={15} className={`tree-icon kind-${icon}`}/><span>{item.name}</span>
          </button>
        </div>
        {open && <ul>{branch(item.id, depth + 1)}</ul>}
      </li>;
    });
  }
  return <ul className="tree">{branch(null, 0)}</ul>;
}

function ComponentFields({ type, value, change, disabled, scenes = [] }) {
  const number = (field, name, min, max, step) => <Field key={field} type="number" name={name} min={min} max={max} step={step}
    value={value[field]} change={(next) => change({ ...value, [field]: next })} disabled={disabled} />;
  const color = (name) => <ColorField name={name} value={value.color} change={(next) => change({ ...value, color: next })} disabled={disabled} />;
  if (type === "mesh") return <>
    <label className="field"><span>Shape</span><select value={value.shape} disabled={disabled} onChange={(event) => change({ ...value, shape: event.target.value })}>
      {Object.entries(shapeNames).map(([shape, label]) => <option value={shape} key={shape}>{label}</option>)}
    </select></label>
    {color("Base color")}
    {number("roughness", "Roughness", 0.04, 1, 0.01)}
    {number("metallic", "Metallic", 0, 1, 0.01)}
    {number("emission", "Emission", 0, 8, 0.1)}
  </>;
  const choice = (field, name, options) => <label className="field"><span>{name}</span><select value={value[field]} disabled={disabled}
    onChange={(event) => change({ ...value, [field]: event.target.value })}>
    {Object.entries(options).map(([key, label]) => <option key={key} value={key}>{label}</option>)}</select></label>;
  if (type === "body") return <>
    {choice("kind", "Behavior", { dynamic: "Dynamic: falls and gets pushed", solid: "Solid: never pushed", none: "None: passes through" })}
    {value.kind === "dynamic" && number("mass", "Mass (kg)", .01, 10000, .5)}
    {value.kind !== "none" && <>{number("friction", "Friction", 0, 2, .05)}{number("bounce", "Bounce", 0, 1, .05)}</>}
  </>;
  if (type === "player") return <>
    {choice("view", "Camera", { third: "Third person", first: "First person" })}
    {number("speed", "Speed (m/s)", .1, 50, .5)}{number("jump", "Jump height (m)", 0, 50, .1)}{number("height", "Body height (m)", .4, 20, .1)}
  </>;
  if (type === "trigger") return <>
    {choice("action", "When entered", { collect: "Collect for points", launch: "Launch upward", respawn: "Return to start", goal: "Reach goal" })}
    {value.action === "collect" && number("points", "Points", 0, 1000000, 1)}
    {value.action === "launch" && number("height", "Launch height (m)", .1, 100, .5)}
    {value.action === "goal" && <label className="field"><span>Continue in</span><select value={value.scene ?? ""} disabled={disabled}
      onChange={(event) => change({ ...value, scene: Number(event.target.value) || undefined })}>
      <option value="">Nothing: finish here</option>
      {scenes.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}</select></label>}
    <Field name="Message" value={value.message ?? ""} maxLength={80} optional change={(message) => change({ ...value, message })} disabled={disabled} />
  </>;
  if (type === "particles") return <>
    {color("Particle color")}{number("glow", "Glow", 0, 8, .1)}{number("rate", "Per second", .1, 400, 5)}{number("lifetime", "Lifetime (s)", .1, 20, .1)}
    {number("speed", "Speed (m/s)", 0, 50, .1)}{number("spread", "Spread (degrees)", 0, 180, 1)}{number("size", "Size (m)", .01, 10, .01)}{number("gravity", "Gravity", -50, 50, .1)}
  </>;
  if (type === "light") return <>{color("Light color")}{number("intensity", "Intensity", 0, 12, 0.1)}</>;
  if (type === "point_light") return <>{color("Light color")}{number("intensity", "Intensity", 0, 500, 1)}{number("range", "Range", 0.1, 200, 0.5)}</>;
  if (type === "motion") return <>
    <VectorField name="Travel" value={value.offset} change={(offset) => change({ ...value, offset })} disabled={disabled} />
    {number("period", "Seconds per cycle", 0.1, 600, 0.1)}
    {number("phase", "Start point", 0, 1, 0.05)}
  </>;
  if (type === "camera") return number("fov", "Field of view", 15, 100, 1);
  return number("degrees_per_second", "Degrees per second", -720, 720, 1);
}

function Inspector({ entity, scene, scenes, edit, disabled, assets, prefabs, openPrefab, duplicable, viewingPrefab }) {
  if (!entity && scene && !viewingPrefab) return <SceneSettings scene={scene} edit={edit} disabled={disabled} />;
  if (!entity) return <aside className="inspector"><PaneTitle icon="tune">Inspector</PaneTitle><p className="empty">Select an object in the hierarchy or viewport.</p></aside>;
  const set = (op, data) => edit(op, { id: entity.id, ...data });
  const transform = entity.transform;
  const components = entity.components;
  const addable = Object.keys(componentNames).filter((key) => !components[key]);
  const model = assets?.find((asset) => asset.id === components.model);
  const source = prefabs?.find((item) => item.id === entity.prefab);
  const excludedParents = new Set([entity.id]);
  for (let size = 0; size !== excludedParents.size;) {
    size = excludedParents.size;
    for (const item of scene.entities) {
      if (excludedParents.has(item.parent)) excludedParents.add(item.id);
    }
  }
  function component(type, value) {
    const updated = { ...components };
    if (value) updated[type] = value;
    else delete updated[type];
    set("set_components", { components: updated });
  }
  return <aside className="inspector">
    <PaneTitle icon="tune">Inspector</PaneTitle>
    <div className="inspector-content" key={entity.id}>
      <div className="object-identity"><span className="identity-icon"><Icon size={23} name={source?"linked":model || components.mesh?"cube":components.camera?"camera":components.light||components.point_light?"light":"empty"}/></span>
        <div><strong>{entity.name}</strong><small>{source?"Linked prefab":model?"Imported model":components.mesh?shapeNames[components.mesh.shape]:components.camera?"Scene camera":components.light?"Directional light":components.point_light?"Point light":"Scene object"}</small></div></div>
      <div className="fields">
        <Field name="Name" value={entity.name} change={(name) => set("rename", { name })} disabled={disabled} />
        <label className="field"><span>Parent</span><select value={entity.parent ?? ""} disabled={disabled}
          onChange={(event) => set("reparent", { parent: Number(event.target.value) || null })}>
          <option value="">Scene root</option>
          {scene.entities.filter((item) => !excludedParents.has(item.id)).map((item) => <option value={item.id} key={item.id}>{item.name}</option>)}
        </select></label>
      </div>
      <details open className="inspector-section">
        <summary>Transform <span className="transform-space">Local</span></summary>
        <div className="fields">
          {["position", "rotation", "scale"].map((property) => {
            const name = property[0].toUpperCase() + property.slice(1);
            return <VectorField key={property} name={name} value={transform[property]} disabled={disabled}
              min={property === "scale" ? 0.01 : undefined}
              change={(vector) => set("set_transform", { transform: { ...transform, [property]: vector } })} />;
          })}
          <button className="text-button" type="button" onClick={() => set("set_transform", { transform:cleanTransform() })}
            disabled={disabled || JSON.stringify(transform) === JSON.stringify(cleanTransform())}>Reset transform</button>
        </div>
      </details>
      {source && <div className="fields last-fields">
        <p className="asset-name">Linked prefab · {source.name}</p>
        <button type="button" onClick={() => openPrefab(source.id)} disabled={disabled}>Edit source</button>
        <button type="button" disabled={disabled} onClick={() => set("detach_prefab", {})}>Make unique</button>
      </div>}
      {model && <div className="fields last-fields">
        <p className="asset-name">Model · {model.name}</p>
        <button type="button" disabled={disabled} onClick={() => component("model", null)}>Detach model</button>
      </div>}
      {Object.entries(components).filter(([type]) => type !== "model").map(([type, value]) => <details open className="inspector-section" key={type}>
        <summary>{componentNames[type]}</summary>
        <div className="fields">
          <ComponentFields type={type} value={value} scenes={scenes?.filter((item) => item.id !== scene.id)} disabled={disabled} change={(next) => component(type, next)} />
          <button className="text-button" type="button" disabled={disabled} onClick={() => component(type, null)}>Remove {componentNames[type].toLowerCase()}</button>
        </div>
      </details>)}
      <div className="fields last-fields">
        <select aria-label="Add component" value="" disabled={disabled || Boolean(source) || addable.length === 0}
          onChange={(event) => component(event.target.value, defaults[event.target.value])}>
          <option value="" disabled>Add component…</option>
          {addable.map((key) => <option key={key} value={key}>{componentNames[key]}</option>)}
        </select>
        <button className="object-action" type="button" disabled={disabled || !duplicable}
          title={duplicable ? "Copy this object and all its children in place (Ctrl/Command+D)" : "Prefab roots cannot be duplicated"}
          onClick={() => set("duplicate", {})}><Icon name="duplicate" size={14}/> Duplicate subtree</button>
        <button className="text-button danger" type="button" disabled={disabled} onClick={() => set("remove", {})}>Delete object</button>
      </div>
    </div>
  </aside>;
}

function EditorApp() {
  const frame = useRef(null);
  const fileInput = useRef(null);
  const assetInput = useRef(null);
  const replacementInput = useRef(null);
  const replacement = useRef(null);
  const [pendingView, setPendingView] = useState(null);
  const [usageAsset, setUsageAsset] = useState(null);
  const lastScene = useRef(null);
  const booted = useRef(false);
  const revision = useRef(-1);
  const loadingSaved = useRef(false);
  const draft = useRef(null);
  const [status, setStatus] = useState(null);
  const [project, setProject] = useState(null);
  const [notice, setNotice] = useState("");
  const [exporting, setExporting] = useState(false);
  const [menu, setMenu] = useState(null);
  const [dialog, setDialog] = useState(null);
  const [agents, setAgents] = useState("offline");
  const commands = useRef({});
  const [query, setQuery] = useState("");
  const [wideView, setWideView] = useState(false);
  const [compactPanel,setCompactPanel] = useState("hierarchy");
  const [storageStatus,setStorageStatus] = useState(isolatedSample ? "Showcase · not autosaved" : "Local session");
  const [shelf, setShelf] = useState("prefabs");
  const activePrefab = project?.prefabs.find((item) => item.id === status?.scene);
  const scene = activePrefab ?? project?.scenes.find((item) => item.id === status?.scene) ?? project?.scenes[0];
  if (scene && !activePrefab) lastScene.current = scene.id;
  const selected = scene?.entities.find((item) => item.id === status?.selection);
  const editingDisabled = !project || status?.playing;
  const duplicable = Boolean(selected && (!activePrefab || selected.parent != null));
  const snapping = status?.snapping;
  const snapTool = status?.gizmo ?? "move";
  const snapField = snapFields[snapTool];
  const assetUses = useMemo(() => {
    const uses = new Map();
    function collect(scenes, kind) {
      for (const scene of scenes ?? []) for (const object of scene.entities) {
        const id = object.components.model;
        if (!id) continue;
        if (!uses.has(id)) uses.set(id, []);
        uses.get(id).push({ scene: scene.id, object: object.id, label: `${kind} · ${scene.name} / ${object.name}` });
      }
    }
    collect(project?.scenes, "Scene");
    collect(project?.prefabs, "Prefab");
    return uses;
  }, [project]);
  const viewBlocked = pendingView !== null && (status?.scene !== pendingView.scene
    || (pendingView.entity != null && status?.selection !== pendingView.entity));

  function send(action, args = null) {
    const child = frame.current?.contentWindow;
    if (typeof child?.auroraGame !== "function") return;
    // Old inspector inputs must not accept edits while the child viewport
    // changes scene or prefab. The new authoritative selection unlocks them.
    if (action === "scene" || action === "prefab") setPendingView({ scene:args });
    else if (action === "reveal") setPendingView({ scene:args[0], entity:args[1] });
    if (action === "reveal" || action === "prefab" || action === "scene") setQuery("");
    if (action === "select" || action === "reveal" || action === "prefab") setCompactPanel("inspector");
    child.auroraGame(action, JSON.stringify(args));
    // Movement keys belong to the game, and Space must not press Play again.
    if (action === "play" && !status?.playing) {
      setMenu(null);
      frame.current.focus();
      child.focus();
      child.document.querySelector("canvas")?.focus();
    }
  }
  function edit(op, data = {}) {
    if (op === "duplicate") setQuery("");
    send("edit", { op, ...data });
  }
  useEffect(() => {

    const interval = setInterval(() => {
      const child = frame.current?.contentWindow;
      if (child?.auroraBootError) {
        setNotice(child.auroraBootError);
        return;
      }
      if (!child?.auroraDocument || !child.auroraState) return;
      const next = JSON.parse(child.auroraState());
      if (!next) return;
      if (!booted.current) {
        booted.current = true;
        if (isolatedSample) return;
        loadingSaved.current = true;
        loadDraft().then((saved) => {
          if (saved) { draft.current = saved; send("load", saved); }
          else loadingSaved.current = false;
        }).catch(() => {
          loadingSaved.current = false;
          setNotice("Browser storage is unavailable. Use Save Project to keep your work.");
        });
        return;
      }
      if (loadingSaved.current && next.revision === 0 && !next.error) return;
      loadingSaved.current = false;
      if (draft.current !== null) {
        // The next autosave would replace a draft this version cannot open.
        if (next.revision === 0 && next.error) {
          keepUnreadableDraft(draft.current).catch(() => {});
          setNotice("Your saved workspace could not be opened. A copy was kept in this browser.");
        }
        draft.current = null;
      }
      if (revision.current !== next.revision) {
        revision.current = next.revision;
        const doc = JSON.parse(child.auroraDocument);
        doc.assets = (doc.assets ?? []).map(({ id, name }) => ({ id, name }));
        setProject(doc);
        // The document is always valid; an error only describes a rejected edit.
        if (!isolatedSample && next.revision !== 0) {
          setStorageStatus("Saving…");
          saveDraft(child.auroraDocument).then(() => {
            if (revision.current === next.revision) setStorageStatus("Saved locally");
          }).catch(() => { setStorageStatus("Unsaved"); setNotice("Autosave failed. Use Save Project to keep your work."); });
        }
      }
      setPendingView(previous => previous && (next.error || (next.scene === previous.scene
        && (previous.entity == null || next.selection === previous.entity))) ? null : previous);
      {
        setStatus((previous) => previous && ["revision", "scene", "selection", "playing", "gizmo", "can_undo", "can_redo", "error", "ray_shadows_active", "spatial_antialiasing_active", "snapping", "profiling", "surface", "rendered", "overlays"].every((key) => JSON.stringify(previous[key]) === JSON.stringify(next[key])) ? previous : next);
      }
    }, 40);
    return () => clearInterval(interval);
  }, []);
  useEffect(() => {
    if (isolatedSample) return;
    return connectAgents(() => frame.current?.contentWindow, setAgents);
  }, []);

  useEffect(() => {
    const onKey = (event) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "s") {
        event.preventDefault();
        commands.current.save?.();
        return;
      }
      if (event.target.closest("input, select, textarea, dialog")) return;
      if (event.key === "?") setDialog("shortcuts");
      if ((event.key === "Delete" || event.key === "Backspace") && !editingDisabled && selected) {
        event.preventDefault();
        edit("remove", { id: selected.id });
      }
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "z" && !editingDisabled) {
        event.preventDefault();
        send(event.shiftKey ? "redo" : "undo");
      }
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "d" && !editingDisabled) {
        event.preventDefault();
        if (duplicable) edit("duplicate", {id:selected.id});
      }
      if (event.key === "Escape") { setMenu(null); setWideView(false); }
      if (!editingDisabled && !event.metaKey && !event.ctrlKey) {
        const tool = { w: "move", e: "rotate", r: "scale" }[event.key.toLowerCase()];
        if (tool) send("gizmo", tool);
        if (event.key.toLowerCase() === "f") send("focus");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [editingDisabled, duplicable, selected?.id]);

  async function openFile(event) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    if (file.size > maxFileBytes) { setNotice("Project exceeds 32 MiB."); return; }
    try { send("load", await file.text()); setNotice(""); }
    catch { setNotice("The project file could not be read."); }
  }
  async function openModel(event, target = null) {
    const files = Array.from(event.target.files ?? []);
    event.target.value = "";
    if (!files.length) return;
    try {
      const before = target?.revision ?? revision.current;
      const model = await importModel(files);
      const live = JSON.parse(frame.current.contentWindow.auroraState());
      if (live.revision !== before || live.playing) throw new Error("Project changed. Choose the model file again.");
      setNotice("");
      if (target) send("reimport", { asset: target.id, data:model.data });
      else send("import", model);
    } catch (error) { setNotice(error.message); }
  }
  async function exportScene(platform) {
    if (!project || exporting) return;
    setMenu(null);
    setExporting(true);
    setNotice(`Packaging ${platform === "web" ? "Web" : "Native"} export…`);
    try {
      const documentText = frame.current.contentWindow.auroraDocument;
      const response = await fetch(`/api/export/${platform}`, {
        method: "POST", headers: { "Content-Type": "application/json" }, body: documentText,
      });
      if (!response.ok) throw new Error(await response.text());
      download(await response.blob(), `${assetFilename(JSON.parse(documentText).name)}-${platform}.zip`);
      setNotice(`${platform === "web" ? "Web" : "Native"} export downloaded.`);
    } catch (error) { setNotice(error.message || "Export failed."); }
    finally { setExporting(false); }
  }
  function ask(label, initial, action) {
    setMenu(null);
    const value = window.prompt(label, initial);
    if (value?.trim()) action(value.trim());
  }
  function saveProject() {
    if (!project) return;
    setMenu(null);
    download(new Blob([frame.current.contentWindow.auroraDocument], { type: "application/json" }), `${assetFilename(project.name)}.aurora.json`);
  }
  function addComponent(name, type, rotation = [0,0,0]) {
    setMenu(null);
    const parent = activePrefab?.entities.find((item) => !item.parent)?.id ?? null;
    edit("add_tree", { parent, nodes: [{ name, transform: { position: [0,3,0], rotation, scale: [1,1,1] }, components: { [type]: defaults[type] } }] });
  }
  function addGameplay(name) {
    setMenu(null);
    const { components, ...pose } = gameplay[name];
    const parent = activePrefab ? selected?.id ?? activePrefab.entities.find((item) => !item.parent)?.id : null;
    edit("add_tree", { parent, nodes: [{ name, transform: { ...cleanTransform(), ...pose }, components }] });
  }
  // The desktop app's menu bar and keys pressed inside the viewport use these.
  commands.current = {
    save: saveProject,
    open: () => { if (!editingDisabled) fileInput.current.click(); },
    new: () => { if (!editingDisabled && window.confirm("Start a new project? Save the current one first if you want to keep it.")) send("blank"); },
    import: () => { if (!editingDisabled) assetInput.current.click(); },
    play: () => { if (project) send("play"); },
    undo: () => { if (!editingDisabled) send("undo"); },
    redo: () => { if (!editingDisabled) send("redo"); },
    export_native: () => exportScene("native"),
    export_web: () => exportScene("web"),
    shortcuts: () => setDialog("shortcuts"),
    agents: () => setDialog("agents"),
  };
  useEffect(() => { window.auroraMenu = (name) => commands.current[name]?.(); }, []);
  function add(shape) {
    setMenu(null);
    const parent = activePrefab ? selected?.id ?? activePrefab.entities.find((item) => !item.parent)?.id : null;
    edit("add", { name: shape ? shapeNames[shape] : "Empty", parent, shape });
  }

  return <div className={classNames("application",wideView && "wide-view",shelf === "profile" && "profile-visible")} data-panel={compactPanel}>
    <header className="toolbar">
      <div className="brand"><Icon className="brand-mark" name="aurora" size={24}/><strong>Aurora</strong><span className="app-label">Editor</span></div>
      <div className="toolbar-menu">
        <button type="button" className="project-button" onClick={() => setMenu(menu === "project" ? null : "project")} aria-expanded={menu === "project"}>
          <Icon name="folder" size={16}/> {project?.name ?? "Project"} <span aria-hidden="true">⌄</span>
        </button>
        {menu === "project" && <div className="menu">
          <button type="button" disabled={editingDisabled} onClick={() => ask("Project name", project.name, (name) => edit("name_project", { name }))}>Rename project</button>
          <button type="button" disabled={editingDisabled} onClick={() => { setMenu(null); fileInput.current.click(); }}>Open project…</button>
          <button type="button" disabled={!project} onClick={saveProject}>Save project</button>
          <button type="button" disabled={editingDisabled} onClick={() => { setMenu(null); commands.current.new(); }}>New project</button>
          <button type="button" disabled={editingDisabled} onClick={() => {
            setMenu(null);
            if (window.confirm("Open the playable sample? It replaces the open project, so save that first if you want to keep it.")) send("playground");
          }}>Open playable sample</button>
          <button type="button" disabled={editingDisabled} onClick={() => {
            setMenu(null);
            window.open(isolatedSample ? "./" : "./?showcase=1", "_blank", "noopener");
          }}>{isolatedSample ? "Open saved workspace ↗" : "Preview Signal Station ↗"}</button>
        </div>}
        <input ref={fileInput} type="file" accept=".json,application/json" hidden onChange={openFile} aria-label="Open Aurora project file" />
        <input ref={assetInput} type="file" multiple hidden onChange={openModel} aria-label="Import glTF model and dependencies" />
        <input ref={replacementInput} type="file" multiple hidden aria-label="Replacement glTF model and dependencies"
          onChange={(event) => { const target = replacement.current; replacement.current = null; if (target) openModel(event, target); }} />
      </div>
      <div className="history" aria-label="History">
        <button type="button" aria-label="Undo" title="Undo" disabled={editingDisabled || !status?.can_undo} onClick={() => send("undo")}><Icon name="undo"/> <span>Undo</span></button>
        <button type="button" aria-label="Redo" title="Redo" disabled={editingDisabled || !status?.can_redo} onClick={() => send("redo")}><Icon name="redo"/> <span>Redo</span></button>
      </div>
      <div className="actions">
        <button type="button" className="agents-button" title="Connect AI agents to this editor" onClick={() => { setMenu(null); setDialog("agents"); }}>
          <i className={`agent-dot agent-${agents}`} aria-hidden="true"/> Agents</button>
        <button type="button" disabled={!project} onClick={() => send("play")}><Icon name={status?.playing?"stop":"play"} size={14}/> {status?.playing ? "Stop" : "Play"}</button>
        <div className="toolbar-menu">
          <button type="button" className="accent" disabled={!project || exporting} aria-expanded={menu === "export"} onClick={() => setMenu(menu === "export" ? null : "export")}>
            <Icon name="export" size={15}/> Export
          </button>
          {menu === "export" && <div className="menu align-end">
            <button type="button" onClick={() => exportScene("native")}>Native application (.zip)</button>
            <button type="button" onClick={() => exportScene("web")}>Standalone WebGPU (.zip)</button>
          </div>}
        </div>
      </div>
    </header>

    <nav className="compact-tabs" aria-label="Editor panels">{[["hierarchy","branch","Hierarchy"],["inspector","tune","Inspector"],["library","grid","Library"]].map(([id,icon,name])=>
      <button key={id} type="button" aria-pressed={compactPanel===id} onClick={()=>{setCompactPanel(id); setWideView(false);}}><Icon name={icon} size={15}/>{name}</button>)}</nav>
    <div className="workspace">
      <aside className="outliner">
        <div className="pane-menu">
          <PaneTitle icon="scene" action="+" title="Add scene" disabled={editingDisabled} onAction={() => ask("Scene name", "New Scene", (name) => edit("add_scene", { name }))}>Scenes</PaneTitle>
          <ul className="scene-list">
            {project?.scenes.map((item) => <li key={item.id}>
              <button type="button" className={classNames("scene-row", scene?.id === item.id && "scene-active")} aria-pressed={scene?.id === item.id}
                disabled={editingDisabled} onClick={() => send("scene", item.id)}>
                <Icon name="scene" size={14}/><span>{item.name}</span>
                {project.startup === item.id && <small title="Startup scene" aria-label="Startup scene">◆</small>}
              </button>
            </li>)}
          </ul>
          {scene && !activePrefab && <div className="scene-options">
            <button type="button" className="text-button" disabled={editingDisabled} onClick={() => ask("Scene name", scene.name, (name) => edit("rename_scene", { name }))}>Rename</button>
            <button type="button" className="text-button" disabled={editingDisabled || project.startup === scene.id} onClick={() => edit("set_startup")}>Set startup</button>
            <button type="button" className="text-button" disabled={editingDisabled || project.scenes.length < 2} onClick={() => edit("remove_scene")}>Delete</button>
          </div>}
        </div>
        <div className="pane-menu hierarchy">
          {activePrefab && <div className="prefab-mode"><strong>Editing {activePrefab.name}</strong>
            <button type="button" onClick={() => send("scene", lastScene.current ?? project.startup)} disabled={editingDisabled}>Back to scene</button>
          </div>}
          <PaneTitle icon="branch" count={scene?.entities.length} action="+" title="Add object" disabled={editingDisabled} onAction={() => setMenu(menu === "object" ? null : "object")}>Hierarchy</PaneTitle>
          {menu === "object" && <div className="menu object-menu">
            {Object.entries(shapeNames).map(([shape, name]) => <button key={shape} type="button" onClick={() => add(shape)}>{name}</button>)}
            <button type="button" onClick={() => add(null)}>Empty object</button>
            {Object.keys(gameplay).map((name) => <button key={name} type="button" onClick={() => addGameplay(name)}>{name}</button>)}
            <button type="button" onClick={() => addComponent("Point light", "point_light")}>Point light</button>
            <button type="button" onClick={() => addComponent("Sun", "light", [-50,-30,0])}>Directional light</button>
            <button type="button" disabled={Boolean(activePrefab)} onClick={() => { setMenu(null); send("camera_from_view"); }}>Camera from view</button>
          </div>}
          <label className="tree-search"><Icon name="search" size={15}/><input type="search" aria-label="Filter hierarchy" placeholder="Filter objects" value={query} onChange={e=>setQuery(e.target.value)}/></label>
          {scene?.entities.length ? <SceneTree query={query} key={scene.id} objects={scene.entities} selected={status?.selection} disabled={editingDisabled} choose={(id) => send("select", id)} />
            : <p className="empty">{scene ? "Add an object to begin." : "Loading scene…"}</p>}
        </div>
      </aside>

      <main className="stage" aria-label="Scene workspace">
        <div className="viewport-header"><div className="view-title"><Icon name="cube"/><strong>{activePrefab?.name ?? scene?.name ?? "Scene"}</strong><span className="view-mode">{status?.playing?"Play":"3D"}</span></div>
          <div className="view-actions">
            {[["Front",0,0],["Right",90,0],["Top",0,88]].map(([name,yaw,pitch]) => <button key={name} type="button" className="view-preset"
              aria-label={`${name} view`} disabled={editingDisabled} onClick={() => send("view",{yaw,pitch})}>{name}</button>)}
            <button type="button" className="overlay-toggle" aria-label="Show overlays" title="Grid, gizmo, and markers" aria-pressed={status?.overlays ?? true} disabled={editingDisabled}
              onClick={() => send("overlays", !status.overlays)}><Icon name="grid"/></button>
            <button type="button" aria-label="Frame selection" title="Frame selection (F)" disabled={!selected || editingDisabled} onClick={()=>send("focus")}><Icon name="frame"/> <span>Frame</span></button>
            <button type="button" aria-label="Reset view" title="Reset perspective view" disabled={editingDisabled} onClick={()=>send("reset_view")}><Icon name="home"/></button>
            <button type="button" aria-label={wideView?"Restore panels":"Expand viewport"} aria-pressed={wideView} title={wideView?"Restore panels (Esc)":"Expand viewport"} onClick={()=>setWideView(!wideView)}><Icon name={wideView?"restore":"expand"}/></button>
          </div></div>
        <div className="viewport">
          <iframe ref={frame} src="/player/?editor=1" title="Aurora 3D viewport" onLoad={({currentTarget}) => {
            // Keyboard events do not bubble out of the WebGPU iframe.
            currentTarget.contentWindow.addEventListener("keydown", event => {
              if (event.key === "Escape") {
                setWideView(false);
                if (JSON.parse(currentTarget.contentWindow.auroraState?.() || "null")?.playing) commands.current.play();
              }
              if (event.key === "?") setDialog("shortcuts");
              if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "s") {event.preventDefault(); commands.current.save();}
              if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "d") {event.preventDefault(); setQuery("");}
            }, {capture:true});
          }} />
          <div className="viewport-tools" role="group" aria-label="Gizmo">
            {["move","rotate","scale"].map((name,i)=><button type="button" key={name}
              aria-label={name[0].toUpperCase()+name.slice(1)} title={`${name[0].toUpperCase()+name.slice(1)} (${["W","E","R"][i]})`}
              aria-pressed={status?.gizmo===name} disabled={editingDisabled} onClick={()=>send("gizmo",name)}><Icon name={name} size={17}/></button>)}
            <span className="tool-divider"/>
            <button type="button" className="snap-toggle" aria-label="Snap transforms" title="Snap each drag's displacement in exact increments"
              aria-pressed={Boolean(snapping?.enabled)} disabled={editingDisabled || !snapping}
              onClick={() => send("snap", {...snapping, enabled: !snapping.enabled})}><Icon name="snap" size={17}/></button>
            {snapping?.enabled && <select className="snap-step" aria-label="Snap increment" title={snapTool === "rotate" ? "Degrees per step" : snapTool === "move" ? "World units per step" : "Scale increment"}
              disabled={editingDisabled} value={snapping[snapField]} onChange={event => send("snap", {...snapping, [snapField]:Number(event.target.value)})}>
              {snapPresets[snapTool].map(size => <option key={size} value={size}>{size}{snapTool === "rotate" ? "°" : snapTool === "move" ? "m" : "×"}</option>)}
            </select>}
          </div>
          <div className="viewport-hint"><span className="view-mode-dot"/> {status?.play?.player ? <>Playing <span className="hint-separator">/</span> WASD move · Space jump · Drag look · R restart · Esc stop</> : <>{status?.playing?"Scene camera":"Perspective"} <span className="hint-separator">/</span> RMB orbit · MMB pan · Scroll zoom</>}</div>
        </div>
        <section className="prefabs" aria-label="Project library">
          <div className="pane-title">
            <div className="library-head"><Icon name="grid" size={15}/><strong>Library</strong><div className="library-tabs" role="group" aria-label="Library view">
              <button type="button" aria-pressed={shelf === "prefabs"} onClick={() => setShelf("prefabs")}>Prefabs</button>
              <button type="button" aria-pressed={shelf === "assets"} onClick={() => setShelf("assets")}>Assets</button>
              <button type="button" aria-pressed={shelf === "profile"} onClick={() => setShelf("profile")}>Profiler</button>
            </div></div>
            {shelf === "prefabs" ? <button type="button" className="outline-accent" disabled={!selected || editingDisabled || Boolean(activePrefab)}
              onClick={() => ask("Prefab name", selected.name, (name) => edit("save_prefab", { id: selected.id, name }))}>Save selection</button>
              : shelf === "assets" ? <button type="button" className="outline-accent" disabled={editingDisabled} onClick={() => assetInput.current.click()}>Import glTF</button>
              : <button type="button" className="outline-accent" title="Project-wide setting written to exported scene" aria-pressed={Boolean(project?.spatial_antialiasing)} disabled={editingDisabled}
                onClick={() => edit("set_spatial_antialiasing", {enabled: !project.spatial_antialiasing})}>Spatial AA: {project?.spatial_antialiasing ? "On" : "Off"}</button>}
          </div>
          {shelf === "prefabs" ? <div className="prefab-shelf">
            {project?.prefabs.length
              ? project.prefabs.map((prefab) => <div className="prefab-tile" key={prefab.id}>
                <button type="button" disabled={editingDisabled || Boolean(activePrefab)} aria-label={`Instantiate ${prefab.name}`}
                  onClick={() => {
                    const matches = scene.entities.filter((item) => item.prefab === prefab.id).length;
                    edit("spawn_prefab", { prefab: prefab.id, parent: null, offset: [Math.min(matches + 1, 7) * 2.6, 0, 0] });
                  }}><span className="prefab-glyph"><Icon name="cube" size={22}/></span><span className="prefab-title">{prefab.name}<small>Prefab</small></span></button>
                <button type="button" className="prefab-edit" aria-label={`Edit prefab ${prefab.name}`} disabled={editingDisabled}
                  onClick={() => send("prefab", prefab.id)}><Icon name="pencil" size={13}/></button>
                <button type="button" className="prefab-remove" aria-label={`Delete prefab ${prefab.name}`} disabled={editingDisabled}
                  onClick={() => edit("remove_prefab", { prefab: prefab.id })}><Icon name="close" size={13}/></button>
              </div>)
              : <p className="empty">Save a selection to reuse it in any scene.</p>}
          </div> : shelf === "assets" ? <div className="asset-shelf">
            {project?.assets.length ? project.assets.map((asset) => {
              const uses = assetUses.get(asset.id) ?? [];
              const expanded = usageAsset === asset.id;
              return <article className="asset-row" key={asset.id}>
                <div className="asset-row-main">
                  <div className="asset-title"><Icon name="cube" size={18}/><strong title={asset.name}>{asset.name}</strong></div>
                  <button type="button" className="asset-uses" aria-label={`Show uses of ${asset.name}`} aria-expanded={expanded}
                    onClick={() => setUsageAsset(expanded ? null : asset.id)}>{uses.length} direct {uses.length === 1 ? "use" : "uses"}</button>
                  <button type="button" disabled={editingDisabled} aria-label={`Place model ${asset.name}`}
                    onClick={() => edit("add_model", { asset: asset.id })}>Place</button>
                  <button type="button" disabled={editingDisabled} aria-label={`Reimport model ${asset.name}`}
                    title="Replace the source for every usage; Undo restores it" onClick={() => {
                      replacement.current = { id:asset.id, revision:revision.current };
                      replacementInput.current.click();
                    }}>Reimport…</button>
                  <button type="button" aria-label={`Delete model ${asset.name}`}
                    title={uses.length ? "Detach all direct uses before deleting" : "Delete unused model"}
                    disabled={editingDisabled || uses.length > 0} onClick={() => edit("remove_model", { asset: asset.id })}>Delete</button>
                </div>
                {expanded && <div className="usage-list">{uses.length ? uses.map((use) =>
                  <button type="button" key={use.object} disabled={editingDisabled}
                    onClick={() => send("reveal",[use.scene,use.object])}>{use.label}</button>)
                  : <span>No references. Safe to delete.</span>}</div>}
              </article>;
            }) : <p className="empty">Select a GLB, or a glTF with its local buffers and textures.</p>}
          </div> : <Profiler childWindow={() => frame.current?.contentWindow} active={!wideView} status={status}/>}
        </section>
      </main>

      <Inspector entity={viewBlocked ? null : selected} scene={scene} scenes={project?.scenes} edit={edit} disabled={editingDisabled}
        assets={project?.assets} prefabs={project?.prefabs} openPrefab={(id) => send("prefab", id)} duplicable={duplicable} viewingPrefab={Boolean(activePrefab) || pendingView !== null} />
    </div>
    <footer className="statusbar">
      <div className="session-state"><i aria-hidden="true"/><span>{scene ? storageStatus : "Starting Aurora…"}</span><span className="foot-count">{scene ? `${scene.entities.length} objects` : ""}</span></div>
      {project && <div className="render-tools">
        <label><Toggle value={project.ray_traced_shadows} disabled={editingDisabled} error={status?.error}
          change={(enabled) => edit("set_ray_traced_shadows", { enabled })} />
          {project.ray_traced_shadows && !status?.ray_shadows_active ? "Ray shadows · raster fallback" : "Ray shadows"}</label>
        <label><span>Render scale</span><select value={project.render_scale} disabled={editingDisabled}
          onChange={(event) => edit("set_render_scale", { scale: Number(event.target.value) })}>
          <option value={1}>100%</option><option value={0.75}>75%</option><option value={0.5}>50%</option>
        </select></label>
        <span className="resolution" title="Internal render resolution">{status?.rendered?.join(" × ")}</span>
      </div>}
      <span role="status" className={classNames(status?.error && "error")}>{status?.error || notice || (status?.playing ? "Playing" : "")}</span>
    </footer>
    {dialog === "agents" && <AgentsDialog state={agents} close={() => setDialog(null)} />}
    {dialog === "shortcuts" && <ShortcutsDialog close={() => setDialog(null)} />}
  </div>;
}

createRoot(document.getElementById("root")).render(<EditorApp />);
