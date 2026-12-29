use stroke_parser::Action;

use super::{Button, ControlCell, ControlRow, LABEL_WIDTH, WIDTH};

/// ラベルと現在値を表示し、値を切り替えるコントロール。
pub struct ToggleButton {
    label: String,
    value: String,
    action: Action,
}

impl ToggleButton {
    pub fn new(label: &str, value: &str, action: Action) -> Self {
        Self {
            label: label.to_owned(),
            value: value.to_owned(),
            action,
        }
    }
}

impl From<ToggleButton> for ControlRow {
    fn from(toggle: ToggleButton) -> Self {
        Self(vec![
            ControlCell::label(&toggle.label, LABEL_WIDTH),
            Button::new(&toggle.value, WIDTH - LABEL_WIDTH, toggle.action).into_cell(),
        ])
    }
}
