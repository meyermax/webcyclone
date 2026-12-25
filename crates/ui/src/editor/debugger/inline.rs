//! The values of the variables in the code (R11, RN-58, docs/decisions/0203): while a program stands, after the end of each
//! line of its function that it has come through, what the names of the line are now. They are not in the text, as the
//! words of Annotate are not ([`crate::editor::blame`]); a press on one opens its value.
//!
//! Which names a line has says the tree of the text; what they are says the program, so a name that the compiler has
//! called otherwise has no value.

use std::{collections::HashSet, ops::Range, sync::Arc};

use rune::{Cursor, El, TextStyle, Tx, row, text};
use webcyclone_core::api::{text::Position, themes::ColorRole};
use webcyclone_view_api::Look;

use super::{
    expression::{Expression, without_types},
    named, plugin, quick,
    variables::{self, Looking},
};
use crate::{
    editor::{
        Tab,
        code_view::{
            hints,
            rows::Rows,
            settings::is_on,
            vision::{self, end_of_the_row},
        },
        syntax::{
            Id, Kind, Syntax,
            names::{Declares, Names},
        },
        text::{line_near, offset},
        view::{PAD_X, PAD_Y},
        words,
    },
    window::State,
};

/// The room before the values and between them, in cells.
const GAP: f32 = 3.;
const BETWEEN: f32 = 2.;
/// So many signs of a value are shown, and of all the values of a line.
const OF_A_VALUE: usize = 60;
const OF_A_LINE: usize = 160;

pub fn value_key(tab: u64, line: usize, name: &str) -> String {
    format!("editor-inline-value-{tab}-{line}-{name}")
}

/// The values of a window.
#[derive(Default)]
pub struct Inline {
    /// What was asked for last.
    asked: Option<Of>,
    /// What the lines say, and what it is of.
    shown: Option<(Of, Vec<Line>)>,
    answer: Option<async_channel::Receiver<Vec<Line>>>,
}

/// Which text at which stop the values are of.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Of {
    path: String,
    version: u32,
    run: u64,
    thread: webcyclone_core::debugger::ThreadKey,
    stop: u64,
    frame: usize,
    /// How many times the person has changed something in the program that stands.
    changes: u64,
    /// The watches in the text: the expressions and their lines.
    watches: Vec<(u64, String, usize)>,
}

/// The values of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    line: usize,
    values: Vec<Said>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Said {
    /// The name of the variable, or the watch.
    key: String,
    /// `total: 42`.
    words: String,
    /// What a press opens the value of, and over which place.
    code: String,
    range: Range<usize>,
    is_a_watch: bool,
}

/// The names of the function at `at` whose values are of use, by their lines: the variables that are known at the place, in
/// the lines from the first one of the function to the one of the place. A variable that the line is about to declare has
/// no value yet.
fn names(language: &str, text: &str, at: Position) -> Vec<(usize, Vec<Range<usize>>)> {
    let Some(syntax) = Syntax::of(language, text) else {
        return Vec::new();
    };
    let names = Names::of(&syntax, text);
    let place = offset(text, at);
    let here = syntax.at(&(place..place));
    let function = syntax
        .from(here)
        .find(|id| syntax.kind(*id).is_a_function());
    let of = function.unwrap_or(syntax.root());
    let line_start = text[..place].rfind('\n').map_or(0, |end| end + 1);
    let line_end = text[place..]
        .find('\n')
        .map_or(text.len(), |end| place + end);
    let is_said = |id: Id| {
        let range = syntax.range(id);
        if range.end > line_end || syntax.function_of(id) != function {
            return false;
        }
        let Some(own) = names.declared(id) else {
            return false;
        };
        // The same name at the place may be of another variable.
        if names.known_at(&syntax, here, syntax.text(text, id)) != Some(own) {
            return false;
        }
        match names.declaration(own).declares {
            Declares::Parameter | Declares::Caught => true,
            Declares::Constant | Declares::Variable | Declares::OldVariable => {
                let name = syntax.range(names.declaration(own).name);
                name.start < line_start
            }
            _ => false,
        }
    };
    let mut found: Vec<Range<usize>> = syntax
        .inside(of)
        .filter(|id| matches!(syntax.kind(*id), Kind::Name | Kind::Binding))
        .filter(|id| is_said(*id))
        .map(|id| syntax.range(id))
        .collect();
    found.sort_by_key(|range| range.start);
    let mut lines: Vec<(usize, Vec<Range<usize>>)> = Vec::new();
    let mut anchor = (0, 0);
    for range in found {
        let line = line_near(text, range.start, anchor);
        anchor = (range.start, line);
        match lines.last_mut() {
            Some((last, there)) if *last == line => {
                let name = &text[range.clone()];
                if there.iter().all(|it| text[it.clone()] != *name) {
                    there.push(range);
                }
            }
            _ => lines.push((line, vec![range])),
        }
    }
    lines
}

/// Reads the values of the names in the text of the frame that the person looks at.
async fn read(
    looking: &Looking,
    language: &str,
    code: &str,
    at: Position,
    watches: Vec<(u64, String, usize)>,
) -> Vec<Line> {
    let lines = names(language, code, at);
    let wanted = lines.iter().flat_map(|(_, names)| names);
    let wanted: HashSet<&str> = wanted.map(|name| &code[name.clone()]).collect();
    let values = variables::values_of(looking, &wanted).await;
    let lines = lines.into_iter().filter_map(|(line, names)| {
        let mut left = OF_A_LINE;
        let values = names.into_iter().filter_map(|range| {
            let name = &code[range.clone()];
            let value = values.get(name)?;
            let words = format!("{name}: {}", shortened(&variables::shown(value)));
            left = left.checked_sub(words.chars().count())?;
            Some(Said {
                key: name.to_owned(),
                words,
                code: name.to_owned(),
                range,
                is_a_watch: false,
            })
        });
        let values: Vec<Said> = values.collect();
        (!values.is_empty()).then_some(Line { line, values })
    });
    let mut lines: Vec<Line> = lines.collect();
    for (id, expression, line) in watches {
        let Some(value) = variables::value_of_a_watch(looking, id, &expression).await else {
            continue;
        };
        let said = Said {
            key: variables::watch_node(id),
            words: format!(
                "{} = {}",
                value.name,
                shortened(&variables::shown(&value.value))
            ),
            code: expression,
            range: end_of_a_line(code, line),
            is_a_watch: true,
        };
        match lines.binary_search_by_key(&line, |it| it.line) {
            Ok(at) => lines[at].values.push(said),
            Err(at) => lines.insert(
                at,
                Line {
                    line,
                    values: vec![said],
                },
            ),
        }
    }
    lines
}

fn end_of_a_line(text: &str, line: usize) -> Range<usize> {
    let line = u32::try_from(line).unwrap_or(u32::MAX);
    let end = offset(text, Position::new(line, u32::MAX));
    end..end
}

fn shortened(value: &str) -> String {
    match value.char_indices().nth(OF_A_VALUE) {
        Some((end, _)) => format!("{}…", &value[..end]),
        None => value.to_owned(),
    }
}

/// Follows where the person looks: asks for the values of another place, and shows the ones that came. Whether something is
/// drawn otherwise.
pub(super) fn poll(s: &mut State) -> bool {
    let is_on = s
        .project
        .as_ref()
        .is_some_and(|project| is_on(&project.settings, plugin::VALUES_IN_THE_CODE));
    if !is_on || s.editor.parts.debugger.standing.is_none() {
        let inline = &mut s.editor.parts.debugger.inline;
        let was_shown = inline.shown.is_some();
        *inline = Inline::default();
        return was_shown;
    }
    let mut changed = false;
    // While the program goes to the next stop the values of the last one stay: they do not blink at each step.
    if s.editor.parts.debugger.stands() {
        changed |= ask(s);
    }
    let inline = &mut s.editor.parts.debugger.inline;
    let answer = inline.answer.as_ref().and_then(|it| it.try_recv().ok());
    if let (Some(lines), Some(asked)) = (answer, &inline.asked) {
        inline.shown = Some((asked.clone(), lines));
        inline.answer = None;
        changed = true;
    }
    changed
}

/// Asks for the values of the place where the person looks, if they are not the ones that were asked for last.
fn ask(s: &mut State) -> bool {
    let own = &s.editor.parts.debugger;
    let (Some(project), Some(standing)) = (&s.project, &own.standing) else {
        return false;
    };
    let place = standing
        .frame()
        .and_then(|frame| named(project, &frame.place));
    let tab = place.as_ref().and_then(|place| {
        let mut tabs = s.editor.tabs.iter();
        tabs.find(|tab| tab.name == place.path)
    });
    let looking = &project.debugger.looking;
    let watches = |path: &str| {
        let breakpoints = project.debugger.breakpoints.lock();
        let watches = &breakpoints.watches;
        let all = watches.all().iter().filter(|_| !watches.is_paused());
        let there = all.filter_map(|watch| {
            let (of, line) = watch.at.as_ref()?;
            (of == path).then(|| (watch.id, watch.expression.clone(), *line as usize))
        });
        there.collect::<Vec<_>>()
    };
    let asked = place.as_ref().zip(tab).map(|(place, tab)| Of {
        watches: watches(&place.path),
        path: place.path.clone(),
        version: tab.version,
        run: standing.run,
        thread: standing.thread.clone(),
        stop: standing.stop.number,
        frame: standing.frame,
        changes: looking.changes(),
    });
    if asked == own.inline.asked {
        return false;
    }
    let question = place.zip(tab).map(|(place, tab)| {
        let (sender, answer) = async_channel::bounded(1);
        let (looking, bell) = (looking.clone(), s.bell.clone());
        let (language, code) = (tab.language.clone(), Arc::clone(&tab.snapshot));
        let watches = watches(&place.path);
        project.runtime.spawn(Box::pin(async move {
            let lines = read(&looking, &language, &code, place.position, watches).await;
            let _ = sender.try_send(lines);
            bell.ring();
        }));
        answer
    });
    let inline = &mut s.editor.parts.debugger.inline;
    inline.answer = question;
    // The values of another file are of no use while the ones of this one come.
    let path = asked.as_ref().map(|asked| &asked.path);
    let is_over = |(of, _): &mut (Of, Vec<Line>)| Some(&of.path) != path;
    let went = inline.shown.take_if(is_over).is_some();
    inline.asked = asked;
    went
}

/// The lines of a tab that have values, in their order.
fn lines<'a>(s: &'a State, tab: &Tab) -> &'a [Line] {
    let shown = s.editor.parts.debugger.inline.shown.as_ref();
    match shown {
        // A text that was changed since has other lines.
        Some((of, lines)) if of.path == tab.name && of.version == tab.version => lines,
        _ => &[],
    }
}

/// Whether the line of a tab has values after its end: nothing else has the place then.
pub(in crate::editor) fn is_at(s: &State, tab: &Tab, line: usize) -> bool {
    let lines = lines(s, tab);
    lines.binary_search_by_key(&line, |it| it.line).is_ok()
}

/// The values after the lines in sight, `left` from where the field of the text begins.
pub(in crate::editor) fn view(
    s: &State,
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    style: TextStyle,
    left: f32,
    height: f32,
) -> Vec<El> {
    let all = lines(s, tab);
    // Between a key and the next frame the text is newer than its snapshot.
    if all.is_empty() || *tab.edit.text != *tab.snapshot {
        return Vec::new();
    }
    let height_of_a_line = style.line_px();
    let digit = rune::text::advance("0", style);
    let in_sight = words::rows_in_sight(tab, rows, height_of_a_line, height);
    let (first, last) = (rows.line_at(in_sight.start).0, rows.line_at(in_sight.end).0);
    let there = all.iter().skip_while(|it| it.line < first);
    let there = there.take_while(|it| it.line <= last);
    let there = there.filter(|it| !rows.is_hidden(it.line));
    let drawn = there.map(|Line { line, values }| {
        let at = *line;
        let end = end_of_the_row(tab, at);
        let (part, from_left) = tab.in_its_row(at, end, style);
        let after = hints::after_the_end(tab, end, digit) + vision::after_the_end(tab, at, style);
        let x = left + PAD_X + from_left + after + GAP * digit;
        let y = PAD_Y + (rows.of(at) + part) as f32 * height_of_a_line;
        let values = values
            .iter()
            .map(|said| value(tab.id, at, said, look, style));
        row()
            .key(format!("editor-inline-values-{}-{at}", tab.id))
            .pin(Some(x), Some(y), None, None)
            .h(height_of_a_line)
            .center_y()
            .gap(BETWEEN * digit)
            .children(values.collect::<Vec<_>>())
    });
    drawn.collect()
}

fn value(tab: u64, line: usize, said: &Said, look: &Look, style: TextStyle) -> El {
    let (code, range) = (said.code.clone(), said.range.clone());
    let color = match said.is_a_watch {
        true => look.color(ColorRole::Graph4),
        false => look.muted(),
    };
    let words = text(said.words.clone()).font(style).color(color);
    row()
        .key(value_key(tab, line, &said.key))
        .role("button")
        .label(said.words.clone())
        .cursor(Cursor::Pointer)
        .focusable(false)
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut State, _: &mut Tx| press(s, tab, &code, range.clone()))
        .child(words.nowrap().a11y_hidden())
}

/// The value opens over its place.
fn press(s: &mut State, id: u64, code: &str, range: Range<usize>) {
    crate::editor::splits::view::enter_tab(&mut s.editor, id);
    let Some(version) = s.editor.tab(id).map(|tab| tab.version) else {
        return;
    };
    let expression = Expression {
        range,
        code: without_types(code),
    };
    quick::ask_for(s, id, version, expression, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines from one and the names whose values they say, at the place of `|`.
    fn said(code: &str) -> Vec<(usize, String)> {
        let place = code.find('|').expect("a place");
        let text = code.replacen('|', "", 1);
        let at = crate::editor::text::position(&text, place);
        let lines = names("typescript", &text, at).into_iter();
        let words = |ranges: Vec<Range<usize>>| {
            let words = ranges.into_iter().map(|range| text[range].to_owned());
            words.collect::<Vec<_>>().join(" ")
        };
        lines
            .map(|(line, names)| (line + 1, words(names)))
            .collect()
    }

    fn lines(expected: &[(usize, &str)]) -> Vec<(usize, String)> {
        let expected = expected.iter();
        expected
            .map(|(line, names)| (*line, (*names).to_owned()))
            .collect()
    }

    /// R11: the variables of the function up to the line where the program stands; the one that the line declares and the
    /// ones of other functions have nothing to say.
    #[test]
    fn r11_the_names_of_the_lines() {
        let code = "const rate = 2;
function total(items: Item[], bonus = 1) {
  let sum = 0;
  for (const item of items) {
    const price = item.price * rate;
    |sum += price + bonus + price;
    const later = sum;
  }
  return sum;
}
";
        let expected = [
            (2, "items bonus"),
            (3, "sum"),
            (4, "item items"),
            (5, "price item rate"),
            (6, "sum price bonus"),
        ];
        assert_eq!(said(code), lines(&expected));
        // The line has not declared it yet; what it is made of is known.
        let code = "function f(a) {\n  |const b = a + g(a);\n  return b;\n}\n";
        assert_eq!(said(code), lines(&[(1, "a"), (2, "a")]));
    }

    /// R11: a name of another scope is another variable; a function in the function has its own.
    #[test]
    fn r11_a_name_is_said_of_its_own_variable() {
        let code = "function f(a, list) {
  { const a = 1; g(a); }
  list.map((x) => x + a);
  |return a;
}
";
        let expected = [(1, "a list"), (3, "list"), (4, "a")];
        assert_eq!(said(code), lines(&expected));
        // In the arrow function only it.
        let code = "const y = 1;\nlist.map((x) => |x + y);\n";
        assert_eq!(said(code), lines(&[(2, "x y")]));
        // The code of the file itself.
        let code = "const a = 1;\nconst b = 2;\n|g(a, b);\n";
        assert_eq!(said(code), lines(&[(1, "a"), (2, "b"), (3, "a b")]));
        assert_eq!(names("plaintext", "a", Position::new(0, 0)), []);
    }

    #[test]
    fn r11_a_long_value_is_cut() {
        assert_eq!(shortened("short"), "short");
        let long = shortened(&"я".repeat(80));
        assert_eq!(long.chars().count(), OF_A_VALUE + 1);
        assert!(long.ends_with('…'));
    }
}
