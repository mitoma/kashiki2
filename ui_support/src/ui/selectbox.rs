use std::sync::{Arc, mpsc::Sender};

use glam::{Quat, Vec3};
use log::info;
use similar::{ChangeTag, capture_diff_slices};
use stroke_parser::Action;
use text_buffer::action::EditorOperation;

use font_rasterizer::{
    char_width_calcurator::CharWidthCalculator, glyph_instances::GlyphInstances,
    vector_instances::VectorInstances,
};

use crate::editor_settings::EditorTextContextProfile;
use crate::ui::StackLayout;
use crate::ui_context::{CharEasingsPreset, UiContext};

use crate::{
    layout_engine::{
        ClickQuery, ClickTarget, DebugModelDetails, DebugModelNode, DebugSelectBoxSnapshot, Model,
        ModelBorder,
    },
    ui_context::TextContext,
};

use super::{select_option::SelectOption, textedit::TextEdit};

const TITLE_TEXT_INDEX: usize = 0;
const SEARCH_TEXT_INDEX: usize = 1;
const SELECT_ITEMS_TEXT_INDEX: usize = 2;

pub struct SelectBox {
    current_selection: usize,
    options: Vec<SelectOption>,
    //title_text_edit: TextEdit,
    //search_text_edit: TextEdit,
    //select_items_text_edit: TextEdit,
    layout: StackLayout,
    action_queue_sender: Sender<Action>,
    char_width_calcurator: Arc<CharWidthCalculator>,
    show_action_name: bool,
    cancellable: bool,
    max_line: usize,
    visible_start: usize,
}

impl SelectBox {
    fn search_context(context: &UiContext) -> TextContext {
        context.text_context(EditorTextContextProfile::SelectBoxSearch)
    }

    fn text_context(context: &UiContext) -> TextContext {
        context.text_context(EditorTextContextProfile::SelectBoxItem)
    }

    pub fn new(
        context: &UiContext,
        message: String,
        options: Vec<SelectOption>,
        default_narrow: Option<String>,
    ) -> Self {
        Self::inner_new(context, message, options, default_narrow, true, true)
    }

    pub fn new_without_action_name(
        context: &UiContext,
        message: String,
        options: Vec<SelectOption>,
        default_narrow: Option<String>,
    ) -> Self {
        Self::inner_new(context, message, options, default_narrow, false, true)
    }

    pub fn without_cancellable(self) -> Self {
        Self {
            cancellable: false,
            ..self
        }
    }

    fn inner_new(
        context: &UiContext,
        message: String,
        options: Vec<SelectOption>,
        default_narrow: Option<String>,
        show_action_name: bool,
        cancellable: bool,
    ) -> Self {
        let mut layout = StackLayout::new(context.global_direction());

        let title_text_edit = {
            let mut text_edit =
                TextEdit::new(context.text_context(EditorTextContextProfile::ModalLabel));
            text_edit.editor_operation(&EditorOperation::InsertString(message));
            text_edit
        };
        layout.add_model(Box::new(title_text_edit));

        let search_text_edit = {
            let mut text_edit = TextEdit::new(Self::search_context(context));
            if let Some(default_narrow) = default_narrow {
                text_edit.editor_operation(&EditorOperation::InsertString(format!(
                    "{} ",
                    default_narrow
                )));
            }
            text_edit
        };
        layout.add_model(Box::new(search_text_edit));

        let select_items_text_edit = TextEdit::new(Self::text_context(context));
        layout.add_model(Box::new(select_items_text_edit));
        layout.set_focus_model_index(SEARCH_TEXT_INDEX, false);

        let mut result = Self {
            current_selection: 0,
            options,
            layout,
            action_queue_sender: context.action_sender(),
            char_width_calcurator: context.char_width_calcurator().clone(),
            show_action_name,
            cancellable,
            max_line: 10,
            visible_start: 0,
        };
        result.update_select_items_text_edit();
        result.update_current_selection();
        result.update(context);
        result
    }

    fn title_text_edit(&self) -> &dyn Model {
        self.layout.models()[TITLE_TEXT_INDEX].as_ref()
    }

    fn search_text_edit(&self) -> &dyn Model {
        self.layout.models()[SEARCH_TEXT_INDEX].as_ref()
    }

    fn search_text_edit_mut(&mut self) -> &mut dyn Model {
        self.layout.models_mut()[SEARCH_TEXT_INDEX].as_mut()
    }

    fn select_items_text_edit_mut(&mut self) -> &mut dyn Model {
        self.layout.models_mut()[SELECT_ITEMS_TEXT_INDEX].as_mut()
    }

    fn narrowd_options(&self) -> Vec<&SelectOption> {
        let text = self.search_text_edit().to_string();
        let search_keywords = text.split_whitespace().collect::<Vec<_>>();
        if search_keywords.is_empty() {
            return self.options.iter().collect::<Vec<_>>();
        }
        self.options
            .iter()
            .filter(|op| {
                if self.show_action_name {
                    op.contains_all(&search_keywords)
                } else {
                    op.contains_all_for_short(&search_keywords)
                }
            })
            .collect::<Vec<_>>()
    }

    fn max_options_len(&self) -> usize {
        self.options
            .iter()
            .map(|opt| self.char_width_calcurator.len(&opt.option_string(0)))
            .max()
            .unwrap_or(0)
    }

    fn max_narrowd_options_len(&self) -> usize {
        self.narrowd_options()
            .iter()
            .map(|opt| self.char_width_calcurator.len(&opt.option_string(0)))
            .max()
            .unwrap_or(0)
    }

    fn update_select_items_text_edit(&mut self) {
        if self.current_selection >= self.narrowd_options().len() {
            self.current_selection = 0;
        }
        let max_options_len = self.max_options_len();
        let current_text: Vec<String> = self
            .select_items_text_edit_mut()
            .to_string()
            .lines()
            .map(|s| s.to_owned())
            .collect();
        let next_text: Vec<String> = self
            .narrowd_options()
            .iter()
            .map(|s| {
                if self.show_action_name {
                    // option 毎に文字列をキャッシュするとかもう少し効率のいい方法はあるだろうけど
                    // 今はめんどいのでこれぐらい雑に済ませておく
                    s.option_string(
                        max_options_len
                                    - self.char_width_calcurator.len(&s.option_string(0))
                                    + /* メニューにちょっと余裕を持たせる */2,
                    )
                } else {
                    s.option_string_short()
                }
            })
            .collect();
        let next_text_line_count = next_text.len();
        let next_text = if next_text_line_count > self.max_line {
            // current_selection が max_line より小さい場合は先頭から max_line 行分
            // current_selection が最後から max_line より小さい場合は最後から max_line 行分
            // current_selection を中心に max_line 行分だけ表示する
            let start = if self.current_selection < self.max_line / 2 {
                0
            } else if next_text_line_count - self.current_selection <= self.max_line / 2 {
                next_text_line_count - self.max_line
            } else {
                self.current_selection - (self.max_line / 2)
            };
            let end = (start + self.max_line).min(next_text_line_count);
            self.visible_start = start;
            next_text[start..end].to_vec()
        } else {
            self.visible_start = 0;
            next_text
        };

        let diff = capture_diff_slices(similar::Algorithm::Patience, &current_text, &next_text);

        // まずはバッファの先頭に移動しておく
        self.select_items_text_edit_mut()
            .editor_operation(&EditorOperation::BufferHead);
        info!("------------");
        for change in diff
            .iter()
            .flat_map(|d| d.iter_changes(&current_text, &next_text))
        {
            info!("change: {:?}", change);
            match change.tag() {
                ChangeTag::Equal => {
                    // 同じ場合は次の行に移動する
                    self.select_items_text_edit_mut()
                        .editor_operation(&EditorOperation::Next);
                }
                ChangeTag::Insert => {
                    // 追加の場合はそのまま挿入する
                    self.select_items_text_edit_mut().editor_operation(
                        &EditorOperation::InsertString(change.value().trim().to_owned()),
                    );
                    self.select_items_text_edit_mut()
                        .editor_operation(&EditorOperation::InsertEnter);
                }
                ChangeTag::Delete => {
                    // 削除の場合は削除する
                    self.select_items_text_edit_mut()
                        .editor_operation(&EditorOperation::Mark);
                    self.select_items_text_edit_mut()
                        .editor_operation(&EditorOperation::Last);
                    self.select_items_text_edit_mut()
                        .editor_operation(&EditorOperation::Cut(|_| {}));
                    self.select_items_text_edit_mut()
                        .editor_operation(&EditorOperation::Delete);
                }
            }
        }
        self.select_items_text_edit_mut()
            .editor_operation(&EditorOperation::BufferHead);
    }

    fn selection_offset(&self) -> usize {
        self.current_selection - self.visible_start
    }

    fn hovered_selection(&self, query: &ClickQuery) -> Option<usize> {
        let row = self.layout.models()[SELECT_ITEMS_TEXT_INDEX].pointer_row(query)?;
        let selection = self.visible_start + row;
        (row < self.max_line && selection < self.narrowd_options().len()).then_some(selection)
    }

    fn update_current_selection(&mut self) {
        self.select_items_text_edit_mut()
            .editor_operation(&EditorOperation::UnMark);
        self.select_items_text_edit_mut()
            .editor_operation(&EditorOperation::BufferHead);
        for _ in 0..(self.selection_offset()) {
            self.select_items_text_edit_mut()
                .editor_operation(&EditorOperation::Next);
        }
        self.select_items_text_edit_mut()
            .editor_operation(&EditorOperation::Last);
        self.select_items_text_edit_mut()
            .editor_operation(&EditorOperation::Mark);
        self.select_items_text_edit_mut()
            .editor_operation(&EditorOperation::Head);
    }

    #[inline]
    fn previous_operation(&mut self) {
        if self.max_narrowd_options_len() == 0 {
            return;
        }
        let narrowed_options_len = self.narrowd_options().len();
        self.current_selection =
            (self.current_selection + narrowed_options_len - 1) % narrowed_options_len;
        self.update_select_items_text_edit()
    }

    #[inline]
    fn next_operation(&mut self) {
        if self.max_narrowd_options_len() == 0 {
            return;
        }
        let narrowed_options_len = self.narrowd_options().len();
        self.current_selection = (self.current_selection + 1) % narrowed_options_len;
        self.update_select_items_text_edit()
    }
}

impl Model for SelectBox {
    fn set_position(&mut self, position: Vec3) {
        self.layout.set_position(position);
    }

    fn position(&self) -> Vec3 {
        self.layout.position()
    }

    fn last_position(&self) -> Vec3 {
        self.layout.last_position()
    }

    fn focus_position(&self) -> Vec3 {
        self.layout.focus_position()
    }

    fn ime_cursor_area(&self) -> Option<crate::layout_engine::ImeCursorArea> {
        self.layout.ime_cursor_area()
    }

    fn set_rotation(&mut self, rotation: Quat) {
        self.layout.set_rotation(rotation);
    }

    fn rotation(&self) -> Quat {
        self.layout.rotation()
    }

    fn bound(&self) -> (f32, f32) {
        self.layout.bound()
    }

    fn surface_instances(&self) -> Vec<&VectorInstances<String>> {
        self.layout.surface_instances()
    }

    fn set_surface_style(&mut self, surface_style: crate::layout_engine::ModelSurfaceStyle) {
        self.layout.set_surface_style(surface_style);
    }

    fn surface_style(&self) -> crate::layout_engine::ModelSurfaceStyle {
        self.layout.surface_style()
    }

    fn glyph_instances(&self) -> Vec<&GlyphInstances> {
        self.layout.glyph_instances()
    }

    fn vector_instances(&self) -> Vec<&VectorInstances<String>> {
        self.layout.vector_instances()
    }

    fn update(&mut self, context: &UiContext) {
        self.layout.update(context);
    }

    fn editor_operation(&mut self, op: &EditorOperation) {
        let narrowed_options_len = self.narrowd_options().len();
        match op {
            EditorOperation::InsertChar(_)
            | EditorOperation::InsertString(_)
            | EditorOperation::Backspace
            | EditorOperation::BackspaceWord
            | EditorOperation::Delete
            | EditorOperation::DeleteWord => {
                self.search_text_edit_mut().editor_operation(op);
                self.update_select_items_text_edit();
            }
            EditorOperation::Head
            | EditorOperation::Last
            | EditorOperation::Forward
            | EditorOperation::ForwardWord
            | EditorOperation::Back
            | EditorOperation::BackWord => self.search_text_edit_mut().editor_operation(op),
            // search_items_text_edit に対して操作を行う
            EditorOperation::Previous => {
                self.previous_operation();
            }
            EditorOperation::Next => {
                self.next_operation();
            }
            EditorOperation::BufferHead => {
                self.current_selection = 0;
                self.update_select_items_text_edit();
            }
            EditorOperation::BufferLast => {
                self.current_selection = narrowed_options_len - 1;
                self.update_select_items_text_edit();
            }
            EditorOperation::InsertEnter => {
                if let Some(option) = self.narrowd_options().get(self.current_selection) {
                    self.action_queue_sender
                        .send(Action::new_command("world", "remove-current"))
                        .unwrap();
                    option
                        .actions
                        .iter()
                        .for_each(|action| self.action_queue_sender.send(action.clone()).unwrap())
                }
                // Option がない場合は何もしない
                // TODO 何かしらのエラーメッセージを出すべきか？
            }
            // unmark を使っているのがなんか変な気はするなぁ
            EditorOperation::UnMark if self.cancellable => {
                self.action_queue_sender
                    .send(Action::new_command("world", "remove-current"))
                    .unwrap();
            }
            _ => (),
        }
        self.update_current_selection();
    }

    fn click_target(&mut self, query: &ClickQuery) -> Option<ClickTarget<'_>> {
        if let Some(selection) = self.hovered_selection(query) {
            let target = self.select_items_text_edit_mut().click_target(query)?;
            let distance_squared = target.distance_squared;
            let mut character = target.character;
            character.position.row = selection - self.visible_start;
            Some(ClickTarget {
                distance_squared,
                character,
                model: self,
            })
        } else {
            self.search_text_edit_mut().click_target(query)
        }
    }

    fn pointer_hover(&mut self, query: &ClickQuery) -> bool {
        if let Some(selection) = self.hovered_selection(query)
            && self.current_selection != selection
        {
            self.current_selection = selection;
            self.update_current_selection();
            return true;
        }
        false
    }

    fn model_operation(
        &mut self,
        op: &crate::layout_engine::ModelOperation,
    ) -> crate::layout_engine::ModelOperationResult {
        match op {
            crate::layout_engine::ModelOperation::MoveToClick(character) => {
                let selection = self.visible_start + character.position.row;
                if selection < self.narrowd_options().len() {
                    self.current_selection = selection;
                    self.editor_operation(&EditorOperation::InsertEnter);
                }
                crate::layout_engine::ModelOperationResult::RequireReLayout
            }
            crate::layout_engine::ModelOperation::MovePhysicalPrevious(_) => {
                self.previous_operation();
                self.update_current_selection();
                crate::layout_engine::ModelOperationResult::RequireReLayout
            }
            crate::layout_engine::ModelOperation::MovePhysicalNext(_) => {
                self.next_operation();
                self.update_current_selection();
                crate::layout_engine::ModelOperationResult::RequireReLayout
            }
            _ => self.layout.model_operation(op),
        }
    }

    fn to_string(&self) -> String {
        [
            self.title_text_edit().to_string(),
            self.search_text_edit().to_string(),
            // options は select_items_text_edit の to_string だけだと最初に絞り込まれていない
            // 選択肢の文字列が出てこないので全選択肢の文字列を出力する
            self.options
                .iter()
                .map(|s| {
                    if self.show_action_name {
                        s.option_string(0)
                    } else {
                        s.option_string_short()
                    }
                })
                .collect::<Vec<String>>()
                .join(""),
        ]
        .concat()
    }

    fn in_animation(&self) -> bool {
        self.layout.in_animation()
    }

    fn set_border(&mut self, border: ModelBorder) {
        self.layout.set_border(border);
    }

    fn border(&self) -> ModelBorder {
        self.layout.border()
    }

    fn set_easing_preset(&mut self, preset: CharEasingsPreset) {
        self.layout.set_easing_preset(preset);
    }

    fn debug_node(&self, camera: &crate::camera::Camera) -> DebugModelNode {
        let position = self.position().to_array();
        let last_position = self.last_position().to_array();
        let focus_position = self.focus_position().to_array();
        let rotation = self.rotation().to_array();
        let bound: [f32; 2] = self.bound().into();
        DebugModelNode::new(
            "SelectBox",
            self.border(),
            position,
            last_position,
            focus_position,
            rotation,
            bound,
            bound,
            self.in_animation(),
            vec![self.layout.debug_node(camera)],
            DebugModelDetails::SelectBox(DebugSelectBoxSnapshot {
                current_selection: self.current_selection,
                option_count: self.options.len(),
                narrowed_option_count: self.narrowd_options().len(),
                show_action_name: self.show_action_name,
                cancellable: self.cancellable,
                max_line: self.max_line,
            }),
            camera,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use font_rasterizer::{context::WindowSize, glyph_vertex_buffer::Direction};
    use glam::{Mat4, Vec2};
    use std::sync::mpsc::{self, Receiver};

    fn select_box(option_count: usize) -> (SelectBox, Receiver<Action>) {
        let (sender, receiver) = mpsc::channel();
        let mut layout = StackLayout::new(Direction::Horizontal);
        layout.add_model(Box::new(TextEdit::default()));
        layout.add_model(Box::new(TextEdit::default()));
        layout.add_model(Box::new(TextEdit::with_test_chars_and_bound(
            Vec3::new(0.0, 0.0, -1.0),
            &[
                ('a', Vec3::new(-3.0, 1.0, -1.0)),
                ('\n', Vec3::ZERO),
                ('b', Vec3::new(2.0, 0.0, -1.0)),
                ('\n', Vec3::ZERO),
                ('c', Vec3::new(-3.0, -1.0, -1.0)),
            ],
            [8.0, 4.0],
        )));
        (
            SelectBox {
                current_selection: 0,
                options: (0..option_count)
                    .map(|index| {
                        SelectOption::new(
                            format!("option {index}"),
                            Action::new_command("test", &format!("option-{index}")),
                        )
                    })
                    .collect(),
                layout,
                action_queue_sender: sender,
                char_width_calcurator: Arc::new(CharWidthCalculator::new(Arc::new(vec![]))),
                show_action_name: false,
                cancellable: true,
                max_line: 10,
                visible_start: 0,
            },
            receiver,
        )
    }

    fn query(x: f32, y: f32) -> ClickQuery {
        ClickQuery::new(
            Vec2::new((x + 10.0) * 50.0, (10.0 - y) * 50.0),
            WindowSize::new(1000, 1000),
            Mat4::from_scale(Vec3::new(0.1, 0.1, -0.1)),
        )
    }

    #[test]
    fn hover_selects_row_without_executing_or_scrolling() {
        let (mut model, receiver) = select_box(20);
        model.visible_start = 5;
        model.current_selection = 5;
        assert!(model.pointer_hover(&query(3.0, -1.0)));
        assert_eq!(model.current_selection, 7);
        assert_eq!(model.visible_start, 5);
        assert_eq!(model.selection_offset(), 2);
        assert!(!model.pointer_hover(&query(3.0, -1.0)));
        assert!(!model.pointer_hover(&query(5.0, 0.0)));
        assert!(!model.pointer_hover(&query(0.0, 4.0)));
        assert_eq!(model.current_selection, 7);
        assert!(receiver.try_recv().is_err());
        model.editor_operation(&EditorOperation::Next);
        assert_eq!(model.current_selection, 8);
        assert_eq!(model.visible_start, 3);
    }

    #[test]
    fn click_executes_pointed_row_without_prior_hover() {
        let (mut model, receiver) = select_box(3);
        let target = model.click_target(&query(-3.0, 0.0)).unwrap();
        target
            .model
            .model_operation(&crate::layout_engine::ModelOperation::MoveToClick(
                target.character,
            ));
        assert_eq!(model.current_selection, 1);
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            vec![
                Action::new_command("world", "remove-current"),
                Action::new_command("test", "option-1"),
            ]
        );
    }

    #[test]
    fn hover_and_click_use_filtered_options_and_ignore_empty_results() {
        let (mut model, receiver) = select_box(20);
        model
            .search_text_edit_mut()
            .editor_operation(&EditorOperation::InsertString("option 1".into()));
        model.visible_start = 2;
        model.current_selection = 2;
        assert!(model.pointer_hover(&query(0.0, -1.0)));
        assert_eq!(model.current_selection, 4);
        let target = model.click_target(&query(0.0, -1.0)).unwrap();
        target
            .model
            .model_operation(&crate::layout_engine::ModelOperation::MoveToClick(
                target.character,
            ));
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            vec![
                Action::new_command("world", "remove-current"),
                Action::new_command("test", "option-13"),
            ]
        );
        model
            .search_text_edit_mut()
            .editor_operation(&EditorOperation::InsertString("missing".into()));
        assert!(!model.pointer_hover(&query(0.0, 0.0)));
        assert!(model.click_target(&query(0.0, 0.0)).is_none());
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn world_routes_hover_only_to_top_modal() {
        use crate::layout_engine::{DefaultWorld, World};

        let size = WindowSize::new(1000, 1000);
        let mut world = DefaultWorld::new(size);
        let (background, background_receiver) = select_box(3);
        let (lower_modal, lower_receiver) = select_box(3);
        let (top_modal, top_receiver) = select_box(3);
        world.add(Box::new(background));
        world.add_modal(Box::new(lower_modal));
        world.add_modal(Box::new(top_modal));
        let point = world
            .camera()
            .build_view_projection_matrix()
            .project_point3(Vec3::new(0.0, 0.0, -1.0));
        world.pointer_hover(Vec2::new(1.0 + point.x, 1.0 - point.y) * 500.0, size);
        world.editor_operation(&EditorOperation::InsertEnter);
        assert_eq!(
            top_receiver.try_iter().collect::<Vec<_>>(),
            vec![
                Action::new_command("world", "remove-current"),
                Action::new_command("test", "option-1"),
            ]
        );
        assert!(lower_receiver.try_recv().is_err());
        assert!(background_receiver.try_recv().is_err());
    }
}
