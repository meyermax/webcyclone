//! What a click with Cmd (Ctrl elsewhere) goes to, while the key is held: underlined when it leads somewhere, so the
//! person sees that a click goes there (docs/decisions/0033), with its declaration over it (N26, NV-07,
//! docs/decisions/0186). It is a name the language knows, or an address, a path of a file or a package that is written there
//! ([`written`]). A name is asked about once: the question is dropped when the pointer goes to another name and when the
//! text changes. Not when the pointer leaves the text: Rune says so for the time of a press too.

use std::{ops::Range as Offsets, path::PathBuf, sync::Arc};

use rune::{El, InputPress, Mods, OpenUrlError, TextDecoration, TextStyle, Tx, text as words};
use rust_i18n::t;
use webcyclone_core::{
    ProjectPaths,
    api::{
        commands::Argument,
        languages::{Location, Target},
    },
    is_for_agent,
};
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use self::written::Written;
use super::{
    GO_TO_DECLARATION, Here, Said, ask::Question, completion::is_part_of_a_name, here, prose,
    tools, view, word_end, word_start,
};
use crate::{
    editor::{
        Editor,
        code_view::hints,
        follow_the_front,
        plugin::{OPEN_FILE, PATH},
        structure::Structure,
        text,
    },
    window::State,
};

pub mod written;

/// The key of what is said over a name, for the tests and the scenarios.
pub const HINT: &str = "language-link";
/// How many lines of a declaration are shown.
const LINES: usize = 12;

/// A place of a version of the text, in its bytes.
type Name = (u32, Offsets<usize>);

/// Where a click goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Leads {
    /// A page, by its address.
    Page(String),
    /// A file, by its name in the project.
    File(String),
    /// The declaration of a name: the file, the line from 1, and once the language said it, how it is declared, in Markdown.
    Declaration {
        path: String,
        line: u32,
        says: Option<String>,
    },
}

/// What is underlined, and where it leads.
pub type Place = (Offsets<usize>, Leads);

/// An answer about a name, as its task says it.
#[derive(Debug)]
pub struct Found {
    /// What is underlined, and where it leads; `None`: nowhere.
    pub leads: Option<Place>,
    /// Nothing more comes.
    pub is_last: bool,
}

/// What the pointer and the key say, and the name that is underlined.
#[derive(Default)]
pub struct Link {
    held: bool,
    pointer: Option<usize>,
    asking: Option<(Name, Question)>,
    /// What was found out about the name asked about last.
    known: Option<(Name, Option<Place>)>,
    /// Whether what is written at the caret is a file, for Go to Declaration.
    going: Option<Question>,
}

impl Link {
    /// What a click goes from: what is under the pointer, while the key is held.
    pub fn name(&self) -> Option<Offsets<usize>> {
        self.leads().map(|(name, _)| name)
    }

    /// The same with where it leads.
    pub fn leads(&self) -> Option<(Offsets<usize>, &Leads)> {
        let pointer = self.pointer.filter(|_| self.held)?;
        let (_, leads) = self.known.as_ref()?;
        let (name, leads) = leads.as_ref()?;
        name.contains(&pointer).then(|| (name.clone(), leads))
    }

    pub fn is_held(&self) -> bool {
        self.held
    }

    pub fn is_asking(&self) -> bool {
        self.asking.is_some() || self.going.is_some()
    }

    /// The text is another one, or another document is in front: what the pointer is over is not known.
    pub(super) fn forget(&mut self) {
        self.pointer = None;
        self.asking = None;
        self.known = None;
        self.going = None;
    }

    pub fn decoration(&self, look: &Look) -> Option<TextDecoration> {
        Some(TextDecoration::underline(self.name()?).color(look.accent()))
    }
}

/// Whether these keys make a click a jump: Cmd without Shift, Ctrl where there is no Cmd; Alt chooses where to.
pub(super) fn is_a_jump(mods: Mods) -> bool {
    mods.cmd && !mods.shift && mods.ctrl == cfg!(not(target_os = "macos"))
}

/// The modifier keys changed (`App::on_modifiers`).
pub fn modifiers(editor: &mut Editor, mods: Mods) {
    hints::modifiers(editor, mods);
    let held = is_a_jump(mods);
    if std::mem::replace(&mut editor.language.link.held, held) != held {
        if held {
            // What the pointer rested on before has its documentation where the declaration comes.
            editor.language.close_hover();
        }
        look_at_the_name(editor);
    }
}

pub(super) fn pointer_at(editor: &mut Editor, at: Option<usize>) {
    editor.language.link.pointer = at;
    look_at_the_name(editor);
}

/// What is written at a place of the text in front, with the files it may mean.
struct Mark {
    range: Offsets<usize>,
    what: Written,
    paths: Arc<ProjectPaths>,
    files: Vec<PathBuf>,
}

/// What is written at a byte of the text in front.
fn written_at(editor: &Editor, here: &Here, structure: &Structure, at: usize) -> Option<Mark> {
    let paths = editor.link.as_ref()?.paths.clone();
    let name = &here.record.path;
    let (range, what) = written::written_at(structure, name, &here.text, at)?;
    let files = written::candidates(&paths, name, &what);
    Some(Mark {
        range,
        what,
        paths,
        files,
    })
}

/// Asks about the name under the pointer when the key is held, once for a name.
fn look_at_the_name(editor: &mut Editor) {
    let link = &editor.language.link;
    let Some(pointer) = link.pointer.filter(|_| link.held) else {
        return;
    };
    let Some(here) = here(editor) else {
        return;
    };
    let at = here.text.floor_char_boundary(pointer);
    let structure = editor.front().and_then(|tab| tab.structure()).cloned();
    let written = structure.and_then(|structure| written_at(editor, &here, &structure, at));
    let after = here.text[at..].chars().next();
    let word = after
        .filter(|character| is_part_of_a_name(*character))
        .map(|_| word_start(&here.text, at)..word_end(&here.text, at));
    // A name in a string is asked about by itself: when the string is no file, the language may know the name.
    let whole = written.as_ref().map(|written| written.range.clone());
    let Some(range) = word.clone().or(whole) else {
        return;
    };
    let name: Name = (here.record.version, range);
    let asked = link.asking.as_ref().map(|(name, _)| name);
    let known = link.known.as_ref().map(|(name, _)| name);
    if asked == Some(&name) || known == Some(&name) || link.name().is_some() {
        return;
    }
    let link = &mut editor.language.link;
    link.known = None;
    link.asking = None;
    if let Some(Mark {
        range,
        what: Written::Address(address),
        ..
    }) = written
    {
        link.known = Some((name, Some((range, Leads::Page(address)))));
        return;
    }
    let position = word.map(|word| (text::position(&here.text, word.start), word));
    let request = position.and_then(|(position, word)| {
        let request = here
            .calls
            .locate(&here.record, position, Target::Declaration);
        Some((request.ok()?, position, word)) // without one there is no provider for the language
    });
    if request.is_none() && written.is_none() {
        return;
    }
    let Some(questions) = editor.language.questions.as_mut() else {
        return;
    };
    let question = questions.ask(|say| async move {
        let said = |leads, is_last| Said::Link(Found { leads, is_last });
        if let Some(written) = written
            && let Some(file) = written::first_file(&written.paths, &written.files)
        {
            return said(Some((written.range, Leads::File(file))), true);
        }
        let Some((request, position, word)) = request else {
            return said(None, true);
        };
        // The core says an answer without places as none.
        let places = request.await.ok().flatten().map(|answer| answer.value);
        let Some(Location { path, range }) = places.and_then(|places| places.into_iter().next())
        else {
            return said(None, true);
        };
        let line = range.start.line + 1;
        let leads = |says| Leads::Declaration { path, line, says };
        say.say(said(Some((word.clone(), leads.clone()(None))), false));
        let says = match here.calls.hover(&here.record, position) {
            Ok(request) => request.await.ok().flatten(),
            Err(_) => None,
        };
        let says = says.map(|answer| declaration_in(&answer.value.contents));
        said(Some((word, leads(says))), true)
    });
    editor.language.link.asking = Some((name, question));
}

/// The declaration in what a language says about a name: its first block of code, or its first paragraph.
fn declaration_in(markdown: &str) -> String {
    let mut lines = markdown.lines().skip_while(|line| line.trim().is_empty());
    let Some(first) = lines.next() else {
        return String::new();
    };
    let is_code = first.trim_start().starts_with("```");
    let ends = |line: &&str| match is_code {
        true => line.trim_start().starts_with("```"),
        false => line.trim().is_empty(),
    };
    let mut kept: Vec<&str> = vec![first];
    let mut rest = lines.take_while(|line| !ends(line));
    kept.extend(rest.by_ref().take(LINES));
    if rest.next().is_some() {
        kept.push("…");
    }
    if is_code {
        kept.push("```");
    }
    kept.join("\n")
}

/// The answer to the question `id`. Whether what is shown changed.
pub(super) fn heard(editor: &mut Editor, id: u64, found: Found) -> bool {
    let link = &mut editor.language.link;
    if link.going.take_if(|question| question.is(id)).is_some() {
        match found.leads {
            Some((_, Leads::File(file))) => open(editor, &file),
            _ => tools::go_to(editor, Target::Declaration),
        }
        return true;
    }
    let asking = link.asking.take_if(|(_, question)| question.is(id));
    let Some((name, question)) = asking else {
        return false;
    };
    link.known = Some((name.clone(), found.leads));
    if !found.is_last {
        link.asking = Some((name, question));
    }
    link.name().is_some()
}

/// Go to Declaration: to what is written at the caret, else where the language says.
pub(super) fn go(editor: &mut Editor) {
    let written = here(editor).and_then(|here| {
        let tab = editor.front()?;
        let structure = match tab.structure() {
            Some(structure) => structure.clone(),
            None => Arc::new(Structure::of(&tab.language, &here.text)),
        };
        written_at(editor, &here, &structure, here.caret)
    });
    let Some(Mark {
        range,
        what,
        paths,
        files,
    }) = written
    else {
        return tools::go_to(editor, Target::Declaration);
    };
    // Only a person opens a page ([`run`], [`press`]).
    if matches!(what, Written::Address(_)) {
        return tools::go_to(editor, Target::Declaration);
    }
    let Some(questions) = editor.language.questions.as_mut() else {
        return;
    };
    let question = questions.ask(|_| async move {
        let file = written::first_file(&paths, &files);
        Said::Link(Found {
            leads: file.map(|file| (range, Leads::File(file))),
            is_last: true,
        })
    });
    editor.language.link.going = Some(question);
}

/// Opens a file as every jump does: Back returns to where the caret was (NAV-7). The caret of an open file stays.
pub(in crate::editor) fn open(editor: &mut Editor, file: &str) {
    open_with(editor, vec![Argument::new(PATH, file)]);
}

/// Opens a file at a place, as every jump does.
pub(in crate::editor) fn open_place(editor: &mut Editor, place: &Location) {
    open_with(editor, super::windows::open_arguments(place));
}

fn open_with(editor: &mut Editor, arguments: Vec<Argument>) {
    let Some(link) = &editor.link else {
        return;
    };
    if let Ok(call) = link.calls.run_command(OPEN_FILE, arguments) {
        link.runtime.spawn(Box::pin(async move {
            let _ = call.await;
        }));
    }
}

/// Go to Declaration at the address of a page opens it in the browser. Only for the keys of a person: what an agent or a
/// plugin runs must not send anything out of the program by an address it wrote. Whether the caret is on one.
pub(in crate::editor) fn run(s: &mut State, command: &str, tx: &mut Tx) -> bool {
    if command != GO_TO_DECLARATION || is_for_agent() {
        return false;
    }
    if s.editor.dirty {
        follow_the_front(&mut s.editor);
    }
    let caret = s.editor.front().map(|tab| tab.edit.focus);
    caret.is_some_and(|caret| open_page(s, caret, tx))
}

/// Cmd+click at an address. Whether there is one.
pub(in crate::editor) fn press(s: &mut State, press: &InputPress, tx: &mut Tx) -> bool {
    let is_mine = is_a_jump(press.mods()) && !press.mods().alt && press.clicks() == 1;
    let at = press.offset().filter(|_| is_mine);
    at.is_some_and(|at| open_page(s, at, tx))
}

/// Asks the system for the page whose address is at a byte of the text in front. Rune opens an address of `http` and `https`
/// with the browser of the person and says when it could not.
fn open_page(s: &mut State, at: usize, tx: &mut Tx) -> bool {
    let editor = &s.editor;
    let page = here(editor).and_then(|here| {
        let at = here.text.floor_char_boundary(at);
        written::address_at(&here.text, at).map(|range| here.text[range].to_owned())
    });
    let Some(page) = page else {
        return false;
    };
    open_address(s, &page, tx);
    true
}

/// A person opens a page.
pub(in crate::editor) fn open_address(s: &mut State, page: &str, tx: &mut Tx) {
    let failed = |s: &mut State, error: OpenUrlError| {
        let said = t!("editor.code_view.link.not_opened", error = error);
        tools::say(&mut s.editor, said.into_owned());
    };
    let refused = tx.open_url_then(page, move |s: &mut State, opened, _: &mut Tx| {
        if let Err(error) = opened {
            failed(s, error);
        }
    });
    if let Err(error) = refused {
        failed(s, error);
    }
}

/// What is said over the name a click goes from, and its place in the text.
pub(super) fn hint(s: &State) -> Option<(Offsets<usize>, El)> {
    let look = &s.look;
    let (range, leads) = s.editor.language.link.leads()?;
    let muted = |what: String| {
        words(what)
            .font(TextStyle::new(UI_TEXT_SIZE, 420.))
            .color(look.muted())
            .truncate()
    };
    let (says, place) = match leads {
        Leads::Page(_) => (None, t!("editor.code_view.link.page").into_owned()),
        Leads::File(file) => (None, shown_path(file).to_owned()),
        Leads::Declaration { path, line, says } => {
            let says = says.as_deref().filter(|says| !says.is_empty());
            (says, format!("{}:{line}", shown_path(path)))
        }
    };
    let card = view::card(HINT, look)
        .role("tooltip")
        .label(place.clone())
        .max_w(560.)
        .px(8.)
        .py(5.)
        .gap(4.)
        .children(says.map(|says| prose::view(says, look)))
        .child(muted(place));
    Some((range, card))
}

/// The path of a file as a person reads it: one in a package from the name of the package, another one outside of the
/// project by its name.
pub(in crate::editor) fn shown_path(path: &str) -> &str {
    const PACKAGES: &str = "node_modules/";
    if let Some(at) = path.rfind(PACKAGES) {
        return &path[at + PACKAGES.len()..];
    }
    let is_absolute = path.starts_with('/') || path.as_bytes().get(1) == Some(&b':');
    match is_absolute {
        true => path.rsplit(['/', '\\']).next().unwrap_or(path),
        false => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N26, NV-07: of what a language says about a name its declaration is shown, a long one to a limit.
    #[test]
    fn n26_the_declaration_is_the_first_block() {
        let said = "\n```typescript\nconst a: {\n  b: 1;\n}\n```\n\nSays more.\n";
        assert_eq!(
            declaration_in(said),
            "```typescript\nconst a: {\n  b: 1;\n}\n```"
        );
        assert_eq!(declaration_in("One\nand two.\n\nThree."), "One\nand two.");
        assert_eq!(declaration_in("\n\n"), "");
        let long = format!("```ts\n{}```", "x;\n".repeat(LINES + 1));
        let shown = declaration_in(&long);
        assert_eq!(shown.matches("x;").count(), LINES);
        assert!(shown.ends_with("x;\n…\n```"), "{shown}");
        let whole = format!("```ts\n{}```", "x;\n".repeat(LINES));
        assert_eq!(declaration_in(&whole), whole);
    }

    /// N26: a file of a package is said from the name of the package, one outside of the project by its name.
    #[test]
    fn n26_a_path_as_a_person_reads_it() {
        assert_eq!(shown_path("src/a.ts"), "src/a.ts");
        assert_eq!(shown_path("node_modules/@a/b/i.d.ts"), "@a/b/i.d.ts");
        let nested = "/x/node_modules/c/node_modules/d/i.js";
        assert_eq!(shown_path(nested), "d/i.js");
        assert_eq!(shown_path("/usr/lib/a.ts"), "a.ts");
        assert_eq!(shown_path("C:\\lib\\a.ts"), "a.ts");
    }
}
