export const LIMIT = 120;
export const BUDGET = 1000 / 60;

export function summarize(rows) {
  if (!rows.length) return null;
  const times = rows.map(row => row.frame_ms).sort((a, b) => a - b);
  const middle = Math.floor(times.length / 2);
  return {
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
  return JSON.stringify([state.scene, state.play?.scene, state.revision, state.playing, state.shot_preview, state.surface, state.rendered,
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
