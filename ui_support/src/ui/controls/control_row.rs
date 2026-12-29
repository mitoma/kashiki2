use stroke_parser::Action;

use super::{ControlCell, Spinner, ToggleButton, WindowHeader};

/// 画面に固定するコントロールの行。ボタンが返すアクションは呼び出し側で処理する。
pub struct ControlRow(pub(super) Vec<ControlCell>);

impl ControlRow {
    pub fn header(label: &str, close: Action) -> Self {
        WindowHeader::new(label, close).into()
    }

    pub fn toggle(label: &str, value: &str, action: Action) -> Self {
        ToggleButton::new(label, value, action).into()
    }

    pub fn stepper(label: &str, value: &str, decrease: Action, increase: Action) -> Self {
        Spinner::new(label, value, decrease, increase).into()
    }
}
