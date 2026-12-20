use stroke_parser::{Action, ActionArgument};

pub struct SelectOption {
    pub(crate) text: String,
    pub(crate) actions: Vec<Action>,
    search_text_short: String,
    search_text: String,
}

impl SelectOption {
    pub fn new(text: String, action: Action) -> Self {
        let mut option = Self {
            text,
            actions: vec![action],
            search_text_short: String::new(),
            search_text: String::new(),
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
        };
        option.update_search_text();
        option
    }

    pub fn with_search_text(mut self, search_text: impl AsRef<str>) -> Self {
        let search_text = search_text.as_ref().to_lowercase();
        self.search_text_short.push(' ');
        self.search_text_short.push_str(&search_text);
        self.search_text.push(' ');
        self.search_text.push_str(&search_text);
        self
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
        Self::inner_contains_all(&self.search_text_short, keywords)
    }

    pub fn contains_all(&self, keywords: &[&str]) -> bool {
        Self::inner_contains_all(&self.search_text, keywords)
    }

    pub(crate) fn contains_all_normalized(
        &self,
        keywords: &[String],
        include_action_name: bool,
    ) -> bool {
        let text = if include_action_name {
            &self.search_text
        } else {
            &self.search_text_short
        };
        keywords.iter().all(|keyword| text.contains(keyword))
    }

    fn inner_contains_all(text: &str, keywords: &[&str]) -> bool {
        let keywords = keywords
            .iter()
            .map(|keyword| keyword.to_lowercase())
            .collect::<Vec<_>>();
        keywords.iter().all(|keyword| text.contains(keyword))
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
}
