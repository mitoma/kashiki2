use font_rasterizer::{
    color_theme::ColorTheme,
    context::WindowSize,
    glyph_vertex_buffer::Direction,
    motion::{CameraDetail, MotionFlags},
    vector_instances::{InstanceAttributes, VectorInstances},
};
use glam::{Vec2, Vec3};
use stroke_parser::Action;
use text_buffer::action::EditorOperation;

use crate::{
    layout_engine::{Model, ModelBorder, ModelRenderBatch, ModelSurfaceStyle},
    ui::TextEdit,
    ui_context::{CharEasings, TextContext, UiContext},
};

use super::view_element_state::{
    BORDER_OUTSET, SURFACE_OUTSET, SurfaceGeometry, surface_corner_radius,
    update_model_surface_instances,
};

const HEIGHT: f32 = 3.2;
const WIDTH: f32 = 24.0;
const BUTTON_WIDTH: f32 = 4.0;
const BUTTON_PADDING: Vec2 = Vec2::new(0.55, 0.4);
const LABEL_WIDTH: f32 = 10.0;
const MARGIN: f32 = 0.04;
const SCALE: f32 = 0.05;
const FRAME_INSET: f32 = BORDER_OUTSET + (BORDER_OUTSET - SURFACE_OUTSET);
const FRAME_PADDING: f32 = 0.5 + (BORDER_OUTSET - SURFACE_OUTSET);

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
    button_surface: ButtonSurface,
}

#[derive(Default)]
struct ButtonSurface {
    geometry: SurfaceGeometry,
    instances: Option<VectorInstances<String>>,
    layout: Option<(Vec2, Vec3, f32, ColorTheme)>,
}

impl ButtonSurface {
    fn update(&mut self, context: &UiContext, size: Vec2, position: Vec3, scale: f32) {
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

    fn slot_width(width: f32) -> f32 {
        width.max(BUTTON_WIDTH)
    }
}

impl ControlCell {
    fn label(label: &str, width: f32) -> Self {
        Self {
            label: label.to_owned(),
            width,
            action: None,
            model: None,
            button_surface: ButtonSurface::default(),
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
    frame: Option<TextEdit>,
}

struct OverlayGeometry {
    origin: Vec2,
    scale: f32,
    content_size: Vec2,
}

impl OverlayGeometry {
    fn new(size: WindowSize, rows: usize) -> Option<Self> {
        if size.width == 0 || size.height == 0 || rows == 0 {
            return None;
        }
        let aspect = size.aspect();
        let margin_x = MARGIN.min(aspect / 4.0);
        let content_size = Vec2::new(WIDTH, rows as f32 * HEIGHT);
        let frame_size = content_size + Vec2::splat(2.0 * FRAME_PADDING);
        let scale = SCALE
            .min(2.0 * (aspect - margin_x) / frame_size.x)
            .min(2.0 * (1.0 - MARGIN) / frame_size.y);
        Some(Self {
            origin: Vec2::new(-aspect + margin_x, -1.0 + MARGIN)
                + Vec2::splat(FRAME_PADDING * scale),
            scale,
            content_size,
        })
    }

    fn local_position(&self, size: WindowSize, point: Vec2) -> Vec2 {
        let pixel_scale = 2.0 / size.height as f32;
        let screen = Vec2::new(
            point.x * pixel_scale - size.aspect(),
            1.0 - point.y * pixel_scale,
        );
        let local = (screen - self.origin) / self.scale;
        Vec2::new(local.x, self.content_size.y - local.y)
    }
}

fn overlay_text(context: &UiContext, min_bound: Vec2) -> TextEdit {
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

impl OverlayControls {
    pub fn new(rows: Vec<ControlRow>) -> Self {
        Self { rows, frame: None }
    }

    pub fn replace_rows(&mut self, mut replacement: Self) {
        if self.rows.len() == replacement.rows.len() {
            replacement.frame = self.frame.take();
        }
        for (old, new) in self.rows.iter_mut().zip(&mut replacement.rows) {
            for (old, new) in old.0.iter_mut().zip(&mut new.0) {
                if old.label == new.label
                    && old.width == new.width
                    && old.action.is_some() == new.action.is_some()
                {
                    new.model = old.model.take();
                    new.button_surface = std::mem::take(&mut old.button_surface);
                }
            }
        }
        *self = replacement;
    }

    pub fn update(&mut self, context: &UiContext) {
        let Some(geometry) = OverlayGeometry::new(context.window_size(), self.rows.len()) else {
            return;
        };
        let origin = geometry.origin / geometry.scale;
        let frame = self.frame.get_or_insert_with(|| {
            let bound = geometry.content_size + Vec2::splat(2.0 * (FRAME_PADDING - FRAME_INSET));
            let mut frame = overlay_text(context, bound);
            frame.set_surface_style(ModelSurfaceStyle::ThemeBackground { alpha: 0.5 });
            frame.set_border(ModelBorder::Rounded);
            frame
        });
        frame.set_overlay_geometry(
            (origin + geometry.content_size / 2.0).extend(0.0),
            geometry.scale,
        );
        frame.update(context);

        for (row, controls) in self.rows.iter_mut().enumerate() {
            let mut x = origin.x;
            let y = origin.y + geometry.content_size.y - (row as f32 + 0.5) * HEIGHT;
            for cell in &mut controls.0 {
                let button = cell.action.is_some();
                let button_size = button.then(|| {
                    let text_width: f32 = cell
                        .label
                        .chars()
                        .map(|c| context.char_width_calcurator().get_width(c).to_f32())
                        .sum();
                    Vec2::new(text_width.max(0.5), 1.0) + 2.0 * BUTTON_PADDING
                });
                let slot_width =
                    button_size.map_or(cell.width, |size| ButtonSurface::slot_width(size.x));
                let position = Vec3::new(x + slot_width / 2.0, y, 0.0);
                let model = cell.model.get_or_insert_with(|| {
                    let mut model = overlay_text(
                        context,
                        if button {
                            Vec2::ZERO
                        } else {
                            Vec2::new(cell.width, HEIGHT) - Vec2::splat(2.0 * SURFACE_OUTSET)
                        },
                    );
                    context.register_string(cell.label.clone());
                    model.editor_operation(&EditorOperation::InsertString(cell.label.clone()));
                    model
                });
                // TextEdit の bound は行末キャレット用に 1 セル余分に取る。
                let label_position = if button {
                    position + Vec3::X * 0.5
                } else {
                    position
                };
                model.set_overlay_geometry(label_position, geometry.scale);
                model.update(context);
                if let Some(size) = button_size {
                    cell.button_surface
                        .update(context, size, position, geometry.scale);
                }
                x += cell.width;
            }
        }
    }

    pub fn render_batch(&self) -> ModelRenderBatch<'_> {
        let cells = || self.rows.iter().flat_map(|row| &row.0);
        ModelRenderBatch {
            surface_instances: self
                .frame
                .iter()
                .flat_map(Model::surface_instances)
                .chain(cells().filter_map(|cell| cell.button_surface.instances.as_ref()))
                .collect(),
            vector_instances: self
                .frame
                .iter()
                .flat_map(Model::vector_instances)
                .collect(),
            glyph_instances: cells()
                .filter_map(|cell| cell.model.as_ref())
                .flat_map(Model::glyph_instances)
                .collect(),
            opacity: 1.0,
        }
    }

    pub fn click(&self, size: WindowSize, point: (f32, f32)) -> ControlClick {
        let Some(geometry) = OverlayGeometry::new(size, self.rows.len()) else {
            return ControlClick::Outside;
        };
        let local = geometry.local_position(size, point.into());
        if !(-FRAME_PADDING..WIDTH + FRAME_PADDING).contains(&local.x)
            || !(-FRAME_PADDING..geometry.content_size.y + FRAME_PADDING).contains(&local.y)
        {
            return ControlClick::Outside;
        }
        if !(0.0..WIDTH).contains(&local.x) || local.y < 0.0 {
            return ControlClick::Surface;
        }
        let Some(row) = self.rows.get((local.y / HEIGHT) as usize) else {
            return ControlClick::Surface;
        };
        let mut edge = 0.0;
        for cell in &row.0 {
            if local.x < edge + cell.width {
                return match &cell.action {
                    Some(action)
                        if local.x
                            < edge
                                + ButtonSurface::slot_width(
                                    cell.button_surface.layout.map_or(0.0, |(size, ..)| size.x),
                                ) =>
                    {
                        ControlClick::Button(action.clone())
                    }
                    _ => ControlClick::Surface,
                };
            }
            edge += cell.width;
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
            let geometry = OverlayGeometry::new(size, 1).unwrap();
            let hit = |x: f32, y: f32| {
                let point = geometry.origin + Vec2::new(x, y) * geometry.scale;
                let pixels =
                    Vec2::new(point.x + size.aspect(), 1.0 - point.y) * size.height as f32 / 2.0;
                panel.click(size, pixels.into())
            };
            assert!(matches!(hit(11.5, 1.6), ControlClick::Button(action) if action == decrease));
            assert!(matches!(hit(22.0, 1.6), ControlClick::Button(action) if action == increase));
            assert!(matches!(hit(15.0, 1.6), ControlClick::Surface));
            assert!(matches!(hit(15.0, 3.5), ControlClick::Surface));
            assert!(matches!(hit(-0.3, 1.6), ControlClick::Surface));
            assert!(matches!(hit(15.0, 4.0), ControlClick::Outside));
        }
    }
}
