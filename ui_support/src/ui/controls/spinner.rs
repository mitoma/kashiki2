use stroke_parser::Action;

use super::{BUTTON_WIDTH, Button, ControlCell, ControlRow, LABEL_WIDTH, WIDTH};

/// ラベル付きの値と増減ボタンを表示するコントロール。
pub struct Spinner {
    label: String,
    value: String,
    decrease: Action,
    increase: Action,
}

impl Spinner {
    pub fn new(label: &str, value: &str, decrease: Action, increase: Action) -> Self {
        Self {
            label: label.to_owned(),
            value: value.to_owned(),
            decrease,
            increase,
        }
    }
}

impl From<Spinner> for ControlRow {
    fn from(spinner: Spinner) -> Self {
        Self(vec![
            ControlCell::label(&spinner.label, LABEL_WIDTH),
            Button::new("−", BUTTON_WIDTH, spinner.decrease).into_cell(),
            ControlCell::label(&spinner.value, WIDTH - LABEL_WIDTH - 2.0 * BUTTON_WIDTH),
            Button::new("+", BUTTON_WIDTH, spinner.increase).into_cell(),
        ])
    }
}
