use std::collections::HashSet;

use glam::{Vec2, Vec3};
use stroke_parser::Action;
use text_buffer::action::EditorOperation;
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::Ime,
    window::ImeRequestData,
};

use font_rasterizer::{
    context::WindowSize, glyph_instances::GlyphInstances, glyph_vertex_buffer::Direction,
    vector_instances::VectorInstances,
};

use crate::{
    layout_engine::default_world::DebugWorldSnapshot,
    layout_engine::model::ModelRenderBatch,
    ui_context::{CharEasingsPreset, UiContext},
};

use crate::{
    camera::{Camera, CameraAdjustment, CameraOperation},
    layout_engine::{ImeCursorArea, Model, ModelOperation, TextEditControls, WorldLayout},
};

// 画面全体を表す
pub trait World {
    // model を追加する
    fn add(&mut self, model: Box<dyn Model>);
    // model を現在のモデルの次に追加する
    fn add_next(&mut self, model: Box<dyn Model>);
    // モーダルなモデルを追加する
    fn add_modal(&mut self, model: Box<dyn Model>);
    // 現在参照している model を削除する
    fn remove_current(&mut self) -> RemovedModelType;

    // 再レイアウトする update するときに呼び出すとよさそう
    fn re_layout(&mut self);

    fn update(&mut self, context: &UiContext);

    // この World にいくつモデルを配置されているかを返す
    fn model_length(&self) -> usize;
    fn focus(&self) -> usize;
    /// フォーカス中の入力先のキャレット領域（アニメーション後の目標位置）。
    /// モーダル表示中は最前面を優先する。
    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        None
    }
    /// フォーカス中のキャレットの中心位置を返す。
    fn cursor_position(&self) -> Option<Vec3> {
        self.ime_cursor_area().map(|area| area.caret)
    }
    /// キャレット領域を物理ピクセルに投影する。入力先がなければ従来の配置を使う。
    fn ime_request(&self, window_size: WindowSize) -> ImeRequestData {
        ime_request_for_area(self.ime_cursor_area(), self.camera(), window_size)
    }
    fn split(&mut self, direction: Direction, other_model: usize) -> Result<(), SplitError>;
    fn look_other_pane(&mut self);
    // フォーカス中の文書（分割中はフォーカス側 Pane の文書）を指定の文書に切り替える
    fn switch_model(&mut self, model_index: usize) -> Result<(), SwitchModelError>;
    // 何番目のモデルに視点を移すか
    fn look_at(&mut self, model_num: usize, adjustment: CameraAdjustment);
    // modal のモデルに視点を移す
    fn look_modal(&mut self, adjustment: CameraAdjustment);

    // 現在のモデルに再度視点を移す
    fn look_current(&mut self, adjustment: CameraAdjustment);
    // 次のモデルに視点を移す
    fn look_next(&mut self, adjustment: CameraAdjustment);
    // 前のモデルに視点を移す
    fn look_prev(&mut self, adjustment: CameraAdjustment);
    // 次のモデルに視点を移す
    fn swap_next(&mut self);
    // 次のモデルに視点を移す
    fn swap_prev(&mut self);
    // カメラの参照を返す
    fn camera(&self) -> &Camera;
    // カメラを動かす
    fn camera_operation(&mut self, camera_operation: CameraOperation);
    // ウィンドウサイズ変更の通知を受け取る
    fn change_window_size(&mut self, window_size: WindowSize);
    // レイアウトを変更する
    fn change_layout(&mut self, layout: WorldLayout);
    // 文字のイージングプリセットを変更する
    fn change_char_easings_preset(&mut self, preset: CharEasingsPreset);
    // レイアウトを返す
    fn layout(&self) -> &WorldLayout;
    // glyph_instances を返す
    fn glyph_instances(&self) -> Vec<&GlyphInstances>;
    // vector_instances を返す
    fn vector_instances(&self) -> Vec<&VectorInstances<String>>;
    fn render_batches(&self) -> Vec<ModelRenderBatch<'_>> {
        vec![ModelRenderBatch {
            surface_instances: vec![],
            vector_instances: self.vector_instances(),
            glyph_instances: self.glyph_instances(),
            opacity: 1.0,
        }]
    }
    // モーダル時のインスタンスを返す
    fn modal_instances(&self) -> (Vec<&GlyphInstances>, Vec<&VectorInstances<String>>);
    fn has_modal(&self) -> bool;

    fn editor_operation(&mut self, op: &EditorOperation);
    /// モーダルを開いていても、フォーカス中の通常モデルへ編集操作を適用する。
    fn document_editor_operation(&mut self, op: &EditorOperation) {
        self.editor_operation(op);
    }
    fn model_operation(&mut self, op: &ModelOperation);
    fn text_edit_controls(&self) -> Option<TextEditControls> {
        None
    }
    fn camera_follow(&self) -> bool {
        true
    }
    fn toggle_camera_follow(&mut self) {}
    fn camera_tilt_keep(&self) -> bool {
        false
    }
    fn toggle_camera_tilt_keep(&mut self) {}
    fn current_string(&self) -> String;
    fn strings(&self) -> Vec<String>;
    fn chars(&self) -> HashSet<char>;
    fn debug_snapshot(&self) -> DebugWorldSnapshot;

    // 今フォーカスが当たっているモデルのモードを返す
    //fn current_model_mode(&self) -> Option<ModelMode>;

    // ウィンドウ内の物理ピクセル座標に最も近い文字へキャレットを移動する。
    fn move_to_position(&mut self, position: Vec2, window_size: WindowSize, mark: bool);
    fn pointer_hover(&mut self, _position: Vec2, _window_size: WindowSize) {}
}

pub(super) fn ime_request_for_area(
    area: Option<ImeCursorArea>,
    camera: &Camera,
    window_size: WindowSize,
) -> ImeRequestData {
    area.and_then(|area| {
        project_ime_cursor_area(area, camera.build_view_projection_matrix(), window_size)
    })
    .unwrap_or_else(|| crate::ime_request_data(window_size))
}

/// 変換中は入力開始時のキャレット領域をワールド座標で保持する。
///
/// 未確定文字列に合わせて候補ウィンドウが動くと選びにくいため、変換が終わるまで開始位置を使う。
/// 画面座標ではなくワールド座標で保持するので、カメラが動いても開始位置の文字に追従する。
#[derive(Debug, Default)]
pub(crate) struct ImeCursorAnchor {
    area: Option<ImeCursorArea>,
}

impl ImeCursorAnchor {
    /// アクションを World に適用する前に呼ぶ。
    pub(crate) fn observe(&mut self, action: &Action, world: &dyn World) {
        match action {
            Action::ImePreedit(value, _) => self.observe_preedit(value, world),
            Action::ImeInput(_) | Action::ImeEnable | Action::ImeDisable => self.area = None,
            _ => {}
        }
    }

    /// IME のウィンドウイベントを World に適用する前に呼ぶ。
    pub(crate) fn observe_ime_event(&mut self, ime: &Ime, world: &dyn World) {
        match ime {
            Ime::Preedit(value, _) => self.observe_preedit(value, world),
            Ime::Commit(_) | Ime::Enabled | Ime::Disabled => self.area = None,
            Ime::DeleteSurrounding { .. } => {}
        }
    }

    fn observe_preedit(&mut self, value: &str, world: &dyn World) {
        if value.is_empty() {
            self.area = None;
        } else if self.area.is_none() {
            self.area = world.ime_cursor_area();
        }
    }

    pub(crate) fn ime_request(&self, world: &dyn World, window_size: WindowSize) -> ImeRequestData {
        ime_request_for_area(
            self.area.or_else(|| world.ime_cursor_area()),
            world.camera(),
            window_size,
        )
    }
}

fn project_ime_cursor_area(
    area: ImeCursorArea,
    view_projection: glam::Mat4,
    window_size: WindowSize,
) -> Option<ImeRequestData> {
    if window_size.width == 0 || window_size.height == 0 {
        return None;
    }
    let viewport = Vec2::new(window_size.width as f32, window_size.height as f32);
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for corner in area.corners {
        let clip = view_projection * corner.extend(1.0);
        if !clip.is_finite() || clip.w <= 0.0 {
            return None;
        }
        let point = Vec2::new(clip.x / clip.w + 1.0, 1.0 - clip.y / clip.w) * viewport / 2.0;
        if !point.is_finite() {
            return None;
        }
        min = min.min(point);
        max = max.max(point);
    }
    min += area.screen_offset;
    max += area.screen_offset;
    min = min.clamp(Vec2::ZERO, viewport).floor();
    max = max.clamp(Vec2::ZERO, viewport).ceil();
    Some(ImeRequestData::default().with_cursor_area(
        PhysicalPosition::new(min.x as f64, min.y as f64).into(),
        PhysicalSize::new((max.x - min.x) as f64, (max.y - min.y) as f64).into(),
    ))
}

pub enum RemovedModelType {
    Modal,
    Normal,
}

#[derive(Debug, thiserror::Error)]
pub enum SplitError {
    #[error("分割する文書が存在しません: {0}")]
    InvalidModel(usize),
    #[error("分割には別の文書を選択してください")]
    SameModel,
    #[error("モーダル表示中は分割できません")]
    ModalOpen,
}

#[derive(Debug, thiserror::Error)]
pub enum SwitchModelError {
    #[error("切り替える文書が存在しません: {0}")]
    InvalidModel(usize),
    #[error("モーダル表示中は文書を切り替えられません")]
    ModalOpen,
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Mat4;
    use winit::dpi::{Position, Size};

    fn area(left: f32, top: f32, right: f32, bottom: f32) -> ImeCursorArea {
        ImeCursorArea::new([
            Vec3::new(left, top, 0.0),
            Vec3::new(right, top, 0.0),
            Vec3::new(right, bottom, 0.0),
            Vec3::new(left, bottom, 0.0),
        ])
    }

    #[test]
    fn ime_projection_uses_physical_pixels_and_inverts_y() {
        let corners = area(-0.5, 0.5, 0.0, 0.0);
        for (width, height) in [(800, 600), (1600, 1200)] {
            let request =
                project_ime_cursor_area(corners, Mat4::IDENTITY, WindowSize::new(width, height))
                    .unwrap();
            assert_eq!(
                request.cursor_area,
                Some((
                    Position::Physical(PhysicalPosition::new(
                        (width / 4) as i32,
                        (height / 4) as i32
                    )),
                    Size::Physical(PhysicalSize::new(width / 4, height / 4)),
                ))
            );
        }
        let moved = project_ime_cursor_area(
            corners,
            Mat4::from_translation(Vec3::new(0.5, -0.5, 0.0)),
            WindowSize::new(800, 600),
        )
        .unwrap();
        assert_eq!(
            moved.cursor_area.unwrap().0,
            Position::Physical(PhysicalPosition::new(400, 300))
        );
        let offset = project_ime_cursor_area(
            ImeCursorArea {
                screen_offset: Vec2::new(10.0, 0.0),
                ..corners
            },
            Mat4::IDENTITY,
            WindowSize::new(800, 600),
        )
        .unwrap();
        assert_eq!(
            offset.cursor_area.unwrap().0,
            Position::Physical(PhysicalPosition::new(210, 150))
        );
    }

    #[test]
    fn ime_projection_clamps_edges_and_rejects_invalid_projection() {
        let size = WindowSize::new(800, 600);
        let request =
            project_ime_cursor_area(area(-2.0, 2.0, 0.0, 0.0), Mat4::IDENTITY, size).unwrap();
        assert_eq!(
            request.cursor_area,
            Some((
                Position::Physical(PhysicalPosition::new(0, 0)),
                Size::Physical(PhysicalSize::new(400, 300)),
            ))
        );
        let corners = area(-0.5, 0.5, 0.0, 0.0);
        for matrix in [
            Mat4::ZERO,
            -Mat4::IDENTITY,
            Mat4::from_cols_array(&[f32::NAN; 16]),
        ] {
            assert!(project_ime_cursor_area(corners, matrix, size).is_none());
        }
        assert!(
            project_ime_cursor_area(corners, Mat4::IDENTITY, WindowSize::new(0, 600)).is_none()
        );
    }
}
