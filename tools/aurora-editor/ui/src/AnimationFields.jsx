import React, { useEffect, useState } from "react";
import { Field } from "./fields.jsx";

function ClipPreview({ id, clips, preview, send }) {
  const [running, setRunning] = useState(false);
  const active = preview?.[0] === id && Boolean(clips[preview[1]]);
  const index = active ? preview[1] : 0;
  // Viewport polling can lag multiple inputs. Seed each new clip from the
  // viewport, then step and resume from the latest local seek.
  const [seconds, setSeconds] = useState(active ? preview[2] : 0);
  useEffect(() => {
    setSeconds(active ? preview[2] : 0);
  }, [active, index, id]);
  const duration = clips[index][1];
  function seek(time) {
    const next = Math.min(duration, Math.max(0, time));
    setSeconds(next);
    send("clip_preview", [id, index, next]);
  }

  // Capture the offset once per playback, without restarting on each seek.
  useEffect(() => {
    if (!running || !active) {
      setRunning(false);
      return;
    }
    const start = performance.now();
    const offset = seconds >= duration ? 0 : seconds;
    let frame;
    function tick(now) {
      const time = offset + (now - start) / 1000;
      seek(time);
      if (time < duration) frame = requestAnimationFrame(tick);
      else setRunning(false);
    }
    frame = requestAnimationFrame(tick);
    // Stop queuing poses before another inspector edit or viewport drag.
    function interrupt(event) {
      if (event.target?.closest?.(".clip-preview")) return;
      cancelAnimationFrame(frame);
      setRunning(false);
    }
    document.addEventListener("pointerdown", interrupt, true);
    document.addEventListener("focusin", interrupt);
    window.addEventListener("blur", interrupt);
    return () => {
      cancelAnimationFrame(frame);
      document.removeEventListener("pointerdown", interrupt, true);
      document.removeEventListener("focusin", interrupt);
      window.removeEventListener("blur", interrupt);
    };
  }, [running, active, id, index, duration]);

  return <fieldset className="shot-track clip-preview">
    <legend>Clip preview</legend>
    <select aria-label="Preview clip" value={active ? index : ""} onChange={event => {
      setRunning(false);
      send("clip_preview", [id, Number(event.target.value), 0]);
    }}>
      <option value="" disabled>Choose a clip ({clips.length})</option>
      {clips.map(([name, length], i) => <option key={i} value={i}>{name} · {length.toFixed(2)} s</option>)}
    </select>
    {active && <>
      <div className="clip-time"><span>Source time</span><output>{seconds.toFixed(3)} / {duration.toFixed(3)} s</output></div>
      <input aria-label="Clip time" type="range" min="0" max={duration} step="any" value={seconds}
        onChange={event => { setRunning(false); seek(event.target.valueAsNumber); }} />
      <div className="clip-controls">
        <button type="button" aria-label="Back 1/30 second" disabled={running || seconds <= 0} onClick={() => seek(seconds - 1/30)}>−</button>
        <button type="button" disabled={!duration} onClick={() => setRunning(!running)}>{running ? "Pause clip" : "Play clip"}</button>
        <button type="button" aria-label="Advance 1/30 second" disabled={running || seconds >= duration} onClick={() => seek(seconds + 1/30)}>+</button>
      </div>
      <button type="button" onClick={() => { setRunning(false); send("clip_preview", null); }}>Exit clip preview</button>
    </>}
  </fieldset>;
}

export function AnimationFields({ id, clips, preview, playing, value, change, disabled, send }) {
  const names = [...new Set(clips?.map(([name]) => name))].filter(name => name && [...name].length <= 80 && !/[\x00-\x1f\x7f-\x9f]/.test(name));
  function number(key, name, fallback, max, step) {
    return <Field type="number" name={name} min={0} max={max} step={step} value={value[key] ?? fallback}
      disabled={disabled} change={next => change({ ...value, [key]: next })}/>;
  }
  return <div className="animation-fields">
    {!!clips?.length && !playing && !disabled && <ClipPreview key={id} {...{id, clips, preview, send}}/>}
    {number("speed", "Speed", 1, 10, .1)}
    {number("run_threshold", "Run above (m/s)", 3.2, 100, .1)}
    {number("fade", "Fade (s)", .18, 2, .01)}
    {["idle", "walk", "run", "jump"].map(key => {
      const label = key[0].toUpperCase() + key.slice(1) + " clip";
      const current = value[key] ?? "";
      function assign(name) {
        const next = { ...value };
        if (name) next[key] = name;
        else delete next[key];
        change(next);
      }
      if (!names.length) return <Field key={key} name={label} value={current} optional maxLength={80} disabled={disabled} change={assign}/>;
      const missing = current && !names.includes(current);
      return <label key={key} className="field"><span>{label}</span>
        <select aria-label={label} value={current} disabled={disabled} onChange={event => assign(event.target.value)}>
          <option value="">{key === "run" && names.includes(value.walk) ? "Use walk" : "Automatic"}</option>
          {missing && <option value={current}>Missing · {current}</option>}
          {names.map(name => <option key={name} value={name}>{name}</option>)}
        </select>
      </label>;
    })}
    <p className="hint">A custom walk continues at high speed until you assign a run. Set fade to zero for an instant switch.</p>
  </div>;
}
