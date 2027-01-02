# Aurora: author and ship a fresh project

Aurora is an engine toolkit plus a local scene editor, not a fully featured
visual game-programming environment. This guide uses engine workflows rather
than any gameplay demo.

## 1. Start the editor

Install Rust, the `wasm32-unknown-unknown` target, Trunk and Node.js 22 or newer.
Then from the repository root:

```sh
npm ci
rustup target add wasm32-unknown-unknown
npm run editor:build
npm run editor
```

Open `http://127.0.0.1:43128/` with a supported WebGPU browser. The server is
loopback-only. Keep the exported archives separate from the editor's own build
folder.

## 2. Author a scene

1. Create a project, then create or rename a scene. Set it as the startup scene
   if it should be the first thing the exported player opens.
2. Add a camera, light and objects. Set transforms through the inspector or
   use W/E/R for move/rotate/scale, F to frame a selection, right-drag for
   orbit and scroll for zoom.
3. Import a static GLB or select a `.gltf` together with its local buffer and
   image sidecars. Check its appearance and coordinate scale. File format
   support is a subset: static triangles, node transforms, base color and
   supported material factors. Skinning, skeletal animation, advanced PBR map
   import and compressed mesh extensions remain separate goals.
4. Save a subtree as a prefab source. Instantiate it in another scene. Edit
   the source to update the linked instances; use Make unique if one instance
   needs separate authored geometry. Prefab source nesting is not supported.
5. Undo and redo changes as needed, then save a portable `.aurora.json` project
   file. The preview also autosaves locally; keeping a portable copy protects
   against browser storage cleanup. For an isolated sample without touching your saved
   workspace, choose Project → Preview Signal Station. The showcase tab never
   reads or writes the main editor autosave.
6. Play the current scene to inspect runtime behavior. It does not write that
   session's changes back into the authored project.

The editor's Hierarchy search filters scene objects; the Inspector identifies
the selected object. Use the viewport focus/restore button for uninterrupted
scene work. Narrow layouts provide dedicated Hierarchy/Inspector/Library
panels rather than crowding the viewport. The scene editor supports undoable
subtree duplication and precise transform snapping; imported models can be
selected by their actual mesh triangles rather than their bounding box. In Assets, a model's direct-use count
shows its scene and prefab owners; select an owner to jump to it. Reimport
replaces its geometry/material while preserving the asset ID, and Undo restores
the previous version. Remove is disabled while direct uses remain.

The refreshed Signal Station is a real authored model showcase (parabolic
reflector, machined mount, pad, crate and cabinet), not a generated background
image. Its deterministic source generator is
`tools/aurora-editor/player/signal-station.generate.py`.

### Place a built-in prop

Open **Library → Assets → Prop library** and choose a style. The previews
are captured in the Aurora player. Search by name or keyword and press
Enter to place the only matching result. Press Down Arrow from the search
field to focus the first available result. The library remembers the last
style while the editor is open.

- **Workshop** contains original textured models, including a brass-trimmed
  clock and a ribbon microphone.
- **Realistic** contains eight [CC0 models from Poly Haven](PROP_SOURCES.md).
- **Stylized** contains editable assemblies. Use the category menu to filter
  by setting or find sets.

Workshop and Realistic models load from the installed library. First and
repeat placements look for a free spot near the view center. Repeat
placements share identical embedded data. Each imported model is a single
object. Save and export include its mesh and textures. The project budget is
27 MiB of encoded model and sound data, so use instances for repeated props.

#### Stylized groups and sets

**Sets** places a furnished area in one action. Each prop is an editable
subgroup and one Undo removes the entire set. A search for a prop also finds
sets containing it. The library checks the object limit before placement.

The editor selects the new group. Press **F** to frame it, expand the group to edit
individual meshes, or use **Prefabs → Save selection** to reuse your changes.
One Undo removes the entire placement. The harbor lamp includes a point light.

Scene placement uses the current view center on the Y = 0 plane. In a prefab
the parts are grouped under its root in local space. Placement checks nearby
object origins only. Inspect clearance around large meshes and uneven terrain.

### Build outdoor scenes

Open **Add object → World** for terrain presets, including Willow River,
Cascade Gorge, Coastal Dunes, Granite Tarn, Flooded Quarry, Salt Marsh and
Limestone Terraces. Presets place editable terrain, paint and scatter together. River silt and basalt are available in the Paint brush.

Use **River section** for a rectangular current. On a horizontal plane, the
flow carries swimmers and floating props toward local −Z. Rotate the section
around Y to turn the current, or place another section to extend the channel.
The current slows along the sides. Add a solid riverbed or terrain beneath it.

**Waterfall** places an animated sheet and an editable catch pool. Rotate the
group so the sheet’s local −Z points downhill. Select **Falling sheet** and set
**Waterfall strength (%)** in its Mesh inspector. At 100% the standard flow
pushes swimmers and dynamic bodies. Set it to 0% to keep the moving sheet and
disable its force, automatic spray, and pool disturbance. The field accepts up
to 300%. Older projects default to 100% and retain any separate emitters.

Mist and droplets originate at the foot of the transformed sheet. Nearby level
water picks up spreading foam and ripples from up to eight of the closest falls.
Hold Space or **Rise** to paddle up. Prop buoyancy scales with the submerged
fraction of the collider bounds.

### Write in-game messages

Use **Add object → Message zone** to create a one-time instruction that appears
when the player walks through the volume. Edit the rule's **Text** field.
On a trigger, use **Message** to tell the player what happened or what to
do next. A goal that ends the game shows its message on the finish screen.
Longer notifications stay on screen longer. Titles, messages and score
readouts wrap and use a contrasting background in the player and exports.
Long words can wrap at character boundaries. The HUD includes common Western
European accents and typographic punctuation.

In the editor, **Library → Playtest → On-screen messages** retains the last
24 observed messages and the finish text for the latest run. **Save messages**
downloads the scene, elapsed time, and text as JSON. The transcript stays
in the editor session and is not included in the project or exports.

### Inspect a character

In Lost Beacon select Explorer, then expand Animation. Choose a source clip
and drag **Clip time**, step by 1/30 second, or press **Play clip**. Playback
stops on the final pose. **Exit clip preview** restores the model. Previewing
doesn't write a project revision or run physics. The source clock ignores
gameplay speed so the same pose is easy to compare across actors.

Use the four clip menus for gameplay. With automatic matching Aurora looks
for a run above 3.2 m/s. A manually assigned walk keeps playing at higher
speeds until you explicitly choose a run. **Fade** controls the transition
in seconds from 0 (cut) to 2. This is a timed crossfade at a threshold.
Walking and running carry cycle phase across the switch. For best results,
author the two cycles with the same foot contacting the ground at time zero.
Use distinct clip names up to 80 characters for assignments. Preview uses
the clip index so duplicate names can still be inspected individually.

## 3. Set a rendering budget

The player checks each point light's range against the camera view before
selecting the nearest 16 candidates. A light just outside the view can still
illuminate a visible surface. The Profiler reports inactive and off-screen
lights separately and flags frames that exceeded the limit. Move lights
apart or reduce their range if the same view repeatedly hits the limit.

Pose counts in the profiler cover the entire capture. A paused pose can reuse
its uploaded meshes as the camera moves. Seeking, blending or replacing the
model causes fresh skinning when its local pose or model source changes.
These are counts of characters, independent of mesh part count.


Ray shadows are an optional GPU triangle visibility pass, not a hardware RTX
pipeline or full path tracer. If the supported scene limits are exceeded it
falls back to raster shadow maps. The scene's render scale is independent of
output viewport dimensions. Start at 100%, then compare lower scale at the
same camera position. A 3840×2160 target at 50% scale shades 1920×1080, or
one quarter as many scene pixels. Spatial AA is a single-frame contrast-aware
edge filter; enable or disable it independently from other post effects. 3D
model textures use color-correct mips to reduce distant texture aliasing.
High resolution support doesn't guarantee a particular frame rate.

Use the runtime's diagnostics to compare mesh draw calls, culled meshes, shadow
draw calls, render dimensions and GPU pass timings where the adapter supports
them. Culling is conservative: camera-hidden objects may still cast shadows.
Record device, render dimensions, scene complexity, frame-time percentiles and
ray/raster mode together rather than comparing bare FPS numbers. The on-demand Profiler captures up to
120 fresh observed frames, dropping the initial warm-up. It shows median and
p95 frame interval, over-budget frames, internal render resolution, CPU submit,
mesh draws, culling, shadow-cache and upload counters. Where timestamp queries
are supported, the renderer samples every twelfth submitted frame when its
single readback slot is free. The asynchronous result carries the application
frame ID from submission. The capture joins it to an observed originating
CPU frame, counts each sample once, excludes contradictory or unobserved
readbacks, and shows the number of available samples and median/p95 per pass.
The JSON report contains producer/arrival frame IDs, queue state, matched CPU
and GPU timing records, and explicit unavailable values. Sparse/missing data
is not treated as zero and does not support a precise throughput claim.
Capture ends or stops when hidden; the idle editing viewport does not render
continuously.

### Author a playable cinematic opening

Add a playable character and at least one **Camera track** cue, then click the
scene header, enable **Play camera track first**, and set an intro duration
between 0.1 and 60 seconds that contains the cue sequence. Native and WebGPU
players share the same document setting. The camera blends follow the authored
track while game physics, timer rules and movement remain at the beginning.
Use Enter, Y/Triangle on a gamepad, or **Skip intro** to hand control to the
player. Inputs held through the handoff must be released before they become
gameplay controls. Restart replays the opening, pause holds the intro clock,
continuing saved progress or watching a bot's controls begins with gameplay,
and reduced motion bypasses it. Editing or undoing the setting is reversible;
disable it before deleting the last camera cue or playable character.

Agents can set camera `shot: {at, blend}` through object creation/update, use
`set_intro` with a duration or null, and explicitly use `skip_intro` (or
`playtest` with `skip_intro: true`) before scripted inputs. Do not silently
consume a cinematics skip as an action.

## 4. Program reusable runtime behavior

Rust games link `aurora-engine` and implement its `Game` trait. See the existing
small triangle or mesh demos as reference for the public API. Use the shared
fixed-step timing and input APIs for deterministic gameplay. For static 2D
collision queries, `physics_query::CollisionIndex2D` provides layered point,
continuous box and overlap queries with query statistics; it does not replace
the existing platformer character controller or simulate dynamic rigid bodies.
The module's compile-checked documentation shows a swept-box example.
`physics3d::CollisionIndex3D` extends that workflow to static 3D AABBs, and
`physics3d::cast_triangle` supports exact double-sided triangle/segment
picking. The index remains caller-managed and is rebuilt when its snapshot
changes; it is not a rigid-body simulator.

## 5. Export and verify independently

- **Native** builds for the operating system/architecture of the built local
  player. macOS uses an ad-hoc signed `.app` for local testing; Windows uses a
  standalone `.exe` and project file; Linux uses a native executable and project
  file. Distribution signing/notarization and Windows SmartScreen reputation
  are separate work.
- **Web** contains the WebGPU player and project scene. Unzip into a clean
  directory and serve it on localhost HTTP or a hosted HTTPS origin. It does
  not depend on the running editor service.

Test exports from a new directory and verify the startup scene, not only the
currently visible scene. Use `scripts/validate-engine.sh` for the local
engine-first release gate. The CI workflow adds native compile/tests on
Windows, macOS and Linux plus browser-target and editor UI compilation.
Actual gameplay, native window and GPU behavior on each target still requires
real hardware/driver testing.

Transform inspector inputs are serialized by the viewport's own acknowledgement.
Rapid edits to different axes retain each acknowledged value (including linked
scale); an edit queued against a replaced scene, different selection, rejected
write or unrelated document revision is cancelled rather than writing to the
wrong object. Each accepted axis remains independently undoable.
