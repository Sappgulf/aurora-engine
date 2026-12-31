//! Portable triangle-BVH shadow visibility for the 3D forward pass.
//! Raster shadows remain available when a scene exceeds the traversal budget.

use glam::{Mat4, Vec3};
use std::collections::BTreeMap;

use crate::{Mesh3D, Mesh3DHandle};

const MAX_TRIANGLES: usize = 16_384;
const WIDTH: u32 = 1024;
const HEIGHT: u32 = 128;

pub(crate) struct RayShadows {
    texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    geometry: BTreeMap<usize, Vec<[Vec3; 3]>>,
    cached: Vec<(Mesh3DHandle, Mat4)>,
    node_count: usize,
}

impl RayShadows {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Ray shadow acceleration data"),
            size: wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        Self {
            texture,
            view,
            geometry: BTreeMap::new(),
            cached: Vec::new(),
            node_count: 0,
        }
    }

    pub(crate) fn insert(&mut self, handle: Mesh3DHandle, mesh: &Mesh3D) {
        if let Some(triangles) = local_triangles(mesh) {
            self.geometry.insert(handle.0, triangles);
        }
    }

    pub(crate) fn remove(&mut self, handle: Mesh3DHandle) {
        self.geometry.remove(&handle.0);
        self.cached.clear();
        self.node_count = 0;
    }

    pub(crate) fn update(
        &mut self,
        queue: &wgpu::Queue,
        instances: impl Iterator<Item = (Mesh3DHandle, Mat4)> + Clone,
    ) -> usize {
        // No per-frame allocation or transform copy for a static scene.
        if self.cached.iter().copied().eq(instances.clone()) {
            return self.node_count;
        }
        self.cached.clear();
        self.cached.extend(instances);
        self.node_count = 0;
        let count = self.cached.iter().try_fold(0usize, |total, (handle, _)| {
            let next = total.checked_add(self.geometry.get(&handle.0)?.len())?;
            (next <= MAX_TRIANGLES).then_some(next)
        });
        let Some(count) = count.filter(|&count| count > 0 && count <= MAX_TRIANGLES) else {
            return 0;
        };
        let mut triangles = Vec::with_capacity(count);
        for (handle, matrix) in &self.cached {
            for triangle in &self.geometry[&handle.0] {
                let points = triangle.map(|point| matrix.transform_point3(point));
                if !points.iter().all(|point| point.is_finite()) {
                    return 0; // Fall back for the whole scene, not missing casters.
                }
                triangles.push(Triangle::new(points));
            }
        }
        if triangles.is_empty() {
            return 0;
        }
        let (nodes, mut data) = pack(&mut triangles);
        let rows = data.len().div_ceil(WIDTH as usize);
        if rows > HEIGHT as usize {
            return 0;
        }
        data.resize(rows * WIDTH as usize, [0.0; 4]);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 16),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: WIDTH,
                height: rows as u32,
                depth_or_array_layers: 1,
            },
        );
        self.node_count = nodes;
        nodes
    }
}

/// Meshes the ray path cannot faithfully represent use the raster fallback.
fn local_triangles(mesh: &Mesh3D) -> Option<Vec<[Vec3; 3]>> {
    let faces = mesh.indices.chunks_exact(3);
    if !faces.remainder().is_empty() || faces.len() > MAX_TRIANGLES {
        return None;
    }
    faces
        .map(|face| {
            let vertex = |i: u32| {
                let p = mesh.vertices.get(i as usize)?.position;
                p.is_finite().then_some(p)
            };
            Some([vertex(face[0])?, vertex(face[1])?, vertex(face[2])?])
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Triangle {
    points: [Vec3; 3],
    center: Vec3,
    min: Vec3,
    max: Vec3,
}

impl Triangle {
    fn new(points: [Vec3; 3]) -> Self {
        let [a, b, c] = points;
        Self {
            points,
            center: (a + b + c) / 3.0,
            min: a.min(b).min(c),
            max: a.max(b).max(c),
        }
    }
}

fn pack(triangles: &mut [Triangle]) -> (usize, Vec<[f32; 4]>) {
    let mut data = Vec::new();
    branch(triangles, 0, &mut data);
    let nodes = data.len() / 3;
    for node in data.chunks_exact_mut(3) {
        if node[1][3] > 0.0 {
            node[2][0] = (nodes * 3) as f32 + node[2][0] * 3.0;
        }
    }
    for triangle in triangles {
        data.extend(triangle.points.map(|point| point.extend(0.0).to_array()));
    }
    (nodes, data)
}

fn branch(triangles: &mut [Triangle], first: usize, data: &mut Vec<[f32; 4]>) {
    let (min, max) = triangles.iter().fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(min, max), tri| (min.min(tri.min), max.max(tri.max)),
    );
    let start = data.len();
    data.extend([[0.0; 4]; 3]);
    let count = if triangles.len() <= 4 {
        triangles.len()
    } else {
        let span = max - min;
        let axis = if span.x >= span.y && span.x >= span.z {
            0
        } else if span.y >= span.z {
            1
        } else {
            2
        };
        let middle = triangles.len() / 2;
        triangles.select_nth_unstable_by(middle, |a, b| a.center[axis].total_cmp(&b.center[axis]));
        let (low, high) = triangles.split_at_mut(middle);
        branch(low, first, data);
        branch(high, first + middle, data);
        0
    };
    data[start] = min.extend((data.len() / 3) as f32).to_array();
    data[start + 1] = max.extend(count as f32).to_array();
    data[start + 2][0] = first as f32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_geometry_uses_fallback_instead_of_incomplete_shadows() {
        let mut mesh = Mesh3D::unit_plane();
        assert_eq!(local_triangles(&mesh).unwrap().len(), 2);
        mesh.indices.push(0);
        assert!(local_triangles(&mesh).is_none());
        mesh.indices.pop();
        mesh.indices[0] = u32::MAX;
        assert!(local_triangles(&mesh).is_none());
        mesh.indices[0] = 0;
        mesh.vertices[0].position = Vec3::splat(f32::NAN);
        assert!(local_triangles(&mesh).is_none());
        mesh.indices.resize((MAX_TRIANGLES + 1) * 3, 0);
        assert!(local_triangles(&mesh).is_none());
    }

    #[test]
    fn packed_nodes_cover_every_triangle_and_skip_subtrees() {
        let mut tris: Vec<_> = (0..11)
            .map(|i| {
                let p = Vec3::X * i as f32;
                Triangle::new([p, p + Vec3::Y, p + Vec3::Z])
            })
            .collect();
        let (nodes, packed) = pack(&mut tris);
        assert_eq!(packed[0][3] as usize, nodes);
        let mut seen = Vec::new();
        for node in packed[..nodes * 3].chunks_exact(3) {
            let count = node[1][3] as usize;
            if count != 0 {
                let start = node[2][0] as usize;
                seen.extend(
                    (start..start + count * 3)
                        .step_by(3)
                        .map(|i| packed[i][0] as u32),
                );
            }
        }
        seen.sort_unstable();
        assert_eq!(seen, (0..11).collect::<Vec<_>>());
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod gpu_test;
