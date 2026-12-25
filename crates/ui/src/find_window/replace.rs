//! Replace All and Replace Selected of the tool window Find (N33, docs/decisions/0182): the places that Replace in Files
//! found are looked over in the window, the superfluous ones are excluded, and the others change at once. The list is what
//! the person was asked about, so there is no other question. What was replaced goes from the list, and the tab with its last
//! place; Undo is the one of Replace in Files.
//!
//! The lines stay as they are where something else changed them meanwhile, and so do the files of libraries.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::api::{errors::ApiError, languages::Location};

use super::{
    Found, What, change,
    found::Progress,
    searches::{Search, node_of},
    service,
};
use crate::{
    bell::{Inbox, answer_of},
    editor::{kinds::protection, language::windows::FIND_WINDOW},
    find_in_files::{
        replace::{done, foreign_left},
        rewrite::{self, Files, Made, Places, Rewrite},
    },
    window::State,
};

/// The files that are being changed for a tab.
pub struct Replacing {
    tab: u64,
    /// What the tab had then: it may be another search when the files are written.
    found: Arc<Found>,
    places: Vec<usize>,
    /// The files that were not as the search saw them already.
    outdated: HashSet<String>,
    /// How many files are not the person's own.
    foreign: usize,
    made: Inbox<Result<Made, ApiError>>,
}

/// The places of a tab that a command replaces: the ones of the selected row, or all of them, without the excluded ones.
/// Empty while there is nothing to replace, or not yet.
pub fn places(s: &State, search: &Search, selected: bool) -> Vec<usize> {
    let is_ready = search.replacement.is_some() && search.found().progress == Progress::Ended;
    let is_busy = s.find_window.replacing.is_some() || s.find_in_files.replacing().is_busy();
    if !is_ready || is_busy {
        return Vec::new();
    }
    if !selected {
        return search.included(None);
    }
    let node = s.tool_windows.selected_node(FIND_WINDOW);
    let row = node.as_deref().and_then(node_of);
    let row = row.filter(|(tab, _)| *tab == search.id);
    row.map_or_else(Vec::new, |(_, row)| search.included(Some(row)))
}

/// Replaces the matches of the tab in front. A search that was not made to replace opens in Replace in Files.
pub fn replace(s: &mut State, selected: bool, tx: &mut Tx) {
    let Some(shared) = service(s) else {
        return;
    };
    let front = shared.find.searches().front().cloned();
    let Some(search) = front else {
        return;
    };
    let What::Text(asked) = search.what().clone() else {
        return;
    };
    let Some(with) = search.replacement.clone() else {
        let nothing = super::Replacement {
            new: String::new(),
            keeps_case: false,
        };
        return crate::find_in_files::open_with(s, &asked, Some(nothing), tx);
    };
    let places = places(s, &search, selected);
    let rewrite = Rewrite::new(&asked, &with.new, with.keeps_case);
    let (Some(rewrite), false) = (rewrite, places.is_empty()) else {
        return;
    };
    let found = search.found().clone();
    let mut owners = HashMap::<&str, bool>::new();
    let is_own = |place: &&usize| {
        let path = found.places[**place].location.path.as_str();
        *owners
            .entry(path)
            .or_insert_with(|| !protection::is_protected(&s.editor, path))
    };
    let own: Vec<usize> = places.iter().filter(is_own).copied().collect();
    let foreign = owners.values().filter(|is_own| !**is_own).count();
    let locations = own.iter().map(|it| found.places[*it].location.clone());
    let locations: Vec<Location> = locations.collect();
    let Some(project) = s.project.clone() else {
        return;
    };
    // What was typed in the code beside the list is on the disk first.
    let written = s.beside.preview(FIND_WINDOW).and_then(|preview| {
        preview.flush(&project, &s.bell);
        preview.written()
    });
    let files = Files::of(&project);
    let made = answer_of(&project, &s.bell, async move {
        if let Some(written) = written {
            // It is never sent to: this is the end of the write.
            let _ = written.recv().await;
        }
        rewrite::make(files, rewrite, Places::Lines(locations)).await
    });
    s.find_window.replacing = Some(Replacing {
        tab: search.id,
        found,
        places: own,
        outdated: search.changed_files().clone(),
        foreign,
        made,
    });
}

/// The start of a frame. Whether something changed.
pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let answer = s.find_window.replacing.as_ref();
    let Some(made) = answer.and_then(|replacing| replacing.made.drain().pop()) else {
        return false;
    };
    let Some(replacing) = s.find_window.replacing.take() else {
        return false;
    };
    match made {
        Ok(made) => replaced(s, &replacing, made, tx),
        Err(error) => {
            if let Some(project) = &s.project {
                project.messages.command_failed(error);
            }
        }
    }
    true
}

fn replaced(s: &mut State, replacing: &Replacing, made: Made, tx: &mut Tx) {
    if let Some(preview) = s.beside.preview(FIND_WINDOW) {
        made.files
            .iter()
            .for_each(|file| preview.forget(file.path()));
    }
    let is_empty = take_from_the_list(s, replacing, &made);
    if is_empty {
        change(s, |searches| searches.close(replacing.tab), tx);
    }
    let mut more = Vec::new();
    match made.gone.len() {
        0 => {}
        1 => more.push(t!("find_window.gone_one").into_owned()),
        count => more.push(t!("find_window.gone_other", count = count).into_owned()),
    }
    if replacing.foreign > 0 {
        more.push(foreign_left(replacing.foreign));
    }
    done(s, made, &more);
}

/// What was replaced goes from the list, and the places after it move. Whether nothing is left of a tab that may close.
fn take_from_the_list(s: &State, replacing: &Replacing, made: &Made) -> bool {
    let Some(shared) = service(s) else {
        return false;
    };
    let mut searches = shared.find.searches();
    let search = searches.get_mut(replacing.tab);
    // Another search has the tab now.
    let Some(search) = search.filter(|it| Arc::ptr_eq(it.found(), &replacing.found)) else {
        return false;
    };
    let gone: HashSet<(&str, u32)> = made.gone.iter().map(line_of).collect();
    let changed: HashSet<&str> = made.files.iter().map(|file| file.path()).collect();
    let is_replaced = |place: &&usize| {
        let (path, line) = line_of(&replacing.found.places[**place].location);
        changed.contains(path) && !gone.contains(&(path, line))
    };
    let places: Vec<usize> = replacing
        .places
        .iter()
        .filter(is_replaced)
        .copied()
        .collect();
    for file in &made.files {
        let was_outdated = replacing.outdated.contains(file.path());
        search.rewritten(file.path(), file.hash(), was_outdated, |place| {
            file.moved(place)
        });
    }
    let is_pinned = search.is_pinned;
    drop(searches);
    let is_left = shared.find.remove_places(replacing.tab, &places);
    !is_left && !is_pinned && !places.is_empty()
}

/// The file and the line of a place: a line has one place.
fn line_of(place: &Location) -> (&str, u32) {
    (&place.path, place.range.start.line)
}
