//! Compact equirectangular light probe for the built-in 3D studio environment.
use glam::Vec3;

const WIDTH: u32 = 128;
const HEIGHT: u32 = 64;
const LEVELS: u32 = 5;

pub(crate) fn studio_probe(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Studio environment"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: LEVELS,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });

    // Filter the analytic light lobes for each roughness level before storing
    // them. Widening the lobes while reducing their peaks approximates a
    // rough reflection. This fixture needs neither a large HDR download nor
    // a compute pass at startup.
    for mip in 0..LEVELS {
        let width = WIDTH >> mip;
        let height = HEIGHT >> mip;
        let roughness = mip as f32 / (LEVELS - 1) as f32;
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            let latitude = ((y as f32 + 0.5) / height as f32 - 0.5) * std::f32::consts::PI;
            for x in 0..width {
                let longitude = ((x as f32 + 0.5) / width as f32 - 0.5) * std::f32::consts::TAU;
                let direction = Vec3::new(
                    latitude.cos() * longitude.cos(),
                    latitude.sin(),
                    latitude.cos() * longitude.sin(),
                );
                let key = lobe(direction, Vec3::new(-0.6, 0.67, 0.44), 0.073, roughness);
                let rim = lobe(direction, Vec3::new(0.7, 0.40, -0.55), 0.14, roughness);
                let overhead = lobe(direction, Vec3::Y, 0.22, roughness);
                let color = Vec3::new(0.022, 0.034, 0.055)
                    + Vec3::new(1.0, 0.73, 0.44) * key * 0.75
                    + Vec3::new(0.24, 0.54, 0.96) * rim * 0.54
                    + Vec3::new(0.48, 0.69, 0.92) * overhead * 0.30;
                rgba.extend(
                    color
                        .to_array()
                        .map(|value| (value.min(1.0) * 255.0).round() as u8),
                );
                rgba.push(255);
            }
        }
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: mip,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            size,
        );
    }
    texture.create_view(&Default::default())
}

fn lobe(direction: Vec3, axis: Vec3, width: f32, roughness: f32) -> f32 {
    let variance = width + 0.40 * roughness * roughness;
    ((direction.dot(axis.normalize()) - 1.0) / variance).exp() * width / variance
}
