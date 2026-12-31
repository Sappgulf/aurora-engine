import {cameraTrack} from "./shots.mjs";
import { inspectScene } from "./audit.mjs";
import { findObjects, indexObjects } from "./search.mjs";
import React, { useEffect, useMemo, useRef, useState } from "react";
import { Icon } from "./icons.jsx";

export function Dialog({ title, close, children }) {
  const element = useRef(null);
  useEffect(() => {
    element.current.showModal();
    element.current.querySelector("[data-initial-focus]")?.focus();
  }, []);
  return <dialog ref={element} className="dialog" aria-label={title} onClose={close}
    onClick={(event) => { if (event.target === element.current) element.current.close(); }}>
    <header><h2>{title}</h2><button type="button" className="icon-button" aria-label="Close" onClick={() => element.current.close()}><Icon name="close"/></button></header>
    <div className="dialog-body">{children}</div>
  </dialog>;
}

function Copyable({ title, text }) {
  const [copied, setCopied] = useState(false);
  return <>
    <div className="copy-row"><h3>{title}</h3><button type="button" onClick={() => {
      navigator.clipboard.writeText(text).then(() => setCopied(true), () => {});
    }}>{copied ? "Copied" : "Copy"}</button></div>
    <pre>{text}</pre>
  </>;
}

const quote = (value) => /^[\w@%+=:,./-]+$/.test(value) ? value : `'${value.replaceAll("'", "'\\''")}'`;
const states = {
  offline: "Agent access is unavailable. Restart the editor.",
  replaced: "Another editor window is receiving agent requests. Reload this one to use it instead.",
  connected: "Ready. No agent has made a request yet.",
  working: "An agent is working.",
  active: "An agent has worked in this project.",
};

export function AgentsDialog({ state, close }) {
  const [setup, setSetup] = useState(null);
  const [error, setError] = useState("");
  useEffect(() => {
    fetch("/api/agent/setup").then((response) => response.ok ? response.json() : Promise.reject())
      .then(setSetup, () => setError("Setup details could not be loaded."));
  }, []);
  return <Dialog title="Connect agents" close={close}>
    <p role="status">{error || states[state]}</p>
    <p>Agents that support MCP can build scenes, import models, play-test levels, take screenshots, and export here. They edit the project you have open, and you can undo anything they do.</p>
    {setup && <>
      <Copyable title="Claude Code" text={`claude mcp add --scope user aurora-editor -- ${[setup.command, ...setup.args].map(quote).join(" ")}`} />
      <Copyable title="Other MCP clients" text={JSON.stringify({ mcpServers: { "aurora-editor": { command: setup.command, args: setup.args } } }, null, 2)} />
    </>}
  </Dialog>;
}

const modifier = /Mac|iPhone|iPad/.test(navigator.platform) ? "⌘" : "Ctrl+";
const shortcuts = [
  [`${modifier}K`, "Find an object across scenes and prefabs"],
  ["W / E / R", "Move, rotate, or scale"], ["F", "Frame the selection"], ["Delete", "Delete the selection"],
  [`${modifier}D`, "Duplicate with children"], [`${modifier}Z / ⇧${modifier}Z`, "Undo or redo"], [`${modifier}S`, "Save the project"],
  ["Right-drag", "Orbit"], ["Middle-drag or ⇧ right-drag", "Pan"], ["Scroll", "Zoom"], ["Esc", "Cancel a drag, stop Play, or restore panels"], ["In Play: WASD, Space", "Move and jump"], ["In Play: F", "Use a switch or door"], ["In Play: P / M", "Pause, or mute"], ["In Play: drag or Q / E", "Look around"], ["In Play: R", "Restart"], ["?", "Show this list"],
];
export function ShortcutsDialog({ close }) {
  return <Dialog title="Keyboard shortcuts" close={close}>
    <dl className="shortcuts">{shortcuts.map(([keys, action]) => <React.Fragment key={keys}><dt>{keys}</dt><dd>{action}</dd></React.Fragment>)}</dl>
  </Dialog>;
}

export function AuditDialog({ project, uses, close, visit, assets, disabled }) {
  const files = [...project.assets, ...project.sounds];
  const unused = files.filter(asset => !uses.has(asset.id));
  return <Dialog title="Project audit" close={close}>
    <p>Review each scene before export. Counts include linked prefabs. A goal or winning rule can exist without being reachable.</p>
    {project.scenes.map(scene => {
      const { objects, players, goals } = inspectScene(scene, project.prefabs);
      const {cues,warnings} = cameraTrack(scene);
      return <section key={scene.id} className="audit-scene">
        <h3>{scene.name}{scene.id === project.startup && <small>Startup</small>}</h3>
        <p>{objects} {objects === 1 ? "object" : "objects"} · {players.length} {players.length === 1 ? "player" : "players"} · {goals.length} {goals.length === 1 ? "object" : "objects"} with a win condition</p>
        {cues.length>0 && <p>{cues.length} camera {cues.length===1 ? "cue" : "cues"} · {players.length ? "Player camera takes priority in Play." : "Scene camera track"}</p>}
        {warnings.map(message=><p key={message} className="shot-warning">{message}</p>)}
        {!objects ? <p>This scene is empty.</p> : !players.length ? <p>Bot testing needs a player.</p>
          : players.length > 1 && <p>Only the first player receives input. Check the next player.</p>}
        {players.length > 0 && !goals.length && <p>For a finishable level, add a Goal or a Win rule.</p>}
        <div>
          <button type="button" disabled={disabled} onClick={() => visit(scene.id)}>Open scene</button>
          {cues.length>0 && <button type="button" disabled={disabled} onClick={()=>visit(scene.id,cues[0].id)}>Inspect camera track</button>}
          {players.length > 0 && <button type="button" disabled={disabled} onClick={() => visit(scene.id, players[1] ?? players[0])}>
            {players.length > 1 ? "Inspect second player" : "Inspect player"}</button>}
          {goals.length > 0 && <button type="button" disabled={disabled} onClick={() => visit(scene.id, goals[0])}>Inspect win condition</button>}
        </div>
      </section>;
    })}
    <section className="audit-scene">
      <h3>Unused files</h3>
      <p>{unused.length ? unused.map(asset => asset.name).join(", ") : files.length ? "Every imported file has a reference." : "No files imported."}</p>
      {unused.length > 0 && <button type="button" disabled={disabled} onClick={assets}>Review in Assets</button>}
    </section>
    {disabled && <p>Stop Play to inspect objects and files.</p>}
  </Dialog>;
}

const tour = [
  ["hierarchy", "Find an object", "Use Find object in the project menu to search every scene and prefab. Press Enter to frame a match."],
  ["inspector", "Adjust the transform", "Link axes to keep proportions. Copy a transform, select another object, then choose which values to paste. Use Arrange objects to preview copies or space existing objects evenly."],
  ["materials", "Match a finish", "Select a mesh and open Material Studio in the Inspector. Compare a finish, then choose which matching meshes to update."],
  ["shots", "Compose camera shots", "Use Camera from view to capture angles. Select a scene camera and set arrival times and blends in the Inspector."],
  ["assets", "Check dependencies", "Open the direct use count for a model or sound to find the scene or prefab that uses it."],
  ["playtest", "Test the level", "Run bots and inspect the heatmap. Change the seed for another route or keep it to compare edits."],
  ["profile", "Measure performance", "Capture 120 frames, set a baseline and measure again after one change. Compare the median and 95th percentile."],
  ["audit", "Review before export", "Confirm the startup scene and inspect win conditions. Save the project before exporting a playable build."],
];

export function TourDialog({ close, visit }) {
  return <Dialog title="Editor tour" close={close}>
    <p>Choose a step to open its panel. Return here from the project menu.</p>
    <ol className="tour-steps">{tour.map(([id, title, description]) =>
      <li key={id}><button type="button" onClick={() => visit(id)}>
        <strong>{title}</strong><span>{description}</span>
      </button></li>)}</ol>
  </Dialog>;
}

export function FindDialog({ project, current, close, reveal, disabled }) {
  const [query, setQuery] = useState("");
  const [cursor, setCursor] = useState(0);
  const [limit, setLimit] = useState(40);
  const entries = useMemo(() => indexObjects(project), [project]);
  const matches = useMemo(() => findObjects(entries, query, current), [entries, query, current]);
  const visible = matches.slice(0, limit);
  const active = Math.min(cursor, visible.length - 1);
  const selected = useRef(null);
  useEffect(() => { selected.current?.scrollIntoView({ block: "nearest" }); }, [active, query]);
  function navigate(event) {
    if (event.nativeEvent.isComposing || disabled || !visible.length) return;
    if (event.key === "Enter") {
      event.preventDefault();
      reveal(visible[active]);
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next = Math.max(0, Math.min(matches.length - 1, active + (event.key === "ArrowDown" ? 1 : -1)));
      if (next >= limit) setLimit(limit + 40);
      setCursor(next);
    }
  }
  return <Dialog title="Find object" close={close}>
    <input role="combobox" data-initial-focus aria-label="Find object" aria-expanded="true"
      aria-controls="object-matches" aria-autocomplete="list" aria-activedescendant={active >= 0 ? "match-" + visible[active].id : undefined}
      placeholder="Name, scene, component or #ID" value={query} onKeyDown={navigate}
      onChange={event => { setQuery(event.target.value); setCursor(0); setLimit(40); }}/>
    <small aria-live="polite">{disabled ? "Stop Play to jump to an object." : matches.length
      ? `${matches.length} ${matches.length === 1 ? "match" : "matches"} · ↑ ↓ to navigate · Enter to frame`
      : "No matches. Try a component such as camera or light."}</small>
    <ul id="object-matches" role="listbox" aria-label="Matching objects" className="find-list">
      {visible.map((item, index) => <li key={item.id} id={"match-" + item.id} role="option"
        ref={index === active ? selected : null} aria-selected={index === active} aria-disabled={disabled}
        onClick={() => { if (!disabled) reveal(item); }}>
        <strong>{item.name}</strong><small>#{item.id}</small>
        <span>{item.kind} · {item.path}{item.tags && " · " + item.tags}</span>
      </li>)}
    </ul>
    {matches.length > limit && <button type="button" className="find-more" onClick={() => setLimit(limit + 40)}>Show more matches</button>}
  </Dialog>;
}
