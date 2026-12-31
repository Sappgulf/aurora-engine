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
