//! Recent Files (NAV-7): the files the user was in, the one before the current first, so that Enter goes
//! back to it. Typing filters them and keeps their order. Closed files are in it too and open again where
//! the caret was; an open document whose file is gone is marked, as its tab is. The list is the editor's:
//! the palette only shows it.

use std::rc::Rc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ModifiersChangedEvent, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity, Window,
    base::actions::Cancel,
    component::{
        ActiveTheme as _, IndexPath,
        command::{Command, CommandItem, CommandState},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;
use webcyclone_core::{
    api::{
        commands::{Argument, Commands as _},
        text::Position,
    },
    fuzzy_score,
};

use super::{
    file_structure::open_place,
    inspect::{OpenPalette, Row as InspectedRow},
    plugin::OPEN_FILE,
};
use crate::{commands::CommandRunner, main_window::MainWindow};

/// Element id of the palette.
pub const RECENT_FILES_ID: &str = "recent-files";
/// Where the palette says why there is nothing to choose.
pub const RECENT_FILES_NOTE_ID: &str = "recent-files-note";

const WIDTH: gpui_kit::Pixels = px(560.);

/// A file of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentFile {
    /// As the documents name it.
    pub path: String,
    /// Where the caret goes when it is opened again; `None` for an open document, which keeps its own.
    pub place: Option<Position>,
    /// It is open, and its file is not on the disk any more.
    pub is_deleted: bool,
}

/// Opens the palette with the files, the last one first. Returns it, so that files can be taken out of it
/// while it is open.
pub fn open_recent_files(
    main_window: &mut MainWindow,
    files: Vec<RecentFile>,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> Entity<RecentFiles> {
    if let Some(open) = main_window.palette::<RecentFiles>()
        && open.read(cx).switcher.is_none()
    {
        return open;
    }
    open(main_window, files, None, window, cx)
}

/// Opens the Switcher (UI-3): the open files, the last one first and the one before it highlighted. When it
/// is open already, the next file is highlighted. With Shift held (Ctrl+Shift+Tab) it goes the other way: it
/// opens with the last row highlighted and goes up. Opened by keys with Ctrl, it opens the highlighted file
/// when Ctrl is let go.
pub fn open_switcher(
    main_window: &mut MainWindow,
    files: Vec<RecentFile>,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) {
    let back = window.modifiers().shift;
    if let Some(open) = main_window.palette::<RecentFiles>()
        && open.read(cx).switcher.is_some()
    {
        open.update(cx, |switcher, cx| switcher.highlight_next(back, window, cx));
        return;
    }
    let held = window.modifiers().control;
    let palette = open(main_window, files, Some(Switcher { held }), window, cx);
    palette.update(cx, |switcher, _| {
        let rows = switcher.shown.len();
        let first = if back { rows.saturating_sub(1) } else { 1 };
        switcher.highlighted = (rows > 1).then_some(first).or(switcher.highlighted);
    });
}

fn open(
    main_window: &mut MainWindow,
    files: Vec<RecentFile>,
    switcher: Option<Switcher>,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> Entity<RecentFiles> {
    main_window.close_palette(window, cx);
    let this = cx.weak_entity();
    let runner = main_window.runner().clone();
    let palette = cx.new(|cx| RecentFiles::new(this, runner, files, switcher, window, cx));
    main_window.open_palette(palette.clone(), WIDTH, window, cx);
    palette
}

/// What the palette is when it is the Switcher.
#[derive(Clone, Copy, Debug)]
struct Switcher {
    /// Ctrl is held down: letting it go opens the highlighted file.
    held: bool,
}

pub struct RecentFiles {
    main_window: WeakEntity<MainWindow>,
    runner: CommandRunner,
    files: Vec<RecentFile>,
    palette: Entity<CommandState>,
    query: SharedString,
    /// What is drawn, as indices of `files`; `on_confirm` takes the file from here.
    shown: Rc<[usize]>,
    /// The row to highlight after the next frame.
    highlighted: Option<usize>,
    refusal: Option<SharedString>,
    /// It is the Switcher.
    switcher: Option<Switcher>,
}

impl RecentFiles {
    fn new(
        main_window: WeakEntity<MainWindow>,
        runner: CommandRunner,
        files: Vec<RecentFile>,
        switcher: Option<Switcher>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            main_window,
            runner,
            files,
            palette: cx.new(|cx| CommandState::new(window, cx)),
            query: SharedString::default(),
            shown: Rc::from([]),
            highlighted: None,
            refusal: None,
            switcher,
        };
        this.find();
        this
    }

    /// Takes out files that are not on the disk any more. The highlighted one stays, if it is not one of
    /// them.
    pub fn forget(&mut self, gone: &[String], cx: &mut Context<Self>) {
        let highlighted = self.palette.read(cx).selected_index();
        let highlighted = highlighted.and_then(|index| self.shown.get(index.row));
        let highlighted = highlighted.map(|&file| self.files[file].path.clone());
        self.files.retain(|file| !gone.contains(&file.path));
        self.find();
        let row = highlighted.and_then(|path| {
            let mut shown = self.shown.iter();
            shown.position(|&file| self.files[file].path == path)
        });
        self.highlighted = row.or(self.highlighted);
        cx.notify();
    }

    /// The files that match the query, in the order of the list; the first one is highlighted.
    fn find(&mut self) {
        let query = self.query.trim();
        let files = self.files.iter().enumerate();
        let shown =
            files.filter(|(_, file)| query.is_empty() || fuzzy_score(query, &file.path).is_some());
        self.shown = shown.map(|(index, _)| index).collect();
        self.highlighted = (!self.shown.is_empty()).then_some(0);
    }

    fn on_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = SharedString::new(query);
        self.refusal = None;
        self.find();
        cx.notify();
    }

    /// Opens the file; one that is closed opens where the caret was.
    fn open(&mut self, file: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.files.get(file).cloned() else {
            return;
        };
        let opened = match file.place {
            Some(place) => open_place(&self.runner, file.path, place),
            None => {
                let path = Argument::new("path", file.path);
                self.runner.execute(OPEN_FILE.into(), vec![path])
            }
        };
        match opened {
            Ok(()) => self.close(window, cx),
            Err(error) => {
                self.refusal = Some(t!("recent_files.refused", reason = error.message).into());
                cx.notify();
            }
        }
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.main_window.update(cx, |main_window, cx| {
            main_window.close_palette(window, cx);
        });
    }

    /// The Switcher is asked again: the next row is highlighted, after the last one the first; `back`, the
    /// row before, before the first one the last.
    fn highlight_next(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.shown.len();
        if rows == 0 {
            return;
        }
        let row = self
            .palette
            .read(cx)
            .selected_index()
            .map_or(0, |index| index.row);
        let next = if back { row + rows - 1 } else { row + 1 };
        self.highlight(next % rows, window, cx);
        cx.notify();
    }

    /// Ctrl is let go in the Switcher that it opened: the highlighted file opens.
    fn on_modifiers(&mut self, control: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(switcher) = &mut self.switcher else {
            return;
        };
        if control {
            switcher.held = true;
            return;
        }
        if !std::mem::take(&mut switcher.held) {
            return;
        }
        let row = self
            .palette
            .read(cx)
            .selected_index()
            .map(|index| index.row);
        match row.and_then(|row| self.shown.get(row).copied()) {
            Some(file) => self.open(file, window, cx),
            None => self.close(window, cx),
        }
    }

    /// The palette keeps the row it had, which may be another file now.
    fn highlight(&self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.palette.update(cx, |palette, cx| {
            palette.set_selected_index(Some(IndexPath::new(row)), window, cx);
        });
    }

    fn note(&self) -> Option<SharedString> {
        if let Some(refusal) = &self.refusal {
            return Some(refusal.clone());
        }
        if !self.shown.is_empty() {
            return None;
        }
        Some(match (self.files.is_empty(), self.switcher.is_some()) {
            (true, true) => t!("recent_files.no_open_files").into(),
            (true, false) => t!("recent_files.none").into(),
            (false, _) => t!("recent_files.nothing").into(),
        })
    }

    pub(crate) fn inspect(&self) -> OpenPalette {
        let rows = self.shown.iter().map(|&file| InspectedRow {
            label: self.files[file].path.clone(),
            depth: 0,
            is_deleted: self.files[file].is_deleted,
        });
        OpenPalette {
            name: match self.switcher {
                Some(_) => "Switcher",
                None => "Recent Files",
            },
            rows: rows.collect(),
            note: self.note().map(|note| note.to_string()),
        }
    }

    fn item(file: &RecentFile) -> CommandItem {
        let path = SharedString::from(file.path.clone());
        let (directory, name) = match file.path.rsplit_once('/') {
            Some((directory, name)) => (Some(SharedString::from(directory.to_owned())), name),
            None => (None, file.path.as_str()),
        };
        let name = SharedString::from(name.to_owned());
        let is_deleted = file.is_deleted;
        CommandItem::new().label(path).child(move |_, cx| {
            let muted = cx.theme().muted_foreground;
            div()
                .text_size(crate::look::TEXT_SIZE)
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_none()
                        .when(is_deleted, |name| name.line_through().text_color(muted))
                        .child(name.clone()),
                )
                .children(directory.clone().map(|directory| {
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(muted)
                        .child(directory)
                }))
        })
    }
}

impl Focusable for RecentFiles {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.palette.focus_handle(cx)
    }
}

impl Render for RecentFiles {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(row) = self.highlighted.take() {
            // The palette knows the new rows after this frame.
            cx.defer_in(window, move |this, window, cx| {
                this.highlight(row, window, cx)
            });
        }
        let this = cx.weak_entity();
        let shown = self.shown.clone();
        let items: Vec<_> = shown
            .iter()
            .map(|&file| Self::item(&self.files[file]))
            .collect();
        let note = self.note();
        let muted = cx.theme().muted_foreground;
        let palette = Command::new(&self.palette)
            .items(items)
            .filterable(false)
            .bordered(false)
            .rounded(cx.theme().radius_lg)
            .max_h(px(420.))
            .placeholder(t!("recent_files.placeholder"))
            .empty(|_, _, _| div())
            .on_query({
                let this = this.clone();
                move |query, _, cx| {
                    let _ = this.update(cx, |this, cx| this.on_query(query, cx));
                }
            })
            .on_confirm(move |index, window, cx| {
                if let Some(&file) = shown.get(index.row) {
                    let _ = this.update(cx, |this, cx| this.open(file, window, cx));
                }
            });
        let title = match self.switcher {
            Some(_) => t!("commands.switcher"),
            None => t!("commands.recent_files"),
        };
        div()
            .id(RECENT_FILES_ID)
            .test_support()
            .aria_label(SharedString::from(title))
            .on_modifiers_changed(
                cx.listener(|this, event: &ModifiersChangedEvent, window, cx| {
                    this.on_modifiers(event.modifiers.control, window, cx);
                }),
            )
            // The palette itself would first clear the query.
            .capture_action(cx.listener(|this, _: &Cancel, window, cx| {
                cx.stop_propagation();
                this.close(window, cx);
            }))
            .child(palette)
            .children(note.map(|note| {
                div()
                    .id(RECENT_FILES_NOTE_ID)
                    .test_support()
                    .aria_label(note.clone())
                    .px_4()
                    .py_3()
                    .text_size(crate::look::TEXT_SIZE)
                    .text_color(muted)
                    .child(note)
            }))
    }
}
