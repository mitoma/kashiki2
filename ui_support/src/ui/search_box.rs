use std::sync::mpsc::Sender;

use glam::{Quat, Vec3};
use stroke_parser::Action;
use text_buffer::action::EditorOperation;

use font_rasterizer::{glyph_instances::GlyphInstances, vector_instances::VectorInstances};

use crate::{
    editor_settings::EditorTextContextProfile,
    layout_engine::{
        ClickQuery, ClickTarget, DebugModelDetails, DebugModelNode, Model, ModelBorder,
    },
    ui::StackLayout,
    ui_context::{CharEasingsPreset, TextContext, UiContext},
};

use super::TextEdit;

const TITLE_TEXT_INDEX: usize = 0;
const INPUT_TEXT_INDEX: usize = 1;

pub struct SearchBox {
    layout: StackLayout,
    action_queue_sender: Sender<Action>,
}

impl SearchBox {
    pub fn new(context: &UiContext) -> Self {
        let mut layout = StackLayout::new(context.global_direction());

        let mut title = TextEdit::new(context.text_context(EditorTextContextProfile::ModalLabel));
        title.editor_operation(&EditorOperation::InsertString("文書内検索".to_owned()));
        layout.add_model(Box::new(title));

        let input = TextEdit::new(Self::input_context(context));
        layout.add_model(Box::new(input));
        layout.set_focus_model_index(INPUT_TEXT_INDEX, false);

        let mut result = Self {
            layout,
            action_queue_sender: context.action_sender(),
        };
        result.update(context);
        result
    }

    fn input_context(context: &UiContext) -> TextContext {
        context.text_context(EditorTextContextProfile::ModalInput)
    }

    fn title_text_edit(&self) -> &dyn Model {
        self.layout.models()[TITLE_TEXT_INDEX].as_ref()
    }

    fn input_text_edit(&self) -> &dyn Model {
        self.layout.models()[INPUT_TEXT_INDEX].as_ref()
    }

    fn input_text_edit_mut(&mut self) -> &mut dyn Model {
        self.layout.models_mut()[INPUT_TEXT_INDEX].as_mut()
    }

    fn send_query_update(&self) {
        let query = self.input_text_edit().to_string();
        self.action_queue_sender
            .send(Action::new_command_with_argument(
                "edit",
                "search-update",
                &query,
            ))
            .unwrap();
    }
}

impl Model for SearchBox {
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
        match op {
            EditorOperation::InsertChar(_)
            | EditorOperation::InsertString(_)
            | EditorOperation::Backspace
            | EditorOperation::BackspaceWord
            | EditorOperation::Delete
            | EditorOperation::DeleteWord => {
                self.input_text_edit_mut().editor_operation(op);
                self.send_query_update();
            }
            EditorOperation::Head
            | EditorOperation::Last
            | EditorOperation::Forward
            | EditorOperation::ForwardWord
            | EditorOperation::Back
            | EditorOperation::BackWord => self.input_text_edit_mut().editor_operation(op),
            EditorOperation::Next | EditorOperation::InsertEnter => self
                .action_queue_sender
                .send(Action::new_command("edit", "search-next"))
                .unwrap(),
            EditorOperation::Previous => self
                .action_queue_sender
                .send(Action::new_command("edit", "search-previous"))
                .unwrap(),
            EditorOperation::UnMark => {
                self.action_queue_sender
                    .send(Action::new_command("world", "remove-current"))
                    .unwrap();
                self.action_queue_sender
                    .send(Action::new_command("edit", "search-close"))
                    .unwrap();
            }
            _ => {}
        }
    }

    fn model_operation(
        &mut self,
        op: &crate::layout_engine::ModelOperation,
    ) -> crate::layout_engine::ModelOperationResult {
        self.layout.model_operation(op)
    }

    fn click_target(&mut self, query: &ClickQuery) -> Option<ClickTarget<'_>> {
        self.input_text_edit_mut().click_target(query)
    }

    fn to_string(&self) -> String {
        [
            self.title_text_edit().to_string(),
            self.input_text_edit().to_string(),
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
            "SearchBox",
            self.border(),
            position,
            last_position,
            focus_position,
            rotation,
            bound,
            bound,
            self.in_animation(),
            vec![self.layout.debug_node(camera)],
            DebugModelDetails::None,
            camera,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    fn search_box() -> (SearchBox, mpsc::Receiver<Action>) {
        let (sender, receiver) = mpsc::channel();
        let mut layout =
            StackLayout::new(font_rasterizer::glyph_vertex_buffer::Direction::Horizontal);
        layout.add_model(Box::new(TextEdit::default()));
        layout.add_model(Box::new(TextEdit::default()));
        layout.set_focus_model_index(INPUT_TEXT_INDEX, false);
        (
            SearchBox {
                layout,
                action_queue_sender: sender,
            },
            receiver,
        )
    }

    #[test]
    fn query_changes_and_navigation_are_queued_for_the_document() {
        let (mut search, receiver) = search_box();

        search.editor_operation(&EditorOperation::InsertString("needle".to_owned()));
        search.editor_operation(&EditorOperation::Next);
        search.editor_operation(&EditorOperation::InsertEnter);
        search.editor_operation(&EditorOperation::Previous);
        search.editor_operation(&EditorOperation::UnMark);

        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            [
                Action::new_command_with_argument("edit", "search-update", "needle"),
                Action::new_command("edit", "search-next"),
                Action::new_command("edit", "search-next"),
                Action::new_command("edit", "search-previous"),
                Action::new_command("world", "remove-current"),
                Action::new_command("edit", "search-close"),
            ]
        );
    }
}
