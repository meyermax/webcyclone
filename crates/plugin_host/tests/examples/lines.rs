//! QA-2, PL-7 (review C, part 2, finding Б-1): the example `acme.no-console` follows the edits by the lines they
//! touch (review B, finding 10); after every edit what it publishes for the version of the document is what a look
//! at the whole text finds — lines in and out, a line broken in two, two edits of one change, a paste over all.

use webcyclone_core::api::{
    documents::Documents as _,
    text::{Position, Range, TextEdit},
};

use super::*;

/// The lines of `text` with a call of `console.log`, as the rule of the example finds them in this text.
fn expected(text: &str) -> Vec<u32> {
    let lines = text.split('\n').enumerate();
    lines
        .filter(|(_, line)| line.contains("console.log("))
        .map(|(index, _)| index as u32)
        .collect()
}

pub(super) fn published(world: &World, path: &str) -> Vec<u32> {
    let all = world.test.services.diagnostics.of(path);
    let ours = all
        .into_iter()
        .filter(|published| published.provider == "acme.no-console.checks");
    let mut lines: Vec<u32> = ours
        .flat_map(|published| {
            let lines: Vec<u32> = published
                .diagnostics
                .iter()
                .map(|diagnostic| diagnostic.range.start.line)
                .collect();
            lines
        })
        .collect();
    lines.sort_unstable();
    lines
}

fn at(line: u32, character: u32) -> Position {
    Position::new(line, character)
}

/// A pseudo-random number: the same run every time.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self, below: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % u64::from(below.max(1))) as u32
    }
}

#[test]
fn qa2_pl7_the_marks_of_the_lines_an_edit_touches_are_the_ones_of_the_whole_text() {
    let mut start = String::new();
    for index in 0..60 {
        start.push_str(match index % 5 {
            0 => "console.log(\"a\");\n",
            _ => "let a = 1;\n",
        });
    }
    let world = World::with(&["acme.no-console"], &[("src/a.ts", &start)]);
    let documents = &world.test.documents;
    documents.open("src/a.ts");
    let path = "src/a.ts";
    let settle = |what: &str| -> bool {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let text = documents.text(path.to_owned()).unwrap().text;
            if published(&world, path) == expected(&text) {
                return true;
            }
            if Instant::now() > deadline {
                eprintln!(
                    "{what}: published {:?}\n  expected {:?}",
                    published(&world, path),
                    expected(&text)
                );
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    assert!(settle("opened"));
    let mut random = Seeded(7);
    let mut wrong = 0;
    for round in 0..200 {
        let text = documents.text(path.to_owned()).unwrap().text;
        let lines = text.split('\n').count() as u32;
        let line = random.next(lines.saturating_sub(1));
        let kind = random.next(6);
        let (what, edits): (String, Vec<TextEdit>) = match kind {
            // Lines in, some of them calls.
            0 => {
                let count = 1 + random.next(8);
                let inserted: String = (0..count)
                    .map(|i| {
                        if (i + round) % 3 == 0 {
                            "console.log(\"new\");\n"
                        } else {
                            "let b = 2;\n"
                        }
                    })
                    .collect();
                (
                    format!("insert {count} at {line}"),
                    vec![TextEdit::new(Range::at(at(line, 0)), inserted)],
                )
            }
            // Lines out.
            1 => {
                let count = 1 + random.next(6);
                let end = (line + count).min(lines - 1);
                (
                    format!("delete {line}..{end}"),
                    vec![TextEdit::new(Range::new(at(line, 0), at(end, 0)), "")],
                )
            }
            // A line becomes a call, or stops being one.
            2 => {
                let current = text
                    .split('\n')
                    .nth(line as usize)
                    .unwrap_or_default()
                    .len() as u32;
                let new = if random.next(2) == 0 {
                    "console.log(\"x\");"
                } else {
                    "let c = 3;"
                };
                (
                    format!("replace {line}"),
                    vec![TextEdit::new(
                        Range::new(at(line, 0), at(line, current)),
                        new,
                    )],
                )
            }
            // A line broken in two, inside a call.
            3 => (
                format!("break {line}"),
                vec![TextEdit::new(Range::at(at(line, 3)), "\n")],
            ),
            // Two edits of one change: the second one above the first.
            4 => {
                let below = (line + 5).min(lines - 1);
                (
                    format!("two at {below} and {line}"),
                    vec![
                        TextEdit::new(Range::at(at(below, 0)), "console.log(\"two\");\nlet d;\n"),
                        TextEdit::new(Range::new(at(line, 0), at(line + 1, 0)), ""),
                    ],
                )
            }
            // Everything at once, as a paste over the whole text.
            _ => {
                let last = text.split('\n').next_back().unwrap_or_default().len() as u32;
                let pasted: String = (0..(5 + random.next(20)))
                    .map(|i| {
                        if i % 4 == 1 {
                            "console.log(\"p\");\n"
                        } else {
                            "let p;\n"
                        }
                    })
                    .collect();
                (
                    "paste over all".to_owned(),
                    vec![TextEdit::new(
                        Range::new(at(0, 0), at(lines - 1, last)),
                        pasted,
                    )],
                )
            }
        };
        documents.edit(path, &edits);
        if !settle(&format!("round {round}, {what}")) {
            wrong += 1;
        }
    }
    assert_eq!(
        wrong, 0,
        "edits after which what is published is not what the whole text has (the lines above)"
    );
}
