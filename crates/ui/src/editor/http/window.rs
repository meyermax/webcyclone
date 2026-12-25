//! The tool window HTTP Client (R27, RN-97): the requests that were sent, and the answer of the one that is chosen: its
//! status, its time and its size, its body as it is read best, its headers. It is there from the first request on.

use std::{
    cell::{Cell, RefCell},
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, SystemTime},
};

use rune::{
    Color, Cursor, El, Image, ImageCache, ScrollSpec, TextStyle, Tx, Waker, col, el, row, text,
};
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
    http::{self, Answer, Imported, LONGEST_ANSWER, pretty_json},
    write_whole, writes,
};
use webcyclone_view_api::{Look, NativeView, NativeViews, UI_TEXT_SIZE};

use super::client::{Answers, Checked, Entry, Outcome, Side};
use crate::{
    editor::{code, kinds::picture::is_picture, language::tools::say, plugin::PLUGIN},
    project::Project,
    projects, scroll_bars,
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
pub const PICTURE: &str = "http-picture";
pub const TESTS_TAB: &str = "http-tab-tests";
pub const TESTS: &str = "http-tests";
/// More lines of a body are not drawn: the whole of it opens in the editor.
const LINES: usize = 2_000;
const LIST: f32 = 220.;
/// The picture of a body is not seen higher than this.
const HIGHEST_PICTURE: f32 = 480.;
/// How long an answer stays that was opened as a file.
const KEPT_ON_THE_DISK: Duration = Duration::from_secs(24 * 60 * 60);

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
            images: RefCell::default(),
            picture: RefCell::default(),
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
    let Some((id, answer)) = answer else {
        return say(&mut s.editor, t!("editor.http.no_answer").into_owned());
    };
    write_and_open(s, move |directory| {
        // Another window, and another run of the program, has answers with the same numbers.
        let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let run = since.unwrap_or_default().as_millis();
        let name = format!("response-{id}-{run}.{}", ending_of(&answer));
        let bytes = shown_body(&answer).map_or_else(|| answer.body.clone(), String::into_bytes);
        (directory.join(name), bytes)
    });
}

/// A file of requests outside of the project, to try something (RN-96): it stays until a person deletes it.
pub(super) fn open_a_new_file(s: &mut State) {
    open_a_file_with(s, "### New Request\nGET http://localhost\n".to_owned());
}

/// The file of Postman in front as files of the client: the requests beside the others outside of the project, an
/// environment as the texts of its two files. A person looks at them and puts them where they belong.
pub(super) fn import_postman(s: &mut State) {
    let Some(text) = s.editor.front().map(|tab| tab.snapshot.clone()) else {
        return;
    };
    match http::from_postman(&text) {
        Ok(Imported::Collection { text, scripts }) => {
            if scripts > 0 {
                let words = t!("editor.http.left_out", count = scripts);
                say(&mut s.editor, words.into_owned());
            }
            open_a_file_with(s, text);
        }
        Ok(Imported::Environment { open, private }) => {
            let run = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
            let run = run.unwrap_or_default().as_millis();
            let files = [Some(open), private].into_iter().zip(http::FILES);
            for (text, name) in files.filter_map(|(text, name)| Some((text?, name))) {
                write_and_open(s, move |directory| {
                    let own = directory.join(format!("postman-{run}"));
                    (own.join(name), text.into_bytes())
                });
            }
        }
        Err(reason) => {
            let words = t!("editor.http.no_postman", reason = reason);
            say(&mut s.editor, words.into_owned());
        }
    }
}

/// The same with this text.
pub fn open_a_file_with(s: &mut State, text: String) {
    write_and_open(s, |directory| {
        let mut names = (1..).map(|number| directory.join(format!("requests-{number}.http")));
        let free = names.find(|path| !path.exists());
        (free.unwrap_or_default(), text.into_bytes())
    });
}

/// Writes a file into the directory of the client and opens it: on a thread of its own, since a body may be long and a
/// disk slow (AR-4).
fn write_and_open(s: &mut State, make: impl FnOnce(&Path) -> (PathBuf, Vec<u8>) + Send + 'static) {
    let windows = s.editor.link.as_ref().map(|link| link.windows.clone());
    let (Some(windows), Some(project)) = (windows, &s.project) else {
        return;
    };
    let directory = directory_of(project);
    let (says, bell) = (s.editor.parts.http.client.says(), s.bell.clone());
    projects::aside(move || {
        let made = make_directory(&directory);
        forget_the_old_answers(&directory, SystemTime::now());
        let (path, bytes) = make(&directory);
        // The directory of a file may be a new one inside of it.
        let made = made.and_then(|()| {
            path.parent()
                .map_or(Ok(()), |it| writes::create_dir_all(it, None))
        });
        let written = made.and_then(|()| {
            let partial = path.with_extension("partial");
            write_whole(&path, &partial, &bytes)
        });
        match (written, windows.shared()) {
            (Ok(()), Some(shared)) => shared.open(&Location {
                path: path.to_string_lossy().into_owned(),
                range: Range::at(Position::new(0, 0)),
            }),
            (Ok(()), None) => {}
            (Err(reason), _) => {
                let path = path.display();
                let failed = t!("editor.http.not_saved", path = path, reason = reason);
                let _ = says.try_send(failed.into_owned());
                bell.ring();
            }
        }
    });
}

/// Where the client keeps its files: among the data of the person, not in the project.
pub(super) fn directory_of(project: &Project) -> PathBuf {
    let user = project.user.as_ref();
    let data = user.map(|paths| paths.data_dir().to_owned());
    data.unwrap_or_else(std::env::temp_dir).join("http")
}

/// An answer may have a secret in it: nobody else on the computer reads the directory.
fn make_directory(directory: &Path) -> io::Result<()> {
    writes::create_dir_all(directory, Some(0o700))?;
    // It may be there from before, with other rights.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// The answers of the days before go; the files of requests stay.
fn forget_the_old_answers(directory: &Path, now: SystemTime) {
    for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
        let is_an_answer = entry.file_name().to_string_lossy().starts_with("response-");
        let written = entry.metadata().and_then(|metadata| metadata.modified());
        let age = written.ok().and_then(|at| now.duration_since(at).ok());
        if is_an_answer && age.is_some_and(|age| age > KEPT_ON_THE_DISK) {
            let _ = fs::remove_file(entry.path());
        }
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
    /// Once the window is there: what decodes the pictures.
    images: RefCell<Option<ImageCache>>,
    /// The picture of the answer with the number, and whether it was decoded when it was drawn last.
    picture: RefCell<Option<(u64, Image, bool)>>,
}

impl View {
    fn content(&self, entry: &Entry, side: Side, look: &Look) -> El {
        let answer = match &entry.outcome {
            Outcome::Waiting => return col().w_full(),
            Outcome::Failed(reason) => return note(reason.clone(), look),
            Outcome::Answered(answer) => answer,
        };
        let checked = entry.checked.as_ref();
        match (side, checked) {
            (Side::Tests, Some(checked)) => tests(checked, look),
            (Side::Headers, _) => content(answer, entry.id, true, look),
            _ => {
                let picture = self.picture(entry.id, answer);
                picture.unwrap_or_else(|| content(answer, entry.id, false, look))
            }
        }
    }

    /// The body of an answer that is a picture.
    fn picture(&self, id: u64, answer: &Answer) -> Option<El> {
        let ending = ending_of(answer);
        if !is_picture(&format!("body.{ending}")) {
            return None;
        }
        let mut kept = self.picture.borrow_mut();
        if kept.as_ref().is_none_or(|(of, ..)| *of != id) {
            let images = self.images.borrow();
            let image = images.as_ref()?.load(answer.body.as_slice());
            *kept = Some((id, image, false));
        }
        let (_, image, was_decoded) = kept.as_mut()?;
        *was_decoded = is_decoded(image);
        if image.error().is_some() {
            return None;
        }
        let pixels = image.size().map(|size| size.map(|side| side as f32));
        // Until it is decoded there is nothing to see.
        let Some([width, height]) = image.intrinsic_size().or(pixels) else {
            return Some(col());
        };
        let scale = (HIGHEST_PICTURE / height.max(1.)).min(1.);
        let picture = el()
            .key(PICTURE)
            .role("img")
            .label(format!("{width} × {height}"))
            .w(width * scale)
            .h(height * scale)
            .pixels(image.pixels());
        Some(col().w_full().padding(12.).child(picture))
    }
}

/// Whether nothing more comes of a picture.
fn is_decoded(image: &Image) -> bool {
    image.is_ready() || image.error().is_some()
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
            .child(head(shown, answers.side, look))
            .child(self.content(shown, answers.side, look));
        row()
            .w_full()
            .h_full()
            .min_h(0.)
            .child(scroll_bars::down(list, look))
            .child(el().w(1.).h_full().fill(look.border()))
            .child(answer)
    }

    fn connect(&self, wake: Waker) {
        self.images.replace(Some(ImageCache::new(wake)));
    }

    fn poll(&self, _now: f64) -> bool {
        let mut picture = self.picture.borrow_mut();
        // Said once, also when the picture is not in sight any more.
        let has_decoded = picture.as_mut().is_some_and(|(_, image, was_decoded)| {
            is_decoded(image) && !std::mem::replace(was_decoded, true)
        });
        has_decoded || self.answers.borrow().version != self.drawn.get()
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
fn head(entry: &Entry, shown: Side, look: &Look) -> El {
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
    // Without its scripts an answer has no tests, whatever was shown of the one before.
    let shown = match (shown, &entry.checked) {
        (Side::Tests, None) => Side::Body,
        (shown, _) => shown,
    };
    let side = |key, title: String, side: Side| {
        button(key, title, shown == side).on_press(move |s: &mut State, _: &mut Tx| {
            let mut answers = answers(s);
            answers.side = side;
            answers.version += 1;
        })
    };
    let tests = entry.checked.as_ref().map(|checked| {
        let all = checked.tests.len();
        let good = checked.tests.iter().filter(|test| test.error.is_none());
        let title = match (all, &checked.error) {
            (_, Some(_)) => t!("editor.http.tests_failed"),
            (0, None) => t!("editor.http.tests"),
            (all, None) => t!("editor.http.tests_of", good = good.count(), all = all),
        };
        side(TESTS_TAB, title.into_owned(), Side::Tests)
    });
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
            .child(side(
                BODY_TAB,
                t!("editor.http.body").into_owned(),
                Side::Body,
            ))
            .child(side(
                HEADERS_TAB,
                t!("editor.http.headers").into_owned(),
                Side::Headers,
            ))
            .children(tests)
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

/// What the scripts found, then what they wrote.
fn tests(checked: &Checked, look: &Look) -> El {
    let line = |words: String, color: Color| {
        text(words.clone())
            .role("listitem")
            .label(words)
            .color(color)
            .wrap()
    };
    let bad = look.color(ColorRole::Error);
    let error = checked.error.iter().map(|error| line(error.clone(), bad));
    let tests = checked.tests.iter().map(|test| match &test.error {
        None => line(
            t!("editor.http.test_passed", name = test.name).into_owned(),
            look.color(ColorRole::VcsAdded),
        ),
        Some(reason) => line(
            t!("editor.http.test_failed", name = test.name, reason = reason).into_owned(),
            bad,
        ),
    });
    let log = checked
        .log
        .iter()
        .map(|words| line(words.clone(), look.text()));
    let all = col()
        .key(TESTS)
        .role("list")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(12.)
        .py(8.)
        .gap(4.)
        .scroll(ScrollSpec::default())
        .children(error)
        .children(tests)
        .children(log);
    scroll_bars::down(all, look).grow(1.).min_h(0.)
}

fn content(answer: &Answer, id: u64, shows_headers: bool, look: &Look) -> El {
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
        .key(format!("{BODY}-{id}-{shows_headers}"))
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
