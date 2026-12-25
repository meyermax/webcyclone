//! Colors by what a name means (L15, LG-004, ED-100, docs/decisions/0210): the lexer knows words, the syntax tree of the text
//! knows that a word is a parameter, the name of a class, a variable that gets another value later. Such names have the
//! colors that a scheme gives their kind, a variable that changes is underlined, and by choice each variable of a function
//! has a color of its own.
//!
//! The tree is made on a thread of the core for each version of the text (`crate::editor::syntax`), without the language
//! server; until it is there the names go with the edits.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    sync::Arc,
};

use rune::{Color, TextDecoration, TextHighlight};
use rune_kit::syntax::Syntax as Word;
use webcyclone_core::api::{manifest::Contribution, settings::Setting, values::Value};

use super::{
    Tab, code,
    code_view::settings::is_on,
    syntax::{
        Kind, Role, Syntax,
        names::{Declares, Names, is_written},
    },
    text::Change,
    words,
};
use crate::{
    bell::{Inbox, answer_of},
    window::State,
};

/// The names have the colors of their kinds, and what changes is underlined.
pub const BY_MEANING: &str = "editor.colors-by-meaning";
/// Each variable of a function has a color of its own.
pub const OF_EACH: &str = "editor.color-of-each-variable";

/// A longer text is a bundle: its tree is not made for colors.
const LONGEST: usize = 512 * 1024;

/// The colors of the variables, in a dark appearance and in a light one: as light as the text, and none of the keywords or
/// of the strings.
const DARK: [u32; 8] = [
    0xe5c07b, 0x7fbbb3, 0xd699b6, 0xa7c080, 0xe69875, 0x83a5f0, 0x9ad1c5, 0xc9a0ff,
];
const LIGHT: [u32; 8] = [
    0x8a5a00, 0x00627a, 0x871094, 0x3f7d20, 0xa0440f, 0x1750eb, 0x00796b, 0x7a3e9d,
];

/// A name whose meaning says more than its word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meant {
    pub range: Range<usize>,
    /// The kind whose color it has; `None`: the one of the lexer.
    pub kind: Option<Word>,
    /// The color of the variable, by its number in the palette.
    pub shade: Option<usize>,
    /// It gets another value after its first one.
    pub changes: bool,
}

/// What the part keeps for the window: nothing.
#[derive(Default)]
pub struct InWindow;

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    meant: Rc<Vec<Meant>>,
    /// The version of the text they are of.
    version: Option<u32>,
    asking: Option<(u32, Inbox<Vec<Meant>>)>,
}

pub fn contributions() -> Vec<Contribution> {
    let setting = |key: &str, default: bool, description: &str| {
        let default: Value = default.into();
        Contribution::from(Setting {
            key: key.into(),
            kind: default.kind(),
            default,
            description_key: description.into(),
            choices: Vec::new(),
            program: false,
        })
    };
    vec![
        setting(BY_MEANING, true, "editor.meaning.settings.by_meaning"),
        setting(OF_EACH, false, "editor.meaning.settings.of_each"),
    ]
}

/// The kind that a scheme colors a declared name as.
fn kind_of(declares: Declares) -> Option<Word> {
    match declares {
        Declares::Parameter => Some(Word::Parameter),
        Declares::Class
        | Declares::Enum
        | Declares::Interface
        | Declares::TypeAlias
        | Declares::TypeParameter => Some(Word::Type),
        // The lexer has a constant in capitals and a function in their colors already.
        _ => None,
    }
}

/// The names of a text whose meaning says more than their words, in the order of the text.
pub fn meant_in(language: &str, text: &str) -> Vec<Meant> {
    if text.len() > LONGEST {
        return Vec::new();
    }
    let Some(syntax) = Syntax::of(language, text) else {
        return Vec::new();
    };
    let names = Names::of(&syntax, text);
    // The colors that the variables of a function have already.
    let mut taken: HashMap<_, HashSet<usize>> = HashMap::new();
    let mut meant = Vec::new();
    for (index, declaration) in names.declarations() {
        // The first of several declarations of a name stands for all of them.
        if names.declared(declaration.name) != Some(index) {
            continue;
        }
        let is_a_variable = matches!(
            declaration.declares,
            Declares::Constant
                | Declares::Variable
                | Declares::OldVariable
                | Declares::Parameter
                | Declares::Caught
        );
        let has_a_function = syntax
            .child(declaration.node, Role::Value)
            .is_some_and(|value| syntax.kind(value).is_a_function());
        let function = syntax
            .from(declaration.scope)
            .find(|id| syntax.kind(*id).is_a_function());
        let shade = function
            .filter(|_| is_a_variable && !has_a_function)
            .map(|function| {
                let name = syntax.text(text, declaration.name);
                let own = taken.entry(function).or_default();
                shade_of(name, own)
            });
        let usages = names.usages(index);
        let may_change = is_a_variable && declaration.declares != Declares::Constant;
        let changes = may_change && usages.iter().any(|name| is_written(&syntax, *name));
        let kind = kind_of(declaration.declares);
        if kind.is_none() && shade.is_none() && !changes {
            continue;
        }
        let all = std::iter::once(declaration.name).chain(usages.iter().copied());
        meant.extend(all.map(|name| Meant {
            range: syntax.range(name),
            kind,
            shade,
            changes,
        }));
    }
    meant.sort_by_key(|name| name.range.start);
    meant.dedup_by(|one, other| one.range == other.range);
    meant
}

/// The color of a variable: by its name, so that it stays when others come and go, and another one than the variables of its
/// function have while there are some left.
fn shade_of(name: &str, taken: &mut HashSet<usize>) -> usize {
    let first = name.bytes().fold(0_usize, |sum, byte| {
        sum.wrapping_mul(31).wrapping_add(usize::from(byte))
    });
    let mut all = (0..DARK.len()).map(|step| (first + step) % DARK.len());
    let free = all.find(|shade| !taken.contains(shade));
    let shade = free.unwrap_or(first % DARK.len());
    taken.insert(shade);
    shade
}

/// The start of a frame: the names of the texts in sight are looked for when their text is another one. Whether something
/// changed.
pub fn poll(s: &mut State) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let is_wanted = is_on(&project.settings, BY_MEANING) || is_on(&project.settings, OF_EACH);
    let mut changed = false;
    for id in s.editor.texts_in_sight() {
        let Some(tab) = s.editor.tabs.iter_mut().find(|tab| tab.id == id) else {
            continue;
        };
        let own = &mut tab.parts.meaning;
        if !is_wanted {
            changed |= !std::mem::take(own).meant.is_empty();
            continue;
        }
        let answer = own
            .asking
            .as_ref()
            .and_then(|(version, inbox)| Some((*version, inbox.drain().pop()?)));
        if let Some((version, meant)) = answer {
            own.asking = None;
            // One of an older text would be at other places: the next one is asked for.
            own.version = Some(version);
            if version == tab.version && *own.meant != meant {
                own.meant = Rc::new(meant);
                changed = true;
            }
        }
        if own.version != Some(tab.version) && own.asking.is_none() {
            let (language, text): (String, Arc<str>) = (tab.language.clone(), tab.snapshot.clone());
            let looked = async move { meant_in(&language, &text) };
            own.asking = Some((tab.version, answer_of(project, &s.bell, looked)));
        }
    }
    changed
}

/// The names go with the edits until the tree of the new text is there; the one that was edited goes.
pub fn edited(tab: &mut Tab, change: &Change) {
    let replaced = &change.replaced;
    let own = &mut tab.parts.meaning;
    if own.meant.is_empty() {
        return;
    }
    let moved = |at: usize| at + change.inserted - replaced.len();
    let names = own.meant.iter().filter_map(|name| {
        let range = match &name.range {
            range if range.start >= replaced.end => moved(range.start)..moved(range.end),
            range if range.end <= replaced.start => range.clone(),
            _ => return None,
        };
        Some(Meant {
            range,
            ..name.clone()
        })
    });
    own.meant = Rc::new(names.collect());
}

/// The names of the lines in sight.
fn in_sight(s: &State, tab: &Tab) -> Vec<Meant> {
    let own = &tab.parts.meaning;
    // Between a key and the next frame the text is newer than its snapshot.
    if own.meant.is_empty() || tab.edit.text.len() != tab.snapshot.len() {
        return Vec::new();
    }
    let line = s.code_font.style().line_px();
    let height = s.editor.height.points_of(tab.id);
    let parts = words::in_sight(tab, &tab.rows(), line, height);
    let is_seen = |range: &Range<usize>| {
        let mut parts = parts.iter();
        parts.any(|part| range.start < part.end && part.start < range.end)
    };
    let seen = own.meant.iter().filter(|name| is_seen(&name.range));
    seen.cloned().collect()
}

pub fn highlights(s: &State, tab: &Tab) -> Vec<TextHighlight> {
    let Some(settings) = s.editor.link.as_ref().map(|link| &link.settings) else {
        return Vec::new();
    };
    let (by_meaning, of_each) = (is_on(settings, BY_MEANING), is_on(settings, OF_EACH));
    let look = crate::color_schemes::on_code(&s.look);
    let theme = code::syntax_theme(&look, &tab.language);
    let shades = if look.dark { DARK } else { LIGHT };
    let of_the_lexer = theme.color(Word::Variable);
    let names = in_sight(s, tab).into_iter().filter_map(|name| {
        let shade = name.shade.filter(|_| of_each);
        let shade = shade.map(|shade| Color::srgb(shades[shade]));
        let kind = name.kind.filter(|_| by_meaning);
        // The lexer takes most of them for variables: only another color is painted over.
        let kind = kind.map(|kind| theme.color(kind));
        let color = shade.or(kind.filter(|color| *color != of_the_lexer))?;
        let highlight = TextHighlight::new(name.range, Color::TRANSPARENT);
        Some(highlight.color(color).pad(0.).vpad(0.))
    });
    names.collect()
}

pub fn decorations(s: &State, tab: &Tab) -> Vec<TextDecoration> {
    let settings = s.editor.link.as_ref().map(|link| &link.settings);
    if !settings.is_some_and(|settings| is_on(settings, BY_MEANING)) {
        return Vec::new();
    }
    let color = s.look.muted();
    let names = in_sight(s, tab).into_iter().filter(|name| name.changes);
    names
        .map(|name| TextDecoration::underline(name.range).color(color))
        .collect()
}

#[cfg(test)]
mod tests {
    use rune::Runtime;

    use super::*;
    use crate::testing::{TestProject, headless, open_file, settle, type_text, wait_until};

    const TEXT: &str = "\
class Card {}
const LIMIT = 3;
function all(count: number, card: Card) {
  let left = count;
  const first = new Card();
  const read = () => left;
  left = 1;
  return { first, card, LIMIT };
}
";

    /// The names of a text: `name kind`, with `~` for one that changes.
    fn read(text: &str) -> Vec<String> {
        let meant = meant_in("typescript", text).into_iter();
        let names = meant.map(|name| {
            let sign = if name.changes { "~" } else { "" };
            let kind = name
                .kind
                .map(|kind| format!(" {kind:?}"))
                .unwrap_or_default();
            format!("{sign}{}{kind}", &text[name.range.clone()])
        });
        names.collect()
    }

    /// LG-004, ED-100: each place of a parameter, of a class and of a variable that changes, wherever it is said; a constant
    /// in capitals and a function keep the colors of the lexer.
    #[test]
    fn l15_lg004_what_the_names_of_a_text_mean() {
        assert_eq!(
            read(TEXT),
            [
                "Card Type",
                "count Parameter",
                "card Parameter",
                "Card Type",
                "~left",
                "count Parameter",
                "first",
                "Card Type",
                "~left",
                "~left",
                "first",
                "card Parameter",
            ]
        );
        assert!(meant_in("css", "a { b: c }").is_empty());
        assert!(meant_in("typescript", &"let a;".repeat(100_000)).is_empty());
    }

    /// LG-004: the variables of a function have different colors, a variable has one everywhere, and it stays when another
    /// one comes.
    #[test]
    fn l15_lg004_each_variable_has_a_color() {
        let shades = |text: &str| {
            let meant = meant_in("typescript", text).into_iter();
            let shades = meant.filter_map(|name| Some((text[name.range].to_owned(), name.shade?)));
            shades.collect::<HashSet<_>>()
        };
        let before = shades("function f(a, b, c) { return a + b + c; }");
        assert_eq!(before.len(), 3, "one for each name");
        let colors: HashSet<_> = before.iter().map(|(_, shade)| shade).collect();
        assert_eq!(colors.len(), 3);
        let after = shades("function f(a, b, c) { const d = 1; return a + b + c + d; }");
        assert!(after.is_superset(&before) && after.len() == 4);
        assert!(shades("const a = 1; a;").is_empty(), "of no function");
        let mut taken: HashSet<usize> = (0..DARK.len()).collect();
        assert!(shade_of("more", &mut taken) < DARK.len());
    }

    /// ED-100: the names are found soon after the file is open and go with the edits; the switches take the colors away.
    #[test]
    fn l15_ed100_the_names_in_the_editor() {
        let project = TestProject::new().file("a.ts", TEXT);
        let mut rt = headless(State::opening(project.startup(), None), false);
        open_file(&mut rt, "a.ts");
        wait_until(&mut rt, "the names", |s| {
            !s.editor.front().unwrap().parts.meaning.meant.is_empty()
        });
        settle(&mut rt, 2);
        let lines = |rt: &Runtime<State>| {
            let tab = rt.state.editor.front().unwrap();
            let lines = decorations(&rt.state, tab).len();
            (lines, highlights(&rt.state, tab).len())
        };
        // Of the kinds only the ones that the scheme does not color as the text.
        let (changing, of_kinds) = lines(&rt);
        assert_eq!(changing, 3);
        rt.update(|s, _| {
            crate::editor::take_focus(&mut s.editor);
        });
        settle(&mut rt, 1);
        type_text(&mut rt, "// typed\n");
        settle(&mut rt, 2);
        let tab = rt.state.editor.front().unwrap();
        let first = &tab.parts.meaning.meant[0];
        assert_eq!(&tab.snapshot[first.range.clone()], "Card");

        let set = |rt: &mut Runtime<State>, key: &'static str, is_on: bool| {
            rt.update(move |s, _| {
                super::super::code_view::settings::set(s, key, Value::Boolean(is_on));
            });
            wait_until(rt, "the setting", move |s| {
                super::is_on(&s.project.as_ref().unwrap().settings, key) == is_on
            });
        };
        set(&mut rt, OF_EACH, true);
        assert_eq!(lines(&rt), (3, of_kinds + 9), "count, card, left and first");
        set(&mut rt, BY_MEANING, false);
        assert_eq!(lines(&rt), (0, 9));
        set(&mut rt, OF_EACH, false);
        wait_until(&mut rt, "no names", |s| {
            s.editor.front().unwrap().parts.meaning.meant.is_empty()
        });
    }
}
