use std::{
    collections::BTreeSet,
    sync::{Arc, mpsc::Receiver},
};

use glam::{Quat, Vec3};
use phisical_layouter::{
    CharWidthResolver, PhysicalLayout, PhysicalLayoutMode,
    calc_phisical_layout as calc_editor_layout,
};
use text_buffer::{
    action::EditorOperation,
    buffer::{BufferChar, CellPosition},
    caret::{Caret, CaretType},
    editor::{ChangeEvent, Editor},
};

use font_rasterizer::{
    char_width_calcurator::{CharWidth, CharWidthCalculator},
    color_theme::{ColorTheme, ThemedColor},
    glyph_instances::GlyphInstances,
    glyph_vertex_buffer::Direction,
    motion::MotionFlags,
    time::now_millis,
    vector_instances::{InstanceAttributes, VectorInstances},
};

use crate::{
    ui::{
        BulkedChangeEvent, SortOrder, bulk_change_events, detect_sort_order, split_preedit_string,
    },
    ui_context::{CharEasingsPreset, UiContext},
};

use crate::{
    easing_value::EasingPointN,
    layout_engine::{
        ClickQuery, ClickTarget, DebugModelDetails, DebugModelNode, DebugTextEditSnapshot,
        ImeCursorArea, Model, ModelAttributes, ModelBorder, ModelOperation, ModelOperationResult,
        ModelSurfaceStyle, TextEditControls,
    },
    retiring::Retiring,
    ui::{CharAttribute, Decoration},
    ui_context::{HighlightMode, TextContext},
};

use super::view_element_state::{
    BorderStates, CaretStates, CharStates, SURFACE_OUTSET, SurfaceGeometry,
    ViewElementStateUpdateRequest, surface_corner_radius, update_model_surface_instances,
};

// IME プレエディットの状態
#[derive(Clone, Debug)]
struct PreeditState {
    value: String,
    selection: Option<(usize, usize)>,
}

#[derive(Clone, Copy)]
enum PhysicalMoveOperation {
    // WONTFIX 物理行の先頭と末尾に移動する処理は一般的なテキストエディタの処理は複雑なので今は実装しない。
    // Head,
    // Last,
    Previous,
    Next,
}

impl PreeditState {
    fn preedit_string(&self) -> String {
        if let Some((start_bytes, end_bytes)) = self.selection
            && start_bytes != end_bytes
        {
            let (start, middle, end) =
                split_preedit_string(self.value.to_string(), start_bytes, end_bytes);
            format!("{}[{}]{}", start, middle, end)
        } else {
            format!("[{}]", self.value)
        }
    }

    fn ui_bracket_char_indexes(&self) -> [usize; 2] {
        if let Some((start_bytes, end_bytes)) = self.selection
            && start_bytes != end_bytes
        {
            let (start, middle, _) =
                split_preedit_string(self.value.clone(), start_bytes, end_bytes);
            let open = start.chars().count();
            [open, open + middle.chars().count() + 1]
        } else {
            [0, self.value.chars().count() + 1]
        }
    }
}

#[cfg(test)]
mod preedit_state_tests {
    use super::*;

    #[test]
    fn identifies_only_generated_brackets_as_ui_characters() {
        let state = PreeditState {
            value: "かな[漢字]".to_owned(),
            selection: None,
        };
        assert_eq!(state.ui_bracket_char_indexes(), [0, 7]);

        let selected = PreeditState {
            value: "かな漢字".to_owned(),
            selection: Some((3, 6)),
        };
        assert_eq!(selected.preedit_string(), "か[な]漢字");
        assert_eq!(selected.ui_bracket_char_indexes(), [1, 3]);
    }
}

// 縦書き時に IME 候補ウィンドウを右へずらす量（物理ピクセル）。経験的な値
const VERTICAL_IME_SCREEN_OFFSET_X: f32 = 30.0;

// キャレットは文字と文字の間に置くので幅を持たない。
// キャレットの SVG は中心に棒を描くため、インスタンス位置がそのまま挿入位置になる。
const CARET_WIDTH: CharWidth = CharWidth::Proportional(0.0);
const MIN_TEXT_METRIC: f32 = 0.1;

fn decrease_text_metric(value: f32) -> f32 {
    (value - 0.05).max(MIN_TEXT_METRIC).min(value)
}

pub struct TextEdit {
    config: TextContext,

    editor: Editor,
    receiver: Receiver<ChangeEvent>,

    char_states: CharStates,
    caret_states: CaretStates,
    border_states: Option<BorderStates>,
    // ModelBorder::None にされて退場アニメーション中の罫線
    retiring_borders: Retiring<BorderStates>,

    preedit: Option<PreeditState>,

    // バッファが更新されたかどうか。カーソルの移動も含む
    buffer_updated: bool,
    // テキストが更新されたかどうか。ハイライトの再計算に使う
    text_updated: bool,
    config_updated: bool,

    position: EasingPointN<3>,
    rotation: EasingPointN<4>,
    world_scale: [f32; 2],

    bound: EasingPointN<2>,

    border: ModelBorder,
    surface_style: ModelSurfaceStyle,
    surface_instances: Option<VectorInstances<String>>,
    surface_geometry: SurfaceGeometry,
}

impl Default for TextEdit {
    fn default() -> Self {
        Self::new(TextContext::default())
    }
}

#[cfg(test)]
#[test]
fn font_size_scales_glyphs_and_spacing_together() {
    let mut editor = TextEdit::default();
    let before = editor.text_edit_controls().unwrap();
    editor.model_operation(&ModelOperation::IncreaseFontSize);
    let after = editor.text_edit_controls().unwrap();
    assert!(after.font_size > before.font_size);
    let factor = after.font_size / before.font_size;
    assert!((after.glyph_width / before.glyph_width - factor).abs() < 1e-6);
    assert!((after.line_spacing / before.line_spacing - factor).abs() < 1e-6);

    for _ in 0..100 {
        editor.model_operation(&ModelOperation::DecreaseFontSize);
        editor.model_operation(&ModelOperation::DecreaseColScale);
        editor.model_operation(&ModelOperation::DecreaseRowInterval);
    }
    let minimum = editor.text_edit_controls().unwrap();
    assert!(minimum.font_size > 0.0 && minimum.glyph_width > 0.0 && minimum.line_spacing > 0.0);
    let result = editor.model_operation(&ModelOperation::DecreaseFontSize);
    assert!(matches!(result, ModelOperationResult::NoCare));
}

impl Model for TextEdit {
    fn text_edit_controls(&self) -> Option<TextEditControls> {
        Some(TextEditControls {
            direction: self.config.direction,
            font_size: self.config.row_scale,
            glyph_width: self.config.col_scale,
            line_spacing: self.config.row_interval,
        })
    }

    fn set_position(&mut self, position: Vec3) {
        let p: [f32; 3] = position.into();
        if self.position.last() == p {
            return;
        }
        self.position.update(position.into());
        self.config_updated = true;
    }

    fn position(&self) -> Vec3 {
        self.position.current().into()
    }

    fn last_position(&self) -> Vec3 {
        self.position.last().into()
    }

    // キャレットの位置と direction を考慮してテキストエディタ中のフォーカス位置を返す
    fn focus_position(&self) -> Vec3 {
        let [caret_position_x, caret_position_y, _caret_position_z] = self
            .caret_states
            .main_caret_position()
            .unwrap_or([0.0, 0.0, 0.0]);

        let [position_x, position_y, position_z] = self.position.last();
        let [current_bound_x, current_bound_y] = self.bound.last();
        match self.config.direction {
            Direction::Horizontal => Vec3::new(
                position_x + caret_position_x - current_bound_x / 2.0,
                position_y + caret_position_y + current_bound_y / 2.0,
                position_z,
            ),
            Direction::Vertical => Vec3::new(
                position_x + caret_position_x - current_bound_x / 2.0,
                position_y + caret_position_y + current_bound_y / 2.0,
                position_z,
            ),
        }
    }

    fn set_rotation(&mut self, rotation: Quat) {
        let [x, y, z, w] = rotation.to_array();
        if self.rotation.last() == [x, y, z, w] {
            return;
        }
        self.rotation.update([x, y, z, w]);
        self.config_updated = true;
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        if self.config.hyde_caret {
            return None;
        }
        let (position, scale) = self.caret_states.main_caret_geometry()?;
        // 連続入力時にアニメーション途中の位置を拾わないよう、目標値で計算する
        let [bound_x, bound_y] = self.bound.last();
        let model_position = Vec3::from_array(self.position.last());
        let rotation = Quat::from_array(self.rotation.last());
        // キャレットの位置は挿入位置そのものなので、行の幅（縦書きでは列の幅）だけを持つ
        // 幅 0 の矩形を IME に伝える
        let mut local = Vec3::from_array(position) - Vec3::new(bound_x / 2.0, -bound_y / 2.0, 0.0);
        // caret は描画中のキャレットに追従させたいので、文字の描画と同じく現在値で計算する
        let [x, y, z] = self.caret_states.main_caret_current_position()?;
        let attributes = self.model_attributes();
        let caret = attributes.position
            + attributes.rotation * Vec3::new(x - attributes.center.x, y - attributes.center.y, z);
        let line_size = glam::Vec2::from_array(scale) * glam::Vec2::from_array(self.world_scale);
        let mut screen_offset = glam::Vec2::ZERO;
        let half = match self.config.direction {
            Direction::Horizontal => glam::Vec2::new(0.0, line_size.y / 2.0),
            Direction::Vertical => {
                // 縦書きでは候補ウィンドウが入力中の列に重ならないよう、列 1 つ分と
                // 固定のピクセル数だけ右へずらす
                local.x += line_size.x;
                screen_offset.x = VERTICAL_IME_SCREEN_OFFSET_X;
                glam::Vec2::new(line_size.x / 2.0, 0.0)
            }
        };
        let corners = [
            Vec3::new(-half.x, half.y, 0.0),
            Vec3::new(half.x, half.y, 0.0),
            Vec3::new(half.x, -half.y, 0.0),
            Vec3::new(-half.x, -half.y, 0.0),
        ]
        .map(|offset| model_position + rotation * (local + offset));
        Some(ImeCursorArea {
            corners,
            screen_offset,
            caret,
        })
    }

    fn rotation(&self) -> Quat {
        Quat::from_array(self.rotation.last())
    }

    fn bound(&self) -> (f32, f32) {
        // 外向けにはアニメーション完了後の最終的なサイズを返す
        // この値はレイアウトの計算に使われるためである
        self.bound.last().into()
    }

    fn glyph_instances(&self) -> Vec<&GlyphInstances> {
        self.char_states.instances.to_instances()
    }

    fn vector_instances(&self) -> Vec<&VectorInstances<String>> {
        let mut result = vec![];
        if !self.config.hyde_caret {
            result.extend(self.caret_states.instances.to_instances());
        };
        if let Some(states) = self.border_states.as_ref() {
            result.extend(states.instances.to_instances());
        }
        for states in self.retiring_borders.iter() {
            result.extend(states.instances.to_instances());
        }
        result
    }

    fn surface_instances(&self) -> Vec<&VectorInstances<String>> {
        self.surface_instances.iter().collect()
    }

    fn set_surface_style(&mut self, surface_style: ModelSurfaceStyle) {
        if self.surface_style != surface_style {
            self.surface_style = surface_style;
            self.config_updated = true;
        }
    }

    fn surface_style(&self) -> ModelSurfaceStyle {
        self.surface_style
    }

    fn update(&mut self, context: &UiContext) {
        if self.border != ModelBorder::None && self.border_states.is_none() {
            // border が None 以外のときは border_states を初期化する
            let mut states = BorderStates::default();
            states.init(&self.config, context.device());
            self.border_states = Some(states);
        }

        let color_theme = context.color_theme();
        let device = context.device();
        let queue = context.queue();
        if self.config.color_theme != *color_theme {
            self.config.color_theme = *color_theme;
            self.char_states.update_char_theme(color_theme);
            self.config_updated = true;
        }

        self.sync_editor_events(device, color_theme);

        if self.needs_layout_update(context.calculator_updated()) {
            let layout = self.calc_phisical_layout(context.char_width_calcurator().clone());
            let (preedit_chars, preedit_ui_chars, has_selection) =
                self.collect_preedit_chars(&layout);
            let preedit_initial_position = self
                .caret_states
                .main_caret_position()
                .unwrap_or([0.0, 0.0, 0.0]);
            self.char_states.sync_preedit_chars(
                &preedit_chars,
                &preedit_ui_chars,
                has_selection,
                preedit_initial_position,
                &self.config,
                device,
            );
            let bound = self.calc_bound(&layout);
            self.calc_position(
                context.char_width_calcurator(),
                &layout,
                bound,
                &preedit_chars,
            );
        }
        if self.text_updated {
            self.highlight();
        }
        self.calc_instance_positions();
        self.char_states.instances.update(device, queue);
        self.caret_states.instances.update(device, queue);
        if let Some(state) = self.border_states.as_mut() {
            state.instances.update(device, queue);
        }
        self.retiring_borders.sweep(now_millis(), |_, _| {});
        for (_, state) in self.retiring_borders.iter_mut() {
            state.instances.update(device, queue);
        }
        let surface_needs_update = match self.surface_style {
            ModelSurfaceStyle::None => self.surface_instances.is_some(),
            ModelSurfaceStyle::ThemeBackground { .. }
            | ModelSurfaceStyle::ThemeBackgroundHighlight { .. }
            | ModelSurfaceStyle::Color(_) => {
                self.surface_instances.is_none()
                    || self.config_updated
                    || self.position.in_animation()
                    || self.bound.in_animation()
                    || self.rotation.in_animation()
            }
        };
        if surface_needs_update {
            self.update_surface_instances(context);
        }

        self.buffer_updated = false;
        self.text_updated = false;
        self.config_updated = false;
    }

    fn editor_operation(&mut self, op: &text_buffer::action::EditorOperation) {
        self.editor.operation(op)
    }

    fn click_target(&mut self, query: &ClickQuery) -> Option<ClickTarget<'_>> {
        let (character, distance_squared) = self
            .char_states
            .get_nearest_char(query, &self.model_attributes())?;
        Some(ClickTarget {
            distance_squared,
            character,
            model: self,
        })
    }

    fn pointer_row(&self, query: &ClickQuery) -> Option<usize> {
        let position = query.model_position(&self.model_attributes())?;
        let [width, height] = self.bound.current();
        if !(0.0..=width).contains(&position.x) || !(-height..=0.0).contains(&position.y) {
            return None;
        }
        self.char_states
            .row_at_position(position, self.config.direction, self.config.row_interval)
    }

    fn model_operation(&mut self, op: &ModelOperation) -> ModelOperationResult {
        match op {
            ModelOperation::IncreaseFontSize | ModelOperation::DecreaseFontSize => {
                let old_size = self.config.row_scale;
                let new_size = match op {
                    ModelOperation::IncreaseFontSize => old_size + 0.05,
                    _ => decrease_text_metric(old_size),
                };
                if old_size <= 0.0 || new_size == old_size {
                    return ModelOperationResult::NoCare;
                }
                let factor = new_size / old_size;
                self.config.row_scale = new_size;
                self.config.col_scale *= factor;
                self.config.col_interval *= factor;
                self.config.row_interval *= factor;
                self.buffer_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::ChangeDirection(direction) => {
                self.config.direction = if let Some(direction) = direction {
                    *direction
                } else {
                    self.config.direction.toggle()
                };
                self.char_states
                    .instances
                    .set_direction(&self.config.direction);
                self.buffer_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::IncreaseRowInterval => {
                self.config.row_interval += 0.05;
                self.buffer_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::DecreaseRowInterval => {
                self.config.row_interval = decrease_text_metric(self.config.row_interval);
                self.buffer_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::IncreaseColInterval => {
                self.config.col_interval += 0.05;
                self.buffer_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::DecreaseColInterval => {
                self.config.col_interval -= 0.05;
                self.buffer_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::IncreaseRowScale => {
                self.config.row_scale += 0.05;
                self.buffer_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::DecreaseRowScale => {
                self.config.row_scale -= 0.05;
                self.buffer_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::IncreaseColScale => {
                self.config.col_scale += 0.05;
                self.buffer_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::DecreaseColScale => {
                self.config.col_scale = decrease_text_metric(self.config.col_scale);
                self.buffer_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::CopyDisplayString(width_resolver, result_callback) => {
                result_callback(
                    calc_editor_layout(
                        &self.editor,
                        self.max_display_width(),
                        &self.config.line_prohibited_chars,
                        width_resolver.clone(),
                        self.preedit.as_ref().map(|p| p.preedit_string()),
                    )
                    .to_string(),
                );
                ModelOperationResult::NoCare
            }
            ModelOperation::TogglePsychedelic => {
                self.config.psychedelic = !self.config.psychedelic;
                self.char_states.set_motion_and_color(&self.config);
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::MoveToClick(buffer_char) => {
                self.editor_operation(&EditorOperation::MoveTo(Caret::new_without_event(
                    buffer_char.position,
                    CaretType::Primary,
                )));
                self.char_states.notify_char(*buffer_char, &self.config);
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::MarkAndClick(_, _, _) => todo!(),
            ModelOperation::ToggleMinBound => {
                self.config.toggle_min_bound();
                self.config_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::SetModelBorder(model_border) => {
                self.set_border(*model_border);
                self.config_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::SetMaxCol(new_max_col) => {
                self.config.max_col = *new_max_col;
                self.config_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::IncreaseMaxCol => {
                self.config.max_col += 1;
                self.buffer_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::DecreaseMaxCol => {
                self.config.max_col -= 1;
                self.buffer_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::MovePhysicalPrevious(width_resolver) => {
                self.move_with_physical_row(
                    PhysicalMoveOperation::Previous,
                    width_resolver.clone(),
                );
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::MovePhysicalNext(width_resolver) => {
                self.move_with_physical_row(PhysicalMoveOperation::Next, width_resolver.clone());
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::SetHighlightMode(highlight_mode) => {
                self.config.highlight_mode = highlight_mode.clone();
                // バッファを更新したわけではないがハイライトが変わるため text_updated を true にする
                self.text_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::ToggleHighlightMode => {
                self.config.highlight_mode = match self.config.highlight_mode {
                    HighlightMode::None => HighlightMode::Markdown,
                    HighlightMode::Markdown | HighlightMode::Language(_) => {
                        self.reset_highlight();
                        HighlightMode::None
                    }
                };
                // バッファを更新したわけではないがハイライトが変わるため text_updated を true にする
                self.text_updated = true;
                ModelOperationResult::RequireReLayout
            }
            ModelOperation::SetPreedit(opt) => {
                self.preedit = opt
                    .clone()
                    // Mac の IME では preedit が空文字列のときに preedit を消すために SetPreedit("") が送られてくることがある。
                    .filter(|(v, _range)| !v.is_empty())
                    .map(|(value, selection)| PreeditState { value, selection });
                // レイアウトに依存するので再レイアウト相当の更新を要求
                self.buffer_updated = true;
                ModelOperationResult::RequireReLayout
            }
        }
    }

    fn to_string(&self) -> String {
        self.editor.to_buffer_string()
    }

    fn in_animation(&self) -> bool {
        self.position.in_animation() || self.bound.in_animation() || self.rotation.in_animation()
    }

    fn set_border(&mut self, border: ModelBorder) {
        if self.border != border {
            // 面の輪郭は罫線の種類で変わる
            self.config_updated = true;
        }
        self.border = border;
        if border == ModelBorder::None
            && let Some(mut states) = self.border_states.take()
        {
            let deadline = states.begin_retire(&self.config);
            self.retiring_borders.retire(states, deadline);
        }
    }

    fn border(&self) -> ModelBorder {
        self.border
    }

    fn set_easing_preset(&mut self, preset: CharEasingsPreset) {
        self.config.set_char_easings_preset(preset);
    }

    fn debug_node(&self, camera: &crate::camera::Camera) -> DebugModelNode {
        let position = self.position().to_array();
        let last_position = self.last_position().to_array();
        let focus_position = self.focus_position().to_array();
        let rotation = self.rotation().to_array();
        let bound: [f32; 2] = self.bound().into();
        let current_bound = self.bound.current();
        let text = self.to_string();
        let line_count = text.lines().count().max(1);
        let char_count = text.chars().count();
        DebugModelNode::new(
            "TextEdit",
            self.border(),
            position,
            last_position,
            focus_position,
            rotation,
            bound,
            current_bound,
            self.in_animation(),
            vec![],
            DebugModelDetails::TextEdit(DebugTextEditSnapshot {
                direction: match self.config.direction {
                    Direction::Horizontal => "horizontal",
                    Direction::Vertical => "vertical",
                },
                row_interval: self.config.row_interval,
                col_interval: self.config.col_interval,
                row_scale: self.config.row_scale,
                col_scale: self.config.col_scale,
                max_col: self.config.max_col,
                min_bound: self.config.min_bound.to_array(),
                instance_scale: self.config.instance_scale(),
                text,
                line_count,
                char_count,
                highlight_mode: self.highlight_mode_name(),
            }),
            camera,
        )
    }
}

impl TextEdit {
    pub fn new(config: TextContext) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();

        let position = EasingPointN::new([0.0, 0.0, 0.0]);
        let bound = config.min_bound.into();
        let rotation = Quat::IDENTITY;
        let [x, y, z, w] = rotation.to_array();
        let rotation = EasingPointN::new([x, y, z, w]);
        Self {
            config,
            editor: Editor::new(tx),
            receiver: rx,

            char_states: CharStates::default(),
            caret_states: CaretStates::default(),
            border_states: None,
            retiring_borders: Retiring::default(),

            preedit: None,

            buffer_updated: true,
            text_updated: true,
            config_updated: true,

            position,
            rotation,
            world_scale: [1.0, 1.0],
            bound,
            border: ModelBorder::default(),
            surface_style: ModelSurfaceStyle::None,
            surface_instances: None,
            surface_geometry: SurfaceGeometry::default(),
        }
    }

    fn update_surface_instances(&mut self, context: &UiContext) {
        if self.surface_style == ModelSurfaceStyle::None {
            self.surface_instances = None;
            return;
        }

        let outset = SURFACE_OUTSET * 2.0;
        let [last_width, last_height] = self.bound.last();
        let [current_width, current_height] = self.bound.current();
        let (surface_geometry_key, instance_scale) = self.surface_geometry.resolve(
            [last_width + outset, last_height + outset],
            [current_width + outset, current_height + outset],
            surface_corner_radius(self.border),
            context,
        );
        let attributes = InstanceAttributes {
            position: self.position.current().into(),
            rotation: Quat::from_array(self.rotation.current()),
            world_scale: self.world_scale,
            instance_scale,
            motion: MotionFlags::builder()
                .camera_detail(self.config.char_easings.add_char.motion.camera_detail())
                .build(),
            ..Default::default()
        };
        update_model_surface_instances(
            &mut self.surface_instances,
            self.surface_style,
            &surface_geometry_key,
            attributes,
            context,
        );
    }

    pub fn from_context(context: &UiContext) -> Self {
        Self::new(context.text_context(crate::editor_settings::EditorTextContextProfile::Document))
    }

    fn needs_layout_update(&self, calculator_updated: bool) -> bool {
        self.buffer_updated || self.config_updated || calculator_updated
    }

    fn highlight_mode_name(&self) -> &'static str {
        match self.config.highlight_mode {
            HighlightMode::None => "none",
            HighlightMode::Markdown => "markdown",
            HighlightMode::Language(_) => "language",
        }
    }

    fn move_with_physical_row(
        &mut self,
        move_operation: PhysicalMoveOperation,
        width_resolver: Arc<dyn CharWidthResolver>,
    ) {
        let layout = calc_editor_layout(
            &self.editor,
            self.max_display_width(),
            &self.config.line_prohibited_chars,
            width_resolver.clone(),
            self.preedit.as_ref().map(|p| p.preedit_string()),
        );

        let Some(target) = self.find_target_position_in_physical_layout(
            &layout,
            width_resolver.as_ref(),
            move_operation,
        ) else {
            return;
        };

        self.editor_operation(&EditorOperation::MoveTo(Caret::new_without_event(
            target,
            CaretType::Primary,
        )));
        self.buffer_updated = true;
    }

    fn find_target_position_in_physical_layout(
        &self,
        layout: &PhysicalLayout,
        width_resolver: &dyn CharWidthResolver,
        move_operation: PhysicalMoveOperation,
    ) -> Option<CellPosition> {
        let [logical_row, logical_col] = self.caret_states.main_caret_logical_position()?;
        let current_physical_pos = layout.main_caret_pos;
        let target_row = match move_operation {
            PhysicalMoveOperation::Previous => current_physical_pos.row.checked_sub(1),
            PhysicalMoveOperation::Next => Some(current_physical_pos.row + 1),
        }?;

        let row_candidates = self.collect_row_candidates(layout, width_resolver, target_row);
        if row_candidates.is_empty() {
            return self.find_fallback_position(move_operation, logical_row, logical_col);
        }

        match move_operation {
            PhysicalMoveOperation::Previous | PhysicalMoveOperation::Next => row_candidates
                .iter()
                .min_by_key(|(_, col)| col.abs_diff(current_physical_pos.col))
                .map(|(position, _)| *position),
        }
    }

    fn collect_row_candidates(
        &self,
        layout: &PhysicalLayout,
        width_resolver: &dyn CharWidthResolver,
        target_row: usize,
    ) -> Vec<(CellPosition, usize)> {
        let mut candidates = Vec::new();
        for (buffer_char, pos) in layout.chars.iter() {
            if pos.row != target_row {
                continue;
            }
            candidates.push((buffer_char.position, pos.col));
            let char_width = match layout.mode {
                PhysicalLayoutMode::Cell => width_resolver.resolve_width(buffer_char.c),
                PhysicalLayoutMode::Proportional => (width_resolver
                    .resolve_proportional_width(buffer_char.c)
                    * layout.mode.column_scale() as f32)
                    .round() as usize,
            };
            candidates.push((
                CellPosition {
                    row: buffer_char.position.row,
                    col: buffer_char.position.col + 1,
                },
                pos.col + char_width,
            ));
        }
        candidates
    }

    fn find_fallback_position(
        &self,
        move_operation: PhysicalMoveOperation,
        logical_row: usize,
        logical_col: usize,
    ) -> Option<CellPosition> {
        let lines = self.editor.buffer_chars();
        match move_operation {
            PhysicalMoveOperation::Previous => logical_row.checked_sub(1).and_then(|row| {
                lines.get(row).map(|line| CellPosition {
                    row,
                    col: logical_col.min(line.len()),
                })
            }),
            PhysicalMoveOperation::Next => {
                let row = logical_row + 1;
                lines.get(row).map(|line| CellPosition {
                    row,
                    col: logical_col.min(line.len()),
                })
            }
        }
    }

    // editor から受け取ったイベントを TextEdit の caret, buffer_chars, instances に同期する。
    #[inline]
    fn sync_editor_events(&mut self, device: &wgpu::Device, color_theme: &ColorTheme) {
        #[derive(Default)]
        struct CharChangeCounter {
            add_char: u32,
            move_char: u32,
            remove_char: u32,
        }

        let mut char_change_counter = CharChangeCounter::default();

        let event = bulk_change_events(&self.receiver);

        for event in event.into_iter() {
            self.buffer_updated = true;
            // 変更イベントがバッファを変更するかどうかを判定する
            if matches!(
                event,
                BulkedChangeEvent::SingleEvent(ChangeEvent::AddChar(_))
                    | BulkedChangeEvent::SingleEvent(ChangeEvent::MoveChar { .. })
                    | BulkedChangeEvent::SingleEvent(ChangeEvent::RemoveChar(_))
                    | BulkedChangeEvent::MultipleMoveCharEvents(_)
            ) {
                self.text_updated = true;
            }

            match event {
                BulkedChangeEvent::SingleEvent(ChangeEvent::AddChar(c)) => {
                    if !self.char_states.promote_preedit_to_char(c, device) {
                        let caret_pos = self
                            .caret_states
                            .main_caret_position()
                            .unwrap_or([0.0, 1.0, 0.0]);
                        self.char_states.add_char(
                            c,
                            caret_pos,
                            color_theme.text().get_color(),
                            char_change_counter.add_char,
                            &self.config,
                            device,
                        );
                        char_change_counter.add_char += 1;
                    }
                }
                BulkedChangeEvent::SingleEvent(ChangeEvent::MoveChar { from, to }) => {
                    if let Some([row, _col]) = self.caret_states.main_caret_logical_position() {
                        if from.position.row == row || to.position.row == row {
                            self.char_states.move_char(
                                from,
                                to,
                                char_change_counter.move_char,
                                &self.config,
                                device,
                            );
                            char_change_counter.move_char += 1;
                        } else {
                            self.char_states
                                .move_char(from, to, 0, &self.config, device);
                        }
                    }
                    self.char_states
                        .move_char(from, to, 0, &self.config, device);
                }
                BulkedChangeEvent::SingleEvent(ChangeEvent::RemoveChar(c)) => {
                    self.char_states
                        .retire_char(c, char_change_counter.remove_char, &self.config);
                    char_change_counter.remove_char += 1;
                }
                BulkedChangeEvent::SingleEvent(ChangeEvent::SelectChar(c)) => {
                    self.char_states.select_char(c, &self.config)
                }
                BulkedChangeEvent::SingleEvent(ChangeEvent::UnSelectChar(c)) => {
                    self.char_states.unselect_char(c, &self.config)
                }
                BulkedChangeEvent::SingleEvent(ChangeEvent::AddCaret(c)) => {
                    self.caret_states.add_caret(
                        c,
                        color_theme.text_emphasized().get_color(),
                        &self.config,
                        device,
                    );
                }
                BulkedChangeEvent::SingleEvent(ChangeEvent::MoveCaret { from, to }) => {
                    self.caret_states.move_caret(from, to, &self.config, device);
                }
                BulkedChangeEvent::SingleEvent(ChangeEvent::RemoveCaret(c)) => {
                    self.caret_states.retire_caret(c, &self.config);
                }
                BulkedChangeEvent::MultipleMoveCharEvents(events) => {
                    // move_chars は全ての移動を同時に行うため、AA のように文字が連続していても events の順序に依存しない。
                    // ただし、アニメーションの順序はソート順とは異なるためそのカウンターは降順の時にも昇順で与える。
                    let events_len = events.len();
                    let sort_order = detect_sort_order(&events);

                    let moves = events
                        .into_iter()
                        .enumerate()
                        .map(|(idx, (from, to))| {
                            let gain = (char_change_counter.move_char as usize + idx) as f32
                                / events_len as f32;
                            let gain = match sort_order {
                                SortOrder::Ascending => gain,
                                SortOrder::Descending => 1.0 - gain,
                                SortOrder::Unsorted => gain,
                            };
                            (from, to, (500.0 * gain) as u32)
                        })
                        .collect();
                    char_change_counter.move_char += events_len as u32;
                    self.char_states.move_chars(moves, &self.config, device);
                }
            }
        }
    }

    #[inline]
    fn calc_phisical_layout(
        &mut self,
        char_width_calcurator: Arc<dyn CharWidthResolver>,
    ) -> PhysicalLayout {
        calc_editor_layout(
            &self.editor,
            self.max_display_width(),
            &self.config.line_prohibited_chars,
            char_width_calcurator,
            self.preedit.as_ref().map(|p| p.preedit_string()),
        )
    }

    // レイアウト情報から bound の計算を行い更新する
    #[inline]
    fn calc_bound(&mut self, layout: &PhysicalLayout) -> [f32; 2] {
        // update bound
        let (max_col, max_row) = layout
            .chars
            .iter()
            .fold((0.0f32, 0usize), |result, (_, pos)| {
                (
                    result.0.max(layout.column_to_legacy_units(pos.col)),
                    result.1.max(pos.row),
                )
            });
        // 行末にメインキャレットだけある場合に画面外にキャレットがいかないように結果を補正する
        let (max_col, max_row) = (
            max_col.max(layout.column_to_legacy_units(layout.main_caret_pos.col)),
            max_row.max(layout.main_caret_pos.row),
        );
        let [max_x, max_y, _max_z] = Self::get_adjusted_position(
            &self.config,
            CharWidth::Wide, /* この指定に深い意図はない */
            [0.0, 0.0],      /* bound の計算時には考慮不要なのでゼロのベクトルを渡す */
            [max_col, max_row as f32],
        );
        // get_adjusted_position は「最後のセルの基準位置」までしか返さないため、
        // 1セル分の実サイズを加算して外接矩形としての bound を作る。
        // これにより 1 行テキストで高さ 0 になる問題や右端の欠落を防ぐ。
        let (cell_width, cell_height) = match self.config.direction {
            Direction::Horizontal => (self.config.col_interval, self.config.row_scale),
            Direction::Vertical => (self.config.row_scale, self.config.col_interval),
        };
        let (max_x, max_y) = (
            (max_x.abs() + cell_width).max(self.config.min_bound.x),
            (max_y.abs() + cell_height).max(self.config.min_bound.y),
        );
        let bound = (max_x.abs(), max_y.abs()).into();
        self.bound.update(bound);
        bound
    }

    // 文字と caret の model 上の x, y の位置を計算
    #[inline]
    fn calc_position(
        &mut self,
        char_width_calcurator: &CharWidthCalculator,
        layout: &PhysicalLayout,
        bound: [f32; 2],
        preedit_chars: &[BufferChar],
    ) {
        // update char position
        layout.chars.iter().for_each(|(c, pos)| {
            let width = char_width_calcurator.get_width(c.c);
            let position = Self::get_adjusted_position(
                &self.config,
                width,
                bound,
                [layout.column_to_legacy_units(pos.col), pos.row as f32],
            );
            let position = Self::apply_render_anchor_offset(&self.config, position);
            self.char_states.update_state(
                c,
                &ViewElementStateUpdateRequest {
                    position: Some(position),
                    scale: Some(self.config.instance_scale()),
                    ..Default::default()
                },
                &self.config,
            )
        });

        layout
            .preedit_chars
            .iter()
            .zip(preedit_chars.iter())
            .for_each(|((_, pos), c)| {
                let width = char_width_calcurator.get_width(c.c);
                let position = Self::get_adjusted_position(
                    &self.config,
                    width,
                    bound,
                    [layout.column_to_legacy_units(pos.col), pos.row as f32],
                );
                let position = Self::apply_render_anchor_offset(&self.config, position);
                self.char_states.update_state(
                    c,
                    &ViewElementStateUpdateRequest {
                        position: Some(position),
                        scale: Some(self.config.instance_scale()),
                        ..Default::default()
                    },
                    &self.config,
                )
            });

        // update caret position
        {
            let position = Self::get_adjusted_position(
                &self.config,
                CARET_WIDTH,
                bound,
                [
                    layout.column_to_legacy_units(layout.main_caret_pos.col),
                    layout.main_caret_pos.row as f32,
                ],
            );
            let position = Self::apply_render_anchor_offset(&self.config, position);
            self.caret_states.update_state_position_and_scale(
                CaretType::Primary,
                position,
                &self.config,
            );
        }
        if let Some(mark_pos) = layout.mark_pos {
            let position = Self::get_adjusted_position(
                &self.config,
                CARET_WIDTH,
                bound,
                [
                    layout.column_to_legacy_units(mark_pos.col),
                    mark_pos.row as f32,
                ],
            );
            let position = Self::apply_render_anchor_offset(&self.config, position);
            self.caret_states.update_state_position_and_scale(
                CaretType::Mark,
                position,
                &self.config,
            );
        }

        if let Some(state) = self.border_states.as_mut() {
            state.update_state([0.0, 0.0, 0.0], bound, &self.config);
        }
    }

    /// レイアウトのセル位置を TextEdit 内の位置に変換する。direction や char_width を考慮している。
    #[inline]
    fn get_adjusted_position(
        config: &TextContext,
        char_width: CharWidth,
        [bound_x, _bound_y]: [f32; 2],
        [x, y]: [f32; 2],
    ) -> [f32; 3] {
        let x = (x / 2.0 + char_width.left()) * config.col_interval;
        let y = y * config.row_interval;
        match config.direction {
            Direction::Horizontal => [x, -y, 0.0],
            Direction::Vertical => [bound_x - y, -x, 0.0],
        }
    }

    /// レンダリングアンカーのオフセットを適用する
    #[inline]
    fn apply_render_anchor_offset(config: &TextContext, [x, y, z]: [f32; 3]) -> [f32; 3] {
        match config.direction {
            Direction::Horizontal => [x + config.col_interval * 0.5, y - config.row_scale * 0.5, z],
            Direction::Vertical => [x - config.row_scale * 0.5, y - config.col_interval * 0.5, z],
        }
    }

    #[inline]
    fn model_attributes(&self) -> ModelAttributes {
        let [bound_x, bound_y] = &self.bound.current();
        let center = (bound_x / 2.0, -bound_y / 2.0).into();
        let current_position: Vec3 = self.position.current().into();
        ModelAttributes {
            position: current_position,
            rotation: Quat::from_array(self.rotation.current()),
            center,
            world_scale: self.world_scale,
        }
    }

    // 文字と caret の GPU で描画すべき位置やモーションを計算する
    #[inline]
    fn calc_instance_positions(&mut self) {
        let bound_in_animation = self.bound.in_animation();
        let position_in_animation = self.position.in_animation();
        let rotataion_in_animation = self.rotation.in_animation();
        let update_environment = self.config_updated
            || position_in_animation
            || bound_in_animation
            || rotataion_in_animation;

        let model_attributes = self.model_attributes();

        // update caret
        self.caret_states
            .update_instances(update_environment, &model_attributes, &self.config);

        // update chars
        self.char_states
            .update_instances(update_environment, &model_attributes);

        // update border
        if let Some(state) = self.border_states.as_mut() {
            state.update_instances(update_environment, &model_attributes);
        }
        for (_, state) in self.retiring_borders.iter_mut() {
            state.update_instances(update_environment, &model_attributes);
        }
    }

    fn max_display_width(&self) -> usize {
        (self.config.max_col as f32 / self.config.col_interval).abs() as usize
    }

    fn collect_preedit_chars(
        &self,
        layout: &PhysicalLayout,
    ) -> (Vec<BufferChar>, BTreeSet<BufferChar>, bool) {
        let Some(preedit) = self.preedit.as_ref() else {
            return (vec![], BTreeSet::new(), false);
        };

        let preedit_string = preedit.preedit_string();
        if preedit_string.is_empty() {
            return (vec![], BTreeSet::new(), false);
        }

        let has_selection = matches!(preedit.selection, Some((start, end)) if start != end);
        let ui_indexes: BTreeSet<_> = preedit.ui_bracket_char_indexes().into_iter().collect();
        let mut ui_chars = BTreeSet::new();
        let chars = layout
            .preedit_chars
            .iter()
            .zip(preedit_string.chars())
            .enumerate()
            .map(|(index, ((_, pos), c))| {
                let buffer_char = BufferChar {
                    position: CellPosition {
                        row: pos.row,
                        col: pos.col,
                    },
                    c,
                };
                if ui_indexes.contains(&index) {
                    ui_chars.insert(buffer_char);
                }
                buffer_char
            })
            .collect();
        (chars, ui_chars, has_selection)
    }

    pub(crate) fn set_world_scale(&mut self, world_scale: [f32; 2]) {
        self.world_scale = world_scale;
    }

    pub(crate) fn set_overlay_geometry(&mut self, position: Vec3, scale: f32) {
        self.position
            .update_duration_and_easing_func(web_time::Duration::ZERO, nenobi::functions::sin_out);
        self.bound
            .update_duration_and_easing_func(web_time::Duration::ZERO, nenobi::functions::sin_out);
        if self.world_scale != [scale; 2] {
            self.set_world_scale([scale; 2]);
            self.config_updated = true;
        }
        self.set_position(position);
    }

    #[inline]
    fn highlight(&mut self) {
        use crate::ui_context::HighlightMode;

        if self.config.highlight_mode != HighlightMode::Markdown {
            return;
        }

        // ハイライト情報を取得し、範囲順にソート
        let mut highlight_ranges: Vec<_> = highlighter::markdown_highlight(
            &self.editor.to_buffer_string(),
            &highlighter::settings::HighlightSettings::default(),
        )
        .into_iter()
        .map(|(category, range)| {
            let attr = match category.as_str() {
                "markdown.emphasis" => CharAttribute::new(ThemedColor::Cyan, Decoration::None),
                "markdown.list" => CharAttribute::new(ThemedColor::Cyan, Decoration::None),
                "markdown.literal" => CharAttribute::new(ThemedColor::Cyan, Decoration::None),
                "markdown.reference" => CharAttribute::new(ThemedColor::Magenta, Decoration::None),
                "markdown.strong" => CharAttribute::new(ThemedColor::Green, Decoration::None),
                "markdown.title" => CharAttribute::new(ThemedColor::Green, Decoration::None),
                "markdown.uri" => CharAttribute::new(ThemedColor::Magenta, Decoration::None),
                "markdown.checked" => CharAttribute::new(ThemedColor::Green, Decoration::None),
                "markdown.unchecked" => CharAttribute::new(ThemedColor::Yellow, Decoration::None),
                "markdown.block_quote" => {
                    CharAttribute::new(ThemedColor::TextComment, Decoration::None)
                }
                "comment" => CharAttribute::new(ThemedColor::TextComment, Decoration::None),
                "constant" => CharAttribute::new(ThemedColor::Blue, Decoration::None),
                "constant.builtin" => CharAttribute::new(ThemedColor::Blue, Decoration::None),
                "escape" => CharAttribute::new(ThemedColor::TextComment, Decoration::None),
                "string.escape" => CharAttribute::new(ThemedColor::TextComment, Decoration::None),
                "number" => CharAttribute::new(ThemedColor::Green, Decoration::None),
                "string" => CharAttribute::new(ThemedColor::Green, Decoration::None),
                "attribute" => CharAttribute::new(ThemedColor::Yellow, Decoration::None),
                "function" => CharAttribute::new(ThemedColor::Cyan, Decoration::None),
                "function.builtin" => CharAttribute::new(ThemedColor::Cyan, Decoration::None),
                "function.macro" => CharAttribute::new(ThemedColor::Cyan, Decoration::None),
                "function.method" => CharAttribute::new(ThemedColor::Cyan, Decoration::None),
                "identifier" => CharAttribute::new(ThemedColor::Cyan, Decoration::None),
                "keyword" => CharAttribute::new(ThemedColor::Blue, Decoration::None),
                "label" => CharAttribute::new(ThemedColor::TextComment, Decoration::None),
                "operator" => CharAttribute::new(ThemedColor::TextEmphasized, Decoration::None),
                "property" => CharAttribute::new(ThemedColor::Yellow, Decoration::None),
                "punctuation.bracket" => CharAttribute::new(ThemedColor::Cyan, Decoration::None),
                "type" => CharAttribute::new(ThemedColor::Green, Decoration::None),
                "type.builtin" => CharAttribute::new(ThemedColor::Green, Decoration::None),
                "variable" => CharAttribute::new(ThemedColor::Yellow, Decoration::None),
                "variable.builtin" => CharAttribute::new(ThemedColor::Yellow, Decoration::None),
                "variable.parameter" => CharAttribute::new(ThemedColor::Yellow, Decoration::None),
                _ => CharAttribute::default(),
            };
            (range, attr)
        })
        .filter(|(_, attr)| *attr != CharAttribute::default())
        .collect();

        // 範囲の開始位置でソート
        highlight_ranges.sort_by_key(|(range, _)| range.start);

        // 一回のループで処理
        let mut position = 0;
        let mut highlight_index = 0;

        for line in self.editor.buffer_chars().iter() {
            for c in line.iter() {
                let mut attr = CharAttribute::default();

                // 現在の位置に適用されるハイライトを検索
                while highlight_index < highlight_ranges.len() {
                    let (range, highlight_attr) = &highlight_ranges[highlight_index];
                    if range.start > position {
                        break;
                    }
                    if range.contains(&position) && attr == CharAttribute::default() {
                        attr = *highlight_attr;
                    }
                    if range.end <= position {
                        highlight_index += 1;
                    } else {
                        break;
                    }
                }

                // TODO decoration の対応
                let CharAttribute { color, .. } = attr;

                let request = &ViewElementStateUpdateRequest {
                    base_color: Some(color),
                    ..Default::default()
                };

                self.char_states.update_state(c, request, &self.config);

                position += 1;
            }
            position += 1; // 改行文字分
        }
    }

    #[inline]
    fn reset_highlight(&mut self) {
        let default_text = &ViewElementStateUpdateRequest {
            base_color: Some(ThemedColor::Text),
            ..Default::default()
        };
        self.editor.buffer_chars().iter().flatten().for_each(|c| {
            self.char_states.update_state(c, default_text, &self.config);
        });
    }
}

#[cfg(test)]
impl TextEdit {
    pub(crate) fn with_test_chars(position: Vec3, characters: &[(char, Vec3)]) -> Self {
        Self::with_test_chars_and_bound(
            position,
            characters,
            TextContext::default().min_bound.into(),
        )
    }

    pub(crate) fn with_test_chars_and_bound(
        position: Vec3,
        characters: &[(char, Vec3)],
        bound: [f32; 2],
    ) -> Self {
        let mut model = Self {
            position: position.into(),
            bound: bound.into(),
            ..Default::default()
        };
        model.editor_operation(&EditorOperation::InsertString(
            characters.iter().map(|(c, _)| *c).collect(),
        ));
        let attributes = model.model_attributes();
        for (character, (_, world_position)) in model
            .editor
            .buffer_chars()
            .into_iter()
            .flatten()
            .zip(characters.iter().filter(|(c, _)| *c != '\n'))
        {
            let local = *world_position - attributes.position + attributes.center.extend(0.0);
            model
                .char_states
                .add_test_char(character, local, &model.config);
        }
        model
    }

    pub(crate) fn with_test_caret(position: Vec3) -> Self {
        let mut position: EasingPointN<3> = position.into();
        position
            .update_duration_and_easing_func(web_time::Duration::ZERO, nenobi::functions::sin_out);
        Self {
            position,
            bound: [4.0, 4.0].into(),
            caret_states: CaretStates::with_test_caret([1.0, -1.0, 0.0], [1.0, 1.0]),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod font_change_tests {
    use super::*;

    #[test]
    fn pointer_rows_follow_vertical_text_and_model_rotation() {
        use font_rasterizer::context::WindowSize;
        use glam::{Mat4, Vec2};

        let mut model = TextEdit::with_test_chars_and_bound(
            Vec3::new(0.0, 0.0, -1.0),
            &[
                ('a', Vec3::new(1.0, 1.0, -1.0)),
                ('\n', Vec3::ZERO),
                ('b', Vec3::new(0.0, -1.0, -1.0)),
                ('\n', Vec3::ZERO),
                ('c', Vec3::new(-1.0, 1.0, -1.0)),
            ],
            [4.0, 4.0],
        );
        model.config.direction = Direction::Vertical;
        model.rotation = Quat::from_rotation_z(0.3).to_array().into();
        let attributes = model.model_attributes();
        let query = |local: Vec3| {
            let world =
                attributes.rotation * local - attributes.center.extend(0.0) + attributes.position;
            ClickQuery::new(
                Vec2::new(10.0 + world.x, 10.0 - world.y) * 50.0,
                WindowSize::new(1000, 1000),
                Mat4::from_scale(Vec3::new(0.1, 0.1, -0.1)),
            )
        };
        assert_eq!(
            model.pointer_row(&query(Vec3::new(2.0, -0.5, 0.0))),
            Some(1)
        );
        assert_eq!(
            model.pointer_row(&query(Vec3::new(1.0, -3.0, 0.0))),
            Some(2)
        );
        assert_eq!(model.pointer_row(&query(Vec3::new(5.0, -2.0, 0.0))), None);
    }

    #[test]
    fn ime_cursor_area_matches_target_rotated_caret_and_vertical_scale() {
        for direction in [Direction::Horizontal, Direction::Vertical] {
            let mut text_edit = TextEdit {
                config: TextContext {
                    direction,
                    col_scale: 0.5,
                    row_scale: 1.5,
                    ..Default::default()
                },
                position: [3.0, 4.0, 0.0].into(),
                rotation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
                    .to_array()
                    .into(),
                bound: [8.0, 6.0].into(),
                world_scale: [2.0, 1.0],
                ..Default::default()
            };
            text_edit.caret_states =
                CaretStates::with_test_caret([2.0, -1.0, 0.0], text_edit.config.instance_scale());
            let ime_area = text_edit.ime_cursor_area().unwrap();
            let area = ime_area.corners;
            let center = area.into_iter().sum::<Vec3>() / 4.0;
            let scale = text_edit.config.instance_scale();
            let line_size = glam::Vec2::from_array(scale) * glam::Vec2::from_array([2.0, 1.0]);
            // キャレット位置（挿入位置）を通る、行（縦書きでは列）方向に幅 0 の矩形になる。
            // 90 度回転しているので、縦書きの右方向へのずらしはワールドの +Y になる
            let (shift, screen_offset_x, width, height) = match direction {
                Direction::Horizontal => (0.0, 0.0, 0.0, line_size.y),
                Direction::Vertical => {
                    (line_size.x, VERTICAL_IME_SCREEN_OFFSET_X, line_size.x, 0.0)
                }
            };
            assert!((center - Vec3::new(1.0, 2.0 + shift, 0.0)).length() < 1e-5);
            assert!((ime_area.caret - Vec3::new(1.0, 2.0, 0.0)).length() < 1e-5);
            assert_eq!(
                ime_area.screen_offset,
                glam::Vec2::new(screen_offset_x, 0.0)
            );
            assert!(((area[1] - area[0]).length() - width).abs() < 1e-5);
            assert!(((area[2] - area[1]).length() - height).abs() < 1e-5);

            text_edit.position.update_duration_and_easing_func(
                web_time::Duration::from_secs(3600),
                nenobi::functions::sin_out,
            );
            text_edit.set_position(Vec3::new(30.0, 40.0, 0.0));
            let moved = text_edit.ime_cursor_area().unwrap().corners;
            assert!((moved[0] - area[0] - Vec3::new(27.0, 36.0, 0.0)).length() < 1e-4);
            text_edit.config.hyde_caret = true;
            assert!(text_edit.ime_cursor_area().is_none());
        }
    }

    #[test]
    fn font_change_invalidates_text_layout_without_editing() {
        let mut text_edit = TextEdit {
            buffer_updated: false,
            text_updated: false,
            config_updated: false,
            ..Default::default()
        };

        assert!(!text_edit.needs_layout_update(false));
        assert!(text_edit.needs_layout_update(true));
        assert!(!text_edit.buffer_updated);
        assert!(!text_edit.text_updated);
        assert!(!text_edit.config_updated);
        assert!(!text_edit.needs_layout_update(false));

        text_edit.buffer_updated = true;
        assert!(text_edit.needs_layout_update(false));
        text_edit.buffer_updated = false;
        text_edit.config_updated = true;
        assert!(text_edit.needs_layout_update(false));
    }
}
