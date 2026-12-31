use std::sync::mpsc::Sender;

use super::action::*;
use super::buffer::*;
use super::caret::*;

pub struct Editor {
    main_caret: Caret,
    mark: Option<Caret>,
    buffer: Buffer,
    undo_list: Vec<ReverseActions>,
    sender: Sender<ChangeEvent>,
    search_origin: Option<CellPosition>,
    search_keyword: Option<String>,
}

impl Editor {
    pub fn new(sender: Sender<ChangeEvent>) -> Self {
        Self {
            main_caret: Caret::new([0, 0].into(), &sender),
            mark: Option::None,
            buffer: Buffer::new(sender.clone()),
            undo_list: Vec::new(),
            sender,
            search_origin: None,
            search_keyword: None,
        }
    }

    // action を実行する前後で selection が変わった場合に、変更を sender に通知する
    #[inline]
    fn action_width_selection_update(
        &mut self,
        op: &EditorOperation,
        action: impl FnOnce(&mut Self),
    ) {
        let pre_selection = self.selection();

        // unmark 対象の操作の場合は action 実行前に選択範囲解除のためのイベントを送信する
        // なぜならアクション実行後にイベントを送信しても
        // BufferChar の座標が変わっていて正しく選択範囲を解除できないため
        if op.is_unmark_operation() {
            pre_selection.iter().cloned().for_each(|c| {
                self.sender.send(ChangeEvent::UnSelectChar(c)).unwrap();
            });
        }

        action(self);

        let post_selection = self.selection();
        if pre_selection != post_selection {
            let leave_selections = pre_selection
                .iter()
                .filter(|c| !post_selection.contains(c))
                .cloned()
                .collect::<Vec<_>>();
            leave_selections.iter().for_each(|c| {
                self.sender.send(ChangeEvent::UnSelectChar(*c)).unwrap();
            });

            let enter_selections = post_selection
                .iter()
                .filter(|c| !pre_selection.contains(c))
                .cloned()
                .collect::<Vec<_>>();
            enter_selections.iter().for_each(|c| {
                self.sender.send(ChangeEvent::SelectChar(*c)).unwrap();
            });
        }
    }

    pub fn operation(&mut self, op: &EditorOperation) {
        self.action_width_selection_update(op, |itself| {
            match op {
                EditorOperation::Undo => {
                    itself.undo();
                    return;
                }
                EditorOperation::Mark => {
                    itself.mark();
                    return;
                }
                EditorOperation::UnMark => {
                    itself.unmark();
                    return;
                }
                EditorOperation::Search(keyword) => {
                    itself.search(keyword);
                    return;
                }
                EditorOperation::SearchNext => {
                    itself.search_next();
                    return;
                }
                EditorOperation::SearchPrevious => {
                    itself.search_previous();
                    return;
                }
                EditorOperation::ClearSearch => {
                    itself.clear_search();
                    return;
                }
                _ => (),
            }
            let reverse_actions = BufferApplyer::apply_action(
                &mut itself.buffer,
                &mut itself.main_caret,
                &mut itself.mark,
                op,
                &itself.sender,
            );
            itself.undo_list.push(reverse_actions);

            if op.is_unmark_operation() {
                itself.unmark();
            }
        });
    }

    fn undo(&mut self) {
        if let Some(reverse_action) = self.undo_list.pop() {
            BufferApplyer::apply_reserve_actions(
                &mut self.buffer,
                &mut self.main_caret,
                &mut self.mark,
                &reverse_action,
                &self.sender,
            );
        }
    }

    pub fn mark(&mut self) {
        if let Some(current_mark) = self.mark {
            self.sender
                .send(ChangeEvent::RemoveCaret(current_mark))
                .unwrap();
        }
        self.mark = Some(Caret::new_mark(self.main_caret.position, &self.sender));
    }

    pub fn unmark(&mut self) {
        if let Some(current_mark) = self.mark {
            self.sender
                .send(ChangeEvent::RemoveCaret(current_mark))
                .unwrap();
            self.mark = None;
        }
    }

    fn search(&mut self, keyword: &str) {
        if let Some(previous) = self.search_keyword.take() {
            self.buffer.unhighlight(&previous);
        }
        if keyword.is_empty() {
            return;
        }
        self.search_origin.get_or_insert(self.main_caret.position);
        self.buffer.highlight(keyword);
        self.buffer.move_to_search_match(
            &mut self.main_caret,
            self.search_origin.unwrap(),
            keyword,
        );
        self.search_keyword = Some(keyword.to_owned());
    }

    fn search_next(&mut self) {
        if let Some(keyword) = self.search_keyword.clone() {
            self.buffer.move_to_next(&mut self.main_caret, &keyword);
        }
    }

    fn search_previous(&mut self) {
        if let Some(keyword) = self.search_keyword.clone() {
            self.buffer.move_to_previous(&mut self.main_caret, &keyword);
        }
    }

    fn clear_search(&mut self) {
        if let Some(keyword) = self.search_keyword.take() {
            self.buffer.unhighlight(&keyword);
        }
        self.search_origin = None;
    }

    pub fn to_buffer_string(&self) -> String {
        self.buffer.to_buffer_string()
    }

    pub fn buffer_chars(&self) -> Vec<Vec<BufferChar>> {
        self.buffer
            .lines
            .iter()
            .map(|line| line.chars.clone())
            .collect()
    }

    pub fn main_caret(&self) -> Caret {
        self.main_caret
    }

    pub fn mark_caret(&self) -> Option<Caret> {
        self.mark
    }

    fn selection(&self) -> Vec<BufferChar> {
        let Some(mark) = self.mark else {
            return Vec::new();
        };
        let (from, to) = if self.main_caret < mark {
            (self.main_caret.position, mark.position)
        } else {
            (mark.position, self.main_caret.position)
        };
        if from.is_same_row(&to) {
            self.buffer.lines[from.row].chars[from.col..to.col].to_vec()
        } else {
            let mut result = Vec::new();
            result.extend(self.buffer.lines[from.row].chars[from.col..].iter());
            for line in &self.buffer.lines[from.row + 1..to.row] {
                result.extend(line.chars.iter());
            }
            result.extend(self.buffer.lines[to.row].chars[..to.col].iter());
            result
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ChangeEvent {
    AddChar(BufferChar),
    MoveChar { from: BufferChar, to: BufferChar },
    RemoveChar(BufferChar),
    SelectChar(BufferChar),
    UnSelectChar(BufferChar),
    AddCaret(Caret),
    MoveCaret { from: Caret, to: Caret },
    RemoveCaret(Caret),
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn incremental_search_updates_from_the_original_caret_and_wraps() {
        let (sender, receiver) = channel();
        let mut editor = Editor::new(sender);
        editor.operation(&EditorOperation::InsertString(
            "first target\nmiddle\nlast target".to_owned(),
        ));
        receiver.try_iter().for_each(drop);

        editor.operation(&EditorOperation::Search("target".to_owned()));
        assert_eq!(editor.main_caret().position, [0, 6].into());
        editor.operation(&EditorOperation::SearchNext);
        assert_eq!(editor.main_caret().position, [2, 5].into());
        editor.operation(&EditorOperation::SearchPrevious);
        assert_eq!(editor.main_caret().position, [0, 6].into());

        editor.operation(&EditorOperation::Search("middle".to_owned()));
        assert_eq!(editor.main_caret().position, [1, 0].into());
        editor.operation(&EditorOperation::ClearSearch);

        let events = receiver.try_iter().collect::<Vec<_>>();
        assert!(events.iter().any(|event| matches!(
            event,
            ChangeEvent::UnSelectChar(character) if character.position == [1, 0].into()
        )));
    }

    #[test]
    fn empty_search_does_not_highlight_or_move() {
        let (sender, receiver) = channel();
        let mut editor = Editor::new(sender);
        editor.operation(&EditorOperation::InsertString("text".to_owned()));
        receiver.try_iter().for_each(drop);

        let caret = editor.main_caret();
        editor.operation(&EditorOperation::Search(String::new()));

        assert_eq!(editor.main_caret().position, caret.position);
        assert!(receiver.try_iter().next().is_none());
    }
}
