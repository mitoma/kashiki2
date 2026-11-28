use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
};

use glam::{Vec2, Vec3};
use nenobi::array::{TimeBaseEasingValueN, TimeBaseEasingValueNFactory};
use web_time::Duration;

use font_rasterizer::time::now_millis;

pub struct EasingPointN<const N: usize> {
    v: TimeBaseEasingValueN<f32, N>,
    duration: Duration,
    easing_func: fn(f32) -> f32,
    // 進行中のアニメーションが全て終わる時刻
    animation_end: i64,
    // animation_end を過ぎた後の最後の一回の in_animation 判定を済ませたか
    settled: AtomicBool,
}

// FIXME このキャストなんだかばかばかしいから直したい
#[inline]
fn now_millis_i64() -> i64 {
    now_millis() as i64
}

impl<const N: usize> EasingPointN<N> {
    pub(crate) fn new(v: [f32; N]) -> Self {
        static FACTORY: OnceLock<TimeBaseEasingValueNFactory> = OnceLock::new();
        let factory = FACTORY.get_or_init(|| TimeBaseEasingValueNFactory::new(now_millis_i64));
        let v = factory.new_value(v);
        Self {
            v,
            duration: Duration::from_millis(500),
            easing_func: nenobi::functions::sin_out,
            animation_end: now_millis_i64(),
            settled: AtomicBool::new(false),
        }
    }

    pub fn current(&self) -> [f32; N] {
        self.v.current_value()
    }

    pub fn last(&self) -> [f32; N] {
        self.v.last_value()
    }

    pub fn gc(&mut self) {
        self.v.gc();
    }

    // 実用上、前回の in_animation の次の判定時は true を返しておかないと
    // last_value と同一の値の current_value を取りづらいので
    // 最後の一回だけアニメーション中ではなくても true を返す。
    // 文字ごとに毎フレーム呼ばれるため、ロックを取らずに時刻の比較だけで判定する。
    pub fn in_animation(&self) -> bool {
        if now_millis_i64() <= self.animation_end {
            return true;
        }
        !self.settled.swap(true, Ordering::Relaxed)
    }

    pub fn update(&mut self, v: [f32; N]) {
        let modify = self.v.update(v, self.duration, self.easing_func);
        self.after_modify(modify);
    }

    pub fn add(&mut self, v: [f32; N]) {
        let modify = self.v.add(v, self.duration, self.easing_func);
        self.after_modify(modify);
    }

    #[inline]
    fn after_modify(&mut self, modify: bool) {
        // 値が変わらなければキューは増えないので、時刻の取得や gc は不要
        if !modify {
            return;
        }
        let now = now_millis_i64();
        self.animation_end = self
            .animation_end
            .max(now + self.duration.as_millis() as i64);
        *self.settled.get_mut() = false;
        self.v.gc();
    }

    pub fn update_duration_and_easing_func(
        &mut self,
        duration: Duration,
        easing_func: fn(f32) -> f32,
    ) {
        self.duration = duration;
        self.easing_func = easing_func;
    }
}

impl<const N: usize> From<[f32; N]> for EasingPointN<N> {
    fn from(v: [f32; N]) -> Self {
        Self::new(v)
    }
}

impl From<Vec3> for EasingPointN<3> {
    fn from(v: Vec3) -> Self {
        Self::new(v.into())
    }
}

impl From<Vec2> for EasingPointN<2> {
    fn from(v: Vec2) -> Self {
        Self::new(v.into())
    }
}
