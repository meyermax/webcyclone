//! What the user asks the language providers for in the editor, step 7: where a name is declared,
//! implemented and used (NAV-3), its new name and the code actions (NAV-4), what is wrong and where
//! (NAV-5), the formatting (ED-6). Like the completion, everything goes through `Calls` (AR-1, AR-3) and
//! no key waits for a provider (AR-4): a question is a task, a new one or Escape drops it. Decisions:
//! `docs/decisions/0033`.

use std::{
    cell::{Cell, RefCell},
    ops::Range as Offsets,
};

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, HighlightStyle,
    InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, StrikethroughStyle, Styled as _, Task, TestSupportExt as _,
    Window,
    component::{
        ActiveTheme as _, Sizable as _,
        highlighter::{Diagnostic as Mark, DiagnosticSeverity},
        input::{DefinitionProvider, Input, InputState, Rope, RopeExt as _, TextDecoration},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;
use webcyclone_core::{
    Answer,
    api::{
        diagnostics::{DiagnosticTag, Severity},
        documents::{Document as DocumentRecord, DocumentEvent, Documents as _},
        errors::ApiError,
        languages::{CodeAction, CodeActionKind, Location, RenameAnswer, RenameCheck, Target},
        text::{Position, Range},
    },
};

use super::{
    assist::Assist,
    windows::{self, Usages},
};
use crate::document::Document;

/// Element ids of the views, for the tests and the readers of the screen.
pub const PICK_ID: &str = "language-pick";
pub const RENAME_ID: &str = "rename-field";
pub const NOTE_ID: &str = "language-note";

/// How long a save waits for the formatting before it writes what there is (AR-4).
pub(crate) const FORMAT_ON_SAVE_LIMIT: std::time::Duration = std::time::Duration::from_secs(2);

/// How long a question about places goes without a word: then the note says it waits (NAV-3).
pub(crate) const WAITING_NOTE_AFTER: std::time::Duration = std::time::Duration::from_millis(500);

/// How long a list of places waits for the lines of the files that are not open (AR-4).
pub(crate) const LINES_LIMIT: std::time::Duration = std::time::Duration::from_millis(300);

/// A list at the caret to choose from with the keyboard: places to go to, actions to make.
pub(crate) struct Pick {
    pub title: String,
    pub rows: Vec<(String, Option<String>)>,
    pub selected: usize,
    pub chosen: Chosen,
}

pub(crate) enum Chosen {
    Places(Vec<Location>),
    /// Of all the providers, each with its own (PL-8).
    Actions {
        record: DocumentRecord,
        actions: Vec<Answer<CodeAction>>,
    },
}

/// The field for a new name, over the name.
pub(crate) struct Renaming {
    pub input: Entity<InputState>,
    pub provider: String,
    pub record: DocumentRecord,
    pub position: Position,
}

/// What a tool says at the caret: nothing found, a refusal, an error, the description of a problem.
pub(crate) struct Note(pub String);

impl Assist {
    // The places of a name (NAV-3).

    /// Go to Declaration, Implementation, Type Declaration, Show Usages: one place opens, more are a list,
    /// none is said with the name. On a declaration itself (the provider names the place of the caret) Go
    /// to Declaration lists its usages instead, as Show Usages, without the declaration: one opens. The
    /// place of the caret is not an implementation of itself (a class, an abstract class). An answer that
    /// takes long says first that it is on its way: the server may be starting or loading the project.
    pub(crate) fn go_to(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        let Some((document, record)) = self.record(cx) else {
            return;
        };
        let caret = self.editor.read(cx).cursor();
        let asked = Asked {
            position: document.read(cx).position(caret),
            name: self.editor.read(cx).text().word_at(caret),
            record,
        };
        let title = title_of(target);
        let request = match self.calls.locate(&asked.record, asked.position, target) {
            Ok(request) => request,
            Err(error) => return self.say(failed(title, &error.message), cx),
        };
        let declared = self.declarations(&asked.record, asked.position, target);
        let waiting = cx.background_executor().timer(WAITING_NOTE_AFTER);
        self.asking_tool = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = said_while_waiting(request, waiting, &this, &title, cx).await;
            let Some(mut places) = Assist::found(&this, &asked, &title, answer, cx) else {
                return;
            };
            without_declarations(&mut places, declared).await;
            let (mut title, mut shown) = (title, target);
            match target {
                Target::Declaration if places.iter().any(|place| asked.is_here(place)) => {
                    shown = Target::Usages;
                    title = title_of(shown);
                    let usages = this.update(cx, |this, _| {
                        let calls = &this.calls;
                        calls.locate(&asked.record, asked.position, Target::Usages)
                    });
                    let request = match usages {
                        Ok(Ok(request)) => request,
                        Ok(Err(error)) => {
                            let said = failed(title, &error.message);
                            let _ = this.update(cx, |this, cx| this.said(said, cx));
                            return;
                        }
                        Err(_) => return,
                    };
                    let waiting = cx.background_executor().timer(WAITING_NOTE_AFTER);
                    let answer = said_while_waiting(request, waiting, &this, &title, cx).await;
                    let Some(usages) = Assist::found(&this, &asked, &title, answer, cx) else {
                        return;
                    };
                    places = usages;
                    places.retain(|place| !asked.is_here(place));
                }
                Target::Implementation => places.retain(|place| !asked.is_here(place)),
                _ => {}
            }
            if places.is_empty() {
                let said = nothing_found(shown, &title, &asked.name);
                let _ = this.update(cx, |this, cx| this.said(said, cx));
                return;
            }
            let shared = this
                .update(cx, |_, cx| windows::connected(cx))
                .ok()
                .flatten();
            let limit = cx.background_executor().timer(LINES_LIMIT);
            let rows = match places.len() {
                1 => Vec::new(),
                _ => rows_of(&places, shared, limit).await,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.asking_tool = None;
                if this.is_current(asked.record.version, cx) {
                    this.places(title, places, rows, window, cx);
                }
            });
        }));
    }

    /// For the usages, the question of the declarations of the name: they are not among its usages
    /// (docs/decisions/0037), the lines of `import` are. Asked with the usages, it waits as long.
    fn declarations(
        &self,
        record: &DocumentRecord,
        position: Position,
        target: Target,
    ) -> Option<Declared> {
        let is_usages = target == Target::Usages;
        let request = is_usages.then(|| self.calls.locate(record, position, Target::Declaration));
        request.and_then(Result::ok)
    }

    /// The places of an answer, or `None` when there is nothing to show: what went wrong is said; the user
    /// typed meanwhile, and the answer is about another text.
    fn found(
        this: &gpui_kit::WeakEntity<Self>,
        asked: &Asked,
        title: &str,
        answer: Result<Option<Answer<Vec<Location>>>, ApiError>,
        cx: &mut gpui_kit::AsyncWindowContext,
    ) -> Option<Vec<Location>> {
        let found = this.update(cx, |this, cx| {
            if !this.is_current(asked.record.version, cx) {
                this.asking_tool = None;
                this.note = None;
                cx.notify();
                return None;
            }
            match answer {
                Ok(answer) => Some(answer.map(|answer| answer.value).unwrap_or_default()),
                Err(error) => {
                    this.said(failed(title.to_owned(), &error.message), cx);
                    None
                }
            }
        });
        found.ok().flatten()
    }

    /// What a question that ended says; it ends the question.
    pub(super) fn said(&mut self, text: String, cx: &mut Context<Self>) {
        self.asking_tool = None;
        self.say(text, cx);
    }

    /// One place: there. More: a list of them at the caret, each with its rows of [`rows_of`].
    pub(crate) fn places(
        &mut self,
        title: String,
        places: Vec<Location>,
        rows: Vec<(String, Option<String>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let [place] = &places[..] {
            self.jump(place.clone(), window, cx);
            return;
        }
        self.note = None;
        self.pick = Some(Pick {
            title,
            rows,
            selected: 0,
            chosen: Chosen::Places(places),
        });
        cx.notify();
    }

    /// Opens a place. Every jump of the language goes through here, to `editor.open-file` with the place:
    /// that marks the jump, and Back returns to where the caret was (NAV-7, docs/decisions/0032).
    pub(crate) fn jump(&mut self, place: Location, _window: &mut Window, cx: &mut Context<Self>) {
        if self.note.take().is_some() {
            cx.notify();
        }
        let call = self
            .calls
            .run_command(crate::plugin::OPEN_FILE, windows::open_arguments(&place));
        if let Ok(call) = call {
            cx.spawn(async move |_, _| {
                let _ = call.await;
            })
            .detach();
        }
    }

    /// Find Usages: the usages go to the window Find; a new search replaces them.
    pub(crate) fn find_usages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((document, record)) = self.record(cx) else {
            return;
        };
        let caret = self.editor.read(cx).cursor();
        let position = document.read(cx).position(caret);
        let name = {
            let text = self.editor.read(cx).text();
            text.word_at(caret)
        };
        let request = match self.calls.locate(&record, position, Target::Usages) {
            Ok(request) => request,
            Err(error) => {
                return self.say(
                    failed(t!("commands.find_usages").to_string(), &error.message),
                    cx,
                );
            }
        };
        let declared = self.declarations(&record, position, Target::Usages);
        self.asking_tool = Some(cx.spawn_in(window, async move |this, cx| {
            let mut answer = request.await;
            if let Ok(Some(answer)) = &mut answer {
                without_declarations(&mut answer.value, declared).await;
            }
            let _ = this.update(cx, |this, cx| {
                this.asking_tool = None;
                match answer {
                    Ok(Some(answer)) if !answer.value.is_empty() => {
                        if let Some(shared) = windows::connected(cx) {
                            shared.set_usages(Usages {
                                name,
                                locations: answer.value,
                                outdated: false,
                                text: None,
                            });
                        }
                    }
                    Ok(_) => this.say(t!("tools.no_usages", name = name).into(), cx),
                    Err(error) => this.say(
                        failed(t!("commands.find_usages").to_string(), &error.message),
                        cx,
                    ),
                }
            });
        }));
    }

    // The new name (NAV-4).

    pub(crate) fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((document, record)) = self.record(cx) else {
            return;
        };
        let position = document.read(cx).position(self.editor.read(cx).cursor());
        let request = match self.calls.prepare_rename(&record, position) {
            Ok(request) => request,
            Err(error) => {
                return self.say(
                    failed(t!("commands.rename").to_string(), &error.message),
                    cx,
                );
            }
        };
        let version = record.version;
        self.asking_tool = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.asking_tool = None;
                if !this.is_current(version, cx) {
                    return;
                }
                let answer = match answer {
                    Ok(Some(answer)) => answer,
                    Ok(None) => return this.say(t!("tools.nothing_to_rename").into(), cx),
                    Err(error) => {
                        return this.say(
                            failed(t!("commands.rename").to_string(), &error.message),
                            cx,
                        );
                    }
                };
                match answer.value {
                    RenameCheck::Possible(target) => {
                        let input = cx.new(|cx| {
                            let mut input = InputState::new(window, cx);
                            input.set_value(target.placeholder.clone(), window, cx);
                            input
                        });
                        // The whole name is selected: typing replaces it.
                        input.update(cx, |input, cx| input.select_all(window, cx));
                        window.focus(&input.read(cx).focus_handle(cx), cx);
                        this.renaming = Some(Renaming {
                            input,
                            provider: answer.provider,
                            record,
                            position: target.range.start,
                        });
                        cx.notify();
                    }
                    RenameCheck::Refused(refused) => {
                        let text = this.calls.refusal(&answer.provider, &refused, "en");
                        this.say(text, cx);
                    }
                }
            });
        }));
    }

    /// Enter in the field: the edits of every file, made by the core in one step of undo for each.
    pub(crate) fn finish_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(renaming) = self.renaming.as_ref() else {
            return;
        };
        let new_name = renaming.input.read(cx).value().to_string();
        let request = self.calls.rename(
            &renaming.provider,
            &renaming.record,
            renaming.position,
            &new_name,
        );
        let request = match request {
            Ok(request) => request,
            Err(error) => {
                return self.say(
                    failed(t!("commands.rename").to_string(), &error.message),
                    cx,
                );
            }
        };
        let provider = renaming.provider.clone();
        self.asking_tool = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            let edits = match answer {
                Ok(RenameAnswer::Edits(edits)) => edits,
                Ok(RenameAnswer::Refused(refused)) => {
                    let _ = this.update(cx, |this, cx| {
                        let text = this.calls.refusal(&provider, &refused, "en");
                        this.say(text, cx);
                    });
                    return;
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.say(
                            failed(t!("commands.rename").to_string(), &error.message),
                            cx,
                        )
                    });
                    return;
                }
            };
            let applied = this.update(cx, |_, cx| {
                windows::connected(cx).map(|shared| shared.documents.clone())
            });
            let Ok(Some(documents)) = applied else {
                return;
            };
            let applied = documents.apply(edits).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.asking_tool = None;
                match applied {
                    Ok(()) => this.close_rename(window, cx),
                    // The user typed meanwhile: nothing was changed.
                    Err(error) if error.code == "documents.stale" => {
                        this.say(t!("tools.rename_stale").into(), cx);
                    }
                    Err(error) => this.say(
                        failed(t!("commands.rename").to_string(), &error.message),
                        cx,
                    ),
                }
            });
        }));
    }

    pub(crate) fn close_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.renaming.take().is_some() {
            let focus = self.editor.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.notify();
        }
    }

    /// The value of the field for the new name, while it is shown.
    pub fn rename_value(&self, cx: &App) -> Option<String> {
        let renaming = self.renaming.as_ref()?;
        Some(renaming.input.read(cx).value().to_string())
    }

    /// The field over the text, the one of the new name, if it is shown.
    pub(crate) fn field(&self, cx: &App) -> Option<gpui_kit::FocusHandle> {
        let renaming = self.renaming.as_ref()?;
        Some(renaming.input.read(cx).focus_handle(cx))
    }

    // Code actions (NAV-4).

    /// Alt+Enter: what can be done at the caret, the fixes of what is wrong there first.
    pub(crate) fn show_actions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_actions(None, window, cx);
    }

    /// Optimize Imports: the action of its kind is made at once.
    pub(crate) fn optimize_imports(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_actions(Some(CodeActionKind::OrganizeImports), window, cx);
    }

    fn ask_actions(
        &mut self,
        kind: Option<CodeActionKind>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((document, record)) = self.record(cx) else {
            return;
        };
        let range = {
            let editor = self.editor.read(cx);
            let document = document.read(cx);
            let selected = editor.selected_range();
            match kind {
                Some(_) => Range::at(Position::new(0, 0)),
                None => Range::new(
                    document.position(selected.start),
                    document.position(selected.end),
                ),
            }
        };
        let request = match self.calls.code_actions(&record, range, kind) {
            Ok(request) => request,
            Err(error) => return self.say(failed(kind_title(kind), &error.message), cx),
        };
        let version = record.version;
        self.asking_tool = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.asking_tool = None;
                if !this.is_current(version, cx) {
                    return;
                }
                // In the order of docs/decisions/0033, of all the providers (`Calls::code_actions`).
                let mut actions = match answer {
                    Ok(actions) if !actions.is_empty() => actions,
                    Ok(_) => {
                        let said = match kind {
                            Some(_) => t!("tools.imports_in_order"),
                            None => t!("tools.no_actions"),
                        };
                        return this.say(said.into(), cx);
                    }
                    Err(error) => return this.say(failed(kind_title(kind), &error.message), cx),
                };
                if kind.is_some() {
                    let action = actions.swap_remove(0);
                    this.make_action(action, record, window, cx);
                    return;
                }
                let rows = actions
                    .iter()
                    .map(|action| (action.value.title.clone(), None))
                    .collect();
                this.pick = Some(Pick {
                    title: t!("tools.actions").into(),
                    rows,
                    selected: 0,
                    chosen: Chosen::Actions { record, actions },
                });
                cx.notify();
            });
        }));
    }

    /// The edits of the action, of the provider that gave it, in one step of undo for all the files (PL-7).
    fn make_action(
        &mut self,
        action: Answer<CodeAction>,
        record: DocumentRecord,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Answer { provider, value } = action;
        let request = match self
            .calls
            .resolve_code_action(&provider, &record, &value.data)
        {
            Ok(request) => request,
            Err(error) => {
                return self.say(failed(t!("tools.actions").to_string(), &error.message), cx);
            }
        };
        self.asking_tool = Some(cx.spawn_in(window, async move |this, cx| {
            let edits = match request.await {
                Ok(edits) => edits,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.say(failed(t!("tools.actions").to_string(), &error.message), cx)
                    });
                    return;
                }
            };
            let documents = this.update(cx, |_, cx| {
                windows::connected(cx).map(|shared| shared.documents.clone())
            });
            let Ok(Some(documents)) = documents else {
                return;
            };
            let applied = documents.apply(edits).await;
            let _ = this.update(cx, |this, cx| {
                this.asking_tool = None;
                match applied {
                    Ok(()) => {}
                    Err(error) if error.code == "documents.stale" => {
                        this.say(t!("tools.action_stale").into(), cx);
                    }
                    Err(error) => {
                        this.say(failed(t!("tools.actions").to_string(), &error.message), cx)
                    }
                }
            });
        }));
    }

    // The list at the caret.

    pub(crate) fn move_pick(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        let Some(pick) = self.pick.as_mut() else {
            return false;
        };
        let count = pick.rows.len() as isize;
        pick.selected = (pick.selected as isize + step).rem_euclid(count.max(1)) as usize;
        cx.notify();
        true
    }

    /// Enter in the list. `false` without one.
    pub(crate) fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(pick) = self.pick.take() else {
            return false;
        };
        cx.notify();
        match pick.chosen {
            Chosen::Places(places) => {
                if let Some(place) = places.into_iter().nth(pick.selected) {
                    self.jump(place, window, cx);
                }
            }
            Chosen::Actions {
                record,
                mut actions,
            } => {
                if pick.selected < actions.len() {
                    let action = actions.swap_remove(pick.selected);
                    self.make_action(action, record, window, cx);
                }
            }
        }
        true
    }

    /// The rows of the list that is shown, the chosen one marked: for the tests.
    pub fn pick_rows(&self) -> Vec<String> {
        let Some(pick) = &self.pick else {
            return Vec::new();
        };
        let rows = pick.rows.iter().enumerate();
        rows.map(|(index, (label, _))| match index == pick.selected {
            true => format!("> {label}"),
            false => label.clone(),
        })
        .collect()
    }

    /// The title of the list that is shown: for the tests.
    pub fn pick_title(&self) -> Option<String> {
        self.pick.as_ref().map(|pick| pick.title.clone())
    }

    /// The texts after the rows of the list that is shown, empty where there is none: for the tests.
    pub fn pick_details(&self) -> Vec<String> {
        let Some(pick) = &self.pick else {
            return Vec::new();
        };
        let details = pick.rows.iter().map(|(_, detail)| detail.clone());
        details.map(Option::unwrap_or_default).collect()
    }

    /// What a tool said at the caret, while it is shown.
    pub fn note(&self) -> Option<String> {
        self.note.as_ref().map(|note| note.0.clone())
    }

    pub(crate) fn say(&mut self, text: String, cx: &mut Context<Self>) {
        self.note = Some(Note(text));
        cx.notify();
    }

    /// Escape: what a tool shows goes. `true` if something was shown.
    pub(crate) fn close_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let had = self.pick.take().is_some() | self.note.take().is_some();
        let renamed = self.renaming.is_some();
        self.close_rename(window, cx);
        self.asking_tool = None;
        if had {
            cx.notify();
        }
        had || renamed
    }

    pub(super) fn is_current(&self, version: u32, cx: &App) -> bool {
        let document = self.document.upgrade();
        document.is_some_and(|document| document.read(cx).version() == version)
    }

    // Formatting (ED-6).

    /// Reformat Code: the edits of the first provider that formats, in one step of undo; the caret and the
    /// view stay. An error of the provider is the answer.
    pub(crate) fn reformat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let task = self.formatted(window, cx);
        self.asking_tool = Some(cx.spawn(async move |_, _| {
            task.await;
        }));
    }

    /// A task that formats the document; it ends when the edits are made, or nothing is.
    pub(crate) fn formatted(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let Some((_, record)) = self.record(cx) else {
            return Task::ready(());
        };
        let request = match self.calls.format(&record, None) {
            Ok(request) => request,
            Err(error) => {
                self.say(
                    failed(t!("commands.reformat").to_string(), &error.message),
                    cx,
                );
                return Task::ready(());
            }
        };
        let version = record.version;
        cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let answer = match answer {
                    Ok(Some(answer)) => answer,
                    Ok(None) => return,
                    Err(error) => {
                        return this.say(
                            failed(t!("commands.reformat").to_string(), &error.message),
                            cx,
                        );
                    }
                };
                if !this.is_current(version, cx) || answer.value.is_empty() {
                    return;
                }
                let Some(document) = this.document.upgrade() else {
                    return;
                };
                let edits: Vec<(Offsets<usize>, String)> = {
                    let document = document.read(cx);
                    let offsets = |edit: &webcyclone_core::api::text::TextEdit| {
                        document.offset(edit.range.start)..document.offset(edit.range.end)
                    };
                    answer
                        .value
                        .iter()
                        .map(|edit| (offsets(edit), edit.new_text.clone()))
                        .collect()
                };
                let changed =
                    document.update(cx, |document, cx| document.edit(edits, None, window, cx));
                if let Ok(Some(change)) = changed {
                    let document = document.read(cx);
                    document
                        .services()
                        .tell(document.language(), DocumentEvent::Changed(change));
                }
            });
        })
    }

    // What is wrong (NAV-5).

    /// The diagnostics of the store for this document, if they are about its text: underlined by their
    /// severity, the unused ones faded, the deprecated ones struck out. Of another version they wait for
    /// the next publication; the editor clears its marks when the text changes.
    pub(crate) fn mark_problems(&mut self, cx: &mut Context<Self>) {
        let Some(shared) = windows::connected(cx) else {
            return;
        };
        let Some(document) = self.document.upgrade() else {
            return;
        };
        let (path, version) = {
            let document = document.read(cx);
            (document.name().to_owned(), document.version())
        };
        let published = shared.diagnostics.of(&path);
        let current: Vec<_> = published
            .iter()
            .filter(|published| published.version.is_none_or(|of| of == version))
            .collect();
        if current.is_empty() && !published.is_empty() {
            return; // for another text: the next one comes
        }
        let diagnostics: Vec<_> = current
            .iter()
            .flat_map(|published| published.diagnostics.iter().cloned())
            .collect();
        let offsets: Vec<Offsets<usize>> = {
            let document = document.read(cx);
            diagnostics
                .iter()
                .map(|found| document.offset(found.range.start)..document.offset(found.range.end))
                .collect()
        };
        let theme = cx.theme().clone();
        let mut decorations = Vec::new();
        let severities: Vec<_> = diagnostics.iter().map(|found| found.severity).collect();
        let pieces = by_severity(&offsets, &severities);
        self.editor.update(cx, |editor, cx| {
            let text: Rope = editor.text().clone();
            if let Some(set) = editor.diagnostics_mut() {
                set.reset(&text);
                for (index, range) in &pieces {
                    let found = &diagnostics[*index];
                    let start = text.offset_to_position(range.start);
                    let end = text.offset_to_position(range.end.max(range.start));
                    let mut message = found.message.clone();
                    for related in &found.related {
                        let line = related.location.range.start.line + 1;
                        message.push_str(&format!(
                            "\n{}:{line}: {}",
                            related.location.path, related.message
                        ));
                    }
                    let mut mark =
                        Mark::new(start..end, message).with_severity(severity_of(found.severity));
                    if let Some(code) = &found.code {
                        mark = mark.with_code(code.clone());
                    }
                    if let Some(source) = &found.source {
                        mark = mark.with_source(source.clone());
                    }
                    set.push(mark);
                }
            }
            cx.notify();
        });
        for (found, range) in diagnostics.iter().zip(offsets) {
            let mut style = HighlightStyle::default();
            if found.tags.contains(&DiagnosticTag::Unnecessary) {
                style.color = Some(theme.muted_foreground);
            }
            if found.tags.contains(&DiagnosticTag::Deprecated) {
                style.strikethrough = Some(StrikethroughStyle {
                    thickness: px(1.),
                    color: Some(theme.muted_foreground),
                });
            }
            if style != HighlightStyle::default() && !range.is_empty() {
                decorations.push(TextDecoration::new(range, style));
            }
        }
        match &self.marks {
            Some(marks) => marks.set(decorations, cx),
            None => {
                let marks = self.editor.update(cx, |editor, cx| {
                    editor.create_decorations_collection(decorations, cx)
                });
                self.marks = Some(marks);
            }
        }
        self.problems = diagnostics;
    }

    /// Next and Previous Highlighted Error: errors and warnings, around the end of the document; the
    /// message is shown there.
    pub(crate) fn next_problem(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.document.upgrade() else {
            return;
        };
        let caret = self.editor.read(cx).cursor();
        let mut found: Vec<(usize, String)> = {
            let document = document.read(cx);
            let serious = self
                .problems
                .iter()
                .filter(|found| matches!(found.severity, Severity::Error | Severity::Warning));
            serious
                .map(|found| (document.offset(found.range.start), found.message.clone()))
                .collect()
        };
        found.sort_by_key(|(offset, _)| *offset);
        found.dedup_by_key(|(offset, _)| *offset);
        let next = match forward {
            true => found
                .iter()
                .find(|(offset, _)| *offset > caret)
                .or(found.first()),
            false => found
                .iter()
                .rev()
                .find(|(offset, _)| *offset < caret)
                .or(found.last()),
        };
        let Some((offset, message)) = next.cloned() else {
            return self.say(t!("tools.no_problems").into(), cx);
        };
        self.editor.update(cx, |editor, cx| {
            editor.set_selected_range(offset..offset, cx)
        });
        let _ = window;
        self.caret = offset;
        self.say(message, cx);
    }

    /// Show Error Description: the problems at the caret.
    pub(crate) fn describe_problem(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.document.upgrade() else {
            return;
        };
        let caret = self.editor.read(cx).cursor();
        let here: Vec<String> = {
            let document = document.read(cx);
            let found = self.problems.iter().filter(|found| {
                let range = document.offset(found.range.start)..document.offset(found.range.end);
                range.start <= caret && caret <= range.end
            });
            found.map(|found| found.message.clone()).collect()
        };
        match here.is_empty() {
            true => self.say(t!("tools.no_problem_here").into(), cx),
            false => self.say(here.join("\n"), cx),
        }
    }

    /// The problems of the document that the editor marks: for the tests.
    pub fn marked_problems(&self) -> Vec<(Range, Severity, String)> {
        let found = self.problems.iter();
        found
            .map(|found| (found.range, found.severity, found.message.clone()))
            .collect()
    }

    // The views.

    pub(crate) fn pick_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(pick) = &self.pick else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let rows = pick
            .rows
            .iter()
            .enumerate()
            .map(|(index, (label, detail))| {
                let this = cx.entity().downgrade();
                div()
                    .id(("language-pick-row", index))
                    .test_support()
                    .aria_label(SharedString::from(label.clone()))
                    .flex()
                    .gap_2()
                    .px_2()
                    .h(px(22.))
                    .items_center()
                    .rounded(theme.radius)
                    .when(index == pick.selected, |row| {
                        row.bg(theme.accent).text_color(theme.accent_foreground)
                    })
                    .child(div().flex_1().child(label.clone()))
                    .children(
                        detail
                            .clone()
                            .map(|detail| div().text_color(theme.muted_foreground).child(detail)),
                    )
                    .on_mouse_down(gpui_kit::MouseButton::Left, move |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            if let Some(pick) = this.pick.as_mut() {
                                pick.selected = index;
                            }
                            this.choose(window, cx);
                        });
                    })
            });
        // In a row: as wide as its content, not as the window.
        let list = div()
            .id(PICK_ID)
            .test_support()
            .occlude()
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .shadow_md()
            .text_size(webcyclone_ui::look::TEXT_SIZE)
            .p_1()
            .min_w(px(200.))
            .max_w(px(640.))
            .child(
                div()
                    .px_2()
                    .pb_1()
                    .text_color(theme.muted_foreground)
                    .child(pick.title.clone()),
            )
            .children(rows);
        div().flex().items_start().child(list).into_any_element()
    }

    pub(crate) fn rename_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(renaming) = &self.renaming else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        div()
            .id(RENAME_ID)
            .test_support()
            .occlude()
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .shadow_md()
            .p_1()
            .w(px(280.))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(webcyclone_ui::look::TEXT_SIZE)
                    .text_color(theme.muted_foreground)
                    .child(t!("tools.rename_title").to_string()),
            )
            .child(Input::new(&renaming.input).small())
            .into_any_element()
    }

    pub(crate) fn note_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(note) = &self.note else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let note = div()
            .id(NOTE_ID)
            .test_support()
            .occlude()
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .shadow_md()
            .text_size(webcyclone_ui::look::TEXT_SIZE)
            .px_2()
            .py_1()
            .max_w(px(560.))
            .child(note.0.clone());
        div().flex().items_start().child(note).into_any_element()
    }
}

/// Save and Save All (ED-6): with the setting `editor.format-on-save` the document is formatted first, for
/// at most [`FORMAT_ON_SAVE_LIMIT`]; then it is saved with what there is. Typing goes on meanwhile (AR-4).
/// `patience`: whether a write the system refused is tried again, or once for whoever decides right after it
/// (docs/decisions/0114).
pub(crate) fn save(
    document: &Entity<Document>,
    patience: webcyclone_core::writes::Patience,
    window: &mut Window,
    cx: &mut App,
) -> crate::document::Saving {
    let formats = {
        let settings = &document.read(cx).services().settings;
        use webcyclone_core::api::settings::Settings as _;
        let value = settings.get(super::FORMAT_ON_SAVE.into());
        matches!(
            value,
            Ok(webcyclone_core::api::values::Value::Boolean(true))
        )
    };
    let assist = super::assist_of(document, cx);
    let (true, Some(assist)) = (formats, assist) else {
        return document.update(cx, |document, cx| document.save_with(patience, cx));
    };
    let formatting = assist.update(cx, |assist, cx| assist.formatted(window, cx));
    let limit = cx.background_executor().timer(FORMAT_ON_SAVE_LIMIT);
    let document = document.downgrade();
    window.spawn(cx, async move |cx| {
        first(formatting, limit).await;
        match document.update(cx, |document, cx| document.save_with(patience, cx)) {
            Ok(saved) => saved.await,
            Err(_) => Err(crate::document::NotSaved::Refused(
                "the document is closed".into(),
            )),
        }
    })
}

/// Waits for the first of two futures; the other one is dropped.
async fn first(
    one: impl std::future::Future<Output = ()>,
    other: impl std::future::Future<Output = ()>,
) {
    let mut one = std::pin::pin!(one);
    let mut other = std::pin::pin!(other);
    std::future::poll_fn(|cx| {
        if one.as_mut().poll(cx).is_ready() || other.as_mut().poll(cx).is_ready() {
            return std::task::Poll::Ready(());
        }
        std::task::Poll::Pending
    })
    .await
}

/// The question of the declarations of a name.
type Declared = webcyclone_core::Request<Option<Answer<Vec<Location>>>>;

/// The usages without the places of the declarations of the name. The server would leave out with the
/// declaration the lines of `import` too (`includeDeclaration: false`, the probes of the contract), so the
/// places are left out here, as Go to Declaration does on a declaration. Without an answer all stay.
async fn without_declarations(usages: &mut Vec<Location>, declared: Option<Declared>) {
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

/// What a tool says when its question failed: which tool and why.
pub(super) fn failed(tool: String, reason: &str) -> String {
    format!("{tool}: {reason}")
}

/// What a question about the places of a name is about.
struct Asked {
    record: DocumentRecord,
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

/// The answer of a question; one that is not there after [`WAITING_NOTE_AFTER`] says first that it is on
/// its way, so that a jump that waits for a server that starts or loads the project is not silence.
pub(super) async fn said_while_waiting<T>(
    request: impl std::future::Future<Output = T>,
    waiting: impl std::future::Future<Output = ()>,
    this: &gpui_kit::WeakEntity<Assist>,
    title: &str,
    cx: &mut gpui_kit::AsyncWindowContext,
) -> T {
    let mut request = std::pin::pin!(request);
    let mut waiting = std::pin::pin!(waiting);
    let early = std::future::poll_fn(|cx| {
        if let std::task::Poll::Ready(answer) = request.as_mut().poll(cx) {
            return std::task::Poll::Ready(Some(answer));
        }
        waiting.as_mut().poll(cx).map(|()| None)
    })
    .await;
    if let Some(answer) = early {
        return answer;
    }
    let note = t!("tools.waiting", what = title).to_string();
    let _ = this.update(cx, |this, cx| this.say(note, cx));
    request.await
}

/// What the user reads when there is no place: with the name the caret is on.
fn nothing_found(target: Target, title: &str, name: &str) -> String {
    if name.is_empty() {
        return t!("tools.nothing", what = title).into();
    }
    match target {
        Target::Declaration => t!("tools.no_declaration", name = name),
        Target::Implementation => t!("tools.no_implementations", name = name),
        Target::TypeDefinition => t!("tools.no_type_declaration", name = name),
        // Go to Declaration on a declaration that nothing uses comes here too.
        Target::Usages => t!("tools.no_usages", name = name),
    }
    .into()
}

/// The rows of a list of places: `path:line` (a file outside of the project by its name) and the text of
/// the line, of the open document or of the file on the disk. A file that is not read within `limit` has
/// no text: the list does not wait for the disk (AR-4).
pub(super) async fn rows_of(
    places: &[Location],
    shared: Option<std::sync::Arc<windows::Shared>>,
    limit: impl std::future::Future<Output = ()>,
) -> Vec<(String, Option<String>)> {
    let mut texts: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    if let Some(shared) = &shared {
        let texts = &mut texts;
        let reading = async move {
            for place in places {
                if texts.contains_key(&place.path) {
                    continue;
                }
                let text = match shared.documents.text(place.path.clone()) {
                    Some(open) => Some(open.text),
                    None => shared.documents.read(place.path.clone()).await.ok(),
                };
                if let Some(text) = text {
                    texts.insert(place.path.clone(), text);
                }
            }
        };
        first(reading, limit).await;
    }
    let row = |place: &Location| {
        let path = place.path.as_str();
        let is_absolute = path.starts_with('/') || path.as_bytes().get(1) == Some(&b':');
        let shown = match is_absolute {
            true => path.rsplit(['/', '\\']).next().unwrap_or(path),
            false => path,
        };
        let label = format!("{shown}:{}", place.range.start.line + 1);
        let text = texts.get(&place.path);
        let line = text.and_then(|text| text.lines().nth(place.range.start.line as usize));
        (label, line.map(|line| line.trim().to_owned()))
    };
    places.iter().map(row).collect()
}

fn kind_title(kind: Option<CodeActionKind>) -> String {
    match kind {
        Some(_) => t!("commands.optimize_imports"),
        None => t!("tools.actions"),
    }
    .into()
}

fn title_of(target: Target) -> String {
    match target {
        Target::Declaration => t!("tools.declaration"),
        Target::Implementation => t!("tools.implementation"),
        Target::TypeDefinition => t!("tools.type_declaration"),
        Target::Usages => t!("tools.usages"),
    }
    .into()
}

/// The parts of the ranges of diagnostics that the editor underlines, in the order of the text: where
/// they overlap, the more severe one is on top, so an error is not hidden under the hint of unreachable
/// code (NAV-5). The editor draws the one that comes later over the one before, and keeps them in the
/// order of their starts, so the less severe one is cut around the more severe one instead. Each part is
/// the index of its diagnostic and a range; an empty range stays as it is.
pub(crate) fn by_severity(
    ranges: &[Offsets<usize>],
    severities: &[Severity],
) -> Vec<(usize, Offsets<usize>)> {
    let rank = |severity: Severity| match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Information => 2,
        Severity::Hint => 3,
    };
    let mut order: Vec<usize> = (0..ranges.len()).collect();
    order.sort_by_key(|&index| rank(severities[index]));
    let mut taken: Vec<Offsets<usize>> = Vec::new();
    let mut pieces = Vec::new();
    for index in order {
        let range = ranges[index].clone();
        if range.is_empty() {
            pieces.push((index, range));
            continue;
        }
        let mut left = vec![range.clone()];
        for above in &taken {
            left = left
                .into_iter()
                .flat_map(|part| {
                    let before = part.start..above.start.min(part.end);
                    let after = above.end.max(part.start)..part.end;
                    [before, after]
                        .into_iter()
                        .filter(|piece| !piece.is_empty())
                })
                .collect();
        }
        pieces.extend(left.into_iter().map(|piece| (index, piece)));
        taken.push(range);
    }
    pieces.sort_by_key(|(index, range)| (range.start, range.end, *index));
    pieces
}

fn severity_of(severity: Severity) -> DiagnosticSeverity {
    match severity {
        Severity::Error => DiagnosticSeverity::Error,
        Severity::Warning => DiagnosticSeverity::Warning,
        Severity::Information => DiagnosticSeverity::Info,
        Severity::Hint => DiagnosticSeverity::Hint,
    }
}

/// Cmd+click is Go to Declaration and Cmd+Alt+click is Go to Implementation (docs/decisions/0016): the
/// caret goes where the pointer is, then the command runs as from its keys (`assist::clicks`). While Cmd is
/// held the editor of gpui-kit asks here under the pointer and underlines the name as a link; a click on
/// the link comes to [`Clicking::show`], which only says where it was: the editor does not move by itself.
pub(crate) struct Clicking {
    pub document: gpui_kit::WeakEntity<Document>,
    pub calls: webcyclone_core::Calls,
    pub root: String,
    /// Where the pointer was when the editor asked last.
    pub asked: Cell<Option<usize>>,
    /// The click on the underlined name: where it was, until the press is handled.
    pub clicked: Cell<Option<usize>>,
    /// The selections when a press with Cmd+Alt began: the caret that the editor adds is the place of it.
    pub before: RefCell<Vec<Offsets<usize>>>,
}

impl DefinitionProvider for Clicking {
    fn definitions(
        &self,
        _text: &Rope,
        offset: usize,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<gpui_kit::Result<Vec<lsp_types::LocationLink>>> {
        let Some(document) = self.document.upgrade() else {
            return Task::ready(Ok(Vec::new()));
        };
        self.asked.set(Some(offset));
        let (record, position) = {
            let document = document.read(cx);
            (document.record(), document.position(offset))
        };
        let Ok(request) = self.calls.locate(&record, position, Target::Declaration) else {
            return Task::ready(Ok(Vec::new()));
        };
        let root = self.root.clone();
        cx.spawn(async move |_| {
            let places = request.await.ok().flatten().map(|answer| answer.value);
            let places = places.unwrap_or_default();
            let links = places
                .iter()
                .filter_map(|place| link(&root, place))
                .collect();
            Ok(links)
        })
    }
}

impl Clicking {
    /// The click on the underlined name: the press goes on in `assist::clicks`, which runs the command
    /// there.
    pub(crate) fn show(&self) -> bool {
        self.clicked.set(self.asked.get());
        true
    }
}

/// A place as the editor of gpui-kit takes it: a `file:` URI and a range in UTF-16.
fn link(root: &str, place: &Location) -> Option<lsp_types::LocationLink> {
    let path = match place.path.starts_with('/') {
        true => place.path.clone(),
        false => format!("{root}/{}", place.path),
    };
    // Every byte but the unreserved ones and `/` escaped: the URI of the protocol is ASCII.
    let mut uri = "file://".to_owned();
    for byte in path.bytes() {
        match byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            true => uri.push(char::from(byte)),
            false => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    let at = |position: Position| lsp_types::Position::new(position.line, position.character);
    let range = lsp_types::Range::new(at(place.range.start), at(place.range.end));
    Some(lsp_types::LocationLink {
        origin_selection_range: None,
        target_uri: uri.parse().ok()?,
        target_range: range,
        target_selection_range: range,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NAV-5: an error inside the hint of unreachable code, which covers the line, is drawn whole; the
    /// hint is the parts around it. In the order of the text, whatever order the server said them in.
    #[test]
    fn nav5_an_error_is_over_a_hint_that_covers_it() {
        let ranges = [0..30, 6..12, 40..44, 41..41];
        let severities = [
            Severity::Hint,
            Severity::Error,
            Severity::Warning,
            Severity::Error,
        ];
        let pieces = by_severity(&ranges, &severities);
        assert_eq!(
            pieces,
            [(0, 0..6), (1, 6..12), (0, 12..30), (2, 40..44), (3, 41..41)]
        );
        // A warning over an error does not cut it.
        let pieces = by_severity(&[0..10, 2..4], &[Severity::Error, Severity::Warning]);
        assert_eq!(pieces, [(0, 0..10)]);
    }
}
