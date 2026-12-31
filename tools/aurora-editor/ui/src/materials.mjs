// Only these channels travel with a material. Geometry stays on the target.
export function material({color, roughness, metallic, emission, surface = "plain"}) {
  return {color, roughness, metallic, emission, surface};
}

export const hexColor = color => "#" + color.map(c => Math.round(c * 255).toString(16).padStart(2,"0")).join("");
export const rgb = hex => hex.slice(1).match(/../g).map(c => parseInt(c,16) / 255);

export const finishes = [
  ["Satin brass", "#e5b365", .32, 1, 0, "metal"],
  ["Gunmetal", "#596775", .41, .95, 0, "metal"],
  ["Glazed porcelain", "#efeadd", .16, 0, 0, "plain"],
  ["Volcanic rock", "#434348", .92, 0, 0, "stone"],
  ["Walnut", "#845139", .57, 0, 0, "planks"],
  ["Fired clay", "#ad573f", .81, 0, 0, "bricks"],
  ["Signal amber", "#ff912b", .3, .08, 3, "plain"],
  ["Glacier", "#47dfff", .24, .1, 2, "plain"],
].map(([name, hex, roughness, metallic, emission, surface]) =>
  ({name, value:{color:rgb(hex), roughness, metallic, emission, surface}}));

// Compare at player precision, not the rounded 8-bit picker color.
function key(mesh) {
  const {color, roughness, metallic, emission, surface} = material(mesh);
  return [...color, roughness, metallic, emission].map(Math.fround).join(",") + ":" + surface;
}

export function palette(project) {
  const entries = new Map();
  for (const scene of [...project.scenes, ...project.prefabs]) {
    for (const item of scene.entities) {
      const mesh = item.components.mesh;
      if (!mesh) continue;
      const id = key(mesh);
      if (!entries.has(id)) entries.set(id, {name:scene.name + " / " + item.name, value:material(mesh), count:0});
      entries.get(id).count++;
    }
  }
  return [...entries.values()].sort((a,b) => b.count - a.count);
}

export function matchingMeshes(scene, source) {
  const original = key(source.components.mesh);
  return scene.entities.filter(item => item.components.mesh && key(item.components.mesh) === original);
}

export function mixMaterial(current, draft, channel) {
  if (channel === "color") return {...current, color:draft.color};
  return {...current, ...material(draft), color:channel === "finish" ? current.color : draft.color};
}

export function materialEdits(targets, draft, channel) {
  if (targets.length > 512) return {error:"Select up to 512 meshes per edit."};
  const commands = [];
  for (const {id, components} of targets) {
    const current = components.mesh;
    const next = mixMaterial(current,draft,channel);
    if (key(current) !== key(next)) commands.push({op:"set_components", id, components:{...components, mesh:next}});
  }
  return {commands};
}

// A miniature smooth sphere with a soft key, sky fill and rim. Never touches
// the game viewport or creates a second GPU device. No world-space textures.
export function shadeSphere({color, roughness, metallic, emission}, size, pixels) {
  const linear = color.map(c => c <= .04045 ? c / 12.92 : ((c + .055) / 1.055) ** 2.4);
  const power = 2 / (.015 + roughness ** 4);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const nx = (2*x+1)/size-1, ny = 1-(2*y+1)/size;
      const r2 = nx*nx + ny*ny;
      const offset = 4*(x+y*size);
      if (r2 >= 1) { pixels[offset+3] = 0; continue; }
      const nz = Math.sqrt(1-r2);
      const light = Math.max(0, -.48*nx + .64*ny + .6*nz);
      const half = Math.min(1, (light+nz)/Math.sqrt(3.2));
      const highlight = light * (power+2) * half ** power / 6;
      const rim = Math.max(0, .8*nx + .6*ny) ** 6;
      // Mirror the eye vector around the normal. Blur the softbox and
      // horizon at higher roughness to make the finish legible on metals.
      const rx = 2*nx*nz, ry = 2*ny*nz;
      const blur = roughness*roughness;
      const horizon = .5 + .5*Math.tanh((ry+.12)/(.05+blur));
      const softbox = Math.exp(-(((rx-.76)/(.10+blur))**2 + ((ry-.18)/.65)**4));
      const reflected = .055 + .28*blur + horizon*(.39 + .65*ry)
        + (1-blur)*(softbox*3 + .42*Math.exp(-((ry+.88)**2)/.018));
      const grazing = (1-nz)**5;
      const sky = .19 + .14*ny;
      for (let i = 0; i < 3; i++) {
        const base = linear[i];
        const specular = .04*(1-metallic) + base*metallic;
        const radiance = base*((sky+light*1.2)*(1-metallic)+emission)
          + specular*(highlight + reflected + rim*2) + .2*rim + grazing*.6;
        pixels[offset+i] = 255 * (radiance/(1+radiance)) ** (1/2.2);
      }
      pixels[offset+3] = 255;
    }
  }
}
