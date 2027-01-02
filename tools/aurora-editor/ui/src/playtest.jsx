import React, { useState } from "react";
import { Icon } from "./icons.jsx";

const seconds = value => {
  const whole = Math.round(value);
  return value < 60 ? `${value.toFixed(1)} s` : `${Math.floor(whole / 60)} min ${whole % 60} s`;
};

function MessageHistory({messages, download}) {
  return <section className="playtest-messages" aria-label="On-screen messages">
    <div className="playtest-message-head">
      <strong>On-screen messages</strong>
      {messages.length>0 && <button type="button" className="outline-accent" onClick={() => download(
        new Blob([JSON.stringify(messages,null,2)],{type:"application/json"}),
        "aurora-play-messages.json")}>Save messages</button>}
    </div>
    {messages.length>0 ? <ol>{messages.slice().reverse().map(({sceneName,seconds:at,kind,text},index)=>
      <li key={messages.length-index}><small>{sceneName} · {seconds(at)} · {kind}</small><p>{text}</p></li>
    )}</ol> : <p>Start Play to review messages here. The latest run stays visible after you stop.</p>}
  </section>;
}

/** Bots explore the scene and report what players would run into. */
export function Playtest({ report, messages, send, disabled, hasPlayer, reveal, download }) {
  const [minutes, setMinutes] = useState(10);
  const [seed, setSeed] = useState(String(report?.seed ?? 1));
  const validSeed = Number.isInteger(Number(seed)) && Number(seed) > 0 && Number(seed) <= 65535;
  const tell = report && !report.running;
  return <div className="playtest">
    <div className="playtest-run">
      {!hasPlayer ? <p>Add a Player to the scene to start a playtest.</p> : <>
      <div className="playtest-buttons">
        <label>Seed <input type="number" min="1" max="65535" step="1" value={seed} disabled={disabled || report?.running}
          aria-invalid={!validSeed} onChange={event => setSeed(event.target.value)} /></label>
        <button type="button" disabled={disabled || report?.running} onClick={() => setSeed(String(validSeed ? Number(seed) % 65535 + 1 : 1))}>Next seed</button>
      </div>
      {validSeed ? <p>Change the seed to try another route. Results can vary even with the same seed.</p> : <p role="alert">Use a whole number from 1 to 65535.</p>}
      <div className="playtest-buttons">
        <select aria-label="How long bots play" value={minutes} disabled={disabled || report?.running} onChange={(event) => setMinutes(Number(event.target.value))}>
          <option value={3}>Quick: 3 minutes of play</option><option value={10}>Normal: 10 minutes of play</option><option value={40}>Thorough: 40 minutes of play</option></select>
        {report?.running
          ? <button type="button" onClick={() => send("bots", { clear: true })}><Icon name="stop" size={13}/> Stop</button>
          : <button type="button" className="outline-accent" disabled={disabled || !validSeed} onClick={() => send("bots", { minutes, seed: Number(seed) })}><Icon name="play" size={13}/> Run bots</button>}
      </div>
      {report?.running && <progress aria-label="Playtest progress" value={report.progress} max={1} />}
      </>}
    </div>
    <MessageHistory messages={messages} download={download} />
    {hasPlayer && report && <div className="playtest-report" aria-live="polite">
      <p>Seed {report.seed} · {report.minutes} simulated min · {report.runs} attempts</p>
      <dl>
        <div><dt>Can it be finished?</dt><dd className={report.finished ? "good" : tell && report.has_goal ? "bad" : ""}>{
          report.finished ? `Yes, in ${seconds(report.fastest_seconds)}` : !report.has_goal ? "No goal in this scene" : tell ? "Not found" : "Trying…"}</dd></div>
        <div><dt>Collected in one run</dt><dd>{report.most_collected} of {report.collectibles}</dd></div>
        <div><dt>Deaths</dt><dd>{report.deaths}</dd></div>
        <div><dt>Places explored</dt><dd>{report.places_explored}</dd></div>
      </dl>
      {tell && report.never_collected.length > 0 && <p>Never reached: {report.never_collected.slice(0, 6).map((item) =>
        <button key={item.id} type="button" className="text-button" onClick={() => reveal(item.id)}>{item.name}</button>)}</p>}
      {tell && report.has_goal && !report.finished && <p>No bot reached the goal. Try another seed or a longer run.</p>}
      {report.danger.length > 0 && <p>Most dangerous: {report.danger.slice(0, 3).map(({ position, deaths }) => <button key={position.join()} type="button" className="text-button"
        onClick={() => send("view", { target: position, distance: 14 })}>{deaths} {deaths === 1 ? "death" : "deaths"} near {position.map(Math.round).join(", ")}</button>)}</p>}
      <div className="playtest-buttons">
        {tell && <button type="button" className="outline-accent" onClick={() => download(
          new Blob([JSON.stringify(report, null, 2)], {type:"application/json"}), `aurora-playtest-${report.seed}.json`)}>Save report</button>}
        <button type="button" className="outline-accent" disabled={disabled || !tell || !report.can_watch} onClick={() => send("bots", { watch: true })}>Watch best run</button>
        <button type="button" className="outline-accent" aria-pressed={report.visible} onClick={() => send("bots", { visible: !report.visible })}>Heatmap: {report.visible ? "On" : "Off"}</button>
      </div>
    </div>}
  </div>;
}
