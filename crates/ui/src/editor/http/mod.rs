//! The HTTP client (R27, RN-96, RN-97, RN-98, docs/decisions/0205): the requests of a file `.http` have their colors and a
//! mark that sends each one, the answers are in a window of their own ([`window`]). What a file says and how it goes to a
//! server is in `webcyclone_core::http`; [`client`] does it on a thread of its own.
//!
//! A request goes out only when a person asks for it, and only in a project they trust.

pub mod client;
mod colors;
pub mod language;
#[cfg(test)]
mod tests;
pub mod window;
pub(super) mod work;

use std::sync::Arc;

use super::{
    Editor, Tab,
    code_view::menu::{self, Act, Item, Line, Menu, Place},
    follow_the_front, no_editor,
    run_marks::{Mark, Press, lines_of},
};
use crate::window::State;
use rune::{Cursor, El, TextHighlight, Tx, row, text};
use rust_i18n::t;
use webcyclone_core::{
    api::{
        commands::Command,
        errors::ApiError,
        languages::{Delimiters, Language},
        manifest::Contribution,
        processes::Process,
    },
    http::{self, HttpFile},
};

/// The id of the language of the files.
pub const LANGUAGE: &str = "http";
/// Sends the request the caret is in, or every one of the file one after another.
pub const SEND: &str = "editor.http-send";
pub const SEND_ALL: &str = "editor.http-send-all";
/// Ends the ones that wait for a server.
pub const CANCEL: &str = "editor.http-cancel";
/// The list of the environments.
pub const ENVIRONMENT: &str = "editor.http-environment";
/// The body of the answer that is shown, as a file.
pub const OPEN_BODY: &str = "editor.http-open-body";
/// A file of requests outside of the project.
pub const NEW_FILE: &str = "editor.http-new-file";
/// The request the caret is in, with its values, as a command (R28).
pub const COPY_AS_CURL: &str = "editor.http-copy-as-curl";
/// The collection or the environment of Postman in front, as files of the client (R28).
pub const IMPORT_POSTMAN: &str = "editor.http-import-postman";

const COMMANDS: [(&str, &str, Option<&str>); 9] = [
    (SEND, "editor.http.commands.send", Some(IN_A_FILE)),
    (SEND_ALL, "editor.http.commands.send_all", Some(IN_A_FILE)),
    (CANCEL, "editor.http.commands.cancel", None),
    (
        ENVIRONMENT,
        "editor.http.commands.environment",
        Some(IN_A_FILE),
    ),
    (OPEN_BODY, "editor.http.commands.open_body", None),
    (NEW_FILE, "editor.http.commands.new_file", None),
    (
        COPY_AS_CURL,
        "editor.http.commands.copy_as_curl",
        Some(IN_A_FILE),
    ),
    (
        IMPORT_POSTMAN,
        "editor.http.commands.import_postman",
        Some(IN_JSON),
    ),
    (window::TOGGLE, "editor.http.commands.toggle", None),
];
const IN_A_FILE: &str = "editor && editor-language == http";
const IN_JSON: &str = "editor && editor-language == json";

/// The keys of the elements over the text.
pub const BAR: &str = "http-bar";
pub const ENVIRONMENT_BUTTON: &str = "http-environment";
pub const SEND_ALL_BUTTON: &str = "http-send-all";
pub const RESPONSES_BUTTON: &str = "http-responses";
/// A longer file is a text without marks and colors.
const LONGEST: usize = 1024 * 1024;

/// The key of the mark of a request by the byte its line starts with.
pub fn mark_key(offset: usize) -> String {
    format!("http-send-{offset}")
}

/// What an item of the list of the environments does; `None`: no environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choose(pub Option<String>);

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    pub client: client::Client,
}

/// What it keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// The requests of a version of the text, and the marks that send them.
    read: Option<(u32, Arc<HttpFile>)>,
    marks: Vec<Mark>,
}

pub fn contributions() -> Vec<Contribution> {
    let pair = |open: &str, close: &str| Delimiters {
        open: open.into(),
        close: close.into(),
    };
    let language = Language {
        id: LANGUAGE.into(),
        name_key: "editor.http.language".into(),
        extensions: vec!["http".into(), "rest".into()],
        file_names: Vec::new(),
        comment: Some("#".into()),
        block_comment: None,
        brackets: vec![pair("{", "}"), pair("[", "]"), pair("(", ")")],
        auto_closing: vec![pair("{", "}"), pair("[", "]"), pair("\"", "\"")],
        grammar: None,
    };
    let commands = COMMANDS.map(|(id, title, condition)| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters: Vec::new(),
        }
        .into()
    });
    let script = Process {
        id: work::SCRIPT.into(),
    };
    let others = [language.into(), language::provider(), script.into()];
    others.into_iter().chain(commands).collect()
}

/// The requests of the text of a tab as it is now.
pub fn file_of(tab: &Tab) -> Option<&Arc<HttpFile>> {
    let (version, file) = tab.parts.http.read.as_ref()?;
    (*version == tab.version).then_some(file)
}

/// The text of a tab is another one, or was read for the first time.
pub fn read(editor: &mut Editor, id: u64) {
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let is_of_requests = tab.language == LANGUAGE && tab.snapshot.len() <= LONGEST;
    let file = is_of_requests.then(|| Arc::new(http::parse(&tab.snapshot)));
    let marks = file.as_deref().map(|file| marks_of(&tab.snapshot, file));
    tab.parts.http = InTab {
        read: file.map(|file| (tab.version, file)),
        marks: marks.unwrap_or_default(),
    };
}

/// A mark in the line of each request.
fn marks_of(text: &str, file: &HttpFile) -> Vec<Mark> {
    let starts = file
        .requests
        .iter()
        .map(|request| match request.method.text.is_empty() {
            true => request.address.range.start,
            false => request.method.range.start,
        });
    let starts: Vec<usize> = starts.collect();
    let lines = lines_of(text, starts.iter().copied());
    let marks = file.requests.iter().zip(starts).zip(lines);
    let marks = marks.map(|((request, start), line)| Mark {
        key: mark_key(start),
        line,
        title: t!("editor.http.send", name = request.title()).into_owned(),
        press: Press::Send(start),
    });
    marks.collect()
}

pub fn run_marks(tab: &Tab) -> &[Mark] {
    match file_of(tab) {
        Some(_) => &tab.parts.http.marks,
        None => &[],
    }
}

/// What Paste puts into a file of requests: a command of `curl` comes as the request it sends (R28).
pub fn pasted<'a>(language: &str, content: &'a str) -> std::borrow::Cow<'a, str> {
    let request = (language == LANGUAGE).then(|| http::from_curl(content));
    request
        .flatten()
        .map_or(std::borrow::Cow::Borrowed(content), Into::into)
}

/// Does a command of the part; `None`: it is not one.
pub fn run(s: &mut State, command: &str, tx: &mut Tx) -> Option<Result<(), ApiError>> {
    match command {
        SEND | SEND_ALL | ENVIRONMENT | COPY_AS_CURL => {
            if s.editor.dirty {
                follow_the_front(&mut s.editor);
            }
            let Some(tab) = s.editor.front() else {
                return Some(Err(no_editor(command)));
            };
            let caret = tab.edit.focus;
            match command {
                SEND => client::send(s, Some(caret)),
                SEND_ALL => client::send(s, None),
                COPY_AS_CURL => client::copy_as_curl(s, caret),
                _ => client::ask_for_the_environments(s),
            }
        }
        CANCEL => client::cancel(s),
        OPEN_BODY => window::open_the_body(s),
        NEW_FILE => window::open_a_new_file(s),
        IMPORT_POSTMAN => window::import_postman(s),
        window::TOGGLE => window::toggle(s),
        _ => return None,
    }
    let _ = tx;
    Some(Ok(()))
}

/// The start of a frame. Whether something changed.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let is_changed = client::poll(s) | client::take_the_command(s, tx);
    if let Some(names) = s.editor.parts.http.client.take_the_environments() {
        open_the_list(s, names, tx);
        return true;
    }
    is_changed
}

/// The list under the button over the text.
fn open_the_list(s: &mut State, names: Vec<String>, tx: &mut Tx) {
    let now = s.editor.parts.http.client.environment.clone();
    let item = |title: String, choice: Option<String>| {
        Line::Item(Item {
            title,
            is_checked: now == choice,
            act: Act::Http(Choose(choice)),
        })
    };
    let nothing = t!("editor.http.no_environment").into_owned();
    let mut lines = vec![item(nothing, None)];
    if names.is_empty() {
        lines.push(Line::Separator);
        let none = t!("editor.http.no_environments", file = http::FILES[0]);
        lines.push(Line::Title(none.into_owned()));
    }
    let names = names.into_iter();
    lines.extend(names.map(|name| item(name.clone(), Some(name))));
    let under = Place::Under(ENVIRONMENT_BUTTON.to_owned());
    menu::open_over_the_window(s, Menu::new(under, lines), tx);
}

/// An environment was chosen in the list.
pub fn choose(s: &mut State, choice: Choose) {
    client::choose(s, choice.0);
}

pub fn highlights(s: &State, tab: &Tab) -> Vec<TextHighlight> {
    match file_of(tab) {
        Some(file) => colors::of(s, tab, file),
        None => Vec::new(),
    }
}

/// Over the text: every request at once, the environment, the answers.
pub fn bar(s: &State, tab: &Tab) -> Option<El> {
    file_of(tab)?;
    let look = &s.look;
    let client = &s.editor.parts.http.client;
    let environment = match &client.environment {
        Some(name) => t!("editor.http.run_with", name = name),
        None => t!("editor.http.run_with_none"),
    };
    let button = |key: &'static str, title: String, command: &'static str| {
        row()
            .key(key)
            .role("button")
            .label(title.clone())
            .h(22.)
            .px(8.)
            .center()
            .radius(4.)
            .hover(look.button_hover())
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                let _ = run(s, command, tx);
            })
            .child(text(title).color(look.text()).a11y_hidden())
    };
    let send_all = t!("editor.http.commands.send_all").into_owned();
    let responses = t!("editor.http.responses").into_owned();
    let bar = row()
        .key(BAR)
        .w_full()
        .h(28.)
        .px(6.)
        .gap(4.)
        .center_y()
        .child(button(SEND_ALL_BUTTON, send_all, SEND_ALL))
        .child(button(
            ENVIRONMENT_BUTTON,
            environment.into_owned(),
            ENVIRONMENT,
        ))
        .child(button(RESPONSES_BUTTON, responses, window::TOGGLE));
    Some(bar)
}
