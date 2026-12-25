//! Which of the changes of git are no differences for the person who reads them (G19, docs/decisions/0198): other spaces,
//! blank lines, what a formatter moved, imports in another order. The groups of git stay as they are: they are what a
//! commit takes. A group is told apart into the parts that are shown and the quiet ones, whose lines are drawn as
//! unchanged ones.

use std::{collections::BTreeSet, ops::Range};

use gix::diff::blob::{Algorithm, Diff, InternedInput, TokenSource};

use super::{Group, options::Ignore};

/// The changes as they are shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// What is a difference, in order.
    pub groups: Vec<Group>,
    /// The group of git each of them is of.
    pub of: Vec<usize>,
    /// What is none, where a side has more lines than the other; pairs of lines are not here.
    pub quiet: Vec<Group>,
}

/// The two sides of a difference as a rule sees them.
pub struct Rule<'a> {
    ignore: Ignore,
    old: Lines<'a>,
    new: Lines<'a>,
    /// As `documents.wit` names it.
    language: &'a str,
}

/// The lines of a side, without their line breaks.
struct Lines<'a> {
    lines: &'a [&'a str],
    /// Whether each line begins inside of a template (`` ` ``), where every space is a part of the text.
    templates: Vec<bool>,
}

impl<'a> Rule<'a> {
    /// `lines` are the ones of the old side and of the new one.
    pub fn new(ignore: Ignore, lines: (&'a [&'a str], &'a [&'a str]), language: &'a str) -> Self {
        let side = |lines: &'a [&'a str]| Lines {
            templates: match ignore {
                Ignore::Formatting | Ignore::Imports => templates(lines),
                _ => Vec::new(),
            },
            lines,
        };
        Self {
            ignore,
            old: side(lines.0),
            new: side(lines.1),
            language,
        }
    }

    fn is_of_a_formatter(&self) -> bool {
        matches!(self.ignore, Ignore::Formatting | Ignore::Imports)
    }

    /// Whether a formatter could have made one side of the other.
    fn is_formatted(&self, group: &Group) -> bool {
        self.is_of_a_formatter() && self.old.signs(&group.old) == self.new.signs(&group.new)
    }

    /// The lines of a side as they are compared.
    fn compared(&self, side: &Lines<'_>, lines: Range<usize>) -> Vec<String> {
        let compared = |line: usize| match self.ignore {
            Ignore::Nothing => side.lines[line].to_owned(),
            Ignore::Trim => side.lines[line].trim().to_owned(),
            Ignore::Whitespace | Ignore::BlankLines => {
                side.lines[line].split_whitespace().collect()
            }
            Ignore::Formatting | Ignore::Imports => side.signs(&(line..line + 1)),
        };
        lines.map(compared).collect()
    }

    /// The parts of a group that are other ones when the lines are compared by the rule: the lines between them are
    /// pairs.
    fn parts(&self, group: &Group) -> Vec<Group> {
        let old = self.compared(&self.old, group.old.clone());
        let new = self.compared(&self.new, group.new.clone());
        let old: Vec<&str> = old.iter().map(String::as_str).collect();
        let new: Vec<&str> = new.iter().map(String::as_str).collect();
        let input = InternedInput::new(Texts(&old), Texts(&new));
        let mut diff = Diff::compute(Algorithm::Myers, &input);
        diff.postprocess_no_heuristic(&input);
        let hunks = diff.hunks().map(|hunk| Group {
            old: hunk.before.start as usize..hunk.before.end as usize,
            new: hunk.after.start as usize..hunk.after.end as usize,
        });
        hunks.map(|part| within(group, &part)).collect()
    }
}

/// A part of a group that has its lines counted from the start of the group.
fn within(group: &Group, part: &Group) -> Group {
    Group {
        old: group.old.start + part.old.start..group.old.start + part.old.end,
        new: group.new.start + part.new.start..group.new.start + part.new.end,
    }
}

impl Told {
    /// The groups of git, each one a difference.
    pub fn all(groups: &[Group]) -> Self {
        Self {
            groups: groups.to_vec(),
            of: (0..groups.len()).collect(),
            quiet: Vec::new(),
        }
    }

    pub fn new(groups: &[Group], rule: &Rule<'_>) -> Self {
        let imports = Imports::of(rule);
        let mut told = Self::default();
        for (index, group) in groups.iter().enumerate() {
            let is_moved = (imports.as_ref()).is_some_and(|imports| imports.are_only_moved(group));
            if is_moved || rule.is_formatted(group) {
                told.quiet.push(group.clone());
                continue;
            }
            for part in rule.parts(group) {
                told.tell(index, part, rule);
            }
        }
        told
    }

    /// A part of a group whose lines are other ones by the rule.
    fn tell(&mut self, index: usize, part: Group, rule: &Rule<'_>) {
        if rule.is_formatted(&part) {
            self.quiet.push(part);
            return;
        }
        if rule.ignore != Ignore::BlankLines && !rule.is_of_a_formatter() {
            self.push(index, part);
            return;
        }
        // The blank lines at the ends of the part, on each side, are no part of the difference.
        let kept = |side: &Lines<'_>, lines: &Range<usize>| {
            let has_a_word = |line: &usize| !side.lines[*line].trim().is_empty();
            let first = lines.clone().find(has_a_word).unwrap_or(lines.end);
            let last = lines.clone().rev().find(has_a_word);
            first..last.map_or(lines.end, |last| last + 1)
        };
        let (old, new) = (kept(&rule.old, &part.old), kept(&rule.new, &part.new));
        self.be_quiet(part.old.start..old.start, part.new.start..new.start);
        if !old.is_empty() || !new.is_empty() {
            let (old, new) = (old.clone(), new.clone());
            self.push(index, Group { old, new });
        }
        self.be_quiet(old.end..part.old.end, new.end..part.new.end);
    }

    fn be_quiet(&mut self, old: Range<usize>, new: Range<usize>) {
        if !old.is_empty() || !new.is_empty() {
            self.quiet.push(Group { old, new });
        }
    }

    fn push(&mut self, index: usize, group: Group) {
        self.groups.push(group);
        self.of.push(index);
    }

    /// The differences cut where `cut` says, each piece a difference of its own: it is given one and says its pieces, the
    /// lines counted from its start.
    pub fn cut(&mut self, cut: impl Fn(&Group) -> Vec<Group>) {
        let mut made = Self {
            quiet: std::mem::take(&mut self.quiet),
            ..Self::default()
        };
        for (group, index) in self.groups.iter().zip(&self.of) {
            for piece in cut(group) {
                made.push(*index, within(group, &piece));
            }
        }
        *self = made;
    }
}

/// Texts to compare, one a token.
pub(crate) struct Texts<'a, 'b>(pub(crate) &'b [&'a str]);

impl<'a, 'b> TokenSource for Texts<'a, 'b> {
    type Token = &'a str;
    type Tokenizer = std::iter::Copied<std::slice::Iter<'b, &'a str>>;

    fn tokenize(&self) -> Self::Tokenizer {
        self.0.iter().copied()
    }

    fn estimate_tokens(&self) -> u32 {
        u32::try_from(self.0.len()).unwrap_or(u32::MAX)
    }
}

/// Where a string that begins at a quote ends on its line, after the quote; `None` for an apostrophe of a comment.
fn end_of_a_string(rest: &str, quote: char) -> Option<usize> {
    let mut is_escaped = false;
    rest.char_indices().find_map(|(at, sign)| {
        let is_end = sign == quote && !is_escaped;
        is_escaped = sign == '\\' && !is_escaped;
        is_end.then_some(at)
    })
}

/// Whether each line begins inside of a template.
fn templates(lines: &[&str]) -> Vec<bool> {
    let mut is_inside = false;
    let line = |line: &&str| {
        let began_inside = is_inside;
        let mut rest = *line;
        while let Some(at) = rest.find(['`', '\'', '"', '/', '\\']) {
            let sign = rest[at..].chars().next().unwrap_or_default();
            rest = &rest[at + 1..];
            match sign {
                '`' => is_inside = !is_inside,
                '\\' => {
                    let mut signs = rest.chars();
                    signs.next();
                    rest = signs.as_str();
                }
                _ if is_inside => {}
                '/' if rest.starts_with('/') => break,
                '\'' | '"' => {
                    if let Some(end) = end_of_a_string(rest, sign) {
                        rest = &rest[end + 1..];
                    }
                }
                _ => {}
            }
        }
        began_inside
    };
    lines.iter().map(line).collect()
}

impl Lines<'_> {
    fn signs(&self, lines: &Range<usize>) -> String {
        let is_inside = self.templates.get(lines.start) == Some(&true);
        signs(&self.lines[lines.clone()], is_inside)
    }
}

/// The words after which the end of a line is the end of the statement.
const ENDED_BY_A_LINE: [&str; 5] = ["return", "throw", "break", "continue", "yield"];

/// The code of some lines without what a formatter changes: the spaces and the ends of the lines outside of a string, the
/// comma before a closing bracket, the semicolon at the end of a line, the kind of the quotes of a string that has none
/// inside. Words stay apart, and a line with a comment keeps its end.
fn signs(lines: &[&str], mut is_inside: bool) -> String {
    let mut made = String::new();
    for line in lines {
        let mut has_a_comment = false;
        let mut before = None;
        let mut rest = *line;
        while let Some(sign) = rest.chars().next() {
            rest = &rest[sign.len_utf8()..];
            has_a_comment |= !is_inside && sign == '/' && before == Some('/');
            before = Some(sign);
            if is_inside {
                made.push(sign);
                is_inside = sign != '`';
                if sign == '\\' {
                    let next = rest.chars().next();
                    made.extend(next);
                    rest = &rest[next.map_or(0, char::len_utf8)..];
                }
                continue;
            }
            if sign.is_whitespace() {
                if made.ends_with(is_of_a_word) {
                    made.push(' ');
                }
                continue;
            }
            // The space was between two words, or there is no need of it.
            if made.ends_with(' ') && !is_of_a_word(sign) {
                made.pop();
            }
            match sign {
                '\'' | '"' if !has_a_comment => match end_of_a_string(rest, sign) {
                    Some(end) => {
                        let text = &rest[..end];
                        let quote = match text.contains(['\'', '"', '\\']) {
                            true => sign,
                            false => '"',
                        };
                        made.push(quote);
                        made += text;
                        made.push(quote);
                        rest = &rest[end + 1..];
                    }
                    None => made.push(sign),
                },
                ')' | ']' | '}' => {
                    if made.ends_with(',') {
                        made.pop();
                    }
                    made.push(sign);
                }
                _ => {
                    is_inside = sign == '`' && !has_a_comment;
                    made.push(sign);
                }
            }
        }
        if is_inside {
            made.push('\n');
            continue;
        }
        let last = made.trim_end().rsplit(|sign| !is_of_a_word(sign)).next();
        if has_a_comment || last.is_some_and(|last| ENDED_BY_A_LINE.contains(&last)) {
            made.push('\n');
            continue;
        }
        if made.ends_with(';') {
            made.pop();
        }
        if made.ends_with(is_of_a_word) {
            made.push(' ');
        }
    }
    made.truncate(made.trim_end().len());
    made
}

fn is_of_a_word(sign: char) -> bool {
    sign.is_alphanumeric() || matches!(sign, '_' | '$')
}

/// The imports of the two sides.
struct Imports {
    old: Vec<Import>,
    new: Vec<Import>,
    /// The ones both sides have.
    common: BTreeSet<String>,
}

/// An import statement: its lines, and what it says whatever the order of its names.
struct Import {
    lines: Range<usize>,
    says: String,
}

/// The languages whose imports are known, as `documents.wit` names them.
const WITH_IMPORTS: [&str; 4] = [
    "javascript",
    "javascriptreact",
    "typescript",
    "typescriptreact",
];

impl Imports {
    /// `None` when the rule or the language has no word about imports, or when their order has a meaning: the ones
    /// without a name (`import "./a.css"`) stand in another order.
    fn of(rule: &Rule<'_>) -> Option<Self> {
        if rule.ignore != Ignore::Imports || !WITH_IMPORTS.contains(&rule.language) {
            return None;
        }
        let (old, new) = (imports(rule.old.lines), imports(rule.new.lines));
        fn effects(imports: &[Import]) -> impl Iterator<Item = &str> {
            let says = imports.iter().map(|import| import.says.as_str());
            says.filter(|says| says.starts_with("import\""))
        }
        if !effects(&old).eq(effects(&new)) {
            return None;
        }
        let says = |imports: &[Import]| -> BTreeSet<String> {
            imports.iter().map(|import| import.says.clone()).collect()
        };
        Some(Self {
            common: &says(&old) & &says(&new),
            old,
            new,
        })
    }

    /// Whether a group has imports only, and the other side has every one of them somewhere.
    fn are_only_moved(&self, group: &Group) -> bool {
        self.are_common(&self.old, &group.old) && self.are_common(&self.new, &group.new)
    }

    fn are_common(&self, imports: &[Import], lines: &Range<usize>) -> bool {
        let first = imports.partition_point(|import| import.lines.end <= lines.start);
        let there = imports[first..].iter();
        let mut there = there.take_while(|import| import.lines.start < lines.end);
        // They stand one after another from the first line: what is after the last one is no import.
        let last = imports.last().map_or(0, |import| import.lines.end);
        lines.is_empty() || (lines.end <= last && there.all(|it| self.common.contains(&it.says)))
    }
}

/// The import statements at the top of a text, from its first line on, each with the comments before it and the blank
/// lines around it. They end at the first line of something else.
fn imports(lines: &[&str]) -> Vec<Import> {
    let mut imports: Vec<Import> = Vec::new();
    let (mut at, mut start) = (0, 0);
    while let Some(line) = lines.get(at) {
        let text = line.trim();
        match imports.last_mut() {
            // The blank lines right after an import.
            Some(last) if text.is_empty() && last.lines.end == at => {
                (at, start) = (at + 1, at + 1);
                last.lines.end = at;
                continue;
            }
            _ if text.is_empty() || text.starts_with("//") => {
                at += 1;
                continue;
            }
            _ => {}
        }
        let rest = text.strip_prefix("import").unwrap_or_default();
        if !rest.starts_with([' ', '{', '*', '\'', '"']) {
            break;
        }
        // Up to the name of the module.
        let is_last = |line: &&str| line.contains(['\'', '"']);
        let Some(count) = lines[at..].iter().position(is_last) else {
            break;
        };
        let end = at + count + 1;
        imports.push(Import {
            says: says(&lines[start..end]),
            lines: start..end,
        });
        (at, start) = (end, end);
    }
    imports
}

/// An import without what a formatter changes, its names in their order.
fn says(lines: &[&str]) -> String {
    let says = signs(lines, false);
    let Some((before, rest)) = says.split_once('{') else {
        return says;
    };
    let Some((names, after)) = rest.split_once('}') else {
        return says;
    };
    let mut names: Vec<&str> = names.split(',').collect();
    names.sort_unstable();
    format!("{before}{{{}}}{after}", names.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{Difference, Side};
    use webcyclone_plugin_api::texts::Message;

    /// The differences and the quiet parts of two texts by a rule, `old..new` with the lines from zero.
    fn told(old: &str, new: &str, ignore: Ignore) -> (Vec<String>, Vec<String>) {
        let side = |text: &str| Side::bytes("a.ts", Message::new("side"), text.as_bytes());
        let difference = Difference::by(side(old), side(new), "typescript", ignore);
        let written = |groups: &[Group]| {
            let groups = groups.iter();
            let group = |group: &Group| format!("{:?} {:?}", group.old, group.new);
            groups.map(group).collect()
        };
        (written(difference.groups()), written(difference.quiet()))
    }

    fn is_quiet(old: &str, new: &str, ignore: Ignore) -> bool {
        told(old, new, ignore).0.is_empty()
    }

    /// GT-137: each rule leaves out what the one before it does, and more.
    #[test]
    fn g19_gt137_spaces_and_blank_lines_are_no_differences() {
        let old = "a(1);\nb( 2 );\nc();\n";
        let ends = "  a(1);\nb( 2 );  \nc();\n";
        let inside = "a( 1 );\nb(2);\nc();\n";
        let blank = "a(1);\n\nb( 2 );\nc();\n";
        for (new, quiet_from) in [
            (ends, Ignore::Trim),
            (inside, Ignore::Whitespace),
            (blank, Ignore::BlankLines),
        ] {
            let rules = [
                Ignore::Nothing,
                Ignore::Trim,
                Ignore::Whitespace,
                Ignore::BlankLines,
                Ignore::Formatting,
                Ignore::Imports,
            ];
            let from = rules.iter().position(|rule| *rule == quiet_from).unwrap();
            for (at, rule) in rules.into_iter().enumerate() {
                assert_eq!(is_quiet(old, new, rule), at >= from, "{rule:?} of {new:?}");
            }
        }
        // The line breaks of another system are spaces at the end.
        assert!(is_quiet("a\r\nb\r\n", "a\nb\n", Ignore::Trim));
        // Pairs of lines are not told as quiet: only a side with more lines is.
        assert_eq!(told(old, ends, Ignore::Trim).1, Vec::<String>::new());
        assert_eq!(told(old, blank, Ignore::BlankLines).1, ["1..1 1..2"]);
    }

    /// GT-137: a group of git with a real change and other spaces is the real change only, and it knows its group.
    #[test]
    fn g19_gt137_the_real_change_among_others_is_shown() {
        let old = "if (a) {\nb();\nc();\n}\n";
        let new = "if (a) {\n  b();\n  d();\n\n}\n";
        assert_eq!(told(old, new, Ignore::Nothing).0, ["1..3 1..4"]);
        assert_eq!(told(old, new, Ignore::Whitespace).0, ["2..3 2..4"]);
        let (groups, quiet) = told(old, new, Ignore::BlankLines);
        assert_eq!(
            (groups, quiet),
            (vec!["2..3 2..3".into()], vec!["3..3 3..4".into()])
        );
        let side = |text: &str| Side::bytes("a.ts", Message::new("side"), text.as_bytes());
        let two = Difference::by(
            side("x\na\nb\nc\ny\n"),
            side("X\n a\nB\n c\ny\n"),
            "typescript",
            Ignore::Whitespace,
        );
        assert_eq!(two.exact().len(), 1);
        assert_eq!(two.groups().len(), 2);
        assert_eq!((two.exact_of(0), two.exact_of(1)), (0, 0));
    }

    /// GT-137: what a formatter does is no difference: broken lines, the comma after the last one, the quotes, the
    /// semicolons. A string, a word and the text of a template are not touched.
    #[test]
    fn g19_gt137_what_a_formatter_changes_is_no_difference() {
        let old = "call(first, 'one', { a: 1 })\n";
        let new = "call(\n  first,\n  \"one\",\n  { a: 1 },\n);\n";
        assert!(is_quiet(old, new, Ignore::Formatting));
        assert!(!is_quiet(old, new, Ignore::BlankLines));
        for (old, new) in [
            ("a = 'one two';\n", "a = 'onetwo';\n"),
            ("return value;\n", "returnvalue;\n"),
            ("a = `x\n y`;\n", "a = `x\ny`;\n"),
            ("a = 'it\\'s';\n", "a = \"it\\'s\";\n"),
            ("f(a, b);\n", "f(a b);\n"),
            ("a = 1;\n", "a = 2;\n"),
            // The end of the line ends the statement, or the comment.
            ("return value;\n", "return\nvalue;\n"),
            ("a(); // why\nb();\n", "a(); // why b();\n"),
        ] {
            assert!(!is_quiet(old, new, Ignore::Formatting), "{old:?} {new:?}");
        }
        // An apostrophe of a comment opens no string.
        assert!(is_quiet(
            "// don't\nf( a )\n",
            "// don't\nf(a)\n",
            Ignore::Formatting
        ));
    }

    /// GT-137: imports in another order, and names of one import in another order, are no difference; an import that came
    /// or went is, and so is another order of the ones without a name.
    #[test]
    fn g19_gt137_the_order_of_the_imports_is_no_difference() {
        let old =
            "import { b, a } from './ab';\nimport c from 'c';\n\nimport d from \"d\";\n\nrun();\n";
        let new = "import c from 'c';\nimport d from 'd';\nimport {\n  a,\n  b,\n} from './ab';\n\nrun();\n";
        assert!(!is_quiet(old, new, Ignore::Formatting));
        assert_eq!(told(old, new, Ignore::Imports).0, Vec::<String>::new());
        let more = format!("import e from 'e';\n{new}");
        assert_eq!(told(old, &more, Ignore::Imports).0.len(), 1);
        let (one, two) = ("import './a.css';\n", "import './b.css';\n");
        let order = |first: &str, second: &str| format!("{first}{second}run();\n");
        assert!(!is_quiet(
            &order(one, two),
            &order(two, one),
            Ignore::Imports
        ));
        // After the imports the order is a difference.
        assert!(!is_quiet("a();\nb();\n", "b();\na();\n", Ignore::Imports));
    }
}
