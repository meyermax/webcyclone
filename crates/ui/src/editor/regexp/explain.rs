//! A regular expression by its parts, in words (LG-089).

use std::ops::Range;

use rust_i18n::t;

use super::read::{Node, Pattern, Set, Switches, Times, What, Wrong};

/// A part of an expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub depth: usize,
    /// In the pattern.
    pub range: Range<usize>,
    pub words: String,
}

/// What is wrong, for the person.
pub fn words_of(wrong: Wrong) -> String {
    match wrong {
        Wrong::Flags => t!("editor.regexp.wrong.flags"),
        Wrong::OpenGroup => t!("editor.regexp.wrong.open_group"),
        Wrong::ClosedTwice => t!("editor.regexp.wrong.closed_twice"),
        Wrong::OpenSet => t!("editor.regexp.wrong.open_set"),
        Wrong::NothingToRepeat => t!("editor.regexp.wrong.nothing_to_repeat"),
        Wrong::TimesOutOfOrder => t!("editor.regexp.wrong.times_out_of_order"),
        Wrong::RangeOutOfOrder => t!("editor.regexp.wrong.range_out_of_order"),
        Wrong::RangeOfSets => t!("editor.regexp.wrong.range_of_sets"),
        Wrong::LoneBackslash => t!("editor.regexp.wrong.lone_backslash"),
        Wrong::Escape => t!("editor.regexp.wrong.escape"),
        Wrong::LoneBracket => t!("editor.regexp.wrong.lone_bracket"),
        Wrong::GroupKind => t!("editor.regexp.wrong.group_kind"),
        Wrong::GroupName => t!("editor.regexp.wrong.group_name"),
        Wrong::SameName => t!("editor.regexp.wrong.same_name"),
        Wrong::NoSuchGroup => t!("editor.regexp.wrong.no_such_group"),
        Wrong::NoSuchProperty => t!("editor.regexp.wrong.no_such_property"),
        Wrong::Set => t!("editor.regexp.wrong.set"),
        Wrong::TooDeep => t!("editor.regexp.wrong.too_deep"),
        Wrong::Unknown => t!("editor.regexp.wrong.unknown"),
    }
    .into_owned()
}

/// The parts, each one before the ones in it.
pub fn explain(pattern: &Pattern) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut teller = Teller {
        groups: &pattern.groups,
        multiline: pattern.flags.multiline,
        dot_is_all: pattern.flags.dot_is_all,
        lines: &mut lines,
    };
    teller.node(&pattern.root, 0, None);
    lines
}

/// A letter as a person reads it; what has no picture by its number.
fn shown(letter: u32) -> String {
    match char::from_u32(letter) {
        Some(' ') => t!("editor.regexp.says.blank").into_owned(),
        Some('\n') => t!("editor.regexp.says.feed").into_owned(),
        Some('\r') => t!("editor.regexp.says.return").into_owned(),
        Some('\t') => t!("editor.regexp.says.tab").into_owned(),
        Some(letter) if !letter.is_control() && !letter.is_whitespace() => format!("‘{letter}’"),
        _ => format!("U+{letter:04X}"),
    }
}

/// The letters of a string: the halves of one are together again.
fn text_of(letters: &[u32]) -> Option<String> {
    let halves = |letter: &u32| u16::try_from(*letter).ok();
    let units: Option<Vec<u16>> = letters.iter().map(halves).collect();
    let text = match units {
        Some(units) => String::from_utf16(&units).ok()?,
        None => letters
            .iter()
            .copied()
            .map(char::from_u32)
            .collect::<Option<_>>()?,
    };
    (!text.chars().any(char::is_control)).then_some(text)
}

pub fn group_of(number: usize, name: Option<&str>) -> String {
    match name {
        Some(name) => t!("editor.regexp.says.named", number = number, name = name),
        None => t!("editor.regexp.says.group", number = number),
    }
    .into_owned()
}

fn times_of(times: Times) -> String {
    let words = match (times.least, times.most) {
        (0, None) => t!("editor.regexp.says.any_times"),
        (1, None) => t!("editor.regexp.says.once_or_more"),
        (0, Some(1)) => t!("editor.regexp.says.once_or_none"),
        (least, None) => t!("editor.regexp.says.times_or_more", least = least),
        (least, Some(most)) if least == most => t!("editor.regexp.says.times", times = least),
        (least, Some(most)) => t!("editor.regexp.says.from_to", least = least, most = most),
    };
    match times.is_lazy {
        true => t!("editor.regexp.says.lazy", times = words).into_owned(),
        false => words.into_owned(),
    }
}

/// The members of a set, one after another.
fn members(set: &Set) -> String {
    let own = |key: std::borrow::Cow<'_, str>| key.into_owned();
    match set {
        Set::Range(first, last) if first == last => shown(*first),
        Set::Range(first, last) => format!("{}–{}", shown(*first), shown(*last)),
        Set::Digit => own(t!("editor.regexp.says.digit")),
        Set::Word => own(t!("editor.regexp.says.word")),
        Set::Space => own(t!("editor.regexp.says.space")),
        Set::Property(name, _) => own(t!("editor.regexp.says.property", name = name)),
        Set::Strings(strings) => {
            let strings = strings.iter().map(|string| {
                let text = text_of(string);
                text.map_or_else(|| "…".to_owned(), |text| format!("‘{text}’"))
            });
            strings.collect::<Vec<_>>().join(", ")
        }
        Set::Any(sets) if sets.is_empty() => own(t!("editor.regexp.says.nothing")),
        Set::Any(sets) => sets.iter().map(members).collect::<Vec<_>>().join(", "),
        Set::Both(first, second) => own(t!(
            "editor.regexp.says.both",
            first = members(first),
            second = members(second)
        )),
        Set::Without(first, second) => own(t!(
            "editor.regexp.says.without",
            first = members(first),
            second = members(second)
        )),
        Set::Not(set) => own(t!("editor.regexp.says.not", set = members(set))),
    }
}

/// With a capital, as the beginning of a line.
fn begun(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

fn set_of(set: &Set) -> String {
    match set {
        // One thing needs no list.
        Set::Digit | Set::Word | Set::Space | Set::Property(..) => begun(&members(set)),
        Set::Not(inside) => match **inside {
            Set::Any(ref sets) if sets.is_empty() => t!("editor.regexp.says.anything").into_owned(),
            _ => t!("editor.regexp.says.none_of", set = members(inside)).into_owned(),
        },
        _ => t!("editor.regexp.says.one_of", set = members(set)).into_owned(),
    }
}

struct Teller<'a> {
    groups: &'a [Option<String>],
    multiline: bool,
    dot_is_all: bool,
    lines: &'a mut Vec<Line>,
}

impl Teller<'_> {
    fn say(&mut self, depth: usize, range: &Range<usize>, words: String, times: Option<Times>) {
        let words = match times {
            Some(times) => format!("{words}, {}", times_of(times)),
            None => words,
        };
        self.lines.push(Line {
            depth,
            range: range.clone(),
            words,
        });
    }

    /// `around`: the range of the part with its sign of repetition, and what the sign says.
    fn node(&mut self, node: &Node, depth: usize, around: Option<(&Range<usize>, Times)>) {
        let range = around.map_or(&node.range, |(range, _)| range);
        let times = around.map(|(_, times)| times);
        let words = match &node.what {
            What::All(nodes) => {
                self.all(nodes, depth);
                return;
            }
            What::Either(nodes) => {
                for (variant, number) in nodes.iter().zip(1..) {
                    let words = match variant.range.is_empty() {
                        true => t!("editor.regexp.says.empty_variant", number = number),
                        false => t!("editor.regexp.says.variant", number = number),
                    };
                    self.say(depth, &variant.range, words.into_owned(), None);
                    self.node(variant, depth + 1, None);
                }
                return;
            }
            What::Repeat(inside, times) => {
                self.node(inside, depth, Some((&node.range, *times)));
                return;
            }
            What::Group {
                number,
                switches,
                inside,
            } => {
                let words = match number {
                    Some(number) => {
                        let name = self.groups.get(number - 1).and_then(Option::as_deref);
                        group_of(*number, name)
                    }
                    None => t!("editor.regexp.says.plain_group").into_owned(),
                };
                let words = match switched(*switches) {
                    Some(switched) => format!("{words} ({switched})"),
                    None => words,
                };
                self.say(depth, range, words, times);
                let outside = (self.multiline, self.dot_is_all);
                self.multiline = switches.multiline.unwrap_or(self.multiline);
                self.dot_is_all = switches.dot_is_all.unwrap_or(self.dot_is_all);
                self.node(inside, depth + 1, None);
                (self.multiline, self.dot_is_all) = outside;
                return;
            }
            What::Look {
                is_ahead,
                is_none,
                inside,
            } => {
                let words = match (is_ahead, is_none) {
                    (true, false) => t!("editor.regexp.says.ahead"),
                    (true, true) => t!("editor.regexp.says.not_ahead"),
                    (false, false) => t!("editor.regexp.says.behind"),
                    (false, true) => t!("editor.regexp.says.not_behind"),
                };
                self.say(depth, range, words.into_owned(), times);
                self.node(inside, depth + 1, None);
                return;
            }
            What::Letter(letters) => {
                let text = text_of(letters).filter(|text| !text.trim().is_empty());
                text.map_or_else(
                    || {
                        letters
                            .iter()
                            .copied()
                            .map(shown)
                            .collect::<Vec<_>>()
                            .join(" ")
                    },
                    |text| format!("‘{text}’"),
                )
            }
            What::Dot if self.dot_is_all => t!("editor.regexp.says.anything").into_owned(),
            What::Dot => t!("editor.regexp.says.dot").into_owned(),
            What::Set(set) => set_of(set),
            What::Start if self.multiline => t!("editor.regexp.says.start_of_line").into_owned(),
            What::Start => t!("editor.regexp.says.start").into_owned(),
            What::End if self.multiline => t!("editor.regexp.says.end_of_line").into_owned(),
            What::End => t!("editor.regexp.says.end").into_owned(),
            What::Border { is_none: false } => t!("editor.regexp.says.border").into_owned(),
            What::Border { is_none: true } => t!("editor.regexp.says.no_border").into_owned(),
            What::Again(numbers) => {
                let number = numbers.first().copied().unwrap_or_default();
                let name = self.groups.get(number.wrapping_sub(1));
                let group = group_of(number, name.and_then(Option::as_deref));
                t!("editor.regexp.says.again", group = group).into_owned()
            }
        };
        self.say(depth, range, words, times);
    }

    /// Letters that stand side by side are one text.
    fn all(&mut self, nodes: &[Node], depth: usize) {
        let mut at = 0;
        while at < nodes.len() {
            let run = nodes[at..].iter().map_while(|node| match &node.what {
                What::Letter(letters) => Some(letters.as_slice()),
                _ => None,
            });
            let run: Vec<&[u32]> = run.collect();
            let text = text_of(&run.concat()).filter(|text| !text.trim().is_empty());
            match text {
                Some(text) if run.len() > 1 => {
                    let last = at + run.len() - 1;
                    let range = nodes[at].range.start..nodes[last].range.end;
                    self.say(depth, &range, format!("‘{text}’"), None);
                    at = last + 1;
                }
                _ => {
                    self.node(&nodes[at], depth, None);
                    at += 1;
                }
            }
        }
    }
}

/// `i on, s off`
fn switched(switches: Switches) -> Option<String> {
    let all = [
        ("i", switches.ignores_case),
        ("m", switches.multiline),
        ("s", switches.dot_is_all),
    ];
    let words = all.into_iter().filter_map(|(flag, is_on)| {
        let words = match is_on? {
            true => t!("editor.regexp.says.flag_on", flag = flag),
            false => t!("editor.regexp.says.flag_off", flag = flag),
        };
        Some(words.into_owned())
    });
    let words = words.collect::<Vec<_>>().join(", ");
    (!words.is_empty()).then_some(words)
}
