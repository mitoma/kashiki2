use std::collections::VecDeque;

use font_rasterizer::{
    random::set_random_seed,
    time::{ClockMode, increment_fixed_clock, set_clock_mode},
};
use image::{ImageBuffer, Rgba};
use stroke_parser::Action;
use web_time::{Duration, Instant};

use crate::{
    Flags, InputResult, RenderTargetResponse, SimpleStateSupport,
    action_recorder::as_snapshot_name,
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
}

impl FrameStats {
    fn from_durations(durations: &VecDeque<Duration>) -> Self {
        let total: Duration = durations.iter().sum();
        Self {
            frames: durations.len(),
            average: total
                .checked_div(durations.len() as u32)
                .unwrap_or_default(),
            max: durations.iter().max().copied().unwrap_or_default(),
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
    let mut frame_durations = VecDeque::with_capacity(FRAME_STATS_WINDOW);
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
        if frame_durations.len() == FRAME_STATS_WINDOW {
            frame_durations.pop_front();
        }
        frame_durations.push_back(frame_start.elapsed());
        let frame_stats = FrameStats::from_durations(&frame_durations);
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
