//! The tool window Hierarchy (N28, NV-38, NV-39, NV-40, NV-41, docs/decisions/0186): who calls a function and whom it calls, what
//! is above a type and below it. The provider of the language is asked for one level at a time, when it is unfolded
//! ([`tree`]). The window does not wait for it: a level that takes long has a row that says so until it comes. The trees
//! of a file (N54, NV-191) — what it imports, who imports it — are read in the texts of the project ([`files`]).
//!
//! As in the reference, the window has no icon at the edge until it is needed for the first time.

mod files;
pub mod tree;

use std::{
    path::Path,
    sync::{Arc, MutexGuard, PoisonError},
    time::Duration,
};

use rune::{FileDialogOptions, Tx};
use rust_i18n::t;
use webcyclone_core::{
    Calls, ELEMENT, SettingsStore,
    api::{
        code_insight::{Hierarchy, HierarchyItem, TypeDirection, TypeMethod},
        commands::Argument,
        documents::Documents as _,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        languages::{Location, SymbolKind},
        manifest::Contribution,
        menus::{Menu as Menus, MenuItem},
        text::{Position, Range},
        tool_windows::{ContentKind, Dock, ToolWindow, ToolWindowEvent, TreeNode, WindowAction},
        values::Value,
    },
    language_of, write_whole,
};
use webcyclone_view_api::ContentTabs;

use self::tree::{Ask, Found, Options, Scope, Trees, View, What};
use super::{
    tools::{
        self,
        hierarchy::{ask_method, ask_tree},
    },
    windows::Shared,
};
use crate::{
    editor::{
        code_view::{
            menu::{self, Act, Item, Line, Menu, Place},
            settings::{choice, is_on},
        },
        follow_the_front, history, no_editor,
        refactor::moving::Services,
        text, todo,
    },
    projects,
    tool_windows::{self, TabsOfTree, action_key},
    window::State,
};

pub const WINDOW: &str = "editor.hierarchy";
/// Shows and hides the window.
pub const TOGGLE: &str = "editor.toggle-hierarchy";
/// The trees of the name at the caret.
pub const CALLS: &str = "editor.call-hierarchy";
pub const TYPES: &str = "editor.type-hierarchy";
/// The types around the one whose method the caret is in, with what each does with the method.
pub const METHOD: &str = "editor.method-hierarchy";
/// The trees of a file: of the row of the window Project, or of the one in front.
pub const IMPORTS: &str = "editor.import-hierarchy";
/// What the window does.
pub const VIEW_OPTIONS: &str = "editor.hierarchy-view-options";
pub const EXPAND_ALL: &str = "editor.hierarchy-expand-all";
pub const REFRESH: &str = "editor.hierarchy-refresh";
/// What is done with a row.
pub const JUMP: &str = "editor.hierarchy-jump-to-source";
pub const BASE_ON_THIS: &str = "editor.hierarchy-base-on-this";
/// Autoscroll to Source: the editors show the row that is selected.
pub const SHOW_IN_EDITOR: &str = "editor.hierarchy-show-in-editor";

/// The commands of the window, for where the focus is in it.
pub const IN_THE_WINDOW: [&str; 5] = [VIEW_OPTIONS, EXPAND_ALL, REFRESH, JUMP, BASE_ON_THIS];
/// The ones that are about a row.
pub const OF_A_ROW: [&str; 3] = [JUMP, BASE_ON_THIS, SHOW_IN_EDITOR];
pub const CONDITION: &str = "tool-window == editor.hierarchy";

pub const SCOPE: &str = "editor.hierarchy-scope";
pub const BY_NAME: &str = "editor.hierarchy-sort-alphabetically";
pub const TO_SOURCE: &str = "editor.hierarchy-autoscroll-to-source";

/// How long a level is waited for before a row says that it is on its way. The core waits 5 s for a level.
const PATIENCE: Duration = Duration::from_secs(3);
/// A class with more classes above it is a circle that the provider did not see.
const HIGHEST: usize = 100;

/// What the window of the project keeps.
#[derive(Default)]
pub struct Kept {
    /// A tree that a person asked for and the provider found.
    opens: Option<Opened>,
    is_there: bool,
    /// Why the file of Export to Text File is not there, as the thread that writes it says.
    refused: Option<async_channel::Receiver<String>>,
}

/// What a tree starts with.
#[derive(Clone, Debug)]
pub(in crate::editor) struct Opened {
    pub provider: String,
    pub base: HierarchyItem,
    pub hierarchy: Hierarchy,
    /// The tree is of this method of the type.
    pub method: Option<String>,
    /// The tree that is shown is asked for again.
    pub again: bool,
}

/// What the items of the menu of the window do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Look(View),
    Pin,
    Close,
    Export,
}

/// The tabs in the title of the window.
pub(crate) struct Tabs(pub Arc<Shared>);

impl TabsOfTree for Tabs {
    fn tabs(&self) -> ContentTabs {
        lock(&self.0).tabs()
    }

    fn select(&self, id: &str) {
        lock(&self.0).select(id);
        refresh(&self.0);
    }
}

fn lock(shared: &Shared) -> MutexGuard<'_, Trees> {
    let trees = &shared.hierarchies;
    trees.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Without the window there is nothing to show anew.
fn refresh(shared: &Shared) {
    let _ = shared.tool_windows.refresh(WINDOW.into(), None);
}

fn shared(s: &State) -> Option<Arc<Shared>> {
    s.editor.link.as_ref()?.windows.shared()
}

// What the window asks its plugin, on the threads of the core.

/// The rows of a level.
pub(super) async fn children(shared: &Arc<Shared>, row: Option<&str>) -> Vec<TreeNode> {
    let ask = lock(shared).ask(row);
    if let Some(ask) = ask {
        let (done, is_done) = async_channel::bounded::<()>(1);
        let asking = shared.clone();
        shared.runtime.spawn(Box::pin(async move {
            if let Some(base) = &ask.base {
                let class = class_of(&asking, base).await;
                lock(&asking).is_in_a_class(&ask, class);
            }
            let answer = answered(&asking, &ask).await;
            if let (Some(method), Ok(found)) = (&ask.method, &answer) {
                let methods = methods_of(&asking, &ask.provider, method, found).await;
                lock(&asking).does(&ask, methods);
            }
            let answer = answer.map_err(|error| error.message);
            let again = lock(&asking).came(&ask, answer);
            for row in again {
                let _ = asking.tool_windows.refresh(WINDOW.into(), row);
            }
            drop(done);
        }));
        let come = async {
            // Closed when the level is there.
            let _ = is_done.recv().await;
        };
        futures_lite::future::or(come, shared.runtime.timer(PATIENCE)).await;
    }
    lock(shared).level(row)
}

/// What the types of a level do with a method. One that the provider does not know has no word about it.
async fn methods_of(
    shared: &Shared,
    provider: &str,
    method: &str,
    found: &[Found],
) -> Vec<(String, TypeMethod)> {
    let mut methods = Vec::new();
    for (item, _) in found {
        let Ok(request) = shared.calls.hierarchy_method(provider, &item.data, method) else {
            continue;
        };
        if let Ok(does) = request.await {
            methods.push((item.data.clone(), does));
        }
    }
    methods
}

/// The class around a place, for the scope This Class. The file is open, or it is read.
async fn class_of(shared: &Shared, place: &Location) -> Option<Range> {
    let documents = &shared.documents;
    let content = match documents.text(place.path.clone()) {
        Some(open) => open.text,
        None => documents.read(place.path.clone()).await.ok()?,
    };
    tree::class_around(language_of(&place.path), &content, place.range.start)
}

async fn answered(shared: &Shared, ask: &Ask) -> Result<Vec<Found>, ApiError> {
    let calls: &Calls = &shared.calls;
    // They are there since the window is ([`add`]).
    let services = shared.files_of_the_project.get();
    match &ask.what {
        What::Imports(path) => match services {
            Some(services) => files::imports(services, path).await,
            None => Ok(Vec::new()),
        },
        What::Importers(path) => match services {
            Some(services) => files::importers(services, path).await,
            None => Ok(Vec::new()),
        },
        What::Calls(data, direction) => {
            let found = calls.hierarchy_calls(&ask.provider, data, *direction)?;
            let found = found.await?.into_iter();
            Ok(found.map(|call| (call.item, call.places)).collect())
        }
        What::Types(data, direction) => {
            let found = calls.hierarchy_types(&ask.provider, data, *direction)?;
            let found = found.await?.into_iter();
            Ok(found.map(|item| (item, Vec::new())).collect())
        }
        What::Line(base) => {
            let mut line = vec![base.clone()];
            while line.len() < HIGHEST {
                let data = &line[line.len() - 1].data;
                let above = calls.hierarchy_types(&ask.provider, data, TypeDirection::Supertypes);
                let mut above = above?.await?.into_iter();
                let is_new = |item: &HierarchyItem| {
                    let mut line = line.iter();
                    item.kind == SymbolKind::Class && line.all(|it| it.location != item.location)
                };
                match above.find(is_new) {
                    Some(class) => line.push(class),
                    None => break,
                }
            }
            line.reverse();
            Ok(line.into_iter().map(|item| (item, Vec::new())).collect())
        }
    }
}

/// Enter and a double click go to the place of a row. With Autoscroll to Source the editors show the one that is
/// selected.
pub(super) fn event(shared: &Shared, event: ToolWindowEvent) {
    match event {
        ToolWindowEvent::Activated(row) => jump(shared, &row),
        ToolWindowEvent::Selected(row) => {
            let mut trees = lock(shared);
            trees.went_to = Some(row.clone());
            if trees.options.to_source {
                drop(trees);
                let args = vec![Argument::new(ELEMENT, row)];
                if let Ok(call) = shared.calls.run_command(SHOW_IN_EDITOR, args) {
                    shared.runtime.spawn(Box::pin(async move {
                        let _ = call.await;
                    }));
                }
            }
        }
        _ => {}
    }
}

fn jump(shared: &Shared, row: &str) {
    let place = lock(shared).place_of(row);
    if let Some(place) = place {
        shared.open(&place);
    }
}

// What a person does, on the thread that draws.

/// Does a command of this module; `None`: it is not one.
pub(in crate::editor) fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    let row = args.iter().find_map(|arg| match &arg.value {
        Value::Text(row) if arg.name == ELEMENT => Some(row.as_str()),
        _ => None,
    });
    match command {
        CALLS | TYPES | METHOD => {
            if s.editor.front().is_none() {
                return Some(Err(no_editor(command)));
            }
            if s.editor.dirty {
                follow_the_front(&mut s.editor);
            }
            match command {
                CALLS => ask_tree(&mut s.editor, Hierarchy::Calls, None),
                TYPES => ask_tree(&mut s.editor, Hierarchy::Types, None),
                _ => ask_method(&mut s.editor),
            }
        }
        IMPORTS => {
            let front = || s.editor.front().map(|tab| tab.name.clone());
            let Some(path) = row.map(str::to_owned).or_else(front) else {
                return Some(Err(no_editor(command)));
            };
            open_files(s, &path);
        }
        TOGGLE => {
            if add(s)
                && let Some(shared) = shared(s)
            {
                let _ = shared.tool_windows.toggle(WINDOW.into());
            }
        }
        VIEW_OPTIONS => open_menu(s, tx),
        EXPAND_ALL => {
            if let Some(shared) = shared(s) {
                if let Some(tree) = lock(&shared).shown_mut() {
                    tree.unfold();
                }
                tool_windows::expand_all(s, WINDOW);
                refresh(&shared);
            }
        }
        REFRESH => renew(s),
        JUMP => {
            if let (Some(shared), Some(row)) = (shared(s), row) {
                jump(&shared, row);
            }
        }
        BASE_ON_THIS => {
            if let (Some(shared), Some(row)) = (shared(s), row) {
                base_on(&shared, row);
            }
        }
        SHOW_IN_EDITOR => {
            // The commands of the rows the person went over come in any order: only the last row counts.
            let place = shared(s).and_then(|shared| {
                let trees = lock(&shared);
                let row = row.filter(|row| trees.went_to.as_deref() == Some(*row))?;
                trees.place_of(row)
            });
            if let Some(place) = place {
                return Some(todo::show_in_the_preview(s, place));
            }
        }
        _ => return None,
    }
    Some(Ok(()))
}

/// The tree of what a file imports, in its window.
fn open_files(s: &mut State, path: &str) {
    if !history::is_of_the_project(path) {
        let outside = t!("editor.code_view.hierarchy.outside", name = path);
        return tools::say(&mut s.editor, outside.into_owned());
    }
    if s.editor.dirty {
        follow_the_front(&mut s.editor);
    }
    if !add(s) {
        return;
    }
    let Some(shared) = shared(s) else {
        return;
    };
    let base = files::file(path);
    let view = View::of(None, &base)[0];
    lock(&shared).open(String::new(), view, base);
    refresh(&shared);
    let _ = shared.tool_windows.show(WINDOW.into(), true);
}

/// A tree about what a row stands for, from the same side as far as it has it.
fn base_on(shared: &Shared, row: &str) {
    let mut trees = lock(shared);
    let Some((tree, item)) = trees.item_of(row) else {
        return;
    };
    let views = View::of(tree.view.hierarchy(), &item);
    let view = match views.contains(&tree.view) {
        true => tree.view,
        false => views[0],
    };
    let provider = tree.provider.clone();
    trees.open(provider, view, item);
    drop(trees);
    refresh(shared);
}

/// The name may be elsewhere by now: the provider is asked about the nearest one in the text, if that is open.
fn renew(s: &mut State) {
    let Some(shared) = shared(s) else {
        return;
    };
    let base = {
        let trees = lock(&shared);
        let tree = trees.shown();
        tree.map(|tree| (tree.base.clone(), tree.view.hierarchy()))
    };
    let Some((base, hierarchy)) = base else {
        return;
    };
    let Some(hierarchy) = hierarchy else {
        if let Some(tree) = lock(&shared).shown_mut() {
            tree.renew(None);
        }
        return refresh(&shared);
    };
    if s.editor.dirty {
        follow_the_front(&mut s.editor);
    }
    let mut tabs = s.editor.tabs.iter();
    let tab = tabs.find(|tab| tab.name == base.location.path);
    let place = tab.and_then(|tab| {
        let at = nearest(&tab.snapshot, &base.name, base.location.range.start)?;
        Some((tab.record(), at))
    });
    match place {
        Some((record, at)) => ask_tree(&mut s.editor, hierarchy, Some((record, at, base.name))),
        None => {
            if let Some(tree) = lock(&shared).shown_mut() {
                tree.renew(None);
            }
            refresh(&shared);
        }
    }
}

/// Where a name stands nearest to where it was.
fn nearest(content: &str, name: &str, was: Position) -> Option<Position> {
    let near = text::offset(content, was);
    let is_whole = |at: &usize| {
        let (before, after) = (&content[..*at], &content[at + name.len()..]);
        let is_of_a_name = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
        !before.ends_with(is_of_a_name) && !after.starts_with(is_of_a_name)
    };
    let places = content.match_indices(name).map(|(at, _)| at);
    let nearest = places.filter(is_whole).min_by_key(|at| at.abs_diff(near))?;
    Some(text::position(content, nearest))
}

/// The provider found what a person asked about.
pub(in crate::editor) fn heard(kept: &mut Kept, opened: Opened) {
    kept.opens = Some(opened);
}

/// The start of a frame: a tree that was found opens the window, and the settings are the ones of now. Whether something
/// changed.
pub(in crate::editor) fn poll(s: &mut State) -> bool {
    let refused = s.editor.parts.code_view.hierarchy.refused.as_ref();
    let refused = refused.and_then(|refused| refused.try_recv().ok());
    let is_refused = refused.is_some();
    if let Some(reason) = refused {
        s.editor.parts.code_view.hierarchy.refused = None;
        say_why(s, &reason);
    }
    follow(s) || is_refused
}

fn say_why(s: &mut State, reason: &str) {
    let what = t!("editor.code_view.hierarchy.title");
    tools::say(&mut s.editor, tools::failed(&what, reason));
}

fn follow(s: &mut State) -> bool {
    let opened = s.editor.parts.code_view.hierarchy.opens.take();
    let is_there = match &opened {
        Some(_) => add(s),
        None => s.editor.parts.code_view.hierarchy.is_there,
    };
    let Some(shared) = shared(s).filter(|_| is_there) else {
        return false;
    };
    if let Some(link) = &s.editor.link {
        let options = options(&link.settings);
        let mut trees = lock(&shared);
        if trees.options != options {
            trees.options = options;
            drop(trees);
            refresh(&shared);
        }
    }
    let Some(opened) = opened else {
        return false;
    };
    let mut trees = lock(&shared);
    let is_again = opened.again && trees.shown().is_some();
    if let Some(tree) = trees.shown_mut().filter(|_| is_again) {
        tree.renew(Some((opened.provider, opened.base)));
    } else if let Some(method) = opened.method {
        trees.open_method(opened.provider, opened.base, method);
    } else {
        let view = View::of(Some(opened.hierarchy), &opened.base)[0];
        trees.open(opened.provider, view, opened.base);
    }
    drop(trees);
    refresh(&shared);
    if !is_again {
        let _ = shared.tool_windows.show(WINDOW.into(), true);
    }
    true
}

fn options(settings: &SettingsStore) -> Options {
    Options {
        scope: Scope::named(&choice(settings, SCOPE)),
        by_name: is_on(settings, BY_NAME),
        to_source: is_on(settings, TO_SOURCE),
    }
}

/// The window is one of the windows of the project from now on. Whether it is.
fn add(s: &mut State) -> bool {
    if s.editor.parts.code_view.hierarchy.is_there {
        return true;
    }
    let Some(project) = &s.project else {
        return false;
    };
    let action = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    let window = ToolWindow {
        id: WINDOW.into(),
        title_key: "editor.code_view.hierarchy.title".into(),
        location: Dock::Right,
        icon: Some(Icon::Symbol(SymbolKind::Interface)),
        toggle_command: TOGGLE.into(),
        content: ContentKind::Tree,
        open_at_start: false,
        actions: vec![
            action(VIEW_OPTIONS, ActionIcon::Settings),
            action(REFRESH, ActionIcon::Refresh),
            action(EXPAND_ALL, ActionIcon::ExpandAll),
            action(crate::plugin::COLLAPSE_ALL, ActionIcon::CollapseAll),
        ],
    };
    let item = |command: &str, order| -> Contribution {
        MenuItem {
            command: command.into(),
            menu: Menus::ToolWindow(WINDOW.into()),
            group: 10,
            order,
        }
        .into()
    };
    for added in [window.into(), item(JUMP, 0), item(BASE_ON_THIS, 1)] {
        let is_added = project.registry.contribute("editor", added);
        // A refusal is a mistake of this module: there is no window then, and the tests see it.
        debug_assert!(is_added.is_ok(), "{:?}", is_added.as_ref().err());
        if is_added.is_err() {
            return false;
        }
    }
    if let Some(shared) = shared(s) {
        let _ = shared.files_of_the_project.set(Services {
            search: project.services.search.clone(),
            documents: shared.documents.clone(),
            paths: project.paths.clone(),
        });
    }
    s.editor.parts.code_view.hierarchy.is_there = true;
    true
}

/// View Options: from which side the tree is, which rows it has, and what is done with its tab.
fn open_menu(s: &mut State, tx: &mut Tx) {
    let Some(shared) = shared(s) else {
        return;
    };
    let shown = {
        let trees = lock(&shared);
        let tree = trees.shown();
        tree.map(|tree| (tree.view, tree.views(), tree.is_pinned))
    };
    let button = |title: String, is_checked, button| {
        Line::Item(Item {
            title,
            is_checked,
            act: Act::Hierarchy(button),
        })
    };
    let mut lines = Vec::new();
    if let Some((view, views, _)) = shown {
        let views = views.iter();
        lines.extend(views.map(|it| button(it.name(), *it == view, Button::Look(*it))));
        lines.push(Line::Separator);
    }
    let title = t!("editor.code_view.hierarchy.scope").into_owned();
    lines.push(Line::Title(title));
    lines.extend(Scope::ALL.map(|scope| {
        let title = match scope {
            Scope::All => t!("editor.code_view.choices.hierarchy_all"),
            Scope::Project => t!("editor.code_view.choices.hierarchy_project"),
            Scope::Tests => t!("editor.code_view.choices.hierarchy_tests"),
            Scope::File => t!("editor.code_view.choices.hierarchy_file"),
            Scope::Class => t!("editor.code_view.choices.hierarchy_class"),
        };
        menu::choice(s, title.into_owned(), SCOPE, scope.id())
    }));
    lines.push(Line::Separator);
    let by_name = t!("editor.code_view.hierarchy.by_name").into_owned();
    lines.push(menu::switch(s, by_name, BY_NAME));
    let to_source = t!("editor.code_view.hierarchy.to_source").into_owned();
    lines.push(menu::switch(s, to_source, TO_SOURCE));
    if let Some((.., is_pinned)) = shown {
        let title = |title: std::borrow::Cow<'_, str>| title.into_owned();
        lines.extend([
            Line::Separator,
            button(
                title(t!("editor.code_view.hierarchy.pin")),
                is_pinned,
                Button::Pin,
            ),
            button(
                title(t!("editor.code_view.hierarchy.close")),
                false,
                Button::Close,
            ),
            button(
                title(t!("editor.code_view.hierarchy.export")),
                false,
                Button::Export,
            ),
        ]);
    }
    let under = Place::Under(action_key(WINDOW, VIEW_OPTIONS));
    menu::open_of_window(s, WINDOW, Menu::new(under, lines), tx);
}

/// An item of the menu was chosen.
pub(in crate::editor) fn press(s: &mut State, button: Button, tx: &mut Tx) {
    let Some(shared) = shared(s) else {
        return;
    };
    let mut trees = lock(&shared);
    match button {
        Button::Look(view) => trees.look(view),
        Button::Pin => {
            if let Some(tree) = trees.shown_mut() {
                tree.is_pinned = !tree.is_pinned;
            }
        }
        Button::Close => trees.close(),
        Button::Export => {
            drop(trees);
            return export(&shared, tx);
        }
    }
    drop(trees);
    refresh(&shared);
}

/// Export to Text File: the levels that are known, as they are shown.
fn export(shared: &Arc<Shared>, tx: &mut Tx) {
    let trees = lock(shared);
    let options = trees.options;
    let tree = trees.shown();
    let Some((name, text)) = tree.map(|tree| (tree.base.name.clone(), tree.text(&options))) else {
        return;
    };
    drop(trees);
    let dialog = FileDialogOptions {
        title: t!("editor.code_view.hierarchy.export").into_owned(),
        file_name: Some(format!("{name}.txt")),
        ..FileDialogOptions::default()
    };
    tx.save_file(dialog, move |s: &mut State, chosen, _tx| {
        let path = match chosen {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => return say_why(s, &error.to_string()),
        };
        let (refuses, refused) = async_channel::bounded(1);
        s.editor.parts.code_view.hierarchy.refused = Some(refused);
        let bell = s.bell.clone();
        projects::aside(move || {
            let mut partial = path.clone().into_os_string();
            partial.push(".partial");
            if let Err(error) = write_whole(&path, Path::new(&partial), text.as_bytes()) {
                let _ = refuses.try_send(error.to_string());
                bell.ring();
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N28, NV-41: Refresh finds the name that moved, and not a part of a longer one.
    #[test]
    fn n28_nv41_the_name_nearest_to_where_it_was() {
        let text = "size\nresize sized\n\nfunction size() {}\nsize();\n";
        let at = |line, name| nearest(text, name, Position::new(line, 9));
        assert_eq!(at(1, "size"), Some(Position::new(0, 0)));
        assert_eq!(at(2, "size"), Some(Position::new(3, 9)));
        assert_eq!(at(30, "size"), Some(Position::new(4, 0)));
        assert_eq!(at(0, "gone"), None);
    }
}
