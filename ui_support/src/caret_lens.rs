use glam::{Mat4, Vec2, Vec3};
use web_time::Duration;

use font_rasterizer::{
    context::WindowSize,
    rasterizer_pipeline::{ScreenLens, ScreenLensShape},
};

use crate::{
    easing_value::EasingPointN, editor_settings::EditorCaretLens, layout_engine::ImeCursorArea,
};

/// レンズ中心での拡大率
const MAGNIFICATION: f32 = 1.8;
/// 円形ルーペの半径（キャレットの長さ = 行の高さ、縦書きでは列の幅に対する倍率）
const RADIUS_PER_CARET_LENGTH: f32 = 2.5;
/// 行ルーペの帯の幅の半分（キャレットの長さに対する倍率）
const BAND_HALF_WIDTH_PER_CARET_LENGTH: f32 = 2.0;
/// 行ルーペの帯の長さの半分（キャレットの長さに対する倍率）
const BAND_HALF_LENGTH_PER_CARET_LENGTH: f32 = 8.0;
/// ウィンドウの長辺に対する帯の長さの半分の上限
const MAX_BAND_HALF_LENGTH_RATIO: f32 = 0.45;
const MIN_RADIUS_PX: f32 = 24.0;
/// ウィンドウの短辺に対するレンズ半径の上限
const MAX_RADIUS_RATIO: f32 = 0.35;
/// キャレットが一度も見えていないときにマウスルーペの大きさの基準にする長さ
const FALLBACK_CARET_LENGTH_PX: f32 = 32.0;

/// フォーカス中のキャレット、またはマウスポインタを追いかけるレンズ効果の状態。
///
/// キャレットはアニメーション途中の現在位置（ワールド座標）を受け取り、毎フレーム現在のカメラで投影する。
/// キャレット自身のイージングに乗るので、レンズ側では位置をイージングしない。
/// マウスルーペはポインタにそのまま追従し、大きさはキャレットの長さ（= 画面上の文字の大きさ）に合わせる。
pub(crate) struct CaretLens {
    strength: EasingPointN<1>,
    /// 最後に有効だった形。オフにしてフェードアウトする間もこの形で描く
    mode: EditorCaretLens,
    caret: Option<Vec3>,
    /// 画面上のキャレットの向き（行の高さ方向、縦書きでは列の幅方向）
    caret_axis: Option<Vec2>,
    caret_length: f32,
    /// 最後に見えていたマウスポインタの位置（物理ピクセル）
    pointer: Option<Vec2>,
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
            mode: EditorCaretLens::Off,
            caret: None,
            caret_axis: None,
            caret_length: 0.0,
            pointer: None,
        }
    }
}

impl CaretLens {
    /// 毎フレーム呼び出し、シェーダーに渡すレンズを返す。効果が無いときは None。
    /// pointer はウィンドウ上のマウスポインタの位置（物理ピクセル）で、ウィンドウ外なら None。
    pub(crate) fn update(
        &mut self,
        mode: EditorCaretLens,
        area: Option<ImeCursorArea>,
        pointer: Option<Vec2>,
        view_projection: Mat4,
        window_size: WindowSize,
    ) -> Option<ScreenLens> {
        if mode != EditorCaretLens::Off {
            self.mode = mode;
        }
        let visible = match mode {
            EditorCaretLens::Off => false,
            EditorCaretLens::Circle | EditorCaretLens::Line => area.is_some(),
            EditorCaretLens::Mouse => pointer.is_some(),
        };
        if let Some(area) = area {
            self.caret = Some(area.caret);
            if let Some(axis) = projected_caret_axis(&area, view_projection, window_size) {
                self.caret_length = axis.length();
                self.caret_axis = Some(axis);
            }
        }
        if pointer.is_some() {
            self.pointer = pointer;
        }
        self.strength.update([if visible { 1.0 } else { 0.0 }]);

        let [strength] = self.strength.current();
        if strength <= f32::EPSILON {
            return None;
        }
        // フォーカスが外れたりポインタがウィンドウから出たりしてフェードアウトする間は、最後に見えていた位置に残す
        let center = match self.mode {
            EditorCaretLens::Mouse => self.pointer?,
            _ => project(self.caret?, view_projection, window_size)?,
        };
        let (shape, radius) = self.shape(window_size)?;
        Some(ScreenLens {
            center: center.to_array(),
            shape,
            radius,
            magnification: MAGNIFICATION,
            strength,
            viewport: [window_size.width as f32, window_size.height as f32],
        })
    }

    /// レンズの形と、円なら半径・帯なら幅の半分
    fn shape(&self, window_size: WindowSize) -> Option<(ScreenLensShape, f32)> {
        match self.mode {
            EditorCaretLens::Off => None,
            EditorCaretLens::Circle => Some((
                ScreenLensShape::Circle,
                lens_radius(self.caret_length, RADIUS_PER_CARET_LENGTH, window_size),
            )),
            EditorCaretLens::Mouse => {
                let caret_length = if self.caret_length > 0.0 {
                    self.caret_length
                } else {
                    FALLBACK_CARET_LENGTH_PX
                };
                Some((
                    ScreenLensShape::Circle,
                    lens_radius(caret_length, RADIUS_PER_CARET_LENGTH, window_size),
                ))
            }
            EditorCaretLens::Line => {
                // 書き進む方向はキャレットの向きに垂直
                let axis = self.caret_axis?;
                let half_width = lens_radius(
                    self.caret_length,
                    BAND_HALF_WIDTH_PER_CARET_LENGTH,
                    window_size,
                );
                let max_half_length =
                    window_size.width.max(window_size.height) as f32 * MAX_BAND_HALF_LENGTH_RATIO;
                let half_length = (self.caret_length * BAND_HALF_LENGTH_PER_CARET_LENGTH)
                    .min(max_half_length)
                    .max(half_width);
                Some((
                    ScreenLensShape::Band {
                        direction: axis.perp().to_array(),
                        half_length,
                    },
                    half_width,
                ))
            }
        }
    }
}

fn lens_radius(caret_length: f32, ratio: f32, window_size: WindowSize) -> f32 {
    let max = window_size.width.min(window_size.height) as f32 * MAX_RADIUS_RATIO;
    (caret_length * ratio).clamp(MIN_RADIUS_PX.min(max), max)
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

/// キャレット領域の対角を投影し、画面上でのキャレットの向きと長さ（ピクセル）を返す。
/// キャレット領域は幅 0 の矩形なので、対角がそのままキャレットになる。
fn projected_caret_axis(
    area: &ImeCursorArea,
    view_projection: Mat4,
    window_size: WindowSize,
) -> Option<Vec2> {
    let start = project(area.corners[0], view_projection, window_size)?;
    let end = project(area.corners[2], view_projection, window_size)?;
    let axis = end - start;
    (axis.length() > f32::EPSILON).then_some(axis)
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

        lens.update(
            EditorCaretLens::Circle,
            Some(area),
            None,
            Mat4::IDENTITY,
            size,
        );
        assert_eq!(lens.caret, Some(Vec3::new(0.5, 0.5, 0.0)));
        assert_eq!(
            project(Vec3::new(0.5, 0.5, 0.0), Mat4::IDENTITY, size),
            Some(Vec2::new(600.0, 150.0))
        );
        // キャレットの長さは NDC で 0.1 = 30px、半径はその 2.5 倍
        assert!((lens.caret_length - 30.0).abs() < 1e-3);
        assert!(
            (lens_radius(lens.caret_length, RADIUS_PER_CARET_LENGTH, size) - 75.0).abs() < 1e-3
        );
    }

    #[test]
    fn line_lens_extends_along_writing_direction() {
        let size = WindowSize::new(800, 600);
        let band_direction = |area: ImeCursorArea| {
            let mut lens = CaretLens::default();
            lens.update(
                EditorCaretLens::Line,
                Some(area),
                None,
                Mat4::IDENTITY,
                size,
            );
            match lens.shape(size) {
                Some((ScreenLensShape::Band { direction, .. }, _)) => Vec2::from_array(direction),
                shape => panic!("line lens must be a band: {shape:?}"),
            }
        };
        // 横書き: キャレットは縦向きなので、帯は横に伸びる
        let direction = band_direction(caret_area(Vec3::ZERO, 0.05));
        assert!(direction.y.abs() < 1e-3 && direction.x.abs() > 0.0);

        // 縦書き: キャレットは横向きなので、帯は縦に伸びる
        let direction = band_direction(ImeCursorArea::new([
            Vec3::new(-0.05, 0.0, 0.0),
            Vec3::new(0.05, 0.0, 0.0),
            Vec3::new(0.05, 0.0, 0.0),
            Vec3::new(-0.05, 0.0, 0.0),
        ]));
        assert!(direction.x.abs() < 1e-3 && direction.y.abs() > 0.0);
    }

    #[test]
    fn lens_radius_is_clamped_to_window() {
        let size = WindowSize::new(800, 600);
        let ratio = RADIUS_PER_CARET_LENGTH;
        assert_eq!(lens_radius(0.0, ratio, size), MIN_RADIUS_PX);
        assert_eq!(lens_radius(10_000.0, ratio, size), 600.0 * MAX_RADIUS_RATIO);
        let tiny = WindowSize::new(40, 40);
        assert_eq!(lens_radius(0.0, ratio, tiny), 40.0 * MAX_RADIUS_RATIO);
    }

    #[test]
    fn mouse_lens_follows_pointer_and_ignores_caret() {
        let size = WindowSize::new(800, 600);
        let mut lens = CaretLens::default();
        let pointer = Vec2::new(123.0, 456.0);
        let area = Some(caret_area(Vec3::new(0.5, 0.5, 0.0), 0.05));
        // ポインタがウィンドウ外ならキャレットがあっても出さない
        lens.update(EditorCaretLens::Mouse, area, None, Mat4::IDENTITY, size);
        assert_eq!(lens.strength.last(), [0.0]);

        lens.update(
            EditorCaretLens::Mouse,
            area,
            Some(pointer),
            Mat4::IDENTITY,
            size,
        );
        assert_eq!(lens.strength.last(), [1.0]);
        assert_eq!(lens.pointer, Some(pointer));
        // 大きさはキャレットの長さ（30px）に合わせた円
        assert_eq!(
            lens.shape(size),
            Some((
                ScreenLensShape::Circle,
                lens_radius(30.0, RADIUS_PER_CARET_LENGTH, size)
            ))
        );
    }

    #[test]
    fn lens_is_none_when_disabled_or_caret_is_behind_camera() {
        let size = WindowSize::new(800, 600);
        let mut lens = CaretLens::default();
        assert!(
            lens.update(
                EditorCaretLens::Off,
                Some(caret_area(Vec3::ZERO, 0.1)),
                None,
                Mat4::IDENTITY,
                size
            )
            .is_none()
        );
        assert!(
            lens.update(EditorCaretLens::Circle, None, None, Mat4::IDENTITY, size)
                .is_none()
        );
        let behind = Mat4::from_cols_array(&[
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            0.0, 0.0, 0.0, -1.0,
        ]);
        assert!(project(Vec3::ZERO, behind, size).is_none());
    }
}
