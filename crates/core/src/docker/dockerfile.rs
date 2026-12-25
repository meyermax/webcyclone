//! The instructions of a Dockerfile, each with where it is, and its stages. It is read as it is typed: nothing is an error
//! here.

use std::ops::Range;

/// An instruction with the lines it goes on in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instruction {
    /// In capitals, however it is written.
    pub name: String,
    pub keyword: Range<usize>,
    /// The words after the keyword without the flags, where they are in the text. The parts of a line that goes on are
    /// words of one instruction.
    pub words: Vec<Range<usize>>,
    /// `--from=build`: the name and the value.
    pub flags: Vec<(Range<usize>, Range<usize>)>,
    /// From the keyword to the end of the last line.
    pub range: Range<usize>,
    /// The number of its stage; `None`: over the first `FROM`.
    pub stage: Option<usize>,
}

/// From a `FROM` to the next one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage {
    pub image: Range<usize>,
    pub name: Option<Range<usize>>,
    /// Its `FROM` in the instructions.
    pub from: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dockerfile {
    pub instructions: Vec<Instruction>,
    pub stages: Vec<Stage>,
}

impl Dockerfile {
    /// The instruction a place of the text is in, also at its end.
    pub fn at(&self, offset: usize) -> Option<&Instruction> {
        let mut all = self.instructions.iter();
        all.rfind(|it| it.range.start <= offset && offset <= it.range.end)
    }
}

/// The lines of a text with where they start, without their breaks.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut start = 0;
    text.split_inclusive('\n').map(move |line| {
        let at = start;
        start += line.len();
        (at, line.trim_end_matches(['\n', '\r']))
    })
}

fn is_a_comment(line: &str) -> bool {
    line.trim_start().starts_with('#')
}

/// `# escape=` over everything else: what a line ends with that goes on in the next one.
fn escape_of(text: &str) -> char {
    let directives = lines(text).map_while(|(_, line)| line.trim_start().strip_prefix('#'));
    let mut directives = directives.filter_map(|line| line.split_once('='));
    let found = directives.find(|(name, _)| name.trim().eq_ignore_ascii_case("escape"));
    match found.map(|(_, value)| value.trim()) {
        Some("`") => '`',
        _ => '\\',
    }
}

pub fn parse(text: &str) -> Dockerfile {
    let escape = escape_of(text);
    let mut file = Dockerfile::default();
    let mut lines = lines(text).peekable();
    while let Some((start, line)) = lines.next() {
        if line.trim().is_empty() || is_a_comment(line) {
            continue;
        }
        // The parts of the instruction, line by line.
        let mut parts: Vec<Range<usize>> = Vec::new();
        let (mut at, mut last) = (start, line);
        loop {
            let said = last.trim_end();
            let goes_on = said.ends_with(escape);
            let end = said.len() - if goes_on { escape.len_utf8() } else { 0 };
            if !is_a_comment(last) || parts.is_empty() {
                parts.push(at..at + end);
            }
            // A comment and an empty line between the parts end nothing.
            let is_between =
                !parts.is_empty() && at != start && (is_a_comment(last) || said.is_empty());
            if !goes_on && !is_between {
                break;
            }
            match lines.next() {
                Some((next, line)) => (at, last) = (next, line),
                None => break,
            }
        }
        let mut instruction = instruction(text, &parts);
        // `RUN <<EOF`: the lines up to the word are a part of it.
        for word in ends_of_texts(text, &instruction) {
            for (at, line) in lines.by_ref() {
                instruction.range.end = at + line.len();
                if line.trim_start_matches('\t') == word {
                    break;
                }
            }
        }
        if instruction.name == "FROM" {
            let name = match &instruction.words[..] {
                [_, as_, name, ..] if text[as_.clone()].eq_ignore_ascii_case("as") => {
                    Some(name.clone())
                }
                _ => None,
            };
            let nothing = instruction.range.end..instruction.range.end;
            file.stages.push(Stage {
                image: instruction.words.first().cloned().unwrap_or(nothing),
                name,
                from: file.instructions.len(),
            });
        }
        instruction.stage = file.stages.len().checked_sub(1);
        file.instructions.push(instruction);
    }
    file
}

fn instruction(text: &str, parts: &[Range<usize>]) -> Instruction {
    let mut words = parts.iter().flat_map(|part| words(text, part.clone()));
    let start = parts.first().map_or(0, |part| part.start);
    let keyword = words.next().unwrap_or(start..start);
    let mut instruction = Instruction {
        name: text[keyword.clone()].to_ascii_uppercase(),
        range: keyword.start..parts.last().map_or(keyword.end, |part| part.end),
        keyword,
        words: Vec::new(),
        flags: Vec::new(),
        stage: None,
    };
    for word in words {
        let said = &text[word.clone()];
        // The flags come before everything else.
        if said.starts_with("--") && instruction.words.is_empty() {
            let equals = said.find('=').map_or(word.end, |at| word.start + at);
            let value = (equals + 1).min(word.end)..word.end;
            instruction.flags.push((word.start..equals, value));
        } else {
            instruction.words.push(word);
        }
    }
    instruction
}

/// The words of a part; what is in quotes is one.
fn words(text: &str, part: Range<usize>) -> Vec<Range<usize>> {
    let mut words = Vec::new();
    let mut start = None;
    let mut quote = None;
    for (at, letter) in text[part.clone()].char_indices() {
        let at = part.start + at;
        match quote {
            Some(open) if letter == open => quote = None,
            Some(_) => {}
            None if letter.is_whitespace() => {
                words.extend(start.take().map(|start| start..at));
                continue;
            }
            None if matches!(letter, '"' | '\'') => quote = Some(letter),
            None => {}
        }
        start.get_or_insert(at);
    }
    words.extend(start.map(|start| start..part.end));
    words
}

/// The words that end the texts of an instruction: `<<EOF`, `<<-"EOF"`.
fn ends_of_texts(text: &str, instruction: &Instruction) -> Vec<String> {
    if !["RUN", "COPY", "ADD"].contains(&instruction.name.as_str()) {
        return Vec::new();
    }
    let words = instruction.words.iter();
    let ends = words.filter_map(|word| text[word.clone()].strip_prefix("<<"));
    let ends = ends.map(|word| word.trim_start_matches('-').trim_matches(['"', '\'']));
    let ends = ends
        .filter(|word| word.starts_with(|letter: char| letter.is_alphabetic() || letter == '_'));
    ends.map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Vec<(String, Vec<&str>, Option<usize>)> {
        let file = parse(text).instructions.into_iter();
        file.map(|it| {
            let words = it.words.into_iter().map(|word| &text[word]).collect();
            (it.name, words, it.stage)
        })
        .collect()
    }

    /// R31, RN-109: the instructions with the lines they go on in, the comments between them, and the stages.
    #[test]
    fn r31_rn109_the_instructions_of_a_file() {
        let text = "\
# syntax=docker/dockerfile:1
ARG NODE=20
FROM --platform=$BUILDPLATFORM node:${NODE} AS build

run npm ci \\
  # quietly
  && npm run \"build all\" \\

  --silent
COPY --from=build --chown=1:1 /a b \n
FROM nginx
CMD [\"nginx\"]
";
        let expected = [
            ("ARG", vec!["NODE=20"], None),
            ("FROM", vec!["node:${NODE}", "AS", "build"], Some(0)),
            (
                "RUN",
                vec!["npm", "ci", "&&", "npm", "run", "\"build all\"", "--silent"],
                Some(0),
            ),
            ("COPY", vec!["/a", "b"], Some(0)),
            ("FROM", vec!["nginx"], Some(1)),
            ("CMD", vec!["[\"nginx\"]"], Some(1)),
        ];
        let expected = expected.map(|(name, words, stage)| (name.to_owned(), words, stage));
        assert_eq!(said(text), expected);
        let file = parse(text);
        let flags = file.instructions[3].flags.iter();
        let flags = flags.map(|(name, value)| (&text[name.clone()], &text[value.clone()]));
        assert_eq!(
            flags.collect::<Vec<_>>(),
            [("--from", "build"), ("--chown", "1:1")]
        );
        assert_eq!(file.stages.len(), 2);
        let name = file.stages[0].name.clone().unwrap();
        assert_eq!((&text[name], file.stages[1].name.clone()), ("build", None));
        let copy = text.find("/a b").unwrap();
        assert_eq!(file.at(copy).unwrap().name, "COPY");
    }

    /// R31: the text of `<<EOF` is a part of its instruction, and Windows writes another sign at the end of a line.
    #[test]
    fn r31_the_texts_and_the_escape() {
        let text = "FROM a\nRUN <<-EOF\n\tFROM no\n\tEOF\nUSER x\n";
        let names = |text: &str| -> Vec<String> {
            let all = parse(text).instructions.into_iter();
            all.map(|it| it.name).collect()
        };
        assert_eq!(names(text), ["FROM", "RUN", "USER"]);
        assert!(parse(text).at(text.find("no").unwrap()).unwrap().name == "RUN");
        let windows = "# escape=`\nFROM a\nRUN dir `\n  c:\\\nUSER x\n";
        assert_eq!(names(windows), ["FROM", "RUN", "USER"]);
        assert_eq!(names("FROM a\nRUN b \\"), ["FROM", "RUN"]);
        assert!(parse("").instructions.is_empty());
    }
}
