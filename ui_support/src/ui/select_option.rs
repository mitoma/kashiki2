use stroke_parser::{Action, ActionArgument};

pub(super) const SEARCH_EXCERPT_CHARS: usize = 32;
const SEARCH_EXCERPT_CONTEXT_CHARS: usize = 8;

struct AdditionalSearchText {
    original: String,
    normalized: String,
}

pub struct SelectOption {
    pub(crate) text: String,
    pub(crate) actions: Vec<Action>,
    search_text_short: String,
    search_text: String,
    additional_search_text: Option<AdditionalSearchText>,
}

impl SelectOption {
    pub fn new(text: String, action: Action) -> Self {
        let mut option = Self {
            text,
            actions: vec![action],
            search_text_short: String::new(),
            search_text: String::new(),
            additional_search_text: None,
        };
        option.update_search_text();
        option
    }

    pub fn new_multiple(text: String, actions: Vec<Action>) -> Self {
        let mut option = Self {
            text,
            actions,
            search_text_short: String::new(),
            search_text: String::new(),
            additional_search_text: None,
        };
        option.update_search_text();
        option
    }

    /// 表示名とは別の検索対象を設定する。表示名だけでは一致しない場合は抜粋に使う。
    pub fn with_search_text(mut self, search_text: impl AsRef<str>) -> Self {
        let text = search_text.as_ref();
        self.additional_search_text = (!text.trim().is_empty()).then(|| AdditionalSearchText {
            original: text.to_owned(),
            normalized: text.to_lowercase(),
        });
        self
    }

    pub(super) fn has_additional_search_text(&self) -> bool {
        self.additional_search_text.is_some()
    }

    fn update_search_text(&mut self) {
        self.search_text_short = self.text.to_lowercase();
        self.search_text = self.option_string(0).to_lowercase();
    }

    pub fn option_string_short(&self) -> String {
        self.text.to_string()
    }

    pub fn option_string(&self, padding: usize) -> String {
        if self.actions.len() == 1
            && let Action::Command(namespace, name, arg) = &self.actions[0]
        {
            match arg {
                ActionArgument::String(_)
                | ActionArgument::String2(_, _)
                | ActionArgument::String3(_, _, _)
                | ActionArgument::String4(_, _, _, _)
                | ActionArgument::Integer(_)
                | ActionArgument::Float(_)
                | ActionArgument::Point(_) => {
                    return format!(
                        "{} {padding}{}:{}({})",
                        self.text,
                        **namespace,
                        **name,
                        arg,
                        padding = " ".repeat(padding)
                    );
                }
                ActionArgument::None => {
                    return format!(
                        "{} {padding}{}:{}",
                        self.text,
                        **namespace,
                        **name,
                        padding = " ".repeat(padding)
                    );
                }
            }
        }
        self.text.to_string()
    }

    pub fn contains_all_for_short(&self, keywords: &[&str]) -> bool {
        self.inner_contains_all(keywords, false)
    }

    pub fn contains_all(&self, keywords: &[&str]) -> bool {
        self.inner_contains_all(keywords, true)
    }

    pub(crate) fn contains_all_normalized(
        &self,
        keywords: &[String],
        include_action_name: bool,
    ) -> bool {
        let label = self.normalized_label(include_action_name);
        keywords.iter().all(|keyword| {
            label.contains(keyword)
                || self
                    .additional_search_text
                    .as_ref()
                    .is_some_and(|text| text.normalized.contains(keyword))
        })
    }

    fn normalized_label(&self, include_action_name: bool) -> &str {
        if include_action_name {
            &self.search_text
        } else {
            &self.search_text_short
        }
    }

    fn inner_contains_all(&self, keywords: &[&str], include_action_name: bool) -> bool {
        let keywords = keywords
            .iter()
            .map(|keyword| keyword.to_lowercase())
            .collect::<Vec<_>>();
        self.contains_all_normalized(&keywords, include_action_name)
    }

    pub(super) fn search_excerpt(
        &self,
        keywords: &[String],
        include_action_name: bool,
    ) -> Option<String> {
        let text = self.additional_search_text.as_ref()?;
        let label = self.normalized_label(include_action_name);
        let (keyword, mut offset) = keywords
            .iter()
            .filter(|keyword| !label.contains(*keyword))
            .find_map(|keyword| {
                text.normalized
                    .find(keyword)
                    .map(|offset| (keyword, offset))
            })?;

        // 小文字化でバイト長が変わる場合も、元の文字位置を使って切り出す。
        let match_start = text
            .original
            .chars()
            .take_while(|ch| {
                let len = ch.to_lowercase().map(char::len_utf8).sum::<usize>();
                if offset < len {
                    return false;
                }
                offset -= len;
                true
            })
            .count();
        let context = SEARCH_EXCERPT_CONTEXT_CHARS
            .min(SEARCH_EXCERPT_CHARS.saturating_sub(keyword.chars().count()));
        let start = match_start.saturating_sub(context);
        let mut chars = text.original.chars().skip(start);
        let excerpt: String = chars.by_ref().take(SEARCH_EXCERPT_CHARS).collect();
        let prefix = if start > 0 { "…" } else { "" };
        let suffix = if chars.next().is_some() { "…" } else { "" };
        let single_line = excerpt.split_whitespace().collect::<Vec<_>>().join(" ");
        Some(format!("{prefix}{single_line}{suffix}"))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_contains_all() {
        let option =
            SelectOption::new("test".to_string(), Action::new_command("namespace", "name"));
        assert!(option.contains_all(&["test"]));
        assert!(!option.contains_all(&["test", "test2"]));
        assert!(option.contains_all(&["namespace:name"]));
        assert!(option.contains_all(&["name"]));
    }

    #[test]
    fn test_contains_all_for_short() {
        let option =
            SelectOption::new("test".to_string(), Action::new_command("namespace", "name"));
        assert!(option.contains_all_for_short(&["test"]));
        assert!(!option.contains_all_for_short(&["test", "test2"]));
        assert!(!option.contains_all_for_short(&["namespace:name"]));
        assert!(!option.contains_all_for_short(&["name"]));
    }

    #[test]
    fn search_text_is_included_without_changing_the_display_label() {
        let option = SelectOption::new(
            "Memo title".to_string(),
            Action::new_command("namespace", "name"),
        )
        .with_search_text("Body has UniquePhrase");

        assert!(option.contains_all_for_short(&["uniquEPhrase"]));
        assert!(option.contains_all(&["uniquephrase"]));
        assert!(!option.contains_all_for_short(&["body", "missing"]));
        assert_eq!(option.option_string_short(), "Memo title");
    }

    #[test]
    fn excerpt_keeps_original_case_and_bounds_multiline_unicode_context() {
        let body = format!("{}直前\r\n一致Key\t直後{}", "İ".repeat(40), "続".repeat(40));
        let option = SelectOption::new("予定".to_owned(), Action::new_command("memo", "open"))
            .with_search_text(body);
        let keywords = ["予定".to_owned(), "一致key".to_owned()];

        assert!(option.contains_all_normalized(&keywords, false));
        let excerpt = option.search_excerpt(&keywords, false).unwrap();
        assert!(excerpt.contains("直前 一致Key 直後"));
        assert!(excerpt.starts_with('…') && excerpt.ends_with('…'));
        assert!(excerpt.chars().count() <= SEARCH_EXCERPT_CHARS + 2);
    }
}
