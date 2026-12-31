//! Temporal anti-aliasing and wide bloom for the finished 3D image.
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2};
use winit::dpi::PhysicalSize;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Frames after which an unchanged picture stops improving visibly.
pub(crate) const SETTLE_FRAMES: u32 = 32;
const BLOOM_LEVELS: usize = 6;

/// Sub-pixel camera offset in clip space, from a Halton sequence.
pub(crate) fn jitter(frame: u64, size: PhysicalSize<u32>) -> Vec2 {
    let radical = |mut index: u64, base: u64| {
        let (mut value, mut share) = (0.0_f32, 1.0_f32);
        while index > 0 {
            share /= base as f32;
            value += share * (index % base) as f32;
            index /= base;
        }
        value
    };
    let index = frame % 16 + 1;
    let pixels = Vec2::new(radical(index, 2), radical(index, 3)) - 0.5;
    pixels * 2.0 / Vec2::new(size.width.max(1) as f32, size.height.max(1) as f32)
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Resolve {
    inv_view_proj: [[f32; 4]; 4],
    current: [[f32; 4]; 4],
    previous: [[f32; 4]; 4],
    params: [f32; 4],
}

struct Targets {
    size: (u32, u32),
    history: [wgpu::Texture; 2],
    history_views: [wgpu::TextureView; 2],
    scene: wgpu::BindGroup,
    /// Reads the other history texture.
    resolve: [wgpu::BindGroup; 2],
    levels: Vec<wgpu::TextureView>,
    /// Reads the bloom level with the same index.
    sources: Vec<wgpu::BindGroup>,
}

pub(crate) struct Cinema {
    source_layout: wgpu::BindGroupLayout,
    resolve_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform: wgpu::Buffer,
    resolve: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    targets: Targets,
    /// View of the previous resolved frame, once there is one.
    previous: Option<Mat4>,
    latest: usize,
}

fn float_texture(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn target(device: &wgpu::Device, label: &str, size: (u32, u32)) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

impl Cinema {
    pub fn new(
        device: &wgpu::Device,
        scene: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        size: (u32, u32),
    ) -> Self {
        let source_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Cinema source"),
            entries: &[
                float_texture(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let resolve_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Cinema resolve"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                float_texture(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Cinema shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/cinema.wgsl").into()),
        });
        let pipeline = |entry: &str, layouts: &[&wgpu::BindGroupLayout], blend| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(entry),
                bind_group_layouts: layouts,
                push_constant_ranges: &[],
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FORMAT,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        let resolve = pipeline("fs_resolve", &[&source_layout, &resolve_layout], None);
        let down = pipeline("fs_down", &[&source_layout], None);
        let up = pipeline(
            "fs_up",
            &[&source_layout],
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Cinema uniform"),
            size: std::mem::size_of::<Resolve>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Cinema sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let targets = Self::targets(
            device,
            &source_layout,
            &resolve_layout,
            &sampler,
            &uniform,
            scene,
            depth,
            size,
        );
        Self {
            source_layout,
            resolve_layout,
            sampler,
            uniform,
            resolve,
            down,
            up,
            targets,
            previous: None,
            latest: 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn targets(
        device: &wgpu::Device,
        source_layout: &wgpu::BindGroupLayout,
        resolve_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        uniform: &wgpu::Buffer,
        scene: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        size: (u32, u32),
    ) -> Targets {
        let source = |view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Cinema source"),
                layout: source_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };
        let history = [(); 2].map(|()| target(device, "Resolved frame", size));
        let history_views = std::array::from_fn(|at| history[at].create_view(&Default::default()));
        let resolve = std::array::from_fn(|at| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Cinema resolve"),
                layout: resolve_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&history_views[1 - at]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(depth),
                    },
                ],
            })
        });
        let levels: Vec<_> = (1..=BLOOM_LEVELS)
            .map(|level| {
                target(device, "Bloom", (size.0 >> level, size.1 >> level))
                    .create_view(&Default::default())
            })
            .collect();
        let sources = levels.iter().map(source).collect();
        Targets {
            size,
            history,
            history_views,
            scene: source(scene),
            resolve,
            levels,
            sources,
        }
    }

    pub fn resize(
        &mut self,
        device: &wgpu::Device,
        scene: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        size: (u32, u32),
    ) {
        self.targets = Self::targets(
            device,
            &self.source_layout,
            &self.resolve_layout,
            &self.sampler,
            &self.uniform,
            scene,
            depth,
            size,
        );
        self.previous = None;
    }

    pub fn bloom_view(&self) -> &wgpu::TextureView {
        &self.targets.levels[0]
    }

    /// Averages this frame with earlier ones and writes the result back.
    pub fn resolve(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        scene: &wgpu::Texture,
        drawn: Mat4,
        steady: Mat4,
        jitter: Vec2,
    ) {
        let (width, height) = self.targets.size;
        let uniform = Resolve {
            inv_view_proj: drawn.inverse().to_cols_array_2d(),
            current: steady.to_cols_array_2d(),
            previous: self.previous.unwrap_or(steady).to_cols_array_2d(),
            params: [
                jitter.x * 0.5 * width as f32,
                // Pixels count downward, clip space upward.
                -jitter.y * 0.5 * height as f32,
                f32::from(u8::from(self.previous.is_some())),
                0.0,
            ],
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        self.latest = 1 - self.latest;
        {
            let view = &self.targets.history_views[self.latest];
            let mut pass = pass(
                encoder,
                "Resolve",
                view,
                wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            );
            pass.set_pipeline(&self.resolve);
            pass.set_bind_group(0, &self.targets.scene, &[]);
            pass.set_bind_group(1, &self.targets.resolve[self.latest], &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_texture(
            self.targets.history[self.latest].as_image_copy(),
            scene.as_image_copy(),
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.previous = Some(steady);
    }

    /// Spreads bright areas over six ever wider blurs.
    pub fn bloom(&self, encoder: &mut wgpu::CommandEncoder) {
        let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        for (level, view) in self.targets.levels.iter().enumerate() {
            let source = match level {
                0 => &self.targets.scene,
                _ => &self.targets.sources[level - 1],
            };
            let mut pass = pass(encoder, "Bloom down", view, clear);
            pass.set_pipeline(&self.down);
            pass.set_bind_group(0, source, &[]);
            pass.draw(0..3, 0..1);
        }
        for level in (0..BLOOM_LEVELS - 1).rev() {
            let view = &self.targets.levels[level];
            let mut pass = pass(encoder, "Bloom up", view, wgpu::LoadOp::Load);
            pass.set_pipeline(&self.up);
            pass.set_bind_group(0, &self.targets.sources[level + 1], &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

fn pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        occlusion_query_set: None,
        timestamp_writes: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jitter_stays_inside_a_pixel_and_averages_out() {
        let size = PhysicalSize::new(200, 100);
        let offsets: Vec<_> = (0..16).map(|frame| jitter(frame, size)).collect();
        let pixels = |offset: Vec2| offset * Vec2::new(100.0, 50.0);
        assert!(offsets
            .iter()
            .all(|&o| pixels(o).abs().max_element() <= 0.5));
        let mean = offsets.iter().map(|&o| pixels(o)).sum::<Vec2>() / 16.0;
        assert!(mean.length() < 0.08, "{mean}");
        assert_eq!(jitter(3, size), jitter(19, size));
    }
}
