use jiff::ZonedDateTime;
use stroke_parser::Action;
use ui_support::ui::{FileChooser, SelectBox, SelectOption, TextInput};
use ui_support::ui_context::UiContext;

use crate::{
    action_repository::{ActionNamespace, ActionRepository},
    categorized_memos::CategorizedMemos,
};

pub(crate) fn command_palette_select(context: &UiContext, narrow: Option<String>) -> SelectBox {
    let mut options = Vec::new();
    let memo_actions_only = narrow.as_deref() == Some("kashikishi");

    let action_repository = ActionRepository::default();

    for namespace in [
        ActionNamespace::Mode,
        ActionNamespace::System,
        ActionNamespace::Edit,
        ActionNamespace::World,
        ActionNamespace::ActionRecorder,
        ActionNamespace::Kashikishi,
    ] {
        if memo_actions_only && !matches!(namespace, ActionNamespace::Kashikishi) {
            continue;
        }
        for action_definition in action_repository.load_actions(namespace) {
            options.push(SelectOption::new(
                action_definition.description.clone(),
                action_definition.to_action(),
            ));
        }
    }
    SelectBox::new(
        context,
        "アクションの選択".to_string(),
        options,
        narrow.filter(|_| !memo_actions_only),
    )
}

pub(crate) fn insert_date_select(context: &UiContext) -> SelectBox {
    let now = ZonedDateTime::now();
    let today = now.date();
    let today_date = today.strftime("%Y/%m/%d").to_string();
    let today_datetime = now.strftime("%Y/%m/%d %H:%M:%S").to_string();
    let yesterday_date = today
        .yesterday()
        .expect("current date has a previous day")
        .strftime("%Y/%m/%d")
        .to_string();
    let tomorrow_date = today
        .tomorrow()
        .expect("current date has a next day")
        .strftime("%Y/%m/%d")
        .to_string();

    let options = vec![
        SelectOption::new(
            format!("現在({})", today_datetime),
            Action::ImeInput(today_datetime),
        ),
        SelectOption::new(
            format!("今日({})", today_date),
            Action::ImeInput(today_date),
        ),
        SelectOption::new(
            format!("昨日({})", yesterday_date),
            Action::ImeInput(yesterday_date),
        ),
        SelectOption::new(
            format!("明日({})", tomorrow_date),
            Action::ImeInput(tomorrow_date),
        ),
    ];
    SelectBox::new(context, "挿入したい日付を選択".to_string(), options, None)
}

pub(crate) fn move_category_ui(
    context: &UiContext,
    categorized_memos: &CategorizedMemos,
) -> SelectBox {
    let mut options = vec![];

    let mut has_archive = false;
    for category in categorized_memos.categories() {
        if category == "archive" {
            has_archive = true;
        }
        options.push(SelectOption::new_multiple(
            category.clone(),
            vec![Action::new_command_with_argument(
                "categorized-memo",
                "move-category",
                &category,
            )],
        ));
    }
    if !has_archive {
        options.push(SelectOption::new_multiple(
            "archive".to_string(),
            vec![Action::new_command_with_argument(
                "categorized-memo",
                "move-category",
                "archive",
            )],
        ));
    }

    SelectBox::new_without_action_name(
        context,
        "メモの移動先カテゴリーを選択".to_string(),
        options,
        None,
    )
}

pub(crate) fn move_memo_ui(context: &UiContext, categorized_memos: &CategorizedMemos) -> SelectBox {
    let mut options = Vec::new();
    for category in categorized_memos.categories() {
        options.push(SelectOption::new(
            category.clone(),
            Action::new_command_with_argument("categorized-memo", "move-memo", &category),
        ));
    }
    SelectBox::new_without_action_name(
        context,
        "移動先のカテゴリーを選択".to_string(),
        options,
        None,
    )
}

pub(crate) fn add_category_ui(context: &UiContext) -> TextInput {
    TextInput::new(
        context,
        "追加するカテゴリーを選択".to_string(),
        None,
        Action::new_command("categorized-memo", "add-category"),
    )
}

pub(crate) fn rename_category_select_ui(
    context: &UiContext,
    categorized_memos: &CategorizedMemos,
) -> SelectBox {
    let mut options = Vec::new();
    for category in categorized_memos.categories() {
        options.push(SelectOption::new(
            category.clone(),
            Action::new_command_with_argument("categorized-memo", "rename-category-ui", &category),
        ));
    }
    SelectBox::new_without_action_name(
        context,
        "名前を変更するカテゴリーを選択".to_string(),
        options,
        None,
    )
}

pub(crate) fn rename_category_ui(context: &UiContext, category_name: &str) -> TextInput {
    TextInput::new(
        context,
        "変更後の名前を入力".to_string(),
        Some(category_name.to_string()),
        Action::new_command("categorized-memo", "rename-category"),
    )
}

pub(crate) fn remove_category_ui(
    context: &UiContext,
    categorized_memos: &CategorizedMemos,
) -> SelectBox {
    let mut options = Vec::new();
    for category in categorized_memos.categories() {
        options.push(SelectOption::new(
            category.clone(),
            Action::new_command_with_argument("categorized-memo", "remove-category", &category),
        ));
    }
    SelectBox::new_without_action_name(
        context,
        "削除するカテゴリーを選択(中の文書はdefualtに移動します)".to_string(),
        options,
        None,
    )
}

pub(crate) fn open_file_ui(context: &UiContext) -> FileChooser {
    FileChooser::new(
        context,
        &std::env::current_dir().unwrap(),
        "ファイルを開く",
        Action::new_command("kashikishi", "open-file"),
    )
}
