//! The notes TODO and FIXME in the comments (E17, ED-108, docs/decisions/0180): the stripe at the right edge has a mark for
//! each, the text has them in a color, and the tool window TODO lists them (N40, docs/decisions/0185). A text that is no
//! code is a comment as a whole. What a note is the patterns of the settings say.

use std::ops::Range;

use super::folding::folds::Change;
use crate::editor::{structure::Structure, text::count_line_feeds, todo::patterns::Patterns};

/// More are of no use at an edge some hundred points high.
const MOST: usize = 2000;
/// So many lines after its first one a note has at most.
const MOST_LINES: usize = 50;

/// A note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Todo {
    /// From its word to the end of the line or of the comment.
    pub range: Range<usize>,
    /// Its line, from zero.
    pub line: usize,
    /// What it says, with the lines after the first one.
    pub text: String,
    /// The lines after it that are indented deeper: they go on with it (N40).
    pub more: Vec<Range<usize>>,
    /// Which of the patterns found it.
    pub pattern: usize,
}

/// The notes of a text, in their order: one for a line.
pub fn todos_of(
    structure: &Structure,
    language: &str,
    text: &str,
    patterns: &Patterns,
) -> Vec<Todo> {
    let comments = structure.nodes().iter();
    let comments = comments.filter(|node| node.kind.is_comment());
    let parts: Vec<Range<usize>> = match language {
        "plaintext" => std::iter::once(0..text.len()).collect(),
        _ => comments.map(|comment| comment.range()).collect(),
    };
    let mut todos: Vec<Todo> = Vec::new();
    let mut near = (0, 0);
    for part in &parts {
        let mut at = part.start;
        for line in text[part.clone()].split_inclusive('\n') {
            let start = at;
            at += line.len();
            if todos.len() == MOST {
                return todos;
            }
            let Some((pattern, found)) = patterns.find(line.trim_end()) else {
                continue;
            };
            let note = without_the_end(&line[found.clone()]);
            if note.is_empty() {
                continue;
            }
            let from = start + found.start;
            near.1 += count_line_feeds(&text.as_bytes()[near.0..from]);
            near.0 = from;
            todos.push(Todo {
                range: from..from + note.len(),
                line: near.1,
                text: note.to_owned(),
                more: Vec::new(),
                pattern,
            });
        }
    }
    if patterns.is_continued() {
        for index in 0..todos.len() {
            let next = todos.get(index + 1).map(|next| next.range.start);
            let more = lines_after(text, &parts, &todos[index], next);
            for line in &more {
                todos[index].text.push(' ');
                todos[index].text.push_str(&text[line.clone()]);
            }
            todos[index].more = more;
        }
    }
    todos
}

/// What a line of a comment says, without the end of the comment.
fn without_the_end(line: &str) -> &str {
    let line = line.trim_end();
    let cut = line.strip_suffix("*/").or(line.strip_suffix("-->"));
    cut.unwrap_or(line).trim_end()
}

/// The lines after a note that go on with it: comments whose words begin more to the right than the note does, up to the
/// next note.
fn lines_after(
    text: &str,
    parts: &[Range<usize>],
    todo: &Todo,
    next: Option<usize>,
) -> Vec<Range<usize>> {
    let column = |at: usize| {
        let start = text[..at].rfind('\n').map_or(0, |feed| feed + 1);
        text[start..at].chars().count()
    };
    let begins = column(todo.range.start);
    // A note goes on in the comment it is in; line comments one under the other are one comment.
    let index_of = |at: usize| {
        parts
            .partition_point(|part| part.start <= at)
            .checked_sub(1)
    };
    let own = index_of(todo.range.start);
    let is_a_line = |part: &Range<usize>| {
        let text = &text[part.clone()];
        !text.starts_with("/*") && !text.starts_with("<!--")
    };
    let mut more = Vec::new();
    let mut at = todo.range.end;
    while more.len() < MOST_LINES {
        let Some(feed) = text[at..].find('\n') else {
            break;
        };
        let start = at + feed + 1;
        let end = text[start..]
            .find('\n')
            .map_or(text.len(), |feed| start + feed);
        let line = &text[start..end];
        let first = start + (line.len() - line.trim_start().len());
        let index = index_of(first).filter(|index| first < parts[*index].end);
        let Some(index) = index else {
            break;
        };
        let part = &parts[index];
        let are_lines = || is_a_line(part) && own.is_some_and(|own| is_a_line(&parts[own]));
        if own != Some(index) && !are_lines() {
            break;
        }
        let line = without_the_end(&text[first..end.min(part.end)]);
        // The beginning of a comment, or the star before a line in one.
        let leader: &[char] = match part.start == first {
            true => &['/', '*', '#', '<', '!', '-'],
            false => &['*'],
        };
        let words = line.trim_start_matches(leader).trim_start();
        let from = first + (line.len() - words.len());
        let is_the_next = next.is_some_and(|next| next < end);
        if words.is_empty() || is_the_next || column(from) <= begins {
            break;
        }
        more.push(from..from + words.len());
        at = from + words.len();
    }
    more
}

/// The text is another version: the notes behind the edit move with it until it is read again.
pub fn edited(todos: &mut Vec<Todo>, change: &Change) {
    let replaced = &change.replaced;
    todos.retain_mut(|todo| {
        if todo.range.start >= replaced.end {
            let moved = |at: usize| at + change.inserted - replaced.len();
            todo.range = moved(todo.range.start)..moved(todo.range.end);
            for line in &mut todo.more {
                *line = moved(line.start)..moved(line.end);
            }
            todo.line = todo.line.saturating_add_signed(change.lines);
            return true;
        }
        // The one that is being written stays; its lines after the first one are found again.
        if todo
            .more
            .last()
            .is_some_and(|last| last.end > replaced.start)
        {
            todo.more.clear();
        }
        todo.range.start < replaced.start
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(language: &str, text: &str) -> Vec<(usize, String)> {
        let structure = Structure::of(language, text);
        let todos = todos_of(&structure, language, text, &Patterns::default());
        let todos = todos.into_iter();
        todos
            .map(|todo| {
                assert_eq!(&text[todo.range.clone()], todo.text);
                (todo.line, todo.text)
            })
            .collect()
    }

    /// E17, ED-108: a note is a whole word in a comment, in any case, to the end of its line or of the comment.
    #[test]
    fn e17_ed108_the_notes_of_the_comments() {
        let text = "\
const todo = 'TODO no'; // TODO: one
/* a
 * fixme two */
// todos, mytodo, todo_a
// Todo three TODO four
";
        let expected = [
            (0, "TODO: one".to_owned()),
            (2, "fixme two".to_owned()),
            (4, "Todo three TODO four".to_owned()),
        ];
        assert_eq!(found("typescript", text), expected);
        let html = "<p>TODO</p>\n<!-- todo five -->";
        assert_eq!(found("html", html), [(1, "todo five".to_owned())]);
        assert_eq!(
            found("plaintext", "a\n - TODO six"),
            [(1, "TODO six".to_owned())]
        );
    }

    /// E17: an edit moves the notes behind it, and takes the one whose word it takes.
    #[test]
    fn e17_the_notes_move_with_the_text() {
        let text = "// TODO a\n// TODO b\n// TODO c\n";
        let structure = Structure::of("typescript", text);
        let mut todos = todos_of(&structure, "typescript", text, &Patterns::default());
        edited(
            &mut todos,
            &Change {
                replaced: 11..15,
                inserted: 2,
                lines: 1,
            },
        );
        let left: Vec<_> = todos
            .iter()
            .map(|todo| (todo.range.start, todo.line))
            .collect();
        assert_eq!(left, [(3, 0), (21, 3)]);
    }

    /// The notes with the words of the lines that go on with them.
    fn continued(language: &str, text: &str) -> Vec<(String, Vec<String>)> {
        let structure = Structure::of(language, text);
        let todos = todos_of(&structure, language, text, &Patterns::default());
        let todos = todos.into_iter().map(|todo| {
            let more = todo.more.iter().map(|line| text[line.clone()].to_owned());
            (todo.text, more.collect())
        });
        todos.collect()
    }

    /// N40, NV-97: the lines of the comment after a note that are indented deeper than it go on with it.
    #[test]
    fn n40_nv97_a_note_goes_on_with_the_deeper_lines() {
        let one = |text: &str, more: &[&str]| {
            let more = more.iter().map(|line| (*line).to_owned());
            (text.to_owned(), more.collect::<Vec<_>>())
        };
        let lines = "\
code(); // TODO: a
        //  b
        //   c
        // d
";
        assert_eq!(
            continued("typescript", lines),
            [one("TODO: a b c", &["b", "c"])]
        );
        let block = "/**\n * TODO a\n *   b */\n//     c\n";
        assert_eq!(continued("typescript", block), [one("TODO a b", &["b"])]);
        let apart = "// TODO a\n\n//   b\n// TODO c\n//  FIXME d\ncode();\n";
        let expected = [one("TODO a", &[]), one("TODO c", &[]), one("FIXME d", &[])];
        assert_eq!(continued("typescript", apart), expected);
        assert_eq!(
            continued("plaintext", "TODO a\n  b\nc"),
            [one("TODO a b", &["b"])]
        );
        let text = "// TODO a\n//  b\n";
        let structure = Structure::of("typescript", text);
        let own = Patterns::of(&["todo".to_owned()], &[], false);
        let todos = todos_of(&structure, "typescript", text, &own);
        assert_eq!((todos[0].text.as_str(), todos[0].more.len()), ("TODO", 0));
    }

    /// N40: an edit before a note moves its other lines too, one in them takes them until the text is read again.
    #[test]
    fn n40_the_other_lines_move_with_the_text() {
        let text = "x\n// TODO a\n//  b\n";
        let structure = Structure::of("typescript", text);
        let read = todos_of(&structure, "typescript", text, &Patterns::default());
        let places = |todo: &Todo| -> Vec<(usize, usize)> {
            let lines = todo.more.iter();
            lines.map(|line| (line.start, line.end)).collect()
        };
        let after = |replaced: Range<usize>, inserted: usize| {
            let mut todos = read.clone();
            let lines = 0;
            let change = Change {
                replaced,
                inserted,
                lines,
            };
            edited(&mut todos, &change);
            places(&todos[0])
        };
        assert_eq!(places(&read[0]), [(16, 17)]);
        assert_eq!(after(0..1, 3), [(18, 19)]);
        assert_eq!(after(16..17, 3), []);
        assert_eq!(after(18..18, 3), [(16, 17)]);
    }
}
