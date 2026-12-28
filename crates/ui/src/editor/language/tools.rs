//! What the person asks the providers of languages for (docs/decisions/0033, 0162): where a name is declared,
//! implemented and used (NAV-3), its new name and the code actions (NAV-4), the formatting (ED-6). The rules are the
//! ones of `main` (`crates/editor/src/language/tools.rs`). A tool is one task on the threads of the core that says what
//! it found ([`Found`]); no key waits for it (AR-4): a new question or Escape drops the one before.

use std::{collections::HashMap, ops::Range as Offsets, sync::Arc, time::Duration};

use rune::{KeyEvent, Mods, TextEdit};
use rust_i18n::t;
use webcyclone_core::{
    Answer, Calls, ErrorCode, Request, Runtime,
    api::{
        documents::{Document as Record, DocumentEdits, Documents as _},
        errors::ApiError,
        languages::{
            CodeAction, CodeActionKind, Location, RenameAnswer, RenameCheck, RenameTarget, Target,
        },
        text::{Position, Range, TextEdit as Edit},
    },
};

use super::{
    super::{Editor, tab, text},
    Said,
    ask::{Question, Say},
    windows::{Shared, Usages, open_arguments},
};
use crate::{
    editor::{
        injected, packages,
        plugin::OPEN_FILE,
        problems::intentions::{self, Entry, FixAll, Preview},
        refactor::{
            intentions::list::{self, Row},
            rename, this,
        },
        regexp,
        source::{
            generate::{self, create::Create},
            go_to_test,
        },
        spelling,
    },
    find_window,
};

/// Quick Definition (N4).
pub(in crate::editor) mod definition;
/// What the window Hierarchy starts with (N28).
pub(in crate::editor) mod hierarchy;
/// Go to Related Symbol (N54).
pub(in crate::editor) mod related;
/// Go to Source Definition (N26).
pub(in crate::editor) mod source;
/// Go to Super Method (E15).
pub(in crate::editor) mod super_method;

/// How long a question about places goes without a word: then the note says it waits (NAV-3).
const WAITING_NOTE_AFTER: Duration = Duration::from_millis(500);
/// How long a list of places waits for the lines of the files that are not open (AR-4).
const LINES_LIMIT: Duration = Duration::from_millis(300);
/// The error of the layer of documents when a text changed since the edits were made for it.
const STALE: &str = "documents.stale";

/// What the tools show at the caret, and the question of the last one.
#[derive(Default)]
pub struct Tools {
    pub(in crate::editor) pick: Option<Pick>,
    pub(super) renaming: Option<Renaming>,
    pub(super) note: Option<String>,
    pub(super) asking: Option<Question>,
}

/// A list at the caret to choose from with the keyboard: places to go to, actions to make.
pub struct Pick {
    pub title: String,
    pub rows: Vec<(String, Option<String>)>,
    pub selected: usize,
    chosen: Chosen,
    /// What the row that is chosen changes (N14).
    pub(in crate::editor) preview: Option<Preview>,
}

impl Pick {
    /// The language providers whose words the rows are; the places are the program's.
    pub fn providers(&self) -> impl Iterator<Item = &str> {
        let entries = match &self.chosen {
            Chosen::Actions { entries, .. } => entries.as_slice(),
            Chosen::Places(_) | Chosen::Tests(_) | Chosen::Generated(_) => &[],
        };
        entries.iter().filter_map(Entry::provider)
    }

    /// The action of a row, with the document it is about.
    pub(in crate::editor) fn entry(&self, row: usize) -> Option<(&Record, &Entry)> {
        match &self.chosen {
            Chosen::Actions { record, entries } => Some((record, entries.get(row)?)),
            Chosen::Places(_) | Chosen::Tests(_) | Chosen::Generated(_) => None,
        }
    }
}

enum Chosen {
    Places(Vec<Location>),
    /// Of Go to Test (N2).
    Tests(Vec<go_to_test::Row>),
    /// Of Generate (N51).
    Generated(Vec<generate::Item>),
    /// Of all the providers, each with its own (PL-8), and the ones of the editor (N14, N15).
    Actions {
        record: Record,
        entries: Vec<Entry>,
    },
}

/// The field for a new name, over the name.
pub struct Renaming {
    pub field: TextEdit,
    /// The name, in bytes of the text.
    pub range: Offsets<usize>,
    provider: String,
    record: Record,
    position: Position,
}

/// What a tool found, as its task says it.
pub(in crate::editor) enum Found {
    /// The answer takes long: the server may be starting or loading the project. The question goes on.
    Waiting(String),
    /// Something to read at the caret; about one version of the text, or about any.
    Note {
        version: Option<u32>,
        text: String,
    },
    Places {
        version: u32,
        title: String,
        places: Vec<Location>,
        rows: Vec<(String, Option<String>)>,
    },
    Usages(Usages),
    /// What a tree of the window Hierarchy is about.
    Hierarchy(super::hierarchy::Opened),
    /// Where a name is declared and what implements it, for Quick Definition.
    Definitions(definition::Definitions),
    Rename {
        version: u32,
        record: Record,
        provider: String,
        target: RenameTarget,
    },
    Actions {
        version: u32,
        record: Record,
        range: Range,
        actions: Vec<Answer<CodeAction>>,
        created: Vec<Create>,
        /// What the editor changes itself (N45).
        ours: Vec<Row>,
        all: Option<FixAll>,
    },
    /// What was made of an unknown name, for the text in front (N15).
    Written(generate::create::Written),
    /// The edits of the tool were made.
    Made,
    /// The edits of a rename came (N46).
    Renamed(rename::After),
    /// Of Go to Test (N2).
    Tests {
        version: u32,
        tests: go_to_test::Tests,
    },
    /// The window of the members to generate (N20).
    ToChoose(Box<generate::choose::Choosing>),
    /// The refactorings of the server, for the list Refactor This (N16).
    Refactorings(this::Offered),
}

impl Tools {
    pub fn pick(&self) -> Option<&Pick> {
        self.pick.as_ref()
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    pub fn renaming(&self) -> Option<&Renaming> {
        self.renaming.as_ref()
    }

    pub fn renaming_mut(&mut self) -> Option<&mut Renaming> {
        self.renaming.as_mut()
    }

    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    /// The text is another one: what is shown was about the one before. What is on its way looks at the version itself.
    pub(super) fn text_changed(&mut self) {
        self.pick = None;
        self.note = None;
    }
}

/// What a tool says at the caret.
pub(crate) fn say(editor: &mut Editor, text: String) {
    editor.language.tools.note = Some(text);
}

/// What a tool says when its question failed: which tool and why.
pub(in crate::editor) fn failed(tool: &str, reason: &str) -> String {
    format!("{tool}: {reason}")
}

/// What the tools work with, for their tasks.
#[derive(Clone)]
pub(in crate::editor) struct Services {
    pub calls: Calls,
    pub runtime: Arc<dyn Runtime>,
    pub shared: Arc<Shared>,
}

/// `None` before the window has a project.
pub(in crate::editor) fn services(editor: &Editor) -> Option<Services> {
    let link = editor.link.as_ref()?;
    Some(Services {
        calls: link.calls.clone(),
        runtime: link.runtime.clone(),
        shared: link.windows.shared()?,
    })
}

/// What a question about the places of a name is about.
struct Asked {
    record: Record,
    position: Position,
    /// The name at the caret; empty when the caret is not on one.
    name: String,
}

impl Asked {
    /// Whether a place is the name the caret is on.
    fn is_here(&self, place: &Location) -> bool {
        let range = place.range;
        place.path == self.record.path && range.start <= self.position && self.position <= range.end
    }
}

fn asked(editor: &Editor) -> Option<(Services, Asked)> {
    let services = services(editor)?;
    let here = super::here(editor)?;
    let word = super::word_start(&here.text, here.caret)..super::word_end(&here.text, here.caret);
    let asked = Asked {
        position: here.position(),
        name: here.text[word].to_owned(),
        record: here.record,
    };
    Some((services, asked))
}

/// Starts the task of a tool: the one before is dropped.
pub(in crate::editor) fn ask<F>(editor: &mut Editor, task: impl FnOnce(Say<Said>) -> F)
where
    F: Future<Output = Found> + Send + 'static,
{
    let Some(questions) = editor.language.questions.as_mut() else {
        return;
    };
    let question = questions.ask(|say| {
        let task = task(say);
        async move { Said::Tool(task.await) }
    });
    editor.language.tools.asking = Some(question);
}

pub(in crate::editor) type Places = Request<Option<Answer<Vec<Location>>>>;

// The places of a name (NAV-3).

/// Go to Declaration, Implementation, Type Declaration, Show Usages: one place opens, more are a list, none is said with
/// the name. On a declaration itself (the provider names the place of the caret) Go to Declaration lists its usages
/// instead, as Show Usages, without the declaration: one opens. The place of the caret is not an implementation of
/// itself (a class, an abstract class).
pub(in crate::editor) fn go_to(editor: &mut Editor, target: Target) {
    let Some((services, asked)) = asked(editor) else {
        return;
    };
    // Asked now, in the order of the events of documents, not when the task runs.
    let request = services.calls.locate(&asked.record, asked.position, target);
    let declared = declarations(&services.calls, &asked, target);
    ask(editor, move |say| async move {
        let version = asked.record.version;
        let title = title_of(target);
        match places(&services, &asked, target, request, declared, &say).await {
            Ok((target, places)) if places.is_empty() => {
                let title = title_of(target);
                Found::Note {
                    version: Some(version),
                    text: nothing_found(target, &title, &asked.name),
                }
            }
            Ok((target, places)) => {
                let rows = match places.len() {
                    1 => Vec::new(),
                    _ => rows_of(&places, &services).await,
                };
                Found::Places {
                    version,
                    title: title_of(target),
                    places,
                    rows,
                }
            }
            Err(error) => Found::Note {
                version: Some(version),
                text: failed(&title, &error.message),
            },
        }
    });
}

/// The places to show, and what they are: the usages when the caret is on the declaration.
async fn places(
    services: &Services,
    asked: &Asked,
    target: Target,
    request: Result<Places, ApiError>,
    declared: Option<Places>,
    say: &Say<Said>,
) -> Result<(Target, Vec<Location>), ApiError> {
    let mut places = answered(services, request?, &title_of(target), say).await?;
    without_declarations(&mut places, declared).await;
    match target {
        Target::Declaration if places.iter().any(|place| asked.is_here(place)) => {
            let usages = Target::Usages;
            let request = services
                .calls
                .locate(&asked.record, asked.position, usages)?;
            let mut places = answered(services, request, &title_of(usages), say).await?;
            places.retain(|place| !asked.is_here(place));
            Ok((usages, places))
        }
        Target::Implementation => {
            places.retain(|place| !asked.is_here(place));
            Ok((target, places))
        }
        _ => Ok((target, places)),
    }
}

/// The answer of a question about places; one that is not there after [`WAITING_NOTE_AFTER`] says first that it is on
/// its way, so that a jump that waits for a server that starts or loads the project is not silence.
async fn answered(
    services: &Services,
    request: Places,
    title: &str,
    say: &Say<Said>,
) -> Result<Vec<Location>, ApiError> {
    let answer = waited(services, request, title, say).await?;
    Ok(answer.map(|answer| answer.value).unwrap_or_default())
}

/// The same for any question of a person.
async fn waited<T>(
    services: &Services,
    request: Request<T>,
    title: &str,
    say: &Say<Said>,
) -> Result<T, ApiError> {
    let mut request = std::pin::pin!(request);
    let early = futures_lite::future::or(async { Some(request.as_mut().await) }, async {
        services.runtime.timer(WAITING_NOTE_AFTER).await;
        None
    })
    .await;
    match early {
        Some(answer) => answer,
        None => {
            let note = t!("editor.tools.waiting", what = title).into_owned();
            say.say(Said::Tool(Found::Waiting(note)));
            request.await
        }
    }
}

/// For the usages, the question of the declarations of the name: they are not among its usages (docs/decisions/0037),
/// the lines of `import` are. Asked with the usages, it waits as long.
fn declarations(calls: &Calls, asked: &Asked, target: Target) -> Option<Places> {
    let is_usages = target == Target::Usages;
    let request =
        is_usages.then(|| calls.locate(&asked.record, asked.position, Target::Declaration));
    request.and_then(Result::ok)
}

/// The usages without the places of the declarations of the name. The server would leave out with the declaration the
/// lines of `import` too, so the places are left out here. Without an answer all stay.
pub(crate) async fn without_declarations(usages: &mut Vec<Location>, declared: Option<Places>) {
    let Some(declared) = declared else {
        return;
    };
    let declared = declared.await.ok().flatten();
    let declared = declared.map(|answer| answer.value).unwrap_or_default();
    usages.retain(|usage| {
        let is =
            |place: &Location| place.path == usage.path && place.range.start == usage.range.start;
        !declared.iter().any(is)
    });
}

/// What the person reads when there is no place: with the name the caret is on.
fn nothing_found(target: Target, title: &str, name: &str) -> String {
    if name.is_empty() {
        return t!("editor.tools.nothing", what = title).into_owned();
    }
    match target {
        Target::Declaration => t!("editor.tools.no_declaration", name = name),
        Target::Implementation => t!("editor.tools.no_implementations", name = name),
        Target::TypeDefinition => t!("editor.tools.no_type_declaration", name = name),
        // Go to Declaration on a declaration that nothing uses comes here too.
        Target::Usages => t!("editor.tools.no_usages", name = name),
    }
    .into_owned()
}

fn title_of(target: Target) -> String {
    match target {
        Target::Declaration => t!("editor.tools.declaration"),
        Target::Implementation => t!("editor.tools.implementation"),
        Target::TypeDefinition => t!("editor.tools.type_declaration"),
        Target::Usages => t!("editor.tools.usages"),
    }
    .into_owned()
}

/// The rows of a list of places: `path:line` (a file outside of the project by its name) and the text of the line, of
/// the open document or of the file on the disk. A file that is not read within [`LINES_LIMIT`] has no text: the list
/// does not wait for the disk (AR-4).
async fn rows_of(places: &[Location], services: &Services) -> Vec<(String, Option<String>)> {
    let mut texts: HashMap<&str, String> = HashMap::new();
    let reading = async {
        for place in places {
            if texts.contains_key(&*place.path) {
                continue;
            }
            let documents = &services.shared.documents;
            let text = match documents.text(place.path.clone()) {
                Some(open) => Some(open.text),
                None => documents.read(place.path.clone()).await.ok(),
            };
            if let Some(text) = text {
                texts.insert(&place.path, text);
            }
        }
    };
    futures_lite::future::or(reading, services.runtime.timer(LINES_LIMIT)).await;
    let row = |place: &Location| {
        let path = place.path.as_str();
        let is_absolute = path.starts_with('/') || path.as_bytes().get(1) == Some(&b':');
        let shown = match is_absolute {
            true => path.rsplit(['/', '\\']).next().unwrap_or(path),
            false => path,
        };
        let label = format!("{shown}:{}", place.range.start.line + 1);
        let text = texts.get(path);
        let line = text.and_then(|text| text.lines().nth(place.range.start.line as usize));
        (label, line.map(|line| line.trim().to_owned()))
    };
    places.iter().map(row).collect()
}

/// Opens a place. Every jump of the language goes through here, to `editor.open-file` with the place: that marks the
/// jump, and Back returns to where the caret was (NAV-7, docs/decisions/0032).
fn jump(editor: &mut Editor, place: &Location) {
    editor.language.tools.note = None;
    let Some(link) = &editor.link else {
        return;
    };
    if let Ok(call) = link.calls.run_command(OPEN_FILE, open_arguments(place)) {
        link.runtime.spawn(Box::pin(async move {
            let _ = call.await;
        }));
    }
}

/// Find Usages: the usages go to the window Find; a new search replaces them.
pub(in crate::editor) fn find_usages(editor: &mut Editor) {
    let Some((services, asked)) = asked(editor) else {
        return;
    };
    let request = services
        .calls
        .locate(&asked.record, asked.position, Target::Usages);
    let declared = declarations(&services.calls, &asked, Target::Usages);
    ask(editor, move |say| async move {
        let title = t!("editor.commands.find_usages").into_owned();
        let found = match request {
            Ok(request) => answered(&services, request, &title, &say).await,
            Err(error) => Err(error),
        };
        let at = find_window::caret(&asked.record.path, asked.position);
        let name = asked.name;
        match found {
            Ok(mut locations) => {
                without_declarations(&mut locations, declared).await;
                match name.is_empty() && locations.is_empty() {
                    true => Found::Note {
                        version: None,
                        text: nothing_found(Target::Usages, &title, &name),
                    },
                    // Without usages the name may still be in the texts (`crate::find_window::options`).
                    false => Found::Usages(Usages {
                        name,
                        at: Some(at),
                        locations,
                    }),
                }
            }
            Err(error) => Found::Note {
                version: None,
                text: failed(&title, &error.message),
            },
        }
    });
}

// The new name (NAV-4).

pub(in crate::editor) fn start_rename(editor: &mut Editor) {
    let Some((services, asked)) = asked(editor) else {
        return;
    };
    let request = services.calls.prepare_rename(&asked.record, asked.position);
    ask(editor, move |_| async move {
        let version = asked.record.version;
        let answer = match request {
            Ok(request) => request.await,
            Err(error) => Err(error),
        };
        let text = match answer {
            Ok(Some(Answer { provider, value })) => match value {
                RenameCheck::Possible(target) => {
                    return Found::Rename {
                        version,
                        record: asked.record,
                        provider,
                        target,
                    };
                }
                RenameCheck::Refused(refused) => services.calls.refusal(&provider, &refused, "en"),
            },
            Ok(None) => t!("editor.tools.nothing_to_rename").into_owned(),
            Err(error) => failed(&t!("editor.commands.rename"), &error.message),
        };
        Found::Note {
            version: Some(version),
            text,
        }
    });
}

/// A key of the field for the new name. Whether it was taken.
pub(in crate::editor) fn rename_key(editor: &mut Editor, event: &KeyEvent) -> bool {
    // With a modifier it is another key, such as Alt+Enter: it renames nothing.
    if event.mods != Mods::NONE {
        return false;
    }
    match event.key {
        rune::Key::Enter => finish_rename(editor),
        rune::Key::Escape => {
            close_rename(editor);
            editor.language.tools.asking = None;
            editor.language.tools.note = None;
        }
        _ => return false,
    }
    true
}

/// Enter in the field: the edits of every file, made by the core in one step of undo for each.
fn finish_rename(editor: &mut Editor) {
    let Some(shared) = editor.link.as_ref().and_then(|link| link.windows.shared()) else {
        return;
    };
    let Some(renaming) = &editor.language.tools.renaming else {
        return;
    };
    let request = shared.calls.rename(
        &renaming.provider,
        &renaming.record,
        renaming.position,
        &renaming.field.text,
    );
    let provider = renaming.provider.clone();
    let Some(in_place) = rename::InPlace::of(editor) else {
        return;
    };
    ask(editor, move |_| async move {
        let answer = match request {
            Ok(request) => request.await,
            Err(error) => Err(error),
        };
        let applied = match answer {
            Ok(RenameAnswer::Edits(edits)) => in_place.apply(&shared.documents, edits).await,
            Ok(RenameAnswer::Refused(refused)) => {
                return Found::Note {
                    version: None,
                    text: shared.calls.refusal(&provider, &refused, "en"),
                };
            }
            Err(error) => Err(error),
        };
        let text = match applied {
            Ok(after) => return Found::Renamed(after),
            // The person typed meanwhile: nothing was changed.
            Err(error) if error.code == STALE => t!("editor.tools.rename_stale").into_owned(),
            Err(error) => failed(&t!("editor.commands.rename"), &error.message),
        };
        Found::Note {
            version: None,
            text,
        }
    });
}

/// The field goes, and the text has the focus again. Whether there was a field.
pub(in crate::editor) fn close_rename(editor: &mut Editor) -> bool {
    let had = editor.language.tools.renaming.take().is_some();
    if had {
        super::super::take_focus(editor);
    }
    had
}

// Code actions (NAV-4).

/// What the actions are asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::editor) enum Wanted {
    /// The list to choose from.
    List,
    /// The first quick fix is made at once (N13).
    FirstFix,
    /// The action of this kind is made at once.
    Kind(CodeActionKind),
}

/// Show Context Actions: what can be done at the caret, the fixes of what is wrong there first.
pub(in crate::editor) fn show_actions(editor: &mut Editor) {
    let Some(tab) = editor.front() else {
        return;
    };
    let (anchor, focus) = (tab.edit.anchor, tab.edit.focus);
    let position = |offset| text::position(&tab.snapshot, offset);
    let range = Range::new(position(anchor.min(focus)), position(anchor.max(focus)));
    ask_actions(editor, Wanted::List, range);
}

/// Optimize Imports: of the whole file.
pub(super) fn optimize_imports(editor: &mut Editor) {
    let kind = Wanted::Kind(CodeActionKind::OrganizeImports);
    ask_actions(editor, kind, Range::at(Position::new(0, 0)));
}

/// Asks what can be done about a range of the document in front.
pub(in crate::editor) fn ask_actions(editor: &mut Editor, wanted: Wanted, range: Range) {
    let Some((services, asked)) = asked(editor) else {
        return;
    };
    let kind = match wanted {
        Wanted::Kind(kind) => Some(kind),
        Wanted::List | Wanted::FirstFix => None,
    };
    let request = services.calls.code_actions(&asked.record, range, kind);
    // A name nothing declares is looked for at the caret, and the window Problems may ask about another place.
    let caret = editor
        .front()
        .map(|tab| text::position(&tab.snapshot, tab.edit.focus));
    let is_here = caret.is_some_and(|caret| range.start <= caret && caret <= range.end);
    let unknown = (wanted == Wanted::List && is_here)
        .then(|| generate::create::unknown(editor))
        .flatten();
    let ours = (wanted == Wanted::List && is_here)
        .then(|| list::asked_at(editor))
        .flatten();
    let breakpoint =
        (wanted == Wanted::List && is_here).then(|| crate::editor::debugger::margin::rows(editor));
    let typos = (wanted == Wanted::List && is_here).then(|| {
        let mut rows = packages::types::rows(editor);
        rows.extend(spelling::rows(editor));
        rows.extend(regexp::rows(editor));
        rows.extend(injected::rows(editor));
        rows
    });
    let such = (wanted == Wanted::List)
        .then(|| intentions::such_places(editor, range))
        .flatten();
    ask(editor, move |_| async move {
        let version = asked.record.version;
        let created = match unknown {
            Some(unknown) => unknown.offers(&services).await,
            None => Vec::new(),
        };
        let mut ours = ours.map_or_else(Vec::new, list::Asked::rows);
        ours.extend(typos.into_iter().flatten());
        ours.extend(breakpoint.into_iter().flatten());
        let answer = match request {
            Ok(request) => request.await,
            Err(error) => Err(error),
        };
        let answer = answer.map(|mut actions| {
            if wanted == Wanted::FirstFix {
                actions.retain(|action| action.value.kind == CodeActionKind::QuickFix);
            }
            actions
        });
        let text = match answer {
            // In the order of docs/decisions/0033, of all the providers (`Calls::code_actions`). The editor may have
            // more to offer than none.
            Ok(actions) if wanted == Wanted::List => {
                let (calls, record) = (&services.calls, asked.record);
                let all = match such {
                    Some(places) => intentions::fix_all(calls, &record, &actions, places).await,
                    None => None,
                };
                return Found::Actions {
                    version,
                    record,
                    range,
                    actions,
                    created,
                    ours,
                    all,
                };
            }
            Err(_) if !created.is_empty() || !ours.is_empty() => {
                return Found::Actions {
                    version,
                    record: asked.record,
                    range,
                    actions: Vec::new(),
                    created,
                    ours,
                    all: None,
                };
            }
            Ok(mut actions) if !actions.is_empty() => {
                let in_order = || t!("editor.tools.imports_in_order").into_owned();
                let nothing = kind.map(|_| in_order());
                let action = actions.swap_remove(0);
                return made(&services, action, &asked.record, nothing).await;
            }
            Ok(_) => match wanted {
                Wanted::Kind(_) => t!("editor.tools.imports_in_order").into_owned(),
                Wanted::FirstFix => t!("editor.problems.no_fix").into_owned(),
                Wanted::List => t!("editor.tools.no_actions").into_owned(),
            },
            // The editor has actions of its own for each file, only not at this place. Of a file that is opened alone the
            // reason is worth a word.
            Err(error)
                if wanted == Wanted::List
                    && error.code == ErrorCode::LanguagesNoProvider.as_str()
                    && !services.calls.is_alone(&asked.record.path) =>
            {
                t!("editor.tools.no_actions").into_owned()
            }
            Err(error) => {
                let tool = match kind {
                    Some(_) => t!("editor.commands.optimize_imports"),
                    None => t!("editor.tools.actions"),
                };
                failed(&tool, &error.message)
            }
        };
        Found::Note {
            version: Some(version),
            text,
        }
    });
}

/// Asks for the refactorings of the server at the caret or for what is selected (N16); the answer goes to the list Refactor
/// This. Whether there is anybody to ask.
pub(in crate::editor) fn ask_refactorings(editor: &mut Editor, has_ours: bool) -> bool {
    let Some((services, asked)) = asked(editor) else {
        return false;
    };
    let Some(tab) = editor.front() else {
        return false;
    };
    let selected = (tab.edit.anchor, tab.edit.focus);
    let position = |offset| text::position(&tab.snapshot, offset);
    let (start, end) = tab.edit.range();
    let range = Range::new(position(start), position(end));
    let kind = Some(CodeActionKind::Refactoring);
    let Ok(request) = services.calls.code_actions(&asked.record, range, kind) else {
        return false;
    };
    ask(editor, move |_| async move {
        // A server that does not run offers nothing: ours do not need it.
        let mut actions = request.await.unwrap_or_default();
        actions.retain(|action| action.value.kind == CodeActionKind::Refactoring);
        Found::Refactorings(this::Offered {
            record: asked.record,
            selected,
            has_ours,
            actions,
        })
    });
    true
}

/// An action that was chosen in another list: a person sees what it changes and says yes, or it is made at once when they
/// want no previews.
pub(in crate::editor) fn offer_action(
    editor: &mut Editor,
    title: String,
    record: Record,
    action: Answer<CodeAction>,
) {
    if !super::is_on(editor, intentions::PREVIEW) {
        return make_action(editor, record, action);
    }
    let row = action.value.title.clone();
    list_actions(editor, title, record, vec![row], vec![action]);
    editor.touched();
}

/// The action of the whole file with this name, made at once: the contract of the plugins has one kind for all of them but
/// Optimize Imports (docs/decisions/0183).
pub(in crate::editor) fn make_of_the_file(editor: &mut Editor, tool: String, title: &'static str) {
    let Some((services, asked)) = asked(editor) else {
        return;
    };
    let start = Range::at(Position::new(0, 0));
    let kind = Some(CodeActionKind::Source);
    let request = services.calls.code_actions(&asked.record, start, kind);
    ask(editor, move |_| async move {
        let answer = match request {
            Ok(request) => request.await,
            Err(error) => Err(error),
        };
        let text = match answer {
            Ok(actions) => {
                let mut actions = actions.into_iter();
                match actions.find(|action| action.value.title == title) {
                    Some(action) => {
                        let nothing = t!("editor.tools.imports_in_order").into_owned();
                        return made(&services, action, &asked.record, Some(nothing)).await;
                    }
                    None => failed(&tool, &t!("editor.tools.not_of_this_server")),
                }
            }
            Err(error) => failed(&tool, &error.message),
        };
        Found::Note {
            version: Some(asked.record.version),
            text,
        }
    });
}

/// Makes an action. `nothing`: what is said when it changes nothing.
async fn made(
    services: &Services,
    action: Answer<CodeAction>,
    record: &Record,
    nothing: Option<String>,
) -> Found {
    let Answer { provider, value } = action;
    let request = services
        .calls
        .resolve_code_action(&provider, record, &value.data);
    let edits = match request {
        Ok(request) => request.await,
        Err(error) => Err(error),
    };
    if let (Ok(edits), Some(text)) = (&edits, nothing)
        && edits.iter().all(|file| file.edits.is_empty())
    {
        return Found::Note {
            version: Some(record.version),
            text,
        };
    }
    changed(services, edits).await
}

/// Makes the edits of an action, all of them or none.
async fn changed(services: &Services, edits: Result<Vec<DocumentEdits>, ApiError>) -> Found {
    let applied = match edits {
        Ok(edits) => services.shared.documents.apply(edits).await,
        Err(error) => Err(error),
    };
    let text = match applied {
        Ok(()) => return Found::Made,
        Err(error) if error.code == STALE => t!("editor.tools.action_stale").into_owned(),
        Err(error) => failed(&t!("editor.tools.actions"), &error.message),
    };
    Found::Note {
        version: None,
        text,
    }
}

/// Makes an action that a provider gave for a version of the text in front.
pub(in crate::editor) fn make_action(
    editor: &mut Editor,
    record: Record,
    action: Answer<CodeAction>,
) {
    make_entry(editor, record, Entry::Action(action));
}

/// Makes what a row of the list says.
fn make_entry(editor: &mut Editor, record: Record, entry: Entry) {
    let Some(services) = services(editor) else {
        return;
    };
    match entry {
        Entry::Action(action) => ask(editor, move |_| async move {
            made(&services, action, &record, None).await
        }),
        Entry::FixAll(all) => ask(editor, move |_| async move {
            made_for_all(&services, all, &record).await
        }),
        Entry::Edits { edits, .. } => ask(editor, move |_| async move {
            changed(&services, Ok(edits)).await
        }),
        Entry::Create(create) => generate::create::create(editor, create),
        Entry::Refactoring(refactoring) => refactoring.run(editor),
    }
}

/// One fix for all such problems of the file, in one step of undo; what it could not fix is said (N14).
async fn made_for_all(services: &Services, all: FixAll, record: &Record) -> Found {
    let (edits, fixed) = intentions::edits_of_all(&services.calls, record, &all).await;
    let count = all.places.len();
    match changed(services, Ok(edits)).await {
        Found::Made if fixed < count => Found::Note {
            version: None,
            text: t!("editor.problems.fixed", fixed = fixed, count = count).into_owned(),
        },
        found => found,
    }
}

// The list at the caret.

/// Lists actions with words of their own instead of their titles.
pub(in crate::editor) fn list_actions(
    editor: &mut Editor,
    title: String,
    record: Record,
    rows: Vec<String>,
    actions: Vec<Answer<CodeAction>>,
) {
    editor.language.tools.pick = Some(Pick {
        title,
        rows: rows.into_iter().map(|row| (row, None)).collect(),
        selected: 0,
        chosen: Chosen::Actions {
            record,
            entries: actions.into_iter().map(Entry::Action).collect(),
        },
        preview: None,
    });
}

/// The list of Generate.
pub(in crate::editor) fn list_generated(
    editor: &mut Editor,
    title: String,
    rows: Vec<String>,
    items: Vec<generate::Item>,
) {
    editor.language.tools.note = None;
    editor.language.tools.pick = Some(Pick {
        title,
        rows: rows.into_iter().map(|row| (row, None)).collect(),
        selected: 0,
        chosen: Chosen::Generated(items),
        preview: None,
    });
    editor.touched();
}

pub(super) fn move_pick(editor: &mut Editor, step: isize) -> bool {
    let Some(pick) = editor.language.tools.pick.as_mut() else {
        return false;
    };
    let count = pick.rows.len() as isize;
    pick.selected = (pick.selected as isize + step).rem_euclid(count.max(1)) as usize;
    true
}

/// Enter in the list. `false` without one.
pub(super) fn choose(editor: &mut Editor) -> bool {
    let Some(pick) = editor.language.tools.pick.take() else {
        return false;
    };
    match pick.chosen {
        Chosen::Places(places) => {
            if let Some(place) = places.get(pick.selected) {
                jump(editor, place);
            }
        }
        Chosen::Generated(items) => {
            if let Some(item) = items.get(pick.selected) {
                generate::choose(editor, *item);
            }
        }
        Chosen::Tests(mut rows) => {
            editor.language.tools.note = None;
            if pick.selected < rows.len() {
                go_to_test::choose(editor, rows.swap_remove(pick.selected));
            }
        }
        Chosen::Actions {
            record,
            mut entries,
        } => {
            if pick.selected < entries.len() {
                make_entry(editor, record, entries.swap_remove(pick.selected));
            }
        }
    }
    true
}

pub(super) fn press_row(editor: &mut Editor, row: usize) {
    if let Some(pick) = editor.language.tools.pick.as_mut() {
        pick.selected = row;
    }
    choose(editor);
}

/// Escape: what a tool shows goes, and its question. Whether something was shown.
pub(in crate::editor) fn close(editor: &mut Editor) -> bool {
    let tools = &mut editor.language.tools;
    let had = tools.pick.take().is_some() | tools.note.take().is_some();
    tools.asking = None;
    close_rename(editor) || had
}

// Edits.

/// The edits of a provider in a tab, if its text is still the one of `version`. `false`: it is another one, or an input
/// method writes into it.
pub(in crate::editor) fn make_edits(
    editor: &mut Editor,
    id: u64,
    version: u32,
    edits: &[Edit],
) -> bool {
    let Some(link) = &editor.link else {
        return false;
    };
    let (store, told) = (link.store.clone(), link.told.clone());
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    // What was typed since the last frame makes the text another one.
    if let Some(event) = tab.follow(&store) {
        told.document_event(&tab.language, event);
    }
    if tab.version != version || tab.is_composing() {
        return false;
    }
    let mut places = text::Places::new(&tab.snapshot);
    let edits: Vec<(Offsets<usize>, String)> = edits
        .iter()
        .map(|edit| {
            let start = places.offset(edit.range.start);
            let end = places.offset(edit.range.end);
            (start..end.max(start), edit.new_text.clone())
        })
        .collect();
    tab::apply(&mut tab.edit, &edits);
    if let Some(event) = tab.follow(&store) {
        told.document_event(&tab.language, event);
    }
    editor.touched();
    true
}

/// What the task `id` of a tool said, if it is still the one that waits. Whether what is shown changed.
pub(super) fn heard(editor: &mut Editor, id: u64, found: Found) -> bool {
    let tools = &mut editor.language.tools;
    if !tools
        .asking
        .as_ref()
        .is_some_and(|question| question.is(id))
    {
        return false;
    }
    if let Found::Waiting(note) = found {
        tools.note = Some(note);
        return true;
    }
    if let Found::Definitions(found) = found {
        tools.note = None;
        if found.is_last {
            tools.asking = None;
        }
        return crate::editor::code_view::definition::heard(editor, found);
    }
    tools.asking = None;
    let now = editor.front().map(|tab| tab.version);
    let is_current = |version: u32| now == Some(version);
    let tools = &mut editor.language.tools;
    match found {
        Found::Note { version, text } => {
            // The note that it waits goes too when the text is another one.
            tools.note = version.is_none_or(is_current).then_some(text);
        }
        Found::Places {
            version,
            title,
            places,
            rows,
        } => {
            tools.note = None;
            if !is_current(version) {
                return true;
            }
            if let [place] = &places[..] {
                jump(editor, place);
                return true;
            }
            tools.pick = Some(Pick {
                title,
                rows,
                selected: 0,
                chosen: Chosen::Places(places),
                preview: None,
            });
        }
        Found::Tests { version, tests } => {
            tools.note = None;
            if is_current(version)
                && let Some((title, rows, chosen)) = go_to_test::show(editor, tests)
            {
                editor.language.tools.pick = Some(Pick {
                    title,
                    rows,
                    selected: 0,
                    chosen: Chosen::Tests(chosen),
                    preview: None,
                });
            }
        }
        Found::Hierarchy(opened) => {
            tools.note = None;
            super::hierarchy::heard(&mut editor.parts.code_view.hierarchy, opened);
        }
        Found::Written(written) => {
            tools.note = None;
            if is_current(written.version) {
                generate::create::write(editor, written);
            }
        }
        Found::ToChoose(choosing) => {
            tools.note = None;
            if is_current(choosing.version) {
                generate::choose::open(editor, *choosing);
            }
        }
        Found::Refactorings(offered) => {
            tools.note = None;
            if is_current(offered.record.version) {
                this::heard(editor, offered);
            }
        }
        Found::Usages(usages) => {
            tools.note = None;
            if let Some(shared) = editor.link.as_ref().and_then(|link| link.windows.shared()) {
                shared.set_usages(usages);
            }
        }
        Found::Rename {
            version,
            record,
            provider,
            target,
        } => {
            tools.note = None;
            if !is_current(version) {
                return true;
            }
            let Some(content) = editor.front().map(|tab| tab.snapshot.clone()) else {
                return true;
            };
            // The whole name is selected: typing replaces it.
            let mut field = TextEdit::new(target.placeholder.clone());
            field.set_selection(0, field.text.len());
            field.focused = true;
            if let Some(tab) = editor.front.and_then(|id| editor.tab_mut(id)) {
                tab.edit.focused = false;
            }
            editor.language.tools.renaming = Some(Renaming {
                field,
                range: text::offset(&content, target.range.start)
                    ..text::offset(&content, target.range.end),
                provider,
                record,
                position: target.range.start,
            });
        }
        Found::Actions {
            version,
            record,
            range,
            actions,
            created,
            ours,
            all,
        } => {
            tools.note = None;
            if !is_current(version) {
                return true;
            }
            let entries = intentions::entries(editor, actions, created, ours, all, range);
            if entries.is_empty() {
                say(editor, t!("editor.tools.no_actions").into_owned());
                return true;
            }
            let rows = entries.iter().map(|entry| (entry.title(), None)).collect();
            editor.language.tools.pick = Some(Pick {
                title: t!("editor.tools.actions").into_owned(),
                rows,
                selected: 0,
                chosen: Chosen::Actions { record, entries },
                preview: None,
            });
        }
        Found::Made => {
            tools.note = None;
            close_rename(editor);
        }
        Found::Renamed(after) => {
            tools.note = None;
            close_rename(editor);
            rename::after(editor, after);
        }
        Found::Waiting(_) | Found::Definitions(_) => {}
    }
    true
}
