//! Optional WebGPU/desktop GPU pass timings. One readback in flight at a time.
use std::sync::mpsc::{self, Receiver, TryRecvError};

const PASS_COUNT: usize = 4;
const QUERY_COUNT: u32 = 2 * PASS_COUNT as u32;
const BUFFER_SIZE: u64 = QUERY_COUNT as u64 * 8;

/// Last completed GPU sample, with absent passes represented by None.
/// Reading the sample never waits for the graphics queue.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuPassTimings {
    pub shadow_ms: Option<f32>,
    pub mesh_ms: Option<f32>,
    pub sprites_ms: Option<f32>,
    pub post_ms: Option<f32>,
}

/// Producer identity is captured when the render is submitted, not when the
/// asynchronous readback completes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GpuTimingSample {
    pub(crate) frame: u64,
    pub(crate) timings: GpuPassTimings,
}

impl GpuTimingSample {
    fn decode(frame: u64, bytes: &[u8], first_pass: usize, period: f32) -> Self {
        Self {
            frame,
            timings: decode_passes(bytes, first_pass, period),
        }
    }
}

pub(crate) struct GpuTimer {
    queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    readback: wgpu::Buffer,
    pending: Option<Receiver<Option<GpuTimingSample>>>,
    latest: Option<GpuTimingSample>,
    period: f32,
}

impl GpuTimer {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: BUFFER_SIZE,
                usage,
                mapped_at_creation: false,
            })
        };
        Some(Self {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("Aurora pass timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: QUERY_COUNT,
            }),
            resolve: buffer(
                "Timestamp resolve",
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            ),
            readback: buffer(
                "Timestamp readback",
                wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            ),
            period: queue.get_timestamp_period(),
            pending: None,
            latest: None,
        })
    }

    pub(crate) fn poll(&mut self, _device: &wgpu::Device) {
        if let Some(receiver) = &self.pending {
            #[cfg(not(target_arch = "wasm32"))]
            let _ = _device.poll(wgpu::Maintain::Poll);
            match receiver.try_recv() {
                Ok(sample) => {
                    self.latest = sample;
                    self.pending = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.latest = None;
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    pub(crate) fn latest(&self) -> Option<GpuTimingSample> {
        self.latest
    }

    pub(crate) fn available(&self) -> bool {
        self.pending.is_none()
    }

    pub(crate) fn pass(&self, pass: u32) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: Some(pass * 2),
            end_of_pass_write_index: Some(pass * 2 + 1),
        }
    }

    pub(crate) fn resolve(&self, encoder: &mut wgpu::CommandEncoder, first_pass: u32) {
        encoder.resolve_query_set(&self.queries, first_pass * 2..QUERY_COUNT, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(
            &self.resolve,
            0,
            &self.readback,
            0,
            Self::byte_len(first_pass),
        );
    }

    pub(crate) fn read(&mut self, first_pass: u32, frame: u64) {
        let (send, receive) = mpsc::channel();
        let size = Self::byte_len(first_pass);
        let buffer = self.readback.clone();
        let period = self.period;
        self.pending = Some(receive);
        self.readback
            .slice(..size)
            .map_async(wgpu::MapMode::Read, move |result| {
                let sample = if result.is_ok() {
                    let data = buffer.slice(..size).get_mapped_range();
                    let sample = GpuTimingSample::decode(frame, &data, first_pass as usize, period);
                    drop(data);
                    buffer.unmap();
                    Some(sample)
                } else {
                    None
                };
                let _ = send.send(sample);
            });
    }

    fn byte_len(first_pass: u32) -> u64 {
        u64::from(QUERY_COUNT - first_pass * 2) * 8
    }
}

fn decode_passes(bytes: &[u8], first_pass: usize, period: f32) -> GpuPassTimings {
    let mut durations = [None; PASS_COUNT];
    for (slot, pair) in durations[first_pass..]
        .iter_mut()
        .zip(bytes.chunks_exact(16))
    {
        let start = u64::from_le_bytes(pair[..8].try_into().expect("eight bytes"));
        let end = u64::from_le_bytes(pair[8..].try_into().expect("eight bytes"));
        *slot = end
            .checked_sub(start)
            .map(|ticks| ticks as f32 * period / 1_000_000.0)
            .filter(|ms| period.is_finite() && period > 0.0 && ms.is_finite() && *ms >= 0.0);
    }
    let [shadow_ms, mesh_ms, sprites_ms, post_ms] = durations;
    GpuPassTimings {
        shadow_ms,
        mesh_ms,
        sprites_ms,
        post_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round15_gpu_decode_preserves_exact_producer_identity_and_missing_values() {
        let bytes: Vec<_> = [2_000_000_u64, 4_000_000, 500, 10]
            .into_iter()
            .flat_map(u64::to_le_bytes)
            .collect();
        let sample = GpuTimingSample::decode(93, &bytes, 2, 0.5);
        assert_eq!(sample.frame, 93);
        assert_eq!(sample.timings.sprites_ms, Some(1.0));
        assert_eq!(sample.timings.mesh_ms, None);
        assert_eq!(sample.timings.post_ms, None);
        let invalid = GpuTimingSample::decode(95, &bytes, 2, f32::NAN);
        assert_eq!(invalid.frame, 95);
        assert_eq!(invalid.timings, GpuPassTimings::default());
    }

    #[test]
    fn missing_passes_and_invalid_intervals_stay_unavailable() {
        let bytes: Vec<_> = [2_000_000_u64, 4_000_000, 500, 10]
            .into_iter()
            .flat_map(u64::to_le_bytes)
            .collect();
        let timings = decode_passes(&bytes, 2, 0.5);
        assert_eq!(
            timings,
            GpuPassTimings {
                sprites_ms: Some(1.0),
                ..Default::default()
            }
        );
    }
}
