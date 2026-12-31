//! Read back an actual render of the production post shader. The test is
//! opt-in because CI may have no graphics adapter.
use super::*;

#[test]
#[ignore = "requires a native wgpu graphics adapter"]
fn spatial_aa_softens_diagonals_and_keeps_flat_horizontal_edges() {
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&Default::default())).expect("native GPU");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default(), None)).unwrap();
    println!(
        "AA probe {} / {:?}",
        adapter.get_info().name,
        adapter.get_info().backend
    );
    const N: u32 = 64;
    let post = PostPipeline::new(&device, N, N, wgpu::TextureFormat::Rgba8Unorm);
    let desc = |usage| wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: N,
            height: N,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage,
        view_formats: &[],
    };
    let source = device.create_texture(&desc(
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    ));
    let target = device.create_texture(&desc(
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    ));
    let target_view = target.create_view(&Default::default());
    let source_view = source.create_view(&Default::default());
    let pixels: Vec<u8> = (0..N)
        .flat_map(|y| {
            (0..N).flat_map(move |x| {
                let v = if x < 32 {
                    if x + 8 < y {
                        255
                    } else {
                        0
                    }
                } else if y >= 32 {
                    255
                } else {
                    0
                };
                [v, v, v, 255]
            })
        })
        .collect();
    let extent = source.size();
    let layout = wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(4 * N),
        rows_per_image: Some(N),
    };
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &source,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &pixels,
        layout,
        extent,
    );
    let group = make_bind_group(
        &device,
        &post.bind_group_layout,
        &source_view,
        &post.scene_sampler,
        &post.uniform_buffer,
        &source_view,
    );
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(N * N * 4),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let run = |enabled: bool| {
        let settings = PostFxSettings {
            enabled: false,
            ..Default::default()
        };
        let mut uniforms = PostUniforms::from_settings(&settings, 0.0, N, N, &[]);
        uniforms.spatial_aa = if enabled { 1.0 } else { 0.0 };
        queue.write_buffer(&post.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&post.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout,
            },
            extent,
        );
        queue.submit([enc.finish()]);
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
        let _ = device.poll(wgpu::Maintain::Wait);
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range().to_vec();
        readback.unmap();
        data
    };
    let off = run(false);
    let on = run(true);
    assert_eq!(off, pixels, "disabled path copies original scene pixels");
    let mut blended = 0;
    for y in 4..60 {
        for x in 4..60 {
            let i = ((y * N + x) * 4) as usize;
            if x > 35 {
                assert_eq!(on[i], off[i], "axis-aligned edge should remain crisp");
            }
            if x < 28 && on[i] > 0 && on[i] < 255 {
                blended += 1;
                assert!((x as i32 + 8 - y as i32).abs() <= 1);
            }
        }
    }
    println!("GPU readback: {blended} intermediate diagonal coverage pixels, axis edges identical");
    assert!(blended >= 30);
}
