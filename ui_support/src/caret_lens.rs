use glam::{Mat4, Vec2, Vec3};
use web_time::Duration;

use font_rasterizer::{context::WindowSize, rasterizer_pipeline::ScreenLens};

use crate::{easing_value::EasingPointN, layout_engine::ImeCursorArea};

/// レンズ中心での拡大率
const MAGNIFICATION: f32 = 1.8;
/// レンズの半径（キャレットの長さ = 行の高さ、縦書きでは列の幅に対する倍率）
const RADIUS_PER_CARET_LENGTH: f32 = 2.5;
const MIN_RADIUS_PX: f32 = 24.0;
/// ウィンドウの短辺に対するレンズ半径の上限
const MAX_RADIUS_RATIO: f32 = 0.35;

/// フォーカス中のキャレットを追いかけるレンズ効果の状態。
///
/// キャレットはアニメーション途中の現在位置（ワールド座標）を受け取り、毎フレーム現在のカメラで投影する。
/// キャレット自身のイージングに乗るので、レンズ側では位置をイージングしない。
pub(crate) struct CaretLens {
    strength: EasingPointN<1>,
    caret: Option<Vec3>,
    caret_length: f32,
}

impl Default for CaretLens {
    fn default() -> Self {
        let mut strength = EasingPointN::new([0.0]);
        strength.update_duration_and_easing_func(
            Duration::from_millis(300),
            nenobi::functions::sin_in_out,
        );
        Self {
            strength,
            caret: None,
            caret_length: 0.0,
        }
    }
}

impl CaretLens {
    /// 毎フレーム呼び出し、シェーダーに渡すレンズを返す。効果が無いときは None。
    pub(crate) fn update(
        &mut self,
        enabled: bool,
        area: Option<ImeCursorArea>,
        view_projection: Mat4,
        window_size: WindowSize,
    ) -> Option<ScreenLens> {
        let visible = enabled && area.is_some();
        if let Some(area) = area {
            self.caret = Some(area.caret);
            self.caret_length = projected_caret_length(&area, view_projection, window_size)
                .unwrap_or(self.caret_length);
        }
        self.strength.update([if visible { 1.0 } else { 0.0 }]);

        let [strength] = self.strength.current();
        if strength <= f32::EPSILON {
            return None;
        }
        // フォーカスが外れてフェードアウトする間は、最後に見えていた位置に残す
        let center = project(self.caret?, view_projection, window_size)?;
        Some(ScreenLens {
            center: center.to_array(),
            radius: lens_radius(self.caret_length, window_size),
            magnification: MAGNIFICATION,
            strength,
            viewport: [window_size.width as f32, window_size.height as f32],
        })
    }
}

fn lens_radius(caret_length: f32, window_size: WindowSize) -> f32 {
    let max = window_size.width.min(window_size.height) as f32 * MAX_RADIUS_RATIO;
    (caret_length * RADIUS_PER_CARET_LENGTH).clamp(MIN_RADIUS_PX.min(max), max)
}

/// ワールド座標をウィンドウ左上原点の物理ピクセルに投影する。カメラの後ろなら None。
fn project(world: Vec3, view_projection: Mat4, window_size: WindowSize) -> Option<Vec2> {
    if window_size.width == 0 || window_size.height == 0 {
        return None;
    }
    let clip = view_projection * world.extend(1.0);
    if !clip.is_finite() || clip.w <= 0.0 {
        return None;
    }
    let viewport = Vec2::new(window_size.width as f32, window_size.height as f32);
    let point = Vec2::new(clip.x / clip.w + 1.0, 1.0 - clip.y / clip.w) * viewport / 2.0;
    point.is_finite().then_some(point)
}

/// キャレット領域の四隅を投影し、画面上でのキャレットの長さ（ピクセル）を返す。
fn projected_caret_length(
    area: &ImeCursorArea,
    view_projection: Mat4,
    window_size: WindowSize,
) -> Option<f32> {
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for corner in area.corners {
        let point = project(corner, view_projection, window_size)?;
        min = min.min(point);
        max = max.max(point);
    }
    Some((max - min).max_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caret_area(caret: Vec3, half_height: f32) -> ImeCursorArea {
        let corners = [
            caret + Vec3::new(0.0, half_height, 0.0),
            caret + Vec3::new(0.0, half_height, 0.0),
            caret + Vec3::new(0.0, -half_height, 0.0),
            caret + Vec3::new(0.0, -half_height, 0.0),
        ];
        ImeCursorArea {
            // IME 用にずらした corners ではなく caret をレンズの中心にする
            corners: corners.map(|c| c + Vec3::X * 0.5),
            ..ImeCursorArea::new(corners)
        }
    }

    #[test]
    fn lens_follows_caret_center_and_scales_with_caret_length() {
        let size = WindowSize::new(800, 600);
        let mut lens = CaretLens::default();
        let area = caret_area(Vec3::new(0.5, 0.5, 0.0), 0.05);

        lens.update(true, Some(area), Mat4::IDENTITY, size);
        assert_eq!(lens.caret, Some(Vec3::new(0.5, 0.5, 0.0)));
        assert_eq!(
            project(Vec3::new(0.5, 0.5, 0.0), Mat4::IDENTITY, size),
            Some(Vec2::new(600.0, 150.0))
        );
        // キャレットの長さは NDC で 0.1 = 30px、半径はその 2.5 倍
        assert!((lens.caret_length - 30.0).abs() < 1e-3);
        assert!((lens_radius(lens.caret_length, size) - 75.0).abs() < 1e-3);
    }

    #[test]
    fn lens_radius_is_clamped_to_window() {
        let size = WindowSize::new(800, 600);
        assert_eq!(lens_radius(0.0, size), MIN_RADIUS_PX);
        assert_eq!(lens_radius(10_000.0, size), 600.0 * MAX_RADIUS_RATIO);
        let tiny = WindowSize::new(40, 40);
        assert_eq!(lens_radius(0.0, tiny), 40.0 * MAX_RADIUS_RATIO);
    }

    #[test]
    fn lens_is_none_when_disabled_or_caret_is_behind_camera() {
        let size = WindowSize::new(800, 600);
        let mut lens = CaretLens::default();
        assert!(
            lens.update(
                false,
                Some(caret_area(Vec3::ZERO, 0.1)),
                Mat4::IDENTITY,
                size
            )
            .is_none()
        );
        assert!(lens.update(true, None, Mat4::IDENTITY, size).is_none());
        let behind = Mat4::from_cols_array(&[
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            0.0, 0.0, 0.0, -1.0,
        ]);
        assert!(project(Vec3::ZERO, behind, size).is_none());
    }
}
