use font_rasterizer::{
    color_theme::ColorTheme,
    glyph_vertex_buffer::Direction,
    motion::{CameraDetail, MotionFlags},
    vector_instances::{InstanceAttributes, VectorInstances},
};
use glam::{Vec2, Vec3};
use stroke_parser::Action;
use text_buffer::action::EditorOperation;

use crate::{
    layout_engine::{Model, ModelBorder},
    ui::TextEdit,
    ui_context::{CharEasings, TextContext, UiContext},
};

use super::{BUTTON_PADDING, ControlRow};
use crate::layout_engine::ModelSurfaceStyle;
use crate::ui::view_element_state::{
    SurfaceGeometry, surface_corner_radius, update_model_surface_instances,
};

/// オーバーレイコントロール内でアクションを起動するボタン。
pub struct Button {
    label: String,
    width: f32,
    action: Action,
}

impl Button {
    pub fn new(label: &str, width: f32, action: Action) -> Self {
        Self {
            label: label.to_owned(),
            width,
            action,
        }
    }

    pub(super) fn into_cell(self) -> ControlCell {
        ControlCell::button(&self.label, self.width, self.action)
    }
}

impl From<Button> for ControlRow {
    fn from(button: Button) -> Self {
        Self(vec![button.into_cell()])
    }
}

pub(super) struct ControlCell {
    pub(super) label: String,
    pub(super) width: f32,
    pub(super) action: Option<Action>,
    pub(super) model: Option<TextEdit>,
    pub(super) button_surface: ButtonSurface,
}

#[derive(Default)]
pub(super) struct ButtonSurface {
    geometry: SurfaceGeometry,
    pub(super) instances: Option<VectorInstances<String>>,
    pub(super) layout: Option<(Vec2, Vec3, f32, ColorTheme)>,
}

impl ButtonSurface {
    pub(super) fn update(&mut self, context: &UiContext, size: Vec2, position: Vec3, scale: f32) {
        let layout = (size, position, scale, *context.color_theme());
        if self.layout == Some(layout) {
            return;
        }
        self.layout = Some(layout);
        let size = size.to_array();
        let (key, instance_scale) = self.geometry.resolve(
            size,
            size,
            surface_corner_radius(ModelBorder::Rounded),
            context,
        );
        update_model_surface_instances(
            &mut self.instances,
            ModelSurfaceStyle::OPAQUE_THEME_BACKGROUND_HIGHLIGHT,
            &key,
            InstanceAttributes {
                position,
                world_scale: [scale; 2],
                instance_scale,
                motion: MotionFlags::builder()
                    .camera_detail(CameraDetail::IGNORE_CAMERA)
                    .build(),
                ..Default::default()
            },
            context,
        );
    }

    pub(super) fn slot_width(width: f32) -> f32 {
        width.max(super::BUTTON_WIDTH)
    }
}

impl ControlCell {
    pub(super) fn label(label: &str, width: f32) -> Self {
        Self {
            label: label.to_owned(),
            width,
            action: None,
            model: None,
            button_surface: ButtonSurface::default(),
        }
    }

    pub(super) fn button(label: &str, width: f32, action: Action) -> Self {
        Self {
            action: Some(action),
            ..Self::label(label, width)
        }
    }

    pub(super) fn button_size(&self, context: &UiContext) -> Option<Vec2> {
        self.action.as_ref().map(|_| {
            let text_width = self
                .label
                .chars()
                .map(|c| context.char_width_calcurator().get_width(c).to_f32())
                .sum::<f32>();
            Vec2::new(text_width.max(0.5), 1.0) + 2.0 * BUTTON_PADDING
        })
    }

    pub(super) fn create_model(&self, context: &UiContext) -> TextEdit {
        let mut model = overlay_text(
            context,
            if self.action.is_some() {
                Vec2::ZERO
            } else {
                Vec2::new(self.width, super::HEIGHT)
                    - Vec2::splat(crate::ui::view_element_state::SURFACE_OUTSET)
            },
        );
        context.register_string(self.label.clone());
        model.editor_operation(&EditorOperation::InsertString(self.label.clone()));
        model
    }
}

pub(super) fn overlay_text(context: &UiContext, min_bound: Vec2) -> TextEdit {
    TextEdit::new(TextContext {
        direction: Direction::Horizontal,
        color_theme: *context.color_theme(),
        min_bound,
        row_interval: 1.0,
        hyde_caret: true,
        char_easings: CharEasings::ignore_camera(),
        ..TextContext::default()
    })
}
