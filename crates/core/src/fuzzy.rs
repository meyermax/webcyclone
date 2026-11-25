//! Fuzzy matching of titles, for palettes.

/// How much of a text and of a query is looked at: a title of a plugin may be of any length (REL-1).
const TEXT_LIMIT: usize = 200;
const QUERY_LIMIT: usize = 100;

/// For a character that is the first one of a word and for one right after the previous match. Side by
/// side is better: `quit` is rather `Force Quit` than `Quick UI Test`.
const WORD_START: i32 = 8;
const CONSECUTIVE: i32 = 10;
/// For any matched character.
const MATCH: i32 = 1;
/// For a query that is the whole text or the start of it. More than all the rest together can give.
const WHOLE: i32 = 20_000;
const START: i32 = 10_000;

/// How well a query matches a text, the greater the better. `None` if it does not.
///
/// The best one is the text itself, then the start of it, however the case and the spaces are. Otherwise
/// the words of the query may come in any order. A word matches when all its characters are in the text
/// one after another, better at the starts of words and side by side, but not necessarily so: `tpt` finds
/// `Toggle Project Tree`. An empty query matches everything.
pub fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    let title = text;
    let text = Text::new(title);
    let mut left = QUERY_LIMIT;
    let mut score = 0;
    for word in query.split_whitespace() {
        let word: Vec<char> = word.chars().take(left).map(lowercase).collect();
        left -= word.len();
        score += text.score(&word)?;
    }
    Some(score + start_score(query, title))
}

/// What it gives that the query is the whole text or the start of it.
fn start_score(query: &str, text: &str) -> i32 {
    let mut query = normalized(query).peekable();
    if query.peek().is_none() {
        return 0;
    }
    let mut text = normalized(text);
    loop {
        match (query.next(), text.next()) {
            (None, None) => return WHOLE,
            (None, Some(_)) => return START,
            (Some(wanted), Some(character)) if wanted == character => {}
            (Some(_), _) => return 0,
        }
    }
}

/// The characters in lower case with one space between the words, not more of them than is looked at.
fn normalized(text: &str) -> impl Iterator<Item = char> {
    let words = text.split_whitespace().enumerate();
    let characters = words.flat_map(|(index, word)| {
        let space = (index > 0).then_some(' ');
        space.into_iter().chain(word.chars().map(lowercase))
    });
    characters.take(TEXT_LIMIT)
}

/// The characters in lower case, and what it gives to match each of them.
struct Text(Vec<(char, i32)>);

impl Text {
    fn new(text: &str) -> Self {
        let mut characters = text.chars().take(TEXT_LIMIT).peekable();
        let mut previous = None;
        let mut text = Vec::new();
        while let Some(character) = characters.next() {
            let is_start = match previous.replace(character) {
                None => true,
                Some(previous) if !previous.is_alphanumeric() => true,
                Some(_) if !character.is_uppercase() => false,
                // `closeTab`, `HTTPProxy`
                Some(previous) => {
                    let next = characters.peek();
                    previous.is_lowercase()
                        || previous.is_uppercase() && next.is_some_and(|next| next.is_lowercase())
                }
            };
            let bonus = if is_start { MATCH + WORD_START } else { MATCH };
            text.push((lowercase(character), bonus));
        }
        Self(text)
    }

    /// The best of all the ways to find the word in the text.
    fn score(&self, word: &[char]) -> Option<i32> {
        // The best score when the part of the word seen so far ends at a character of the text.
        let mut ends: Vec<Option<i32>> = Vec::new();
        for (index, wanted) in word.iter().enumerate() {
            let mut next = Vec::with_capacity(self.0.len());
            // Of the ends before the previous character.
            let mut best: Option<i32> = None;
            for (at, (character, bonus)) in self.0.iter().enumerate() {
                let adjacent = at.checked_sub(1).and_then(|previous| *ends.get(previous)?);
                let before = match index {
                    0 => Some(0),
                    _ => adjacent.map(|score| score + CONSECUTIVE).max(best),
                };
                best = best.max(adjacent);
                let is_match = character == wanted;
                next.push(before.filter(|_| is_match).map(|score| score + bonus));
            }
            ends = next;
        }
        match word {
            [] => Some(0),
            _ => ends.into_iter().flatten().max(),
        }
    }
}

fn lowercase(character: char) -> char {
    character.to_lowercase().next().unwrap_or(character)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(query: &str, text: &str) -> bool {
        fuzzy_score(query, text).is_some()
    }

    #[test]
    fn ui4_a_query_matches_characters_in_their_order() {
        for (query, text) in [
            ("", "Quit"),
            ("  ", "Quit"),
            ("quit", "Quit"),
            ("QUIT", "quit"),
            ("qt", "Quit"),
            ("tpt", "Toggle Project Tree"),
            ("togtree", "Toggle Project Tree"),
            ("tree toggle", "Toggle Project Tree"),
            (" project  tree ", "Toggle Project Tree"),
            ("дерево", "Показать Дерево"),
            ("2", "Level 2"),
        ] {
            assert!(matches(query, text), "`{query}` finds `{text}`");
        }
        for (query, text) in [
            ("a", ""),
            ("tiuq", "Quit"),
            ("quitt", "Quit"),
            ("toggle quit", "Toggle Project Tree"),
            ("ttt", "Toggle Tree"),
        ] {
            assert!(!matches(query, text), "`{query}` does not find `{text}`");
        }
    }

    #[test]
    fn ui4_a_better_match_has_a_greater_score() {
        for (query, better, worse) in [
            ("tree", "Toggle Project Tree", "Toggle Terrible Edge"),
            ("tog", "Toggle Tree", "Stop Logging"),
            ("pt", "Project Tree", "Open Tab"),
            ("ct", "closeTab", "closetab"),
            ("theme", "Select Theme", "The Home"),
            ("find", "Find Action", "Unfinished"),
            ("p", "HTTPProxy", "Help"),
            ("proxy", "HTTPProxy", "Pay rows or xyz y"),
            ("hp", "HTTPProxy", "HTTPPROXY"),
            ("html", "Open HTML", "Hide Tool Menu Left"),
        ] {
            let score = |text| fuzzy_score(query, text).expect(text);
            assert!(
                score(better) > score(worse),
                "`{query}`: `{better}` is better than `{worse}`"
            );
        }
        // Not the first way to match, but the best one.
        assert_eq!(
            fuzzy_score("tree", "toggle retry tree"),
            fuzzy_score("tree", "x tree")
        );
    }

    /// The order of a palette: the greater score first, then by the alphabet.
    fn found<'a>(query: &str, titles: &[&'a str]) -> Vec<&'a str> {
        let mut found: Vec<_> = titles
            .iter()
            .filter_map(|title| Some((fuzzy_score(query, title)?, *title)))
            .collect();
        found.sort_by(|(score, title), (other_score, other)| {
            other_score.cmp(score).then(title.cmp(other))
        });
        found.into_iter().map(|(_, title)| title).collect()
    }

    /// The whole title, the start of a title, then the starts of words and what is side by side.
    #[test]
    fn ui4_the_best_matches_come_first() {
        for (query, expected) in [
            ("quit", &["Quit", "Force Quit", "Quick UI Test"][..]),
            ("set", &["Set", "Settings", "Select Editor Tab", "Reset"]),
            ("new", &["New", "New File", "Next Editor Window"]),
            ("find action", &["Find Action", "Advanced Find Action"]),
            ("Find Action", &["Find Action", "Advanced Find Action"]),
            ("find", &["Find", "Find Action", "Advanced Find Action"]),
            (
                "project",
                &[
                    "Project",
                    "Project Tree",
                    "Toggle Project Tree",
                    "Print Rows Object Act",
                ],
            ),
            ("run", &["Run", "Rename Unused Names", "Rerun"]),
            ("tab", &["Tab", "Close Tab", "Toggle All Bookmarks"]),
            ("git", &["Git", "Go to Implementation Test", "Legit Tool"]),
            (
                "action",
                &[
                    "Action",
                    "Find Action",
                    "Analyze Code Then Inspect Other Nodes",
                ],
            ),
            (
                "theme",
                &["Theme", "Toggle Light and Dark Theme", "The Home"],
            ),
            ("tpt", &["Toggle Project Tree", "Stop Tests"]),
        ] {
            let mut titles = expected.to_vec();
            titles.reverse();
            assert_eq!(found(query, &titles), expected, "`{query}`");
        }
    }

    /// Enter runs the first one, so a title that is typed to its end must be it.
    #[test]
    fn ui4_a_title_that_is_typed_to_its_end_is_the_first_one() {
        let mut titles: Vec<String> = [
            "Quit",
            "Force Quit",
            "Quick UI Test",
            "Set",
            "Settings",
            "New File",
            "New",
            "Find Action",
            "Advanced Find Action",
            "Find Action Find Action",
            "HTTPProxy",
            "HTTP Proxy",
            "a",
            "A B",
            "AB",
            "B A",
            "Toggle Project Tree",
            "Tree Project Toggle",
            "Дерево",
            "Показать Дерево",
            "Two\nLines",
            " Spaces  around ",
            "Straße",
        ]
        .map(str::to_owned)
        .into();
        titles.push("w ".repeat(60) + "end");
        titles.push("w ".repeat(60) + "end of it");
        titles.push("x".repeat(TEXT_LIMIT));
        titles.push("x".repeat(TEXT_LIMIT - 1));
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        for title in &titles {
            let typed = [
                title.to_string(),
                title.to_uppercase().replace("SS", "ß"),
                title.to_lowercase(),
                format!("  {title} "),
            ];
            for typed in typed {
                assert_eq!(found(&typed, &titles)[0], *title, "`{typed}`");
            }
        }
    }

    /// The order of the words does not matter, but then the query is not the title.
    #[test]
    fn ui4_the_words_of_a_title_in_another_order_are_not_the_title() {
        let score = |query| fuzzy_score(query, "Find Action").unwrap();
        assert!(score("find action") > score("find"));
        assert!(score("find") > score("action find"));
        assert!(score("find action") >= WHOLE);
        assert!(score("action find") < START);
        assert!(score("findaction") < START, "it is not how it is written");
    }

    #[test]
    fn ui4_an_empty_query_matches_everything_alike() {
        for text in ["", "Quit", "Force Quit"] {
            assert_eq!(fuzzy_score("", text), Some(0));
            assert_eq!(fuzzy_score(" \t", text), Some(0));
        }
    }

    /// Nothing else gives as much as the start of a title.
    #[test]
    fn ui4_the_tiers_do_not_mix() {
        let text: String = ["Ab"; TEXT_LIMIT / 2].concat();
        let most = fuzzy_score(&format!("b{}", &text[..QUERY_LIMIT - 1]), &text).unwrap();
        assert!(most < START, "{most}");
        let start = fuzzy_score(&text[..QUERY_LIMIT], &text).unwrap();
        assert!((START..WHOLE).contains(&start), "{start}");
        assert!(fuzzy_score("a", "A").unwrap() >= WHOLE);
    }

    /// The work does not grow with what a plugin or the user wrote.
    #[test]
    fn rel1_long_texts_are_cut() {
        let text = format!("{}end", "x".repeat(TEXT_LIMIT));
        assert!(!matches("end", &text));
        assert!(matches(&"x".repeat(10 * TEXT_LIMIT), &text));
        let words = "x ".repeat(QUERY_LIMIT) + "end";
        assert!(matches(&words, &text), "the rest is not looked at");
        assert_eq!(normalized(&"x".repeat(10 * TEXT_LIMIT)).count(), TEXT_LIMIT);
    }
}
