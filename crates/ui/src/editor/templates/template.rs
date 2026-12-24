//! The text of a template and the places to fill in (E21, E47, E48, docs/decisions/0181). A template is written as in
//! WebStorm: `$NAME$` is a variable, `$END$` is where the caret goes at the end, `$$` is a dollar. A line break takes
//! the indentation of the line the template goes into, a tab at the start of a line is one step of the indentation of
//! the document.

use std::{collections::BTreeMap, ops::Range};

/// Where the caret goes after the last stop.
const END: &str = "END";

/// A template as it goes into a text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Expansion {
    pub text: String,
    /// What Tab goes through, in order. The places of one stop have the same text, the caret is in all of them.
    pub stops: Vec<Vec<Range<usize>>>,
    /// Where the caret goes after the last stop, in bytes of `text`.
    pub end: usize,
}

/// How lines begin where a template goes in.
#[derive(Clone, Copy, Debug)]
pub struct Layout<'a> {
    /// The indentation of the line the template goes into.
    pub indent: &'a str,
    /// One step of the indentation of the document.
    pub unit: &'a str,
}

/// What a variable is when the template goes in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// Known: no stop.
    Known(String),
    /// Asked of the person: a stop with this text at first.
    Asked(String),
}

#[derive(Debug, PartialEq, Eq)]
enum Piece<'a> {
    Text(&'a str),
    Variable(&'a str),
}

fn is_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|first: char| first.is_ascii_digit())
        && name
            .chars()
            .all(|it| it.is_ascii_alphanumeric() || it == '_')
}

fn pieces(template: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let (mut from, mut at) = (0, 0);
    while let Some(found) = template[at..].find('$') {
        let dollar = at + found;
        let rest = &template[dollar + 1..];
        let name = rest.find('$').map(|end| &rest[..end]);
        match name {
            Some("") => {
                // The first of the two dollars stays.
                pieces.push(Piece::Text(&template[from..=dollar]));
                at = dollar + 2;
                from = at;
            }
            Some(name) if is_name(name) => {
                pieces.push(Piece::Text(&template[from..dollar]));
                pieces.push(Piece::Variable(name));
                at = dollar + name.len() + 2;
                from = at;
            }
            // `${name}` of a template literal and the like: a dollar of the text.
            _ => at = dollar + 1,
        }
    }
    pieces.push(Piece::Text(&template[from..]));
    pieces
}

/// The variables of a template but `$END$`, each once, in the order they are written.
pub fn variables(template: &str) -> Vec<&str> {
    let mut names = Vec::new();
    for piece in pieces(template) {
        if let Piece::Variable(name) = piece
            && name != END
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    names
}

/// The template with its variables, as it goes into a text. Each variable is asked about once.
pub fn expand(
    template: &str,
    layout: Layout<'_>,
    mut value: impl FnMut(&str) -> Value,
) -> Expansion {
    let mut out = Expansion::default();
    let mut end = None;
    let mut known: Vec<(&str, Value, Option<usize>)> = Vec::new();
    // The tabs at the start of the line of the template that is written now.
    let mut own_tabs = 0;
    let mut at_line_start = false;
    for piece in pieces(template) {
        match piece {
            Piece::Text(text) => {
                for (number, line) in text.split('\n').enumerate() {
                    if number > 0 {
                        out.text.push('\n');
                        own_tabs = 0;
                        at_line_start = true;
                    }
                    let mut rest = line;
                    if at_line_start || out.text.is_empty() {
                        let tabs = rest.len() - rest.trim_start_matches('\t').len();
                        rest = &rest[tabs..];
                        own_tabs += tabs;
                        let last = number + 1 == text.split('\n').count();
                        // An empty line has no indentation; the end of the text may have a variable after it.
                        if rest.is_empty() && !last {
                            continue;
                        }
                        if at_line_start {
                            out.text.push_str(layout.indent);
                        }
                        out.text.push_str(&layout.unit.repeat(tabs));
                        at_line_start = false;
                    }
                    out.text.push_str(rest);
                }
            }
            Piece::Variable(END) => end = Some(out.text.len()),
            Piece::Variable(name) => {
                let index = known.iter().position(|(of, _, _)| *of == name);
                let index = index.unwrap_or_else(|| {
                    known.push((name, value(name), None));
                    known.len() - 1
                });
                let (_, value, stop) = &mut known[index];
                let start = out.text.len();
                match value {
                    Value::Known(text) => {
                        // The lines of a selection that goes inside something move with it.
                        let step = format!("\n{}", layout.unit.repeat(own_tabs));
                        match own_tabs {
                            0 => out.text.push_str(text),
                            _ => out.text.push_str(&text.replace('\n', &step)),
                        }
                    }
                    Value::Asked(text) => {
                        out.text.push_str(text);
                        let place = start..out.text.len();
                        match stop {
                            Some(stop) => out.stops[*stop].push(place),
                            None => {
                                *stop = Some(out.stops.len());
                                out.stops.push(vec![place]);
                            }
                        }
                    }
                }
            }
        }
    }
    out.end = end.unwrap_or(out.text.len());
    out
}

/// The text of a provider with its places, as it goes into a text: the lines after the first one get the indentation of
/// the line they go into, the tabs they start with become steps of the document. A stop has a number and its place, in
/// UTF-16 code units; 0 is where the caret ends, which is the end of the text without one.
pub fn provided(text: &str, stops: &[(u32, Range<usize>)], layout: Layout<'_>) -> Expansion {
    let mut out = Expansion::default();
    // Where each unit of `text` is in the text that goes in.
    let mut there = Vec::with_capacity(text.len() + 1);
    let mut is_at_the_start = false;
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        there.resize(there.len() + character.len_utf16(), out.text.len());
        match character {
            '\r' => {}
            '\n' => {
                out.text.push('\n');
                is_at_the_start = true;
                let is_a_place = stops.iter().any(|(_, place)| place.start == there.len());
                if is_a_place || !matches!(characters.peek(), Some('\r' | '\n')) {
                    out.text.push_str(layout.indent);
                }
            }
            '\t' if is_at_the_start => out.text.push_str(layout.unit),
            _ => {
                is_at_the_start = false;
                out.text.push(character);
            }
        }
    }
    let at = |unit: usize| there.get(unit).copied().unwrap_or(out.text.len());
    let mut numbered: BTreeMap<u32, Vec<Range<usize>>> = BTreeMap::new();
    for (number, place) in stops {
        let places = numbered.entry(*number).or_default();
        let place = at(place.start)..at(place.end);
        // What is typed goes to all of them, so they begin with the same text.
        let first = places.first().unwrap_or(&place);
        if out.text[first.clone()] == out.text[place.clone()] {
            places.push(place);
        }
    }
    let last = numbered
        .remove(&0)
        .and_then(|places| places.into_iter().next());
    out.end = last.as_ref().map_or(out.text.len(), |place| place.end);
    out.stops = numbered.into_values().collect();
    // A last place with a text is one to change.
    out.stops.extend(
        last.filter(|place| !place.is_empty())
            .map(|place| vec![place]),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Layout<'_> = Layout {
        indent: "",
        unit: "  ",
    };

    fn asked(name: &str) -> Value {
        Value::Asked(name.to_lowercase())
    }

    /// A stop with one place.
    fn one(place: Range<usize>) -> Vec<Range<usize>> {
        vec![place]
    }

    /// The contract (docs/decisions/0194), E21: the stops go in the order of their numbers, the places of one number are one
    /// stop, the caret ends at 0 or after the text.
    #[test]
    fn api_e21_the_places_of_a_provider_are_stops() {
        let stops = [(2, 4..5), (1, 0..1), (0, 9..9), (1, 6..7)];
        let out = provided("a = b(a, );", &stops, PLAIN);
        assert_eq!(out.text, "a = b(a, );");
        assert_eq!(out.stops, [vec![0..1, 6..7], one(4..5)]);
        assert_eq!(out.end, 9);
        let out = provided("a = b", &[(1, 0..1), (1, 4..5)], PLAIN);
        assert_eq!(out.stops, [one(0..1)], "another text is not typed at once");
        assert_eq!(out.end, 5);
        let out = provided("f(name)", &[(0, 2..6)], PLAIN);
        assert_eq!((out.stops, out.end), (vec![one(2..6)], 6));
        // UTF-16 code units, bytes.
        let out = provided("é😀x", &[(1, 3..4)], PLAIN);
        assert_eq!(out.stops, [one(6..7)]);
        assert_eq!(provided("a", &[(1, 5..9)], PLAIN).stops, [one(1..1)]);
    }

    /// The same: the lines are indented as the text around, an empty one only when the caret goes there.
    #[test]
    fn api_e21_the_lines_of_a_provider_are_indented() {
        let layout = Layout {
            indent: "\t",
            unit: "  ",
        };
        let out = provided("{\r\n\t$\ta\n\n\n}", &[(1, 8..8)], layout);
        assert_eq!(out.text, "{\n\t  $\ta\n\t\n\n\t}");
        assert_eq!(out.stops, [one(10..10)]);
    }

    /// E48: every place of a variable is in one stop, the stops are in the order of the text, the caret ends at `$END$`.
    #[test]
    fn e48_a_variable_is_one_stop_with_all_its_places() {
        let template = "for (let $I$ = 0; $I$ < $N$; $I$++) $END$;";
        let out = expand(template, PLAIN, asked);
        assert_eq!(out.text, "for (let i = 0; i < n; i++) ;");
        let texts = |stop: &Vec<Range<usize>>| {
            let texts = stop.iter().map(|place| out.text[place.clone()].to_owned());
            texts.collect::<Vec<_>>()
        };
        let stops: Vec<_> = out.stops.iter().map(texts).collect();
        assert_eq!(stops, [vec!["i", "i", "i"], vec!["n"]]);
        assert_eq!(out.stops[0][1], 16..17);
        assert_eq!(&out.text[out.end..], ";");
        assert_eq!(variables(template), ["I", "N"]);
    }

    /// E48: without `$END$` the caret ends after the text; `$$` is a dollar, and so is one that starts no variable.
    #[test]
    fn e48_a_dollar_that_is_no_variable_stays() {
        let out = expand("`${a}$$b` $1$ $", PLAIN, asked);
        assert_eq!(out.text, "`${a}$b` $1$ $");
        assert_eq!(out.stops, Vec::<Vec<Range<usize>>>::new());
        assert_eq!(out.end, out.text.len());
    }

    /// E48: the lines take the indentation of the line and the steps of the document; an empty line has none, the line of
    /// `$END$` has its own.
    #[test]
    fn e48_the_lines_are_indented_as_the_text_around() {
        let layout = Layout {
            indent: "\t",
            unit: "    ",
        };
        let out = expand("if ($A$) {\n\t$END$\n\n}", layout, asked);
        assert_eq!(out.text, "if (a) {\n\t    \n\n\t}");
        assert_eq!(out.end, "if (a) {\n\t    ".len());
    }

    /// E48: the lines of a selection go inside with the step of the line of the variable; a known value is no stop.
    #[test]
    fn e48_a_selection_moves_inside_with_all_its_lines() {
        let layout = Layout {
            indent: "  ",
            unit: "  ",
        };
        let selection = |_: &str| Value::Known("a();\n  b();".into());
        let out = expand("try {\n\t$SELECTION$\n}", layout, selection);
        assert_eq!(out.text, "try {\n    a();\n    b();\n  }");
        assert!(out.stops.is_empty());
        let out = expand("f($SELECTION$)", layout, selection);
        assert_eq!(out.text, "f(a();\n  b();)");
    }
}
