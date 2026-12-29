use stroke_parser::Action;

use super::{BUTTON_WIDTH, Button, ControlCell, ControlRow, WIDTH};

/// タイトルと閉じるボタンを表示するウィンドウヘッダー。
pub struct WindowHeader {
    label: String,
    close: Button,
}

impl WindowHeader {
    pub fn new(label: &str, close: Action) -> Self {
        Self {
            label: label.to_owned(),
            close: Button::new("×", BUTTON_WIDTH, close),
        }
    }
}

impl From<WindowHeader> for ControlRow {
    fn from(header: WindowHeader) -> Self {
        Self(vec![
            ControlCell::label(&header.label, WIDTH - BUTTON_WIDTH),
            header.close.into_cell(),
        ])
    }
}
