//! Mesh and material data for Aurora's 3D renderer, plus GPU upload helpers.

use glam::{Vec2, Vec3};
use wgpu::util::DeviceExt;

use crate::renderer::GpuContext;
use crate::Color;

/// One interleaved vertex for a right-handed 3D mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshVertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub uv: Vec2,
}

/// Validated indexed triangle geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh3D {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshError {
    EmptyVertices,
    NonTriangleIndices,
    IndexOutOfBounds,
}

impl std::fmt::Display for MeshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyVertices => write!(f, "mesh has no vertices"),
            Self::NonTriangleIndices => write!(f, "mesh index count is not a multiple of three"),
            Self::IndexOutOfBounds => write!(f, "mesh index references a missing vertex"),
        }
    }
}

impl Mesh3D {
    pub fn new(vertices: Vec<MeshVertex>, indices: Vec<u32>) -> Result<Self, MeshError> {
        if vertices.is_empty() {
            return Err(MeshError::EmptyVertices);
        }
        if !indices.len().is_multiple_of(3) {
            return Err(MeshError::NonTriangleIndices);
        }
        if indices
            .iter()
            .any(|index| *index as usize >= vertices.len())
        {
            return Err(MeshError::IndexOutOfBounds);
        }
        Ok(Self { vertices, indices })
    }

    /// A unit plane useful as a mesh upload and material smoke fixture.
    pub fn unit_plane() -> Self {
        let normal = Vec3::Y;
        let vertices = vec![
            MeshVertex {
                position: Vec3::new(-0.5, 0.0, -0.5),
                normal,
                uv: Vec2::new(0.0, 0.0),
            },
            MeshVertex {
                position: Vec3::new(0.5, 0.0, -0.5),
                normal,
                uv: Vec2::new(1.0, 0.0),
            },
            MeshVertex {
                position: Vec3::new(0.5, 0.0, 0.5),
                normal,
                uv: Vec2::new(1.0, 1.0),
            },
            MeshVertex {
                position: Vec3::new(-0.5, 0.0, 0.5),
                normal,
                uv: Vec2::new(0.0, 1.0),
            },
        ];
        Self::new(vertices, vec![0, 2, 1, 0, 3, 2]).expect("unit plane indices are valid")
    }

    /// A unit cube (half-extent 0.5) with per-face normals and UVs.
    pub fn cube() -> Self {
        let h = 0.5;
        // Each face lists 4 corners in CCW order as seen from outside along
        // its normal, so the standard (0,1,2, 0,2,3) fan triangulates correctly.
        let faces: [(Vec3, [Vec3; 4]); 6] = [
            (
                Vec3::X,
                [
                    Vec3::new(h, -h, -h),
                    Vec3::new(h, h, -h),
                    Vec3::new(h, h, h),
                    Vec3::new(h, -h, h),
                ],
            ),
            (
                Vec3::NEG_X,
                [
                    Vec3::new(-h, -h, -h),
                    Vec3::new(-h, -h, h),
                    Vec3::new(-h, h, h),
                    Vec3::new(-h, h, -h),
                ],
            ),
            (
                Vec3::Y,
                [
                    Vec3::new(-h, h, -h),
                    Vec3::new(-h, h, h),
                    Vec3::new(h, h, h),
                    Vec3::new(h, h, -h),
                ],
            ),
            (
                Vec3::NEG_Y,
                [
                    Vec3::new(-h, -h, -h),
                    Vec3::new(h, -h, -h),
                    Vec3::new(h, -h, h),
                    Vec3::new(-h, -h, h),
                ],
            ),
            (
                Vec3::Z,
                [
                    Vec3::new(-h, -h, h),
                    Vec3::new(h, -h, h),
                    Vec3::new(h, h, h),
                    Vec3::new(-h, h, h),
                ],
            ),
            (
                Vec3::NEG_Z,
                [
                    Vec3::new(-h, -h, -h),
                    Vec3::new(-h, h, -h),
                    Vec3::new(h, h, -h),
                    Vec3::new(h, -h, -h),
                ],
            ),
        ];
        let uvs = [
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(0.0, 1.0),
        ];

        let mut vertices = Vec::with_capacity(24);
        let mut indices = Vec::with_capacity(36);
        for (normal, corners) in faces {
            let base = vertices.len() as u32;
            for (corner, uv) in corners.into_iter().zip(uvs) {
                vertices.push(MeshVertex {
                    position: corner,
                    normal,
                    uv,
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        Self::new(vertices, indices).expect("cube geometry is valid")
    }

    /// A UV sphere (radius 0.5) built from `segments` longitude slices and
    /// `rings` latitude bands.
    pub fn uv_sphere(segments: u32, rings: u32) -> Self {
        let segments = segments.max(3);
        let rings = rings.max(2);
        let radius = 0.5;

        let vertex_capacity = {
            let Some(vertex_count) = u64::from(segments + 1).checked_mul(u64::from(rings + 1))
            else {
                panic!("uv sphere segment/ring count overflows capacity");
            };
            usize::try_from(vertex_count).unwrap_or_else(|_| {
                panic!("uv sphere has too many vertices to fit on this platform")
            })
        };
        let mut vertices = Vec::with_capacity(vertex_capacity);
        for ring in 0..=rings {
            let v = ring as f32 / rings as f32;
            let theta = v * std::f32::consts::PI;
            let (sin_theta, cos_theta) = theta.sin_cos();
            for seg in 0..=segments {
                let u = seg as f32 / segments as f32;
                let phi = u * std::f32::consts::TAU;
                let (sin_phi, cos_phi) = phi.sin_cos();
                let normal = Vec3::new(sin_theta * cos_phi, cos_theta, sin_theta * sin_phi);
                vertices.push(MeshVertex {
                    position: normal * radius,
                    normal,
                    uv: Vec2::new(u, v),
                });
            }
        }

        let stride = segments + 1;
        let index_capacity = {
            let Some(indices) = u64::from(segments)
                .checked_mul(u64::from(rings))
                .and_then(|value| value.checked_mul(6))
            else {
                panic!("uv sphere index count overflows capacity");
            };
            usize::try_from(indices).unwrap_or_else(|_| {
                panic!("uv sphere has too many indices to fit on this platform")
            })
        };
        let mut indices = Vec::with_capacity(index_capacity);
        for ring in 0..rings {
            for seg in 0..segments {
                let a = ring * stride + seg;
                let b = a + stride;
                let c = a + 1;
                let d = b + 1;
                indices.extend_from_slice(&[a, c, b, c, d, b]);
            }
        }
        Self::new(vertices, indices).expect("uv sphere geometry is valid")
    }
}

/// GPU-safe (plain, `repr(C)`) mirror of [`MeshVertex`] used for buffer uploads.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuMeshVertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
}

impl From<MeshVertex> for GpuMeshVertex {
    fn from(vertex: MeshVertex) -> Self {
        Self {
            position: vertex.position.into(),
            normal: vertex.normal.into(),
            uv: vertex.uv.into(),
        }
    }
}

impl GpuMeshVertex {
    const ATTRIBS: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x3,
        2 => Float32x2,
    ];

    pub(crate) fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBS,
        }
    }
}

/// A [`Mesh3D`] uploaded to GPU vertex/index buffers, ready to draw.
pub struct GpuMesh {
    pub(crate) vertex_buffer: wgpu::Buffer,
    pub(crate) index_buffer: wgpu::Buffer,
    pub(crate) index_count: u32,
    pub(crate) bounds: Option<crate::visibility::MeshBounds>,
    /// Counts vertex updates, so shadow caches notice them.
    pub(crate) version: u32,
}

impl GpuMesh {
    /// Uploads validated CPU mesh data to the GPU. Call once per unique mesh
    /// (e.g. from `Game::on_start`), then reuse the returned handle to draw
    /// many transformed instances per frame.
    pub fn upload(gpu: &GpuContext<'_>, mesh: &Mesh3D) -> Self {
        let gpu_vertices: Vec<GpuMeshVertex> = mesh
            .vertices
            .iter()
            .copied()
            .map(GpuMeshVertex::from)
            .collect();
        let vertex_buffer = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Mesh3D VB"),
                contents: bytemuck::cast_slice(&gpu_vertices),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            });
        let index_buffer = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Mesh3D IB"),
                contents: bytemuck::cast_slice(&mesh.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
        Self {
            vertex_buffer,
            index_buffer,
            bounds: crate::visibility::MeshBounds::from_positions(
                mesh.vertices.iter().map(|v| v.position),
            ),
            index_count: u32::try_from(mesh.indices.len())
                .unwrap_or_else(|_| panic!("mesh index count exceeds u32: {}", mesh.indices.len())),
            version: 0,
        }
    }

    /// Replaces the vertices of a mesh that keeps its triangles.
    pub(crate) fn update(&mut self, queue: &wgpu::Queue, vertices: &[MeshVertex]) {
        let packed: Vec<GpuMeshVertex> =
            vertices.iter().copied().map(GpuMeshVertex::from).collect();
        let bytes: &[u8] = bytemuck::cast_slice(&packed);
        if bytes.len() as u64 != self.vertex_buffer.size() {
            log::warn!("mesh update ignored: the vertex count changed");
            return;
        }
        queue.write_buffer(&self.vertex_buffer, 0, bytes);
        self.bounds =
            crate::visibility::MeshBounds::from_positions(vertices.iter().map(|v| v.position));
    }

    pub(crate) fn layout() -> wgpu::VertexBufferLayout<'static> {
        GpuMeshVertex::layout()
    }
}

/// PBR-ready material values independent of any texture or GPU backend.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material3D {
    pub base_color: Color,
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: Color,
}

impl Default for Material3D {
    fn default() -> Self {
        Self {
            base_color: Color::WHITE,
            metallic: 0.0,
            roughness: 0.7,
            emissive: Color::BLACK,
        }
    }
}

impl Material3D {
    pub fn sanitized(mut self) -> Self {
        self.metallic = self.metallic.clamp(0.0, 1.0);
        self.roughness = self.roughness.clamp(0.04, 1.0);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procedural_winding_agrees_with_vertex_normals() {
        for mesh in [
            Mesh3D::unit_plane(),
            Mesh3D::cube(),
            Mesh3D::uv_sphere(8, 4),
        ] {
            for face in mesh.indices.chunks_exact(3) {
                let a = mesh.vertices[face[0] as usize];
                let b = mesh.vertices[face[1] as usize];
                let c = mesh.vertices[face[2] as usize];
                let n = (b.position - a.position).cross(c.position - a.position);
                // Sphere poles contain zero-area triangles.
                assert!(n.length() < 1e-6 || n.dot(a.normal + b.normal + c.normal) > 0.);
            }
        }
    }
    #[test]
    fn mesh_rejects_invalid_triangle_indices() {
        let vertex = MeshVertex {
            position: Vec3::ZERO,
            normal: Vec3::Y,
            uv: Vec2::ZERO,
        };
        assert_eq!(
            Mesh3D::new(vec![vertex], vec![0, 1, 0]),
            Err(MeshError::IndexOutOfBounds)
        );
        assert_eq!(
            Mesh3D::new(vec![vertex], vec![0, 0]),
            Err(MeshError::NonTriangleIndices)
        );
    }

    #[test]
    fn cube_has_valid_closed_geometry() {
        let cube = Mesh3D::cube();
        assert_eq!(cube.vertices.len(), 24);
        assert_eq!(cube.indices.len(), 36);
    }

    #[test]
    fn uv_sphere_has_valid_geometry() {
        let sphere = Mesh3D::uv_sphere(8, 4);
        assert_eq!(sphere.vertices.len(), 9 * 5);
        assert_eq!(sphere.indices.len(), 8 * 4 * 6);
        // Every triangle stays within the generated vertex range (Mesh3D::new
        // already asserts this, but pin the doubled-vertex-per-seam count too).
        assert!(sphere
            .indices
            .iter()
            .all(|i| (*i as usize) < sphere.vertices.len()));
    }

    #[test]
    fn material_clamps_pbr_ranges() {
        let material = Material3D {
            metallic: 2.0,
            roughness: 0.0,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(material.metallic, 1.0);
        assert_eq!(material.roughness, 0.04);
    }
}
