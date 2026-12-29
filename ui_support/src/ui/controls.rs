mod button;
mod control_row;
mod overlay;
mod spinner;
mod toggle_button;
mod window_header;

use glam::Vec2;

use super::view_element_state::{BORDER_OUTSET, SURFACE_OUTSET};

pub use button::Button;
pub use control_row::ControlRow;
pub use overlay::{ControlClick, OverlayControls};
pub use spinner::Spinner;
pub use toggle_button::ToggleButton;
pub use window_header::WindowHeader;

const HEIGHT: f32 = 3.2;
const WIDTH: f32 = 24.0;
const BUTTON_WIDTH: f32 = 4.0;
const BUTTON_PADDING: Vec2 = Vec2::new(0.55, 0.4);
const LABEL_WIDTH: f32 = 10.0;
const MARGIN: f32 = 0.04;
const SCALE: f32 = 0.05;
const FRAME_INSET: f32 = BORDER_OUTSET + (BORDER_OUTSET - SURFACE_OUTSET);
const FRAME_PADDING: f32 = 0.5 + (BORDER_OUTSET - SURFACE_OUTSET);

use button::ControlCell;
