import React, { useEffect, useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { connectAgents, editViewport } from "./agent.js";
import { importModel, importSound, keepUnreadableDraft, loadDraft, saveDraft } from "./assets.js";
import { assetReferences, inspectScene, checkImport } from "./audit.mjs";
import { Dialog, AgentsDialog, AuditDialog, FindDialog, ShortcutsDialog, TourDialog } from "./dialogs.jsx";
import { ColorField, Field, Toggle, VectorField } from "./fields.jsx";
import { componentNames, defaults, gameplay, looks, shapeNames, studioLook } from "./catalog.js";
import { BrushBar, ComponentFields, newLandscape } from "./components.jsx";
import { landscapeStyle, landscapeStyles, riverSheet, waterSheet, waterfallGroup } from "./landscape-presets.mjs";
import { PropLibrary } from "./PropLibrary.jsx";
import { kits, prefabSlot, propTree, props, realistic, workshop } from "./props.mjs";
import { MaterialDialog } from "./materials.jsx";
import { ShotTrack } from "./shots.jsx";
import { introSettings } from "./shots.mjs";
import { LayoutDialog } from "./layout.jsx";
import { Icon } from "./icons.jsx";
import { Playtest } from "./playtest.jsx";
import { observePlay, playPhase } from "./play-observation.mjs";
import { Profiler } from "./profiler.jsx";
import { applyTransform, createTransformAxisQueue } from "./transform.mjs";
import "./style.css";

const maxFileBytes = 32 * 1024 * 1024;
// A showcase tab is intentionally independent of the author's persisted draft.
const isolatedSample = new URLSearchParams(window.location.search).get("showcase") === "1";
const exportNames = { web: "Web", native: "Native", page: "Single-file" };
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
function SceneSettings({ scene, edit, disabled, hasPlayer, playing }) {
  const intro = introSettings(scene,hasPlayer);
  const look = { ...studioLook, ...scene.environment };
  const toggle = (field, name) => <label className="field"><span>{name}</span><Toggle value={look[field]} disabled={disabled} change={change(field)} /></label>;
  const change = (field) => (value) => edit("set_environment", { environment: { ...look, [field]: value } });
  const number = (field, name, min, max, step) => <Field type="number" name={name} min={min} max={max} step={step}
    value={Number(look[field].toFixed(3))} change={change(field)} disabled={disabled} />;
  const current = Object.keys(looks).find((name) => JSON.stringify({ ...studioLook, ...looks[name] }) === JSON.stringify(
    Object.fromEntries(Object.keys(studioLook).map((key) => [key, look[key]]))));
  return <aside className="inspector">
    <PaneTitle icon="tune">Scene settings</PaneTitle>
    <div className="inspector-content" key={scene.id}>
      <div className="object-identity"><span className="identity-icon"><Icon size={23} name="scene"/></span>
        <div><strong>{scene.name}</strong><small>Environment · Cinematic intro</small></div></div>
      <div className="fields">
        <label className="field"><span>Look</span><select value={current ?? ""} disabled={disabled}
          onChange={(event) => edit("set_environment", { environment: looks[event.target.value] })}>
          {!current && <option value="" disabled>Custom</option>}
          {Object.keys(looks).map((name) => <option key={name}>{name}</option>)}
        </select></label>
        {toggle("sky", "Sky")}
        <ColorField name={look.sky ? "Sky color" : "Background"} value={look.background} change={change("background")} disabled={disabled} />
        {look.sky && <ColorField name="Horizon" value={look.horizon} change={change("horizon")} disabled={disabled} />}
        {look.sky && number("clouds", "Clouds", 0, 1, .05)}
        {number("ambient", "Ambient light", 0, 8, .1)}
        {number("exposure", "Exposure", .1, 8, .1)}
        {number("bloom", "Bloom", 0, 3, .1)}
        {number("fog", "Fog density", 0, .5, .001)}
        {number("occlusion", "Contact shade", 0, 2, .1)}
        {toggle("reflections", "Reflections")}
      </div>
      <fieldset className="shot-track intro-settings">
      <legend>Gameplay intro</legend>
      <label className="field"><span>Play camera track first</span><Toggle value={intro.enabled}
        disabled={disabled || playing || (!intro.enabled && !intro.available)}
        change={enabled => edit("set_intro", {seconds: enabled ? intro.suggested : null})}/></label>
      {intro.enabled && <Field name="Intro duration (seconds)" type="number" min={intro.min} max={intro.max} step={.1}
        value={scene.intro_seconds} disabled={disabled || playing} change={seconds => edit("set_intro", {seconds})}/>}
      <p>{intro.reason || "Plays the authored camera cues before gameplay. Enter, gamepad Y / Triangle or the Skip intro button returns control to the player."}</p>
      </fieldset>
      <p className="empty">Select an object to edit it.</p>
    </div>
  </aside>;
}

function findShortcut(event) {
  if (!(event.metaKey || event.ctrlKey) || event.key.toLowerCase() !== "k") return false;
  event.preventDefault();
  if (!event.repeat) window.auroraMenu?.("find");
  return true;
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
      const icon = item.prefab ? "linked" : item.components.light || item.components.point_light ? "light" : item.components.camera ? "camera" : (item.components.mesh || item.components.model || item.components.terrain) ? "cube" : "empty";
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

function Inspector({ animation, preview, hasPlayer, openMaterial, openLayout, entity, scene, scenes, edit, editAxis, send, brush, disabled, assets, sounds, prefabs, openPrefab, duplicable, viewingPrefab, playing }) {
  const [copied, setCopied] = useState(null);
  const [part, setPart] = useState("all");
  const [linked, setLinked] = useState(false);
  if (!entity && scene && !viewingPrefab) return <SceneSettings scene={scene} edit={edit} disabled={disabled} hasPlayer={hasPlayer} playing={playing} />;
  if (!entity) return <aside className="inspector"><PaneTitle icon="tune">Inspector</PaneTitle><p className="empty">Select an object in the hierarchy or viewport.</p></aside>;
  const set = (op, data) => edit(op, { id: entity.id, ...data });
  const transform = entity.transform;
  const reset = applyTransform(transform, cleanTransform(), part);
  const paste = copied && applyTransform(transform, copied.transform, part);
  const target = part === "all" ? "transform" : part;
  const components = entity.components;
  const addable = Object.keys(defaults).filter((key) => !components[key]);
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
        <div><strong>{entity.name}</strong><small>{source?"Linked prefab":model?"Imported model":components.mesh?shapeNames[components.mesh.shape]:components.terrain?"Terrain":components.camera?"Scene camera":components.light?"Directional light":components.point_light?"Point light":"Scene object"}</small></div></div>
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
              action={property === "scale" && <button type="button" className="link-scale" aria-pressed={linked}
                disabled={disabled} onClick={() => setLinked(!linked)} title="Keep scale proportions when editing an axis">
                <Icon name="linked" size={12}/>Link axes</button>}
              change={(vector, axis) => editAxis({scene:scene.id,id:entity.id,property,axis,value:vector[axis],linked})} />;
          })}
          <div className="transform-tools">
            <select aria-label="Transform channels" value={part} disabled={disabled} onChange={event => setPart(event.target.value)}>
              <option value="all">All</option>
              <option value="position">Position</option>
              <option value="rotation">Rotation</option>
              <option value="scale">Scale</option>
            </select>
            <button type="button" disabled={disabled} title="Copy all local transform values" aria-label="Copy transform"
              onClick={() => setCopied({ name:entity.name, transform })}>Copy</button>
            <button type="button" disabled={disabled || !paste} aria-label={`Paste ${target}`}
              onClick={() => set("set_transform", { transform:paste })}>Paste</button>
            <button type="button" disabled={disabled || !reset} aria-label={`Reset ${target}`}
              onClick={() => set("set_transform", { transform:reset })}>Reset</button>
          </div>
          {copied && <small className="copy-source" aria-live="polite" title={copied.name}>Copied from {copied.name}</small>}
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
          {type === "mesh" && <button type="button" className="object-action material-open" disabled={disabled || playing}
            onClick={openMaterial}><Icon name="tune" size={14}/> Material Studio…</button>}
          <ComponentFields animation={animation} type={type} value={value} scenes={scenes?.filter((item) => item.id !== scene.id)} disabled={disabled} change={(next) => component(type, next)}
            objects={scene.entities} sounds={sounds} brush={brush} send={send} />
          {type === "camera" && !viewingPrefab && <ShotTrack scene={scene} entity={entity} send={send}
            disabled={disabled || playing} hasPlayer={hasPlayer} preview={preview}/>}
          {type !== "terrain" && <button className="text-button" type="button" disabled={disabled} onClick={() => component(type, null)}>Remove {componentNames[type].toLowerCase()}</button>}
        </div>
      </details>)}
      <div className="fields last-fields">
        <select aria-label="Add component" value="" disabled={disabled || Boolean(source) || addable.length === 0}
          onChange={(event) => component(event.target.value, defaults[event.target.value])}>
          <option value="" disabled>Add component…</option>
          {addable.map((key) => <option key={key} value={key}>{componentNames[key]}</option>)}
        </select>
        <button className="object-action" type="button" disabled={disabled || playing || viewingPrefab} title="Rest it on whatever is below"
          onClick={() => send("drop")}><Icon name="move" size={14}/> Drop to ground</button>
        <button className="object-action" type="button" disabled={disabled || playing || !duplicable}
          onClick={openLayout}><Icon name="grid" size={14}/> Arrange objects…</button>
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
  const axisEdits = useRef(null);
  if (axisEdits.current === null) axisEdits.current = createTransformAxisQueue(includeTransform => {
    const child = frame.current?.contentWindow;
    if (typeof child?.auroraGame !== "function") return null;
    const state = JSON.parse(child.auroraState() || "null");
    if (!state) return null;
    const snapshot = {child,generation:child.auroraGame,scene:state.scene,selection:state.selection,revision:state.revision};
    if (includeTransform) {
      const doc = JSON.parse(child.auroraDocument || "null");
      const shown = [...(doc?.scenes ?? []),...(doc?.prefabs ?? [])].find(item=>item.id===state.scene);
      snapshot.transform = shown?.entities.find(item=>item.id===state.selection)?.transform;
    }
    return snapshot;
  }, (origin,task)=>editViewport(origin.child,task));
  const fileInput = useRef(null);
  const assetInput = useRef(null);
  const soundInput = useRef(null);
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
  const observation = useRef({active:null, entries:[]});
  const observedSceneNames = useRef(new Map());
  const [playMessages, setPlayMessages] = useState(observation.current.entries);
  const phase = status?.phase ?? {kind:"edit"};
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
  const [propStyle, setPropStyle] = useState("Stylized");
  const activePrefab = project?.prefabs.find((item) => item.id === status?.scene);
  const scene = activePrefab ?? project?.scenes.find((item) => item.id === status?.scene) ?? project?.scenes[0];
  if (scene && !activePrefab) lastScene.current = scene.id;
  const selected = scene?.entities.find((item) => item.id === status?.selection);
  // Objects can change while the game runs; scenes and the view cannot.
  const locked = !project;
  const editingDisabled = locked || status?.playing;
  const hasPlayer = useMemo(() => Boolean(scene && inspectScene(scene, project.prefabs).players.length), [scene, project]);
  const duplicable = Boolean(selected && (!activePrefab || selected.parent != null));
  const snapping = status?.snapping;
  const snapTool = status?.gizmo ?? "move";
  const snapField = snapFields[snapTool];
  const assetUses = useMemo(() => project && assetReferences(project), [project]);
  const viewBlocked = pendingView !== null && (status?.scene !== pendingView.scene
    || (pendingView.entity != null && status?.selection !== pendingView.entity));

  function send(action, args = null) {
    const child = frame.current?.contentWindow;
    if (typeof child?.auroraGame !== "function") return;
    axisEdits.current.invalidate();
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
  async function editAxis(intent) {
    try { return await axisEdits.current.submit(intent); }
    catch (error) {
      setNotice(error.message || "Transform edit failed.");
      return false;
    }
  }
  useEffect(() => {

    let autosave = true;
    function saveRevision(child, version) {
      setStorageStatus("Saving…");
      saveDraft(child.auroraDocument).then(() => {
        if (revision.current === version) setStorageStatus("Saved locally");
      }).catch(() => {
        if (revision.current !== version) return;
        setStorageStatus("Unsaved");
        setNotice("Autosave failed. Use Save Project to keep your work.");
      });
    }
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
          autosave = false;
          setStorageStatus("Autosave paused");
          setNotice("Browser storage is unavailable. Use Save Project to keep your work.");
        });
        return;
      }
      if (loadingSaved.current && next.revision === 0 && !next.error) return;
      loadingSaved.current = false;
      if (draft.current !== null) {
        // The next autosave would replace a draft this version cannot open.
        if (next.revision === 0 && next.error) {
          autosave = false;
          setStorageStatus("Autosave paused");
          keepUnreadableDraft(draft.current).then(() => {
            autosave = true;
            if (revision.current !== 0) saveRevision(child, revision.current);
            else setStorageStatus("Recovery copy saved");
            setNotice("Your workspace could not be opened. A copy was kept in this browser.");
          }).catch(() => {
            setNotice("Recovery copy failed. Autosave is paused to protect the original. Use Save Project.");
          });
        }
        draft.current = null;
      }
      if (revision.current !== next.revision) {
        revision.current = next.revision;
        const doc = JSON.parse(child.auroraDocument);
        doc.assets = (doc.assets ?? []).map(({ id, name }) => ({ id, name }));
        doc.sounds = (doc.sounds ?? []).map(({ id, name }) => ({ id, name }));
        observedSceneNames.current = new Map(doc.scenes.map(item=>[item.id,item.name]));
        setProject(doc);
        // The document is always valid; an error only describes a rejected edit.
        if (autosave && !isolatedSample && next.revision !== 0) saveRevision(child, next.revision);
      }
      setPendingView(previous => previous && (next.error || (next.scene === previous.scene
        && (previous.entity == null || next.selection === previous.entity))) ? null : previous);
      const observed = observePlay(observation.current,next,observedSceneNames.current);
      if (observation.current.entries !== observed.entries) setPlayMessages(observed.entries);
      observation.current = observed;
      next.phase = playPhase(next);
      {
        setStatus((previous) => previous && ["revision", "phase", "scene", "shot_preview", "clips", "clip_preview", "selection", "playing", "gizmo", "can_undo", "can_redo", "error", "ray_shadows_active", "spatial_antialiasing_active", "snapping", "profiling", "surface", "rendered", "overlays", "brush", "bots"].every((key) => JSON.stringify(previous[key]) === JSON.stringify(next[key])) ? previous : next);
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
      if (event.isComposing || findShortcut(event)) return;
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "s") {
        event.preventDefault();
        commands.current.save?.();
        return;
      }
      if (event.target.closest("input, select, textarea, dialog")) return;
      if (event.key === "?") setDialog("shortcuts");
      if ((event.key === "Delete" || event.key === "Backspace") && !locked && selected) {
        event.preventDefault();
        if (!event.repeat && !viewBlocked) edit("remove", { id: selected.id });
      }
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "z" && !locked) {
        event.preventDefault();
        send(event.shiftKey ? "redo" : "undo");
      }
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "d" && !locked) {
        event.preventDefault();
        if (!event.repeat && !viewBlocked && duplicable) edit("duplicate", {id:selected.id});
      }
      if (event.key === "Escape") {
        setMenu(null);
        setWideView(false);
        if (status?.playing) send("play",false);
      }
      if (!editingDisabled && !event.metaKey && !event.ctrlKey) {
        const tool = { w: "move", e: "rotate", r: "scale" }[event.key.toLowerCase()];
        if (tool) send("gizmo", tool);
        if (event.key.toLowerCase() === "f") send("focus");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [locked, editingDisabled, duplicable, selected?.id, viewBlocked, status?.playing]);

  async function openFile(event) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    if (file.size > maxFileBytes) { setNotice("Project exceeds 32 MiB."); return; }
    const before = revision.current;
    let json;
    try { json = await file.text(); }
    catch { setNotice("The project file could not be read."); return; }
    try {
      checkImport(JSON.parse(frame.current.contentWindow.auroraState()), before, "project");
      send("load", json);
      setNotice("");
    } catch (error) { setNotice(error.message); }
  }
  async function openModel(event, target = null) {
    const files = Array.from(event.target.files ?? []);
    event.target.value = "";
    if (!files.length) return;
    try {
      const before = target?.revision ?? revision.current;
      const model = await importModel(files);
      const live = JSON.parse(frame.current.contentWindow.auroraState());
      checkImport(live, before, "model");
      setNotice("");
      if (target) send("reimport", { asset: target.id, data:model.data });
      else send("import", model);
    } catch (error) { setNotice(error.message); }
  }
  async function openSound(event) {
    const [file] = event.target.files ?? [];
    event.target.value = "";
    if (!file) return;
    try {
      const before = revision.current;
      const sound = await importSound(file);
      checkImport(JSON.parse(frame.current.contentWindow.auroraState()), before, "sound");
      send("import_sound", sound);
      setNotice("");
      setShelf("assets");
    } catch (error) { setNotice(error.message); }
  }
  async function exportScene(platform) {
    if (!project || exporting) return;
    setMenu(null);
    setExporting(true);
    setNotice(`Packaging ${exportNames[platform]} export…`);
    try {
      const documentText = frame.current.contentWindow.auroraDocument;
      const response = await fetch(`/api/export/${platform}`, {
        method: "POST", headers: { "Content-Type": "application/json" }, body: documentText,
      });
      if (!response.ok) throw new Error(await response.text());
      download(await response.blob(), `${assetFilename(JSON.parse(documentText).name)}${platform === "page" ? ".html" : `-${platform}.zip`}`);
      setNotice(`${exportNames[platform]} export prepared.${platform === "page" ? " Send the file to anyone, or put it on any web host." : ""}`);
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
  // New things appear where the view is looking, on the half-metre grid.
  function ahead([x, y, z], spacing = 2, root = null) {
    // Panning does not change the project revision or refresh React status.
    const live = frame.current?.contentWindow?.auroraState?.();
    const [tx = 0, , tz = 0] = activePrefab ? [] : (live && JSON.parse(live)?.view_target) || [];
    const near = (value) => Math.round(value * 2) / 2;
    const spot = [x + near(tx), y, z + near(tz)];
    const taken = () => scene.entities.some(({ parent, components, transform: { position } }) => (parent ?? null) === root
      && !components.terrain && Math.hypot(...position.map((value, axis) => value - spot[axis])) < 1.2);
    while (taken()) spot[0] += spacing;
    return spot;
  }
  function addLandscape(name) {
    setMenu(null);
    const id = project.next_id;
    const land = newLandscape();
    const style = landscapeStyle(name, 1 + Math.floor(Math.random() * 9999));
    const node = {...land, name, children:style.children,
      components:{...land.components, scatter:style.layers ?? land.components.scatter}};
    send("batch", [
      { op:"add_tree", parent:null, nodes:[node] },
      { op:"sculpt", id, strokes:style.strokes },
      ...(scene.environment ? [] : [{ op:"set_environment", environment:{...studioLook,...looks.Daylight} }]),
    ]);
  }
  function addWater(make) {
    setMenu(null);
    const parent = activePrefab?.entities.find(item=>item.parent == null)?.id ?? null;
    edit("add_tree",{parent,nodes:[make({position:ahead([0,0,0],12,parent)})]});
  }
  function addGameplay(name) {
    setMenu(null);
    const { components, character, ...pose } = gameplay[name];
    if (character) { send("add_character", { name, position: ahead([0, .92, 0]), components }); return; }
    pose.position = ahead(pose.position);
    const parent = activePrefab ? selected?.id ?? activePrefab.entities.find((item) => !item.parent)?.id : null;
    edit("add_tree", { parent, nodes: [{ name, transform: { ...cleanTransform(), ...pose }, components }] });
  }
  function openPreview(kind) {
    if (!selected || editingDisabled || (dialog && dialog !== "tour") || viewBlocked) return;
    setMenu(null);
    setDialog({kind, revision:status.revision, scene:scene.id, object:selected.id});
  }
  const Preview = dialog?.kind === "layout" ? LayoutDialog : dialog?.kind === "material" ? MaterialDialog : null;
  const previewTitle = Preview === LayoutDialog ? "Arrange objects" : "Material Studio";
  function applyPreview(action,args) {
    const live = JSON.parse(frame.current?.contentWindow?.auroraState?.() || "null");
    if (live && !live.playing && live.revision === dialog.revision && live.scene === dialog.scene && live.selection === dialog.object) {
      if (Preview === LayoutDialog) setQuery("");
      send(action,args);
    } else setNotice("Scene changed. Reopen " + previewTitle + ".");
    setDialog(null);
  }

  // The desktop app's menu bar and keys pressed inside the viewport use these.
  commands.current = {
    layout: () => { if (duplicable && !dialog) openPreview("layout"); },
    save: saveProject,
    open: () => { if (!editingDisabled) fileInput.current.click(); },
    new: () => { if (!editingDisabled && window.confirm("Start a new project? Save the current one first if you want to keep it.")) send("blank"); },
    export_page: () => exportScene("page"),
    import: () => { if (!editingDisabled) assetInput.current.click(); },
    import_sound: () => { if (!editingDisabled) soundInput.current.click(); },
    find: () => { if (project && !dialog) { setMenu(null); setDialog("find"); } },
    tour: () => { setMenu(null); setDialog("tour"); },
    audit: () => { if (project) { setMenu(null); setDialog("audit"); } },
    play: () => { if (project) send("play"); },
    undo: () => { if (!locked) send("undo"); },
    redo: () => { if (!locked) send("redo"); },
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

  return <div className={classNames("application",wideView && "wide-view",(shelf === "profile" || shelf === "playtest") && "profile-visible")} data-panel={compactPanel}>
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
          <button type="button" disabled={!project} onClick={commands.current.find}>Find object…</button>
          <button type="button" disabled={!project} onClick={commands.current.tour}>Editor tour…</button>
          <button type="button" disabled={!project} onClick={commands.current.audit}>Project audit…</button>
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
        <input ref={soundInput} type="file" accept=".wav,.mp3,.ogg,.flac,audio/*" hidden onChange={openSound} aria-label="Import sound file" />
        <input ref={replacementInput} type="file" multiple hidden aria-label="Replacement glTF model and dependencies"
          onChange={(event) => { const target = replacement.current; replacement.current = null; if (target) openModel(event, target); }} />
      </div>
      <div className="history" aria-label="History">
        <button type="button" aria-label="Undo" title="Undo" disabled={locked || !status?.can_undo} onClick={() => send("undo")}><Icon name="undo"/> <span>Undo</span></button>
        <button type="button" aria-label="Redo" title="Redo" disabled={locked || !status?.can_redo} onClick={() => send("redo")}><Icon name="redo"/> <span>Redo</span></button>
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
            <button type="button" onClick={() => exportScene("page")}>Single web page to share (.html)</button>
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
          <PaneTitle icon="branch" count={scene?.entities.length} action="+" title="Add object" disabled={locked} onAction={() => setMenu(menu === "object" ? null : "object")}>Hierarchy</PaneTitle>
          {menu === "object" && <div className="menu object-menu">
            <span className="menu-label">Game objects</span>
            {Object.keys(gameplay).map((name) => <button key={name} type="button" disabled={Boolean(activePrefab) && Boolean(gameplay[name].character)} onClick={() => addGameplay(name)}>{name}</button>)}
            <span className="menu-label">World</span>
            {landscapeStyles.map(name=><button type="button" key={name} disabled={Boolean(activePrefab) || editingDisabled}
              onClick={()=>addLandscape(name)}>{name}</button>)}
            <button type="button" disabled={editingDisabled || viewBlocked} onClick={()=>addWater(waterSheet)}>Water surface</button>
            <button type="button" disabled={editingDisabled || viewBlocked} onClick={()=>addWater(riverSheet)}>River section</button>
            <button type="button" disabled={editingDisabled || viewBlocked} onClick={()=>addWater(waterfallGroup)}>Waterfall</button>
            <span className="menu-label">Shapes</span>
            {Object.entries(shapeNames).map(([shape, name]) => <button key={shape} type="button" onClick={() => add(shape)}>{name}</button>)}
            <button type="button" onClick={() => add(null)}>Empty object</button>
            <span className="menu-label">Light and camera</span>
            <button type="button" onClick={() => addComponent("Point light", "point_light")}>Point light</button>
            <button type="button" onClick={() => addComponent("Sun", "light", [-50,-30,0])}>Directional light</button>
            <button type="button" disabled={Boolean(activePrefab) || editingDisabled} onClick={() => { setMenu(null); send("camera_from_view"); }}>Camera from view</button>
          </div>}
          <label className="tree-search"><Icon name="search" size={15}/><input type="search" aria-label="Filter hierarchy" placeholder="Filter objects" value={query} onChange={e=>setQuery(e.target.value)}/></label>
          {scene?.entities.length ? <SceneTree query={query} key={scene.id} objects={scene.entities} selected={status?.selection} disabled={locked} choose={(id) => send("select", id)} />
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
              if (event.isComposing || findShortcut(event)) return;
              if (event.key === "Escape") {
                setWideView(false);
                if (JSON.parse(currentTarget.contentWindow.auroraState?.() || "null")?.playing) {
                  event.preventDefault();
                  currentTarget.contentWindow.auroraGame("play","false");
                }
                return;
              }
              if (event.key === "?") setDialog("shortcuts");
              if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "s") {event.preventDefault(); commands.current.save();}
              if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "d") {event.preventDefault(); setQuery("");}
            }, {capture:true});
          }} />
          {status?.shot_preview != null ? <button className="shot-exit" type="button" onClick={()=>send("shot_preview",null)}>
            Exit preview · {status.shot_preview.toFixed(2)}s</button> : !status?.playing && <div className="viewport-tools" role="group" aria-label="Gizmo">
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
            {snapping?.enabled && <button type="button" className="snap-toggle" aria-label="Snap to surfaces" title="Also pull moved objects flush against their neighbors"
              aria-pressed={snapping.faces} disabled={editingDisabled} onClick={() => send("snap", {...snapping, faces: !snapping.faces})}><Icon name="cube" size={15}/></button>}
          </div>}
          {status?.brush && !status.playing && selected?.components.terrain && <BrushBar brush={status.brush} send={send} />}
          {status?.shot_preview == null && <div className="viewport-hint"><span className="view-mode-dot"/>
            {phase.kind === "intro" ? <>Cinematic intro <span className="hint-separator">/</span> {phase.remaining}s · Enter to skip</>
              : phase.kind === "handoff" ? "Release intro controls to play"
              : phase.kind === "paused" ? "Paused · P to resume · Esc to stop"
              : phase.kind === "finished" ? "Run finished · R to restart · Esc to stop"
              : phase.kind === "waterfall" ? "Strong flow · Swim clear of the falls · Esc stop"
              : phase.kind === "swimming" ? "WASD swim · Hold Space to rise · P pause · Esc stop"
              : phase.kind === "playing" ? "WASD move · Space jump · F use · Drag look · P pause · Esc stop"
              : <>{phase.kind==="orbit"?"Scene camera":"Perspective"} <span className="hint-separator">/</span> RMB orbit · MMB pan · Scroll zoom</>}
          </div>}
          <span className="sr-only" aria-live="polite">{status?.playing ? playMessages.at(-1)?.text : ""}</span>
        </div>
        <section className="prefabs" aria-label="Project library">
          <div className="pane-title">
            <div className="library-head"><Icon name="grid" size={15}/><strong>Library</strong><div className="library-tabs" role="group" aria-label="Library view">
              <button type="button" aria-pressed={shelf === "prefabs"} onClick={() => setShelf("prefabs")}>Prefabs</button>
              <button type="button" aria-pressed={shelf === "assets"} onClick={() => setShelf("assets")}>Assets</button>
              <button type="button" aria-pressed={shelf === "playtest"} onClick={() => setShelf("playtest")}>Playtest</button>
              <button type="button" aria-pressed={shelf === "profile"} onClick={() => setShelf("profile")}>Profiler</button>
            </div></div>
            {shelf === "prefabs" ? <button type="button" className="outline-accent" disabled={!selected || editingDisabled || Boolean(activePrefab)}
              onClick={() => ask("Prefab name", selected.name, (name) => edit("save_prefab", { id: selected.id, name }))}>Save selection</button>
              : shelf === "assets" ? <div className="playtest-buttons"><button type="button" className="outline-accent" disabled={editingDisabled} onClick={() => soundInput.current.click()}>Import sound</button>
                <button type="button" className="outline-accent" disabled={editingDisabled} onClick={() => assetInput.current.click()}>Import glTF</button></div>
              : shelf === "playtest" ? null
              : <button type="button" className="outline-accent" title="Project-wide setting written to exported scene" aria-pressed={Boolean(project?.spatial_antialiasing)} disabled={editingDisabled}
                onClick={() => edit("set_spatial_antialiasing", {enabled: !project.spatial_antialiasing})}>Spatial AA: {project?.spatial_antialiasing ? "On" : "Off"}</button>}
          </div>
          {shelf === "prefabs" ? <div className="prefab-shelf">
            {project?.prefabs.length
              ? project.prefabs.map((prefab) => <div className="prefab-tile" key={prefab.id}>
                <button type="button" disabled={editingDisabled || Boolean(activePrefab)} aria-label={`Instantiate ${prefab.name}`}
                  onClick={() => {
                    edit("spawn_prefab", { prefab: prefab.id, parent: null, offset: prefabSlot(scene.entities) });
                  }}><span className="prefab-glyph"><Icon name="cube" size={22}/></span><span className="prefab-title">{prefab.name}<small>Prefab</small></span></button>
                <button type="button" className="prefab-edit" aria-label={`Edit prefab ${prefab.name}`} disabled={editingDisabled}
                  onClick={() => send("prefab", prefab.id)}><Icon name="pencil" size={13}/></button>
                <button type="button" className="prefab-remove" aria-label={`Delete prefab ${prefab.name}`} disabled={editingDisabled}
                  onClick={() => edit("remove_prefab", { prefab: prefab.id })}><Icon name="close" size={13}/></button>
              </div>)
              : <p className="empty">Save a selection to reuse it in any scene.</p>}
          </div> : shelf === "assets" ? <div className="asset-shelf">
            <button type="button" className="prop-open" disabled={editingDisabled || viewBlocked}
              onClick={()=>setDialog("props")}><Icon name="cube" size={18}/>Prop library… <small>{props.length+realistic.length+workshop.length} props · {kits.length} sets</small></button>
            {project && !project.assets.length && !project.sounds.length && <p className="empty">Import a GLB, a glTF with its local buffers and textures, or a sound file.</p>}
            {project && [...project.assets, ...project.sounds].map((asset, index) => {
              const sound = index >= project.assets.length;
              const kind = sound ? "sound" : "model";
              const uses = assetUses.get(asset.id) ?? [];
              const expanded = usageAsset === asset.id;
              return <article className="asset-row" key={asset.id}>
                <div className="asset-row-main">
                  <div className="asset-title"><Icon name={sound ? "play" : "cube"} size={18}/><strong title={asset.name}>{asset.name}</strong></div>
                  <button type="button" className="asset-uses" aria-label={`Show uses of ${asset.name}`} aria-expanded={expanded}
                    onClick={() => setUsageAsset(expanded ? null : asset.id)}>{uses.length} direct {uses.length === 1 ? "use" : "uses"}</button>
                  <button type="button" disabled={editingDisabled} aria-label={`Place ${kind} ${asset.name}`}
                    onClick={() => sound ? edit("add_tree", { parent: activePrefab?.entities.find(item => item.parent == null)?.id ?? null, nodes: [{
                      name: asset.name, transform: { ...cleanTransform(), position: ahead([0, 1, 0]) }, components: { sound: { ...defaults.sound, file: asset.id } } }] })
                      : edit("add_model", { asset: asset.id })}>Place</button>
                  {!sound && <button type="button" disabled={editingDisabled} aria-label={`Reimport model ${asset.name}`}
                    title="Replace the source for every usage; Undo restores it" onClick={() => {
                      replacement.current = { id:asset.id, revision:revision.current };
                      replacementInput.current.click();
                    }}>Reimport…</button>}
                  <button type="button" aria-label={`Delete ${kind} ${asset.name}`}
                    title={uses.length ? "Detach all direct uses before deleting" : `Delete unused ${kind}`}
                    disabled={editingDisabled || uses.length > 0} onClick={() => sound ? edit("remove_sound", { sound: asset.id }) : edit("remove_model", { asset: asset.id })}>Delete</button>
                </div>
                {expanded && <div className="usage-list">{uses.length ? uses.map((use) =>
                  <button type="button" key={use.object} disabled={editingDisabled}
                    onClick={() => send("reveal",[use.scene,use.object])}>{use.label}</button>)
                  : <span>No references. Safe to delete.</span>}</div>}
              </article>;
            })}
          </div> : shelf === "playtest" ? <Playtest download={download} report={status?.bots} messages={playMessages} send={send} disabled={locked} hasPlayer={hasPlayer}
            reveal={(id) => send("reveal", [scene.id, id])} /> : null}
          <Profiler childWindow={() => frame.current?.contentWindow} active={shelf === "profile" && !wideView}
            status={status} download={download} adaptive={Boolean(project?.adaptive_detail)}
            restoreView={viewBlocked ? null : row=>row.shot_preview != null
              ? send("shot_preview",row.shot_preview) : send("view",row.view)}
            setAdaptive={editingDisabled ? null : enabled=>edit("set_adaptive_detail",{enabled})}/>
        </section>
      </main>

      <Inspector animation={{id:selected?.id, clips:status?.clips, preview:status?.clip_preview, playing:status?.playing}} preview={status?.shot_preview} hasPlayer={hasPlayer} openLayout={() => openPreview("layout")} openMaterial={() => openPreview("material")} entity={viewBlocked ? null : selected} scene={scene} scenes={project?.scenes} edit={edit} editAxis={editAxis} send={send} brush={status?.brush} playing={status?.playing} disabled={locked} sounds={project?.sounds}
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
    {Preview && (status?.revision !== dialog.revision || scene?.id !== dialog.scene
      || selected?.id !== dialog.object || editingDisabled
      ? <Dialog title={previewTitle} close={() => setDialog(null)}>The selection or scene changed. Reopen {previewTitle} to refresh the preview.</Dialog>
      : <Preview project={project} scene={scene} source={selected} close={() => setDialog(null)} apply={applyPreview}/>)}
    {dialog === "find" && project && <FindDialog project={project} current={scene?.id} disabled={editingDisabled}
      close={() => setDialog(null)} reveal={item => {
        setDialog(null);
        setWideView(false);
        send("reveal", [item.scene, item.id]);
        requestAnimationFrame(() => frame.current?.contentDocument?.querySelector("canvas")?.focus());
      }} />}
    {dialog === "tour" && <TourDialog close={() => setDialog(null)} visit={panel => {
      if (panel === "shots") {
        setDialog(null);
        setWideView(false);
        const camera = scene?.entities.find(item => item.components.camera);
        if (camera && !editingDisabled && !activePrefab) send("reveal",[scene.id,camera.id]);
        else setNotice("In a scene, stop Play and use Camera from view in the hierarchy.");
        return;
      }
      if (panel === "materials") {
        if (selected?.components.mesh && !editingDisabled && !viewBlocked) {
          openPreview("material");
          return;
        }
        const mesh = scene?.entities.find(item => item.components.mesh);
        setWideView(false);
        setDialog(null);
        if (editingDisabled || viewBlocked) setNotice("Stop play mode and select a mesh to edit materials.");
        else if (mesh) send("reveal", [scene.id, mesh.id]);
        else setNotice("Add a mesh to use Material Studio.");
        return;
      }
      if (panel === "audit") { setDialog("audit"); return; }
      setDialog(null);
      setWideView(false);
      if (panel === "hierarchy" || panel === "inspector") setCompactPanel(panel);
      else { setCompactPanel("library"); setShelf(panel); }
      const target = panel === "hierarchy" ? ".tree-search input" : panel === "inspector"
        ? ".inspector :is(input,select,button,summary):not(:disabled)" : ".library-tabs [aria-pressed=true]";
      requestAnimationFrame(() => document.querySelector(target)?.focus());
    }} />}
    {dialog === "audit" && project && <AuditDialog project={project} uses={assetUses} disabled={editingDisabled} close={() => setDialog(null)}
      visit={(id, object) => {
        setDialog(null);
        setWideView(false);
        if (object != null) send("reveal", [id, object]);
        else { send("scene", id); setCompactPanel("hierarchy"); }
      }}
      assets={() => { setDialog(null); setWideView(false); setShelf("assets"); setCompactPanel("library"); }} />}
    {dialog === "props" && scene && <PropLibrary style={propStyle} setStyle={setPropStyle} remaining={2048-scene.entities.length} inPrefab={Boolean(activePrefab)} close={()=>setDialog(null)} disabled={editingDisabled || viewBlocked}
      place={(prop,model)=>{
        const parent = activePrefab?.entities.find(item=>item.parent == null)?.id ?? null;
        const position = ahead([0,0,0],prop.members ? 6.5 : 3.2,parent);
        const child = frame.current.contentWindow;
        const live = JSON.parse(child.auroraState());
        if (!live || live.playing || live.scene !== scene.id || live.revision !== status.revision) {
          throw new Error("The scene changed while placing this prop. Check the current scene and try again.");
        }
        // The inspector strips binary payloads. Only read the full document
        // on model placement, and never reuse an asset on its name alone.
        const existing = model && JSON.parse(child.auroraDocument).assets?.find(a=>a.data===model.data);
        setDialog(null);
        setQuery("");
        if (model && !existing) send("import",{...model,position});
        else {
          const node = existing ? {name:prop.name,components:{model:existing.id},
            transform:{position,rotation:[0,0,0],scale:[1,1,1]}} : propTree(prop,position);
          edit("add_tree",{parent,nodes:[node]});
        }
        setCompactPanel("hierarchy");
      }}/>}
    {dialog === "agents" && <AgentsDialog state={agents} close={() => setDialog(null)} />}
    {dialog === "shortcuts" && <ShortcutsDialog close={() => setDialog(null)} />}
  </div>;
}

createRoot(document.getElementById("root")).render(<EditorApp />);
