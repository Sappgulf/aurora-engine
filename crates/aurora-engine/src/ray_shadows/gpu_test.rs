//! Runs the actual production WGSL visibility function against the renderer's
//! packed texture, including a moving blocker. No window, screenshot guesswork,
//! or driver-specific ray tracing extensions are involved.
use super::*;

#[test]
#[ignore = "requires a functioning native wgpu adapter"]
fn shader_reports_blocked_clear_grazing_and_moving_casters() {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
        .expect("a native GPU adapter is required for this test");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default(), None)).unwrap();
    println!(
        "ray visibility: {} / {:?}",
        adapter.get_info().name,
        adapter.get_info().backend
    );
    let handle = Mesh3DHandle(0);
    let mut shadows = RayShadows::new(&device);
    shadows.insert(handle, &Mesh3D::unit_plane());
    let instances = |offset: f32| {
        (0..8).map(move |n| {
            (
                handle,
                Mat4::from_translation(Vec3::new(offset + n as f32 * 4., 0., 0.)),
            )
        })
    };
    assert_eq!(shadows.update(&queue, instances(0.)), 7);
    let probe = r#"
@group(0) @binding(4) var<storage,read_write> answers: array<f32>;
@compute @workgroup_size(1)
fn test_visibility() {
    let up = vec3<f32>(0.,1.,0.);
    let count = u32(ray_texel(0u).w);
    answers[0] = ray_visibility(vec3<f32>(0.25,-1.,0.), up, count);
    answers[1] = ray_visibility(vec3<f32>(1.,-1.,0.), up, count);
    answers[2] = ray_visibility(vec3<f32>(0.5,-1.,0.), up, count);
    answers[3] = ray_visibility(vec3<f32>(0.,1.,0.), up, count);
    answers[4] = ray_visibility(vec3<f32>(28.,-1.,0.), up, count);
}
"#;
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Production ray visibility probe"),
        source: wgpu::ShaderSource::Wgsl(
            format!("{}\n{probe}", include_str!("../../shaders/mesh3d.wgsl")).into(),
        ),
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[&layout],
        push_constant_ranges: &[],
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some("test_visibility"),
        compilation_options: Default::default(),
        cache: None,
    });
    let buffer = |usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 20,
            usage,
            mapped_at_creation: false,
        })
    };
    let result = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
    let readback = buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&shadows.view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: result.as_entire_binding(),
            },
        ],
    });
    let read = || {
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut p = encoder.begin_compute_pass(&Default::default());
            p.set_pipeline(&pipeline);
            p.set_bind_group(0, &group, &[]);
            p.dispatch_workgroups(1, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&result, 0, &readback, 0, 20);
        queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
        let _ = device.poll(wgpu::Maintain::Wait);
        rx.recv().unwrap().unwrap();
        let values = bytemuck::cast_slice::<u8, f32>(&slice.get_mapped_range()).to_vec();
        readback.unmap();
        values
    };
    assert_eq!(read(), [0., 1., 0., 1., 0.]);
    assert_eq!(shadows.update(&queue, instances(32.)), 7);
    assert_eq!(read(), [1.; 5]);
    // An unchanged scene recovers cached nodes, and an over-budget frame
    // reports 0 so the renderer falls back rather than dropping distant casters.
    assert_eq!(shadows.update(&queue, instances(32.)), 7);
    assert_eq!(
        shadows.update(
            &queue,
            (0..MAX_TRIANGLES / 2 + 1).map(|_| (handle, Mat4::IDENTITY))
        ),
        0
    );
}
