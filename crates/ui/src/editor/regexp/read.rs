//! Reads a regular expression as JavaScript does (ECMAScript 2025): with `u` and `v`, and without them, where the language
//! forgives much more. What the parts mean goes to the check ([`super::run`]) and to the explanation; where they are, to
//! the colors of the code.

use std::{
    collections::BTreeMap,
    ops::Range,
    sync::{Mutex, PoisonError},
};

use regex::Regex;

/// Groups and sets in each other deeper than this are not read: the reading of one takes a call.
const DEEPEST: usize = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub indices: bool,
    pub global: bool,
    pub ignores_case: bool,
    pub multiline: bool,
    pub dot_is_all: bool,
    pub unicode: bool,
    pub sets: bool,
    pub sticky: bool,
}

impl Flags {
    /// `None`: a letter is none of a flag, stands twice, or `u` stands with `v`.
    pub fn read(letters: &str) -> Option<Self> {
        let mut flags = Self::default();
        for letter in letters.chars() {
            let flag = match letter {
                'd' => &mut flags.indices,
                'g' => &mut flags.global,
                'i' => &mut flags.ignores_case,
                'm' => &mut flags.multiline,
                's' => &mut flags.dot_is_all,
                'u' => &mut flags.unicode,
                'v' => &mut flags.sets,
                'y' => &mut flags.sticky,
                _ => return None,
            };
            if std::mem::replace(flag, true) {
                return None;
            }
        }
        (!(flags.unicode && flags.sets)).then_some(flags)
    }

    /// Whether a letter is a code point, not a unit of UTF-16, and the syntax is strict.
    pub fn is_strict(self) -> bool {
        self.unicode || self.sets
    }
}

/// The places of a literal `/…/flags` in a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Literal {
    pub pattern: Range<usize>,
    pub flags: Range<usize>,
}

impl Literal {
    pub fn range(&self) -> Range<usize> {
        self.pattern.start - 1..self.flags.end
    }

    /// The literal that starts with the slash at `start`; `None`: its line has no second slash.
    pub fn at(text: &str, start: usize) -> Option<Self> {
        let rest = text.get(start..)?.strip_prefix('/')?;
        let mut in_a_set = false;
        let mut letters = rest.char_indices();
        let end = loop {
            match letters.next()? {
                (_, '\n' | '\r') => return None,
                (_, '\\') if matches!(letters.next()?.1, '\n' | '\r') => return None,
                (_, '[') => in_a_set = true,
                (_, ']') => in_a_set = false,
                (at, '/') if !in_a_set => break at,
                _ => {}
            }
        };
        // `//` begins a comment.
        if end == 0 {
            return None;
        }
        let pattern = start + 1..start + 1 + end;
        let after = &rest[end + 1..];
        let length = after.find(|letter: char| !letter.is_ascii_alphanumeric());
        let from = pattern.end + 1;
        Some(Self {
            flags: from..from + length.unwrap_or(after.len()),
            pattern,
        })
    }
}

/// What a part of an expression is, for its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The brackets of a group, and `|`.
    Group,
    /// The name of a group, and a reference to one.
    Name,
    /// A set of letters: its brackets and its signs, `\d`, `.`.
    Set,
    /// How many times, and the places: `+`, `{2,3}`, `^`, `\b`.
    Sign,
}

/// What is wrong in an expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    Flags,
    OpenGroup,
    ClosedTwice,
    OpenSet,
    NothingToRepeat,
    TimesOutOfOrder,
    RangeOutOfOrder,
    RangeOfSets,
    LoneBackslash,
    Escape,
    LoneBracket,
    GroupKind,
    GroupName,
    SameName,
    NoSuchGroup,
    NoSuchProperty,
    Set,
    TooDeep,
    /// Right in JavaScript, but not known here.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flaw {
    /// In the pattern.
    pub range: Range<usize>,
    pub wrong: Wrong,
}

/// Letters of which one is taken.
#[derive(Clone, Debug)]
pub enum Set {
    /// From one to the other, both in it.
    Range(u32, u32),
    Digit,
    Word,
    Space,
    /// `\p{…}`: the name, as it is written.
    Property(String, Regex),
    /// `\q{…}`: each of the strings.
    Strings(Vec<Vec<u32>>),
    Any(Vec<Set>),
    Both(Box<Set>, Box<Set>),
    Without(Box<Set>, Box<Set>),
    Not(Box<Set>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Times {
    pub least: u32,
    /// `None`: as many as there are.
    pub most: Option<u32>,
    pub is_lazy: bool,
}

/// The switches of a group: `(?i-s:…)`. `None`: as around it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Switches {
    pub ignores_case: Option<bool>,
    pub multiline: Option<bool>,
    pub dot_is_all: Option<bool>,
}

#[derive(Clone, Debug)]
pub enum What {
    /// One after another.
    All(Vec<Node>),
    /// One of them.
    Either(Vec<Node>),
    /// A letter: one unit, or two of UTF-16 for a letter beyond them when they are read by units.
    Letter(Vec<u32>),
    /// `.`
    Dot,
    Set(Set),
    Start,
    End,
    /// `\b`; the other way `\B`.
    Border {
        is_none: bool,
    },
    Group {
        /// Its number from 1; `None`: it has none.
        number: Option<usize>,
        switches: Switches,
        inside: Box<Node>,
    },
    /// What stands after the place, or before it.
    Look {
        is_ahead: bool,
        is_none: bool,
        inside: Box<Node>,
    },
    /// The text of a group again: of the ones with the name, of which one took part.
    Again(Vec<usize>),
    Repeat(Box<Node>, Times),
}

#[derive(Clone, Debug)]
pub struct Node {
    pub range: Range<usize>,
    pub what: What,
}

#[derive(Clone, Debug)]
pub struct Pattern {
    pub flags: Flags,
    pub root: Node,
    /// The names of the groups with numbers, from the first one.
    pub groups: Vec<Option<String>>,
}

/// What was read: the parts are there up to what is wrong.
pub struct Reading {
    pub parts: Vec<(Range<usize>, Part)>,
    pub pattern: Result<Pattern, Flaw>,
}

pub fn read(text: &str, flags: Flags) -> Reading {
    let (count, has_names) = count_groups(text, flags);
    let mut reader = Reader {
        text,
        at: 0,
        flags,
        count,
        has_names,
        parts: Vec::new(),
        groups: Vec::new(),
        taken: Vec::new(),
        referred: Vec::new(),
        depth: 0,
    };
    let pattern = reader.whole().map_err(|flaw| Flaw {
        // On the borders of the letters.
        range: text.floor_char_boundary(flaw.range.start)..text.ceil_char_boundary(flaw.range.end),
        ..flaw
    });
    let mut parts = reader.parts;
    parts.sort_by_key(|(range, _)| range.start);
    Reading { parts, pattern }
}

/// How many groups with numbers there are, and whether one has a name: a reference may stand before its group.
fn count_groups(text: &str, flags: Flags) -> (usize, bool) {
    let (mut count, mut has_names, mut sets) = (0, false, 0_usize);
    let mut letters = text.char_indices();
    while let Some((at, letter)) = letters.next() {
        match letter {
            '\\' => {
                letters.next();
            }
            '[' if sets == 0 || flags.sets => sets += 1,
            ']' => sets = sets.saturating_sub(1),
            '(' if sets == 0 => {
                let after = &text[at + 1..];
                let named = after.strip_prefix("?<");
                let is_named = named.is_some_and(|name| !name.starts_with(['=', '!']));
                has_names |= is_named;
                count += usize::from(is_named || !after.starts_with('?'));
            }
            _ => {}
        }
    }
    (count, has_names)
}

type Read<T> = Result<T, Flaw>;

fn flaw<T>(range: Range<usize>, wrong: Wrong) -> Read<T> {
    Err(Flaw { range, wrong })
}

/// A member of a set.
enum Member {
    Letter(u32),
    Set(Set),
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    flags: Flags,
    count: usize,
    has_names: bool,
    parts: Vec<(Range<usize>, Part)>,
    groups: Vec<Option<String>>,
    /// The names of the groups that may take part together with the one at the place.
    taken: Vec<String>,
    /// The names that are referred to.
    referred: Vec<(Range<usize>, String)>,
    depth: usize,
}

/// The units that a letter is read by.
pub fn units(letter: u32, by_points: bool) -> Vec<u32> {
    match char::from_u32(letter) {
        Some(letter) if !by_points => {
            let mut pair = [0; 2];
            let pair = letter.encode_utf16(&mut pair);
            pair.iter().copied().map(u32::from).collect()
        }
        _ => vec![letter],
    }
}

fn is_of_a_name(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '_' | '$' | '\u{200c}' | '\u{200d}')
}

impl Reader<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let letter = self.peek()?;
        self.at += letter.len_utf8();
        Some(letter)
    }

    fn takes(&mut self, sign: &str) -> bool {
        let is_there = self.rest().starts_with(sign);
        if is_there {
            self.at += sign.len();
        }
        is_there
    }

    fn is(&mut self, from: usize, part: Part) {
        self.parts.push((from..self.at, part));
    }

    /// `length` digits of a number in base sixteen.
    fn hex(&mut self, length: usize) -> Option<u32> {
        let digits = self.rest().get(..length)?;
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        let number = u32::from_str_radix(digits, 16).ok()?;
        self.at += length;
        Some(number)
    }

    fn whole(&mut self) -> Read<Pattern> {
        let mut root = self.either()?;
        if self.at < self.text.len() {
            return flaw(self.at..self.at + 1, Wrong::ClosedTwice);
        }
        for (range, name) in &self.referred {
            if !self.groups.iter().flatten().any(|known| known == name) {
                return flaw(range.clone(), Wrong::NoSuchGroup);
            }
        }
        self.connect(&mut root);
        Ok(Pattern {
            flags: self.flags,
            root,
            groups: std::mem::take(&mut self.groups),
        })
    }

    /// The references by a name get the numbers of its groups.
    fn connect(&self, node: &mut Node) {
        match &mut node.what {
            What::All(nodes) | What::Either(nodes) => {
                for node in nodes {
                    self.connect(node);
                }
            }
            What::Group { inside, .. } | What::Look { inside, .. } | What::Repeat(inside, _) => {
                self.connect(inside);
            }
            What::Again(numbers) if numbers.is_empty() => {
                let names = self.referred.iter();
                let mut names = names.filter(|(range, _)| node.range.end == range.end);
                let Some((_, name)) = names.next() else {
                    return;
                };
                let groups = self.groups.iter().zip(1..);
                let own = groups.filter(|(known, _)| known.as_deref() == Some(name.as_str()));
                numbers.extend(own.map(|(_, number)| number));
            }
            _ => {}
        }
    }

    fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Read<T>) -> Read<T> {
        if self.depth == DEEPEST {
            return flaw(self.at..self.text.len(), Wrong::TooDeep);
        }
        self.depth += 1;
        let read = read(self);
        self.depth -= 1;
        read
    }

    fn either(&mut self) -> Read<Node> {
        let start = self.at;
        let outside = self.taken.len();
        let mut found = Vec::new();
        let mut all = Vec::new();
        loop {
            all.push(self.all()?);
            // The groups of another variant may have the same names: only one of the two takes part.
            found.extend(self.taken.drain(outside..));
            let sign = self.at;
            if !self.takes("|") {
                break;
            }
            self.is(sign, Part::Group);
        }
        self.taken.append(&mut found);
        Ok(match all.len() {
            1 => all.remove(0),
            _ => Node {
                range: start..self.at,
                what: What::Either(all),
            },
        })
    }

    fn all(&mut self) -> Read<Node> {
        let start = self.at;
        let mut nodes = Vec::new();
        while self.peek().is_some_and(|next| !matches!(next, '|' | ')')) {
            nodes.push(self.repeated()?);
        }
        Ok(match nodes.len() {
            1 => nodes.remove(0),
            _ => Node {
                range: start..self.at,
                what: What::All(nodes),
            },
        })
    }

    fn repeated(&mut self) -> Read<Node> {
        let start = self.at;
        let (what, may_repeat) = self.one()?;
        let node = Node {
            range: start..self.at,
            what,
        };
        let sign = self.at;
        let Some(times) = self.times()? else {
            return Ok(node);
        };
        if !may_repeat {
            return flaw(sign..self.at, Wrong::NothingToRepeat);
        }
        Ok(Node {
            range: start..self.at,
            what: What::Repeat(Box::new(node), times),
        })
    }

    fn times(&mut self) -> Read<Option<Times>> {
        let start = self.at;
        let (least, most) = match self.peek() {
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('?') => (0, Some(1)),
            Some('{') => match self.in_braces() {
                Some(times) => times,
                None => return Ok(None),
            },
            _ => return Ok(None),
        };
        if self.at == start {
            self.at += 1;
        }
        if most.is_some_and(|most| most < least) {
            return flaw(start..self.at, Wrong::TimesOutOfOrder);
        }
        let is_lazy = self.takes("?");
        self.is(start, Part::Sign);
        Ok(Some(Times {
            least,
            most,
            is_lazy,
        }))
    }

    /// `{2}`, `{2,}`, `{2,3}`; anything else after a brace is not taken.
    fn in_braces(&mut self) -> Option<(u32, Option<u32>)> {
        let (inside, _) = self.rest().strip_prefix('{')?.split_once('}')?;
        let number = |digits: &str| {
            let is_one = !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit());
            // More than there may be letters is as good as no end.
            is_one.then(|| digits.parse().unwrap_or(u32::MAX))
        };
        let times = match inside.split_once(',') {
            None => {
                let times = number(inside)?;
                (times, Some(times))
            }
            Some((least, "")) => (number(least)?, None),
            Some((least, most)) => (number(least)?, Some(number(most)?)),
        };
        self.at += inside.len() + 2;
        Some(times)
    }

    /// One thing, and whether it may be repeated.
    fn one(&mut self) -> Read<(What, bool)> {
        let start = self.at;
        let is_strict = self.flags.is_strict();
        let Some(letter) = self.next() else {
            return Ok((What::All(Vec::new()), false));
        };
        match letter {
            '^' | '$' => {
                self.is(start, Part::Sign);
                let what = if letter == '^' {
                    What::Start
                } else {
                    What::End
                };
                Ok((what, false))
            }
            '.' => {
                self.is(start, Part::Set);
                Ok((What::Dot, true))
            }
            '(' => self.deeper(|own| own.group(start)),
            '[' => {
                let set = self.deeper(|own| own.set(start))?;
                Ok((What::Set(set), true))
            }
            '\\' => self.escape(start),
            '*' | '+' | '?' => flaw(start..self.at, Wrong::NothingToRepeat),
            '{' => {
                self.at = start;
                if self.in_braces().is_some() {
                    return flaw(start..self.at, Wrong::NothingToRepeat);
                }
                self.at = start + 1;
                match is_strict {
                    true => flaw(start..self.at, Wrong::LoneBracket),
                    false => Ok((self.letter(letter), true)),
                }
            }
            '}' | ']' if is_strict => flaw(start..self.at, Wrong::LoneBracket),
            _ => Ok((self.letter(letter), true)),
        }
    }

    fn letter(&self, letter: char) -> What {
        What::Letter(units(letter as u32, self.flags.is_strict()))
    }

    fn group(&mut self, start: usize) -> Read<(What, bool)> {
        let is_strict = self.flags.is_strict();
        let looks = [
            ("?=", true, false),
            ("?!", true, true),
            ("?<=", false, false),
            ("?<!", false, true),
        ];
        let look = looks.into_iter().find(|(sign, ..)| self.takes(sign));
        if let Some((_, is_ahead, is_none)) = look {
            self.is(start, Part::Group);
            let inside = Box::new(self.inside(start)?);
            let what = What::Look {
                is_ahead,
                is_none,
                inside,
            };
            return Ok((what, is_ahead && !is_strict));
        }
        let mut switches = Switches::default();
        let mut number = None;
        if self.takes("?<") {
            self.parts.push((start..self.at - 1, Part::Group));
            self.at -= 1;
            let (range, name) = self.name()?;
            if self.taken.contains(&name) {
                return flaw(range, Wrong::SameName);
            }
            self.taken.push(name.clone());
            self.groups.push(Some(name));
            number = Some(self.groups.len());
        } else if self.takes("?") {
            switches = self.switches(start)?;
            self.is(start, Part::Group);
        } else {
            self.is(start, Part::Group);
            self.groups.push(None);
            number = Some(self.groups.len());
        }
        let inside = Box::new(self.inside(start)?);
        let what = What::Group {
            number,
            switches,
            inside,
        };
        Ok((what, true))
    }

    /// To the bracket that closes the group.
    fn inside(&mut self, start: usize) -> Read<Node> {
        let inside = self.either()?;
        let end = self.at;
        if !self.takes(")") {
            return flaw(start..start + 1, Wrong::OpenGroup);
        }
        self.is(end, Part::Group);
        Ok(inside)
    }

    /// `:` with what stands before it: `(?i-s:`.
    fn switches(&mut self, start: usize) -> Read<Switches> {
        let mut switches = Switches::default();
        let mut turns_on = true;
        let mut changes = false;
        loop {
            let letter = self.next();
            let switch = match letter {
                Some('i') => &mut switches.ignores_case,
                Some('m') => &mut switches.multiline,
                Some('s') => &mut switches.dot_is_all,
                Some('-') if turns_on => {
                    turns_on = false;
                    continue;
                }
                // `(?-:` changes nothing.
                Some(':') if turns_on || changes => return Ok(switches),
                _ => return flaw(start..self.at, Wrong::GroupKind),
            };
            changes = true;
            if switch.replace(turns_on).is_some() {
                return flaw(start..self.at, Wrong::GroupKind);
            }
        }
    }

    /// `<name>`, with its place.
    fn name(&mut self) -> Read<(Range<usize>, String)> {
        let start = self.at;
        let found = self.rest().strip_prefix('<').and_then(|after| {
            let (name, _) = after.split_once('>')?;
            let is_one = !name.is_empty()
                && !name.starts_with(char::is_numeric)
                && name.chars().all(is_of_a_name);
            is_one.then(|| name.to_owned())
        });
        // A name may have escapes in it. Nobody writes them.
        let Some(name) = found else {
            let end = self
                .rest()
                .find('>')
                .map_or(start + 1, |end| start + end + 1);
            return flaw(start..end.min(self.text.len()), Wrong::GroupName);
        };
        self.at += name.len() + 2;
        self.is(start, Part::Name);
        Ok((start..self.at, name))
    }

    /// What stands after a backslash, outside of a set.
    fn escape(&mut self, start: usize) -> Read<(What, bool)> {
        let is_strict = self.flags.is_strict();
        match self.peek() {
            None => return flaw(start..self.at, Wrong::LoneBackslash),
            Some(letter @ ('b' | 'B')) => {
                self.at += 1;
                self.is(start, Part::Sign);
                let is_none = letter == 'B';
                return Ok((What::Border { is_none }, false));
            }
            Some('k') if is_strict || self.has_names => {
                self.at += 1;
                let (range, name) = self.name()?;
                self.referred.push((range, name));
                return Ok((What::Again(Vec::new()), true));
            }
            Some('1'..='9') => {
                let digits = self.rest().bytes().take_while(u8::is_ascii_digit).count();
                let number = self.rest()[..digits].parse().unwrap_or(usize::MAX);
                let end = self.at + digits;
                if number <= self.count {
                    self.at = end;
                    self.is(start, Part::Name);
                    return Ok((What::Again(vec![number]), true));
                }
                if is_strict {
                    return flaw(start..end, Wrong::NoSuchGroup);
                }
            }
            _ => {}
        }
        if let Some(set) = self.escaped_set(start)? {
            return Ok((What::Set(set), true));
        }
        let letter = self.escaped_letter(start, false)?;
        Ok((What::Letter(units(letter, is_strict)), true))
    }

    /// `\d`, `\W`, `\p{…}`; `None`: another escape.
    fn escaped_set(&mut self, start: usize) -> Read<Option<Set>> {
        let Some(letter) = self.peek() else {
            return flaw(start..self.at, Wrong::LoneBackslash);
        };
        let set = match letter.to_ascii_lowercase() {
            'd' => Set::Digit,
            'w' => Set::Word,
            's' => Set::Space,
            'p' if self.flags.is_strict() => {
                self.at += 1;
                let name = self.rest().strip_prefix('{');
                let name = name.and_then(|after| Some(after.split_once('}')?.0.to_owned()));
                let Some(name) = name else {
                    return flaw(start..self.at, Wrong::NoSuchProperty);
                };
                self.at += name.len() + 1;
                let set = property(&name).map_err(|wrong| Flaw {
                    range: start..self.at + 1,
                    wrong,
                })?;
                Set::Property(name, set)
            }
            _ => return Ok(None),
        };
        self.at += 1;
        self.is(start, Part::Set);
        Ok(Some(match letter.is_ascii_uppercase() {
            true => Set::Not(Box::new(set)),
            false => set,
        }))
    }

    /// The letter that an escape stands for; the reader is after the backslash.
    fn escaped_letter(&mut self, start: usize, in_a_set: bool) -> Read<u32> {
        let is_strict = self.flags.is_strict();
        let Some(letter) = self.next() else {
            return flaw(start..self.at, Wrong::LoneBackslash);
        };
        let next_is_a_digit = self.peek().is_some_and(|next| next.is_ascii_digit());
        let found = match letter {
            'f' => 0xc,
            'n' => 0xa,
            'r' => 0xd,
            't' => 0x9,
            'v' => 0xb,
            'b' if in_a_set => 0x8,
            '-' if in_a_set => u32::from(b'-'),
            '0' if !next_is_a_digit => 0,
            // A number in base eight, as in the first browsers.
            '0'..='7' if !is_strict => {
                let mut number = letter as u32 - u32::from(b'0');
                while let Some(digit) = self.peek().and_then(|next| next.to_digit(8)) {
                    if number * 8 + digit > 0o377 {
                        break;
                    }
                    number = number * 8 + digit;
                    self.at += 1;
                }
                number
            }
            'c' => match self.peek() {
                Some(next) if next.is_ascii_alphabetic() => {
                    self.at += 1;
                    next as u32 % 32
                }
                Some(next) if in_a_set && !is_strict && (next.is_ascii_digit() || next == '_') => {
                    self.at += 1;
                    next as u32 % 32
                }
                _ if is_strict => return flaw(start..self.at, Wrong::Escape),
                _ => {
                    // The backslash is a letter then, and `c` is the next one.
                    self.at -= 1;
                    u32::from(b'\\')
                }
            },
            'x' => match self.hex(2) {
                Some(code) => code,
                None if is_strict => return flaw(start..self.at, Wrong::Escape),
                None => letter as u32,
            },
            'u' => match self.point(is_strict) {
                Some(code) => code,
                None if is_strict => return flaw(start..self.at, Wrong::Escape),
                None => letter as u32,
            },
            _ if is_strict => {
                let is_a_sign = "^$\\.*+?()[]{}|/".contains(letter);
                let may_be_in_a_set =
                    in_a_set && self.flags.sets && "&!#%,:;<=>@`~".contains(letter);
                if !is_a_sign && !may_be_in_a_set {
                    return flaw(start..self.at, Wrong::Escape);
                }
                letter as u32
            }
            'k' if self.has_names => return flaw(start..self.at, Wrong::Escape),
            _ => letter as u32,
        };
        Ok(found)
    }

    /// `41` in `\u0041`, `{1f600}` in `\u{1f600}`.
    fn point(&mut self, is_strict: bool) -> Option<u32> {
        if is_strict && self.rest().starts_with('{') {
            let (digits, _) = self.rest()[1..].split_once('}')?;
            let is_one = !digits.is_empty() && digits.bytes().all(|it| it.is_ascii_hexdigit());
            let code = u32::from_str_radix(digits, 16).ok();
            let code = code.filter(|code| is_one && *code <= 0x0010_ffff)?;
            self.at += digits.len() + 2;
            return Some(code);
        }
        let first = self.hex(4)?;
        // Two halves of a letter are the letter.
        if is_strict && (0xd800..0xdc00).contains(&first) {
            let here = self.at;
            if self.takes("\\u")
                && let Some(second @ 0xdc00..0xe000) = self.hex(4)
            {
                return Some(0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00));
            }
            self.at = here;
        }
        Some(first)
    }

    /// The members of a set to its closing bracket; the reader is after the opening one.
    fn set(&mut self, start: usize) -> Read<Set> {
        let is_none = self.takes("^");
        self.is(start, Part::Set);
        let set = match self.flags.sets {
            true => self.set_of_sets(start)?,
            false => self.members(start)?,
        };
        let end = self.at - 1;
        self.is(end, Part::Set);
        if !is_none {
            return Ok(set);
        }
        if !strings_of(&set).is_empty() {
            return flaw(start..self.at, Wrong::Set);
        }
        Ok(Set::Not(Box::new(set)))
    }

    fn members(&mut self, start: usize) -> Read<Set> {
        let is_strict = self.flags.is_strict();
        let single = |letter: u32| Set::Range(letter, letter);
        let mut all = Vec::new();
        loop {
            if self.takes("]") {
                return Ok(Set::Any(all));
            }
            let from = self.at;
            let first = self.member(start)?;
            let dash = self.at;
            let is_a_range = self.rest().starts_with('-') && !self.rest().starts_with("-]");
            if !is_a_range {
                match first {
                    Member::Set(set) => all.push(set),
                    Member::Letter(letter) => {
                        all.extend(units(letter, is_strict).into_iter().map(single));
                    }
                }
                continue;
            }
            self.at += 1;
            let second = self.member(start)?;
            match (first, second) {
                (Member::Letter(first), Member::Letter(second)) => {
                    // Of a letter of two units the range has the last one or the first one.
                    let (first, second) = (units(first, is_strict), units(second, is_strict));
                    let (low, high) = (first[first.len() - 1], second[0]);
                    if low > high {
                        return flaw(from..self.at, Wrong::RangeOutOfOrder);
                    }
                    self.parts.push((dash..dash + 1, Part::Set));
                    all.push(Set::Range(low, high));
                    let others = first[..first.len() - 1].iter().chain(&second[1..]);
                    all.extend(others.copied().map(single));
                }
                _ if is_strict => return flaw(from..self.at, Wrong::RangeOfSets),
                (first, second) => {
                    for member in [first, Member::Letter(u32::from(b'-')), second] {
                        all.push(match member {
                            Member::Letter(letter) => single(letter),
                            Member::Set(set) => set,
                        });
                    }
                }
            }
        }
    }

    fn member(&mut self, start: usize) -> Read<Member> {
        let from = self.at;
        match self.next() {
            None => flaw(start..start + 1, Wrong::OpenSet),
            Some('\\') => {
                if let Some(set) = self.escaped_set(from)? {
                    return Ok(Member::Set(set));
                }
                Ok(Member::Letter(self.escaped_letter(from, true)?))
            }
            Some(letter) => Ok(Member::Letter(letter as u32)),
        }
    }

    /// The set of the flag `v`: sets in it, `--` and `&&` between them.
    fn set_of_sets(&mut self, start: usize) -> Read<Set> {
        let mut all: Vec<Set> = Vec::new();
        let mut operator: Option<&str> = None;
        let mut has_a_range = false;
        loop {
            if self.takes("]") {
                return Ok(match all.len() {
                    1 => all.remove(0),
                    _ => Set::Any(all),
                });
            }
            let from = self.at;
            let sign = ["--", "&&"].into_iter().find(|sign| self.takes(sign));
            if let Some(sign) = sign {
                // A range beside such a sign has to have brackets of its own.
                let is_one = all.len() == 1 && !has_a_range;
                let fits = operator.map_or(is_one, |known| known == sign);
                if !fits {
                    return flaw(from..self.at, Wrong::Set);
                }
                operator = Some(sign);
                self.is(from, Part::Set);
                let (Some(first), second) = (all.pop(), self.operand(start)?) else {
                    return flaw(from..self.at, Wrong::Set);
                };
                let second = match second {
                    Member::Set(set) => set,
                    Member::Letter(letter) => Set::Range(letter, letter),
                };
                let (first, second) = (Box::new(first), Box::new(second));
                all.push(match sign {
                    "--" => Set::Without(first, second),
                    _ => Set::Both(first, second),
                });
                continue;
            }
            if operator.is_some() {
                return match self.next() {
                    Some(_) => flaw(from..self.at, Wrong::Set),
                    None => flaw(start..start + 1, Wrong::OpenSet),
                };
            }
            let first = self.operand(start)?;
            let dash = self.at;
            if self.rest().starts_with('-') && !self.rest().starts_with("--") {
                self.at += 1;
                match (first, self.operand(start)?) {
                    (Member::Letter(first), Member::Letter(second)) if first <= second => {
                        self.parts.push((dash..dash + 1, Part::Set));
                        all.push(Set::Range(first, second));
                        has_a_range = true;
                    }
                    (Member::Letter(_), Member::Letter(_)) => {
                        return flaw(from..self.at, Wrong::RangeOutOfOrder);
                    }
                    _ => return flaw(from..self.at, Wrong::RangeOfSets),
                }
                continue;
            }
            all.push(match first {
                Member::Set(set) => set,
                Member::Letter(letter) => Set::Range(letter, letter),
            });
        }
    }

    fn operand(&mut self, start: usize) -> Read<Member> {
        let from = self.at;
        if self.takes("[") {
            return Ok(Member::Set(self.deeper(|own| own.set(from))?));
        }
        if self.takes("\\q{") {
            return Ok(Member::Set(self.strings(from)?));
        }
        let member = self.member(start)?;
        let written = &self.text[from..self.at];
        let is_a_sign = written.len() == 1 && "()[]{}/-|".contains(written);
        // Signs that stand twice are kept for what comes to the language.
        let twice = "&!#$%*+,.:;<=>?@^`~".contains(written) && self.rest().starts_with(written);
        match is_a_sign || twice {
            true => flaw(from..self.at, Wrong::Set),
            false => Ok(member),
        }
    }

    /// `\q{abc|d}`: the reader is after the brace.
    fn strings(&mut self, start: usize) -> Read<Set> {
        self.is(start, Part::Set);
        let mut all = vec![Vec::new()];
        loop {
            let from = self.at;
            match self.next() {
                None => return flaw(start..from, Wrong::Set),
                Some('}') => {
                    self.is(from, Part::Set);
                    return Ok(Set::Strings(all));
                }
                Some('|') => {
                    self.is(from, Part::Set);
                    all.push(Vec::new());
                }
                Some(letter) => {
                    let letter = match letter {
                        '\\' => self.escaped_letter(from, true)?,
                        _ => letter as u32,
                    };
                    if let Some(last) = all.last_mut() {
                        last.push(letter);
                    }
                }
            }
        }
    }
}

/// The strings of a set that are no single letters: only the flag `v` has them.
pub fn strings_of(set: &Set) -> Vec<Vec<u32>> {
    let mut strings = match set {
        Set::Strings(strings) => {
            let longer = strings.iter().filter(|string| string.len() != 1);
            longer.cloned().collect()
        }
        Set::Any(sets) => sets.iter().flat_map(strings_of).collect(),
        Set::Both(first, second) => {
            let others = strings_of(second);
            let mut own = strings_of(first);
            own.retain(|string| others.contains(string));
            own
        }
        Set::Without(first, second) => {
            let others = strings_of(second);
            let mut own = strings_of(first);
            own.retain(|string| !others.contains(string));
            own
        }
        _ => Vec::new(),
    };
    // The longest one is tried first.
    strings.sort_by(|one, other| other.len().cmp(&one.len()).then_with(|| one.cmp(other)));
    strings.dedup();
    strings
}

/// The properties of whole strings, of which nothing is known here, and one of letters that the tables do not have.
const NOT_KNOWN: [&str; 8] = [
    "Basic_Emoji",
    "Bidi_Mirrored",
    "Emoji_Keycap_Sequence",
    "RGI_Emoji",
    "RGI_Emoji_Flag_Sequence",
    "RGI_Emoji_Modifier_Sequence",
    "RGI_Emoji_Tag_Sequence",
    "RGI_Emoji_ZWJ_Sequence",
];

/// So many properties are kept: the colors of the code are asked for again and again.
const KEPT: usize = 64;

/// [`property_of`], each one made once.
fn property(name: &str) -> Result<Regex, Wrong> {
    static KNOWN: Mutex<BTreeMap<String, Result<Regex, Wrong>>> = Mutex::new(BTreeMap::new());
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = known.get(name) {
        return found.clone();
    }
    if known.len() >= KEPT {
        known.clear();
    }
    let found = property_of(name);
    known.insert(name.to_owned(), found.clone());
    found
}

/// The letters with a property of Unicode: `L`, `Script=Greek`, `Emoji`.
fn property_of(name: &str) -> Result<Regex, Wrong> {
    if NOT_KNOWN.contains(&name) {
        return Err(Wrong::Unknown);
    }
    let is_a_word = |word: &str| {
        // The names have capitals, and JavaScript wants them as they are.
        word.starts_with(|letter: char| letter.is_ascii_uppercase())
            && word
                .bytes()
                .all(|it| it.is_ascii_alphanumeric() || it == b'_')
    };
    let of = |written: String| Regex::new(&format!(r"\A\p{{{written}}}\z")).ok();
    let found = match name.split_once('=') {
        Some((kind, value)) => {
            let kind = match kind {
                "General_Category" | "gc" => "gc",
                "Script" | "sc" => "sc",
                "Script_Extensions" | "scx" => "scx",
                _ => return Err(Wrong::NoSuchProperty),
            };
            is_a_word(value)
                .then(|| of(format!("{kind}={value}")))
                .flatten()
        }
        // A script wants its `Script=`.
        None if is_a_word(name) && of(format!("sc={name}")).is_none() => {
            of(format!("gc={name}")).or_else(|| of(name.to_owned()))
        }
        None => None,
    };
    found.ok_or(Wrong::NoSuchProperty)
}
