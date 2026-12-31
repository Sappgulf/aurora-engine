import React, { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import "./style.css";

const storage = "aurora:editor:project:v1";
const maxFileBytes = 2 * 1024 * 1024;
const axisNames = ["X", "Y", "Z"];
const shapeNames = { cube: "Cube", sphere: "Sphere", plane: "Plane", cylinder: "Cylinder", pylon: "Pylon" };
const defaults = {
  mesh: { shape: "cube", color: [.49, .66, .77], roughness: .62, metallic: .1, emission: 0 },
  light: { color: [1, .88, .74], intensity: 3.3 },
  camera: { fov: 50 },
  spin: { degrees_per_second: 32 },
};
const componentNames = { mesh: "Mesh", light: "Directional light", camera: "Camera", spin: "Spin" };
const classNames = (...names) => names.filter(Boolean).join(" ");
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
function PaneTitle({ children, action, title, onAction, disabled }) {
  return <div className="pane-title">
    <h2>{children}</h2>
    {action && <button type="button" className="icon-button" title={title} aria-label={title} onClick={onAction} disabled={disabled}>{action}</button>}
  </div>;
}
function ValueInput({ value, label, change, disabled, type = "text", min, max, step = "any" }) {
  const [draft, setDraft] = useState(String(value));
  const cancelled = useRef(false);
  useEffect(() => setDraft(String(value)), [value]);
  return <input
    aria-label={label} type={type} min={min} max={max} step={step} value={draft} disabled={disabled}
    onChange={(event) => setDraft(event.target.value)}
    onKeyDown={(event) => {
      if (event.key === "Enter") event.currentTarget.blur();
      if (event.key === "Escape") { cancelled.current = true; event.currentTarget.blur(); }
    }}
    onBlur={(event) => {
      const next = type === "number" ? event.currentTarget.valueAsNumber : draft.trim();
      const commit = !cancelled.current && event.currentTarget.validity.valid
        && (type === "number" ? Number.isFinite(next) : Boolean(next));
      cancelled.current = false;
      if (commit && next !== value) change(next);
      else setDraft(String(value));
    }}
  />;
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

function SceneTree({ objects, selected, choose, disabled }) {
  const [expanded, setExpanded] = useState(() => new Set());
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
  function branch(parent, depth) {
    return (children.get(parent) ?? []).map((item) => {
      const hasChildren = children.has(item.id);
      const open = expanded.has(item.id);
      const icon = item.components.light ? "☼" : item.components.camera ? "▣" : item.components.mesh ? "◇" : "▱";
      return <li key={item.id}>
        <div className={classNames("tree-row", selected === item.id && "selected")} style={{ "--depth": depth }}>
          {hasChildren
            ? <button className="disclosure" type="button" aria-expanded={open} aria-label={`${open ? "Collapse" : "Expand"} ${item.name}`} onClick={() => toggle(item.id)}>{open ? "▾" : "▸"}</button>
            : <span className="disclosure-space" />}
          <button type="button" className="tree-label" aria-pressed={selected === item.id} disabled={disabled} onClick={() => choose(item.id)}>
            <span className="tree-icon" aria-hidden="true">{icon}</span><span>{item.name}</span>
          </button>
        </div>
        {open && <ul>{branch(item.id, depth + 1)}</ul>}
      </li>;
    });
  }
  return <ul className="tree">{branch(null, 0)}</ul>;
}

function ComponentFields({ type, value, change, disabled }) {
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
  if (type === "light") return <>{color("Light color")}{number("intensity", "Intensity", 0, 12, 0.1)}</>;
  if (type === "camera") return number("fov", "Field of view", 15, 100, 1);
  return number("degrees_per_second", "Degrees per second", -720, 720, 1);
}

function Inspector({ entity, scene, edit, disabled }) {
  if (!entity) return <aside className="inspector"><PaneTitle>Inspector</PaneTitle><p className="empty">Select an object in the hierarchy or viewport.</p></aside>;
  const set = (op, data) => edit(op, { id: entity.id, ...data });
  const transform = entity.transform;
  const components = entity.components;
  const addable = Object.keys(componentNames).filter((key) => !components[key]);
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
    <PaneTitle>Inspector</PaneTitle>
    <div className="inspector-content" key={entity.id}>
      <div className="fields">
        <Field name="Name" value={entity.name} change={(name) => set("rename", { name })} disabled={disabled} />
        <label className="field"><span>Parent</span><select value={entity.parent ?? ""} disabled={disabled}
          onChange={(event) => set("reparent", { parent: Number(event.target.value) || null })}>
          <option value="">Scene root</option>
          {scene.entities.filter((item) => !excludedParents.has(item.id)).map((item) => <option value={item.id} key={item.id}>{item.name}</option>)}
        </select></label>
      </div>
      <details open className="inspector-section">
        <summary>Transform</summary>
        <div className="fields">
          {["position", "rotation", "scale"].map((property) => {
            const name = property[0].toUpperCase() + property.slice(1);
            return <fieldset className="axes" key={property}>
              <legend>{name}</legend>
              {axisNames.map((axis, index) => <label key={axis}>
                <span className={`axis axis-${axis.toLowerCase()}`}>{axis}</span>
                <ValueInput label={`${name} ${axis}`} type="number" value={Number(transform[property][index].toFixed(3))}
                  min={property === "scale" ? 0.01 : undefined} disabled={disabled}
                  change={(value) => {
                    const vector = [...transform[property]];
                    vector[index] = value;
                    set("set_transform", { transform: { ...transform, [property]: vector } });
                  }} />
              </label>)}
            </fieldset>;
          })}
        </div>
      </details>
      {Object.entries(components).map(([type, value]) => <details open className="inspector-section" key={type}>
        <summary>{componentNames[type]}</summary>
        <div className="fields">
          <ComponentFields type={type} value={value} disabled={disabled} change={(next) => component(type, next)} />
          <button className="text-button" type="button" disabled={disabled} onClick={() => component(type, null)}>Remove {componentNames[type].toLowerCase()}</button>
        </div>
      </details>)}
      <div className="fields last-fields">
        <select aria-label="Add component" value="" disabled={disabled || addable.length === 0}
          onChange={(event) => component(event.target.value, defaults[event.target.value])}>
          <option value="" disabled>Add component…</option>
          {addable.map((key) => <option key={key} value={key}>{componentNames[key]}</option>)}
        </select>
        <button className="text-button danger" type="button" disabled={disabled} onClick={() => set("remove", {})}>Delete object</button>
      </div>
    </div>
  </aside>;
}

function EditorApp() {
  const frame = useRef(null);
  const fileInput = useRef(null);
  const booted = useRef(false);
  const revision = useRef(-1);
  const loadingSaved = useRef(false);
  const [status, setStatus] = useState(null);
  const [project, setProject] = useState(null);
  const [notice, setNotice] = useState("");
  const [exporting, setExporting] = useState(false);
  const [menu, setMenu] = useState(null);
  const scene = project?.scenes.find((item) => item.id === status?.scene) ?? project?.scenes[0];
  const selected = scene?.entities.find((item) => item.id === status?.selection);
  const editingDisabled = !project || status?.playing;
  function send(action, args = null) {
    const child = frame.current?.contentWindow;
    if (typeof child?.auroraGame !== "function") return;
    child.auroraGame(action, JSON.stringify(args));
  }
  function edit(op, data = {}) { send("edit", { op, ...data }); }
  useEffect(() => {
    let ticks = 0;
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
        try {
          const saved = localStorage.getItem(storage);
          if (saved) {
            loadingSaved.current = true;
            send("load", saved);
            return;
          }
        } catch { setNotice("Browser storage is unavailable. Use Save Project to keep your work."); }
      }
      if (loadingSaved.current && next.revision === 0 && !next.error) return;
      loadingSaved.current = false;
      if (revision.current !== next.revision) {
        revision.current = next.revision;
        setProject(JSON.parse(child.auroraDocument));
        if (next.revision !== 0 && !next.error) {
          try { localStorage.setItem(storage, child.auroraDocument); }
          catch { setNotice("Autosave failed. Use Save Project to keep your work."); }
        }
      }
      if (++ticks % 2 === 0) {
        setStatus((previous) => previous && ["revision", "scene", "selection", "playing", "gizmo", "can_undo", "can_redo", "error"].every((key) => previous[key] === next[key]) ? previous : next);
      }
    }, 40);
    return () => clearInterval(interval);
  }, []);

  useEffect(() => {
    const onKey = (event) => {
      if (event.target.closest("input, select, textarea, dialog")) return;
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "z" && !editingDisabled) {
        event.preventDefault();
        send(event.shiftKey ? "redo" : "undo");
      }
      if (event.key === "Escape") setMenu(null);
      if (!editingDisabled && !event.metaKey && !event.ctrlKey) {
        const tool = { w: "move", e: "rotate", r: "scale" }[event.key.toLowerCase()];
        if (tool) send("gizmo", tool);
        if (event.key.toLowerCase() === "f") send("focus");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [editingDisabled]);

  async function openFile(event) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    if (file.size > maxFileBytes) { setNotice("Project exceeds 2 MiB."); return; }
    try { send("load", await file.text()); setNotice(""); }
    catch { setNotice("The project file could not be read."); }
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
  function add(shape) {
    setMenu(null);
    edit("add", { name: shape ? shapeNames[shape] : "Empty", parent: null, shape });
  }

  return <div className="application">
    <header className="toolbar">
      <div className="brand"><span className="brand-mark" aria-hidden="true">◒</span><strong>Aurora Editor</strong></div>
      <div className="toolbar-menu">
        <button type="button" className="project-button" onClick={() => setMenu(menu === "project" ? null : "project")} aria-expanded={menu === "project"}>
          {project?.name ?? "Project"} <span aria-hidden="true">⌄</span>
        </button>
        {menu === "project" && <div className="menu">
          <button type="button" disabled={editingDisabled} onClick={() => ask("Project name", project.name, (name) => edit("name_project", { name }))}>Rename project</button>
          <button type="button" disabled={editingDisabled} onClick={() => { setMenu(null); fileInput.current.click(); }}>Open project…</button>
          <button type="button" disabled={!project} onClick={() => {
            setMenu(null);
            download(new Blob([frame.current.contentWindow.auroraDocument], { type: "application/json" }), `${assetFilename(project.name)}.aurora.json`);
          }}>Save project</button>
          <button type="button" disabled={editingDisabled} onClick={() => { setMenu(null); send("blank"); }}>New project</button>
          <button type="button" disabled={editingDisabled} onClick={() => { setMenu(null); send("sample"); }}>Open Signal Station</button>
        </div>}
        <input ref={fileInput} type="file" accept=".json,application/json" hidden onChange={openFile} aria-label="Open Aurora project file" />
      </div>
      <div className="history" aria-label="History">
        <button type="button" disabled={editingDisabled || !status?.can_undo} onClick={() => send("undo")}><span aria-hidden="true">↶</span> Undo</button>
        <button type="button" disabled={editingDisabled || !status?.can_redo} onClick={() => send("redo")}><span aria-hidden="true">↷</span> Redo</button>
      </div>
      <div className="gizmo-tools" role="group" aria-label="Gizmo">
        {[["move", "✛", "W"], ["rotate", "⟳", "E"], ["scale", "⤢", "R"]].map(([name, icon, key]) => <button type="button"
          key={name} title={key} aria-pressed={status?.gizmo === name} disabled={editingDisabled} onClick={() => send("gizmo", name)}>
          <span aria-hidden="true">{icon}</span> {name[0].toUpperCase() + name.slice(1)}
        </button>)}
      </div>
      <div className="actions">
        <button type="button" disabled={!project} onClick={() => send("play")}><span aria-hidden="true">{status?.playing ? "■" : "▶"}</span> {status?.playing ? "Stop" : "Play"}</button>
        <div className="toolbar-menu">
          <button type="button" className="accent" disabled={!project || exporting} aria-expanded={menu === "export"} onClick={() => setMenu(menu === "export" ? null : "export")}>
            <span aria-hidden="true">⇧</span> Export
          </button>
          {menu === "export" && <div className="menu align-end">
            <button type="button" onClick={() => exportScene("native")}>Native application (.zip)</button>
            <button type="button" onClick={() => exportScene("web")}>Standalone WebGPU (.zip)</button>
          </div>}
        </div>
      </div>
    </header>

    <div className="workspace">
      <aside className="outliner">
        <div className="pane-menu">
          <PaneTitle action="+" title="Add scene" disabled={editingDisabled} onAction={() => ask("Scene name", "New Scene", (name) => edit("add_scene", { name }))}>Scenes</PaneTitle>
          <ul className="scene-list">
            {project?.scenes.map((item) => <li key={item.id}>
              <button type="button" className={classNames("scene-row", scene?.id === item.id && "scene-active")} aria-pressed={scene?.id === item.id}
                disabled={editingDisabled} onClick={() => send("scene", item.id)}>
                <span aria-hidden="true">▱</span><span>{item.name}</span>
                {project.startup === item.id && <small title="Startup scene" aria-label="Startup scene">◆</small>}
              </button>
            </li>)}
          </ul>
          {scene && <div className="scene-options">
            <button type="button" className="text-button" disabled={editingDisabled} onClick={() => ask("Scene name", scene.name, (name) => edit("rename_scene", { name }))}>Rename</button>
            <button type="button" className="text-button" disabled={editingDisabled || project.startup === scene.id} onClick={() => edit("set_startup")}>Set startup</button>
            <button type="button" className="text-button" disabled={editingDisabled || project.scenes.length < 2} onClick={() => edit("remove_scene")}>Delete</button>
          </div>}
        </div>
        <div className="pane-menu hierarchy">
          <PaneTitle action="+" title="Add object" disabled={editingDisabled} onAction={() => setMenu(menu === "object" ? null : "object")}>Hierarchy</PaneTitle>
          {menu === "object" && <div className="menu object-menu">
            {Object.entries(shapeNames).map(([shape, name]) => <button key={shape} type="button" onClick={() => add(shape)}>{name}</button>)}
            <button type="button" onClick={() => add(null)}>Empty object</button>
          </div>}
          {scene?.entities.length ? <SceneTree key={scene.id} objects={scene.entities} selected={status?.selection} disabled={editingDisabled} choose={(id) => send("select", id)} />
            : <p className="empty">{scene ? "Add an object to begin." : "Loading scene…"}</p>}
        </div>
      </aside>

      <main className="stage" aria-label="Scene workspace">
        <div className="viewport">
          <iframe ref={frame} src="/player/?editor=1" title="Aurora 3D viewport" />
          <div className="viewport-tools">
            <span>{status?.playing ? "Scene camera" : "Perspective"}</span>
            <button type="button" className="viewport-button" disabled={!selected || editingDisabled} onClick={() => send("focus")} title="Frame selection (F)">Frame</button>
          </div>
          <p className="viewport-hint">Right-drag to orbit · Scroll to zoom</p>
        </div>
        <section className="prefabs" aria-label="Prefabs">
          <div className="pane-title"><h2><span aria-hidden="true">▱</span> Prefabs</h2>
            <button type="button" className="outline-accent" disabled={!selected || editingDisabled}
              onClick={() => ask("Prefab name", selected.name, (name) => edit("save_prefab", { id: selected.id, name }))}>Save selection</button>
          </div>
          <div className="prefab-shelf">
            {project?.prefabs.length
              ? project.prefabs.map((prefab) => <div className="prefab-tile" key={prefab.id}>
                <button type="button" disabled={editingDisabled} aria-label={`Instantiate ${prefab.name}`}
                  onClick={() => {
                    const root = prefab.entities.find((item) => item.parent === null);
                    const matches = scene.entities.filter((item) => item.name === root.name).length;
                    edit("spawn_prefab", { prefab: prefab.id, parent: null, offset: [Math.min(matches, 7) * 2.6, 0, 0] });
                  }}><span aria-hidden="true">◇</span>{prefab.name}</button>
                <button type="button" className="prefab-remove" aria-label={`Delete prefab ${prefab.name}`} disabled={editingDisabled}
                  onClick={() => edit("remove_prefab", { prefab: prefab.id })}>×</button>
              </div>)
              : <p className="empty">Save a selection to reuse it in any scene.</p>}
          </div>
        </section>
      </main>

      <Inspector entity={selected} scene={scene} edit={edit} disabled={editingDisabled} />
    </div>
    <footer className="statusbar">
      <span>{scene ? `${scene.entities.length} objects` : "Starting Aurora…"}</span>
      <span role="status" className={classNames(status?.error && "error")}>{status?.error || notice || (status?.playing ? "Playing" : "")}</span>
    </footer>
  </div>;
}

createRoot(document.getElementById("root")).render(<EditorApp />);
