# Aurora Engine

**Fast Rust game engine · beautiful wgpu graphics · desktop + browser**

> Status: **v0.4 / engine build-out** — glTF + shadow-mapped 3D path, shader
> hot reload, vector fonts, file audio, haptics, and a fully built-out
> platformer pack (three CI-playtested levels, checkpoints, replay
> verification) alongside the Last Light point-and-click campaign.

## Play now

```bash
cd ~/dev/aurora-engine
cargo run -p last_light
cargo run -p platformer
```

### Platformer pack (physics + level showcase)

| Input | Action |
|--------|--------|
| **Left/Right or A/D** (select screen) | Choose a level |
| **Space / Enter** (select screen) | Start the level |
| **A/D, arrows, d-pad or stick** | Move |
| **Space / W / pad South** | Jump (hold for height) |
| **S + Space** | Drop through one-way ledges |
| **F9** | Record intents (replay capture) |
| **F10** | Replay the recording and verify the state hash |
| **Esc** | Back to level select |
| **Enter / R** (on win) | Next level / retry |

Levels hot-reload from `demos/platformer/levels/*.json` when run from that
directory — edit geometry, pickups, or tuning and save; the running game
revalidates and swaps the level instantly. Checkpoints (amber flags) re-bind
your respawn as you pass them. All three shipped levels are proven beatable
by the deterministic playthrough bot on every test run.

### Aurora: Last Light controls

| Input | Action |
|--------|--------|
| **Space / Enter** | Deploy from mission briefing |
| **Left click / drag** | Select one unit or a squad |
| **Shift + select** | Add units to the current selection |
| **Ctrl/Cmd + left click** | Select every visible living unit of that type |
| **Shift + Ctrl/Cmd + left click** | Add every living unit of that type |
| **Right click** | Move or attack contextually |
| **Shift + right click** | Queue a waypoint or enemy attack after the current order |
| **A, then right click** | Attack-move to a destination |
| **P, then right click** | Patrol between the current position and a waypoint |
| **U, then right click** | Follow a friendly unit |
| **Q / E / F** | Queue Warden / Engineer / Surveyor |
| **Y (single role selected)** | Activate Command Surge / Emergency Repair / Scan Pulse |
| **G (Surveyor selected)** | Route to the closest finite resource node; workers return cargo and retarget when a pocket dries up |
| **D (Fabricator selected)** | Queue a powered Supply Module (+4 capacity, 100 Salvage, 6s build) |
| **B, then left click** | Preview and deploy a powered field beacon |
| **H** | Hold selected units in position |
| **T** | Stop selected units and clear their queued paths |
| **R** | Focus the tactical camera on the next mission objective |
| **Space (tactical)** | Center the latest comms transmission; in briefing, deploy |
| **Cmd/Ctrl + 1–5** | Assign a control group |
| **1–5** | Recall and focus a control group |
| **WASD / screen edge** | Pan tactical camera |
| **Mouse wheel** | Zoom around cursor |
| **Minimap click** | Move the tactical camera |
| **Fabricator + right click** | Set the rally point for newly deployed units |
| **Esc** | Tactical pause |

### Last Light controller

| Input | Action |
|--------|--------|
| **Left stick** | Pan tactical camera |
| **Right stick** | Move the zoom-independent tactical cursor |
| **South / A / Cross** | Select at cursor; apply focused briefing or command-card action |
| **West / X / Square** | Issue contextual move, attack, harvest, patrol, follow, or rally order |
| **North / Y / Triangle** | Open contextual command focus; deploy from briefing |
| **East / B / Circle** | Cancel targeting or command focus; clear selection; resume from pause |
| **D-pad Left/Right** | Zoom tactical camera; choose a split command-card action |
| **D-pad Up/Down** | Navigate missions, briefing loadouts, and command-card rows |
| **LB/RB** | Cycle living Lantern units; change command-card pages while focused |
| **Back / Select** | Focus the next mission objective |
| **Start / Options** | Deploy from briefing or toggle tactical pause |

Controller activity automatically swaps the contextual prompts and enables a
screen-space virtual cursor. Mouse movement immediately restores pointer mode,
so a connected idle controller never competes with desktop input.

On launch, `Up/Down` (or `Left/Right`) pick a mission from the mission-select
screen and `Space/Enter` deploy — mission 3, "A Voice in Conduit Twelve,"
unlocks after completing "Reclaim the Reactor." Mission 4, "Terms of Salvage,"
opens the Meridian branch; mission 5, "The Garden Below," opens the Verdant
branch; mission 6, "Choir Invisible," turns blackout terrain into a resource
and sensor puzzle; mission 7, "The Vesper Gate," combines Surveyor cache
security, Engineer reactor repair, and Warden ridge control into a coordinated
gate assault; mission 8, "The Hollow Orbit," adds a mined coolant lane and a
Canticle-exposed dead-orbit cache. During mission 3, `K` near
the extraction console (while an Engineer is selected and in range) wakes
Lumen.

During the mission briefing, `Z`, `X`, and `C` purchase permanent Field Optics,
Reactive Plating, and Fabricator Overclock upgrades with campaign Lumen. `V`
cycles Ivo's field module and `N` cycles Sena's sensor module; both loadouts save
immediately. `M` cycles Mara's command doctrine and `O` cycles Olan's analysis
package. After establishing contact with Lumen, `L` cycles the relationship-gated
Guardian and Witness protocols. Later campaign decisions unlock `P` for Meridian
Bastion/Charter accords and `G` for Verdant Bloom/Briar covenants.

The command card is contextual: a mixed squad exposes production and squad
orders, while a single Warden, Engineer, or Surveyor exposes that role's
signature ability. Radio lines queue in the upper-right comms inbox; press
`Space` to revisit the location that prompted the latest transmission. Resource
nodes have visible worker saturation, so sending a second Surveyor is a
deliberate throughput decision rather than a hidden no-op. Visible Choir attacks
also telegraph their current target with a faction-colored line and pulse before
damage lands. Weapons resolve on authored cadences rather than every fixed tick,
with charge cues, moving bolts, impact light, hit reactions, haptics, and
persistent shutdown wrecks giving the player a readable chance to reposition or
repair. "Terms of Salvage" uses an optimized generated vault plate with ten
lane-defining cover pylons and segmented reactor bulkheads aligned to navigation.
When a selected Lantern is engaging a nearby visible contact, the camera gives
the pair a restrained screen-space framing assist; visible contacts and
actionable raid forecasts just beyond the frame receive directional edge
chevrons without leaking hidden fog contacts. The tactical HUD uses a shared
viewport-aware layout contract: telemetry and comms keep a top rhythm, while
the minimap, selected-squad card, and contextual command card share a safe
lower rail across DPR 1/2 and dense camera zoom.

Select the Engineer and command it near each of the three power relays. Active
relays generate Salvage for the Lantern fabricator; violet Flux blooms fund
advanced Surveyors. Build reinforcements, expand supply at the Fabricator, hold
the sector, defeat the Choir Canticle, and bring the auxiliary reactor online.

**Combat roles:** Idle Wardens and Surveyors automatically acquire nearby visible
enemies. Wardens are dependable front-line anchors; Surveyors trade damage for
long-range fire and harvest finite cyan salvage blooms when moved within range;
Engineers stay close to repair and operate
objectives. Choir Needles skirmish, Canticles bombard from beyond Warden range,
and Bell Mines are devastating only up close—focus them before they reach your
line.

### Campaign and production guide

- [Campaign bible](docs/AURORA_LAST_LIGHT_CAMPAIGN.md)
- [Asset production guide](docs/AURORA_LAST_LIGHT_ASSET_GUIDE.md)

## Standalone Aurora Editor

Aurora Editor is a local browser-based 3D authoring workspace. It edits
versioned `.aurora.json` project files, previews them with Aurora's Rust/wgpu
renderer, and exports the same authored startup scene to a native application
or a WebGPU bundle.

```bash
npm ci
rustup target add wasm32-unknown-unknown
npm run editor:build
npm run editor
```

Open `http://127.0.0.1:43128/` in a WebGPU browser. Use **W**, **E**, or **R**
in the viewport for move, rotate, or scale. Drag a highlighted axis or ring,
right-drag to orbit, scroll to zoom, and press **F** to frame a selection.
**Find object** (⌘K on Mac, Ctrl+K elsewhere) searches across scenes and
prefabs. Combine words from names, parents and components, or enter a precise
ID such as `#85`. Use the arrow keys and Enter to select and frame a match.

Choose **Arrange objects…** in the Inspector to preview a row, grid or ring.
The count includes the selected object, which stays in place. Negative spacing
reverses direction. Each copy includes the full subtree, up to 100 copies
within the scene limit. The preview shows origins, so meshes can still overlap.
Use **Align** to match the selected object's local coordinate or **Distribute**
to space siblings evenly between the outermost origins. Filtering keeps earlier
selections. Each layout takes one Undo step.

Open **Material Studio…** in the Inspector's Mesh section to compare a finish
with the original. Load a preset or sample a material from any scene or prefab.
The spheres approximate lighting on smooth surfaces. Check texture patterns,
reflections and bloom in the viewport. Apply all channels, only color, or keep
the original color and change the finish. **Targets** defaults to the selected
mesh. Choose matching meshes in the current scene or prefab and uncheck any
exceptions. Matching uses the original color, surface, roughness, metallic and
emission, regardless of shape. Up to 512 edits share one Undo step. Materials
are copied by value. Imported model textures are separate.

The Inspector offers numeric transforms and editable Mesh, Directional light,
Camera, and Spin components. Every object has a transform. The player uses the
first authored camera unless a camera track or player controls the view.
The first directional light provides sunlight.

### Camera track

In the hierarchy, use **+ → Camera from view** at two or more angles.
Select a scene camera. Under Camera in the Inspector, **Sequence all cameras**
places them four seconds apart in scene order with two-second incoming blends.
One Undo removes the batch. Or use **Add camera cue** on individual cameras.
**Arrival** is when the new camera takes over. **Blend** is the time leading
up to arrival. Zero cuts directly. The first shot holds from time zero and
the last stays active. The first camera at a duplicate time wins. Project audit
flags ties and blends longer than the gap between cues.

Scrub **Preview time** to inspect camera position, rotation, lens and authored
transforms without running physics. Left and right move 0.1 seconds, or one
second with Shift. **Exit preview** restores the orbit view. Play or export
a scene without a player for automatic playback. For playable scenes, click
its scene name and enable **Gameplay intro → Play camera track first** in
Scene settings. Set 0.1–60 seconds to include every authored cue. During that
intro physics, game rules, score and player input have not started; the camera
track runs, then hands control to the player. Press Enter, gamepad Y/Triangle,
or the **Skip intro** button to start playing sooner. Release held controls
before gameplay takes over. Pausing stops the introduction, restarting replays
it, and continuing a saved game or replaying bots bypasses it. Reduced motion
bypasses an authored intro. Disable the intro before removing its last cue or
player. Prefab instances cannot insert track cues. Older builds cannot read
the optional shot or intro fields; keep a separate copy before sharing.

### Mac app

```bash
npm run editor:build
npm run editor:install
```

This builds a self-contained `Aurora Editor.app` for macOS 26 or later and
installs it in `/Applications`. It bundles its own Node runtime, so it runs
without this checkout. Its autosaved workspace is separate from the browser's;
use **Save project** to move work between them. The app is signed for local
use, not notarized for distribution.

### Make it playable

Every mesh is solid in Play without any setup. Add these from the hierarchy's
**+** menu, or as components on any object:

- **Player**: a walking, jumping character with a third- or first-person camera.
  WASD or arrow keys move, Space jumps, dragging or Q/E looks around, R restarts,
  and Esc stops. Gamepads work too.
- **Physics body**: *Dynamic* objects fall and get pushed together with their
  children. *None* makes decoration that everything passes through. Objects with
  Spin or Motion become moving platforms that carry whatever stands on them.
- **Trigger**: collect for points, launch upward, return to the start, or reach a
  goal, which can continue in another scene. It uses the object's mesh, or a unit
  box when there is none.
- **Particles**: glowing emitters for fire, sparks, and beacons.

Choose **Open playable sample** in the project menu to try a small platformer.
Physics uses [Rapier](https://rapier.rs) at a fixed 60 steps per second. Play
never changes the project, and the same rules run in native and web exports.
There are no touch controls, scripts, or joints yet.

### Connect agents

The editor includes an MCP server, so Claude Code and other MCP clients can
work in the project you have open: build and edit objects, set up scenes,
prefabs, lighting and cameras, import models, take screenshots, play-test, save,
and export. You see each edit live and can undo it.

Choose **Agents** in the editor toolbar and copy the command for your client.
From this checkout, the included `.mcp.json` offers the server automatically,
or add it yourself:

```bash
claude mcp add --scope user aurora-editor -- node "$PWD/tools/aurora-editor/mcp.mjs"
```

Requests stay on this computer and need a token that the running editor stores
in `~/.aurora-editor`, readable only by your user account. Agents can read and
write the project and model files whose paths they are given. The separate
[engine MCP server](tools/aurora-mcp/README.md) covers engine source, tests,
and the platformer.

### Scenes, lights, and motion

Click a scene's name to edit its environment: sky, background, ambient light,
exposure, bloom, fog, clouds, contact shade, and reflections, with ready-made
looks. **Point light** adds a local light; the nearest 16 are drawn, and up to
four of them can cast shadows.
**Motion** moves an object back and forth during Play. **Camera from view**, in
the Add object menu, creates a scene camera that matches what you see. Press
**?** for keyboard shortcuts.

**Import glTF** accepts static triangle GLB or glTF. For glTF with sidecars,
select the model and its local buffers and PNG/JPEG images together. Imported
geometry, node transforms, base-color maps, and material factors travel in the
project file, as do skeletal animations, which play as the object idles, walks,
or jumps. Advanced material maps and compressed mesh extensions are outside the
current import subset.

### Making a game

**Add object** has a working Player, Enemy, Key, Locked door, Switch,
Checkpoint, Goal, and more. **Rules** on any object say what happens when: for
example, when the player presses Use, if `keys` is at least 1, slide the door
up. They need no code. Objects can be edited while the game runs.

**Landscape** adds terrain with sculpting and painting brushes, and plants that
sway in the wind. **Sounds** are built in, or import WAV, MP3, OGG, or FLAC.
Games have a title screen, pause menu, saved progress, and touch controls.

**Project menu → Editor tour** opens a guide to the hierarchy, inspector,
assets, playtests, profiler and export review. **Project audit** shows the
startup scene, players, objects with goals or winning rules, and files with
no direct uses. Counts include linked prefab parts. Inspecting a linked part
selects its instance. The audit checks structure, not whether a player can win.

**Library → Playtest** sends bots through the scene. They report whether it can
be finished, what was never reached, and where players die, with a heatmap in
the viewport. A scene bots cannot finish may still be possible for a person.
Seeds from 1 to 65535 control the initial random sequence. Results can
vary even with the same seed. **Watch best run** plays recorded inputs.
**Next seed** changes the starting sequence. The default is 1. **Save report** exports the results as JSON. For a longer
Lost Beacon test, choose 40 minutes and seed 4.

**Library → Profiler** measures observed frame intervals. Capture 120 frames,
choose **Set baseline**, change a setting, and capture again. The dotted line
shows the baseline. Negative median, P95 or P99 differences mean shorter
frame times. Keep the camera and viewport size consistent. Changing the scene,
project revision, shot preview time or render resolution during sampling ends
the capture. The slowest frame includes CPU phase timings. Where GPU timestamp queries are
available, a completed readback is tagged with its originating application
frame. The capture matches it to that frame, not the frame that later receives
it. It ignores repeated, conflicting or unobserved samples and reports
matched-frame coverage plus median/p95 and measurement counts for each pass.
The timer samples every twelfth render when no readback is outstanding; missing
passes aren't measured zeros. A matched baseline pass delta is shown only with
at least three unique valid samples in both complete captures. **Save JSON**
includes the observed frames, originating GPU IDs, matched CPU/GPU rows and any baseline. Partial captures
can be saved but cannot become a baseline. Captures stay in the editor window
when switching panels and disappear when the window reloads.

**Profiler → Adaptive detail** is a project-wide setting for built-in spheres,
toruses and capsules. The renderer chooses one of three meshes using projected
size, including camera lens, scale and internal resolution. The color and
shadow passes use the same selected mesh. Picking and collision keep the
full geometry. The setting starts off and is omitted from files when off.
Older editors cannot load projects saved with it enabled.

Compare at a fixed view. Capture a baseline, toggle Adaptive detail, then use
**Restore baseline camera** before recording again. The button restores the
editor orbit or the time on the current camera track, without changing project
data. A changed track may frame the scene differently at the same time.
Captures stop on orbit changes in edit mode. In Play, use a repeatable route.
The report counts triangles for eligible primitives before visibility culling.
Fewer submitted triangles do not imply fewer draw calls or faster frames.

To generate the Copper Garden test scene, run
`node scripts/detail-scene.mjs > garden.aurora.json` and open it in the
editor. The 16-second camera path includes a cut at 12 seconds. Compare
1440p or smaller views with high-resolution views using the internal
resolution shown in the profiler.

**Export → Single web page** makes one `.html` file that contains the whole
game. Send it to someone or put it on any web host; it needs a WebGPU browser.

**Save selection** makes a prefab source from a subtree. **Instantiate**
creates a live reference. **Edit source** opens its hierarchy, and changes
appear in every instance with each instance's placement preserved. **Make
unique** detaches one instance. Prefab sources cannot contain linked instances.
Earlier project files open with their independent copies intact. Reimport an
asset in place to preserve its ID and update dependent scenes and prefabs; the
editor provides undo and reference-aware deletion. In the Assets panel, use
the direct use count to navigate to a scene or prefab that references the asset.

The Graphite workspace has a searchable hierarchy, compact selection inspector,
viewport focus mode, and dedicated narrow-screen panels. Project → Preview
Signal Station shows an authored industrial sample in an isolated tab without
reading or writing the saved editor workspace.

**Set startup** chooses the first scene in exports. **Play** runs the open
scene without editing authored data. Projects autosave to IndexedDB, and
**Save project** gives you a portable copy.

**Ray shadows** traces directional-light visibility against triangles using a
portable GPU BVH traversal. It falls back to shadow maps beyond 16,384
triangles. It does not require hardware ray-tracing extensions. **Render scale**
sets the internal scene size independently of the window or canvas.
100% can render native 3840×2160 on supported adapters, and 50% shades
one quarter as many pixels. Both settings travel with the project. Conservative
frustum culling skips camera-hidden mesh draws without dropping valid shadow
casters, and diagnostics report culled meshes. Unchanged raster shadow maps
are reused; unchanged transforms/materials avoid redundant GPU uniform writes.
The optional single-frame spatial edge AA improves geometric edge stability;
it does not provide temporal reconstruction or MSAA. Imported 3D textures use
linear-light, alpha-aware mips with trilinear filtering and supported
anisotropy; the existing sprite-atlas path is unchanged.

For reusable static 2D queries, `physics_query::CollisionIndex2D` offers layer
and sensor filters, sorted overlaps, nearest segment casts and swept-box casts
with broadphase inspection counters. `physics3d::CollisionIndex3D` adds static
3D box overlaps and continuous segment/swept-box queries with f64 intersection
math; `physics3d::cast_triangle` provides precise segment/triangle barycentrics.
These are immutable snapshots and geometry primitives, not full dynamic
rigid-body simulators.

Native application exports target the operating system and architecture that
built the local player. macOS exports contain an ad-hoc signed `.app` for
local testing. Web exports contain `index.html`, the player, and `scene.json`.
Unzip a web export and serve the folder over HTTP locally or HTTPS when hosted.
The exports run without the editor server.

`cargo test -p aurora-project -p aurora-scene` checks the shared data model and
player math. After building, `npm run test:editor` exercises editing, history,
prefabs, save/reopen, and launches both exported bundles.

## Engine verification and platform targets

See the [new-project authoring guide](docs/ENGINE_AUTHORING.md) for a complete
scene, asset, prefab, rendering and export workflow. See the
[engine comparison and verification roadmap](docs/ENGINE_COMPARATIVE_ROADMAP.md)
for the specific practices Aurora is adapting from established engines.

Use `./scripts/validate-engine.sh` to run the engine-first gate: formatting,
all-feature native lint and tests, WebAssembly checks, a fresh editor build,
and browser-driven authoring/export tests. Install Playwright Chromium and
Trunk before running the gate; on macOS the browser test uses Google Chrome.
Set `AURORA_HARDWARE=1` on a host with supported hardware WebGPU to exercise
hardware rendering rather than the default software-rendered browser tests.

The GitHub Actions workflow checks Rust formatting, all-feature native lint
and tests separately on macOS, Windows, and Linux, then checks the WASM target
and builds the editor UI. These compile/test jobs are not substitutes for
GPU driver, display, controller, or packaged-game QA on real target machines.

Aurora's priority is fast iteration, reproducible projects, and consistent
runtime behavior. Full hardware ray tracing, advanced animation/rigging,
large-world streaming, and general 3D rigid-body production workflows remain
separate engine milestones, not capabilities implied by the current editor.

## Other demos

```bash
cargo run -p playground      # free-roam particles / camera
cargo run -p platformer      # five campaign levels with checkpoints and replay verification
cargo run -p aurora_run      # earlier arcade vertical slice
cargo run -p triangle_demo   # M0 NDC triangle
cargo run -p mesh_demo       # lighting studio
cargo run -p platformer --bin physics_lab
cargo run -p skirmish        # free-play two-base RTS skirmish vs. the engine's SimpleAggroAi
```

The Physics Lab has a moving lift, a ramp seam, drop-through ledges, and a thin
wall. Aim the probe with the mouse, pause with **P**, advance one tick with
**N**, and record or replay with **F9** and **F10**. Press **F2** to edit and drag
geometry. **E** selects the next object, the arrow keys nudge it, and **Z**
or **Y** undo or redo the edit. **Enter** plays the edited
level from its checkpoint. Lab edits and recordings live in the session.

In the Lighting Studio, **Space** holds the camera, **I** compares ambient and
environment lighting, **S** toggles shadows, **K** toggles the sky, and
**[** / **]** adjust exposure. The 3D renderer supports embedded PNG base-color
textures on UV0 and a built-in studio light probe.

## Features

| System | Notes |
|--------|--------|
| wgpu sprites + multi-texture batching | ✅ |
| Camera2D pan/zoom | ✅ |
| Input (keys/mouse/scroll) | ✅ |
| Fixed timestep | ✅ |
| Semantic command traces + stable state hashing | ✅ foundation |
| Post-FX (bloom, vignette, chromatic) | ✅ |
| Texture atlases + `Animation` | ✅ |
| Audio beeps (rodio / Web Audio) | ✅ |
| AABB collision | ✅ |
| Particles | ✅ |
| WASM / Trunk scaffold | ✅ |
| Feature-gated 3D camera conventions | ✅ foundation |
| Menu flow + bitmap text UI | ✅ |
| Save/settings + audio mixer contracts | ✅ |
| Tile collisions/triggers + camera rig | ✅ |
| Diagnostics + asset loading queue | ✅ foundation |
| Deterministic cooldown ledger for gameplay abilities | ✅ |
| Feature-gated 3D mesh pipeline (depth-tested, single-light PBR) | ✅ core |
| RTS selection, formations, orders, navigation, fog | ✅ |
| RTS economy, two-resource production, supply, tech prerequisites, power graphs, control groups | ✅ |
| Attack-move, patrol, follow, queued waypoints | ✅ |
| Contextual specialist command cards, signature abilities, and comms inbox | ✅ |
| Combat damage classes, armor, elevation, and cover zones | ✅ |
| Structure lifecycle (health/build/power) and Engineer repairs | ✅ |
| Economy-aware Choir raids and data-driven campaign triggers | ✅ |
| Placement validation, tactical minimap, per-unit clip players | ✅ |
| Generated Engineer, Surveyor, and Choir action strips | ✅ |
| Full-roster hit reactions and persistent shutdown wrecks | ✅ |
| Authored weapon cadence, windups, moving bolts, impact lighting, and rate-limited combat audio | ✅ |
| Mission-specific generated environment plates + segmented navigation-matched bulkheads | ✅ |
| Combat framing assist + fog-safe off-screen threat chevrons | ✅ |
| Shared viewport HUD anchors, safe-area spacing, and DPR-stable lower command rail | ✅ |
| Last Light deterministic ambient mission bed using the engine sequencer | ✅ |
| Four persistent named-specialist doctrine/loadout pairs | ✅ |
| Relationship-gated Lumen Guardian/Witness protocols | ✅ |
| Meridian and Verdant alliance doctrine foundations | ✅ |
| Versioned campaign progress with v1 save migration | ✅ |
| Data-driven mission definitions + in-game mission select | ✅ 7-mission campaign |
| Generic `SimpleAggroAi` (target scoring, retreat, focus-fire, `NavGrid` pathing) | ✅ |
| Skirmish free-play mode (reuses RTS core, no campaign/art dependency) | ✅ |
| Swept kinematic physics (`physics2d`: solid/one-way/moving colliders, tunnel-proof) | ✅ |
| Character controller (coyote time, jump buffer/cut, apex hang, wall slide/jump) | ✅ |
| Camera look-ahead + existing rig deadzone/bounds/shake for action games | ✅ |
| Platformer demo exercising the full physics pack | ✅ |
| Juice kit: easings, tweens (tagged runner), scheduler, hit-stop, parallax | ✅ |
| Generic deterministic FSM helper for actors/UI flow | ✅ |
| Gamepad input (gilrs native + Web Gamepad, standard mapping, stick dead zone) | ✅ |
| Data-driven levels: JSON defs, fail-closed validation, per-level tuning | ✅ |
| CI playthrough bot proves the shipped platformer level beatable (6/6) | ✅ |
| Scene parent-follow hierarchy with cycle guards | ✅ |
| Last Light point-and-click campaign missions | ✅ 7-mission vertical slice |
| glTF 2.0 loader (GLB + embedded buffers, node transforms, PBR materials) | ✅ `3d` feature |
| Directional-light shadow maps (PCF, depth pass) + gradient sky w/ sun disk | ✅ `3d` feature |
| Shader hot reload (WGSL overrides from disk, validation-safe) | ✅ native |
| Vector font text rendering (ab_glyph atlas, layout, wrap, kerning) | ✅ |
| File audio playback (looping music + one-shot SFX via rodio) | ✅ native |
| Gamepad rumble/haptics (gilrs force feedback + Web `vibrationActuator`) | ✅ |
| Platformer level select + 3 shipped levels + checkpoint respawns | ✅ |
| Intent recorder + replay state-hash verification (tests + F9/F10) | ✅ |
| Level JSON hot-reload watch mode (`devtools::FileWatcher`) | ✅ native |
| Film grain post effect (`post_fx.film_grain`) | ✅ |
| Optional `hecs` ECS re-export (`ecs` feature) | ✅ |
| Platformer WASM/Trunk scaffold (web build) | ✅ |
| Agent control plane: loopback TCP server + web JS bridge (`agent` module) | ✅ |
| Game hooks: `agent_state()` + `on_agent_command()` with platformer actions | ✅ |
| MCP control tools: playtest lane, level validation, closed-loop agent drive | ✅ |
| Browser agent spec: Playwright drives the WASM build via `window.aurora*` | ✅ |
| Browser mouse/scroll injection, game-specific actions, and combat engagement state | ✅ |
| Platformer presentation: 2D light pass (lantern/crystals/checkpoints), aurora bands, edge-lit tiles, trails, confetti, death flash | ✅ |
| Persistent best times per level (`SaveStore`, native + localStorage) | ✅ |
| Procedural asset pack: animated character (run/jump/fall), flag, beveled tiles, ferry plating, clouds | ✅ |
| Feel physics: head-bonk corner correction, ledge-lip step-up, skid turnarounds, wall-jump buffering | ✅ |
| UI kit: bordered panels, HUD chips, level-select cards, win overlay with NEW BEST badge | ✅ |
| Pause menu (P/Esc: resume, retry, levels) + F3 debug overlay (fps, state, hash) | ✅ |
| Parameterized MCP scenario tool: agents author and run their own bounded plans | ✅ |
| Bot runs replay bit-identically on every shipped level + 600-mutation validator fuzz | ✅ |
| Walkers (stomp to kill) + spike hazards with respawn grace | ✅ |
| Ghost racing: your best run replays as a translucent rival | ✅ |
| Procedural ambient music (engine note sequencer, deterministic) | ✅ |
| 9-slice rounded panels + bitmap text shadows | ✅ |
| Sprite frustum culling + runtime atlas packing | ✅ |
| Speed-line post pass keyed off dash state | ✅ |
| Debug shape renderer (AABBs, rays, grid) | ✅ |
| Collision event stream (`physics_step_events`) | ✅ |
| Water zones + buoyancy physics | ✅ |
| Rate-based particle emitters (level-driven ambience) | ✅ |
| Level themes: per-level palettes (sky, terrain, accent) | ✅ |
| Power-ups: double jump + long dash | ✅ |
| CORE boss arena: 3-stomp fight, bot-verified | ✅ |
| Agent level-authoring loop (level-check --solve + MCP `aurora_level_author`) | ✅ |
| MCP evidence gallery (12 tools total) | ✅ |
| Live editor MCP: agents build, capture, play, save, and export the open project | ✅ |
| 3D point lights (16, up to 4 with shadows), exponential fog, per-scene environment | ✅ `3d` feature |
| Editor gameplay: rigid bodies, character controller, triggers, particles, in-game HUD | ✅ |
| Agent playtests: `playtest` holds inputs in the live level and reports the outcome | ✅ |
| Bot playtests with a completion report and heatmap | ✅ |
| Rules, enemies, health, checkpoints, saves, sound, touch controls | ✅ |
| Terrain, foliage, animated characters | ✅ |
| Temporal anti-aliasing, cascaded and point-light shadows, screen-space reflections and occlusion | ✅ `3d` feature |
| Raster shadows follow the view in large scenes | ✅ `3d` feature |
| Self-contained Aurora Editor app for macOS | ✅ |

## Library sketch

```rust
use aurora_engine::{run, Aabb, FrameCtx, Game, Sprite};

impl Game for MyGame {
    fn on_fixed_update(&mut self, ctx: &mut FrameCtx<'_>) {
        if self.player.intersects(self.coin) {
            ctx.audio.collect();
            self.score += 1;
        }
    }

    fn on_update(&mut self, ctx: &mut FrameCtx<'_>) {
        ctx.renderer.post_fx.bloom_intensity = 1.0;
        ctx.renderer.draw_sprite(self.tex, Sprite::new(...));
    }
}
```

## Browser

```bash
rustup target add wasm32-unknown-unknown
cargo install trunk
cd games/last-light && trunk serve
```

Automated browser evidence uses the actual Trunk output at 1280×720 under DPR
1 and 2:

```bash
npm ci
npx playwright install chromium
./scripts/build-web.sh
npm run test:browser
```

See [playtests/README.md](playtests/README.md) for checkpoints and assertions.

The engine preview bundles the platformer, Physics Lab, Lighting Studio, and
Last Light in one local site.

```bash
npm run preview:build
npm run test:engine-preview
```

The preview test opens the browser builds and records WASM transfer size,
first observed frame time, and frame p50/p95/p99. On macOS,
`AURORA_HARDWARE=1 npm run test:engine-preview` checks headed Chrome.
The telemetry includes CPU phases and GPU pass samples when the adapter
supports timestamp queries. A GPU sample is the last completed readback.
For the native bridge, set `AURORA_AGENT_PORT` and send a `diagnostics`
command. For headless tactical scale, run
`cargo test -p last_light crowded_corridor_orders -- --nocapture`.

## Local release gate

Aurora keeps a reproducible game-regression gate alongside the hosted
engine CI and `scripts/validate-engine.sh`. Run the native, feature-gated,
deterministic, and WASM checks for the existing gameplay fixtures with:

```bash
./scripts/validate-local.sh
```

Then build the browser deliverable and run its screenshot-based gameplay checks:

```bash
./scripts/build-web.sh
npm run test:browser
```

`./scripts/check-web-budget.sh` enforces the current 18 MiB WASM and 20 MiB
runtime-art budgets after the web build. The limits are deliberately visible: an
asset addition that exceeds either one needs a delivery decision, not a silent
download-size regression.

## MCP support for coding agents

Aurora gives agents a **closed-loop control plane** — the same surface a
human player has — so an agent can launch, play, observe, and verify the
engine end-to-end, not just read its source.

**Native (loopback TCP, opt-in):** launch any game with `AURORA_AGENT_PORT=<port>`
and it serves newline-delimited JSON on `127.0.0.1:<port>`:

```bash
AURORA_AGENT_PORT=7837 cargo run -p platformer
# then, from any client:
#   {"id":1,"cmd":"ping"}
#   {"id":2,"cmd":"inject_key","key":"Space","down":true}
#   {"id":3,"cmd":"state"}          -> position/velocity/hash/collected/...
#   {"id":4,"cmd":"screenshot","path":"/tmp/frame.png"}
#   {"id":5,"cmd":"game","action":"load_level","args":{"index":2}}
```

**Web (JS bridge):** the WASM build automatically exposes keyboard/gamepad
injection plus `window.auroraInjectMouseMove(x, y)`,
`window.auroraInjectMouseButton(button, down)`,
`window.auroraInjectScroll(delta)`, `window.auroraGame(action, argsJson)`, and
`window.auroraState()`. A browser agent (Playwright, bookmarklet, or MCP-web
client) can therefore drive the same pointer and game-action paths as native
tooling. Browser playtests hold synthetic transitions across rendered frames so
high-DPI and low-FPS runs preserve real pressed/held/released semantics.

**Games publish state and actions** by overriding `Game::agent_state()` and
`Game::on_agent_command()`; the platformer implements `reset`, `load_level`,
and `teleport` (dev tooling), while Last Light publishes controller/combat state
and a live-unit `engage_kind` action for deterministic visual playtests.

**MCP server** (`tools/aurora-mcp`, repo-scoped, allow-listed): existing
read-only tools plus the new control tools:

| Tool | What the agent can do |
|------|-----------------------|
| `aurora_playtest_platformer` | Run the bot-verified playthrough lane |
| `aurora_validate_level` | Validate level JSON via the `level-check` bin (fail-closed) |
| `aurora_agent_control` | Launch the platformer, drive it closed-loop (start level, move player), capture a screenshot, return the transcript |
| `aurora_run_validation` | The three canonical cargo lanes (`fast`/`test`/`web`) |
| `aurora_read_source` etc. | Bounded source slices, systems map, playtest contract |

Security boundaries: the TCP server binds loopback only and is opt-in via
env; the web bridge is scoped to one page; the MCP server exposes only
allow-listed cargo invocations and bounded timeouts — never arbitrary shell.
See [tools/aurora-mcp/README.md](tools/aurora-mcp/README.md).

## License

MIT OR Apache-2.0 · Repo: https://github.com/Sappgulf/aurora-engine
