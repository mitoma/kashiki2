use font_rasterizer::{context::WindowSize, glyph_vertex_buffer::Direction};
use stroke_parser::Action;
use ui_support::{
    camera::CameraFollowMode,
    layout_engine::{ModelRenderBatch, TextEditControls},
    ui::{ControlClick, ControlRow, OverlayControls},
    ui_context::UiContext,
};

pub(crate) const TOGGLE_PANEL: &str = "toggle-editor-controls";

fn toggle_panel_action() -> Action {
    Action::new_command("kashikishi", TOGGLE_PANEL)
}

#[derive(Default)]
pub(crate) struct EditorControls {
    visible: bool,
    panel: Option<((TextEditControls, CameraFollowMode), OverlayControls)>,
}

impl EditorControls {
    pub(crate) fn toggle(&mut self) {
        self.visible = !self.visible;
        if !self.visible {
            self.clear();
        }
    }

    pub(crate) fn clear(&mut self) {
        self.panel = None;
    }

    pub(crate) fn update(
        &mut self,
        context: &UiContext,
        state: Option<(TextEditControls, CameraFollowMode)>,
    ) {
        let Some(state) = state.filter(|_| self.visible) else {
            self.clear();
            return;
        };
        let (shown, controls) = self
            .panel
            .get_or_insert_with(|| (state, panel(state.0, state.1)));
        if *shown != state {
            controls.replace_rows(panel(state.0, state.1));
            *shown = state;
        }
        controls.update(context);
    }

    pub(crate) fn click(&self, size: WindowSize, point: (f32, f32)) -> ControlClick {
        self.panel
            .as_ref()
            .map_or(ControlClick::Outside, |(_, panel)| panel.click(size, point))
    }

    pub(crate) fn render_batch(&self) -> Option<ModelRenderBatch<'_>> {
        self.panel.as_ref().map(|(_, panel)| panel.render_batch())
    }
}

fn panel(state: TextEditControls, camera_follow: CameraFollowMode) -> OverlayControls {
    let world = |name| Action::new_command("world", name);
    let direction = match state.direction {
        Direction::Horizontal => "横書き",
        Direction::Vertical => "縦書き",
    };
    OverlayControls::new(vec![
        ControlRow::header("編集コントロール", toggle_panel_action()),
        ControlRow::toggle("書字方向", direction, world("change-direction")),
        ControlRow::toggle(
            "カメラ追従",
            match camera_follow {
                CameraFollowMode::Front => "正面",
                CameraFollowMode::KeepTilt => "傾き維持",
            },
            world("toggle-camera-follow"),
        ),
        ControlRow::stepper(
            "文字サイズ",
            &format!("{:.2}", state.font_size),
            world("decrease-font-size"),
            world("increase-font-size"),
        ),
        ControlRow::stepper(
            "文字幅",
            &format!("{:.2}", state.glyph_width),
            world("decrease-col-scale"),
            world("increase-col-scale"),
        ),
        ControlRow::stepper(
            "行間",
            &format!("{:.2}", state.line_spacing),
            world("decrease-row-interval"),
            world("increase-row-interval"),
        ),
    ])
}
