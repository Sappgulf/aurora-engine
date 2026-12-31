use super::*;

#[test]
#[ignore = "requires a native wgpu adapter"]
fn uploaded_mip_chain_is_sampleable_in_linear_light() {
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default(), None)).unwrap();
    println!(
        "Mip probe {} / {:?}",
        adapter.get_info().name,
        adapter.get_info().backend
    );
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(
            r#"
        @group(0) @binding(0) var material: texture_2d<f32>;
        @group(0) @binding(1) var material_sampler: sampler;
        @group(1) @binding(0) var<storage,read_write> result: array<vec4<f32>>;
        @compute @workgroup_size(1)
        fn main() {
            result[0]=textureSampleLevel(material,material_sampler,vec2<f32>(0.5),2.0);
            result[1]=textureLoad(material,vec2<i32>(0),0);
        }
        "#
            .into(),
        ),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &shader,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let tex_layout = pipeline.get_bind_group_layout(0);
    let out_layout = pipeline.get_bind_group_layout(1);
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        min_filter: wgpu::FilterMode::Linear,
        mag_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let gpu = GpuContext {
        device: &device,
        queue: &queue,
        texture_bind_group_layout: &tex_layout,
        sprite_sampler: &sampler,
    };
    let pixels: Vec<_> = (0..4)
        .flat_map(|y| {
            (0..4).flat_map(move |x| {
                let v = if (x + y) % 2 == 0 { 0 } else { 255 };
                [v, v, v, 255]
            })
        })
        .collect();
    let tex = Texture::from_rgba_mipmapped(&gpu, 4, 4, &pixels, "checker");
    let atlas = Texture::from_rgba(&gpu, 4, 4, &pixels, "unchanged sprite path");
    assert_eq!(tex.texture.mip_level_count(), 3);
    assert_eq!(atlas.texture.mip_level_count(), 1);
    let buffer = |usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 32,
            usage,
            mapped_at_creation: false,
        })
    };
    let out = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
    let read = buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &out_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: out.as_entire_binding(),
        }],
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &tex.bind_group, &[]);
        pass.set_bind_group(1, &group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&out, 0, &read, 0, 32);
    queue.submit([encoder.finish()]);
    let slice = read.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    let _ = device.poll(wgpu::Maintain::Wait);
    rx.recv().unwrap().unwrap();
    let data = bytemuck::cast_slice::<u8, f32>(&slice.get_mapped_range()).to_vec();
    read.unmap();
    println!("Last mip linear values: {:?}", &data[..4]);
    assert!(data[..3].iter().all(|v| (v - 0.5).abs() < 0.01));
    assert_eq!(data[3], 1.0);
    assert_eq!(&data[4..], [0., 0., 0., 1.]);
}
