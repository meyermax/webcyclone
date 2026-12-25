//! The tool window HTTP Client (R27, RN-97): the requests that were sent, and the answer of the one that is chosen: its
//! status, its time and its size, its body as it is read best, its headers. It is there from the first request on.

use std::{
    cell::{Cell, RefCell},
    fs,
    path::Path,
    rc::Rc,
    sync::Arc,
};

use rune::{Color, Cursor, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    api::{
        errors::ApiError,
        icons::{ActionIcon, Icon},
        languages::Location,
        text::{Position, Range},
        themes::ColorRole,
        tool_windows::{ContentKind, Dock, NativeContent, ToolWindow},
    },
    http::{Answer, LONGEST_ANSWER, pretty_json},
    write_whole,
};
use webcyclone_view_api::{Look, NativeView, NativeViews, UI_TEXT_SIZE};

use super::client::{Answers, Entry, Outcome};
use crate::{
    editor::{Editor, code, language::tools::say, plugin::PLUGIN},
    scroll_bars,
    window::State,
};

pub const WINDOW: &str = "editor.http-client";
/// Shows and hides it.
pub const TOGGLE: &str = "editor.toggle-http-client";
/// The keys of the elements.
pub const STATUS: &str = "http-status";
pub const BODY: &str = "http-body";
pub const BODY_TAB: &str = "http-tab-body";
pub const HEADERS_TAB: &str = "http-tab-headers";
pub const OPEN: &str = "http-open-body";
pub const CANCEL_BUTTON: &str = "http-cancel";
/// More lines of a body are not drawn: the whole of it opens in the editor.
const LINES: usize = 2_000;
const LIST: f32 = 220.;

pub fn entry_key(id: u64) -> String {
    format!("http-entry-{id}")
}

/// What the editors keep of the window; its view has the same answers.
#[derive(Default)]
pub struct Kept {
    pub answers: Rc<RefCell<Answers>>,
    is_there: bool,
}

pub fn toggle(s: &mut State) {
    if add(s)
        && let Some(project) = &s.project
    {
        let _ = project.host.tool_windows.toggle(WINDOW.into());
    }
}

/// The window is one of the windows of the project from now on. Whether it is.
pub(super) fn add(s: &mut State) -> bool {
    if s.editor.parts.http.client.window.is_there {
        return true;
    }
    let Some(project) = &s.project else {
        return false;
    };
    let window = ToolWindow {
        id: WINDOW.into(),
        title_key: "editor.http.title".into(),
        location: Dock::Bottom,
        icon: Some(Icon::Action(ActionIcon::Run)),
        toggle_command: TOGGLE.into(),
        content: ContentKind::Native(NativeContent { key_context: None }),
        open_at_start: false,
        actions: Vec::new(),
    };
    let added: Result<_, ApiError> = project.registry.contribute(PLUGIN, window);
    // A refusal is a mistake of this module: there is no window then, and the tests see it.
    debug_assert!(added.is_ok(), "{:?}", added.as_ref().err());
    if added.is_err() {
        return false;
    }
    let kept = &mut s.editor.parts.http.client.window;
    kept.is_there = true;
    let answers = kept.answers.clone();
    let mut views = NativeViews::new();
    views.add(WINDOW, move |_| {
        Box::new(View {
            answers: answers.clone(),
            drawn: Cell::default(),
        })
    });
    s.tool_windows.native_views.push(views);
    true
}

/// The body of the answer that is shown as a file of its own, in the editor: with the colors of its kind, or as a picture.
pub(super) fn open_the_body(s: &mut State) {
    let answer = {
        let answers = s.editor.parts.http.client.window.answers.borrow();
        answers.shown().and_then(|entry| match &entry.outcome {
            Outcome::Answered(answer) => Some((entry.id, answer.clone())),
            _ => None,
        })
    };
    let (Some((id, answer)), Some(project)) = (answer, &s.project) else {
        return say(&mut s.editor, t!("editor.http.no_answer").into_owned());
    };
    let data = project
        .user
        .as_ref()
        .map(|paths| paths.data_dir().to_owned());
    let directory = data.unwrap_or_else(std::env::temp_dir).join("http");
    let path = directory.join(format!("response-{id}.{}", ending_of(&answer)));
    let bytes = shown_body(&answer).map_or_else(|| answer.body.clone(), String::into_bytes);
    let written = fs::create_dir_all(&directory).and_then(|()| {
        let partial = path.with_extension("partial");
        write_whole(&path, Path::new(&partial), &bytes)
    });
    match written {
        Ok(()) => open_file(&mut s.editor, &path),
        Err(reason) => {
            let path = path.display();
            let failed = t!("editor.http.not_saved", path = path, reason = reason);
            say(&mut s.editor, failed.into_owned());
        }
    }
}

fn open_file(editor: &mut Editor, path: &Path) {
    if let Some(link) = &editor.link {
        let path = path.to_string_lossy();
        link.windows.open(&Location {
            path: path.into_owned(),
            range: Range::at(Position::new(0, 0)),
        });
    }
}

/// What the kind of a body is called at the end of the name of a file.
fn ending_of(answer: &Answer) -> &'static str {
    let kind = answer.content_type().unwrap_or_default();
    match kind.as_str() {
        "text/html" => "html",
        "text/css" => "css",
        "text/markdown" => "md",
        "text/javascript" | "application/javascript" => "js",
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "application/pdf" => "pdf",
        "application/xml" | "text/xml" => "xml",
        "application/json" => "json",
        kind if kind.ends_with("+json") => "json",
        _ => "txt",
    }
}

/// The language of the contract that colors a body.
fn language_of(answer: &Answer) -> &'static str {
    match ending_of(answer) {
        "json" => "json",
        "html" | "svg" | "xml" => "html",
        "css" => "css",
        "js" => "javascript",
        "md" => "markdown",
        _ => "plaintext",
    }
}

/// The body for reading; `None`: it is no text.
fn shown_body(answer: &Answer) -> Option<String> {
    let text = std::str::from_utf8(&answer.body).ok()?;
    if text.contains('\0') {
        return None;
    }
    let pretty = (language_of(answer) == "json").then(|| pretty_json(text));
    Some(pretty.flatten().unwrap_or_else(|| text.to_owned()))
}

struct View {
    answers: Rc<RefCell<Answers>>,
    /// The version of the answers that was drawn last.
    drawn: Cell<u64>,
}

impl NativeView for View {
    fn title(&self) -> String {
        t!("editor.http.title").into_owned()
    }

    fn view(&self, look: &Look) -> El {
        let answers = self.answers.borrow();
        self.drawn.set(answers.version);
        let Some(shown) = answers.shown() else {
            return note(t!("editor.http.nothing").into_owned(), look);
        };
        let list = col()
            .key("http-entries")
            .w(LIST)
            .h_full()
            .py(4.)
            .scroll(ScrollSpec::default())
            .children(
                answers
                    .entries()
                    .map(|entry| line(entry, shown.id == entry.id, look)),
            );
        let answer = col()
            .grow(1.)
            .h_full()
            .min_w(0.)
            .child(head(shown, answers.shows_headers, look))
            .child(content(shown, answers.shows_headers, look));
        row()
            .w_full()
            .h_full()
            .min_h(0.)
            .child(scroll_bars::down(list, look))
            .child(el().w(1.).h_full().fill(look.border()))
            .child(answer)
    }

    fn poll(&self, _now: f64) -> bool {
        self.answers.borrow().version != self.drawn.get()
    }
}

fn note(words: String, look: &Look) -> El {
    let words = text(words.clone())
        .role("status")
        .label(words)
        .color(look.muted());
    col().w_full().padding(12.).child(words.wrap())
}

fn answers(s: &State) -> std::cell::RefMut<'_, Answers> {
    s.editor.parts.http.client.window.answers.borrow_mut()
}

/// The status of an answer, or what became of the request.
fn short(entry: &Entry) -> String {
    match &entry.outcome {
        Outcome::Waiting => t!("editor.http.waiting").into_owned(),
        Outcome::Answered(answer) => answer.status.to_string(),
        Outcome::Failed(_) => t!("editor.http.failed").into_owned(),
    }
}

fn color_of(entry: &Entry, look: &Look) -> Color {
    match &entry.outcome {
        Outcome::Waiting => look.muted(),
        Outcome::Answered(answer) if answer.status < 400 => look.color(ColorRole::VcsAdded),
        _ => look.color(ColorRole::Error),
    }
}

fn line(entry: &Entry, is_shown: bool, look: &Look) -> El {
    let id = entry.id;
    let status = short(entry);
    let line = row()
        .key(entry_key(id))
        .role("button")
        .label(format!("{} {status}", entry.title))
        .w_full()
        .h(24.)
        .px(8.)
        .gap(8.)
        .center_y()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut State, _: &mut Tx| answers(s).select(id))
        .child(
            text(entry.title.clone())
                .color(look.text())
                .grow(1.)
                .min_w(0.)
                .truncate()
                .a11y_hidden(),
        )
        .child(text(status).color(color_of(entry, look)).a11y_hidden());
    match is_shown {
        true => line.fill(look.selected_row()),
        false => line.hover(look.button_hover()),
    }
}

/// `200 OK · 123 ms · 2.1 KB`.
fn told(answer: &Answer) -> String {
    let status = format!("{} {} {}", answer.version, answer.status, answer.reason);
    let took = answer.took.as_millis();
    let took = match took {
        ..10_000 => t!("editor.http.milliseconds", count = took),
        _ => t!("editor.http.seconds", count = took / 1_000),
    };
    let size = match answer.body.len() {
        size @ ..1_024 => t!("editor.http.bytes", count = size),
        size => t!(
            "editor.http.kilobytes",
            count = format!("{:.1}", size as f64 / 1_024.)
        ),
    };
    let mut told = [
        status.trim().to_owned(),
        took.into_owned(),
        size.into_owned(),
    ]
    .join(" · ");
    if answer.is_cut {
        let most = LONGEST_ANSWER / 1_024 / 1_024;
        told.push_str(" · ");
        told.push_str(&t!("editor.http.cut", most = most));
    }
    told
}

/// The status over the answer, the two sides of it and what is done with it.
fn head(entry: &Entry, shows_headers: bool, look: &Look) -> El {
    let button = |key: &'static str, title: String, is_on: bool| {
        let button = row()
            .key(key)
            .role("button")
            .label(title.clone())
            .h(22.)
            .px(8.)
            .center()
            .radius(4.)
            .cursor(Cursor::Pointer)
            .child(text(title).color(look.text()).a11y_hidden());
        match is_on {
            true => button.fill(look.selected_row()),
            false => button.hover(look.button_hover()),
        }
    };
    let words = match &entry.outcome {
        Outcome::Waiting => t!("editor.http.waiting_for", name = entry.title).into_owned(),
        Outcome::Answered(answer) => told(answer),
        Outcome::Failed(_) => t!("editor.http.failed").into_owned(),
    };
    let status = text(words.clone())
        .key(STATUS)
        .role("status")
        .label(words)
        .font(TextStyle::new(UI_TEXT_SIZE, 500.))
        .color(color_of(entry, look))
        .grow(1.)
        .min_w(0.)
        .truncate();
    let head = row()
        .w_full()
        .h(32.)
        .px(8.)
        .gap(4.)
        .center_y()
        .child(status);
    let side = |key, title: String, headers: bool| {
        button(key, title, shows_headers == headers).on_press(move |s: &mut State, _: &mut Tx| {
            let mut answers = answers(s);
            answers.shows_headers = headers;
            answers.version += 1;
        })
    };
    match &entry.outcome {
        Outcome::Waiting => head.child(
            button(
                CANCEL_BUTTON,
                t!("editor.http.commands.cancel").into_owned(),
                false,
            )
            .on_press(|s: &mut State, _: &mut Tx| super::client::cancel(s)),
        ),
        Outcome::Failed(_) => head,
        Outcome::Answered(_) => head
            .child(side(BODY_TAB, t!("editor.http.body").into_owned(), false))
            .child(side(
                HEADERS_TAB,
                t!("editor.http.headers").into_owned(),
                true,
            ))
            .child(
                button(
                    OPEN,
                    t!("editor.http.commands.open_body").into_owned(),
                    false,
                )
                .on_press(|s: &mut State, _: &mut Tx| open_the_body(s)),
            ),
    }
}

fn content(entry: &Entry, shows_headers: bool, look: &Look) -> El {
    let answer: &Arc<Answer> = match &entry.outcome {
        Outcome::Waiting => return col().w_full(),
        Outcome::Failed(reason) => return note(reason.clone(), look),
        Outcome::Answered(answer) => answer,
    };
    let (language, words) = if shows_headers {
        let before = answer.redirects.iter();
        let before = before.map(|(status, address)| format!("{status} {address}"));
        let headers = answer.headers.iter();
        let headers = headers.map(|(name, value)| format!("{name}: {value}"));
        let mut lines: Vec<String> = before.collect();
        lines.push(answer.address.clone());
        lines.push(String::new());
        lines.extend(headers);
        ("plaintext", lines.join("\n"))
    } else if answer.body.is_empty() {
        return note(t!("editor.http.empty").into_owned(), look);
    } else {
        match shown_body(answer) {
            Some(body) => (language_of(answer), body),
            None => return note(t!("editor.http.no_text").into_owned(), look),
        }
    };
    let count = words.lines().count();
    let cut: String = match count > LINES {
        true => words.lines().take(LINES).collect::<Vec<_>>().join("\n"),
        false => words,
    };
    let kinds = code::kinds_of(language, &cut);
    let style = TextStyle::new(UI_TEXT_SIZE, 400.).mono();
    let code = code::line(cut.clone(), &kinds, look)
        .key(BODY)
        .role("document")
        .label(cut)
        .font(style)
        .selectable(true);
    let mut body = col()
        .key(format!("{BODY}-{}-{shows_headers}", entry.id))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(12.)
        .py(8.)
        .scroll(ScrollSpec::default());
    if let Some(reason) = &answer.broken {
        body = body.child(note(
            t!("editor.http.broken", reason = reason).into_owned(),
            look,
        ));
    }
    body = body.child(code);
    if count > LINES {
        let more = t!("editor.http.more", count = count - LINES);
        body = body.child(note(more.into_owned(), look));
    }
    scroll_bars::down(body, look).grow(1.).min_h(0.)
}
