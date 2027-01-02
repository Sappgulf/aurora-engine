//! Passes that run on the finished 3D image: ambient occlusion, reflections,
//! and soft particles.
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

/// Format of the buffer describing normals and reflectivity.
pub(crate) const SURFACE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const OCCLUSION_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
/// Most billboards drawn in one frame.
pub const MAX_BILLBOARDS: usize = 4096;

/// What a soft particle looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillboardLook {
    /// Adds light.
    Glow,
    Fire,
    /// Covers what is behind it.
    Smoke,
    Droplet,
}

/// A camera-facing particle in linear HDR color.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Billboard {
    pub position: Vec3,
    /// Half the width.
    pub radius: f32,
    pub color: [f32; 3],
    pub opacity: f32,
    pub look: BillboardLook,
    /// 0..=1, varies the shape between particles.
    pub seed: f32,
    pub turn: f32,
}

/// Ambient occlusion and reflections.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenEffects {
    /// Zero turns occlusion off; one is natural.
    pub occlusion: f32,
    /// World units over which surfaces darken each other.
    pub radius: f32,
    pub reflections: bool,
}

impl Default for ScreenEffects {
    fn default() -> Self {
        Self {
            occlusion: 0.0,
            radius: 0.55,
            reflections: false,
        }
    }
}

impl ScreenEffects {
    pub(crate) fn active(self) -> bool {
        self.occlusion > 0.0 || self.reflections
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ScreenUniform {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Puff {
    position_size: [f32; 4],
    color: [f32; 4],
    look: [f32; 4],
}

struct Targets {
    size: (u32, u32),
    surface: wgpu::TextureView,
    occlusion: wgpu::TextureView,
    copy: wgpu::Texture,
    inputs: wgpu::BindGroup,
    compose: wgpu::BindGroup,
}

pub(crate) struct ScreenSpace {
    uniform: wgpu::Buffer,
    sampler: wgpu::Sampler,
    inputs_layout: wgpu::BindGroupLayout,
    compose_layout: wgpu::BindGroupLayout,
    occlusion: wgpu::RenderPipeline,
    compose: wgpu::RenderPipeline,
    billboards: wgpu::RenderPipeline,
    puffs: wgpu::Buffer,
    targets: Targets,
}

fn texture(
    device: &wgpu::Device,
    label: &str,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

fn sampled(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

impl ScreenSpace {
    pub fn new(device: &wgpu::Device, depth: &wgpu::TextureView, size: (u32, u32)) -> Self {
        let float = |filterable| wgpu::TextureSampleType::Float { filterable };
        let inputs_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Screen inputs"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                sampled(1, wgpu::TextureSampleType::Depth),
                sampled(2, float(false)),
            ],
        });
        let compose_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Screen compose"),
            entries: &[
                sampled(0, float(false)),
                sampled(1, float(true)),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let shader = |label, source: &str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            })
        };
        let screen = shader("Screen shader", include_str!("../shaders/screen.wgsl"));
        let puffs = shader(
            "Billboard shader",
            include_str!("../shaders/billboards.wgsl"),
        );
        let pipeline = |label,
                        module: &wgpu::ShaderModule,
                        entry,
                        layouts: &[&wgpu::BindGroupLayout],
                        buffers: &[wgpu::VertexBufferLayout<'_>],
                        format,
                        blend| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: layouts,
                push_constant_ranges: &[],
            });
            let strip = !buffers.is_empty();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    buffers,
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: if strip {
                        wgpu::PrimitiveTopology::TriangleStrip
                    } else {
                        wgpu::PrimitiveTopology::TriangleList
                    },
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        let occlusion = pipeline(
            "Occlusion pipeline",
            &screen,
            "fs_occlusion",
            &[&inputs_layout],
            &[],
            OCCLUSION_FORMAT,
            None,
        );
        let compose = pipeline(
            "Compose pipeline",
            &screen,
            "fs_compose",
            &[&inputs_layout, &compose_layout],
            &[],
            COLOR_FORMAT,
            None,
        );
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
        let billboards = pipeline(
            "Billboard pipeline",
            &puffs,
            "fs_main",
            &[&inputs_layout],
            &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Puff>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            }],
            COLOR_FORMAT,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Screen uniform"),
            contents: bytemuck::bytes_of(&ScreenUniform::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Screen sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let puffs = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Billboards"),
            size: (MAX_BILLBOARDS * std::mem::size_of::<Puff>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let targets = Self::targets(
            device,
            &uniform,
            &sampler,
            &inputs_layout,
            &compose_layout,
            depth,
            size,
        );
        Self {
            uniform,
            sampler,
            inputs_layout,
            compose_layout,
            occlusion,
            compose,
            billboards,
            puffs,
            targets,
        }
    }

    fn targets(
        device: &wgpu::Device,
        uniform: &wgpu::Buffer,
        sampler: &wgpu::Sampler,
        inputs_layout: &wgpu::BindGroupLayout,
        compose_layout: &wgpu::BindGroupLayout,
        depth: &wgpu::TextureView,
        size: (u32, u32),
    ) -> Targets {
        let target = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let view = |label, format| {
            texture(device, label, size, format, target).create_view(&Default::default())
        };
        let surface = view("Surface buffer", SURFACE_FORMAT);
        let occlusion = view("Occlusion", OCCLUSION_FORMAT);
        let copy = texture(
            device,
            "Scene copy",
            size,
            COLOR_FORMAT,
            wgpu::TextureUsages::COPY_DST,
        );
        let inputs = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Screen inputs"),
            layout: inputs_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&surface),
                },
            ],
        });
        let compose = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Screen compose"),
            layout: compose_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&occlusion),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &copy.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        Targets {
            size,
            surface,
            occlusion,
            copy,
            inputs,
            compose,
        }
    }

    pub fn resize(&mut self, device: &wgpu::Device, depth: &wgpu::TextureView, size: (u32, u32)) {
        self.targets = Self::targets(
            device,
            &self.uniform,
            &self.sampler,
            &self.inputs_layout,
            &self.compose_layout,
            depth,
            size,
        );
    }

    pub fn surface(&self) -> &wgpu::TextureView {
        &self.targets.surface
    }

    pub fn prepare(
        &self,
        queue: &wgpu::Queue,
        view_proj: Mat4,
        camera: Vec3,
        effects: ScreenEffects,
    ) {
        let uniform = ScreenUniform {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: view_proj.inverse().to_cols_array_2d(),
            camera_pos: camera.extend(0.0).to_array(),
            params: [
                effects.occlusion,
                effects.radius,
                f32::from(u8::from(effects.reflections)),
                0.0,
            ],
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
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

    /// Darkens creases and mirrors the scene into smooth surfaces.
    pub fn compose(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &wgpu::Texture,
        scene_view: &wgpu::TextureView,
        effects: ScreenEffects,
    ) {
        let clear = wgpu::LoadOp::Clear(wgpu::Color::WHITE);
        {
            let mut pass = Self::pass(encoder, "Occlusion", &self.targets.occlusion, clear);
            if effects.occlusion > 0.0 {
                pass.set_pipeline(&self.occlusion);
                pass.set_bind_group(0, &self.targets.inputs, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        let (width, height) = self.targets.size;
        encoder.copy_texture_to_texture(
            scene.as_image_copy(),
            self.targets.copy.as_image_copy(),
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let mut pass = Self::pass(encoder, "Compose", scene_view, clear);
        pass.set_pipeline(&self.compose);
        pass.set_bind_group(0, &self.targets.inputs, &[]);
        pass.set_bind_group(1, &self.targets.compose, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Blends billboards over the scene, furthest first.
    pub fn draw_billboards(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        scene_view: &wgpu::TextureView,
        camera: Vec3,
        billboards: &mut [Billboard],
    ) {
        billboards.sort_by(|a, b| {
            b.position
                .distance_squared(camera)
                .total_cmp(&a.position.distance_squared(camera))
        });
        let puffs: Vec<Puff> = billboards
            .iter()
            .map(|puff| Puff {
                position_size: puff.position.extend(puff.radius).to_array(),
                color: [puff.color[0], puff.color[1], puff.color[2], puff.opacity],
                look: [puff.look as u8 as f32, puff.seed, 0.0, puff.turn],
            })
            .collect();
        queue.write_buffer(&self.puffs, 0, bytemuck::cast_slice(&puffs));
        let mut pass = Self::pass(encoder, "Billboards", scene_view, wgpu::LoadOp::Load);
        pass.set_pipeline(&self.billboards);
        pass.set_bind_group(0, &self.targets.inputs, &[]);
        pass.set_vertex_buffer(0, self.puffs.slice(..));
        pass.draw(0..4, 0..puffs.len() as u32);
    }
}
