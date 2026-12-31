# Aurora: accuracy, speed, visual quality

**Engineering comparison, not a claim of parity.** Aurora is a smaller Rust
engine built around wgpu, native applications and standalone WebGPU exports.
Its opportunity is a short route from authored scene to deployable project,
with understandable costs and verifiable behavior across those targets. Unreal
and Godot are much broader, mature ecosystems; the following is a roadmap of
specific practices to adapt, not a feature-count contest.

## What the established engines do well

| Domain | Established practice | Aurora opportunity and acceptance test |
| --- | --- | --- |
| Image stability | Unreal separates spatial and temporal antialiasing/reconstruction; Godot exposes screen-space AA, MSAA and rendering scale controls. | Start with portable single-frame edge AA, mip filtering and explicit scene scale. Compare the same camera/render dimensions with AA on/off using actual pixels and frame statistics. Temporal reconstruction needs motion vectors, jitter history and disocclusion validation before it can be claimed. |
| Detailed scenes | Unreal Nanite manages geometry detail dynamically; Godot frustum/occlusion culling, LOD and MultiMesh address visibility and instance overhead. | Preserve conservative culling; cache unchanged shadow/caster data; next add instancing and screen-error LOD with off-camera shadow correctness. Demonstrate reduced draws/uploads against the same reference scene, not a lower-quality substitute. |
| Lighting | Unreal Lumen combines multiple tracing strategies for dynamic indirect light and reflections; its performance guide makes cache invalidation and quality budgets explicit. | Aurora has directional raster/triangle ray shadows and a simple material/lighting model. Improve material maps, color-space correctness and shadow stability first. Introduce punctual lights, reflection/environment probes and indirect-light techniques as separate measured milestones. No Lumen-equivalent claim. |
| Physics | Unreal substeps simulation under variable frame time; Godot decouples rendering and fixed physics ticks via interpolation. | Keep fixed simulation steps deterministic; add 3D static queries, validated shape casts and precise triangle picking. Next: interpolation/teleport contract and dynamic rigid-body integration with fixed replay, contact/stack and tunneling tests. An AABB index is not a rigid-body solver. |
| Authoring | Godot's scene/resource ownership, instance workflow and property Inspector, alongside Unreal's profiling/configuration workflows, make complex projects tractable. | Use reusable scene/prefab sources, stable asset identity, reversible duplicate/edit operations, snapping and measured on-demand profiler UI. Keep native and browser exports derived from the same authored document and validate each from a clean project. |

### Primary references

- [Unreal — antialiasing and upscaling](https://dev.epicgames.com/documentation/unreal-engine/anti-aliasing-and-upscaling-in-unreal-engine)
- [Unreal — Nanite virtualized geometry](https://dev.epicgames.com/documentation/en-us/unreal-engine/nanite-virtualized-geometry-in-unreal-engine)
- [Unreal — Lumen global illumination and reflections](https://dev.epicgames.com/documentation/unreal-engine/lumen-global-illumination-and-reflections-in-unreal-engine)
- [Unreal — Lumen performance guide](https://dev.epicgames.com/documentation/unreal-engine/lumen-performance-guide-for-unreal-engine)
- [Unreal — physics sub-stepping](https://dev.epicgames.com/documentation/unreal-engine/physics-substepping-in-unreal-engine)
- [Unreal — performance profiling and configuration](https://dev.epicgames.com/documentation/unreal-engine/introduction-to-performance-profiling-and-configuration-in-unreal-engine)
- [Godot — resolution scaling](https://docs.godotengine.org/en/stable/tutorials/3d/resolution_scaling.html)
- [Godot — optimizing 3D performance](https://docs.godotengine.org/en/stable/tutorials/performance/optimizing_3d_performance.html)
- [Godot — physics interpolation](https://docs.godotengine.org/en/stable/tutorials/physics/interpolation/physics_interpolation_introduction.html)
- [Godot — nodes and scene instances](https://docs.godotengine.org/en/stable/tutorials/scripting/nodes_and_scene_instances.html)
- [Godot — editor Inspector](https://docs.godotengine.org/en/stable/classes/class_editorinspector.html)

## What “better” must mean in a repeatable experiment

1. **Accurate:** same authored scene and project semantics in editor, native and web;
   deterministic nearest-hit tie resolution; invalid input fails closed; CPU
   geometry tests and GPU pixel/readback tests cover boundary cases. Publish
   supported geometry and unsupported simulation features explicitly.
2. **Fast:** measure p50/p95/p99 frame time, separate CPU and completed GPU samples,
   rendered size, draw calls and changed asset/caster uploads. 60 FPS requires a
   16.67 ms frame budget *and* acceptable high-percentile consistency. Do not
   compare measurements from different scenes, refresh rates, render modes or
   background workloads as if they were the same benchmark.
3. **Beautiful:** actual reference frames showing edges, materials, shadows,
   depth/contact and motion. Use original assets, neutral editor colors and
   intentional lighting. Avoid claiming photorealism from an isolated stylized
   sample or a high resolution alone.
4. **Usable:** exercise authoring from a new project, linked assets, undo/reopen,
   native and standalone web export. Test keyboard, mouse, wide and narrow
   layouts; keep existing drafts safe. No button without an actual workflow.
5. **Portable:** Linux/Windows/macOS compile and local export contracts, WebGPU
   build plus real GPU/browser smoke tests; signing, native launch and physical
   GPU coverage are separate gates.

## Next engine milestones

- Short-term quality: stable spatial AA, color-correct texture mips, shadow and
  uniform caching, 3D queries, scene editing precision, opt-in live profiling.
- Next: GPU instanced draws, material texture channels (normal, roughness,
  metalness), light/environment probes, camera and object interpolation,
  triangle acceleration structures for high-detail meshes, scene/physics
  authoring components, project templates.
- Later: animated glTF/rigs, a tested 3D dynamic rigid-body backend with joints
  and continuous collision, streaming/LOD and spatial occlusion, temporal image
  reconstruction with history validation, broader lighting, audio bus/plugin
  authoring and import-cache automation. Each becomes a scoped project with
  independent reference scenes and quality budgets before shipping.

Aurora's static 3D query API already exposes contiguous segment and swept-box
casts, masks/sensors, sorted overlaps, stable IDs, query counters and exact
triangle/segment barycentrics. In the 8,192-collider deterministic fixture,
local overlap and cast each visited 23 BVH nodes and tested four colliders;
512 mixed random queries matched exhaustive scans. This is a structural work
reduction on that fixture, not a universal speed multiplier or dynamic physics.

## Latest local verification (Dec 30, 2026)

On the Apple M1 Metal adapter, a separate three-instance textured fixture
rendered on a real 3840×2160 WebGPU surface with spatial AA enabled. Thirty-six
observed frame-interval samples in each quality setting yielded:

| Setting | Internal resolution | Median | p95 |
| --- | ---: | ---: | ---: |
| Portable triangle ray shadow | 3840×2160 | 15.9 ms | 133.6 ms |
| Cached raster shadows | 3840×2160 | 18.8 ms | 125.6 ms |
| Cached raster shadows, 50% scale | 1920×1080 | 16.1 ms | 125.6 ms |

The unchanged raster fixture verified both a shadow cache hit (zero shadow
redraws) and zero unchanged object-uniform uploads. Ray mode was explicitly
active, not a silent raster fallback. Median improved compared with the
previous run, but high-percentile intervals remain variable; this is a
capability and work-elimination check, **not** proof of sustained 60 FPS or
performance parity with different engines. Frame intervals include OS/browser
scheduling and do not equal GPU-only times. Use the editor profiler and
controlled representative scenes to continue isolating stalls.

Workspace: 537 normal tests passed; four optional/manual cases skipped by
default, including separately completed Metal shadow, spatial AA and texture
readback tests. Native and WASM strict lint and WASM check passed; seven actual
hardware editor journeys passed, including standalone WebGPU exports, signed
Mac app launch, exact imported-mesh selection, transforms/snap/duplicate/undo,
responsive controls and the opt-in profiler. Hosted cross-platform CI is
configured but GitHub reported a billing lock before jobs received runners;
Windows/Linux physical launch and GPU verification remain outstanding.

A separate captured Signal Station editor session used the default raster +
spatial AA path at 1014×678 internal resolution on Apple Metal: 120 observed
frames, median 16.60 ms, p95 18.00 ms, 60 frames over 16.67 ms, 41 mesh draws,
zero unchanged object uniform uploads and a reused shadow map. The last
reported CPU submit was 0.10 ms and the mesh GPU pass 1.92 ms. These are
observed measurements at the stated viewport size, not a 4K showcase claim.
