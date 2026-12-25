//! The bookmarks (N39, NV-92, NV-93, NV-94, docs/decisions/0185): a line of a file that the person marked, with a
//! description and a digit or a letter that goes to it, if they gave them. They are in lists ([`model`]), they go with
//! the edits and the names of their files (the history of the editors tells them), and the next run has them ([`kept`]).
//! The plugin `bookmarks` ([`plugin`]) has the commands, the tool window and the popup; [`margin`] draws the marks
//! before the text, [`signs`] is the card where a digit or a letter is chosen. A file, a folder and the open tabs are marked
//! too (N54, NV-95, docs/decisions/0186); [`branches`] has a set for each branch of git.

pub mod branches;
pub mod kept;
pub mod margin;
pub mod model;
pub mod plugin;
pub mod signs;

use std::collections::HashMap;

use rust_i18n::t;
use webcyclone_core::api::{
    commands::Argument,
    errors::ApiError,
    languages::Location,
    pick_lists::PickAnchor,
    storage::Store,
    text::Position,
    texts::{Message, MessageArgument},
};

use super::{
    Editor, Tab, caret_of, follow_the_front,
    history::{self, places::Place},
};
use crate::{
    bell::Bell, editor::code_view::settings::is_on, key_contexts::ProjectElement, project::Project,
    window::State,
};
use kept::Kept;
use model::Of;
use plugin::{Node, Parts};

/// What the window keeps for the bookmarks of its project.
#[derive(Default)]
pub struct InWindow {
    /// The card where a sign is chosen, while it is open.
    pub signs: Option<signs::Signs>,
    reading: Reading,
    /// The version of the text of each tab, and of the bookmarks, whose lines the bookmarks know.
    learnt: HashMap<u64, (u32, u64)>,
    /// The version of the bookmarks that the store has.
    saved: u64,
    /// What the tool window was last told of.
    shown: (u64, u64),
    branches: branches::Branches,
}

/// How far the window is with the bookmarks of the last run.
#[derive(Default)]
enum Reading {
    #[default]
    NotAsked,
    Asked(async_channel::Receiver<Result<Option<String>, ApiError>>),
    /// They are there, and new ones are kept.
    Done,
    /// They cannot be kept: a newer program wrote them, or the store cannot be read.
    NotKept,
}

/// Asks for the bookmarks of the last run, on a thread of the core.
fn ask(project: &Project, bell: &Bell) -> Reading {
    let (sender, answer) = async_channel::bounded(1);
    let (storage, bell) = (project.bookmarks.host.storage.clone(), bell.clone());
    project.runtime.spawn(Box::pin(async move {
        // The store answers from memory once it was read: a flush waits for it.
        let read = match storage.flush(Store::Project).await {
            Ok(()) => storage.get(Store::Project, kept::KEY.into()),
            Err(error) => Err(error),
        };
        let _ = sender.try_send(read);
        bell.ring();
    }));
    Reading::Asked(answer)
}

fn newer() -> ApiError {
    ApiError {
        code: "bookmarks.newer".into(),
        place: "the bookmarks of the project".into(),
        message:
            "a newer version of the program wrote them: this one neither shows nor changes them"
                .into(),
        expected: "bookmarks of this version or of an older one".into(),
        fix: "open the project with the newer version".into(),
        source: None,
    }
}

/// The start of a frame: the bookmarks of the last run come, the lines of the open documents are learnt, what changed is
/// kept and shown. Whether the window has to be built again.
pub fn poll(s: &mut State) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let Parts {
        bookmarks, host, ..
    } = &project.bookmarks;
    let own = &mut s.editor.parts.bookmarks;
    let mut bookmarks = bookmarks.lock();
    if let Reading::NotAsked = own.reading {
        own.reading = ask(project, &s.bell);
    }
    if let Reading::Asked(answer) = &own.reading
        && let Ok(answer) = answer.try_recv()
    {
        let text = answer.map(|text| kept::read(text.as_deref()));
        own.reading = match text {
            Ok(Kept::Nothing) => Reading::Done,
            Ok(Kept::Read(kept)) => {
                if !bookmarks.put_back(kept) {
                    own.saved = bookmarks.version();
                }
                Reading::Done
            }
            Ok(Kept::Newer) => {
                project.messages.command_failed(newer());
                Reading::NotKept
            }
            Err(error) => {
                project.messages.command_failed(error);
                Reading::NotKept
            }
        };
    }
    if let (Reading::Done, Some(link)) = (&own.reading, &s.editor.link) {
        let is_on = is_on(&link.settings, branches::BY_BRANCH);
        let switched = branches::poll(&mut own.branches, project, &s.bell, &mut bookmarks, is_on);
        if let Err(error) = switched {
            project.messages.command_failed(error);
        }
    }
    for tab in &s.editor.tabs {
        let now = (tab.version, bookmarks.version());
        if own.learnt.get(&tab.id) == Some(&now) {
            continue;
        }
        bookmarks.learn(&tab.name, |line| line_of(tab, line as usize));
        own.learnt
            .insert(tab.id, (tab.version, bookmarks.version()));
    }
    if bookmarks.version() != own.saved && matches!(own.reading, Reading::Done) {
        own.saved = bookmarks.version();
        let text = kept::written(&bookmarks);
        let kept = host
            .storage
            .set(Store::Project, kept::KEY.into(), Some(text));
        if let Err(error) = kept {
            project.messages.command_failed(error);
        }
    }
    let is_new = std::mem::replace(&mut own.shown, bookmarks.shown()) != bookmarks.shown();
    if is_new {
        // Without the window there is nothing to show anew.
        let _ = host.tool_windows.refresh(plugin::WINDOW.into(), None);
    }
    is_new
}

/// What stands in a line; nothing past the end of the text.
fn line_of(tab: &Tab, line: usize) -> &str {
    if line >= tab.lines {
        return "";
    }
    let text = &tab.snapshot[tab.start_of(line)..];
    text.split('\n').next().unwrap_or_default()
}

/// A tab is gone.
pub fn closed(editor: &mut Editor, id: u64) {
    let own = &mut editor.parts.bookmarks;
    own.learnt.remove(&id);
    own.signs.take_if(|signs| signs.tab == id);
}

/// The line of the caret of the person, with what was typed until now.
fn here(editor: &mut Editor) -> Option<(String, u32)> {
    follow_the_front(editor);
    let tab = editor.front()?;
    Some((tab.name.clone(), caret_of(tab).line))
}

/// Does a command of the plugin; `None`: it is not one that the window does.
pub fn run(s: &mut State, command: &str, args: &[Argument]) -> Option<Result<(), ApiError>> {
    if !plugin::is_window_command(command) {
        return None;
    }
    let parts = s.project.as_ref()?.bookmarks.clone();
    let element = plugin::text_of(args, plugin::ELEMENT).and_then(Node::of);
    let text = plugin::text_of(args, plugin::TEXT).unwrap_or_default();
    Some(match command {
        plugin::TOGGLE => {
            if let Some((path, line)) = here(&mut s.editor) {
                parts.bookmarks.lock().toggle(&path, line);
            }
            Ok(())
        }
        plugin::TOGGLE_WITH_MNEMONIC => {
            signs::open(s);
            Ok(())
        }
        plugin::NEXT => step(s, &parts, true),
        plugin::PREVIOUS => step(s, &parts, false),
        plugin::EDIT_DESCRIPTION => describe(s, &parts, element),
        plugin::DELETE => delete(&parts, element),
        plugin::NEW_LIST => ask_text(&parts, plugin::NAME_OF_NEW, "", None, None),
        plugin::MOVE_TO => match element {
            Some(node @ Node::Bookmark(_)) => {
                let lists = &parts.host.pick_lists;
                lists.show(plugin::LISTS.into(), Some(node.id()), PickAnchor::Center)
            }
            _ => Ok(()),
        },
        plugin::DESCRIBE_AS => {
            if let Some(Node::Bookmark(id)) = element {
                parts.bookmarks.lock().describe(id, text);
            }
            Ok(())
        }
        plugin::ADD_LIST_AS => named(&parts, None, text),
        plugin::RENAME_LIST_AS => named(&parts, element, text),
        plugin::TOGGLE_ROW => {
            let of = match s.tool_windows.selected_kind(plugin::PROJECT_WINDOW) {
                Some(ProjectElement::File) => Some(Of::File),
                Some(ProjectElement::Directory) => Some(Of::Directory),
                Some(ProjectElement::Root) | None => None,
            };
            if let (Some(of), Some(path)) = (of, plugin::text_of(args, plugin::ELEMENT)) {
                parts.bookmarks.lock().toggle_whole(path, of);
            }
            Ok(())
        }
        // Without a file in the tabs there is nothing to give a name to.
        plugin::OPEN_TABS if files_of_the_tabs(&s.editor).is_empty() => Ok(()),
        plugin::OPEN_TABS => ask_text(&parts, plugin::NAME_OF_TABS, "", None, None),
        plugin::OPEN_TABS_AS => {
            let mut bookmarks = parts.bookmarks.lock();
            match wrong_name(&bookmarks, None, text, &parts.project) {
                None => {
                    bookmarks.add_files(text, &files_of_the_tabs(&s.editor));
                    Ok(())
                }
                wrong => {
                    drop(bookmarks);
                    ask_text(&parts, plugin::NAME_OF_TABS, text.trim(), wrong, None)
                }
            }
        }
        _ => match digit_of(command) {
            Some((plugin::TOGGLE_DIGIT, digit)) => {
                if let Some((path, line)) = here(&mut s.editor) {
                    parts.bookmarks.lock().sign(&path, line, digit);
                }
                Ok(())
            }
            Some((_, digit)) => {
                let bookmarks = parts.bookmarks.lock();
                let place = bookmarks
                    .signed(digit)
                    .map(|bookmark| Place::new(&bookmark.path, Position::new(bookmark.line, 0)));
                drop(bookmarks);
                place.map_or(Ok(()), |place| history::go_to(&mut s.editor, &place))
            }
            None => {
                change(&parts, command, element, args);
                Ok(())
            }
        },
    })
}

/// The files of the project in the tabs, in the order of the tabs.
fn files_of_the_tabs(editor: &Editor) -> Vec<String> {
    let layout = editor.parts.splits.layout();
    let tabs = layout.groups().into_iter().flat_map(|group| group.tabs());
    let mut files = Vec::new();
    for tab in tabs.filter_map(|id| editor.tab(*id)) {
        // A file may be in two splits.
        if history::is_of_the_project(&tab.name) && !files.contains(&tab.name) {
            files.push(tab.name.clone());
        }
    }
    files
}

/// The digit of a command that has one, with what stands before it.
fn digit_of(command: &str) -> Option<(&'static str, char)> {
    [plugin::TOGGLE_DIGIT, plugin::GO_TO_DIGIT]
        .into_iter()
        .find_map(|before| {
            let mut rest = command.strip_prefix(before)?.chars();
            let digit = rest.next().filter(char::is_ascii_digit)?;
            rest.next().is_none().then_some((before, digit))
        })
}

/// The commands of the tool window that only change the bookmarks.
fn change(parts: &Parts, command: &str, element: Option<Node>, args: &[Argument]) {
    let mut bookmarks = parts.bookmarks.lock();
    match (command, element) {
        (plugin::SORT, _) => bookmarks.sort(),
        (plugin::GROUP_BY_FILE, _) => bookmarks.group_by_file(),
        (plugin::MAKE_DEFAULT, Some(Node::List(id) | Node::File(id, _))) => {
            bookmarks.set_default(id);
        }
        (plugin::MAKE_DEFAULT, Some(Node::Bookmark(id))) => {
            if let Some(list) = bookmarks.list_of(id).map(|list| list.id) {
                bookmarks.set_default(list);
            }
        }
        (plugin::MOVE_UP, Some(Node::List(id) | Node::Bookmark(id))) => {
            bookmarks.move_by(id, false);
        }
        (plugin::MOVE_DOWN, Some(Node::List(id) | Node::Bookmark(id))) => {
            bookmarks.move_by(id, true);
        }
        (plugin::DELETE_LIST, Some(Node::List(id))) => bookmarks.remove_list(id),
        (plugin::MOVE_TO_LIST, Some(Node::Bookmark(id))) => {
            if let Some(Node::List(list)) = plugin::text_of(args, plugin::TO).and_then(Node::of) {
                bookmarks.move_to(id, list);
            }
        }
        _ => {}
    }
}

/// Next and Previous Line Bookmark.
fn step(s: &mut State, parts: &Parts, is_forward: bool) -> Result<(), ApiError> {
    let Some((path, line)) = here(&mut s.editor) else {
        return Ok(());
    };
    let line = parts.bookmarks.lock().step(&path, line, is_forward);
    line.map_or(Ok(()), |line| {
        let place = Place::new(path, Position::new(line, 0));
        history::go_to(&mut s.editor, &place)
    })
}

/// Shows a field of the plugin for one line of text.
fn ask_text(
    parts: &Parts,
    prompt: &str,
    initial: &str,
    wrong: Option<&str>,
    element: Option<Node>,
) -> Result<(), ApiError> {
    let error = wrong.map(|key| Message {
        key: key.to_owned(),
        arguments: Vec::new(),
    });
    let of = element.map(|node| Argument::new(plugin::ELEMENT, node.id()));
    let dialogs = &parts.host.dialogs;
    dialogs.ask_text(
        prompt.into(),
        initial.to_owned(),
        error,
        of.into_iter().collect(),
    )
}

/// The field for the description of a bookmark — of the row, or of the line of the caret —, or for the name of a list.
fn describe(s: &mut State, parts: &Parts, element: Option<Node>) -> Result<(), ApiError> {
    let node = element.or_else(|| {
        let (path, line) = here(&mut s.editor)?;
        let bookmarks = parts.bookmarks.lock();
        bookmarks
            .at(&path, line)
            .map(|bookmark| Node::Bookmark(bookmark.id))
    });
    let bookmarks = parts.bookmarks.lock();
    let (prompt, now) = match &node {
        Some(Node::Bookmark(id)) => {
            let bookmark = bookmarks.get(*id);
            let now = bookmark.map(|bookmark| bookmark.description.clone());
            (plugin::DESCRIPTION, now)
        }
        Some(Node::List(id)) => {
            let list = bookmarks.list(*id);
            let now = list.map(|list| plugin::name_of(list, &parts.project));
            (plugin::NEW_NAME, now)
        }
        _ => return Ok(()),
    };
    drop(bookmarks);
    now.map_or(Ok(()), |now| ask_text(parts, prompt, &now, None, node))
}

/// Why a list cannot have a name: it is empty, or another list than `own` has it.
fn wrong_name(
    bookmarks: &model::Bookmarks,
    own: Option<u64>,
    name: &str,
    project: &str,
) -> Option<&'static str> {
    let name = name.trim();
    let mut others = bookmarks.lists().iter().filter(|list| Some(list.id) != own);
    if name.is_empty() {
        return Some("editor.bookmarks.no_name");
    }
    let is_taken = others.any(|list| plugin::name_of(list, project) == name);
    is_taken.then_some("editor.bookmarks.name_is_taken")
}

/// A list gets a name, a new one without `element`. An empty name and one that another list has are asked for again.
fn named(parts: &Parts, element: Option<Node>, name: &str) -> Result<(), ApiError> {
    let mut bookmarks = parts.bookmarks.lock();
    let own = match element {
        Some(Node::List(id)) => Some(id),
        _ => None,
    };
    let name = name.trim();
    let Some(wrong) = wrong_name(&bookmarks, own, name, &parts.project) else {
        match own {
            Some(id) => bookmarks.rename_list(id, name),
            None => {
                bookmarks.add_list(name);
            }
        }
        return Ok(());
    };
    drop(bookmarks);
    let prompt = match element {
        Some(_) => plugin::NEW_NAME,
        None => plugin::NAME_OF_NEW,
    };
    ask_text(parts, prompt, name, Some(wrong), element)
}

/// Takes a bookmark, the ones of a file or a list away. A list with bookmarks goes after a question.
fn delete(parts: &Parts, element: Option<Node>) -> Result<(), ApiError> {
    let mut bookmarks = parts.bookmarks.lock();
    match element {
        Some(Node::Bookmark(id)) => bookmarks.remove(id),
        Some(Node::File(list, path)) => bookmarks.remove_file(list, &path),
        Some(Node::List(id)) => {
            let Some(list) = bookmarks.list(id) else {
                return Ok(());
            };
            if list.bookmarks.is_empty() {
                bookmarks.remove_list(id);
                return Ok(());
            }
            let texts = vec![
                MessageArgument {
                    name: "name".into(),
                    value: plugin::name_of(list, &parts.project),
                },
                MessageArgument {
                    name: "count".into(),
                    value: list.bookmarks.len().to_string(),
                },
            ];
            drop(bookmarks);
            let args = vec![Argument::new(plugin::ELEMENT, Node::List(id).id())];
            let dialogs = &parts.host.dialogs;
            return dialogs.confirm(plugin::ASK_TO_DELETE.into(), texts, args);
        }
        None => {}
    }
    Ok(())
}

/// What a bookmark says to a pointer over it: its sign and its description, or that it is one.
pub(super) fn tooltip_of(bookmark: &model::Bookmark) -> String {
    let name = match bookmark.sign {
        Some(sign) => t!("editor.bookmarks.bookmark_of", sign = sign).into_owned(),
        None => t!("editor.bookmarks.bookmark").into_owned(),
    };
    match bookmark.description.is_empty() {
        true => name,
        false => format!("{name}: {}", bookmark.description),
    }
}

/// The place of the selected bookmark, of a file its first one in the list: its code is shown beside the list.
pub fn selected_place(s: &State) -> Option<Location> {
    let node = Node::of(&s.tool_windows.selected_node(plugin::WINDOW)?)?;
    let bookmarks = s.project.as_ref()?.bookmarks.bookmarks.lock();
    let bookmark = match node {
        // A folder has no code.
        Node::Bookmark(id) => bookmarks.get(id).filter(|it| it.of != Of::Directory),
        Node::File(list, path) => {
            let mut all = bookmarks.list(list)?.bookmarks.iter();
            all.find(|bookmark| bookmark.is_of_a_line() && bookmark.path == path)
        }
        Node::List(_) => None,
    };
    bookmark.map(plugin::place_of)
}

#[cfg(test)]
mod tests;
