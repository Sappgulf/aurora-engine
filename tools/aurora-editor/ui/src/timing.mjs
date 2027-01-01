export const LIMIT = 120;
export const BUDGET = 1000 / 60;

// Weight the saving by triangle count. Averaging percentages would overstate
// the effect of frames where only a few eligible primitives were submitted.
export function detailSummary(rows) {
  let full = 0, submitted = 0, samples = 0;
  for (const {detail} of rows) {
    if (!detail) continue;
    full += detail.full_triangles;
    submitted += detail.submitted_triangles;
    samples++;
  }
  if (!samples) return null;
  return {
    samples, full:Math.round(full / samples), submitted:Math.round(submitted / samples),
    savedPercent:full ? 100 * (full - submitted) / full : null,
  };
}

// The engine reports radians, but the view command accepts degrees.
export function cameraView(state) {
  if (state.playing || state.shot_preview != null || !state.view_angles || !state.view_target) return null;
  const [yaw,pitch] = state.view_angles.map(angle => Number((angle*180/Math.PI).toFixed(4)));
  return {target:state.view_target, yaw, pitch, distance:state.view_distance};
}

export function comparisonWarning(a,b) {
  if (!a || !b) return "";
  if (a.scene !== b.scene || a.playing !== b.playing) return "Scene or play mode differs from baseline.";
  if (a.shot_preview !== b.shot_preview) return "Camera preview time differs from baseline.";
  if (JSON.stringify(a.clip_preview ?? null) !== JSON.stringify(b.clip_preview ?? null)) return "Animation preview differs from baseline.";
  if (a.overlays !== b.overlays) return "Overlay visibility differs from baseline.";
  if (JSON.stringify(a.surface) !== JSON.stringify(b.surface)) return "Viewport size differs from baseline.";
  if (JSON.stringify(a.view) !== JSON.stringify(b.view)) return "Orbit camera differs from baseline.";
  if (JSON.stringify(a.rendered) !== JSON.stringify(b.rendered)) return "Internal resolution differs from baseline.";
  return "";
}

// A busy frame can drop lights even when the final frame is below budget.
export function sceneCosts(rows) {
  let peakDropped = 0, limitedFrames = 0, updated = 0, reused = 0;
  for (const {lights,poses} of rows) {
    if (lights?.over_budget > 0) {
      limitedFrames++;
      peakDropped = Math.max(peakDropped,lights.over_budget);
    }
    updated += poses?.updated ?? 0;
    reused += poses?.reused ?? 0;
  }
  return {peakDropped,limitedFrames,updated,reused};
}

export function summarize(rows) {
  if (!rows.length) return null;
  const times = rows.map(row => row.frame_ms).sort((a, b) => a - b);
  const middle = Math.floor(times.length / 2);
  return {
    detail: detailSummary(rows),
    costs: sceneCosts(rows),
    median: times.length % 2 ? times[middle] : (times[middle - 1] + times[middle]) / 2,
    p95: times[Math.ceil(times.length * .95) - 1],
    p99: times[Math.ceil(times.length * .99) - 1],
    peak: times.at(-1),
    slowest: rows.find(row => row.frame_ms === times.at(-1)),
    overBudget: times.filter(time => time > BUDGET).length,
    last: rows.at(-1),
  };
}

// A change during warm-up is harmless. Once sampling starts, keep the
// original render settings and document revision together in one run.
export function captureKey(state) {
  return JSON.stringify([state.scene, state.play?.scene, state.revision, state.playing, state.shot_preview,
    state.clip_preview, state.overlays, cameraView(state), state.surface, state.rendered,
    state.ray_shadows_active, state.spatial_antialiasing_active]);
}

export function timingReport(rows, baseline) {
  const run = samples => ({
    samples: samples.length, complete: samples.length === LIMIT,
    summary: summarize(samples), frames: samples,
  });
  return {
    unit: "milliseconds", budget: BUDGET,
    current: run(rows), baseline: baseline.length ? run(baseline) : null,
  };
}
