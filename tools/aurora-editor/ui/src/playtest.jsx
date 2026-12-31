import React, { useState } from "react";
import { Icon } from "./icons.jsx";

const seconds = (value) => value >= 60 ? `${Math.floor(value / 60)} min ${Math.round(value % 60)} s` : `${value.toFixed(1)} s`;

/** Bots explore the scene and report what players would run into. */
export function Playtest({ report, send, disabled, hasPlayer, reveal }) {
  const [minutes, setMinutes] = useState(10);
  if (!hasPlayer) return <p className="empty">Add a Player to the scene. Bots can then try to finish it and show you where players get lost, stuck, or hurt.</p>;
  const tell = report && !report.running;
  return <div className="playtest">
    <div className="playtest-run">
      <p>Bots explore the scene, try to finish it, and draw where they went.</p>
      <div className="playtest-buttons">
        <select aria-label="How long bots play" value={minutes} disabled={disabled || report?.running} onChange={(event) => setMinutes(Number(event.target.value))}>
          <option value={3}>Quick: 3 minutes of play</option><option value={10}>Normal: 10 minutes of play</option><option value={40}>Thorough: 40 minutes of play</option></select>
        {report?.running
          ? <button type="button" onClick={() => send("bots", { clear: true })}><Icon name="stop" size={13}/> Stop</button>
          : <button type="button" className="outline-accent" disabled={disabled} onClick={() => send("bots", { minutes })}><Icon name="play" size={13}/> Run bots</button>}
      </div>
      {report?.running && <progress aria-label="Playtest progress" value={report.progress} max={1} />}
    </div>
    {report && <div className="playtest-report" aria-live="polite">
      <dl>
        <div><dt>Can it be finished?</dt><dd className={report.finished ? "good" : tell && report.has_goal ? "bad" : ""}>{
          report.finished ? `Yes, in ${seconds(report.fastest_seconds)}` : !report.has_goal ? "No goal in this scene" : tell ? "Not found" : "Trying…"}</dd></div>
        <div><dt>Collected in one run</dt><dd>{report.most_collected} of {report.collectibles}</dd></div>
        <div><dt>Deaths</dt><dd>{report.deaths}</dd></div>
        <div><dt>Places explored</dt><dd>{report.places_explored}</dd></div>
      </dl>
      {tell && report.never_collected.length > 0 && <p>Never reached: {report.never_collected.slice(0, 6).map((item) =>
        <button key={item.id} type="button" className="text-button" onClick={() => reveal(item.id)}>{item.name}</button>)}</p>}
      {tell && report.has_goal && !report.finished && <p>No bot reached the goal. It may be impossible, or need more time.</p>}
      {report.danger.length > 0 && <p>Most dangerous: {report.danger.slice(0, 3).map(({ position, deaths }) => <button key={position.join()} type="button" className="text-button"
        onClick={() => send("view", { target: position, distance: 14 })}>{deaths} {deaths === 1 ? "death" : "deaths"} near {position.map(Math.round).join(", ")}</button>)}</p>}
      <div className="playtest-buttons">
        <button type="button" className="outline-accent" disabled={disabled || !tell || !report.can_watch} onClick={() => send("bots", { watch: true })}>Watch best run</button>
        <button type="button" className="outline-accent" aria-pressed={report.visible} onClick={() => send("bots", { visible: !report.visible })}>Heatmap: {report.visible ? "On" : "Off"}</button>
      </div>
    </div>}
  </div>;
}
