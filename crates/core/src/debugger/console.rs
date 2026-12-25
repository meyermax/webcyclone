//! What a program writes to its console (R21, RN-50, docs/decisions/0203): the messages of `console.…` with their levels, their
//! groups and the styles of `%c`, and the errors that nobody caught. An object in a message is the object itself: it is
//! opened as a value is.

use serde_json::Value;

use super::{
    isolate::Place,
    values::{Remote, text_of},
};

/// How much a message matters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    #[default]
    Log,
    Warning,
    Error,
}

/// A message of a program.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub what: What,
    /// The line of the person that wrote it.
    pub place: Option<Place>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Says(Level, Vec<Piece>),
    /// The messages after it are in it, until it [closes](Self::Closes); whether it is closed at first.
    Opens(Vec<Piece>, bool),
    Closes,
    /// `console.clear()`.
    Clears,
}

/// A part of a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Text(String, Style),
    Value(Box<Remote>),
}

/// What `%c` says of the text after it, as far as a console has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub color: Option<Color>,
    pub ground: Option<Color>,
    pub is_bold: bool,
    pub is_italic: bool,
    pub is_underlined: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8);

/// Node.js says most of what is no plain message twice: by the method, and by the `console.log` of the text that it made
/// of it. This is where the second one comes from.
const OF_NODE: &str = "node:internal/console";

/// Reads the messages of one thread.
#[derive(Debug, Default)]
pub(super) struct Console {
    /// The text of the last message comes in the next one, which Node.js makes of it: `console.table`, `console.trace`.
    waits_for_the_text: bool,
}

impl Console {
    /// The parameters of `Runtime.consoleAPICalled`; `None`: it says nothing by itself.
    pub fn read(&mut self, params: &Value) -> Option<What> {
        let frame = params.pointer("/stackTrace/callFrames/0");
        let is_of_node = frame
            .and_then(|frame| text_of(frame, "url"))
            .is_some_and(|url| url.starts_with(OF_NODE));
        let kind = text_of(params, "type").unwrap_or_default();
        if is_of_node {
            return match std::mem::take(&mut self.waits_for_the_text) {
                true => Some(What::Says(Level::Log, pieces(params))),
                false => None,
            };
        }
        self.waits_for_the_text = matches!(kind, "table" | "trace");
        let level = match kind {
            "table" | "trace" | "profile" | "profileEnd" => return None,
            "startGroup" => return Some(What::Opens(pieces(params), false)),
            "startGroupCollapsed" => return Some(What::Opens(pieces(params), true)),
            "endGroup" => return Some(What::Closes),
            "clear" => return Some(What::Clears),
            "debug" => Level::Debug,
            "warning" => Level::Warning,
            "error" => Level::Error,
            "assert" => {
                let mut said = pieces(params);
                let title = match said.is_empty() {
                    true => "Assertion failed",
                    false => "Assertion failed: ",
                };
                match said.first_mut() {
                    Some(Piece::Text(words, style)) if *style == Style::default() => {
                        words.insert_str(0, title);
                    }
                    _ => said.insert(0, Piece::Text(title.into(), Style::default())),
                }
                return Some(What::Says(Level::Error, said));
            }
            _ => Level::Log,
        };
        Some(What::Says(level, pieces(params)))
    }
}

/// The parameters of `Runtime.exceptionThrown`: the error with its stack.
pub(super) fn thrown(params: &Value) -> What {
    let details = &params["exceptionDetails"];
    let title = text_of(details, "text").unwrap_or("Uncaught");
    let error = details.get("exception").map(Remote::of);
    let words = match error {
        Some(error) if error.kind == "string" => format!("{title} {}", error.as_code()),
        Some(error) if !error.text.is_empty() => format!("{title} {}", error.text),
        _ => title.to_owned(),
    };
    What::Says(Level::Error, vec![Piece::Text(words, Style::default())])
}

fn pieces(params: &Value) -> Vec<Piece> {
    let values = params["args"].as_array().into_iter().flatten();
    formatted(values.map(Remote::of).collect())
}

/// The values of a message as `console.log` puts them together: the first one is the format of the others when it is a
/// text, what is left stands after it, with a blank between.
fn formatted(values: Vec<Remote>) -> Vec<Piece> {
    let mut values = values.into_iter().peekable();
    let mut said = Said::default();
    if let Some(format) = values.next_if(|first| first.kind == "string") {
        let mut rest = format.text.as_str();
        while let Some(at) = rest.find('%') {
            let (before, after) = rest.split_at(at);
            said.text(before);
            let sign = after[1..].chars().next();
            let known = sign.filter(|sign| "sdifjoOc%".contains(*sign));
            let Some(sign) = known.filter(|sign| *sign == '%' || values.peek().is_some()) else {
                said.text("%");
                rest = &after[1..];
                continue;
            };
            rest = &after[2..];
            let value = match sign {
                '%' => {
                    said.text("%");
                    continue;
                }
                _ => values.next().unwrap_or_default(),
            };
            match sign {
                'c' => said.style = style(&value.text),
                'd' => said.text(&number(&value, false)),
                'i' => said.text(&number(&value, true)),
                'f' => said.text(&number(&value, false)),
                's' if !value.has_more() => said.text(&value.text),
                _ => said.value(value),
            }
        }
        said.text(rest);
        said.is_begun = true;
    }
    for value in values {
        if said.is_begun {
            said.text(" ");
        }
        said.is_begun = true;
        match value.kind.as_str() {
            "string" => said.text(&value.text),
            _ => said.value(value),
        }
    }
    said.pieces
}

fn number(value: &Remote, is_whole: bool) -> String {
    let number = match value.kind.as_str() {
        "number" | "bigint" => return whole(&value.text, is_whole).to_owned(),
        "string" => value.text.trim(),
        _ => "",
    };
    match number.parse::<f64>() {
        Ok(_) => whole(number, is_whole).to_owned(),
        Err(_) => "NaN".to_owned(),
    }
}

fn whole(number: &str, is_whole: bool) -> &str {
    match number.find('.').filter(|_| is_whole) {
        Some(point) => &number[..point],
        None => number,
    }
}

#[derive(Default)]
struct Said {
    pieces: Vec<Piece>,
    style: Style,
    is_begun: bool,
}

impl Said {
    fn text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        match self.pieces.last_mut() {
            Some(Piece::Text(last, style)) if *style == self.style => last.push_str(text),
            _ => self.pieces.push(Piece::Text(text.to_owned(), self.style)),
        }
    }

    fn value(&mut self, value: Remote) {
        self.pieces.push(Piece::Value(Box::new(value)));
    }
}

/// The part of CSS that a console has.
fn style(css: &str) -> Style {
    let mut style = Style::default();
    for rule in css.split(';') {
        let Some((name, value)) = rule.split_once(':') else {
            continue;
        };
        let value = value.trim().to_ascii_lowercase();
        match name.trim().to_ascii_lowercase().as_str() {
            "color" => style.color = color(&value),
            "background" | "background-color" => style.ground = color(&value),
            "font-weight" => {
                let is_strong = value.parse::<u32>().is_ok_and(|weight| weight >= 600);
                style.is_bold = is_strong || value.starts_with("bold");
            }
            "font-style" => style.is_italic = value == "italic" || value == "oblique",
            "text-decoration" => style.is_underlined = value.contains("underline"),
            _ => {}
        }
    }
    style
}

/// The names that are used in consoles.
const COLORS: [(&str, u32); 26] = [
    ("black", 0x00_00_00),
    ("white", 0xff_ff_ff),
    ("red", 0xff_00_00),
    ("green", 0x00_80_00),
    ("blue", 0x00_00_ff),
    ("yellow", 0xff_ff_00),
    ("orange", 0xff_a5_00),
    ("purple", 0x80_00_80),
    ("magenta", 0xff_00_ff),
    ("fuchsia", 0xff_00_ff),
    ("cyan", 0x00_ff_ff),
    ("aqua", 0x00_ff_ff),
    ("lime", 0x00_ff_00),
    ("teal", 0x00_80_80),
    ("navy", 0x00_00_80),
    ("maroon", 0x80_00_00),
    ("olive", 0x80_80_00),
    ("gray", 0x80_80_80),
    ("grey", 0x80_80_80),
    ("silver", 0xc0_c0_c0),
    ("pink", 0xff_c0_cb),
    ("brown", 0xa5_2a_2a),
    ("gold", 0xff_d7_00),
    ("tomato", 0xff_63_47),
    ("crimson", 0xdc_14_3c),
    ("dodgerblue", 0x1e_90_ff),
];

/// `red`, `#f00`, `#ff0000`, `rgb(255, 0, 0)`.
fn color(value: &str) -> Option<Color> {
    let of = |number: u32| {
        let [_, red, green, blue] = number.to_be_bytes();
        Color(red, green, blue)
    };
    let known = COLORS.iter().find(|(name, _)| *name == value);
    if let Some((_, number)) = known {
        return Some(of(*number));
    }
    if let Some(digits) = value.strip_prefix('#') {
        let number = u32::from_str_radix(digits, 16).ok()?;
        return match digits.len() {
            3 => {
                let part = |shift: u32| (((number >> shift) & 0xf) * 0x11) as u8;
                Some(Color(part(8), part(4), part(0)))
            }
            6 => Some(of(number)),
            _ => None,
        };
    }
    let inside = value.strip_prefix("rgb")?.trim_start_matches('a');
    let inside = inside.strip_prefix('(')?.strip_suffix(')')?;
    let mut parts = inside
        .split([',', ' ', '/'])
        .filter(|part| !part.is_empty());
    let mut part = || parts.next()?.parse::<u8>().ok();
    Some(Color(part()?, part()?, part()?))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn called(kind: &str, args: Value, url: &str) -> Value {
        json!({"type": kind, "args": args, "stackTrace": {"callFrames": [{"url": url, "lineNumber": 3}]}})
    }

    fn text(text: &str) -> Value {
        json!({"type": "string", "value": text})
    }

    fn plain(words: &str) -> Vec<Piece> {
        vec![Piece::Text(words.into(), Style::default())]
    }

    /// The pieces in one line: a value is its text in brackets.
    fn line(pieces: &[Piece]) -> String {
        let words = pieces.iter().map(|piece| match piece {
            Piece::Text(text, _) => text.clone(),
            Piece::Value(value) => format!("[{}]", value.text),
        });
        words.collect()
    }

    /// R21, RN-50: the text of a message is put together as `console.log` does it.
    #[test]
    fn r21_rn50_the_text_of_a_message() {
        let of = |args: Value| {
            let params = called("log", args, "file:///a.js");
            match Console::default().read(&params) {
                Some(What::Says(Level::Log, pieces)) => line(&pieces),
                other => panic!("{other:?}"),
            }
        };
        let number = json!({"type": "number", "value": 4.5, "description": "4.5"});
        let object = json!({"type": "object", "description": "Item", "objectId": "1"});
        let all = json!([
            text("%s is %d, %i %% %o"),
            text("a"),
            number,
            number,
            object,
            text("b"),
            number
        ]);
        assert_eq!(of(all), "a is 4.5, 4 % [Item] b [4.5]");
        assert_eq!(of(json!([text("100% sure %s")])), "100% sure %s");
        assert_eq!(of(json!([text("%d%"), text("x")])), "NaN%");
        assert_eq!(of(json!([number, text("%s"), text("a")])), "[4.5] %s a");
        assert_eq!(of(json!([text("%s"), object])), "[Item]");
        assert_eq!(of(json!([text(""), text("a")])), " a");
        assert_eq!(of(json!([])), "");
    }

    /// RN-50: the levels, the groups, and what clears the console.
    #[test]
    fn r21_rn50_the_levels_and_the_groups() {
        let mut console = Console::default();
        let mut read = |kind: &str| {
            let args = json!([text("words")]);
            console.read(&called(kind, args, "file:///a.js"))
        };
        for (kind, level) in [
            ("debug", Level::Debug),
            ("log", Level::Log),
            ("info", Level::Log),
            ("count", Level::Log),
            ("warning", Level::Warning),
            ("error", Level::Error),
        ] {
            assert_eq!(
                read(kind),
                Some(What::Says(level, plain("words"))),
                "{kind}"
            );
        }
        let failed = What::Says(Level::Error, plain("Assertion failed: words"));
        assert_eq!(read("assert"), Some(failed));
        assert_eq!(read("startGroup"), Some(What::Opens(plain("words"), false)));
        let closed = What::Opens(plain("words"), true);
        assert_eq!(read("startGroupCollapsed"), Some(closed));
        assert_eq!(read("endGroup"), Some(What::Closes));
        assert_eq!(read("clear"), Some(What::Clears));
    }

    /// Node.js says a group, a count and the like twice, the second time by its own `console.log`; of a table and of a stack
    /// only the second one has the text.
    #[test]
    fn r21_what_node_says_twice_is_said_once() {
        let mut console = Console::default();
        let mut read = |kind: &str, words: &str, url: &str| {
            console.read(&called(kind, json!([text(words)]), url))
        };
        let (own, node) = ("file:///a.js", "node:internal/console/constructor");
        assert!(read("startGroup", "g", own).is_some());
        assert_eq!(read("log", "g", node), None);
        assert_eq!(read("table", "[object]", own), None);
        let table = What::Says(Level::Log, plain("┌─┐"));
        assert_eq!(read("log", "┌─┐", node), Some(table));
        assert_eq!(read("trace", "here", own), None);
        let trace = What::Says(Level::Log, plain("Trace: here\n    at a.js:1"));
        assert_eq!(
            read("error", "Trace: here\n    at a.js:1", node),
            Some(trace)
        );
        assert_eq!(read("log", "again", node), None);
    }

    /// RN-50: `%c` gives the text after it colors, weight and lines.
    #[test]
    fn r21_rn50_the_styles_of_a_message() {
        let args = json!([
            text("%cred%c plain"),
            text("color: Red; font-weight: bold"),
            text("")
        ]);
        let said = Console::default().read(&called("log", args, ""));
        let red = Style {
            color: Some(Color(255, 0, 0)),
            is_bold: true,
            ..Style::default()
        };
        let expected = vec![
            Piece::Text("red".into(), red),
            Piece::Text(" plain".into(), Style::default()),
        ];
        assert_eq!(said, Some(What::Says(Level::Log, expected)));
        let other = style(
            "background: #0f8; font-style: italic; text-decoration: underline; width: 5px; x",
        );
        let expected = Style {
            ground: Some(Color(0, 255, 136)),
            is_italic: true,
            is_underlined: true,
            ..Style::default()
        };
        assert_eq!(other, expected);
        assert_eq!(color("#1e90ff"), Some(Color(0x1e, 0x90, 0xff)));
        assert_eq!(color("rgba(1, 2, 3, 0.5)"), Some(Color(1, 2, 3)));
        assert_eq!(color("rgb(1 2 3)"), Some(Color(1, 2, 3)));
        for nothing in ["", "#12", "#zzz", "rgb(1, 2)", "rgb(1, 2, 300)", "nice"] {
            assert_eq!(color(nothing), None, "{nothing}");
        }
        assert!(!style("font-weight: 400").is_bold && style("font-weight:700").is_bold);
    }

    /// An error that nobody caught is said with its stack.
    #[test]
    fn r21_an_error_that_nobody_caught() {
        let details = |exception: Value| json!({"exceptionDetails": {"text": "Uncaught", "exception": exception}});
        let words = |params: Value| match thrown(&params) {
            What::Says(Level::Error, pieces) => line(&pieces),
            other => panic!("{other:?}"),
        };
        let error = json!({"type": "object", "subtype": "error", "description": "RangeError: no\n    at a.js:1"});
        assert_eq!(
            words(details(error)),
            "Uncaught RangeError: no\n    at a.js:1"
        );
        assert_eq!(words(details(text("a"))), "Uncaught \"a\"");
        assert_eq!(words(json!({})), "Uncaught");
    }
}
