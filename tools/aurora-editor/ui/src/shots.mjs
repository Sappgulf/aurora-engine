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
