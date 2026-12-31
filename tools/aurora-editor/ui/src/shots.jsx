import React, {useEffect, useRef, useState} from "react";
import {Field} from "./fields.jsx";
import {cameraTrack,initialSequence,setShot} from "./shots.mjs";

export function ShotTrack({scene,entity,send,disabled,hasPlayer,preview}) {
  const {cameras,cues,warnings} = cameraTrack(scene);
  const shot = entity.components.camera.shot;
  const end = cues.at(-1)?.at ?? 0;
  // Key repeats can arrive faster than the viewport reports its position.
  const cursor = useRef(preview);
  const [time, setTime] = useState(preview);
  useEffect(() => {
    cursor.current = preview;
    setTime(preview);
  }, [preview, scene.id, entity.id]);
  function seek(next) {
    cursor.current = next;
    setTime(next);
    send("shot_preview",next);
  }
  function scrub(event) {
    const step = event.shiftKey ? 1 : .1;
    const advance = delta => {
      const next = Number(((cursor.current ?? 0) + delta).toFixed(6));
      seek(Math.min(end,Math.max(0,next)));
    };
    switch (event.key) {
      case "Escape": seek(null); break;
      case "Home": seek(0); break;
      case "End": seek(end); break;
      case "ArrowLeft": case "ArrowDown": advance(-step); break;
      case "ArrowRight": case "ArrowUp": advance(step); break;
      default: return;
    }
    event.preventDefault();
    event.stopPropagation();
  }
  const update = value => send("edit",setShot(entity,value));
  return <fieldset className="shot-track" disabled={disabled}>
    <legend>Camera track</legend>
    {hasPlayer && <p>The player controls the view during gameplay. You can still preview this track.</p>}
    {!cues.length && <p>Without cues the track uses the first camera. Add another with Camera from view in the hierarchy.</p>}
    {!cues.length && cameras.length > 1 && cameras.length <= 512 &&
      <button className="object-action" type="button" onClick={()=>send("batch",initialSequence(cameras))}>
        Sequence all {cameras.length} cameras
      </button>}
    {shot ? <>
      <Field type="number" name="Arrival (s)" min={0} max={3600} step={.1} value={shot.at}
        change={at=>update({at,blend:Math.min(at,shot.blend)})}/>
      <Field type="number" name="Blend (s)" min={0} max={shot.at} step={.1} value={shot.blend}
        change={blend=>update({...shot,blend})}/>
      <button type="button" className="text-button" onClick={()=>update(null)}>Remove cue</button>
    </> : <button type="button" className="object-action" disabled={end>=3600}
      onClick={()=>update({at:cues.length ? Math.min(3600,end+4) : 0,blend:0})}>Add camera cue</button>}
    {warnings.map(message=><p key={message} className="shot-warning">{message}</p>)}
    {!!cues.length && <>
      <p>First camera holds from zero. Blend ends at arrival. Zero makes a cut.</p>
      <div className="shot-cues">{cues.map(cue=>
        <div key={cue.id}>
          <button type="button" title="Select camera" aria-pressed={entity.id===cue.id}
            onClick={()=>send("select",cue.id)}>{cue.name} · #{cue.id}</button>
          <button type="button" aria-label={`Preview camera ${cue.id} at ${cue.at} seconds`}
            onClick={()=>seek(cue.at)}>{cue.at}s</button>
        </div>)}</div>
      {end>0 && <label>Preview time · {(time??0).toFixed(2)}s / {end}s
        <input aria-label="Preview time" type="range" min={0} max={end} step="any" value={time??0}
          aria-valuetext={`${(time??0).toFixed(2)} seconds`} onKeyDown={scrub}
          onChange={event=>seek(Number(event.target.value))}/>
      </label>}
      {end>0 && <p>Arrows step 0.1 s. Hold Shift for 1 s. Home and End jump to the limits.</p>}
    </>}
    <button type="button" className="object-action" onClick={()=>seek(time==null ? 0 : null)}>
      {time==null ? "Preview track" : "Exit preview"}
    </button>
  </fieldset>;
}
