//! Pairs of brackets and quotes (E8, docs/decisions/0178): the closing one comes with the opening one, is not doubled when it is
//! typed, goes with it at Backspace; what is selected goes between the two; Tab goes past the closing one.
//!
//! Rune's editor has pairs too (`auto_close_pairs`); it does not know a string from code, so they stay off and these are
//! made here before the field takes the key.

use std::ops::Range;

use rune::Caret;

use crate::editor::data::markup::is_markup;

use super::{
    change::{Change, Edit, line_start, moved, range_of},
    scan::{self, Code, Kind, Place},
};

/// The settings, and the pairs of the language of a plugin (`auto-closing`).
#[derive(Clone, Debug)]
pub struct Rules<'a> {
    pub language: &'a str,
    pub of_a_plugin: Vec<(char, char)>,
    pub brackets: bool,
    pub quotes: bool,
    /// Whether a bracket or a quote typed over a selection goes around it.
    pub surround: bool,
}

const BRACKETS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
const QUOTES: [char; 3] = ['"', '\'', '`'];

fn is_quote(character: char) -> bool {
    QUOTES.contains(&character)
}

/// The closing part of a bracket or a quote.
fn closing(open: char) -> Option<char> {
    let bracket = BRACKETS.iter().find(|(own, _)| *own == open);
    match bracket {
        Some((_, close)) => Some(*close),
        None => is_quote(open).then_some(open),
    }
}

/// The pairs that are closed in a language.
fn pairs_of(rules: &Rules<'_>, language: &str) -> Vec<(char, char)> {
    let quotes = |quotes: &[char]| -> Vec<(char, char)> {
        let quotes = quotes.iter().map(|&quote| (quote, quote));
        BRACKETS.into_iter().chain(quotes).collect()
    };
    let mut pairs = match language {
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact" => quotes(&QUOTES),
        "json" | "jsonc" => quotes(&['"']),
        "css" | "scss" | "less" | "postcss" => quotes(&['"', '\'']),
        "html" | "xml" => vec![('"', '"'), ('\'', '\'')],
        "markdown" => vec![('(', ')'), ('[', ']'), ('`', '`')],
        _ => rules.of_a_plugin.clone(),
    };
    pairs.retain(|(open, close)| match open == close {
        true => rules.quotes,
        false => rules.brackets,
    });
    pairs
}

/// Before what the closing part may come: not before a word nor a bracket that opens, which the opening one is typed for.
fn may_close_before(next: Option<char>) -> bool {
    next.is_none_or(|next| next.is_whitespace() || ";:.,=}])>`".contains(next))
}

fn is_word(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '$')
}

/// The character before a place and the one after it.
fn around(text: &str, at: usize) -> (Option<char>, Option<char>) {
    (text[..at].chars().next_back(), text[at..].chars().next())
}

/// What a typed character does at a caret.
#[derive(Debug, PartialEq)]
enum Act {
    /// Goes in like any other.
    Plain,
    /// The one that is there already is passed.
    Over,
    /// Goes in with its closing part.
    Pair(char),
    /// Goes around this range with its closing part; the marks the range had give their place.
    Around(Range<usize>, char),
}

/// What typing a character changes; `None`: nothing but what the field does itself.
pub fn typed(text: &str, carets: &[Caret], character: char, rules: &Rules<'_>) -> Option<Change> {
    let first = carets.first()?;
    let is_a_mark = closing(character).is_some()
        || BRACKETS.iter().any(|(_, close)| *close == character)
        || rules
            .of_a_plugin
            .iter()
            .any(|(open, close)| [*open, *close].contains(&character));
    if !is_a_mark {
        return None;
    }
    let place = Place::of(text, rules.language, range_of(first).start);
    let pairs = pairs_of(rules, place.language);
    let code = place.code(text, span(carets), scan::NEAR);
    let acts: Vec<Act> = carets
        .iter()
        .map(|caret| match caret.is_empty() {
            true => act(
                text,
                caret.focus,
                character,
                &pairs,
                code.as_ref(),
                place.language,
            ),
            false => match closing(character).filter(|_| rules.surround) {
                Some(close) => Act::Around(without_marks(text, range_of(caret), character), close),
                None => Act::Plain,
            },
        })
        .collect();
    if acts.iter().all(|act| *act == Act::Plain) {
        return None;
    }
    let length = character.len_utf8();
    let mut edits: Vec<Edit> = Vec::new();
    for (caret, act) in carets.iter().zip(&acts) {
        let range = range_of(caret);
        match act {
            Act::Plain => edits.push((range, character.to_string())),
            Act::Over => {}
            Act::Pair(close) => edits.push((range, format!("{character}{close}"))),
            Act::Around(inner, close) => {
                edits.push((range, format!("{character}{}{close}", &text[inner.clone()])));
            }
        }
    }
    let change = Change::new(edits, None);
    let carets = carets.iter().zip(&acts).map(|(caret, act)| {
        let start = moved(&change.edits, range_of(caret).start, false) + length;
        match act {
            Act::Around(inner, _) => super::change::selected(start..start + inner.len(), caret),
            _ => Caret::caret(start),
        }
    });
    Some(Change {
        carets: Some(carets.collect()),
        edits: change.edits,
    })
}

/// From the first caret to the last one.
fn span(carets: &[Caret]) -> Range<usize> {
    let start = carets.iter().map(|caret| range_of(caret).start).min();
    let end = carets.iter().map(|caret| range_of(caret).end).max();
    start.unwrap_or(0)..end.unwrap_or(0)
}

/// The selection without the quotes it is in when another quote goes around it, and without its brackets when another
/// bracket does: `'a'` becomes `"a"`.
fn without_marks(text: &str, range: Range<usize>, character: char) -> Range<usize> {
    let part = &text[range.clone()];
    let mut characters = part.chars();
    let (Some(first), Some(last)) = (characters.next(), characters.next_back()) else {
        return range;
    };
    let inner = &part[first.len_utf8()..part.len() - last.len_utf8()];
    let is_the_whole = match is_quote(first) {
        true => is_quote(character) && last == first && !inner.contains([first, character]),
        false => {
            let mut depth = 0_i32;
            let is_even = inner.chars().all(|one| {
                depth += i32::from(one == first) - i32::from(one == last);
                depth >= 0
            });
            !is_quote(character)
                && character != first
                && closing(first) == Some(last)
                && is_even
                && depth == 0
        }
    };
    match is_the_whole {
        true => range.start + first.len_utf8()..range.end - last.len_utf8(),
        false => range,
    }
}

fn act(
    text: &str,
    at: usize,
    character: char,
    pairs: &[(char, char)],
    code: Option<&Code<'_>>,
    language: &str,
) -> Act {
    let (before, next) = around(text, at);
    let closes = pairs.iter().any(|(_, close)| *close == character);
    if closes && next == Some(character) && is_the_end(text, at, character, code) {
        return Act::Over;
    }
    let Some((_, close)) = pairs.iter().find(|(open, _)| *open == character) else {
        return Act::Plain;
    };
    let pair = Act::Pair(*close);
    let is_a_quote = *close == character;
    let Some(code) = code else {
        let fits = match language {
            // Only the value of an attribute.
            _ if is_a_quote && is_markup(language) => {
                let is_in_a_tag = text[..at].rfind('<') > text[..at].rfind('>');
                before == Some('=') && is_in_a_tag
            }
            _ => !is_a_quote || before.is_none_or(|before| !is_word(before) && before != character),
        };
        return if fits && may_close_before(next) {
            pair
        } else {
            Act::Plain
        };
    };
    if let Some(words) = code.word_place(at) {
        let opens_code = character == '{'
            && code.tokens[words].kind == Kind::Template
            && text[..at].ends_with('$')
            && !text[..at].ends_with("\\$");
        return if opens_code { pair } else { Act::Plain };
    }
    if code.is_among_elements(at) {
        // Words: only the braces mean code there.
        let fits = character == '{' && (may_close_before(next) || next == Some('<'));
        return if fits { pair } else { Act::Plain };
    }
    let is_in_a_tag = code
        .bracket_around(at)
        .is_some_and(|open| code.tokens[open].kind == Kind::Open(b'<'));
    if !may_close_before(next) && !(is_in_a_tag && next == Some('/')) {
        return Act::Plain;
    }
    if is_a_quote {
        // A template may have a name before it: html`…`.
        let is_apart =
            before.is_none_or(|before| !is_quote(before) && (character == '`' || !is_word(before)));
        return if is_apart { pair } else { Act::Plain };
    }
    // The bracket may be missing before one that closes it already: `f a)`.
    let around = code.bracket_around(at);
    let waits = code.tokens[code.first_from(at)..].iter().any(|token| {
        token.kind == Kind::Close(character as u8)
            && token.mate().is_none()
            && token.parent() == around
    });
    if waits { Act::Plain } else { pair }
}

/// Whether the mark after the place is the end of a pair that has both: a mark typed there is this one. One more bracket
/// is wanted where an outer one waits for its end: `f(g(a|)`.
fn is_the_end(text: &str, at: usize, character: char, code: Option<&Code<'_>>) -> bool {
    let Some(code) = code else {
        let start = line_start(text, at);
        let line = &text[start..super::change::line_end(text, at)];
        let count = |wanted: char| line.matches(wanted).count();
        let open = BRACKETS.iter().find(|(_, close)| *close == character);
        return match open {
            Some((open, _)) => count(*open) <= count(character),
            None => text[start..at].matches(character).count() % 2 == 1,
        };
    };
    if is_quote(character) {
        return code.word_place(at).is_some_and(|words| {
            let token = &code.tokens[words];
            let has_quotes = matches!(token.kind, Kind::String | Kind::Template);
            has_quotes && token.is_closed() && token.inside().end == at
        });
    }
    let Some(token) = code.tokens.get(code.first_from(at)) else {
        return false;
    };
    if token.start != at || !matches!(token.kind, Kind::Close(_)) || token.mate().is_none() {
        return false;
    }
    let kind = token.mate().map(|open| code.tokens[open].kind);
    let mut around = token.parent();
    while let Some(open) = around {
        let outer = &code.tokens[open];
        if Some(outer.kind) == kind && outer.mate().is_none() {
            return false;
        }
        around = outer.parent();
    }
    true
}

/// What Backspace changes between the two marks of an empty pair: both go. `None`: no caret is in one.
pub fn backspace(text: &str, carets: &[Caret], rules: &Rules<'_>) -> Option<Change> {
    let first = carets.first()?;
    let place = Place::of(text, rules.language, range_of(first).start);
    let pairs = pairs_of(rules, place.language);
    let looks_empty = |at: usize| match around(text, at) {
        (Some(before), Some(next)) => pairs.contains(&(before, next)),
        _ => false,
    };
    if !carets
        .iter()
        .any(|caret| caret.is_empty() && looks_empty(caret.focus))
    {
        return None;
    }
    let code = place.code(text, span(carets), scan::NEAR);
    let is_empty = |at: usize| {
        let Some(code) = &code else {
            return looks_empty(at);
        };
        let of_brackets = |token: &scan::Token| {
            matches!(token.kind, Kind::Open(_))
                && token.end == at
                && token
                    .mate()
                    .is_some_and(|mate| code.tokens[mate].start == at)
        };
        let of_quotes = |token: &scan::Token| {
            matches!(token.kind, Kind::String | Kind::Template) && token.range() == (at - 1..at + 1)
        };
        let after = code.first_from(at);
        let before = after.checked_sub(1).map(|index| &code.tokens[index]);
        looks_empty(at) && before.is_some_and(|token| of_brackets(token) || of_quotes(token))
    };
    let mut any = false;
    let edits: Vec<Edit> = carets
        .iter()
        .map(|caret| {
            let range = range_of(caret);
            let gone = match range.is_empty() {
                true if is_empty(range.start) => {
                    any = true;
                    let (before, next) = around(text, range.start);
                    let length = |mark: Option<char>| mark.map_or(0, char::len_utf8);
                    range.start - length(before)..range.start + length(next)
                }
                true => rune::edit::prev_backspace(text, range.start)..range.start,
                false => range,
            };
            (gone, String::new())
        })
        .collect();
    let are_apart = |edits: &[Edit]| edits.windows(2).all(|two| two[0].0.end <= two[1].0.start);
    let change = Change::new(edits, None);
    if !any || !are_apart(&change.edits) {
        return None;
    }
    let places = carets.iter().map(|caret| {
        let at = range_of(caret).start;
        Caret::caret(moved(&change.edits, at, false))
    });
    Some(Change {
        carets: Some(places.collect()),
        edits: change.edits,
    })
}

/// Tab right before a closing bracket or quote: the caret goes past it. `None`: some caret is elsewhere, or there is
/// nothing before it on its line but the indentation.
pub fn tab_out(text: &str, carets: &[Caret], rules: &Rules<'_>) -> Option<Change> {
    let first = carets.first()?;
    let place = Place::of(text, rules.language, range_of(first).start);
    let everything = Rules {
        brackets: true,
        quotes: true,
        ..rules.clone()
    };
    let pairs = pairs_of(&everything, place.language);
    let looks_right = |caret: &Caret| {
        let next = text[caret.focus..].chars().next();
        let line = &text[line_start(text, caret.focus)..caret.focus];
        let is_closing = next.is_some_and(|next| pairs.iter().any(|(_, close)| *close == next));
        caret.is_empty() && is_closing && !line.trim().is_empty()
    };
    if !carets.iter().all(looks_right) {
        return None;
    }
    let code = place.code(text, span(carets), scan::NEAR);
    let ends_a_pair = |at: usize, mark: char| match (&code, is_quote(mark)) {
        (Some(code), false) => {
            let token = code.tokens.get(code.first_from(at));
            token.is_some_and(|token| token.start == at && token.mate().is_some())
        }
        _ => is_the_end(text, at, mark, code.as_ref()),
    };
    let mut places = Vec::new();
    for caret in carets {
        let mark = text[caret.focus..].chars().next()?;
        if !ends_a_pair(caret.focus, mark) {
            return None;
        }
        places.push(Caret::caret(caret.focus + mark.len_utf8()));
    }
    Some(Change {
        edits: Vec::new(),
        carets: Some(places),
    })
}

#[cfg(test)]
mod tests {
    use super::super::change::marked;
    use super::*;

    fn rules(language: &str) -> Rules<'_> {
        Rules {
            language,
            of_a_plugin: Vec::new(),
            brackets: true,
            quotes: true,
            surround: true,
        }
    }

    /// Types a character with the rules, as the field does where they have nothing to say.
    fn with(marked: &str, character: char, rules: &Rules<'_>) -> String {
        marked::run(marked, |text, carets| {
            typed(text, carets, character, rules).unwrap_or_else(|| {
                let edits: Vec<Edit> = carets
                    .iter()
                    .map(|caret| (range_of(caret), character.to_string()))
                    .collect();
                let change = Change::new(edits, None);
                let places = carets.iter().map(|caret| {
                    let start = moved(&change.edits, range_of(caret).start, false);
                    Caret::caret(start + character.len_utf8())
                });
                Change {
                    carets: Some(places.collect()),
                    edits: change.edits,
                }
            })
        })
    }

    fn ts(marked: &str, character: char) -> String {
        with(marked, character, &rules("typescript"))
    }

    /// E8: the closing bracket comes with the opening one, not before a word, not where it is already, not in words.
    #[test]
    fn e8_a_bracket_comes_with_its_closing_one() {
        assert_eq!(ts("f‸", '('), "f(‸)");
        assert_eq!(ts("f(‸)", '['), "f([‸])");
        assert_eq!(ts("f‸ a", '{'), "f{‸} a");
        assert_eq!(ts("‸a", '('), "(‸a");
        assert_eq!(ts("‸'a'", '('), "(‸'a'");
        assert_eq!(ts("f‸)", '('), "f(‸)", "it waits for this one");
        assert_eq!(ts("g(f‸)", '('), "g(f(‸))");
        assert_eq!(ts("'a‸'", '('), "'a(‸'");
        assert_eq!(ts("// a‸", '('), "// a(‸");
        assert_eq!(ts("`a ‸`", '{'), "`a {‸`");
        assert_eq!(ts("`a $‸`", '{'), "`a ${‸}`");
        assert_eq!(ts("`a \\$‸`", '{'), "`a \\${‸`");
        assert_eq!(ts("a‸\nb‸", '('), "a(‸)\nb(‸)");
    }

    /// E8: a closing mark typed over its own is not doubled; where one is missing it goes in.
    #[test]
    fn e8_a_closing_mark_is_typed_over() {
        assert_eq!(ts("f(a‸)", ')'), "f(a)‸");
        assert_eq!(ts("f(g(a‸)", ')'), "f(g(a)‸)");
        assert_eq!(ts("f(a‸]", ']'), "f(a]‸]");
        assert_eq!(ts("'a‸'", '\''), "'a'‸");
        assert_eq!(ts("`a${b}‸`", '`'), "`a${b}`‸");
        assert_eq!(ts("'a‸b'", '\''), "'a'‸b'");
        assert_eq!(ts("')‸)'", ')'), "'))‸)'");
        assert_eq!(ts("f(‸)\ng(‸)", ')'), "f()‸\ng()‸");
    }

    /// E8: a quote comes with its second one, not after a word nor in words; a template may have a name.
    #[test]
    fn e8_a_quote_comes_with_its_second_one() {
        assert_eq!(ts("a = ‸;", '\''), "a = '‸';");
        assert_eq!(ts("f(‸)", '"'), "f(\"‸\")");
        assert_eq!(ts("don‸", '\''), "don'‸");
        assert_eq!(ts("html‸", '`'), "html`‸`");
        assert_eq!(ts("a = 'b‸", '\''), "a = 'b'‸");
        assert_eq!(ts("a = ‸b", '\''), "a = '‸b");
        assert_eq!(ts("// ‸", '"'), "// \"‸");
        assert_eq!(ts("a = ''‸", '\''), "a = '''‸");
    }

    /// E8: a mark typed over a selection goes around it, which stays selected; another quote or bracket takes the place of
    /// the ones it has.
    #[test]
    fn e8_a_selection_goes_between_the_marks() {
        assert_eq!(ts("f(«a b»)", '['), "f([«a b»])");
        assert_eq!(ts("«a»+«b»", '"'), "\"«a»\"+\"«b»\"");
        assert_eq!(ts("«'a'»", '"'), "\"«a»\"");
        assert_eq!(ts("«'a \" b'»", '"'), "\"«'a \" b'»\"");
        assert_eq!(ts("«(a)»", '{'), "{«a»}");
        assert_eq!(ts("«(a)»", '('), "(«(a)»)");
        assert_eq!(ts("«(a) + (b)»", '['), "[«(a) + (b)»]");
        assert_eq!(ts("«a»", ')'), ")‸");
        assert_eq!(with("«a»", '(', &rules("plaintext")), "(«a»)");
    }

    /// E8: each language has its marks: HTML the quotes of an attribute, a script in it those of JavaScript, a plain text
    /// none, a language of a plugin its own; JSX has words where an apostrophe is one.
    #[test]
    fn e8_each_language_has_its_marks() {
        let html = rules("html");
        assert_eq!(with("<a b=‸>", '"', &html), "<a b=\"‸\">");
        assert_eq!(with("<a>it‸</a>", '\'', &html), "<a>it'‸</a>");
        assert_eq!(with("<a> ‸</a>", '(', &html), "<a> (‸</a>");
        assert_eq!(
            with("<script>\nf‸\n</script>", '(', &html),
            "<script>\nf(‸)\n</script>"
        );
        let tsx = rules("typescriptreact");
        assert_eq!(with("x = <a>it ‸</a>", '\'', &tsx), "x = <a>it '‸</a>");
        assert_eq!(with("x = <a>‸</a>", '{', &tsx), "x = <a>{‸}</a>");
        assert_eq!(with("x = <a>‸</a>", '(', &tsx), "x = <a>(‸</a>");
        assert_eq!(with("x = <a b=‸/>", '{', &tsx), "x = <a b={‸}/>");
        assert_eq!(with("‸", '(', &rules("plaintext")), "(‸");
        assert_eq!(with("{‸}", '\'', &rules("json")), "{'‸}");
        assert_eq!(with("a ‸", '[', &rules("markdown")), "a [‸]");
        assert_eq!(with("[a‸](b)", ']', &rules("markdown")), "[a]‸(b)");
        let own = Rules {
            of_a_plugin: vec![('[', ']'), ('"', '"')],
            ..rules("toml")
        };
        assert_eq!(with("a = ‸", '"', &own), "a = \"‸\"");
        assert_eq!(with("a = \"b‸\"", '"', &own), "a = \"b\"‸");
        assert_eq!(with("a = ‸", '(', &own), "a = (‸");
    }

    /// E8: each setting turns off its part.
    #[test]
    fn e8_the_settings_turn_the_pairs_off() {
        let ts = rules("typescript");
        let brackets = Rules {
            brackets: false,
            ..ts.clone()
        };
        assert_eq!(with("f‸", '(', &brackets), "f(‸");
        assert_eq!(with("f(a‸)", ')', &brackets), "f(a)‸)");
        assert_eq!(with("a = ‸", '\'', &brackets), "a = '‸'");
        let quotes = Rules {
            quotes: false,
            ..ts.clone()
        };
        assert_eq!(with("a = ‸", '\'', &quotes), "a = '‸");
        assert_eq!(with("f‸", '(', &quotes), "f(‸)");
        let surround = Rules {
            surround: false,
            ..ts
        };
        assert_eq!(with("«a»", '(', &surround), "(‸");
    }

    /// E8: Backspace takes both marks of an empty pair, only one elsewhere.
    #[test]
    fn e8_backspace_takes_an_empty_pair() {
        let ts = rules("typescript");
        let run = |marked: &str| {
            marked::run(marked, |text, carets| {
                backspace(text, carets, &ts).unwrap_or_default()
            })
        };
        assert_eq!(run("f(‸)"), "f‸");
        assert_eq!(run("a = '‸'"), "a = ‸");
        assert_eq!(run("`${‸}`"), "`$‸`");
        assert_eq!(run("f(a‸)"), "f(a‸)", "the field does it");
        assert_eq!(run("'(‸)'"), "'(‸)'");
        assert_eq!(run("'a'‸'b'"), "'a'‸'b'");
        assert_eq!(run("f(‸)\nab‸"), "f‸\na‸");
        let off = Rules {
            brackets: false,
            ..ts.clone()
        };
        assert_eq!(backspace("f()", &[Caret::caret(2)], &off), None);
    }

    /// E8: Tab goes past the closing mark right after the caret; in the indentation and before a word it is a Tab.
    #[test]
    fn e8_tab_goes_past_a_closing_mark() {
        let ts = rules("typescript");
        let run = |marked: &str| {
            let (text, carets) = marked::read(marked);
            let change = tab_out(&text, &carets, &ts)?;
            assert!(change.edits.is_empty());
            Some(marked::show(&text, &change.carets?))
        };
        assert_eq!(run("f(a‸)").as_deref(), Some("f(a)‸"));
        assert_eq!(run("f('a‸')").as_deref(), Some("f('a'‸)"));
        assert_eq!(run("`${a‸}`").as_deref(), Some("`${a}‸`"));
        assert_eq!(run("f(a‸)\ng(b‸)").as_deref(), Some("f(a)‸\ng(b)‸"));
        assert_eq!(run("f(\n  ‸)"), None);
        assert_eq!(run("f(‸a)"), None);
        assert_eq!(run("f(a‸)\ng‸"), None);
        assert_eq!(run("'a‸)'"), None);
        assert_eq!(run("f(«a»)"), None);
    }
}
