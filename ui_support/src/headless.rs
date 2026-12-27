use std::collections::VecDeque;

use font_rasterizer::{
    gpu_timer::GpuPassTimes,
    random::set_random_seed,
    render_stats::RenderStats,
    time::{ClockMode, increment_fixed_clock, set_clock_mode},
};
use image::{ImageBuffer, Rgba};
use stroke_parser::Action;
use web_time::{Duration, Instant};

use crate::{
    Flags, InputResult, RenderTargetResponse, SimpleStateSupport,
    action_recorder::{as_pointer_position, as_snapshot_name},
    handle_action_result,
    render_state::{RenderState, RenderTargetRequest},
};

pub struct HeadlessOptions {
    /// 1 フレームで固定時計を進める量
    pub frame_gain: Duration,
    /// このフレーム数を超えても終了しなければタイムアウトとする
    pub max_frames: u32,
}

/// `action_recorder:snapshot` で要求されたスナップショット
pub struct Snapshot {
    pub name: String,
    pub frame: u32,
    pub image: ImageBuffer<Rgba<u8>, Vec<u8>>,
    pub text: Option<String>,
    /// スナップショット直前の数フレームの実時間。マシン依存なので期待値との比較には使わない
    pub frame_stats: FrameStats,
}

const HEADLESS_RANDOM_SEED: u64 = 0x6b61_7368_696b_6931;

/// 集計するフレーム数。シナリオの wait で状態が落ち着いた後の負荷を見るため、直前だけを使う
const FRAME_STATS_WINDOW: usize = 30;

/// 1 フレームの action 処理・update・描画・画像の読み戻しにかかった実時間の集計。
/// 読み戻しで GPU の完了を待つため、GPU の処理時間も含む。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameStats {
    pub frames: usize,
    pub average: Duration,
    pub max: Duration,
    /// レンダーパスごとの GPU 時間の平均。タイムスタンプクエリが使えない環境では None
    pub gpu_average: Option<GpuPassTimes>,
    /// draw 数や Buffer 書き込み量のフレームあたり平均
    pub render_average: RenderStats,
}

struct FrameSample {
    duration: Duration,
    gpu: Option<GpuPassTimes>,
    render: RenderStats,
}

impl FrameStats {
    fn from_samples(samples: &VecDeque<FrameSample>) -> Self {
        let count = samples.len() as u32;
        let total: Duration = samples.iter().map(|sample| sample.duration).sum();
        let gpu_average = samples
            .iter()
            .map(|sample| sample.gpu)
            .collect::<Option<Vec<_>>>()
            .filter(|gpu| !gpu.is_empty())
            .map(|gpu| {
                let mut average = GpuPassTimes::default();
                for (index, slot) in average.0.iter_mut().enumerate() {
                    let sum: Duration = gpu.iter().map(|times| times.0[index]).sum();
                    *slot = sum / count;
                }
                average
            });
        Self {
            frames: samples.len(),
            average: total.checked_div(count).unwrap_or_default(),
            max: samples
                .iter()
                .map(|sample| sample.duration)
                .max()
                .unwrap_or_default(),
            gpu_average,
            render_average: RenderStats::average(
                &samples
                    .iter()
                    .map(|sample| sample.render)
                    .collect::<Vec<_>>(),
            ),
        }
    }

    pub fn fps(&self) -> f64 {
        let seconds = self.average.as_secs_f64();
        if seconds > 0.0 { 1.0 / seconds } else { 0.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadlessExit {
    /// `system:exit` などで終了した
    Exited { frames: u32 },
    /// `max_frames` を超えても終了しなかった
    Timeout { frames: u32 },
}

#[derive(Default)]
struct FrameRequests {
    snapshots: Vec<String>,
    exit: bool,
}

/// ウィンドウを開かずに固定時計で描画を進める。
/// action キューに流れてきた `action_recorder:snapshot` を横取りし、そのフレームの描画結果を `on_snapshot` に渡す。
pub async fn run_headless<F>(
    support: SimpleStateSupport,
    options: HeadlessOptions,
    mut on_snapshot: F,
) -> HeadlessExit
where
    F: FnMut(Snapshot),
{
    set_clock_mode(ClockMode::Fixed);
    // psychedelic などの演出もスナップショットで比較できるよう、乱数を毎回同じ系列にする
    set_random_seed(Some(HEADLESS_RANDOM_SEED));

    let mut state = RenderState::new(
        RenderTargetRequest::Image {
            window_size: support.window_size,
        },
        support.quarity,
        support.color_theme,
        support.callback,
        support.font_repository,
        support.performance_mode,
        support.flags.contains(Flags::TRANCEPARENT),
        support.background_image,
        support.shader_art,
    )
    .await;
    state.resize(support.window_size);

    let mut result = HeadlessExit::Timeout {
        frames: options.max_frames,
    };
    let mut frame_samples = VecDeque::with_capacity(FRAME_STATS_WINDOW);
    for frame in 0..options.max_frames {
        let frame_start = Instant::now();
        let mut requests = FrameRequests::default();
        while let Ok(action) = state.action_queue_receiver.try_recv() {
            process_action(&mut state, action, &mut requests);
        }

        state.update();
        let image = match state.async_render().await {
            Ok(RenderTargetResponse::Image(image)) => image,
            _ => panic!("image is not found"),
        };
        if frame_samples.len() == FRAME_STATS_WINDOW {
            frame_samples.pop_front();
        }
        let duration = frame_start.elapsed();
        frame_samples.push_back(FrameSample {
            duration,
            gpu: state.gpu_pass_times(),
            render: font_rasterizer::render_stats::take(),
        });
        let frame_stats = FrameStats::from_samples(&frame_samples);
        for name in requests.snapshots.drain(..) {
            on_snapshot(Snapshot {
                name,
                frame,
                image: image.clone(),
                text: state.snapshot_text(),
                frame_stats,
            });
        }
        increment_fixed_clock(options.frame_gain);

        while let Ok(action) = state.post_action_queue_receiver.try_recv() {
            process_action(&mut state, action, &mut requests);
        }
        // post action 中に要求されたスナップショットは次のフレームで撮る
        if !requests.snapshots.is_empty() {
            let pending = std::mem::take(&mut requests.snapshots);
            for name in pending {
                state
                    .context
                    .register_action(crate::action_recorder::snapshot_action(&name));
            }
        }

        if requests.exit {
            result = HeadlessExit::Exited { frames: frame + 1 };
            break;
        }
    }
    state.shutdown();
    result
}

fn process_action(state: &mut RenderState, action: Action, requests: &mut FrameRequests) {
    if let Some(name) = as_snapshot_name(&action) {
        requests.snapshots.push(name.to_string());
        return;
    }
    if let Some((x, y)) = as_pointer_position(&action) {
        state.set_pointer_position(Some(glam::Vec2::new(x, y)));
        return;
    }
    // 終了要求の後に流れてきた action は処理しない
    if requests.exit {
        return;
    }
    match handle_action_result(state.action(action), state) {
        Some(InputResult::SendExit) => requests.exit = true,
        Some(InputResult::ChangeWindowSize(window_size)) => state.resize(window_size),
        Some(InputResult::ChangeQuarity(quarity)) => state.change_quarity(quarity),
        // フルスクリーンやタイトルバーなどウィンドウに関する要求はヘッドレスでは無視する
        _ => {}
    }
}
