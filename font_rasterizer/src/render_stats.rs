//! 描画コストの計測用カウンタ。GPU レンダラー改修(#151)の前後比較に使う。
//! プロセス全体で共有し、`take` で集計して 0 に戻す。

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RenderStats {
    /// `draw` の発行回数(変形メッシュ分を含む)
    pub draw_calls: u64,
    /// draw で描画したインスタンスの合計(変形メッシュ分を含む)
    pub draw_instances: u64,
    pub set_bind_groups: u64,
    pub set_vertex_buffers: u64,
    /// `queue.write_buffer` の回数
    pub write_buffers: u64,
    pub write_bytes: u64,
    /// 新規に作成した Buffer の数
    pub buffers_created: u64,
    pub buffer_bytes_created: u64,
}

impl RenderStats {
    /// フレームごとの値の平均(切り捨て)。
    pub fn average(samples: &[RenderStats]) -> Self {
        let count = samples.len().max(1) as u64;
        let avg = |field: fn(&RenderStats) -> u64| samples.iter().map(field).sum::<u64>() / count;
        Self {
            draw_calls: avg(|s| s.draw_calls),
            draw_instances: avg(|s| s.draw_instances),
            set_bind_groups: avg(|s| s.set_bind_groups),
            set_vertex_buffers: avg(|s| s.set_vertex_buffers),
            write_buffers: avg(|s| s.write_buffers),
            write_bytes: avg(|s| s.write_bytes),
            buffers_created: avg(|s| s.buffers_created),
            buffer_bytes_created: avg(|s| s.buffer_bytes_created),
        }
    }
}

static DRAW_CALLS: AtomicU64 = AtomicU64::new(0);
static DRAW_INSTANCES: AtomicU64 = AtomicU64::new(0);
static SET_BIND_GROUPS: AtomicU64 = AtomicU64::new(0);
static SET_VERTEX_BUFFERS: AtomicU64 = AtomicU64::new(0);
static WRITE_BUFFERS: AtomicU64 = AtomicU64::new(0);
static WRITE_BYTES: AtomicU64 = AtomicU64::new(0);
static BUFFERS_CREATED: AtomicU64 = AtomicU64::new(0);
static BUFFER_BYTES_CREATED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn record_draw(instances: u32) {
    DRAW_CALLS.fetch_add(1, Relaxed);
    DRAW_INSTANCES.fetch_add(u64::from(instances), Relaxed);
}

pub(crate) fn record_set_bind_group() {
    SET_BIND_GROUPS.fetch_add(1, Relaxed);
}

pub(crate) fn record_set_vertex_buffer() {
    SET_VERTEX_BUFFERS.fetch_add(1, Relaxed);
}

pub(crate) fn record_write_buffer(bytes: u64) {
    WRITE_BUFFERS.fetch_add(1, Relaxed);
    WRITE_BYTES.fetch_add(bytes, Relaxed);
}

pub(crate) fn record_buffer_created(bytes: u64) {
    BUFFERS_CREATED.fetch_add(1, Relaxed);
    BUFFER_BYTES_CREATED.fetch_add(bytes, Relaxed);
}

/// 前回の `take` からの累計を返し、カウンタを 0 に戻す。
pub fn take() -> RenderStats {
    RenderStats {
        draw_calls: DRAW_CALLS.swap(0, Relaxed),
        draw_instances: DRAW_INSTANCES.swap(0, Relaxed),
        set_bind_groups: SET_BIND_GROUPS.swap(0, Relaxed),
        set_vertex_buffers: SET_VERTEX_BUFFERS.swap(0, Relaxed),
        write_buffers: WRITE_BUFFERS.swap(0, Relaxed),
        write_bytes: WRITE_BYTES.swap(0, Relaxed),
        buffers_created: BUFFERS_CREATED.swap(0, Relaxed),
        buffer_bytes_created: BUFFER_BYTES_CREATED.swap(0, Relaxed),
    }
}
