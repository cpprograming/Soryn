#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    Tabs,
    Bookmarks,
}

pub enum Action<'a> {
    Nothing,
    Help,
    GroupName(&'a str),
    Command(&'static str),
    Link(u8),
    Search(SearchMode, &'a str),
    Address(&'a str),
}

pub fn search_input(input: &str) -> Option<(SearchMode, &str)> {
    let input = input.trim();
    if let Some(query) = input.strip_prefix('@') {
        Some((SearchMode::Tabs, query.trim()))
    } else {
        input
            .strip_prefix('#')
            .map(|query| (SearchMode::Bookmarks, query.trim()))
    }
}

pub fn parse(input: &str) -> Action<'_> {
    let input = input.trim();
    if let Some((mode, query)) = search_input(input) {
        return Action::Search(mode, query);
    }
    if input == "/gruppe" {
        return Action::GroupName("");
    }
    if let Some(name) = input.strip_prefix("/gruppe ") {
        return Action::GroupName(name.trim());
    }
    if input.bytes().all(|byte| byte.is_ascii_digit()) {
        if let Ok(number @ 1..=30) = input.parse::<u8>() {
            return Action::Link(number);
        }
    }
    match input {
        "" => Action::Nothing,
        "/hilfe" => Action::Help,
        "/neu" => Action::Command("new"),
        "/schließen" => Action::Command("close"),
        "/zurück" => Action::Command("back"),
        "/vor" => Action::Command("forward"),
        "/laden" => Action::Command("reload"),
        "/merken" => Action::Command("mark"),
        "/statistik" => Action::Command("stats"),
        "/suche" => Action::Command("search-picker"),
        "/statistik-an" => Action::Command("stats-on"),
        "/statistik-aus" => Action::Command("stats-off"),
        address => Action::Address(address),
    }
}

pub struct Query {
    mode: SearchMode,
    words: Vec<String>,
}

impl Query {
    pub fn new(mode: SearchMode, query: &str) -> Self {
        Self {
            mode,
            words: query.split_whitespace().map(str::to_lowercase).collect(),
        }
    }

    pub fn matches(&self, index: usize, title: &str, address: &str) -> bool {
        if self.words.is_empty() {
            return true;
        }
        let title = title.to_lowercase();
        let address = address.to_lowercase();
        self.words.iter().all(|word| {
            title.contains(word)
                || address.contains(word)
                || (self.mode == SearchMode::Tabs && word.parse::<usize>().ok() == Some(index + 1))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_commands_link_numbers_search_and_addresses() {
        assert!(matches!(parse(" /merken "), Action::Command("mark")));
        assert!(matches!(parse("30"), Action::Link(30)));
        assert!(matches!(parse("31"), Action::Address("31")));
        assert!(matches!(
            parse("# Rost "),
            Action::Search(SearchMode::Bookmarks, "Rost")
        ));
        assert!(matches!(
            parse("@ Beispiel "),
            Action::Search(SearchMode::Tabs, "Beispiel")
        ));
        assert!(matches!(
            parse("https://example.com/#fragment"),
            Action::Address(_)
        ));
    }

    #[test]
    fn combines_case_insensitive_title_address_and_tab_number() {
        let query = Query::new(SearchMode::Tabs, "ÜBER rust 2");
        assert!(query.matches(1, "Über die Sprache", "example.com/rust"));
        assert!(!query.matches(0, "Über die Sprache", "example.com/rust"));
        let query = Query::new(SearchMode::Bookmarks, "2");
        assert!(!query.matches(1, "Über die Sprache", "example.com/rust"));
    }
}
