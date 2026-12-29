//! What the editor shows at the caret of the document in front with the help of the providers of languages
//! (docs/decisions/0025, 0033, 0162): the completion list with the documentation of the chosen item (NAV-2), the
//! signature of the call, the hover. The rules are the ones of `main` (`crates/editor/src/language/assist.rs`): every
//! question goes through [`Calls`] and runs on a thread of the core ([`ask`]), no key waits for it (AR-4), the next
//! keystroke drops the question about the text before, and an answer about another version of the text is not used.
//!
//! The list stays while the word is typed and is refined here, without the provider ([`completion`]). Its keys — the
//! arrows, Enter, Tab, Escape — come before the field ([`key`]); everything else is typed as if there were no list.

pub mod ask;
pub mod completion;
pub mod documentation;
pub mod hierarchy;
pub mod link;
pub mod package;
pub mod parameters;
pub mod problems;
pub mod prose;
pub mod sample;
pub mod scenes;
pub mod simple;
#[cfg(test)]
pub(super) mod tests;
pub mod tools;
pub mod view;
pub mod windows;

use std::{ops::Range as Offsets, sync::Arc, time::Duration};

use rune::{Key, KeyEvent, Tx, WakeKey};
use rust_i18n::t;
use webcyclone_core::{
    Answer, Calls, Runtime, SettingsLayer,
    api::{
        code_insight::TabStop,
        documents::Document as Record,
        errors::ApiError,
        languages::{
            CompletionDetails, CompletionList, Feature, HoverText, SignatureHelp, SignatureReason,
            Target,
        },
        positions,
        settings::Settings as _,
        text::{Position, TextEdit},
        values::Value,
    },
};

use self::{
    ask::{Question, Questions},
    completion::{Item, Shown, is_part_of_a_name_in},
};
use super::{
    Editor,
    completion::{
        Put,
        matching::{self, Matching},
        own, parents,
    },
    packages::registry,
    sight, source, templates, text,
};
use crate::{bell::Bell, shell::power, window::State};

/// The setting: whether the list comes by itself while a name or a trigger character is typed.
pub const COMPLETE_WHILE_TYPING: &str = "editor.complete-while-typing";
/// The setting: whether `.`, `(`, `,`, `;` and a space take the chosen item of a list that opened by itself (E41).
pub const ACCEPT_BY_CHARACTERS: &str = "editor.complete-by-characters";
/// The settings of the button under the list (E20): the names in the order of the letters, the documentation beside.
pub const SORT_BY_NAME: &str = "editor.completion-sort-by-name";
pub const SHOW_DOCUMENTATION: &str = "editor.completion-documentation";
/// The setting: whether Save and Save All format the document first (ED-6).
pub const FORMAT_ON_SAVE: &str = "editor.format-on-save";

/// The commands, with the keys, the titles and the condition of `main`: they ask any provider of the language, so they
/// are the editor's.
pub const COMPLETE: &str = "editor.complete";
pub const PARAMETER_INFO: &str = "editor.parameter-info";
pub const QUICK_DOCUMENTATION: &str = "editor.quick-documentation";
pub const GO_TO_DECLARATION: &str = "editor.go-to-declaration";
pub const GO_TO_IMPLEMENTATION: &str = "editor.go-to-implementation";
pub const GO_TO_TYPE_DECLARATION: &str = "editor.go-to-type-declaration";
pub const FIND_USAGES: &str = "editor.find-usages";
pub const SHOW_USAGES: &str = "editor.show-usages";
pub const RENAME: &str = "editor.rename";
pub const SHOW_INTENTIONS: &str = "editor.show-intentions";
pub const OPTIMIZE_IMPORTS: &str = "editor.optimize-imports";
pub const REFORMAT: &str = "editor.reformat";
pub const NEXT_ERROR: &str = "editor.next-error";
pub const PREVIOUS_ERROR: &str = "editor.previous-error";
pub const SHOW_ERROR_DESCRIPTION: &str = "editor.show-error-description";

/// Every command above with the key of its title.
pub const COMMANDS: [(&str, &str); 15] = [
    (COMPLETE, "editor.commands.complete"),
    (PARAMETER_INFO, "editor.commands.parameter_info"),
    (QUICK_DOCUMENTATION, "editor.commands.quick_documentation"),
    (GO_TO_DECLARATION, "editor.commands.go_to_declaration"),
    (GO_TO_IMPLEMENTATION, "editor.commands.go_to_implementation"),
    (
        GO_TO_TYPE_DECLARATION,
        "editor.commands.go_to_type_declaration",
    ),
    (FIND_USAGES, "editor.commands.find_usages"),
    (SHOW_USAGES, "editor.commands.show_usages"),
    (RENAME, "editor.commands.rename"),
    (SHOW_INTENTIONS, "editor.commands.show_intentions"),
    (OPTIMIZE_IMPORTS, "editor.commands.optimize_imports"),
    (REFORMAT, "editor.commands.reformat"),
    (NEXT_ERROR, "editor.commands.next_error"),
    (PREVIOUS_ERROR, "editor.commands.previous_error"),
    (
        SHOW_ERROR_DESCRIPTION,
        "editor.commands.show_error_description",
    ),
];

/// Whether the command is one of [`COMMANDS`].
pub(super) fn is_command(command: &str) -> bool {
    COMMANDS.iter().any(|(id, _)| *id == command)
}

/// Runs a command of the language on the document in front. `false`: not one of [`COMMANDS`], or Show Usages, which has
/// a list of its own (`crate::show_usages`, the part `find`).
pub(super) fn run(editor: &mut Editor, command: &str) -> bool {
    if !is_command(command) {
        return false;
    }
    // What was typed since the last frame is a version first: the question is about it.
    super::follow_the_front(editor);
    editor.language.tools.note = None;
    match command {
        // The keys once more over the list they opened: only what fits by its type.
        COMPLETE if editor.language.is_of_every_type() => ask_matching(editor),
        COMPLETE => ask_completion(editor, None, true),
        PARAMETER_INFO => ask_signature(editor, SignatureReason::Asked),
        QUICK_DOCUMENTATION => ask_hover(editor, None),
        GO_TO_DECLARATION => link::go(editor),
        GO_TO_IMPLEMENTATION => tools::go_to(editor, Target::Implementation),
        GO_TO_TYPE_DECLARATION => tools::go_to(editor, Target::TypeDefinition),
        FIND_USAGES => tools::find_usages(editor),
        // The part `find` does it, after this (`crate::show_usages`).
        SHOW_USAGES => return false,
        RENAME => tools::start_rename(editor),
        // The hint over an unknown name has the same keys (N24).
        SHOW_INTENTIONS if source::imports::take(editor) => {}
        SHOW_INTENTIONS => tools::show_actions(editor),
        OPTIMIZE_IMPORTS => tools::optimize_imports(editor),
        REFORMAT => super::source::reformat_file::reformat(editor),
        NEXT_ERROR => problems::next(editor, true),
        PREVIOUS_ERROR => problems::next(editor, false),
        _ => problems::describe(editor),
    }
    true
}

/// The caret goes to a byte of the text in front, as a move of the person.
fn put_caret(editor: &mut Editor, at: usize) {
    if let Some(tab) = editor.front.and_then(|id| editor.tab_mut(id)) {
        tab.select(at, at);
    }
    editor.language.caret = at;
    editor.touched();
}

/// The person clicked at a byte of the text in front to do something there.
pub(super) fn enter_at(editor: &mut Editor, at: usize) {
    super::take_focus(editor);
    put_caret(editor, at);
}

/// A click that is Go to Declaration or Go to Implementation (docs/decisions/0016, 0033): the caret goes where the pointer
/// is, then the command runs as from its keys.
pub(super) fn go_from(editor: &mut Editor, at: usize, command: &str) -> bool {
    enter_at(editor, at);
    run(editor, command)
}

/// The answers of the providers, as the threads of the core send them.
pub(super) enum Said {
    Completion {
        version: u32,
        word_start: usize,
        is_asked: bool,
        answer: Result<Option<Answer<CompletionList>>, ApiError>,
    },
    Details {
        item: usize,
        version: u32,
        details: Result<CompletionDetails, ApiError>,
    },
    /// The places to fill in of an item.
    Stops {
        item: usize,
        stops: Vec<TabStop>,
    },
    Matching {
        version: u32,
        word_start: usize,
        matching: Matching,
    },
    /// The methods of the parents of the class, for the word that starts at `start`.
    Methods {
        start: usize,
        is_asked: bool,
        items: Vec<Item>,
    },
    /// What the registry has for the string of `package.json` that begins at `start` (R26).
    Registry {
        start: usize,
        found: registry::Found,
    },
    Signature {
        version: u32,
        answer: Result<Option<Answer<SignatureHelp>>, ApiError>,
    },
    Hover {
        version: u32,
        at: usize,
        is_asked: bool,
        answer: Option<HoverText>,
    },
    /// Where what is under the pointer or at the caret leads ([`link`]).
    Link(link::Found),
    Tool(tools::Found),
}

/// What a provider says about a name, over the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hover {
    /// The name, in bytes of the text: the popup is anchored there.
    pub range: Offsets<usize>,
    /// What is wrong there (NAV-5), over the documentation.
    pub problems: Vec<String>,
    pub markdown: String,
    /// The person asked for it with the keys: it stays while the pointer goes elsewhere (N29).
    pub is_asked: bool,
    /// The popup is the value that the program which is debugged has there (`debugger::quick`), not a documentation.
    pub is_a_value: bool,
}

/// What is shown at the caret of the document in front, and the questions on their way.
#[derive(Default)]
pub struct Language {
    questions: Option<Questions<Said>>,
    list: Option<Shown>,
    /// The question in flight and the version it is about.
    asking: Option<(u32, Question)>,
    /// The details of the chosen item: which one, for which version.
    resolving: Option<(usize, u32, Question)>,
    /// The places to fill in of the chosen item: which one.
    asking_stops: Option<(usize, Question)>,
    /// The parents of the class at the caret are read, for the word that starts at the byte (E46).
    reading: Option<(usize, Question)>,
    /// The registry is asked for a string of `package.json`: it outlives the list, whose items may be other ones (R26).
    asking_registry: Option<Question>,
    /// What to say if the list has nothing to show, once it is known.
    if_nothing: Option<String>,
    signature: Option<SignatureHelp>,
    /// What the popup of the documentation keeps ([`documentation`]).
    documentation: documentation::Documentation,
    /// The overload the person chose, and what waits ([`parameters`]).
    parameters: parameters::Parameters,
    asking_signature: Option<(u32, Question)>,
    /// The version with the parentheses that the list put and nothing in them yet: without parameters the caret leaves
    /// them (E21).
    called: Option<u32>,
    hover: Option<Hover>,
    asking_hover: Option<Question>,
    /// The byte under the pointer, asked about when the pointer has rested there until the time.
    rests: Option<(usize, f64)>,
    /// When the hover closes: the pointer left the name and is not on the popup.
    leaves: Option<f64>,
    /// The pointer is on the popup: what the text says of the pointer does not count.
    on_the_hover: bool,
    /// The name under the pointer while Cmd is held ([`link`]).
    pub link: link::Link,
    /// What the tools show and ask (`tools`).
    pub tools: tools::Tools,
    /// What is wrong in the text in front (`problems`).
    pub problems: problems::Problems,
    /// How many times they were taken from the store: another number, other problems.
    pub marks: u64,
    /// Where the caret was: a move of it moves the signature and refines the list.
    caret: usize,
}

impl Language {
    pub(super) fn new(runtime: Arc<dyn Runtime>, bell: &Bell) -> Self {
        Self {
            questions: Some(Questions::new(runtime, bell)),
            ..Self::default()
        }
    }

    pub(super) fn answers(&self) -> Vec<(u64, Said)> {
        self.questions
            .as_ref()
            .map_or_else(Vec::new, Questions::drain)
    }

    /// The hint of what is wrong at a place, as the pointer that rests there shows it.
    #[cfg(test)]
    pub(in crate::editor) fn show_hover(&mut self, range: Offsets<usize>, problems: Vec<String>) {
        self.hover = Some(Hover {
            range,
            problems,
            markdown: String::new(),
            is_asked: false,
            is_a_value: false,
        });
    }

    /// The value of a name of the program that is debugged has the place of its documentation (R10, R11).
    pub(in crate::editor) fn show_a_value(&mut self, range: Offsets<usize>, is_asked: bool) {
        self.close_hover();
        self.hover = Some(Hover {
            range,
            problems: Vec::new(),
            markdown: String::new(),
            is_asked,
            is_a_value: true,
        });
    }

    pub(in crate::editor) fn has_a_value(&self) -> bool {
        self.hover.as_ref().is_some_and(|hover| hover.is_a_value)
    }

    pub fn hover(&self) -> Option<&Hover> {
        self.hover.as_ref()
    }

    pub fn signature_help(&self) -> Option<&SignatureHelp> {
        self.signature.as_ref()
    }

    /// Whether anything is shown at the caret.
    pub fn is_shown(&self) -> bool {
        self.list.is_some()
            || self.signature.is_some()
            || self.hover.is_some()
            || self.tools.pick().is_some()
            || self.tools.note().is_some()
            || self.tools.renaming().is_some()
    }

    /// Whether a question is on its way: a test waits for its end.
    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
            || self.resolving.is_some()
            || self.asking_stops.is_some()
            || self.reading.is_some()
            || self.asking_registry.is_some()
            || self.asking_signature.is_some()
            || self.asking_hover.is_some()
            || self.link.is_asking()
            || self.tools.is_asking()
    }

    /// The labels of the items shown, in order; empty when the list is closed.
    pub fn completion_labels(&self) -> Vec<String> {
        let shown = self.list.iter().flat_map(|list| {
            let visible = list.visible.iter();
            visible.map(|index| list.items[*index].item.label.clone())
        });
        shown.collect()
    }

    /// Whether the list is the one that Basic Completion opened, with names of every type.
    fn is_of_every_type(&self) -> bool {
        let list = self.list.as_ref();
        list.is_some_and(|list| list.is_asked && !list.is_of_templates && !list.is_of_a_type)
    }

    pub fn chosen_label(&self) -> Option<String> {
        Some(self.list.as_ref()?.chosen()?.item.label.clone())
    }

    /// The chosen item of the list, by its place among the ones of the provider.
    pub(in crate::editor) fn chosen_row(&self) -> Option<usize> {
        self.list.as_ref()?.chosen_index()
    }

    /// What the provider said about the chosen item: the import that comes with it, its documentation.
    pub fn chosen_details(&self) -> Option<&CompletionDetails> {
        let chosen = self.list.as_ref()?.chosen()?;
        chosen.details.as_ref().map(|(_, details)| details)
    }

    /// The label of the signature shown and the part of it that is the active parameter, in bytes.
    pub fn signature(&self) -> Option<(String, Option<Offsets<usize>>)> {
        let help = self.signature.as_ref()?;
        let signature = help.signatures.get(help.active_signature as usize)?;
        let active = help
            .active_parameter
            .and_then(|active| signature.parameters.get(active as usize));
        let span = active.map(|parameter| {
            let offset = |unit| positions::offset(&signature.label, Position::new(0, unit));
            offset(parameter.label.start)..offset(parameter.label.end)
        });
        Some((signature.label.clone(), span))
    }

    /// Everything at the caret goes, with the questions: another document is in front, or Escape. Whether something was
    /// shown.
    pub(super) fn close(&mut self) -> bool {
        let shown = self.list.take().is_some()
            | self.signature.take().is_some()
            | self.close_hover()
            | self.forget_the_registry();
        self.asking = None;
        self.resolving = None;
        self.asking_stops = None;
        self.reading = None;
        self.asking_signature = None;
        self.link.forget();
        shown
    }

    /// Nobody waits for the registry any more: the word that it is asked goes with the question. Whether it was shown.
    fn forget_the_registry(&mut self) -> bool {
        self.if_nothing = None;
        let asking = t!("editor.packages.asking");
        // Another tool may have said something since.
        self.asking_registry.take().is_some()
            && self.tools.note.take_if(|note| *note == asking).is_some()
    }

    /// The program moved the caret: it is not a move of the person.
    pub(super) fn caret_is_at(&mut self, caret: usize) {
        self.caret = caret;
    }

    fn close_list(&mut self) {
        self.list = None;
        self.asking = None;
        self.resolving = None;
        self.asking_stops = None;
        self.reading = None;
    }

    pub(in crate::editor) fn close_hover(&mut self) -> bool {
        self.asking_hover = None;
        self.rests = None;
        self.leaves = None;
        self.on_the_hover = false;
        self.documentation.forget();
        self.hover.take().is_some()
    }
}

/// The document in front as the questions name it.
struct Here {
    record: Record,
    text: Arc<str>,
    caret: usize,
    /// One caret, or several with nothing selected: the list is of the main one, and what is chosen goes in at each
    /// (E42, docs/decisions/0179).
    has_a_list: bool,
    has_more_carets: bool,
    calls: Calls,
}

impl Here {
    fn position(&self) -> Position {
        text::position(&self.text, self.caret)
    }
}

fn here(editor: &Editor) -> Option<Here> {
    let calls = editor.link.as_ref()?.calls.clone();
    let tab = editor.front()?;
    let caret = tab.snapshot.floor_char_boundary(tab.edit.focus);
    Some(Here {
        record: tab.record(),
        text: tab.snapshot.clone(),
        caret,
        has_a_list: !tab.edit.has_extra_carets() || !tab.edit.has_any_selection(),
        has_more_carets: tab.edit.has_extra_carets(),
        calls,
    })
}

/// What one insertion at the caret typed, from the edit that made the version: nothing when text went or several places
/// changed. `near`: a place of the text whose line is known (see [`text::line_near`]).
pub(super) fn typed(
    edits: Option<&[TextEdit]>,
    content: &str,
    caret: usize,
    near: (usize, usize),
) -> Option<String> {
    let [edit] = edits? else {
        return None;
    };
    let length = edit.new_text.len();
    if edit.range.start != edit.range.end || length == 0 {
        return None;
    }
    let start = text::offset_near(content, edit.range.start, near);
    if (start + 1..=start + length).contains(&caret) {
        // The caret may be inside: the editor closes a bracket itself, `(` becomes `()`.
        return Some(content[start..caret].to_owned());
    }
    // The comparison of the versions finds an insertion among the same characters after all of them (`a|a` with an `a`
    // typed): the same text goes when the characters before the caret go.
    let typed = caret.checked_sub(length)?;
    let is_the_same = typed < start
        && content.is_char_boundary(typed)
        && content.as_bytes().get(typed..start) == content.as_bytes().get(caret..start + length);
    is_the_same.then(|| content[typed..caret].to_owned())
}

/// The text of the document in front is another one: the questions about the one before are dropped, the list is refined
/// or asked for, the signature follows.
pub(super) fn text_changed(editor: &mut Editor, typed: Option<&str>) {
    let Some(here) = here(editor) else {
        editor.language.close();
        return;
    };
    editor.language.close_hover();
    editor.language.link.forget();
    editor.language.if_nothing = None;
    editor.language.tools.text_changed();
    problems::mark(editor);
    editor.language.caret = here.caret;
    let language = &here.record.language;
    let completion_triggers = here.calls.triggers(language, Feature::Completion);
    let signature_triggers = here.calls.triggers(language, Feature::Signatures);
    let last = typed
        .and_then(|typed| typed.chars().last())
        .map(String::from);
    let is_of_a_name = |sign: char| is_part_of_a_name_in(language, sign);
    let goes_on = typed.is_some_and(|typed| typed.chars().all(is_of_a_name));

    // The list.
    if editor.language.list.is_some() {
        if !refine(editor, &here) {
            editor.language.close_list();
        } else if editor
            .language
            .list
            .as_ref()
            .is_some_and(|list| list.incomplete)
        {
            let is_asked = editor.language.list.as_ref();
            let is_asked = is_asked.is_some_and(|list| list.is_asked);
            ask_completion(editor, None, is_asked);
        } else {
            drop_old_question(editor, &here);
        }
    }
    if editor.language.list.is_none() {
        let by_itself = completes_while_typing(editor);
        let trigger = last
            .clone()
            .filter(|last| completion_triggers.contains(last));
        if by_itself && (trigger.is_some() || goes_on) {
            ask_completion(editor, trigger, false);
        } else {
            drop_old_question(editor, &here);
        }
    }

    // The signature.
    let trigger = last.filter(|last| signature_triggers.contains(last));
    let asks_of_another_text = editor
        .language
        .asking_signature
        .as_ref()
        .is_some_and(|(asked, _)| *asked != here.record.version);
    match trigger {
        Some(trigger) => ask_signature(editor, SignatureReason::Typed(trigger)),
        // Shown, or about to be: the answer about the text before would be dropped.
        None if editor.language.signature.is_some() || asks_of_another_text => {
            ask_signature(editor, SignatureReason::Moved);
        }
        None => {}
    }
}

/// The caret moved without an edit: the list is for another place, the signature may be another.
pub(super) fn caret_moved(editor: &mut Editor) {
    let Some(here) = here(editor) else {
        return;
    };
    if here.caret == editor.language.caret {
        return;
    }
    editor.language.caret = here.caret;
    editor.language.close_hover();
    if editor.language.list.is_some() && !refine(editor, &here) {
        editor.language.close_list();
    }
    if editor.language.signature.is_some() {
        ask_signature(editor, SignatureReason::Moved);
    }
}

fn completes_while_typing(editor: &Editor) -> bool {
    is_on(editor, COMPLETE_WHILE_TYPING) && !is_on(editor, power::SETTING)
}

/// Whether a setting of the editor that is yes or no is on.
pub(in crate::editor) fn is_on(editor: &Editor, setting: &str) -> bool {
    let link = editor.link.as_ref();
    let value = link.map(|link| link.settings.get(setting.into()));
    matches!(value, Some(Ok(Value::Boolean(true))))
}

/// The button under the list opens the menu of its options, or closes it.
fn toggle_options(editor: &mut Editor) {
    if let Some(list) = editor.language.list.as_mut() {
        list.options = !list.options;
    }
}

/// A press in the menu of the options: the setting of the person is the other one, the list follows at once.
fn toggle_option(s: &mut State, setting: &'static str) {
    let is_on = !is_on(&s.editor, setting);
    if let Some(list) = s.editor.language.list.as_mut() {
        list.options = false;
        if setting == SORT_BY_NAME {
            list.by_name = is_on;
            let query = list.query.clone();
            list.refine(&query);
        }
    }
    let Some(project) = &s.project else {
        return;
    };
    let messages = project.messages.clone();
    match project
        .settings
        .set(SettingsLayer::User, setting, Value::Boolean(is_on))
    {
        Ok(call) => project.runtime.spawn(Box::pin(async move {
            if let Err(error) = call.await {
                messages.command_failed(error);
            }
        })),
        Err(error) => messages.command_failed(error),
    }
}

/// The answer to a question about a text that is gone is of no use: the question is cancelled.
fn drop_old_question(editor: &mut Editor, here: &Here) {
    let asking = &mut editor.language.asking;
    if asking
        .as_ref()
        .is_some_and(|(asked, _)| *asked != here.record.version)
    {
        *asking = None;
    }
}

/// Asks for the list at the caret, `is_asked` by the command. The answer replaces the list if the text is still the one
/// asked about.
pub(super) fn ask_completion(editor: &mut Editor, trigger: Option<String>, is_asked: bool) {
    let Some(here) = here(editor).filter(|here| here.has_a_list) else {
        return;
    };
    let (version, position) = (here.record.version, here.position());
    let word_start = word_start(&here.text, here.caret);
    let request = here.calls.complete(&here.record, position, trigger);
    let (Ok(request), Some(questions)) = (request, editor.language.questions.as_mut()) else {
        editor.language.asking = None;
        // No provider for the language: the templates are the whole list.
        let mut list = Shown::of(String::new(), version, word_start, Vec::new());
        list.is_asked = is_asked;
        show(editor, &here, list);
        return;
    };
    let question = questions.ask(|_| async move {
        Said::Completion {
            version,
            word_start,
            is_asked,
            answer: request.await,
        }
    });
    editor.language.asking = Some((version, question));
}

/// The list at the caret, asked for by the person, and what the registry says for it, which comes later (R26). `start`: where
/// the string begins that it is about.
pub(super) fn complete_with(
    editor: &mut Editor,
    start: usize,
    found: impl Future<Output = registry::Found> + Send + 'static,
) {
    editor.language.forget_the_registry();
    ask_completion(editor, None, true);
    let Some(questions) = editor.language.questions.as_mut() else {
        return;
    };
    let question = questions.ask(|_| async move {
        let found = found.await;
        Said::Registry { start, found }
    });
    editor.language.asking_registry = Some(question);
    tools::say(editor, t!("editor.packages.asking").into_owned());
}

/// Says that there is nothing, if the list has nothing to show and nobody is asked any more.
fn say_if_nothing(editor: &mut Editor) {
    let language = &mut editor.language;
    if language.asking.is_none()
        && let Some(note) = language.if_nothing.take()
        && language.list.is_none()
    {
        language.tools.note = Some(note);
    }
}

/// Shows a list with the items of the program for its place among the ones of the provider. Whether what is shown changed.
fn show(editor: &mut Editor, here: &Here, mut list: Shown) -> bool {
    let last = editor.language.list.take();
    // The provider has nothing for the string: what the registry said for it stays.
    if let Some(last) = last.as_ref().filter(|last| last.has_packages())
        && list.items.is_empty()
    {
        list.start = last.start;
    }
    let (start, is_asked) = (list.start, list.is_asked);
    let mut own = own::items(editor, start);
    // A variable of the environment that the types declare is there already.
    own.retain(|own| {
        let is_known = || {
            list.items
                .iter()
                .any(|item| item.item.label == own.item.label)
        };
        !own.is_a_name() || !is_known()
    });
    list.items.extend(own);
    // A list that came in parts: the methods of the parents are known, and the packages of the registry.
    let had = last.is_some();
    let last = last.filter(|last| last.start == start).into_iter();
    let known = last.flat_map(|last| last.items);
    let known = known.filter(|item| item.is_a_method() || item.is_a_package());
    let known: Vec<Item> = known.collect();
    let is_known = !known.is_empty();
    list.take(known);
    let is_shown = show_as_it_is(editor, here, list);
    if !is_known {
        read_the_parents(editor, start, is_asked);
    }
    had || is_shown
}

/// Asks for the methods of the parents of the class, when the word is the name of a member (E46).
fn read_the_parents(editor: &mut Editor, start: usize, is_asked: bool) {
    let reading = editor.language.reading.as_ref();
    if reading.is_some_and(|(of, _)| *of == start) {
        return;
    }
    let asked = parents::at(editor, start);
    let (Some(asked), Some(questions)) = (asked, editor.language.questions.as_mut()) else {
        editor.language.reading = None;
        return;
    };
    let question = questions.ask(|_| async move {
        Said::Methods {
            start,
            is_asked,
            items: asked.methods().await,
        }
    });
    editor.language.reading = Some((start, question));
}

/// The methods of the parents are known, or what the registry has: they come into the list, or make one. Whether what is
/// shown changed.
fn show_more(
    editor: &mut Editor,
    here: &Here,
    start: usize,
    is_asked: bool,
    more: Vec<Item>,
) -> bool {
    if more.is_empty() {
        return false;
    }
    let mut list = match editor.language.list.take() {
        Some(list) if list.start == start => list,
        Some(other) => {
            editor.language.list = Some(other);
            return false;
        }
        None => {
            let version = here.record.version;
            let mut list = Shown::of(String::new(), version, start, Vec::new());
            list.is_asked = is_asked;
            list
        }
    };
    let chosen = list.chosen().filter(|_| list.is_moved);
    let chosen = chosen.map(|item| item.item.label.clone());
    editor.language.resolving = None;
    editor.language.asking_stops = None;
    list.take(more);
    let is_shown = show_as_it_is(editor, here, list);
    if let (Some(label), Some(list)) = (chosen, editor.language.list.as_mut()) {
        list.choose(&label);
        resolve_chosen(editor, here);
    }
    is_shown
}

fn show_as_it_is(editor: &mut Editor, here: &Here, mut list: Shown) -> bool {
    let had = editor.language.list.is_some();
    list.by_name = is_on(editor, SORT_BY_NAME);
    editor.language.list = Some(list);
    // Refined for the word before the caret; the chosen item is asked about.
    let stays = refine(editor, here);
    if !stays {
        editor.language.close_list();
    }
    had || stays
}

/// The list of the live templates that a command asked for (E48): for the word before the caret, or, with `around`, for
/// what the templates go around.
pub(super) fn show_templates(editor: &mut Editor, items: Vec<Item>, around: bool) {
    let Some(here) = here(editor).filter(|here| here.has_a_list) else {
        return;
    };
    editor.language.close();
    let start = match around {
        true => here.caret,
        false => word_start(&here.text, here.caret),
    };
    let mut list = Shown::of(String::new(), here.record.version, start, items);
    list.is_asked = true;
    list.is_of_templates = true;
    if !show_as_it_is(editor, &here, list) {
        let none = t!("editor.completion.no_templates");
        editor.language.tools.note = Some(none.into_owned());
    }
}

/// Type-Matching Completion (E44): the names whose type is the one the place expects.
pub(super) fn ask_matching(editor: &mut Editor) {
    let Some(here) = here(editor).filter(|here| here.has_a_list) else {
        return;
    };
    let version = here.record.version;
    let word_start = word_start(&here.text, here.caret);
    let shared = editor.link.as_ref().and_then(|link| link.windows.shared());
    let asked = matching::Asked {
        documents: shared.map(|shared| shared.documents.clone()),
        start: word_start,
        caret: here.caret,
        text: here.text,
        record: here.record,
        calls: here.calls,
    };
    let Some(questions) = editor.language.questions.as_mut() else {
        return;
    };
    let question = questions.ask(|_| async move {
        Said::Matching {
            version,
            word_start,
            matching: asked.matching().await,
        }
    });
    editor.language.asking = Some((version, question));
}

/// Refines the list for the text between its start and the caret. `false` when it has to close.
fn refine(editor: &mut Editor, here: &Here) -> bool {
    let Some(list) = editor.language.list.as_mut() else {
        return false;
    };
    // What is typed at the carets before this one moves the start of the name.
    if here.has_more_carets {
        list.start = word_start_in(&here.record.language, &here.text, here.caret);
    }
    // What a template goes around is a range of the text as it was.
    let is_old = list.is_around() && list.version != here.record.version;
    if here.caret < list.start || !here.has_a_list || is_old {
        return false;
    }
    let query = &here.text[list.start..here.caret];
    let is_of_a_name = |sign: char| is_part_of_a_name_in(&here.record.language, sign);
    if !query.chars().all(is_of_a_name) {
        return false;
    }
    let stays = list.refine(query);
    if stays {
        resolve_chosen(editor, here);
    }
    stays
}

/// Asks for the places to fill in of the chosen item (E21), apart from its details: a provider has them at once.
fn ask_the_stops(editor: &mut Editor, here: &Here) {
    let language = &mut editor.language;
    let chosen = language
        .list
        .as_ref()
        .and_then(|list| Some((list, list.chosen_index()?)));
    let Some((list, index)) = chosen else {
        return;
    };
    let item = &list.items[index];
    let asks = language.asking_stops.as_ref();
    if item.own.is_some()
        || item.stops.is_some()
        || asks.is_some_and(|(asked, _)| *asked == index)
        || !here
            .calls
            .has_feature(&here.record.language, Feature::CompletionStops)
    {
        return;
    }
    let request = here
        .calls
        .tab_stops(&list.provider, &here.record, &item.item.data);
    let (Ok(request), Some(questions)) = (request, language.questions.as_mut()) else {
        return;
    };
    let question = questions.ask(|_| async move {
        Said::Stops {
            item: index,
            stops: request.await.unwrap_or_default(),
        }
    });
    language.asking_stops = Some((index, question));
}

/// Asks for the details of the chosen item: its documentation and the imports it adds. One question at a time; another
/// item cancels it.
fn resolve_chosen(editor: &mut Editor, here: &Here) {
    ask_the_stops(editor, here);
    let language = &mut editor.language;
    let version = here.record.version;
    let Some((list, index)) = language
        .list
        .as_ref()
        .and_then(|list| Some((list, list.chosen_index()?)))
    else {
        return;
    };
    let item = &list.items[index];
    if item.own.is_some() {
        return; // the provider does not know it
    }
    let has = item
        .details
        .as_ref()
        .is_some_and(|(about, _)| *about == version);
    let asks = language
        .resolving
        .as_ref()
        .is_some_and(|(asked, about, _)| *asked == index && *about == version);
    if has || asks {
        return;
    }
    let request = here
        .calls
        .resolve_completion(&list.provider, &here.record, &item.item.data);
    let (Ok(request), Some(questions)) = (request, language.questions.as_mut()) else {
        return;
    };
    let question = questions.ask(|_| async move {
        Said::Details {
            item: index,
            version,
            details: request.await,
        }
    });
    language.resolving = Some((index, version, question));
}

pub(super) fn ask_signature(editor: &mut Editor, reason: SignatureReason) {
    let Some(here) = here(editor) else {
        return;
    };
    let Some(runtime) = editor.link.as_ref().map(|link| link.runtime.clone()) else {
        return;
    };
    let Some(wait) = parameters::wait(editor, &reason, runtime.now()) else {
        return;
    };
    let version = here.record.version;
    let request = here.calls.signatures(&here.record, here.position(), reason);
    let (Ok(request), Some(questions)) = (request, editor.language.questions.as_mut()) else {
        return;
    };
    let question = questions.ask(|_| async move {
        if !wait.is_zero() {
            runtime.timer(wait).await;
        }
        Said::Signature {
            version,
            answer: request.await,
        }
    });
    editor.language.asking_signature = Some((version, question));
}

/// What the provider says about the name at `at`: at the caret from the keyboard, under the pointer after it rested.
pub(in crate::editor) fn ask_hover(editor: &mut Editor, at: Option<usize>) {
    let Some(here) = here(editor) else {
        return;
    };
    let is_asked = at.is_none();
    let at = here
        .text
        .floor_char_boundary(at.unwrap_or(here.caret).min(here.text.len()));
    let version = here.record.version;
    let package = package::at(editor, &here, at);
    let request = here
        .calls
        .hover(&here.record, text::position(&here.text, at))
        .ok();
    if request.is_none() && package.is_none() {
        return;
    }
    let Some(questions) = editor.language.questions.as_mut() else {
        return;
    };
    let question = questions.ask(|_| async move {
        // What a package says of itself is more than the language says of its name.
        let mut answer = package.and_then(package::Package::read);
        if answer.is_none()
            && let Some(request) = request
        {
            answer = request.await.ok().flatten().map(|answer| answer.value);
        }
        Said::Hover {
            version,
            at,
            is_asked,
            answer,
        }
    });
    editor.language.asking_hover = Some(question);
}

/// How long the hover stays when the pointer left the name: the way to the popup.
const LEAVES: f64 = 0.3;
const REST_WAKE: WakeKey = WakeKey::new(0x5331_0001);
const LEAVE_WAKE: WakeKey = WakeKey::new(0x5331_0002);

/// The pointer is over another byte of the text, or over none.
pub(super) fn pointer_at(editor: &mut Editor, at: Option<usize>, tx: &mut Tx) {
    link::pointer_at(editor, at);
    let rests = documentation::delay(editor);
    let language = &mut editor.language;
    let is_asked = language.hover.as_ref().is_some_and(|hover| hover.is_asked);
    if language.on_the_hover || is_asked || language.documentation.is_resized() {
        return;
    }
    let on_the_name = at.is_some_and(|at| {
        let hover = language.hover.as_ref();
        hover.is_some_and(|hover| hover.range.contains(&at))
    });
    if on_the_name {
        language.leaves = None;
        language.rests = None;
        return;
    }
    language.rests = at.map(|at| (at, tx.clock() + rests.as_secs_f64()));
    if language.rests.is_some() {
        tx.wake_after_key(REST_WAKE, rests);
    }
    if language.hover.is_some() && language.leaves.is_none() {
        language.leaves = Some(tx.clock() + LEAVES);
        tx.wake_after_key(LEAVE_WAKE, Duration::from_secs_f64(LEAVES));
    }
}

/// The pointer came to the popup of the hover, or left it.
pub(in crate::editor) fn over_the_hover(editor: &mut Editor, over: bool, tx: &mut Tx) {
    let has_a_menu = editor.parts.code_view.menu.is_some();
    let language = &mut editor.language;
    language.on_the_hover = over;
    language.rests = None;
    // The menu of the documentation is beside it, and the pointer goes before an edge it drags.
    let is_asked = language.hover.as_ref().is_some_and(|hover| hover.is_asked);
    let stays = over || is_asked || has_a_menu || language.documentation.is_resized();
    language.leaves = (!stays).then(|| tx.clock() + LEAVES);
    if !stays {
        tx.wake_after_key(LEAVE_WAKE, Duration::from_secs_f64(LEAVES));
    }
}

/// What the time does: the pointer rested on a name, or was away from it for long enough. Whether the hover went.
pub(super) fn tick(editor: &mut Editor, now: f64) -> bool {
    // A frame may come a hair before the time it was asked for.
    let is_due = |due: f64| now + 1e-6 >= due;
    if let Some((at, due)) = editor.language.rests
        && is_due(due)
    {
        editor.language.rests = None;
        // What the name leads to is shown there while the key is held.
        if editor.language.link.is_held() {
            return false;
        }
        // A program that stands says what the name is now, and asks for the documentation when it does not know.
        let has_a_value = editor.parts.debugger.points_at(at);
        if !has_a_value && is_on(editor, documentation::ON_MOUSE_MOVE) {
            ask_hover(editor, Some(at));
        }
        // What is wrong there is known already: it does not wait for the provider.
        let problems = editor.language.problems.at(at);
        if let Some(range) = editor.language.problems.place_at(at) {
            editor.language.hover = Some(Hover {
                range,
                problems,
                markdown: String::new(),
                is_asked: false,
                is_a_value: false,
            });
            return true;
        }
    }
    if editor.language.leaves.is_some_and(is_due) {
        editor.language.leaves = None;
        editor.language.documentation.forget();
        return editor.language.hover.take().is_some();
    }
    false
}

/// The answer to the question `id`, if it is still the one that waits and the text is the one it is about. Whether what
/// is shown changed.
pub(super) fn heard(editor: &mut Editor, id: u64, said: Said) -> bool {
    let said = match said {
        Said::Tool(found) => return tools::heard(editor, id, found),
        Said::Link(found) => return link::heard(editor, id, found),
        said => said,
    };
    let Some(here) = here(editor) else {
        return false;
    };
    let now = here.record.version;
    let waits = |question: Option<&Question>| question.is_some_and(|question| question.is(id));
    let language = &mut editor.language;
    match said {
        Said::Completion {
            version,
            word_start,
            is_asked,
            answer,
        } => {
            if !waits(language.asking.as_ref().map(|(_, question)| question)) {
                return false;
            }
            language.asking = None;
            if version != now {
                return false; // the text is another one: a newer question is on its way
            }
            let offsets = |range: webcyclone_core::api::text::Range| {
                text::offset(&here.text, range.start)..text::offset(&here.text, range.end)
            };
            let mut list = match answer {
                Ok(Some(answer)) => {
                    Shown::new(answer.provider, version, word_start, answer.value, offsets)
                }
                // The provider has nothing: the templates may have.
                _ => Shown::of(String::new(), version, word_start, Vec::new()),
            };
            list.is_asked = is_asked;
            list.caret = Some(here.caret);
            // The rest of a list that came in parts: the person is in it still.
            let last = language.list.as_ref();
            list.is_moved = last.is_some_and(|last| last.start == list.start && last.is_moved);
            let is_changed = show(editor, &here, list);
            say_if_nothing(editor);
            is_changed
        }
        Said::Details {
            item,
            version,
            details,
        } => {
            if !waits(language.resolving.as_ref().map(|(_, _, question)| question)) {
                return false;
            }
            language.resolving = None;
            let item = language
                .list
                .as_mut()
                .and_then(|list| list.items.get_mut(item));
            match (item, details) {
                (Some(item), Ok(details)) => {
                    item.details = Some((version, details));
                    true
                }
                _ => false,
            }
        }
        Said::Stops { item, stops } => {
            if !waits(language.asking_stops.as_ref().map(|(_, question)| question)) {
                return false;
            }
            language.asking_stops = None;
            let items = language.list.as_mut().map(|list| &mut list.items);
            if let Some(item) = items.and_then(|items| items.get_mut(item)) {
                item.stops = Some(stops);
            }
            false
        }
        Said::Matching {
            version,
            word_start,
            matching,
        } => {
            if !waits(language.asking.as_ref().map(|(_, question)| question)) {
                return false;
            }
            language.asking = None;
            if version != now {
                return false;
            }
            language.close_list();
            let is_shown = matching.answer.is_some_and(|answer| {
                let offsets = |range: webcyclone_core::api::text::Range| {
                    text::offset(&here.text, range.start)..text::offset(&here.text, range.end)
                };
                let (provider, items) = (answer.provider, answer.value);
                let mut list = Shown::new(provider, version, word_start, items, offsets);
                list.is_asked = true;
                list.is_of_a_type = true;
                show_as_it_is(editor, &here, list)
            });
            if !is_shown {
                let note = match matching.expected {
                    Some(expected) => t!("editor.completion.nothing_of_the_type", name = expected),
                    None => t!("editor.completion.no_type_here"),
                };
                editor.language.tools.note = Some(note.into_owned());
            }
            true
        }
        Said::Methods {
            start,
            is_asked,
            items,
        } => {
            if !waits(language.reading.as_ref().map(|(_, question)| question)) {
                return false;
            }
            language.reading = None;
            show_more(editor, &here, start, is_asked, items)
        }
        Said::Registry { start, found } => {
            if !waits(language.asking_registry.as_ref()) {
                return false;
            }
            language.forget_the_registry();
            // The person typed on in the string, or left it.
            if registry::start_at(&here.text, here.caret) == Some(start) {
                show_more(editor, &here, start, true, found.items);
                match found.has_failed {
                    true => tools::say(editor, found.note),
                    false => editor.language.if_nothing = Some(found.note),
                }
                say_if_nothing(editor);
            }
            true
        }
        Said::Signature { version, answer } => {
            if !waits(
                language
                    .asking_signature
                    .as_ref()
                    .map(|(_, question)| question),
            ) {
                return false;
            }
            language.asking_signature = None;
            if version != now {
                return false;
            }
            let mut help = answer.ok().flatten().map(|answer| answer.value);
            parameters::keep_the_choice(language, &mut help);
            let takes_nothing = help.as_ref().is_some_and(|help| {
                let mut signatures = help.signatures.iter();
                signatures.all(|signature| signature.parameters.is_empty())
            });
            if language.called.take() == Some(now)
                && takes_nothing
                && let Some(id) = editor.front
                && super::completion::leave_the_empty_call(editor, id)
            {
                editor.language.signature = None;
                return true;
            }
            let language = &mut editor.language;
            let changed = language.signature != help;
            language.signature = help;
            changed
        }
        Said::Hover {
            version,
            at,
            is_asked,
            answer,
        } => {
            if !waits(language.asking_hover.as_ref()) {
                return false;
            }
            language.asking_hover = None;
            let Some(answer) = answer else {
                return false;
            };
            if version != now {
                return false;
            }
            let range = match answer.range {
                Some(range) => {
                    text::offset(&here.text, range.start)..text::offset(&here.text, range.end)
                }
                None => word_start(&here.text, at)..word_end(&here.text, at),
            };
            language.hover = Some(Hover {
                range,
                problems: language.problems.at(at),
                markdown: answer.contents,
                is_asked,
                is_a_value: false,
            });
            true
        }
        Said::Tool(_) | Said::Link(_) => false,
    }
}

/// A key of the document in front, before its field: what is shown at the caret takes the arrows, Enter, Tab and Escape.
/// Whether it was taken.
pub(super) fn key(editor: &mut Editor, event: &KeyEvent) -> bool {
    // A template whose name is typed whole goes in, unless the person asked for the list or chose in it (E47, E48).
    let list = editor.language.list.as_ref();
    let is_theirs = list.is_some_and(|list| list.is_asked || list.is_moved);
    if !is_theirs
        && editor.language.tools.pick().is_none()
        && super::completion::expand_typed(editor, event)
    {
        return true;
    }
    let mods = event.mods;
    if let Key::Text(typed) = &event.key
        && !(mods.ctrl || mods.cmd)
        // Alt+Space is Quick Definition, also of the chosen item (N4).
        && !(mods.alt && typed == " ")
    {
        return accept_by(editor, typed);
    }
    let plain = !(mods.shift || mods.ctrl || mods.alt || mods.cmd);
    if !plain {
        let is_alt = mods.alt && !(mods.shift || mods.ctrl || mods.cmd);
        let turns = is_alt && matches!(event.key, Key::Up | Key::Down);
        return turns && parameters::turn(&mut editor.language, event.key == Key::Down);
    }
    match event.key {
        Key::Escape => {
            // The menu of the options is over the list: it goes first.
            if let Some(list) = editor.language.list.as_mut().filter(|list| list.options) {
                list.options = false;
                return true;
            }
            // So does the code of the chosen item, which is beside it.
            if super::code_view::definition::close_of_a_row(editor) {
                return true;
            }
            editor.language.close() | tools::close(editor)
        }
        Key::Function(4) => documentation::edit_source(editor),
        Key::Up if tools::move_pick(editor, -1) => true,
        Key::Down if tools::move_pick(editor, 1) => true,
        Key::Up | Key::Down if editor.language.list.is_some() => {
            let step = if event.key == Key::Up { -1 } else { 1 };
            if let Some(list) = editor.language.list.as_mut() {
                list.move_by(step);
            }
            if let Some(here) = here(editor) {
                resolve_chosen(editor, &here);
            }
            true
        }
        Key::Enter => tools::choose(editor) || accept(editor, false, Call::Inside),
        Key::Tab => accept(editor, true, Call::Inside),
        _ => false,
    }
}

/// A press on a row of the list: the item is chosen and goes in.
pub(super) fn press_item(editor: &mut Editor, row: usize) {
    if let Some(list) = editor.language.list.as_mut()
        && row < list.visible.len()
    {
        list.selected = row;
        accept(editor, false, Call::Inside);
    }
}

/// What the parentheses of a function that is chosen are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Call {
    /// The caret goes into them.
    Inside,
    /// The person goes on after them: `.` was typed.
    After,
    /// None: the whole name was typed.
    No,
}

/// The characters that take the chosen item and go after it (E41).
const TAKING: [&str; 5] = [".", "(", ",", ";", " "];

/// A character that ends a name takes the chosen item first (E41): in a list the person asked for, and with the setting
/// in one that opened by itself. Something of the name must be typed, or an item chosen by the arrows. Whether the
/// character is not to be typed: the `(` that came with the function.
fn accept_by(editor: &mut Editor, typed: &str) -> bool {
    if editor.language.list.is_none() || !TAKING.contains(&typed) {
        return false;
    }
    // What was typed since the last frame refines the list first.
    super::follow_the_front(editor);
    let by_itself = is_on(editor, ACCEPT_BY_CHARACTERS);
    let Some(list) = &editor.language.list else {
        return false;
    };
    if !(list.is_asked || by_itself) || list.query.is_empty() && !list.is_moved {
        return false;
    }
    if list.chosen().is_some_and(|item| item.own.is_some()) {
        return false; // the code of a template does not go on with the character
    }
    // `lodash.merge` in a file of JSON: the name goes on.
    let front = editor.front();
    let is_of_a_name =
        |sign: char| front.is_some_and(|tab| is_part_of_a_name_in(&tab.language, sign));
    if typed.chars().all(is_of_a_name) {
        return false;
    }
    let is_whole = list
        .chosen()
        .is_some_and(|item| item.item.label == list.query);
    let call = match typed {
        "(" => Call::Inside,
        _ if is_whole => Call::No,
        _ => Call::After,
    };
    accept(editor, false, call);
    let front = editor.front();
    let is_inside = front.is_some_and(|tab| {
        let caret = tab.edit.focus;
        tab.edit.text.get(caret.saturating_sub(1)..caret + 1) == Some("()")
    });
    typed == "(" && is_inside
}

/// Enter inserts the chosen item, Tab puts it in the place of the word, with the imports it adds in one step of undo. The
/// details are asked for when an item is chosen; if they are not there yet, the item goes in without its imports: the
/// keystroke does not wait. `false` when there is no list.
pub(super) fn accept(editor: &mut Editor, replace: bool, call: Call) -> bool {
    if editor.language.list.is_none() {
        return false;
    }
    // What was typed since the last frame is a version first: the ranges are of the text of now.
    super::follow_the_front(editor);
    let (Some(here), Some(list)) = (here(editor), editor.language.list.take()) else {
        return false;
    };
    editor.language.close_list();
    editor.language.forget_the_registry();
    let version = here.record.version;
    let end = word_end_in(&here.record.language, &here.text, here.caret);
    if let Some(own) = list.chosen().and_then(|item| item.own.as_ref()) {
        let end = if replace { end } else { here.caret };
        let put = own::put_of(editor, own, list.start, end);
        if let (Some(id), Some((range, new))) = (editor.front, put) {
            super::completion::put(editor, id, range, &new, Vec::new());
        }
        return true;
    }
    let Some((range, new_text)) = list.edit(version, here.caret, end, replace) else {
        return false;
    };
    let details = list.chosen().and_then(|item| item.details.as_ref());
    // Only what is about the text as it is now.
    let details = details.filter(|(about, _)| *about == version);
    let others = details.into_iter().flat_map(|(_, details)| {
        let edits = details.additional_edits.iter();
        edits.map(|edit| {
            let offsets = text::offset(&here.text, edit.range.start)
                ..text::offset(&here.text, edit.range.end);
            (offsets, edit.new_text.clone())
        })
    });
    let kind = list.chosen().map(|item| item.item.kind);
    // An argument that is a function itself is given by its name (E21).
    let gives_a_function = editor.language.signature().is_some_and(|(label, active)| {
        active.is_some_and(|active| templates::call::takes_a_function(&label[active]))
    });
    let has_call = call != Call::No && !gives_a_function;
    let parentheses = kind.filter(|_| has_call).and_then(|kind| {
        let language = &here.record.language;
        super::completion::with_parentheses(&here.text, language, &range, &new_text, kind)
    });
    let is_a_call = parentheses.is_some();
    // The person who goes on with a character does not go through the places.
    let stops = list.chosen().and_then(|item| item.stops.as_deref());
    let places = stops.filter(|_| call == Call::Inside && !is_a_call);
    let places = places.zip(editor.front()).and_then(|(stops, tab)| {
        super::completion::with_places(tab, range.start, &new_text, stops)
    });
    let put = parentheses.or(places).unwrap_or(Put::Text(new_text));
    let others = others.collect();
    let Some(id) = editor.front else {
        return true;
    };
    if !super::completion::put(editor, id, range, &put, others) {
        return true;
    }
    if is_a_call && call == Call::After {
        super::completion::leave_the_empty_call(editor, id);
    } else if is_a_call {
        ask_signature(editor, SignatureReason::Typed("(".into()));
        editor.language.called = here_version(editor);
        return true;
    }
    // The signature of the call that the item may have started.
    if editor.language.signature.is_some() {
        ask_signature(editor, SignatureReason::Moved);
    }
    true
}

/// The version of the text in front.
fn here_version(editor: &Editor) -> Option<u32> {
    editor.front().map(|tab| tab.version)
}

/// The bytes where the word at the caret starts and ends.
pub(crate) fn word_start(text: &str, caret: usize) -> usize {
    word_start_in("", text, caret)
}

pub(crate) fn word_end(text: &str, caret: usize) -> usize {
    word_end_in("", text, caret)
}

/// The same for a name of a language ([`is_part_of_a_name_in`]).
fn word_start_in(language: &str, text: &str, caret: usize) -> usize {
    let before = text[..caret].chars().rev();
    let length: usize = before
        .take_while(|character| is_part_of_a_name_in(language, *character))
        .map(char::len_utf8)
        .sum();
    caret - length
}

fn word_end_in(language: &str, text: &str, caret: usize) -> usize {
    let after = text[caret..].chars();
    let length: usize = after
        .take_while(|character| is_part_of_a_name_in(language, *character))
        .map(char::len_utf8)
        .sum();
    caret + length
}

#[cfg(test)]
mod rules {
    use webcyclone_core::api::text::Range;

    use super::*;

    fn insertion(line: u32, character: u32, new_text: &str) -> TextEdit {
        TextEdit {
            range: Range::at(Position::new(line, character)),
            new_text: new_text.into(),
        }
    }

    /// NAV-2: what was typed is the text before the caret as long as the insertion, also where the comparison of the
    /// versions finds the insertion before the same characters; a deletion and several edits type nothing.
    #[test]
    fn rs1_nav2_what_was_typed_is_before_the_caret() {
        let at_the_start =
            |edits: Option<&[TextEdit]>, content: &str, caret| typed(edits, content, caret, (0, 0));
        assert_eq!(
            at_the_start(Some(&[insertion(0, 2, "a")]), "aaa", 3).as_deref(),
            Some("a")
        );
        // `xy|xy` became `xyxy|xy`: the comparison finds the insertion at the end.
        let edit = insertion(0, 4, "xy");
        assert_eq!(
            at_the_start(Some(&[edit]), "xyxyxy", 4).as_deref(),
            Some("xy")
        );
        // The bracket the editor closed: the caret is inside.
        let edit = insertion(0, 1, "()");
        assert_eq!(at_the_start(Some(&[edit]), "f()", 2).as_deref(), Some("("));
        // An insertion elsewhere, by a plugin: the person typed nothing.
        let edit = insertion(0, 4, "ab");
        assert_eq!(at_the_start(Some(&[edit]), "wxyzab", 2), None);
        let edit = insertion(0, 4, "дом");
        assert_eq!(
            at_the_start(Some(&[edit]), "let дом;", 10).as_deref(),
            Some("дом")
        );
        let deletion = TextEdit {
            range: Range::new(Position::new(0, 0), Position::new(0, 1)),
            new_text: String::new(),
        };
        assert_eq!(at_the_start(Some(&[deletion]), "aa", 1), None);
        let two = [insertion(0, 0, "a"), insertion(0, 5, "b")];
        assert_eq!(at_the_start(Some(&two), "a    b", 1), None);
        assert_eq!(at_the_start(None, "a", 1), None);
    }

    /// NAV-2: the word around the caret is the letters, digits, `_` and `$` on its sides, in bytes.
    #[test]
    fn rs1_nav2_the_word_at_the_caret_is_a_name() {
        let text = "a.$имя_1 + b";
        let caret = "a.$им".len();
        assert_eq!(word_start(text, caret), 2);
        assert_eq!(&text[caret..word_end(text, caret)], "я_1");
        assert_eq!(word_start(text, 2), 2);
        assert_eq!(word_end(text, text.len()), text.len());
    }
}
