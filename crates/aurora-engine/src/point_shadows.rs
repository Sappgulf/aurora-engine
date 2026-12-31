//! Cube shadow maps for the point lights nearest the view. A light's maps are
//! kept until the light or something it shines on changes.
use glam::{Mat4, Vec3};

/// Point lights that can cast shadows at once.
pub const MAX_SHADOWED_LIGHTS: usize = 4;
const SIZE: u32 = 512;
pub(crate) const NEAR: f32 = 0.05;

/// Cube faces in texture order, each as a view direction and up vector.
const FACES: [(Vec3, Vec3); 6] = [
    (Vec3::X, Vec3::Y),
    (Vec3::NEG_X, Vec3::Y),
    (Vec3::Y, Vec3::NEG_Z),
    (Vec3::NEG_Y, Vec3::Z),
    (Vec3::Z, Vec3::Y),
    (Vec3::NEG_Z, Vec3::Y),
];

/// Clip matrix of each face. Cube maps are left-handed.
pub(crate) fn face_matrices(position: Vec3, range: f32) -> [Mat4; 6] {
    let lens = Mat4::perspective_lh(
        std::f32::consts::FRAC_PI_2,
        1.0,
        NEAR,
        range.max(NEAR * 2.0),
    );
    FACES.map(|(forward, up)| lens * Mat4::look_to_lh(position, forward, up))
}

pub(crate) struct PointShadows {
    pub array: wgpu::TextureView,
    faces: Vec<wgpu::TextureView>,
    buffers: Vec<wgpu::Buffer>,
    bind_groups: Vec<wgpu::BindGroup>,
}

impl PointShadows {
    pub fn new(device: &wgpu::Device, light_layout: &wgpu::BindGroupLayout) -> Self {
        let count = MAX_SHADOWED_LIGHTS as u32 * 6;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Point shadow maps"),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: count,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let array = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("Point shadow cubes"),
            dimension: Some(wgpu::TextureViewDimension::CubeArray),
            ..Default::default()
        });
        let faces = (0..count)
            .map(|layer| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("Point shadow face"),
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: layer,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let buffers: Vec<_> = (0..count)
            .map(|_| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Point shadow matrix"),
                    size: std::mem::size_of::<Mat4>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })
            .collect();
        let bind_groups = buffers
            .iter()
            .map(|buffer| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Point shadow matrix"),
                    layout: light_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                })
            })
            .collect();
        Self {
            array,
            faces,
            buffers,
            bind_groups,
        }
    }

    /// Starts the depth pass for one face of one light.
    pub fn face<'e>(
        &self,
        queue: &wgpu::Queue,
        encoder: &'e mut wgpu::CommandEncoder,
        slot: usize,
        face: usize,
        matrix: Mat4,
    ) -> wgpu::RenderPass<'e> {
        let at = slot * 6 + face;
        queue.write_buffer(
            &self.buffers[at],
            0,
            bytemuck::bytes_of(&matrix.to_cols_array_2d()),
        );
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Point shadow"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.faces[at],
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_bind_group(0, &self.bind_groups[at], &[]);
        pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_direction_lands_on_the_face_a_cube_map_would_sample() {
        let light = Vec3::new(3.0, -2.0, 5.0);
        let matrices = face_matrices(light, 10.0);
        // Axis, and the directions of increasing u and v on that face.
        let expected = [
            (Vec3::X, Vec3::NEG_Z, Vec3::NEG_Y),
            (Vec3::NEG_X, Vec3::Z, Vec3::NEG_Y),
            (Vec3::Y, Vec3::X, Vec3::Z),
            (Vec3::NEG_Y, Vec3::X, Vec3::NEG_Z),
            (Vec3::Z, Vec3::X, Vec3::NEG_Y),
            (Vec3::NEG_Z, Vec3::NEG_X, Vec3::NEG_Y),
        ];
        for (matrix, (axis, u, v)) in matrices.into_iter().zip(expected) {
            let ndc = matrix.project_point3(light + (axis + u * 0.5 + v * 0.25) * 4.0);
            assert!(
                (ndc.x - 0.5).abs() < 1e-4 && (ndc.y + 0.25).abs() < 1e-4,
                "{axis}"
            );
            assert!((0.0..1.0).contains(&ndc.z));
        }
    }
}
