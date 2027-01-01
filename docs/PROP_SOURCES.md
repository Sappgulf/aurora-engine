# Prop library sources

## Aurora originals

The Stylized assemblies are defined in `tools/aurora-editor/ui/src/props.mjs`.
The Workshop models and procedural finishes are original to Aurora. Run
`node scripts/workshop-models.mjs` to regenerate their self-contained GLBs.
The profiles are in centimeters and the exports use meters. The lantern
has an emissive shade. Add a point light if it needs to illuminate a room.
The clock and other objects are static props.

## Realistic

These [Poly Haven assets are CC0](https://polyhaven.com/license). Each
linked source supplies the original glTF, mesh buffer and 1K texture maps.
The local GLBs pack those buffers and maps together, sharing duplicate
image data. None of the library thumbnails are Poly Haven website renders.

| Aurora name | Source |
| --- | --- |
| Portable generator | [portable_generator](https://polyhaven.com/a/portable_generator) |
| Lounge chair | [mid_century_lounge_chair](https://polyhaven.com/a/mid_century_lounge_chair) |
| Film camera | [Camera_01](https://polyhaven.com/a/Camera_01) |
| Wooden crate | [wooden_crate_01](https://polyhaven.com/a/wooden_crate_01) |
| Tree stump | [tree_stump_01](https://polyhaven.com/a/tree_stump_01) |
| Boulder | [boulder_01](https://polyhaven.com/a/boulder_01) |
| Steel drum | [Barrel_01](https://polyhaven.com/a/Barrel_01) |
| Red apple | [food_apple_01](https://polyhaven.com/a/food_apple_01) |

## Capturing previews

With a built editor and its local server running, run
`node scripts/render-props.mjs` on a WebGPU-capable machine. An optional
path prefix such as `workshop` limits the capture to one collection.
Rebuild the UI after updating the JPEGs in `tools/aurora-editor/ui/public/`.
