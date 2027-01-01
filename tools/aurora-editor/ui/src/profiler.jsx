import React, { useEffect, useRef, useState } from "react";

import { Toggle } from "./fields.jsx";
import { LIMIT, cameraView, captureKey, comparisonWarning, gpuPassDelta, playPhase, summarize, timingReport } from "./timing.mjs";
export { summarize };
const TIMEOUT = 15000;
const finite = value => Number.isFinite(value) && value >= 0;
function ms(value) { return finite(value) ? `${value.toFixed(2)} ms` : "—"; }

function Graph({ rows, baseline }) {
  const height = 48;
  const max = Math.max(1000 / 30, ...[...rows, ...baseline].map(row => row.frame_ms));
  const y = value => height - 2 - (Math.min(max, value) / max) * (height - 4);
  const points = samples => samples.map((row, i) => `${i / (LIMIT - 1) * 180},${y(row.frame_ms)}`).join(" ");
  return <svg className="frame-chart" viewBox="0 0 180 48" role="img" aria-label="Frame time chart, dashed line is 16.7 milliseconds">
    <line x1="0" x2="180" y1={y(1000 / 60)} y2={y(1000 / 60)} stroke="#baaa7d" strokeDasharray="3 3"/>
    {baseline.length > 0 && <polyline fill="none" stroke="#a7a7ae" strokeDasharray="2 2" points={points(baseline)}/>}
    {rows.length > 0 && <polyline fill="none" stroke="#a5c2e5" strokeWidth="1.6" points={points(rows)}/>}
  </svg>;
}

export function Profiler({ childWindow, active, status, download, adaptive, setAdaptive, restoreView }) {
  const [recording, setRecording] = useState(false);
  const [baseline, setBaseline] = useState([]);
  const [rows, setRows] = useState([]);
  const [message, setMessage] = useState("Capture when ready. Idle editing does not render continuously.");
  const current = useRef([]);
  useEffect(() => {
    if (!recording) return;
    const child = childWindow();
    if (typeof child?.auroraGame !== "function" || !active) { setRecording(false); return; }
    let animation = 0, lastFrame = null, warm = 0, finished = false;
    let key = null;
    function finish(reason) {
      if (finished) return;
      finished = true;
      setRows([...current.current]);
      setMessage(reason);
      setRecording(false);
    }
    // Undo or a pending project edit may change detail while the toggle is locked.
    if (current.current.length && current.current[0].adaptive_detail !== adaptive) {
      finish("Adaptive detail changed. Capture stopped.");
      return;
    }
    function tick() {
      if (finished) return;
      try {
        const state = JSON.parse(child.auroraState() || "null");
        if (key !== null && (!state || key !== captureKey(state))) {
          finish("Camera, pose, scene or render settings changed. Capture stopped.");
          return;
        }
        const row = JSON.parse(child.auroraDiagnostics?.() || "null");
        if (state?.profiling && Number.isSafeInteger(row?.frame) && row.frame !== lastFrame && finite(row.frame_ms) && row.frame_ms > 0) {
          lastFrame = row.frame;
          // Drop old idle gaps and the first few fresh frames.
          if (warm++ >= 6) {
            key ??= captureKey(state);
            current.current.push({ ...row, scene: state.play?.scene ?? state.scene, revision: state.revision,
              lights:state.lights, poses:state.poses,
              detail:state.detail, adaptive_detail:adaptive, view:cameraView(state),
              clip_preview: state.clip_preview ?? null, overlays: state.overlays,
              playing: state.playing, play_phase: playPhase(state), shot_preview: state.shot_preview ?? null, surface: state.surface, rendered: state.rendered });
            if (current.current.length % 8 === 0) setRows([...current.current]);
            if (current.current.length >= LIMIT) { finish("Capture complete."); return; }
          }
        }
      } catch {
        finish("Viewport stopped reporting diagnostics."); return;
      }
      animation = requestAnimationFrame(tick);
    }
    const hidden = () => { if (document.hidden) finish("Capture stopped when tab was hidden."); };
    const timeout = setTimeout(() => finish("Time limit reached. Partial capture."), TIMEOUT);
    document.addEventListener("visibilitychange", hidden);
    child.auroraGame("profile", "true");
    animation = requestAnimationFrame(tick);
    return () => {
      finished = true;
      clearTimeout(timeout);
      cancelAnimationFrame(animation);
      document.removeEventListener("visibilitychange", hidden);
      child.auroraGame?.("profile", "false");
    };
  }, [recording, active, adaptive]);
  useEffect(() => {
    if (!active && recording) {
      setRows([...current.current]);
      setMessage("Capture stopped while the profiler was hidden.");
      setRecording(false);
    }
  }, [active, recording]);
  if (!active) return null;
  const reference = summarize(baseline);
  const summary = summarize(rows);
  const last = summary?.last;
  const gpu = summary?.gpu;
  const slowest = summary?.slowest;
  const detail = summary?.detail;
  const restore = reference?.last;
  const canRestore = restoreView && restore && !recording && !restore.playing && !status?.playing
    && restore.scene === status?.scene && (restore.view || restore.shot_preview != null);
  const warning = comparisonWarning(last,reference?.last);
  const delta = (field) => {
    if (warning || !reference || !summary || recording || rows.length !== LIMIT || rows === baseline) return null;
    const diff = summary[field] - reference[field];
    return <small className="profile-delta">{diff > 0 ? "+" : ""}{diff.toFixed(2)} ms</small>;
  };
  return <div className="profiler" aria-label="Performance profiler">
    <section className="profile-chart">
      <div className="profile-heading">
        <button type="button" className="outline-accent" disabled={!status || !active}
          onClick={() => {
            if (recording) { setRows([...current.current]); setMessage("Capture stopped."); setRecording(false); }
            else { current.current = []; setRows([]); setMessage("Recording observed frames…"); setRecording(true); }
          }}>{recording ? "Stop capture" : "Capture 120 frames"}</button>
        <small aria-live="polite">{rows.length}/{LIMIT}</small>
      </div>
      <Graph rows={rows} baseline={baseline}/>
      <div className="capture-actions">
        <button type="button" disabled={recording || rows.length !== LIMIT || rows === baseline}
          onClick={() => setBaseline(rows)}>{reference ? "Replace baseline" : "Set baseline"}</button>
        {reference && <button type="button" disabled={recording} onClick={() => setBaseline([])}>Clear baseline</button>}
        <button type="button" disabled={recording || !rows.length}
          onClick={() => download(new Blob([JSON.stringify(timingReport(rows, baseline), null, 2)], {type:"application/json"}), "aurora-profile.json")}>Save JSON</button>
      </div>
      {canRestore && <button type="button" className="object-action restore-camera" onClick={()=>{
        restoreView(restore);
        setMessage("Baseline camera requested. Check framing before capturing.");
      }}>Restore baseline camera</button>}
      <small>{message}</small>
      <label className="detail-toggle">
        <Toggle value={Boolean(adaptive)} disabled={!setAdaptive || recording}
          error={status?.error} change={setAdaptive}/>
        Adaptive detail
      </label>
      <small>Project setting · Uses simpler spheres, rings and capsules when small on screen.</small>
    </section>
    <section className="profile-metrics">
      <dl aria-label="Observed frame timing">
        <div><dt>Median frame</dt><dd>{ms(summary?.median)}{delta("median")}</dd></div>
        <div><dt>95th percentile</dt><dd>{ms(summary?.p95)}{delta("p95")}</dd></div>
        <div><dt>99th percentile</dt><dd>{ms(summary?.p99)}{delta("p99")}</dd></div>
        <div><dt>Over 16.7 ms</dt><dd>{summary ? `${summary.overBudget} / ${rows.length}` : "—"}</dd></div>
      </dl>
      {warning && <p role="status" className="profile-warning">{warning} Match the baseline to compare timings.</p>}
      {detail && last?.detail && <section className="detail-report geometry-report" aria-label="Primitive detail">
        <strong>Curved primitives · {last.adaptive_detail ? "Adaptive" : "Full detail"}</strong>
        {detail.full ? <>
          <span>{detail.submitted.toLocaleString()} / {detail.full.toLocaleString()} triangles per frame · {detail.savedPercent.toFixed(1)}% saved</span>
          <meter aria-label="Triangle budget used" min="0" max={detail.full} value={detail.submitted}/>
          <small>Last frame · {last.detail.levels[0]} full · {last.detail.levels[1]} medium · {last.detail.levels[2]} low</small>
          <small>Average before visibility culling. Frame time also depends on lighting, shadows and other draws.</small>
        </> : <small>No eligible primitives in this capture.</small>}
      </section>}
      {last?.lights && <section className="detail-report light-report" aria-label="Local lights and animation">
        <strong>Point lights · {last.lights.submitted} / {last.lights.limit} slots</strong>
        <span>Last frame · {last.lights.total} in scene · {last.lights.outside} outside view · {last.lights.inactive} inactive</span>
        {summary.costs.limitedFrames > 0 && <span className="profile-warning">
          Light limit reached in {summary.costs.limitedFrames} frames. Up to {summary.costs.peakDropped} lights skipped per frame.
        </span>}
        <small>Character poses in capture · {summary.costs.updated} updated · {summary.costs.reused} reused</small>
      </section>}
      <dl aria-label="Renderer diagnostics">
        <div><dt>Mesh draws / culled</dt><dd>{last ? `${last.mesh_draw_calls} / ${last.culled_meshes}` : "—"}</dd></div>
        <div><dt>CPU submit</dt><dd>{ms(last?.render_cpu_ms)}</dd></div>
        <div><dt>Slowest frame</dt><dd>{ms(summary?.peak)}</dd></div>
        <div><dt>Internal resolution</dt><dd>{(last?.rendered ?? status?.rendered)?.join(" × ") || "—"}</dd></div>
        <div><dt>Object uploads</dt><dd>{last?.object_uniform_uploads ?? "—"}</dd></div>
        <div><dt>Shadow cache</dt><dd>{last ? last.ray_shadows_active ? "Ray traced" : last.shadow_cache_hit ? "Reused" : "Updated" : "—"}</dd></div>
        <div><dt>Spatial AA</dt><dd>{last ? last.spatial_aa_active ? "Active" : "Off" : "—"}</dd></div>
      </dl>
      {gpu?.matchedFrames > 0 && <>
        <dl aria-label="Matched GPU timings">
          {[["shadow","Shadows"],["mesh","Meshes"],["sprites","Sprites"],["post","Post effects"]].map(([key,label])=> {
            const change = recording ? null : gpuPassDelta(rows,baseline,key);
            return <div key={key}><dt>{label} · {gpu.passes[key].samples} samples</dt><dd>{ms(gpu.passes[key].median)}<small className="profile-percentile">p95 {ms(gpu.passes[key].p95)}</small>{change !== null && <small className="profile-delta">Median {change > 0 ? "+" : ""}{change.toFixed(2)} ms vs baseline</small>}</dd></div>;
          })}
        </dl>
        <p className="profile-note">GPU coverage · {gpu.matchedFrames} / {gpu.observedFrames} observed frames. One sample per originating frame; absent passes show a dash.{gpu.conflictedFrames > 0 && ` ${gpu.conflictedFrames} conflicting readings excluded.`}{gpu.pending && " Last submitted sample pending."}</p>
      </>}
      {(!gpu || gpu.matchedFrames === 0) && <p className="profile-note">{gpu?.supported ? "No GPU timing samples matched this capture yet." : "GPU timestamp data unavailable."}</p>}
      {slowest && <p className="profile-note">Slowest frame #{slowest.frame} · Fixed update {ms(slowest.fixed_cpu_ms)} · Update {ms(slowest.update_cpu_ms)} · CPU submit {ms(slowest.render_cpu_ms)}</p>}
      {reference && <p className="profile-note">Dotted baseline · Scene #{reference.last.scene} · {reference.last.rendered?.join(" × ")} · Median {ms(reference.median)} · P95 {ms(reference.p95)} · P99 {ms(reference.p99)}{reference.detail && ` · ${reference.detail.submitted.toLocaleString()} curved triangles/frame`}. Negative changes are faster.</p>}
      <p className="profile-note">Wall-clock frame intervals · 60 FPS guide · Draw counts and resolution reflect the last frame.</p>
    </section>
  </div>;
}
