import { inspectScene } from "./audit.mjs";
import React, { useEffect, useRef, useState } from "react";
import { Icon } from "./icons.jsx";

function Dialog({ title, close, children }) {
  const element = useRef(null);
  useEffect(() => { element.current.showModal(); }, []);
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
      return <section key={scene.id} className="audit-scene">
        <h3>{scene.name}{scene.id === project.startup && <small>Startup</small>}</h3>
        <p>{objects} {objects === 1 ? "object" : "objects"} · {players.length} {players.length === 1 ? "player" : "players"} · {goals.length} {goals.length === 1 ? "object" : "objects"} with a win condition</p>
        {!objects ? <p>This scene is empty.</p> : !players.length ? <p>Bot testing needs a player.</p>
          : players.length > 1 && <p>Only the first player receives input. Check the next player.</p>}
        {players.length > 0 && !goals.length && <p>For a finishable level, add a Goal or a Win rule.</p>}
        <div>
          <button type="button" disabled={disabled} onClick={() => visit(scene.id)}>Open scene</button>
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
  ["hierarchy", "Find an object", "Filter the hierarchy by name. Select an object and press F in the viewport to frame it."],
  ["inspector", "Adjust the transform", "Link axes to keep proportions. Copy a transform, select another object, then choose which values to paste."],
  ["assets", "Check dependencies", "Open the direct use count for a model or sound to find the scene or prefab that uses it."],
  ["playtest", "Test the level", "In a scene with a player, run bots. Check the heatmap and replay the best run before changing the level."],
  ["profile", "Measure performance", "Capture 120 frames. Compare the median with the 95th percentile to spot slow frames."],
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
