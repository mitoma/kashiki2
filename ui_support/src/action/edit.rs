use stroke_parser::{Action, ActionArgument, CommandName, CommandNamespace};
use text_buffer::action::EditorOperation;

use crate::{
    UiContext,
    layout_engine::World,
    ui::{SearchBox, TextInput},
};

use super::{ActionProcessor, InputResult};

macro_rules! edit_processor {
    ( $proc_name:ident, $name:expr, $editor_operation:ident ) => {
        pub struct $proc_name;
        impl ActionProcessor for $proc_name {
            fn namespace(&self) -> CommandNamespace {
                "edit".into()
            }

            fn name(&self) -> CommandName {
                $name.into()
            }

            fn process(
                &self,
                _arg: &ActionArgument,
                _context: &UiContext,
                world: &mut dyn World,
            ) -> InputResult {
                world.editor_operation(&EditorOperation::$editor_operation);
                InputResult::InputConsumed
            }
        }
    };
}

edit_processor!(EditReturn, "return", InsertEnter);
edit_processor!(EditBackspace, "backspace", Backspace);
edit_processor!(EditBackspaceWord, "backspace-word", BackspaceWord);
edit_processor!(EditDelete, "delete", Delete);
edit_processor!(EditDeleteWord, "delete-word", DeleteWord);
edit_processor!(EditPrevious, "previous", Previous);
edit_processor!(EditNext, "next", Next);
edit_processor!(EditBack, "back", Back);
edit_processor!(EditForward, "forward", Forward);
edit_processor!(EditBackWord, "back-word", BackWord);
edit_processor!(EditForwardWord, "forward-word", ForwardWord);
edit_processor!(EditHead, "head", Head);
edit_processor!(EditLast, "last", Last);
edit_processor!(EditUndo, "undo", Undo);
edit_processor!(EditBufferHead, "buffer-head", BufferHead);
edit_processor!(EditBufferLast, "buffer-last", BufferLast);
edit_processor!(EditMark, "mark", Mark);
edit_processor!(EditUnmark, "unmark", UnMark);

// Copy, Paste, Cut は OS 依存の処理なのでここ分岐して定義する。
// wasm で clipboard にアクセスするのは権限周りで制限があるのでひとまず internal な処理にする。

#[cfg(target_arch = "wasm32")]
static CLIPBOARD_FOR_WASM: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub struct EditCopy;
impl ActionProcessor for EditCopy {
    fn namespace(&self) -> CommandNamespace {
        "edit".into()
    }

    fn name(&self) -> CommandName {
        "copy".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        _context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        cfg_if::cfg_if! {
            if #[cfg(target_arch = "wasm32")] {
                world.editor_operation(&EditorOperation::Copy(|text| {
                    let mut clipboard = CLIPBOARD_FOR_WASM.lock().unwrap();
                    *clipboard = text;
                }));
            } else {
                world.editor_operation(&EditorOperation::Copy(|text| {
                    let _ = arboard::Clipboard::new().and_then(|mut context| context.set_text(text));
                }));
            }
        }
        InputResult::InputConsumed
    }
}

pub struct EditPaste;
impl ActionProcessor for EditPaste {
    fn namespace(&self) -> CommandNamespace {
        "edit".into()
    }

    fn name(&self) -> CommandName {
        "paste".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        cfg_if::cfg_if! {
            if #[cfg(target_arch = "wasm32")] {
                let _ = context;
                let clipboard = CLIPBOARD_FOR_WASM.lock().unwrap();
                let text = clipboard.clone();
                world.editor_operation(&EditorOperation::InsertString(text));
            } else {
                match arboard::Clipboard::new().and_then(|mut context| context.get_text()) {
                    Ok(text) => {
                        context.register_string(text.clone());
                        world.editor_operation(&EditorOperation::InsertString(text));
                    }
                    Err(_) => return InputResult::Noop,
                }
            }
        }
        InputResult::InputConsumed
    }
}

pub struct EditPasteRichText;
impl ActionProcessor for EditPasteRichText {
    fn namespace(&self) -> CommandNamespace {
        "edit".into()
    }

    fn name(&self) -> CommandName {
        "paste-rich-text".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        cfg_if::cfg_if! {
            if #[cfg(target_arch = "wasm32")] {
                let _ = context;
                let clipboard = CLIPBOARD_FOR_WASM.lock().unwrap();
                let text = clipboard.clone();
                world.editor_operation(&EditorOperation::InsertString(text));
            } else {
                let mut clipboard = arboard::Clipboard::new().unwrap();
                // HTML 形式であれば markdown に変換して貼り付ける。そうでなければテキスト形式で貼り付ける。
                let consumed = clipboard
                    .get()
                    .html()
                    .ok()
                    .and_then(|html| html_to_markdown_rs::convert(&html, Some(html_to_markdown_rs::ConversionOptions::builder().skip_images(true).build())).ok())
                    .and_then(|markdown| markdown.content)
                    .or_else(||clipboard.get().text().ok())
                    .map(|text| {
                        context.register_string(text.clone());
                        world.editor_operation(&EditorOperation::InsertString(text));
                    })
                    .is_some();
                if !consumed {
                    return InputResult::Noop;
                }
            }
        }
        InputResult::InputConsumed
    }
}

pub struct EditCut;
impl ActionProcessor for EditCut {
    fn namespace(&self) -> CommandNamespace {
        "edit".into()
    }

    fn name(&self) -> CommandName {
        "cut".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        _context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        cfg_if::cfg_if! {
            if #[cfg(target_arch = "wasm32")] {
                world.editor_operation(&EditorOperation::Cut(|text| {
                    let mut clipboard = CLIPBOARD_FOR_WASM.lock().unwrap();
                    *clipboard = text;
                }));
            } else {
                world.editor_operation(&EditorOperation::Cut(|text| {
                    let _ = arboard::Clipboard::new().and_then(|mut context| context.set_text(text));
                }));
            }
        }
        InputResult::InputConsumed
    }
}

pub struct EditHighlightUi;
impl ActionProcessor for EditHighlightUi {
    fn namespace(&self) -> CommandNamespace {
        "edit".into()
    }

    fn name(&self) -> CommandName {
        "highlight-ui".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        let model = TextInput::new(
            context,
            "キーワード検索".to_string(),
            None,
            Action::new_command("edit", "highlight"),
        );
        context.register_string("キーワード検索".to_string());
        world.add_modal(Box::new(model));
        world.re_layout();
        world.look_modal(crate::camera::CameraAdjustment::FitBoth);
        InputResult::InputConsumed
    }
}

pub struct EditHighlight;
impl ActionProcessor for EditHighlight {
    fn namespace(&self) -> CommandNamespace {
        "edit".into()
    }

    fn name(&self) -> CommandName {
        "highlight".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        _context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        if let ActionArgument::String2(keyword, _) = arg {
            world.editor_operation(&EditorOperation::Highlight(keyword.clone()));
        }
        InputResult::InputConsumed
    }
}

pub struct EditSearchUi;
impl ActionProcessor for EditSearchUi {
    fn namespace(&self) -> CommandNamespace {
        "edit".into()
    }

    fn name(&self) -> CommandName {
        "search-ui".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        if world.has_modal() || world.model_length() == 0 {
            return InputResult::InputConsumed;
        }
        world.document_editor_operation(&EditorOperation::UnMark);
        world.document_editor_operation(&EditorOperation::ClearSearch);
        context.register_string("文書内検索".to_owned());
        world.add_modal(Box::new(SearchBox::new(context)));
        world.re_layout();
        world.look_modal(crate::camera::CameraAdjustment::FitBoth);
        InputResult::InputConsumed
    }
}

pub struct EditSearchUpdate;
impl ActionProcessor for EditSearchUpdate {
    fn namespace(&self) -> CommandNamespace {
        "edit".into()
    }

    fn name(&self) -> CommandName {
        "search-update".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        _context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        if let ActionArgument::String(query) = arg {
            world.document_editor_operation(&EditorOperation::Search(query.clone()));
        }
        InputResult::InputConsumed
    }
}

pub struct EditSearchNext;
impl ActionProcessor for EditSearchNext {
    fn namespace(&self) -> CommandNamespace {
        "edit".into()
    }

    fn name(&self) -> CommandName {
        "search-next".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        _context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        world.document_editor_operation(&EditorOperation::SearchNext);
        InputResult::InputConsumed
    }
}

pub struct EditSearchPrevious;
impl ActionProcessor for EditSearchPrevious {
    fn namespace(&self) -> CommandNamespace {
        "edit".into()
    }

    fn name(&self) -> CommandName {
        "search-previous".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        _context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        world.document_editor_operation(&EditorOperation::SearchPrevious);
        InputResult::InputConsumed
    }
}

pub struct EditSearchClose;
impl ActionProcessor for EditSearchClose {
    fn namespace(&self) -> CommandNamespace {
        "edit".into()
    }

    fn name(&self) -> CommandName {
        "search-close".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        _context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        world.document_editor_operation(&EditorOperation::ClearSearch);
        InputResult::InputConsumed
    }
}
