//! The documents of a window and their tabs: opening and closing, saving and saving by itself (ED-5), what
//! the disk says (ED-5), `.editorconfig` (ED-4) and the edits of several files at once (PL-7).

use std::{
    collections::{HashMap, HashSet},
    ops::Range as Offsets,
    rc::Rc,
    time::Duration,
};

use gpui_kit::{
    App, AppContext as _, Context, Entity, EntityId, ParentElement as _, SharedString, Styled as _,
    Subscription, WeakEntity, Window,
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
    ProjectWatcher,
    api::{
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
use webcyclone_ui::{MainWindow, commands};

use crate::{
    disk_news::{self, News, Question},
    document::{Document, DocumentUpdate, OnDisk, Opened},
    plugin::{CLOSE_TAB, ForWindow, KEEP_CHANGES, RELOAD_FROM_DISK, SAVE, SAVE_ALL},
    requests::EditorRequest,
    rope,
    services::Services,
    tab::{EditorTab, LeftTab},
};

/// Element ids of the buttons of the question whether to save a document that is closed.
pub const SAVE_CHANGES_ID: &str = "save-changes";
pub const DISCARD_CHANGES_ID: &str = "discard-changes";
pub const KEEP_OPEN_ID: &str = "keep-open";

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
    _window: Subscription,
}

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
        } = parts;
        let services = Services::new(store, calls, paths, settings, messages, editorconfigs);
        let tabs = cx.new(|cx| {
            let activation = cx.observe_window_activation(window, Self::on_activation);
            Self {
                main_window: main_window.downgrade(),
                services: Rc::new(services),
                by_name: HashMap::new(),
                tabs: HashMap::new(),
                groups: Vec::new(),
                subscriptions: HashMap::new(),
                _window: activation,
            }
        });
        // The task keeps the tabs: nobody else has to.
        let kept = tabs.clone();
        window
            .spawn(cx, async move |cx| {
                while let Ok(request) = requests.0.recv().await {
                    let done =
                        kept.update_in(cx, |tabs, window, cx| tabs.handle(request, window, cx));
                    if done.is_err() {
                        return; // the window is closed
                    }
                }
            })
            .detach();
        if let Some(watcher) = watcher {
            Self::follow_disk(&tabs, watcher, window, cx);
        }
        Self::add_commands(&tabs, cx);
        crate::actions::add_commands(&tabs, cx);
        commands::serve(main_thread, window, cx);
        tabs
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
        }
    }

    fn add_commands(tabs: &Entity<Self>, cx: &mut App) {
        type Action = fn(&mut EditorTabs, &mut Window, &mut Context<EditorTabs>);
        let commands: [(&str, Action); 5] = [
            (SAVE, |tabs, _, cx| tabs.save_active(cx)),
            (SAVE_ALL, |tabs, _, cx| tabs.save_all(cx)),
            (CLOSE_TAB, |tabs, window, cx| tabs.close_active(window, cx)),
            (KEEP_CHANGES, |tabs, _, cx| tabs.keep_changes(cx)),
            (RELOAD_FROM_DISK, |tabs, window, cx| {
                tabs.reload_from_disk(window, cx);
            }),
        ];
        for (id, action) in commands {
            let tabs = tabs.downgrade();
            let command = move |_, window: &mut Window, cx: &mut App| {
                // Without the window there is nothing to do it to.
                let _ = tabs.update(cx, |tabs, cx| action(tabs, window, cx));
                Ok(())
            };
            commands::add_main_thread_command(id, command, cx);
        }
        crate::language::add_commands(tabs.read(cx).services.clone(), cx);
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
                document.language(),
            )
        };
        self.subscriptions
            .insert(document.entity_id(), subscriptions);
        self.tabs.insert(document.entity_id(), tab);
        self.by_name.insert(name, document.clone());
        self.services.tell(language, DocumentEvent::Opened(record));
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
        let panel = tab.entity_id().into();
        let _ = self.main_window.update(cx, |main_window, cx| {
            main_window.select_tab(panel, window, cx);
        });
        document.update(cx, |document, cx| document.activate(cx));
        if let Some(place) = place {
            Self::select_place(document, place, cx);
        }
    }

    /// Selects a range of the document, the caret at its end.
    fn select_place(document: &Entity<Document>, place: Range, cx: &mut App) {
        let (editor, offsets) = {
            let document = document.read(cx);
            let text = document.editor().read(cx).text();
            let has_carriage_return = rope::carriage_returns(text, 0..text.len()) > 0;
            let start = rope::offset(text, place.start, has_carriage_return);
            let end = rope::offset(text, place.end, has_carriage_return);
            (document.editor().clone(), start..end.max(start))
        };
        editor.update(cx, |editor, cx| editor.set_selected_range(offsets, cx));
    }

    fn active(&self) -> Option<Entity<Document>> {
        let active = self.services.active()?;
        self.tabs
            .contains_key(&active.entity_id())
            .then_some(active)
    }

    fn close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(document) = self.active() {
            self.close(document, window, cx);
        }
    }

    /// Closes the tab of a document. Its changes are saved if the documents save themselves, otherwise
    /// the user is asked. The text of a file that is gone is never thrown away without a question.
    pub fn close(
        &mut self,
        document: Entity<Document>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (is_modified, is_deleted, has_conflict, name) = {
            let document = document.read(cx);
            let name = document.name().to_owned();
            let state = (document.is_modified(), document.is_deleted());
            (state.0, state.1, document.has_conflict(), name)
        };
        if !is_modified {
            return self.forget(&document, window, cx);
        }
        if self.services.autosaves(cx) && !is_deleted && !has_conflict {
            return self.save_and_close(document, window, cx);
        }
        self.ask_to_save(document, name, window, cx);
    }

    fn save_and_close(
        &mut self,
        document: Entity<Document>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let saving = document.update(cx, |document, cx| document.save(cx));
        cx.spawn_in(window, async move |this, cx| {
            // What cannot be written stays open: the user is told why.
            if saving.await {
                let _ = this.update_in(cx, |this, window, cx| this.forget(&document, window, cx));
            }
        })
        .detach();
    }

    fn ask_to_save(
        &mut self,
        document: Entity<Document>,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        let title = t!("close.title", name = name).into_owned();
        let question = t!("close.question").into_owned();
        window.open_dialog(cx, move |dialog, _, _| {
            let button =
                |id: &'static str, label: String| Button::new(id).label(label).tab_stop(false);
            let (save, discard) = (
                (this.clone(), document.clone()),
                (this.clone(), document.clone()),
            );
            let footer = DialogFooter::new()
                .child(
                    button(KEEP_OPEN_ID, t!("close.cancel").into_owned())
                        .ghost()
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .child(
                    button(DISCARD_CHANGES_ID, t!("close.discard").into_owned())
                        .outline()
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let (this, document) = &discard;
                            let _ = this.update(cx, |this, cx| this.forget(document, window, cx));
                        }),
                )
                .child(
                    button(SAVE_CHANGES_ID, t!("close.save").into_owned())
                        .primary()
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let (this, document) = &save;
                            let _ = this.update(cx, |this, cx| {
                                this.save_and_close(document.clone(), window, cx);
                            });
                        }),
                );
            dialog
                .title(div().child(SharedString::from(title.clone())))
                .child(div().text_sm().child(SharedString::from(question.clone())))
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
        let (name, language) = {
            let document = document.read(cx);
            (document.name().to_owned(), document.language())
        };
        self.by_name.remove(&name);
        let _ = self.main_window.update(cx, |main_window, cx| {
            main_window.close_tab(tab, window, cx);
        });
        self.services.store.remove(&name);
        self.services.tell(language, DocumentEvent::Closed(name));
    }

    // Saving.

    fn save_active(&mut self, cx: &mut Context<Self>) {
        if let Some(document) = self.active() {
            document
                .update(cx, |document, cx| document.save(cx))
                .detach();
        }
    }

    pub fn save_all(&mut self, cx: &mut Context<Self>) {
        for document in self.by_name.values() {
            document
                .update(cx, |document, cx| document.save(cx))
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

    /// Saves every document with changes, if the documents save themselves; the task ends when they are
    /// written. For quitting: `None` when there is nothing to wait for.
    pub fn save_before_quitting(&mut self, cx: &mut Context<Self>) -> Option<gpui_kit::Task<()>> {
        if !self.services.autosaves(cx) {
            return None;
        }
        let documents: Vec<_> = self.by_name.values().cloned().collect();
        let mut saving = Vec::new();
        for document in documents {
            let state = document.read(cx);
            if state.is_modified() && !state.is_deleted() && !state.has_conflict() {
                saving.push(document.update(cx, |document, cx| document.save(cx)));
            }
        }
        if saving.is_empty() {
            return None;
        }
        Some(cx.background_spawn(async move {
            for saving in saving {
                saving.await;
            }
        }))
    }

    fn on_activation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let documents: Vec<_> = self.by_name.values().cloned().collect();
        if window.is_window_active() {
            // Files outside of the project are not watched, and a watcher may miss something.
            for document in documents {
                self.check(document, Vec::new(), window, cx);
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
        let documents: Vec<_> = self.by_name.values().cloned().collect();
        let touched: Vec<_> = documents
            .into_iter()
            .filter(|document| {
                let name = document.read(cx).name();
                let is_in = |directory: &String| {
                    directory.is_empty() || name.starts_with(&format!("{directory}/"))
                };
                changes.everything || changed.contains(name) || changes.rescan.iter().any(is_in)
            })
            .collect();
        if touched.is_empty() {
            return;
        }
        let created: Vec<(String, Option<FileId>)> = changes
            .files
            .iter()
            .filter(|file| file.kind == ChangeKind::Created && file.id.is_some())
            .map(|file| (file.path.clone(), file.id))
            .collect();
        for document in touched {
            self.check(document, created.clone(), window, cx);
        }
    }

    /// Looks at the file of a document in the background.
    fn check(
        &mut self,
        document: Entity<Document>,
        created: Vec<(String, Option<FileId>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let question = {
            let state = document.read(cx);
            let on_disk = state.on_disk();
            let id = match on_disk {
                OnDisk::File { stamp, .. } => stamp.id,
                OnDisk::Deleted => None,
            };
            Question {
                name: state.name().to_owned(),
                file: state.file().clone(),
                version: state.version(),
                text: state.text().clone(),
                on_disk,
                id,
                created,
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
            News::Deleted => {
                if !document.read(cx).is_deleted() {
                    document.update(cx, |document, cx| document.set_deleted(cx));
                }
            }
            News::Renamed(name) => self.rename(&document, name, cx),
            News::Changed { read, edits } => {
                let state = document.read(cx);
                if state.is_saving() {
                    // Our own write, most likely: it is known when it ends.
                    self.check_later(document, window, cx);
                } else if state.is_modified() {
                    document.update(cx, |document, cx| document.set_conflict(read, cx));
                } else if state.version() != asked {
                    self.check(document, Vec::new(), window, cx);
                } else {
                    self.reload(&document, read, edits, window, cx);
                }
            }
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
                this.check(document, Vec::new(), window, cx);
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
        let language = document.read(cx).language();
        match reloaded {
            Ok(Some(change)) => self.services.tell(language, DocumentEvent::Changed(change)),
            Ok(None) => {}
            // An input method composes text: the next look decides.
            Err(_) => self.check_later(document.clone(), window, cx),
        }
    }

    /// The file of a document has another name on the disk: plugins hear that it was closed and opened.
    fn rename(&mut self, document: &Entity<Document>, name: String, cx: &mut Context<Self>) {
        let Ok(file) = self.services.paths.absolute(&name) else {
            return;
        };
        let old = document.read(cx).name().to_owned();
        let language = document.update(cx, |document, cx| document.rename(name.clone(), file, cx));
        self.by_name.remove(&old);
        self.by_name.insert(name, document.clone());
        self.services.tell(language, DocumentEvent::Closed(old));
        let (language, record) = {
            let document = document.read(cx);
            (document.language(), document.record())
        };
        self.services.tell(language, DocumentEvent::Opened(record));
        if self.services.is_active(document.entity_id()) {
            document.update(cx, |document, cx| document.activate(cx));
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
        let known = document.update(cx, |document, cx| document.take_conflict(cx));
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
                    document.update(cx, |document, cx| document.set_conflict(read, cx));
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
                changes.push((document.read(cx).language(), change));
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
            &'static str,
            webcyclone_core::api::documents::DocumentChange,
        )>,
    ) {
        for (language, change) in changes {
            self.services.tell(language, DocumentEvent::Changed(change));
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
                Some(Ok(Some(change))) => changes.push((other.read(cx).language(), change)),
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
                let is_untouched = disk::read_bytes(&change.file, &change.path)
                    .is_ok_and(|(bytes, _)| bytes == change.after);
                let written =
                    is_untouched && disk::write(&change.file, &change.before, &change.path).is_ok();
                match written {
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
    }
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
}
