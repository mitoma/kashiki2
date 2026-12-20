use std::{
    collections::BTreeSet,
    sync::{Arc, mpsc::Sender},
};

use glam::{Quat, Vec3};
use similar::{ChangeTag, capture_diff_slices};
use stroke_parser::Action;
use text_buffer::{
    action::EditorOperation,
    caret::{Caret, CaretType},
};

use font_rasterizer::{
    char_width_calcurator::CharWidthCalculator, glyph_instances::GlyphInstances,
    glyph_vertex_buffer::Direction, vector_instances::VectorInstances,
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

use super::{
    select_option::{SEARCH_EXCERPT_CHARS, SelectOption},
    textedit::TextEdit,
};

const TITLE_TEXT_INDEX: usize = 0;
const SEARCH_TEXT_INDEX: usize = 1;
const SELECT_ITEMS_TEXT_INDEX: usize = 2;
const SEARCH_EXCERPT_SEPARATOR: &str = " — ";

type SelectionAction = Box<dyn Fn(&[usize]) -> Action>;

#[derive(Default)]
struct MultiSelection {
    checked: BTreeSet<usize>,
    confirm: Option<SelectionAction>,
}

impl MultiSelection {
    fn marker(&self, index: usize) -> char {
        if self.checked.contains(&index) {
            'x'
        } else {
            ' '
        }
    }
}

pub struct SelectBox {
    current_selection: usize,
    options: Vec<SelectOption>,
    multi_selection: Option<MultiSelection>,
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
    pending_excerpt_glyphs: String,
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
        Self::inner_new(context, message, options, default_narrow, true, None)
    }

    pub fn new_without_action_name(
        context: &UiContext,
        message: String,
        options: Vec<SelectOption>,
        default_narrow: Option<String>,
    ) -> Self {
        Self::inner_new(context, message, options, default_narrow, false, None)
    }

    /// Space またはクリックで選択を切り替え、Enter で確定する複数選択。
    ///
    /// 初期状態は全項目未選択。絞り込みで隠れた選択も保持する。
    /// 確定時はモーダルを閉じ、選択項目のアクションを元の項目順に送信する。
    /// 未選択で確定した場合はモーダルを閉じるだけで、キャンセル時も実行しない。
    pub fn new_multi_select(
        context: &UiContext,
        message: String,
        options: Vec<SelectOption>,
        default_narrow: Option<String>,
    ) -> Self {
        Self::inner_new(
            context,
            message,
            options,
            default_narrow,
            true,
            Some(MultiSelection::default()),
        )
    }

    /// アクション名を表示しない複数選択。操作・確定方法は `new_multi_select` と同じ。
    pub fn new_multi_select_without_action_name(
        context: &UiContext,
        message: String,
        options: Vec<SelectOption>,
        default_narrow: Option<String>,
    ) -> Self {
        Self::inner_new(
            context,
            message,
            options,
            default_narrow,
            false,
            Some(MultiSelection::default()),
        )
    }

    /// 表示名と初期チェック状態を持つ選択肢から、確定時に一つのアクションを作る。
    ///
    /// `confirm` には元の選択肢順でインデックスを渡す。未選択なら空、キャンセルなら呼ばない。
    pub fn new_multi_select_with_confirmation(
        context: &UiContext,
        message: String,
        options: Vec<(String, bool)>,
        confirm: impl Fn(&[usize]) -> Action + 'static,
    ) -> Self {
        let mut selection = MultiSelection {
            confirm: Some(Box::new(confirm)),
            ..MultiSelection::default()
        };
        let options = options
            .into_iter()
            .enumerate()
            .map(|(index, (label, checked))| {
                if checked {
                    selection.checked.insert(index);
                }
                SelectOption::new_multiple(label, Vec::new())
            })
            .collect();
        Self::inner_new(context, message, options, None, false, Some(selection))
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
        multi_selection: Option<MultiSelection>,
    ) -> Self {
        if multi_selection.is_some() {
            context.register_string("[x] ".into());
        }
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

        let mut item_context = Self::text_context(context);
        if options.iter().any(SelectOption::has_additional_search_text) {
            let calculator = context.char_width_calcurator();
            let label_width = options
                .iter()
                .map(|option| {
                    if show_action_name {
                        calculator.len(&option.option_string(0))
                    } else {
                        calculator.len(&option.text)
                    }
                })
                .max()
                .unwrap_or(0);
            // 初回のカメラ合わせで、検索後に現れる抜粋の分も確保する。
            let cells = label_width as f32 / 2.0
                + (SEARCH_EXCERPT_CHARS + 3) as f32
                + calculator.len(SEARCH_EXCERPT_SEPARATOR) as f32 / 2.0
                + if show_action_name { 2.0 } else { 0.0 }
                + if multi_selection.is_some() { 4.0 } else { 0.0 };
            let min_bound = match item_context.direction {
                Direction::Horizontal => &mut item_context.min_bound.x,
                Direction::Vertical => &mut item_context.min_bound.y,
            };
            *min_bound = min_bound.max(cells * item_context.col_interval.abs());
        }
        let select_items_text_edit = TextEdit::new(item_context);
        layout.add_model(Box::new(select_items_text_edit));
        layout.set_focus_model_index(SEARCH_TEXT_INDEX, false);

        let mut result = Self {
            current_selection: 0,
            options,
            multi_selection,
            layout,
            action_queue_sender: context.action_sender(),
            char_width_calcurator: context.char_width_calcurator().clone(),
            show_action_name,
            cancellable: true,
            max_line: 10,
            visible_start: 0,
            pending_excerpt_glyphs: String::new(),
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

    fn search_keywords(&self) -> Vec<String> {
        self.search_text_edit()
            .to_string()
            .split_whitespace()
            .map(str::to_lowercase)
            .collect()
    }

    fn narrowd_options(&self) -> Vec<(usize, &SelectOption)> {
        self.matching_options(&self.search_keywords())
    }

    fn matching_options(&self, keywords: &[String]) -> Vec<(usize, &SelectOption)> {
        self.options
            .iter()
            .enumerate()
            .filter(|(_, op)| op.contains_all_normalized(keywords, self.show_action_name))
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
            .map(|(_, opt)| self.char_width_calcurator.len(&opt.option_string(0)))
            .max()
            .unwrap_or(0)
    }

    fn update_select_items_text_edit(&mut self) {
        let keywords = self.search_keywords();
        let max_options_len = if self.show_action_name {
            self.max_options_len()
        } else {
            0
        };
        let current_text: Vec<String> = self
            .select_items_text_edit_mut()
            .to_string()
            .lines()
            .map(|s| s.to_owned())
            .collect();
        let matches = self.matching_options(&keywords);
        let count = matches.len();
        let selection = if self.current_selection < count {
            self.current_selection
        } else {
            0
        };
        let start = if count <= self.max_line || selection < self.max_line / 2 {
            0
        } else {
            (selection - self.max_line / 2).min(count - self.max_line)
        };
        let end = (start + self.max_line).min(count);

        let mut excerpt_glyphs = String::new();
        let next_text: Vec<String> = matches[start..end]
            .iter()
            .map(|(index, s)| {
                let mut text = if self.show_action_name {
                    // option 毎に文字列をキャッシュするとかもう少し効率のいい方法はあるだろうけど
                    // 今はめんどいのでこれぐらい雑に済ませておく
                    s.option_string(
                        max_options_len
                                    - self.char_width_calcurator.len(&s.option_string(0))
                                    + /* メニューにちょっと余裕を持たせる */2,
                    )
                } else {
                    s.option_string_short()
                };
                if let Some(excerpt) = s.search_excerpt(&keywords, self.show_action_name) {
                    text.push_str(SEARCH_EXCERPT_SEPARATOR);
                    text.push_str(&excerpt);
                    excerpt_glyphs.push_str(SEARCH_EXCERPT_SEPARATOR);
                    excerpt_glyphs.push_str(&excerpt);
                }
                self.with_selection_marker(*index, text)
            })
            .collect();
        self.current_selection = selection;
        self.visible_start = start;
        if current_text != next_text {
            self.pending_excerpt_glyphs = excerpt_glyphs;
        }

        let diff = capture_diff_slices(similar::Algorithm::Patience, &current_text, &next_text);

        // まずはバッファの先頭に移動しておく
        self.select_items_text_edit_mut()
            .editor_operation(&EditorOperation::BufferHead);
        for change in diff
            .iter()
            .flat_map(|d| d.iter_changes(&current_text, &next_text))
        {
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

    fn with_selection_marker(&self, index: usize, text: String) -> String {
        match &self.multi_selection {
            Some(selection) => format!("[{}] {text}", selection.marker(index)),
            None => text,
        }
    }

    fn toggle_current_selection(&mut self) {
        let index = self
            .narrowd_options()
            .get(self.current_selection)
            .map(|(index, _)| *index);
        if let (Some(index), Some(selection)) = (index, &mut self.multi_selection) {
            if !selection.checked.insert(index) {
                selection.checked.remove(&index);
            }
            let marker = selection.marker(index);
            let caret =
                Caret::new_without_event([self.selection_offset(), 1].into(), CaretType::Primary);
            let items = self.select_items_text_edit_mut();
            // 行全体を差し替えると後続行も移動するため、改行には触れず印だけを置き換える。
            items.editor_operation(&EditorOperation::UnMark);
            items.editor_operation(&EditorOperation::MoveTo(caret));
            items.editor_operation(&EditorOperation::InsertChar(marker));
            items.editor_operation(&EditorOperation::Delete);
        }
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
        if !self.pending_excerpt_glyphs.is_empty() {
            context.register_string(std::mem::take(&mut self.pending_excerpt_glyphs));
        }
        self.layout.update(context);
    }

    fn editor_operation(&mut self, op: &EditorOperation) {
        let narrowed_options_len = self.narrowd_options().len();
        match op {
            EditorOperation::InsertChar(' ') if self.multi_selection.is_some() => {
                self.toggle_current_selection();
            }
            EditorOperation::InsertString(text)
                if self.multi_selection.is_some() && text == " " =>
            {
                self.toggle_current_selection();
            }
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
                self.current_selection = narrowed_options_len.saturating_sub(1);
                self.update_select_items_text_edit();
            }
            EditorOperation::InsertEnter => {
                if let Some(selection) = &self.multi_selection {
                    self.action_queue_sender
                        .send(Action::new_command("world", "remove-current"))
                        .unwrap();
                    if let Some(confirm) = &selection.confirm {
                        let indices = selection.checked.iter().copied().collect::<Vec<_>>();
                        self.action_queue_sender.send(confirm(&indices)).unwrap();
                    } else {
                        for index in &selection.checked {
                            for action in &self.options[*index].actions {
                                self.action_queue_sender.send(action.clone()).unwrap();
                            }
                        }
                    }
                } else if let Some((_, option)) = self.narrowd_options().get(self.current_selection)
                {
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
                    if self.multi_selection.is_some() {
                        self.toggle_current_selection();
                        self.update_current_selection();
                    } else {
                        self.editor_operation(&EditorOperation::InsertEnter);
                    }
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
                .enumerate()
                .map(|(index, s)| {
                    let text = if self.show_action_name {
                        s.option_string(0)
                    } else {
                        s.option_string_short()
                    };
                    self.with_selection_marker(index, text)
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
                multi_selection: None,
                layout,
                action_queue_sender: sender,
                char_width_calcurator: Arc::new(CharWidthCalculator::new(Arc::new(vec![]))),
                show_action_name: false,
                cancellable: true,
                max_line: 10,
                visible_start: 0,
                pending_excerpt_glyphs: String::new(),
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

    fn multi_select_box(option_count: usize) -> (SelectBox, Receiver<Action>) {
        let (mut model, receiver) = select_box(option_count);
        model.multi_selection = Some(MultiSelection::default());
        model.update_select_items_text_edit();
        model.update_current_selection();
        (model, receiver)
    }

    fn multi_select_with_confirmation(checked: BTreeSet<usize>) -> (SelectBox, Receiver<Action>) {
        let (mut model, receiver) = select_box(3);
        model.multi_selection = Some(MultiSelection {
            checked,
            confirm: Some(Box::new(|indices| {
                Action::new_command_with_argument("test", "confirm", &format!("{indices:?}"))
            })),
        });
        model.update_select_items_text_edit();
        (model, receiver)
    }

    #[test]
    fn multi_select_confirmation_sends_prechecked_and_visible_choices_together() {
        let (mut model, receiver) = multi_select_with_confirmation(BTreeSet::from([2]));
        assert!(model.to_string().contains("[x] option 2"));
        model.editor_operation(&EditorOperation::InsertString("option 0".into()));
        model.editor_operation(&EditorOperation::InsertChar(' '));
        model.editor_operation(&EditorOperation::InsertEnter);
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            [
                Action::new_command("world", "remove-current"),
                Action::new_command_with_argument("test", "confirm", "[0, 2]"),
            ]
        );
    }

    #[test]
    fn multi_select_confirmation_distinguishes_empty_selection_from_cancelling() {
        let (mut model, receiver) = multi_select_with_confirmation(BTreeSet::from([0]));
        model.editor_operation(&EditorOperation::UnMark);
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            [Action::new_command("world", "remove-current")]
        );

        let (mut model, receiver) = multi_select_with_confirmation(BTreeSet::from([0]));
        model.editor_operation(&EditorOperation::InsertChar(' '));
        model.editor_operation(&EditorOperation::InsertEnter);
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            [
                Action::new_command("world", "remove-current"),
                Action::new_command_with_argument("test", "confirm", "[]"),
            ]
        );
    }

    #[test]
    fn multi_select_space_toggles_without_executing_or_changing_search() {
        for show_action_name in [false, true] {
            let (mut model, receiver) = multi_select_box(3);
            model.show_action_name = show_action_name;
            model.editor_operation(&EditorOperation::InsertChar(' '));
            let text = model.select_items_text_edit_mut().to_string();
            assert!(text.starts_with("[x] option 0"));
            assert!(text.contains("[ ] option 1"));
            assert!(model.to_string().contains("[x] option 0"));
            assert_eq!(model.search_text_edit().to_string(), "");
            assert!(receiver.try_recv().is_err());

            model.editor_operation(&EditorOperation::InsertString(" ".into()));
            assert!(
                model
                    .select_items_text_edit_mut()
                    .to_string()
                    .starts_with("[ ] option 0")
            );
            model.editor_operation(&EditorOperation::Next);
            model.editor_operation(&EditorOperation::InsertString(" ".into()));
            model.editor_operation(&EditorOperation::InsertEnter);
            assert_eq!(
                receiver.try_iter().collect::<Vec<_>>(),
                vec![
                    Action::new_command("world", "remove-current"),
                    Action::new_command("test", "option-1"),
                ]
            );
        }
    }

    #[test]
    fn multi_select_keeps_filtered_and_scrolled_selections_in_original_order() {
        let (mut model, receiver) = multi_select_box(20);
        model.options[1]
            .actions
            .push(Action::new_command("test", "extra"));
        model.editor_operation(&EditorOperation::BufferLast);
        assert!(model.visible_start > 0);
        model.editor_operation(&EditorOperation::InsertChar(' '));
        model.editor_operation(&EditorOperation::InsertString("option 1".into()));
        model.editor_operation(&EditorOperation::BufferHead);
        model.editor_operation(&EditorOperation::InsertChar(' '));
        for _ in 0..8 {
            model.editor_operation(&EditorOperation::Backspace);
        }
        let text = model.select_items_text_edit_mut().to_string();
        assert!(text.contains("[x] option 1\n"));
        assert!(receiver.try_recv().is_err());

        model.editor_operation(&EditorOperation::InsertString("missing".into()));
        model.editor_operation(&EditorOperation::BufferLast);
        model.editor_operation(&EditorOperation::InsertChar(' '));
        model.editor_operation(&EditorOperation::Next);
        model.editor_operation(&EditorOperation::Previous);
        model.editor_operation(&EditorOperation::InsertEnter);
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            vec![
                Action::new_command("world", "remove-current"),
                Action::new_command("test", "option-1"),
                Action::new_command("test", "extra"),
                Action::new_command("test", "option-19"),
            ]
        );
    }

    #[test]
    fn multi_select_distinguishes_options_with_identical_labels() {
        let (mut model, receiver) = multi_select_box(2);
        model.options[1].text = model.options[0].text.clone();
        model.editor_operation(&EditorOperation::Next);
        model.editor_operation(&EditorOperation::InsertChar(' '));
        model.editor_operation(&EditorOperation::InsertEnter);
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            vec![
                Action::new_command("world", "remove-current"),
                Action::new_command("test", "option-1"),
            ]
        );
    }

    #[test]
    fn multi_select_empty_confirmation_and_cancellation_do_not_execute_options() {
        for option_count in [0, 3] {
            let (mut model, receiver) = multi_select_box(option_count);
            model.editor_operation(&EditorOperation::BufferLast);
            model.editor_operation(&EditorOperation::InsertEnter);
            assert_eq!(
                receiver.try_iter().collect::<Vec<_>>(),
                vec![Action::new_command("world", "remove-current")]
            );
        }
        let (mut model, receiver) = multi_select_box(3);
        model.editor_operation(&EditorOperation::InsertChar(' '));
        model.cancellable = false;
        model.editor_operation(&EditorOperation::UnMark);
        assert!(receiver.try_recv().is_err());
        model.cancellable = true;
        model.editor_operation(&EditorOperation::UnMark);
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            vec![Action::new_command("world", "remove-current")]
        );
    }

    #[test]
    fn multi_select_click_toggles_instead_of_confirming() {
        let (mut model, receiver) = multi_select_box(3);
        let target = model.click_target(&query(-3.0, 0.0)).unwrap();
        target
            .model
            .model_operation(&crate::layout_engine::ModelOperation::MoveToClick(
                target.character,
            ));
        assert!(
            model
                .select_items_text_edit_mut()
                .to_string()
                .contains("[x] option 1")
        );
        assert!(receiver.try_recv().is_err());
        model.editor_operation(&EditorOperation::InsertEnter);
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            vec![
                Action::new_command("world", "remove-current"),
                Action::new_command("test", "option-1"),
            ]
        );
    }

    #[test]
    fn single_select_space_remains_search_input() {
        let (mut model, receiver) = select_box(3);
        model.editor_operation(&EditorOperation::InsertChar(' '));
        model.editor_operation(&EditorOperation::InsertString(" ".into()));
        assert_eq!(model.search_text_edit().to_string(), "  ");
        assert!(
            model
                .select_items_text_edit_mut()
                .to_string()
                .starts_with("option 0")
        );
        assert!(receiver.try_recv().is_err());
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
    fn shows_excerpts_only_for_body_matches_and_preserves_selection() {
        let (mut model, receiver) = select_box(2);
        model.options = vec![
            SelectOption::new(
                "first title".to_owned(),
                Action::new_command("test", "first"),
            )
            .with_search_text("unique phrase in the body"),
            SelectOption::new(
                "second title".to_owned(),
                Action::new_command("test", "second"),
            )
            .with_search_text("different body"),
        ];
        model.editor_operation(&EditorOperation::InsertString("first".to_owned()));
        assert_eq!(
            model.select_items_text_edit_mut().to_string().trim(),
            "first title"
        );

        model.editor_operation(&EditorOperation::InsertString(" UNIQUE".to_owned()));
        assert_eq!(
            model.select_items_text_edit_mut().to_string().trim(),
            "first title — unique phrase in the body"
        );
        assert!(model.pending_excerpt_glyphs.contains("unique phrase"));
        model.editor_operation(&EditorOperation::InsertEnter);
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            vec![
                Action::new_command("world", "remove-current"),
                Action::new_command("test", "first"),
            ]
        );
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
