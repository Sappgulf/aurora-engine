// What the editor can add, and the values new things start with.
export const shapeNames = { cube: "Cube", sphere: "Sphere", plane: "Plane", cylinder: "Cylinder", pylon: "Pylon", cone: "Cone", torus: "Torus", capsule: "Capsule", ramp: "Ramp" };
export const surfaceNames = { plain: "Plain", bricks: "Bricks", planks: "Wood planks", tiles: "Tiles", stone: "Stone", metal: "Brushed metal", grass: "Grass", checker: "Checker", water: "Rippled water", river: "Flowing river", waterfall: "Falling water" };
export const plantNames = { grass: "Grass", flowers: "Flowers", bush: "Bushes", tree: "Trees", pine: "Pines", rock: "Rocks" };
export const groundNames = { natural: "Grass, rock on slopes", grass: "Grass", dirt: "Dirt", rock: "Rock", sand: "Sand", snow: "Snow", gravel: "Gravel", clay: "Red clay", moss: "Moss", ice: "Ice", silt: "River silt", basalt: "Basalt" };
export const soundNames = {
  coin: "Coin", jump: "Jump", launch: "Launch", hurt: "Hurt", hit: "Hit", door: "Door", click: "Click", win: "Win", lose: "Lose",
  fire: "Fire", wind: "Wind", water: "Water", hum: "Machine hum", calm_music: "Calm music", adventure_music: "Adventure music",
};
export const componentNames = {
  mesh: "Mesh", terrain: "Terrain", scatter: "Plants and rocks", light: "Directional light", point_light: "Point light", camera: "Camera",
  spin: "Spin", motion: "Motion", body: "Physics body", player: "Player", health: "Player health", enemy: "Enemy", trigger: "Trigger", rules: "Rules",
  particles: "Particles", sound: "Sound", animator: "Animation",
};
export const defaults = {
  mesh: { shape: "cube", color: [.49, .66, .77], roughness: .62, metallic: .1, emission: 0 },
  scatter: [{ plant: "grass", density: 60, scale: 1, seed: 1 }],
  light: { color: [1, .88, .74], intensity: 3.3 },
  camera: { fov: 50 },
  spin: { degrees_per_second: 32 },
  point_light: { color: [1, .78, .52], intensity: 12, range: 8 },
  motion: { offset: [0, .5, 0], period: 3, phase: 0 },
  body: { kind: "dynamic", mass: 1, friction: .6, bounce: .1 },
  player: { view: "third", speed: 5, jump: 1.4, height: 1.8 },
  health: { max: 3 },
  enemy: { speed: 2.6, sight: 9, damage: 1, height: 1.4 },
  trigger: { action: "collect", points: 1, height: 4 },
  rules: [{ when: { event: "enter" }, do: [{ action: "message", text: "Hello!" }] }],
  particles: { color: [1, .55, .2], glow: 3, rate: 40, lifetime: 1.4, speed: 1.6, spread: 18, size: .12, gravity: -.6 },
  sound: { kind: "fire", volume: .6, range: 12 },
  animator: { speed: 1 },
};
const look = (color, extra) => ({ mesh: { ...defaults.mesh, color, metallic: 0, ...extra } });
export const flame = { look: "fire", color: [1, .5, .16], glow: 2.5, rate: 45, lifetime: .9, speed: 1.5, spread: 14, size: .3, gravity: -.8 };
// Ready-made gameplay objects: one click gives something that works in Play.
export const gameplay = {
  Player: { character: true, components: { player: defaults.player } },
  Enemy: { position: [4, .75, -4], scale: [1.1, 1.4, 1.1], components: { ...look([.75, .2, .22], { shape: "capsule", roughness: .45 }), enemy: defaults.enemy } },
  Crate: { position: [0, 4, 0], components: { ...look([.72, .5, .3], { roughness: .85, surface: "planks" }), body: defaults.body } },
  Pickup: { position: [0, 1, 0], rotation: [45, 0, 35], scale: [.5, .5, .5], components: { ...look([1, .8, .25], { emission: 1.5 }), spin: { degrees_per_second: 90 }, trigger: defaults.trigger } },
  Key: { position: [0, .9, 0], rotation: [90, 0, 0], scale: [.55, .55, .55], components: { ...look([1, .76, .2], { shape: "torus", metallic: 1, roughness: .25, emission: .4 }), spin: { degrees_per_second: 90 },
    rules: [{ when: { event: "enter" }, once: true, do: [{ action: "add", variable: "keys", value: 1 }, { action: "message", text: "You found a key" }, { action: "play_sound", sound: "coin" }, { action: "hide" }] }] } },
  "Locked door": { position: [0, 1.25, 0], scale: [2, 2.5, .3], components: { ...look([.5, .33, .2], { surface: "planks", roughness: .8 }),
    rules: [
      { when: { event: "use" }, if: [{ variable: "keys", is: "at_least", value: 1 }], once: true, do: [{ action: "move", offset: [0, 2.6, 0], seconds: 1.2 }, { action: "play_sound", sound: "door" }] },
      { when: { event: "use" }, if: [{ variable: "keys", is: "at_most", value: 0 }], do: [{ action: "message", text: "It is locked. Find a key." }, { action: "play_sound", sound: "click" }] },
    ] } },
  Switch: { position: [0, .5, 0], scale: [.4, 1, .4], components: { ...look([.25, .75, .5], { shape: "cylinder", emission: .8 }),
    rules: [{ when: { event: "use" }, do: [{ action: "signal", name: "switch" }, { action: "message", text: "Click!" }, { action: "play_sound", sound: "click" }] }] } },
  "Message zone": { position: [0, 1.25, 0], scale: [2, 2.5, 2],
    components: { rules: [{ when: { event: "enter" }, once: true,
      do: [{ action: "message", text: "Follow the pier lights to the lookout." }] }] } },
  Checkpoint: { position: [0, 1, 0], scale: [2, 2, 2], components: { particles: { ...defaults.particles, color: [.45, 1, .6], rate: 14, spread: 40 },
    rules: [{ when: { event: "enter" }, once: true, do: [{ action: "checkpoint" }, { action: "message", text: "Checkpoint" }, { action: "play_sound", sound: "coin" }] }] } },
  "Launch pad": { position: [0, .06, 0], scale: [1.6, .12, 1.6], components: { ...look([.2, .85, .75], { shape: "cylinder", emission: 1.5 }), trigger: { ...defaults.trigger, action: "launch" } } },
  "Moving platform": { position: [0, 1, 0], scale: [3, .4, 3], components: { ...look([.55, .6, .68], { surface: "metal", metallic: .8, roughness: .5 }), motion: { offset: [3, 0, 0], period: 6, phase: 0 } } },
  Goal: { position: [0, 1.25, 0], scale: [2, 2.5, 2], components: { trigger: { ...defaults.trigger, action: "goal", message: "You made it!" }, particles: { ...defaults.particles, color: [.4, .9, 1] } } },
  "Hazard zone": { position: [0, -4, 0], scale: [100, 1, 100], components: { trigger: { ...defaults.trigger, action: "respawn", message: "Try again!" } } },
  Fire: { position: [0, .1, 0], components: { particles: flame, point_light: { ...defaults.point_light, color: [1, .55, .22], range: 8, shadows: true }, sound: defaults.sound } },
  Smoke: { position: [0, .1, 0], components: { particles: { look: "smoke", color: [.32, .32, .34], glow: 0, rate: 10, lifetime: 4, speed: .9, spread: 12, size: .55, gravity: -.1 } } },
  Music: { position: [0, 0, 0], components: { sound: { kind: "adventure_music", volume: .4, range: 0 } } },
};
export const studioLook = { sky: false, background: [.358, .373, .394], horizon: [.78, .86, .94], ambient: 2, exposure: 1.1, bloom: .4, fog: 0, occlusion: .7, reflections: true, clouds: .45 };
export const looks = {
  Studio: null,
  Daylight: { sky: true, background: [.23, .46, .80], horizon: [.74, .85, .94], ambient: 1.6, exposure: 1, bloom: .3, fog: .004 },
  Sunset: { sky: true, background: [.25, .22, .42], horizon: [.98, .55, .34], ambient: 1.4, exposure: 1.1, bloom: .7, fog: .008, clouds: .55 },
  Overcast: { sky: true, background: [.52, .58, .64], horizon: [.76, .79, .82], ambient: 2, exposure: 1, bloom: .2, fog: .012, clouds: .95 },
  Night: { sky: true, background: [.05, .07, .15], horizon: [.13, .17, .30], ambient: 1.4, exposure: 1.3, bloom: .9, fog: .012, clouds: .2 },
};
