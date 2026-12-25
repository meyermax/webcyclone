//! The notes TODO and FIXME (N40, NV-97, NV-98, NV-99, docs/decisions/0185). [`patterns`] says what a note is, out of the
//! settings; `code_view::todo` finds the notes of a text, and the text has them in a color here. The plugin `todo`
//! ([`plugin`]) lists the notes of the project ([`notes`]) in a tool window; what the window alone knows — the document in
//! front, the open and the recent files — it tells the plugin at the start of a frame ([`poll`]).

pub mod kept;
pub mod notes;
pub mod patterns;
pub mod plugin;

use std::{ops::Range, sync::Arc};

use rune::{Color, TextHighlight, Tx};
use webcyclone_core::{
    SettingsStore, Statuses,
    api::{commands::Argument, errors::ApiError, languages::Location},
};

use super::{Tab, bookmarks::plugin::text_of, plugin::PATH, tabs::preview, words};
use crate::window::State;
use notes::{Node, Scope};
use patterns::Patterns;

/// The colors of a note: the ones of the reference.
const DARK: u32 = 0x8b_b3_3d;
const LIGHT: u32 = 0x00_80_c9;
/// So long the window waits for a file that Autoscroll to Source opens, in seconds.
const OPENS_WITHIN: f64 = 2.;

/// What the window keeps for the notes.
#[derive(Default)]
pub struct InWindow {
    /// What a note is, as the settings say.
    pub patterns: Arc<Patterns>,
    /// The statuses that the tab of the changed files was shown with.
    statuses: Option<Arc<Statuses>>,
    /// Autoscroll to Source shows this note once its file is in front. With when that is too late.
    shows: Option<(Location, Option<f64>)>,
}

impl InWindow {
    pub fn follow(&mut self, settings: &SettingsStore) {
        self.patterns = Patterns::now(settings, &self.patterns);
    }
}

/// The start of a frame: the plugin hears what the window alone knows. The patterns are the ones of this frame already:
/// the reading of the texts follows them, and it comes before ([`super::parts::PARTS`]).
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let parts = &project.todo;
    let own = &mut s.editor.parts.todo;
    if let Some((note, until)) = &mut own.shows {
        let until = *until.get_or_insert(now + OPENS_WITHIN);
        let front = s.editor.front.filter(|id| {
            let mut tabs = s.editor.tabs.iter();
            tabs.any(|tab| tab.id == *id && tab.name == note.path)
        });
        let range = note.range;
        if front.is_some() || now >= until {
            own.shows = None;
        } else {
            tx.wake_at(until);
        }
        if let Some(front) = front {
            super::place_the_caret(&mut s.editor, front, range);
        }
    }
    let own = &mut s.editor.parts.todo;
    let front = s.editor.front.and_then(|id| {
        let tab = s.editor.tabs.iter().find(|tab| tab.id == id)?;
        Some(tab.name.as_str())
    });
    let is_seen = s.shell.shown.iter().any(|id| id == plugin::WINDOW);
    let mut notes = parts.lock();
    let mut is_new = is_seen && !notes.is_seen;
    notes.is_seen = is_seen;
    if !Arc::ptr_eq(&notes.patterns, &own.patterns) {
        notes.patterns = own.patterns.clone();
        notes.all_changed();
        is_new |= is_seen;
    }
    let scopes = s.editor.parts.scopes.all();
    if !Arc::ptr_eq(&notes.scopes, scopes) {
        notes.scopes = scopes.clone();
        is_new |= is_seen;
    }
    if is_seen {
        let listed = match (notes.shown.tab, notes.shown.scope) {
            (notes::Tab::Scope, Scope::Open) => {
                let tabs = s.editor.tabs.iter();
                tabs.map(|tab| tab.name.clone()).collect()
            }
            (notes::Tab::Scope, scope @ (Scope::Viewed | Scope::Changed)) => {
                let recent = s.editor.history.borrow().recent_files(None).into_iter();
                let recent = recent.filter(|file| scope == Scope::Viewed || file.is_edited);
                recent.map(|file| file.path).collect()
            }
            _ => Vec::new(),
        };
        is_new |= notes.told(front, listed);
        if notes.shown.tab == notes::Tab::Changes {
            let statuses = project.services.vcs.statuses();
            let last = own.statuses.replace(statuses.clone());
            is_new |= last.is_none_or(|last| !Arc::ptr_eq(&last, &statuses));
        }
    }
    drop(notes);
    if is_new {
        parts.refresh();
    }
    // The tree asks for its rows: nothing else is drawn anew.
    false
}

/// Does the command of the plugin that is about the editors: they show the note of a row in the tab of the preview, and
/// the focus stays in the tree. The commands of the rows the person went over come in any order: only the row that is
/// selected now counts.
pub fn run(s: &mut State, command: &str, args: &[Argument]) -> Option<Result<(), ApiError>> {
    if command != plugin::SHOW_IN_EDITOR {
        return None;
    }
    let notes = s.project.as_ref()?.todo.lock();
    let id = text_of(args, plugin::ELEMENT).filter(|id| notes.selected.as_deref() == Some(*id));
    let note = id.and_then(Node::of).and_then(|node| notes.place_of(&node));
    drop(notes);
    Some(note.map_or(Ok(()), |note| show_in_the_preview(s, note)))
}

/// The editors show a place in the tab of the preview, and the focus stays where it is: Autoscroll to Source of a tree.
pub(in crate::editor) fn show_in_the_preview(
    s: &mut State,
    place: Location,
) -> Result<(), ApiError> {
    let path = Argument::new(PATH, place.path.as_str());
    s.editor.parts.todo.shows = Some((place, None));
    preview::run(s, &[path])
}

/// The place of the selected note, of a file its first one: its code is shown beside the list.
pub fn selected_place(s: &State) -> Option<Location> {
    let node = Node::of(&s.tool_windows.selected_node(plugin::WINDOW)?)?;
    s.project.as_ref()?.todo.lock().place_of(&node)
}

/// The notes in sight, in their colors.
pub fn highlights(s: &State, tab: &Tab) -> Vec<TextHighlight> {
    let of_the_tab = &tab.parts.code_view;
    if of_the_tab.todos.is_empty() {
        return Vec::new();
    }
    let line = s.code_font.style().line_px();
    let height = s.editor.height.points_of(tab.id);
    let in_sight = words::in_sight(tab, &tab.rows(), line, height);
    let is_seen = |range: &Range<usize>| {
        let mut parts = in_sight.iter();
        parts.any(|part| range.start < part.end && part.start < range.end)
    };
    let color = if s.look.dark { DARK } else { LIGHT };
    let todos = of_the_tab.todos.iter();
    let lines = todos.flat_map(|todo| {
        let pattern = of_the_tab.patterns.get(todo.pattern);
        let color = pattern.and_then(|pattern| pattern.color).unwrap_or(color);
        let lines = std::iter::once(&todo.range).chain(&todo.more);
        lines.map(move |range| (range, color))
    });
    lines
        .filter(|(range, _)| is_seen(range))
        .map(|(range, color)| {
            TextHighlight::new(range.clone(), Color::TRANSPARENT)
                .color(Color::srgb(color))
                .pad(0.)
                .vpad(0.)
        })
        .collect()
}

#[cfg(test)]
mod tests;
