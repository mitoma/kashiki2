use std::time::Duration;

/// 計測するレンダーパス。値は `GpuPassTimes` の添字。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuPass {
    WindfoilPaths = 0,
    WindfoilResolve = 1,
    Background = 2,
    Composite = 3,
}

impl GpuPass {
    pub const ALL: [GpuPass; 4] = [
        GpuPass::WindfoilPaths,
        GpuPass::WindfoilResolve,
        GpuPass::Background,
        GpuPass::Composite,
    ];

    pub fn name(self) -> &'static str {
        match self {
            GpuPass::WindfoilPaths => "paths",
            GpuPass::WindfoilResolve => "resolve",
            GpuPass::Background => "background",
            GpuPass::Composite => "composite",
        }
    }
}

const QUERY_COUNT: u32 = GpuPass::ALL.len() as u32 * 2;
const QUERY_BYTES: u64 = QUERY_COUNT as u64 * std::mem::size_of::<u64>() as u64;

/// 1 フレームのレンダーパスごとの GPU 実行時間。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GpuPassTimes(pub [Duration; GpuPass::ALL.len()]);

impl GpuPassTimes {
    pub fn get(&self, pass: GpuPass) -> Duration {
        self.0[pass as usize]
    }

    pub fn total(&self) -> Duration {
        self.0.iter().sum()
    }
}

/// タイムスタンプクエリでレンダーパスごとの GPU 時間を測る。
/// 読み戻しで GPU の完了を待つので、ヘッドレス実行など毎フレーム完了を待つ用途でだけ使う。
pub struct GpuTimer {
    query_set: wgpu::QuerySet,
    resolve_buffer: wgpu::Buffer,
    readback_buffer: wgpu::Buffer,
    period_ns: f64,
}

impl GpuTimer {
    /// デバイスが `TIMESTAMP_QUERY` に対応していなければ None を返す。
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        let query_set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("GPU timer queries"),
            ty: wgpu::QueryType::Timestamp,
            count: QUERY_COUNT,
        });
        let resolve_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GPU timer resolve"),
            size: QUERY_BYTES,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GPU timer readback"),
            size: QUERY_BYTES,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Some(Self {
            query_set,
            resolve_buffer,
            readback_buffer,
            period_ns: queue.get_timestamp_period() as f64,
        })
    }

    pub(crate) fn pass_writes(&self, pass: GpuPass) -> wgpu::RenderPassTimestampWrites<'_> {
        let begin = pass as u32 * 2;
        wgpu::RenderPassTimestampWrites {
            query_set: &self.query_set,
            beginning_of_pass_write_index: Some(begin),
            end_of_pass_write_index: Some(begin + 1),
        }
    }

    /// 計測したパスをすべて記録した後、submit 前に呼ぶ。
    pub fn resolve(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.resolve_query_set(&self.query_set, 0..QUERY_COUNT, &self.resolve_buffer, 0);
        encoder.copy_buffer_to_buffer(
            &self.resolve_buffer,
            0,
            &self.readback_buffer,
            0,
            QUERY_BYTES,
        );
    }

    /// `resolve` を含むコマンドの完了を待って計測値を読む。
    pub fn read(&self, device: &wgpu::Device) -> Option<GpuPassTimes> {
        let slice = self.readback_buffer.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(5)),
            })
            .ok()?;
        receiver.recv().ok()?.ok()?;
        let ticks: Vec<u64> = {
            let data = slice.get_mapped_range().ok()?;
            bytemuck::cast_slice(&data).to_vec()
        };
        self.readback_buffer.unmap();
        let mut times = GpuPassTimes::default();
        for pass in GpuPass::ALL {
            let index = pass as usize * 2;
            let nanos = ticks[index + 1].saturating_sub(ticks[index]) as f64 * self.period_ns;
            times.0[pass as usize] = Duration::from_nanos(nanos as u64);
        }
        Some(times)
    }
}
