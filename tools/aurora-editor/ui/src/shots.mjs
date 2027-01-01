// Only cameras directly authored in the scene schedule shots. Prefab
// instances may repeat, so they participate only in legacy camera fallback.
export function cameraTrack(scene) {
  const cameras = scene.entities.filter(item => item.components.camera);
  const shots = cameras.filter(item => item.components.camera.shot)
    .sort((a,b) => a.components.camera.shot.at - b.components.camera.shot.at);
  const warnings = [];
  const cues = [];
  for (const item of shots) {
    const {at,blend} = item.components.camera.shot;
    const last = cues.at(-1);
    if (last?.at === at) {
      warnings.push(`#${item.id} shares ${at}s with #${last.id}. Only the first camera is used.`);
      continue;
    }
    const duration = last ? Math.min(at-last.at,blend) : 0;
    if (blend > duration + .0001) warnings.push(`#${item.id} has only ${Number(duration.toFixed(3))}s available for its blend.`);
    cues.push({id:item.id,name:item.name,at,blend:duration});
  }
  return {cameras,cues,warnings};
}

export function setShot(item,shot) {
  const {components} = item;
  const camera = {...components.camera};
  if (shot) camera.shot = shot;
  else delete camera.shot;
  return {op:"set_components",id:item.id,components:{...components,camera}};
}

export function initialSequence(cameras) {
  return cameras.map((item,i) => setShot(item,{at:4*i,blend:i ? 2 : 0}));
}

// The shared Rust project validator is authoritative. Mirror its basic authoring
// preconditions so users can see why an intro cannot be enabled yet.
export function introSettings(scene, hasPlayer) {
  const {cues} = cameraTrack(scene);
  const end = cues.at(-1)?.at ?? 0;
  const max = 60, min = Math.max(0.1, end);
  const reason = !hasPlayer ? "Add a player before enabling an intro."
    : !cues.length ? "Add at least one timed camera cue."
    : end > max ? "The last camera cue must be within 60 seconds." : "";
  return {enabled: scene.intro_seconds != null, available: !reason,
    min: Math.min(max,min), max, suggested: Math.min(max, Math.max(2,end+1)), reason};
}
