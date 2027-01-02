// Project the viewport's per-frame simulation state into editor UI state.
export function playPhase({playing, play}) {
  if (!playing) return {kind:"edit"};
  if (!play?.player) return {kind:"orbit"};
  if (play.finished) return {kind:"finished"};
  if (play.paused) return {kind:"paused"};
  if (play.intro) return {kind:"intro", remaining:Math.ceil(play.intro.remaining)};
  if (play.intro_handoff) return {kind:"handoff"};
  if (play.swimming && play.in_waterfall) return {kind:"waterfall"};
  if (play.swimming) return {kind:"swimming"};
  return {kind:"playing"};
}

export function observePlay(previous, {playing, play}, names) {
  if (!playing || !play?.player) {
    return previous.active ? {...previous, active:null} : previous;
  }
  const {scene, seconds} = play;
  // Time starts over for scene transitions too. Only a rewind within the
  // same scene starts a new run.
  const active = previous.active;
  const fresh = !active || (active.scene === scene && seconds + .1 < active.seconds);
  const message = play.message || null;
  const finished = play.finished || null;
  let entries = fresh ? [] : previous.entries;
  const sameScene = !fresh && active.scene === scene;
  const additions = [];
  const sceneName = names?.get(scene) ?? "Scene";
  if (message && (!sameScene || message !== active.message)) {
    additions.push({scene, sceneName, seconds, kind:"Message", text:message});
  }
  if (finished && (!sameScene || finished !== active.finished)) {
    additions.push({scene, sceneName, seconds, kind:"Finish", text:finished});
  }
  if (additions.length) entries = [...entries,...additions].slice(-24);
  return {active:{scene, seconds, message, finished}, entries};
}
