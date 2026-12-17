//! The documents of a window and their tabs: opening and closing, saving and saving by itself (ED-5), what
//! the disk says (ED-5), `.editorconfig` (ED-4) and the edits of several files at once (PL-7).

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    ops::Range as Offsets,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    App, AppContext as _, Context, Entity, EntityId, InteractiveElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _,
    WeakEntity, Window,
    component::{
        WindowExt as _,
        button::{Button, ButtonVariants as _},
        dialog::DialogFooter,
        dock::panel_handle,
        input::Rope,
    },
    div,
};
use rust_i18n::t;
use webcyclone_core::{
    Change, ExtensionPoint, ProjectWatcher,
    api::{
        commands::Argument,
        documents::DocumentEvent,
        errors::ApiError,
        project::{ChangeKind, FileChange, ProjectEvent},
        text::Range,
    },
    documents::{
        DiskChange, EditorEdits, FileId, busy, changed_meanwhile, disk,
        editorconfig::{DEFAULT_INDENTATION, FILE_NAME},
    },
};
use webcyclone_ui::{
    MainWindow, commands,
    editor_area::CurrentTab,
    native_views::{self, NativeTab},
    status_bar::DocumentStatus,
};

use crate::{
    disk_news::{self, News, Question},
    document::{Conflict, Document, DocumentUpdate, NotSaved, OnDisk, Opened},
    plugin::{
        CLOSE_OTHER_TABS, CLOSE_TAB, ForWindow, KEEP_CHANGES, PATH, RELOAD_FROM_DISK, SAVE,
        SAVE_ALL,
    },
    requests::EditorRequest,
    rope,
    services::Services,
    tab::{EditorTab, LeftTab},
};

mod leaving;
mod reopen;

pub use leaving::{Leaving, ask_before_leaving};
pub use reopen::{TabPlace, TabPlaces};

/// Element ids of the buttons of the question whether to save a document that is closed.
pub const SAVE_CHANGES_ID: &str = "save-changes";
pub const DISCARD_CHANGES_ID: &str = "discard-changes";
pub const KEEP_OPEN_ID: &str = "keep-open";
/// Element id of the question whether to save a document that is closed; its label names the document.
pub const CLOSE_QUESTION_ID: &str = "close-question";
/// Element id of the line of that question that says why the document is asked about, when it is not only
/// that the documents do not save themselves; its label is the line.
pub const CLOSE_REASON_ID: &str = "close-reason";
/// Element id of the line of that question that says what is lost and what to do; its label is the line.
pub const CLOSE_ADVICE_ID: &str = "close-advice";
/// Element ids of the question before quitting, whose label names the documents, and of its buttons.
pub const QUIT_QUESTION_ID: &str = "quit-question";
/// The title of that question: before quitting or before closing a project (UI-8).
pub const QUIT_QUESTION_TITLE_ID: &str = "quit-question-title";
/// The line of that question after the documents: what is lost and what to do, when a document cannot be
/// written (docs/decisions/0047); its label is the line.
pub const QUIT_ADVICE_ID: &str = "quit-advice";
pub const SAVE_AND_QUIT_ID: &str = "save-and-quit";
pub const QUIT_WITHOUT_SAVING_ID: &str = "quit-without-saving";
pub const KEEP_WORKING_ID: &str = "keep-working";
/// The lines of that question with what the plugins would lose (`leaving`, docs/decisions/0073); the label
/// is the lines.
pub const QUIT_MARKS_ID: &str = "quit-marks";
/// The button of that question that quits, or closes the project, when only the plugins would lose
/// something.
pub const LEAVE_ANYWAY_ID: &str = "leave-anyway";

/// How many changes of several files at once can be taken back as one.
const UNDO_GROUPS: usize = 16;

/// While a document is saved, what the disk says is looked at again after this.
const AFTER_SAVING: Duration = Duration::from_millis(50);

/// Which file is in which tab.
pub struct EditorTabs {
    main_window: WeakEntity<MainWindow>,
    services: Rc<Services>,
    by_name: HashMap<String, Entity<Document>>,
    tabs: HashMap<EntityId, Entity<EditorTab>>,
    /// The changes of several files that undo in one of them takes back in all.
    groups: Vec<UndoGroup>,
    subscriptions: HashMap<EntityId, [Subscription; 2]>,
    /// The documents that "Close Other Tabs" still has to close, one question at a time.
    closing: Vec<WeakEntity<Document>>,
    /// What the status bar said last and of what: the frames in which neither the text nor the carets
    /// change do not count again (UI-7, step 13).
    status: RefCell<Option<(StatusKey, CaretStatus)>>,
    /// How many times it was counted: for the tests.
    status_counted: Cell<usize>,
    /// The scroll of the tabs opened again from the last run, until they are drawn (REL-3).
    reopened: reopen::Reopened,
    /// The files the watcher said were created in the last [`RENAME_WINDOW`]: a rename may come in two goes
    /// of the watcher, the new name before or after the old one (ED-5).
    created: Vec<(Instant, String, FileId)>,
    _window: Subscription,
}

/// How long a file that was created may be the new name of a document whose file went. The two halves of a
/// rename come in goes of the watcher next to each other, 50 ms apart; numbers of files may be used again
/// by the system later, so not for long.
const RENAME_WINDOW: Duration = Duration::from_secs(2);

/// What the place of the caret and the selected characters depend on. Every edit of a document gives it a
/// new version; the length and the selections tell also what the editor holds before the document has
/// heard of it.
#[derive(Clone, PartialEq)]
struct StatusKey {
    document: EntityId,
    version: u32,
    length: usize,
    cursor: usize,
    selections: Vec<(Offsets<usize>, bool)>,
}

/// The part of the status bar that is counted on the text.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CaretStatus {
    line: u32,
    column: u32,
    selected: usize,
    carets: usize,
}

impl CaretStatus {
    /// On the rope, whatever the size of the file and of the selections: the place by its lines and
    /// UTF-16 units, the characters of a selection as the difference of two character indexes, each
    /// O(log n) (ropey counts characters per node). So a selection of the whole file of 5 MB costs as
    /// much as one of a letter, and no limit is needed; many carets cost O(log n) each, and only when they
    /// or the text change.
    fn of(text: &Rope, cursor: usize, selections: &[(Offsets<usize>, bool)]) -> Self {
        let caret = rope::position(text, cursor, false);
        let characters = |offset: usize| text.byte_to_char_idx(offset.min(text.len()));
        let selected = selections
            .iter()
            .filter(|(range, _)| !range.is_empty())
            .map(|(range, _)| characters(range.end).saturating_sub(characters(range.start)));
        Self {
            line: caret.line + 1,
            column: caret.character + 1,
            selected: selected.sum(),
            carets: selections.len(),
        }
    }
}

/// What the application does when the documents let it quit.
pub type Quit = Rc<dyn Fn(&mut App)>;

struct UndoGroup {
    members: Vec<Member>,
    on_disk: Vec<DiskChange>,
}

struct Member {
    document: WeakEntity<Document>,
    name: String,
    before: Rope,
    after: Rope,
    /// The edits of the text after that make the text before.
    back: Vec<(Offsets<usize>, String)>,
}

impl EditorTabs {
    /// Opens the tabs the commands ask for in this window, as long as the window is there, and does the
    /// commands of the editor in it.
    pub fn serve(
        parts: ForWindow,
        watcher: Option<&ProjectWatcher>,
        main_window: &Entity<MainWindow>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let ForWindow {
            requests,
            main_thread,
            store,
            calls,
            paths,
            settings,
            messages,
            editorconfigs,
            language,
            vcs,
            decorations,
            grammars,
            saves,
        } = parts;
        let here = window.window_handle().window_id();
        let services = Services::new(here, store, calls, paths, settings, messages, editorconfigs);
        let services = services.with_language(language).with_vcs(vcs);
        let services = services
            .with_decorations(decorations)
            .with_grammars(grammars)
            .with_saves(saves);
        let services = Rc::new(services);
        let tabs = cx.new(|cx| {
            let activation = cx.observe_window_activation(window, Self::on_activation);
            Self {
                main_window: main_window.downgrade(),
                services: services.clone(),
                by_name: HashMap::new(),
                tabs: HashMap::new(),
                groups: Vec::new(),
                subscriptions: HashMap::new(),
                closing: Vec::new(),
                status: RefCell::default(),
                status_counted: Cell::default(),
                reopened: reopen::Reopened::default(),
                created: Vec::new(),
                _window: activation,
            }
        });
        // Whoever serves the tabs keeps them, the application as long as the project is open: the task must not,
        // the documents it waits for hold the tabs (UI-8, a project that is closed is let go of).
        let kept = tabs.downgrade();
        window
            .spawn(cx, async move |cx| {
                while let Ok(request) = requests.0.recv().await {
                    let done =
                        kept.update_in(cx, |tabs, window, cx| tabs.handle(request, window, cx));
                    if done.is_err() {
                        return; // the window is closed or the tabs are gone
                    }
                }
            })
            .detach();
        if let Some(watcher) = watcher {
            Self::follow_disk(&tabs, watcher, window, cx);
        }
        // PL-11: the languages of plugins come and go with them.
        let mut changes = services.calls.registry().subscribe();
        let kept = tabs.downgrade();
        window
            .spawn(cx, async move |cx| {
                while let Some(change) = changes.next().await {
                    let (Change::Added { point, .. } | Change::Removed { point, .. }) = change
                    else {
                        continue;
                    };
                    if point != ExtensionPoint::Languages {
                        continue;
                    }
                    if kept
                        .update(cx, |tabs, cx| tabs.follow_languages(cx))
                        .is_err()
                    {
                        return; // the window is closed or the tabs are gone
                    }
                }
            })
            .detach();
        Self::add_commands(&tabs, cx);
        crate::actions::add_commands(&tabs, cx);
        crate::history::serve(&services, &tabs, main_window, window, cx);
        commands::serve(main_thread, window, cx);
        // The close button of a tab runs the command of closing with its name (UI-3), the status bar
        // shows where the caret is (UI-7).
        // The area says which tab is current also where GPUI does not tell about the focus.
        let area = main_window.read(cx).editor_area().clone();
        tabs.update(cx, |_, cx| {
            cx.subscribe(&area, |tabs, _, current: &CurrentTab, cx| {
                tabs.activate_view(current.0.entity_id(), cx);
            })
            .detach();
        });
        let source = tabs.downgrade();
        main_window.update(cx, |main_window, cx| {
            main_window.set_close_tab_command(CLOSE_TAB, PATH, cx);
            let status = move |cx: &App| source.upgrade()?.read(cx).document_status(cx);
            main_window.set_document_status(Rc::new(status), cx);
        });
        tabs
    }

    /// What the documents of this window work with.
    pub(crate) fn services(&self) -> &Rc<Services> {
        &self.services
    }

    /// The document of the tab of this view is the active one now.
    fn activate_view(&self, view: EntityId, cx: &mut Context<Self>) {
        let document = self.tabs.iter().find(|(_, tab)| tab.entity_id() == view);
        let document = document.and_then(|(document, _)| {
            self.by_name
                .values()
                .find(|open| open.entity_id() == *document)
        });
        if let Some(document) = document.cloned() {
            document.update(cx, |document, cx| document.activate(cx));
        }
    }

    /// Where the caret of the current document is and how its file is written (UI-7). The line breaks are
    /// the ones of the editor, as its gutter counts them; positions are counted on its rope.
    ///
    /// The main window asks in every frame; it is counted again only when the text or the carets change.
    pub fn document_status(&self, cx: &App) -> Option<DocumentStatus> {
        let document = self.active()?;
        let id = document.entity_id();
        let document = document.read(cx);
        let editor = document.editor().read(cx);
        let text = editor.text();
        let key = StatusKey {
            document: id,
            version: document.version(),
            length: text.len(),
            cursor: editor.cursor(),
            selections: editor.selected_ranges(),
        };
        let caret = {
            let mut status = self.status.borrow_mut();
            match &*status {
                Some((known, caret)) if *known == key => *caret,
                _ => {
                    let caret = CaretStatus::of(text, key.cursor, &key.selections);
                    *status = Some((key, caret));
                    self.status_counted.set(self.status_counted.get() + 1);
                    caret
                }
            }
        };
        let format = document.format();
        Some(DocumentStatus {
            line: caret.line,
            column: caret.column,
            selected: caret.selected,
            carets: caret.carets,
            encoding: format.encoding.name().into(),
            line_breaks: format.line_break.name().into(),
        })
    }

    /// How many times [`Self::document_status`] counted the place of the caret: for the tests.
    #[doc(hidden)]
    pub fn status_counted(&self) -> usize {
        self.status_counted.get()
    }

    /// The tab of a file, if it is open.
    pub fn tab(&self, path: &str) -> Option<&Entity<EditorTab>> {
        let document = self.by_name.get(path)?;
        self.tabs.get(&document.entity_id())
    }

    /// The document of a file, if it is open.
    pub fn document(&self, path: &str) -> Option<&Entity<Document>> {
        self.by_name.get(path)
    }

    /// The document of the editor that has the focus or had it last: its file, encoding and line breaks
    /// for the status bar (UI-7).
    pub fn active_document(&self) -> Option<Entity<Document>> {
        self.active()
    }

    /// The tab an action of the editor works in: the one that has the focus, else the one of the active
    /// document (docs/decisions/0029).
    pub(crate) fn tab_for_action(&self, window: &Window, cx: &App) -> Option<Entity<EditorTab>> {
        let mut tabs = self.tabs.values();
        let focused = tabs.find(|tab| tab.read(cx).has_focus(window, cx));
        focused.cloned().or_else(|| {
            let active = self.active()?;
            self.tabs.get(&active.entity_id()).cloned()
        })
    }

    /// The open documents, by their names.
    pub fn documents(&self) -> Vec<(&str, &Entity<Document>)> {
        let mut documents: Vec<_> = self
            .by_name
            .iter()
            .map(|(name, document)| (name.as_str(), document))
            .collect();
        documents.sort_by_key(|(name, _)| *name);
        documents
    }

    fn handle(&mut self, request: EditorRequest, window: &mut Window, cx: &mut Context<Self>) {
        // Whoever asked may have given up already.
        match request {
            EditorRequest::Select {
                name,
                place,
                answer,
            } => {
                let document = self.by_name.get(&name).cloned();
                let selected = document.is_some_and(|document| {
                    self.select(&document, place, window, cx);
                    true
                });
                let _ = answer.try_send(selected);
            }
            EditorRequest::Open {
                opened,
                place,
                answer,
            } => {
                self.open(*opened, place, window, cx);
                let _ = answer.try_send(());
            }
            EditorRequest::Edit {
                edits,
                on_disk,
                answer,
            } => {
                let _ = answer.try_send(self.edit(edits, on_disk, window, cx));
            }
            EditorRequest::Save { names, answer } => self.save_for(names, answer, window, cx),
            EditorRequest::Moved { from, to, answer } => {
                crate::files::follow_move(self, &from, &to, cx);
                let _ = answer.try_send(());
            }
        }
    }

    /// The documents of a file, or of the files of a directory, of the project (UI-23).
    pub(crate) fn documents_in(&self, name: &str, cx: &App) -> Vec<Entity<Document>> {
        let documents = self.by_name.values();
        let documents =
            documents.filter(|document| crate::files::is_in(document.read(cx).name(), name));
        documents.cloned().collect()
    }

    /// The document is the same under another name: its file moved (UI-23).
    pub(crate) fn rename_document(
        &mut self,
        document: &Entity<Document>,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.rename(document, name, cx);
    }

    /// The file of the document went to the Trash after the person said so, changes and all: its tabs close without a
    /// question (UI-23).
    pub(crate) fn forget_deleted(
        &mut self,
        document: &Entity<Document>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.forget(document, window, cx);
    }

    /// Saves the documents of `documents.save` as Save does, formatted first when the user wants it, and
    /// answers when all of them are written or why one is not (step 6 of stage 3: a commit reads the files).
    fn save_for(
        &mut self,
        names: Vec<String>,
        answer: async_channel::Sender<Result<(), webcyclone_core::api::errors::ApiError>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let savings: Vec<_> = names
            .into_iter()
            .filter_map(|name| {
                let document = self.by_name.get(&name)?;
                // A plugin or an agent decides right after it — git checks out, or not: tried once
                // (docs/decisions/0114).
                Some((
                    name,
                    crate::language::save(
                        document,
                        webcyclone_core::writes::Patience::Once,
                        window,
                        cx,
                    ),
                ))
            })
            .collect();
        cx.spawn(async move |_, _| {
            let mut answered = Ok(());
            for (name, saving) in savings {
                let why = match saving.await {
                    Ok(()) => continue,
                    Err(NotSaved::Unseen) => "the file changed on the disk meanwhile".to_owned(),
                    Err(NotSaved::Refused(why)) => why,
                };
                if answered.is_ok() {
                    answered = Err(webcyclone_core::documents::not_saved(&name, &why));
                }
            }
            let _ = answer.try_send(answered);
        })
        .detach();
    }

    /// The commands of the editor in its window, with the documents of its project (UI-8).
    fn add_commands(tabs: &Entity<Self>, cx: &mut App) {
        let here = tabs.read(cx).services.window;
        type Action = fn(&mut EditorTabs, Vec<Argument>, &mut Window, &mut Context<EditorTabs>);
        let commands: [(&str, Action); 8] = [
            (SAVE, |tabs, _, window, cx| tabs.save_active(window, cx)),
            (SAVE_ALL, |tabs, _, window, cx| tabs.save_all(window, cx)),
            (CLOSE_TAB, |tabs, args, window, cx| {
                tabs.close_tab(args, window, cx)
            }),
            (CLOSE_OTHER_TABS, |tabs, _, window, cx| {
                tabs.close_other_tabs(window, cx);
            }),
            (KEEP_CHANGES, |tabs, _, _, cx| tabs.keep_changes(cx)),
            (RELOAD_FROM_DISK, |tabs, _, window, cx| {
                tabs.reload_from_disk(window, cx);
            }),
            // The window Project (UI-23).
            (crate::files::DELETE_FILE, |tabs, args, window, cx| {
                tabs.delete_file(args, window, cx);
            }),
            (crate::files::REVEAL_FILE, |tabs, args, _, cx| {
                crate::files::reveal(tabs, args, cx);
            }),
        ];
        for (id, action) in commands {
            let tabs = tabs.downgrade();
            let command = move |args, window: &mut Window, cx: &mut App| {
                // Without the window there is nothing to do it to.
                let _ = tabs.update(cx, |tabs, cx| action(tabs, args, window, cx));
                Ok(())
            };
            commands::add_window_command(here, id, command, cx);
        }
        crate::language::add_commands(tabs.read(cx).services.clone(), tabs.downgrade(), cx);
    }

    /// Delete… of the window Project (UI-23): what goes is looked at in the background, then the person is asked.
    fn delete_file(&mut self, args: Vec<Argument>, window: &mut Window, cx: &mut Context<Self>) {
        let path = crate::files::text(&args, PATH).unwrap_or_default();
        let paths = self.services.paths.clone();
        let messages = self.services.messages.clone();
        let found = cx.background_spawn(async move {
            crate::files::existing(&paths, crate::files::DELETE_FILE, &path)
        });
        cx.spawn_in(window, async move |this, cx| {
            let found = found.await;
            let _ = this.update_in(cx, |tabs, window, cx| match found {
                Ok(found) => crate::files::ask_to_delete(tabs, found, window, cx),
                Err(error) => messages.command_failed(error),
            });
        })
        .detach();
    }

    // Opening, selecting, closing.

    fn open(
        &mut self,
        opened: Opened,
        place: Option<Range>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The same file under another name: a link, a hard link, another normalization of the name.
        let id = opened.read.stamp.id;
        let same_file = self.by_name.values().find(|document| {
            let on_disk = document.read(cx).on_disk();
            id.is_some() && matches!(on_disk, OnDisk::File { stamp, .. } if stamp.id == id)
        });
        if let Some(document) = same_file
            .or_else(|| self.by_name.get(&opened.name))
            .cloned()
        {
            self.select(&document, place, window, cx);
            return;
        }
        let services = self.services.clone();
        let document = cx.new(|cx| Document::new(services, opened, window, cx));
        let tab = cx.new(|cx| EditorTab::new(document.clone(), cx));
        let subscriptions = [
            cx.subscribe_in(&document, window, Self::on_document),
            cx.subscribe(&tab, Self::on_left_tab),
        ];
        let panel = panel_handle(tab.clone());
        let opened = self.main_window.update(cx, |main_window, cx| {
            main_window.open_tab(panel, window, cx);
        });
        if opened.is_err() {
            return; // the window is closing
        }
        let (name, record, language) = {
            let document = document.read(cx);
            (
                document.name().to_owned(),
                document.record(),
                document.language_id(),
            )
        };
        self.subscriptions
            .insert(document.entity_id(), subscriptions);
        self.tabs.insert(document.entity_id(), tab);
        self.by_name.insert(name, document.clone());
        self.services.tell(&language, DocumentEvent::Opened(record));
        document.update(cx, |document, cx| document.activate(cx));
        if let Some(place) = place {
            Self::select_place(&document, place, cx);
        }
    }

    fn select(
        &mut self,
        document: &Entity<Document>,
        place: Option<Range>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(&document.entity_id()) else {
            return;
        };
        let panel = tab.entity_id();
        let _ = self.main_window.update(cx, |main_window, cx| {
            main_window.select_tab(panel, window, cx);
        });
        document.update(cx, |document, cx| document.activate(cx));
        if let Some(place) = place {
            Self::select_place(document, place, cx);
        }
    }

    /// Selects a range of the document, the caret at its start (`commands.wit`, `editor.open-file`).
    fn select_place(document: &Entity<Document>, place: Range, cx: &mut App) {
        crate::history::mark_jump(document, cx);
        let (editor, offsets) = {
            let document = document.read(cx);
            let text = document.editor().read(cx).text();
            let has_carriage_return = rope::carriage_returns(text, 0..text.len()) > 0;
            let start = rope::offset(text, place.start, has_carriage_return);
            let end = rope::offset(text, place.end, has_carriage_return);
            (document.editor().clone(), start..end.max(start))
        };
        editor.update(cx, |editor, cx| {
            editor.set_selected_range_with_direction(offsets, true, cx);
        });
    }

    fn active(&self) -> Option<Entity<Document>> {
        let active = self.services.active()?;
        self.tabs
            .contains_key(&active.entity_id())
            .then_some(active)
    }

    /// The tab the argument `path` names, as the close button of a tab does, or the current one. A tab of a
    /// native view, such as a difference, closes the same way: it has a name that no document has
    /// (docs/decisions/0052).
    fn close_tab(&mut self, args: Vec<Argument>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(main_window) = self.main_window.upgrade() else {
            return; // the window is closing
        };
        let named = args.into_iter().find(|arg| arg.name == PATH);
        let name = match named.map(|arg| arg.value) {
            Some(webcyclone_core::api::values::Value::Text(name)) => Some(name),
            _ => None,
        };
        let document = match &name {
            Some(name) => self.by_name.get(name).cloned(),
            None => {
                if let Some(tab) = current_native_tab(&main_window, cx) {
                    native_views::close(&main_window, &tab, window, cx);
                    return;
                }
                self.active()
            }
        };
        match (document, name) {
            (Some(document), _) => {
                self.close(document, window, cx);
            }
            (None, Some(name)) => {
                native_views::close_named(&main_window, &name, window, cx);
            }
            (None, None) => {}
        }
    }

    /// Closes the tabs in the split of the current one but the current one (UI-3). The ones with changes
    /// that are not saved are asked about one after another, as closing one asks; "Cancel" stops.
    fn close_other_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let area = self.main_window.upgrade().map(|main_window| {
            let area = main_window.read(cx).editor_area().read(cx);
            (area.current_view(cx), area.views_in_current_split(cx))
        });
        let Some((Some(current), in_split)) = area else {
            return;
        };
        // The tabs of native views have nothing to save: they close at once.
        let natives = in_split.iter().filter(|view| **view != current);
        let natives: Vec<_> = natives
            .filter_map(|view| view.clone().downcast::<NativeTab>().ok())
            .collect();
        if let Some(main_window) = self.main_window.upgrade() {
            for tab in &natives {
                native_views::close(&main_window, tab, window, cx);
            }
        }
        let others = in_split.into_iter().filter(|view| *view != current);
        let others: Vec<_> = others
            .filter_map(|view| {
                let mut tabs = self.tabs.iter();
                let (document, _) = tabs.find(|(_, tab)| tab.entity_id() == view.entity_id())?;
                let document = self
                    .by_name
                    .values()
                    .find(|open| open.entity_id() == *document);
                document.map(Entity::downgrade)
            })
            .collect();
        self.closing = others;
        self.close_next(window, cx);
    }

    /// The next one of "Close Other Tabs", if there is one.
    fn close_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while let Some(document) = self.closing.pop() {
            let Some(document) = document.upgrade() else {
                continue; // closed meanwhile
            };
            let asks = self.close(document, window, cx);
            if asks {
                return; // the answer goes on
            }
        }
    }

    /// Closes the tab of a document. Its changes are saved if the documents save themselves, otherwise
    /// the user is asked. The text of a file that is gone, or that changed on the disk, is never thrown
    /// away or written over without a question; nor is one that cannot be written: then the user is asked
    /// as without autosave, with the reason (ED-5).
    ///
    /// `true` when the user is asked now.
    pub fn close(
        &mut self,
        document: Entity<Document>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (is_modified, is_deleted, has_conflict, name) = {
            let document = document.read(cx);
            let name = document.name().to_owned();
            let state = (document.is_modified(), document.is_deleted());
            (state.0, state.1, document.has_conflict(), name)
        };
        if !is_modified {
            self.forget(&document, window, cx);
            return false;
        }
        if self.services.autosaves(cx) && !is_deleted && !has_conflict {
            self.save_and_close(document, false, window, cx);
            return false;
        }
        self.ask_to_save(document, name, None, window, cx);
        true
    }

    /// `over`: the user said to save after a question, so the text is written over what the disk has.
    /// What is not written is asked about, with why.
    fn save_and_close(
        &mut self,
        document: Entity<Document>,
        over: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Tried once: the question decides right after it (docs/decisions/0114).
        let saving = document.update(cx, |document, cx| match over {
            true => document.save_over_once(cx),
            false => document.save_once(cx),
        });
        cx.spawn_in(window, async move |this, cx| {
            let saved = saving.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !this.tabs.contains_key(&document.entity_id()) {
                    return; // closed meanwhile
                }
                match saved {
                    Ok(()) => this.forget(&document, window, cx),
                    Err(why) => {
                        let name = document.read(cx).name().to_owned();
                        let refused = match why {
                            NotSaved::Refused(why) => Some(why),
                            NotSaved::Unseen => None,
                        };
                        this.ask_to_save(document, name, refused, window, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// `refused`: why the last write failed, if it did.
    fn ask_to_save(
        &mut self,
        document: Entity<Document>,
        name: String,
        refused: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        // The disk refused it: the choice is to go back to the text, to try again, or to lose the changes,
        // said as it is (docs/decisions/0047).
        let unwritten = refused.is_some() || document.read(cx).unwritten().is_some();
        let title = match unwritten {
            true => t!("close.unwritten_title", name = name),
            false => t!("close.title", name = name),
        };
        let title = title.into_owned();
        let question = match unwritten {
            true => t!("close.unwritten_question"),
            false => t!("close.question"),
        };
        let question = question.into_owned();
        let [cancel_label, discard_label, save_label] = match unwritten {
            true => [
                t!("close.go_back"),
                t!("close.discard_unwritten"),
                t!("close.try_again"),
            ],
            false => [t!("close.cancel"), t!("close.discard"), t!("close.save")],
        }
        .map(std::borrow::Cow::into_owned);
        let refused = refused.or_else(|| {
            let unwritten = document.read(cx).unwritten()?;
            Some(unwritten.reason.clone())
        });
        let reason = close_reason(document.read(cx), refused.as_deref());
        window.open_dialog(cx, move |dialog, _, _| {
            let button =
                |id: &'static str, label: String| Button::new(id).label(label).tab_stop(false);
            let (save, discard) = (
                (this.clone(), document.clone()),
                (this.clone(), document.clone()),
            );
            let cancel = this.clone();
            let footer = DialogFooter::new()
                .child(button(KEEP_OPEN_ID, cancel_label.clone()).ghost().on_click(
                    move |_, window, cx| {
                        window.close_dialog(cx);
                        // The other tabs that wait for closing stay too.
                        let _ = cancel.update(cx, |this, _| this.closing.clear());
                    },
                ))
                .child(
                    button(DISCARD_CHANGES_ID, discard_label.clone())
                        .outline()
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let (this, document) = &discard;
                            let _ = this.update(cx, |this, cx| {
                                this.forget(document, window, cx);
                                this.close_next(window, cx);
                            });
                        }),
                )
                .child(
                    button(SAVE_CHANGES_ID, save_label.clone())
                        .primary()
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let (this, document) = &save;
                            let _ = this.update(cx, |this, cx| {
                                this.save_and_close(document.clone(), true, window, cx);
                                this.close_next(window, cx);
                            });
                        }),
                );
            let title = SharedString::from(title.clone());
            let reason = reason.clone().map(|reason| {
                let reason = SharedString::from(reason);
                div()
                    .id(CLOSE_REASON_ID)
                    .aria_label(reason.clone())
                    .test_support()
                    .text_size(webcyclone_ui::look::TEXT_SIZE)
                    .pb_2()
                    .whitespace_normal()
                    .child(reason)
            });
            dialog
                .title(
                    div()
                        .id(CLOSE_QUESTION_ID)
                        .aria_label(title.clone())
                        .test_support()
                        .child(title),
                )
                .children(reason)
                .child({
                    let question = SharedString::from(question.clone());
                    div()
                        .id(CLOSE_ADVICE_ID)
                        .aria_label(question.clone())
                        .test_support()
                        .text_size(webcyclone_ui::look::TEXT_SIZE)
                        .whitespace_normal()
                        .child(question)
                })
                .footer(footer)
        });
    }

    /// The tab is gone, and the document with it.
    fn forget(&mut self, document: &Entity<Document>, window: &mut Window, cx: &mut Context<Self>) {
        let id = document.entity_id();
        let Some(tab) = self.tabs.remove(&id) else {
            return;
        };
        self.subscriptions.remove(&id);
        self.forget_reopened(id);
        self.services.written(id);
        let (name, language) = {
            let document = document.read(cx);
            (document.name().to_owned(), document.language_id())
        };
        self.by_name.remove(&name);
        let _ = self.main_window.update(cx, |main_window, cx| {
            main_window.close_tab(tab, window, cx);
        });
        self.services.store.remove(&name);
        self.services.tell(&language, DocumentEvent::Closed(name));
    }

    // Saving.

    /// Save of the document in front. Its bar of the disk is in front too: saving it is the answer, and
    /// the text is written over what the bar names, as with Keep Mine. What the disk got after that is
    /// another conflict. Save All writes no document with a conflict: their bars may not be in view.
    fn save_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(document) = self.active() {
            document.update(cx, |document, cx| document.keep_changes(cx));
            // ED-6: formatted first if the user wants it.
            crate::language::save(
                &document,
                webcyclone_core::writes::Patience::Again,
                window,
                cx,
            )
            .detach();
        }
    }

    pub fn save_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for document in self.by_name.values() {
            crate::language::save(
                document,
                webcyclone_core::writes::Patience::Again,
                window,
                cx,
            )
            .detach();
        }
    }

    /// Saves what has changes, unless the documents do not save themselves or the user still has to
    /// decide about the disk.
    fn autosave<'a>(
        &self,
        documents: impl IntoIterator<Item = &'a Entity<Document>>,
        cx: &mut App,
    ) {
        if !self.services.autosaves(cx) {
            return;
        }
        for document in documents {
            let state = document.read(cx);
            if state.is_modified() && !state.is_deleted() && !state.has_conflict() {
                document
                    .update(cx, |document, cx| document.save(cx))
                    .detach();
            }
        }
    }

    /// The application wants to quit and only the documents of this window are asked about: see
    /// [`ask_before_leaving`], which this calls once the update of the tabs is done.
    pub fn quit(&mut self, quit: Quit, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity();
        window.defer(cx, move |window, cx| {
            ask_before_leaving(&[this], Vec::new(), Leaving::Quit, quit, window, cx);
        });
    }

    /// The documents with changes that are saved before quitting: the ones the documents save themselves,
    /// and the ones the user is asked about.
    fn before_quitting(&self, cx: &App) -> (Vec<Entity<Document>>, Vec<Entity<Document>>) {
        let autosaves = self.services.autosaves(cx);
        let mut documents: Vec<_> = self.by_name.values().cloned().collect();
        documents.sort_by(|a, b| a.read(cx).name().cmp(b.read(cx).name()));
        let modified = documents
            .into_iter()
            .filter(|document| document.read(cx).is_modified());
        modified.partition(|document| {
            let document = document.read(cx);
            autosaves && !document.is_deleted() && !document.has_conflict()
        })
    }

    fn on_activation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let documents: Vec<_> = self.by_name.values().cloned().collect();
        if window.is_window_active() {
            // Files outside of the project are not watched, and a watcher may miss something.
            for document in documents {
                self.check(document, window, cx);
            }
        } else {
            self.autosave(&documents, cx);
        }
    }

    fn on_left_tab(&mut self, tab: Entity<EditorTab>, _: &LeftTab, cx: &mut Context<Self>) {
        let document = tab.read(cx).document().clone();
        self.autosave([&document], cx);
    }

    // The disk.

    fn follow_disk(tabs: &Entity<Self>, watcher: &ProjectWatcher, window: &Window, cx: &mut App) {
        let mut changes = watcher.subscribe();
        let tabs = tabs.downgrade();
        window
            .spawn(cx, async move |cx| {
                while let Some(changes) = changes.next().await {
                    let heard = tabs.update_in(cx, |tabs, window, cx| {
                        tabs.disk_changed(&changes, window, cx);
                    });
                    if heard.is_err() {
                        return; // the window is closed
                    }
                }
            })
            .detach();
    }

    /// What the watcher saw, for the documents and `.editorconfig`.
    pub fn disk_changed(
        &mut self,
        changes: &webcyclone_core::ProjectChanges,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let configs = changes.files.iter().filter(|file| {
            let name = file.path.rsplit('/').next().unwrap_or(&file.path);
            name == FILE_NAME
        });
        let configs: Vec<_> = configs.collect();
        for config in &configs {
            if let Ok(file) = self.services.paths.absolute(&config.path) {
                self.services.editorconfigs.forget(&file);
            }
        }
        if !configs.is_empty() || changes.everything || !changes.rescan.is_empty() {
            self.read_editorconfig(window, cx);
        }
        // Tens of thousands of files after `npm install`: looked up once, not for each document.
        let changed: HashSet<&str> = changes
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        let now = cx.background_executor().now();
        let new = changes
            .files
            .iter()
            .filter(|file| file.kind == ChangeKind::Created);
        let new = new.filter_map(|file| Some((now, file.path.clone(), file.id?)));
        self.created.extend(new);
        let created = self.created_lately(cx).into_iter();
        let created_ids: HashSet<FileId> = created.map(|(_, id)| id).collect();
        let documents: Vec<_> = self.by_name.values().cloned().collect();
        let touched: Vec<_> = documents
            .into_iter()
            .filter(|document| {
                let document = document.read(cx);
                let name = document.name();
                let is_in = |directory: &String| {
                    directory.is_empty() || name.starts_with(&format!("{directory}/"))
                };
                // Its file went in an earlier go and is there under another name now.
                let is_back = document.is_deleted()
                    && document
                        .on_disk()
                        .file_id()
                        .is_some_and(|id| created_ids.contains(&id));
                changes.everything
                    || changed.contains(name)
                    || changes.rescan.iter().any(is_in)
                    || is_back
            })
            .collect();
        if touched.is_empty() {
            return;
        }
        for document in touched {
            self.check(document, window, cx);
        }
    }

    /// The files created in the last [`RENAME_WINDOW`], the older ones forgotten.
    fn created_lately(&mut self, cx: &App) -> Vec<(String, FileId)> {
        let now = cx.background_executor().now();
        self.created
            .retain(|(at, _, _)| now.saturating_duration_since(*at) < RENAME_WINDOW);
        let created = self.created.iter();
        created.map(|(_, name, id)| (name.clone(), *id)).collect()
    }

    /// Looks at the file of a document in the background.
    fn check(&mut self, document: Entity<Document>, window: &mut Window, cx: &mut Context<Self>) {
        let question = {
            let state = document.read(cx);
            Question {
                name: state.name().to_owned(),
                file: state.file().clone(),
                version: state.version(),
                text: state.text().clone(),
                on_disk: state.on_disk(),
            }
        };
        let asked = question.version;
        let news = cx.background_spawn(async move { disk_news::find_out(&question) });
        cx.spawn_in(window, async move |this, cx| {
            let news = news.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.heard(document, asked, news, window, cx);
            });
        })
        .detach();
    }

    fn heard(
        &mut self,
        document: Entity<Document>,
        asked: u32,
        news: News,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.tabs.contains_key(&document.entity_id()) {
            return; // closed meanwhile
        }
        match news {
            News::Same => {}
            News::Stamp(stamp) => document.update(cx, |document, cx| document.set_stamp(stamp, cx)),
            // Deleted, or renamed: the file it is or was created lately under another name, in the same go of
            // the watcher or in one before or after it, as long as the answer was on its way (ED-5).
            News::Missing => {
                let id = document.read(cx).on_disk().file_id();
                let created = self.created_lately(cx).into_iter().rev();
                let mut created = created.filter(|(name, created)| {
                    id == Some(*created) && !self.by_name.contains_key(name)
                });
                match created.next() {
                    Some((name, _)) => self.found_again(document, name, window, cx),
                    None if !document.read(cx).is_deleted() => {
                        document.update(cx, |document, cx| document.set_deleted(cx));
                    }
                    None => {}
                }
            }
            News::Changed { read, edits } => {
                let state = document.read(cx);
                if state.is_saving() {
                    // Our own write, most likely: it is known when it ends.
                    self.check_later(document, window, cx);
                } else if state.is_modified() {
                    let conflict = Conflict::Changed(read);
                    document.update(cx, |document, cx| document.set_conflict(conflict, cx));
                } else if state.version() != asked {
                    self.check(document, window, cx);
                } else {
                    self.reload(&document, read, edits, window, cx);
                }
            }
            // Whether or not the text has changes: there is nothing to read again, and nothing may be
            // written over it without the user.
            News::NotText(unreadable) => match document.read(cx).is_saving() {
                true => self.check_later(document, window, cx),
                false => {
                    let conflict = Conflict::NotText(unreadable);
                    document.update(cx, |document, cx| document.set_conflict(conflict, cx));
                }
            },
        }
    }

    fn check_later(
        &mut self,
        document: Entity<Document>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(AFTER_SAVING).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.check(document, window, cx);
            });
        })
        .detach();
    }

    /// The text of the disk becomes the text of the document, as one step of undo.
    fn reload(
        &mut self,
        document: &Entity<Document>,
        read: webcyclone_core::documents::ReadFile,
        edits: Vec<(Offsets<usize>, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reloaded = document.update(cx, |document, cx| document.reload(read, edits, window, cx));
        let language = document.read(cx).language_id();
        match reloaded {
            Ok(Some(change)) => self
                .services
                .tell(&language, DocumentEvent::Changed(change)),
            Ok(None) => {}
            // An input method composes text: the next look decides.
            Err(_) => self.check_later(document.clone(), window, cx),
        }
    }

    /// The file of a document has another name on the disk: plugins hear that it was closed and opened.
    /// The file of a document that went is there under another name: renamed, and what the file has now is
    /// looked at.
    fn found_again(
        &mut self,
        document: Entity<Document>,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.rename(&document, name, cx);
        self.check(document, window, cx);
    }

    fn rename(&mut self, document: &Entity<Document>, name: String, cx: &mut Context<Self>) {
        let Ok(file) = self.services.paths.absolute(&name) else {
            return;
        };
        let old = document.read(cx).name().to_owned();
        let language = document.update(cx, |document, cx| document.rename(name.clone(), file, cx));
        self.by_name.remove(&old);
        self.by_name.insert(name, document.clone());
        self.services.tell(&language, DocumentEvent::Closed(old));
        let (language, record) = {
            let document = document.read(cx);
            (document.language_id(), document.record())
        };
        self.services.tell(&language, DocumentEvent::Opened(record));
        if self.services.is_active(document.entity_id()) {
            document.update(cx, |document, cx| document.activate(cx));
        }
    }

    /// A plugin of a language came or went (PL-11): every document whose file is in another language now takes
    /// it, and the plugins hear that it was closed in the one it had and opened in the new one, as after a
    /// rename.
    fn follow_languages(&mut self, cx: &mut Context<Self>) {
        let documents: Vec<Entity<Document>> = self.by_name.values().cloned().collect();
        for document in documents {
            let Some(had) = document.update(cx, |document, cx| document.follow_language(cx)) else {
                continue;
            };
            let (name, language, record) = {
                let document = document.read(cx);
                let name = document.name().to_owned();
                (name, document.language_id(), document.record())
            };
            self.services.tell(&had, DocumentEvent::Closed(name));
            self.services.tell(&language, DocumentEvent::Opened(record));
            if self.services.is_active(document.entity_id()) {
                document.update(cx, |document, cx| document.activate(cx));
            }
        }
    }

    fn keep_changes(&mut self, cx: &mut Context<Self>) {
        if let Some(document) = self.active() {
            document.update(cx, |document, cx| document.keep_changes(cx));
        }
    }

    /// The text of the disk replaces the one of the document, whether the file changed or not.
    fn reload_from_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(document) = self.active() else {
            return;
        };
        // The question stays until the text of the disk is there: it may not be a text.
        let known = document.read(cx).conflict_read();
        let (file, name, text, version) = {
            let document = document.read(cx);
            let name = document.name().to_owned();
            (
                document.file().clone(),
                name,
                document.text().clone(),
                document.version(),
            )
        };
        let reading = cx.background_spawn(async move {
            let read = match known {
                Some(read) => read,
                None => disk::read(&file, &name)?,
            };
            let edits = disk_news::edits(&text.to_string(), &read.file.text);
            Ok::<_, ApiError>((read, edits))
        });
        let messages = self.services.messages.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (read, edits) = match reading.await {
                Ok(read) => read,
                Err(error) => return messages.command_failed(error),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if document.read(cx).version() == version {
                    this.reload(&document, read, edits, window, cx);
                } else {
                    // The user typed meanwhile: the question stays.
                    let conflict = Conflict::Changed(read);
                    document.update(cx, |document, cx| document.set_conflict(conflict, cx));
                }
            });
        })
        .detach();
    }

    /// Reads `.editorconfig` again for every document, in the background.
    fn read_editorconfig(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let documents: Vec<_> = self.by_name.values().cloned().collect();
        for document in documents {
            let file = document.read(cx).file().clone();
            let configs = self.services.editorconfigs.clone();
            let indent = cx.background_spawn(async move {
                configs.properties(&file).indent(DEFAULT_INDENTATION)
            });
            cx.spawn_in(window, async move |this, cx| {
                let indent = indent.await;
                let _ = this.update(cx, |this, cx| {
                    let changed =
                        document.update(cx, |document, cx| document.set_indent(indent, cx));
                    if changed && this.tabs.contains_key(&document.entity_id()) {
                        let document = document.read(cx);
                        let event = DocumentEvent::IndentationChanged(document.record());
                        this.services.tell(document.language(), event);
                    }
                });
            })
            .detach();
        }
    }

    // The edits of several files.

    /// All of them or none, in this update of the main thread; the snapshots of all documents are there
    /// before the first event.
    fn edit(
        &mut self,
        edits: Vec<EditorEdits>,
        on_disk: Vec<DiskChange>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), ApiError> {
        let mut documents = Vec::with_capacity(edits.len());
        for edit in &edits {
            let document = self.by_name.get(&edit.path).cloned();
            let document = document.ok_or_else(|| changed_meanwhile(&edit.path))?;
            if document.read(cx).version() != edit.version {
                return Err(changed_meanwhile(&edit.path));
            }
            let composing = document.update(cx, |document, cx| document.is_composing(window, cx));
            if composing {
                return Err(busy(&edit.path));
            }
            documents.push(document);
        }
        let mut changes = Vec::new();
        let mut members = Vec::new();
        for (document, edit) in documents.into_iter().zip(edits) {
            let EditorEdits {
                path,
                edits,
                in_sequence,
                ..
            } = edit;
            let before = document.read(cx).text().clone();
            let back = back(&before, &edits);
            let change = document.update(cx, |document, cx| {
                document.edit(edits, Some(in_sequence), window, cx)
            });
            let Ok(change) = change else {
                // Checked above; the ones before are edited, so they are told.
                self.tell_all(changes);
                return Err(changed_meanwhile(&path));
            };
            let after = document.read(cx).text().clone();
            if let Some(change) = change {
                changes.push((document.read(cx).language_id(), change));
            }
            members.push(Member {
                document: document.downgrade(),
                name: path,
                before,
                after,
                back,
            });
        }
        self.tell_all(changes);
        if members.len() + on_disk.len() > 1 {
            if self.groups.len() == UNDO_GROUPS {
                self.groups.remove(0);
            }
            self.groups.push(UndoGroup { members, on_disk });
        }
        Ok(())
    }

    fn tell_all(
        &self,
        changes: Vec<(
            SharedString,
            webcyclone_core::api::documents::DocumentChange,
        )>,
    ) {
        for (language, change) in changes {
            self.services
                .tell(&language, DocumentEvent::Changed(change));
        }
    }

    fn on_document(
        &mut self,
        document: &Entity<Document>,
        update: &DocumentUpdate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let DocumentUpdate::Changed { by_undo } = update;
        if *by_undo {
            self.take_back_group(document, window, cx);
        }
    }

    /// Undo in one document took back a change of several files: the others go back too, if their text
    /// is still the one the change left. The user is told about the rest.
    fn take_back_group(
        &mut self,
        document: &Entity<Document>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = document.read(cx).text().clone();
        let id = document.entity_id();
        let found = self.groups.iter().position(|group| {
            let member = group
                .members
                .iter()
                .find(|member| member.document.entity_id() == id);
            member.is_some_and(|member| member.before.len() == text.len() && member.before == text)
        });
        let Some(found) = found else {
            return;
        };
        let group = self.groups.remove(found);
        let mut left = Vec::new();
        let mut changes = Vec::new();
        for member in group.members {
            if member.document.entity_id() == id {
                continue;
            }
            let Some(other) = member.document.upgrade() else {
                left.push(member.name);
                continue;
            };
            let is_untouched = other.read(cx).text() == &member.after;
            let change = is_untouched
                .then(|| other.update(cx, |other, cx| other.edit(member.back, None, window, cx)));
            match change {
                Some(Ok(Some(change))) => changes.push((other.read(cx).language_id(), change)),
                Some(Ok(None)) => {}
                Some(Err(_)) | None => left.push(other.read(cx).name().to_owned()),
            }
        }
        self.tell_all(changes);
        let calls = self.services.calls.clone();
        let messages = self.services.messages.clone();
        let on_disk = group.on_disk;
        cx.background_spawn(async move {
            let mut back = Vec::new();
            for change in on_disk {
                // Looked at right before the file is replaced: a file changed since keeps the change.
                let is_untouched =
                    |file: &std::path::Path| disk::has_bytes(file, &change.path, &change.after);
                let written =
                    disk::write_if(&change.file, &change.before, &change.path, is_untouched);
                match matches!(written, Ok(Ok(_))) {
                    true => back.push(FileChange {
                        path: change.path,
                        kind: ChangeKind::Changed,
                    }),
                    false => left.push(change.path),
                }
            }
            if !back.is_empty() {
                calls.project_event(ProjectEvent::FilesChanged(back));
            }
            if !left.is_empty() {
                messages.command_failed(left_as_they_are(&left));
            }
        })
        .detach();
    }
}

/// The edits that take back `edits` of `before`: ranges of the text after them.
fn back(before: &Rope, edits: &[(Offsets<usize>, String)]) -> Vec<(Offsets<usize>, String)> {
    let mut sorted: Vec<_> = edits.iter().collect();
    // What starts at one offset is one piece of the text after them, whatever the order inside.
    sorted.sort_by_key(|(offsets, _)| offsets.start);
    let mut shift = 0isize;
    let mut back = Vec::with_capacity(edits.len());
    for (offsets, new_text) in sorted {
        let start = offsets.start.saturating_add_signed(shift);
        let old_text = before.slice(offsets.clone()).to_string();
        back.push((start..start + new_text.len(), old_text));
        shift += new_text.len() as isize - offsets.len() as isize;
    }
    back
}

/// Why a document that is closed is asked about, besides that the documents do not save themselves.
fn close_reason(document: &Document, refused: Option<&str>) -> Option<String> {
    let reason = if let Some(why) = refused {
        t!("close.refused", reason = why)
    } else if document.is_deleted() {
        t!("close.deleted")
    } else if document.not_text().is_some() {
        t!("close.not_text")
    } else if document.has_conflict() {
        t!("close.conflict")
    } else {
        return None;
    };
    Some(reason.into_owned())
}

/// A document in the question before quitting: its name, and why it is there besides that the documents
/// do not save themselves.
fn quit_line(document: &Document, refused: Option<&str>) -> String {
    let name = document.name();
    let line = if let Some(why) = refused {
        t!("quit.refused", name = name, reason = why)
    } else if document.is_deleted() {
        t!("quit.deleted", name = name)
    } else if document.not_text().is_some() {
        t!("quit.not_text", name = name)
    } else if document.has_conflict() {
        t!("quit.conflict", name = name)
    } else {
        return name.to_owned();
    };
    line.into_owned()
}

fn left_as_they_are(left: &[String]) -> ApiError {
    ApiError {
        code: "editor.undo-incomplete".into(),
        place: "undo of a change of several files".into(),
        message: format!(
            "these files changed after it and keep it: {}",
            left.join(", ")
        ),
        expected: "files whose text is the one the change left".into(),
        fix: "take the change back in them by hand".into(),
        source: None,
    }
}

/// The current tab of the editor area, if it is the tab of a native view.
fn current_native_tab(main_window: &Entity<MainWindow>, cx: &App) -> Option<Entity<NativeTab>> {
    let current = main_window
        .read(cx)
        .editor_area()
        .read(cx)
        .current_view(cx)?;
    current.downcast::<NativeTab>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pl7_the_edits_that_take_a_change_back_make_the_text_before_it() {
        let before = "let 👋 = user; user();\nuser";
        let first = before.find("user").unwrap();
        let second = before[first + 4..].find("user").unwrap() + first + 4;
        let last = before.rfind("user").unwrap();
        let edits = vec![
            (last..last + 4, "клиент".to_owned()),
            (first..first + 4, "client".to_owned()),
            (second..second, "/* a */".to_owned()),
            (second..second + 4, "client".to_owned()),
            (second..second, "/* b */".to_owned()),
        ];
        let mut after = before.to_owned();
        let mut sorted = edits.clone();
        sorted.sort_by_key(|(offsets, _)| (offsets.start, !offsets.is_empty()));
        for (offsets, text) in sorted.iter().rev() {
            after.replace_range(offsets.clone(), text);
        }
        assert_eq!(after, "let 👋 = client; /* a *//* b */client();\nклиент");
        let back = back(&Rope::from(before), &edits);
        let mut taken_back = after.clone();
        for (offsets, text) in back.iter().rev() {
            taken_back.replace_range(offsets.clone(), text);
        }
        assert_eq!(taken_back, before);
    }

    /// The characters of `range` as the status bar counted them before step 13: one by one.
    fn counted(text: &str, range: Offsets<usize>) -> usize {
        text[range].chars().count()
    }

    #[test]
    fn ui7_the_status_counts_lines_utf16_units_and_characters() {
        let text = "a😀b\nсвет\r\nx";
        let rope = Rope::from(text);
        let emoji = text.find('😀').unwrap();
        let light = text.find('с').unwrap();
        // The caret after the emoji: line 1, column 4 in UTF-16 units.
        let status = CaretStatus::of(&rope, emoji + 4, &[(emoji + 4..emoji + 4, false)]);
        assert_eq!((status.line, status.column), (1, 4));
        assert_eq!((status.selected, status.carets), (0, 1));
        // A selection backwards from the end of `свет`, and one over the emoji.
        let selections = [
            (light..light + "свет".len(), true),
            (emoji..emoji + 4, false),
        ];
        let status = CaretStatus::of(&rope, light, &selections);
        assert_eq!((status.line, status.column), (2, 1));
        assert_eq!(status.selected, 5, "4 letters and an emoji");
        assert_eq!(status.carets, 2);
        let everything = CaretStatus::of(&rope, text.len(), &[(0..text.len(), false)]);
        assert_eq!(everything.selected, counted(text, 0..text.len()));
        assert_eq!((everything.line, everything.column), (3, 2));
    }

    /// Step 13 of stage 2: the status bar counted the characters from the start of the file to the ends
    /// of the selections in every frame, about 10 ms a frame in a file of 4.5 MB (criterion 3 of the
    /// acceptance). Now the place and the selected characters come from the indexes of the rope, so a
    /// file of 5 MB on one line and one of 100 000 lines, with everything selected, cost the same as a
    /// small one. Counted one by one, 200 times would be seconds; the bound leaves a machine busy with
    /// other builds a hundred times the room it needs.
    #[test]
    fn ui7_the_status_does_not_grow_with_the_file_nor_the_selection() {
        let one_line = "const x = \"ж😀\"; ".repeat(5 * 1024 * 1024 / 20);
        let lines = "let value = compute(42); // ok\n".repeat(100_000);
        for text in [one_line, lines] {
            let rope = Rope::from(text.as_str());
            let end = text.len();
            let middle = text.floor_char_boundary(end / 2);
            let all = [(0..end, false)];
            let expected = counted(&text, 0..end);
            let started = std::time::Instant::now();
            for _ in 0..100 {
                assert_eq!(CaretStatus::of(&rope, end, &all).selected, expected);
                let caret = CaretStatus::of(&rope, middle, &[(middle..middle, false)]);
                assert_eq!(caret.selected, 0);
            }
            let spent = started.elapsed();
            assert!(
                spent < std::time::Duration::from_millis(200),
                "200 counts in a file of {} bytes took {spent:?}",
                text.len()
            );
            let caret = CaretStatus::of(&rope, middle, &[(middle..middle, false)]);
            let before = &text[..middle];
            let line = before.matches('\n').count() + 1;
            let line_start = before.rfind('\n').map_or(0, |at| at + 1);
            let column = before[line_start..].encode_utf16().count() + 1;
            assert_eq!((caret.line as usize, caret.column as usize), (line, column));
        }
    }
}
