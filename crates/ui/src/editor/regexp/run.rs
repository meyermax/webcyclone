//! Tries a regular expression on a text as JavaScript does: from the left, with a step back where a way does not fit. The ways
//! are kept in a list, not in calls, so a long text does not end the stack, and the steps are counted: an expression that
//! would hang a program is told, it does not hang this one.

use std::ops::Range;

use super::read::{Node, Pattern, Set, Switches, Times, What, strings_of, units};

/// So many steps are taken at most, in all of the text.
const STEPS: usize = 3_000_000;
/// So many matches are looked for with the flag `g`.
pub const MOST: usize = 1_000;
/// Nothing was written into the register.
const NONE: usize = usize::MAX;

/// One place where the expression fits: the whole of it and then its groups; `None`: the group took no part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match(pub Vec<Option<Range<usize>>>);

impl Match {
    pub fn whole(&self) -> Range<usize> {
        self.0.first().cloned().flatten().unwrap_or_default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub matches: Vec<Match>,
    /// It took more steps than anybody waits for.
    pub is_endless: bool,
}

/// How the letters are compared and which way the text is read.
#[derive(Clone, Copy, Debug)]
struct Mode {
    ignores_case: bool,
    multiline: bool,
    dot_is_all: bool,
    is_backward: bool,
}

#[derive(Debug)]
enum Take {
    Letter(u32),
    Set(Set),
    Dot { is_all: bool },
}

#[derive(Debug)]
enum Op {
    Take {
        what: Take,
        ignores_case: bool,
        is_backward: bool,
    },
    Start {
        of_a_line: bool,
    },
    End {
        of_a_line: bool,
    },
    Border {
        is_none: bool,
    },
    /// Goes on here, and there if that does not fit.
    Fork(usize),
    Jump(usize),
    /// Writes the place into a register.
    Mark(usize),
    /// The loop begins: its counter is 0.
    Zero(usize),
    /// Before each turn of a loop: goes into it, or behind `end`.
    Turn {
        counter: usize,
        times: Times,
        end: usize,
    },
    /// The turn begins: where it did, and the groups in it are empty again.
    Begin {
        place: usize,
        groups: Range<usize>,
    },
    /// The turn is over: back to its [`Op::Turn`].
    Next {
        counter: usize,
        place: usize,
        least: u32,
        turn: usize,
    },
    /// Tries what stands up to `end` at the place, and stays there.
    Look {
        is_none: bool,
        end: usize,
    },
    Again {
        groups: Vec<usize>,
        ignores_case: bool,
        is_backward: bool,
    },
    Done,
}

struct Program {
    ops: Vec<Op>,
    registers: usize,
    by_points: bool,
}

impl Program {
    fn of(pattern: &Pattern) -> Self {
        let flags = pattern.flags;
        let mut program = Self {
            ops: Vec::new(),
            registers: 2 * (pattern.groups.len() + 1),
            by_points: flags.is_strict(),
        };
        let mode = Mode {
            ignores_case: flags.ignores_case,
            multiline: flags.multiline,
            dot_is_all: flags.dot_is_all,
            is_backward: false,
        };
        program.node(&pattern.root, mode);
        program.ops.push(Op::Done);
        program
    }

    fn register(&mut self) -> usize {
        self.registers += 1;
        self.registers - 1
    }

    fn take(&mut self, what: Take, mode: Mode) {
        self.ops.push(Op::Take {
            what,
            ignores_case: mode.ignores_case,
            is_backward: mode.is_backward,
        });
    }

    fn letters(&mut self, letters: &[u32], mode: Mode) {
        for at in 0..letters.len() {
            let at = match mode.is_backward {
                true => letters.len() - 1 - at,
                false => at,
            };
            self.take(Take::Letter(letters[at]), mode);
        }
    }

    fn node(&mut self, node: &Node, mode: Mode) {
        match &node.what {
            What::All(nodes) if mode.is_backward => {
                for node in nodes.iter().rev() {
                    self.node(node, mode);
                }
            }
            What::All(nodes) => {
                for node in nodes {
                    self.node(node, mode);
                }
            }
            What::Either(nodes) => {
                self.either(nodes.len(), |own, at| own.node(&nodes[at], mode));
            }
            What::Letter(letters) => self.letters(letters, mode),
            What::Dot => {
                let is_all = mode.dot_is_all;
                self.take(Take::Dot { is_all }, mode);
            }
            What::Set(set) => {
                let strings = strings_of(set);
                if strings.is_empty() {
                    return self.take(Take::Set(set.clone()), mode);
                }
                // The longer ones first, the empty one after the letters.
                let (empty, longer): (Vec<_>, Vec<_>) =
                    strings.into_iter().partition(Vec::is_empty);
                let count = longer.len() + 1 + empty.len();
                self.either(count, |own, at| match longer.get(at) {
                    Some(string) => own.letters(string, mode),
                    None if at == longer.len() => own.take(Take::Set(set.clone()), mode),
                    None => {}
                });
            }
            What::Start => self.ops.push(Op::Start {
                of_a_line: mode.multiline,
            }),
            What::End => self.ops.push(Op::End {
                of_a_line: mode.multiline,
            }),
            What::Border { is_none } => self.ops.push(Op::Border { is_none: *is_none }),
            What::Group {
                number,
                switches,
                inside,
            } => {
                let mode = turned(mode, *switches);
                let Some(number) = number else {
                    return self.node(inside, mode);
                };
                let (first, last) = match mode.is_backward {
                    true => (2 * number + 1, 2 * number),
                    false => (2 * number, 2 * number + 1),
                };
                self.ops.push(Op::Mark(first));
                self.node(inside, mode);
                self.ops.push(Op::Mark(last));
            }
            What::Look {
                is_ahead,
                is_none,
                inside,
            } => {
                let look = self.ops.len();
                self.ops.push(Op::Done);
                let mode = Mode {
                    is_backward: !is_ahead,
                    ..mode
                };
                self.node(inside, mode);
                self.ops.push(Op::Done);
                self.ops[look] = Op::Look {
                    is_none: *is_none,
                    end: self.ops.len(),
                };
            }
            What::Again(groups) => self.ops.push(Op::Again {
                groups: groups.clone(),
                ignores_case: mode.ignores_case,
                is_backward: mode.is_backward,
            }),
            What::Repeat(inside, times) => self.repeat(inside, *times, mode),
        }
    }

    fn either(&mut self, count: usize, mut one: impl FnMut(&mut Self, usize)) {
        let mut jumps = Vec::new();
        for at in 0..count {
            let fork = self.ops.len();
            let is_last = at + 1 == count;
            if !is_last {
                self.ops.push(Op::Done);
            }
            one(self, at);
            if !is_last {
                jumps.push(self.ops.len());
                self.ops.push(Op::Done);
                self.ops[fork] = Op::Fork(self.ops.len());
            }
        }
        let end = self.ops.len();
        for jump in jumps {
            self.ops[jump] = Op::Jump(end);
        }
    }

    fn repeat(&mut self, inside: &Node, times: Times, mode: Mode) {
        // Of a letter of two units only the last one is repeated.
        if let What::Letter(letters) = &inside.what
            && let [first, last] = letters[..]
        {
            let last = Node {
                range: inside.range.clone(),
                what: What::Letter(vec![last]),
            };
            let first = Node {
                range: inside.range.clone(),
                what: What::Letter(vec![first]),
            };
            let last = Node {
                range: inside.range.clone(),
                what: What::Repeat(Box::new(last), times),
            };
            let both = Node {
                range: inside.range.clone(),
                what: What::All(vec![first, last]),
            };
            return self.node(&both, mode);
        }
        let (counter, place) = (self.register(), self.register());
        self.ops.push(Op::Zero(counter));
        let turn = self.ops.len();
        self.ops.push(Op::Done);
        let groups = groups_in(inside);
        let groups = match groups.iter().min().zip(groups.iter().max()) {
            Some((first, last)) => 2 * first..2 * last + 2,
            None => 0..0,
        };
        self.ops.push(Op::Begin { place, groups });
        self.node(inside, mode);
        self.ops.push(Op::Next {
            counter,
            place,
            least: times.least,
            turn,
        });
        self.ops[turn] = Op::Turn {
            counter,
            times,
            end: self.ops.len(),
        };
    }
}

/// The numbers of the groups in a part.
fn groups_in(node: &Node) -> Vec<usize> {
    match &node.what {
        What::All(nodes) | What::Either(nodes) => nodes.iter().flat_map(groups_in).collect(),
        What::Group { number, inside, .. } => {
            let mut groups = groups_in(inside);
            groups.extend(number);
            groups
        }
        What::Look { inside, .. } | What::Repeat(inside, _) => groups_in(inside),
        _ => Vec::new(),
    }
}

fn turned(mode: Mode, switches: Switches) -> Mode {
    Mode {
        ignores_case: switches.ignores_case.unwrap_or(mode.ignores_case),
        multiline: switches.multiline.unwrap_or(mode.multiline),
        dot_is_all: switches.dot_is_all.unwrap_or(mode.dot_is_all),
        ..mode
    }
}

fn is_a_break(letter: u32) -> bool {
    matches!(letter, 0xa | 0xd | 0x2028 | 0x2029)
}

fn is_a_word(letter: u32) -> bool {
    char::from_u32(letter).is_some_and(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

fn is_a_space(letter: u32) -> bool {
    // `\s` of JavaScript has the mark of the order of bytes, and not U+0085.
    let is_white = char::from_u32(letter).is_some_and(char::is_whitespace);
    letter == 0xfeff || is_white && letter != 0x85
}

/// The letter that stands for a letter of any case.
fn folded(letter: u32, by_points: bool) -> u32 {
    let Some(own) = char::from_u32(letter) else {
        return letter;
    };
    let only = |mut letters: Box<dyn Iterator<Item = char>>| match (letters.next(), letters.next())
    {
        (Some(one), None) => Some(one),
        _ => None,
    };
    let upper = only(Box::new(own.to_uppercase())).unwrap_or(own);
    if by_points {
        return only(Box::new(upper.to_lowercase())).unwrap_or(upper) as u32;
    }
    // By units a letter beyond ASCII does not become one of it: `ſ` is no `S`.
    match !own.is_ascii() && upper.is_ascii() {
        true => letter,
        false => upper as u32,
    }
}

/// The letters that are the same as this one in another case, with itself.
fn cases(letter: u32, by_points: bool) -> Vec<u32> {
    let mut all = vec![letter];
    if let Some(own) = char::from_u32(letter) {
        let upper = own.to_uppercase().map(u32::from);
        let lower = own.to_lowercase().map(u32::from);
        all.extend(upper.chain(lower).chain([folded(letter, by_points)]));
        let same = folded(letter, by_points);
        all.retain(|other| folded(*other, by_points) == same);
    }
    all
}

fn has(set: &Set, letter: u32, ignores_case: bool, by_points: bool) -> bool {
    let of = |set: &Set| has(set, letter, ignores_case, by_points);
    let any = |fits: &dyn Fn(u32) -> bool| match ignores_case {
        true => cases(letter, by_points).into_iter().any(fits),
        false => fits(letter),
    };
    match set {
        Set::Range(first, last) => any(&|letter| (*first..=*last).contains(&letter)),
        Set::Digit => (0x30..=0x39).contains(&letter),
        Set::Word => any(&|letter| is_a_word(letter)),
        Set::Space => is_a_space(letter),
        Set::Property(_, letters) => any(&|letter| {
            let letter = char::from_u32(letter);
            letter.is_some_and(|letter| letters.is_match(letter.encode_utf8(&mut [0; 4])))
        }),
        Set::Strings(strings) => {
            let mut singles = strings.iter().filter(|string| string.len() == 1);
            singles.any(|string| any(&|letter| string[0] == letter))
        }
        Set::Any(sets) => sets.iter().any(of),
        Set::Both(first, second) => of(first) && of(second),
        Set::Without(first, second) => of(first) && !of(second),
        Set::Not(set) => !of(set),
    }
}

/// A text by the units its letters are read by.
struct Text {
    units: Vec<u32>,
    /// Where each of them starts in the bytes, and the end.
    places: Vec<usize>,
}

impl Text {
    fn of(text: &str, by_points: bool) -> Self {
        let mut own = Self {
            units: Vec::with_capacity(text.len()),
            places: Vec::with_capacity(text.len() + 1),
        };
        for (at, letter) in text.char_indices() {
            for unit in units(letter as u32, by_points) {
                own.units.push(unit);
                own.places.push(at);
            }
        }
        own.places.push(text.len());
        own
    }
}

/// What a step back restores.
enum Undo {
    Register(usize, usize),
    /// Another way: from this operation, at this place.
    Way(usize, usize),
}

struct Machine<'a> {
    program: &'a Program,
    text: &'a Text,
    registers: Vec<usize>,
    undo: Vec<Undo>,
    steps: usize,
}

/// More steps than there may be.
struct Endless;

impl Machine<'_> {
    fn write(&mut self, register: usize, value: usize) {
        let before = std::mem::replace(&mut self.registers[register], value);
        if before != value {
            self.undo.push(Undo::Register(register, before));
        }
    }

    /// The unit beside the place, and the place behind it.
    fn beside(&self, at: usize, is_backward: bool) -> Option<(u32, usize)> {
        let (unit, next) = match is_backward {
            true => (at.checked_sub(1)?, at.checked_sub(1)?),
            false => (at, at + 1),
        };
        Some((*self.text.units.get(unit)?, next))
    }

    fn is_at_a_border(&self, at: usize) -> bool {
        let is_word = |is_backward| {
            let beside = self.beside(at, is_backward);
            beside.is_some_and(|(letter, _)| is_a_word(letter))
        };
        is_word(true) != is_word(false)
    }

    /// Goes back to the last other way since `from`.
    fn step_back(&mut self, from: usize) -> Option<(usize, usize)> {
        while self.undo.len() > from {
            match self.undo.pop()? {
                Undo::Register(register, before) => self.registers[register] = before,
                Undo::Way(op, at) => return Some((op, at)),
            }
        }
        None
    }

    /// Runs from an operation to [`Op::Done`]. The registers are as they were when nothing fits.
    fn run(&mut self, mut op: usize, mut at: usize) -> Result<Option<usize>, Endless> {
        let from = self.undo.len();
        let program = self.program;
        loop {
            self.steps += 1;
            if self.steps > STEPS {
                return Err(Endless);
            }
            let next = match &program.ops[op] {
                Op::Done => return Ok(Some(at)),
                Op::Take {
                    what,
                    ignores_case,
                    is_backward,
                } => self
                    .beside(at, *is_backward)
                    .filter(|(letter, _)| self.takes(what, *letter, *ignores_case))
                    .map(|(_, next)| (op + 1, next)),
                Op::Start { of_a_line } => {
                    let before = self.beside(at, true);
                    let fits = before.is_none_or(|(it, _)| *of_a_line && is_a_break(it));
                    fits.then_some((op + 1, at))
                }
                Op::End { of_a_line } => {
                    let after = self.beside(at, false);
                    let fits = after.is_none_or(|(it, _)| *of_a_line && is_a_break(it));
                    fits.then_some((op + 1, at))
                }
                Op::Border { is_none } => {
                    (self.is_at_a_border(at) != *is_none).then_some((op + 1, at))
                }
                Op::Fork(other) => {
                    self.undo.push(Undo::Way(*other, at));
                    Some((op + 1, at))
                }
                Op::Jump(to) => Some((*to, at)),
                Op::Mark(register) => {
                    self.write(*register, at);
                    Some((op + 1, at))
                }
                Op::Zero(counter) => {
                    self.write(*counter, 0);
                    Some((op + 1, at))
                }
                Op::Turn {
                    counter,
                    times,
                    end,
                } => {
                    let done = self.registers[*counter];
                    if done < times.least as usize {
                        Some((op + 1, at))
                    } else if times.most.is_some_and(|most| done >= most as usize) {
                        Some((*end, at))
                    } else {
                        let (first, other) = match times.is_lazy {
                            true => (*end, op + 1),
                            false => (op + 1, *end),
                        };
                        self.undo.push(Undo::Way(other, at));
                        Some((first, at))
                    }
                }
                Op::Begin { place, groups } => {
                    self.write(*place, at);
                    for register in groups.clone() {
                        self.write(register, NONE);
                    }
                    Some((op + 1, at))
                }
                Op::Next {
                    counter,
                    place,
                    least,
                    turn,
                } => {
                    let done = self.registers[*counter];
                    // A turn that took nothing would be taken for ever.
                    let is_empty = self.registers[*place] == at && done >= *least as usize;
                    (!is_empty).then(|| {
                        self.write(*counter, done + 1);
                        (*turn, at)
                    })
                }
                Op::Look { is_none, end } => {
                    let before = self.undo.len();
                    let found = self.run(op + 1, at)?.is_some();
                    if *is_none {
                        while self.step_back(before).is_some() {}
                    } else {
                        // What it found stays, and there is no other way in it.
                        let kept = self.undo.split_off(before).into_iter();
                        self.undo
                            .extend(kept.filter(|undo| matches!(undo, Undo::Register(..))));
                    }
                    (found != *is_none).then_some((*end, at))
                }
                Op::Again {
                    groups,
                    ignores_case,
                    is_backward,
                } => self
                    .again(groups, at, *ignores_case, *is_backward)
                    .map(|next| (op + 1, next)),
            };
            match next.or_else(|| self.step_back(from)) {
                Some((next, place)) => (op, at) = (next, place),
                None => return Ok(None),
            }
        }
    }

    fn takes(&self, what: &Take, letter: u32, ignores_case: bool) -> bool {
        let by_points = self.program.by_points;
        match what {
            Take::Dot { is_all } => *is_all || !is_a_break(letter),
            Take::Set(set) => has(set, letter, ignores_case, by_points),
            Take::Letter(own) => {
                *own == letter
                    || ignores_case && folded(*own, by_points) == folded(letter, by_points)
            }
        }
    }

    /// The text of the group that took part; a group that did not is the empty text.
    fn again(
        &self,
        groups: &[usize],
        at: usize,
        ignores_case: bool,
        is_backward: bool,
    ) -> Option<usize> {
        let of = |group: &usize| {
            let (start, end) = (self.registers[2 * group], self.registers[2 * group + 1]);
            (start != NONE && end != NONE).then_some(start..end)
        };
        let Some(own) = groups.iter().find_map(of) else {
            return Some(at);
        };
        let length = own.len();
        let start = match is_backward {
            true => at.checked_sub(length)?,
            false => at,
        };
        let there = self.text.units.get(start..start + length)?;
        let own = &self.text.units[own];
        let mut pairs = own.iter().zip(there);
        let fits = pairs.all(|(one, other)| self.takes(&Take::Letter(*one), *other, ignores_case));
        fits.then_some(if is_backward { start } else { start + length })
    }

    /// The first match at `from` or behind it.
    fn find(&mut self, from: usize, is_sticky: bool) -> Result<Option<Vec<usize>>, Endless> {
        let last = if is_sticky {
            from
        } else {
            self.text.units.len()
        };
        for start in from..=last {
            self.registers.fill(NONE);
            self.undo.clear();
            if let Some(end) = self.run(0, start)? {
                (self.registers[0], self.registers[1]) = (start, end);
                return Ok(Some(self.registers.clone()));
            }
        }
        Ok(None)
    }
}

/// What the expression finds in a text: the first place, or each of them with the flag `g`.
pub fn run(pattern: &Pattern, text: &str) -> Answer {
    let program = Program::of(pattern);
    let text = Text::of(text, program.by_points);
    let mut machine = Machine {
        program: &program,
        text: &text,
        registers: vec![NONE; program.registers],
        undo: Vec::new(),
        steps: 0,
    };
    let mut answer = Answer::default();
    let mut from = 0;
    while from <= text.units.len() && answer.matches.len() < MOST {
        let found = match machine.find(from, pattern.flags.sticky) {
            Ok(Some(found)) => found,
            Ok(None) => break,
            Err(Endless) => {
                answer.is_endless = true;
                break;
            }
        };
        let groups = (0..=pattern.groups.len()).map(|group| {
            let (start, end) = (found[2 * group], found[2 * group + 1]);
            let took_part = start != NONE && end != NONE;
            took_part.then(|| text.places[start]..text.places[end])
        });
        answer.matches.push(Match(groups.collect()));
        if !pattern.flags.global {
            break;
        }
        // An empty match is not found again at the same place.
        from = if found[1] > found[0] {
            found[1]
        } else {
            found[1] + 1
        };
    }
    answer
}
