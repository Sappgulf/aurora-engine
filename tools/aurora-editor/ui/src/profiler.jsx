import React, { useEffect, useRef, useState } from "react";

const LIMIT = 120;
const TIMEOUT = 15000;
const finite = value => Number.isFinite(value) && value >= 0;
export const summarize = rows => {
  if (!rows.length) return null;
  const times = rows.map(row => row.frame_ms).sort((a, b) => a - b);
  const percentile = p => times[Math.ceil(times.length * p) - 1];
  return {
    median: percentile(.50), p95: percentile(.95), peak: times.at(-1),
    overBudget: times.filter(time => time > 1000 / 60).length,
    last: rows.at(-1),
  };
};
function ms(value) { return finite(value) ? `${value.toFixed(2)} ms` : "—"; }

function Graph({ rows }) {
  const height = 48;
  const max = Math.max(1000 / 30, ...rows.map(row => row.frame_ms));
  const y = value => height - 2 - (Math.min(max, value) / max) * (height - 4);
  const points = rows.map((row, i) => `${i / (LIMIT - 1) * 180},${y(row.frame_ms)}`).join(" ");
  return <svg className="frame-chart" viewBox="0 0 180 48" role="img" aria-label="Frame time chart, dashed line is 16.7 milliseconds">
    <line x1="0" x2="180" y1={y(1000 / 60)} y2={y(1000 / 60)} stroke="#baaa7d" strokeDasharray="3 3"/>
    {rows.length > 0 && <polyline fill="none" stroke="#a5c2e5" strokeWidth="1.6" points={points}/>}
  </svg>;
}

export function Profiler({ childWindow, active, status }) {
  const [recording, setRecording] = useState(false);
  const [rows, setRows] = useState([]);
  const [message, setMessage] = useState("Capture when ready. Idle editing does not render continuously.");
  const current = useRef([]);
  useEffect(() => {
    if (!recording) return;
    const child = childWindow();
    if (typeof child?.auroraGame !== "function" || !active) { setRecording(false); return; }
    let animation = 0, lastFrame = null, warm = 0, finished = false;
    const begin = performance.now();
    function finish(reason) {
      if (finished) return;
      finished = true;
      setRows([...current.current]);
      setMessage(reason);
      setRecording(false);
    }
    function tick() {
      if (finished) return;
      try {
        const state = JSON.parse(child.auroraState() || "null");
        const row = JSON.parse(child.auroraDiagnostics?.() || "null");
        if (state?.profiling && row && row.frame !== lastFrame && finite(row.frame_ms) && row.frame_ms > 0) {
          lastFrame = row.frame;
          // Drop old idle gaps and the first few fresh frames.
          if (warm++ >= 6) {
            current.current.push({ ...row, surface: state.surface, rendered: state.rendered });
            if (current.current.length % 8 === 0) setRows([...current.current]);
            if (current.current.length >= LIMIT) { finish("Capture complete."); return; }
          }
        }
      } catch {
        finish("Viewport stopped reporting diagnostics."); return;
      }
      if (performance.now() - begin > TIMEOUT) { finish("Time limit reached. Partial capture."); return; }
      animation = requestAnimationFrame(tick);
    }
    const hidden = () => { if (document.hidden) finish("Capture stopped when tab was hidden."); };
    document.addEventListener("visibilitychange", hidden);
    child.auroraGame("profile", "true");
    animation = requestAnimationFrame(tick);
    return () => {
      finished = true;
      cancelAnimationFrame(animation);
      document.removeEventListener("visibilitychange", hidden);
      child.auroraGame?.("profile", "false");
    };
  }, [recording, active]);
  useEffect(() => {
    if (!active && recording) {
      setRows([...current.current]);
      setMessage("Capture stopped while the profiler was hidden.");
      setRecording(false);
    }
  }, [active, recording]);
  const summary = summarize(rows);
  const last = summary?.last;
  const gpu = last?.gpu_passes_ms;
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
      <Graph rows={rows}/>
      <small>{message}</small>
    </section>
    <section className="profile-metrics">
      <dl aria-label="Observed frame timing">
        <div><dt>Median frame</dt><dd>{ms(summary?.median)}</dd></div>
        <div><dt>95th percentile</dt><dd>{ms(summary?.p95)}</dd></div>
        <div><dt>Over 16.7 ms</dt><dd>{summary ? `${summary.overBudget} / ${rows.length}` : "—"}</dd></div>
      </dl>
      <dl aria-label="Renderer diagnostics">
        <div><dt>Mesh draws / culled</dt><dd>{last ? `${last.mesh_draw_calls} / ${last.culled_meshes}` : "—"}</dd></div>
        <div><dt>CPU submit</dt><dd>{ms(last?.render_cpu_ms)}</dd></div>
        <div><dt>GPU passes</dt><dd>{gpu ? `${ms(gpu.mesh)} mesh` : "Unavailable"}</dd></div>
        <div><dt>Internal resolution</dt><dd>{(last?.rendered ?? status?.rendered)?.join(" × ") || "—"}</dd></div>
        <div><dt>Object uploads</dt><dd>{last?.object_uniform_uploads ?? "—"}</dd></div>
        <div><dt>Shadow cache</dt><dd>{last ? last.ray_shadows_active ? "Ray traced" : last.shadow_cache_hit ? "Reused" : "Updated" : "—"}</dd></div>
        <div><dt>Spatial AA</dt><dd>{last ? last.spatial_aa_active ? "Active" : "Off" : "—"}</dd></div>
      </dl>
      <p className="profile-note">Observed wall-clock frame intervals, not GPU time. The dashed guide is the 60 FPS frame budget.</p>
    </section>
  </div>;
}
