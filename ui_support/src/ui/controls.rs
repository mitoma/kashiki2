use font_rasterizer::{context::WindowSize, glyph_vertex_buffer::Direction};
use glam::{Vec2, Vec3};
use stroke_parser::Action;
use text_buffer::action::EditorOperation;

use crate::{
    layout_engine::{Model, ModelRenderBatch, ModelSurfaceStyle},
    ui::TextEdit,
    ui_context::{CharEasings, TextContext, UiContext},
};

use super::view_element_state::SURFACE_OUTSET;

const HEIGHT: f32 = 3.2;
const WIDTH: f32 = 24.0;
const BUTTON_WIDTH: f32 = 4.0;
const LABEL_WIDTH: f32 = 10.0;
const MARGIN: f32 = 0.04;
const SCALE: f32 = 0.05;

pub enum ControlClick {
    Outside,
    Surface,
    Button(Action),
}

/// 画面に固定するコントロールの行。ボタンが返すアクションは呼び出し側で処理する。
pub struct ControlRow(Vec<ControlCell>);

impl ControlRow {
    pub fn header(label: &str, close: Action) -> Self {
        Self(vec![
            ControlCell::label(label, WIDTH - BUTTON_WIDTH),
            ControlCell::button("×", BUTTON_WIDTH, close),
        ])
    }

    pub fn toggle(label: &str, value: &str, action: Action) -> Self {
        Self(vec![
            ControlCell::label(label, LABEL_WIDTH),
            ControlCell::button(value, WIDTH - LABEL_WIDTH, action),
        ])
    }

    pub fn stepper(label: &str, value: &str, decrease: Action, increase: Action) -> Self {
        Self(vec![
            ControlCell::label(label, LABEL_WIDTH),
            ControlCell::button("−", BUTTON_WIDTH, decrease),
            ControlCell::label(value, WIDTH - LABEL_WIDTH - 2.0 * BUTTON_WIDTH),
            ControlCell::button("+", BUTTON_WIDTH, increase),
        ])
    }
}

struct ControlCell {
    label: String,
    width: f32,
    action: Option<Action>,
    model: Option<TextEdit>,
}

impl ControlCell {
    fn label(label: &str, width: f32) -> Self {
        Self {
            label: label.to_owned(),
            width,
            action: None,
            model: None,
        }
    }

    fn button(label: &str, width: f32, action: Action) -> Self {
        Self {
            action: Some(action),
            ..Self::label(label, width)
        }
    }
}

pub struct OverlayControls {
    rows: Vec<ControlRow>,
}

struct OverlayGeometry {
    origin: Vec2,
    scale: f32,
}

impl OverlayGeometry {
    fn new(size: WindowSize) -> Option<Self> {
        if size.width == 0 || size.height == 0 {
            return None;
        }
        let aspect = size.aspect();
        let margin_x = MARGIN.min(aspect / 4.0);
        Some(Self {
            origin: Vec2::new(-aspect + margin_x, -1.0 + MARGIN),
            scale: SCALE.min(2.0 * (aspect - margin_x) / WIDTH),
        })
    }

    fn local_position(&self, size: WindowSize, point: Vec2, rows: usize) -> Vec2 {
        let pixel_scale = 2.0 / size.height as f32;
        let screen = Vec2::new(
            point.x * pixel_scale - size.aspect(),
            1.0 - point.y * pixel_scale,
        );
        let local = (screen - self.origin) / self.scale;
        Vec2::new(local.x, rows as f32 * HEIGHT - local.y)
    }
}

impl OverlayControls {
    pub fn new(rows: Vec<ControlRow>) -> Self {
        Self { rows }
    }

    pub fn replace_rows(&mut self, mut replacement: Self) {
        for (old, new) in self.rows.iter_mut().zip(&mut replacement.rows) {
            for (old, new) in old.0.iter_mut().zip(&mut new.0) {
                if old.label == new.label
                    && old.width == new.width
                    && old.action.is_some() == new.action.is_some()
                {
                    new.model = old.model.take();
                }
            }
        }
        *self = replacement;
    }

    pub fn update(&mut self, context: &UiContext) {
        let Some(geometry) = OverlayGeometry::new(context.window_size()) else {
            return;
        };
        let row_count = self.rows.len();
        for (row, controls) in self.rows.iter_mut().enumerate() {
            let mut x = geometry.origin.x / geometry.scale;
            let y = geometry.origin.y / geometry.scale + (row_count - row) as f32 * HEIGHT
                - HEIGHT / 2.0;
            for cell in &mut controls.0 {
                let model = cell.model.get_or_insert_with(|| {
                    let mut model = TextEdit::new(TextContext {
                        direction: Direction::Horizontal,
                        color_theme: *context.color_theme(),
                        min_bound: Vec2::new(
                            cell.width - 2.0 * SURFACE_OUTSET,
                            HEIGHT - 2.0 * SURFACE_OUTSET,
                        ),
                        row_interval: 1.0,
                        hyde_caret: true,
                        char_easings: CharEasings::ignore_camera(),
                        ..TextContext::default()
                    });
                    model.set_surface_style(if cell.action.is_some() {
                        ModelSurfaceStyle::OPAQUE_THEME_BACKGROUND_HIGHLIGHT
                    } else {
                        ModelSurfaceStyle::OPAQUE_THEME_BACKGROUND
                    });
                    context.register_string(cell.label.clone());
                    model.editor_operation(&EditorOperation::InsertString(cell.label.clone()));
                    model
                });
                model.set_overlay_geometry(Vec3::new(x + cell.width / 2.0, y, 0.0), geometry.scale);
                model.update(context);
                x += cell.width;
            }
        }
    }

    pub fn render_batch(&self) -> ModelRenderBatch<'_> {
        let models = || {
            self.rows
                .iter()
                .flat_map(|row| row.0.iter().filter_map(|cell| cell.model.as_ref()))
        };
        ModelRenderBatch {
            surface_instances: models().flat_map(Model::surface_instances).collect(),
            vector_instances: vec![],
            glyph_instances: models().flat_map(Model::glyph_instances).collect(),
            opacity: 1.0,
        }
    }

    pub fn click(&self, size: WindowSize, point: (f32, f32)) -> ControlClick {
        let Some(geometry) = OverlayGeometry::new(size) else {
            return ControlClick::Outside;
        };
        let local = geometry.local_position(size, point.into(), self.rows.len());
        if !(0.0..WIDTH).contains(&local.x) || local.y < 0.0 || !local.y.is_finite() {
            return ControlClick::Outside;
        }
        let Some(row) = self.rows.get((local.y / HEIGHT) as usize) else {
            return ControlClick::Outside;
        };
        let mut edge = 0.0;
        for cell in &row.0 {
            edge += cell.width;
            if local.x < edge {
                return match &cell.action {
                    Some(action) => ControlClick::Button(action.clone()),
                    None => ControlClick::Surface,
                };
            }
        }
        ControlClick::Surface
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stepper_hit_testing_matches_the_overlay_at_different_aspects() {
        let decrease = Action::new_command("world", "decrease-font-size");
        let increase = Action::new_command("world", "increase-font-size");
        let panel = OverlayControls::new(vec![ControlRow::stepper(
            "サイズ",
            "1.00",
            decrease.clone(),
            increase.clone(),
        )]);
        for size in [WindowSize::new(800, 600), WindowSize::new(240, 1000)] {
            let geometry = OverlayGeometry::new(size).unwrap();
            let hit = |x: f32, y: f32| {
                let point = geometry.origin + Vec2::new(x, y) * geometry.scale;
                let pixels =
                    Vec2::new(point.x + size.aspect(), 1.0 - point.y) * size.height as f32 / 2.0;
                panel.click(size, pixels.into())
            };
            assert!(matches!(hit(11.5, 1.6), ControlClick::Button(action) if action == decrease));
            assert!(matches!(hit(22.0, 1.6), ControlClick::Button(action) if action == increase));
            assert!(matches!(hit(15.0, 1.6), ControlClick::Surface));
            assert!(matches!(hit(15.0, 3.5), ControlClick::Outside));
        }
    }
}
