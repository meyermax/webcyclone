//! The tabs of the files of a project as the user left them, and opening them again in the next run (REL-3,
//! docs/decisions/0041): the files in the order of their tabs, the caret and the scroll of each, the
//! current one. Only the files of the project are kept; the text itself is the one on the disk.

use std::path::Path;

use gpui_kit::{App, AppContext as _, Entity, EntityId, Pixels, Point, Task, Window, point, px};
use webcyclone_core::{
    ErrorCode, ProjectPaths,
    api::text::Position,
    documents::{
        disk,
        editorconfig::{DEFAULT_INDENTATION, EditorConfigs},
    },
};
use webcyclone_ui::editor_area::EditorLayout;

use super::EditorTabs;
use crate::document::{Document, Opened};

/// A tab of a file of the project.
#[derive(Clone, Debug, PartialEq)]
pub struct TabPlace {
    /// The name of the file, relative to the root of the project, `/` between the names.
    pub path: String,
    /// Where the caret is: the line and the UTF-16 unit in it, both from 0.
    pub caret: Position,
    /// How far the editor is scrolled, in pixels: both 0 or less, as gpui-kit counts them.
    pub scroll: (f32, f32),
}

/// The tabs of the files of the project, in the order of the tabs (split after split), and the current one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabPlaces {
    pub tabs: Vec<TabPlace>,
    /// The path of the tab of the editor that has the focus or had it last.
    pub active: Option<String>,
}

impl EditorTabs {
    /// The tabs of the files of the project now. A file outside of the project is not among them: the next
    /// run opens nothing outside of the projects.
    pub fn places(&self, cx: &App) -> TabPlaces {
        let mut names = Vec::new();
        if let Some(main_window) = self.main_window.upgrade()
            && let Some(layout) = main_window.read(cx).editor_layout(cx)
        {
            names_of(&layout, &mut names);
        }
        let of_the_project = |name: &&String| !Path::new(name.as_str()).is_absolute();
        let tabs = names.iter().filter(of_the_project).filter_map(|name| {
            let document = self.by_name.get(name)?;
            Some(self.place_of(name, document, cx))
        });
        let active = self
            .active()
            .map(|document| document.read(cx).name().to_owned());
        TabPlaces {
            tabs: tabs.collect(),
            active: active.filter(|name| !Path::new(name).is_absolute()),
        }
    }

    fn place_of(&self, name: &str, document: &Entity<Document>, cx: &App) -> TabPlace {
        // A tab that has not been drawn since it was opened again keeps the scroll it was given: the editor
        // takes it only when it lays its text out.
        let reopened = self.reopened.get(&document.entity_id());
        let document = document.read(cx);
        let editor = document.editor().read(cx);
        let caret = document.position(editor.cursor());
        let scroll = match (editor.visible_row_range(), reopened) {
            (None, Some(scroll)) => *scroll,
            _ => editor.scroll_offset(),
        };
        TabPlace {
            path: name.to_owned(),
            caret,
            scroll: (scroll.x.into(), scroll.y.into()),
        }
    }

    /// Opens the files of `places` that are still files of the project, in their order, each with its caret
    /// and scroll, and brings the current one to the front; when its file is gone, the one next to it. The
    /// files are read in the background (AR-4). A file that is not there, is not a text, or whose name leads
    /// out of the project — `..`, an absolute name, a symbolic link to outside — is not opened, and nobody is
    /// asked or told: the user sees the tabs that could be opened. A file that is open already stays as it
    /// is. A caret beyond the end of a file that changed meanwhile is at its end.
    ///
    /// The task ends when the tabs are open, with the tabs that could not be read for another reason than
    /// that their file is gone: the root of the project cannot be reached (a disk that is away), or the disk
    /// refuses to read the file. They are not the user's choice, so the next run tries them again
    /// (docs/decisions/0044). When the window closes first, every tab is one of them.
    pub fn reopen(
        this: &Entity<Self>,
        places: TabPlaces,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<Vec<TabPlace>> {
        if places.tabs.is_empty() {
            return Task::ready(Vec::new());
        }
        let services = this.read(cx).services.clone();
        let (paths, editorconfigs) = (services.paths.clone(), services.editorconfigs.clone());
        let TabPlaces { tabs, active } = places;
        let wanted = active.and_then(|active| tabs.iter().position(|tab| tab.path == active));
        let reading = cx.background_spawn(async move {
            let root = paths.root().canonicalize().ok();
            let (mut read, mut kept) = (Vec::new(), Vec::new());
            for (index, place) in tabs.into_iter().enumerate() {
                match self::read(&paths, root.as_deref(), &editorconfigs, &place.path) {
                    Ok(opened) => read.push((index, opened, place)),
                    Err(NotRead::Gone) => {}
                    Err(NotRead::Unreachable) => kept.push(place),
                }
            }
            (read, kept)
        });
        let tabs = this.downgrade();
        window.spawn(cx, async move |cx| {
            let (read, mut kept) = reading.await;
            let places: Vec<TabPlace> = read.iter().map(|(_, _, place)| place.clone()).collect();
            // The window may be closed meanwhile: then nothing is opened, and nothing is forgotten.
            let opened = tabs.update_in(cx, |tabs, window, cx| {
                tabs.put_back(read, wanted, window, cx);
            });
            if opened.is_err() {
                kept.extend(places);
            }
            kept
        })
    }

    /// `active`: the index of the current tab among the ones asked for.
    fn put_back(
        &mut self,
        read: Vec<(usize, Opened, TabPlace)>,
        active: Option<usize>,
        window: &mut Window,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        let mut opened = Vec::new();
        for (index, file, place) in read {
            if self.by_name.contains_key(&place.path) {
                continue; // the user opened it meanwhile
            }
            self.open(file, None, window, cx);
            let Some(document) = self.by_name.get(&place.path).cloned() else {
                continue; // the window is closing
            };
            let offset = document.read(cx).offset(place.caret);
            let scroll = point(px(place.scroll.0), px(place.scroll.1));
            let editor = document.read(cx).editor().clone();
            editor.update(cx, |editor, cx| {
                editor.set_selected_range_with_direction(offset..offset, false, cx);
                editor.set_scroll_offset(scroll, cx);
            });
            self.reopened.insert(document.entity_id(), scroll);
            opened.push((index, document));
        }
        // The current one; when it could not be opened, the one after it, else the one before it.
        let front = match active {
            Some(active) => {
                let after = opened.iter().find(|(index, _)| *index >= active);
                after.or(opened.last())
            }
            None => opened.last(),
        };
        if let Some((_, document)) = front.cloned() {
            // After the tabs have said that they joined the area: each one makes itself the current one then.
            cx.defer_in(window, move |this, window, cx| {
                this.select(&document, None, window, cx);
            });
        }
    }

    /// Forgets the scroll a tab was opened with, once it is closed.
    pub(super) fn forget_reopened(&mut self, document: EntityId) {
        self.reopened.remove(&document);
    }
}

/// The scroll that a tab was given when it was opened again, by its document.
pub(super) type Reopened = std::collections::HashMap<EntityId, Point<Pixels>>;

/// The names of the tabs, split after split.
fn names_of(layout: &EditorLayout, names: &mut Vec<String>) {
    match layout {
        EditorLayout::Tabs { names: tabs, .. } => names.extend(tabs.iter().cloned()),
        EditorLayout::Split { children, .. } => {
            for child in children {
                names_of(child, names);
            }
        }
    }
}

/// Why the file of a tab is not opened again.
#[derive(Debug, PartialEq)]
enum NotRead {
    /// It is not a text file of the project any more: not there while its project is, not a text, a name
    /// that leads out of the project. The tab is gone.
    Gone,
    /// The root of the project cannot be reached, or the disk refuses to read the file: it may be there
    /// once the disk is. The tab is kept for the next run.
    Unreachable,
}

/// The file of a tab, read, if it is a text file of the project: its name is a name of the project, and
/// the file it leads to, links followed, is inside the real root.
fn read(
    paths: &ProjectPaths,
    real_root: Option<&Path>,
    editorconfigs: &EditorConfigs,
    name: &str,
) -> Result<Opened, NotRead> {
    if name.is_empty() || Path::new(name).is_absolute() {
        return Err(NotRead::Gone);
    }
    let file = paths.resolve(name).map_err(|_| NotRead::Gone)?;
    // Without the root nothing of the project can be told apart from a disk that is away.
    let real_root = real_root.ok_or(NotRead::Unreachable)?;
    let real = file.canonicalize().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => NotRead::Gone,
        _ => NotRead::Unreachable,
    })?;
    if !real.starts_with(real_root) || !real.is_file() {
        return Err(NotRead::Gone);
    }
    let read = disk::read(&file, name).map_err(|error| {
        match error.code == ErrorCode::DocumentsUnreadable.as_str() {
            true => NotRead::Unreachable,
            false => NotRead::Gone,
        }
    })?;
    let properties = editorconfigs.properties(&file);
    Ok(Opened {
        name: name.to_owned(),
        file,
        read,
        indent: properties.indent(DEFAULT_INDENTATION),
        end_of_line: properties.end_of_line,
    })
}
