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

export function playPhase(state) {
  if (!state.playing) return null;
  return state.play?.intro ? "intro" : state.play?.intro_handoff ? "handoff" : "gameplay";
}

export function comparisonWarning(a,b) {
  if (!a || !b) return "";
  if (a.scene !== b.scene || a.playing !== b.playing) return "Scene or play mode differs from baseline.";
  if ((a.play_phase ?? null) !== (b.play_phase ?? null)) return "Cinematic intro or gameplay phase differs from baseline.";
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

// GPU timestamp readback arrives asynchronously, potentially many frames late.
// Only count a sample whose producer frame was actually observed in this run.
// A repeated result is not a new observation; a contradictory reading is not proof.
const GPU_PASSES = ["shadow", "mesh", "sprites", "post"];
const frameId = id => Number.isSafeInteger(id) && id > 0;
const CPU_FIELDS = ["frame_ms", "fixed_cpu_ms", "update_cpu_ms", "render_cpu_ms"];
const cpuOf = row => Object.fromEntries(CPU_FIELDS.map(key => {
  const value = row[key];
  return [key, Number.isFinite(value) && value >= 0 ? value : null];
}));
export function gpuSummary(rows) {
  const observed = new Map(), accepted = new Map(), conflicts = new Set(), submitted = new Set(), notSubmitted = new Set();
  for (const row of rows) {
    if (!frameId(row.frame)) continue;
    if (row.gpu_sample_submitted === true) submitted.add(row.frame);
    else if (row.gpu_sample_submitted === false) notSubmitted.add(row.frame);
    const cpu = cpuOf(row), prior = observed.get(row.frame);
    if (prior && CPU_FIELDS.some(key=>prior[key] !== cpu[key])) conflicts.add(row.frame);
    else if (!prior) observed.set(row.frame,cpu);
  }
  let supported = rows.some(row => row.gpu_timestamp_supported === true);
  for (const row of rows) {
    const origin = row.gpu_frame;
    if (!frameId(origin) || !frameId(row.frame) || origin >= row.frame || !observed.has(origin)
      || row.gpu_timestamp_supported === false || conflicts.has(origin) || !submitted.has(origin) || notSubmitted.has(origin)) continue;
    const passes = Object.fromEntries(GPU_PASSES.map(key => {
      const value = row.gpu_passes_ms?.[key];
      return [key, Number.isFinite(value) && value >= 0 ? value : null];
    }));
    if (Object.values(passes).every(value => value === null)) continue;
    supported = true;
    const prior = accepted.get(origin);
    if (prior && GPU_PASSES.some(key => prior[key] !== passes[key])) {
      accepted.delete(origin);
      conflicts.add(origin);
    } else if (!prior) accepted.set(origin, passes);
  }
  const matches = [...accepted].sort(([a],[b]) => a-b).map(([frame,passes]) => ({frame,passes,
    cpu: observed.get(frame)}));
  const passes = Object.fromEntries(GPU_PASSES.map(key => {
    const values = matches.map(match => match.passes[key]).filter(value => value !== null).sort((a,b) => a-b);
    const middle = Math.floor(values.length / 2);
    const median = !values.length ? null : values.length % 2 ? values[middle] : (values[middle - 1] + values[middle]) / 2;
    return [key,{samples:values.length,median,p95:values.length ? values[Math.ceil(values.length * .95) - 1] : null}];
  }));
  return {supported, pending: rows.at(-1)?.gpu_sample_pending === true, observedFrames: observed.size,
    matchedFrames: matches.length, conflictedFrames: conflicts.size, passes, matches};
}

// Sparse matched samples are useful for inspection, but not enough to
// present a baseline delta. Keep the same capture-comparability contract.
export function gpuPassDelta(rows, baseline, key) {
  if (rows.length !== LIMIT || baseline.length !== LIMIT || rows === baseline || comparisonWarning(rows.at(-1),baseline.at(-1))) return null;
  const current = gpuSummary(rows).passes[key], reference = gpuSummary(baseline).passes[key];
  return current?.samples >= 3 && reference?.samples >= 3 ? current.median-reference.median : null;
}

export function summarize(rows) {
  if (!rows.length) return null;
  const times = rows.map(row => row.frame_ms).sort((a, b) => a - b);
  const middle = Math.floor(times.length / 2);
  return {
    detail: detailSummary(rows),
    costs: sceneCosts(rows),
    gpu: gpuSummary(rows),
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
  return JSON.stringify([state.scene, state.play?.scene, state.revision, state.playing, playPhase(state), state.shot_preview,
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
